//! Horses, donkeys and carriages: animals you can ride, and coaches you can drive.
//!
//! Walled towns keep a few saddled horses grazing by their fields and a coach waiting by the road out of the gate;
//! hamlets keep a donkey or two. Coaches with a coachman travel the roads between the cities. Left alone, horses
//! and donkeys graze and amble about where they were left, and bolt from anyone who hurts them.
//!
//! Riding: E (`ClientMsg::Interact`) on one mounts it; the client then moves it (W/S speed, A/D turn, Shift gallop)
//! and the host keeps the animal under its rider. E again (`ClientMsg::Dismount`) gets off.

use glam::{DVec2, DVec3, Quat, Vec3Swizzles};
use hecs::Entity;
use net::CreatureKind;
use worldgen::rng::Rng;

use crate::ai::{Creature, Spawn};
use crate::combat::Fighter;
use crate::world::{NetId, Sim, Transform};

/// Things that can be ridden or driven.
pub fn is_steed(kind: CreatureKind) -> bool {
    matches!(kind, CreatureKind::Horse | CreatureKind::Donkey | CreatureKind::Carriage)
}

/// The roads coaches travel (indices into `WorldMap::roads.routes`): the six longest between towns. Each coach
/// starts at the road's first point.
pub fn coach_roads(map: &worldgen::WorldMap) -> Vec<usize> {
    let mut roads: Vec<(usize, f64)> = map
        .roads
        .routes
        .iter()
        .enumerate()
        .filter(|(_, r)| r.kind == worldgen::roads::RouteKind::Road && r.points.len() > 2)
        .map(|(k, r)| (k, r.points.windows(2).map(|w| w[0].distance(w[1])).sum()))
        .collect();
    roads.sort_by(|a, b| b.1.total_cmp(&a.1));
    roads.into_iter().take(6).map(|(k, _)| k).collect()
}

/// How a mount moves under its rider.
#[derive(Clone, Copy, Debug)]
pub struct Gaits {
    /// Speeds, m/s: walking, the usual pace with W held, and flat out with Shift.
    pub walk: f32,
    pub canter: f32,
    pub gallop: f32,
    /// Turning, radians a second, at a standstill and at full speed.
    pub turn: f32,
    pub turn_fast: f32,
    /// Jumping speed upward (0: cannot jump).
    pub jump: f32,
    /// How tall mount and rider stand together (what fits under a beam), and how far behind the camera follows.
    pub height: f64,
    pub follow: f32,
    /// Where the rider sits, above the mount's feet and forward of its middle.
    pub seat: f32,
    pub seat_forward: f32,
}

pub fn gaits(kind: CreatureKind) -> Gaits {
    match kind {
        CreatureKind::Donkey => Gaits { walk: 1.6, canter: 4.5, gallop: 7.5, turn: 2.2, turn_fast: 1.4, jump: 5.0, height: 2.1, follow: 4.4, seat: 1.18, seat_forward: 0.0 },
        CreatureKind::Carriage => Gaits { walk: 1.8, canter: 5.0, gallop: 9.0, turn: 0.9, turn_fast: 0.55, jump: 0.0, height: 2.6, follow: 8.0, seat: 1.55, seat_forward: -1.3 },
        _ => Gaits { walk: 1.8, canter: 7.5, gallop: 14.0, turn: 2.0, turn_fast: 1.1, jump: 6.8, height: 2.5, follow: 5.2, seat: 1.6, seat_forward: 0.05 },
    }
}

/// A coach on its road: which route, the point it is heading for, and which way along.
#[derive(Clone, Copy, Debug)]
pub struct RoadWalk {
    pub route: u32,
    pub next: usize,
    pub forward: bool,
    /// Seconds left resting at a town before turning back.
    pub wait: f32,
}

const GRAZE_SPEED: f64 = 1.1;
const COACH_SPEED: f64 = 4.2;
/// How far from it a horse runs when hurt before it calms down.
const BOLT_RANGE: f64 = 30.0;
pub(crate) const MOUNT_RANGE: f64 = 4.0;

impl Sim {
    /// Horses and a coach at every walled town, donkeys at hamlets, coaches on the longest roads.
    pub(crate) fn spawn_steeds(&mut self) {
        let map = self.map.clone();
        let mut rng = Rng::new(map.cfg.seed ^ 0x5EED_4025);
        let clear = |p: DVec2, margin: f64| map.in_bounds(p.x, p.y) && map.water_at(p.x, p.y).is_none() && !map.settlements.iter().any(|t| t.buildings.iter().any(|b| b.contains(p.x, p.y, margin as f32)));
        for town in &map.settlements {
            if town.wall_radius > 0.0 {
                // Horses by the first field outside the wall, a coach beside a road just out of the gate.
                if let Some(f) = town.fields.first() {
                    let edge = f.center - f.dir.perp() * (f.half + 6.0);
                    for k in 0..3 {
                        let p = edge + f.dir * (k as f64 * 5.0 - 5.0) + DVec2::new(rng.range(-1.5, 1.5) as f64, rng.range(-1.5, 1.5) as f64);
                        if clear(p, 2.0) {
                            self.spawn_creature(Spawn::new(CreatureKind::Horse, self.ground(p.x, p.y), rng.range(0.0, std::f32::consts::TAU)));
                        }
                    }
                }
                // The first stretch of road out from the wall: from its end at the wall to its far end.
                let gate = town.roads.iter().filter(|r| !r.paved).flat_map(|r| [(r.a, r.b), (r.b, r.a)]).find(|(a, b)| {
                    let (da, db) = (a.distance(town.center), b.distance(town.center));
                    (da - town.wall_radius).abs() < 4.0 && db > da + 6.0
                });
                if let Some((a, b)) = gate {
                    let along = (b - a).normalize_or(DVec2::X);
                    let p = b + along.perp() * 5.0;
                    if clear(p, 3.0) {
                        let yaw = along.x.atan2(along.y) as f32;
                        self.spawn_creature(Spawn::new(CreatureKind::Carriage, self.ground(p.x, p.y), yaw));
                    }
                }
            } else if !town.buildings.is_empty() {
                for k in 0..2 {
                    let a = rng.range(0.0, std::f32::consts::TAU) as f64;
                    let p = town.center + DVec2::new(a.cos(), a.sin()) * (town.radius * 0.6 + 4.0 + k as f64 * 3.0);
                    if clear(p, 2.0) {
                        self.spawn_creature(Spawn::new(CreatureKind::Donkey, self.ground(p.x, p.y), rng.range(0.0, std::f32::consts::TAU)));
                    }
                }
            }
        }
        let gates = self.world.query_mut::<&Creature>().into_iter().filter(|c| c.kind == CreatureKind::Carriage).count();
        let walled = map.settlements.iter().filter(|t| t.wall_radius > 0.0).count();
        log::info!("{gates} coaches by the gates of {walled} walled towns");
        for k in coach_roads(&map) {
            let r = &map.roads.routes[k];
            let (p, q) = (r.points[0], r.points[1]);
            let yaw = (q - p).x.atan2((q - p).y) as f32;
            self.spawn_creature(Spawn { road: Some(k as u32), ..Spawn::new(CreatureKind::Carriage, self.ground(p.x, p.y), yaw) });
        }
    }

    /// Gets a player onto a horse, donkey or carriage (by its entity id): it must be near, alive and free, and the
    /// player in their own shape. Returns whether they are now riding it.
    pub(crate) fn mount(&mut self, player: Entity, target: u64) -> bool {
        let Ok((t, f)) = self.world.query_one_mut::<(&Transform, &Fighter)>(player) else { return false };
        if f.dead.is_some() || f.form.is_some() || f.mount.is_some() {
            return false;
        }
        let from = t.pos;
        let found = self.world.query_mut::<(Entity, &NetId, &Transform, &Creature)>().into_iter().find(|(_, id, _, _)| id.0 == target).map(|(e, _, t, c)| (e, t.pos, c.kind, c.dead.is_none() && c.rider.is_none()));
        let Some((e, pos, kind, free)) = found else { return false };
        if !is_steed(kind) || !free || pos.distance(from) > MOUNT_RANGE + if kind == CreatureKind::Carriage { 2.5 } else { 0.0 } {
            return false;
        }
        if let Ok(mut c) = self.world.get::<&mut Creature>(e) {
            c.rider = Some(player);
            c.target = None;
        }
        if let Ok(mut f) = self.world.get::<&mut Fighter>(player) {
            f.mount = Some((e, kind));
            f.mount_id = target;
            f.crouch = false;
            f.hands = Default::default();
        }
        if let Ok(mut t) = self.world.get::<&mut Transform>(player) {
            t.pos = pos;
        }
        true
    }

    /// Gets a player off whatever they ride; it stays there (a coach goes back to its road).
    pub(crate) fn dismount(&mut self, player: Entity) {
        let Some((e, _)) = self.world.get::<&mut Fighter>(player).ok().and_then(|mut f| f.mount.take()) else { return };
        let pos = self.world.get::<&Transform>(e).map(|t| t.pos).ok();
        if let Ok(mut c) = self.world.get::<&mut Creature>(e) {
            c.rider = None;
            if let Some(p) = pos {
                c.spawn.pos = p;
            }
            if let Some(w) = &mut c.road
                && let Some(p) = pos
            {
                // Head for the nearest point of the road again.
                let route = &self.map.roads.routes[w.route as usize];
                w.next = route.points.iter().enumerate().min_by(|a, b| a.1.distance(p.xz()).total_cmp(&b.1.distance(p.xz()))).map_or(0, |(k, _)| k);
            }
        }
    }

    /// Keeps riders and mounts agreeing: a rider who died, left or changed shape gets off.
    pub(crate) fn sync_mounts(&mut self) {
        let off: Vec<Entity> = self
            .world
            .query_mut::<(Entity, &Fighter)>()
            .into_iter()
            .filter(|(_, f)| f.mount.is_some() && (f.dead.is_some() || f.form.is_some()))
            .map(|(e, _)| e)
            .collect();
        for e in off {
            self.dismount(e);
        }
        let riders: Vec<(Entity, Option<Entity>)> = self.world.query_mut::<(Entity, &Creature)>().into_iter().filter_map(|(e, c)| c.rider.map(|r| (e, Some(r)))).collect();
        for (e, r) in riders {
            let still = r.and_then(|r| self.world.get::<&Fighter>(r).ok().and_then(|f| f.mount)).is_some_and(|(m, _)| m == e);
            if !still && let Ok(mut c) = self.world.get::<&mut Creature>(e) {
                c.rider = None;
            }
        }
    }
}

/// One tick of a horse, donkey or carriage: under its rider, on its road, bolting from whoever hurt it, or grazing.
pub(crate) fn step_steed(c: &mut Creature, t: &mut Transform, dt: f32, rng: &mut Rng, map: &worldgen::WorldMap, riders: &std::collections::HashMap<Entity, (DVec3, f32)>, players: &[(Entity, DVec3)]) {
    c.grazing = false;
    if let Some(r) = c.rider {
        if let Some(&(pos, yaw)) = riders.get(&r) {
            c.moving = pos.with_y(0.0).distance(t.pos.with_y(0.0)) > 0.02;
            t.pos = pos;
            // A player's yaw looks along -z; a creature's faces +z.
            c.yaw = std::f32::consts::PI - yaw;
            t.rot = Quat::from_rotation_y(c.yaw);
        }
        return;
    }
    // Bolting from whoever hurt it, until well away.
    if let Some(te) = c.target {
        match players.iter().find(|(e, _)| *e == te) {
            Some(&(_, p)) if p.distance(t.pos) < BOLT_RANGE => {
                let away = (t.pos - p).with_y(0.0).normalize_or(DVec3::X);
                walk(c, t, away, c.stats().speed as f64 * 2.2, dt, map);
                return;
            }
            _ => c.target = None,
        }
    }
    if let Some(w) = &mut c.road {
        let route = &map.roads.routes[w.route as usize];
        if w.wait > 0.0 {
            w.wait -= dt;
            t.pos.y = map.height_at(t.pos.x, t.pos.z) as f64;
            return;
        }
        let goal = route.points[w.next.min(route.points.len() - 1)];
        let to = DVec3::new(goal.x - t.pos.x, 0.0, goal.y - t.pos.z);
        if to.length() < 3.0 {
            let last = route.points.len() - 1;
            if (w.forward && w.next >= last) || (!w.forward && w.next == 0) {
                // A rest at the town, then back the other way.
                w.forward = !w.forward;
                w.wait = 20.0;
            }
            w.next = if w.forward { (w.next + 1).min(last) } else { w.next.saturating_sub(1) };
            return;
        }
        let (forward, next) = (w.forward, w.next);
        walk(c, t, to.normalize(), COACH_SPEED, dt, map);
        // Over a bridge, run level between its ends instead of dipping into the gorge below.
        let seg = if forward { next.checked_sub(1) } else { Some(next) };
        if let Some(s) = seg
            && route.bridged.get(s).copied().unwrap_or(false)
        {
            let (a, b) = (route.points[s], route.points[s + 1]);
            let ab = b - a;
            let f = ((t.pos.xz() - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let (ha, hb) = (map.height_at(a.x, a.y) as f64, map.height_at(b.x, b.y) as f64);
            t.pos.y = ha + (hb - ha) * f;
        }
        return;
    }
    if c.kind == CreatureKind::Carriage {
        t.pos.y = map.height_at(t.pos.x, t.pos.z) as f64;
        t.rot = Quat::from_rotation_y(c.yaw);
        return;
    }
    // Grazing and ambling about where it was left.
    c.wander_timer -= dt;
    if c.wander_timer <= 0.0 {
        c.wander_timer = rng.range(6.0, 16.0);
        c.wander = (rng.range(0.0, 1.0) < 0.5).then(|| {
            let a = rng.range(0.0, std::f32::consts::TAU) as f64;
            let r = rng.range(3.0, 12.0) as f64;
            c.spawn.pos + DVec3::new(a.cos() * r, 0.0, a.sin() * r)
        });
    }
    match c.wander {
        Some(goal) if goal.with_y(0.0).distance(t.pos.with_y(0.0)) > 1.0 && map.water_at(goal.x, goal.z).is_none() => {
            let dir = (goal - t.pos).with_y(0.0).normalize_or(DVec3::X);
            walk(c, t, dir, GRAZE_SPEED, dt, map);
        }
        _ => {
            c.wander = None;
            c.grazing = true;
            t.pos.y = map.height_at(t.pos.x, t.pos.z) as f64;
        }
    }
}

/// Moves along the ground, turning to face the way it goes.
fn walk(c: &mut Creature, t: &mut Transform, dir: DVec3, speed: f64, dt: f32, map: &worldgen::WorldMap) {
    let want = dir.x.atan2(dir.z) as f32;
    let mut d = (want - c.yaw) % std::f32::consts::TAU;
    if d > std::f32::consts::PI {
        d -= std::f32::consts::TAU;
    } else if d < -std::f32::consts::PI {
        d += std::f32::consts::TAU;
    }
    c.yaw += d * (dt * 3.0).min(1.0);
    let ahead = DVec3::new((c.yaw as f64).sin(), 0.0, (c.yaw as f64).cos());
    let next = t.pos + ahead * speed * dt as f64;
    if map.in_bounds(next.x, next.z) && map.water_at(next.x, next.z).is_none() {
        t.pos = next;
        c.moving = true;
    }
    t.pos.y = map.height_at(t.pos.x, t.pos.z) as f64;
    t.rot = Quat::from_rotation_y(c.yaw);
}
