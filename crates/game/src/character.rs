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
    /// The same body with another race's skin, by race name.
    skins: HashMap<&'static str, MeshId>,
    /// Ears, tusks or a beard for a race, in the head joint's frame.
    parts: HashMap<&'static str, MeshId>,
    head: Option<usize>,
}

/// How to dress a model as one of the races: its skin, ears or tusks or beard, height and breadth.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub race: &'static str,
    pub height: f32,
    pub width: f32,
}

/// sRGB skin colors for the races; humans keep the model's own.
const SKINS: [(&str, u32); 4] = [("Dwarf", 0xe8a888), ("Elf", 0xf8e2cc), ("Orc", 0x7a9a52), ("Goblin", 0x98aa48)];

fn srgb(hex: u32) -> Vec3 {
    let c = |s: u32| ((hex >> s) & 0xff) as f32 / 255.0;
    Vec3::new(c(16), c(8), c(0)).powf(2.2)
}

/// True for the palette's skin tones (linear color).
fn is_skin(c: Vec3) -> bool {
    let s = c.map(|v| v.powf(1.0 / 2.2) * 255.0);
    s.x >= 236.0 && (150.0..=212.0).contains(&s.y) && (110.0..=182.0).contains(&s.z)
}

/// A race's ears, tusks or beard around a head box (model space, +z the face).
fn race_part(race: &str, lo: Vec3, hi: Vec3) -> MeshData {
    let mut m = MeshData::default();
    let size = hi - lo;
    let c = (lo + hi) / 2.0;
    let h = size.y;
    let cone = |m: &mut MeshData, base: Vec3, tip: Vec3, r: f32, color: Vec3| {
        let d = tip - base;
        let part = MeshData::frustum(5, r, 0.0, d.length(), color);
        m.append_transformed(&part, Quat::from_rotation_arc(Vec3::Y, d.normalize()), 1.0, base, Vec3::ONE);
    };
    match race {
        "Elf" => {
            for s in [-1.0f32, 1.0] {
                let base = Vec3::new(c.x + s * size.x * 0.42, c.y - h * 0.05, c.z);
                cone(&mut m, base, base + Vec3::new(s * size.x * 0.32, h * 0.38, -size.z * 0.18), h * 0.09, srgb(0xf8e2cc));
            }
        }
        "Goblin" => {
            for s in [-1.0f32, 1.0] {
                let base = Vec3::new(c.x + s * size.x * 0.4, c.y - h * 0.02, c.z);
                cone(&mut m, base, base + Vec3::new(s * size.x * 0.62, h * 0.16, -size.z * 0.1), h * 0.15, srgb(0x98aa48));
            }
        }
        "Orc" => {
            for s in [-1.0f32, 1.0] {
                let base = Vec3::new(c.x + s * size.x * 0.16, lo.y + h * 0.2, hi.z - size.z * 0.12);
                cone(&mut m, base, base + Vec3::new(s * size.x * 0.03, h * 0.24, size.z * 0.06), h * 0.05, srgb(0xf0e6c8));
            }
        }
        "Dwarf" => {
            let beard = srgb(0x9a4a22);
            let face = Vec3::new(c.x, lo.y + h * 0.22, hi.z - size.z * 0.18);
            let ball = MeshData::icosphere(1.0, beard).scaled(Vec3::new(size.x * 0.34, h * 0.32, size.z * 0.22));
            m.append(&ball.translated(face));
            let lower = MeshData::icosphere(1.0, beard * 0.9).scaled(Vec3::new(size.x * 0.24, h * 0.26, size.z * 0.17));
            m.append(&lower.translated(face + Vec3::new(0.0, -h * 0.32, size.z * 0.04)));
            for s in [-1.0f32, 1.0] {
                cone(&mut m, face + Vec3::new(s * size.x * 0.1, -h * 0.45, size.z * 0.05), face + Vec3::new(s * size.x * 0.12, -h * 0.85, size.z * 0.12), h * 0.07, beard * 0.85);
            }
        }
        _ => {}
    }
    m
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

/// What a swatch of the models' palette is made of, from its color: skin tones, grey and pale metal, dark browns and
/// near black as leather, everything else cloth.
fn swatch_material(linear: Vec3) -> f32 {
    let c = linear.powf(1.0 / 2.2);
    let (hi, lo) = (c.max_element(), c.min_element());
    let sat = if hi > 0.0 { (hi - lo) / hi } else { 0.0 };
    let hue = if hi - lo < 1e-4 {
        0.0
    } else if hi == c.x {
        60.0 * ((c.y - c.z) / (hi - lo)).rem_euclid(6.0)
    } else if hi == c.y {
        60.0 * ((c.z - c.x) / (hi - lo) + 2.0)
    } else {
        60.0 * ((c.x - c.y) / (hi - lo) + 4.0)
    };
    let warm = (8.0..=45.0).contains(&hue);
    if warm && (0.18..=0.6).contains(&sat) && hi > 0.55 {
        mat::SKIN
    } else if sat < 0.14 && hi > 0.3 {
        mat::METAL
    } else if (warm && hi < 0.5) || hi < 0.18 {
        mat::HIDE
    } else {
        mat::CLOTH
    }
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
        self.draw_look(r, camera, model, anim, pos, rot, Look { race: "Human", height, width: 1.0 }, tint, items, light)
    }

    /// Draws a model dressed as one of the races.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_look(&self, r: &mut Renderer, camera: &Camera, model: &str, anim: &Animator, pos: DVec3, rot: Quat, look: Look, tint: Vec4, items: &[&str], light: Option<f32>) -> bool {
        let Some(m) = self.models.get(model) else { return false };
        let globals = m.globals(anim);
        let joints: Vec<Mat4> = m.rig.joints.iter().zip(&m.rig.inverse_bind).map(|(&j, ib)| globals[j] * *ib).collect();
        let s = look.height / m.height.max(0.01);
        let scale = Vec3::new(s * look.width, s, s * look.width);
        let mesh = m.skins.get(look.race).copied().unwrap_or(m.mesh);
        r.draw_skinned(camera, mesh, pos, rot, scale, tint, &joints, light);
        let mut held: Vec<(MeshId, usize)> = items.iter().filter_map(|n| self.items.get(*n)).filter_map(|i| m.rig.find(&i.joint).map(|j| (i.mesh, j))).collect();
        if let (Some(part), Some(head)) = (m.parts.get(look.race), m.head) {
            held.push((*part, head));
        }
        for (mesh, j) in held {
            let (js, q, t) = globals[j].to_scale_rotation_translation();
            let at = pos + (rot * (t * scale)).as_dvec3();
            r.draw_lit(camera, mesh, at, rot * q, js * scale, tint, light);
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
            out.vertices.push(SkinVertex { pos: p[k].into(), normal: n.into(), color: color.into(), light: 1.0, material: swatch_material(color), joints: j[k], weights: w[k] });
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
                        let from = item.vertices.len();
                        item.tri(p[0], p[1], p[2], color);
                        item.set_material_from(from, swatch_material(color));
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

    // Race variants: the skin recolored, and ears, tusks or a beard fitted to the head.
    let mut skins = HashMap::new();
    for (race, hex) in SKINS {
        let tone = srgb(hex);
        let base = srgb(0xf6c09c);
        let mut v = skinned.clone();
        for vert in &mut v.vertices {
            let c = Vec3::from(vert.color);
            if is_skin(c) {
                vert.color = (tone * (c.dot(Vec3::ONE) / base.dot(Vec3::ONE))).into();
            }
        }
        skins.insert(race, r.upload_skinned_mesh(&v));
    }
    let head = rig.find("head");
    let mut parts = HashMap::new();
    if let Some(hn) = head
        && let Some(hj) = rig.joints.iter().position(|&j| j == hn)
    {
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for v in &skinned.vertices {
            let main = (0..4).max_by(|&a, &b| v.weights[a].total_cmp(&v.weights[b])).unwrap_or(0);
            if v.joints[main] as usize == hj && v.weights[main] > 0.5 {
                lo = lo.min(Vec3::from(v.pos));
                hi = hi.max(Vec3::from(v.pos));
            }
        }
        if lo.x < hi.x {
            let to_head = rest_globals[hn].inverse();
            for (race, _) in SKINS {
                let mut part = race_part(race, lo, hi);
                for v in &mut part.vertices {
                    v.pos = to_head.transform_point3(Vec3::from(v.pos)).into();
                    v.normal = to_head.transform_vector3(Vec3::from(v.normal)).normalize_or_zero().into();
                }
                if !part.is_empty() {
                    parts.insert(race, r.upload_mesh(&part));
                }
            }
        }
    }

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
    Ok(Model { rig, clips, mesh: r.upload_skinned_mesh(&skinned), height, skins, parts, head })
}
