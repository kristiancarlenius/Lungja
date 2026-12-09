use glam::{Quat, Vec2, Vec3};

use crate::rng::Rng;
use crate::settlement::{Building, BuildingKind, HouseStyle, PropKind, Structure, StructureKind};

#[derive(Debug, Clone, Copy)]
pub enum Shape {
    Box(Vec3),
    /// Triangle in local XY (base on y = 0 from -half_w to half_w, apex at height), extruded along z.
    Gable { half_w: f32, height: f32, half_t: f32 },
    /// An upright prism with `sides` faces (a round tower), centered on its position.
    Prism { sides: u8, radius: f32, half_h: f32 },
    /// A cone standing on its position (a tower roof).
    Cone { sides: u8, radius: f32, height: f32 },
    /// A hipped roof standing on its position: an edge `thick` high around a rectangle, then four slopes up to a
    /// ridge along x (a pyramid when the rectangle is square). The bottom is flat, a ceiling from inside.
    Hip { half_len: f32, half_span: f32, rise: f32, thick: f32 },
}

impl Shape {
    /// The box used for collision if the part is solid.
    pub fn collision_half(&self) -> Option<Vec3> {
        match *self {
            Shape::Box(half) => Some(half),
            Shape::Prism { radius, half_h, .. } => Some(Vec3::new(radius * 0.92, half_h, radius * 0.92)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
    Structure,
    Roof,
    Furniture,
    Exterior,
    /// Light sources such as flames and lantern glass: drawn unlit and bright.
    Glow,
    /// Underground: no sun or sky light at all.
    Cave,
    /// Only collides, never drawn: a fence of stakes or rails that should stay see-through.
    Collider,
}

#[derive(Debug, Clone)]
pub struct Part {
    pub shape: Shape,
    pub pos: Vec3,
    pub rot: Quat,
    pub color: u32,
    pub solid: bool,
    pub kind: PartKind,
    /// Drawn as this prop instead of the shape; the shape is still used for collision.
    pub prop: Option<PropShape>,
}

/// Furniture and fittings drawn from the game's prop library. They stand on the bottom of their part's box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PropShape {
    Table { hx: f32, hz: f32 },
    /// Head towards -z (or -x when turned).
    Bed { blanket: u32 },
    Barrel,
    Carpet { hx: f32, hz: f32, colors: [u32; 3], print: CarpetPrint },
    /// Mounted on a wall facing +z.
    Torch,
    /// A plank crate, 0.7 m on a side.
    Crate,
    /// An anvil on a stump, its horn along x.
    Anvil,
    /// A market stall facing +z: counter, goods (0 produce, 1 bread, 2 cloth, 3 pottery) and a striped awning.
    Stall { cloth: u32, goods: u8 },
    /// A barrel on its side in a cradle, the tap facing +z.
    Keg,
    Sack,
    /// A mine cart full of ore, on rails along z.
    OreCart,
    OrePile,
    Grindstone,
    /// A lantern; its top is 0.45 m above the floor of its box.
    Lantern,
    Rock { size: f32 },
    LogPile,
    /// A carved stone dwarf with a war hammer, `height` tall with its plinth, facing +z.
    Statue { height: f32 },
    Brazier,
    /// A fire bowl hanging from chains that reach `chain` meters up.
    HangingBrazier { chain: f32 },
    Throne,
    ArmorStand,
    /// Against a wall at -z.
    WeaponRack,
    /// Glowing crystals in this color.
    Crystal { color: u32 },
    /// One of the giant trees of an elven city: pale bark, buttress roots, a high golden-green crown.
    GreatTree { height: f32, trunk: f32 },
    /// A slender curved lamp post with a hanging glow.
    ElvenLamp,
    /// A winged Seraph in white stone, arms raised, `height` tall with its plinth.
    SeraphStatue { height: f32 },
    /// A patch of flowers and small bushes.
    Flowers,
    /// An archery target on a stand, facing +z.
    Target,
    /// A tall carved seat with a leaf-shaped back, facing +z.
    ElvenSeat,
    /// A carved and painted orc totem pole with horns and a skull on top, about 5.5 m.
    OrcTotem,
    /// A sharpened stake `height` tall with a skull on its point.
    SkullPike { height: f32 },
    /// The warchief's seat: logs and furs under a back of bones and tusks, facing +z.
    BoneThrone,
    /// A frame of poles with hides stretched to dry, along x.
    HideRack,
    /// Sharpened stakes crossed through a log, along x.
    SpikeBarricade,
    /// A cage of lashed poles.
    Cage,
    /// A great hide drum on a log stand, with beaters.
    WarDrum,
    /// Gnawed bones, a rib cage and a skull or two.
    BonePile,
    /// A tall pole with a crossbar and a ragged painted banner in this color, a skull on top.
    WarBanner { color: u32 },
    /// Two giant curved tusks rising from either side of a way along z, meeting overhead, `span` apart.
    TuskArch { span: f32 },
    /// A great fire of stacked logs in a ring of stones.
    Bonfire,
    /// A beast roasting on a spit over a small fire, the spit along x.
    RoastSpit,
    /// An iron fire basket on a log tripod.
    FireBasket,
    /// A long fire trench lined with stones, `length` along z.
    FirePit { length: f32 },
    /// A heap of furs on straw to sleep on, along z.
    FurBed,
    /// A dugout canoe along z with a paddle in it, floating at y = 0.
    Canoe,
    /// Poles and lines hung with drying fish, along x.
    FishRack,
    /// A heap of scrap: wheels, pots, broken shields, planks and rusty metal.
    ScrapHeap,
    /// A great iron pot bubbling green on a fire.
    Cauldron,
    /// A patch of glowing mushrooms in this color.
    GlowShrooms { color: u32 },
    /// A crooked tin lantern glowing this color, its top at 0.5 m.
    GoblinLantern { color: u32 },
    /// A pole stacked with pots, skulls, a rusty helmet and rags.
    JunkTotem,
    /// A sprung iron trap with jagged jaws.
    BearTrap,
    /// A leaning post with an arm and an iron cage hanging from it, facing +z.
    Gibbet,
    /// A clump of reeds and cattails.
    Reeds,
    /// Coins, goblets, a chest and stolen odds and ends heaped up.
    LootPile,
    /// The boss's seat: a barrel cut down, a cart wheel for a back, shields and pots, facing +z.
    JunkThrone,
}

/// What is woven into a carpet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CarpetPrint {
    Plain,
    Stripes,
    Diamonds,
    Medallion,
    Checker,
}

impl CarpetPrint {
    pub const ALL: [CarpetPrint; 5] = [CarpetPrint::Plain, CarpetPrint::Stripes, CarpetPrint::Diamonds, CarpetPrint::Medallion, CarpetPrint::Checker];
}

/// Carpet color sets that look woven: field, border, accent.
pub const CARPET_COLORS: [[u32; 3]; 6] = [
    [0x8a2a24, 0xd8b060, 0x1e3050],
    [0x1e3a5a, 0xc8b490, 0x8a2a24],
    [0x3a5a2a, 0xd8c890, 0x6a2a3a],
    [0x5a3a6a, 0xe0c070, 0x203040],
    [0xb07a3a, 0x3a2418, 0xe8dcc0],
    [0x2a2a30, 0xa83a2a, 0xd8c890],
];

/// What a part is made of, for the shader's surface detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surface {
    Plain,
    Plaster,
    Wood,
    Stone,
    Bricks,
    Thatch,
    Tiles,
    Metal,
    Glass,
    Cobble,
    Cloth,
    /// Dwarven stonework: big ashlar with carved bands on walls, inlaid tiles on floors.
    Carved,
    /// Molten rock, glowing and slowly moving.
    Lava,
    Rock,
    Marble,
    Leaves,
    /// Stretched hides sewn together.
    Hide,
    /// Rough round logs with the bark on.
    Logs,
    Dirt,
    Sand,
    /// Rusty tin.
    Rust,
}

impl Part {
    pub fn surface(&self) -> Surface {
        match (self.kind, self.color) {
            (PartKind::Glow, _) => Surface::Plain,
            (PartKind::Roof, THATCH) => Surface::Thatch,
            (PartKind::Roof, crate::grove::LEAF_ROOF | crate::grove::GOLD_ROOF) => Surface::Leaves,
            (_, crate::warcamp::HIDE | crate::warcamp::HIDE_DARK) => Surface::Hide,
            (PartKind::Roof, crate::cove::REED) => Surface::Thatch,
            (_, crate::cove::TIN) => Surface::Rust,
            (_, crate::cove::PLANK | crate::cove::PLANK_DARK | crate::cove::PLANK_GREY) => Surface::Wood,
            (_, crate::cove::MUD) => Surface::Dirt,
            (_, 0x6a7a3a | 0x8a6a2a | 0x6a3a5a) => Surface::Cloth,
            (PartKind::Roof, _) => Surface::Tiles,
            (_, PLASTER | 0xefe6d2 | 0xd9c49a | 0xe0c8b8 | 0xd8d2bc) => Surface::Plaster,
            (_, TIMBER | PLANKS | DARK_WOOD | BOARDS | 0x7a5230) => Surface::Wood,
            (_, COBBLE) => Surface::Cobble,
            (_, DWARF_STONE | DWARF_FLOOR | DWARF_DARK) => Surface::Carved,
            (_, LAVA) => Surface::Lava,
            (_, MINE_ROCK) => Surface::Rock,
            (_, GOLD | crate::grove::SILVER) => Surface::Metal,
            (_, crate::grove::MARBLE) => Surface::Marble,
            (_, crate::grove::ELF_WOOD | crate::grove::ELF_DARK) => Surface::Wood,
            (_, crate::warcamp::LOG | crate::warcamp::LOG_DARK) => Surface::Logs,
            (_, crate::warcamp::EARTH) => Surface::Dirt,
            (_, crate::warcamp::SAND) => Surface::Sand,
            (_, crate::warcamp::WAR_RED) => Surface::Cloth,
            (_, BANNER_RED | BANNER_BLUE | BANNER_GREEN) => Surface::Cloth,
            (_, STONE | STONE_WALL | 0x55504a) => Surface::Stone,
            (_, BRICK) => Surface::Bricks,
            (_, THATCH) => Surface::Thatch,
            (_, SLATE) => Surface::Tiles,
            (_, IRON) => Surface::Metal,
            (_, GLASS) => Surface::Glass,
            _ => Surface::Plain,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DoorSlot {
    pub hinge: Vec3,
    pub yaw: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone)]
pub struct LightSpot {
    pub pos: Vec3,
    pub color: [f32; 3],
    pub radius: f32,
    pub indoor: bool,
    pub flicker: bool,
}

/// Gable roof description in the building's local frame, used for collision.
#[derive(Debug, Clone, Copy)]
pub struct RoofSpec {
    pub ridge_x: bool,
    pub half_len: f32,
    pub half_span: f32,
    pub eave: f32,
    pub rise: f32,
    pub overhang: f32,
    pub thickness: f32,
    /// Sloped at the ends too, rather than gabled.
    pub hip: bool,
}

impl RoofSpec {
    /// Height of the roof's underside above a local point, if the point is under the roof.
    pub fn underside(&self, x: f32, z: f32) -> Option<f32> {
        let (l, s) = if self.ridge_x { (x, z) } else { (z, x) };
        if l.abs() > self.half_len + self.overhang || s.abs() > self.half_span + self.overhang {
            return None;
        }
        let mut t = 1.0 - s.abs() / self.half_span;
        if self.hip {
            t = t.min((self.half_len - l.abs()) / self.half_span);
        }
        Some(self.eave + self.rise * t)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Blueprint {
    pub parts: Vec<Part>,
    pub doors: Vec<DoorSlot>,
    pub lights: Vec<LightSpot>,
    pub half: Vec2,
    pub wall_top: f32,
    pub roofs: Vec<RoofSpec>,
}

const T: f32 = 0.3;
const PLASTER: u32 = 0xe6dcc3;
pub(crate) const TIMBER: u32 = 0x4a3020;
pub(crate) const STONE: u32 = 0x8e8a82;
pub(crate) const STONE_WALL: u32 = 0xa39d90;
pub(crate) const PLANKS: u32 = 0x8a6440;
pub(crate) const DARK_WOOD: u32 = 0x5e4028;
pub(crate) const IRON: u32 = 0x3c3c40;
const THATCH: u32 = 0xb0955a;
pub(crate) const BRICK: u32 = 0xa0523c;
pub(crate) const GLASS: u32 = 0x8fb4c8;
/// Vertical boards on a longhouse.
const BOARDS: u32 = 0x6a4c30;
/// Wooden roof shingles.
const SHINGLES: u32 = 0x5a4636;
const COBBLE: u32 = 0x8a8276;
pub(crate) const BANNER_RED: u32 = 0x8a2a24;
pub(crate) const BANNER_BLUE: u32 = 0x1e3a6a;
pub(crate) const BANNER_GREEN: u32 = 0x2e5a2a;
pub(crate) const GOLD: u32 = 0xc8a040;
pub(crate) const DWARF_STONE: u32 = 0x8d867c;
pub(crate) const DWARF_FLOOR: u32 = 0x77706a;
pub(crate) const DWARF_DARK: u32 = 0x5e5a55;
pub(crate) const LAVA: u32 = 0xff5a10;
pub(crate) const MINE_ROCK: u32 = 0x5a524a;

pub const DOOR_WIDTH: f32 = 1.3;
pub const DOOR_HEIGHT: f32 = 2.6;
pub const DOOR_OPEN_ANGLE: f32 = 1.75;

impl Blueprint {
    pub(crate) fn add(&mut self, shape: Shape, pos: Vec3, rot: Quat, color: u32, solid: bool, kind: PartKind) {
        self.parts.push(Part { shape, pos, rot, color, solid, kind, prop: None });
    }

    /// A prop standing on the floor at `floor`, with a box of `half` around it for collision.
    pub(crate) fn prop(&mut self, floor: Vec3, half: Vec3, yaw: f32, prop: PropShape, solid: bool) {
        self.parts.push(Part { shape: Shape::Box(half), pos: floor + Vec3::Y * half.y, rot: Quat::from_rotation_y(yaw), color: 0, solid, kind: PartKind::Furniture, prop: Some(prop) });
    }

    pub(crate) fn cube(&mut self, a: Vec3, b: Vec3, color: u32, solid: bool, kind: PartKind) {
        let (min, max) = (a.min(b), a.max(b));
        let half = (max - min) / 2.0;
        self.add(Shape::Box(half), min + half, Quat::IDENTITY, color, solid, kind);
    }

    pub(crate) fn rotated(&mut self, center: Vec3, half: Vec3, yaw: f32, color: u32, solid: bool, kind: PartKind) {
        self.add(Shape::Box(half), center, Quat::from_rotation_y(yaw), color, solid, kind);
    }

    pub(crate) fn furniture(&mut self, center: Vec3, half: Vec3, color: u32) {
        self.cube(center - half, center + half, color, true, PartKind::Furniture);
    }

    pub(crate) fn deco(&mut self, center: Vec3, half: Vec3, color: u32) {
        self.cube(center - half, center + half, color, false, PartKind::Furniture);
    }

    pub(crate) fn glow(&mut self, center: Vec3, half: Vec3, color: u32) {
        self.cube(center - half, center + half, color, false, PartKind::Glow);
    }

    pub(crate) fn light(&mut self, pos: Vec3, color: [f32; 3], radius: f32, indoor: bool, flicker: bool) {
        self.lights.push(LightSpot { pos, color, radius, indoor, flicker });
    }
}

struct Opening {
    center: f32,
    width: f32,
    bottom: f32,
    top: f32,
}

/// A straight wall along x (if `along_x`) or z at the fixed coordinate. Opening heights are relative to `y0`.
struct WallSpec {
    along_x: bool,
    fixed: f32,
    span: (f32, f32),
    y0: f32,
    height: f32,
    color: u32,
    outward: f32,
}

impl WallSpec {
    fn at(&self, along: f32, y: f32, out: f32) -> Vec3 {
        let f = self.fixed + self.outward * out;
        if self.along_x { Vec3::new(along, y, f) } else { Vec3::new(f, y, along) }
    }

    fn half(&self, along: f32, y: f32, thick: f32) -> Vec3 {
        if self.along_x { Vec3::new(along, y, thick) } else { Vec3::new(thick, y, along) }
    }
}

fn wall(bp: &mut Blueprint, w: &WallSpec, openings: &[Opening]) {
    let mut piece = |lo: f32, hi: f32, y0: f32, y1: f32| {
        if hi - lo < 0.01 || y1 - y0 < 0.01 {
            return;
        }
        let c = w.at((lo + hi) / 2.0, w.y0 + (y0 + y1) / 2.0, 0.0);
        let h = w.half((hi - lo) / 2.0, (y1 - y0) / 2.0, T / 2.0);
        bp.cube(c - h, c + h, w.color, true, PartKind::Structure);
    };
    let mut cursor = w.span.0;
    let mut ops: Vec<&Opening> = openings.iter().collect();
    ops.sort_by(|x, y| x.center.total_cmp(&y.center));
    for o in ops {
        let (l, r) = (o.center - o.width / 2.0, o.center + o.width / 2.0);
        piece(cursor, l, 0.0, w.height);
        piece(l, r, 0.0, o.bottom);
        piece(l, r, o.top, w.height);
        cursor = r;
    }
    piece(cursor, w.span.1, 0.0, w.height);
}

fn window_frames(bp: &mut Blueprint, w: &WallSpec, openings: &[Opening], shutter: u32) {
    let out = T / 2.0 + 0.05;
    for o in openings.iter().filter(|o| o.bottom > 0.1) {
        let c = w.at(o.center, w.y0 + o.bottom - 0.06, out);
        let h = w.half(o.width / 2.0 + 0.12, 0.06, 0.1);
        bp.cube(c - h, c + h, DARK_WOOD, false, PartKind::Exterior);
        let c = w.at(o.center, w.y0 + o.top + 0.08, out - 0.02);
        let h = w.half(o.width / 2.0 + 0.15, 0.08, 0.06);
        bp.cube(c - h, c + h, TIMBER, false, PartKind::Exterior);
        for side in [-1.0f32, 1.0] {
            let c = w.at(o.center + side * (o.width / 2.0 + 0.3), w.y0 + (o.bottom + o.top) / 2.0, out);
            let h = w.half(0.27, (o.top - o.bottom) / 2.0, 0.03);
            bp.cube(c - h, c + h, shutter, false, PartKind::Exterior);
        }
        // Glass in the middle of the wall, with a cross of glazing bars.
        let mid = (o.bottom + o.top) / 2.0;
        let c = w.at(o.center, w.y0 + mid, 0.0);
        let h = w.half(o.width / 2.0, (o.top - o.bottom) / 2.0, 0.01);
        bp.cube(c - h, c + h, GLASS, false, PartKind::Exterior);
        for (hx, hy) in [(0.03, (o.top - o.bottom) / 2.0), (o.width / 2.0, 0.03)] {
            let h = w.half(hx, hy, 0.04);
            bp.cube(c - h, c + h, DARK_WOOD, false, PartKind::Exterior);
        }
    }
}

/// Exposed timber frame on the outside of a wall: rails, studs and corner braces.
fn timber(bp: &mut Blueprint, w: &WallSpec, openings: &[Opening], from: f32) {
    let out = T / 2.0 + 0.03;
    let (a, b) = w.span;
    let ext = PartKind::Exterior;
    for y in [from + 0.08, w.height - 0.1] {
        let c = w.at((a + b) / 2.0, w.y0 + y, out);
        let h = w.half((b - a) / 2.0, 0.09, 0.05);
        bp.cube(c - h, c + h, TIMBER, false, ext);
    }
    let blocked = |x: f32, margin: f32| openings.iter().any(|o| (x - o.center).abs() < o.width / 2.0 + margin);
    let mut studs = Vec::new();
    for o in openings {
        studs.push(o.center - o.width / 2.0 - 0.09);
        studs.push(o.center + o.width / 2.0 + 0.09);
    }
    let count = ((b - a) / 1.4).round().max(1.0) as i32;
    for k in 1..count {
        let x = a + (b - a) * k as f32 / count as f32;
        if !blocked(x, 0.35) && studs.iter().all(|s| (s - x).abs() > 0.5) {
            studs.push(x);
        }
    }
    let (y_lo, y_hi) = (from + 0.08, w.height - 0.1);
    for x in studs {
        let c = w.at(x, w.y0 + (y_lo + y_hi) / 2.0, out);
        let h = w.half(0.09, (y_hi - y_lo) / 2.0, 0.05);
        bp.cube(c - h, c + h, TIMBER, false, ext);
    }
    let panel = 1.3f32.min((b - a) / 3.0);
    for (end, dir) in [(a + 0.2, 1.0f32), (b - 0.2, -1.0)] {
        let x1 = end + dir * panel;
        if blocked(end, 0.1) || blocked(x1, 0.1) || y_hi - y_lo < 1.0 {
            continue;
        }
        let (dx, dy) = (x1 - end, y_hi - y_lo);
        let len = (dx * dx + dy * dy).sqrt();
        let c = w.at((end + x1) / 2.0, w.y0 + (y_lo + y_hi) / 2.0, out);
        let rot = if w.along_x { Quat::from_rotation_z(dy.atan2(dx)) } else { Quat::from_rotation_x(-dy.atan2(dx)) };
        let half = if w.along_x { Vec3::new(len / 2.0, 0.08, 0.04) } else { Vec3::new(0.04, 0.08, len / 2.0) };
        bp.add(Shape::Box(half), c, rot, TIMBER, false, ext);
    }
}

fn windows_along(len: f32, avoid: Option<(f32, f32)>, bottom: f32, top: f32, width: f32, rng: &mut Rng) -> Vec<Opening> {
    let mut out = Vec::new();
    let count = ((len - 1.5) / 3.4).floor().max(0.0) as i32;
    for k in 0..count {
        let c = -len / 2.0 + (k as f32 + 0.5) * len / count as f32;
        if avoid.is_some_and(|(a, w)| (c - a).abs() < w) || rng.chance(0.12) {
            continue;
        }
        out.push(Opening { center: c, width, bottom, top });
    }
    out
}

fn sign(bp: &mut Blueprint, at: Vec3, color: u32) {
    let ext = PartKind::Exterior;
    bp.cube(at + Vec3::new(-0.05, 0.0, 0.0), at + Vec3::new(0.05, 0.08, 1.0), IRON, false, ext);
    bp.cube(at + Vec3::new(-0.04, -0.75, 0.3), at + Vec3::new(0.04, -0.05, 0.95), color, false, ext);
}

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Timber,
    Stone,
}

/// A straight flight of stairs along the left wall of a two storey building, climbing towards the back, and the
/// opening it needs in the upper floor.
#[derive(Debug, Clone, Copy)]
struct StairWell {
    x0: f32,
    x1: f32,
    /// The top step ends here; the landing is behind it, towards the back wall.
    z_top: f32,
    /// The bottom step starts here.
    z_bottom: f32,
    steps: usize,
    height: f32,
}

impl StairWell {
    fn new(hw: f32, hd: f32, height: f32) -> Self {
        let (ix, iz) = (hw - T, hd - T);
        let steps = (height / 0.26).ceil() as usize;
        let z_top = -iz + 1.1;
        let run = 0.3f32.min((iz - 0.5 - z_top) / steps as f32);
        Self { x0: -ix, x1: -ix + 1.0, z_top, z_bottom: z_top + run * steps as f32, steps, height }
    }

    fn run(&self) -> f32 {
        (self.z_bottom - self.z_top) / self.steps as f32
    }
}

fn stairs(bp: &mut Blueprint, s: &StairWell) {
    let (run, rise) = (s.run(), s.height / s.steps as f32);
    let f = PartKind::Furniture;
    for k in 0..s.steps {
        let top = (k + 1) as f32 * rise;
        let z1 = s.z_bottom - k as f32 * run;
        bp.cube(Vec3::new(s.x0, 0.0, z1 - run), Vec3::new(s.x1, top, z1), PLANKS, true, PartKind::Structure);
        bp.cube(Vec3::new(s.x0, top - 0.05, z1 - 0.03), Vec3::new(s.x1 + 0.02, top + 0.01, z1 + 0.03), DARK_WOOD, false, f);
    }
    // Stringer and handrail on the open side, following the slope, with balusters between.
    let len = ((s.z_bottom - s.z_top).powi(2) + s.height.powi(2)).sqrt();
    let rot = Quat::from_rotation_arc(Vec3::Z, Vec3::new(0.0, s.height, s.z_top - s.z_bottom).normalize());
    let mid = Vec3::new(s.x1 - 0.05, s.height / 2.0, (s.z_top + s.z_bottom) / 2.0);
    bp.add(Shape::Box(Vec3::new(0.05, 0.14, len / 2.0)), mid + Vec3::new(0.07, -0.1, 0.0), rot, DARK_WOOD, false, f);
    bp.add(Shape::Box(Vec3::new(0.045, 0.04, len / 2.0)), mid + Vec3::Y * 0.92, rot, DARK_WOOD, false, f);
    for k in (1..s.steps).step_by(2) {
        let z = s.z_bottom - (k as f32 + 0.5) * run;
        let y = (k + 1) as f32 * rise;
        bp.cube(Vec3::new(s.x1 - 0.08, y, z - 0.025), Vec3::new(s.x1 - 0.03, y + 0.86 - rise * 0.5, z + 0.025), DARK_WOOD, false, f);
    }
    bp.cube(Vec3::new(s.x1 - 0.12, 0.0, s.z_bottom - 0.2), Vec3::new(s.x1 + 0.02, 1.15, s.z_bottom - 0.06), DARK_WOOD, true, f);
    // Balustrade around the opening upstairs: a solid rail you cannot walk through, on thin balusters.
    let h = s.height;
    bp.cube(Vec3::new(s.x1, h + 0.9, s.z_top), Vec3::new(s.x1 + 0.08, h + 1.0, s.z_bottom + 0.08), DARK_WOOD, true, f);
    bp.cube(Vec3::new(s.x0, h + 0.9, s.z_bottom), Vec3::new(s.x1 + 0.08, h + 1.0, s.z_bottom + 0.08), DARK_WOOD, true, f);
    let mut z = s.z_top + 0.25;
    while z < s.z_bottom {
        bp.cube(Vec3::new(s.x1 + 0.02, h, z - 0.025), Vec3::new(s.x1 + 0.06, h + 0.9, z + 0.025), DARK_WOOD, false, f);
        z += 0.45;
    }
    let mut x = s.x0 + 0.3;
    while x < s.x1 {
        bp.cube(Vec3::new(x - 0.025, h, s.z_bottom + 0.02), Vec3::new(x + 0.025, h + 0.9, s.z_bottom + 0.06), DARK_WOOD, false, f);
        x += 0.45;
    }
    for z in [s.z_top, s.z_bottom] {
        bp.cube(Vec3::new(s.x1 - 0.02, h, z - 0.04), Vec3::new(s.x1 + 0.1, h + 1.1, z + 0.1), DARK_WOOD, true, f);
    }
}

pub fn building(b: &Building) -> Blueprint {
    let mut rng = Rng::new(b.seed);
    let (hw, hd) = (b.width / 2.0, b.depth / 2.0);
    let house = b.kind == BuildingKind::House;
    let hs = if house { b.style } else { HouseStyle::Cottage };
    let style = if matches!(b.kind, BuildingKind::Temple | BuildingKind::Hall) { Style::Stone } else { Style::Timber };
    let two_storey = match b.kind {
        BuildingKind::House => matches!(hs, HouseStyle::Townhouse | HouseStyle::Manor),
        BuildingKind::Tavern | BuildingKind::Shop => true,
        _ => false,
    };
    let ground_h = match b.kind {
        BuildingKind::Temple => 7.5,
        BuildingKind::Hall => 6.2,
        BuildingKind::Tavern => 4.2,
        BuildingKind::House if hs == HouseStyle::Longhouse => 3.4,
        _ => 3.8,
    };
    let upper_h = if two_storey { 3.2 } else { 0.0 };
    let jetty = if two_storey && hs != HouseStyle::Manor { 0.45 } else { 0.0 };
    let wall_top = ground_h + upper_h;
    let well = two_storey.then(|| StairWell::new(hw, hd, ground_h));

    let mut bp = Blueprint { half: Vec2::new(hw, hd), wall_top: ground_h, ..Default::default() };
    let shutter = [0x4f6b3a, 0x6b3a2e, 0x3a4f6b, 0x6b5a2e][(rng.next_u64() % 4) as usize];
    let plaster = [PLASTER, 0xefe6d2, 0xd9c49a, 0xe0c8b8, 0xd8d2bc][(rng.next_u64() % 5) as usize];
    let wall_color = match (style, b.kind, hs) {
        (Style::Stone, _, _) => STONE_WALL,
        (_, BuildingKind::Smithy, _) => BRICK,
        (_, BuildingKind::House, HouseStyle::Manor) => STONE_WALL,
        (_, BuildingKind::House, HouseStyle::Longhouse) => BOARDS,
        _ => plaster,
    };
    let framed = style == Style::Timber && !two_storey && wall_color != BOARDS;

    bp.cube(Vec3::new(-hw - 0.1, -b.foundation, -hd - 0.1), Vec3::new(hw + 0.1, -0.12, hd + 0.1), STONE, true, PartKind::Exterior);
    bp.cube(Vec3::new(-hw + T, -0.2, -hd + T), Vec3::new(hw - T, 0.0, hd - T), PLANKS, true, PartKind::Structure);

    let door_x = if b.width > 8.5 && house && hs != HouseStyle::Longhouse { rng.range(-1.0, 1.0) } else { 0.0 };
    let (win_b, win_t, win_w) = if b.kind == BuildingKind::Temple { (2.2, 5.2, 0.8) } else { (1.1, 2.4, 1.1) };
    let door = Opening { center: door_x, width: DOOR_WIDTH + 0.1, bottom: 0.0, top: DOOR_HEIGHT + 0.05 };
    let mut front = windows_along(b.width, Some((door_x, 2.0)), win_b, win_t, win_w, &mut rng);
    front.push(door);
    let back = windows_along(b.width, None, win_b, win_t, win_w, &mut rng);
    // No windows behind the stairs.
    let left = if well.is_some() { Vec::new() } else { windows_along(b.depth - 2.0 * T, None, win_b, win_t, win_w, &mut rng) };
    let right = windows_along(b.depth - 2.0 * T, Some((-hd / 2.0, 1.8)), win_b, win_t, win_w, &mut rng);

    let ground_walls = [
        (WallSpec { along_x: true, fixed: hd - T / 2.0, span: (-hw, hw), y0: 0.0, height: ground_h, color: wall_color, outward: 1.0 }, front),
        (WallSpec { along_x: true, fixed: -hd + T / 2.0, span: (-hw, hw), y0: 0.0, height: ground_h, color: wall_color, outward: -1.0 }, back),
        (WallSpec { along_x: false, fixed: -hw + T / 2.0, span: (-hd + T, hd - T), y0: 0.0, height: ground_h, color: wall_color, outward: -1.0 }, left),
        (WallSpec { along_x: false, fixed: hw - T / 2.0, span: (-hd + T, hd - T), y0: 0.0, height: ground_h, color: wall_color, outward: 1.0 }, right),
    ];
    for (w, ops) in &ground_walls {
        wall(&mut bp, w, ops);
        window_frames(&mut bp, w, ops, shutter);
        if framed {
            timber(&mut bp, w, ops, 0.9);
        }
        let doors: Vec<&Opening> = ops.iter().filter(|o| o.bottom < 0.1).collect();
        if doors.is_empty() {
            let band = w.half((w.span.1 - w.span.0) / 2.0 + 0.06, 0.5, T / 2.0 + 0.06);
            let c = w.at((w.span.0 + w.span.1) / 2.0, 0.38, 0.0);
            bp.cube(c - band, c + band, STONE, false, PartKind::Exterior);
        } else {
            for d in doors {
                for (lo, hi) in [(w.span.0, d.center - d.width / 2.0), (d.center + d.width / 2.0, w.span.1)] {
                    let c = w.at((lo + hi) / 2.0, 0.38, 0.0);
                    let h = w.half((hi - lo) / 2.0, 0.5, T / 2.0 + 0.06);
                    bp.cube(c - h, c + h, STONE, false, PartKind::Exterior);
                }
            }
        }
    }
    bp.cube(Vec3::new(door_x - DOOR_WIDTH / 2.0, -0.12, hd - T), Vec3::new(door_x + DOOR_WIDTH / 2.0, 0.0, hd), DARK_WOOD, true, PartKind::Structure);

    let (top_hd, roof_base) = if let Some(s) = &well {
        // The upper floor, open above the stairs.
        let (ix, iz, y0) = (hw - T, hd - T, ground_h - 0.25);
        bp.cube(Vec3::new(s.x1, y0, -iz), Vec3::new(ix, ground_h, iz), PLANKS, true, PartKind::Structure);
        bp.cube(Vec3::new(-ix, y0, -iz), Vec3::new(s.x1, ground_h, s.z_top), PLANKS, true, PartKind::Structure);
        bp.cube(Vec3::new(-ix, y0, s.z_bottom), Vec3::new(s.x1, ground_h, iz), PLANKS, true, PartKind::Structure);
        stairs(&mut bp, s);
        if jetty > 0.0 {
            for z in [hd, -hd] {
                let s = z.signum();
                bp.cube(Vec3::new(-hw, ground_h - 0.25, z.min(z + s * jetty)), Vec3::new(hw, ground_h, z.max(z + s * jetty)), DARK_WOOD, false, PartKind::Exterior);
                let n = (b.width / 0.9) as i32;
                for k in 0..=n {
                    let x = -hw + 0.15 + k as f32 * (b.width - 0.3) / n as f32;
                    bp.cube(Vec3::new(x - 0.08, ground_h - 0.4, z + s * jetty - 0.06), Vec3::new(x + 0.08, ground_h - 0.2, z + s * jetty + 0.06), TIMBER, false, PartKind::Exterior);
                }
            }
        } else {
            // A stone string course between the floors.
            bp.cube(Vec3::new(-hw - 0.08, ground_h - 0.2, -hd - 0.08), Vec3::new(hw + 0.08, ground_h + 0.05, hd + 0.08), STONE, false, PartKind::Exterior);
        }
        let uhd = hd + jetty;
        let mut win = |len: f32, avoid| windows_along(len, avoid, 0.9, 2.0, 1.0, &mut rng);
        let upper = [
            (WallSpec { along_x: true, fixed: uhd - T / 2.0, span: (-hw, hw), y0: ground_h, height: upper_h, color: plaster, outward: 1.0 }, win(b.width, None)),
            (WallSpec { along_x: true, fixed: -uhd + T / 2.0, span: (-hw, hw), y0: ground_h, height: upper_h, color: plaster, outward: -1.0 }, win(b.width, None)),
            (WallSpec { along_x: false, fixed: -hw + T / 2.0, span: (-uhd + T, uhd - T), y0: ground_h, height: upper_h, color: plaster, outward: -1.0 }, win(2.0 * uhd - 2.0 * T, None)),
            (WallSpec { along_x: false, fixed: hw - T / 2.0, span: (-uhd + T, uhd - T), y0: ground_h, height: upper_h, color: plaster, outward: 1.0 }, win(2.0 * uhd - 2.0 * T, Some((-hd / 2.0, 1.8)))),
        ];
        for (w, ops) in &upper {
            wall(&mut bp, w, ops);
            window_frames(&mut bp, w, ops, shutter);
            timber(&mut bp, w, ops, 0.0);
        }
        (uhd, wall_top)
    } else {
        (hd, ground_h)
    };

    let stone_corners = style == Style::Stone || wall_color == STONE_WALL;
    for (x, z) in [(-hw, -hd), (hw, -hd), (hw, hd), (-hw, hd)] {
        let c = Vec3::new(x - x.signum() * 0.12, ground_h / 2.0, z - z.signum() * 0.12);
        let color = if stone_corners { STONE } else { TIMBER };
        let thick = if stone_corners { 0.35 } else { 0.2 };
        bp.cube(c - Vec3::new(thick, ground_h / 2.0, thick), c + Vec3::new(thick, ground_h / 2.0, thick), color, false, PartKind::Exterior);
    }
    let dc = Vec3::new(door_x, DOOR_HEIGHT + 0.15, hd + 0.04);
    bp.cube(dc - Vec3::new(0.9, 0.12, 0.12), dc + Vec3::new(0.9, 0.12, 0.12), TIMBER, false, PartKind::Exterior);

    if b.door_drop > 0.3 {
        let n = (b.door_drop / 0.28).floor() as i32;
        let rise = b.door_drop / (n + 1) as f32;
        for k in 0..n {
            let top = -(k + 1) as f32 * rise;
            let z0 = hd + 0.1 + k as f32 * 0.4;
            bp.cube(Vec3::new(door_x - 1.1, -b.door_drop - 0.4, z0), Vec3::new(door_x + 1.1, top, z0 + 0.4), STONE, true, PartKind::Exterior);
        }
    }

    let tiles = [0x8c4a32, 0x7a3b2e, 0x6b4a3a, 0x5b5560];
    let roof_color = match (b.kind, style, hs) {
        (_, Style::Stone, _) => 0x55504a,
        (BuildingKind::House, _, HouseStyle::Cottage) if rng.chance(0.75) => THATCH,
        (BuildingKind::House, _, HouseStyle::Longhouse) => {
            if rng.chance(0.5) {
                THATCH
            } else {
                SHINGLES
            }
        }
        (BuildingKind::House, _, HouseStyle::Manor) => [SLATE, 0x7a3b2e][(rng.next_u64() % 2) as usize],
        _ => tiles[(rng.next_u64() % 4) as usize],
    };
    if house && matches!(hs, HouseStyle::Longhouse | HouseStyle::Manor) {
        hip_roof(&mut bp, b.width, 2.0 * top_hd, roof_base, roof_color, rng.range(0.6, 0.72));
        if hs == HouseStyle::Manor {
            for x in [-b.width / 4.0, b.width / 4.0] {
                dormer(&mut bp, x, top_hd, roof_base, roof_color, shutter);
            }
        }
    } else {
        let pitch = if house && hs == HouseStyle::Townhouse { 0.98 } else { rng.range(0.7, 0.85) };
        roof(&mut bp, b.width, 2.0 * top_hd, roof_base, roof_color, wall_color, pitch);
    }

    if matches!(b.kind, BuildingKind::House | BuildingKind::Tavern | BuildingKind::Smithy | BuildingKind::Hall | BuildingKind::Shop) {
        let c = Vec3::new(hw - 0.6, 0.0, -hd / 2.0);
        let top = bp.roofs[0].eave + bp.roofs[0].rise + 1.2;
        bp.cube(Vec3::new(c.x - 0.5, roof_base - 0.5, c.z - 0.5), Vec3::new(c.x + 0.5, top, c.z + 0.5), BRICK, false, PartKind::Exterior);
        bp.cube(Vec3::new(c.x - 0.6, top - 0.2, c.z - 0.6), Vec3::new(c.x + 0.6, top, c.z + 0.6), STONE, false, PartKind::Exterior);
    }

    if b.kind == BuildingKind::Temple {
        bell_tower(&mut bp, Vec3::new(hw - 2.2, 0.0, hd - 2.2));
        for side in [-1.0f32, 1.0] {
            let n = (b.depth / 4.0) as i32;
            for k in 0..=n {
                let z = -hd + 1.0 + k as f32 * (b.depth - 2.0) / n as f32;
                if side > 0.0 && z > hd - 4.6 {
                    continue;
                }
                let x = side * (hw + 0.35);
                bp.cube(Vec3::new(x - 0.4, -0.12, z - 0.4), Vec3::new(x + 0.4, ground_h * 0.7, z + 0.4), STONE, true, PartKind::Exterior);
            }
        }
    }
    match b.kind {
        BuildingKind::Tavern => sign(&mut bp, Vec3::new(door_x - 1.4, DOOR_HEIGHT + 0.6, hd), 0x8a2f2f),
        BuildingKind::Smithy => sign(&mut bp, Vec3::new(door_x - 1.4, DOOR_HEIGHT + 0.6, hd), 0x404048),
        BuildingKind::Shop => sign(&mut bp, Vec3::new(door_x - 1.4, DOOR_HEIGHT + 0.6, hd), 0x2f6a3a),
        _ => {}
    }

    bp.doors.push(DoorSlot { hinge: Vec3::new(door_x - DOOR_WIDTH / 2.0, 0.0, hd - T / 2.0), yaw: 0.0, width: DOOR_WIDTH, height: DOOR_HEIGHT });
    // A torch beside the door; its flame sits at the light.
    bp.prop(Vec3::new(door_x + 1.1, 2.45, hd + 0.2), Vec3::new(0.1, 0.25, 0.2), 0.0, PropShape::Torch, false);
    bp.light(Vec3::new(door_x + 1.1, 2.82, hd + 0.4), [1.0, 0.68, 0.36], 8.0, false, true);

    furnish(&mut bp, b, ground_h, door_x, well, &mut rng);
    bp
}

/// A hipped roof: sloped on all four sides, the ridge along the longer side. Its slopes meet the top of the walls.
fn hip_roof(bp: &mut Blueprint, width: f32, depth: f32, base: f32, color: u32, pitch: f32) {
    let ridge_x = width >= depth;
    let (length, span) = if ridge_x { (width, depth) } else { (depth, width) };
    let frame = if ridge_x { Quat::IDENTITY } else { Quat::from_rotation_y(std::f32::consts::FRAC_PI_2) };
    let thatch = color == THATCH;
    let (overhang, thick) = if thatch { (0.6, 0.25) } else { (0.45, 0.14) };
    let slope = pitch.tan();
    let rise = span / 2.0 * slope;
    let drop = overhang * slope;
    let shape = Shape::Hip { half_len: length / 2.0 + overhang, half_span: span / 2.0 + overhang, rise: rise + drop, thick };
    bp.add(shape, Vec3::new(0.0, base - drop - thick, 0.0), frame, color, false, PartKind::Roof);
    if !thatch && length > span {
        let ridge = Vec3::new(0.0, base + rise + 0.02, 0.0);
        bp.add(Shape::Box(Vec3::new((length - span) / 2.0 + 0.1, 0.09, 0.12)), frame * ridge, frame, TIMBER, false, PartKind::Roof);
    }
    bp.roofs.push(RoofSpec { ridge_x, half_len: length / 2.0, half_span: span / 2.0, eave: base, rise, overhang, thickness: thick * 2.0, hip: true });
}

/// A dormer window standing out of the front slope of the roof.
fn dormer(bp: &mut Blueprint, x: f32, front: f32, base: f32, roof_color: u32, shutter: u32) {
    let ext = PartKind::Exterior;
    let (hw, h, depth) = (0.85f32, 1.5f32, 2.4f32);
    let z = front - 0.25;
    bp.cube(Vec3::new(x - hw, base - 0.3, z - depth), Vec3::new(x + hw, base + h, z), PLASTER, false, ext);
    let c = Vec3::new(x, base + 0.75, z + 0.01);
    bp.cube(c - Vec3::new(0.42, 0.45, 0.02), c + Vec3::new(0.42, 0.45, 0.02), GLASS, false, ext);
    for (hx, hy) in [(0.03, 0.45), (0.42, 0.03)] {
        bp.cube(c - Vec3::new(hx, hy, 0.04), c + Vec3::new(hx, hy, 0.04), DARK_WOOD, false, ext);
    }
    bp.cube(c - Vec3::new(0.55, 0.55, 0.0) + Vec3::Z * 0.02, c + Vec3::new(0.55, -0.45, 0.07), DARK_WOOD, false, ext);
    for side in [-1.0f32, 1.0] {
        let s = c + Vec3::new(side * 0.72, 0.0, 0.03);
        bp.cube(s - Vec3::new(0.15, 0.45, 0.02), s + Vec3::new(0.15, 0.45, 0.02), shutter, false, ext);
    }
    let (half_w, peak) = (hw + 0.15, 0.75f32);
    bp.add(Shape::Gable { half_w, height: peak, half_t: 0.08 }, Vec3::new(x, base + h, z - 0.08), Quat::IDENTITY, PLASTER, false, ext);
    let angle = peak.atan2(half_w);
    let slab = (half_w * half_w + peak * peak).sqrt();
    for side in [-1.0f32, 1.0] {
        let center = Vec3::new(x + side * half_w / 2.0, base + h + peak / 2.0 + 0.07, z - depth / 2.0 + 0.1);
        bp.add(Shape::Box(Vec3::new(slab / 2.0 + 0.12, 0.06, depth / 2.0 + 0.25)), center, Quat::from_rotation_z(-side * angle), roof_color, false, PartKind::Roof);
    }
}

const SLATE: u32 = 0x4e5258;

/// Stone crypt over a dungeon stairwell. Front (door) at +z, the stairwell opening runs from the back wall to z = 4.
pub fn crypt(seed: u64) -> Blueprint {
    let mut rng = Rng::new(seed);
    let (hw, hd, t, height) = (6.0f32, 8.0f32, 0.6f32, 6.4f32);
    let mut bp = Blueprint { half: Vec2::new(hw, hd), wall_top: height, ..Default::default() };
    let (s, e) = (PartKind::Structure, PartKind::Exterior);
    let (hole_x, hole_z0, hole_z1) = (2.0f32, -hd, 4.0f32);

    let plinth = [
        (Vec3::new(-12.0, -2.0, -14.0), Vec3::new(-hole_x, -0.1, 14.0)),
        (Vec3::new(hole_x, -2.0, -14.0), Vec3::new(12.0, -0.1, 14.0)),
        (Vec3::new(-hole_x, -2.0, -14.0), Vec3::new(hole_x, -0.1, hole_z0)),
        (Vec3::new(-hole_x, -2.0, hole_z1), Vec3::new(hole_x, -0.1, 14.0)),
    ];
    for (a, b) in plinth {
        bp.cube(a, b, 0x8a857a, true, e);
    }
    let inner = (hw - t, hd - t);
    for (a, b) in [
        (Vec3::new(-inner.0, -0.3, -inner.1), Vec3::new(-hole_x, 0.0, inner.1)),
        (Vec3::new(hole_x, -0.3, -inner.1), Vec3::new(inner.0, 0.0, inner.1)),
        (Vec3::new(-hole_x, -0.3, hole_z1), Vec3::new(hole_x, 0.0, inner.1)),
        (Vec3::new(-0.8, -0.3, inner.1), Vec3::new(0.8, 0.0, hd + 0.2)),
    ] {
        bp.cube(a, b, 0x6e6a62, true, s);
    }

    let wall = STONE_WALL;
    bp.cube(Vec3::new(-hw, -0.1, -hd), Vec3::new(hw, height, -hd + t), wall, true, s);
    for side in [-1.0f32, 1.0] {
        let (x0, x1) = if side < 0.0 { (-hw, -hw + t) } else { (hw - t, hw) };
        bp.cube(Vec3::new(x0, -0.1, -hd + t), Vec3::new(x1, height, hd - t), wall, true, s);
        let dx = DOOR_WIDTH / 2.0;
        let (a, b) = if side < 0.0 { (-hw, -dx) } else { (dx, hw) };
        bp.cube(Vec3::new(a, -0.1, hd - t), Vec3::new(b, height, hd), wall, true, s);
        for z in [-hd, hd] {
            bp.cube(Vec3::new(side * hw - 0.5, -0.1, z - 0.5), Vec3::new(side * hw + 0.5, height + 0.3, z + 0.5), STONE, true, e);
        }
        bp.cube(Vec3::new(side * (hole_x + 0.3), 0.0, -hd + t), Vec3::new(side * hole_x, 1.0, hole_z1), STONE, true, s);
        bp.cube(Vec3::new(side * (hole_x + 0.35), 1.0, -hd + t), Vec3::new(side * (hole_x - 0.05), 1.1, hole_z1), 0x6e6a62, false, s);
        for z in [-4.0f32, 0.0] {
            let c = Vec3::new(side * 3.9, 0.0, z);
            bp.cube(c + Vec3::new(-0.55, 0.0, -1.1), c + Vec3::new(0.55, 0.8, 1.1), 0x8a8478, true, PartKind::Furniture);
            bp.cube(c + Vec3::new(-0.6, 0.8, -1.15), c + Vec3::new(0.6, 0.92, 1.15), 0x9a9488, true, PartKind::Furniture);
        }
        bp.cube(Vec3::new(side * (hw - t) - side * 0.15 - 0.05, 2.7, -0.05), Vec3::new(side * (hw - t) - side * 0.15 + 0.05, 2.9, 0.05), IRON, false, PartKind::Furniture);
        bp.glow(Vec3::new(side * (hw - t - 0.2), 3.05, 0.0), Vec3::splat(0.09), 0xffb050);
        bp.light(Vec3::new(side * (hw - t - 0.6), 3.2, 0.0), [1.0, 0.6, 0.3], 9.0, true, true);

        let b = Vec3::new(side * 2.2, -0.1, hd + 2.2);
        bp.cube(b + Vec3::new(-0.3, 0.0, -0.3), b + Vec3::new(0.3, 1.0, 0.3), STONE, true, e);
        bp.cube(b + Vec3::new(-0.45, 1.0, -0.45), b + Vec3::new(0.45, 1.12, 0.45), IRON, false, e);
        bp.glow(b + Vec3::new(0.0, 1.3, 0.0), Vec3::new(0.25, 0.15, 0.25), 0xff9a40);
        bp.light(b + Vec3::new(0.0, 1.9, 0.0), [1.0, 0.6, 0.28], 10.0, false, true);
    }
    bp.cube(Vec3::new(-DOOR_WIDTH / 2.0, DOOR_HEIGHT + 0.05, hd - t), Vec3::new(DOOR_WIDTH / 2.0, height, hd), wall, true, s);
    bp.cube(Vec3::new(-1.2, DOOR_HEIGHT + 0.05, hd), Vec3::new(1.2, DOOR_HEIGHT + 0.45, hd + 0.25), STONE, false, e);
    bp.doors.push(DoorSlot { hinge: Vec3::new(-DOOR_WIDTH / 2.0, 0.0, hd - t / 2.0), yaw: 0.0, width: DOOR_WIDTH, height: DOOR_HEIGHT });
    roof(&mut bp, hw * 2.0, hd * 2.0, height, SLATE, STONE_WALL, rng.range(0.7, 0.85));
    bp
}

fn bell_tower(bp: &mut Blueprint, c: Vec3) {
    let (half, height) = (2.0, 15.0);
    let solid = PartKind::Exterior;
    bp.cube(Vec3::new(c.x - half, -0.12, c.z - half), Vec3::new(c.x + half, height - 3.0, c.z + half), STONE_WALL, true, solid);
    for (sx, sz) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let p = Vec3::new(c.x + sx * (half - 0.35), height - 1.5, c.z + sz * (half - 0.35));
        bp.cube(p - Vec3::new(0.35, 1.5, 0.35), p + Vec3::new(0.35, 1.5, 0.35), STONE_WALL, false, solid);
    }
    bp.cube(Vec3::new(c.x - 0.5, height - 2.6, c.z - 0.5), Vec3::new(c.x + 0.5, height - 1.4, c.z + 0.5), 0xa07a30, false, solid);
    bp.cube(Vec3::new(c.x - half - 0.2, height - 0.2, c.z - half - 0.2), Vec3::new(c.x + half + 0.2, height, c.z + half + 0.2), STONE, false, solid);
    for k in 0..4 {
        let rot = Quat::from_rotation_y(k as f32 * std::f32::consts::FRAC_PI_2);
        let rise: f32 = 4.5;
        let slope = (rise * rise + (half + 0.3).powi(2)).sqrt();
        let pitch = rise.atan2(half + 0.3);
        let center = Vec3::new(0.0, height + rise / 2.0, (half + 0.3) / 2.0);
        bp.add(Shape::Box(Vec3::new((half + 0.3) * 0.55, 0.1, slope / 2.0)), c + rot * center, rot * Quat::from_rotation_x(pitch), 0x55504a, false, PartKind::Roof);
    }
}

fn roof(bp: &mut Blueprint, width: f32, depth: f32, base: f32, color: u32, gable_color: u32, pitch: f32) {
    let ridge_x = width >= depth;
    let (length, span) = if ridge_x { (width, depth) } else { (depth, width) };
    let rise = span / 2.0 * pitch.tan();
    let slope = ((span / 2.0).powi(2) + rise * rise).sqrt();
    let frame = if ridge_x { Quat::IDENTITY } else { Quat::from_rotation_y(std::f32::consts::FRAC_PI_2) };
    let thatch = color == THATCH;
    let (overhang, thick) = if thatch { (0.7, 0.2) } else { (0.5, 0.12) };

    for side in [1.0f32, -1.0] {
        let rot = Quat::from_rotation_x(pitch * side);
        let outward = Vec3::new(0.0, -rise, side * span / 2.0) / slope;
        let center = Vec3::new(0.0, base + rise / 2.0 + thick, side * span / 4.0) + outward * overhang / 2.0;
        let half = Vec3::new(length / 2.0 + overhang * 0.7, thick, slope / 2.0 + overhang / 2.0);
        bp.add(Shape::Box(half), frame * center, frame * rot, color, false, PartKind::Roof);
    }
    for end in [1.0f32, -1.0] {
        let pos = Vec3::new(end * (length / 2.0 - T / 2.0), base, 0.0);
        let rot = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        bp.add(Shape::Gable { half_w: span / 2.0, height: rise, half_t: T / 2.0 }, frame * pos, frame * rot, gable_color, false, PartKind::Structure);
    }
    let ridge = Vec3::new(0.0, base + rise + thick, 0.0);
    let ridge_color = if thatch { 0x8a7040 } else { TIMBER };
    bp.add(Shape::Box(Vec3::new(length / 2.0 + overhang * 0.7, 0.16, 0.16)), frame * ridge, frame, ridge_color, false, PartKind::Roof);
    bp.roofs.push(RoofSpec { ridge_x, half_len: length / 2.0, half_span: span / 2.0, eave: base, rise, overhang: overhang * 0.7, thickness: thick * 2.0, hip: false });
}

fn hearth(bp: &mut Blueprint, b: &Building, color: [f32; 3]) {
    let (hw, hd) = (b.width / 2.0, b.depth / 2.0);
    let c = Vec3::new(hw - T - 0.45, 0.0, -hd / 2.0);
    bp.furniture(Vec3::new(c.x, 0.6, c.z), Vec3::new(0.45, 0.6, 0.8), STONE);
    bp.glow(Vec3::new(c.x - 0.47, 0.35, c.z), Vec3::new(0.03, 0.25, 0.45), 0xff8a2a);
    bp.furniture(Vec3::new(c.x, 1.35, c.z), Vec3::new(0.35, 0.15, 0.7), STONE);
    bp.light(Vec3::new(c.x - 0.9, 0.8, c.z), color, 9.0, true, true);
}

// Furniture. `c` is the spot on the floor (its y is the floor height).

pub(crate) fn table(bp: &mut Blueprint, c: Vec3, hx: f32, hz: f32) {
    bp.prop(c, Vec3::new(hx, 0.39, hz), 0.0, PropShape::Table { hx, hz }, true);
}

pub(crate) fn stool(bp: &mut Blueprint, c: Vec3) {
    bp.furniture(c + Vec3::Y * 0.23, Vec3::new(0.2, 0.23, 0.2), DARK_WOOD);
}

pub(crate) fn bench(bp: &mut Blueprint, c: Vec3, along_x: bool, half_len: f32) {
    let half = if along_x { Vec3::new(half_len, 0.04, 0.17) } else { Vec3::new(0.17, 0.04, half_len) };
    bp.furniture(c + Vec3::Y * 0.42, half, PLANKS);
    for s in [-1.0f32, 1.0] {
        let off = if along_x { Vec3::X } else { Vec3::Z } * s * (half_len - 0.15);
        bp.deco(c + off + Vec3::Y * 0.2, Vec3::new(0.05, 0.2, 0.05) + if along_x { Vec3::Z * 0.1 } else { Vec3::X * 0.1 }, DARK_WOOD);
    }
}

pub(crate) fn bed(bp: &mut Blueprint, c: Vec3, along_x: bool, blanket: u32) {
    // The bed is modeled along z with the head at -z; along x it is turned so the head is at -x.
    let yaw = if along_x { std::f32::consts::FRAC_PI_2 } else { 0.0 };
    bp.prop(c, Vec3::new(0.5, 0.3, 1.05), yaw, PropShape::Bed { blanket }, true);
}

fn shelf(bp: &mut Blueprint, c: Vec3, along_x: bool, rng: &mut Rng) {
    let half = if along_x { Vec3::new(0.8, 1.0, 0.2) } else { Vec3::new(0.2, 1.0, 0.8) };
    bp.furniture(c + Vec3::Y * 1.0, half, DARK_WOOD);
    for level in [0.55, 1.05, 1.55] {
        for k in -2..=2 {
            if rng.chance(0.4) {
                continue;
            }
            let off = k as f32 * 0.3;
            let p = if along_x { Vec3::new(c.x + off, c.y + level + 0.12, c.z + 0.12 * half.z.signum()) } else { Vec3::new(c.x, c.y + level + 0.12, c.z + off) };
            let colors = [0x8a2f2f, 0x2f5a8a, 0x3f7a3a, 0xb08a3a, 0x7a5a8a];
            bp.deco(p, Vec3::splat(0.1), colors[(rng.next_u64() % 5) as usize]);
        }
    }
}

/// A tall closed cupboard against a wall, its doors facing `facing` (+-x or +-z).
fn wardrobe(bp: &mut Blueprint, c: Vec3, facing: Vec3) {
    let half = if facing.x != 0.0 { Vec3::new(0.3, 1.0, 0.6) } else { Vec3::new(0.6, 1.0, 0.3) };
    bp.furniture(c + Vec3::Y * 1.0, half, DARK_WOOD);
    let face = c + Vec3::Y * 1.05 + facing * (half.x.min(half.z) + 0.01);
    bp.deco(face, Vec3::new(0.012, 0.85, 0.012), TIMBER);
    for s in [-0.12f32, 0.12] {
        let across = Vec3::new(facing.z.abs(), 0.0, facing.x.abs()) * s;
        bp.deco(face + across + facing * 0.02, Vec3::new(0.02, 0.06, 0.02), IRON);
    }
}

pub(crate) fn chest(bp: &mut Blueprint, c: Vec3, along_x: bool) {
    let half = if along_x { Vec3::new(0.45, 0.25, 0.28) } else { Vec3::new(0.28, 0.25, 0.45) };
    bp.furniture(c + Vec3::Y * 0.25, half, 0x6a4a2a);
    bp.deco(c + Vec3::Y * 0.5, half * Vec3::new(1.02, 0.0, 1.02) + Vec3::Y * 0.03, 0x5a3e22);
    for s in [-0.6f32, 0.6] {
        let off = if along_x { Vec3::X * half.x * s } else { Vec3::Z * half.z * s };
        bp.deco(c + off + Vec3::Y * 0.27, if along_x { Vec3::new(0.03, 0.26, half.z + 0.01) } else { Vec3::new(half.x + 0.01, 0.26, 0.03) }, IRON);
    }
}

pub(crate) fn barrel(bp: &mut Blueprint, c: Vec3) {
    bp.prop(c, Vec3::new(0.34, 0.43, 0.34), 0.0, PropShape::Barrel, true);
}

pub(crate) fn crate_box(bp: &mut Blueprint, c: Vec3, yaw: f32) {
    bp.prop(c, Vec3::splat(0.35), yaw, PropShape::Crate, true);
}

pub(crate) fn sack(bp: &mut Blueprint, c: Vec3) {
    bp.prop(c, Vec3::new(0.25, 0.3, 0.25), 0.0, PropShape::Sack, true);
}

/// A barrel on its side in a cradle, tap towards +z (or turned by `yaw`).
pub(crate) fn keg(bp: &mut Blueprint, c: Vec3, yaw: f32) {
    bp.prop(c, Vec3::new(0.4, 0.42, 0.45), yaw, PropShape::Keg, true);
}

/// A row of bottles along x, standing on `c`.
pub(crate) fn bottles(bp: &mut Blueprint, c: Vec3, half_len: f32, rng: &mut Rng) {
    let glass = [0x3a6a3a, 0x6a4a2a, 0x2a4a5a, 0x7a2a2a, 0x8a8a6a];
    let mut x = -half_len + 0.08;
    while x < half_len - 0.05 {
        let h = rng.range(0.1, 0.16);
        bp.deco(c + Vec3::new(x, h, 0.0), Vec3::new(0.035, h, 0.035), glass[(rng.next_u64() % glass.len() as u64) as usize]);
        bp.deco(c + Vec3::new(x, 2.0 * h + 0.04, 0.0), Vec3::new(0.012, 0.04, 0.012), 0x3a3028);
        x += rng.range(0.1, 0.16);
    }
}

/// A plank shelf on a wall at height `y` above the floor spot `c`, along x.
pub(crate) fn wall_shelf(bp: &mut Blueprint, c: Vec3, half_len: f32) {
    bp.deco(c, Vec3::new(half_len, 0.025, 0.14), DARK_WOOD);
    for s in [-1.0f32, 1.0] {
        bp.deco(c + Vec3::new(s * (half_len - 0.1), -0.1, -0.06), Vec3::new(0.02, 0.08, 0.06), IRON);
    }
}

/// A counter along x: a top on a paneled front. `front` is the side customers stand on (+1 is +z).
pub(crate) fn counter(bp: &mut Blueprint, c: Vec3, half_len: f32, front: f32) {
    let h = 1.05;
    bp.furniture(c + Vec3::Y * (h / 2.0 - 0.03), Vec3::new(half_len, h / 2.0 - 0.03, 0.28), PLANKS);
    bp.deco(c + Vec3::Y * h, Vec3::new(half_len + 0.05, 0.04, 0.36), DARK_WOOD);
    let n = (half_len / 0.55).round().max(1.0) as i32;
    for k in 0..=n {
        let x = -half_len + k as f32 * 2.0 * half_len / n as f32;
        bp.deco(c + Vec3::new(x, h / 2.0, front * 0.29), Vec3::new(0.04, h / 2.0 - 0.06, 0.02), DARK_WOOD);
    }
}

pub(crate) fn candle(bp: &mut Blueprint, at: Vec3, warm: [f32; 3]) {
    bp.deco(at + Vec3::Y * 0.05, Vec3::new(0.03, 0.05, 0.03), 0xe8e0c8);
    bp.glow(at + Vec3::Y * 0.13, Vec3::new(0.02, 0.035, 0.02), 0xfff0c0);
    bp.light(at + Vec3::Y * 0.35, warm, 6.0, true, true);
}

/// A lantern hanging from the ceiling at `at` (its top), lighting the room.
pub(crate) fn hanging_lantern(bp: &mut Blueprint, at: Vec3, radius: f32) {
    bp.deco(at - Vec3::Y * 0.2, Vec3::new(0.01, 0.2, 0.01), IRON);
    bp.prop(at - Vec3::Y * 0.85, Vec3::new(0.15, 0.225, 0.15), 0.0, PropShape::Lantern, false);
    bp.light(at - Vec3::Y * 0.75, [1.0, 0.76, 0.5], radius, true, true);
}

/// A carpet in `color` with a border and print picked from where it lies, so a room keeps its carpet.
pub(crate) fn rug(bp: &mut Blueprint, c: Vec3, hx: f32, hz: f32, color: u32) {
    let pick = ((c.x * 7.0 + c.z * 13.0 + hx * 3.0).abs() * 10.0) as usize;
    let set = CARPET_COLORS[pick % CARPET_COLORS.len()];
    let print = CarpetPrint::ALL[1 + pick / 7 % (CarpetPrint::ALL.len() - 1)];
    let colors = [color, set[1], set[2]];
    bp.prop(c, Vec3::new(hx, 0.015, hz), 0.0, PropShape::Carpet { hx, hz, colors, print }, false);
}

/// The smith's forge against the right wall: a brick hearth with glowing coals under a hood, bellows beside it.
fn forge(bp: &mut Blueprint, b: &Building, height: f32) {
    let (ix, hd) = (b.width / 2.0 - T, b.depth / 2.0);
    let c = Vec3::new(ix - 0.85, 0.0, -hd / 2.0);
    let f = PartKind::Furniture;
    bp.cube(Vec3::new(c.x - 0.85, 0.0, c.z - 1.0), Vec3::new(ix, 0.9, c.z + 1.0), BRICK, true, f);
    bp.cube(Vec3::new(c.x - 0.9, 0.85, c.z - 1.05), Vec3::new(ix, 0.95, c.z + 1.05), STONE, false, f);
    bp.glow(Vec3::new(c.x - 0.1, 0.97, c.z), Vec3::new(0.55, 0.03, 0.7), 0xff6a1a);
    for k in 0..6 {
        let p = Vec3::new(c.x - 0.45 + (k % 3) as f32 * 0.35, 1.0, c.z - 0.4 + (k / 3) as f32 * 0.6);
        bp.glow(p, Vec3::new(0.08, 0.04, 0.09), [0xffa53a, 0xff7a20, 0xffd070][k % 3]);
    }
    bp.cube(Vec3::new(c.x - 0.2, 0.55, c.z - 0.45), Vec3::new(c.x + 0.2, 0.75, c.z + 0.45), 0x1a1410, false, f);
    // Hood and flue up to the chimney.
    bp.add(Shape::Hip { half_len: 1.05, half_span: 0.95, rise: 1.0, thick: 0.12 }, Vec3::new(c.x + 0.1, 2.0, c.z), Quat::from_rotation_y(std::f32::consts::FRAC_PI_2), BRICK, false, f);
    bp.cube(Vec3::new(c.x - 0.25, 2.9, c.z - 0.35), Vec3::new(ix, height, c.z + 0.35), BRICK, false, f);
    for z in [c.z - 0.95, c.z + 0.95] {
        bp.cube(Vec3::new(c.x - 0.75, 0.9, z - 0.08), Vec3::new(c.x - 0.6, 2.05, z + 0.08), BRICK, false, f);
    }
    bp.light(Vec3::new(c.x - 1.2, 1.4, c.z), [1.0, 0.45, 0.15], 9.0, true, true);
    // Bellows: two boards hinged at the nozzle with leather between, on a frame.
    let bz = c.z + 1.45;
    bp.cube(Vec3::new(c.x - 0.55, 0.0, bz - 0.35), Vec3::new(c.x + 0.45, 0.55, bz + 0.35), TIMBER, true, f);
    bp.cube(Vec3::new(c.x - 0.45, 0.55, bz - 0.3), Vec3::new(c.x + 0.4, 0.75, bz + 0.3), 0x5a3a24, false, f);
    bp.add(Shape::Box(Vec3::new(0.48, 0.03, 0.32)), Vec3::new(c.x - 0.02, 0.82, bz), Quat::from_rotation_z(0.12), PLANKS, false, f);
    bp.cube(Vec3::new(c.x + 0.4, 0.62, bz - 0.05), Vec3::new(c.x + 0.6, 0.7, bz + 0.05), IRON, false, f);
    bp.cube(Vec3::new(c.x - 0.75, 0.8, bz - 0.03), Vec3::new(c.x - 0.45, 0.85, bz + 0.03), DARK_WOOD, false, f);
    // Quench trough.
    let q = Vec3::new(c.x - 1.6, 0.0, c.z - 1.3);
    bp.cube(q + Vec3::new(-0.35, 0.0, -0.6), q + Vec3::new(0.35, 0.55, 0.6), STONE, true, f);
    bp.cube(q + Vec3::new(-0.27, 0.45, -0.52), q + Vec3::new(0.27, 0.5, 0.52), 0x2a3a44, false, f);
}

fn furnish(bp: &mut Blueprint, b: &Building, height: f32, door_x: f32, well: Option<StairWell>, rng: &mut Rng) {
    let (ix, iz) = (b.width / 2.0 - T, b.depth / 2.0 - T);
    let blanket = [0x8a3a3a, 0x3a5a8a, 0x5a7a3a, 0x8a6a3a][(rng.next_u64() % 4) as usize];
    let warm = [1.0, 0.64, 0.38];
    let up = Vec3::Y * height;
    let floor = |x: f32, z: f32| Vec3::new(x, 0.0, z);
    // Upstairs starts right of the stairwell.
    let ux = well.map_or(-ix, |s| s.x1 + 0.15);
    match (b.kind, b.style) {
        (BuildingKind::House, HouseStyle::Cottage) => {
            hearth(bp, b, warm);
            bed(bp, floor(-ix + 1.1, -iz + 1.1), false, blanket);
            if b.width > 7.5 {
                bed(bp, floor(-ix + 0.6, 0.8), false, blanket);
            }
            table(bp, floor(0.3, -0.3), 0.6, 0.45);
            candle(bp, Vec3::new(0.5, 0.79, -0.3), warm);
            stool(bp, floor(-0.6, -0.3));
            stool(bp, floor(1.2, -0.3));
            chest(bp, floor(-ix + 0.4, iz - 0.4), true);
            shelf(bp, floor(0.6, -iz + 0.2), true, rng);
            rug(bp, floor(door_x, iz - 1.6), 0.8, 0.6, blanket);
            if rng.chance(0.6) {
                barrel(bp, floor(ix - 0.4, iz - 0.5));
            }
        }
        (BuildingKind::House, HouseStyle::Longhouse) => {
            hearth(bp, b, warm);
            // Sleeping end: beds side by side against the back wall, chests at their feet.
            let beds = if b.width > 13.5 { 3 } else { 2 };
            for k in 0..beds {
                let x = -ix + 0.65 + k as f32 * 1.25;
                bed(bp, floor(x, -iz + 1.1), false, blanket);
                chest(bp, floor(x, -iz + 2.55), true);
            }
            // A long table with benches in the middle.
            table(bp, floor(0.8, 0.2), 1.6, 0.45);
            bench(bp, floor(0.8, -0.55), true, 1.5);
            bench(bp, floor(0.8, 0.95), true, 1.5);
            candle(bp, Vec3::new(0.2, 0.79, 0.2), warm);
            candle(bp, Vec3::new(1.6, 0.79, 0.2), warm);
            shelf(bp, floor(2.2, -iz + 0.2), true, rng);
            // Stores by the door.
            sack(bp, floor(ix - 0.5, iz - 0.45));
            sack(bp, floor(ix - 1.05, iz - 0.4));
            crate_box(bp, floor(ix - 0.5, iz - 1.3), 0.2);
            barrel(bp, floor(-ix + 0.45, iz - 0.5));
            rug(bp, floor(0.8, 0.2), 2.0, 1.2, blanket);
            hanging_lantern(bp, Vec3::new(0.8, height - 0.3, 0.2), 9.0);
        }
        (BuildingKind::House, HouseStyle::Townhouse) => {
            hearth(bp, b, warm);
            table(bp, floor(0.7, 0.4), 0.55, 0.45);
            candle(bp, Vec3::new(0.8, 0.79, 0.4), warm);
            stool(bp, floor(-0.15, 0.4));
            stool(bp, floor(1.55, 0.4));
            shelf(bp, floor(0.6, -iz + 0.2), true, rng);
            chest(bp, floor(ix - 0.35, iz - 0.6), false);
            barrel(bp, floor(-ix + 0.45, -iz + 0.45));
            rug(bp, floor(door_x, iz - 1.4), 0.7, 0.55, blanket);
            // Bedroom upstairs.
            bed(bp, up + floor(ix - 0.6, -iz + 1.1), false, blanket);
            chest(bp, up + floor(ix - 0.6, -iz + 2.55), true);
            wardrobe(bp, up + floor(ix - 0.35, iz - 1.0), Vec3::NEG_X);
            rug(bp, up + floor((ux + ix) / 2.0 - 0.2, 0.6), 0.7, 1.0, blanket);
            hanging_lantern(bp, up + Vec3::new((ux + ix) / 2.0, 3.0, 0.0), 7.0);
        }
        (BuildingKind::House, HouseStyle::Manor) => {
            hearth(bp, b, warm);
            // Dining: a long table on a carpet, bookcases on the back wall, chairs by the fire.
            rug(bp, floor(0.6, 0.4), 2.0, 1.4, 0x6a2a2a);
            table(bp, floor(0.6, 0.4), 1.4, 0.55);
            for k in -1..=1 {
                stool(bp, floor(0.6 + k as f32 * 0.9, -0.45));
                stool(bp, floor(0.6 + k as f32 * 0.9, 1.25));
            }
            candle(bp, Vec3::new(0.2, 0.79, 0.4), warm);
            candle(bp, Vec3::new(1.0, 0.79, 0.4), warm);
            shelf(bp, floor(-0.3, -iz + 0.2), true, rng);
            shelf(bp, floor(1.5, -iz + 0.2), true, rng);
            for z in [-iz + 1.4, iz - 1.6] {
                bp.furniture(Vec3::new(ix - 1.6, 0.25, z), Vec3::new(0.35, 0.25, 0.35), 0x6a2a2a);
                bp.deco(Vec3::new(ix - 1.9, 0.75, z), Vec3::new(0.06, 0.3, 0.35), 0x6a2a2a);
            }
            chest(bp, floor(ix - 0.35, iz - 0.6), false);
            hanging_lantern(bp, Vec3::new(0.6, height - 0.3, 0.4), 10.0);
            // Upstairs: two bedrooms' worth of beds, a writing desk and wardrobes.
            bed(bp, up + floor(ix - 0.6, -iz + 1.1), false, blanket);
            bed(bp, up + floor(ux + 1.3, -iz + 1.1), false, 0x3a5a8a);
            chest(bp, up + floor(ix - 0.6, -iz + 2.55), true);
            wardrobe(bp, up + floor(ix - 0.35, iz - 1.2), Vec3::NEG_X);
            wardrobe(bp, up + floor(ux + 1.0, iz - 0.35), Vec3::NEG_Z);
            table(bp, up + floor(0.8, iz - 0.7), 0.6, 0.35);
            stool(bp, up + floor(0.8, iz - 1.3));
            candle(bp, up + Vec3::new(1.1, 0.79, iz - 0.7), warm);
            rug(bp, up + floor((ux + ix) / 2.0, 0.3), 1.2, 1.4, blanket);
            hanging_lantern(bp, up + Vec3::new((ux + ix) / 2.0, 3.0, 0.0), 8.0);
        }
        (BuildingKind::Tavern, _) => {
            hearth(bp, b, warm);
            // The bar across the back, kegs on the back wall and bottles on shelves above them.
            let (bx0, bx1) = (-ix + 2.0, 1.4);
            let bar = Vec3::new((bx0 + bx1) / 2.0, 0.0, -iz + 1.9);
            counter(bp, bar, (bx1 - bx0) / 2.0, 1.0);
            for k in 0..3 {
                bp.deco(Vec3::new(bx0 + 0.8 + k as f32 * 0.9, 1.15, bar.z), Vec3::new(0.06, 0.08, 0.06), 0xc0a060);
            }
            let kegs = ((bx1 - bx0) / 0.95) as i32;
            for k in 0..kegs {
                keg(bp, floor(bx0 + 0.5 + k as f32 * 0.95, -iz + 0.45), 0.0);
            }
            for (y, len) in [(1.55, (bx1 - bx0) / 2.0), (2.1, (bx1 - bx0) / 2.0 - 0.4)] {
                let c = Vec3::new(bar.x, y, -iz + 0.16);
                wall_shelf(bp, c, len);
                bottles(bp, c + Vec3::Y * 0.025, len, rng);
            }
            for k in 0..((bx1 - bx0) / 0.95) as i32 {
                stool(bp, floor(bx0 + 0.5 + k as f32 * 0.95, bar.z + 0.75));
            }
            for (x, z) in [(1.0, 2.2), (4.2, 2.0), (4.6, -1.0), (-2.6, 2.4)] {
                table(bp, floor(x, z), 0.7, 0.5);
                for (sx, sz) in [(-1.0, 0.0), (1.0, 0.0), (0.0, 1.0)] {
                    stool(bp, floor(x + sx * 1.0, z + sz * 0.85));
                }
                bp.deco(Vec3::new(x + 0.2, 0.86, z), Vec3::new(0.06, 0.08, 0.06), 0xc0a060);
            }
            barrel(bp, floor(ix - 0.45, iz - 0.5));
            barrel(bp, floor(ix - 1.2, iz - 0.45));
            bp.light(Vec3::new(0.0, height - 0.6, 0.0), [1.0, 0.8, 0.6], 10.0, true, false);
            bp.deco(Vec3::new(0.0, height - 0.55, 0.0), Vec3::new(0.6, 0.05, 0.6), DARK_WOOD);
            hanging_lantern(bp, Vec3::new(bar.x, height - 0.2, bar.z + 0.3), 7.0);
            // Rooms for travellers upstairs: beds along the back wall between board partitions.
            let mut x = ux + 1.1;
            let mut k = 0;
            while x < ix - 0.6 {
                bed(bp, up + floor(x, -iz + 1.1), false, [blanket, 0x3a5a8a, 0x5a7a3a][k % 3]);
                chest(bp, up + floor(x + 0.75, -iz + 0.45), false);
                if x + 1.3 < ix - 0.6 {
                    bp.cube(up + Vec3::new(x + 1.25, 0.0, -iz), up + Vec3::new(x + 1.33, 2.2, -iz + 2.4), PLANKS, true, PartKind::Furniture);
                }
                x += 2.6;
                k += 1;
            }
            table(bp, up + floor(2.0, iz - 1.4), 0.6, 0.45);
            stool(bp, up + floor(1.1, iz - 1.4));
            stool(bp, up + floor(2.9, iz - 1.4));
            rug(bp, up + floor(0.0, 1.2), 2.5, 0.8, 0x6a2a2a);
            hanging_lantern(bp, up + Vec3::new(-2.0, 3.0, 0.8), 8.0);
            hanging_lantern(bp, up + Vec3::new(3.0, 3.0, 0.8), 8.0);
        }
        (BuildingKind::Smithy, _) => {
            forge(bp, b, height);
            let c = Vec3::new(ix - 0.85, 0.0, -b.depth / 4.0);
            bp.prop(Vec3::new(c.x - 2.3, 0.0, c.z), Vec3::new(0.45, 0.42, 0.25), std::f32::consts::FRAC_PI_2, PropShape::Anvil, true);
            bp.prop(floor(-1.8, 1.6), Vec3::new(0.4, 0.5, 0.3), 0.4, PropShape::Grindstone, true);
            // Tool rack and finished blades on the left wall.
            bp.furniture(Vec3::new(-ix + 0.25, 1.0, 0.0), Vec3::new(0.15, 1.0, 1.2), DARK_WOOD);
            for k in -2..=2 {
                bp.deco(Vec3::new(-ix + 0.45, 1.2, k as f32 * 0.45), Vec3::new(0.03, 0.6, 0.05), 0x9aa0a8);
                bp.deco(Vec3::new(-ix + 0.45, 1.85, k as f32 * 0.45), Vec3::new(0.04, 0.05, 0.14), 0x6a4a2c);
            }
            table(bp, floor(-1.0, -iz + 0.6), 0.9, 0.4);
            for (k, color) in [0x3c3c40, 0x6a4a2c, 0x3c3c40].iter().enumerate() {
                bp.deco(Vec3::new(-1.6 + k as f32 * 0.5, 0.82, -iz + 0.6), Vec3::new(0.18, 0.03, 0.05), *color);
            }
            barrel(bp, floor(ix - 0.5, iz - 0.6));
            crate_box(bp, floor(-ix + 0.5, iz - 0.6), 0.1);
            crate_box(bp, floor(-ix + 1.3, iz - 0.55), -0.2);
            crate_box(bp, floor(-ix + 0.55, iz - 0.6) + Vec3::Y * 0.7, 0.3);
            // Iron bars stacked by the anvil.
            for k in 0..4 {
                bp.deco(Vec3::new(c.x - 3.1, 0.05 + (k / 2) as f32 * 0.07, c.z + 0.9 + (k % 2) as f32 * 0.12), Vec3::new(0.3, 0.03, 0.05), 0x5a5a60);
            }
        }
        (BuildingKind::Shop, _) => {
            hearth(bp, b, warm);
            // The shopkeeper's counter across the room, goods on it and on shelves behind.
            let cx0 = well.map_or(-ix + 0.6, |s| s.x1 + 0.9);
            let cx1 = ix - 1.6;
            let counter_at = Vec3::new((cx0 + cx1) / 2.0, 0.0, 0.2);
            counter(bp, counter_at, (cx1 - cx0) / 2.0, 1.0);
            let top = 1.09;
            bp.deco(Vec3::new(counter_at.x - 0.6, top + 0.03, 0.2), Vec3::new(0.2, 0.03, 0.12), 0xa08040);
            bp.deco(Vec3::new(counter_at.x - 0.6, top + 0.2, 0.2), Vec3::new(0.015, 0.17, 0.015), 0xa08040);
            for k in 0..3 {
                bp.deco(Vec3::new(counter_at.x + 0.3 + k as f32 * 0.28, top + 0.05, 0.15), Vec3::new(0.11, 0.05, 0.07), 0xc89a58);
            }
            bottles(bp, Vec3::new(counter_at.x + 1.2, top, 0.25), 0.25, rng);
            shelf(bp, floor(-1.0, -iz + 0.2), true, rng);
            shelf(bp, floor(1.0, -iz + 0.2), true, rng);
            // Customers' side: barrels, crates and sacks of goods, a display table.
            crate_box(bp, floor(ix - 0.5, iz - 0.55), 0.15);
            crate_box(bp, floor(ix - 0.5, iz - 0.55) + Vec3::Y * 0.7, -0.2);
            crate_box(bp, floor(ix - 1.3, iz - 0.5), 0.0);
            sack(bp, floor(ix - 0.45, 1.3));
            sack(bp, floor(ix - 0.5, 1.85));
            barrel(bp, floor(ix - 1.2, 1.4));
            table(bp, floor(1.0, 2.2), 0.6, 0.4);
            for k in 0..3 {
                bp.deco(Vec3::new(0.6 + k as f32 * 0.4, 0.85, 2.2), Vec3::new(0.12, 0.08, 0.2), [0x8a2f2f, 0x2f5a8a, 0xd8cca0][k]);
            }
            rug(bp, floor(door_x, iz - 1.2), 0.7, 0.5, blanket);
            hanging_lantern(bp, Vec3::new(0.5, height - 0.3, 0.8), 8.0);
            // The shopkeeper lives upstairs, with the spare stock.
            bed(bp, up + floor(ix - 0.6, -iz + 1.1), false, blanket);
            chest(bp, up + floor(ix - 0.6, -iz + 2.55), true);
            wardrobe(bp, up + floor(ux + 0.9, iz - 0.35), Vec3::NEG_Z);
            crate_box(bp, up + floor(ix - 0.5, iz - 0.5), 0.1);
            crate_box(bp, up + floor(ix - 1.3, iz - 0.5), -0.1);
            sack(bp, up + floor(ix - 0.5, iz - 1.3));
            rug(bp, up + floor((ux + ix) / 2.0, 0.0), 0.9, 1.1, blanket);
            hanging_lantern(bp, up + Vec3::new((ux + ix) / 2.0, 3.0, 0.0), 7.0);
        }
        (BuildingKind::Hall, _) => {
            hearth(bp, b, warm);
            table(bp, floor(0.0, 0.3), 0.8, 2.8);
            for k in -3..=3 {
                stool(bp, floor(-1.2, 0.3 + k as f32 * 0.8));
                stool(bp, floor(1.2, 0.3 + k as f32 * 0.8));
            }
            bp.furniture(Vec3::new(0.0, 0.15, -iz + 1.0), Vec3::new(1.5, 0.15, 0.8), STONE);
            bp.furniture(Vec3::new(0.0, 0.8, -iz + 0.9), Vec3::new(0.45, 0.5, 0.4), DARK_WOOD);
            bp.furniture(Vec3::new(0.0, 1.5, -iz + 0.6), Vec3::new(0.45, 0.5, 0.1), DARK_WOOD);
            for x in [-2.5, 2.5] {
                bp.deco(Vec3::new(x, 2.4, -iz + 0.05), Vec3::new(0.5, 1.2, 0.03), BANNER_RED);
            }
            rug(bp, floor(0.0, 0.3), 1.6, 3.6, 0x6a2a2a);
            bp.light(Vec3::new(0.0, height - 0.8, 0.0), [1.0, 0.8, 0.6], 11.0, true, false);
        }
        (BuildingKind::Temple, _) => {
            bp.furniture(Vec3::new(0.0, 0.5, -iz + 1.2), Vec3::new(1.0, 0.5, 0.5), 0xd8d0c0);
            bp.deco(Vec3::new(0.0, 1.05, -iz + 1.2), Vec3::new(0.8, 0.05, 0.4), 0xe8e0f0);
            for x in [-0.7, 0.7] {
                bp.glow(Vec3::new(x, 1.25, -iz + 1.2), Vec3::new(0.04, 0.15, 0.04), 0xfff4d0);
            }
            for row in 0..5 {
                for x in [-1.8, 1.8] {
                    bp.furniture(Vec3::new(x, 0.25, -iz + 3.2 + row as f32 * 1.5), Vec3::new(1.2, 0.25, 0.25), DARK_WOOD);
                }
            }
            rug(bp, floor(0.0, 1.0), 0.6, iz - 1.0, 0x3a4a8a);
            bp.light(Vec3::new(0.0, 1.6, -iz + 1.6), [1.0, 0.85, 0.6], 10.0, true, true);
            bp.light(Vec3::new(0.0, height - 0.8, 2.0), [0.9, 0.8, 0.7], 9.0, true, false);
        }
    }
}

/// Awning cloth for market stalls.
pub const STALL_CLOTH: [u32; 6] = [0xb04040, 0x3a5a9a, 0xc09a3a, 0x3a8a5a, 0x8a4a8a, 0xd07a30];

/// Parts for small props in the streets, in the prop's local frame. `variant` picks between looks.
pub fn prop(kind: PropKind, variant: u32) -> Blueprint {
    let mut bp = Blueprint::default();
    let ext = PartKind::Exterior;
    match kind {
        PropKind::Well => {
            for k in 0..8 {
                let a = k as f32 / 8.0 * std::f32::consts::TAU;
                bp.rotated(Vec3::new(a.cos() * 1.1, 0.45, a.sin() * 1.1), Vec3::new(0.2, 0.45, 0.48), -a, STONE, true, ext);
            }
            bp.cube(Vec3::new(-0.9, 0.0, -0.9), Vec3::new(0.9, 0.2, 0.9), 0x2a4a6a, false, ext);
            for x in [-1.1, 1.1] {
                bp.cube(Vec3::new(x - 0.08, 0.9, -0.08), Vec3::new(x + 0.08, 2.6, 0.08), TIMBER, false, ext);
            }
            bp.cube(Vec3::new(-1.2, 2.5, -0.06), Vec3::new(1.2, 2.62, 0.06), TIMBER, false, ext);
            for side in [1.0f32, -1.0] {
                bp.add(Shape::Box(Vec3::new(1.4, 0.06, 0.8)), Vec3::new(0.0, 2.85, side * 0.55), Quat::from_rotation_x(side * 0.6), 0x8c4a32, false, PartKind::Roof);
            }
            bp.cube(Vec3::new(-0.15, 1.6, -0.15), Vec3::new(0.15, 1.9, 0.15), 0x7a5230, false, ext);
        }
        PropKind::Stall => {
            let n = STALL_CLOTH.len() as u32;
            let cloth = STALL_CLOTH[(variant % n) as usize];
            let goods = (variant / n % 4) as u8;
            bp.prop(Vec3::ZERO, Vec3::new(1.4, 1.25, 1.05), 0.0, PropShape::Stall { cloth, goods }, true);
        }
        PropKind::Lamp => {
            bp.cube(Vec3::new(-0.08, 0.0, -0.08), Vec3::new(0.08, 2.8, 0.08), DARK_WOOD, true, ext);
            bp.cube(Vec3::new(-0.04, 2.7, -0.04), Vec3::new(0.45, 2.78, 0.04), DARK_WOOD, false, ext);
            bp.glow(Vec3::new(0.42, 2.46, 0.0), Vec3::new(0.12, 0.16, 0.12), 0xffd28a);
            bp.light(Vec3::new(0.42, 2.3, 0.0), [1.0, 0.75, 0.45], 11.0, false, true);
        }
        PropKind::Barrel => barrel(&mut bp, Vec3::ZERO),
        PropKind::Crate => {
            crate_box(&mut bp, Vec3::ZERO, 0.0);
            if variant % 3 == 0 {
                crate_box(&mut bp, Vec3::Y * 0.7, 0.35);
            }
        }
        PropKind::Bench => {
            bp.cube(Vec3::new(-0.9, 0.42, -0.2), Vec3::new(0.9, 0.5, 0.2), PLANKS, true, ext);
            for x in [-0.75, 0.75] {
                bp.cube(Vec3::new(x - 0.06, 0.0, -0.18), Vec3::new(x + 0.06, 0.42, 0.18), DARK_WOOD, true, ext);
            }
        }
    }
    for p in &mut bp.parts {
        if p.kind == PartKind::Furniture {
            p.kind = ext;
        }
    }
    bp
}

// --- around the town --------------------------------------------------------------------------------------------

/// Height of the town wall's walkway above the ground.
pub const WALL_HEIGHT: f32 = 7.0;
/// Thickness of the town wall.
pub const WALL_THICKNESS: f32 = 2.4;
const SLIT: u32 = 0x1a1714;

pub fn structure(s: &Structure) -> Blueprint {
    match &s.kind {
        StructureKind::Wall { length, pieces } => town_wall(*length, pieces),
        StructureKind::Tower { low, roofed } => tower(*low, *roofed),
        StructureKind::Gate { low } => gatehouse(*low, s.seed),
        StructureKind::Bridge { length, ground, wet } => bridge(*length, ground, *wet),
        StructureKind::Mine => mine(s.seed),
    }
}

/// A stretch of curtain wall with a walkway, a crenellated parapet on the outside and a battered foot. Each piece
/// stands on its own ground, so the top steps with the land.
fn town_wall(length: f32, pieces: &[Option<(f32, f32)>]) -> Blueprint {
    let mut bp = Blueprint::default();
    let ext = PartKind::Exterior;
    let t = WALL_THICKNESS / 2.0;
    let piece = length / pieces.len().max(1) as f32;
    for (j, p) in pieces.iter().enumerate() {
        let Some((low, mean)) = *p else { continue };
        let (x0, x1) = (j as f32 * piece, (j + 1) as f32 * piece + 0.02);
        let top = ((mean + WALL_HEIGHT) * 2.0).round() / 2.0;
        let bottom = low - 1.5;
        bp.cube(Vec3::new(x0, bottom, -t - 0.35), Vec3::new(x1, low + 1.0, t + 0.35), STONE, true, ext);
        bp.cube(Vec3::new(x0, bottom, -t), Vec3::new(x1, top, t), STONE_WALL, true, ext);
        bp.cube(Vec3::new(x0, top - 0.25, t), Vec3::new(x1, top, t + 0.12), STONE, false, ext);
        bp.cube(Vec3::new(x0, top, t - 0.5), Vec3::new(x1, top + 1.1, t), STONE_WALL, true, ext);
        bp.cube(Vec3::new(x0, top, -t), Vec3::new(x1, top + 0.45, -t + 0.35), STONE_WALL, true, ext);
        let m = (piece / 1.6).round().max(1.0) as i32;
        for k in 0..m {
            let cx = x0 + (k as f32 + 0.5) * piece / m as f32;
            bp.cube(Vec3::new(cx - 0.38, top + 1.1, t - 0.5), Vec3::new(cx + 0.38, top + 1.8, t), STONE_WALL, false, ext);
        }
    }
    bp
}

fn prism(bp: &mut Blueprint, radius: f32, y0: f32, y1: f32, color: u32, solid: bool) {
    let shape = Shape::Prism { sides: 8, radius, half_h: (y1 - y0) / 2.0 };
    bp.add(shape, Vec3::Y * (y0 + y1) / 2.0, Quat::from_rotation_y(-std::f32::consts::FRAC_PI_8), color, solid, PartKind::Exterior);
}

/// A round (eight sided) tower on the wall, with a conical roof or open battlements and a flag.
fn tower(low: f32, roofed: bool) -> Blueprint {
    let mut bp = Blueprint::default();
    let ext = PartKind::Exterior;
    let r = 3.8f32;
    let top = WALL_HEIGHT + 4.5;
    let bottom = low - 1.5;
    let apothem = r * (std::f32::consts::FRAC_PI_8).cos();
    prism(&mut bp, r + 0.45, bottom, low + 1.2, STONE, true);
    prism(&mut bp, r, bottom, top, STONE_WALL, true);
    prism(&mut bp, r + 0.4, top - 0.4, top, STONE, false);
    prism(&mut bp, r + 0.4, top, top + 1.0, STONE_WALL, true);
    let face = |a: f32, out: f32, y: f32| Vec3::new(a.sin() * out, y, a.cos() * out);
    if roofed {
        bp.add(Shape::Cone { sides: 8, radius: r + 1.0, height: 6.5 }, Vec3::Y * (top + 0.9), Quat::from_rotation_y(-std::f32::consts::FRAC_PI_8), SLATE, false, PartKind::Roof);
        bp.cube(Vec3::new(-0.05, top + 7.2, -0.05), Vec3::new(0.05, top + 8.4, 0.05), IRON, false, ext);
        bp.cube(Vec3::new(-0.12, top + 8.3, -0.12), Vec3::new(0.12, top + 8.55, 0.12), GOLD, false, ext);
    } else {
        let ap = (r + 0.4) * (std::f32::consts::FRAC_PI_8).cos() - 0.25;
        for k in 0..8 {
            let a = k as f32 * std::f32::consts::FRAC_PI_4;
            bp.rotated(face(a, ap, top + 1.35), Vec3::new(0.45, 0.35, 0.25), a, STONE_WALL, false, ext);
        }
        bp.cube(Vec3::new(-0.06, top + 1.0, -0.06), Vec3::new(0.06, top + 6.0, 0.06), DARK_WOOD, false, ext);
        bp.cube(Vec3::new(0.06, top + 4.8, -0.02), Vec3::new(1.5, top + 5.8, 0.02), BANNER_RED, false, ext);
    }
    // Arrow slits on the outer half, a door on the town side.
    for a in [0.0f32, 0.785, -0.785, 1.571, -1.571] {
        for y in [3.0f32, 6.5, top - 2.0] {
            if y < low + 1.5 {
                continue;
            }
            bp.rotated(face(a, apothem + 0.01, y), Vec3::new(0.08, 0.5, 0.03), a, SLIT, false, ext);
        }
    }
    let pi = std::f32::consts::PI;
    bp.rotated(face(pi, apothem + 0.03, 1.3), Vec3::new(0.65, 1.3, 0.05), pi, DARK_WOOD, false, ext);
    bp.rotated(face(pi, apothem + 0.06, 2.75), Vec3::new(0.85, 0.15, 0.08), pi, STONE, false, ext);
    bp
}

/// A gatehouse: two square towers either side of an arched passage, a raised portcullis, gates standing open,
/// banners and torches.
fn gatehouse(low: f32, seed: u64) -> Blueprint {
    let mut rng = Rng::new(seed);
    let mut bp = Blueprint::default();
    let ext = PartKind::Exterior;
    let top = WALL_HEIGHT + 3.0;
    let bottom = low - 1.5;
    let (pw, z0, z1) = (2.7f32, -3.0f32, 3.4f32);
    let banner = [BANNER_RED, BANNER_BLUE, BANNER_GREEN][(rng.next_u64() % 3) as usize];
    for side in [-1.0f32, 1.0] {
        let (x0, x1) = (side * pw, side * (pw + 3.7));
        bp.cube(Vec3::new(x0, bottom, z0), Vec3::new(x1, top, z1), STONE_WALL, true, ext);
        bp.cube(Vec3::new(x0, bottom, z0 - 0.3), Vec3::new(x1 + side * 0.3, low + 1.0, z1 + 0.3), STONE, true, ext);
        // Corbelled parapet with merlons.
        bp.cube(Vec3::new(x0, top - 0.35, z0 - 0.15), Vec3::new(x1 + side * 0.15, top, z1 + 0.15), STONE, false, ext);
        bp.cube(Vec3::new(x0, top, z1 - 0.45), Vec3::new(x1 + side * 0.15, top + 1.0, z1 + 0.15), STONE_WALL, true, ext);
        bp.cube(Vec3::new(x0, top, z0 - 0.15), Vec3::new(x1 + side * 0.15, top + 1.0, z0 + 0.45), STONE_WALL, true, ext);
        bp.cube(Vec3::new(x1 - side * 0.45, top, z0), Vec3::new(x1 + side * 0.15, top + 1.0, z1), STONE_WALL, true, ext);
        for k in 0..3 {
            let cx = side * (pw + 0.6 + k as f32 * 1.25);
            bp.cube(Vec3::new(cx - 0.35, top + 1.0, z1 - 0.45), Vec3::new(cx + 0.35, top + 1.7, z1 + 0.15), STONE_WALL, false, ext);
        }
        for k in 0..5 {
            let cz = z0 + 0.6 + k as f32 * 1.3;
            bp.cube(Vec3::new(x1 - side * 0.45, top + 1.0, cz - 0.35), Vec3::new(x1 + side * 0.15, top + 1.7, cz + 0.35), STONE_WALL, false, ext);
        }
        let sx = side * (pw + 1.85);
        for y in [2.6f32, 5.6] {
            bp.cube(Vec3::new(sx - 0.07, y - 0.55, z1 - 0.02), Vec3::new(sx + 0.07, y + 0.55, z1 + 0.03), SLIT, false, ext);
        }
        // A banner on each tower's face.
        bp.cube(Vec3::new(sx - 0.7, top - 0.65, z1 + 0.02), Vec3::new(sx + 0.7, top - 0.55, z1 + 0.14), DARK_WOOD, false, ext);
        bp.cube(Vec3::new(sx - 0.55, top - 3.6, z1 + 0.04), Vec3::new(sx + 0.55, top - 0.6, z1 + 0.08), banner, false, ext);
        bp.cube(Vec3::new(sx - 0.2, top - 2.4, z1 + 0.08), Vec3::new(sx + 0.2, top - 1.8, z1 + 0.1), GOLD, false, ext);
        // Torches beside the arch, outside and in.
        let tx = side * (pw + 0.6);
        bp.prop(Vec3::new(tx, 2.9, z1 + 0.2), Vec3::new(0.1, 0.25, 0.2), 0.0, PropShape::Torch, false);
        bp.light(Vec3::new(tx, 3.27, z1 + 0.4), [1.0, 0.68, 0.36], 9.0, false, true);
        bp.prop(Vec3::new(tx, 2.9, z0 - 0.2), Vec3::new(0.1, 0.25, 0.2), std::f32::consts::PI, PropShape::Torch, false);
        bp.light(Vec3::new(tx, 3.27, z0 - 0.4), [1.0, 0.68, 0.36], 9.0, false, true);
        // The gates, swung open against the passage walls.
        bp.cube(Vec3::new(side * (pw - 0.12), 0.0, -2.2), Vec3::new(side * (pw - 0.02), 3.9, 0.5), DARK_WOOD, true, ext);
        for y in [0.6f32, 1.9, 3.2] {
            bp.cube(Vec3::new(side * (pw - 0.16), y - 0.05, -2.2), Vec3::new(side * (pw - 0.1), y + 0.05, 0.5), IRON, false, ext);
        }
    }
    // The block over the passage, with a round arch under it.
    let block_top = WALL_HEIGHT + 1.2;
    let (iz0, iz1) = (z0 + 0.4, z1 - 0.4);
    let crown = 5.4f32;
    bp.cube(Vec3::new(-pw, crown, iz0), Vec3::new(pw, block_top, iz1), STONE_WALL, true, ext);
    let spring = crown - pw;
    let n = 8;
    for k in 0..n {
        let (xa, xb) = (-pw + k as f32 * 2.0 * pw / n as f32, -pw + (k + 1) as f32 * 2.0 * pw / n as f32);
        let edge = if xa.abs() > xb.abs() { xa } else { xb };
        let y = spring + (pw * pw - edge * edge).max(0.0).sqrt();
        bp.cube(Vec3::new(xa, y, iz0), Vec3::new(xb, crown, iz1), STONE_WALL, true, ext);
    }
    for zf in [iz1 + 0.05, iz0 - 0.05] {
        let ring = pw + 0.3;
        for k in 0..11 {
            let phi = std::f32::consts::PI * (k as f32 + 0.5) / 11.0;
            let half_t = std::f32::consts::PI * ring / 11.0 / 2.0 - 0.03;
            let c = Vec3::new(phi.cos() * ring, spring + phi.sin() * ring, zf);
            let size = if k == 5 { Vec3::new(half_t + 0.04, 0.4, 0.1) } else { Vec3::new(half_t, 0.3, 0.08) };
            bp.add(Shape::Box(size), c, Quat::from_rotation_z(phi + std::f32::consts::FRAC_PI_2), STONE, false, ext);
        }
    }
    // The portcullis, raised: its bottom bars and spikes show under the arch.
    let zp = iz1 - 0.8;
    for k in -4..=4 {
        let x = k as f32 * 0.42;
        let y = spring + (pw * pw - x * x).max(0.0).sqrt();
        bp.cube(Vec3::new(x - 0.04, y - 0.75, zp - 0.04), Vec3::new(x + 0.04, y + 0.1, zp + 0.04), IRON, false, ext);
    }
    bp.cube(Vec3::new(-1.45, crown - 0.5, zp - 0.05), Vec3::new(1.45, crown - 0.42, zp + 0.05), IRON, false, ext);
    // Parapet over the passage.
    bp.cube(Vec3::new(-pw, block_top, iz1 - 0.45), Vec3::new(pw, block_top + 1.0, iz1), STONE_WALL, true, ext);
    bp.cube(Vec3::new(-pw, block_top, iz0), Vec3::new(pw, block_top + 0.45, iz0 + 0.35), STONE_WALL, true, ext);
    for k in 0..4 {
        let cx = -pw + 0.7 + k as f32 * 1.35;
        bp.cube(Vec3::new(cx - 0.35, block_top + 1.0, iz1 - 0.45), Vec3::new(cx + 0.35, block_top + 1.7, iz1), STONE_WALL, false, ext);
    }
    bp
}

/// A stone bridge along z: arches over the water on piers with cutwaters, abutments on the banks, a cobbled deck
/// that rises from the banks and parapets on both sides. The origin is on the water surface.
fn bridge(length: f32, ground: &[f32], wet: (f32, f32)) -> Blueprint {
    let mut bp = Blueprint::default();
    let ext = PartKind::Exterior;
    let half = length / 2.0;
    let g = |z: f32| -> f32 {
        let t = (z + half).clamp(0.0, (ground.len() - 1) as f32);
        let i = (t.floor() as usize).min(ground.len().saturating_sub(2));
        let f = t - i as f32;
        ground[i] * (1.0 - f) + ground[(i + 1).min(ground.len() - 1)] * f
    };
    let ends = (g(-half), g(half));
    let crown = ends.0.max(ends.1).max(2.4) + 0.6;
    let deck = |z: f32| crown.min(ends.0 + (z + half) * 0.2).min(ends.1 + (half - z) * 0.2).max(g(z) + 0.25);
    // Arches between the banks.
    let (a0, a1) = ((wet.0 - 2.5).max(-half + 2.0), (wet.1 + 2.5).min(half - 2.0));
    let spans = ((a1 - a0) / 10.0).ceil().max(1.0) as usize;
    let span_len = (a1 - a0) / spans as f32;
    let pier = 1.4f32;
    let spring = 0.3f32;
    let arches: Vec<(f32, f32, f32)> = (0..spans)
        .map(|k| {
            let s0 = a0 + k as f32 * span_len + if k > 0 { pier / 2.0 } else { 0.0 };
            let s1 = a0 + (k + 1) as f32 * span_len - if k + 1 < spans { pier / 2.0 } else { 0.0 };
            let c = (s0 + s1) / 2.0;
            let hw = (s1 - s0) / 2.0;
            let lowest = (0..=8).map(|i| deck(s0 + (s1 - s0) * i as f32 / 8.0)).fold(f32::MAX, f32::min);
            let rise = hw.min(lowest - 1.0 - spring).max(0.5);
            (c, hw, rise)
        })
        .collect();
    let under = |z: f32| arches.iter().find(|(c, hw, _)| (z - c).abs() < *hw).map(|(c, hw, rise)| spring + rise * (1.0 - ((z - c) / hw).powi(2)).max(0.0).sqrt());

    let slice = 0.8f32;
    let count = (length / slice).ceil() as usize;
    for i in 0..count {
        let (z0, z1) = (-half + i as f32 * slice, (-half + (i + 1) as f32 * slice).min(half));
        let zc = (z0 + z1) / 2.0;
        let top = deck(zc);
        let bottom = match under(zc) {
            Some(y) if y > g(zc) + 0.3 => y,
            _ if (a0..a1).contains(&zc) => g(zc).min(-2.0) - 1.0,
            _ => g(zc) - 1.2,
        };
        bp.cube(Vec3::new(-2.9, bottom, z0), Vec3::new(2.9, top - 0.15, z1 + 0.01), STONE_WALL, true, ext);
        bp.cube(Vec3::new(-2.5, top - 0.15, z0), Vec3::new(2.5, top, z1 + 0.01), COBBLE, true, ext);
        for side in [-1.0f32, 1.0] {
            bp.cube(Vec3::new(side * 2.5, top - 0.15, z0), Vec3::new(side * 2.9, top + 0.95, z1 + 0.01), STONE_WALL, true, ext);
            bp.cube(Vec3::new(side * 2.45, top + 0.95, z0), Vec3::new(side * 2.98, top + 1.08, z1 + 0.01), STONE, false, ext);
        }
    }
    // Arch rings of wedge stones on both faces.
    for &(c, hw, rise) in &arches {
        let pts: Vec<Vec3> = (0..=12)
            .map(|k| {
                let phi = std::f32::consts::PI * k as f32 / 12.0;
                Vec3::new(0.0, spring + phi.sin() * rise, c + phi.cos() * hw)
            })
            .collect();
        for side in [-1.0f32, 1.0] {
            for w in pts.windows(2) {
                let mid = (w[0] + w[1]) / 2.0;
                let d = w[1] - w[0];
                let out = Vec3::new(0.0, mid.y - spring, (mid.z - c) * rise / hw.max(0.01)).normalize_or_zero() * 0.28;
                let rot = Quat::from_rotation_arc(Vec3::Z, d.normalize());
                bp.add(Shape::Box(Vec3::new(0.06, 0.28, d.length() / 2.0 - 0.02)), Vec3::new(side * 2.93, mid.y + out.y, mid.z + out.z), rot, STONE, false, ext);
            }
        }
    }
    // Piers between the arches, with pointed cutwaters both ways.
    for k in 1..spans {
        let zp = a0 + k as f32 * span_len;
        let foot = g(zp).min(-2.0) - 1.0;
        for side in [-1.0f32, 1.0] {
            let c = Vec3::new(side * 2.9, (foot + spring + 1.0) / 2.0, zp);
            bp.rotated(c, Vec3::new(0.62, (spring + 1.0 - foot) / 2.0, 0.62), std::f32::consts::FRAC_PI_4, STONE_WALL, true, ext);
            bp.rotated(Vec3::new(side * 2.9, spring + 1.08, zp), Vec3::new(0.66, 0.1, 0.66), std::f32::consts::FRAC_PI_4, STONE, false, ext);
        }
    }
    // Posts at both ends.
    for z in [-half + 0.35, half - 0.35] {
        let top = deck(z);
        for side in [-1.0f32, 1.0] {
            bp.cube(Vec3::new(side * 2.4, top - 0.2, z - 0.35), Vec3::new(side * 3.05, top + 1.5, z + 0.35), STONE, true, ext);
        }
    }
    bp
}

/// A mine entrance in a hillside rising towards -z: a timbered portal over a dark tunnel, stone wing walls, rails
/// with an ore cart, ore and timber stacked outside, a lantern.
fn mine(seed: u64) -> Blueprint {
    let mut bp = Blueprint::default();
    let (ext, cave) = (PartKind::Exterior, PartKind::Cave);
    let rock = 0x4a4038;
    // The tunnel: dark rock lit only by its lantern, ending in darkness.
    bp.cube(Vec3::new(-2.3, -0.4, -4.8), Vec3::new(2.3, 0.0, 0.0), rock, true, cave);
    for side in [-1.0f32, 1.0] {
        bp.cube(Vec3::new(side * 1.9, 0.0, -4.8), Vec3::new(side * 2.4, 3.1, 0.0), rock, true, cave);
    }
    bp.cube(Vec3::new(-2.4, 3.0, -4.8), Vec3::new(2.4, 3.5, 0.0), rock, true, cave);
    bp.cube(Vec3::new(-1.9, 0.0, -4.8), Vec3::new(1.9, 3.0, -4.4), 0x0c0a09, true, cave);
    for z in [-1.5f32, -3.1] {
        for side in [-1.0f32, 1.0] {
            bp.cube(Vec3::new(side * 1.7 - 0.12, 0.0, z - 0.12), Vec3::new(side * 1.7 + 0.12, 2.75, z + 0.12), DARK_WOOD, false, cave);
        }
        bp.cube(Vec3::new(-1.9, 2.75, z - 0.14), Vec3::new(1.9, 3.0, z + 0.14), DARK_WOOD, false, cave);
    }
    bp.prop(Vec3::new(0.0, 2.3, -2.3), Vec3::new(0.15, 0.225, 0.15), 0.0, PropShape::Lantern, false);
    bp.light(Vec3::new(0.0, 2.35, -2.3), [1.0, 0.7, 0.4], 6.0, true, true);
    // The portal frame.
    for side in [-1.0f32, 1.0] {
        bp.cube(Vec3::new(side * 1.75, -0.2, 0.0), Vec3::new(side * 2.15, 3.2, 0.4), TIMBER, true, ext);
        bp.add(Shape::Box(Vec3::new(0.07, 0.45, 0.07)), Vec3::new(side * 1.5, 2.9, 0.2), Quat::from_rotation_z(side * 0.8), TIMBER, false, ext);
    }
    bp.cube(Vec3::new(-2.6, 3.2, -0.05), Vec3::new(2.6, 3.6, 0.45), TIMBER, false, ext);
    bp.cube(Vec3::new(-2.9, 3.6, -0.15), Vec3::new(2.9, 3.85, 0.3), DARK_WOOD, false, ext);
    bp.cube(Vec3::new(-2.8, 3.85, -0.4), Vec3::new(2.8, 5.4, -0.1), PLANKS, false, ext);
    // Rock outcrops over and around the tunnel, so the entrance is dug into the hill.
    for (x, y, z, size) in [(0.0f32, 3.2f32, -5.0f32, 10.0f32), (-5.2, 0.2, -2.6, 6.5), (5.2, 0.2, -2.8, 7.0), (-2.0, 2.5, -11.0, 11.0)] {
        bp.prop(Vec3::new(x, y, z), Vec3::splat(size * 0.45), x + z, PropShape::Rock { size }, true);
    }
    // Dry stone wing walls holding the hill back.
    for side in [-1.0f32, 1.0] {
        let yaw = side * 0.65;
        let dir = Vec3::new(yaw.sin(), 0.0, yaw.cos());
        for (t, height) in [(0.9f32, 3.8f32), (2.7, 2.2)] {
            let c = Vec3::new(side * 2.45, 0.0, 0.0) + dir * t;
            bp.rotated(Vec3::new(c.x, (height - 1.5) / 2.0, c.z), Vec3::new(0.45, (height + 1.5) / 2.0, 0.92), yaw, STONE, true, ext);
        }
    }
    // Rails on sleepers from deep inside out onto the spoil ground.
    let mut z = -4.2;
    while z < 9.0 {
        let kind = if z < 0.0 { cave } else { ext };
        bp.cube(Vec3::new(-0.75, -0.2, z - 0.1), Vec3::new(0.75, 0.08, z + 0.1), DARK_WOOD, false, kind);
        z += 0.6;
    }
    for side in [-1.0f32, 1.0] {
        bp.cube(Vec3::new(side * 0.5 - 0.04, 0.08, -4.3), Vec3::new(side * 0.5 + 0.04, 0.16, 0.0), IRON, false, cave);
        bp.cube(Vec3::new(side * 0.5 - 0.04, 0.08, 0.0), Vec3::new(side * 0.5 + 0.04, 0.16, 9.1), IRON, false, ext);
    }
    bp.prop(Vec3::new(0.0, 0.16, 3.0), Vec3::new(0.55, 0.5, 0.8), 0.0, PropShape::OreCart, true);
    // Outside: ore, spoil, timber for props, crates, and a lantern on the portal.
    bp.prop(Vec3::new(-3.4, -0.1, 5.4), Vec3::new(1.1, 0.6, 1.1), 0.0, PropShape::OrePile, true);
    for (x, z, size) in [(-5.8f32, 7.6f32, 1.6f32), (-6.8, 5.8, 1.1), (-4.6, 9.2, 0.9)] {
        bp.prop(Vec3::new(x, -0.3, z), Vec3::splat(size * 0.6), (seed % 7) as f32 + x, PropShape::Rock { size }, true);
    }
    bp.prop(Vec3::new(3.8, 0.0, 5.6), Vec3::new(1.2, 0.5, 0.6), 0.3, PropShape::LogPile, true);
    crate_box(&mut bp, Vec3::new(2.7, 0.0, 7.4), 0.2);
    crate_box(&mut bp, Vec3::new(3.5, 0.0, 7.8), -0.3);
    crate_box(&mut bp, Vec3::new(2.75, 0.7, 7.45), 0.5);
    bp.prop(Vec3::new(0.0, 2.75, 0.55), Vec3::new(0.15, 0.225, 0.15), 0.0, PropShape::Lantern, false);
    bp.cube(Vec3::new(-0.02, 3.2, 0.5), Vec3::new(0.02, 3.25, 0.6), IRON, false, ext);
    bp.light(Vec3::new(0.0, 2.9, 0.9), [1.0, 0.7, 0.4], 9.0, false, true);
    // A sign by the rails.
    bp.cube(Vec3::new(1.85, -0.3, 9.4), Vec3::new(2.0, 2.0, 9.55), DARK_WOOD, true, ext);
    bp.cube(Vec3::new(1.2, 1.45, 9.56), Vec3::new(2.6, 1.95, 9.62), PLANKS, false, ext);
    for p in &mut bp.parts {
        if p.kind == PartKind::Furniture {
            p.kind = ext;
        }
    }
    bp
}
