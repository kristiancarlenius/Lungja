//! Hitboxes fitted to the models: a capsule along every bone that carries enough of the mesh, in the pose the model
//! stands in (the puppet's idle pose for beasts, the idle clip for people), handed to the host as chains of spheres
//! (`net::fit_hitboxes`). Hits then land where the body is: legs, arms, tails, necks and wings count, and the head is
//! where the head is.

use engine::glam::{Mat4, Vec3};
use engine::mesh::SkinnedMeshData;
use net::Hitbox;

/// Bones with fewer vertices than this fold into nothing (their few vertices are tiny parts anyway).
const MIN_VERTS: usize = 24;

/// The part a joint's vertices count toward: fingers and the thumb toward the hand, everything else its own.
fn part(name: &str) -> Option<String> {
    let n = name.to_lowercase();
    if n.contains("handslot") || n == "root" || n.contains("eye") {
        return None;
    }
    for f in ["index", "middle", "ring", "pinky", "thumb"] {
        if n.starts_with(f) {
            let side = if n.ends_with("_l") { "l" } else { "r" };
            return Some(format!("hand_{side}"));
        }
    }
    Some(name.to_string())
}

fn is_head(part: &str) -> bool {
    matches!(part, "head" | "jaw")
}

fn percentile(v: &mut [f32], p: f32) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[((v.len() - 1) as f32 * p).round() as usize]
}

/// Fits hitboxes to a skinned mesh posed by `joints` (one matrix per joint, mesh space), whose joints are named
/// `names`. Positions are multiplied by `scale` (to the kind's hitbox units).
pub fn fit(mesh: &SkinnedMeshData, joints: &[Mat4], names: &[String], scale: f32) -> Vec<Hitbox> {
    let mut groups: std::collections::BTreeMap<String, Vec<Vec3>> = Default::default();
    for v in &mesh.vertices {
        let p = Vec3::from(v.pos);
        let mut posed = Vec3::ZERO;
        let mut best = (0usize, -1.0f32);
        for k in 0..4 {
            let w = v.weights[k];
            if w <= 0.0 {
                continue;
            }
            let j = v.joints[k] as usize;
            if let Some(m) = joints.get(j) {
                posed += m.transform_point3(p) * w;
            }
            if w > best.1 {
                best = (j, w);
            }
        }
        let Some(name) = names.get(best.0).and_then(|n| part(n)) else { continue };
        groups.entry(name).or_default().push(posed * scale);
    }
    let mut out = Vec::new();
    for (name, pts) in groups {
        if pts.len() < MIN_VERTS {
            continue;
        }
        let c = pts.iter().fold(Vec3::ZERO, |a, p| a + *p) / pts.len() as f32;
        // The main axis of the points (power iteration on their covariance).
        let mut cov = [[0.0f32; 3]; 3];
        for p in &pts {
            let d = *p - c;
            let d = [d.x, d.y, d.z];
            for i in 0..3 {
                for j in 0..3 {
                    cov[i][j] += d[i] * d[j];
                }
            }
        }
        let mut axis = Vec3::new(0.3, 1.0, 0.2).normalize();
        for _ in 0..24 {
            let a = [axis.x, axis.y, axis.z];
            let n = Vec3::new(
                cov[0][0] * a[0] + cov[0][1] * a[1] + cov[0][2] * a[2],
                cov[1][0] * a[0] + cov[1][1] * a[1] + cov[1][2] * a[2],
                cov[2][0] * a[0] + cov[2][1] * a[1] + cov[2][2] * a[2],
            );
            if n.length_squared() < 1e-12 {
                break;
            }
            axis = n.normalize();
        }
        let mut along: Vec<f32> = pts.iter().map(|p| (*p - c).dot(axis)).collect();
        let lo = percentile(&mut along, 0.04);
        let hi = percentile(&mut along, 0.96);
        let (a, b) = (c + axis * lo, c + axis * hi);
        let ab = b - a;
        let mut dist: Vec<f32> = pts
            .iter()
            .map(|p| {
                let t = ((*p - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
                (*p - (a + ab * t)).length()
            })
            .collect();
        let r = percentile(&mut dist, 0.7).max(0.02 * scale.max(0.1));
        // A capsule from a to b, its round ends inside the mesh, as a chain of spheres.
        let len = ab.length();
        let head = is_head(&name);
        if len <= r * 1.2 {
            out.push(Hitbox::new((a + b) / 2.0, r.max(len / 2.0), head));
            continue;
        }
        let (a, b) = (a + axis * (r * 0.6), b - axis * (r * 0.6));
        let span = (b - a).length();
        // Spheres a little over a radius apart: the waist between two is still 0.8 of the radius.
        let n = ((span / (r * 1.2)).ceil() as usize).max(1);
        for k in 0..=n {
            out.push(Hitbox::new(a.lerp(b, k as f32 / n as f32), r, head));
        }
    }
    out
}
