use std::collections::HashMap;

use engine::camera::Camera;
use engine::glam::{Quat, Vec3};
use engine::mesh::{MeshData, material as mat};
use engine::render::{MeshId, PointLight, Renderer};
use sim::items::{self, Hands, ItemDef, ItemId, ItemKind, LEFT, Model, RIGHT, Spell};
use sim::moves::{HIT_AT, Melee};

use crate::assets::{paint, rgb};

const STEEL: u32 = 0xb8bec6;
const LEATHER: u32 = 0x4a3020;
const SWITCH_TIME: f32 = 0.3;

#[derive(Default, Clone, Copy)]
struct HandAnim {
    melee: Melee,
    cooldown: f32,
    held: bool,
    raise: f32,
    draw: f32,
    pulse: f32,
}

/// First person hands and weapons, animated locally so input feels immediate.
pub struct Viewmodel {
    /// One mesh per model and material color.
    models: HashMap<(Model, u32), MeshId>,
    /// Realistic image textured models (assets/models/weapons) where there is one, drawn as rigid skinned meshes.
    realistic: HashMap<Model, MeshId>,
    arm: MeshId,
    fist: MeshId,
    /// Realistic first person arms (left, right), gripping at the origin like the weapons; else the fist and sleeve.
    arms: [Option<MeshId>; 2],
    string: MeshId,
    arrow: MeshId,
    hands: [HandAnim; 2],
    switch: f32,
    time: f32,
    loadout: [Option<ItemId>; 2],
    hitstop: f32,
    recoil: f32,
}

fn cube(m: &mut MeshData, center: Vec3, half: Vec3, color: u32) {
    m.append(&MeshData::cuboid(half, rgb(color)).translated(center));
}

/// Item models: grip at the origin, blade or head along +y.
pub fn model(kind: Model) -> MeshData {
    model_in(kind, if kind == Model::Shield { 0x7a5230 } else { STEEL })
}

/// An item model with blades, heads and shield faces in the given material color.
pub fn model_in(kind: Model, metal: u32) -> MeshData {
    let mut m = MeshData::default();
    let blade = |m: &mut MeshData, grip: f32, len: f32, width: f32| {
        cube(m, Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.022, grip, 0.022), LEATHER);
        cube(m, Vec3::new(0.0, -grip - 0.02, 0.0), Vec3::new(0.03, 0.025, 0.03), 0x8a7040);
        cube(m, Vec3::new(0.0, grip + 0.02, 0.0), Vec3::new(width * 3.2, 0.02, 0.03), 0x8a7040);
        cube(m, Vec3::new(0.0, grip + 0.04 + len / 2.0, 0.0), Vec3::new(width, len / 2.0, 0.008), metal);
        m.append(&MeshData::frustum(4, width * 1.41, 0.0, width * 2.0, rgb(metal)).translated(Vec3::new(0.0, grip + 0.04 + len, 0.0)));
    };
    match kind {
        Model::Sword => blade(&mut m, 0.09, 0.72, 0.03),
        Model::ShortSword => blade(&mut m, 0.08, 0.5, 0.028),
        Model::BattleAxe => {
            cube(&mut m, Vec3::new(0.0, 0.35, 0.0), Vec3::new(0.024, 0.62, 0.024), 0x6e4a2c);
            for side in [1.0f32, -1.0] {
                cube(&mut m, Vec3::new(0.11 * side, 0.85, 0.0), Vec3::new(0.11, 0.06, 0.012), metal);
                cube(&mut m, Vec3::new(0.21 * side, 0.85, 0.0), Vec3::new(0.025, 0.15, 0.012), metal);
            }
        }
        Model::Warhammer => {
            cube(&mut m, Vec3::new(0.0, 0.35, 0.0), Vec3::new(0.024, 0.62, 0.024), 0x6e4a2c);
            cube(&mut m, Vec3::new(0.0, 0.9, 0.0), Vec3::new(0.16, 0.08, 0.08), metal);
        }
        Model::Spear => {
            cube(&mut m, Vec3::new(0.0, 0.45, 0.0), Vec3::new(0.018, 0.85, 0.018), 0x6e4a2c);
            m.append(&MeshData::frustum(4, 0.04, 0.0, 0.22, rgb(metal)).translated(Vec3::new(0.0, 1.3, 0.0)));
        }
        // Shooters are modeled pointing forward along -z.
        Model::Crossbow => {
            cube(&mut m, Vec3::new(0.0, 0.0, -0.2), Vec3::new(0.03, 0.035, 0.26), 0x6e4a2c);
            cube(&mut m, Vec3::new(0.0, 0.01, -0.44), Vec3::new(0.28, 0.015, 0.02), 0x5a3a20);
            cube(&mut m, Vec3::new(0.0, 0.03, -0.3), Vec3::new(0.27, 0.003, 0.003), 0xe8e0d0);
            cube(&mut m, Vec3::new(0.0, -0.07, 0.0), Vec3::new(0.022, 0.05, 0.025), LEATHER);
        }
        Model::Blowpipe => cube(&mut m, Vec3::new(0.0, 0.0, -0.25), Vec3::new(0.014, 0.014, 0.32), 0x9a8a50),
        Model::Dagger => blade(&mut m, 0.07, 0.3, 0.022),
        Model::Greatsword => blade(&mut m, 0.2, 1.1, 0.04),
        Model::Axe => {
            cube(&mut m, Vec3::new(0.0, 0.25, 0.0), Vec3::new(0.022, 0.4, 0.022), 0x6e4a2c);
            cube(&mut m, Vec3::new(0.09, 0.58, 0.0), Vec3::new(0.09, 0.05, 0.012), metal);
            cube(&mut m, Vec3::new(0.17, 0.58, 0.0), Vec3::new(0.02, 0.11, 0.012), metal);
        }
        Model::Mace => {
            cube(&mut m, Vec3::new(0.0, 0.22, 0.0), Vec3::new(0.022, 0.36, 0.022), 0x6e4a2c);
            m.append(&MeshData::icosphere(0.08, rgb(metal)).translated(Vec3::new(0.0, 0.6, 0.0)));
            for r in 0..4 {
                let q = Quat::from_rotation_y(r as f32 * std::f32::consts::FRAC_PI_2);
                m.append_transformed(&MeshData::cuboid(Vec3::new(0.11, 0.06, 0.012), rgb(metal)), q, 1.0, Vec3::new(0.0, 0.6, 0.0), Vec3::ONE);
            }
        }
        Model::Shield => {
            let face = MeshData::frustum(8, 0.36, 0.36, 0.05, rgb(metal));
            m.append_transformed(&face, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), 1.0, Vec3::new(0.0, 0.0, -0.06), Vec3::ONE);
            let rim = MeshData::frustum(8, 0.38, 0.38, 0.03, rgb(0x5a5e64));
            m.append_transformed(&rim, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), 1.0, Vec3::new(0.0, 0.0, -0.045), Vec3::ONE);
            m.append(&MeshData::icosphere(0.07, rgb(0x8a8e94)).translated(Vec3::new(0.0, 0.0, -0.11)));
            cube(&mut m, Vec3::new(-0.14, 0.0, -0.065), Vec3::new(0.02, 0.33, 0.01), 0x5a3a20);
            cube(&mut m, Vec3::new(0.14, 0.0, -0.065), Vec3::new(0.02, 0.33, 0.01), 0x5a3a20);
        }
        Model::Bow => {
            cube(&mut m, Vec3::ZERO, Vec3::new(0.025, 0.08, 0.03), LEATHER);
            let segs = 5;
            for side in [1.0f32, -1.0] {
                for k in 0..segs {
                    let a0 = k as f32 / segs as f32;
                    let a1 = (k + 1) as f32 / segs as f32;
                    let p = |a: f32| Vec3::new(0.0, side * (0.08 + a * 0.62), a * a * 0.22);
                    let (p0, p1) = (p(a0), p(a1));
                    let mid = (p0 + p1) / 2.0;
                    let d = p1 - p0;
                    let rot = Quat::from_rotation_arc(Vec3::Y, d.normalize());
                    m.append_transformed(&MeshData::cuboid(Vec3::new(0.018, d.length() / 2.0 + 0.01, 0.022), rgb(0x7a5230)), rot, 1.0, mid, Vec3::ONE);
                }
            }
        }
        Model::Flame => return MeshData::icosphere(0.05, rgb(0xff9a3a)).glowing(),
        Model::Frost => return MeshData::icosphere(0.045, rgb(0xa8ecff)).glowing(),
        Model::Heal => return MeshData::icosphere(0.048, rgb(0xfff0a0)).glowing(),
        Model::Illusion => return MeshData::icosphere(0.046, rgb(0xb070ff)).glowing(),
        Model::Wind => return MeshData::icosphere(0.045, rgb(0xdce8f0)).glowing(),
        Model::Shape => return MeshData::icosphere(0.045, rgb(0xa8d070)).glowing(),
        Model::Claws => return MeshData::default(),
        Model::Ward => {
            // A small brass shield of light.
            let mut m = MeshData::icosphere(0.04, rgb(0xffd890)).glowing();
            m.append(&MeshData::frustum(10, 0.06, 0.06, 0.006, rgb(0xa8c4ff)).glowing());
            return m;
        }
        Model::Stone => {
            // A few pebbles circling the hand.
            let mut m = MeshData::default();
            for (k, r) in [0.022f32, 0.017, 0.02, 0.015].into_iter().enumerate() {
                let a = k as f32 * 1.6;
                m.append(&MeshData::icosphere(r, rgb(0x7a7064)).translated(Vec3::new(a.cos() * 0.04, (k as f32 - 1.5) * 0.012, a.sin() * 0.04)));
            }
            return m;
        }
        Model::Armor => cube(&mut m, Vec3::ZERO, Vec3::splat(0.05), LEATHER),
    }
    // The item's own color is metal, unless it is a dark warm brown (a wooden shield face).
    let c = rgb(metal).powf(1.0 / 2.2);
    let wooden = c.x > c.z * 1.4 && c.max_element() < 0.6 && (c.max_element() - c.min_element()) / c.max_element().max(1e-3) > 0.3;
    paint(&mut m, &[(metal, if wooden { mat::WOOD } else { mat::METAL })]);
    paint(&mut m, PARTS);
    m
}

/// Grips, guards, shafts, strings and the player's own arm.
const PARTS: &[(u32, f32)] = &[
    (LEATHER, mat::HIDE),
    (0x8a7040, mat::METAL),
    (0x6e4a2c, mat::WOOD),
    (0x5a3a20, mat::WOOD),
    (0x7a5230, mat::WOOD),
    (0x9a8a50, mat::WOOD),
    (0x8a6a40, mat::WOOD),
    (0x5a5e64, mat::METAL),
    (0x8a8e94, mat::METAL),
    (0x9aa0a8, mat::METAL),
    (0xe8e0d0, mat::CLOTH),
    (0x8a6a48, mat::CLOTH),
    (0x5a4030, mat::HIDE),
    (0xd8a882, mat::SKIN),
];

fn painted(mut m: MeshData) -> MeshData {
    paint(&mut m, PARTS);
    m
}

/// The material color an item is drawn in.
fn tint(d: &ItemDef) -> u32 {
    d.color.unwrap_or(STEEL)
}

fn arm() -> MeshData {
    let mut m = MeshData::default();
    let sleeve = MeshData::cuboid(Vec3::new(0.034, 0.034, 0.15), rgb(0x8a6a48));
    m.append_transformed(&sleeve, Quat::from_rotation_x(0.55), 1.0, Vec3::new(0.0, -0.1, 0.15), Vec3::ONE);
    let cuff = MeshData::cuboid(Vec3::new(0.042, 0.042, 0.025), rgb(0x5a4030));
    m.append_transformed(&cuff, Quat::from_rotation_x(0.55), 1.0, Vec3::new(0.0, -0.025, 0.035), Vec3::ONE);
    m
}

fn fist() -> MeshData {
    let mut m = MeshData::default();
    cube(&mut m, Vec3::ZERO, Vec3::new(0.04, 0.045, 0.05), 0xd8a882);
    m
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Offset, roll and pitch of a swing at progress p in [0, 1]; s mirrors for the left hand.
/// Combo steps alternate the direction of the cut, the third is an overhead chop.
fn swing_pose(p: f32, s: f32, step: u8) -> (Vec3, f32, f32) {
    let (a, b) = (HIT_AT - 0.12, HIT_AT + 0.1);
    let keys = match step {
        1 => [
            (0.0, Vec3::ZERO, 0.0, 0.0),
            (a, Vec3::new(-0.3 * s, 0.1, 0.1), -1.2 * s, 0.4),
            (b, Vec3::new(0.3 * s, -0.08, -0.25), 1.0 * s, -1.0),
            (1.0, Vec3::ZERO, 0.0, 0.0),
        ],
        2 => [
            (0.0, Vec3::ZERO, 0.0, 0.0),
            (a + 0.04, Vec3::new(-0.1 * s, 0.3, 0.2), 0.1 * s, 1.1),
            (b, Vec3::new(-0.12 * s, -0.25, -0.3), 0.0, -1.5),
            (1.0, Vec3::ZERO, 0.0, 0.0),
        ],
        _ => [
            (0.0, Vec3::ZERO, 0.0, 0.0),
            (a, Vec3::new(0.08 * s, 0.18, 0.12), 0.9 * s, 0.6),
            (b, Vec3::new(-0.36 * s, -0.12, -0.22), -1.3 * s, -1.1),
            (1.0, Vec3::ZERO, 0.0, 0.0),
        ],
    };
    for w in keys.windows(2) {
        let (a, b) = (w[0], w[1]);
        if p <= b.0 {
            let t = smooth((p - a.0) / (b.0 - a.0));
            return (a.1.lerp(b.1, t), a.2 + (b.2 - a.2) * t, a.3 + (b.3 - a.3) * t);
        }
    }
    (Vec3::ZERO, 0.0, 0.0)
}

impl Viewmodel {
    pub fn new(renderer: &mut Renderer) -> Self {
        let mut models = HashMap::new();
        for d in items::ITEMS.iter() {
            let key = (d.model, tint(d));
            models.entry(key).or_insert_with(|| renderer.upload_mesh(&model_in(key.0, key.1)));
        }
        let mut string = MeshData::default();
        cube(&mut string, Vec3::new(0.0, 0.5, 0.0), Vec3::new(0.004, 0.5, 0.004), 0xe8e0d0);
        let mut arrow = MeshData::default();
        cube(&mut arrow, Vec3::new(0.0, 0.0, -0.35), Vec3::new(0.008, 0.008, 0.38), 0x8a6a40);
        cube(&mut arrow, Vec3::new(0.0, 0.0, -0.75), Vec3::new(0.022, 0.01, 0.04), 0x9aa0a8);
        Self {
            models,
            realistic: HashMap::new(),
            arm: renderer.upload_mesh(&painted(arm())),
            fist: renderer.upload_mesh(&painted(fist())),
            arms: [None; 2],
            string: renderer.upload_mesh(&painted(string)),
            arrow: renderer.upload_mesh(&painted(arrow)),
            hands: Default::default(),
            switch: 0.0,
            time: 0.0,
            loadout: [None; 2],
            hitstop: 0.0,
            recoil: 0.0,
        }
    }

    fn mesh(&self, d: &ItemDef) -> MeshId {
        self.realistic.get(&d.model).copied().unwrap_or_else(|| self.models[&(d.model, tint(d))])
    }

    /// Uses the realistic weapons, named after the item models (`Sword`), where they exist.
    pub fn use_weapons(&mut self, weapons: &HashMap<String, MeshId>) {
        self.realistic = Model::ALL.iter().filter_map(|&m| weapons.get(&format!("{m:?}")).map(|&id| (m, id))).collect();
    }

    /// Uses realistic arms (left, right) where there are some.
    pub fn use_arms(&mut self, left: Option<MeshId>, right: Option<MeshId>) {
        self.arms = [left, right];
    }

    fn item(&self, hand: usize) -> Option<&'static ItemDef> {
        self.loadout[hand].and_then(items::get)
    }

    fn two_handed(&self) -> Option<&'static ItemDef> {
        self.item(RIGHT).filter(|d| d.hands == Hands::Two)
    }

    /// Starts the local animation for a button press. Stamina and mana come from the last host status.
    pub fn press(&mut self, hand: usize, stamina: f32, mana: f32) {
        self.hands[hand].held = true;
        let item = if hand == LEFT && self.item(LEFT).is_none() && self.two_handed().is_some() { None } else { self.item(hand) };
        let h = &mut self.hands[hand];
        match item.map(|d| d.kind) {
            Some(ItemKind::Melee { swing, stamina: cost, .. }) => {
                if h.melee.press() && stamina >= cost * 0.5 {
                    h.melee.begin(swing);
                }
            }
            Some(ItemKind::Spell { spell, mana: cost, cooldown, .. })
                if !spell.channelled() && spell != Spell::Meteor && h.cooldown <= 0.0 && mana >= cost => {
                    h.pulse = 1.0;
                    h.cooldown = cooldown;
                }
            _ => {}
        }
    }

    pub fn release(&mut self, hand: usize) {
        self.hands[hand].held = false;
        // A Meteor goes when let go.
        if let Some(ItemKind::Spell { spell: Spell::Meteor, cooldown, .. }) = self.item(hand).map(|d| d.kind)
            && self.hands[hand].cooldown <= 0.0
        {
            self.hands[hand].pulse = 1.0;
            self.hands[hand].cooldown = cooldown;
        }
    }

    /// The spell held up in a hand right now (a Fire Cast burning, a Meteor being aimed), with its hand.
    pub fn held_spell(&self) -> Option<(usize, Spell)> {
        [LEFT, RIGHT].into_iter().find_map(|hand| match self.item(hand).map(|d| d.kind) {
            Some(ItemKind::Spell { spell, .. }) if self.hands[hand].held => Some((hand, spell)),
            _ => None,
        })
    }

    /// Freezes the swing for a moment when a hit lands, which makes impacts read as solid.
    pub fn impact(&mut self, secs: f32, recoil: f32) {
        self.hitstop = self.hitstop.max(secs);
        self.recoil = self.recoil.max(recoil);
    }

    pub fn update(&mut self, dt: f32, loadout: [Option<ItemId>; 2], stamina: f32, mana: f32) {
        self.time += dt;
        self.recoil = (self.recoil - dt * 4.0).max(0.0);
        let anim_dt = if self.hitstop > 0.0 { dt * 0.08 } else { dt };
        self.hitstop = (self.hitstop - dt).max(0.0);
        if loadout != self.loadout {
            self.loadout = loadout;
            self.switch = SWITCH_TIME;
            self.hands = Default::default();
        }
        self.switch = (self.switch - dt).max(0.0);
        for hand in [LEFT, RIGHT] {
            let item = self.item(hand);
            let h = &mut self.hands[hand];
            h.cooldown = (h.cooldown - dt).max(0.0);
            h.pulse = (h.pulse - dt * 3.0).max(0.0);
            if let Some(ItemKind::Melee { swing, stamina: cost, .. }) = item.map(|d| d.kind) {
                let tick = h.melee.update(anim_dt);
                if tick.next {
                    if stamina >= cost * 0.5 {
                        h.melee.begin(swing);
                    } else {
                        h.melee.cancel();
                    }
                }
            }
            let target = if h.held { 1.0 } else { 0.0 };
            h.raise += (target - h.raise) * (dt * 12.0).min(1.0);
            if let Some(ItemKind::Spell { spell: Spell::Fireball | Spell::IceCone | Spell::Fear | Spell::Stones | Spell::Wind, cooldown, .. }) = item.map(|d| d.kind)
                && h.held
                && h.cooldown <= 0.0
                && mana > 0.0
            {
                h.pulse = 1.0;
                h.cooldown = cooldown;
            }
        }
        if let Some(ItemKind::Bow { draw, .. }) = self.two_handed().map(|d| d.kind) {
            let h = &mut self.hands[RIGHT];
            h.draw = if h.held { (h.draw + dt / draw).min(1.0) } else { 0.0 };
        }
    }

    fn blocking(&self) -> f32 {
        let left = self.item(LEFT);
        let right = self.item(RIGHT);
        let can = match (left, right) {
            (Some(d), _) => matches!(d.kind, ItemKind::Shield { .. }),
            (None, Some(r)) => matches!(r.kind, ItemKind::Melee { .. }),
            _ => false,
        };
        if can { self.hands[LEFT].raise } else { 0.0 }
    }

    /// Queues the hands for drawing and returns lights carried by spells.
    pub fn draw(&self, renderer: &mut Renderer, camera: &Camera, bob: Vec3) -> Vec<PointLight> {
        let cam_rot = camera.rotation();
        let base_off = Vec3::new(0.0, -self.switch / SWITCH_TIME * 0.6, 0.0)
            + bob
            + Vec3::new((self.time * 1.1).sin() * 0.004, (self.time * 2.2).sin() * 0.004, self.recoil * 0.05);
        let mut lights = Vec::new();
        let put = |renderer: &mut Renderer, mesh: MeshId, pos: Vec3, rot: Quat, scale: Vec3| {
            let world = camera.pos + (cam_rot * (pos + base_off)).as_dvec3();
            if self.realistic.values().any(|&m| m == mesh) || self.arms.contains(&Some(mesh)) {
                renderer.draw_skinned_overlay(camera, mesh, world, cam_rot * rot, scale, &[engine::glam::Mat4::IDENTITY]);
            } else {
                renderer.draw_overlay(camera, mesh, world, cam_rot * rot, scale);
            }
        };
        // A hand at a grip: the realistic arm, or the old fist and sleeve.
        let hand_at = |renderer: &mut Renderer, side: usize, pos: Vec3, rot: Quat, sleeve: Quat| match self.arms[side] {
            Some(m) => put(renderer, m, pos, rot, Vec3::ONE),
            None => {
                put(renderer, self.fist, pos, rot, Vec3::ONE);
                put(renderer, self.arm, pos, sleeve, Vec3::ONE);
            }
        };
        let block = self.blocking();

        if let Some(def) = self.two_handed() {
            let h = self.hands[RIGHT];
            if def.model == Model::Bow {
                let bow_pos = Vec3::new(-0.26, -0.2, -0.85);
                let bow_rot = Quat::from_rotation_z(0.55) * Quat::from_rotation_y(0.2);
                put(renderer, self.mesh(def), bow_pos, bow_rot, Vec3::splat(0.75));
                hand_at(renderer, LEFT, bow_pos, bow_rot, bow_rot);
                let tip = |side: f32| bow_pos + bow_rot * (Vec3::new(0.0, side * 0.7, 0.22) * 0.75);
                let pull = bow_pos + bow_rot * Vec3::new(0.0, 0.0, 0.165 + h.draw * 0.4);
                for side in [1.0f32, -1.0] {
                    let (a, b) = (tip(side), pull);
                    let rot = Quat::from_rotation_arc(Vec3::Y, (a - b).normalize());
                    put(renderer, self.string, b, rot, Vec3::new(1.0, (a - b).length(), 1.0));
                }
                let hand_pos = pull + Vec3::new(0.04, -0.02, 0.02);
                hand_at(renderer, RIGHT, hand_pos, Quat::IDENTITY, Quat::from_rotation_y(-0.4));
                if h.held {
                    put(renderer, self.arrow, pull, bow_rot, Vec3::ONE);
                }
                return lights;
            }
            if let ItemKind::Shooter { .. } = def.kind {
                let pos = Vec3::new(0.14, -0.24, -0.5);
                put(renderer, self.mesh(def), pos, Quat::IDENTITY, Vec3::ONE);
                hand_at(renderer, RIGHT, pos + Vec3::new(0.0, -0.08, 0.0), Quat::IDENTITY, Quat::IDENTITY);
                return lights;
            }
            let (off, roll, pitch) = h.melee.swing.map_or((Vec3::ZERO, 0.0, 0.0), |sw| swing_pose(sw.t, 1.0, sw.step));
            let guard = block;
            let pos = Vec3::new(0.28, -0.42, -0.78).lerp(Vec3::new(0.02, -0.26, -0.72), guard) + off;
            let rot = Quat::from_rotation_z(0.35 + roll + guard * 1.1) * Quat::from_rotation_x(-0.45 + pitch);
            put(renderer, self.mesh(def), pos, rot, Vec3::ONE);
            hand_at(renderer, RIGHT, pos, rot, rot);
            let lower = pos + rot * Vec3::new(0.0, -0.13, 0.0);
            match self.arms[LEFT] {
                Some(m) => put(renderer, m, lower, rot, Vec3::ONE),
                None => put(renderer, self.fist, lower, rot, Vec3::ONE),
            }
            return lights;
        }

        for hand in [LEFT, RIGHT] {
            let Some(def) = self.item(hand) else { continue };
            let s = if hand == RIGHT { 1.0 } else { -1.0 };
            let h = self.hands[hand];
            let mut pos = Vec3::new(0.36 * s, -0.38, -0.78);
            let mut rot = Quat::from_rotation_z(0.25 * s) * Quat::from_rotation_x(-0.6);
            match def.kind {
                ItemKind::Melee { .. } => {
                    if let Some(sw) = h.melee.swing {
                        let (off, roll, pitch) = swing_pose(sw.t, s, sw.step);
                        pos += off;
                        rot = Quat::from_rotation_z(0.25 * s + roll) * Quat::from_rotation_x(-0.6 + pitch);
                    } else if hand == RIGHT && self.item(LEFT).is_none() && block > 0.0 {
                        pos = pos.lerp(Vec3::new(0.05, -0.26, -0.72), block);
                        rot = rot.slerp(Quat::from_rotation_z(1.45) * Quat::from_rotation_x(-0.2), block);
                    }
                }
                ItemKind::Shield { .. } => {
                    pos = Vec3::new(-0.52, -0.44, -0.75).lerp(Vec3::new(-0.2, -0.3, -0.75), block);
                    rot = Quat::from_rotation_y(-1.2 + block * 0.9) * Quat::from_rotation_z(-0.15);
                }
                ItemKind::Spell { spell, .. } => {
                    let push = h.pulse * 0.12 + h.raise * 0.05;
                    pos = Vec3::new(0.32 * s, -0.34, -0.75 - push);
                    rot = Quat::from_rotation_z(0.1 * s);
                    let color = match spell {
                        Spell::Fireball => Vec3::new(1.0, 0.5, 0.15),
                        Spell::FireCast => Vec3::new(1.0, 0.4, 0.08),
                        Spell::Meteor => Vec3::new(1.0, 0.32, 0.06),
                        Spell::IceCone => Vec3::new(0.5, 0.85, 1.0),
                        Spell::Stones => Vec3::new(0.55, 0.45, 0.3),
                        Spell::Heal | Spell::HealOther | Spell::HealCircle => Vec3::new(0.6, 1.0, 0.55),
                        Spell::Ward | Spell::WardOther | Spell::WardCircle => Vec3::new(1.0, 0.85, 0.5),
                        Spell::Wind => Vec3::new(0.8, 0.88, 0.95),
                        Spell::Fear => Vec3::new(0.7, 0.35, 1.0),
                        Spell::BearForm | Spell::WolfForm | Spell::BirdForm => Vec3::new(0.55, 0.85, 0.35),
                    };
                    let channel = spell.channelled() || spell == Spell::Meteor;
                    let grow = 1.0 + h.pulse * 0.8 + if channel { h.raise * 0.6 } else { 0.0 };
                    let orb = pos + Vec3::new(0.0, 0.075, -0.04);
                    put(renderer, self.mesh(def), orb, Quat::from_rotation_y(self.time * 3.0), Vec3::splat(grow));
                    lights.push(PointLight {
                        pos: camera.pos + (cam_rot * (orb + base_off)).as_dvec3(),
                        color: color * (0.8 + h.pulse + h.raise * 0.5),
                        radius: 4.5,
                        indoor: false,
                        flicker: true,
                        everywhere: true,
                    });
                    hand_at(renderer, hand, pos, rot, rot);
                    continue;
                }
                ItemKind::Shooter { .. } => {
                    pos = Vec3::new(0.2 * s, -0.24, -0.45);
                    rot = Quat::IDENTITY;
                }
                ItemKind::Bow { .. } | ItemKind::Armor { .. } => {}
            }
            put(renderer, self.mesh(def), pos, rot, Vec3::ONE);
            hand_at(renderer, hand, pos, rot, rot);
        }
        lights
    }

    pub fn bow_draw(&self) -> f32 {
        self.hands[RIGHT].draw
    }
}

