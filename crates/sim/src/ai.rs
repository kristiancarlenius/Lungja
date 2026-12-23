use std::collections::VecDeque;

use glam::{DVec3, Quat};
use hecs::Entity;
use net::{Breed, Class, CreatureKind, EntityKind, FLAG_ATTACK, FLAG_BURROW, FLAG_DASH, FLAG_DEAD, FLAG_DRAW, FLAG_GUARD, FLAG_HURT, FLAG_MOVING, FLAG_SLOWED, FLAG_STAGGER, FLAG_WINDUP, ProjectileKind, Race, TrollAge};
use worldgen::dungeon::{Dungeon, Foe, H, W};
use worldgen::rng::Rng;

use crate::combat::{Fighter, Shot, level_factor};
use crate::physics::{Controller, MoveInput};
use crate::world::{Sim, Transform};

const CORPSE_SECS: f32 = 25.0;
const WOLF_RESPAWN: f32 = 90.0;
const DUNGEON_RESPAWN: f32 = 300.0;
/// How long a cleared camp, orc stronghold or goblin cove stays empty.
pub(crate) const CAMP_RESPAWN: f32 = 1500.0;
const ARROW_SPEED: f64 = 42.0;
/// Creatures further than this from every player stand still, to save time.
const ACTIVE_RANGE: f64 = 260.0;
/// How far under the ground a burrowed serpent worm travels.
const BURROW_DEPTH: f64 = 4.5;

#[derive(Clone, Copy)]
pub(crate) struct Stats {
    pub level: u32,
    pub health: f32,
    pub armor: f32,
    pub damage: f32,
    pub reach: f64,
    pub windup: f32,
    pub recover: f32,
    pub speed: f64,
    pub poise: f32,
    pub xp: u32,
    pub wake: f64,
}

pub(crate) fn stats(kind: CreatureKind) -> Stats {
    let base = Stats { level: 1, health: 60.0, armor: 0.0, damage: 10.0, reach: 2.2, windup: 0.6, recover: 0.8, speed: 3.9, poise: 25.0, xp: 30, wake: 12.0 };
    let st = |level, health, armor, damage, reach, windup, recover, speed, poise, xp, wake| Stats { level, health, armor, damage, reach, windup, recover, speed, poise, xp, wake };
    match kind {
        CreatureKind::Wolf => Stats { level: 2, health: 55.0, damage: 9.0, reach: 1.8, windup: 0.32, recover: 0.7, speed: 7.5, poise: 18.0, xp: 20, wake: 22.0, ..base },
        CreatureKind::Dummy => Stats { level: 1, health: 150.0, poise: 1.0e9, xp: 0, ..base },
        CreatureKind::Skeleton => Stats { level: 3, health: 60.0, armor: 8.0, damage: 14.0, xp: 35, ..base },
        CreatureKind::SkeletonGuard => Stats { level: 4, health: 85.0, armor: 25.0, damage: 15.0, windup: 0.7, recover: 0.9, speed: 3.5, poise: 40.0, xp: 50, ..base },
        CreatureKind::SkeletonArcher => Stats { level: 3, health: 50.0, armor: 5.0, damage: 13.0, reach: 1.8, windup: 1.05, recover: 0.7, speed: 3.8, poise: 18.0, xp: 40, wake: 18.0, ..base },
        CreatureKind::SkeletonLord => st(7, 420.0, 35.0, 30.0, 3.0, 0.85, 1.1, 3.4, 110.0, 260, 15.0),
        CreatureKind::Warden => st(8, 480.0, 40.0, 32.0, 3.2, 0.8, 1.0, 3.6, 120.0, 300, 18.0),
        CreatureKind::DireWolf => st(6, 130.0, 6.0, 18.0, 2.4, 0.38, 0.75, 8.5, 45.0, 70, 26.0),
        CreatureKind::Bear => st(5, 220.0, 10.0, 26.0, 2.7, 0.75, 1.1, 6.5, 90.0, 90, 16.0),
        CreatureKind::PolarBear => st(8, 320.0, 14.0, 34.0, 3.0, 0.8, 1.1, 6.8, 120.0, 150, 18.0),
        CreatureKind::Rat => st(1, 18.0, 0.0, 5.0, 1.1, 0.25, 0.5, 6.0, 6.0, 6, 10.0),
        CreatureKind::GiantRat => st(6, 260.0, 6.0, 24.0, 3.2, 0.5, 0.9, 7.0, 100.0, 140, 16.0),
        CreatureKind::Pixie => st(3, 30.0, 0.0, 9.0, 1.4, 0.9, 0.6, 5.5, 10.0, 35, 20.0),
        // Only ever a druid's form; never spawned.
        CreatureKind::Bird => st(2, 40.0, 0.0, 6.0, 1.2, 0.5, 0.6, 6.0, 10.0, 20, 20.0),
        // Ridden: they never fight; `speed` is how fast they bolt (doubled).
        CreatureKind::Horse => st(1, 160.0, 4.0, 0.0, 1.0, 1.0, 1.0, 6.0, 60.0, 5, 0.0),
        CreatureKind::Donkey => st(1, 110.0, 3.0, 0.0, 1.0, 1.0, 1.0, 4.0, 40.0, 5, 0.0),
        CreatureKind::Carriage => st(1, 400.0, 20.0, 0.0, 1.0, 1.0, 1.0, 4.5, 1.0e6, 5, 0.0),
        CreatureKind::Ghoul => st(4, 75.0, 4.0, 16.0, 2.0, 0.35, 0.6, 6.2, 30.0, 50, 18.0),
        CreatureKind::Troll(TrollAge::Young) => st(5, 160.0, 10.0, 20.0, 2.5, 0.8, 1.0, 4.5, 80.0, 80, 15.0),
        CreatureKind::Troll(TrollAge::Teen) => st(9, 420.0, 18.0, 38.0, 3.9, 1.0, 1.2, 5.0, 180.0, 220, 18.0),
        CreatureKind::Troll(TrollAge::Adult) => st(18, 1400.0, 30.0, 70.0, 6.2, 1.2, 1.4, 5.5, 500.0, 900, 25.0),
        CreatureKind::Troll(TrollAge::King) => st(25, 2600.0, 40.0, 100.0, 8.2, 1.3, 1.4, 6.0, 900.0, 2000, 30.0),
        CreatureKind::Dragon(Breed::Golden) => st(28, 3200.0, 50.0, 90.0, 7.0, 0.9, 1.2, 7.5, 900.0, 3000, 45.0),
        CreatureKind::Dragon(_) => st(20, 1800.0, 40.0, 60.0, 5.8, 0.9, 1.2, 7.0, 600.0, 1500, 40.0),
        CreatureKind::Serpent => st(10, 380.0, 20.0, 36.0, 3.6, 0.9, 1.0, 7.0, 150.0, 250, 24.0),
        CreatureKind::Fighter(race, class) => {
            let mut s = match class {
                Class::Warrior => st(3, 90.0, 20.0, 15.0, 2.3, 0.55, 0.8, 4.2, 45.0, 45, 16.0),
                Class::Mage => st(3, 55.0, 4.0, 16.0, 1.8, 1.0, 0.8, 4.0, 20.0, 45, 22.0),
                Class::Assassin => st(3, 60.0, 8.0, 18.0, 1.9, 0.3, 0.6, 5.4, 22.0, 50, 18.0),
            };
            match race {
                Race::Human => {}
                Race::Dwarf => {
                    s.health *= 1.2;
                    s.armor += 8.0;
                    s.speed *= 0.85;
                    s.reach *= 0.9;
                }
                Race::Elf => {
                    s.health *= 0.9;
                    s.speed *= 1.1;
                    s.reach *= 1.05;
                }
                Race::Orc => {
                    s.health *= 1.25;
                    s.damage *= 1.15;
                    s.poise *= 1.3;
                    s.reach *= 1.1;
                }
                Race::Goblin => {
                    s.health *= 0.65;
                    s.damage *= 0.8;
                    s.speed *= 1.15;
                    s.reach *= 0.75;
                    s.xp = s.xp * 7 / 10;
                }
            }
            s
        }
    }
}

/// Stats at a danger tier above the creature's own (0 is Common): higher level, tougher, harder hitting.
pub(crate) fn stats_at(kind: CreatureKind, tier: u8) -> Stats {
    let mut s = stats(kind);
    let t = tier as f32;
    s.level += tier as u32 * 3;
    s.health *= 1.0 + 0.55 * t;
    s.damage *= 1.0 + 0.25 * t;
    s.armor += 6.0 * t;
    s.poise *= 1.0 + 0.3 * t;
    s.xp = (s.xp as f32 * (1.0 + 0.7 * t)) as u32;
    s
}

/// How a kind of creature fights.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Style {
    Melee,
    /// Strikes that may be followed by a second, heavier one.
    Heavy,
    Archer,
    /// Keeps its distance and casts bolts of this kind.
    Caster(ProjectileKind),
    /// Dashes in, strikes fast, circles.
    Assassin,
    /// Bites close up, breathes fire further off.
    Dragon,
    /// Travels under the ground and bursts out under its prey.
    Burrower,
}

pub(crate) fn style(kind: CreatureKind) -> Style {
    match kind {
        CreatureKind::SkeletonArcher => Style::Archer,
        CreatureKind::Pixie => Style::Caster(ProjectileKind::Spark),
        CreatureKind::Fighter(race, Class::Mage) => Style::Caster(match race {
            Race::Elf => ProjectileKind::Frost,
            Race::Goblin => ProjectileKind::Spark,
            _ => ProjectileKind::Firebolt,
        }),
        CreatureKind::Fighter(_, Class::Assassin) => Style::Assassin,
        CreatureKind::Dragon(_) => Style::Dragon,
        CreatureKind::Serpent => Style::Burrower,
        CreatureKind::SkeletonLord | CreatureKind::Warden | CreatureKind::Bear | CreatureKind::PolarBear | CreatureKind::GiantRat | CreatureKind::Troll(_) => Style::Heavy,
        _ => Style::Melee,
    }
}

fn bolt_speed(kind: ProjectileKind) -> f64 {
    match kind {
        ProjectileKind::Spark => 24.0,
        ProjectileKind::Frost => 30.0,
        _ => 26.0,
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Ai {
    Idle,
    Chase,
    Windup(f32),
    Recover(f32),
    Stagger(f32),
    Draw(f32),
    /// Rushing at the target.
    Dash(f32),
}

#[derive(Clone, Copy)]
pub(crate) struct Spawn {
    pub kind: CreatureKind,
    pub pos: DVec3,
    pub yaw: f32,
    pub dungeon: Option<usize>,
    /// Danger tier above its own (0 is Common).
    pub tier: u8,
    /// Walks with a physical body, so it can stand on decks and stay behind walls.
    pub body: bool,
    /// Stands for show (the bestiary): never fights, just plays its moves.
    pub tame: bool,
    /// A named person who was talked into a fight: never respawns.
    pub person: Option<u32>,
    /// The camp, stronghold, crypt or army it belongs to, so quests can count it.
    pub group: Option<Group>,
    /// A soldier fighting on the player's side in a battle: attacks the other army, never players.
    pub ally: bool,
    /// A coach: the road (index into `WorldMap::roads.routes`) it travels.
    pub road: Option<u32>,
}

/// What a creature belongs to. Camps, strongholds and coves are taken over again long after they are cleared
/// (`CAMP_RESPAWN`), crypts refill sooner, battles are fought once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub(crate) enum Group {
    /// Index into `Society::camps`.
    Camp(u32),
    /// Index into `WorldMap::warcamps` (orc strongholds).
    Warcamp(u32),
    /// Index into `WorldMap::coves` (goblin coves).
    Cove(u32),
    /// Index into `WorldMap::dungeons`.
    Dungeon(u32),
    /// Both sides of a battle, by quest id.
    Army(u32),
}

impl Group {
    /// Battles are fought once; everything else is taken over again in time.
    pub fn respawns(self) -> bool {
        !matches!(self, Group::Army(_))
    }

    /// Camps, strongholds and coves come back as a whole, long after they were cleared.
    pub fn is_lair(self) -> bool {
        matches!(self, Group::Camp(_) | Group::Warcamp(_) | Group::Cove(_))
    }
}

impl Spawn {
    pub fn new(kind: CreatureKind, pos: DVec3, yaw: f32) -> Self {
        Self { kind, pos, yaw, dungeon: None, tier: 0, body: false, tame: false, person: None, group: None, ally: false, road: None }
    }
}

pub(crate) struct Creature {
    pub kind: CreatureKind,
    pub health: f32,
    pub spawn: Spawn,
    pub target: Option<Entity>,
    pub ai: Ai,
    pub cooldown: f32,
    pub wander: Option<DVec3>,
    pub wander_timer: f32,
    pub dead: Option<f32>,
    pub hurt: f32,
    pub slowed: f32,
    /// Seconds left fleeing from its target (Illusion magic).
    pub feared: f32,
    pub attacking: f32,
    pub yaw: f32,
    pub since_hit: f32,
    pub poise: f32,
    pub guarding: bool,
    pub awake: bool,
    pub body: Option<Controller>,
    pub push: DVec3,
    pub strafe: f32,
    pub chain: u8,
    pub moving: bool,
    pub burrowed: bool,
    pub stats: Stats,
    /// Its death has been counted for quests.
    pub fallen: bool,
    /// Seconds a sneaking target has been out of reach; at four it is lost.
    pub lost: f32,
    /// Thrown by a gust (m/s), slowing as it slides.
    pub shove: DVec3,
    /// Armor from a ward laid on it, and the seconds it has left.
    pub ward: f32,
    pub ward_left: f32,
    /// What it carried, left on its corpse to be taken (`loot`).
    pub loot: Vec<crate::items::ItemId>,
    /// Horses, donkeys and carriages: the player riding it, the road a coach travels, and whether it is grazing.
    pub rider: Option<Entity>,
    pub road: Option<crate::steeds::RoadWalk>,
    pub grazing: bool,
}

impl Creature {
    pub fn new(spawn: Spawn) -> Self {
        let s = stats_at(spawn.kind, spawn.tier);
        Self {
            kind: spawn.kind,
            health: s.health,
            spawn,
            target: None,
            ai: Ai::Idle,
            cooldown: 0.0,
            wander: None,
            wander_timer: 0.0,
            dead: None,
            hurt: 0.0,
            slowed: 0.0,
            feared: 0.0,
            attacking: 0.0,
            yaw: spawn.yaw,
            since_hit: 10.0,
            poise: s.poise,
            guarding: false,
            awake: false,
            body: (spawn.dungeon.is_some() || spawn.body).then(|| Controller::new(spawn.pos)),
            push: DVec3::ZERO,
            strafe: 1.0,
            chain: 0,
            moving: false,
            burrowed: spawn.kind == CreatureKind::Serpent,
            stats: s,
            fallen: false,
            lost: 0.0,
            shove: DVec3::ZERO,
            ward: 0.0,
            ward_left: 0.0,
            loot: Vec::new(),
            rider: None,
            road: spawn.road.map(|route| crate::steeds::RoadWalk { route, next: 1, forward: true, wait: 0.0 }),
            grazing: false,
        }
    }

    /// Throws it: bodies take the speed at once and slide; others are carried along, slowing.
    pub fn shove(&mut self, vel: DVec3) {
        if self.kind == CreatureKind::Dummy || self.dead.is_some() {
            return;
        }
        if let Some(body) = &mut self.body {
            body.vel += vel.as_vec3();
            body.on_ground = false;
        } else {
            self.shove += vel;
        }
        if vel.length() > 4.0 {
            self.ai = Ai::Stagger(0.6 + (vel.length() as f32 * 0.03).min(0.8));
        }
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    pub fn staggered(&self) -> bool {
        matches!(self.ai, Ai::Stagger(_))
    }

    pub fn facing(&self) -> DVec3 {
        DVec3::new((self.yaw as f64).sin(), 0.0, (self.yaw as f64).cos())
    }

    /// Returns true if this killed it.
    pub fn damage(&mut self, amount: f32, poise: f32, slow: bool) -> bool {
        if self.dead.is_some() {
            return false;
        }
        let amount = if self.ward_left > 0.0 { amount * crate::combat::armor_factor(self.ward) } else { amount };
        self.health -= amount;
        self.hurt = 0.18;
        self.since_hit = 0.0;
        if slow {
            self.slowed = 3.0;
        }
        self.poise -= poise;
        if self.poise <= 0.0 {
            self.poise = self.stats().poise;
            self.ai = Ai::Stagger(0.9);
            self.chain = 0;
        }
        if self.health <= 0.0 {
            if self.kind == CreatureKind::Dummy {
                self.health = self.stats().health;
                return false;
            }
            self.health = 0.0;
            self.dead = Some(0.0);
            return true;
        }
        false
    }

    pub fn parried(&mut self) {
        self.ai = Ai::Stagger(1.5);
        self.poise = self.stats().poise;
        self.chain = 0;
        self.attacking = 0.0;
    }

    pub fn flags(&self) -> u16 {
        let mut f = 0;
        if self.dead.is_some() {
            f |= FLAG_DEAD;
        }
        if self.hurt > 0.0 {
            f |= FLAG_HURT;
        }
        if self.attacking > 0.0 {
            f |= FLAG_ATTACK;
        }
        if self.slowed > 0.0 {
            f |= FLAG_SLOWED;
        }
        match self.ai {
            Ai::Windup(_) => f |= FLAG_WINDUP,
            Ai::Stagger(_) => f |= FLAG_STAGGER,
            Ai::Draw(_) => f |= FLAG_DRAW,
            Ai::Dash(_) => f |= FLAG_DASH,
            _ => {}
        }
        if self.burrowed {
            f |= FLAG_BURROW;
        }
        if self.guarding {
            f |= FLAG_GUARD;
        }
        if self.moving {
            f |= FLAG_MOVING;
        }
        if self.rider.is_some() || self.road.is_some() {
            f |= net::FLAG_RIDDEN;
        }
        if self.grazing {
            f |= net::FLAG_GRAZE;
        }
        if crate::loot::has_loot(self) {
            f |= net::FLAG_LOOT;
        }
        f
    }

    pub fn hp(&self) -> u8 {
        (self.health / self.stats().health * 255.0).clamp(0.0, 255.0) as u8
    }
}

pub(crate) fn foe_kind(f: Foe) -> CreatureKind {
    match f {
        Foe::Skeleton => CreatureKind::Skeleton,
        Foe::Guard => CreatureKind::SkeletonGuard,
        Foe::Archer => CreatureKind::SkeletonArcher,
        Foe::Lord => CreatureKind::SkeletonLord,
    }
}

/// Walking distance in tiles from every tile to the goal.
fn flow(d: &Dungeon, goal: (usize, usize)) -> Vec<u16> {
    let mut dist = vec![u16::MAX; W * H];
    let mut queue = VecDeque::from([goal]);
    dist[goal.1 * W + goal.0] = 0;
    while let Some((i, j)) = queue.pop_front() {
        let here = dist[j * W + i];
        for dir in 0..4u8 {
            if let Some((a, b)) = d.passable(i, j, dir)
                && dist[b * W + a] == u16::MAX
            {
                dist[b * W + a] = here + 1;
                queue.push_back((a, b));
            }
        }
    }
    dist
}

/// Next point to walk toward on the way to `goal` through the dungeon's tiles.
fn route(d: &Dungeon, from: DVec3, goal: DVec3) -> Option<DVec3> {
    let (a, b) = (d.tile_at(from)?, d.tile_at(goal)?);
    if a == b {
        return Some(goal);
    }
    let dist = flow(d, b);
    let here = dist[a.1 * W + a.0];
    let next = (0..4u8).filter_map(|dir| d.passable(a.0, a.1, dir)).filter(|n| dist[n.1 * W + n.0] < here).min_by_key(|n| dist[n.1 * W + n.0])?;
    if next == b {
        return Some(goal);
    }
    Some(d.tile_point(next.0, next.1))
}

struct Strike {
    attacker: Entity,
    target: Entity,
    raw: f32,
    level: u32,
    from: DVec3,
    facing: DVec3,
    reach: f64,
    heavy: bool,
}

#[derive(Clone, Copy)]
struct Seen {
    entity: Entity,
    pos: DVec3,
    vel: DVec3,
    /// How noticeable: 1 walking, more sprinting, much less crouched (less still with the Sneak skill).
    hide: f32,
}

/// How noticeable a player is, as a share of a creature's waking distance.
fn noticeable(f: &crate::combat::Fighter) -> f32 {
    if f.mount.is_some() {
        // Hooves and height: nobody misses a rider.
        return 1.3;
    }
    f.form.map_or(1.0, |form| crate::forms::shape(form).hide) * noticeable_shape(f)
}

fn noticeable_shape(f: &crate::combat::Fighter) -> f32 {
    if f.crouch {
        let skill = f.skills.level(crate::items::Skill::Sneak) as f32 / 100.0;
        let still = if f.vel.length() < 0.3 { 0.8 } else { 1.0 };
        ((0.55 - 0.4 * skill) * still).max(0.1)
    } else if f.sprint {
        1.25
    } else {
        1.0
    }
}

/// How much a creature weighs, in kilograms: a pixie a couple, a wolf 45, a bear 300, a troll king 900, a dragon
/// four tons. People weigh what their race and build make them (`person_weight`).
pub fn weight(kind: CreatureKind) -> f32 {
    match kind {
        CreatureKind::Pixie => 2.0,
        CreatureKind::Bird => crate::flight::MASS,
        CreatureKind::Horse => 500.0,
        CreatureKind::Donkey => 220.0,
        CreatureKind::Carriage => 1600.0,
        CreatureKind::Rat => 6.0,
        CreatureKind::GiantRat => 45.0,
        CreatureKind::Wolf => 45.0,
        CreatureKind::DireWolf => 95.0,
        CreatureKind::Bear => 320.0,
        CreatureKind::PolarBear => 450.0,
        CreatureKind::Ghoul => 65.0,
        CreatureKind::Skeleton | CreatureKind::SkeletonArcher => 40.0,
        CreatureKind::SkeletonGuard => 60.0,
        CreatureKind::SkeletonLord => 110.0,
        CreatureKind::Troll(age) => match age {
            TrollAge::Young => 180.0,
            TrollAge::Teen => 300.0,
            TrollAge::Adult => 500.0,
            TrollAge::King => 900.0,
        },
        CreatureKind::Dragon(_) => 4000.0,
        CreatureKind::Serpent => 700.0,
        CreatureKind::Warden => 230.0,
        CreatureKind::Fighter(race, _) => crate::combat::person_weight(race.name(), race.build().0),
        CreatureKind::Dummy => 1.0e6,
    }
}

/// Practice for each second spent crouched within reach of a creature that has not noticed you.
const SNEAK_PRACTICE: f32 = 0.6;

/// The bestiary (LUNGJA_GALLERY=bestiary): every kind of creature lined up for review, in rows going away from the
/// spawn: (row, kind, where, facing). Row 0 beasts, row 1 trolls and dragons, rows 2 to 4 the races' warriors, mages
/// and assassins.
pub fn bestiary(map: &worldgen::WorldMap) -> Vec<(usize, CreatureKind, DVec3, f32)> {
    let spawn = glam::DVec2::new(map.spawn[0] as f64, map.spawn[2] as f64);
    let town = map.settlements.first().map_or(spawn + glam::DVec2::X * 100.0, |t| t.center);
    let away = (spawn - town).normalize_or(glam::DVec2::Y);
    let across = glam::DVec2::new(-away.y, away.x);
    let facing = (-away.x).atan2(-away.y) as f32;
    let mut out = Vec::new();
    let mut row = |r: usize, along: f64, spacing: f64, kinds: Vec<CreatureKind>| {
        let n = kinds.len();
        for (i, kind) in kinds.into_iter().enumerate() {
            let p = spawn + away * along + across * ((i as f64 - (n as f64 - 1.0) / 2.0) * spacing);
            out.push((r, kind, DVec3::new(p.x, map.height_at(p.x, p.y) as f64, p.y), facing));
        }
    };
    use CreatureKind::*;
    row(0, 420.0, 4.2, vec![Rat, GiantRat, Wolf, DireWolf, Bear, PolarBear, Pixie, Ghoul, Serpent]);
    row(1, 480.0, 16.0, vec![Troll(TrollAge::Young), Troll(TrollAge::Teen), Troll(TrollAge::Adult), Dragon(Breed::Ruby), Dragon(Breed::Emerald), Troll(TrollAge::King), Warden]);
    for (k, class) in Class::ALL.into_iter().enumerate() {
        row(2 + k, 540.0 + k as f64 * 14.0, 2.6, Race::ALL.iter().map(|&r| Fighter(r, class)).collect());
    }
    out
}

/// A bestiary creature's routine: stand a while, then wind up and strike, cast or breathe; worms dive and rise.
fn show(c: &mut Creature, dt: f32, rng: &mut Rng) {
    let st = c.stats();
    c.cooldown -= dt;
    c.attacking = (c.attacking - dt).max(0.0);
    c.yaw = c.spawn.yaw;
    match c.ai {
        Ai::Windup(left) | Ai::Draw(left) if left - dt > 0.0 => {
            c.ai = if matches!(c.ai, Ai::Draw(_)) { Ai::Draw(left - dt) } else { Ai::Windup(left - dt) };
        }
        Ai::Windup(_) | Ai::Draw(_) => {
            c.attacking = 0.25;
            c.ai = Ai::Recover(st.recover);
        }
        Ai::Recover(left) if left - dt > 0.0 => c.ai = Ai::Recover(left - dt),
        Ai::Recover(_) => {
            c.ai = Ai::Idle;
            c.cooldown = rng.range(2.5, 4.5);
            if c.kind == CreatureKind::Serpent {
                c.burrowed = true;
            }
        }
        _ if c.cooldown <= 0.0 => {
            c.burrowed = false;
            c.ai = match style(c.kind) {
                Style::Caster(_) | Style::Archer => Ai::Draw(st.windup),
                Style::Dragon if rng.chance(0.5) => Ai::Draw(1.1),
                _ => Ai::Windup(st.windup.max(0.4)),
            };
        }
        _ => {}
    }
}

pub(crate) fn turn_toward(yaw: f32, dir: DVec3, rate: f32) -> f32 {
    if dir.with_y(0.0).length_squared() < 1e-6 {
        return yaw;
    }
    let want = dir.x.atan2(dir.z) as f32;
    let mut diff = (want - yaw) % std::f32::consts::TAU;
    if diff > std::f32::consts::PI {
        diff -= std::f32::consts::TAU;
    } else if diff < -std::f32::consts::PI {
        diff += std::f32::consts::TAU;
    }
    yaw + diff.clamp(-rate, rate)
}

impl Sim {
    pub(crate) fn spawn_creatures(&mut self) {
        let map = self.map.clone();
        let mut rng = Rng::new(map.cfg.seed ^ 0xC2EA);
        let side = DVec3::new(self.spawn_dir.z, 0.0, -self.spawn_dir.x);
        for k in 0..3 {
            let p = self.spawn + side * 9.0 + self.spawn_dir * (k as f64 * 3.0 - 6.0);
            let pos = self.ground(p.x, p.z);
            let yaw = (-side.x).atan2(-side.z) as f32;
            self.spawn_creature(Spawn::new(CreatureKind::Dummy, pos, yaw));
        }
        if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("bestiary") {
            for (_, kind, pos, yaw) in bestiary(&map) {
                self.spawn_creature(Spawn { tame: true, ..Spawn::new(kind, pos, yaw) });
            }
        }
        let start = self.spawn;
        let area = |p: DVec3| {
            let d = p.with_y(0.0).distance(start.with_y(0.0));
            if d < 1200.0 { 0 } else if d < 2500.0 { 1 } else if d < 4000.0 { 2 } else { 3 }
        };
        let open = |x: f64, z: f64| {
            map.in_bounds(x, z)
                && map.water_at(x, z).is_none()
                && map.height_at(x, z) > 1.0
                && !map.dungeons.iter().any(|d| d.plinth_distance(x, z) < 40.0)
                && !map.strongholds.iter().any(|h| h.hole_distance(x, z) < 60.0)
                && !map.cities.iter().any(|c| c.contains(DVec3::new(x, 0.0, z)))
                && !map.warcamps.iter().any(|w| w.contains(DVec3::new(x, 0.0, z)))
                && !map.coves.iter().any(|c| c.contains(DVec3::new(x, 0.0, z)))
                && !map.settlements.iter().any(|s| s.center.distance(glam::DVec2::new(x, z)) < s.radius + 40.0)
        };
        let mut placed = 0;

        // Groups out in the wild: (kind or kinds, how many groups, group size, biomes).
        use worldgen::Biome::*;
        let wild: [(&[CreatureKind], usize, (i32, i32), &[worldgen::Biome]); 9] = [
            (&[CreatureKind::Wolf], 10, (3, 4), &[Forest, Taiga, Grassland, Tundra]),
            (&[CreatureKind::DireWolf], 4, (2, 4), &[Taiga, Tundra, Snow]),
            (&[CreatureKind::Bear], 6, (1, 1), &[Forest, Taiga, Alpine]),
            (&[CreatureKind::PolarBear], 4, (1, 2), &[Snow, Tundra]),
            (&[CreatureKind::Rat], 6, (3, 6), &[Swamp, Grassland, Forest, Beach]),
            (&[CreatureKind::GiantRat], 2, (1, 1), &[Swamp, Badlands]),
            (&[CreatureKind::Pixie], 6, (2, 4), &[Forest]),
            (&[CreatureKind::Ghoul], 5, (2, 4), &[Swamp, Badlands, Tundra]),
            (&[CreatureKind::Serpent], 5, (1, 1), &[Badlands, Steppe, Beach, Swamp]),
        ];
        let size = map.size();
        for (kinds, groups, (lo, hi), biomes) in wild {
            let mut made = 0;
            let mut tries = 0;
            while made < groups && tries < 3000 {
                tries += 1;
                let (x, z) = (rng.range(200.0, size as f32 - 200.0) as f64, rng.range(200.0, size as f32 - 200.0) as f64);
                if !open(x, z) || !biomes.contains(&map.biome_at(x, z)) || DVec3::new(x, 0.0, z).distance(start.with_y(0.0)) < 150.0 {
                    continue;
                }
                made += 1;
                let tier = area(DVec3::new(x, 0.0, z));
                for _ in 0..rng.int(lo, hi) {
                    let kind = *rng.pick(kinds);
                    let (px, pz) = (x + rng.range(-7.0, 7.0) as f64, z + rng.range(-7.0, 7.0) as f64);
                    if open(px, pz) {
                        self.spawn_creature(Spawn { tier, ..Spawn::new(kind, self.ground(px, pz), rng.range(0.0, std::f32::consts::TAU)) });
                        placed += 1;
                    }
                }
            }
        }

        // The society's camps: beast dens, troll camps, bandits, cultists, the undead, dragons.
        use worldgen::society::{Dragon, Foe};
        for camp in &map.society.camps {
            if camp.dungeon.is_some() || !camp.hostile {
                continue;
            }
            let cold = matches!(map.biome_at(camp.pos.x, camp.pos.y), Snow | Tundra | Alpine);
            for g in &camp.foes {
                let fixed = g.foe.fixed_tier().is_some() && g.foe != Foe::SeraphWarden;
                let tier = if g.foe == Foe::SeraphWarden { g.tier.max(worldgen::Tier::Veteran) as u8 } else if fixed { 0 } else { g.tier as u8 };
                for _ in 0..g.count {
                    let kind = match g.foe {
                        Foe::Bandit => {
                            let race = if rng.chance(0.75) { Race::Human } else { *rng.pick(&Race::ALL) };
                            let class = *rng.pick(&[Class::Warrior, Class::Warrior, Class::Assassin, Class::Mage]);
                            CreatureKind::Fighter(race, class)
                        }
                        Foe::Cultist => CreatureKind::Fighter(*rng.pick(&Race::ALL), if rng.chance(0.6) { Class::Mage } else { Class::Assassin }),
                        Foe::Undead => *rng.pick(&[CreatureKind::Ghoul, CreatureKind::Ghoul, CreatureKind::Skeleton, CreatureKind::SkeletonArcher]),
                        Foe::Wolf => if cold || tier >= 2 { CreatureKind::DireWolf } else { CreatureKind::Wolf },
                        Foe::Bear => if cold { CreatureKind::PolarBear } else { CreatureKind::Bear },
                        Foe::Spider | Foe::Boar => CreatureKind::Rat,
                        Foe::BabyTroll => CreatureKind::Troll(TrollAge::Young),
                        Foe::TeenTroll => CreatureKind::Troll(TrollAge::Teen),
                        Foe::AdultTroll => CreatureKind::Troll(TrollAge::Adult),
                        Foe::TrollKing => CreatureKind::Troll(TrollAge::King),
                        Foe::Dragon(d) => CreatureKind::Dragon(match d {
                            Dragon::Ruby => Breed::Ruby,
                            Dragon::Emerald => Breed::Emerald,
                            Dragon::Sapphire => Breed::Sapphire,
                            Dragon::Golden => Breed::Golden,
                        }),
                        Foe::SeraphWarden => CreatureKind::Warden,
                    };
                    let spread = 4.0 + kind.extent() * 1.5;
                    let (x, z) = (camp.pos.x + rng.range(-1.0, 1.0) as f64 * spread, camp.pos.y + rng.range(-1.0, 1.0) as f64 * spread);
                    if map.in_bounds(x, z) && map.water_at(x, z).is_none() {
                        let group = Some(Group::Camp(camp.id.0));
                        self.spawn_creature(Spawn { tier, group, ..Spawn::new(kind, self.ground(x, z), rng.range(0.0, std::f32::consts::TAU)) });
                        placed += 1;
                    }
                }
            }
        }

        // Orcs in their strongholds, goblins in their coves; on their feet, so walls and decks hold them.
        for (wi, camp) in map.warcamps.iter().enumerate() {
            let tier = area(camp.center);
            for _ in 0..rng.int(8, 13) {
                let class = *rng.pick(&[Class::Warrior, Class::Warrior, Class::Warrior, Class::Assassin, Class::Mage]);
                let a = rng.range(0.0, std::f32::consts::TAU) as f64;
                let r = rng.range(9.0, camp.radius as f32 - 8.0) as f64;
                let p = self.ground(camp.center.x + a.cos() * r, camp.center.z + a.sin() * r);
                self.spawn_creature(Spawn { tier, body: true, group: Some(Group::Warcamp(wi as u32)), ..Spawn::new(CreatureKind::Fighter(Race::Orc, class), p + DVec3::Y * 0.5, rng.range(0.0, std::f32::consts::TAU)) });
                placed += 1;
            }
        }
        for (ci, cove) in map.coves.iter().enumerate() {
            let tier = area(cove.center);
            let spots: Vec<DVec3> = cove
                .pieces
                .iter()
                .filter(|p| matches!(p.kind, worldgen::cove::CoveKind::Shack | worldgen::cove::CoveKind::Boss | worldgen::cove::CoveKind::Workshop | worldgen::cove::CoveKind::Shaman))
                .map(|p| p.pos)
                .collect();
            for k in 0..rng.int(8, 12) as usize {
                if spots.is_empty() {
                    break;
                }
                let class = *rng.pick(&[Class::Warrior, Class::Warrior, Class::Assassin, Class::Assassin, Class::Mage]);
                let at = spots[k % spots.len()];
                let yaw = rng.range(0.0, std::f32::consts::TAU);
                let p = at + DVec3::new((yaw as f64).sin() * 2.2, 0.6, (yaw as f64).cos() * 2.2);
                self.spawn_creature(Spawn { tier, body: true, group: Some(Group::Cove(ci as u32)), ..Spawn::new(CreatureKind::Fighter(Race::Goblin, class), p, yaw) });
                placed += 1;
            }
        }
        log::info!("spawned {placed} creatures in the world");

        // Crypts: their own skeletons, plus rats in the corridors and one giant rat.
        for (k, d) in map.dungeons.iter().enumerate() {
            for f in &d.foes {
                self.spawn_creature(Spawn { dungeon: Some(k), group: Some(Group::Dungeon(k as u32)), ..Spawn::new(foe_kind(f.foe), d.to_world(f.pos), f.yaw + d.yaw) });
            }
            for (i, f) in d.foes.iter().enumerate() {
                let off = glam::Vec3::new(rng.range(-1.2, 1.2), 0.0, rng.range(-1.2, 1.2));
                // Away from the entrance: none in with the first few foes.
                let kind = if i + 1 == d.foes.len() { CreatureKind::GiantRat } else if i >= 3 && i % 3 == 2 { CreatureKind::Rat } else { continue };
                self.spawn_creature(Spawn { dungeon: Some(k), group: Some(Group::Dungeon(k as u32)), ..Spawn::new(kind, d.to_world(f.pos + off), f.yaw + d.yaw) });
            }
            log::info!("{}: {} foes", d.name, d.foes.len());
        }
    }

    pub(crate) fn spawn_creature(&mut self, spawn: Spawn) {
        let e = self.spawn_entity(EntityKind::Creature(spawn.kind), spawn.pos, Quat::from_rotation_y(spawn.yaw));
        let _ = self.world.insert_one(e, Creature::new(spawn));
    }

    /// A soldier's blow landing on a soldier of the other army.
    fn soldier_strike(&mut self, s: &Strike) {
        let Ok((t, c)) = self.world.query_one_mut::<(&Transform, &mut Creature)>(s.target) else { return };
        let to = t.pos - s.from;
        let flat = to.with_y(0.0);
        if c.dead.is_some() || flat.length() > s.reach + 0.6 || to.y.abs() > 2.0 || s.facing.dot(flat.normalize_or_zero()) < 0.3 {
            return;
        }
        let st = c.stats();
        let dmg = s.raw * level_factor(s.level, st.level) * crate::combat::armor_factor(st.armor);
        c.damage(dmg, dmg * 0.6, false);
        if c.target.is_none() {
            c.target = Some(s.attacker);
        }
        c.awake = true;
    }

    /// Wakes idle creatures near a fight.
    pub(crate) fn alert(&mut self, at: DVec3, attacker: Entity) {
        for (t, c) in self.world.query_mut::<(&Transform, &mut Creature)>() {
            if c.dead.is_none() && c.target.is_none() && c.kind != CreatureKind::Dummy && t.pos.distance(at) < 14.0 {
                c.target = Some(attacker);
                c.awake = true;
            }
        }
    }

    pub(crate) fn step_creatures(&mut self, dt: f32) {
        let players: Vec<Seen> = self
            .world
            .query_mut::<(Entity, &Transform, &Fighter)>()
            .into_iter()
            .filter(|(_, _, f)| f.dead.is_none())
            .map(|(e, t, f)| Seen { entity: e, pos: t.pos, vel: f.vel, hide: noticeable(f) })
            .collect();
        // Battles: each side's soldiers look for the other side; the enemy army also goes for players.
        let mut armies: std::collections::HashMap<u32, (Vec<Seen>, Vec<Seen>)> = std::collections::HashMap::new();
        for (e, t, c) in self.world.query_mut::<(Entity, &Transform, &Creature)>() {
            if let Some(Group::Army(q)) = c.spawn.group
                && c.dead.is_none()
            {
                let sides = armies.entry(q).or_insert_with(|| (Vec::new(), players.clone()));
                let seen = Seen { entity: e, pos: t.pos, vel: DVec3::ZERO, hide: 1.0 };
                if c.spawn.ally {
                    sides.1.push(seen)
                } else {
                    sides.0.push(seen)
                }
            }
        }
        let map = self.map.clone();
        let colliders = self.colliders.clone();
        let towns: Vec<(glam::DVec2, f64)> = map.settlements.iter().map(|s| (s.center, s.radius + 8.0)).collect();
        let in_town = |p: DVec3| towns.iter().any(|(c, r)| c.distance(glam::DVec2::new(p.x, p.z)) < *r);
        let sees = |a: DVec3, b: DVec3| colliders.trace(&map, a, b, 0.45).is_none();
        let mut strikes: Vec<Strike> = Vec::new();
        let mut shots: Vec<Shot> = Vec::new();
        let mut despawn: Vec<(Entity, Spawn)> = Vec::new();
        let mut alerts: Vec<(DVec3, Entity)> = Vec::new();
        let mut sneakers: std::collections::HashSet<Entity> = std::collections::HashSet::new();
        let mut fallen: Vec<(Group, bool)> = Vec::new();
        let riders: std::collections::HashMap<Entity, (DVec3, f32)> =
            self.world.query_mut::<(Entity, &Transform, &Fighter)>().into_iter().filter(|(_, _, f)| f.mount.is_some()).map(|(e, t, f)| (e, (t.pos, f.yaw))).collect();
        let near: Vec<(Entity, DVec3)> = players.iter().map(|p| (p.entity, p.pos)).collect();
        let rng = &mut self.rng;

        for (e, t, c) in self.world.query_mut::<(Entity, &mut Transform, &mut Creature)>() {
            if !c.spawn.tame && c.target.is_none() && c.dead.is_none() && !players.iter().any(|p| p.pos.distance(t.pos) < ACTIVE_RANGE) {
                continue;
            }
            c.hurt = (c.hurt - dt).max(0.0);
            c.slowed = (c.slowed - dt).max(0.0);
            c.feared = (c.feared - dt).max(0.0);
            c.attacking = (c.attacking - dt).max(0.0);
            c.cooldown = (c.cooldown - dt).max(0.0);
            c.since_hit += dt;
            c.moving = false;
            let st = c.stats();
            if c.since_hit > 2.0 {
                c.poise = (c.poise + st.poise * 0.25 * dt).min(st.poise);
            }
            if let Some(timer) = &mut c.dead {
                if !c.fallen {
                    c.fallen = true;
                    if let Some(g) = c.spawn.group {
                        fallen.push((g, c.spawn.ally));
                    }
                    if !c.spawn.tame {
                        c.loot = crate::loot::corpse_loot(c.kind, c.spawn.tier, rng);
                    }
                }
                *timer += dt;
                if c.body.is_none() {
                    t.rot = Quat::from_rotation_y(c.yaw) * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
                    t.pos.y = map.height_at(t.pos.x, t.pos.z) as f64 + 0.3;
                }
                // A corpse with something on it stays until searched (for a while).
                if *timer > CORPSE_SECS && (c.loot.is_empty() || *timer > crate::loot::CORPSE_LOOT_SECS) {
                    despawn.push((e, c.spawn));
                }
                continue;
            }
            if crate::steeds::is_steed(c.kind) && !c.spawn.tame {
                crate::steeds::step_steed(c, t, dt, rng, &map, &riders, &near);
                continue;
            }
            if c.kind == CreatureKind::Dummy {
                if c.since_hit > 4.0 && c.health < st.health {
                    c.health = (c.health + 60.0 * dt).min(st.health);
                }
                continue;
            }
            if c.spawn.tame {
                show(c, dt, rng);
                t.rot = Quat::from_rotation_y(c.yaw);
                t.pos.y = map.height_at(t.pos.x, t.pos.z) as f64 - if c.burrowed { BURROW_DEPTH } else { 0.0 };
                continue;
            }
            c.ward_left = (c.ward_left - dt).max(0.0);
            if c.ward_left <= 0.0 {
                c.ward = 0.0;
            }
            let fight = style(c.kind);
            // Trolls heal even in a fight, unless hit often.
            if matches!(c.kind, CreatureKind::Troll(_)) && c.since_hit > 3.0 {
                c.health = (c.health + st.health * 0.015 * dt).min(st.health);
            }
            let dungeon = c.spawn.dungeon.and_then(|k| map.dungeons.get(k));
            let eye = t.pos + DVec3::Y * 1.5;

            let soldier = match c.spawn.group {
                Some(Group::Army(q)) => armies.get(&q).map(|sides| if c.spawn.ally { &sides.0 } else { &sides.1 }),
                _ => None,
            };
            let pool: &[Seen] = soldier.map_or(&players[..], |v| &v[..]);
            let wake = if soldier.is_some() { 90.0 } else { st.wake };
            let valid = |p: &Seen| match dungeon {
                _ if soldier.is_some() => p.pos.distance(c.spawn.pos) < 140.0,
                Some(d) => d.tile_at(p.pos).is_some() && p.pos.distance(t.pos) < 55.0,
                None if c.spawn.person.is_some() => p.pos.distance(t.pos) < 40.0,
                None => !in_town(p.pos) && p.pos.distance(c.spawn.pos) < 70.0,
            };
            if c.target.is_some_and(|te| !pool.iter().any(|p| p.entity == te && valid(p))) {
                c.target = None;
                c.ai = Ai::Chase;
            }
            // How far this creature notices someone: shorter for the sneaking, shorter still behind its back.
            let (facing, here) = (c.facing(), t.pos);
            let notices = |p: &Seen| {
                let behind = p.hide < 1.0 && facing.dot((p.pos - here).with_y(0.0).normalize_or_zero()) < 0.0;
                wake * p.hide as f64 * if behind { 0.7 } else { 1.0 }
            };
            if c.target.is_none() {
                let found = pool
                    .iter()
                    .filter(|p| valid(p) && p.pos.distance(t.pos) < notices(p) && ((dungeon.is_none() && p.hide >= 1.0) || sees(eye, p.pos + DVec3::Y * 1.0)))
                    .min_by(|a, b| a.pos.distance(t.pos).total_cmp(&b.pos.distance(t.pos)));
                // Crouched near and unnoticed: practice.
                if found.is_none() && soldier.is_none() {
                    for p in pool.iter().filter(|p| p.hide < 1.0 && valid(p) && p.pos.distance(t.pos) < wake) {
                        sneakers.insert(p.entity);
                    }
                }
                if let Some(p) = found {
                    c.target = Some(p.entity);
                    c.awake = true;
                    c.ai = Ai::Chase;
                    c.cooldown = 0.4;
                    if soldier.is_none() {
                        alerts.push((t.pos, p.entity));
                    }
                }
            }
            // A sneaking player who slips well out of reach and stays there is lost.
            match c.target.and_then(|te| pool.iter().find(|p| p.entity == te)) {
                Some(p) if p.hide < 1.0 && c.since_hit > 3.0 && p.pos.distance(t.pos) > notices(p) * 1.8 => {
                    c.lost += dt;
                    if c.lost > 4.0 {
                        c.target = None;
                        c.ai = Ai::Chase;
                        c.lost = 0.0;
                    }
                }
                _ => c.lost = 0.0,
            }
            if c.target.is_none() && c.since_hit > 6.0 {
                c.health = (c.health + st.health * 0.1 * dt).min(st.health);
            }
            let target = c.target.and_then(|te| pool.iter().find(|p| p.entity == te));

            let speed_mul = if c.slowed > 0.0 { 0.45 } else { 1.0 };
            let mut wish = DVec3::ZERO;
            c.guarding = false;
            if c.feared > 0.0
                && let Some(p) = target
            {
                // Run from whoever scared it, no attacks.
                c.ai = Ai::Chase;
                wish = (t.pos - p.pos).with_y(0.0).normalize_or_zero() * st.speed;
                c.yaw = turn_toward(c.yaw, wish, 8.0 * dt);
            } else {
            match c.ai {
                Ai::Stagger(left) => {
                    c.ai = if left - dt <= 0.0 { Ai::Chase } else { Ai::Stagger(left - dt) };
                }
                Ai::Windup(left) => {
                    if let Some(p) = target {
                        c.yaw = turn_toward(c.yaw, p.pos - t.pos, 4.0 * dt);
                    }
                    if left - dt > 0.0 {
                        c.ai = Ai::Windup(left - dt);
                    } else {
                        c.attacking = 0.25;
                        if let Some(p) = target {
                            let heavy = matches!(fight, Style::Heavy | Style::Dragon) && c.chain == 0;
                            strikes.push(Strike { attacker: e, target: p.entity, raw: st.damage, level: st.level, from: t.pos, facing: c.facing(), reach: st.reach, heavy });
                        }
                        if matches!(fight, Style::Heavy) && c.chain == 0 && rng.chance(0.6) {
                            c.chain = 1;
                            c.ai = Ai::Windup(0.4);
                        } else if fight == Style::Burrower {
                            c.chain += 1;
                            c.ai = Ai::Recover(st.recover);
                        } else {
                            c.chain = 0;
                            c.ai = Ai::Recover(st.recover);
                        }
                    }
                }
                Ai::Recover(left) => {
                    if left - dt > 0.0 {
                        c.ai = Ai::Recover(left - dt);
                    } else {
                        c.ai = Ai::Chase;
                        c.cooldown = rng.range(0.25, 1.1);
                    }
                }
                Ai::Draw(left) => match target {
                    Some(p) => {
                        c.yaw = turn_toward(c.yaw, p.pos - t.pos, 5.0 * dt);
                        let aim_from = eye + c.facing() * 0.4;
                        if !sees(aim_from, p.pos + DVec3::Y * 1.3) {
                            c.ai = Ai::Chase;
                        } else if left - dt > 0.0 {
                            c.ai = Ai::Draw(left - dt);
                        } else {
                            let (kind, speed, gravity) = match fight {
                                Style::Caster(k) => (k, bolt_speed(k), false),
                                Style::Dragon => (ProjectileKind::Firebolt, 30.0, false),
                                _ => (ProjectileKind::Arrow, ARROW_SPEED, true),
                            };
                            let from = if fight == Style::Dragon { t.pos + (Quat::from_rotation_y(c.yaw) * (glam::Vec3::new(0.0, 3.2, 4.4) * c.kind.scale())).as_dvec3() } else { aim_from };
                            let flight = from.distance(p.pos) / speed;
                            let mut goal = p.pos + DVec3::Y * 1.2 + p.vel * flight * 0.8;
                            if gravity {
                                goal.y += 0.5 * 9.8 * flight * flight;
                            }
                            let aim = (goal - from).normalize();
                            // A dragon's breath is a fan of fire; everything else is one shot.
                            let fan: &[f64] = if fight == Style::Dragon { &[-0.24, -0.12, 0.0, 0.12, 0.24] } else { &[0.0] };
                            let side = DVec3::new(aim.z, 0.0, -aim.x).normalize_or_zero();
                            for &off in fan {
                                let spread = DVec3::new(rng.range(-1.0, 1.0) as f64, rng.range(-1.0, 1.0) as f64, rng.range(-1.0, 1.0) as f64) * 0.018;
                                let dir = (aim + side * off + spread).normalize();
                                shots.push(Shot {
                                    kind,
                                    from: from + dir * 0.3,
                                    vel: dir * speed,
                                    damage: if fight == Style::Dragon { st.damage * 0.4 } else { st.damage },
                                    owner: e,
                                    level: st.level,
                                    hostile: true,
                                    skill: None,
                                });
                            }
                            if fight == Style::Dragon {
                                c.cooldown = rng.range(3.5, 5.5);
                            }
                            c.ai = Ai::Recover(st.recover);
                        }
                    }
                    None => c.ai = Ai::Chase,
                },
                Ai::Dash(left) => match target {
                    Some(p) => {
                        let flat = (p.pos - t.pos).with_y(0.0);
                        c.yaw = turn_toward(c.yaw, flat, 10.0 * dt);
                        wish = flat.normalize_or_zero() * st.speed * 2.4;
                        if flat.length() <= st.reach * 0.8 || left - dt <= 0.0 {
                            c.ai = Ai::Windup(st.windup);
                        } else {
                            c.ai = Ai::Dash(left - dt);
                        }
                    }
                    None => c.ai = Ai::Chase,
                },
                Ai::Idle | Ai::Chase => match target {
                    Some(p) => {
                        let to = p.pos - t.pos;
                        let flat = to.with_y(0.0);
                        let dist = flat.length();
                        let close_y = to.y.abs() < 1.6 + c.kind.extent() * 0.3;
                        let ranged = match fight {
                            Style::Caster(_) => Some((22.0, 7.0)),
                            Style::Archer => Some((26.0, 6.0)),
                            _ => None,
                        };
                        if fight == Style::Burrower {
                            if c.burrowed {
                                // Under the ground: close in fast, burst out underneath.
                                wish = flat.normalize_or_zero() * st.speed * 1.2;
                                if dist < 3.0 {
                                    c.burrowed = false;
                                    c.chain = 0;
                                    c.ai = Ai::Windup(st.windup);
                                }
                            } else if c.chain >= 2 || dist > 9.0 {
                                c.burrowed = true;
                                c.cooldown = 1.0;
                            } else {
                                c.yaw = turn_toward(c.yaw, flat, 5.0 * dt);
                                if dist <= st.reach && c.cooldown <= 0.0 {
                                    c.ai = Ai::Windup(st.windup * 0.7);
                                }
                            }
                        } else if fight == Style::Dragon && dist > st.reach && dist < 26.0 && c.cooldown <= 0.0 && sees(eye + DVec3::Y * 1.5, p.pos + DVec3::Y * 1.3) {
                            c.yaw = turn_toward(c.yaw, flat, 4.0 * dt);
                            c.ai = Ai::Draw(1.1);
                        } else if fight == Style::Assassin && dist > 3.5 && dist < 10.0 && c.cooldown <= 0.0 {
                            c.ai = Ai::Dash(0.6);
                        } else if let Some((far, near)) = ranged {
                            let clear = dist < far && sees(eye, p.pos + DVec3::Y * 1.3);
                            if clear && dist > 3.5 && c.cooldown <= 0.0 {
                                c.ai = Ai::Draw(st.windup);
                            } else if clear && dist < near {
                                wish = -flat.normalize_or_zero() * st.speed * 0.8;
                                c.yaw = turn_toward(c.yaw, flat, 6.0 * dt);
                            } else if !clear {
                                let goal = dungeon.and_then(|d| route(d, t.pos, p.pos)).unwrap_or(p.pos);
                                wish = (goal - t.pos).with_y(0.0).normalize_or_zero() * st.speed;
                            } else {
                                c.yaw = turn_toward(c.yaw, flat, 6.0 * dt);
                            }
                        } else if dist <= st.reach * 0.85 && close_y && c.cooldown <= 0.0 {
                            c.ai = Ai::Windup(st.windup);
                        } else if dist <= st.reach * 0.9 && close_y {
                            c.yaw = turn_toward(c.yaw, flat, 6.0 * dt);
                            let (flip, circle) = if fight == Style::Assassin { (0.03, 0.8) } else { (0.01, 0.35) };
                            if rng.chance(flip) {
                                c.strafe = -c.strafe;
                            }
                            let side = DVec3::new(flat.z, 0.0, -flat.x).normalize_or_zero();
                            wish = side * c.strafe as f64 * st.speed * circle;
                            c.guarding = c.kind == CreatureKind::SkeletonGuard;
                        } else {
                            let goal = dungeon.and_then(|d| route(d, t.pos, p.pos)).unwrap_or(p.pos);
                            wish = (goal - t.pos).with_y(0.0).normalize_or_zero() * st.speed;
                            c.guarding = c.kind == CreatureKind::SkeletonGuard && dist < 6.0;
                        }
                        if wish.length_squared() > 0.01 && ranged.is_none() {
                            c.yaw = turn_toward(c.yaw, wish, 8.0 * dt);
                        }
                    }
                    None => {
                        let home = c.spawn.pos;
                        if dungeon.is_some() {
                            if t.pos.with_y(0.0).distance(home.with_y(0.0)) > 1.0 {
                                let goal = dungeon.and_then(|d| route(d, t.pos, home)).unwrap_or(home);
                                wish = (goal - t.pos).with_y(0.0).normalize_or_zero() * st.speed * 0.6;
                                c.yaw = turn_toward(c.yaw, wish, 6.0 * dt);
                            } else {
                                c.awake = false;
                                c.ai = Ai::Idle;
                                c.yaw = turn_toward(c.yaw, DVec3::new((c.spawn.yaw as f64).sin(), 0.0, (c.spawn.yaw as f64).cos()), 3.0 * dt);
                            }
                        } else {
                            c.wander_timer -= dt;
                            if c.wander_timer <= 0.0 {
                                c.wander_timer = rng.range(4.0, 10.0);
                                let a = rng.range(0.0, std::f32::consts::TAU) as f64;
                                let r = rng.range(0.0, 18.0) as f64;
                                c.wander = Some(home + DVec3::new(a.cos() * r, 0.0, a.sin() * r));
                            }
                            let goal = c.wander.unwrap_or(home);
                            let to = (goal - t.pos).with_y(0.0);
                            if to.length() > 1.0 {
                                let speed = if t.pos.distance(home) > 40.0 { 5.0 } else { 1.8 };
                                wish = to.normalize() * speed;
                                c.yaw = turn_toward(c.yaw, wish, 6.0 * dt);
                            }
                        }
                    }
                },
            }
            }

            let wish = wish * speed_mul;
            c.moving = wish.length_squared() > 0.1;
            let push = std::mem::take(&mut c.push);
            match &mut c.body {
                Some(body) => {
                    body.vel += push.as_vec3();
                    body.update(&map, &colliders, &[], &MoveInput { wish: wish.as_vec3(), jump: false }, dt);
                    t.pos = body.feet;
                }
                None => {
                    let next = t.pos + wish * dt as f64 + push * 0.25 + c.shove.with_y(0.0) * dt as f64;
                    c.shove *= (1.0 - 3.5 * dt as f64).max(0.0);
                    if map.in_bounds(next.x, next.z) && map.water_at(next.x, next.z).is_none() && !in_town(next) {
                        t.pos = next;
                    }
                    t.pos.y = map.height_at(t.pos.x, t.pos.z) as f64 - if c.burrowed { BURROW_DEPTH } else { 0.0 };
                }
            }
            t.rot = Quat::from_rotation_y(c.yaw);
        }

        self.separate();
        for e in sneakers {
            if let Ok(mut f) = self.world.get::<&mut crate::combat::Fighter>(e) {
                f.train(Some(crate::items::Skill::Sneak), SNEAK_PRACTICE * dt);
            }
        }
        for (at, who) in alerts {
            self.alert(at, who);
        }
        for s in strikes {
            let Some((pos, level)) = self.world.query_one_mut::<(&Transform, &Fighter)>(s.target).ok().map(|(t, f)| (t.pos, f.level)) else {
                self.soldier_strike(&s);
                continue;
            };
            let to = pos - s.from;
            let flat = to.with_y(0.0);
            if flat.length() > s.reach + 0.45 || to.y.abs() > 2.0 || s.facing.dot(flat.normalize_or_zero()) < 0.35 {
                continue;
            }
            self.hit_player(s.target, s.raw * level_factor(s.level, level), s.attacker, s.from, true, s.heavy);
        }
        for s in shots {
            self.spawn_shot(s);
        }
        for (g, ally) in fallen {
            self.fallen(g, ally);
        }
        for (e, spawn) in despawn {
            let _ = self.world.despawn(e);
            if let Some(n) = spawn.person {
                self.society.npcs[n as usize].alive = false;
                continue;
            }
            if spawn.group.is_some_and(|g| !g.respawns()) {
                continue;
            }
            let wait = if spawn.dungeon.is_some() {
                DUNGEON_RESPAWN
            } else if spawn.group.is_some_and(|g| g.is_lair()) {
                CAMP_RESPAWN
            } else {
                WOLF_RESPAWN
            };
            self.respawns.push((wait, spawn));
        }
    }

    /// Keeps creatures that walk with a body from standing inside each other.
    fn separate(&mut self) {
        let bodies: Vec<(Entity, DVec3)> = self
            .world
            .query_mut::<(Entity, &Creature)>()
            .into_iter()
            .filter(|(_, c)| c.dead.is_none() && c.body.is_some())
            .map(|(e, c)| (e, c.body.as_ref().unwrap().feet))
            .collect();
        let mut pushes: Vec<(Entity, DVec3)> = Vec::new();
        for (i, a) in bodies.iter().enumerate() {
            for b in &bodies[i + 1..] {
                let d = (a.1 - b.1).with_y(0.0);
                let len = d.length();
                if len < 0.8 && len > 1e-4 && (a.1.y - b.1.y).abs() < 1.5 {
                    let p = d / len * (0.8 - len) * 0.5;
                    pushes.push((a.0, p));
                    pushes.push((b.0, -p));
                }
            }
        }
        for (e, p) in pushes {
            if let Ok((t, c)) = self.world.query_one_mut::<(&mut Transform, &mut Creature)>(e)
                && let Some(body) = &mut c.body
            {
                body.feet += p;
                t.pos = body.feet;
            }
        }
    }
}
