use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use glam::{DVec3, Quat};
use net::{ClientId, ClientMsg, EntityKind, EntityState, GameEvent, PROTOCOL_VERSION, PropKind, ServerEvent, ServerMsg, ServerTransport, Snapshot, WorldInfo};
use worldgen::WorldMap;
use worldgen::rng::Rng;

use crate::ai::{Creature, Spawn};
use crate::combat::Fighter;
use crate::items::{self, ItemId};
use crate::physics::Colliders;

#[derive(Debug, Clone)]
pub struct SimConfig {
    pub world_name: String,
    pub tick_rate: u32,
    pub day_length_secs: f32,
    /// Where the world is saved (on quit, every few minutes and when asked), if anywhere.
    pub save_path: Option<std::path::PathBuf>,
    /// Load the save at `save_path` when starting.
    pub resume: bool,
}

impl Default for SimConfig {
    fn default() -> Self {
        Self { world_name: "Testland".into(), tick_rate: 30, day_length_secs: 48.0 * 60.0, save_path: None, resume: false }
    }
}

pub(crate) struct NetId(pub u64);
pub(crate) struct Transform {
    pub pos: DVec3,
    pub rot: Quat,
}
pub(crate) struct Kind(pub EntityKind);
struct Spin(f32);
struct Bob {
    base: f64,
    amp: f64,
    phase: f64,
}
struct Door {
    closed_yaw: f32,
    open: bool,
    angle: f32,
}
pub(crate) struct Chest {
    pub open: bool,
    pub loot: Vec<ItemId>,
    /// Holds what a quest is after: only its player (by name) can open it.
    pub quest: Option<(String, u32)>,
}

const DOOR_SPEED: f32 = 3.0;
const INTERACT_RANGE: f64 = 4.0;

pub struct Sim {
    pub cfg: SimConfig,
    pub map: Arc<WorldMap>,
    pub(crate) world: hecs::World,
    pub(crate) colliders: Arc<Colliders>,
    pub(crate) rng: Rng,
    pub(crate) respawns: Vec<(f32, Spawn)>,
    pub(crate) history: VecDeque<(u64, Vec<(hecs::Entity, DVec3, Quat)>)>,
    pub(crate) outbox: Vec<(ClientId, ServerMsg)>,
    /// The chest, barrel or corpse each player has open.
    pub(crate) looting: HashMap<ClientId, hecs::Entity>,
    pub tick: u64,
    pub time_of_day: f32,
    pub(crate) players: HashMap<ClientId, hecs::Entity>,
    pub(crate) names: HashMap<ClientId, String>,
    /// The world's people and their opinions, changed by play.
    pub(crate) society: worldgen::society::Society,
    pub(crate) talks: crate::folk::Talks,
    pub(crate) quests: crate::quest::Quests,
    /// Players who are not here now, as they were when they left or when the world was loaded.
    pub(crate) saved_players: HashMap<String, crate::save::PlayerSave>,
    /// Play time before this session, from the save.
    pub(crate) played: f64,
    autosave: f32,
    next_id: u64,
    pub(crate) spawn: DVec3,
    pub(crate) spawn_dir: DVec3,
}

impl Sim {
    pub fn new(cfg: SimConfig, map: Arc<WorldMap>) -> Self {
        let [sx, sy, sz] = map.spawn;
        let spawn = DVec3::new(sx as f64, sy as f64, sz as f64);
        let spawn_dir = map
            .settlements
            .first()
            .map(|t| DVec3::new(t.center.x - spawn.x, 0.0, t.center.y - spawn.z).normalize_or(DVec3::Z))
            .unwrap_or(DVec3::Z);
        let society = map.society.clone();
        let mut sim = Self {
            cfg,
            colliders: Arc::new(Colliders::for_world(&map)),
            rng: Rng::new(map.cfg.seed ^ 0x5EED),
            map,
            world: hecs::World::new(),
            respawns: Vec::new(),
            history: VecDeque::new(),
            outbox: Vec::new(),
            looting: HashMap::new(),
            tick: 0,
            time_of_day: 0.42,
            players: HashMap::new(),
            names: HashMap::new(),
            society,
            talks: Default::default(),
            quests: Default::default(),
            saved_players: HashMap::new(),
            played: 0.0,
            autosave: crate::save::AUTOSAVE,
            next_id: 1,
            spawn,
            spawn_dir,
        };
        if sim.map.settlements.is_empty() {
            sim.build_test_scene();
        }
        sim.spawn_doors();
        sim.spawn_chests();
        sim.spawn_creatures();
        sim.spawn_steeds();
        sim.spawn_containers();
        sim.spawn_folk();
        if sim.cfg.resume
            && let Some(path) = sim.cfg.save_path.clone()
            && let Err(e) = sim.load(&path)
        {
            log::warn!("could not load the save: {e}");
        }
        sim
    }

    pub(crate) fn spawn_entity(&mut self, kind: EntityKind, pos: DVec3, rot: Quat) -> hecs::Entity {
        let id = self.next_id;
        self.next_id += 1;
        self.world.spawn((NetId(id), Kind(kind), Transform { pos, rot }))
    }

    pub(crate) fn ground(&self, x: f64, z: f64) -> DVec3 {
        DVec3::new(x, self.map.height_at(x, z) as f64, z)
    }

    fn spawn_doors(&mut self) {
        let map = self.map.clone();
        for town in &map.settlements {
            for b in &town.buildings {
                for d in worldgen::blueprint::building(b).doors {
                    let yaw = b.yaw + d.yaw;
                    let e = self.spawn_entity(EntityKind::Door, b.to_world(d.hinge), Quat::from_rotation_y(yaw));
                    let _ = self.world.insert_one(e, Door { closed_yaw: yaw, open: false, angle: 0.0 });
                }
            }
        }
        for dg in &map.dungeons {
            let (origin, base) = (dg.crypt_origin(), dg.crypt_yaw());
            for d in dg.crypt().doors {
                let yaw = base + d.yaw;
                let hinge = origin + (Quat::from_rotation_y(base) * d.hinge).as_dvec3();
                let e = self.spawn_entity(EntityKind::Door, hinge, Quat::from_rotation_y(yaw));
                let _ = self.world.insert_one(e, Door { closed_yaw: yaw, open: false, angle: 0.0 });
            }
        }
    }

    fn spawn_chests(&mut self) {
        let map = self.map.clone();
        let loot: Vec<ItemId> = ["barrow_blade", "barrow_greatsword", "steel_shield", "steel_helm", "steel_cuirass"].iter().filter_map(|k| items::find(k)).collect();
        for d in &map.dungeons {
            let (pos, yaw) = d.chest;
            let e = self.spawn_entity(EntityKind::Chest, d.to_world(pos), Quat::from_rotation_y(yaw + d.yaw));
            let _ = self.world.insert_one(e, Chest { open: false, loot: loot.clone(), quest: None });
        }
    }

    /// A small shrine near the spawn point, used when the world has no towns.
    fn build_test_scene(&mut self) {
        let center = self.spawn + DVec3::new(0.0, 0.0, -25.0);
        for i in 0..8 {
            let a = i as f64 / 8.0 * std::f64::consts::TAU;
            let p = self.ground(center.x + a.cos() * 10.0, center.z + a.sin() * 10.0);
            self.spawn_entity(EntityKind::Prop(PropKind::Pillar), p - DVec3::Y * 0.3, Quat::IDENTITY);
        }
        let base = self.map.height_at(center.x, center.z) as f64;
        let orb = self.spawn_entity(EntityKind::Prop(PropKind::Orb), DVec3::new(center.x, base + 3.0, center.z), Quat::IDENTITY);
        let _ = self.world.insert(orb, (Spin(0.8), Bob { base: base + 3.0, amp: 0.6, phase: 0.0 }));
    }

    pub fn world_info(&self) -> WorldInfo {
        WorldInfo { seed: self.map.cfg.seed, name: self.cfg.world_name.clone(), spawn: self.spawn }
    }

    fn fighter(&mut self, client: ClientId) -> Option<hecs::RefMut<'_, Fighter>> {
        let e = *self.players.get(&client)?;
        self.world.get::<&mut Fighter>(e).ok()
    }

    pub fn handle(&mut self, event: ServerEvent, out: &mut dyn ServerTransport) {
        match event {
            ServerEvent::Connected(c) => log::info!("client {c} connected"),
            ServerEvent::Disconnected(c) => {
                self.remember_player(c);
                if let Some(e) = self.players.remove(&c) {
                    let _ = self.world.despawn(e);
                }
                for f in self.world.query_mut::<&mut crate::folk::Folk>() {
                    if f.talking == Some(c) {
                        f.talking = None;
                    }
                }
                self.names.remove(&c);
                log::info!("client {c} disconnected");
            }
            ServerEvent::Message(c, msg) => match msg {
                ClientMsg::Hello { version, name, character } => {
                    if version != PROTOCOL_VERSION {
                        out.send(c, ServerMsg::Rejected { reason: format!("protocol {version}, host runs {PROTOCOL_VERSION}") });
                        return;
                    }
                    let e = self.spawn_entity(EntityKind::Player, self.spawn, Quat::IDENTITY);
                    let mut fighter = Fighter::new(c);
                    fighter.height = character.height.clamp(0.8, 3.5);
                    fighter.race = character.race.clone();
                    // Developer shortcut: every item, every skill at 100, level 25.
                    if std::env::var_os("LUNGJA_ALL_ITEMS").is_some() {
                        fighter.bag = crate::pack::everything(&fighter.worn);
                        fighter.attr.carry = 100_000.0;
                        for s in items::Skill::ALL {
                            fighter.skills.set(s, crate::stats::MAX_SKILL);
                        }
                        fighter.level = 25;
                        fighter.health = fighter.max_health();
                        fighter.stamina = fighter.max_stamina();
                        fighter.mana = fighter.max_mana();
                    }
                    let _ = self.world.insert_one(e, fighter);
                    self.players.insert(c, e);
                    self.names.insert(c, name.clone());
                    let id = self.world.get::<&NetId>(e).unwrap().0;
                    log::info!("{name} ({}, {:.2} m) joined as entity {id}", character.race, character.height);
                    out.send(c, ServerMsg::Welcome { player: id, tick_rate: self.cfg.tick_rate, world: self.world_info() });
                    self.restore_player(c, e);
                    self.send_journal(c);
                }
                ClientMsg::PlayerState { pos, yaw, pitch, roll, sprint, crouch, view_tick } => {
                    let tick = self.tick as f64;
                    if let Some(&e) = self.players.get(&c)
                        && let Ok((t, f)) = self.world.query_one_mut::<(&mut Transform, &mut Fighter)>(e)
                        && f.dead.is_none()
                    {
                        let vel = (pos - t.pos) * self.cfg.tick_rate as f64;
                        f.vel = if vel.length() < 30.0 { f.vel.lerp(vel, 0.5) } else { DVec3::ZERO };
                        f.view_lag = (tick - view_tick).clamp(0.0, 20.0);
                        t.pos = pos;
                        // A bird banks and pitches with its flight; everyone else stays upright.
                        t.rot = if f.form == Some(net::Form::Bird) {
                            Quat::from_rotation_y(-yaw) * Quat::from_rotation_x(pitch) * Quat::from_rotation_z(roll)
                        } else {
                            Quat::from_rotation_y(-yaw)
                        };
                        f.yaw = yaw;
                        f.pitch = pitch;
                        f.sprint = sprint && (f.mount.is_some() || !f.encumbered());
                        f.crouch = crouch && !sprint;
                    }
                }
                ClientMsg::Interact { entity } => self.interact(c, entity),
                ClientMsg::Hand { hand, down } => {
                    if let Some(mut f) = self.fighter(c) {
                        f.press(hand as usize, down);
                    }
                }
                ClientMsg::SelectSlot(slot) => {
                    if let Some(mut f) = self.fighter(c) {
                        // Taking up your weapons means taking back your own shape.
                        f.shift(None);
                        f.select(slot as usize);
                    }
                }
                ClientMsg::Unshift => {
                    let riding = self.fighter(c).is_some_and(|f| f.mount.is_some());
                    if !riding && let Some(mut f) = self.fighter(c) {
                        f.shift(None);
                    }
                }
                ClientMsg::Take { index } => self.take(c, Some(index)),
                ClientMsg::TakeAll => self.take(c, None),
                ClientMsg::Leave { index } => self.leave(c, index),
                ClientMsg::CloseContainer => self.close_container(c),
                ClientMsg::Dismount => {
                    if let Some(&e) = self.players.get(&c) {
                        self.dismount(e);
                    }
                }
                ClientMsg::Fall { speed } => {
                    if let Some(mut f) = self.fighter(c) {
                        f.fall(speed.min(100.0));
                    }
                }
                ClientMsg::Equip { slot, hand, item } => {
                    if let Some(mut f) = self.fighter(c)
                        && (slot as usize) < items::SLOTS
                        && hand < 2
                        && item.is_none_or(|i| f.owns(i) && items::get(i).is_some_and(|d| f.can_use(d)))
                    {
                        items::equip(&mut f.loadouts[slot as usize], hand as usize, item);
                        f.hands = Default::default();
                    }
                }
                ClientMsg::Wear { slot, item } => {
                    if let Some(mut f) = self.fighter(c) {
                        match item {
                            None => f.move_item(net::Place::Worn(slot), None),
                            Some(i) => {
                                if let Some(at) = f.bag.iter().position(|s| *s == Some(i)) {
                                    f.move_item(net::Place::Bag(at as u16), Some(net::Place::Worn(slot)));
                                }
                            }
                        }
                    }
                }
                ClientMsg::Move { from, to } => {
                    if let Some(mut f) = self.fighter(c) {
                        f.move_item(from, to);
                    }
                }
                ClientMsg::AcceptQuest(id) => self.accept_quest(c, id),
                ClientMsg::Save => {
                    let ok = self.save(false);
                    self.outbox.push((c, ServerMsg::Event(GameEvent::Saved { ok })));
                }
                ClientMsg::AbandonQuest(id) => self.abandon_quest(c, id),
                ClientMsg::Dodge => {
                    if let Some(mut f) = self.fighter(c) {
                        f.dodge();
                    }
                }
                ClientMsg::Talk { entity } => self.talk(c, entity),
                ClientMsg::Said { entity, acts } => self.said(c, entity, acts),
                ClientMsg::TalkEnd { entity, memory } => self.talk_end(c, entity, memory),
                ClientMsg::Goodbye => self.handle(ServerEvent::Disconnected(c), out),
            },
        }
    }

    fn interact(&mut self, client: ClientId, target: u64) {
        let Some(&player) = self.players.get(&client) else { return };
        if self.mount(player, target) || self.open_container(client, player, target) {
            return;
        }
        let Ok(from) = self.world.get::<&Transform>(player).map(|t| t.pos) else { return };
        for (id, t, door) in self.world.query_mut::<(&NetId, &Transform, &mut Door)>() {
            if id.0 == target && t.pos.distance(from) <= INTERACT_RANGE {
                door.open = !door.open;
            }
        }
    }

    /// A chest holding what a quest is after, which only that player can open. Returns its net id.
    pub(crate) fn spawn_quest_chest(&mut self, pos: DVec3, owner: &str, quest: u32) -> u64 {
        let e = self.spawn_entity(EntityKind::Chest, pos, Quat::IDENTITY);
        let _ = self.world.insert_one(e, Chest { open: false, loot: Vec::new(), quest: Some((owner.to_string(), quest)) });
        self.world.get::<&NetId>(e).map(|n| n.0).unwrap_or(0)
    }

    pub fn step(&mut self) {
        let dt = 1.0 / self.cfg.tick_rate as f32;
        self.tick += 1;
        self.time_of_day = (self.time_of_day + dt / self.cfg.day_length_secs).fract();
        let t = self.tick as f64 * dt as f64;

        for (tr, spin) in self.world.query_mut::<(&mut Transform, &Spin)>() {
            tr.rot = Quat::from_rotation_y(spin.0 * dt) * tr.rot;
        }
        for (tr, door) in self.world.query_mut::<(&mut Transform, &mut Door)>() {
            let target = if door.open { worldgen::blueprint::DOOR_OPEN_ANGLE } else { 0.0 };
            let delta = (target - door.angle).clamp(-DOOR_SPEED * dt, DOOR_SPEED * dt);
            if delta != 0.0 {
                door.angle += delta;
                tr.rot = Quat::from_rotation_y(door.closed_yaw + door.angle);
            }
        }
        for (tr, bob) in self.world.query_mut::<(&mut Transform, &Bob)>() {
            tr.pos.y = bob.base + (t * 1.3 + bob.phase).sin() * bob.amp;
        }
        self.sync_mounts();
        self.check_containers();
        self.step_combat(dt);
        self.step_folk(dt);
        self.step_quests(dt);
        self.autosave -= dt;
        if self.autosave <= 0.0 {
            self.autosave = crate::save::AUTOSAVE;
            if !self.players.is_empty() {
                self.save(false);
            }
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot_near(true)
    }

    /// Creatures are only sent (if `near_only`) when someone is near enough to see them.
    pub(crate) fn snapshot_near(&self, near_only: bool) -> Snapshot {
        let players: Vec<DVec3> = self.world.query::<(&Transform, &Fighter)>().iter().map(|(t, _)| t.pos).collect();
        let near = |p: DVec3| players.iter().any(|q| q.distance(p) < 300.0);
        let entities = self
            .world
            .query::<(&NetId, &Kind, &Transform, Option<&Door>, Option<&Creature>, Option<&Chest>, Option<&Fighter>, Option<&crate::folk::Folk>)>()
            .iter()
            .filter(|(_, kind, t, _, creature, _, _, folk)| !near_only || (creature.is_none_or(|c| c.spawn.tame || near(t.pos)) && folk.is_none_or(|_| near(t.pos)) && (kind.0 != EntityKind::Barrel || near(t.pos))))
            .map(|(id, kind, t, door, creature, chest, fighter, folk)| {
                let (state, hp, level) = match (door, creature, chest, fighter) {
                    _ if folk.is_some() => (folk.unwrap().flags(), 255, 0),
                    (Some(d), ..) => (d.open as u16, 255, 0),
                    (_, Some(c), ..) => (c.flags(), c.hp(), c.stats().level as u8),
                    (_, _, Some(c), _) => (c.open as u16, 255, 0),
                    (.., Some(f)) => (f.flags(t.pos, &self.map), (f.health / f.max_health() * 255.0) as u8, f.level as u8),
                    _ => (0, 255, 0),
                };
                EntityState { id: id.0, kind: kind.0, pos: t.pos, rot: t.rot, state, hp, level }
            })
            .collect();
        Snapshot { tick: self.tick, time_of_day: self.time_of_day, entities }
    }

    /// Messages for individual clients: their status every tick, plus queued events.
    pub fn client_messages(&mut self) -> Vec<(ClientId, ServerMsg)> {
        let mut out = std::mem::take(&mut self.outbox);
        // Who is hunted: any living creature has them as its target.
        let hunted: std::collections::HashSet<hecs::Entity> = self.world.query_mut::<&crate::ai::Creature>().into_iter().filter(|c| c.dead.is_none()).filter_map(|c| c.target).collect();
        for (e, f) in self.world.query_mut::<(hecs::Entity, &Fighter)>() {
            let mut s = f.status();
            s.seen = hunted.contains(&e);
            out.push((f.client, ServerMsg::Status(s)));
        }
        out
    }

    pub fn player_count(&self) -> usize {
        self.players.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use net::{ClientTransport, PROTOCOL_VERSION};
    use worldgen::WorldConfig;

    fn pump(sim: &mut Sim, server: &mut net::local::LocalServer) {
        for ev in server.poll() {
            sim.handle(ev, server);
        }
    }

    /// A world with one player joined, and that player's entity.
    fn joined() -> (Sim, net::local::LocalServer, net::local::LocalClient, hecs::Entity) {
        let map = Arc::new(worldgen::generate(WorldConfig { seed: 3, size: 2048.0, ..Default::default() }, &|_, _| {}));
        let mut sim = Sim::new(SimConfig::default(), map);
        let (mut server, mut client) = net::local::pair();
        client.send(ClientMsg::Hello { version: PROTOCOL_VERSION, name: "test".into(), character: Default::default() });
        pump(&mut sim, &mut server);
        let e = *sim.players.values().next().expect("joined");
        (sim, server, client, e)
    }

    /// Open, dry, level ground well away from any town, nearest the spawn.
    fn open_ground(sim: &Sim) -> DVec3 {
        let map = &sim.map;
        let spawn = glam::DVec2::new(map.spawn[0] as f64, map.spawn[2] as f64);
        let size = map.size() as f64;
        let mut best: Option<(f64, DVec3)> = None;
        let mut z = 40.0;
        while z < size - 40.0 {
            let mut x = 40.0;
            while x < size - 40.0 {
                let p = glam::DVec2::new(x, z);
                let h = map.height_at(x, z);
                let level = (0..8).all(|d| {
                    let b = d as f64 * 0.785;
                    let (qx, qz) = (x + b.cos() * 20.0, z + b.sin() * 20.0);
                    (map.height_at(qx, qz) - h).abs() < 2.5 && map.water_at(qx, qz).is_none()
                });
                if h > 2.0 && level && !map.keeps_clear(x, z) && map.settlements.iter().all(|t| t.center.distance(p) > t.radius + 80.0) {
                    let d = p.distance(spawn);
                    if best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, DVec3::new(x, h as f64, z)));
                    }
                }
                x += 32.0;
            }
            z += 32.0;
        }
        best.expect("no open ground").1
    }

    fn creature_health(sim: &mut Sim, e: hecs::Entity) -> f32 {
        sim.world.get::<&crate::ai::Creature>(e).map(|c| c.health).unwrap_or(0.0)
    }

    fn spawn_wolf(sim: &mut Sim, p: DVec3, yaw: f32, tame: bool) -> hecs::Entity {
        let p = DVec3::new(p.x, sim.map.height_at(p.x, p.z) as f64, p.z);
        sim.spawn_creature(crate::ai::Spawn { tame, ..crate::ai::Spawn::new(net::CreatureKind::Wolf, p, yaw) });
        sim.world.query_mut::<(hecs::Entity, &crate::ai::Creature)>().into_iter().filter(|(_, c)| c.spawn.pos == p).map(|(e, _)| e).next().unwrap()
    }

    #[test]
    fn fireball_bursts_and_stones_spray() {
        let (mut sim, _server, _client, me) = joined();
        let at = open_ground(&sim);
        // Three wolves standing close together, 20 m off.
        let wolves: Vec<hecs::Entity> = (0..3).map(|k| spawn_wolf(&mut sim, at + DVec3::new(20.0, 0.0, k as f64 * 1.6 - 1.6), 0.0, true)).collect();
        let full: Vec<f32> = wolves.iter().map(|w| creature_health(&mut sim, *w)).collect();
        let eye = at + DVec3::Y * 1.6;
        let target = DVec3::new(at.x + 20.0, sim.map.height_at(at.x + 20.0, at.z) as f64 + 0.6, at.z);
        sim.spawn_shot(crate::combat::Shot { kind: net::ProjectileKind::Fireball, from: eye, vel: (target - eye).normalize() * 30.0, damage: 30.0, owner: me, level: 1, hostile: false, skill: Some(crate::items::Skill::Elementalism) });
        for _ in 0..40 {
            sim.step();
        }
        let hurt = wolves.iter().zip(&full).filter(|(w, f)| creature_health(&mut sim, **w) < **f).count();
        assert!(hurt >= 2, "the fireball's burst hurt only {hurt} of three wolves standing together");

        // Stones: one cast throws a spray of stones.
        {
            let mut f = sim.world.get::<&mut crate::combat::Fighter>(me).unwrap();
            let active = f.active;
            f.loadouts[active][crate::items::RIGHT] = crate::items::find("stones");
            f.mana = 100.0;
            f.hands[crate::items::RIGHT].held = true;
        }
        sim.step();
        let stones = sim.snapshot().entities.iter().filter(|e| e.kind == EntityKind::Projectile(net::ProjectileKind::Stone)).count();
        assert_eq!(stones, crate::items::STONES, "a cast of Stones threw {stones} stones");
    }

    #[test]
    fn a_meteor_called_indoors_falls_from_under_the_ceiling() {
        let (sim, _server, _client, _) = joined();
        let town = &sim.map.settlements[0];
        let b = town.buildings.iter().find(|b| b.kind == worldgen::settlement::BuildingKind::House).expect("a house");
        let floor = DVec3::new(b.pos.x, b.pos.y + 0.1, b.pos.z);
        let (from, speed) = crate::combat::meteor_origin(&sim.colliders, floor + DVec3::new(2.0, 1.6, 0.0), floor);
        assert!(from.y < b.pos.y + 12.0 && from.y > floor.y + 1.0, "an indoor meteor starts at {:.1}, the floor is at {:.1}", from.y, floor.y);
        assert!(speed < 40.0);
        // Outdoors it falls from high in the sky.
        let at = open_ground(&sim);
        let (from, _) = crate::combat::meteor_origin(&sim.colliders, at + DVec3::new(10.0, 1.6, 0.0), at);
        assert!(from.y > at.y + 40.0);
    }

    #[test]
    fn crouching_goes_unnoticed_where_standing_does_not() {
        for crouch in [false, true] {
            let (mut sim, mut server, mut client, _) = joined();
            let at = open_ground(&sim);
            let wake = crate::ai::stats_at(net::CreatureKind::Wolf, 0).wake;
            // Facing the player (west, toward -x), so being behind it does not help.
            let wolf = spawn_wolf(&mut sim, at + DVec3::new(wake * 0.75, 0.0, 0.0), -std::f32::consts::FRAC_PI_2, false);
            for _ in 0..30 {
                client.send(ClientMsg::PlayerState { pos: at, yaw: 0.0, pitch: 0.0, roll: 0.0, sprint: false, crouch, view_tick: 0.0 });
                pump(&mut sim, &mut server);
                sim.step();
            }
            let noticed = sim.world.get::<&crate::ai::Creature>(wolf).unwrap().target.is_some();
            assert_eq!(noticed, !crouch, "crouched: {crouch}, noticed: {noticed}");
        }
    }

    fn spawn_kind(sim: &mut Sim, kind: net::CreatureKind, p: DVec3, ally: bool) -> hecs::Entity {
        let p = DVec3::new(p.x, sim.map.height_at(p.x, p.z) as f64, p.z);
        sim.spawn_creature(crate::ai::Spawn { ally, ..crate::ai::Spawn::new(kind, p, 0.0) });
        sim.world.query_mut::<(hecs::Entity, &crate::ai::Creature)>().into_iter().filter(|(_, c)| c.spawn.pos == p).map(|(e, _)| e).next().unwrap()
    }

    fn place(sim: &Sim, e: hecs::Entity) -> DVec3 {
        sim.world.get::<&crate::world::Transform>(e).unwrap().pos
    }

    #[test]
    fn wind_throws_the_light_far_and_the_heavy_hardly() {
        let (mut sim, mut server, mut client, me) = joined();
        let at = open_ground(&sim);
        // The player stands well off, so neither turns to fight.
        let stand = at + DVec3::new(-70.0, 0.0, 0.0);
        client.send(ClientMsg::PlayerState { pos: DVec3::new(stand.x, sim.map.height_at(stand.x, stand.z) as f64, stand.z), yaw: 0.0, pitch: 0.0, roll: 0.0, sprint: false, crouch: true, view_tick: 0.0 });
        pump(&mut sim, &mut server);
        let wolf = spawn_kind(&mut sim, net::CreatureKind::Wolf, at, false);
        let king = spawn_kind(&mut sim, net::CreatureKind::Troll(net::TrollAge::King), at + DVec3::new(0.0, 0.0, 30.0), false);
        assert!(crate::ai::weight(net::CreatureKind::Pixie) < crate::ai::weight(net::CreatureKind::Wolf));
        assert!(crate::ai::weight(net::CreatureKind::Wolf) < crate::ai::weight(net::CreatureKind::Troll(net::TrollAge::King)));
        let (w0, k0) = (place(&sim, wolf), place(&sim, king));
        // A gust bursting just west of each.
        sim.burst(w0 - DVec3::new(1.0, 0.0, 0.0), net::BurstKind::Wind, 3.0, 1.0, None, me);
        sim.burst(k0 - DVec3::new(1.0, 0.0, 0.0), net::BurstKind::Wind, 3.0, 1.0, None, me);
        for _ in 0..20 {
            sim.step();
        }
        let (wolf_moved, king_moved) = ((place(&sim, wolf) - w0).with_y(0.0).length(), (place(&sim, king) - k0).with_y(0.0).length());
        assert!(wolf_moved > 3.0, "the wolf was thrown {wolf_moved:.1} m");
        assert!(king_moved < 1.0 && king_moved < wolf_moved / 4.0, "the troll king was thrown {king_moved:.1} m (the wolf {wolf_moved:.1} m)");
    }

    #[test]
    fn grace_heals_and_wards() {
        let (mut sim, _server, _client, me) = joined();
        let at = open_ground(&sim);
        let eye = at + DVec3::Y * 1.6;
        sim.world.get::<&mut crate::world::Transform>(me).unwrap().pos = at;
        let (armor, max) = {
            let mut f = sim.world.get::<&mut crate::combat::Fighter>(me).unwrap();
            f.health = 30.0;
            (f.armor(), f.max_health())
        };
        let cast = |spell, power| crate::combat::GraceCast { caster: me, eye, fwd: DVec3::X, spell, power, skill: Some(crate::items::Skill::Grace), mana: 0.0 };
        sim.grace(cast(crate::items::Spell::HealCircle, 25.0));
        assert_eq!(sim.world.get::<&crate::combat::Fighter>(me).unwrap().health, 55.0f32.min(max));
        sim.grace(cast(crate::items::Spell::Ward, 20.0));
        assert_eq!(sim.world.get::<&crate::combat::Fighter>(me).unwrap().armor(), armor + 20.0);
        // It wears off.
        sim.world.get::<&mut crate::combat::Fighter>(me).unwrap().ward_left = 0.05;
        for _ in 0..5 {
            sim.step();
        }
        assert_eq!(sim.world.get::<&crate::combat::Fighter>(me).unwrap().armor(), armor);

        // Heal Other and Ward Other find the friend aimed at: an allied soldier 10 m east.
        let ally = spawn_kind(&mut sim, net::CreatureKind::Fighter(net::Race::Human, net::Class::Warrior), at + DVec3::new(10.0, 0.0, 0.0), true);
        let pos = place(&sim, ally);
        let fwd = (pos + DVec3::Y * 1.0 - eye).normalize();
        sim.world.get::<&mut crate::ai::Creature>(ally).unwrap().health = 10.0;
        sim.grace(crate::combat::GraceCast { fwd, ..cast(crate::items::Spell::HealOther, 15.0) });
        assert_eq!(sim.world.get::<&crate::ai::Creature>(ally).unwrap().health, 25.0);
        sim.grace(crate::combat::GraceCast { fwd, ..cast(crate::items::Spell::WardOther, 20.0) });
        assert_eq!(sim.world.get::<&crate::ai::Creature>(ally).unwrap().ward, 20.0);
        // Aimed at nobody: the mana comes back.
        let before = sim.world.get::<&crate::combat::Fighter>(me).unwrap().mana;
        sim.grace(crate::combat::GraceCast { fwd: -DVec3::X, mana: 10.0, ..cast(crate::items::Spell::WardOther, 20.0) });
        assert_eq!(sim.world.get::<&crate::combat::Fighter>(me).unwrap().mana, before + 10.0);
    }

    #[test]
    fn druids_change_shape_and_back() {
        let (mut sim, mut server, mut client, me) = joined();
        let (health, max, armor) = {
            let mut f = sim.world.get::<&mut crate::combat::Fighter>(me).unwrap();
            let active = f.active;
            f.loadouts[active][crate::items::RIGHT] = crate::items::find("bear_form");
            f.mana = 100.0;
            f.health = f.max_health() * 0.5;
            f.hands[crate::items::RIGHT].pressed = true;
            f.hands[crate::items::RIGHT].held = true;
            (f.health, f.max_health(), f.armor())
        };
        sim.step();
        {
            let f = sim.world.get::<&crate::combat::Fighter>(me).unwrap();
            assert_eq!(f.form, Some(net::Form::Bear));
            assert!((f.max_health() - max * crate::forms::shape(net::Form::Bear).health).abs() < 0.01);
            assert!((f.health / f.max_health() - health / max).abs() < 0.02, "health kept its share");
            assert!(f.armor() > armor + 50.0);
            assert!(f.mana < 70.0, "the form cost mana");
        }
        // Everyone sees a bear.
        let id = sim.world.get::<&NetId>(me).unwrap().0;
        let state = sim.snapshot().entities.iter().find(|e| e.id == id).unwrap().state;
        assert_eq!(net::form_of(state), Some(net::Form::Bear));
        // Its paws are the bear's claws: a swing with either hurts a dummy in front of it.
        let dummy = sim.snapshot().entities.into_iter().find(|e| e.kind == EntityKind::Creature(net::CreatureKind::Dummy)).expect("dummy");
        client.send(ClientMsg::PlayerState { pos: dummy.pos + DVec3::new(0.0, 0.0, 1.5), yaw: 0.0, pitch: -0.3, roll: 0.0, sprint: false, crouch: false, view_tick: 0.0 });
        sim.world.get::<&mut crate::combat::Fighter>(me).unwrap().hands = Default::default();
        client.send(ClientMsg::Hand { hand: 0, down: true });
        pump(&mut sim, &mut server);
        for _ in 0..40 {
            sim.step();
        }
        let after = sim.snapshot().entities.into_iter().find(|e| e.id == dummy.id).unwrap();
        assert!(after.hp < 255, "the bear's claws missed the dummy");
        // R: your own shape again.
        client.send(ClientMsg::Unshift);
        pump(&mut sim, &mut server);
        let f = sim.world.get::<&crate::combat::Fighter>(me).unwrap();
        assert_eq!(f.form, None);
        assert!((f.max_health() - max).abs() < 0.01);
    }

    #[test]
    fn falls_hurt_by_how_hard_you_land() {
        let (mut sim, mut server, mut client, me) = joined();
        let health = |sim: &Sim| sim.world.get::<&crate::combat::Fighter>(me).unwrap().health;
        let max = sim.world.get::<&crate::combat::Fighter>(me).unwrap().max_health();
        // A jump, or a drop of a couple of meters: nothing.
        client.send(ClientMsg::Fall { speed: 10.0 });
        pump(&mut sim, &mut server);
        assert_eq!(health(&sim), max);
        // About 8 m: hurts, but not badly.
        client.send(ClientMsg::Fall { speed: 21.0 });
        pump(&mut sim, &mut server);
        let after = health(&sim);
        assert!(after < max && after > max * 0.5, "an 8 m drop left {after:.0} of {max:.0}");
        // A wolf lands the same drop better than a person did.
        sim.world.get::<&mut crate::combat::Fighter>(me).unwrap().health = max;
        sim.world.get::<&mut crate::combat::Fighter>(me).unwrap().shift(Some(net::Form::Wolf));
        let wolf_max = sim.world.get::<&crate::combat::Fighter>(me).unwrap().max_health();
        client.send(ClientMsg::Fall { speed: 21.0 });
        pump(&mut sim, &mut server);
        assert!(health(&sim) / wolf_max > after / max);
        // 16 m and more kills, and armor does not help.
        sim.world.get::<&mut crate::combat::Fighter>(me).unwrap().shift(None);
        client.send(ClientMsg::Fall { speed: 31.0 });
        pump(&mut sim, &mut server);
        assert!(sim.world.get::<&crate::combat::Fighter>(me).unwrap().dead.is_some());
    }

    #[test]
    fn horses_are_ridden_and_coaches_travel() {
        let (mut sim, mut server, mut client, me) = joined();
        let count = |sim: &mut Sim, k: net::CreatureKind| sim.world.query_mut::<&crate::ai::Creature>().into_iter().filter(|c| c.kind == k).count();
        assert!(count(&mut sim, net::CreatureKind::Horse) >= 3, "no horses by the towns");
        assert!(count(&mut sim, net::CreatureKind::Carriage) >= 1, "no coach by the gate");
        let horse = sim.world.query_mut::<(hecs::Entity, &crate::ai::Creature)>().into_iter().find(|(_, c)| c.kind == net::CreatureKind::Horse).map(|(e, _)| e).unwrap();
        let hid = sim.world.get::<&NetId>(horse).unwrap().0;
        let at = sim.world.get::<&Transform>(horse).unwrap().pos;
        // Too far: nothing.
        client.send(ClientMsg::PlayerState { pos: at + DVec3::new(20.0, 0.0, 0.0), yaw: 0.0, pitch: 0.0, roll: 0.0, sprint: false, crouch: false, view_tick: 0.0 });
        client.send(ClientMsg::Interact { entity: hid });
        pump(&mut sim, &mut server);
        assert!(sim.world.get::<&crate::combat::Fighter>(me).unwrap().mount.is_none());
        // Close: on it.
        client.send(ClientMsg::PlayerState { pos: at + DVec3::new(1.5, 0.0, 0.0), yaw: 0.0, pitch: 0.0, roll: 0.0, sprint: false, crouch: false, view_tick: 0.0 });
        client.send(ClientMsg::Interact { entity: hid });
        pump(&mut sim, &mut server);
        assert_eq!(sim.world.get::<&crate::combat::Fighter>(me).unwrap().mount.map(|m| m.1), Some(net::CreatureKind::Horse));
        // The horse goes where its rider goes, and everyone sees the rider on it.
        let to = at + DVec3::new(0.0, 0.0, -12.0);
        let to = DVec3::new(to.x, sim.map.height_at(to.x, to.z) as f64, to.z);
        client.send(ClientMsg::PlayerState { pos: to, yaw: 0.0, pitch: 0.0, roll: 0.0, sprint: true, crouch: false, view_tick: 0.0 });
        pump(&mut sim, &mut server);
        sim.step();
        assert!(sim.world.get::<&Transform>(horse).unwrap().pos.distance(to) < 0.01);
        let snap = sim.snapshot();
        let my_id = sim.world.get::<&NetId>(me).unwrap().0;
        assert_eq!(net::mount_of(snap.entities.iter().find(|e| e.id == my_id).unwrap().state), Some(net::CreatureKind::Horse));
        assert!(snap.entities.iter().find(|e| e.id == hid).unwrap().state & net::FLAG_RIDDEN != 0);
        // Hands are on the reins.
        client.send(ClientMsg::Hand { hand: 1, down: true });
        pump(&mut sim, &mut server);
        assert!(!sim.world.get::<&crate::combat::Fighter>(me).unwrap().hands[1].held);
        client.send(ClientMsg::Dismount);
        pump(&mut sim, &mut server);
        assert!(sim.world.get::<&crate::combat::Fighter>(me).unwrap().mount.is_none());
        assert!(sim.world.get::<&crate::ai::Creature>(horse).unwrap().rider.is_none());

    }

    #[test]
    fn coaches_travel_the_roads() {
        let map = Arc::new(worldgen::generate(WorldConfig { seed: 3, size: 4096.0, ..Default::default() }, &|_, _| {}));
        let mut sim = Sim::new(SimConfig::default(), map);
        let (mut server, mut client) = net::local::pair();
        client.send(ClientMsg::Hello { version: PROTOCOL_VERSION, name: "test".into(), character: Default::default() });
        pump(&mut sim, &mut server);
        let coach = sim.world.query_mut::<(hecs::Entity, &crate::ai::Creature)>().into_iter().find(|(_, c)| c.road.is_some()).map(|(e, _)| e).unwrap();
        let start = sim.world.get::<&Transform>(coach).unwrap().pos;
        client.send(ClientMsg::PlayerState { pos: start + DVec3::new(15.0, 0.0, 0.0), yaw: 0.0, pitch: 0.0, roll: 0.0, sprint: false, crouch: false, view_tick: 0.0 });
        pump(&mut sim, &mut server);
        for _ in 0..(sim.cfg.tick_rate * 5) {
            sim.step();
        }
        let moved = sim.world.get::<&Transform>(coach).unwrap().pos.with_y(0.0).distance(start.with_y(0.0));
        assert!(moved > 10.0, "the coach moved only {moved:.1} m in 5 s");
    }

    /// The container view last sent to the client, if any message about it came.
    fn last_container(sim: &mut Sim, client: &mut net::local::LocalClient, server: &mut net::local::LocalServer) -> Option<Option<net::ContainerView>> {
        for (c, m) in sim.client_messages() {
            server.send(c, m);
        }
        let mut last = None;
        for m in client.poll() {
            if let ServerMsg::Container(v) = m {
                last = Some(v);
            }
        }
        last
    }

    #[test]
    fn chests_barrels_and_corpses_are_searched() {
        let (mut sim, mut server, mut client, me) = joined();
        assert!(sim.world.query_mut::<&Kind>().into_iter().any(|k| k.0 == EntityKind::Barrel), "no barrels by the town houses");
        // A chest with three things in it, beside the player.
        let at = sim.world.get::<&Transform>(me).unwrap().pos + DVec3::new(1.5, 0.0, 0.0);
        let loot: Vec<ItemId> = ["iron_sword", "steel_helm", "firecast"].iter().filter_map(|k| items::find(k)).collect();
        let e = sim.spawn_entity(EntityKind::Chest, at, Quat::IDENTITY);
        let _ = sim.world.insert_one(e, Chest { open: false, loot: loot.clone(), quest: None });
        let id = sim.world.get::<&NetId>(e).unwrap().0;
        let bag = |sim: &Sim| sim.world.get::<&crate::combat::Fighter>(me).unwrap().bag.clone();
        let before = bag(&sim).len();
        client.send(ClientMsg::Interact { entity: id });
        pump(&mut sim, &mut server);
        let view = last_container(&mut sim, &mut client, &mut server).flatten().expect("the chest opened");
        assert_eq!(view.items, loot);
        assert!(sim.world.get::<&Chest>(e).unwrap().open);
        // Take the helm, then leave the first thing in the pack, then take everything.
        client.send(ClientMsg::Take { index: 1 });
        pump(&mut sim, &mut server);
        assert_eq!(bag(&sim).len(), before + 1);
        assert_eq!(last_container(&mut sim, &mut client, &mut server).flatten().unwrap().items, vec![loot[0], loot[2]]);
        let first = bag(&sim)[0].unwrap();
        client.send(ClientMsg::Leave { index: 0 });
        pump(&mut sim, &mut server);
        assert_eq!(last_container(&mut sim, &mut client, &mut server).flatten().unwrap().items, vec![loot[0], loot[2], first]);
        client.send(ClientMsg::TakeAll);
        pump(&mut sim, &mut server);
        assert!(sim.world.get::<&Chest>(e).unwrap().loot.is_empty());
        assert_eq!(bag(&sim).len(), before + 3);
        // Walking off closes it.
        client.send(ClientMsg::PlayerState { pos: at + DVec3::new(30.0, 0.0, 0.0), yaw: 0.0, pitch: 0.0, roll: 0.0, sprint: false, crouch: false, view_tick: 0.0 });
        pump(&mut sim, &mut server);
        sim.step();
        assert_eq!(last_container(&mut sim, &mut client, &mut server), Some(None));

        // Beasts leave nothing; a dragon leaves a hoard; a corpse with something on it can be searched.
        let mut rng = worldgen::rng::Rng::new(1);
        assert!(crate::loot::corpse_loot(net::CreatureKind::Wolf, 0, &mut rng).is_empty());
        assert_eq!(crate::loot::corpse_loot(net::CreatureKind::Dragon(net::Breed::Ruby), 0, &mut rng).len(), 4);
        let here = at + DVec3::new(30.0, 0.0, 2.0);
        sim.spawn_creature(crate::ai::Spawn::new(net::CreatureKind::Fighter(net::Race::Orc, net::Class::Warrior), here, 0.0));
        let orc = sim.world.query_mut::<(hecs::Entity, &crate::ai::Creature)>().into_iter().find(|(_, c)| c.spawn.pos == here).map(|(e, _)| e).unwrap();
        {
            let mut c = sim.world.get::<&mut crate::ai::Creature>(orc).unwrap();
            c.dead = Some(0.0);
            c.loot = vec![loot[0]];
        }
        let oid = sim.world.get::<&NetId>(orc).unwrap().0;
        assert!(sim.snapshot().entities.iter().find(|e| e.id == oid).unwrap().state & net::FLAG_LOOT != 0);
        client.send(ClientMsg::Interact { entity: oid });
        pump(&mut sim, &mut server);
        let view = last_container(&mut sim, &mut client, &mut server).flatten().expect("the corpse opened");
        assert_eq!(view.name, "Orc Warrior");
        client.send(ClientMsg::TakeAll);
        pump(&mut sim, &mut server);
        assert!(sim.world.get::<&crate::ai::Creature>(orc).unwrap().loot.is_empty());
    }

    #[test]
    fn everything_weighs_something_and_too_much_slows_you() {
        // Weapons and armor weigh something, spells nothing; plate outweighs chainmail outweighs cloth.
        for d in items::ITEMS.iter().filter(|d| !d.natural()) {
            match d.kind {
                items::ItemKind::Spell { .. } => assert_eq!(d.weight, 0.0, "{} is a spell", d.name),
                _ => assert!(d.weight > 0.0, "{} weighs nothing", d.name),
            }
        }
        let w = |id: &str| items::get(items::find(id).unwrap()).unwrap().weight;
        assert!(w("iron_cuirass") > w("chainmail_hauberk") && w("chainmail_hauberk") > w("cloth_tunic"), "{} {} {}", w("iron_cuirass"), w("chainmail_hauberk"), w("cloth_tunic"));
        assert!(w("iron_greatsword") > w("iron_sword") && w("iron_sword") > w("iron_dagger"));

        let (mut sim, mut server, mut client, me) = joined();
        let (load, capacity) = {
            let f = sim.world.get::<&crate::combat::Fighter>(me).unwrap();
            (f.load(), f.capacity())
        };
        assert!(load > 5.0 && load < capacity * 0.5, "a new character carries {load:.1} of {capacity:.0} kg");
        // Over the limit: no sprinting, and the client is told.
        {
            let mut f = sim.world.get::<&mut crate::combat::Fighter>(me).unwrap();
            let great = items::find("iron_greatsword").unwrap();
            while !f.encumbered() {
                crate::pack::stow(&mut f.bag, great);
            }
        }
        let at = sim.world.get::<&Transform>(me).unwrap().pos;
        client.send(ClientMsg::PlayerState { pos: at, yaw: 0.0, pitch: 0.0, roll: 0.0, sprint: true, crouch: false, view_tick: 0.0 });
        pump(&mut sim, &mut server);
        let f = sim.world.get::<&crate::combat::Fighter>(me).unwrap();
        assert!(!f.sprint);
        let s = f.status();
        assert!(s.load > s.capacity);
        // Levels raise the limit.
        let mut lvl = crate::combat::Fighter::new(0);
        let base = lvl.capacity();
        lvl.level = 10;
        assert!(lvl.capacity() > base);
    }

    #[test]
    fn sword_damages_dummy() {
        let map = Arc::new(worldgen::generate(WorldConfig { seed: 3, size: 2048.0, ..Default::default() }, &|_, _| {}));
        let mut sim = Sim::new(SimConfig::default(), map);
        let (mut server, mut client) = net::local::pair();
        client.send(ClientMsg::Hello { version: PROTOCOL_VERSION, name: "test".into(), character: Default::default() });
        pump(&mut sim, &mut server);

        let dummy = sim.snapshot().entities.into_iter().find(|e| e.kind == EntityKind::Creature(net::CreatureKind::Dummy)).expect("dummy");
        let from = dummy.pos + DVec3::new(0.0, 0.0, 1.5);
        client.send(ClientMsg::PlayerState { pos: from, yaw: 0.0, pitch: -0.3, roll: 0.0, sprint: false, crouch: false, view_tick: 0.0 });
        client.send(ClientMsg::SelectSlot(0));
        client.send(ClientMsg::Hand { hand: 1, down: true });
        pump(&mut sim, &mut server);
        for _ in 0..30 {
            sim.step();
        }
        let after = sim.snapshot().entities.into_iter().find(|e| e.id == dummy.id).unwrap();
        assert!(after.hp < 255, "dummy was not damaged");
        let status = sim.client_messages().into_iter().find_map(|(_, m)| if let ServerMsg::Status(s) = m { Some(s) } else { None }).unwrap();
        assert!(status.stamina < crate::combat::MAX_STAMINA);
    }

    fn dungeon_fight() -> (Sim, net::local::LocalServer, net::local::LocalClient, EntityState) {
        let map = Arc::new(worldgen::generate(WorldConfig { seed: 3, size: 4096.0, ..Default::default() }, &|_, _| {}));
        assert!(!map.dungeons.is_empty(), "no dungeon was placed");
        let mut sim = Sim::new(SimConfig::default(), map);
        let (mut server, mut client) = net::local::pair();
        client.send(ClientMsg::Hello { version: PROTOCOL_VERSION, name: "test".into(), character: Default::default() });
        pump(&mut sim, &mut server);
        // A skeleton in a crypt, away from the camps outside.
        let inside: Vec<u64> = sim.world.query_mut::<(&NetId, &Creature)>().into_iter().filter(|(_, c)| c.spawn.dungeon.is_some() && c.kind == net::CreatureKind::Skeleton).map(|(n, _)| n.0).collect();
        let skel = sim.snapshot_near(false).entities.into_iter().find(|e| inside.contains(&e.id)).expect("skeleton");
        let ahead = skel.rot * glam::Vec3::Z;
        let me = skel.pos + ahead.as_dvec3() * 1.6;
        let yaw = (-ahead.x).atan2(ahead.z);
        client.send(ClientMsg::PlayerState { pos: me, yaw, pitch: 0.0, roll: 0.0, sprint: false, crouch: false, view_tick: 0.0 });
        pump(&mut sim, &mut server);
        (sim, server, client, skel)
    }

    fn health(sim: &mut Sim) -> f32 {
        sim.client_messages().into_iter().find_map(|(_, m)| if let ServerMsg::Status(s) = m { Some(s.health) } else { None }).unwrap()
    }

    #[test]
    fn skeleton_wakes_and_strikes() {
        let (mut sim, _server, _client, skel) = dungeon_fight();
        let start = health(&mut sim);
        for _ in 0..90 {
            sim.step();
        }
        assert!(health(&mut sim) < start, "skeleton never hit the player");
        let now = sim.snapshot().entities.into_iter().find(|e| e.id == skel.id).unwrap();
        assert!((now.pos.y - skel.pos.y).abs() < 0.6, "skeleton left its floor: {} -> {}", skel.pos.y, now.pos.y);
    }

    #[test]
    fn timed_block_parries() {
        let (mut sim, mut server, mut client, skel) = dungeon_fight();
        let start = health(&mut sim);
        let mut windup_ticks = 0;
        let mut parried = false;
        for _ in 0..120 {
            sim.step();
            let me = sim.snapshot().entities.into_iter().find(|e| e.id == skel.id).unwrap();
            if me.state & net::FLAG_WINDUP != 0 {
                windup_ticks += 1;
                if windup_ticks == 13 {
                    client.send(ClientMsg::Hand { hand: 0, down: true });
                    pump(&mut sim, &mut server);
                }
            }
            if me.state & net::FLAG_STAGGER != 0 {
                parried = true;
                break;
            }
        }
        assert!(parried, "the skeleton was not staggered");
        assert!(health(&mut sim) >= start - 1.0);
    }
}
