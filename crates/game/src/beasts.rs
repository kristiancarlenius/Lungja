//! Beasts and monsters drawn as puppets: low poly parts built here, posed every frame from how the creature moves
//! and the state flags the host sends. Wolves, dire wolves, bears, polar bears, rats and giant rats walk on four
//! legs; trolls and ghouls on two; pixies hover on flapping wings; dragons walk, spread their wings and breathe
//! fire; serpent worms travel under the ground and burst out of it. The bird (a druid in Bird Form) hops on the
//! ground with its wings folded, and in the air glides with them spread or beats them.

use std::collections::HashMap;

use engine::camera::Camera;
use engine::glam::{DVec3, Mat4, Quat, Vec3, Vec4};
use engine::mesh::{MeshData, material as mat};
use engine::render::{MeshId, Renderer};
use net::{Breed, CreatureKind, FLAG_ATTACK, FLAG_BURROW, FLAG_DASH, FLAG_DEAD, FLAG_DRAW, FLAG_HURT, FLAG_STAGGER, FLAG_WINDUP, TrollAge};

use crate::assets::rgb;
use crate::client::RenderEntity;
use crate::props::{ball, limb, lumpy, place};

const PI: f32 = std::f32::consts::PI;
const BURROW_DEPTH: f64 = 4.5;
/// A coach's horse (drawn by `Beasts` itself): harnessed, not saddled.
const HARNESSED: u16 = 1 << 15;

fn rx(a: f32) -> Quat {
    Quat::from_rotation_x(a)
}

fn blob(r: Vec3, color: u32, seed: u64) -> MeshData {
    lumpy(ball(1.0, rgb(color)), 0.12, seed).scaled(r)
}

fn put_blob(m: &mut MeshData, at: Vec3, r: Vec3, color: u32, seed: u64, material: f32) {
    place(m, blob(r, color, seed), material, Quat::IDENTITY, at);
}

fn eye(m: &mut MeshData, at: Vec3, size: f32, color: u32) {
    m.append(&MeshData::icosphere(size, rgb(color)).glowing().translated(at));
}

// --- four legs ----------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Snout {
    Wolf,
    Bear,
    Rat,
    /// Horses and donkeys: the head part is the whole neck and head, turning at the withers (so it can graze).
    Horse,
}

#[derive(Clone, Copy)]
struct QuadLook {
    fur: u32,
    dark: u32,
    light: u32,
    eyes: u32,
    snout: Snout,
    /// Front and back leg joints (x is half the track).
    shoulder: Vec3,
    hip: Vec3,
    thigh: f32,
    shin: f32,
    leg_r: f32,
    /// Where the head turns, and its size.
    neck: Vec3,
    head: f32,
    tail: Vec3,
    tail_seg: f32,
    tail_n: usize,
    tail_r: f32,
    /// Body: chest, middle and hips as blobs (center, radii).
    body: [(Vec3, Vec3); 3],
    stride: f32,
}

fn quad_look(kind: CreatureKind) -> QuadLook {
    let wolf = QuadLook {
        fur: 0x6e6860,
        dark: 0x4a4540,
        light: 0x9a948a,
        eyes: 0xd8c040,
        snout: Snout::Wolf,
        shoulder: Vec3::new(0.14, 0.62, 0.42),
        hip: Vec3::new(0.14, 0.62, -0.42),
        thigh: 0.3,
        shin: 0.32,
        leg_r: 0.06,
        neck: Vec3::new(0.0, 0.8, 0.6),
        head: 1.0,
        tail: Vec3::new(0.0, 0.7, -0.62),
        tail_seg: 0.17,
        tail_n: 3,
        tail_r: 0.08,
        body: [(Vec3::new(0.0, 0.7, 0.3), Vec3::new(0.24, 0.26, 0.3)), (Vec3::new(0.0, 0.67, -0.08), Vec3::new(0.2, 0.21, 0.32)), (Vec3::new(0.0, 0.69, -0.42), Vec3::new(0.2, 0.21, 0.22))],
        stride: 1.6,
    };
    match kind {
        CreatureKind::DireWolf => QuadLook { fur: 0x3a3836, dark: 0x242220, light: 0x6a6662, eyes: 0xff5a2a, ..wolf },
        CreatureKind::Bear | CreatureKind::PolarBear => {
            let polar = kind == CreatureKind::PolarBear;
            QuadLook {
                fur: if polar { 0xece8e0 } else { 0x5a3e2a },
                dark: if polar { 0xc8c2b8 } else { 0x3e2a1c },
                light: if polar { 0xf8f6f0 } else { 0x7a5a3e },
                eyes: 0x1a1210,
                snout: Snout::Bear,
                shoulder: Vec3::new(0.26, 0.85, 0.5),
                hip: Vec3::new(0.26, 0.82, -0.5),
                thigh: 0.42,
                shin: 0.42,
                leg_r: 0.13,
                neck: Vec3::new(0.0, 1.05, 0.8),
                head: 1.55,
                tail: Vec3::new(0.0, 1.0, -0.85),
                tail_seg: 0.1,
                tail_n: 1,
                tail_r: 0.1,
                body: [(Vec3::new(0.0, 1.08, 0.45), Vec3::new(0.46, 0.5, 0.45)), (Vec3::new(0.0, 1.0, -0.05), Vec3::new(0.44, 0.44, 0.5)), (Vec3::new(0.0, 0.98, -0.5), Vec3::new(0.42, 0.42, 0.38))],
                stride: 2.2,
            }
        }
        CreatureKind::Rat | CreatureKind::GiantRat => {
            let giant = kind == CreatureKind::GiantRat;
            QuadLook {
                fur: if giant { 0x4a3c34 } else { 0x6a5a4e },
                dark: if giant { 0x2e2420 } else { 0x4a3e36 },
                light: 0x8a7a6e,
                eyes: if giant { 0xff3a2a } else { 0x1a1210 },
                snout: Snout::Rat,
                shoulder: Vec3::new(0.12, 0.3, 0.32),
                hip: Vec3::new(0.14, 0.3, -0.12),
                thigh: 0.14,
                shin: 0.15,
                leg_r: 0.04,
                neck: Vec3::new(0.0, 0.42, 0.5),
                head: 0.95,
                tail: Vec3::new(0.0, 0.34, -0.34),
                tail_seg: 0.16,
                tail_n: 6,
                tail_r: 0.035,
                body: [(Vec3::new(0.0, 0.43, 0.3), Vec3::new(0.2, 0.2, 0.24)), (Vec3::new(0.0, 0.42, 0.05), Vec3::new(0.24, 0.22, 0.28)), (Vec3::new(0.0, 0.38, -0.2), Vec3::new(0.23, 0.2, 0.2))],
                stride: 0.8,
            }
        }
        CreatureKind::Horse | CreatureKind::Donkey => {
            // The same pivots as the models' rig (tools/blender/creatures, EQUINE); the donkey is drawn smaller.
            let donkey = kind == CreatureKind::Donkey;
            QuadLook {
                fur: if donkey { 0x7c7166 } else { 0x6e4226 },
                dark: if donkey { 0x3e3630 } else { 0x1e1612 },
                light: if donkey { 0xd8d0c4 } else { 0xb08a68 },
                eyes: 0x100c0a,
                snout: Snout::Horse,
                shoulder: Vec3::new(0.2, 1.2, 0.62),
                hip: Vec3::new(0.2, 1.2, -0.62),
                thigh: 0.6,
                shin: 0.6,
                leg_r: 0.06,
                neck: Vec3::new(0.0, 1.45, 0.72),
                head: 1.0,
                tail: Vec3::new(0.0, 1.45, -0.92),
                tail_seg: 0.22,
                tail_n: 3,
                tail_r: 0.08,
                body: [(Vec3::new(0.0, 1.3, 0.48), Vec3::new(0.27, 0.35, 0.3)), (Vec3::new(0.0, 1.3, 0.0), Vec3::new(0.29, 0.32, 0.6)), (Vec3::new(0.0, 1.38, -0.52), Vec3::new(0.29, 0.3, 0.3))],
                stride: 3.0,
            }
        }
        _ => wolf,
    }
}

struct Quad {
    look: QuadLook,
    torso: MeshId,
    head: MeshId,
    jaw: MeshId,
    thigh: MeshId,
    shin: MeshId,
    back_thigh: MeshId,
    back_shin: MeshId,
    tail: MeshId,
    /// Horses and donkeys wear a saddle.
    saddle: Option<MeshId>,
}

fn quad(r: &mut Renderer, kind: CreatureKind) -> Quad {
    let l = quad_look(kind);
    let s = l.head;
    let mut torso = MeshData::default();
    for (k, (c, rad)) in l.body.iter().enumerate() {
        put_blob(&mut torso, *c, *rad, if k == 1 { l.fur } else { l.fur }, k as u64 + 3, mat::FUR);
    }
    // A darker back, a lighter belly, and a ruff, hump or nothing over the shoulders.
    put_blob(&mut torso, l.body[1].0 + Vec3::Y * l.body[1].1.y * 0.55, l.body[1].1 * Vec3::new(0.7, 0.45, 1.05), l.dark, 7, mat::FUR);
    put_blob(&mut torso, l.body[1].0 - Vec3::Y * l.body[1].1.y * 0.45, l.body[1].1 * Vec3::new(0.75, 0.5, 0.9), l.light, 8, mat::FUR);
    match l.snout {
        Snout::Wolf => put_blob(&mut torso, l.neck + Vec3::new(0.0, -0.05, -0.1), Vec3::new(0.22, 0.24, 0.2), l.light, 9, mat::FUR),
        Snout::Bear => put_blob(&mut torso, l.body[0].0 + Vec3::new(0.0, 0.32, -0.1), Vec3::new(0.36, 0.24, 0.36), l.fur, 9, mat::FUR),
        Snout::Rat | Snout::Horse => {}
    }
    // Head, at its pivot, facing +z.
    let mut head = MeshData::default();
    let mut jaw = MeshData::default();
    let black = 0x141210;
    match l.snout {
        Snout::Wolf => {
            put_blob(&mut head, Vec3::new(0.0, 0.06, 0.16) * s, Vec3::new(0.15, 0.14, 0.17) * s, l.fur, 11, mat::FUR);
            place(&mut head, MeshData::frustum(6, 0.09 * s, 0.05 * s, 0.26 * s, rgb(l.fur)), mat::FUR, rx(PI / 2.0 - 0.08), Vec3::new(0.0, 0.03, 0.26) * s);
            put_blob(&mut head, Vec3::new(0.0, 0.04, 0.53) * s, Vec3::new(0.035, 0.03, 0.025) * s, black, 12, mat::SKIN);
            for x in [-0.08f32, 0.08] {
                place(&mut head, MeshData::frustum(4, 0.05 * s, 0.0, 0.13 * s, rgb(l.dark)), mat::FUR, Quat::from_rotation_z(-x.signum() * 0.25), Vec3::new(x, 0.16, 0.1) * s);
                eye(&mut head, Vec3::new(x * 0.8, 0.1, 0.29) * s, 0.022 * s, l.eyes);
            }
            place(&mut jaw, MeshData::frustum(5, 0.06 * s, 0.035 * s, 0.24 * s, rgb(l.light)), mat::FUR, rx(PI / 2.0), Vec3::new(0.0, 0.0, 0.0));
            for x in [-0.03f32, 0.03] {
                place(&mut jaw, MeshData::frustum(3, 0.012 * s, 0.0, 0.05 * s, rgb(0xf0ead8)), mat::BONE, Quat::IDENTITY, Vec3::new(x, 0.02, 0.18) * s);
            }
        }
        Snout::Bear => {
            put_blob(&mut head, Vec3::new(0.0, 0.05, 0.1) * s, Vec3::new(0.17, 0.15, 0.17) * s, l.fur, 11, mat::FUR);
            put_blob(&mut head, Vec3::new(0.0, 0.0, 0.25) * s, Vec3::new(0.09, 0.075, 0.1) * s, l.light, 12, mat::FUR);
            put_blob(&mut head, Vec3::new(0.0, 0.03, 0.34) * s, Vec3::new(0.04, 0.03, 0.025) * s, black, 13, mat::SKIN);
            for x in [-0.12f32, 0.12] {
                put_blob(&mut head, Vec3::new(x, 0.17, 0.03) * s, Vec3::new(0.05, 0.05, 0.03) * s, l.dark, 14, mat::FUR);
                eye(&mut head, Vec3::new(x * 0.6, 0.09, 0.23) * s, 0.018 * s, l.eyes);
            }
            place(&mut jaw, MeshData::cuboid(Vec3::new(0.065, 0.03, 0.09) * s, rgb(l.light)), mat::FUR, Quat::IDENTITY, Vec3::new(0.0, -0.01, 0.12) * s);
            for x in [-0.04f32, 0.04] {
                place(&mut jaw, MeshData::frustum(3, 0.014 * s, 0.0, 0.05 * s, rgb(0xf0ead8)), mat::BONE, Quat::IDENTITY, Vec3::new(x, 0.02, 0.18) * s);
            }
        }
        Snout::Horse => {
            // Neck from the withers up to the poll, then the long head down to the muzzle.
            limb(&mut head, Vec3::ZERO, Vec3::new(0.0, 0.6, 0.42), 0.19, 0.12, 7, rgb(l.fur), mat::FUR);
            limb(&mut head, Vec3::new(0.0, 0.6, 0.42), Vec3::new(0.0, 0.32, 0.9), 0.1, 0.08, 7, rgb(l.fur), mat::FUR);
            put_blob(&mut head, Vec3::new(0.0, 0.33, 0.9), Vec3::new(0.08, 0.08, 0.09), l.dark, 12, mat::FUR);
            for k in 0..6 {
                let t = k as f32 / 5.0;
                put_blob(&mut head, Vec3::new(0.0, 0.12 + 0.5 * t, -0.08 + 0.42 * t), Vec3::new(0.04, 0.07, 0.07), l.dark, 13 + k as u64, mat::FUR);
            }
            for x in [-0.05f32, 0.05] {
                place(&mut head, MeshData::frustum(4, 0.03, 0.0, 0.14, rgb(l.fur)), mat::FUR, Quat::from_rotation_z(-x.signum() * 0.3), Vec3::new(x, 0.66, 0.4));
                eye(&mut head, Vec3::new(x * 1.5, 0.55, 0.55), 0.02, l.eyes);
            }
            place(&mut jaw, MeshData::cuboid(Vec3::new(0.05, 0.03, 0.08), rgb(l.fur)), mat::FUR, Quat::IDENTITY, Vec3::ZERO);
        }
        Snout::Rat => {
            put_blob(&mut head, Vec3::new(0.0, 0.03, 0.08) * s, Vec3::new(0.12, 0.11, 0.14) * s, l.fur, 11, mat::FUR);
            place(&mut head, MeshData::frustum(6, 0.08 * s, 0.025 * s, 0.24 * s, rgb(l.fur)), mat::FUR, rx(PI / 2.0 - 0.15), Vec3::new(0.0, 0.0, 0.15) * s);
            put_blob(&mut head, Vec3::new(0.0, 0.03, 0.4) * s, Vec3::new(0.025, 0.022, 0.02) * s, 0xc87a7a, 12, mat::SKIN);
            for x in [-1.0f32, 1.0] {
                // Big round ears with pink insides, whiskers.
                place(&mut head, MeshData::frustum(10, 0.07 * s, 0.07 * s, 0.012 * s, rgb(l.dark)), mat::FUR, Quat::from_rotation_z(x * 1.2) * rx(0.3), Vec3::new(x * 0.09, 0.14, 0.02) * s);
                place(&mut head, MeshData::frustum(10, 0.05 * s, 0.05 * s, 0.014 * s, rgb(0xc88a8a)), mat::SKIN, Quat::from_rotation_z(x * 1.2) * rx(0.3), Vec3::new(x * 0.092, 0.142, 0.03) * s);
                eye(&mut head, Vec3::new(x * 0.07, 0.07, 0.17) * s, 0.02 * s, l.eyes);
                for k in 0..2 {
                    limb(&mut head, Vec3::new(x * 0.03, 0.01, 0.36) * s, Vec3::new(x * 0.18, 0.03 - k as f32 * 0.04, 0.3) * s, 0.003 * s, 0.002 * s, 3, rgb(0x2a2420), mat::BONE);
                }
            }
            place(&mut jaw, MeshData::frustum(5, 0.04 * s, 0.02 * s, 0.2 * s, rgb(l.light)), mat::FUR, rx(PI / 2.0), Vec3::ZERO);
            for x in [-0.012f32, 0.012] {
                place(&mut jaw, MeshData::cuboid(Vec3::new(0.008, 0.02, 0.006) * s, rgb(0xe8d880)), mat::BONE, Quat::IDENTITY, Vec3::new(x, 0.03, 0.2) * s);
            }
        }
    }
    let leg = |len_a: f32, len_b: f32, r0: f32, color: u32, dark: u32, back: bool| {
        let mut thigh = MeshData::default();
        put_blob(&mut thigh, Vec3::new(0.0, -len_a * 0.25, if back { -0.03 } else { 0.0 }), Vec3::new(r0 * 1.5, len_a * 0.45, r0 * 1.9), color, 21, mat::FUR);
        limb(&mut thigh, Vec3::ZERO, Vec3::new(0.0, -len_a, 0.0), r0 * 1.2, r0, 5, rgb(color), mat::FUR);
        let mut shin = MeshData::default();
        limb(&mut shin, Vec3::ZERO, Vec3::new(0.0, -len_b, 0.0), r0, r0 * 0.8, 5, rgb(color), mat::FUR);
        place(&mut shin, MeshData::cuboid(Vec3::new(r0 * 1.2, r0 * 0.5, r0 * 1.6), rgb(dark)), mat::HIDE, Quat::IDENTITY, Vec3::new(0.0, -len_b, r0 * 0.6));
        (thigh, shin)
    };
    let (thigh, shin) = leg(l.thigh, l.shin, l.leg_r, l.fur, l.dark, false);
    let (back_thigh, back_shin) = leg(l.thigh, l.shin, l.leg_r * 1.1, l.fur, l.dark, true);
    let mut tail = MeshData::default();
    match l.snout {
        Snout::Wolf => put_blob(&mut tail, Vec3::new(0.0, 0.0, -l.tail_seg * 0.6), Vec3::new(l.tail_r, l.tail_r, l.tail_seg * 0.75), l.fur, 31, mat::FUR),
        Snout::Bear => put_blob(&mut tail, Vec3::new(0.0, 0.0, -0.05), Vec3::splat(l.tail_r), l.fur, 31, mat::FUR),
        Snout::Rat => limb(&mut tail, Vec3::ZERO, Vec3::new(0.0, 0.0, -l.tail_seg), l.tail_r, l.tail_r * 0.8, 4, rgb(0xb88a80), mat::SKIN),
        Snout::Horse => put_blob(&mut tail, Vec3::new(0.0, 0.0, -l.tail_seg * 0.5), Vec3::new(0.07, 0.08, l.tail_seg * 0.6), l.dark, 31, mat::FUR),
    }
    Quad {
        look: l,
        torso: r.upload_mesh(&torso),
        head: r.upload_mesh(&head),
        jaw: r.upload_mesh(&jaw),
        thigh: r.upload_mesh(&thigh),
        shin: r.upload_mesh(&shin),
        back_thigh: r.upload_mesh(&back_thigh),
        back_shin: r.upload_mesh(&back_shin),
        tail: r.upload_mesh(&tail),
        saddle: (l.snout == Snout::Horse).then(|| r.upload_mesh(&saddle())),
    }
}

/// A saddle on a blanket, with stirrups, in the frame of the horse's back (its seat at the origin).
fn saddle() -> MeshData {
    let mut m = MeshData::default();
    let (leather, dark, cloth, iron) = (rgb(0x6a3a1e), rgb(0x3a2010), rgb(0x8a2a22), rgb(0x8a8e94));
    // Blanket draped over the back, the seat, a raised pommel and cantle.
    place(&mut m, MeshData::cuboid(Vec3::new(0.34, 0.02, 0.32), cloth), mat::CLOTH, Quat::IDENTITY, Vec3::new(0.0, -0.06, 0.0));
    for x in [-1.0f32, 1.0] {
        place(&mut m, MeshData::cuboid(Vec3::new(0.015, 0.12, 0.22), cloth), mat::CLOTH, Quat::from_rotation_z(x * 0.3), Vec3::new(x * 0.31, -0.15, 0.0));
    }
    place(&mut m, MeshData::cuboid(Vec3::new(0.17, 0.05, 0.24), leather), mat::HIDE, Quat::IDENTITY, Vec3::new(0.0, 0.0, 0.0));
    place(&mut m, MeshData::cuboid(Vec3::new(0.1, 0.07, 0.04), leather), mat::HIDE, rx(-0.3), Vec3::new(0.0, 0.07, 0.22));
    place(&mut m, MeshData::cuboid(Vec3::new(0.15, 0.06, 0.04), leather), mat::HIDE, rx(0.3), Vec3::new(0.0, 0.07, -0.22));
    // Stirrup leathers and irons.
    for x in [-1.0f32, 1.0] {
        place(&mut m, MeshData::cuboid(Vec3::new(0.015, 0.25, 0.025), dark), mat::HIDE, Quat::IDENTITY, Vec3::new(x * 0.3, -0.3, 0.02));
        place(&mut m, MeshData::cuboid(Vec3::new(0.05, 0.015, 0.04), iron), mat::METAL, Quat::IDENTITY, Vec3::new(x * 0.3, -0.56, 0.02));
    }
    m
}

// --- carriage -----------------------------------------------------------------------------------------------------

/// The coach behind its two horses.
struct Coach {
    body: MeshId,
    wheel_big: MeshId,
    wheel_small: MeshId,
}

/// From the horses' middle (the carriage's position) back to the rear axle, along the road it came.
const COACH_LENGTH: f64 = 4.6;
const WHEEL_BIG: f32 = 0.72;
const WHEEL_SMALL: f32 = 0.55;

/// A wheel about the x axis: rim, spokes and hub.
fn wheel(radius: f32) -> MeshData {
    let mut m = MeshData::default();
    let (wood, iron) = (rgb(0x5a3a22), rgb(0x3a3a3e));
    let n = 16;
    for k in 0..n {
        let (a0, a1) = (k as f32 / n as f32 * std::f32::consts::TAU, (k + 1) as f32 / n as f32 * std::f32::consts::TAU);
        let p = |a: f32, r: f32, x: f32| Vec3::new(x, a.cos() * r, a.sin() * r);
        for (r0, r1, c) in [(radius - 0.06, radius, iron)] {
            m.quad(p(a0, r1, -0.05), p(a1, r1, -0.05), p(a1, r1, 0.05), p(a0, r1, 0.05), c);
            m.quad(p(a0, r0, 0.05), p(a1, r0, 0.05), p(a1, r0, -0.05), p(a0, r0, -0.05), c);
            m.quad(p(a0, r0, 0.05), p(a0, r1, 0.05), p(a1, r1, 0.05), p(a1, r0, 0.05), c);
            m.quad(p(a1, r0, -0.05), p(a1, r1, -0.05), p(a0, r1, -0.05), p(a0, r0, -0.05), c);
        }
    }
    for k in 0..10 {
        let a = k as f32 / 10.0 * std::f32::consts::TAU;
        place(&mut m, MeshData::cuboid(Vec3::new(0.018, radius * 0.47, 0.018), wood), mat::WOOD, Quat::from_rotation_x(a), Vec3::new(0.0, a.cos() * radius * 0.47, a.sin() * radius * 0.47));
    }
    place(&mut m, MeshData::frustum(10, 0.08, 0.08, 0.16, wood), mat::WOOD, Quat::from_rotation_z(PI / 2.0), Vec3::new(0.08, 0.0, 0.0));
    m
}

fn coach(r: &mut Renderer) -> Coach {
    // In the coach's frame: rear axle at the origin, +z toward the horses.
    let mut m = MeshData::default();
    let (wood, dark, trim, glass, roof, seat) = (rgb(0x4a2a1a), rgb(0x2a1a10), rgb(0xc8a050), rgb(0x2a3038), rgb(0x2a2420), rgb(0x8a2a22));
    // The cabin on its springs, windows and doors on each side, a curved roof with a rail.
    place(&mut m, MeshData::cuboid(Vec3::new(0.72, 0.62, 0.95), wood), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, 1.45, 0.95));
    place(&mut m, MeshData::cuboid(Vec3::new(0.76, 0.05, 1.0), trim), mat::METAL, Quat::IDENTITY, Vec3::new(0.0, 0.86, 0.95));
    place(&mut m, MeshData::cuboid(Vec3::new(0.76, 0.05, 1.0), trim), mat::METAL, Quat::IDENTITY, Vec3::new(0.0, 2.08, 0.95));
    place(&mut m, MeshData::cuboid(Vec3::new(0.8, 0.08, 1.05), roof), mat::HIDE, Quat::IDENTITY, Vec3::new(0.0, 2.16, 0.95));
    place(&mut m, MeshData::cuboid(Vec3::new(0.6, 0.06, 0.85), roof), mat::HIDE, Quat::IDENTITY, Vec3::new(0.0, 2.27, 0.95));
    for x in [-1.0f32, 1.0] {
        for z in [0.55f32, 1.35] {
            place(&mut m, MeshData::cuboid(Vec3::new(0.02, 0.22, 0.2), glass), mat::GLASS, Quat::IDENTITY, Vec3::new(x * 0.73, 1.62, z));
            place(&mut m, MeshData::cuboid(Vec3::new(0.025, 0.25, 0.23), trim), mat::METAL, Quat::IDENTITY, Vec3::new(x * 0.725, 1.62, z));
        }
        // Lanterns at the front corners.
        place(&mut m, MeshData::cuboid(Vec3::new(0.06, 0.1, 0.06), trim), mat::METAL, Quat::IDENTITY, Vec3::new(x * 0.82, 1.95, 1.95));
        place(&mut m, MeshData::icosphere(0.05, rgb(0xffd890)).glowing(), mat::GLASS, Quat::IDENTITY, Vec3::new(x * 0.82, 1.95, 1.95));
        // Leaf springs.
        for z in [0.0f32, 2.1] {
            place(&mut m, MeshData::cuboid(Vec3::new(0.06, 0.04, 0.28), dark), mat::METAL, Quat::IDENTITY, Vec3::new(x * 0.55, 0.78, z));
        }
    }
    // Undercarriage: perch from axle to axle, the axles.
    place(&mut m, MeshData::cuboid(Vec3::new(0.08, 0.06, 1.3), dark), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, 0.66, 1.05));
    place(&mut m, MeshData::cuboid(Vec3::new(0.95, 0.05, 0.05), dark), mat::METAL, Quat::IDENTITY, Vec3::new(0.0, WHEEL_BIG, 0.0));
    place(&mut m, MeshData::cuboid(Vec3::new(0.85, 0.05, 0.05), dark), mat::METAL, Quat::IDENTITY, Vec3::new(0.0, WHEEL_SMALL, 2.2));
    // The coachman's box: a raised bench with a footboard, ahead of the cabin.
    place(&mut m, MeshData::cuboid(Vec3::new(0.62, 0.32, 0.32), wood), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, 1.18, 2.15));
    place(&mut m, MeshData::cuboid(Vec3::new(0.6, 0.06, 0.24), seat), mat::CLOTH, Quat::IDENTITY, Vec3::new(0.0, 1.55, 2.12));
    place(&mut m, MeshData::cuboid(Vec3::new(0.6, 0.03, 0.2), wood), mat::WOOD, rx(-0.5), Vec3::new(0.0, 1.0, 2.62));
    // The pole forward to the horses' collars, and the swingletree.
    place(&mut m, MeshData::cuboid(Vec3::new(0.04, 0.04, 1.2), dark), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, 0.9, 3.4));
    place(&mut m, MeshData::cuboid(Vec3::new(0.8, 0.03, 0.03), dark), mat::WOOD, Quat::IDENTITY, Vec3::new(0.0, 0.95, 2.8));
    Coach { body: r.upload_mesh(&m), wheel_big: r.upload_mesh(&wheel(WHEEL_BIG)), wheel_small: r.upload_mesh(&wheel(WHEEL_SMALL)) }
}

/// Where a coach's cabin is, kept by the client: the horses' recent path (the cabin follows it), how far the
/// wheels have turned, and where the coachman's seat was last drawn.
#[derive(Default)]
struct CoachState {
    trail: std::collections::VecDeque<DVec3>,
    wheel: f32,
    seat: Option<(DVec3, Quat)>,
    seen: bool,
}

// --- two legs -----------------------------------------------------------------------------------------------------

struct Biped {
    torso: MeshId,
    head: MeshId,
    jaw: MeshId,
    upper_arm: MeshId,
    forearm: MeshId,
    thigh: MeshId,
    shin: MeshId,
    club: Option<MeshId>,
    hip: f32,
    thigh_len: f32,
    shoulder: Vec3,
    upper_len: f32,
    neck: Vec3,
    hunch: f32,
    troll: bool,
}

fn biped(r: &mut Renderer, kind: CreatureKind) -> Biped {
    let troll = matches!(kind, CreatureKind::Troll(_));
    let king = kind == CreatureKind::Troll(TrollAge::King);
    let (skin, dark, cloth) = if troll { (0x7a8a6a, 0x5a6a4e, 0x5a4632) } else { (0x8a9488, 0x5e665c, 0x3a3430) };
    let (hip, thigh_len, shin_len) = if troll { (0.78, 0.4, 0.38) } else { (0.92, 0.46, 0.44) };
    let shoulder = if troll { Vec3::new(0.38, 1.38, 0.08) } else { Vec3::new(0.22, 1.42, 0.05) };
    let (upper_len, fore_len) = if troll { (0.48, 0.55) } else { (0.36, 0.44) };
    let neck = if troll { Vec3::new(0.0, 1.5, 0.22) } else { Vec3::new(0.0, 1.5, 0.1) };
    let mut torso = MeshData::default();
    if troll {
        put_blob(&mut torso, Vec3::new(0.0, 0.95, 0.04), Vec3::new(0.38, 0.3, 0.32), skin, 1, mat::SKIN);
        put_blob(&mut torso, Vec3::new(0.0, 1.28, 0.06), Vec3::new(0.44, 0.28, 0.32), skin, 2, mat::SKIN);
        put_blob(&mut torso, Vec3::new(0.0, 1.38, -0.12), Vec3::new(0.34, 0.2, 0.2), dark, 3, mat::HIDE);
        place(&mut torso, MeshData::frustum(8, 0.4, 0.44, 0.34, rgb(cloth)), mat::HIDE, Quat::IDENTITY, Vec3::new(0.0, 0.62, 0.02));
        // Moss and warts on the back and shoulders.
        for (k, p) in [Vec3::new(-0.2, 1.45, -0.15), Vec3::new(0.25, 1.42, -0.1), Vec3::new(0.0, 1.2, -0.28)].into_iter().enumerate() {
            put_blob(&mut torso, p, Vec3::splat(0.08), [0x5a7a3a, 0x6a6a4a, 0x4a6a32][k], 10 + k as u64, mat::MOSS_GROUND);
        }
    } else {
        put_blob(&mut torso, Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.16, 0.16, 0.12), skin, 1, mat::SKIN);
        put_blob(&mut torso, Vec3::new(0.0, 1.28, 0.02), Vec3::new(0.22, 0.2, 0.14), skin, 2, mat::SKIN);
        for k in 0..4 {
            place(&mut torso, MeshData::cuboid(Vec3::new(0.17, 0.012, 0.02), rgb(dark)), mat::HIDE, Quat::IDENTITY, Vec3::new(0.0, 1.16 + k as f32 * 0.06, 0.13));
        }
        place(&mut torso, MeshData::frustum(7, 0.18, 0.22, 0.36, rgb(cloth)), mat::CLOTH, Quat::IDENTITY, Vec3::new(0.0, 0.6, 0.0));
        for k in 0..5 {
            let a = k as f32 / 5.0 * std::f32::consts::TAU;
            place(&mut torso, MeshData::cuboid(Vec3::new(0.05, 0.12, 0.01), rgb(cloth)), mat::CLOTH, Quat::from_rotation_y(a), Vec3::new(a.sin() * 0.2, 0.52, a.cos() * 0.2));
        }
    }
    let mut head = MeshData::default();
    let mut jaw = MeshData::default();
    if troll {
        put_blob(&mut head, Vec3::new(0.0, 0.1, 0.02), Vec3::new(0.15, 0.14, 0.15), skin, 4, mat::SKIN);
        place(&mut head, MeshData::frustum(5, 0.06, 0.02, 0.18, rgb(skin)), mat::SKIN, rx(PI / 2.0 + 0.4), Vec3::new(0.0, 0.1, 0.12));
        place(&mut head, MeshData::cuboid(Vec3::new(0.15, 0.03, 0.05), rgb(dark)), mat::HIDE, Quat::IDENTITY, Vec3::new(0.0, 0.17, 0.1));
        for x in [-0.06f32, 0.06] {
            eye(&mut head, Vec3::new(x, 0.13, 0.15), 0.018, 0xe8c040);
            place(&mut head, MeshData::frustum(4, 0.04, 0.0, 0.12, rgb(skin)), mat::SKIN, Quat::from_rotation_z(-x.signum() * 1.2), Vec3::new(x * 2.3, 0.12, 0.0));
        }
        if king {
            for k in 0..6 {
                let a = k as f32 / 6.0 * std::f32::consts::TAU;
                place(&mut head, MeshData::frustum(4, 0.03, 0.0, 0.09, rgb(0xc8a040)), mat::METAL, Quat::IDENTITY, Vec3::new(a.sin() * 0.11, 0.24, a.cos() * 0.11));
            }
            place(&mut head, MeshData::frustum(10, 0.13, 0.13, 0.04, rgb(0xc8a040)), mat::METAL, Quat::IDENTITY, Vec3::new(0.0, 0.22, 0.0));
        }
        place(&mut jaw, MeshData::cuboid(Vec3::new(0.13, 0.05, 0.1), rgb(skin)), mat::SKIN, Quat::IDENTITY, Vec3::new(0.0, -0.03, 0.06));
        for x in [-0.07f32, 0.07] {
            place(&mut jaw, MeshData::frustum(4, 0.022, 0.0, 0.11, rgb(0xe8dcc0)), mat::BONE, Quat::from_rotation_z(-x.signum() * 0.2), Vec3::new(x, 0.0, 0.13));
        }
    } else {
        put_blob(&mut head, Vec3::new(0.0, 0.1, 0.0), Vec3::new(0.1, 0.12, 0.11), skin, 4, mat::SKIN);
        for x in [-0.04f32, 0.04] {
            eye(&mut head, Vec3::new(x, 0.12, 0.09), 0.018, 0xa8ff6a);
        }
        place(&mut head, MeshData::cuboid(Vec3::new(0.07, 0.02, 0.02), rgb(dark)), mat::HIDE, Quat::IDENTITY, Vec3::new(0.0, 0.07, 0.1));
        place(&mut jaw, MeshData::cuboid(Vec3::new(0.065, 0.03, 0.07), rgb(skin)), mat::SKIN, Quat::IDENTITY, Vec3::new(0.0, -0.02, 0.05));
        for k in 0..4 {
            let x = -0.04 + k as f32 * 0.027;
            place(&mut jaw, MeshData::frustum(3, 0.008, 0.0, 0.03, rgb(0xd8d0a8)), mat::BONE, Quat::IDENTITY, Vec3::new(x, 0.005, 0.11));
        }
    }
    let r0 = if troll { 0.11 } else { 0.045 };
    let mut upper = MeshData::default();
    put_blob(&mut upper, Vec3::new(0.0, -upper_len * 0.35, 0.0), Vec3::new(r0 * 1.5, upper_len * 0.5, r0 * 1.5), skin, 5, mat::SKIN);
    let mut fore = MeshData::default();
    limb(&mut fore, Vec3::ZERO, Vec3::new(0.0, -fore_len, 0.0), r0 * 1.1, r0 * 0.9, 5, rgb(skin), mat::SKIN);
    put_blob(&mut fore, Vec3::new(0.0, -fore_len - r0, 0.02), Vec3::new(r0 * 1.3, r0 * 1.2, r0 * 1.4), skin, 6, mat::SKIN);
    if !troll {
        for k in 0..3 {
            let x = -0.03 + k as f32 * 0.03;
            limb(&mut fore, Vec3::new(x, -fore_len - 0.05, 0.03), Vec3::new(x, -fore_len - 0.2, 0.09), 0.012, 0.0, 3, rgb(0x2a2420), mat::BONE);
        }
    }
    let mut thigh = MeshData::default();
    put_blob(&mut thigh, Vec3::new(0.0, -thigh_len * 0.45, 0.0), Vec3::new(r0 * 1.6, thigh_len * 0.55, r0 * 1.6), skin, 7, mat::SKIN);
    let mut shin = MeshData::default();
    limb(&mut shin, Vec3::ZERO, Vec3::new(0.0, -shin_len, 0.0), r0 * 1.2, r0 * 0.95, 5, rgb(skin), mat::SKIN);
    place(&mut shin, MeshData::cuboid(Vec3::new(r0 * 1.2, r0 * 0.5, r0 * 2.0), rgb(dark)), mat::HIDE, Quat::IDENTITY, Vec3::new(0.0, -shin_len, r0 * 0.9));
    let club = troll.then(|| {
        let mut m = MeshData::default();
        let wood = rgb(0x5a4430);
        limb(&mut m, Vec3::new(0.0, 0.1, 0.0), Vec3::new(0.0, -0.9, 0.0), 0.04, 0.1, 6, wood, mat::LOGS);
        place(&mut m, lumpy(ball(0.17, wood), 0.25, 3), mat::LOGS, Quat::IDENTITY, Vec3::new(0.0, -0.95, 0.0));
        if king {
            for k in 0..5 {
                let a = k as f32 / 5.0 * std::f32::consts::TAU;
                place(&mut m, MeshData::frustum(4, 0.03, 0.0, 0.12, rgb(0x6a6e76)), mat::METAL, Quat::from_rotation_arc(Vec3::Y, Vec3::new(a.cos(), 0.0, a.sin())), Vec3::new(a.cos() * 0.15, -0.95, a.sin() * 0.15));
            }
        }
        r.upload_mesh(&m)
    });
    Biped {
        torso: r.upload_mesh(&torso),
        head: r.upload_mesh(&head),
        jaw: r.upload_mesh(&jaw),
        upper_arm: r.upload_mesh(&upper),
        forearm: r.upload_mesh(&fore),
        thigh: r.upload_mesh(&thigh),
        shin: r.upload_mesh(&shin),
        club,
        hip,
        thigh_len,
        shoulder,
        upper_len,
        neck,
        hunch: if troll { 0.28 } else { 0.22 },
        troll,
    }
}

// --- pixie --------------------------------------------------------------------------------------------------------

struct Pixie {
    body: MeshId,
    wing: MeshId,
    arm: MeshId,
    orb: MeshId,
}

fn pixie(r: &mut Renderer) -> Pixie {
    let mut body = MeshData::default();
    let skin = 0xf0d8c8;
    // A leaf dress, a big head with pointed ears and a tuft of bright hair, dangling legs.
    place(&mut body, MeshData::frustum(6, 0.07, 0.03, 0.14, rgb(0x5aa84a)), mat::LEAVES, Quat::IDENTITY, Vec3::new(0.0, -0.08, 0.0));
    put_blob(&mut body, Vec3::new(0.0, 0.1, 0.0), Vec3::new(0.065, 0.07, 0.06), skin, 1, mat::SKIN);
    for x in [-0.025f32, 0.025] {
        limb(&mut body, Vec3::new(x, -0.08, 0.0), Vec3::new(x * 1.4, -0.2, -0.02), 0.012, 0.008, 4, rgb(skin), mat::SKIN);
        eye(&mut body, Vec3::new(x * 1.1, 0.11, 0.055), 0.01, 0x40e0ff);
        place(&mut body, MeshData::frustum(4, 0.016, 0.0, 0.08, rgb(skin)), mat::SKIN, Quat::from_rotation_z(-x.signum() * 1.1), Vec3::new(x * 2.4, 0.11, 0.0));
    }
    put_blob(&mut body, Vec3::new(0.0, 0.17, -0.01), Vec3::new(0.06, 0.035, 0.06), 0xff7ac8, 2, mat::FUR);
    let mut wing = MeshData::default();
    // One wing along +x: a thin glowing leaf.
    let leaf = lumpy(ball(1.0, rgb(0xd8f0ff)), 0.08, 5).scaled(Vec3::new(0.14, 0.005, 0.06)).glowing();
    wing.append(&leaf.translated(Vec3::new(0.14, 0.0, 0.0)));
    let mut arm = MeshData::default();
    limb(&mut arm, Vec3::ZERO, Vec3::new(0.0, -0.1, 0.0), 0.01, 0.008, 4, rgb(skin), mat::SKIN);
    let orb = MeshData::icosphere(0.05, rgb(0xff9af0)).glowing();
    Pixie { body: r.upload_mesh(&body), wing: r.upload_mesh(&wing), arm: r.upload_mesh(&arm), orb: r.upload_mesh(&orb) }
}

// --- bird ---------------------------------------------------------------------------------------------------------

struct Bird {
    body: MeshId,
    head: MeshId,
    tail: MeshId,
    legs: MeshId,
    /// Inner and outer wing, right then left (mirrored).
    wing_in: [MeshId; 2],
    wing_out: [MeshId; 2],
}

/// Inner wing length, shoulder to wrist.
const WING_IN: f32 = 0.52;

fn bird(r: &mut Renderer) -> Bird {
    let (brown, dark, pale, cream, gold) = (0x5c3f26, 0x3a2717, 0x8a6a48, 0xe6dcc6, 0xe0b030);
    let mut body = MeshData::default();
    put_blob(&mut body, Vec3::ZERO, Vec3::new(0.13, 0.12, 0.3), brown, 11, mat::FUR);
    put_blob(&mut body, Vec3::new(0.0, -0.04, 0.03), Vec3::new(0.1, 0.09, 0.22), pale, 12, mat::FUR);
    let mut head = MeshData::default();
    put_blob(&mut head, Vec3::new(0.0, 0.02, 0.05), Vec3::new(0.085, 0.085, 0.1), cream, 13, mat::FUR);
    place(&mut head, MeshData::frustum(6, 0.034, 0.004, 0.1, rgb(gold)), mat::WOOD, rx(PI / 2.0), Vec3::new(0.0, 0.0, 0.12));
    for x in [-0.05f32, 0.05] {
        eye(&mut head, Vec3::new(x, 0.04, 0.1), 0.012, 0xf0c020);
    }
    let mut tail = MeshData::default();
    put_blob(&mut tail, Vec3::new(0.0, 0.0, -0.15), Vec3::new(0.13, 0.016, 0.17), dark, 14, mat::FUR);
    put_blob(&mut tail, Vec3::new(0.0, 0.01, -0.2), Vec3::new(0.11, 0.012, 0.13), cream, 15, mat::FUR);
    let mut legs = MeshData::default();
    for x in [-0.05f32, 0.05] {
        limb(&mut legs, Vec3::new(x, 0.0, 0.0), Vec3::new(x, -0.22, 0.02), 0.025, 0.014, 5, rgb(gold), mat::SKIN);
        for k in [-1.0f32, 0.0, 1.0] {
            limb(&mut legs, Vec3::new(x, -0.22, 0.02), Vec3::new(x + k * 0.03, -0.24, 0.08), 0.01, 0.005, 4, rgb(0x302820), mat::SKIN);
        }
    }
    // Wings along +x: a broad inner part, and an outer part ending in spread primary feathers.
    let mut wing_in = MeshData::default();
    put_blob(&mut wing_in, Vec3::new(WING_IN * 0.5, 0.0, -0.03), Vec3::new(WING_IN * 0.52, 0.024, 0.16), brown, 16, mat::FUR);
    put_blob(&mut wing_in, Vec3::new(WING_IN * 0.45, 0.012, 0.03), Vec3::new(WING_IN * 0.45, 0.014, 0.07), pale, 17, mat::FUR);
    let mut wing_out = MeshData::default();
    put_blob(&mut wing_out, Vec3::new(0.28, 0.0, -0.05), Vec3::new(0.3, 0.02, 0.12), dark, 18, mat::FUR);
    for k in 0..5 {
        let a = -0.25 + k as f32 * 0.13;
        let at = Vec3::new(0.55, 0.0, -0.05) + Vec3::new(a.cos(), 0.0, -a.sin()) * 0.08;
        put_blob(&mut wing_out, at, Vec3::new(0.11, 0.008, 0.026), dark, 19 + k as u64, mat::FUR);
    }
    let pair = |r: &mut Renderer, m: &MeshData| [r.upload_mesh(m), r.upload_mesh(&mirrored(m))];
    Bird {
        body: r.upload_mesh(&body),
        head: r.upload_mesh(&head),
        tail: r.upload_mesh(&tail),
        legs: r.upload_mesh(&legs),
        wing_in: pair(r, &wing_in),
        wing_out: pair(r, &wing_out),
    }
}

// --- dragon -------------------------------------------------------------------------------------------------------

struct DragonBody {
    torso: MeshId,
    neck: MeshId,
    head: MeshId,
    jaw: MeshId,
    tail: Vec<MeshId>,
    thigh: MeshId,
    shin: MeshId,
    /// Right wing, then the left one (mirrored).
    wing_arm: [MeshId; 2],
    wing_hand: [MeshId; 2],
    fire: MeshId,
}

/// The same mesh mirrored left to right.
fn mirrored(m: &MeshData) -> MeshData {
    let mut out = m.clone();
    for v in &mut out.vertices {
        v.pos[0] = -v.pos[0];
        v.normal[0] = -v.normal[0];
    }
    for tri in out.vertices.chunks_mut(3) {
        tri.swap(1, 2);
    }
    out
}

fn dragon(r: &mut Renderer, breed: Breed) -> DragonBody {
    let (scale, belly, horn) = match breed {
        Breed::Ruby => (0x8a1e1e, 0xd8a060, 0x2a1a14),
        Breed::Emerald => (0x2a6a3a, 0xb8c870, 0x2a2a1a),
        Breed::Sapphire => (0x2a4a8a, 0xa8c8e0, 0xe8e8f0),
        Breed::Golden => (0xc89a30, 0xf0d890, 0x6a4a1a),
    };
    let mut torso = MeshData::default();
    put_blob(&mut torso, Vec3::new(0.0, 2.05, 1.0), Vec3::new(0.95, 0.9, 1.05), scale, 1, mat::HIDE);
    put_blob(&mut torso, Vec3::new(0.0, 2.0, -0.4), Vec3::new(1.0, 0.92, 1.2), scale, 2, mat::HIDE);
    put_blob(&mut torso, Vec3::new(0.0, 1.55, 0.3), Vec3::new(0.8, 0.5, 1.5), belly, 3, mat::HIDE);
    for k in 0..7 {
        let z = 1.6 - k as f32 * 0.5;
        let y = 2.95 - (k as f32 - 3.0).powi(2) * 0.02;
        place(&mut torso, MeshData::frustum(4, 0.14, 0.0, 0.35, rgb(horn)), mat::BONE, rx(-0.3), Vec3::new(0.0, y - 0.05, z));
    }
    let mut neck = MeshData::default();
    limb(&mut neck, Vec3::ZERO, Vec3::new(0.0, 0.0, 1.05), 0.5, 0.42, 8, rgb(scale), mat::HIDE);
    place(&mut neck, MeshData::frustum(4, 0.1, 0.0, 0.25, rgb(horn)), mat::BONE, Quat::IDENTITY, Vec3::new(0.0, 0.42, 0.5));
    place(&mut neck, blob(Vec3::new(0.3, 0.2, 0.5), belly, 4), mat::HIDE, Quat::IDENTITY, Vec3::new(0.0, -0.25, 0.5));
    let mut head = MeshData::default();
    put_blob(&mut head, Vec3::new(0.0, 0.12, 0.2), Vec3::new(0.42, 0.38, 0.45), scale, 5, mat::HIDE);
    place(&mut head, MeshData::frustum(6, 0.3, 0.16, 0.9, rgb(scale)), mat::HIDE, rx(PI / 2.0 - 0.05), Vec3::new(0.0, 0.12, 0.45));
    for x in [-1.0f32, 1.0] {
        eye(&mut head, Vec3::new(x * 0.24, 0.3, 0.45), 0.06, 0xffc83a);
        let base = Vec3::new(x * 0.22, 0.4, 0.05);
        crate::props::horn(&mut head, &crate::props::curve(base, base + Vec3::new(x * 0.2, 0.25, -0.5), base + Vec3::new(x * 0.25, 0.5, -1.0), 5), 0.1, rgb(horn));
        place(&mut head, MeshData::frustum(4, 0.05, 0.0, 0.18, rgb(horn)), mat::BONE, Quat::IDENTITY, Vec3::new(x * 0.1, 0.25, 1.2));
    }
    let mut jaw = MeshData::default();
    place(&mut jaw, MeshData::frustum(6, 0.24, 0.13, 0.85, rgb(belly)), mat::HIDE, rx(PI / 2.0 + 0.05), Vec3::ZERO);
    for k in 0..5 {
        for x in [-1.0f32, 1.0] {
            let z = 0.2 + k as f32 * 0.14;
            place(&mut jaw, MeshData::frustum(3, 0.035, 0.0, 0.1, rgb(0xf0ead8)), mat::BONE, Quat::IDENTITY, Vec3::new(x * (0.16 - k as f32 * 0.02), 0.05, z));
        }
    }
    let mut tail = Vec::new();
    for k in 0..6 {
        let r0 = 0.5 * (1.0 - k as f32 / 6.5);
        let r1 = 0.5 * (1.0 - (k + 1) as f32 / 6.5);
        let mut seg = MeshData::default();
        limb(&mut seg, Vec3::ZERO, Vec3::new(0.0, 0.0, -0.8), r0, r1, 7, rgb(scale), mat::HIDE);
        place(&mut seg, MeshData::frustum(4, r0 * 0.3, 0.0, r0 * 0.6, rgb(horn)), mat::BONE, rx(-0.3), Vec3::new(0.0, r0 * 0.85, -0.4));
        if k == 5 {
            place(&mut seg, MeshData::frustum(4, 0.3, 0.0, 0.55, rgb(scale)).scaled(Vec3::new(1.0, 0.25, 1.0)), mat::HIDE, rx(-PI / 2.0), Vec3::new(0.0, 0.0, -0.75));
        }
        tail.push(r.upload_mesh(&seg));
    }
    let mut thigh = MeshData::default();
    put_blob(&mut thigh, Vec3::new(0.0, -0.4, 0.0), Vec3::new(0.32, 0.55, 0.38), scale, 6, mat::HIDE);
    let mut shin = MeshData::default();
    limb(&mut shin, Vec3::ZERO, Vec3::new(0.0, -0.85, 0.0), 0.2, 0.16, 6, rgb(scale), mat::HIDE);
    place(&mut shin, MeshData::cuboid(Vec3::new(0.24, 0.08, 0.3), rgb(scale)), mat::HIDE, Quat::IDENTITY, Vec3::new(0.0, -0.85, 0.15));
    for x in [-0.14f32, 0.0, 0.14] {
        place(&mut shin, MeshData::frustum(4, 0.04, 0.0, 0.18, rgb(horn)), mat::BONE, rx(PI / 2.0), Vec3::new(x, -0.88, 0.42));
    }
    // A wing along +x from its root: an arm, then a hand with three long fingers and the membrane between them.
    let mut wing_arm = MeshData::default();
    limb(&mut wing_arm, Vec3::ZERO, Vec3::new(1.8, 0.0, 0.0), 0.16, 0.1, 6, rgb(scale), mat::HIDE);
    let mut wing_hand = MeshData::default();
    let membrane = rgb(scale) * 0.75;
    let tips = [Vec3::new(2.6, 0.2, -0.6), Vec3::new(2.4, 0.0, -1.6), Vec3::new(1.6, -0.1, -2.4)];
    for (k, tip) in tips.iter().enumerate() {
        limb(&mut wing_hand, Vec3::ZERO, *tip, 0.07, 0.02, 4, rgb(scale), mat::HIDE);
        let prev = if k == 0 { Vec3::new(0.0, 0.0, 0.1) } else { tips[k - 1] };
        wing_hand.tri(Vec3::ZERO, prev, *tip, membrane);
        wing_hand.tri(Vec3::ZERO, *tip, prev, membrane);
    }
    // The membrane's back edge reaches the body.
    wing_hand.tri(Vec3::ZERO, tips[2], Vec3::new(-1.6, -0.3, -1.2), membrane * 0.9);
    wing_hand.tri(Vec3::ZERO, Vec3::new(-1.6, -0.3, -1.2), tips[2], membrane * 0.9);
    let mut fire = MeshData::default();
    for (k, (rad, len, c)) in [(0.35f32, 2.4f32, 0xff6a1a), (0.25, 2.0, 0xffa53a), (0.14, 1.4, 0xfff0a0)].into_iter().enumerate() {
        let cone = MeshData::frustum(7, rad, 0.0, len, rgb(c)).glowing();
        fire.append_transformed(&cone, rx(PI / 2.0) * Quat::from_rotation_y(k as f32), 1.0, Vec3::ZERO, Vec3::ONE);
    }
    DragonBody {
        torso: r.upload_mesh(&torso),
        neck: r.upload_mesh(&neck),
        head: r.upload_mesh(&head),
        jaw: r.upload_mesh(&jaw),
        tail,
        thigh: r.upload_mesh(&thigh),
        shin: r.upload_mesh(&shin),
        wing_arm: [r.upload_mesh(&wing_arm), r.upload_mesh(&mirrored(&wing_arm))],
        wing_hand: [r.upload_mesh(&wing_hand), r.upload_mesh(&mirrored(&wing_hand))],
        fire: r.upload_mesh(&fire),
    }
}

// --- serpent worm -------------------------------------------------------------------------------------------------

struct Worm {
    rings: Vec<MeshId>,
    head: MeshId,
    mound: MeshId,
}

const WORM_RINGS: usize = 9;

fn worm(r: &mut Renderer) -> Worm {
    let skin = 0x8a6a4a;
    let plate = 0x6a4e36;
    let mut rings = Vec::new();
    for k in 0..WORM_RINGS {
        let rad = 0.62 - k as f32 * 0.025;
        let mut m = MeshData::default();
        place(&mut m, MeshData::frustum(10, rad, rad * 0.94, 0.62, rgb(skin)), mat::SKIN, Quat::IDENTITY, Vec3::ZERO);
        place(&mut m, MeshData::frustum(10, rad * 1.06, rad * 1.06, 0.12, rgb(plate)), mat::HIDE, Quat::IDENTITY, Vec3::Y * 0.5);
        for j in 0..4 {
            let a = j as f32 / 4.0 * std::f32::consts::TAU + k as f32 * 0.4;
            place(&mut m, MeshData::frustum(4, 0.07, 0.0, 0.2, rgb(plate)), mat::BONE, Quat::from_rotation_arc(Vec3::Y, Vec3::new(a.cos(), 0.2, a.sin()).normalize()), Vec3::new(a.cos() * rad, 0.3, a.sin() * rad));
        }
        rings.push(r.upload_mesh(&m));
    }
    // The head points along +y: a round maw ringed with teeth, three mandibles.
    let mut head = MeshData::default();
    place(&mut head, MeshData::frustum(10, 0.42, 0.55, 0.45, rgb(skin)), mat::SKIN, Quat::IDENTITY, Vec3::ZERO);
    place(&mut head, MeshData::frustum(10, 0.4, 0.4, 0.04, rgb(0x5a1a1a)), mat::SKIN, Quat::IDENTITY, Vec3::Y * 0.42);
    for k in 0..12 {
        let a = k as f32 / 12.0 * std::f32::consts::TAU;
        let p = Vec3::new(a.cos() * 0.44, 0.45, a.sin() * 0.44);
        place(&mut head, MeshData::frustum(3, 0.05, 0.0, 0.2, rgb(0xf0e6c8)), mat::BONE, Quat::from_rotation_arc(Vec3::Y, (Vec3::Y * 0.3 - p.with_y(0.0)).normalize()), p);
    }
    for k in 0..3 {
        let a = k as f32 / 3.0 * std::f32::consts::TAU;
        let base = Vec3::new(a.cos() * 0.5, 0.4, a.sin() * 0.5);
        crate::props::horn(&mut head, &crate::props::curve(base, base + Vec3::new(a.cos() * 0.35, 0.4, a.sin() * 0.35), base + Vec3::new(a.cos() * 0.05, 0.75, a.sin() * 0.05), 4), 0.09, rgb(plate));
    }
    let mut mound = MeshData::default();
    place(&mut mound, lumpy(ball(1.0, rgb(0x5a4a38)), 0.3, 7).scaled(Vec3::new(1.5, 0.35, 1.5)), mat::DIRT, Quat::IDENTITY, Vec3::ZERO);
    for k in 0..6 {
        let a = k as f32 / 6.0 * std::f32::consts::TAU;
        place(&mut mound, lumpy(ball(0.18, rgb(0x6a645c)), 0.3, k), mat::ROCK, Quat::IDENTITY, Vec3::new(a.cos() * 1.3, 0.05, a.sin() * 1.3));
    }
    Worm { rings, head: r.upload_mesh(&head), mound: r.upload_mesh(&mound) }
}

// --- posing -------------------------------------------------------------------------------------------------------

enum Body {
    Quad(Quad),
    Biped(Biped),
    Pixie(Pixie),
    Dragon(DragonBody),
    Worm(Worm),
    Bird(Bird),
}

#[derive(Default)]
struct Pose {
    last: Option<DVec3>,
    phase: f32,
    stride: f32,
    crouch: f32,
    lunge: f32,
    jaw: f32,
    rear: f32,
    raise: f32,
    lean: f32,
    rise: f32,
    wings: f32,
    /// Horses and donkeys: head down to the grass.
    graze: f32,
    seen: bool,
}

fn approach(v: &mut f32, target: f32, rate: f32, dt: f32) {
    *v += (target - *v) * (rate * dt).min(1.0);
}

/// Places parts of one creature: a point and turn in its own frame, scaled to its size. With a rigged model
/// (`rec`) the parts are not drawn but remembered by name, to pose the model's bones of the same names.
struct Puppet<'a> {
    r: &'a mut Renderer,
    camera: &'a Camera,
    pos: DVec3,
    rot: Quat,
    scale: f32,
    tint: Vec4,
    light: Option<f32>,
    rec: Option<HashMap<String, (Vec3, Quat)>>,
    /// Records only, draws nothing (for fitting hitboxes).
    quiet: bool,
}

impl Puppet<'_> {
    /// Draws a mesh that is never part of the rig (fire, a spell, the mound over a burrow).
    fn put(&mut self, mesh: MeshId, at: Vec3, rot: Quat) {
        if self.quiet {
            return;
        }
        let world = self.pos + (self.rot * (at * self.scale)).as_dvec3();
        self.r.draw_lit(self.camera, mesh, world, self.rot * rot, Vec3::splat(self.scale), self.tint, self.light);
    }

    /// One body part: the bone `name` of a rigged model, or else the part's own mesh.
    /// Records a bone only a model has (nothing is drawn for it by the puppet).
    fn mark(&mut self, name: &str, at: Vec3, rot: Quat) {
        if let Some(rec) = &mut self.rec {
            rec.insert(name.to_string(), (at, rot));
        }
    }

    fn part(&mut self, name: String, mesh: MeshId, at: Vec3, rot: Quat) {
        match &mut self.rec {
            Some(rec) => {
                rec.insert(name, (at, rot));
            }
            None => self.put(mesh, at, rot),
        }
    }
}

/// A creature model from assets/models/creatures, made by tools/blender/creatures: one skinned mesh whose bones
/// are named after the puppet's parts and stand at their pivots in the rest pose, so the puppet's poses move it.
struct RigModel {
    mesh: MeshId,
    names: Vec<String>,
    inverse_bind: Vec<Mat4>,
    /// Each bone's rest turn, from its bind matrix.
    rest: Vec<Quat>,
}

impl RigModel {
    fn load(r: &mut Renderer, path: &std::path::Path) -> anyhow::Result<(RigModel, engine::mesh::SkinnedMeshData)> {
        let bytes = std::fs::read(path)?;
        let gltf = gltf::Gltf::from_slice(&bytes)?;
        let blob: &[u8] = gltf.blob.as_deref().ok_or_else(|| anyhow::anyhow!("no binary chunk"))?;
        let doc = &gltf.document;
        let buffers = |b: gltf::Buffer| match b.source() {
            gltf::buffer::Source::Bin => Some(blob),
            _ => None,
        };
        let rig = crate::character::read_rig(doc, &buffers)?;
        let mut cache = crate::character::ImageCache::default();
        let images = cache.add_all(doc, blob);
        let mut mesh = crate::character::read_skinned(doc, blob, &images, false);
        if mesh.vertices.is_empty() {
            anyhow::bail!("no skinned mesh");
        }
        let first = cache.flush(r);
        crate::character::place_layers(&mut mesh, first);
        let names = rig.joints.iter().map(|&j| rig.names[j].clone()).collect();
        let rest = rig.inverse_bind.iter().map(|m| Quat::from_mat4(&m.inverse()).normalize()).collect();
        Ok((RigModel { mesh: r.upload_skinned_mesh(&mesh), names, inverse_bind: rig.inverse_bind.clone(), rest }, mesh))
    }

    /// Joint matrices from the parts the puppet placed; bones it did not place keep their rest pose.
    fn joints(&self, rec: &HashMap<String, (Vec3, Quat)>) -> Vec<Mat4> {
        (0..self.names.len())
            .map(|j| match rec.get(&self.names[j]) {
                Some((at, rot)) => Mat4::from_rotation_translation(*rot * self.rest[j], *at) * self.inverse_bind[j],
                None => Mat4::IDENTITY,
            })
            .collect()
    }
}

/// The model files a creature kind may use, best first.
fn model_names(kind: CreatureKind) -> Vec<String> {
    let mut v: Vec<&str> = match kind {
        CreatureKind::Wolf => vec!["wolf"],
        CreatureKind::DireWolf => vec!["dire_wolf", "wolf"],
        CreatureKind::Bear => vec!["bear"],
        CreatureKind::PolarBear => vec!["polar_bear", "bear"],
        CreatureKind::Rat => vec!["rat"],
        CreatureKind::GiantRat => vec!["giant_rat", "rat"],
        CreatureKind::Serpent => vec!["serpent"],
        CreatureKind::Pixie => vec!["pixie"],
        CreatureKind::Horse => vec!["horse"],
        CreatureKind::Donkey => vec!["donkey", "horse"],
        CreatureKind::Dragon(_) => vec!["dragon"],
        _ => vec![],
    };
    let breed = if let CreatureKind::Dragon(b) = kind { Some(format!("dragon_{}", format!("{b:?}").to_lowercase())) } else { None };
    let mut out: Vec<String> = breed.into_iter().collect();
    out.extend(v.drain(..).map(String::from));
    out
}

fn creature_dir() -> Option<std::path::PathBuf> {
    let mut roots = vec![std::path::PathBuf::from(".")];
    if let Ok(exe) = std::env::current_exe() {
        roots.extend(exe.ancestors().skip(1).map(std::path::Path::to_path_buf));
    }
    roots.into_iter().map(|r| r.join("assets/models/creatures")).find(|p| p.is_dir())
}

fn key(name: &str, k: usize) -> String {
    format!("{name}_{k}")
}

pub struct Beasts {
    coach: Option<Coach>,
    coaches: HashMap<u64, CoachState>,
    bodies: HashMap<CreatureKind, Body>,
    /// Rigged models, when there is one for the kind (else the puppet's own parts are drawn).
    rigs: HashMap<CreatureKind, Option<RigModel>>,
    poses: HashMap<u64, Pose>,
    time: f32,
}

impl Default for Beasts {
    fn default() -> Self {
        Self::new()
    }
}

impl Beasts {
    pub fn new() -> Self {
        Self { coach: None, coaches: HashMap::new(), bodies: HashMap::new(), rigs: HashMap::new(), poses: HashMap::new(), time: 0.0 }
    }

    pub fn begin(&mut self, dt: f32) {
        self.time += dt;
        for p in self.poses.values_mut() {
            p.seen = false;
        }
        for c in self.coaches.values_mut() {
            c.seen = false;
        }
    }

    pub fn end(&mut self) {
        self.poses.retain(|_, p| p.seen);
        self.coaches.retain(|_, c| c.seen);
    }

    /// Where the coachman sits on a coach drawn this frame (hips, and the way the coach faces).
    pub fn coach_seat(&self, id: u64) -> Option<(DVec3, Quat)> {
        self.coaches.get(&id).and_then(|c| c.seat)
    }

    /// A coach: two horses side by side at its position, harnessed, and the cabin following their path.
    fn draw_coach(&mut self, r: &mut Renderer, camera: &Camera, e: &RenderEntity, dt: f32, light: Option<f32>) {
        if self.coach.is_none() {
            self.coach = Some(coach(r));
        }
        for (k, side) in [(1u64, -0.62f32), (2, 0.62)] {
            let horse = RenderEntity { id: e.id ^ (k << 60), pos: e.pos + (e.rot * Vec3::new(side, 0.0, 0.0)).as_dvec3(), state: (e.state & !net::FLAG_RIDDEN & !net::FLAG_GRAZE) | HARNESSED, ..*e };
            self.draw(r, camera, &horse, CreatureKind::Horse, dt, light);
        }
        let s = self.coaches.entry(e.id).or_default();
        s.seen = true;
        // The trail of the horses' path, a point every 25 cm; the rear axle is COACH_LENGTH back along it.
        let fwd = (e.rot * Vec3::Z).as_dvec3();
        if s.trail.is_empty() {
            for k in 0..=(COACH_LENGTH / 0.25) as usize + 2 {
                s.trail.push_back(e.pos - fwd * (k as f64 * 0.25));
            }
        }
        let moved = s.trail.front().map_or(0.0, |f| f.with_y(0.0).distance(e.pos.with_y(0.0)));
        if moved > 0.25 {
            s.trail.push_front(e.pos);
            s.wheel += moved as f32;
            while s.trail.len() > (COACH_LENGTH / 0.25) as usize + 40 {
                s.trail.pop_back();
            }
        } else if let Some(f) = s.trail.front_mut() {
            *f = e.pos;
        }
        let mut left = COACH_LENGTH;
        let mut axle = e.pos;
        for w in s.trail.iter().collect::<Vec<_>>().windows(2) {
            let d = w[0].distance(*w[1]);
            if d >= left {
                axle = w[0].lerp(*w[1], left / d.max(1e-6));
                left = 0.0;
                break;
            }
            left -= d;
            axle = *w[1];
        }
        if left > 0.0 {
            axle -= fwd * left;
        }
        let along = (e.pos - axle).normalize_or(fwd);
        let rot = Quat::from_rotation_arc(Vec3::Z, along.as_vec3());
        let c = self.coach.as_ref().unwrap();
        let tint = if e.state & net::FLAG_HURT != 0 { Vec4::new(1.4, 0.7, 0.7, 1.0) } else { Vec4::ONE };
        r.draw_lit(camera, c.body, axle, rot, Vec3::ONE, tint, light);
        for (z, radius, mesh) in [(0.0f32, WHEEL_BIG, c.wheel_big), (2.2, WHEEL_SMALL, c.wheel_small)] {
            for x in [-0.88f32, 0.88] {
                let at = axle + (rot * Vec3::new(x, radius, z)).as_dvec3();
                r.draw_lit(camera, mesh, at, rot * Quat::from_rotation_x(s.wheel / radius), Vec3::ONE, tint, light);
            }
        }
        s.seat = Some((axle + (rot * Vec3::new(0.0, 1.6, 2.12)).as_dvec3(), rot));
    }

    /// True for the kinds drawn here.
    pub fn handles(kind: CreatureKind) -> bool {
        matches!(
            kind,
            CreatureKind::Wolf
                | CreatureKind::DireWolf
                | CreatureKind::Bear
                | CreatureKind::PolarBear
                | CreatureKind::Rat
                | CreatureKind::GiantRat
                | CreatureKind::Pixie
                | CreatureKind::Ghoul
                | CreatureKind::Troll(_)
                | CreatureKind::Dragon(_)
                | CreatureKind::Serpent
                | CreatureKind::Bird
                | CreatureKind::Horse
                | CreatureKind::Donkey
                | CreatureKind::Carriage
        )
    }

    /// Loads every kind that has a model, so their fitted hitboxes reach the host before anyone fights them.
    pub fn prepare(&mut self, r: &mut Renderer, camera: &Camera) {
        use net::Breed;
        let kinds = [
            CreatureKind::Wolf,
            CreatureKind::DireWolf,
            CreatureKind::Bear,
            CreatureKind::PolarBear,
            CreatureKind::Rat,
            CreatureKind::GiantRat,
            CreatureKind::Serpent,
            CreatureKind::Pixie,
            CreatureKind::Horse,
            CreatureKind::Donkey,
            CreatureKind::Dragon(Breed::Ruby),
            CreatureKind::Dragon(Breed::Emerald),
            CreatureKind::Dragon(Breed::Sapphire),
            CreatureKind::Dragon(Breed::Golden),
        ];
        for kind in kinds {
            self.ensure(r, camera, kind);
        }
    }

    /// Builds a kind's puppet and loads its model on first use; fits its hitboxes to the model in the idle pose.
    fn ensure(&mut self, r: &mut Renderer, camera: &Camera, kind: CreatureKind) {
        if self.bodies.contains_key(&kind) {
            return;
        }
        let body = match kind {
            CreatureKind::Pixie => Body::Pixie(pixie(r)),
            CreatureKind::Ghoul | CreatureKind::Troll(_) => Body::Biped(biped(r, kind)),
            CreatureKind::Dragon(b) => Body::Dragon(dragon(r, b)),
            CreatureKind::Serpent => Body::Worm(worm(r)),
            CreatureKind::Bird => Body::Bird(bird(r)),
            _ => Body::Quad(quad(r, kind)),
        };
        let loaded = creature_dir().and_then(|dir| {
            model_names(kind).into_iter().map(|n| dir.join(format!("{n}.glb"))).find(|p| p.is_file()).and_then(|p| match RigModel::load(r, &p) {
                Ok(m) => {
                    log::info!("creature model {}", p.display());
                    Some(m)
                }
                Err(e) => {
                    log::warn!("could not load {}: {e:#}", p.display());
                    None
                }
            })
        });
        if let Some((model, mesh)) = &loaded {
            // The idle pose: standing (a worm risen out of the ground), nothing happening.
            let pose = Pose { rise: 1.0, ..Default::default() };
            let mut p = Puppet { r, camera, pos: DVec3::ZERO, rot: Quat::IDENTITY, scale: 1.0, tint: Vec4::ONE, light: None, rec: Some(HashMap::new()), quiet: true };
            match &body {
                Body::Quad(q) => draw_quad(&mut p, q, &pose, 0.0, 0),
                Body::Biped(b) => draw_biped(&mut p, b, &pose, 0.0, 0),
                Body::Pixie(px) => draw_pixie(&mut p, px, &pose, 0.0, 0, 0),
                Body::Dragon(d) => draw_dragon(&mut p, d, &pose, 0.0, 0),
                Body::Worm(w) => draw_worm(&mut p, w, &pose, 0.0, 0),
                Body::Bird(b) => draw_bird(&mut p, b, &pose, 0.0, 0, 0),
            }
            if let Some(rec) = p.rec.take() {
                let boxes = crate::hitfit::fit(mesh, &model.joints(&rec), &model.names, 1.0);
                log::info!("{}: {} hitboxes fitted to its model", kind.name(), boxes.len());
                net::fit_hitboxes(kind, boxes);
            }
        }
        self.bodies.insert(kind, body);
        self.rigs.insert(kind, loaded.map(|(m, _)| m));
    }

    pub fn draw(&mut self, r: &mut Renderer, camera: &Camera, e: &RenderEntity, kind: CreatureKind, dt: f32, light: Option<f32>) {
        if kind == CreatureKind::Carriage {
            self.draw_coach(r, camera, e, dt, light);
            return;
        }
        self.ensure(r, camera, kind);
        let rig = self.rigs.get(&kind).and_then(Option::as_ref);
        let time = self.time;
        let s = e.state;
        let pose = self.poses.entry(e.id).or_default();
        pose.seen = true;
        let moved = pose.last.map_or(0.0, |l| l.with_y(0.0).distance(e.pos.with_y(0.0)) as f32);
        pose.last = Some(e.pos);
        let speed = moved / dt.max(1e-4);
        let scale = kind.scale();
        approach(&mut pose.stride, if speed > 0.3 * scale { 1.0 } else { 0.0 }, 8.0, dt);
        let windup = s & (FLAG_WINDUP | FLAG_DRAW) != 0;
        approach(&mut pose.crouch, if windup { 1.0 } else { 0.0 }, 6.0, dt);
        approach(&mut pose.lunge, if s & FLAG_ATTACK != 0 { 1.0 } else { 0.0 }, 18.0, dt);
        approach(&mut pose.jaw, if s & FLAG_ATTACK != 0 { 0.2 } else if windup { 1.0 } else { 0.05 }, 14.0, dt);
        approach(&mut pose.lean, if s & FLAG_STAGGER != 0 { 1.0 } else { 0.0 }, 8.0, dt);
        approach(&mut pose.rise, if s & FLAG_BURROW != 0 { 0.0 } else { 1.0 }, 3.0, dt);
        approach(&mut pose.wings, if windup || s & FLAG_DASH != 0 { 1.0 } else { 0.0 }, 3.0, dt);
        approach(&mut pose.graze, if s & net::FLAG_GRAZE != 0 { 1.0 } else { 0.0 }, 1.5, dt);
        let mut tint = if s & FLAG_HURT != 0 { Vec4::new(1.6, 0.55, 0.5, 1.0) } else { Vec4::ONE };
        let mut rot = e.rot;
        let mut pos = e.pos;
        if s & FLAG_DEAD != 0 {
            tint = Vec4::new(0.75, 0.72, 0.7, 1.0);
            pose.stride = 0.0;
            // Lie on the side, unless the host already rolled it over.
            if (e.rot * Vec3::Y).y > 0.9 {
                rot = e.rot * Quat::from_rotation_z(PI / 2.0);
                pos += DVec3::Y * (0.25 * scale) as f64;
            }
        }
        let body = &self.bodies[&kind];
        let mut p = Puppet { r, camera, pos, rot, scale, tint, light, rec: rig.map(|_| HashMap::new()), quiet: false };
        match body {
            Body::Quad(q) => {
                let stride_len = q.look.stride * scale;
                pose.phase += moved / stride_len * std::f32::consts::TAU;
                let bear = matches!(kind, CreatureKind::Bear | CreatureKind::PolarBear);
                approach(&mut pose.rear, if bear && windup { 1.0 } else { 0.0 }, 5.0, dt);
                // A harnessed coach horse wears no saddle.
                let saddle = q.saddle;
                let q = &Quad { saddle: if s & HARNESSED != 0 { None } else { saddle }, ..*q };
                draw_quad(&mut p, q, pose, time, e.id);
            }
            Body::Biped(b) => {
                pose.phase += moved / (1.3 * scale) * std::f32::consts::TAU;
                approach(&mut pose.raise, if windup { 1.0 } else if s & FLAG_ATTACK != 0 { -0.4 } else { 0.0 }, if s & FLAG_ATTACK != 0 { 20.0 } else { 6.0 }, dt);
                draw_biped(&mut p, b, pose, time, e.id);
            }
            Body::Pixie(px) => draw_pixie(&mut p, px, pose, time, e.id, s),
            Body::Dragon(d) => {
                pose.phase += moved / (4.0 * scale) * std::f32::consts::TAU;
                draw_dragon(&mut p, d, pose, time, s);
            }
            Body::Worm(w) => {
                p.pos += DVec3::Y * BURROW_DEPTH * (s & FLAG_BURROW != 0) as u8 as f64;
                draw_worm(&mut p, w, pose, time, s);
            }
            Body::Bird(b) => {
                pose.phase += moved / 0.22 * std::f32::consts::TAU;
                draw_bird(&mut p, b, pose, time, e.id, s);
            }
        }
        if let (Some(m), Some(rec)) = (rig, p.rec.take())
            && !rec.is_empty()
        {
            let joints = m.joints(&rec);
            p.r.draw_skinned(p.camera, m.mesh, p.pos, p.rot, Vec3::splat(p.scale), p.tint, &joints, p.light);
        }
    }
}

fn draw_quad(p: &mut Puppet, q: &Quad, pose: &Pose, time: f32, id: u64) {
    let l = &q.look;
    let st = pose.stride;
    let bob = (pose.phase * 2.0).sin().abs() * 0.025 * st;
    let breathe = (time * 2.0 + id as f32).sin() * 0.008;
    // The body turns about the hips: down at the front when crouching, up on its hind legs when a bear rears.
    let pitch = -0.12 * pose.crouch * (1.0 - pose.rear) + 0.12 * pose.lunge - 1.0 * pose.rear;
    let body_rot = rx(pitch) * Quat::from_rotation_z(pose.lean * 0.15 * (time * 20.0).sin());
    let hip = Vec3::new(0.0, l.hip.y, l.hip.z);
    let shift = Vec3::new(0.0, bob + breathe - 0.05 * pose.crouch, 0.3 * pose.lunge * l.shoulder.z.abs() * 2.0);
    let at = |v: Vec3| hip + body_rot * (v - hip) + shift;
    p.part("torso".into(), q.torso, at(Vec3::ZERO), body_rot);
    // Head: lower when lunging, up when rearing, a little wag.
    let head_rot = body_rot * rx(0.25 * pose.lunge - 0.15 * pose.crouch + 0.6 * pose.rear + 1.15 * pose.graze) * Quat::from_rotation_y((time * 1.3 + id as f32).sin() * 0.08 * (1.0 - st));
    let neck = at(l.neck);
    p.part("head".into(), q.head, neck, head_rot);
    if let Some(saddle) = q.saddle {
        p.put(saddle, at(Vec3::new(0.0, 1.62, 0.05)), body_rot);
    }
    let jaw_at = match l.snout {
        Snout::Wolf => Vec3::new(0.0, -0.01, 0.2) * l.head,
        Snout::Bear => Vec3::new(0.0, -0.03, 0.08) * l.head,
        Snout::Rat => Vec3::new(0.0, -0.03, 0.14) * l.head,
        Snout::Horse => Vec3::new(0.0, 0.3, 0.86),
    };
    p.part("jaw".into(), q.jaw, neck + head_rot * jaw_at, head_rot * rx(0.55 * pose.jaw));
    // Legs: a trot, front left with back right.
    for (k, side) in [-1.0f32, 1.0].into_iter().enumerate() {
        for front in [true, false] {
            let joint = if front { l.shoulder } else { l.hip };
            let root = at(Vec3::new(side * joint.x, joint.y, joint.z));
            let offset = if front == (k == 0) { 0.0 } else { PI };
            let ph = pose.phase + offset;
            let mut swing = -ph.sin() * 0.55 * st;
            let mut bend = (ph.cos().max(0.0)) * 0.7 * st;
            if front && pose.rear > 0.01 {
                swing = swing * (1.0 - pose.rear) - 1.1 * pose.rear;
                bend = bend * (1.0 - pose.rear) + 0.9 * pose.rear;
            }
            if !front {
                swing += 0.9 * pose.rear;
            }
            let leg_rot = body_rot * rx(swing - pitch * (1.0 - pose.rear));
            let (thigh, shin) = if front { (q.thigh, q.shin) } else { (q.back_thigh, q.back_shin) };
            let leg = format!("leg_{}_{}", if front { "front" } else { "back" }, if side < 0.0 { "n" } else { "p" });
            p.part(key(&leg, 0), thigh, root, leg_rot);
            let knee = root + leg_rot * Vec3::new(0.0, -l.thigh, 0.0);
            let shin_rot = leg_rot * rx(if front { -bend } else { bend });
            p.part(key(&leg, 1), shin, knee, shin_rot);
        }
    }
    // Tail: a chain, swaying.
    let mut at_tail = at(l.tail);
    // A horse's tail hangs, and streams out behind at a gallop.
    let mut tail_rot = body_rot * rx(match l.snout {
        Snout::Rat => 0.15,
        Snout::Horse => -1.25 + 0.7 * st,
        _ => 0.5 - 0.3 * st,
    });
    for k in 0..l.tail_n {
        tail_rot *= Quat::from_rotation_y((time * 3.0 + k as f32 * 0.7 + id as f32).sin() * 0.18) * rx(if l.snout == Snout::Rat { 0.06 } else { 0.0 });
        p.part(key("tail", k), q.tail, at_tail, tail_rot);
        at_tail += tail_rot * Vec3::new(0.0, 0.0, -l.tail_seg);
    }
}

fn draw_biped(p: &mut Puppet, b: &Biped, pose: &Pose, time: f32, id: u64) {
    let st = pose.stride;
    let swing = pose.phase.sin() * 0.55 * st;
    let bob = (pose.phase * 2.0).sin().abs() * 0.04 * st;
    let breathe = (time * 1.6 + id as f32).sin() * 0.01;
    let hunch = b.hunch + 0.15 * pose.crouch - 0.3 * pose.lean + 0.25 * pose.lunge;
    let hip = Vec3::new(0.0, b.hip + bob - 0.06 * pose.crouch, 0.0);
    let upper = rx(hunch);
    let at = |v: Vec3| hip + upper * (v - Vec3::new(0.0, b.hip, 0.0));
    // Parts are modeled standing; `at` turns a point about the hip.
    p.put(b.torso, at(Vec3::ZERO) + Vec3::Y * breathe, upper);
    let head_rot = upper * rx(-hunch * 0.7 + 0.2 * pose.lunge);
    let neck = at(b.neck);
    p.put(b.head, neck, head_rot);
    p.put(b.jaw, neck + head_rot * Vec3::new(0.0, 0.03, 0.04), head_rot * rx(0.5 * pose.jaw));
    for side in [-1.0f32, 1.0] {
        // Legs swing opposite each other, arms opposite the legs.
        let leg = rx(-swing * side);
        let root = Vec3::new(side * if b.troll { 0.2 } else { 0.1 }, hip.y, 0.0);
        p.put(b.thigh, root, leg);
        let knee = root + leg * Vec3::new(0.0, -b.thigh_len, 0.0);
        p.put(b.shin, knee, leg * rx(((pose.phase + if side > 0.0 { 0.0 } else { PI }).cos().max(0.0)) * 0.6 * st + 0.1 * pose.crouch));
        let shoulder = at(Vec3::new(side * b.shoulder.x, b.shoulder.y, b.shoulder.z));
        let striking = side > 0.0 || !b.troll;
        let lift = if striking { -2.6 * pose.raise.max(0.0) + 1.4 * pose.raise.min(0.0) * -1.0 } else { -0.3 * pose.crouch };
        let arm = upper * rx(swing * side * 0.8 - hunch * 0.6 + lift) * Quat::from_rotation_z(side * (0.15 + 0.25 * pose.crouch * (!b.troll) as u8 as f32));
        p.put(b.upper_arm, shoulder, arm);
        let elbow = shoulder + arm * Vec3::new(0.0, -b.upper_len, 0.0);
        let fore = arm * rx(-0.35 - 0.5 * pose.crouch);
        p.put(b.forearm, elbow, fore);
        if let Some(club) = b.club
            && side > 0.0
        {
            let hand = elbow + fore * Vec3::new(0.0, -0.6, 0.0);
            p.put(club, hand, fore * rx(PI / 2.0 + 0.4));
        }
    }
}

fn draw_pixie(p: &mut Puppet, px: &Pixie, pose: &Pose, time: f32, id: u64, state: u16) {
    let t = time + id as f32 * 0.37;
    let center = Vec3::new((t * 0.9).sin() * 0.05, 1.55 + (t * 3.0).sin() * 0.06, 0.0);
    let tilt = rx(0.35 * pose.stride - 0.3 * pose.crouch);
    p.part("body".into(), px.body, center, tilt);
    p.mark("head", center, tilt);
    let flap = (t * 38.0).sin() * 0.7;
    for side in [-1.0f32, 1.0] {
        for (k, (y, spread)) in [(0.06f32, 0.25f32), (-0.02, -0.15)].into_iter().enumerate() {
            let root = center + tilt * Vec3::new(side * 0.02, y, -0.05);
            let base = if side > 0.0 { Quat::IDENTITY } else { Quat::from_rotation_y(PI) };
            let w = tilt * base * Quat::from_rotation_y(-0.5 - k as f32 * 0.2) * Quat::from_rotation_z(spread + flap);
            p.part(format!("wing_{}_{k}", if side < 0.0 { "n" } else { "p" }), px.wing, root, w);
        }
        // Where the model's shoulders are (assets/models/creatures/pixie.glb).
        let shoulder = center + tilt * Vec3::new(side * 0.044, 0.087, 0.005);
        let casting = state & (FLAG_DRAW | FLAG_ATTACK) != 0;
        let arm = tilt * rx(if casting { -1.5 } else { 0.2 + (t * 2.0).sin() * 0.1 }) * Quat::from_rotation_z(side * 0.3);
        p.part(format!("arm_{}", if side < 0.0 { "n" } else { "p" }), px.arm, shoulder, arm);
    }
    if state & FLAG_DRAW != 0 {
        let glow = 0.6 + pose.crouch * 1.2;
        let at = center + tilt * Vec3::new(0.0, 0.05, 0.14);
        let world = p.pos + (p.rot * (at * p.scale)).as_dvec3();
        p.r.draw_lit(p.camera, px.orb, world, p.rot, Vec3::splat(p.scale * glow), Vec4::ONE, p.light);
    }
}

/// The bird: `pose.wings` is how far it is in the air (0 standing, wings folded; 1 flying, wings spread). In the
/// air `FLAG_DASH` beats the wings, otherwise it glides. Standing, it sits up a little and hops as it walks.
fn draw_bird(p: &mut Puppet, b: &Bird, pose: &Pose, time: f32, id: u64, state: u16) {
    let air = pose.wings.clamp(0.0, 1.0);
    let ground = 1.0 - air;
    let t = time + id as f32 * 0.37;
    let hop = (pose.phase * 0.5).sin().abs() * 0.05 * pose.stride * ground;
    let center = Vec3::new(0.0, 0.3 * ground + hop, 0.0);
    let body_rot = rx(-0.4 * ground);
    p.part("body".into(), b.body, center, body_rot);
    let look = (t * 0.9).sin() * 0.5 * ground * (1.0 - pose.stride);
    p.part("head".into(), b.head, center + body_rot * Vec3::new(0.0, 0.08, 0.28), body_rot * rx(0.4 * ground) * Quat::from_rotation_y(look));
    p.part("tail".into(), b.tail, center + body_rot * Vec3::new(0.0, 0.02, -0.25), body_rot * rx(-0.25 * ground + 0.05 * (t * 1.7).sin() * air));
    p.part("legs".into(), b.legs, center + body_rot * Vec3::new(0.0, -0.08, 0.02), body_rot * rx(0.4 * ground + 1.35 * air));
    // Wings: a beat when flapping, a slow sway gliding; folded flat against the sides on the ground.
    let beat = if state & FLAG_DASH != 0 { (t * 9.0).sin() } else { 0.06 * (t * 1.3).sin() };
    let lag = if state & FLAG_DASH != 0 { (t * 9.0 - 0.6).sin() } else { beat };
    let fold = 1.35 * ground;
    let fold_out = 3.25 * ground;
    let stand = 1.2 * ground;
    let in_flap = (0.12 + beat * 0.75) * air;
    let out_flap = (0.05 + lag * 0.45) * air;
    for (k, side) in [(0usize, 1.0f32), (1, -1.0)] {
        let tag = if side > 0.0 { "p" } else { "n" };
        let root = center + body_rot * Vec3::new(side * 0.1, 0.05, 0.06);
        let inner = body_rot * Quat::from_rotation_y(side * fold) * Quat::from_rotation_z(side * in_flap);
        p.part(format!("wing_{tag}_0"), b.wing_in[k], root, inner * rx(-stand));
        let wrist = root + inner * Vec3::new(side * WING_IN, 0.0, 0.0);
        let outer = body_rot * Quat::from_rotation_y(side * (fold + fold_out)) * Quat::from_rotation_z(side * (in_flap + out_flap));
        p.part(format!("wing_{tag}_1"), b.wing_out[k], wrist, outer * rx(-stand));
    }
}

fn draw_dragon(p: &mut Puppet, d: &DragonBody, pose: &Pose, time: f32, state: u16) {
    let st = pose.stride;
    let bob = (pose.phase * 2.0).sin().abs() * 0.06 * st;
    let breathe = (time * 1.1).sin() * 0.04;
    let lift = Vec3::new(0.0, bob + breathe - 0.15 * pose.crouch, 0.4 * pose.lunge);
    p.part("torso".into(), d.torso, lift, Quat::IDENTITY);
    // Neck: three links from the shoulders up to the head, drawn back while it takes a breath, thrust out to bite.
    let breathing = state & FLAG_DRAW != 0;
    let draw_back = pose.crouch * if breathing { 1.0 } else { 0.4 };
    let mut at = Vec3::new(0.0, 2.45, 1.85) + lift;
    let mut rot = rx(-0.55 + 0.5 * draw_back - 0.35 * pose.lunge);
    for k in 0..3 {
        rot *= Quat::from_rotation_y((time * 0.7 + k as f32).sin() * 0.06) * rx(0.12 - 0.2 * draw_back * (k == 2) as u8 as f32);
        p.part(key("neck", k), d.neck, at, rot);
        at += rot * Vec3::new(0.0, 0.0, 1.0);
    }
    let head_rot = rot * rx(0.5 - 0.35 * draw_back + 0.3 * pose.lunge);
    p.part("head".into(), d.head, at, head_rot);
    let open = if breathing { 0.2 + 0.6 * pose.crouch } else { pose.jaw * 0.7 };
    p.part("jaw".into(), d.jaw, at + head_rot * Vec3::new(0.0, -0.08, 0.25), head_rot * rx(open));
    if state & FLAG_ATTACK != 0 && pose.wings > 0.3 {
        p.put(d.fire, at + head_rot * Vec3::new(0.0, 0.0, 1.2), head_rot);
    }
    // Tail.
    let mut at = Vec3::new(0.0, 1.95, -1.5) + lift;
    let mut rot = rx(0.18);
    for (k, seg) in d.tail.iter().enumerate() {
        rot *= Quat::from_rotation_y((time * 1.4 - k as f32 * 0.6).sin() * 0.14) * rx(-0.03);
        p.part(key("tail", k), *seg, at, rot);
        at += rot * Vec3::new(0.0, 0.0, -0.8);
    }
    // Legs.
    for (k, side) in [-1.0f32, 1.0].into_iter().enumerate() {
        for front in [true, false] {
            let root = Vec3::new(side * 0.85, if front { 1.75 } else { 1.65 }, if front { 1.2 } else { -0.85 }) + lift;
            let ph = pose.phase + if front == (k == 0) { 0.0 } else { PI };
            let swing = -ph.sin() * 0.45 * st;
            let leg = rx(swing);
            let name = format!("leg_{}_{}", if front { "front" } else { "back" }, if side < 0.0 { "n" } else { "p" });
            p.part(key(&name, 0), d.thigh, root, leg);
            let knee = root + leg * Vec3::new(0.0, -0.8, 0.0);
            p.part(key(&name, 1), d.shin, knee, leg * rx(if front { -0.2 } else { 0.25 } * (1.0 + ph.cos().max(0.0) * st)));
        }
        // Wings: folded along the back at rest, spread and beating when roused. The left one mirrors the right.
        let spread = pose.wings;
        let beat = (time * 4.0).sin() * 0.35 * spread;
        let m = side.signum();
        let root = Vec3::new(side * 0.6, 2.75, 0.8) + lift;
        let arm_rot = Quat::from_rotation_y(-m * 1.25 * (1.0 - spread)) * Quat::from_rotation_z(m * (0.25 * (1.0 - spread) + 0.3 * spread + beat));
        let i = (side < 0.0) as usize;
        let wing = format!("wing_{}", if side < 0.0 { "n" } else { "p" });
        p.part(key(&wing, 0), d.wing_arm[i], root, arm_rot);
        let wrist = root + arm_rot * Vec3::new(m * 1.8, 0.0, 0.0);
        let hand_rot = arm_rot * Quat::from_rotation_y(-m * 1.9 * (1.0 - spread)) * Quat::from_rotation_z(-m * (0.3 * spread + beat * 0.6 + 0.35 * (1.0 - spread)));
        p.part(key(&wing, 1), d.wing_hand[i], wrist, hand_rot);
    }
}

fn draw_worm(p: &mut Puppet, w: &Worm, pose: &Pose, time: f32, state: u16) {
    let mound_rot = Quat::from_rotation_y(time * 0.4);
    let mound_scale = 1.0 + (time * 5.0).sin() * 0.05;
    let world = p.pos;
    p.r.draw_lit(p.camera, w.mound, world, p.rot * mound_rot, Vec3::new(mound_scale, 1.0, mound_scale) * p.scale, p.tint, p.light);
    if pose.rise < 0.02 && state & FLAG_BURROW != 0 {
        return;
    }
    // The body rises out of the ground in an arc: rearing back on the windup, striking forward and down.
    let sink = (1.0 - pose.rise) * 4.0;
    let back = pose.crouch * 0.9;
    let strike = pose.lunge;
    let point = |t: f32| -> Vec3 {
        let y = t * 3.4 - sink;
        let z = -0.4 + t * t * (1.0 - 1.6 * back) * 1.2 + strike * t * t * 1.6;
        let sway = (time * 1.5 - t * 3.0).sin() * 0.18 * t;
        Vec3::new(sway, y - strike * t * t * 1.2 + back * t * 0.4, z)
    };
    for k in 0..WORM_RINGS {
        let t0 = k as f32 / WORM_RINGS as f32;
        let t1 = (k + 1) as f32 / WORM_RINGS as f32;
        let (a, b) = (point(t0), point(t1));
        if b.y < -0.3 {
            continue;
        }
        let dir = (b - a).normalize_or(Vec3::Y);
        p.part(key("ring", k), w.rings[k], a, Quat::from_rotation_arc(Vec3::Y, dir));
    }
    let tip = point(1.0);
    let dir = (tip - point(0.92)).normalize_or(Vec3::Y);
    if tip.y > -0.2 {
        p.part("head".into(), w.head, tip, Quat::from_rotation_arc(Vec3::Y, dir) * Quat::from_rotation_y(time * 0.5));
    }
}
