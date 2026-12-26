use glam::{DVec3, Quat, Vec3};
use hecs::Entity;
use net::{ClientId, CreatureKind, EntityKind, GameEvent, Hitbox, PlayerStatus, ProjectileKind, ServerMsg};

use crate::ai::Creature;
use crate::items::{self, Hands, ItemDef, ItemId, ItemKind, LEFT, Loadouts, Missile, RIGHT, Skill, Spell, Worn};
use net::BurstKind;

/// A Grace spell cast this tick, resolved once every hand has been stepped.
pub(crate) struct GraceCast {
    pub caster: Entity,
    pub eye: DVec3,
    pub fwd: DVec3,
    pub spell: Spell,
    /// Healing (this pulse's, for Heal Other) or armor.
    pub power: f32,
    pub skill: Option<Skill>,
    /// Paid for it, given back if nobody was there.
    pub mana: f32,
}

/// A wind burst's shove: meters a second given to something weighing a kilogram (a wolf of 45 kg flies off at
/// about 20 m/s, a troll king hardly moves).
const WIND_SHOVE: f32 = 900.0;

/// Seconds between the damage pulses of a Fire Cast.
const FIRE_PULSE: f32 = 0.2;
/// Practice for a blow struck on a creature that never knew you were there.
const SNEAK_ATTACK_PRACTICE: f32 = 6.0;
use crate::stats::{self, Attributes, Skills};
use crate::moves::{Melee, step_damage};
use crate::world::{NetId, Sim, Transform};

pub const MAX_HEALTH: f32 = 100.0;
pub const MAX_STAMINA: f32 = 100.0;
pub const MAX_MANA: f32 = 100.0;
const SPRINT_COST: f32 = 12.0;
const DODGE_COST: f32 = 18.0;
const DODGE_IFRAMES: f32 = 0.3;
const RESPAWN_SECS: f32 = 4.0;
const ARROW_GRAVITY: f64 = 9.8;
const SUBSTEPS: usize = 4;
/// Blocking this soon before a melee hit lands turns it into a parry.
pub const PARRY_WINDOW: f32 = 0.22;
const MELEE_HEAD: f32 = 1.5;
const ARROW_HEAD: f32 = 2.0;
const STAGGER_BONUS: f32 = 1.5;
/// Skill practice per point of damage dealt (or blocked, or healed).
const PRACTICE: f32 = 0.25;
/// Practice for landing a spell that does no damage, like Fear.
const SPELL_PRACTICE: f32 = 6.0;
const PLAYER_BOXES: [Hitbox; 4] = [
    Hitbox { center: Vec3::new(0.0, 1.65, 0.0), radius: 0.17, head: true },
    Hitbox { center: Vec3::new(0.0, 1.28, 0.0), radius: 0.3, head: false },
    Hitbox { center: Vec3::new(0.0, 0.85, 0.0), radius: 0.3, head: false },
    Hitbox { center: Vec3::new(0.0, 0.35, 0.0), radius: 0.28, head: false },
];

pub fn level_factor(attacker: u32, defender: u32) -> f32 {
    (1.0 + 0.1 * (attacker as f32 - defender as f32)).clamp(0.55, 1.6)
}

pub fn armor_factor(armor: f32) -> f32 {
    1.0 - armor / (armor + 80.0)
}

pub fn xp_next(level: u32) -> u32 {
    let l = level.saturating_sub(1);
    80 + 60 * l + 10 * l * l
}

pub fn kill_xp(base: u32, enemy: u32, player: u32) -> u32 {
    let f = (1.0 + 0.2 * (enemy as f32 - player as f32)).clamp(0.25, 2.0);
    (base as f32 * f).round() as u32
}

#[derive(Default, Clone, Copy)]
pub(crate) struct HandState {
    pub held: bool,
    pub pressed: bool,
    pub released: bool,
    pub cooldown: f32,
    pub melee: Melee,
    pub draw: f32,
}

pub(crate) struct Fighter {
    pub client: ClientId,
    pub health: f32,
    pub stamina: f32,
    pub mana: f32,
    pub loadouts: Loadouts,
    pub active: usize,
    pub hands: [HandState; 2],
    pub yaw: f32,
    pub pitch: f32,
    pub sprint: bool,
    pub rest: f32,
    pub hurt: f32,
    pub dead: Option<f32>,
    pub level: u32,
    pub xp: u32,
    /// Pack slots; see `pack`.
    pub bag: crate::pack::Bag,
    pub worn: Worn,
    pub attr: Attributes,
    pub skills: Skills,
    /// Skills that went up since the host last told the client.
    pub skill_ups: Vec<(Skill, u8)>,
    /// Race id and standing height in meters, from character creation.
    pub race: String,
    pub height: f32,
    /// Seconds the block has been held, for parry timing.
    pub blocking_for: f32,
    pub guard_broken: f32,
    pub dodge: f32,
    /// Ticks between the host's present and what this client sees, used to rewind targets.
    pub view_lag: f64,
    pub vel: DVec3,
    /// Crouched: slower, lower and much harder to notice (see the Sneak skill).
    pub crouch: bool,
    /// Armor from a ward, and the seconds it has left.
    pub ward: f32,
    pub ward_left: f32,
    /// The animal form you are in (Druidry), if any.
    pub form: Option<net::Form>,
    /// What you ride: its entity, kind and network id.
    pub mount: Option<(Entity, CreatureKind)>,
    pub mount_id: u64,
}

/// How much a person of a race (its id, "dwarf") weighs at a height, in kilograms: a man of 1.8 m 80 kg, heavier
/// for broad dwarves and orcs, lighter for goblins and slim elves.
pub fn person_weight(race: &str, height: f32) -> f32 {
    let width = net::Race::ALL.iter().find(|r| r.name().eq_ignore_ascii_case(race)).map_or(1.0, |r| r.build().1);
    80.0 * (height / 1.8) * width * width
}

pub fn aim(yaw: f32, pitch: f32) -> DVec3 {
    let (sy, cy) = (yaw as f64).sin_cos();
    let (sp, cp) = (pitch as f64).sin_cos();
    DVec3::new(cp * sy, sp, -cp * cy)
}

pub(crate) struct HitResult {
    pub dealt: f32,
    pub blocked: bool,
    pub parried: bool,
    pub killed: bool,
}

impl Fighter {
    pub fn new(client: ClientId) -> Self {
        Self {
            client,
            health: MAX_HEALTH,
            stamina: MAX_STAMINA,
            mana: MAX_MANA,
            loadouts: items::starting_loadouts(),
            active: 0,
            hands: Default::default(),
            yaw: 0.0,
            pitch: 0.0,
            sprint: false,
            rest: 0.0,
            hurt: 0.0,
            dead: None,
            level: 1,
            xp: 0,
            bag: crate::pack::starting_bag(&items::starting_loadouts()),
            worn: items::starting_worn(),
            attr: Attributes::default(),
            skills: Skills::default(),
            skill_ups: Vec::new(),
            race: "human".into(),
            height: crate::physics::HEIGHT as f32,
            blocking_for: 0.0,
            guard_broken: 0.0,
            dodge: 0.0,
            view_lag: 2.0,
            vel: DVec3::ZERO,
            crouch: false,
            ward: 0.0,
            ward_left: 0.0,
            form: None,
            mount: None,
            mount_id: 0,
        }
    }

    /// Weight in kilograms, for how far blows throw you.
    pub fn weight(&self) -> f32 {
        match self.form {
            Some(f) => crate::forms::shape(f).weight,
            None => person_weight(&self.race, self.height),
        }
    }

    /// How tall the body is: your own height, or the animal's.
    pub fn body_height(&self) -> f64 {
        match self.form {
            Some(f) => crate::forms::shape(f).height,
            None => self.height as f64,
        }
    }

    pub fn max_health(&self) -> f32 {
        (self.attr.health + 12.0 * (self.level - 1) as f32) * self.form.map_or(1.0, |f| crate::forms::shape(f).health)
    }

    /// Landing speeds (m/s) that start to hurt and that kill, for your shape: about a 3 m and a 16 m drop for a
    /// person (gravity here is 28 m/s^2); a wolf lands lighter, a bear harder; a flying bird's crash counts its
    /// whole airspeed.
    pub fn fall_limits(&self) -> (f32, f32) {
        if self.mount.is_some() {
            // The horse takes the landing.
            return (14.5, 31.0);
        }
        match self.form {
            None => (13.5, 30.0),
            Some(net::Form::Wolf) => (15.0, 32.0),
            Some(net::Form::Bear) => (12.5, 28.0),
            Some(net::Form::Bird) => (crate::flight::LAND_SPEED, 36.0),
        }
    }

    /// Fall damage for landing at `speed`: nothing up to the safe speed, then rising steeply to all your health at
    /// the deadly one. Armor does not help. Returns the damage.
    pub fn fall(&mut self, speed: f32) -> f32 {
        let (safe, deadly) = self.fall_limits();
        if self.dead.is_some() || speed <= safe {
            return 0.0;
        }
        let share = ((speed - safe) / (deadly - safe)).powf(1.4);
        let hurt = (share * self.max_health()).min(self.health);
        self.health -= hurt;
        self.hurt = 0.4;
        if self.health <= 0.0 {
            self.health = 0.0;
            self.dead = Some(0.0);
            self.form = None;
        }
        hurt
    }

    /// Takes an animal's form, or (None) your own again. Health keeps its share of the maximum; the hands let go.
    pub fn shift(&mut self, form: Option<net::Form>) {
        if form == self.form {
            return;
        }
        let share = (self.health / self.max_health()).clamp(0.0, 1.0);
        self.form = form;
        self.health = share * self.max_health();
        self.hands = Default::default();
    }

    /// Snapshot state for others to draw you by: your form, and whether you are striking; a bird also shows
    /// whether it is in the air (`FLAG_DRAW`) and beating its wings (`FLAG_DASH`).
    pub fn flags(&self, pos: DVec3, map: &worldgen::WorldMap) -> u16 {
        let mut s = net::form_flags(self.form) | net::mount_flags(self.mount.map(|m| m.1));
        if self.dead.is_some() {
            s |= net::FLAG_DEAD;
        }
        if self.hands.iter().any(|h| h.melee.busy()) {
            s |= net::FLAG_ATTACK;
        }
        if self.hurt > 0.2 {
            s |= net::FLAG_HURT;
        }
        if self.form == Some(net::Form::Bird) {
            let ground = if map.in_bounds(pos.x, pos.z) { map.height_at(pos.x, pos.z) as f64 } else { 0.0 };
            let water = if map.in_bounds(pos.x, pos.z) { map.water_at(pos.x, pos.z).map_or(f64::MIN, |w| w as f64) } else { f64::MIN };
            if pos.y > ground.max(water) + 0.8 {
                s |= net::FLAG_DRAW;
                if self.sprint {
                    s |= net::FLAG_DASH;
                }
            }
        }
        s
    }

    pub fn max_stamina(&self) -> f32 {
        self.attr.stamina + 6.0 * (self.level - 1) as f32
    }

    pub fn max_mana(&self) -> f32 {
        self.attr.magic + 6.0 * (self.level - 1) as f32
    }

    /// Kilograms carried: everything in the pack and everything worn.
    pub fn load(&self) -> f32 {
        self.bag.iter().chain(self.worn.iter()).flatten().filter_map(|&i| items::get(i)).map(|d| d.weight).sum()
    }

    /// How much can be carried: the attribute, and 4 kg more for every level.
    pub fn capacity(&self) -> f32 {
        self.attr.carry + 4.0 * (self.level - 1) as f32
    }

    /// Carrying more than you can: no sprinting (and the client walks you at half speed).
    pub fn encumbered(&self) -> bool {
        self.load() > self.capacity()
    }

    /// Whether this character's skills and level allow using the item.
    pub fn can_use(&self, def: &ItemDef) -> bool {
        stats::can_use(def, &self.skills, self.level)
    }

    /// Practice with a skill; remembers level ups so the client can be told.
    pub fn train(&mut self, skill: Option<Skill>, points: f32) {
        if let Some(s) = skill
            && let Some(level) = self.skills.train(s, points)
        {
            self.skill_ups.push((s, level));
        }
    }

    pub fn armor(&self) -> f32 {
        items::armor_rating(&self.worn) + self.ward + self.form.map_or(0.0, |f| crate::forms::shape(f).armor)
    }

    /// What a hand holds: from the active weapon set, or in an animal's form its claws or teeth.
    fn item(&self, hand: usize) -> Option<&'static ItemDef> {
        match self.form {
            Some(f) => crate::forms::shape(f).weapon.and_then(items::find).and_then(items::get),
            None => self.loadouts[self.active][hand].and_then(items::get),
        }
    }

    /// Damage multiplier kept when blocking, if blocking right now.
    fn block(&self) -> Option<f32> {
        if !self.hands[LEFT].held || self.dead.is_some() || self.guard_broken > 0.0 || self.hands[RIGHT].melee.busy() {
            return None;
        }
        match (self.item(LEFT), self.item(RIGHT)) {
            (Some(d), _) => match d.kind {
                ItemKind::Shield { .. } => d.block().map(|b| 1.0 - b),
                _ => None,
            },
            (None, Some(r)) if matches!(r.kind, ItemKind::Melee { .. }) => Some(if r.hands == Hands::Two { 0.35 } else { 0.5 }),
            _ => None,
        }
    }

    pub fn status(&self) -> PlayerStatus {
        PlayerStatus {
            health: self.health,
            max_health: self.max_health(),
            stamina: self.stamina,
            max_stamina: self.max_stamina(),
            mana: self.mana,
            max_mana: self.max_mana(),
            active: self.active as u8,
            loadouts: self.loadouts,
            dead: self.dead.is_some(),
            hurt: self.hurt,
            level: self.level,
            xp: self.xp,
            xp_next: xp_next(self.level),
            armor: self.armor(),
            bag: self.bag.clone(),
            worn: self.worn,
            health_regen: self.attr.health_regen,
            stamina_regen: self.attr.stamina_regen,
            mana_regen: self.attr.magic_regen,
            skills: self.skills.levels(),
            skill_progress: self.skills.progresses(),
            seen: false,
            ward: self.ward,
            ward_left: self.ward_left,
            form: self.form,
            mount: self.mount.map(|(_, kind)| (self.mount_id, kind)),
            load: self.load(),
            capacity: self.capacity(),
        }
    }

    pub fn press(&mut self, hand: usize, down: bool) {
        if self.mount.is_some() {
            // Both hands are on the reins.
            return;
        }
        let h = &mut self.hands[hand.min(1)];
        if down && !h.held {
            h.pressed = true;
        }
        if !down && h.held {
            h.released = true;
        }
        h.held = down;
    }

    pub fn select(&mut self, slot: usize) {
        if slot < items::SLOTS && slot != self.active {
            self.active = slot;
            self.hands = Default::default();
        }
    }

    pub fn owns(&self, id: ItemId) -> bool {
        crate::pack::owns(&self.bag, &self.worn, id)
    }

    /// Applies a drag and drop in the inventory; see `pack::Gear::apply`.
    pub fn move_item(&mut self, from: net::Place, to: Option<net::Place>) {
        let (skills, level) = (&self.skills, self.level);
        let can_use = |d: &items::ItemDef| stats::can_use(d, skills, level);
        let changed = crate::pack::Gear { bag: &mut self.bag, worn: &mut self.worn, loadouts: &mut self.loadouts }.apply(from, to, can_use);
        if changed {
            self.hands = Default::default();
        }
    }

    pub fn dodge(&mut self) {
        if self.dead.is_none() && self.stamina >= DODGE_COST {
            self.stamina -= DODGE_COST;
            self.dodge = DODGE_IFRAMES;
            self.rest = 0.8;
        }
    }

    /// Applies incoming damage from a direction. `raw` is before armor.
    pub fn take_hit(&mut self, raw: f32, from: DVec3, at: DVec3, melee: bool) -> HitResult {
        let mut out = HitResult { dealt: 0.0, blocked: false, parried: false, killed: false };
        if self.dead.is_some() {
            return out;
        }
        let mut amount = raw * armor_factor(self.armor());
        if let Some(keep) = self.block() {
            let facing = aim(self.yaw, 0.0);
            let to = (from - at).with_y(0.0).normalize_or_zero();
            if facing.dot(to) > 0.2 {
                if melee && self.blocking_for < PARRY_WINDOW {
                    out.parried = true;
                    return out;
                }
                let blocked = amount * (1.0 - keep);
                let cost = blocked * 0.6;
                out.blocked = true;
                let guard = self.item(LEFT).or(self.item(RIGHT)).and_then(|d| d.skill);
                self.train(guard, blocked * PRACTICE);
                if self.stamina >= cost {
                    self.stamina -= cost;
                    amount -= blocked;
                } else {
                    amount -= blocked * (self.stamina / cost);
                    self.stamina = 0.0;
                    self.guard_broken = 1.2;
                }
                self.rest = 1.0;
            }
        }
        self.health -= amount;
        self.hurt = if out.blocked { 0.15 } else { 0.4 };
        out.dealt = amount;
        if self.health <= 0.0 {
            self.health = 0.0;
            self.dead = Some(0.0);
            self.form = None;
            out.killed = true;
        }
        out
    }

    /// Adds experience, returns the new level if it went up.
    pub fn gain_xp(&mut self, amount: u32) -> Option<u32> {
        self.xp += amount;
        let mut up = None;
        while self.xp >= xp_next(self.level) {
            self.xp -= xp_next(self.level);
            self.level += 1;
            up = Some(self.level);
        }
        if up.is_some() {
            self.health = self.max_health();
            self.stamina = self.max_stamina();
            self.mana = self.max_mana();
        }
        up
    }
}

pub(crate) struct Projectile {
    pub kind: ProjectileKind,
    pub vel: DVec3,
    /// Seconds of fear for Fear spells.
    pub damage: f32,
    pub skill: Option<Skill>,
    pub owner: Entity,
    pub level: u32,
    pub hostile: bool,
    pub life: f32,
    pub stuck: bool,
}

pub(crate) struct Shot {
    pub kind: ProjectileKind,
    pub from: DVec3,
    pub vel: DVec3,
    pub damage: f32,
    pub owner: Entity,
    pub level: u32,
    pub hostile: bool,
    pub skill: Option<Skill>,
}

/// Whether a projectile drops as it flies: arrows, bolts, darts and stones.
fn falls(kind: ProjectileKind) -> bool {
    physical(kind) || kind == ProjectileKind::Stone
}

/// Fireballs and meteors burst where they hit, rather than hurting only what they hit.
fn bursts(kind: ProjectileKind) -> Option<(BurstKind, f32)> {
    match kind {
        ProjectileKind::Fireball => Some((BurstKind::Fire, Spell::Fireball.burst())),
        ProjectileKind::Meteor => Some((BurstKind::Meteor, Spell::Meteor.burst())),
        ProjectileKind::Wind => Some((BurstKind::Wind, Spell::Wind.burst())),
        _ => None,
    }
}

/// Arrows, bolts and darts fall and stick in things; spells do not.
fn physical(kind: ProjectileKind) -> bool {
    matches!(kind, ProjectileKind::Arrow | ProjectileKind::Bolt | ProjectileKind::Dart)
}

struct Swing {
    skill: Option<Skill>,
    attacker: Entity,
    eye: DVec3,
    fwd: DVec3,
    damage: f32,
    reach: f64,
    finisher: bool,
    lag: f64,
}

fn facing(dir: DVec3) -> Quat {
    Quat::from_rotation_y(dir.x.atan2(dir.z) as f32)
}

/// Distance along a ray to a sphere, if the ray passes within `r`.
fn ray_sphere(origin: DVec3, dir: DVec3, center: DVec3, r: f64) -> Option<f64> {
    let oc = center - origin;
    let along = oc.dot(dir);
    if along < 0.0 {
        return None;
    }
    let d2 = oc.length_squared() - along * along;
    (d2 <= r * r).then(|| along - (r * r - d2).sqrt())
}

/// A creature's hitboxes in the world, scaled to its size.
pub(crate) fn world_boxes(kind: CreatureKind, pos: DVec3, rot: Quat) -> impl Iterator<Item = (DVec3, f64, bool)> {
    let s = kind.scale();
    kind.hitboxes().iter().map(move |b| (pos + (rot * (b.center * s)).as_dvec3(), (b.radius * s) as f64, b.head))
}

pub(crate) struct HitInfo {
    pub damage: f32,
    pub skill: Option<Skill>,
    /// Seconds the target flees.
    pub fear: f32,
    pub head: bool,
    pub finisher: bool,
    pub slow: bool,
    pub from: DVec3,
}

impl Sim {
    pub(crate) fn step_combat(&mut self, dt: f32) {
        self.step_fighters(dt);
        self.step_creatures(dt);
        self.step_projectiles(dt);
        let ups: Vec<(ClientId, Skill, u8)> =
            self.world.query_mut::<&mut Fighter>().into_iter().flat_map(|f| f.skill_ups.drain(..).map(|(s, l)| (f.client, s, l)).collect::<Vec<_>>()).collect();
        for (client, skill, level) in ups {
            self.outbox.push((client, ServerMsg::Event(GameEvent::SkillUp { skill: skill.index() as u8, level })));
        }
        let mut due = Vec::new();
        let players: Vec<DVec3> = self.world.query_mut::<(&Transform, &Fighter)>().into_iter().map(|(t, _)| t.pos).collect();
        self.respawns.retain_mut(|r| {
            r.0 -= dt;
            if r.0 <= 0.0 && r.1.group.is_some_and(|g| g.is_lair()) && players.iter().any(|p| p.distance(r.1.pos) < 140.0) {
                r.0 = 20.0;
            }
            if r.0 <= 0.0 {
                due.push(r.1);
            }
            r.0 > 0.0
        });
        for spawn in due {
            if let Some(crate::ai::Group::Camp(c)) = spawn.group {
                self.camp_returns(c);
            }
            self.spawn_creature(spawn);
        }
        self.record_history();
    }

    fn record_history(&mut self) {
        let frame: Vec<(Entity, DVec3, Quat)> = self.world.query_mut::<(Entity, &Transform, &Creature)>().into_iter().map(|(e, t, _)| (e, t.pos, t.rot)).collect();
        self.history.push_back((self.tick, frame));
        while self.history.len() > 24 {
            self.history.pop_front();
        }
    }

    /// Where a creature was `lag` ticks ago.
    fn rewound(&self, e: Entity, lag: f64) -> Option<(DVec3, Quat)> {
        let target = self.tick as f64 - lag.clamp(0.0, 20.0);
        let find = |tick: u64| self.history.iter().find(|h| h.0 == tick).and_then(|h| h.1.iter().find(|x| x.0 == e)).map(|x| (x.1, x.2));
        let (a, b) = (target.floor() as u64, target.ceil() as u64);
        match (find(a), find(b)) {
            (Some(pa), Some(pb)) => {
                let t = target - target.floor();
                Some((pa.0.lerp(pb.0, t), pa.1.slerp(pb.1, t as f32)))
            }
            (Some(p), None) | (None, Some(p)) => Some(p),
            _ => None,
        }
    }

    fn step_fighters(&mut self, dt: f32) {
        let mut swings: Vec<Swing> = Vec::new();
        let mut shots: Vec<Shot> = Vec::new();
        // Fire Casts burning this tick: (caster, eye, aim, damage, skill); Meteors called: and the caster's level.
        let mut flames: Vec<(Entity, DVec3, DVec3, f32, Option<Skill>)> = Vec::new();
        let mut meteors: Vec<(Entity, DVec3, DVec3, f32, Option<Skill>, u32)> = Vec::new();
        let mut graces: Vec<GraceCast> = Vec::new();
        let mut shifts: Vec<(Entity, Option<net::Form>, Option<Skill>)> = Vec::new();
        let mut respawned: Vec<(ClientId, Entity)> = Vec::new();

        for (e, t, f) in self.world.query_mut::<(Entity, &Transform, &mut Fighter)>() {
            f.hurt = (f.hurt - dt).max(0.0);
            f.dodge = (f.dodge - dt).max(0.0);
            f.guard_broken = (f.guard_broken - dt).max(0.0);
            if let Some(timer) = &mut f.dead {
                *timer += dt;
                if *timer > RESPAWN_SECS {
                    respawned.push((f.client, e));
                }
                continue;
            }
            f.blocking_for = if f.hands[LEFT].held { f.blocking_for + dt } else { 0.0 };
            f.rest = (f.rest - dt).max(0.0);
            let (max_s, max_m, max_h) = (f.max_stamina(), f.max_mana(), f.max_health());
            if f.sprint && f.stamina > 0.0 {
                f.stamina = (f.stamina - SPRINT_COST * dt).max(0.0);
                f.rest = 0.6;
            } else if f.rest <= 0.0 {
                f.stamina = (f.stamina + f.attr.stamina_regen * dt).min(max_s);
            }
            f.mana = (f.mana + f.attr.magic_regen * dt).min(max_m);
            f.ward_left = (f.ward_left - dt).max(0.0);
            if f.ward_left <= 0.0 {
                f.ward = 0.0;
            }
            f.health = (f.health + f.attr.health_regen * dt).min(max_h);

            let eye = t.pos + DVec3::Y * (f.body_height() * crate::physics::EYE_RATIO);
            let fwd = aim(f.yaw, f.pitch);
            for hand in [LEFT, RIGHT] {
                let item = f.item(hand);
                let mut h = f.hands[hand];
                h.cooldown = (h.cooldown - dt).max(0.0);
                if let Some(def) = item {
                    let power = f.skills.damage(def.skill);
                    match def.kind {
                        ItemKind::Melee { reach, swing, stamina, .. } => {
                            if h.pressed && h.melee.press() && f.stamina >= stamina * 0.5 {
                                h.melee.begin(swing);
                                f.stamina = (f.stamina - stamina).max(0.0);
                                f.rest = 1.0;
                            }
                            let tick = h.melee.update(dt);
                            if let Some(step) = tick.hit {
                                swings.push(Swing {
                                    skill: def.skill,
                                    attacker: e,
                                    eye,
                                    fwd,
                                    damage: def.damage() * step_damage(step) * power,
                                    reach: reach as f64,
                                    finisher: step == 2,
                                    lag: f.view_lag,
                                });
                            }
                            if tick.next {
                                if f.stamina >= stamina * 0.5 {
                                    h.melee.begin(swing);
                                    f.stamina = (f.stamina - stamina).max(0.0);
                                    f.rest = 1.0;
                                } else {
                                    h.melee.cancel();
                                }
                            }
                        }
                        ItemKind::Bow { speed, draw, .. } => {
                            if h.held {
                                h.draw = (h.draw + dt).min(draw);
                            }
                            if h.released {
                                let power_draw = (h.draw / draw).clamp(0.0, 1.0);
                                if power_draw > 0.25 {
                                    let vel = fwd * (speed * (0.35 + 0.65 * power_draw)) as f64;
                                    shots.push(Shot {
                                        kind: ProjectileKind::Arrow,
                                        from: eye + fwd * 0.5,
                                        vel,
                                        damage: def.damage() * power_draw * power,
                                        owner: e,
                                        level: f.level,
                                        hostile: false,
                                        skill: def.skill,
                                    });
                                }
                                h.draw = 0.0;
                            }
                        }
                        ItemKind::Shooter { speed, reload, missile, .. } => {
                            // Loads by itself; fires at full power once loaded.
                            h.draw = (h.draw + dt).min(reload);
                            if h.pressed && h.draw >= reload {
                                let kind = match missile {
                                    Missile::Bolt => ProjectileKind::Bolt,
                                    Missile::Dart => ProjectileKind::Dart,
                                };
                                shots.push(Shot { kind, from: eye + fwd * 0.5, vel: fwd * speed as f64, damage: def.damage() * power, owner: e, level: f.level, hostile: false, skill: def.skill });
                                h.draw = 0.0;
                            }
                        }
                        ItemKind::Spell { spell, mana, cooldown, .. } => match spell {
                            Spell::BearForm | Spell::WolfForm | Spell::BirdForm => {
                                if h.pressed && h.cooldown <= 0.0 && f.mana >= mana {
                                    f.mana -= mana;
                                    h.cooldown = cooldown;
                                    shifts.push((e, spell.form(), def.skill));
                                }
                            }
                            Spell::HealOther => {
                                // Poured into whoever is aimed at while held, in pulses.
                                if h.held && f.mana > 0.0 {
                                    f.mana = (f.mana - mana * dt).max(0.0);
                                    h.draw += dt;
                                    while h.draw >= FIRE_PULSE {
                                        h.draw -= FIRE_PULSE;
                                        graces.push(GraceCast { caster: e, eye, fwd, spell, power: def.damage() * power * FIRE_PULSE, skill: def.skill, mana: 0.0 });
                                    }
                                } else {
                                    h.draw = 0.0;
                                }
                            }
                            Spell::HealCircle | Spell::Ward | Spell::WardOther | Spell::WardCircle => {
                                if h.pressed && h.cooldown <= 0.0 && f.mana >= mana {
                                    f.mana -= mana;
                                    h.cooldown = cooldown;
                                    graces.push(GraceCast { caster: e, eye, fwd, spell, power: def.damage() * power, skill: def.skill, mana });
                                }
                            }
                            Spell::Wind => {
                                if h.held && h.cooldown <= 0.0 && f.mana >= mana {
                                    f.mana -= mana;
                                    h.cooldown = cooldown;
                                    shots.push(Shot { kind: ProjectileKind::Wind, from: eye + fwd * 0.6, vel: fwd * 26.0, damage: def.damage() * power, owner: e, level: f.level, hostile: false, skill: def.skill });
                                }
                            }
                            Spell::Heal => {
                                if h.held && f.mana > 0.0 && f.health < max_h {
                                    f.mana = (f.mana - mana * dt).max(0.0);
                                    let healed = (def.damage() * power * dt).min(max_h - f.health);
                                    f.health += healed;
                                    f.train(def.skill, healed * PRACTICE);
                                }
                            }
                            Spell::FireCast => {
                                // A jet of flame while held, paid by the second; the damage lands in pulses.
                                if h.held && f.mana > 0.0 {
                                    f.mana = (f.mana - mana * dt).max(0.0);
                                    h.draw += dt;
                                    while h.draw >= FIRE_PULSE {
                                        h.draw -= FIRE_PULSE;
                                        flames.push((e, eye, fwd, def.damage() * power * FIRE_PULSE, def.skill));
                                    }
                                } else {
                                    h.draw = 0.0;
                                }
                            }
                            Spell::Meteor => {
                                // Aimed at the ground while held, called down when let go.
                                if h.released && h.cooldown <= 0.0 && f.mana >= mana {
                                    f.mana -= mana;
                                    h.cooldown = cooldown;
                                    meteors.push((e, eye, fwd, def.damage() * power, def.skill, f.level));
                                }
                            }
                            Spell::Fireball | Spell::IceCone | Spell::Fear | Spell::Stones => {
                                if h.held && h.cooldown <= 0.0 && f.mana >= mana {
                                    f.mana -= mana;
                                    h.cooldown = cooldown;
                                    let shot = |kind, dir: DVec3, speed: f64, damage: f32| Shot { kind, from: eye + fwd * 0.6, vel: dir * speed, damage, owner: e, level: f.level, hostile: false, skill: def.skill };
                                    match spell {
                                        Spell::Stones => {
                                            // A spray in a tight cone: a spiral of directions, so it spreads evenly.
                                            let right = DVec3::new(-fwd.z, 0.0, fwd.x).normalize_or(DVec3::X);
                                            let up = right.cross(fwd);
                                            for k in 0..items::STONES {
                                                let a = k as f64 * 2.4;
                                                let r = 0.075 * ((k as f64 + 0.5) / items::STONES as f64).sqrt();
                                                let dir = (fwd + right * a.cos() * r + up * a.sin() * r).normalize();
                                                shots.push(shot(ProjectileKind::Stone, dir, 50.0, def.damage() * power / items::STONES as f32));
                                            }
                                        }
                                        Spell::Fireball => shots.push(shot(ProjectileKind::Fireball, fwd, 30.0, def.damage() * power)),
                                        Spell::IceCone => shots.push(shot(ProjectileKind::IceCone, fwd, 34.0, def.damage() * power)),
                                        _ => shots.push(shot(ProjectileKind::Fear, fwd, 30.0, def.damage() * power)),
                                    }
                                }
                            }
                        },
                        ItemKind::Shield { .. } | ItemKind::Armor { .. } => {}
                    }
                }
                h.pressed = false;
                h.released = false;
                f.hands[hand] = h;
            }
        }

        for s in swings {
            self.resolve_swing(s);
        }
        for s in shots {
            self.spawn_shot(s);
        }
        for (attacker, eye, fwd, damage, skill) in flames {
            self.fire_cast(attacker, eye, fwd, damage, skill);
        }
        for (owner, eye, fwd, damage, skill, level) in meteors {
            self.call_meteor(owner, eye, fwd, damage, skill, level);
        }
        for g in graces {
            self.grace(g);
        }
        for (e, form, skill) in shifts {
            if let Ok(mut f) = self.world.get::<&mut Fighter>(e) {
                f.shift(form);
                f.train(skill, SPELL_PRACTICE);
            }
        }

        for (client, e) in respawned {
            let spawn = self.spawn;
            if let Ok((t, f)) = self.world.query_one_mut::<(&mut Transform, &mut Fighter)>(e) {
                let keep = Fighter {
                    loadouts: f.loadouts,
                    active: f.active,
                    level: f.level,
                    xp: f.xp,
                    bag: std::mem::take(&mut f.bag),
                    worn: f.worn,
                    attr: f.attr,
                    skills: std::mem::take(&mut f.skills),
                    race: std::mem::take(&mut f.race),
                    height: f.height,
                    ..Fighter::new(client)
                };
                *f = keep;
                f.health = f.max_health();
                f.stamina = f.max_stamina();
                f.mana = f.max_mana();
                t.pos = spawn;
            }
            self.outbox.push((client, ServerMsg::Teleport(spawn)));
        }
    }

    pub(crate) fn spawn_shot(&mut self, s: Shot) {
        let e = self.spawn_entity(EntityKind::Projectile(s.kind), s.from, facing(s.vel));
        let _ = self.world.insert_one(
            e,
            Projectile { kind: s.kind, vel: s.vel, damage: s.damage, skill: s.skill, owner: s.owner, level: s.level, hostile: s.hostile, life: 0.0, stuck: false },
        );
    }

    /// Traces the blade as a fan of rays from the eye. Only the center ray can land a head hit,
    /// so precise aim is rewarded while near misses still connect with the body.
    fn resolve_swing(&mut self, s: Swing) {
        let targets: Vec<(Entity, CreatureKind)> =
            self.world.query_mut::<(Entity, &Creature)>().into_iter().filter(|(_, c)| c.dead.is_none() && !c.spawn.ally).map(|(e, c)| (e, c.kind)).collect();
        let right = DVec3::new(-s.fwd.z, 0.0, s.fwd.x).normalize_or_zero();
        let up = right.cross(s.fwd);
        let mut rays = vec![(s.fwd, 0.06, true)];
        for (a, b) in [(0.1, 0.0), (-0.1, 0.0), (0.2, 0.0), (-0.2, 0.0), (0.0, 0.1), (0.0, -0.12), (0.3, -0.05), (-0.3, -0.05)] {
            rays.push(((s.fwd + right * a + up * b).normalize(), 0.1, false));
        }
        let mut best: Option<(f64, Entity, bool, DVec3)> = None;
        for (dir, pad, precise) in rays {
            for &(e, kind) in &targets {
                let Some((pos, rot)) = self.rewound(e, s.lag).or_else(|| self.world.get::<&Transform>(e).ok().map(|t| (t.pos, t.rot))) else { continue };
                if pos.distance(s.eye) > s.reach + 1.0 + kind.extent() {
                    continue;
                }
                for (center, r, head) in world_boxes(kind, pos, rot) {
                    if let Some(d) = ray_sphere(s.eye, dir, center, r + pad)
                        && d <= s.reach
                        && best.is_none_or(|b| d < b.0 - 0.05 || (precise && !b.2 && head && d < b.0 + 0.3))
                    {
                        best = Some((d, e, head && precise, s.eye + dir * d));
                    }
                }
            }
            if precise && best.is_some() {
                break;
            }
        }
        let Some((dist, target, head, point)) = best else { return };
        if self.colliders.trace(&self.map, s.eye, point, 0.25).is_some_and(|t| t * dist < dist - 0.15) {
            return;
        }
        let info = HitInfo { damage: s.damage, skill: s.skill, fear: 0.0, head, finisher: s.finisher, slow: false, from: s.eye };
        self.hit_creature(target, info, s.attacker, MELEE_HEAD);
    }

    /// Applies a player's hit to a creature and reports it back to the attacker.
    pub(crate) fn hit_creature(&mut self, target: Entity, hit: HitInfo, attacker: Entity, head_mult: f32) {
        let Some((client, level, crouch, sneak)) = self.world.get::<&Fighter>(attacker).ok().map(|f| (f.client, f.level, f.crouch, f.skills.level(Skill::Sneak))) else { return };
        let target_id = self.world.get::<&NetId>(target).map(|n| n.0).unwrap_or(0);
        let Ok((t, c)) = self.world.query_one_mut::<(&mut Transform, &mut Creature)>(target) else { return };
        if c.dead.is_some() {
            return;
        }
        let stats = c.stats();
        let mut dmg = hit.damage * level_factor(level, stats.level) * armor_factor(stats.armor);
        if hit.head {
            dmg *= head_mult;
        }
        let staggered = c.staggered();
        if staggered {
            dmg *= STAGGER_BONUS;
        }
        // A sneak attack: crouched, on a creature that has not noticed you. Better with the Sneak skill.
        let sneak_attack = crouch && c.target.is_none();
        if sneak_attack {
            dmg *= 2.0 + 0.5 * sneak as f32 / 100.0;
        }
        let to_attacker = (hit.from - t.pos).with_y(0.0).normalize_or_zero();
        let blocked = c.guarding && !hit.head && c.facing().dot(to_attacker) > 0.3;
        if blocked {
            dmg *= 0.15;
        }
        let poise = dmg * if hit.head { 1.5 } else { 1.0 } * if hit.finisher { 2.0 } else { 1.0 } * if blocked { 0.5 } else { 1.0 };
        let killed = c.damage(dmg, poise, hit.slow);
        if hit.fear > 0.0 && !killed {
            c.feared = c.feared.max(hit.fear);
        }
        c.target = Some(attacker);
        c.awake = true;
        c.push = -to_attacker * if hit.finisher { 2.5 } else { 1.2 };
        let stagger = !staggered && c.staggered();
        let (xp, enemy_level) = (stats.xp, stats.level);
        let at = t.pos;
        self.alert(at, attacker);
        if let Ok(mut f) = self.world.get::<&mut Fighter>(attacker) {
            f.train(hit.skill, if hit.fear > 0.0 { SPELL_PRACTICE } else { dmg * PRACTICE });
            if sneak_attack {
                f.train(Some(Skill::Sneak), SNEAK_ATTACK_PRACTICE);
            }
        }
        self.outbox.push((client, ServerMsg::Event(GameEvent::Hit { target: target_id, damage: dmg, head: hit.head, kill: killed, blocked, stagger, sneak: sneak_attack })));
        if killed && xp > 0 {
            self.reward(attacker, kill_xp(xp, enemy_level, level));
        }
    }

    pub(crate) fn reward(&mut self, player: Entity, xp: u32) {
        let Ok(mut f) = self.world.get::<&mut Fighter>(player) else { return };
        let client = f.client;
        let up = f.gain_xp(xp);
        drop(f);
        self.outbox.push((client, ServerMsg::Event(GameEvent::Xp { amount: xp })));
        if let Some(level) = up {
            self.outbox.push((client, ServerMsg::Event(GameEvent::LevelUp { level })));
        }
    }

    /// A creature's attack lands on a player, unless blocked, parried or dodged.
    pub(crate) fn hit_player(&mut self, target: Entity, raw: f32, attacker: Entity, from: DVec3, melee: bool, heavy: bool) {
        let attacker_id = self.world.get::<&NetId>(attacker).map(|n| n.0).unwrap_or(0);
        let Ok((t, f)) = self.world.query_one_mut::<(&Transform, &mut Fighter)>(target) else { return };
        if melee && f.dodge > 0.0 {
            return;
        }
        let at = t.pos;
        let client = f.client;
        let r = f.take_hit(raw, from, at, melee);
        if r.parried {
            self.outbox.push((client, ServerMsg::Event(GameEvent::Parry { attacker: attacker_id })));
            if let Ok(c) = self.world.query_one_mut::<&mut Creature>(attacker) {
                c.parried();
            }
            return;
        }
        self.outbox.push((client, ServerMsg::Event(GameEvent::Hurt { damage: r.dealt, blocked: r.blocked })));
        if melee {
            let dir = (at - from).with_y(0.0).normalize_or_zero().as_vec3();
            // Light people are thrown further, heavy ones hardly.
            let force = if heavy { 7.0 } else if r.blocked { 2.0 } else { 3.0 } * (80.0 / f.weight()).clamp(0.5, 1.8);
            self.outbox.push((client, ServerMsg::Impulse(dir * force + Vec3::Y * if heavy { 3.0 } else { 0.0 })));
        }
    }

    fn step_projectiles(&mut self, dt: f32) {
        let creatures: Vec<(Entity, DVec3, Quat, CreatureKind)> = self
            .world
            .query_mut::<(Entity, &Transform, &Creature)>()
            .into_iter()
            .filter(|(_, _, c)| c.dead.is_none() && !c.spawn.ally)
            .map(|(e, t, c)| (e, t.pos, t.rot, c.kind))
            .collect();
        let players: Vec<(Entity, DVec3, f32)> = self
            .world
            .query_mut::<(Entity, &Transform, &Fighter)>()
            .into_iter()
            .filter(|(_, _, f)| f.dead.is_none())
            .map(|(e, t, f)| (e, t.pos, f.height / crate::physics::HEIGHT as f32))
            .collect();
        let mut creature_hits: Vec<(Entity, HitInfo, Entity)> = Vec::new();
        let mut player_hits: Vec<(Entity, f32, Entity, DVec3, u32)> = Vec::new();
        let mut gone: Vec<Entity> = Vec::new();
        let mut burst_at: Vec<(DVec3, BurstKind, f32, f32, Option<Skill>, Entity)> = Vec::new();
        let map = self.map.clone();
        let colliders = self.colliders.clone();
        let colliders = colliders.as_ref();
        let h = dt as f64 / SUBSTEPS as f64;

        for (e, t, p) in self.world.query_mut::<(Entity, &mut Transform, &mut Projectile)>() {
            p.life += dt;
            if p.stuck {
                if p.life > 20.0 {
                    gone.push(e);
                }
                continue;
            }
            if p.life > 6.0 {
                gone.push(e);
                continue;
            }
            let pad = match p.kind {
                ProjectileKind::IceCone => 0.3,
                ProjectileKind::Meteor => 0.8,
                ProjectileKind::Fireball | ProjectileKind::Wind => 0.25,
                k if physical(k) || k == ProjectileKind::Stone => 0.04,
                _ => 0.15,
            };
            'sub: for _ in 0..SUBSTEPS {
                if falls(p.kind) {
                    p.vel.y -= ARROW_GRAVITY * h;
                }
                let from = t.pos;
                let step = p.vel * h;
                let len = step.length();
                let dir = step / len.max(1e-9);
                t.pos += step;
                let mut best: Option<(f64, Option<Entity>, Entity, bool)> = None;
                if p.hostile {
                    for &(pe, pos, size) in &players {
                        // The hitboxes are for a body of the default height; scale them to this player.
                        let boxes = PLAYER_BOXES.map(|b| (pos + (b.center * size).as_dvec3(), (b.radius * size) as f64, b.head));
                        for (c, r, head) in boxes {
                            if let Some(d) = ray_sphere(from, dir, c, r + pad)
                                && d <= len
                                && best.is_none_or(|b| d < b.0)
                            {
                                best = Some((d, None, pe, head));
                            }
                        }
                    }
                } else {
                    for &(ce, pos, rot, kind) in &creatures {
                        if pos.distance(from) > len + 1.0 + kind.extent() {
                            continue;
                        }
                        for (c, r, head) in world_boxes(kind, pos, rot) {
                            if let Some(d) = ray_sphere(from, dir, c, r + pad)
                                && d <= len
                                && best.is_none_or(|b| d < b.0)
                            {
                                best = Some((d, Some(ce), ce, head));
                            }
                        }
                    }
                }
                if let Some((d, creature, target, head)) = best {
                    t.pos = from + dir * d;
                    if let Some((kind, radius)) = bursts(p.kind) {
                        burst_at.push((t.pos, kind, radius, p.damage, p.skill, p.owner));
                        gone.push(e);
                        break 'sub;
                    }
                    match creature {
                        Some(ce) => creature_hits.push((
                            ce,
                            if p.kind == ProjectileKind::Fear {
                                HitInfo { damage: 0.0, skill: p.skill, fear: p.damage, head: false, finisher: false, slow: false, from: from - dir * 5.0 }
                            } else {
                                HitInfo { damage: p.damage, skill: p.skill, fear: 0.0, head, finisher: false, slow: matches!(p.kind, ProjectileKind::Frost | ProjectileKind::IceCone), from: from - dir * 5.0 }
                            },
                            p.owner,
                        )),
                        None => player_hits.push((target, p.damage * if head { 1.5 } else { 1.0 }, p.owner, from - dir * 5.0, p.level)),
                    }
                    gone.push(e);
                    break 'sub;
                }
                let in_water = map.water_at(t.pos.x, t.pos.z).is_some_and(|w| t.pos.y < w as f64) && !colliders.underground(t.pos);
                if t.pos.y < colliders.terrain(&map, t.pos) || colliders.blocks(t.pos) || in_water {
                    if let Some((kind, radius)) = bursts(p.kind) {
                        // Burst just above what it struck, so the blast is not inside the ground.
                        burst_at.push((from, kind, radius, p.damage, p.skill, p.owner));
                        gone.push(e);
                    } else if physical(p.kind) && !in_water {
                        p.stuck = true;
                        p.life = 0.0;
                    } else {
                        gone.push(e);
                    }
                    break;
                }
            }
            if !p.stuck {
                t.rot = Quat::from_rotation_arc(Vec3::Z, p.vel.as_vec3().normalize_or(Vec3::Z));
            }
        }
        for (target, hit, owner) in creature_hits {
            self.hit_creature(target, hit, owner, ARROW_HEAD);
        }
        for (target, dmg, owner, from, level) in player_hits {
            let player_level = self.world.get::<&Fighter>(target).map(|f| f.level).unwrap_or(1);
            self.hit_player(target, dmg * level_factor(level, player_level), owner, from, false, false);
        }
        for e in gone {
            let _ = self.world.despawn(e);
        }
        for (at, kind, radius, damage, skill, owner) in burst_at {
            self.burst(at, kind, radius, damage, skill, owner);
        }
    }

    /// Creatures that can be hurt, with their place, turn and kind.
    fn targets(&mut self) -> Vec<(Entity, DVec3, Quat, CreatureKind)> {
        self.world
            .query_mut::<(Entity, &Transform, &Creature)>()
            .into_iter()
            .filter(|(_, _, c)| c.dead.is_none() && !c.spawn.ally)
            .map(|(e, t, c)| (e, t.pos, t.rot, c.kind))
            .collect()
    }

    /// A burst: everything within `radius` takes `damage`, down to 40% at the edge; everyone near sees it.
    pub(crate) fn burst(&mut self, at: DVec3, kind: BurstKind, radius: f32, damage: f32, skill: Option<Skill>, owner: Entity) {
        let r = radius as f64;
        let mut hit = Vec::new();
        for (e, pos, rot, ck) in self.targets() {
            if pos.distance(at) > r + ck.extent() + 1.0 {
                continue;
            }
            let near = world_boxes(ck, pos, rot).map(|(c, rr, _)| (c.distance(at) - rr).max(0.0)).fold(f64::MAX, f64::min);
            if near < r {
                hit.push((e, near));
            }
        }
        for (e, d) in hit {
            let falloff = 1.0 - 0.6 * (d / r) as f32;
            let info = HitInfo { damage: damage * falloff, skill, fear: 0.0, head: false, finisher: kind == BurstKind::Meteor, slow: false, from: at };
            self.hit_creature(e, info, owner, 1.0);
            if kind == BurstKind::Wind {
                // Thrown back from the burst: as far as the gust can move something of its weight.
                if let Ok((t, c)) = self.world.query_one_mut::<(&Transform, &mut crate::ai::Creature)>(e) {
                    let away = (t.pos - at).with_y(0.0).normalize_or(DVec3::X);
                    let speed = (WIND_SHOVE / crate::ai::weight(c.kind) * falloff).min(24.0) as f64;
                    c.shove(away * speed + DVec3::Y * speed * 0.25);
                }
            }
        }
        let clients: Vec<ClientId> = self.world.query_mut::<(&Transform, &Fighter)>().into_iter().filter(|(t, _)| t.pos.distance(at) < 400.0).map(|(_, f)| f.client).collect();
        for c in clients {
            self.outbox.push((c, ServerMsg::Burst { kind, at, radius }));
        }
    }

    /// Friends a Grace spell can help near a point: players (with whether it is the caster) and allied creatures.
    fn friends(&mut self, at: DVec3, reach: f64) -> Vec<(Entity, DVec3, bool)> {
        let mut out: Vec<(Entity, DVec3, bool)> = self.world.query_mut::<(Entity, &Transform, &Fighter)>().into_iter().filter(|(_, t, f)| f.dead.is_none() && t.pos.distance(at) < reach).map(|(e, t, _)| (e, t.pos, true)).collect();
        out.extend(self.world.query_mut::<(Entity, &Transform, &crate::ai::Creature)>().into_iter().filter(|(_, t, c)| c.dead.is_none() && c.spawn.ally && t.pos.distance(at) < reach).map(|(e, t, _)| (e, t.pos, false)));
        out
    }

    /// The friend the caster aims at, if any: the nearest whose body the aim passes close to.
    fn aimed_friend(&mut self, caster: Entity, eye: DVec3, fwd: DVec3) -> Option<(Entity, DVec3)> {
        self.friends(eye, items::GRACE_REACH + 2.0)
            .into_iter()
            .filter(|(e, _, _)| *e != caster)
            .filter_map(|(e, pos, _)| ray_sphere(eye, fwd, pos + DVec3::Y * 1.0, 1.1).map(|d| (d, e, pos)))
            .filter(|(d, _, _)| *d <= items::GRACE_REACH)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, e, pos)| (e, pos))
    }

    /// Heals a friend (player or allied creature) by `amount`; returns how much it took.
    fn mend(&mut self, e: Entity, amount: f32) -> f32 {
        if let Ok(mut f) = self.world.get::<&mut Fighter>(e) {
            let healed = amount.min(f.max_health() - f.health).max(0.0);
            f.health += healed;
            return healed;
        }
        if let Ok(mut c) = self.world.get::<&mut crate::ai::Creature>(e) {
            let max = c.stats().health;
            let healed = amount.min(max - c.health).max(0.0);
            c.health += healed;
            return healed;
        }
        0.0
    }

    /// Lays a ward of `armor` on a friend for `WARD_SECS`.
    fn ward(&mut self, e: Entity, armor: f32) {
        if let Ok(mut f) = self.world.get::<&mut Fighter>(e) {
            f.ward = f.ward.max(armor);
            f.ward_left = items::WARD_SECS;
        } else if let Ok(mut c) = self.world.get::<&mut crate::ai::Creature>(e) {
            c.ward = c.ward.max(armor);
            c.ward_left = items::WARD_SECS;
        }
    }

    /// Tells everyone near that something shone at a place.
    fn show(&mut self, kind: BurstKind, at: DVec3, radius: f32) {
        let clients: Vec<ClientId> = self.world.query_mut::<(&Transform, &Fighter)>().into_iter().filter(|(t, _)| t.pos.distance(at) < 400.0).map(|(_, f)| f.client).collect();
        for c in clients {
            self.outbox.push((c, ServerMsg::Burst { kind, at, radius }));
        }
    }

    /// A Grace spell: healing or a ward, on the caster, on the friend aimed at, or on everyone around.
    pub(crate) fn grace(&mut self, g: GraceCast) {
        let Some(here) = self.world.get::<&Transform>(g.caster).ok().map(|t| t.pos) else { return };
        let circle = items::GRACE_CIRCLE as f64;
        let targets: Vec<(Entity, DVec3)> = match g.spell {
            Spell::Ward => vec![(g.caster, here)],
            Spell::HealOther | Spell::WardOther => self.aimed_friend(g.caster, g.eye, g.fwd).into_iter().collect(),
            _ => self.friends(here, circle).into_iter().map(|(e, p, _)| (e, p)).collect(),
        };
        if targets.is_empty() {
            // Nobody there: the mana comes back.
            if let Ok(mut f) = self.world.get::<&mut Fighter>(g.caster) {
                f.mana += g.mana;
                f.hands.iter_mut().for_each(|h| h.cooldown = h.cooldown.min(0.2));
            }
            return;
        }
        let mut healed = 0.0;
        for &(e, pos) in &targets {
            match g.spell {
                Spell::HealOther | Spell::HealCircle => healed += self.mend(e, g.power),
                _ => self.ward(e, g.power),
            }
            if !matches!(g.spell, Spell::HealOther | Spell::Ward) || e != g.caster {
                let kind = if matches!(g.spell, Spell::HealOther | Spell::HealCircle) { BurstKind::Heal } else { BurstKind::Ward };
                if g.spell != Spell::HealOther {
                    self.show(kind, pos, 1.2);
                }
            }
        }
        match g.spell {
            Spell::HealCircle => self.show(BurstKind::Heal, here, items::GRACE_CIRCLE),
            Spell::WardCircle => self.show(BurstKind::Ward, here, items::GRACE_CIRCLE),
            Spell::Ward => self.show(BurstKind::Ward, here, 1.2),
            _ => {}
        }
        if let Ok(mut f) = self.world.get::<&mut Fighter>(g.caster) {
            let practice = if matches!(g.spell, Spell::HealOther | Spell::HealCircle) { healed * PRACTICE } else { SPELL_PRACTICE };
            f.train(g.skill, practice);
        }
    }

    /// One pulse of a Fire Cast: everything in the cone in front of the caster, in reach and in sight, burns.
    fn fire_cast(&mut self, attacker: Entity, eye: DVec3, fwd: DVec3, damage: f32, skill: Option<Skill>) {
        let map = self.map.clone();
        let colliders = self.colliders.clone();
        let reach = items::FIRE_CAST_REACH;
        let mut hit = Vec::new();
        for (e, pos, rot, ck) in self.targets() {
            if pos.distance(eye) > reach + ck.extent() + 1.0 {
                continue;
            }
            let caught = world_boxes(ck, pos, rot).any(|(c, r, _)| {
                let d = c - eye;
                let along = d.dot(fwd);
                let across = (d - fwd * along).length();
                along > 0.0 && along < reach + r && across < along * items::FIRE_CAST_CONE.tan() + r + 0.3 && colliders.trace(&map, eye, c, 0.4).is_none()
            });
            if caught {
                hit.push(e);
            }
        }
        for e in hit {
            let info = HitInfo { damage, skill, fear: 0.0, head: false, finisher: false, slow: false, from: eye };
            self.hit_creature(e, info, attacker, 1.0);
        }
    }

    /// Calls a Meteor down where the caster aims: on the ground (or floor) in reach, falling from high in the sky,
    /// or indoors from just under the ceiling.
    fn call_meteor(&mut self, owner: Entity, eye: DVec3, fwd: DVec3, damage: f32, skill: Option<Skill>, level: u32) {
        let target = meteor_target(&self.map, &self.colliders, eye, fwd);
        let (from, speed) = meteor_origin(&self.colliders, eye, target);
        let vel = (target - from).normalize_or(DVec3::NEG_Y) * speed;
        self.spawn_shot(Shot { kind: ProjectileKind::Meteor, from, vel, damage, owner, level, hostile: false, skill });
    }
}

/// Where a Meteor aimed from `eye` along `fwd` lands: the first ground, floor or wall in reach, or the ground under
/// the end of its reach.
pub fn meteor_target(map: &worldgen::WorldMap, colliders: &crate::physics::Colliders, eye: DVec3, fwd: DVec3) -> DVec3 {
    let far = eye + fwd * items::METEOR_REACH;
    match colliders.trace(map, eye, far, 0.5) {
        Some(t) => eye.lerp(far, t) - fwd * 0.3,
        None => DVec3::new(far.x, colliders.terrain(map, far).max(map.height_at(far.x, far.z) as f64), far.z),
    }
}

/// Where a Meteor starts and how fast it falls: high in the sky beyond the target, so it comes in on a slant the
/// caster can watch; under a roof or in a dungeon, just below the ceiling, and slower.
pub fn meteor_origin(colliders: &crate::physics::Colliders, eye: DVec3, target: DVec3) -> (DVec3, f64) {
    let beyond = (target - eye).with_y(0.0).normalize_or_zero();
    let up = target + DVec3::Y * 0.5;
    let sky = up + DVec3::Y * 60.0 + beyond * 30.0;
    match colliders.ceiling(up, 60.0) {
        Some(c) => {
            let room = (c - up.y - 1.2).max(1.5);
            (up + DVec3::Y * room + beyond * (room * 0.3).min(4.0), 20.0)
        }
        None => (sky, 60.0),
    }
}
