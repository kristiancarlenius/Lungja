use std::collections::HashMap;

use engine::glam::Vec3;
use engine::mesh::MeshData;
use engine::render::{MeshId, Renderer};
use net::{EntityKind, PropKind};

/// sRGB hex to linear color.
pub fn rgb(hex: u32) -> Vec3 {
    let c = |s: u32| ((hex >> s) & 0xff) as f32 / 255.0;
    Vec3::new(c(16), c(8), c(0)).powf(2.2)
}

pub struct Meshes {
    pub ground: MeshId,
    by_kind: HashMap<EntityKind, MeshId>,
}

impl Meshes {
    pub fn load(r: &mut Renderer) -> Self {
        let mut by_kind = HashMap::new();
        let mut add = |k: EntityKind, m: MeshData| {
            by_kind.insert(k, r.upload_mesh(&m));
        };
        add(EntityKind::Player, player());
        add(EntityKind::Prop(PropKind::Crate), crate_box());
        add(EntityKind::Prop(PropKind::Pillar), pillar());
        add(EntityKind::Prop(PropKind::Pine), pine());
        add(EntityKind::Prop(PropKind::Oak), oak());
        add(EntityKind::Prop(PropKind::Rock), rock());
        add(EntityKind::Prop(PropKind::Orb), MeshData::icosphere(0.8, rgb(0x7fe3ff)));
        let ground = r.upload_mesh(&ground(1200.0, 24.0));
        Self { ground, by_kind }
    }

    pub fn get(&self, kind: EntityKind) -> Option<MeshId> {
        self.by_kind.get(&kind).copied()
    }
}

fn hash2(x: i32, z: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (z as u32).wrapping_mul(0xd816_3841);
    h = (h ^ (h >> 13)).wrapping_mul(0x5bd1_e995);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

fn ground(size: f32, cell: f32) -> MeshData {
    let mut m = MeshData::default();
    let n = (size / cell) as i32;
    let half = n / 2;
    let a = rgb(0x6c9a3f);
    let b = rgb(0x5a8a35);
    for z in -half..half {
        for x in -half..half {
            let p = |dx: i32, dz: i32| Vec3::new((x + dx) as f32 * cell, 0.0, (z + dz) as f32 * cell);
            let c1 = a.lerp(b, hash2(x, z));
            let c2 = a.lerp(b, hash2(x + 7919, z - 104_729));
            m.tri(p(0, 1), p(1, 1), p(1, 0), c1);
            m.tri(p(0, 1), p(1, 0), p(0, 0), c2);
        }
    }
    m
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

fn pine() -> MeshData {
    let mut m = MeshData::frustum(5, 0.3, 0.2, 2.0, rgb(0x5b3a22));
    let green = rgb(0x2f5d3a);
    m.append(&MeshData::frustum(7, 2.4, 0.0, 3.6, green).translated(Vec3::Y * 1.6));
    m.append(&MeshData::frustum(7, 1.9, 0.0, 3.2, green * 1.1).translated(Vec3::Y * 3.4));
    m.append(&MeshData::frustum(7, 1.3, 0.0, 2.8, green * 1.2).translated(Vec3::Y * 5.2));
    m
}

fn oak() -> MeshData {
    let mut m = MeshData::frustum(6, 0.4, 0.3, 3.2, rgb(0x6b4528));
    let leaf = rgb(0x4f7f2e);
    m.append(&MeshData::icosphere(2.6, leaf).scaled(Vec3::new(1.0, 0.8, 1.0)).translated(Vec3::Y * 4.6));
    m.append(&MeshData::icosphere(1.6, leaf * 1.15).translated(Vec3::new(1.5, 5.4, 0.6)));
    m
}

fn rock() -> MeshData {
    MeshData::icosphere(1.0, rgb(0x8a8680)).scaled(Vec3::new(1.6, 0.9, 1.2)).translated(Vec3::Y * 0.3)
}

fn player() -> MeshData {
    let mut m = MeshData::frustum(8, 0.35, 0.3, 1.45, rgb(0x3c5a9a));
    m.append(&MeshData::icosphere(0.22, rgb(0xe0b48c)).translated(Vec3::Y * 1.65));
    m
}
