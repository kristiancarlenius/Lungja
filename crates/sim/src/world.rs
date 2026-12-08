use std::collections::HashMap;

use glam::{DVec3, Quat};
use net::{ClientId, ClientMsg, EntityKind, EntityState, PROTOCOL_VERSION, PropKind, ServerEvent, ServerMsg, ServerTransport, Snapshot, WorldInfo};

use crate::rng::Rng;

#[derive(Debug, Clone)]
pub struct SimConfig {
    pub seed: u64,
    pub world_name: String,
    pub tick_rate: u32,
    pub day_length_secs: f32,
}

impl Default for SimConfig {
    fn default() -> Self {
        Self { seed: 1, world_name: "Testland".into(), tick_rate: 30, day_length_secs: 48.0 * 60.0 }
    }
}

struct NetId(u64);
struct Transform {
    pos: DVec3,
    rot: Quat,
}
struct Kind(EntityKind);
struct Spin(f32);
struct Bob {
    base: f64,
    amp: f64,
    phase: f64,
}
struct Player {
    _client: ClientId,
}

pub struct Sim {
    pub cfg: SimConfig,
    world: hecs::World,
    pub tick: u64,
    pub time_of_day: f32,
    players: HashMap<ClientId, hecs::Entity>,
    next_id: u64,
    spawn: DVec3,
}

impl Sim {
    pub fn new(cfg: SimConfig) -> Self {
        let mut sim = Self {
            cfg,
            world: hecs::World::new(),
            tick: 0,
            time_of_day: 0.35,
            players: HashMap::new(),
            next_id: 1,
            spawn: DVec3::new(0.0, 1.7, 12.0),
        };
        sim.build_test_scene();
        sim
    }

    fn spawn_entity(&mut self, kind: EntityKind, pos: DVec3, rot: Quat) -> hecs::Entity {
        let id = self.next_id;
        self.next_id += 1;
        self.world.spawn((NetId(id), Kind(kind), Transform { pos, rot }))
    }

    fn build_test_scene(&mut self) {
        let mut rng = Rng::new(self.cfg.seed);
        for i in 0..12 {
            let a = i as f64 / 12.0 * std::f64::consts::TAU;
            let pos = DVec3::new(a.cos() * 20.0, 0.0, a.sin() * 20.0);
            self.spawn_entity(EntityKind::Prop(PropKind::Pillar), pos, Quat::IDENTITY);
        }
        let orb = self.spawn_entity(EntityKind::Prop(PropKind::Orb), DVec3::new(0.0, 3.0, 0.0), Quat::IDENTITY);
        let _ = self.world.insert(orb, (Spin(0.8), Bob { base: 3.0, amp: 0.6, phase: 0.0 }));

        for _ in 0..12 {
            let pos = DVec3::new(rng.range(-12.0, 12.0) as f64, 0.0, rng.range(25.0, 45.0) as f64);
            let rot = Quat::from_rotation_y(rng.range(0.0, std::f32::consts::TAU));
            let e = self.spawn_entity(EntityKind::Prop(PropKind::Crate), pos, rot);
            if rng.chance(0.3) {
                let _ = self.world.insert_one(e, Spin(rng.range(-1.0, 1.0)));
            }
        }

        let mut placed = 0;
        while placed < 1500 {
            let x = rng.range(-500.0, 500.0) as f64;
            let z = rng.range(-500.0, 500.0) as f64;
            if x * x + z * z < 30.0 * 30.0 {
                continue;
            }
            let kind = match rng.f32() {
                r if r < 0.55 => PropKind::Pine,
                r if r < 0.85 => PropKind::Oak,
                _ => PropKind::Rock,
            };
            let rot = Quat::from_rotation_y(rng.range(0.0, std::f32::consts::TAU));
            self.spawn_entity(EntityKind::Prop(kind), DVec3::new(x, 0.0, z), rot);
            placed += 1;
        }
    }

    pub fn world_info(&self) -> WorldInfo {
        WorldInfo { seed: self.cfg.seed, name: self.cfg.world_name.clone(), spawn: self.spawn }
    }

    pub fn handle(&mut self, event: ServerEvent, out: &mut dyn ServerTransport) {
        match event {
            ServerEvent::Connected(c) => log::info!("client {c} connected"),
            ServerEvent::Disconnected(c) => {
                if let Some(e) = self.players.remove(&c) {
                    let _ = self.world.despawn(e);
                }
                log::info!("client {c} disconnected");
            }
            ServerEvent::Message(c, msg) => match msg {
                ClientMsg::Hello { version, name } => {
                    if version != PROTOCOL_VERSION {
                        out.send(c, ServerMsg::Rejected { reason: format!("protocol {version}, host runs {PROTOCOL_VERSION}") });
                        return;
                    }
                    let e = self.spawn_entity(EntityKind::Player, self.spawn, Quat::IDENTITY);
                    let _ = self.world.insert_one(e, Player { _client: c });
                    self.players.insert(c, e);
                    let id = self.world.get::<&NetId>(e).unwrap().0;
                    log::info!("{name} joined as entity {id}");
                    out.send(c, ServerMsg::Welcome { player: id, tick_rate: self.cfg.tick_rate, world: self.world_info() });
                }
                ClientMsg::PlayerState { pos, yaw, pitch: _ } => {
                    if let Some(&e) = self.players.get(&c)
                        && let Ok(mut t) = self.world.get::<&mut Transform>(e)
                    {
                        t.pos = pos;
                        t.rot = Quat::from_rotation_y(-yaw);
                    }
                }
                ClientMsg::Goodbye => self.handle(ServerEvent::Disconnected(c), out),
            },
        }
    }

    pub fn step(&mut self) {
        let dt = 1.0 / self.cfg.tick_rate as f32;
        self.tick += 1;
        self.time_of_day = (self.time_of_day + dt / self.cfg.day_length_secs).fract();
        let t = self.tick as f64 * dt as f64;

        for (tr, spin) in self.world.query_mut::<(&mut Transform, &Spin)>() {
            tr.rot = Quat::from_rotation_y(spin.0 * dt) * tr.rot;
        }
        for (tr, bob) in self.world.query_mut::<(&mut Transform, &Bob)>() {
            tr.pos.y = bob.base + (t * 1.3 + bob.phase).sin() * bob.amp;
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let entities = self
            .world
            .query::<(&NetId, &Kind, &Transform)>()
            .iter()
            .map(|(id, kind, t)| EntityState { id: id.0, kind: kind.0, pos: t.pos, rot: t.rot })
            .collect();
        Snapshot { tick: self.tick, time_of_day: self.time_of_day, entities }
    }

    pub fn player_count(&self) -> usize {
        self.players.len()
    }
}
