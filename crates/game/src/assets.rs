use std::collections::HashMap;

use engine::glam::Vec3;
use engine::mesh::{MeshData, material as mat};
use engine::render::{MeshId, Renderer};
use net::{CreatureKind, EntityKind, ProjectileKind, PropKind};

/// sRGB hex to linear color.
pub fn rgb(hex: u32) -> Vec3 {
    let c = |s: u32| ((hex >> s) & 0xff) as f32 / 255.0;
    Vec3::new(c(16), c(8), c(0)).powf(2.2)
}

/// Gives a mesh's parts their materials by color: every vertex in a shade of one of `palette`'s colors takes that
/// color's material. Glowing vertices keep theirs.
pub fn paint(m: &mut MeshData, palette: &[(u32, f32)]) {
    let pal: Vec<(Vec3, f32)> = palette.iter().map(|&(c, mt)| (rgb(c), mt)).collect();
    for v in &mut m.vertices {
        if v.light > 1.5 {
            continue;
        }
        let c = Vec3::from(v.color);
        if let Some(&(_, mt)) = pal.iter().find(|(p, _)| shade_of(c, *p)) {
            v.material = mt;
        }
    }
}

fn shade_of(c: Vec3, p: Vec3) -> bool {
    let (lc, lp) = (c.length(), p.length());
    lc > 1e-5 && lp > 1e-5 && c.dot(p) / (lc * lp) > 0.9995 && (0.5..2.0).contains(&(lc / lp))
}

const ASSET_PALETTE: &[(u32, f32)] = &[
    (0x9a6a3a, mat::WOOD),
    (0x5e3d1e, mat::WOOD),
    (0x6e4a2c, mat::WOOD),
    (0x4a3020, mat::WOOD),
    (0x8a6a40, mat::WOOD),
    (0xa9a49a, mat::STONE_WALL),
    (0x5b3a22, mat::BARK),
    (0x6b4528, mat::BARK),
    (0x5a3e2a, mat::BARK),
    (0x2f5d3a, mat::LEAVES),
    (0x4f7f2e, mat::LEAVES),
    (0x8a8680, mat::ROCK),
    (0x3c5a9a, mat::CLOTH),
    (0xe0b48c, mat::SKIN),
    (0x3c3c40, mat::METAL),
    (0x9aa0a8, mat::METAL),
    (0x6e6860, mat::FUR),
    (0x4a4540, mat::FUR),
    (0x9a948a, mat::FUR),
    (0x1a1a1a, mat::SKIN),
    (0xc8a85a, mat::THATCH),
    (0xd8c8a0, mat::CLOTH),
    (0x6a5030, mat::CLOTH),
    (0xe8e0d0, mat::CLOTH),
    (0x7fe3ff, mat::GLASS),
];

/// Trunks of the distant trees, whose crowns are leaves.
pub fn bark_trunks(mut m: MeshData) -> MeshData {
    paint(&mut m, &[(0x5b3a22, mat::BARK), (0x6b4528, mat::BARK), (0x5a3e2a, mat::BARK)]);
    m
}

pub struct Meshes {
    by_kind: HashMap<EntityKind, MeshId>,
}

impl Meshes {
    pub fn load(r: &mut Renderer) -> Self {
        let mut by_kind = HashMap::new();
        let mut add = |k: EntityKind, mut m: MeshData| {
            paint(&mut m, ASSET_PALETTE);
            by_kind.insert(k, r.upload_mesh(&m));
        };
        add(EntityKind::Player, player());
        add(EntityKind::Door, door());
        add(EntityKind::Creature(CreatureKind::Wolf), wolf());
        add(EntityKind::Creature(CreatureKind::Dummy), dummy());
        add(EntityKind::Projectile(ProjectileKind::Arrow), arrow());
        add(EntityKind::Projectile(ProjectileKind::Bolt), arrow().scaled(Vec3::splat(0.7)));
        add(EntityKind::Projectile(ProjectileKind::Dart), arrow().scaled(Vec3::splat(0.35)));
        add(EntityKind::Projectile(ProjectileKind::Fear), MeshData::icosphere(0.15, rgb(0xb070ff)).glowing());
        add(EntityKind::Projectile(ProjectileKind::Spark), MeshData::icosphere(0.09, rgb(0xff9af0)).glowing());
        add(EntityKind::Projectile(ProjectileKind::Firebolt), MeshData::icosphere(0.2, rgb(0xff8a2a)).glowing());
        add(EntityKind::Projectile(ProjectileKind::Frost), MeshData::icosphere(0.15, rgb(0x9ae6ff)).scaled(Vec3::new(1.0, 1.0, 2.2)).glowing());
        add(EntityKind::Projectile(ProjectileKind::Fireball), {
            let mut m = MeshData::icosphere(0.34, rgb(0xff7a20)).glowing();
            m.append(&MeshData::icosphere(0.2, rgb(0xfff0a0)).glowing());
            m
        });
        add(EntityKind::Projectile(ProjectileKind::IceCone), {
            // A long cone of ice, point first (+z), with a pale core.
            let mut m = MeshData::default();
            let cone = MeshData::frustum(8, 0.26, 0.0, 1.3, rgb(0xa8e4ff));
            m.append_transformed(&cone, engine::glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), 1.0, Vec3::new(0.0, 0.0, -0.65), Vec3::ONE);
            let core = MeshData::frustum(6, 0.12, 0.0, 1.0, rgb(0xeaf8ff));
            m.append_transformed(&core, engine::glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), 1.0, Vec3::new(0.0, 0.0, -0.45), Vec3::ONE);
            m.glowing()
        });
        add(EntityKind::Projectile(ProjectileKind::Wind), {
            // A pale swirl: a ball with two rings round it.
            let mut m = MeshData::icosphere(0.22, rgb(0xd8e6ee)).glowing();
            for (k, r) in [(0, 0.36f32), (1, 0.3)] {
                let ring = MeshData::frustum(12, r, r, 0.03, rgb(0xeef6fa)).glowing();
                m.append_transformed(&ring, engine::glam::Quat::from_rotation_x(0.6 + k as f32 * 1.1), 1.0, Vec3::ZERO, Vec3::ONE);
            }
            m
        });
        add(EntityKind::Projectile(ProjectileKind::Stone), MeshData::icosphere(0.075, rgb(0x6e665c)).scaled(Vec3::new(1.0, 0.8, 1.2)));
        add(EntityKind::Projectile(ProjectileKind::Meteor), {
            let mut m = MeshData::icosphere(0.95, rgb(0xff5a18)).glowing();
            m.append(&MeshData::icosphere(0.7, rgb(0xffd070)).glowing());
            m
        });
        add(EntityKind::Prop(PropKind::Crate), crate_box());
        add(EntityKind::Prop(PropKind::Pillar), pillar());
        add(EntityKind::Prop(PropKind::Pine), pine());
        add(EntityKind::Prop(PropKind::Oak), oak());
        add(EntityKind::Prop(PropKind::Rock), rock());
        add(EntityKind::Prop(PropKind::Orb), MeshData::icosphere(0.8, rgb(0x7fe3ff)));
        Self { by_kind }
    }

    pub fn get(&self, kind: EntityKind) -> Option<MeshId> {
        self.by_kind.get(&kind).copied()
    }
}

fn crate_box() -> MeshData {
    let mut m = MeshData::cuboid(Vec3::splat(0.5), rgb(0x9a6a3a)).translated(Vec3::Y * 0.5);
    m.append(&MeshData::cuboid(Vec3::new(0.52, 0.06, 0.52), rgb(0x5e3d1e)).translated(Vec3::Y * 0.9));
    m.append(&MeshData::cuboid(Vec3::new(0.52, 0.06, 0.52), rgb(0x5e3d1e)).translated(Vec3::Y * 0.1));
    m
}

fn pillar() -> MeshData {
    let stone = rgb(0xa9a49a);
    let mut m = MeshData::cuboid(Vec3::new(0.8, 0.2, 0.8), stone).translated(Vec3::Y * 0.2);
    m.append(&MeshData::frustum(7, 0.55, 0.45, 5.0, stone).translated(Vec3::Y * 0.4));
    m.append(&MeshData::cuboid(Vec3::new(0.75, 0.2, 0.75), stone).translated(Vec3::Y * 5.5));
    m
}

pub fn pine() -> MeshData {
    let mut m = MeshData::frustum(5, 0.3, 0.2, 2.0, rgb(0x5b3a22));
    let green = rgb(0x2f5d3a);
    m.append(&MeshData::frustum(7, 2.4, 0.0, 3.6, green).translated(Vec3::Y * 1.6));
    m.append(&MeshData::frustum(7, 1.9, 0.0, 3.2, green * 1.1).translated(Vec3::Y * 3.4));
    m.append(&MeshData::frustum(7, 1.3, 0.0, 2.8, green * 1.2).translated(Vec3::Y * 5.2));
    m
}

pub fn oak() -> MeshData {
    let mut m = MeshData::frustum(6, 0.4, 0.3, 3.2, rgb(0x6b4528));
    let leaf = rgb(0x4f7f2e);
    m.append(&MeshData::icosphere(2.6, leaf).scaled(Vec3::new(1.0, 0.8, 1.0)).translated(Vec3::Y * 4.6));
    m.append(&MeshData::icosphere(1.6, leaf * 1.15).translated(Vec3::new(1.5, 5.4, 0.6)));
    m
}

pub fn rock() -> MeshData {
    MeshData::icosphere(1.0, rgb(0x8a8680)).scaled(Vec3::new(1.6, 0.9, 1.2)).translated(Vec3::Y * 0.3)
}

fn player() -> MeshData {
    let mut m = MeshData::frustum(8, 0.35, 0.3, 1.45, rgb(0x3c5a9a));
    m.append(&MeshData::icosphere(0.22, rgb(0xe0b48c)).translated(Vec3::Y * 1.65));
    m
}

/// A far pine: one cone.
pub fn pine_far() -> MeshData {
    MeshData::frustum(4, 2.2, 0.0, 7.5, rgb(0x2f5d3a) * 1.1).translated(Vec3::Y * 0.8).without_bottoms()
}

/// A far broadleaf: two cones and a stick.
pub fn oak_far() -> MeshData {
    let leaf = rgb(0x4f7f2e);
    let mut m = MeshData::frustum(4, 2.6, 0.0, 2.2, leaf).translated(Vec3::Y * 4.4);
    m.append(&MeshData::frustum(4, 2.6, 0.0, 2.2, leaf).scaled(Vec3::new(1.0, -1.0, 1.0)).translated(Vec3::Y * 4.4));
    m.append(&MeshData::frustum(3, 0.35, 0.3, 3.0, rgb(0x6b4528)));
    m.without_bottoms()
}

/// A distant pine: a short trunk and three tiers of boughs, about 40 triangles.
pub fn pine_low() -> MeshData {
    let leaf = rgb(0x2f5d3a) * 1.1;
    let mut m = MeshData::frustum(4, 0.24, 0.16, 2.0, rgb(0x5a3e2a));
    for (y, r, h, shade) in [(1.1, 2.3, 3.0, 0.92), (2.9, 1.75, 2.8, 1.0), (4.7, 1.15, 3.2, 1.08)] {
        m.append(&MeshData::frustum(6, r, 0.0, h, leaf * shade).translated(Vec3::Y * y));
    }
    m.without_bottoms()
}

/// A distant broadleaf: a trunk and a crown of three leafy lumps, about 60 triangles.
pub fn oak_low() -> MeshData {
    let leaf = rgb(0x4f7f2e);
    let mut m = MeshData::frustum(5, 0.35, 0.25, 3.4, rgb(0x6b4528));
    for (at, r, shade) in [(Vec3::new(0.0, 4.5, 0.0), 2.5, 1.0), (Vec3::new(1.2, 5.3, 0.5), 1.6, 1.1), (Vec3::new(-1.1, 4.9, -0.7), 1.7, 0.9)] {
        let up = MeshData::frustum(6, r, 0.0, r * 0.85, leaf * shade);
        let down = MeshData::frustum(6, r, 0.0, r * 0.6, leaf * shade * 0.8).scaled(Vec3::new(1.0, -1.0, 1.0));
        m.append(&up.translated(at));
        m.append(&down.translated(at));
    }
    m
}

/// Hinge at the origin, the board extends along +x.
fn door() -> MeshData {
    let (w, h) = (worldgen::blueprint::DOOR_WIDTH, worldgen::blueprint::DOOR_HEIGHT);
    let wood = rgb(0x6e4a2c);
    let mut m = MeshData::default();
    let planks = 4;
    for k in 0..planks {
        let pw = w / planks as f32;
        let shade = [1.0, 0.92, 1.05, 0.96][k];
        m.append(&MeshData::cuboid(Vec3::new(pw / 2.0 - 0.005, h / 2.0, 0.04), wood * shade).translated(Vec3::new(pw * (k as f32 + 0.5), h / 2.0, 0.0)));
    }
    for y in [0.4, h - 0.4] {
        m.append(&MeshData::cuboid(Vec3::new(w / 2.0 - 0.05, 0.08, 0.06), rgb(0x4a3020)).translated(Vec3::new(w / 2.0, y, 0.0)));
    }
    for z in [0.07f32, -0.07] {
        m.append(&MeshData::cuboid(Vec3::new(0.03, 0.08, 0.03), rgb(0x3c3c40)).translated(Vec3::new(w - 0.15, 1.05, z)));
    }
    m
}

fn cube_at(m: &mut MeshData, center: Vec3, half: Vec3, color: Vec3) {
    m.append(&MeshData::cuboid(half, color).translated(center));
}

/// Faces +z.
fn wolf() -> MeshData {
    let fur = rgb(0x6e6860);
    let dark = rgb(0x4a4540);
    let light = rgb(0x9a948a);
    let mut m = MeshData::default();
    cube_at(&mut m, Vec3::new(0.0, 0.68, 0.0), Vec3::new(0.24, 0.22, 0.62), fur);
    cube_at(&mut m, Vec3::new(0.0, 0.86, -0.05), Vec3::new(0.2, 0.06, 0.55), dark);
    cube_at(&mut m, Vec3::new(0.0, 0.62, 0.45), Vec3::new(0.27, 0.27, 0.22), fur);
    cube_at(&mut m, Vec3::new(0.0, 0.86, 0.78), Vec3::new(0.16, 0.15, 0.17), fur);
    cube_at(&mut m, Vec3::new(0.0, 0.8, 1.02), Vec3::new(0.08, 0.07, 0.12), light);
    cube_at(&mut m, Vec3::new(0.0, 0.84, 1.14), Vec3::new(0.035, 0.03, 0.02), rgb(0x1a1a1a));
    for x in [-0.1f32, 0.1] {
        cube_at(&mut m, Vec3::new(x, 1.06, 0.72), Vec3::new(0.04, 0.07, 0.03), dark);
        cube_at(&mut m, Vec3::new(x, 0.92, 0.94), Vec3::new(0.025, 0.02, 0.01), rgb(0xd8c040));
    }
    for (x, z) in [(-0.15f32, 0.42f32), (0.15, 0.42), (-0.15, -0.45), (0.15, -0.45)] {
        cube_at(&mut m, Vec3::new(x, 0.25, z), Vec3::new(0.06, 0.25, 0.07), dark);
    }
    m.append_transformed(&MeshData::cuboid(Vec3::new(0.06, 0.06, 0.3), fur), engine::glam::Quat::from_rotation_x(0.6), 1.0, Vec3::new(0.0, 0.66, -0.78), Vec3::ONE);
    m
}

fn dummy() -> MeshData {
    let wood = rgb(0x6e4a2c);
    let straw = rgb(0xc8a85a);
    let mut m = MeshData::default();
    cube_at(&mut m, Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.06, 1.0, 0.06), wood);
    cube_at(&mut m, Vec3::new(0.0, 0.04, 0.0), Vec3::new(0.4, 0.04, 0.08), wood);
    cube_at(&mut m, Vec3::new(0.0, 0.04, 0.0), Vec3::new(0.08, 0.04, 0.4), wood);
    cube_at(&mut m, Vec3::new(0.0, 1.15, 0.0), Vec3::new(0.28, 0.38, 0.16), straw);
    cube_at(&mut m, Vec3::new(0.0, 1.45, 0.0), Vec3::new(0.7, 0.05, 0.05), wood);
    cube_at(&mut m, Vec3::new(0.0, 1.75, 0.0), Vec3::new(0.16, 0.18, 0.15), rgb(0xd8c8a0));
    for y in [0.95f32, 1.3] {
        cube_at(&mut m, Vec3::new(0.0, y, 0.0), Vec3::new(0.3, 0.025, 0.18), rgb(0x6a5030));
    }
    m
}

/// Points along +z.
fn arrow() -> MeshData {
    let mut m = MeshData::default();
    cube_at(&mut m, Vec3::new(0.0, 0.0, -0.05), Vec3::new(0.012, 0.012, 0.38), rgb(0x8a6a40));
    cube_at(&mut m, Vec3::new(0.0, 0.0, 0.36), Vec3::new(0.03, 0.012, 0.05), rgb(0x9aa0a8));
    for rot in [0.0f32, std::f32::consts::FRAC_PI_2] {
        m.append_transformed(&MeshData::cuboid(Vec3::new(0.035, 0.002, 0.06), rgb(0xe8e0d0)), engine::glam::Quat::from_rotation_z(rot), 1.0, Vec3::new(0.0, 0.0, -0.38), Vec3::ONE);
    }
    m
}
