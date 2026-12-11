//! Spell effects drawn only on this client: bursts of fire (fireballs, meteors), embers, the jet of a Fire Cast,
//! trails behind spells in flight and the ring where a Meteor will fall.

use engine::camera::Camera;
use engine::glam::{DVec3, Quat, Vec3, Vec4};
use engine::mesh::MeshData;
use engine::render::{MeshId, PointLight, Renderer};
use net::BurstKind;
use worldgen::rng::Rng;

use crate::assets::rgb;

struct Burst {
    at: DVec3,
    kind: BurstKind,
    radius: f32,
    age: f32,
}

impl Burst {
    fn life(&self) -> f32 {
        if self.kind == BurstKind::Meteor { 1.1 } else { 0.7 }
    }
}

/// A glowing speck (or a stone, for meteors) flying off, slowing and falling.
struct Ember {
    pos: DVec3,
    vel: Vec3,
    age: f32,
    life: f32,
    size: f32,
    /// Its color as it starts and as it dies.
    hot: Vec3,
    cool: Vec3,
    gravity: f32,
    drag: f32,
    rock: bool,
}

pub struct Effects {
    ball: MeshId,
    ember: MeshId,
    rock: MeshId,
    ring: MeshId,
    bursts: Vec<Burst>,
    embers: Vec<Ember>,
    rng: Rng,
    /// Where a Meteor would fall, while one is being aimed.
    aim: Option<(DVec3, f32)>,
    /// Embers owed by emitters between frames.
    owed: f32,
}

// Glowing meshes are already bright: tints at or under 1 keep their color instead of burning out to white.
const FIRE_HOT: Vec3 = Vec3::new(1.0, 0.72, 0.28);
const FIRE_COOL: Vec3 = Vec3::new(0.75, 0.16, 0.03);

impl Effects {
    pub fn new(renderer: &mut Renderer) -> Self {
        let mut ring = MeshData::default();
        for k in 0..64 {
            let (a0, a1) = (k as f32 / 64.0 * std::f32::consts::TAU, (k + 1) as f32 / 64.0 * std::f32::consts::TAU);
            let p = |a: f32, r: f32| Vec3::new(a.cos() * r, 0.0, a.sin() * r);
            ring.quad(p(a0, 1.0), p(a1, 1.0), p(a1, 0.93), p(a0, 0.93), Vec3::ONE);
            ring.quad(p(a0, 0.93), p(a1, 0.93), p(a1, 1.0), p(a0, 1.0), Vec3::ONE);
        }
        Effects {
            ball: renderer.upload_mesh(&MeshData::icosphere(1.0, Vec3::ONE).glowing()),
            ember: renderer.upload_mesh(&MeshData::icosphere(1.0, Vec3::ONE).glowing()),
            rock: renderer.upload_mesh(&MeshData::icosphere(1.0, rgb(0x4a3a30))),
            ring: renderer.upload_mesh(&ring.glowing()),
            bursts: Vec::new(),
            embers: Vec::new(),
            rng: Rng::new(0xEFFEC7),
            aim: None,
            owed: 0.0,
        }
    }

    fn unit(&mut self) -> Vec3 {
        loop {
            let v = Vec3::new(self.rng.range(-1.0, 1.0), self.rng.range(-1.0, 1.0), self.rng.range(-1.0, 1.0));
            if v.length_squared() <= 1.0 && v.length_squared() > 0.01 {
                return v.normalize();
            }
        }
    }

    /// A fireball's or meteor's burst at a place.
    pub fn burst(&mut self, kind: BurstKind, at: DVec3, radius: f32) {
        self.bursts.push(Burst { at, kind, radius, age: 0.0 });
        let (sparks, rocks) = if kind == BurstKind::Meteor { (90, 26) } else { (45, 0) };
        for _ in 0..sparks {
            let d = self.unit();
            let d = Vec3::new(d.x, d.y.abs() * 0.8 + 0.2, d.z).normalize();
            let speed = self.rng.range(4.0, 11.0) * radius / 4.0;
            let life = self.rng.range(0.5, 1.2);
            let size = self.rng.range(0.06, 0.16);
            self.embers.push(Ember { pos: at, vel: d * speed, age: 0.0, life, size, hot: FIRE_HOT, cool: FIRE_COOL, gravity: 4.0, drag: 1.6, rock: false });
        }
        for _ in 0..rocks {
            let d = self.unit();
            let d = Vec3::new(d.x, d.y.abs() + 0.4, d.z).normalize();
            let speed = self.rng.range(6.0, 14.0);
            let size = self.rng.range(0.12, 0.35);
            self.embers.push(Ember { pos: at, vel: d * speed, age: 0.0, life: self.rng.range(1.2, 2.0), size, hot: Vec3::ONE, cool: Vec3::ONE, gravity: 14.0, drag: 0.3, rock: true });
        }
    }

    /// The jet of a Fire Cast from `from` along `dir`, for this frame.
    pub fn flame_jet(&mut self, from: DVec3, dir: Vec3, dt: f32) {
        self.owed += dt * 140.0;
        let right = dir.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = right.cross(dir);
        while self.owed >= 1.0 {
            self.owed -= 1.0;
            let spread = 0.22;
            let d = (dir + right * self.rng.range(-spread, spread) + up * self.rng.range(-spread, spread)).normalize();
            let speed = self.rng.range(10.0, 15.0);
            let life = self.rng.range(0.45, 0.65);
            let start = from + (d * self.rng.range(0.0, 0.3)).as_dvec3();
            self.embers.push(Ember { pos: start, vel: d * speed, age: 0.0, life, size: 0.09, hot: FIRE_HOT, cool: FIRE_COOL, gravity: -2.5, drag: 1.2, rock: false });
        }
    }

    /// Embers shed behind a spell in flight.
    pub fn trail(&mut self, at: DVec3, kind: net::ProjectileKind, dt: f32) {
        use net::ProjectileKind as P;
        let (rate, hot, cool, size) = match kind {
            P::Fireball => (60.0, FIRE_HOT, FIRE_COOL, 0.08),
            P::Meteor => (180.0, FIRE_HOT, FIRE_COOL, 0.18),
            P::IceCone => (35.0, Vec3::new(0.75, 0.92, 1.0), Vec3::new(0.35, 0.6, 0.9), 0.05),
            _ => return,
        };
        let n = (rate * dt + self.rng.range(0.0, 1.0)) as usize;
        for _ in 0..n {
            let d = self.unit();
            let life = self.rng.range(0.25, 0.5);
            self.embers.push(Ember { pos: at + (d * 0.15).as_dvec3(), vel: d * 1.2, age: 0.0, life, size: size * self.rng.range(0.6, 1.3), hot, cool, gravity: -1.0, drag: 2.0, rock: false });
        }
    }

    /// Where a Meteor being aimed would fall (None when nothing is aimed).
    pub fn aim(&mut self, at: Option<(DVec3, f32)>) {
        self.aim = at;
    }

    pub fn update(&mut self, dt: f32) {
        for b in &mut self.bursts {
            b.age += dt;
        }
        self.bursts.retain(|b| b.age < b.life());
        for e in &mut self.embers {
            e.age += dt;
            e.vel *= (1.0 - e.drag * dt).max(0.0);
            e.vel.y -= e.gravity * dt;
            e.pos += (e.vel * dt).as_dvec3();
        }
        self.embers.retain(|e| e.age < e.life);
        // Keep it bounded however much is going on.
        if self.embers.len() > 1500 {
            let drop = self.embers.len() - 1500;
            self.embers.drain(0..drop);
        }
    }

    /// Draws everything, and returns the lights the bursts give off.
    pub fn draw(&self, renderer: &mut Renderer, camera: &Camera, time: f32) -> Vec<PointLight> {
        let mut lights = Vec::new();
        for b in &self.bursts {
            let t = b.age / b.life();
            // Swells fast, then sinks and cools.
            let grow = (t / 0.18).min(1.0);
            let size = b.radius * 0.75 * grow * (1.0 - ((t - 0.18).max(0.0) / 0.82).powf(1.6));
            let color = FIRE_HOT.lerp(FIRE_COOL, t);
            if size > 0.02 {
                renderer.draw_no_shadow(camera, self.ball, b.at, Quat::IDENTITY, Vec3::splat(size), color.extend(1.0));
                renderer.draw_no_shadow(camera, self.ball, b.at, Quat::IDENTITY, Vec3::splat(size * 0.55), Vec3::new(1.0, 0.9, 0.6).extend(1.0));
            }
            // The shock ring along the ground.
            let ring = b.radius * (0.3 + 1.1 * t);
            renderer.draw_no_shadow(camera, self.ring, b.at - DVec3::Y * 0.3, Quat::IDENTITY, Vec3::new(ring, 1.0, ring), (FIRE_HOT * (1.0 - t)).extend(1.0));
            let strength = (1.0 - t).powi(2) * if b.kind == BurstKind::Meteor { 5.0 } else { 3.0 };
            lights.push(PointLight { pos: b.at + DVec3::Y * 0.8, color: Vec3::new(1.0, 0.55, 0.2) * strength, radius: b.radius * 4.0, indoor: false, flicker: true, everywhere: true });
        }
        for e in &self.embers {
            if e.pos.distance(camera.pos) > 250.0 {
                continue;
            }
            let t = e.age / e.life;
            if e.rock {
                renderer.draw(camera, self.rock, e.pos, Quat::from_rotation_y(e.age * 5.0), Vec3::splat(e.size), Vec4::ONE);
                continue;
            }
            let size = e.size * (1.0 + t * 2.5) * (1.0 - t * t);
            renderer.draw_no_shadow(camera, self.ember, e.pos, Quat::IDENTITY, Vec3::splat(size), e.hot.lerp(e.cool, t).extend(1.0));
        }
        if let Some((at, radius)) = self.aim {
            // A pulsing ring where the Meteor will fall, and a smaller one inside.
            let pulse = 0.85 + 0.15 * (time * 6.0).sin();
            let tint = Vec4::new(1.0, 0.4, 0.08, 1.0);
            renderer.draw_no_shadow(camera, self.ring, at + DVec3::Y * 0.15, Quat::IDENTITY, Vec3::new(radius * pulse, 1.0, radius * pulse), tint);
            renderer.draw_no_shadow(camera, self.ring, at + DVec3::Y * 0.15, Quat::from_rotation_y(time), Vec3::new(radius * 0.35, 1.0, radius * 0.35), tint);
        }
        lights
    }
}
