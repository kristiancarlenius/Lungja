use bytemuck::{Pod, Zeroable};
use glam::{Quat, Vec3};

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    /// 1 for outdoor surfaces, 0 for interiors (less sky light, lit by indoor lamps), 2 for unlit glowing surfaces,
    /// below zero for underground surfaces that get no sun.
    pub light: f32,
    /// Surface material for procedural detail in the shader, see `material`.
    pub material: f32,
    /// Ground marks (roads, paths) painted over this surface, for terrain: the frames of the two nearest marks
    /// (`worldgen::marks::GroundMark::frame`), zero for none.
    pub mark: [f32; 4],
    pub mark2: [f32; 4],
}

/// Surface materials. The shader paints detail (bricks, grain, strata, ...) from these, so meshes stay simple.
/// Add `MOSS` or `SNOW` to any of them to grow moss or lay snow on the upward facing parts.
pub mod material {
    pub const PLAIN: f32 = 0.0;
    pub const GRASS: f32 = 1.0;
    pub const DIRT: f32 = 2.0;
    pub const SAND: f32 = 3.0;
    pub const SNOW_GROUND: f32 = 4.0;
    pub const SWAMP: f32 = 5.0;
    pub const ROCK: f32 = 6.0;
    pub const BRICKS: f32 = 7.0;
    pub const STONE_WALL: f32 = 8.0;
    pub const WOOD: f32 = 9.0;
    pub const THATCH: f32 = 10.0;
    pub const SLATE: f32 = 11.0;
    pub const CLOTH: f32 = 12.0;
    pub const METAL: f32 = 13.0;
    pub const GLASS: f32 = 14.0;
    pub const BARK: f32 = 15.0;
    pub const LEAVES: f32 = 16.0;
    pub const MOSS_GROUND: f32 = 17.0;
    pub const PLASTER: f32 = 18.0;
    pub const COBBLE: f32 = 19.0;
    /// Dwarven stonework.
    pub const CARVED: f32 = 20.0;
    /// Molten rock: glows and moves on its own.
    pub const LAVA: f32 = 21.0;
    /// White polished stone with grey veins.
    pub const MARBLE: f32 = 22.0;
    /// Stretched skins sewn together.
    pub const HIDE: f32 = 23.0;
    /// Rough round logs with the bark on, furrowed along their length.
    pub const LOGS: f32 = 24.0;
    /// Tin and iron eaten by rust.
    pub const RUST: f32 = 25.0;
    /// Bends in the wind (grass blades): `mark[0]` is how far it moves, 0 at the root.
    pub const SWAY: f32 = 26.0;
    /// A flame: licks and flickers. `mark` is (how far up the flame, a phase 0 to 1, the flame's height in meters).
    pub const FLAME: f32 = 27.0;
    /// Fur and hair.
    pub const FUR: f32 = 28.0;
    /// Bone, teeth, horn and tusk.
    pub const BONE: f32 = 29.0;
    /// Fired clay: pots, jugs, plates.
    pub const CERAMIC: f32 = 30.0;
    pub const SKIN: f32 = 31.0;
    /// Overlay: moss on top of the base material.
    pub const MOSS: f32 = 32.0;
    /// Overlay: snow on top of the base material.
    pub const SNOW: f32 = 64.0;
}

/// A vertex of a skinned mesh: a `Vertex` moved by up to four joints.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SkinVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
    pub light: f32,
    pub material: f32,
    /// Indices into the joint palette passed with each draw.
    pub joints: [f32; 4],
    pub weights: [f32; 4],
    /// Texture coordinates and 1 + the texture layer to read the color from (see
    /// `Renderer::append_texture_layers`); 0 for none, when the material's photos are used instead.
    pub uv: [f32; 3],
}

/// A flat shaded mesh bound to a skeleton (see `Renderer::draw_skinned`).
#[derive(Default, Clone)]
pub struct SkinnedMeshData {
    pub vertices: Vec<SkinVertex>,
    pub indices: Vec<u32>,
}

/// Flat shaded mesh data: every triangle gets its own vertices and face normal.
#[derive(Default, Clone)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl MeshData {
    pub fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, color: Vec3) {
        let n = (b - a).cross(c - a).normalize_or_zero();
        let base = self.vertices.len() as u32;
        for p in [a, b, c] {
            self.vertices.push(Vertex { pos: p.into(), normal: n.into(), color: color.into(), light: 1.0, material: 0.0, mark: [0.0; 4], mark2: [0.0; 4] });
        }
        self.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    pub fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, color: Vec3) {
        self.tri(a, b, c, color);
        self.tri(a, c, d, color);
    }

    pub fn append(&mut self, other: &MeshData) {
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(&other.vertices);
        self.indices.extend(other.indices.iter().map(|i| i + base));
    }

    /// Appends another mesh rotated, uniformly scaled and moved, with a color multiplier.
    pub fn append_transformed(&mut self, other: &MeshData, rot: Quat, scale: f32, offset: Vec3, tint: Vec3) {
        let base = self.vertices.len() as u32;
        self.vertices.extend(other.vertices.iter().map(|v| Vertex {
            pos: (rot * Vec3::from(v.pos) * scale + offset).into(),
            normal: (rot * Vec3::from(v.normal)).into(),
            color: (Vec3::from(v.color) * tint).into(),
            light: v.light,
            material: v.material,
            mark: v.mark,
            mark2: v.mark2,
        }));
        self.indices.extend(other.indices.iter().map(|i| i + base));
    }

    /// Drops faces pointing straight down, such as the hidden bottoms of trunks and cones.
    pub fn without_bottoms(self) -> Self {
        let mut out = Self::default();
        for tri in self.indices.chunks(3) {
            let v = &self.vertices[tri[0] as usize];
            if v.normal[1] > -0.99 {
                let base = out.vertices.len() as u32;
                out.vertices.extend(tri.iter().map(|&i| self.vertices[i as usize]));
                out.indices.extend_from_slice(&[base, base + 1, base + 2]);
            }
        }
        out
    }

    /// Sets the surface material of every vertex.
    pub fn with_material(mut self, material: f32) -> Self {
        for v in &mut self.vertices {
            v.material = material;
        }
        self
    }

    /// Sets the material of the vertices added since `from` (a vertex count taken before adding them).
    pub fn set_material_from(&mut self, from: usize, material: f32) {
        for v in &mut self.vertices[from..] {
            v.material = material;
        }
    }

    /// Adds an overlay (`material::MOSS` or `material::SNOW`) to every vertex.
    pub fn with_overlay(mut self, overlay: f32) -> Self {
        for v in &mut self.vertices {
            v.material += overlay;
        }
        self
    }

    /// `count` raindrops or snowflakes for `Renderer::draw_precipitation`: each a quad whose `pos` is its place in a
    /// unit box, `normal` the corner, `color.x` a random number. The shader moves and faces them.
    pub fn precipitation(count: usize, seed: u64) -> Self {
        let mut m = Self::default();
        let mut s = seed | 1;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 11) as f32 / (1u64 << 53) as f32
        };
        for _ in 0..count {
            let p = [next(), next(), next()];
            let r = next();
            let base = m.vertices.len() as u32;
            for (cx, cy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                m.vertices.push(Vertex { pos: p, normal: [cx, cy, 0.0], color: [r, 0.0, 0.0], light: 1.0, material: 0.0, mark: [0.0; 4], mark2: [0.0; 4] });
            }
            m.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        m
    }

    /// Marks every vertex as self lit, for flames and magic.
    pub fn glowing(mut self) -> Self {
        for v in &mut self.vertices {
            v.light = 2.0;
        }
        self
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn translated(mut self, offset: Vec3) -> Self {
        for v in &mut self.vertices {
            v.pos = (Vec3::from(v.pos) + offset).into();
        }
        self
    }

    /// Non-uniform scale; face normals are recomputed.
    pub fn scaled(mut self, s: Vec3) -> Self {
        let mirrored = s.x * s.y * s.z < 0.0;
        for tri in self.vertices.chunks_mut(3) {
            if mirrored {
                tri.swap(1, 2);
            }
            let p: Vec<Vec3> = tri.iter().map(|v| Vec3::from(v.pos) * s).collect();
            let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
            for (v, p) in tri.iter_mut().zip(p) {
                v.pos = p.into();
                v.normal = n.into();
            }
        }
        self
    }

    pub fn cuboid(half: Vec3, color: Vec3) -> Self {
        let mut m = Self::default();
        let p = |x: f32, y: f32, z: f32| Vec3::new(x * half.x, y * half.y, z * half.z);
        m.quad(p(-1., -1., 1.), p(1., -1., 1.), p(1., 1., 1.), p(-1., 1., 1.), color);
        m.quad(p(1., -1., -1.), p(-1., -1., -1.), p(-1., 1., -1.), p(1., 1., -1.), color);
        m.quad(p(1., -1., 1.), p(1., -1., -1.), p(1., 1., -1.), p(1., 1., 1.), color);
        m.quad(p(-1., -1., -1.), p(-1., -1., 1.), p(-1., 1., 1.), p(-1., 1., -1.), color);
        m.quad(p(-1., 1., 1.), p(1., 1., 1.), p(1., 1., -1.), p(-1., 1., -1.), color);
        m.quad(p(-1., -1., -1.), p(1., -1., -1.), p(1., -1., 1.), p(-1., -1., 1.), color);
        m
    }

    /// Cone or truncated cone along +Y, base at y = 0.
    pub fn frustum(segments: u32, r_bottom: f32, r_top: f32, height: f32, color: Vec3) -> Self {
        let mut m = Self::default();
        let ring = |i: u32, r: f32, y: f32| {
            let a = i as f32 / segments as f32 * std::f32::consts::TAU;
            Vec3::new(a.cos() * r, y, -a.sin() * r)
        };
        let top = Vec3::Y * height;
        for i in 0..segments {
            let (b0, b1) = (ring(i, r_bottom, 0.0), ring(i + 1, r_bottom, 0.0));
            if r_top > 0.0 {
                let (t0, t1) = (ring(i, r_top, height), ring(i + 1, r_top, height));
                m.quad(b0, b1, t1, t0, color);
                m.tri(top, t0, t1, color);
            } else {
                m.tri(b0, b1, top, color);
            }
            m.tri(Vec3::ZERO, b1, b0, color);
        }
        m
    }

    pub fn icosphere(radius: f32, color: Vec3) -> Self {
        let t = (1.0 + 5f32.sqrt()) / 2.0;
        let v: Vec<Vec3> = [
            (-1., t, 0.), (1., t, 0.), (-1., -t, 0.), (1., -t, 0.),
            (0., -1., t), (0., 1., t), (0., -1., -t), (0., 1., -t),
            (t, 0., -1.), (t, 0., 1.), (-t, 0., -1.), (-t, 0., 1.),
        ]
        .iter()
        .map(|&(x, y, z)| Vec3::new(x, y, z).normalize() * radius)
        .collect();
        const F: [[usize; 3]; 20] = [
            [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11],
            [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
            [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9],
            [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
        ];
        let mut m = Self::default();
        for f in F {
            m.tri(v[f[0]], v[f[1]], v[f[2]], color);
        }
        m
    }
}
