//! Rigged, animated characters loaded from glTF (the KayKit Adventurers and Skeletons packs, CC0, in
//! assets/models/kaykit).
//!
//! Each model's skinned parts and its outfit (hats, helmets, capes hung on bones) become one skinned mesh with flat
//! shading; colors come from the model's palette texture, sampled once per triangle. Things held in the hands
//! (weapons, shields, books, mugs) become items: rigid meshes in their hand joint's frame that any model can hold,
//! since all the models share one rig. Animation clips are sampled on the CPU each frame and the joint matrices
//! sent with the draw; the GPU does the skinning.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use engine::camera::Camera;
use engine::glam::{DVec3, Mat4, Quat, Vec2, Vec3, Vec4};
use engine::mesh::{MeshData, SkinVertex, SkinnedMeshData, material as mat};
use engine::render::{MeshId, Renderer};

#[derive(Clone, Copy, Debug)]
struct Trs {
    t: Vec3,
    r: Quat,
    s: Vec3,
}

impl Trs {
    fn matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.s, self.r, self.t)
    }

    fn lerp(&self, o: &Trs, w: f32) -> Trs {
        Trs { t: self.t.lerp(o.t, w), r: self.r.slerp(o.r, w), s: self.s.lerp(o.s, w) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Path3 {
    T,
    R,
    S,
}

struct Channel {
    node: usize,
    path: Path3,
    times: Vec<f32>,
    values: Vec<Vec4>,
    step: bool,
}

impl Channel {
    fn sample(&self, t: f32) -> Vec4 {
        let k = self.times.partition_point(|&x| x <= t);
        if k == 0 {
            return self.values[0];
        }
        if k >= self.times.len() {
            return *self.values.last().unwrap_or(&Vec4::ZERO);
        }
        let (a, b) = (self.values[k - 1], self.values[k]);
        if self.step {
            return a;
        }
        let w = ((t - self.times[k - 1]) / (self.times[k] - self.times[k - 1]).max(1e-6)).clamp(0.0, 1.0);
        if self.path == Path3::R {
            let (qa, qb) = (Quat::from_vec4(a), Quat::from_vec4(b));
            Vec4::from(qa.slerp(qb, w))
        } else {
            a.lerp(b, w)
        }
    }
}

pub struct Clip {
    pub duration: f32,
    channels: Vec<Channel>,
}

/// The node hierarchy shared by a model's skin and clips.
struct Rig {
    names: Vec<String>,
    parent: Vec<Option<usize>>,
    rest: Vec<Trs>,
    /// Parents before children.
    order: Vec<usize>,
    joints: Vec<usize>,
    inverse_bind: Vec<Mat4>,
}

impl Rig {
    fn find(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }

    fn globals(&self, local: &[Trs]) -> Vec<Mat4> {
        let mut g = vec![Mat4::IDENTITY; local.len()];
        for &i in &self.order {
            let m = local[i].matrix();
            g[i] = match self.parent[i] {
                Some(p) => g[p] * m,
                None => m,
            };
        }
        g
    }
}

pub struct Model {
    rig: Rig,
    pub clips: HashMap<String, Clip>,
    mesh: MeshId,
    /// Height of the rest pose, from the soles up.
    pub height: f32,
}

/// Something held in a hand: a rigid mesh in the frame of the joint it hangs from.
pub struct Item {
    mesh: MeshId,
    joint: String,
}

/// A pose to draw: the clip being played and, while a new one fades in, the one before.
#[derive(Clone, Debug, Default)]
pub struct Animator {
    pub clip: String,
    pub time: f32,
    pub looped: bool,
    pub speed: f32,
    prev: Option<(String, f32, bool)>,
    fade: f32,
}

const FADE: f32 = 0.18;

impl Animator {
    pub fn new(clip: &str) -> Self {
        Self { clip: clip.to_string(), time: 0.0, looped: true, speed: 1.0, prev: None, fade: 1.0 }
    }

    /// Switches to a clip, fading from the current pose. Playing the same clip again only restarts it if asked.
    pub fn play(&mut self, clip: &str, looped: bool, speed: f32, restart: bool) {
        self.speed = speed;
        if self.clip == clip && !restart {
            self.looped = looped;
            return;
        }
        self.prev = Some((std::mem::replace(&mut self.clip, clip.to_string()), self.time, self.looped));
        self.time = 0.0;
        self.looped = looped;
        self.fade = 0.0;
    }

    pub fn advance(&mut self, dt: f32) {
        self.time += dt * self.speed;
        self.fade = (self.fade + dt / FADE).min(1.0);
        if let Some(p) = &mut self.prev {
            p.1 += dt;
        }
        if self.fade >= 1.0 {
            self.prev = None;
        }
    }

    /// True once a clip that does not loop has played through.
    pub fn finished(&self, lib: &Library, model: &str) -> bool {
        !self.looped && lib.models.get(model).and_then(|m| m.clips.get(&self.clip)).is_some_and(|c| self.time >= c.duration)
    }
}

impl Model {
    fn local_pose(&self, clip: &str, time: f32, looped: bool) -> Vec<Trs> {
        let mut local = self.rig.rest.clone();
        if let Some(c) = self.clips.get(clip) {
            let t = if looped && c.duration > 0.0 { time.rem_euclid(c.duration) } else { time.min(c.duration) };
            for ch in &c.channels {
                let v = ch.sample(t);
                let n = &mut local[ch.node];
                match ch.path {
                    Path3::T => n.t = v.truncate(),
                    Path3::R => n.r = Quat::from_vec4(v).normalize(),
                    Path3::S => n.s = v.truncate(),
                }
            }
        }
        local
    }

    /// World transforms of every node (in the model's space) for an animator's pose.
    fn globals(&self, a: &Animator) -> Vec<Mat4> {
        let mut local = self.local_pose(&a.clip, a.time, a.looped);
        if let Some((clip, time, looped)) = &a.prev {
            let before = self.local_pose(clip, *time, *looped);
            let w = a.fade * a.fade * (3.0 - 2.0 * a.fade);
            for (l, b) in local.iter_mut().zip(&before) {
                *l = b.lerp(l, w);
            }
        }
        self.rig.globals(&local)
    }
}

pub struct Library {
    pub models: HashMap<String, Model>,
    pub items: HashMap<String, Item>,
}

/// Finds the models folder from the working directory or the executable's.
fn models_dir() -> Option<PathBuf> {
    let mut roots = vec![PathBuf::from(".")];
    if let Ok(exe) = std::env::current_exe() {
        roots.extend(exe.ancestors().skip(1).map(Path::to_path_buf));
    }
    roots.into_iter().map(|r| r.join("assets/models/kaykit")).find(|p| p.is_dir())
}

impl Library {
    /// Loads every model in assets/models/kaykit. Missing files are logged and skipped.
    pub fn load(r: &mut Renderer) -> Self {
        let mut lib = Library { models: HashMap::new(), items: HashMap::new() };
        let Some(dir) = models_dir() else {
            log::warn!("assets/models/kaykit not found; characters fall back to simple shapes");
            return lib;
        };
        let names = ["Knight", "Barbarian", "Mage", "Rogue", "Rogue_Hooded", "Skeleton_Minion", "Skeleton_Warrior", "Skeleton_Rogue", "Skeleton_Mage"];
        for name in names {
            let path = dir.join(format!("{name}.glb"));
            match load_model(r, &path, &mut lib.items) {
                Ok(m) => {
                    lib.models.insert(name.to_string(), m);
                }
                Err(e) => log::warn!("could not load {}: {e:#}", path.display()),
            }
        }
        log::info!("characters: {} models, {} items", lib.models.len(), lib.items.len());
        lib
    }

    /// Draws a model in an animator's pose, standing at `pos` facing `rot`, scaled to `height` meters, holding
    /// `items`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, r: &mut Renderer, camera: &Camera, model: &str, anim: &Animator, pos: DVec3, rot: Quat, height: f32, tint: Vec4, items: &[&str], light: Option<f32>) -> bool {
        let Some(m) = self.models.get(model) else { return false };
        let globals = m.globals(anim);
        let joints: Vec<Mat4> = m.rig.joints.iter().zip(&m.rig.inverse_bind).map(|(&j, ib)| globals[j] * *ib).collect();
        let scale = height / m.height.max(0.01);
        r.draw_skinned(camera, m.mesh, pos, rot, Vec3::splat(scale), tint, &joints, light);
        for name in items {
            let Some(item) = self.items.get(*name) else { continue };
            let Some(j) = m.rig.find(&item.joint) else { continue };
            let (s, q, t) = globals[j].to_scale_rotation_translation();
            let at = pos + (rot * (t * scale)).as_dvec3();
            r.draw_lit(camera, item.mesh, at, rot * q, s * scale, tint, light);
        }
        true
    }
}

fn load_model(r: &mut Renderer, path: &Path, items: &mut HashMap<String, Item>) -> Result<Model> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let gltf = gltf::Gltf::from_slice(&bytes)?;
    let blob: &[u8] = gltf.blob.as_deref().ok_or_else(|| anyhow!("no binary chunk"))?;
    let doc = &gltf.document;
    let buffers = |b: gltf::Buffer| match b.source() {
        gltf::buffer::Source::Bin => Some(blob),
        _ => None,
    };

    // The palette texture.
    let image = doc.images().next().and_then(|img| match img.source() {
        gltf::image::Source::View { view, .. } => {
            let start = view.offset();
            image::load_from_memory(&blob[start..start + view.length()]).ok().map(|i| i.to_rgba8())
        }
        _ => None,
    });
    let color_at = |uv: Vec2| -> Vec3 {
        let Some(img) = &image else { return Vec3::splat(0.7) };
        let (w, h) = img.dimensions();
        let x = ((uv.x.rem_euclid(1.0)) * w as f32) as u32;
        let y = ((uv.y.rem_euclid(1.0)) * h as f32) as u32;
        let p = img.get_pixel(x.min(w - 1), y.min(h - 1));
        Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32).map(|c| (c / 255.0).powf(2.2))
    };

    // Nodes and hierarchy.
    let n = doc.nodes().len();
    let mut names = vec![String::new(); n];
    let mut parent = vec![None; n];
    let mut rest = vec![Trs { t: Vec3::ZERO, r: Quat::IDENTITY, s: Vec3::ONE }; n];
    for node in doc.nodes() {
        let i = node.index();
        names[i] = node.name().unwrap_or("").to_string();
        let (t, q, s) = node.transform().decomposed();
        rest[i] = Trs { t: Vec3::from(t), r: Quat::from_array(q), s: Vec3::from(s) };
        for c in node.children() {
            parent[c.index()] = Some(i);
        }
    }
    let mut order = Vec::new();
    let mut stack: Vec<usize> = (0..n).filter(|&i| parent[i].is_none()).collect();
    while let Some(i) = stack.pop() {
        order.push(i);
        stack.extend(doc.nodes().nth(i).into_iter().flat_map(|nd| nd.children().map(|c| c.index())));
    }
    let skin = doc.skins().next().ok_or_else(|| anyhow!("no skin"))?;
    let joints: Vec<usize> = skin.joints().map(|j| j.index()).collect();
    let inverse_bind: Vec<Mat4> = skin.reader(buffers).read_inverse_bind_matrices().map(|it| it.map(|m| Mat4::from_cols_array_2d(&m)).collect()).unwrap_or_else(|| vec![Mat4::IDENTITY; joints.len()]);
    let rig = Rig { names, parent, rest, order, joints, inverse_bind };
    let rest_globals = rig.globals(&rig.rest);

    // Meshes: skinned parts and outfit into one skinned mesh, hand-held things into items.
    let mut skinned = SkinnedMeshData::default();
    let push_tri = |out: &mut SkinnedMeshData, p: [Vec3; 3], uv: [Vec2; 3], j: [[f32; 4]; 3], w: [[f32; 4]; 3]| {
        let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
        let color = color_at((uv[0] + uv[1] + uv[2]) / 3.0);
        let base = out.vertices.len() as u32;
        for k in 0..3 {
            out.vertices.push(SkinVertex { pos: p[k].into(), normal: n.into(), color: color.into(), light: 1.0, material: mat::PLAIN, joints: j[k], weights: w[k] });
        }
        out.indices.extend_from_slice(&[base, base + 1, base + 2]);
    };
    for node in doc.nodes() {
        let Some(mesh) = node.mesh() else { continue };
        let i = node.index();
        let is_skinned = node.skin().is_some();
        // The joint a rigid part hangs from, and its transform relative to that joint at rest.
        let anchor = (!is_skinned).then(|| {
            let mut a = rig.parent[i];
            while let Some(p) = a {
                if let Some(ji) = rig.joints.iter().position(|&j| j == p) {
                    return Some((ji, p));
                }
                a = rig.parent[p];
            }
            None
        });
        let held = !is_skinned && rig.parent[i].is_some_and(|p| rig.names[p].starts_with("handslot"));
        let mut item = MeshData::default();
        for prim in mesh.primitives() {
            let reader = prim.reader(buffers);
            let pos: Vec<Vec3> = reader.read_positions().map(|it| it.map(Vec3::from).collect()).unwrap_or_default();
            let uvs: Vec<Vec2> = reader.read_tex_coords(0).map(|it| it.into_f32().map(Vec2::from).collect()).unwrap_or_else(|| vec![Vec2::ZERO; pos.len()]);
            let jts: Vec<[f32; 4]> = reader.read_joints(0).map(|it| it.into_u16().map(|j| j.map(|x| x as f32)).collect()).unwrap_or_default();
            let wts: Vec<[f32; 4]> = reader.read_weights(0).map(|it| it.into_f32().collect()).unwrap_or_default();
            let idx: Vec<u32> = reader.read_indices().map(|it| it.into_u32().collect()).unwrap_or_else(|| (0..pos.len() as u32).collect());
            for t in idx.chunks_exact(3) {
                let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
                let uv = [uvs[a], uvs[b], uvs[c]];
                if is_skinned {
                    let w = |k: usize| wts.get(k).copied().unwrap_or([1.0, 0.0, 0.0, 0.0]);
                    let j = |k: usize| jts.get(k).copied().unwrap_or([0.0; 4]);
                    push_tri(&mut skinned, [pos[a], pos[b], pos[c]], uv, [j(a), j(b), j(c)], [w(a), w(b), w(c)]);
                } else if let Some(Some((ji, jnode))) = anchor {
                    let rel = rest_globals[jnode].inverse() * rest_globals[i];
                    let p = [a, b, c].map(|k| rel.transform_point3(pos[k]));
                    if held {
                        let color = color_at((uv[0] + uv[1] + uv[2]) / 3.0);
                        item.tri(p[0], p[1], p[2], color);
                    } else {
                        let bind = rig.inverse_bind[ji].inverse();
                        let one = [ji as f32, 0.0, 0.0, 0.0];
                        let w1 = [1.0, 0.0, 0.0, 0.0];
                        push_tri(&mut skinned, p.map(|q| bind.transform_point3(q)), uv, [one; 3], [w1; 3]);
                    }
                }
            }
        }
        if held && !item.is_empty() {
            let name = rig.names[i].clone();
            if !items.contains_key(&name) {
                let joint = rig.names[rig.parent[i].unwrap_or(0)].clone();
                items.insert(name, Item { mesh: r.upload_mesh(&item), joint });
            }
        }
    }
    let (lo, hi) = skinned.vertices.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v.pos[1]), hi.max(v.pos[1])));
    let height = (hi - lo.min(0.0)).max(0.1);

    // Clips.
    let mut clips = HashMap::new();
    for anim in doc.animations() {
        let mut channels = Vec::new();
        let mut duration = 0.0f32;
        for ch in anim.channels() {
            let reader = ch.reader(buffers);
            let Some(times) = reader.read_inputs().map(|it| it.collect::<Vec<f32>>()) else { continue };
            let cubic = ch.sampler().interpolation() == gltf::animation::Interpolation::CubicSpline;
            let step = ch.sampler().interpolation() == gltf::animation::Interpolation::Step;
            let (path, mut values): (Path3, Vec<Vec4>) = match reader.read_outputs() {
                Some(gltf::animation::util::ReadOutputs::Translations(it)) => (Path3::T, it.map(|v| Vec3::from(v).extend(0.0)).collect()),
                Some(gltf::animation::util::ReadOutputs::Rotations(it)) => (Path3::R, it.into_f32().map(Vec4::from).collect()),
                Some(gltf::animation::util::ReadOutputs::Scales(it)) => (Path3::S, it.map(|v| Vec3::from(v).extend(0.0)).collect()),
                _ => continue,
            };
            if cubic {
                values = values.chunks(3).map(|c| c[1]).collect();
            }
            if values.len() != times.len() || times.is_empty() {
                continue;
            }
            duration = duration.max(*times.last().unwrap_or(&0.0));
            channels.push(Channel { node: ch.target().node().index(), path, times, values, step });
        }
        clips.insert(anim.name().unwrap_or("").to_string(), Clip { duration, channels });
    }
    Ok(Model { rig, clips, mesh: r.upload_skinned_mesh(&skinned), height })
}
