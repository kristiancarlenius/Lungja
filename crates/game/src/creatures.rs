use std::collections::HashMap;

use engine::camera::Camera;
use engine::glam::{DVec3, Quat, Vec3, Vec4};
use engine::mesh::MeshData;
use engine::render::{MeshId, Renderer};
use net::{Class, CreatureKind, FLAG_ATTACK, FLAG_DASH, FLAG_DEAD, FLAG_DRAW, FLAG_GUARD, FLAG_HURT, FLAG_STAGGER, FLAG_WINDUP, Race, TrollAge};
use sim::items::Model;

use crate::assets::rgb;
use crate::beasts::Beasts;
use crate::character::{Animator, Library, Look};
use crate::client::RenderEntity;
use crate::viewmodel;

const BONE: u32 = 0xd8cfb4;
const BONE_DARK: u32 = 0xa89f88;
/// The clip riders and coachmen sit in, and where its seat is from the model's feet (for a 1.8 m person): this
/// high, and this far back.
const RIDE_CLIP: &str = "Sit_Chair_Idle";
const SEAT_HIPS: f32 = 0.82;
const SEAT_BACK: f32 = 0.5;

fn cube(m: &mut MeshData, center: Vec3, half: Vec3, color: u32) {
    m.append(&MeshData::cuboid(half, rgb(color)).translated(center));
}

/// Bones, armor, cloth and the treasure chest's wood and iron.
fn painted(mut m: MeshData) -> MeshData {
    use engine::mesh::material as mat;
    crate::assets::paint(
        &mut m,
        &[
            (BONE, mat::BONE),
            (BONE_DARK, mat::BONE),
            (0xb8ae98, mat::BONE),
            (0x7a7262, mat::BONE),
            (0x141210, mat::BONE),
            (0x5e5a54, mat::METAL),
            (0x4a4640, mat::METAL),
            (0x3a3634, mat::METAL),
            (0xc8a040, mat::METAL),
            (0x3c3c40, mat::METAL),
            (0x6a5a48, mat::HIDE),
            (0x5a3a22, mat::HIDE),
            (0x3c4a32, mat::CLOTH),
            (0x5a1818, mat::CLOTH),
            (0x6e4a2c, mat::WOOD),
            (0x7a5232, mat::WOOD),
        ],
    );
    m
}

fn torso(kind: CreatureKind) -> MeshData {
    let mut m = MeshData::default();
    let (bone, dark) = if kind == CreatureKind::SkeletonLord { (0xb8ae98, 0x7a7262) } else { (BONE, BONE_DARK) };
    cube(&mut m, Vec3::new(0.0, 0.95, 0.0), Vec3::new(0.16, 0.06, 0.09), bone);
    cube(&mut m, Vec3::new(0.0, 1.2, -0.05), Vec3::new(0.035, 0.22, 0.035), dark);
    for k in 0..4 {
        let y = 1.2 + k as f32 * 0.065;
        let w = 0.15 + k as f32 * 0.012;
        cube(&mut m, Vec3::new(0.0, y, 0.0), Vec3::new(w, 0.016, 0.1), bone);
    }
    cube(&mut m, Vec3::new(0.0, 1.45, 0.0), Vec3::new(0.26, 0.03, 0.05), bone);
    cube(&mut m, Vec3::new(0.0, 1.52, 0.0), Vec3::new(0.03, 0.05, 0.03), dark);
    cube(&mut m, Vec3::new(0.0, 1.65, 0.01), Vec3::new(0.11, 0.12, 0.12), bone);
    cube(&mut m, Vec3::new(0.0, 1.535, 0.05), Vec3::new(0.08, 0.03, 0.07), dark);
    for x in [-0.045f32, 0.045] {
        cube(&mut m, Vec3::new(x, 1.67, 0.125), Vec3::new(0.032, 0.028, 0.006), 0x141210);
    }
    match kind {
        CreatureKind::SkeletonGuard => {
            cube(&mut m, Vec3::new(0.0, 1.73, 0.0), Vec3::new(0.135, 0.07, 0.135), 0x5e5a54);
            cube(&mut m, Vec3::new(0.0, 1.66, 0.0), Vec3::new(0.15, 0.015, 0.15), 0x4a4640);
            cube(&mut m, Vec3::new(0.0, 1.62, 0.13), Vec3::new(0.015, 0.06, 0.01), 0x4a4640);
            cube(&mut m, Vec3::new(0.0, 1.3, 0.03), Vec3::new(0.19, 0.16, 0.11), 0x6a5a48);
        }
        CreatureKind::SkeletonArcher => {
            cube(&mut m, Vec3::new(0.0, 1.71, -0.02), Vec3::new(0.14, 0.09, 0.14), 0x3c4a32);
            cube(&mut m, Vec3::new(0.0, 1.47, -0.03), Vec3::new(0.2, 0.05, 0.13), 0x3c4a32);
            m.append_transformed(&MeshData::cuboid(Vec3::new(0.06, 0.3, 0.06), rgb(0x5a3a22)), Quat::from_rotation_z(0.4), 1.0, Vec3::new(0.08, 1.3, -0.14), Vec3::ONE);
        }
        CreatureKind::SkeletonLord => {
            for k in 0..5 {
                let a = k as f32 / 5.0 * std::f32::consts::TAU;
                cube(&mut m, Vec3::new(a.sin() * 0.1, 1.8, a.cos() * 0.1), Vec3::new(0.025, 0.05, 0.025), 0xc8a040);
            }
            cube(&mut m, Vec3::new(0.0, 1.76, 0.0), Vec3::new(0.125, 0.02, 0.125), 0xc8a040);
            cube(&mut m, Vec3::new(0.0, 1.3, 0.03), Vec3::new(0.2, 0.17, 0.12), 0x3a3634);
            cube(&mut m, Vec3::new(0.0, 1.44, 0.0), Vec3::new(0.32, 0.06, 0.1), 0x3a3634);
            cube(&mut m, Vec3::new(0.0, 0.95, -0.12), Vec3::new(0.3, 0.5, 0.02), 0x5a1818);
        }
        _ => {}
    }
    m
}

fn leg() -> MeshData {
    let mut m = MeshData::default();
    cube(&mut m, Vec3::new(0.0, -0.22, 0.0), Vec3::new(0.035, 0.22, 0.035), BONE);
    cube(&mut m, Vec3::new(0.0, -0.45, 0.0), Vec3::splat(0.045), BONE_DARK);
    cube(&mut m, Vec3::new(0.0, -0.68, 0.0), Vec3::new(0.03, 0.22, 0.03), BONE);
    cube(&mut m, Vec3::new(0.0, -0.9, 0.05), Vec3::new(0.05, 0.025, 0.1), BONE_DARK);
    m
}

fn arm() -> MeshData {
    let mut m = MeshData::default();
    cube(&mut m, Vec3::new(0.0, -0.15, 0.0), Vec3::new(0.03, 0.15, 0.03), BONE);
    cube(&mut m, Vec3::new(0.0, -0.31, 0.0), Vec3::splat(0.04), BONE_DARK);
    cube(&mut m, Vec3::new(0.0, -0.45, 0.0), Vec3::new(0.025, 0.13, 0.025), BONE);
    cube(&mut m, Vec3::new(0.0, -0.6, 0.0), Vec3::new(0.045, 0.04, 0.04), BONE_DARK);
    m
}

fn eyes() -> MeshData {
    let mut m = MeshData::default();
    for x in [-0.045f32, 0.045] {
        cube(&mut m, Vec3::new(x, 0.0, 0.0), Vec3::new(0.018, 0.014, 0.004), 0xff5a20);
    }
    m.glowing()
}

fn chest_base() -> MeshData {
    let mut m = MeshData::default();
    cube(&mut m, Vec3::new(0.0, 0.3, 0.0), Vec3::new(0.6, 0.3, 0.4), 0x6e4a2c);
    for x in [-0.45f32, 0.45] {
        cube(&mut m, Vec3::new(x, 0.3, 0.0), Vec3::new(0.05, 0.31, 0.41), 0x3c3c40);
    }
    cube(&mut m, Vec3::new(0.0, 0.5, 0.41), Vec3::new(0.06, 0.07, 0.02), 0xc8a040);
    m
}

/// Hinged at the back top edge, at the origin.
fn chest_lid() -> MeshData {
    let mut m = MeshData::default();
    cube(&mut m, Vec3::new(0.0, 0.1, 0.4), Vec3::new(0.62, 0.1, 0.42), 0x7a5232);
    for x in [-0.45f32, 0.45] {
        cube(&mut m, Vec3::new(x, 0.1, 0.4), Vec3::new(0.05, 0.11, 0.43), 0x3c3c40);
    }
    m
}

/// A rigged character's animation state, for skeletons and other players.
struct Actor {
    anim: Animator,
    last: Option<DVec3>,
    flags: u16,
    seen: bool,
}

/// The clips a rigged character fights with.
#[derive(Clone, Copy)]
struct Moves {
    attack: &'static str,
    /// Held while winding up (otherwise the attack clip, slowed, is used).
    windup: Option<&'static str>,
    /// Held while aiming or casting, and played on release.
    draw: &'static str,
    release: Option<&'static str>,
    idle: &'static str,
    walk: &'static str,
    run: &'static str,
    death: &'static str,
}

const MOVES: Moves = Moves {
    attack: "1H_Melee_Attack_Slice_Diagonal",
    windup: None,
    draw: "2H_Ranged_Aiming",
    release: None,
    idle: "Idle",
    walk: "Walking_A",
    run: "Running_A",
    death: "Death_A",
};

/// Model, held items and moves for a person of a race fighting as a class.
fn fighter_look(race: Race, class: Class) -> (&'static str, &'static [&'static str], Moves) {
    match class {
        Class::Warrior => {
            let (model, items, attack): (&str, &[&str], &str) = match race {
                Race::Human => ("Knight", &["1H_Sword", "Round_Shield"], "1H_Melee_Attack_Slice_Diagonal"),
                Race::Dwarf => ("Knight", &["1H_Axe", "Barbarian_Round_Shield"], "1H_Melee_Attack_Chop"),
                Race::Elf => ("Knight", &["1H_Sword", "1H_Sword_Offhand"], "Dualwield_Melee_Attack_Slice"),
                Race::Orc => ("Barbarian", &["2H_Axe"], "2H_Melee_Attack_Chop"),
                Race::Goblin => ("Barbarian", &["1H_Axe", "Spike_Shield"], "1H_Melee_Attack_Chop"),
            };
            let idle = if race == Race::Orc { "2H_Melee_Idle" } else { "Idle" };
            (model, items, Moves { attack, idle, ..MOVES })
        }
        Class::Mage => {
            let items: &[&str] = match race {
                Race::Elf | Race::Human => &["2H_Staff"],
                _ => &["1H_Wand", "Spellbook_open"],
            };
            (
                "Mage",
                items,
                Moves { attack: "Spellcast_Shoot", windup: Some("Spellcasting"), draw: "Spellcasting", release: Some("Spellcast_Shoot"), ..MOVES },
            )
        }
        Class::Assassin => {
            let model = if matches!(race, Race::Human | Race::Elf) { "Rogue_Hooded" } else { "Rogue" };
            (model, &["Knife", "Knife_Offhand"], Moves { attack: "Dualwield_Melee_Attack_Stab", run: "Running_B", ..MOVES })
        }
    }
}

/// Which model, held items and size a skeleton kind is drawn with.
fn skeleton_look(kind: CreatureKind) -> (&'static str, &'static [&'static str], f32) {
    match kind {
        CreatureKind::SkeletonGuard => ("Skeleton_Warrior", &["1H_Sword", "Round_Shield"], 1.85),
        CreatureKind::SkeletonArcher => ("Skeleton_Rogue", &["2H_Crossbow"], 1.85),
        CreatureKind::SkeletonLord => ("Skeleton_Mage", &["2H_Sword"], 1.85 * 1.3),
        _ => ("Skeleton_Minion", &["1H_Sword"], 1.85),
    }
}

#[derive(Default)]
struct Anim {
    last: Option<DVec3>,
    phase: f32,
    stride: f32,
    right: f32,
    left: f32,
    tilt: f32,
    eye: f32,
    lid: f32,
    seen: bool,
}

struct Rig {
    torso: MeshId,
}

pub struct Creatures {
    rigs: HashMap<CreatureKind, Rig>,
    leg: MeshId,
    arm: MeshId,
    eyes: MeshId,
    sword: MeshId,
    greatsword: MeshId,
    shield: MeshId,
    bow: MeshId,
    chest_base: MeshId,
    chest_lid: MeshId,
    anims: HashMap<u64, Anim>,
    time: f32,
    /// Rigged models; skeletons and players use them when they loaded.
    pub library: Library,
    actors: HashMap<u64, Actor>,
    /// Animators for the art gallery's row of characters.
    showcase: Vec<Animator>,
    /// Beasts and monsters.
    pub beasts: Beasts,
}

fn approach(v: &mut f32, target: f32, rate: f32, dt: f32) {
    *v += (target - *v) * (rate * dt).min(1.0);
}

impl Creatures {
    pub fn new(r: &mut Renderer) -> Self {
        let mut rigs = HashMap::new();
        for kind in [CreatureKind::Skeleton, CreatureKind::SkeletonGuard, CreatureKind::SkeletonArcher, CreatureKind::SkeletonLord] {
            rigs.insert(kind, Rig { torso: r.upload_mesh(&painted(torso(kind))) });
        }
        Self {
            rigs,
            leg: r.upload_mesh(&painted(leg())),
            arm: r.upload_mesh(&painted(arm())),
            eyes: r.upload_mesh(&eyes()),
            sword: r.upload_mesh(&viewmodel::model(Model::Sword)),
            greatsword: r.upload_mesh(&viewmodel::model(Model::Greatsword)),
            shield: r.upload_mesh(&viewmodel::model(Model::Shield)),
            bow: r.upload_mesh(&viewmodel::model(Model::Bow)),
            chest_base: r.upload_mesh(&chest_base()),
            chest_lid: r.upload_mesh(&chest_lid()),
            anims: HashMap::new(),
            time: 0.0,
            library: Library::load(r),
            actors: HashMap::new(),
            showcase: Vec::new(),
            beasts: Beasts::new(),
        }
    }

    pub fn begin(&mut self, dt: f32) {
        self.time += dt;
        self.beasts.begin(dt);
        for a in self.anims.values_mut() {
            a.seen = false;
        }
        for a in self.actors.values_mut() {
            a.seen = false;
        }
    }

    pub fn end(&mut self) {
        self.beasts.end();
        self.anims.retain(|_, a| a.seen);
        self.actors.retain(|_, a| a.seen);
    }

    /// Picks and advances the clip for a rigged character from the host's state flags and how fast it moves.
    fn animate(&mut self, e: &RenderEntity, model: &str, archer: bool, two_handed: bool, dt: f32) -> &Animator {
        let skeleton = model.starts_with("Skeleton");
        let attack = if archer {
            "2H_Ranged_Shoot"
        } else if two_handed {
            "2H_Melee_Attack_Slice"
        } else {
            "1H_Melee_Attack_Slice_Diagonal"
        };
        let moves = Moves {
            attack,
            windup: archer.then_some("2H_Ranged_Aiming"),
            idle: if skeleton { "Idle_Combat" } else { "Idle" },
            walk: if skeleton { "Walking_D_Skeletons" } else { "Walking_A" },
            death: if skeleton { "Death_C_Skeletons" } else { "Death_A" },
            ..MOVES
        };
        self.animate_with(e, model, moves, dt)
    }

    fn animate_with(&mut self, e: &RenderEntity, model: &str, moves: Moves, dt: f32) -> &Animator {
        let a = self.actors.entry(e.id).or_insert_with(|| Actor { anim: Animator::new(moves.idle), last: None, flags: 0, seen: true });
        a.seen = true;
        let s = e.state;
        let rose = |flag: u16| s & flag != 0 && a.flags & flag == 0;
        let speed = a.last.map_or(0.0, |l| l.with_y(0.0).distance(e.pos.with_y(0.0)) as f32 / dt.max(1e-4));
        a.last = Some(e.pos);
        let busy = !a.anim.looped && !a.anim.finished(&self.library, model);
        let released = a.flags & FLAG_DRAW != 0 && s & FLAG_DRAW == 0;
        if s & FLAG_DEAD != 0 {
            a.anim.play(moves.death, false, 1.0, false);
        } else if released && let Some(release) = moves.release {
            a.anim.play(release, false, 1.2, true);
        } else if s & FLAG_ATTACK != 0 {
            a.anim.play(moves.attack, false, 1.3, rose(FLAG_ATTACK) && a.flags & FLAG_WINDUP == 0);
        } else if s & FLAG_WINDUP != 0 {
            match moves.windup {
                Some(clip) => a.anim.play(clip, true, 1.0, false),
                None => a.anim.play(moves.attack, false, 0.22, rose(FLAG_WINDUP)),
            }
        } else if s & FLAG_DRAW != 0 {
            a.anim.play(moves.draw, true, 1.0, false);
        } else if s & FLAG_DASH != 0 {
            a.anim.play(moves.run, true, 1.6, false);
        } else if s & FLAG_GUARD != 0 {
            a.anim.play("Blocking", true, 1.0, false);
        } else if rose(FLAG_STAGGER) {
            a.anim.play("Hit_B", false, 1.0, true);
        } else if rose(FLAG_HURT) {
            a.anim.play("Hit_A", false, 1.3, true);
        } else if !busy {
            if speed > 3.2 {
                a.anim.play(moves.run, true, (speed / 4.5).clamp(0.7, 1.5), false);
            } else if speed > 0.4 {
                a.anim.play(moves.walk, true, (speed / 1.6).clamp(0.6, 1.6), false);
            } else {
                a.anim.play(moves.idle, true, 1.0, false);
            }
        }
        a.flags = s;
        a.anim.advance(dt);
        &a.anim
    }

    /// Draws a person of one of the races as a warrior, mage or assassin.
    fn draw_fighter(&mut self, r: &mut Renderer, camera: &Camera, e: &RenderEntity, race: Race, class: Class, dt: f32, light: Option<f32>) -> bool {
        let (model, items, moves) = fighter_look(race, class);
        let role = match class {
            Class::Warrior => "warrior",
            Class::Mage => "robe",
            _ => "common",
        };
        let person = self.library.person(race.name(), e.id % 3 == 1, role);
        let model = person.as_deref().unwrap_or(model);
        if !self.library.models.contains_key(model) {
            return false;
        }
        let anim = self.animate_with(e, model, moves, dt).clone();
        let (height, width) = race.build();
        let tint = if e.state & FLAG_HURT != 0 { Vec4::new(1.6, 0.5, 0.45, 1.0) } else { Vec4::ONE };
        self.library.draw_look(r, camera, model, &anim, e.pos, e.rot, Look { race: race.name(), height, width }, tint, items, light)
    }

    /// Draws one of the world's people going about their day, dressed for their trade.
    pub fn draw_person(&mut self, r: &mut Renderer, camera: &Camera, e: &RenderEntity, npc: &worldgen::society::Npc, dt: f32, light: Option<f32>) -> bool {
        let pick = npc.id.0 as usize;
        let (model, items): (&str, &[&str]) = match npc.occupation.as_str() {
            "guard" | "soldier of the Host" => ("Knight", &["1H_Sword", "Round_Shield"]),
            "ruler" | "leader" => ("Knight", &[]),
            "innkeeper" | "brewer" | "minstrel" => ("Barbarian", &["Mug"]),
            "priest" | "healer" => ("Mage", &["2H_Staff"]),
            "scholar" => ("Mage", &["Spellbook_open"]),
            "hunter" => ("Rogue", &["1H_Crossbow"]),
            "thief" => ("Rogue_Hooded", &[]),
            "merchant" | "weaver" | "baker" => ("Rogue", &[]),
            _ => (["Barbarian", "Rogue", "Barbarian"][pick % 3], &[]),
        };
        let race = sim_race(npc.race);
        let role = match npc.occupation.as_str() {
            "guard" | "soldier of the Host" | "ruler" | "leader" => "warrior",
            "priest" | "healer" | "scholar" => "robe",
            _ => "common",
        };
        let person = self.library.person(race.name(), npc.sex == worldgen::society::Sex::Female, role);
        let model = person.as_deref().unwrap_or(model);
        if !self.library.models.contains_key(model) {
            return false;
        }
        let moves = Moves { idle: if pick % 2 == 0 { "Idle" } else { "Unarmed_Idle" }, walk: "Walking_B", ..MOVES };
        let anim = self.animate_with(e, model, moves, dt).clone();
        let def = worldgen::society::data::race(npc.race);
        let k = ((pick.wrapping_mul(2654435761) >> 8) % 1000) as f32 / 1000.0;
        let height = def.height.0 + (def.height.1 - def.height.0) * (0.25 + 0.5 * k);
        let (_, width) = race.build();
        let width = width * (0.92 + 0.16 * ((pick * 7919 % 100) as f32 / 100.0));
        self.library.draw_look(r, camera, model, &anim, e.pos, e.rot, Look { race: race.name(), height, width }, Vec4::ONE, items, light)
    }

    /// Draws a troll or ghoul with its people model (assets/models/people), if there is one. False otherwise.
    fn draw_brute(&mut self, r: &mut Renderer, camera: &Camera, e: &RenderEntity, kind: CreatureKind, dt: f32, light: Option<f32>) -> bool {
        let (model, items, moves): (&str, &[&str], Moves) = match kind {
            CreatureKind::Troll(age) => {
                let model = match age {
                    TrollAge::Young => "troll_young",
                    TrollAge::Teen => "troll_teen",
                    TrollAge::Adult => "troll_adult",
                    TrollAge::King => "troll_king",
                };
                let king = age == TrollAge::King;
                let moves = if king {
                    Moves { attack: "2H_Melee_Attack_Chop", idle: "2H_Melee_Idle", walk: "Walking_A", run: "Running_A", ..MOVES }
                } else {
                    Moves { attack: "Unarmed_Melee_Attack_Punch_A", idle: "Unarmed_Idle", walk: "Walking_A", run: "Running_A", ..MOVES }
                };
                (model, if king { &["2H_Axe"] } else { &[] }, moves)
            }
            CreatureKind::Warden => (
                "seraph_warden",
                &["2H_Sword"],
                Moves { attack: "2H_Melee_Attack_Chop", idle: "2H_Melee_Idle", walk: "Walking_A", run: "Running_A", ..MOVES },
            ),
            CreatureKind::Ghoul => ("ghoul", &[], Moves { attack: "Unarmed_Melee_Attack_Punch_B", idle: "Unarmed_Idle", walk: "Walking_C", run: "Running_B", death: "Death_B", ..MOVES }),
            _ => return false,
        };
        let Some(height) = self.library.models.get(model).map(|m| m.height) else { return false };
        let anim = self.animate_with(e, model, moves, dt).clone();
        let tint = if e.state & FLAG_HURT != 0 { Vec4::new(1.6, 0.5, 0.45, 1.0) } else { Vec4::ONE };
        self.library.draw(r, camera, model, &anim, e.pos, e.rot, height, tint, items, light)
    }

    /// Draws a skeleton with its rigged model. False if the model is missing (the caller then uses the old one).
    fn draw_rigged_skeleton(&mut self, r: &mut Renderer, camera: &Camera, e: &RenderEntity, kind: CreatureKind, dt: f32, light: Option<f32>) -> bool {
        let (model, items, height) = skeleton_look(kind);
        if !self.library.models.contains_key(model) {
            return false;
        }
        let anim = self.animate(e, model, kind == CreatureKind::SkeletonArcher, kind == CreatureKind::SkeletonLord, dt).clone();
        let tint = if e.state & FLAG_HURT != 0 { Vec4::new(1.6, 0.5, 0.45, 1.0) } else { Vec4::ONE };
        self.library.draw(r, camera, model, &anim, e.pos, e.rot, height, tint, items, light)
    }

    /// Draws another player as an adventurer.
    /// A horse, donkey or coach, and whoever rides or drives it, sitting: `rider` is their race, if anyone.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_steed(&mut self, r: &mut Renderer, camera: &Camera, e: &RenderEntity, kind: CreatureKind, dt: f32, light: Option<f32>, rider: Option<&str>) {
        self.beasts.draw(r, camera, e, kind, dt, light);
        let Some(race) = rider else { return };
        if e.state & FLAG_DEAD != 0 {
            return;
        }
        let (seat, rot) = if kind == CreatureKind::Carriage {
            match self.beasts.coach_seat(e.id) {
                Some(s) => s,
                None => return,
            }
        } else {
            let g = sim::steeds::gaits(kind);
            (e.pos + (e.rot * Vec3::new(0.0, g.seat, g.seat_forward)).as_dvec3(), e.rot)
        };
        let coachman = kind == CreatureKind::Carriage;
        let Some(model) = self.library.person(race, false, if coachman { "common" } else { "warrior" }) else { return };
        let key = e.id ^ (3 << 60);
        let a = self.actors.entry(key).or_insert_with(|| Actor { anim: Animator::new(RIDE_CLIP), last: None, flags: 0, seen: true });
        a.seen = true;
        a.anim.play(RIDE_CLIP, true, 1.0, false);
        a.anim.advance(dt);
        // Hips on the seat; people face -z, beasts +z.
        let feet = seat + (rot * Vec3::new(0.0, -SEAT_HIPS, -SEAT_BACK)).as_dvec3();
        let anim = &self.actors[&key].anim;
        self.library.draw(r, camera, &model, anim, feet, rot * Quat::from_rotation_y(std::f32::consts::PI), 1.8, Vec4::ONE, &[], light);
    }

    /// A player in an animal's form (another player, or you seen from behind): drawn as that animal. Players face
    /// along -Z of their rotation, beasts along +Z.
    pub fn draw_form(&mut self, r: &mut Renderer, camera: &Camera, e: &RenderEntity, form: net::Form, dt: f32, light: Option<f32>) {
        let turned = RenderEntity { rot: e.rot * engine::glam::Quat::from_rotation_y(std::f32::consts::PI), ..*e };
        self.beasts.draw(r, camera, &turned, form.kind(), dt, light);
    }

    pub fn draw_player(&mut self, r: &mut Renderer, camera: &Camera, e: &RenderEntity, dt: f32, light: Option<f32>) -> bool {
        if let Some(form) = net::form_of(e.state) {
            self.draw_form(r, camera, e, form, dt, light);
            return true;
        }
        // Snapshots do not carry the player's race yet: a human warrior until they do.
        let person = self.library.person("Human", false, "warrior");
        let model = person.as_deref().unwrap_or("Knight");
        if !self.library.models.contains_key(model) {
            return false;
        }
        let anim = self.animate(e, model, false, false, dt).clone();
        self.library.draw(r, camera, model, &anim, e.pos, e.rot, 1.8, Vec4::ONE, &["1H_Sword", "Round_Shield"], light)
    }

    /// Draws the gallery's row of characters, each playing its own clip.
    pub fn draw_showcase(&mut self, r: &mut Renderer, camera: &Camera, actors: &[crate::gallery::Showcase], dt: f32) {
        if self.showcase.len() != actors.len() {
            self.showcase = actors.iter().map(|a| Animator::new(a.clip)).collect();
        }
        for (a, anim) in actors.iter().zip(&mut self.showcase) {
            anim.advance(dt);
            let items: Vec<&str> = a.items.to_vec();
            self.library.draw(r, camera, a.model, anim, a.pos, a.rot, a.height, Vec4::ONE, &items, None);
        }
    }

    pub fn draw_chest(&mut self, r: &mut Renderer, camera: &Camera, e: &RenderEntity, dt: f32) {
        let a = self.anims.entry(e.id).or_default();
        a.seen = true;
        approach(&mut a.lid, if e.state & 1 != 0 { 1.0 } else { 0.0 }, 5.0, dt);
        r.draw(camera, self.chest_base, e.pos, e.rot, Vec3::ONE, Vec4::ONE);
        let hinge = e.pos + (e.rot * Vec3::new(0.0, 0.6, -0.4)).as_dvec3();
        r.draw(camera, self.chest_lid, hinge, e.rot * Quat::from_rotation_x(-1.9 * a.lid), Vec3::ONE, Vec4::ONE);
    }

    /// Fits every kind's hitboxes to its model, for the host: beasts in their puppet's idle pose, people, trolls, the
    /// ghoul and wardens in their idle clip. Kinds without a model keep their hand placed hitboxes.
    pub fn fit_hitboxes(&mut self, r: &mut Renderer, camera: &Camera) {
        self.beasts.prepare(r, camera);
        let lib = &self.library;
        let scaled = |boxes: &[net::Hitbox], k: f32| -> Vec<net::Hitbox> { boxes.iter().map(|b| net::Hitbox::new(b.center * k, b.radius * k, b.head)).collect() };
        for race in Race::ALL {
            // Drawn at the race's height, which `CreatureKind::scale` already is relative to 1.8 m.
            let Some(model) = lib.person(race.name(), false, "warrior") else { continue };
            for class in Class::ALL {
                let idle = fighter_look(race, class).2.idle;
                let Some((boxes, height)) = lib.fits.get(&(model.clone(), idle.to_string())) else { continue };
                net::fit_hitboxes(CreatureKind::Fighter(race, class), scaled(boxes, 1.8 / height.max(0.1)));
            }
        }
        let own = [
            (CreatureKind::Troll(TrollAge::Young), "troll_young", "Unarmed_Idle"),
            (CreatureKind::Troll(TrollAge::Teen), "troll_teen", "Unarmed_Idle"),
            (CreatureKind::Troll(TrollAge::Adult), "troll_adult", "Unarmed_Idle"),
            (CreatureKind::Troll(TrollAge::King), "troll_king", "2H_Melee_Idle"),
            (CreatureKind::Ghoul, "ghoul", "Unarmed_Idle"),
            (CreatureKind::Warden, "seraph_warden", "2H_Melee_Idle"),
        ];
        for (kind, model, idle) in own {
            // Drawn at the model's own size; hitboxes are scaled by the kind's scale on top.
            if let Some((boxes, _)) = lib.fits.get(&(model.to_string(), idle.to_string())) {
                net::fit_hitboxes(kind, scaled(boxes, 1.0 / kind.scale()));
            }
        }
    }

    /// Draws a creature: beasts and monsters as puppets, people and skeletons with their rigged models (skeletons
    /// fall back to simple shapes).
    pub fn draw(&mut self, r: &mut Renderer, camera: &Camera, e: &RenderEntity, kind: CreatureKind, dt: f32, light: Option<f32>) -> bool {
        if self.draw_brute(r, camera, e, kind, dt, light) {
            return true;
        }
        if sim::steeds::is_steed(kind) {
            // Whoever rides it: another player (drawn here, not on their own), or a coach's coachman.
            let rider = (e.state & net::FLAG_RIDDEN != 0).then_some("human");
            self.draw_steed(r, camera, e, kind, dt, light, rider);
            return true;
        }
        if Beasts::handles(kind) {
            self.beasts.draw(r, camera, e, kind, dt, light);
            return true;
        }
        if let CreatureKind::Fighter(race, class) = kind {
            return self.draw_fighter(r, camera, e, race, class, dt, light);
        }
        if self.draw_rigged_skeleton(r, camera, e, kind, dt, light) {
            return true;
        }
        let Some(rig) = self.rigs.get(&kind) else { return false };
        let a = self.anims.entry(e.id).or_default();
        a.seen = true;
        let s = e.state;
        let moved = a.last.map_or(0.0, |l| l.with_y(0.0).distance(e.pos.with_y(0.0)) as f32);
        a.last = Some(e.pos);
        let moving = moved / dt.max(1e-4) > 0.4;
        a.phase += moved * 3.4;
        approach(&mut a.stride, if moving { 1.0 } else { 0.0 }, 8.0, dt);

        let (right, rate) = if s & FLAG_ATTACK != 0 {
            (-1.25, 30.0)
        } else if s & FLAG_WINDUP != 0 {
            (2.7 + (self.time * 40.0).sin() * 0.05, 10.0)
        } else if s & FLAG_STAGGER != 0 {
            (1.4, 7.0)
        } else if s & FLAG_DRAW != 0 {
            (-1.45, 10.0)
        } else {
            (-0.45 + (self.time * 2.0 + e.id as f32).sin() * 0.05, 6.0)
        };
        approach(&mut a.right, right, rate, dt);
        let left = if s & FLAG_GUARD != 0 || s & FLAG_DRAW != 0 { -1.45 } else if s & FLAG_STAGGER != 0 { 1.0 } else { -0.25 };
        approach(&mut a.left, left, 10.0, dt);
        approach(&mut a.tilt, if s & FLAG_STAGGER != 0 { -0.35 } else if s & FLAG_WINDUP != 0 { -0.08 } else { 0.0 }, 8.0, dt);
        approach(&mut a.eye, if s & FLAG_WINDUP != 0 { 1.0 } else { 0.0 }, 12.0, dt);

        let scale = if kind == CreatureKind::SkeletonLord { 1.3 } else { 1.0 };
        let mut tint = if s & FLAG_HURT != 0 { Vec4::new(1.6, 0.5, 0.45, 1.0) } else { Vec4::ONE };
        let mut base = e.rot;
        let mut pos = e.pos;
        if s & FLAG_DEAD != 0 {
            base = e.rot * Quat::from_rotation_x(-1.5);
            pos += DVec3::Y * 0.12;
            tint = Vec4::new(0.8, 0.78, 0.75, 1.0);
            a.stride = 0.0;
        }
        let put = |r: &mut Renderer, mesh: MeshId, local: Vec3, rot: Quat| {
            let world = pos + (base * (local * scale)).as_dvec3();
            r.draw(camera, mesh, world, base * rot, Vec3::splat(scale), tint);
        };

        let swing = a.phase.sin() * 0.55 * a.stride;
        for (x, sign) in [(-0.11f32, 1.0f32), (0.11, -1.0)] {
            put(r, self.leg, Vec3::new(x, 0.93, 0.0), Quat::from_rotation_x(swing * sign));
        }
        let hip = Vec3::new(0.0, 0.95, 0.0);
        let upper = Quat::from_rotation_x(a.tilt);
        let at = |p: Vec3| hip + upper * (p - hip);
        put(r, rig.torso, at(Vec3::ZERO), upper);

        let shoulder_r = at(Vec3::new(0.25, 1.43, 0.0));
        let arm_r = upper * Quat::from_rotation_x(a.right) * Quat::from_rotation_z(0.12);
        put(r, self.arm, shoulder_r, arm_r);
        let hand_r = shoulder_r + arm_r * Vec3::new(0.0, -0.6, 0.0);
        let shoulder_l = at(Vec3::new(-0.25, 1.43, 0.0));
        let arm_l = upper * Quat::from_rotation_x(a.left) * Quat::from_rotation_z(-0.12);
        put(r, self.arm, shoulder_l, arm_l);
        let hand_l = shoulder_l + arm_l * Vec3::new(0.0, -0.6, 0.0);

        match kind {
            CreatureKind::SkeletonArcher => {
                let bow_rot = arm_l * Quat::from_rotation_x(std::f32::consts::PI) * Quat::from_rotation_y(std::f32::consts::PI);
                put(r, self.bow, hand_l, bow_rot * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2));
            }
            CreatureKind::SkeletonLord => {
                put(r, self.greatsword, hand_r, arm_r * Quat::from_rotation_x(std::f32::consts::PI));
            }
            _ => {
                put(r, self.sword, hand_r, arm_r * Quat::from_rotation_x(std::f32::consts::PI));
            }
        }
        if kind == CreatureKind::SkeletonGuard {
            let guard = s & FLAG_GUARD != 0;
            let (p, rot) = if guard {
                (at(Vec3::new(-0.08, 1.2, 0.42)), upper * Quat::from_rotation_y(std::f32::consts::PI))
            } else {
                (hand_l + Vec3::new(-0.05, 0.1, 0.05), upper * Quat::from_rotation_y(std::f32::consts::PI * 0.5))
            };
            put(r, self.shield, p, rot);
        }
        if s & FLAG_DEAD == 0 {
            let glow = 1.0 + a.eye * 1.2;
            let world = pos + (base * (at(Vec3::new(0.0, 1.67, 0.13)) * scale)).as_dvec3();
            r.draw(camera, self.eyes, world, base * upper, Vec3::splat(scale * glow), Vec4::ONE);
        }
        true
    }
}

fn sim_race(id: worldgen::society::RaceId) -> Race {
    match worldgen::society::data::race(id).id.as_str() {
        "dwarf" => Race::Dwarf,
        "elf" => Race::Elf,
        "orc" | "hellborn" => Race::Orc,
        "goblin" => Race::Goblin,
        _ => Race::Human,
    }
}
