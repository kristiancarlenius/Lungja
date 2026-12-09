use std::collections::VecDeque;

use glam::{DVec3, Quat};
use hecs::Entity;
use net::{CreatureKind, EntityKind, FLAG_ATTACK, FLAG_DEAD, FLAG_DRAW, FLAG_GUARD, FLAG_HURT, FLAG_MOVING, FLAG_SLOWED, FLAG_STAGGER, FLAG_WINDUP, ProjectileKind};
use worldgen::dungeon::{Dungeon, Foe, H, W};
use worldgen::rng::Rng;

use crate::combat::{Fighter, Shot, level_factor};
use crate::physics::{Controller, MoveInput};
use crate::world::{Sim, Transform};

const CORPSE_SECS: f32 = 25.0;
const WOLF_RESPAWN: f32 = 90.0;
const DUNGEON_RESPAWN: f32 = 300.0;
const ARROW_SPEED: f64 = 42.0;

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
    match kind {
        CreatureKind::Wolf => Stats { level: 2, health: 55.0, damage: 9.0, reach: 1.8, windup: 0.32, recover: 0.7, speed: 7.5, poise: 18.0, xp: 20, wake: 22.0, ..base },
        CreatureKind::Dummy => Stats { level: 1, health: 150.0, poise: 1.0e9, xp: 0, ..base },
        CreatureKind::Skeleton => Stats { level: 3, health: 60.0, armor: 8.0, damage: 14.0, xp: 35, ..base },
        CreatureKind::SkeletonGuard => Stats { level: 4, health: 85.0, armor: 25.0, damage: 15.0, windup: 0.7, recover: 0.9, speed: 3.5, poise: 40.0, xp: 50, ..base },
        CreatureKind::SkeletonArcher => Stats { level: 3, health: 50.0, armor: 5.0, damage: 13.0, reach: 1.8, windup: 1.05, recover: 0.7, speed: 3.8, poise: 18.0, xp: 40, wake: 18.0, ..base },
        CreatureKind::SkeletonLord => Stats {
            level: 7,
            health: 420.0,
            armor: 35.0,
            damage: 30.0,
            reach: 3.0,
            windup: 0.85,
            recover: 1.1,
            speed: 3.4,
            poise: 110.0,
            xp: 260,
            wake: 15.0,
        },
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
}

#[derive(Clone, Copy)]
pub(crate) struct Spawn {
    pub kind: CreatureKind,
    pub pos: DVec3,
    pub yaw: f32,
    pub dungeon: Option<usize>,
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
}

impl Creature {
    pub fn new(spawn: Spawn) -> Self {
        let s = stats(spawn.kind);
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
            body: spawn.dungeon.map(|_| Controller::new(spawn.pos)),
            push: DVec3::ZERO,
            strafe: 1.0,
            chain: 0,
            moving: false,
        }
    }

    pub fn stats(&self) -> Stats {
        stats(self.kind)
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
            _ => {}
        }
        if self.guarding {
            f |= FLAG_GUARD;
        }
        if self.moving {
            f |= FLAG_MOVING;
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

struct Seen {
    entity: Entity,
    pos: DVec3,
    vel: DVec3,
}

fn turn_toward(yaw: f32, dir: DVec3, rate: f32) -> f32 {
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
            self.spawn_creature(Spawn { kind: CreatureKind::Dummy, pos, yaw, dungeon: None });
        }

        if let Some(town) = map.settlements.first() {
            let mut packs = 0;
            let mut tries = 0;
            while packs < 10 && tries < 4000 {
                tries += 1;
                let a = rng.range(0.0, std::f32::consts::TAU) as f64;
                let r = rng.range(260.0, 1400.0) as f64;
                let (x, z) = (town.center.x + a.cos() * r, town.center.y + a.sin() * r);
                if !map.in_bounds(x, z) || map.water_at(x, z).is_some() || map.height_at(x, z) < 1.0 || map.dungeons.iter().any(|d| d.plinth_distance(x, z) < 60.0) || map.strongholds.iter().any(|h| h.hole_distance(x, z) < 80.0) || map.cities.iter().any(|c| c.contains(DVec3::new(x, 0.0, z))) || map.warcamps.iter().any(|w| w.contains(DVec3::new(x, 0.0, z))) {
                    continue;
                }
                if !matches!(map.biome_at(x, z), worldgen::Biome::Forest | worldgen::Biome::Taiga | worldgen::Biome::Grassland | worldgen::Biome::Tundra) {
                    continue;
                }
                packs += 1;
                for _ in 0..3 {
                    let pos = self.ground(x + rng.range(-6.0, 6.0) as f64, z + rng.range(-6.0, 6.0) as f64);
                    self.spawn_creature(Spawn { kind: CreatureKind::Wolf, pos, yaw: rng.range(0.0, std::f32::consts::TAU), dungeon: None });
                }
            }
            log::info!("spawned {packs} wolf packs");
        }

        for (k, d) in map.dungeons.iter().enumerate() {
            for f in &d.foes {
                self.spawn_creature(Spawn { kind: foe_kind(f.foe), pos: d.to_world(f.pos), yaw: f.yaw + d.yaw, dungeon: Some(k) });
            }
            log::info!("{}: {} foes", d.name, d.foes.len());
        }
    }

    pub(crate) fn spawn_creature(&mut self, spawn: Spawn) {
        let e = self.spawn_entity(EntityKind::Creature(spawn.kind), spawn.pos, Quat::from_rotation_y(spawn.yaw));
        let _ = self.world.insert_one(e, Creature::new(spawn));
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
            .map(|(e, t, f)| Seen { entity: e, pos: t.pos, vel: f.vel })
            .collect();
        let map = self.map.clone();
        let colliders = self.colliders.clone();
        let towns: Vec<(glam::DVec2, f64)> = map.settlements.iter().map(|s| (s.center, s.radius + 8.0)).collect();
        let in_town = |p: DVec3| towns.iter().any(|(c, r)| c.distance(glam::DVec2::new(p.x, p.z)) < *r);
        let sees = |a: DVec3, b: DVec3| colliders.trace(&map, a, b, 0.45).is_none();
        let mut strikes: Vec<Strike> = Vec::new();
        let mut shots: Vec<Shot> = Vec::new();
        let mut despawn: Vec<(Entity, Spawn)> = Vec::new();
        let mut alerts: Vec<(DVec3, Entity)> = Vec::new();
        let rng = &mut self.rng;

        for (e, t, c) in self.world.query_mut::<(Entity, &mut Transform, &mut Creature)>() {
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
                *timer += dt;
                if c.body.is_none() {
                    t.rot = Quat::from_rotation_y(c.yaw) * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
                    t.pos.y = map.height_at(t.pos.x, t.pos.z) as f64 + 0.3;
                }
                if *timer > CORPSE_SECS {
                    despawn.push((e, c.spawn));
                }
                continue;
            }
            if c.kind == CreatureKind::Dummy {
                if c.since_hit > 4.0 && c.health < st.health {
                    c.health = (c.health + 60.0 * dt).min(st.health);
                }
                continue;
            }
            let dungeon = c.spawn.dungeon.and_then(|k| map.dungeons.get(k));
            let eye = t.pos + DVec3::Y * 1.5;

            let valid = |p: &Seen| match dungeon {
                Some(d) => d.tile_at(p.pos).is_some() && p.pos.distance(t.pos) < 55.0,
                None => !in_town(p.pos) && p.pos.distance(c.spawn.pos) < 70.0,
            };
            if c.target.is_some_and(|te| !players.iter().any(|p| p.entity == te && valid(p))) {
                c.target = None;
                c.ai = Ai::Chase;
            }
            if c.target.is_none() {
                let found = players
                    .iter()
                    .filter(|p| valid(p) && p.pos.distance(t.pos) < st.wake && (dungeon.is_none() || sees(eye, p.pos + DVec3::Y * 1.5)))
                    .min_by(|a, b| a.pos.distance(t.pos).total_cmp(&b.pos.distance(t.pos)));
                if let Some(p) = found {
                    c.target = Some(p.entity);
                    c.awake = true;
                    c.ai = Ai::Chase;
                    c.cooldown = 0.4;
                    alerts.push((t.pos, p.entity));
                }
            }
            if c.target.is_none() && c.since_hit > 6.0 {
                c.health = (c.health + st.health * 0.1 * dt).min(st.health);
            }
            let target = c.target.and_then(|te| players.iter().find(|p| p.entity == te));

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
                            let heavy = c.kind == CreatureKind::SkeletonLord && c.chain == 0;
                            strikes.push(Strike { attacker: e, target: p.entity, raw: st.damage, level: st.level, from: t.pos, facing: c.facing(), reach: st.reach, heavy });
                        }
                        if c.kind == CreatureKind::SkeletonLord && c.chain == 0 && rng.chance(0.6) {
                            c.chain = 1;
                            c.ai = Ai::Windup(0.4);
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
                            let flight = aim_from.distance(p.pos) / ARROW_SPEED;
                            let mut goal = p.pos + DVec3::Y * 1.2 + p.vel * flight * 0.8;
                            goal.y += 0.5 * 9.8 * flight * flight;
                            let spread = DVec3::new(rng.range(-1.0, 1.0) as f64, rng.range(-1.0, 1.0) as f64, rng.range(-1.0, 1.0) as f64) * 0.018;
                            let dir = ((goal - aim_from).normalize() + spread).normalize();
                            shots.push(Shot {
                                kind: ProjectileKind::Arrow,
                                from: aim_from + dir * 0.3,
                                vel: dir * ARROW_SPEED,
                                damage: st.damage,
                                owner: e,
                                level: st.level,
                                hostile: true,
                                skill: None,
                            });
                            c.ai = Ai::Recover(st.recover);
                        }
                    }
                    None => c.ai = Ai::Chase,
                },
                Ai::Idle | Ai::Chase => match target {
                    Some(p) => {
                        let to = p.pos - t.pos;
                        let flat = to.with_y(0.0);
                        let dist = flat.length();
                        let close_y = to.y.abs() < 1.6;
                        if c.kind == CreatureKind::SkeletonArcher {
                            let clear = dist < 26.0 && sees(eye, p.pos + DVec3::Y * 1.3);
                            if clear && dist > 3.5 && c.cooldown <= 0.0 {
                                c.ai = Ai::Draw(st.windup);
                            } else if clear && dist < 6.0 {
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
                            if rng.chance(0.01) {
                                c.strafe = -c.strafe;
                            }
                            let side = DVec3::new(flat.z, 0.0, -flat.x).normalize_or_zero();
                            wish = side * c.strafe as f64 * st.speed * 0.35;
                            c.guarding = c.kind == CreatureKind::SkeletonGuard;
                        } else {
                            let goal = dungeon.and_then(|d| route(d, t.pos, p.pos)).unwrap_or(p.pos);
                            wish = (goal - t.pos).with_y(0.0).normalize_or_zero() * st.speed;
                            c.guarding = c.kind == CreatureKind::SkeletonGuard && dist < 6.0;
                        }
                        if wish.length_squared() > 0.01 && c.kind != CreatureKind::SkeletonArcher {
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
                    let next = t.pos + wish * dt as f64 + push * 0.25;
                    if map.in_bounds(next.x, next.z) && map.water_at(next.x, next.z).is_none() && !in_town(next) {
                        t.pos = next;
                    }
                    t.pos.y = map.height_at(t.pos.x, t.pos.z) as f64;
                }
            }
            t.rot = Quat::from_rotation_y(c.yaw);
        }

        self.separate();
        for (at, who) in alerts {
            self.alert(at, who);
        }
        for s in strikes {
            let Some((pos, level)) = self.world.query_one_mut::<(&Transform, &Fighter)>(s.target).ok().map(|(t, f)| (t.pos, f.level)) else { continue };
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
        for (e, spawn) in despawn {
            let _ = self.world.despawn(e);
            let wait = if spawn.dungeon.is_some() { DUNGEON_RESPAWN } else { WOLF_RESPAWN };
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
