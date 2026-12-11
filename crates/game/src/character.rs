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

#[derive(Clone)]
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

#[derive(Clone)]
pub struct Clip {
    pub duration: f32,
    channels: Vec<Channel>,
}

/// The node hierarchy shared by a model's skin and clips.
#[derive(Clone)]
pub(crate) struct Rig {
    pub(crate) names: Vec<String>,
    parent: Vec<Option<usize>>,
    rest: Vec<Trs>,
    /// Parents before children.
    order: Vec<usize>,
    pub(crate) joints: Vec<usize>,
    pub(crate) inverse_bind: Vec<Mat4>,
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
    /// For a model with its own skeleton playing another model's clips.
    retarget: Option<Retarget>,
}

/// KayKit joint and the people models' (MakeHuman's game engine rig) joint that moves like it.
const RETARGET: [(&str, &str); 19] = [
    ("root", "Root"),
    ("hips", "pelvis"),
    ("spine", "spine_01"),
    ("chest", "spine_03"),
    ("head", "head"),
    ("upperarm.l", "upperarm_l"),
    ("lowerarm.l", "lowerarm_l"),
    ("wrist.l", "hand_l"),
    ("upperarm.r", "upperarm_r"),
    ("lowerarm.r", "lowerarm_r"),
    ("wrist.r", "hand_r"),
    ("upperleg.l", "thigh_l"),
    ("lowerleg.l", "calf_l"),
    ("foot.l", "foot_l"),
    ("toes.l", "ball_l"),
    ("upperleg.r", "thigh_r"),
    ("lowerleg.r", "calf_r"),
    ("foot.r", "foot_r"),
    ("toes.r", "ball_r"),
];

/// Plays clips made for one skeleton (`src`) on another: each matched joint turns from its rest pose the way its
/// partner turns from its own, in model space, so the two skeletons may differ in proportions and bone axes as long
/// as they stand in the same rest pose. The hips also move as far, scaled to the body's size.
struct Retarget {
    src: Rig,
    src_rest: Vec<Mat4>,
    dst_rest: Vec<Mat4>,
    /// Per joint of the model: its partner in `src`, and the turn from the partner's rest frame to its own.
    partner: Vec<Option<(usize, Quat)>>,
    /// Turns the source's facing into the model's.
    facing: Quat,
    /// The source's hips and the model's pelvis, and how much bigger the model is.
    hips: Option<(usize, usize, f32)>,
}

fn rotation(m: &Mat4) -> Quat {
    m.to_scale_rotation_translation().1
}

impl Retarget {
    fn new(src: &Rig, dst: &Rig) -> Option<Self> {
        let src_rest = src.globals(&src.rest);
        let dst_rest = dst.globals(&dst.rest);
        let forward = |rig: &Rig, g: &[Mat4], foot: &str, toe: &str| -> Option<Vec3> {
            let d = g[rig.find(toe)?].w_axis.truncate() - g[rig.find(foot)?].w_axis.truncate();
            Some(Vec3::new(d.x, 0.0, d.z).normalize_or_zero())
        };
        let facing = match (forward(src, &src_rest, "foot.l", "toes.l"), forward(dst, &dst_rest, "foot_l", "ball_l")) {
            (Some(a), Some(b)) if a != Vec3::ZERO && b != Vec3::ZERO => Quat::from_rotation_arc(a, b),
            _ => Quat::IDENTITY,
        };
        let mut partner = vec![None; dst.names.len()];
        let mut matched = 0;
        for (from, to) in RETARGET {
            if let (Some(s), Some(d)) = (src.find(from), dst.find(to)) {
                let c = rotation(&src_rest[s]).inverse() * facing.inverse() * rotation(&dst_rest[d]);
                partner[d] = Some((s, c));
                matched += 1;
            }
        }
        if matched < 12 {
            return None;
        }
        let hips = match (src.find("hips"), dst.find("pelvis")) {
            (Some(s), Some(d)) => {
                let (hs, hd) = (src_rest[s].w_axis.y, dst_rest[d].w_axis.y);
                (hs > 1e-3).then_some((s, d, hd / hs))
            }
            _ => None,
        };
        Some(Retarget { src: src.clone(), src_rest, dst_rest, partner, facing, hips })
    }

    /// The model's joint transforms for a pose of the source skeleton.
    fn apply(&self, dst: &Rig, src_local: &[Trs]) -> Vec<Mat4> {
        let sg = self.src.globals(src_local);
        let mut local = dst.rest.clone();
        let mut g = vec![Mat4::IDENTITY; local.len()];
        for &i in &dst.order {
            let parent = dst.parent[i].map(|p| g[p]).unwrap_or(Mat4::IDENTITY);
            if let Some((s, c)) = self.partner[i] {
                let want = self.facing * rotation(&sg[s]) * c;
                local[i].r = (rotation(&parent).inverse() * want).normalize();
                if let Some((hs, hd, scale)) = self.hips
                    && hd == i
                {
                    let moved = self.facing * (sg[hs].w_axis.truncate() - self.src_rest[hs].w_axis.truncate()) * scale;
                    local[i].t = parent.inverse().transform_point3(self.dst_rest[i].w_axis.truncate() + moved);
                }
            }
            g[i] = parent * local[i].matrix();
        }
        g
    }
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
    fn local_pose(&self, rig: &Rig, clip: &str, time: f32, looped: bool) -> Vec<Trs> {
        let mut local = rig.rest.clone();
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
        let rig = self.retarget.as_ref().map_or(&self.rig, |r| &r.src);
        let mut local = self.local_pose(rig, &a.clip, a.time, a.looped);
        if let Some((clip, time, looped)) = &a.prev {
            let before = self.local_pose(rig, clip, *time, *looped);
            let w = a.fade * a.fade * (3.0 - 2.0 * a.fade);
            for (l, b) in local.iter_mut().zip(&before) {
                *l = b.lerp(l, w);
            }
        }
        match &self.retarget {
            Some(r) => r.apply(&self.rig, &local),
            None => self.rig.globals(&local),
        }
    }
}

/// The idle clips people and monsters stand in (creatures.rs), which their hitboxes are fitted to.
pub const FIT_CLIPS: [&str; 3] = ["Idle", "2H_Melee_Idle", "Unarmed_Idle"];

pub struct Library {
    pub models: HashMap<String, Model>,
    pub items: HashMap<String, Item>,
    /// Realistic held things for the people models, by name (`Sword`), in the frame described in `read_weapon`.
    pub weapons: HashMap<String, MeshId>,
    /// First person arms by race and side (`("human", "r")`), in their hand slot's frame, like the weapons.
    pub arms: HashMap<(String, String), MeshId>,
    /// Hitboxes fitted to each people model standing in each of the idle clips the game uses (`FIT_CLIPS`), keyed by
    /// (model, clip), in the model's own units, with the model's height.
    pub fits: HashMap<(String, String), (Vec<net::Hitbox>, f32)>,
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
        let mut lib = Library { models: HashMap::new(), items: HashMap::new(), weapons: HashMap::new(), arms: HashMap::new(), fits: HashMap::new() };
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
        lib.load_people(r);
        log::info!("characters: {} models, {} items", lib.models.len(), lib.items.len());
        lib
    }

    /// The people in assets/models/people, named after their files (`human_male_common`), playing the Knight's
    /// clips, and the weapons in assets/models/weapons for them to hold.
    fn load_people(&mut self, r: &mut Renderer) {
        let Some(root) = models_dir().and_then(|d| d.parent().map(Path::to_path_buf)) else { return };
        let Some(source) = self.models.get("Knight") else { return };
        let glbs = |dir: PathBuf| -> Vec<PathBuf> {
            let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|e| e.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "glb")).collect()).unwrap_or_default();
            v.sort();
            v
        };
        let stem = |p: &Path| p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
        let mut cache = ImageCache::default();
        let mut people = Vec::new();
        for path in glbs(root.join("people")) {
            match read_person(&path, &source.rig, &mut cache) {
                Ok(p) => people.push((stem(&path), p)),
                Err(e) => log::warn!("could not load {}: {e:#}", path.display()),
            }
        }
        let mut weapons = Vec::new();
        for path in glbs(root.join("weapons")) {
            match read_weapon(&path, &mut cache) {
                Ok(m) => weapons.push((stem(&path), m)),
                Err(e) => log::warn!("could not load {}: {e:#}", path.display()),
            }
        }
        // First person arms (assets/models/arms, made by tools/blender/build_arms.py): cut from a race's warrior in its
        // rest pose, moved here into the frame of its hand slot, where the weapons are held.
        let mut arms = Vec::new();
        for (race, person) in people.iter().filter_map(|(n, p)| n.strip_suffix("_male_warrior").map(|r| (r.to_string(), p))) {
            let globals = person.rig.globals(&person.rig.rest);
            for side in ["l", "r"] {
                let path = root.join("arms").join(format!("{race}_{side}.glb"));
                let Some(slot) = person.rig.find(&format!("handslot.{side}")) else { continue };
                if !path.is_file() {
                    continue;
                }
                match read_weapon(&path, &mut cache) {
                    Ok(mut m) => {
                        let to_slot = globals[slot].inverse();
                        for v in &mut m.vertices {
                            v.pos = to_slot.transform_point3(Vec3::from(v.pos)).into();
                            v.normal = to_slot.transform_vector3(Vec3::from(v.normal)).normalize_or_zero().into();
                            if v.material == mat::METAL {
                                v.material = mat::CLOTH;
                            }
                        }
                        arms.push(((race.clone(), side.to_string()), m));
                    }
                    Err(e) => log::warn!("could not load {}: {e:#}", path.display()),
                }
            }
        }
        let first = cache.flush(r);
        for (key, mut m) in arms {
            place_layers(&mut m, first);
            self.arms.insert(key, r.upload_skinned_mesh(&m));
        }
        let clips = source.clips.clone();
        for (name, mut p) in people {
            place_layers(&mut p.mesh, first);
            let (lo, hi) = p.mesh.vertices.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v.pos[1]), hi.max(v.pos[1])));
            let head = p.rig.find("head");
            let model = Model {
                rig: p.rig,
                clips: clips.clone(),
                mesh: r.upload_skinned_mesh(&p.mesh),
                height: (hi - lo.min(0.0)).max(0.1),
                skins: HashMap::new(),
                parts: HashMap::new(),
                head,
                retarget: Some(p.retarget),
            };
            let names: Vec<String> = model.rig.joints.iter().map(|&j| model.rig.names[j].clone()).collect();
            for clip in FIT_CLIPS {
                let globals = model.globals(&Animator::new(clip));
                let joints: Vec<Mat4> = model.rig.joints.iter().zip(&model.rig.inverse_bind).map(|(&j, ib)| globals[j] * *ib).collect();
                self.fits.insert((name.clone(), clip.to_string()), (crate::hitfit::fit(&p.mesh, &joints, &names, 1.0), model.height));
            }
            self.models.insert(name, model);
        }
        for (name, mut m) in weapons {
            place_layers(&mut m, first);
            self.weapons.insert(name, r.upload_skinned_mesh(&m));
        }
        log::info!("people: {} images shared as texture layers, {} weapons", cache.by_hash.len(), self.weapons.len());
    }

    /// The people model for a race, sex and role (`human_female_robe`; roles common, warrior and robe), falling back
    /// to another role and then the other sex.
    pub fn person(&self, race: &str, female: bool, role: &str) -> Option<String> {
        let race = race.to_lowercase();
        let sexes = if female { ["female", "male"] } else { ["male", "female"] };
        let roles = [role, "common", "warrior", "robe"];
        sexes.iter().flat_map(|s| roles.iter().map(move |r| (s, r))).map(|(s, r)| format!("{race}_{s}_{r}")).find(|n| self.models.contains_key(n))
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
        if m.retarget.is_some() {
            // Realistic bodies hold realistic things; the toy-sized KayKit ones would look absurd.
            for name in items {
                let (Some(item), Some(weapon)) = (self.items.get(*name), held_weapon(name).and_then(|w| self.weapons.get(w))) else { continue };
                let Some(j) = m.rig.find(&item.joint) else { continue };
                let shield = name.contains("Shield");
                let turn = if item.joint.ends_with(".r") != shield { Quat::from_rotation_y(std::f32::consts::PI) } else { Quat::IDENTITY };
                let (js, q, t) = globals[j].to_scale_rotation_translation();
                let at = pos + (rot * (t * scale)).as_dvec3();
                r.draw_skinned(camera, *weapon, at, rot * q * turn, js * scale, tint, &[Mat4::IDENTITY], light);
            }
            return true;
        }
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

/// The realistic weapon (assets/models/weapons) standing in for a KayKit item.
fn held_weapon(kaykit: &str) -> Option<&'static str> {
    Some(match kaykit {
        "1H_Sword" => "Sword",
        "1H_Sword_Offhand" => "ShortSword",
        "2H_Sword" => "Greatsword",
        "1H_Axe" | "1H_Axe_Offhand" => "Axe",
        "2H_Axe" => "BattleAxe",
        "Round_Shield" | "Barbarian_Round_Shield" | "Spike_Shield" => "Shield",
        "Badge_Shield" | "Rectangle_Shield" => "KiteShield",
        "2H_Staff" | "1H_Wand" => "Staff",
        "1H_Crossbow" | "2H_Crossbow" => "Crossbow",
        "Dagger" | "Knife" | "Knife_Offhand" => "Dagger",
        "Mug" => "Mug",
        "Spellbook" | "Spellbook_open" => "Spellbook",
        _ => return None,
    })
}

/// Image textures shared by the people and weapon models: each distinct image becomes one texture layer, all of
/// them uploaded at once when loading is done.
#[derive(Default)]
pub(crate) struct ImageCache {
    by_hash: HashMap<u64, u32>,
    pending: Vec<engine::textures::Layer>,
}

impl ImageCache {
    /// Every image of a glTF binary, in order: its index among the pending layers, or None if it would not decode.
    pub(crate) fn add_all(&mut self, doc: &gltf::Document, blob: &[u8]) -> Vec<Option<u32>> {
        use std::hash::{Hash, Hasher};
        let views: Vec<Option<&[u8]>> = doc
            .images()
            .map(|img| match img.source() {
                gltf::image::Source::View { view, .. } => Some(&blob[view.offset()..view.offset() + view.length()]),
                _ => None,
            })
            .collect();
        let hashes: Vec<Option<u64>> = views
            .iter()
            .map(|v| {
                v.map(|b| {
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    b.hash(&mut h);
                    h.finish()
                })
            })
            .collect();
        let new: Vec<usize> = (0..views.len()).filter(|&k| hashes[k].is_some_and(|h| !self.by_hash.contains_key(&h))).collect();
        let decoded: Vec<Option<image::RgbaImage>> = std::thread::scope(|s| {
            let jobs: Vec<_> = new.iter().map(|&k| views[k]).map(|v| s.spawn(move || v.and_then(|b| image::load_from_memory(b).ok()).map(|i| i.to_rgba8()))).collect();
            jobs.into_iter().map(|j| j.join().ok().flatten()).collect()
        });
        for (&k, img) in new.iter().zip(decoded) {
            if let (Some(h), Some(image)) = (hashes[k], img) {
                self.by_hash.entry(h).or_insert_with(|| {
                    self.pending.push(engine::textures::Layer { image, tile: 1.0 });
                    self.pending.len() as u32 - 1
                });
            }
        }
        hashes.iter().map(|h| h.and_then(|h| self.by_hash.get(&h).copied())).collect()
    }

    /// Uploads the images; returns the texture layer of the first.
    pub(crate) fn flush(&mut self, r: &mut Renderer) -> u32 {
        let first = r.append_texture_layers(&self.pending);
        self.pending.clear();
        first
    }
}

/// The skinned triangles of a glTF document (meshes on skinned nodes, or with `rigid` every mesh, moved by its node
/// and bound to joint 0). `uv.z` holds 1 + the image's index in `images` until the layers are known.
pub(crate) fn read_skinned(doc: &gltf::Document, blob: &[u8], images: &[Option<u32>], rigid: bool) -> SkinnedMeshData {
    let buffers = |b: gltf::Buffer| match b.source() {
        gltf::buffer::Source::Bin => Some(blob),
        _ => None,
    };
    let mut out = SkinnedMeshData::default();
    let mut walk: Vec<(gltf::Node, Mat4)> = doc.scenes().flat_map(|sc| sc.nodes().map(|n| (n, Mat4::IDENTITY)).collect::<Vec<_>>()).collect();
    while let Some((node, parent)) = walk.pop() {
        let world = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        walk.extend(node.children().map(|c| (c, world)));
        let Some(mesh) = node.mesh() else { continue };
        if !rigid && node.skin().is_none() {
            continue;
        }
        let body = node.name().is_some_and(|n| n.ends_with(".body") || n.contains(".body."));
        for prim in mesh.primitives() {
            let reader = prim.reader(buffers);
            let pos: Vec<[f32; 3]> = reader.read_positions().map(|it| it.collect()).unwrap_or_default();
            if pos.is_empty() {
                continue;
            }
            let normals: Vec<[f32; 3]> = reader.read_normals().map(|it| it.collect()).unwrap_or_else(|| vec![[0.0, 1.0, 0.0]; pos.len()]);
            let uvs: Vec<[f32; 2]> = reader.read_tex_coords(0).map(|it| it.into_f32().collect()).unwrap_or_else(|| vec![[0.0; 2]; pos.len()]);
            let joints: Vec<[u16; 4]> = reader.read_joints(0).map(|it| it.into_u16().collect()).unwrap_or_else(|| vec![[0; 4]; pos.len()]);
            let weights: Vec<[f32; 4]> = reader.read_weights(0).map(|it| it.into_f32().collect()).unwrap_or_else(|| vec![[1.0, 0.0, 0.0, 0.0]; pos.len()]);
            let pbr = prim.material().pbr_metallic_roughness();
            let factor = pbr.base_color_factor();
            let image = pbr.base_color_texture().and_then(|t| images.get(t.texture().source().index()).copied().flatten());
            let tagged = prim.material().name().and_then(|n| n.strip_prefix("mat_")).map(|n| n.split('.').next().unwrap_or(n).to_string());
            let material = match tagged.as_deref() {
                Some("FUR") => mat::FUR,
                Some("SKIN") => mat::SKIN,
                Some("BONE") => mat::BONE,
                Some("HIDE") => mat::HIDE,
                Some("GLOW") | Some("PLAIN") => mat::PLAIN,
                _ if body => mat::SKIN,
                _ if image.is_some() => mat::CLOTH,
                _ => mat::PLAIN,
            };
            let glow = tagged.as_deref() == Some("GLOW");
            let colors: Vec<[f32; 3]> = reader.read_colors(0).map(|it| it.into_rgb_f32().collect()).unwrap_or_default();
            let base = out.vertices.len() as u32;
            for k in 0..pos.len() {
                let (p, n) = if rigid {
                    (world.transform_point3(Vec3::from(pos[k])).into(), world.transform_vector3(Vec3::from(normals[k])).normalize_or_zero().into())
                } else {
                    (pos[k], normals[k])
                };
                out.vertices.push(SkinVertex {
                    pos: p,
                    normal: n,
                    color: colors.get(k).map_or([factor[0], factor[1], factor[2]], |c| [c[0] * factor[0], c[1] * factor[1], c[2] * factor[2]]),
                    light: if glow { 2.0 } else { 1.0 },
                    material,
                    joints: if rigid { [0.0; 4] } else { joints[k].map(|j| j as f32) },
                    weights: if rigid { [1.0, 0.0, 0.0, 0.0] } else { weights[k] },
                    uv: [uvs[k][0], uvs[k][1], image.map_or(0.0, |i| (i + 1) as f32)],
                });
            }
            let indices: Vec<u32> = reader.read_indices().map(|it| it.into_u32().collect()).unwrap_or_else(|| (0..pos.len() as u32).collect());
            out.indices.extend(indices.into_iter().map(|i| base + i));
        }
    }
    out
}

/// Moves pending image indices in `uv.z` to their texture layers once the cache is flushed.
pub(crate) fn place_layers(mesh: &mut SkinnedMeshData, first: u32) {
    for v in &mut mesh.vertices {
        if v.uv[2] > 0.5 {
            v.uv[2] += first as f32;
        }
    }
}

/// A person (assets/models/people, built by tools/blender/build_person.py) before upload: a MakeHuman body with
/// clothes, hair and eyes, each part with its own image texture, on MakeHuman's game engine skeleton.
struct PersonData {
    rig: Rig,
    retarget: Retarget,
    mesh: SkinnedMeshData,
}

fn read_person(path: &Path, clips_from: &Rig, cache: &mut ImageCache) -> Result<PersonData> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let gltf = gltf::Gltf::from_slice(&bytes)?;
    let blob: &[u8] = gltf.blob.as_deref().ok_or_else(|| anyhow!("no binary chunk"))?;
    let doc = &gltf.document;
    let buffers = |b: gltf::Buffer| match b.source() {
        gltf::buffer::Source::Bin => Some(blob),
        _ => None,
    };
    let rig = read_rig(doc, &buffers)?;
    let retarget = Retarget::new(clips_from, &rig).ok_or_else(|| anyhow!("skeleton does not match the clips"))?;
    let images = cache.add_all(doc, blob);
    let mesh = read_skinned(doc, blob, &images, false);
    if mesh.vertices.is_empty() {
        return Err(anyhow!("no skinned meshes"));
    }
    Ok(PersonData { rig, retarget, mesh })
}

/// A held thing (assets/models/weapons): grip at the origin, blade or head along +y.
fn read_weapon(path: &Path, cache: &mut ImageCache) -> Result<SkinnedMeshData> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let gltf = gltf::Gltf::from_slice(&bytes)?;
    let blob: &[u8] = gltf.blob.as_deref().ok_or_else(|| anyhow!("no binary chunk"))?;
    let images = cache.add_all(&gltf.document, blob);
    let mut mesh = read_skinned(&gltf.document, blob, &images, true);
    for v in &mut mesh.vertices {
        if v.material == mat::CLOTH || v.material == mat::PLAIN {
            v.material = mat::METAL;
        }
    }
    if mesh.vertices.is_empty() {
        return Err(anyhow!("no meshes"));
    }
    Ok(mesh)
}

/// The node hierarchy and skin of a glTF document.
pub(crate) fn read_rig<'a>(doc: &gltf::Document, buffers: &impl Fn(gltf::Buffer) -> Option<&'a [u8]>) -> Result<Rig> {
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
    let inverse_bind: Vec<Mat4> = skin.reader(|b| buffers(b)).read_inverse_bind_matrices().map(|it| it.map(|m| Mat4::from_cols_array_2d(&m)).collect()).unwrap_or_else(|| vec![Mat4::IDENTITY; joints.len()]);
    Ok(Rig { names, parent, rest, order, joints, inverse_bind })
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

    let rig = read_rig(doc, &buffers)?;
    let rest_globals = rig.globals(&rig.rest);

    // Meshes: skinned parts and outfit into one skinned mesh, hand-held things into items.
    let mut skinned = SkinnedMeshData::default();
    let push_tri = |out: &mut SkinnedMeshData, p: [Vec3; 3], uv: [Vec2; 3], j: [[f32; 4]; 3], w: [[f32; 4]; 3]| {
        let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
        let color = color_at((uv[0] + uv[1] + uv[2]) / 3.0);
        let base = out.vertices.len() as u32;
        for k in 0..3 {
            out.vertices.push(SkinVertex { pos: p[k].into(), normal: n.into(), color: color.into(), light: 1.0, material: swatch_material(color), joints: j[k], weights: w[k], uv: [0.0; 3] });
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
    Ok(Model { rig, clips, mesh: r.upload_skinned_mesh(&skinned), height, skins, parts, head, retarget: None })
}
