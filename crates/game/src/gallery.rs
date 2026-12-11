//! An art review scene (LUNGJA_GALLERY): every prop and material lined up in rows near the spawn, and spots in
//! the world worth looking at (a river, a swamp, a forest, a mountain, a town street, a room).

use engine::camera::Camera;
use engine::glam::{DVec2, DVec3, Quat, Vec3, Vec4};
use engine::mesh::{MeshData, material as mat};
use engine::render::{MeshId, PointLight, Renderer};
use worldgen::blueprint::{self, CARPET_COLORS, CarpetPrint, STALL_CLOTH};
use worldgen::rng::Rng;
use worldgen::settlement::{Building, BuildingKind, HouseStyle, Settlement, Structure, StructureKind};
use worldgen::{Biome, WorldMap};

use crate::props::{self, Tree};

/// A character standing in the gallery, playing a clip.
pub struct Showcase {
    pub model: &'static str,
    pub clip: &'static str,
    pub items: &'static [&'static str],
    pub pos: DVec3,
    pub rot: Quat,
    pub height: f32,
}

pub struct Gallery {
    items: Vec<(MeshId, DVec3, Quat)>,
    /// Rigged characters, drawn by `Creatures::draw_showcase`.
    pub showcase: Vec<Showcase>,
    /// Where to stand and which way to look for each row: feet, yaw, pitch.
    pub views: Vec<(DVec3, f32, f32)>,
    pub lights: Vec<PointLight>,
}

/// Camera yaw that looks along `dir` (the game's convention).
pub fn yaw_toward(dir: DVec2) -> f32 {
    dir.x.atan2(-dir.y) as f32
}

/// Turns a prop so its front (+z) points along `dir`.
fn facing(dir: DVec2) -> Quat {
    Quat::from_rotation_y(dir.x.atan2(dir.y) as f32)
}

fn panel(color: u32, material: f32) -> MeshData {
    MeshData::cuboid(Vec3::new(0.9, 0.9, 0.1), crate::assets::rgb(color)).with_material(material).translated(Vec3::Y * 0.9)
}

impl Gallery {
    pub fn new(map: &WorldMap, renderer: &mut Renderer) -> Gallery {
        let spawn = DVec2::new(map.spawn[0] as f64, map.spawn[2] as f64);
        let town = map.settlements.first().map_or(spawn + DVec2::X * 100.0, |t| t.center);
        let away = (spawn - town).normalize_or(DVec2::Y);
        let across = DVec2::new(-away.y, away.x);
        let origin = spawn + away * 30.0;
        let toward_viewer = facing(-away);

        let torch_wall = {
            let mut m = props::brick_wall(3.0, 2.4);
            let torch = props::torch();
            m.append_transformed(&torch, Quat::IDENTITY, 1.0, Vec3::new(0.0, 1.7, 0.15), Vec3::ONE);
            m
        };
        let window_wall = {
            let mut m = MeshData::cuboid(Vec3::new(1.4, 1.3, 0.15), crate::assets::rgb(0xe6dcc3)).with_material(mat::PLASTER).translated(Vec3::Y * 1.3);
            m.append(&props::window(1.0, 1.2, 0x4a3020).translated(Vec3::new(0.0, 1.4, 0.16)));
            m
        };
        let house = |style: HouseStyle, seed: u64| {
            let (width, depth) = style.size(&mut Rng::new(seed));
            let b = Building { id: 0, kind: BuildingKind::House, style, pos: DVec3::ZERO, yaw: 0.0, width, depth, foundation: 2.0, door_drop: 0.0, seed };
            crate::town::blueprint_mesh(&blueprint::building(&b))
        };
        let structure = |kind: StructureKind| crate::town::blueprint_mesh(&blueprint::structure(&Structure { kind, pos: DVec3::ZERO, yaw: 0.0, seed: 5 }));
        let carpets: Vec<MeshData> = CarpetPrint::ALL.iter().enumerate().map(|(k, p)| props::carpet(0.8, 1.25, CARPET_COLORS[k % CARPET_COLORS.len()], *p)).collect();

        // (distance along `away`, viewing distance, pitch, spacing, items)
        let rows: Vec<(f64, f64, f32, f64, Vec<MeshData>)> = vec![
            (0.0, 24.0, 0.1, 7.0, Tree::ALL.iter().map(|t| props::tree(*t, 3)).collect()),
            (
                18.0,
                9.0,
                -0.12,
                4.5,
                vec![
                    props::rock(1.6, 1),
                    props::rock(1.6, 2).with_overlay(mat::MOSS),
                    props::rock(1.6, 3).with_overlay(mat::SNOW),
                    props::log(3.2, 4).with_overlay(mat::MOSS),
                    props::log_pile(5),
                    props::stone_wall(4.0, 6),
                ],
            ),
            (32.0, 7.5, -0.05, 3.4, vec![props::barrel(1), props::barrel(2), props::lamp_post(), torch_wall, window_wall]),
            (
                44.0,
                5.0,
                -0.55,
                2.0,
                [vec![props::table(0.8, 0.5, 1), props::bed(0x3a5a8a, 1)], carpets].concat(),
            ),
            (
                56.0,
                6.5,
                -0.5,
                2.2,
                [(0x7fa84a, mat::GRASS), (0x8a7350, mat::DIRT), (0xd8c890, mat::SAND), (0xf2f5f8, mat::SNOW_GROUND), (0x5d6b3a, mat::SWAMP), (0x9aa38c, mat::MOSS_GROUND), (0x7d776f, mat::ROCK)]
                    .iter()
                    .map(|(c, m)| props::ground_patch(1.0, *c, *m))
                    .collect(),
            ),
            (
                66.0,
                7.0,
                0.0,
                2.1,
                [
                    (0xa0523c, mat::BRICKS),
                    (0xa39d90, mat::STONE_WALL),
                    (0xe6dcc3, mat::PLASTER),
                    (0x8a6440, mat::WOOD),
                    (0xb0955a, mat::THATCH),
                    (0x8c4a32, mat::SLATE),
                    (0x3c3c40, mat::METAL),
                    (0x8fb4c8, mat::GLASS),
                ]
                .iter()
                .map(|(c, m)| panel(*c, *m))
                .collect(),
            ),
            (
                84.0,
                15.0,
                -0.2,
                2.9,
                vec![
                    props::crate_box(1),
                    props::sack(2),
                    props::keg(3),
                    props::anvil(),
                    props::grindstone(),
                    props::ore_cart(4),
                    props::ore_pile(5),
                    props::stall(STALL_CLOTH[0], 0, 1),
                    props::stall(STALL_CLOTH[1], 1, 2),
                    props::stall(STALL_CLOTH[2], 2, 3),
                    props::stall(STALL_CLOTH[3], 3, 4),
                ],
            ),
            (110.0, 26.0, 0.12, 17.0, HouseStyle::ALL.iter().enumerate().map(|(k, s)| house(*s, 11 + k as u64)).collect()),
            (
                150.0,
                34.0,
                0.2,
                18.0,
                vec![
                    structure(StructureKind::Tower { low: -0.5, roofed: true }),
                    structure(StructureKind::Gate { low: -0.5 }),
                    structure(StructureKind::Wall { length: 12.0, pieces: vec![Some((-0.5, 0.0)); 3] }),
                    structure(StructureKind::Tower { low: -0.5, roofed: false }),
                ],
            ),
            (
                180.0,
                12.0,
                0.05,
                2.8,
                vec![
                    props::dwarf_statue(5.0, 1),
                    props::brazier(),
                    props::hanging_brazier(1.5),
                    props::throne(),
                    props::armor_stand(2),
                    props::weapon_rack(),
                    props::crystal(0x5ad0ff, 3),
                    props::crystal(0xb070ff, 4),
                    props::crystal(0x60ffb0, 5),
                ],
            ),
            (
                210.0,
                13.0,
                0.15,
                3.0,
                vec![props::elven_lamp(), props::seraph_statue(4.6), props::flowers(1), props::flowers(2), props::target(), props::elven_seat()],
            ),
            (
                270.0,
                13.0,
                0.12,
                3.0,
                vec![props::orc_totem(1), props::skull_pike(2.3, 1), props::skull_pike(2.3, 4), props::bone_throne(), props::war_banner(0x8e2a1c, 2), props::war_drum(), props::cage(3)],
            ),
            (
                300.0,
                13.5,
                -0.2,
                3.6,
                vec![props::hide_rack(1), props::spike_barricade(), props::bone_pile(2), props::bonfire(3), props::roast_spit(4), props::fire_basket(), props::fire_pit(3.0, 5), props::fur_bed(6)],
            ),
            (
                330.0,
                12.0,
                0.1,
                3.0,
                vec![props::junk_totem(1), props::gibbet(), props::junk_throne(), props::loot_pile(2), props::fish_rack(3), props::scrap_heap(4), props::reeds(5)],
            ),
            (
                360.0,
                9.0,
                -0.2,
                2.4,
                vec![props::canoe(1), props::cauldron(), props::glow_shrooms(0x6affd8, 2), props::glow_shrooms(0xc88aff, 3), props::goblin_lantern(0x9aff7a), props::goblin_lantern(0xffc86a), props::bear_trap()],
            ),
        ];

        let mut items = Vec::new();
        let mut views = Vec::new();
        let mut lights = Vec::new();
        for (row, (along, view, pitch, spacing, meshes)) in rows.into_iter().enumerate() {
            let center = origin + away * along;
            let n = meshes.len();
            for (i, m) in meshes.into_iter().enumerate() {
                let p = center + across * ((i as f64 - (n as f64 - 1.0) / 2.0) * spacing);
                let y = map.height_at(p.x, p.y) as f64;
                let pos = DVec3::new(p.x, y, p.y);
                if row == 2 && i == 3 {
                    lights.push(PointLight { pos: pos + (toward_viewer * (Vec3::new(0.0, 1.7, 0.15) + props::TORCH_FLAME)).as_dvec3(), color: Vec3::new(1.0, 0.68, 0.36), radius: 8.0, indoor: false, flicker: true, everywhere: false });
                }
                if row == 2 && i == 2 {
                    lights.push(PointLight { pos: pos + (toward_viewer * Vec3::new(0.6, 2.8, 0.0)).as_dvec3(), color: Vec3::new(1.0, 0.8, 0.5), radius: 10.0, indoor: false, flicker: false, everywhere: false });
                }
                items.push((renderer.upload_mesh(&m), pos, toward_viewer));
            }
            let feet = center - away * view;
            views.push((DVec3::new(feet.x, map.height_at(feet.x, feet.y) as f64, feet.y), yaw_toward(away), pitch));
        }
        // Characters: the adventurers and the skeletons, each doing something different.
        let cast: [(&str, &str, &[&str]); 9] = [
            ("Knight", "Idle", &["1H_Sword", "Round_Shield"]),
            ("Barbarian", "Walking_A", &["2H_Axe"]),
            ("Mage", "Spellcasting", &["2H_Staff"]),
            ("Rogue", "2H_Ranged_Aiming", &["2H_Crossbow"]),
            ("Rogue_Hooded", "1H_Melee_Attack_Stab", &["Knife", "Knife_Offhand"]),
            ("Skeleton_Minion", "Walking_D_Skeletons", &["1H_Sword"]),
            ("Skeleton_Warrior", "Blocking", &["1H_Sword", "Round_Shield"]),
            ("Skeleton_Rogue", "Idle_Combat", &["2H_Crossbow"]),
            ("Skeleton_Mage", "Spellcast_Summon", &["2H_Staff"]),
        ];
        let center = origin + away * 240.0;
        let mut showcase = Vec::new();
        for (i, (model, clip, held)) in cast.into_iter().enumerate() {
            let p = center + across * ((i as f64 - 4.0) * 2.2);
            showcase.push(Showcase { model, clip, items: held, pos: DVec3::new(p.x, map.height_at(p.x, p.y) as f64, p.y), rot: toward_viewer, height: 1.8 });
        }
        let feet = center - away * 8.5;
        views.push((DVec3::new(feet.x, map.height_at(feet.x, feet.y) as f64, feet.y), yaw_toward(away), -0.02));
        // The bestiary (LUNGJA_GALLERY=bestiary): a view of each beast and monster, then one of each row of people.
        if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("bestiary") {
            let line = sim::bestiary(map);
            for (row, kind, pos, _) in &line {
                if *row >= 2 {
                    continue;
                }
                let (h, _) = kind.body();
                let dist = 2.2 + kind.extent() * 1.7;
                let feet = DVec2::new(pos.x, pos.z) - away * dist + across * dist * 0.35;
                let eye = DVec3::new(feet.x, map.height_at(feet.x, feet.y) as f64 + 1.6, feet.y);
                let target = *pos + DVec3::Y * h;
                let d = target - eye;
                let flat = DVec2::new(d.x, d.z);
                views.push((eye - DVec3::Y * 1.6, yaw_toward(flat), (d.y.atan2(flat.length())) as f32));
            }
            for row in 2..5 {
                let members: Vec<DVec3> = line.iter().filter(|e| e.0 == row).map(|e| e.2).collect();
                let c = members.iter().fold(DVec3::ZERO, |a, p| a + *p) / members.len().max(1) as f64;
                let feet = DVec2::new(c.x, c.z) - away * 7.5;
                views.push((DVec3::new(feet.x, map.height_at(feet.x, feet.y) as f64, feet.y), yaw_toward(away), -0.05));
            }
        }
        Gallery { items, views, lights, showcase }
    }

    pub fn draw(&self, renderer: &mut Renderer, camera: &Camera) {
        for (mesh, pos, rot) in &self.items {
            renderer.draw(camera, *mesh, *pos, *rot, Vec3::ONE, Vec4::ONE);
        }
    }
}

/// Places in the world worth a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    River,
    /// On a lake shore, looking along it.
    Lake,
    Swamp,
    Forest,
    /// Open grassland: tall grass and hardly a tree.
    Plains,
    /// White ground, where it snows.
    Snowfield,
    Mountain,
    Town,
    Room,
    /// Outside a town gate, looking at it.
    Gate,
    /// On the road, looking along the bridge.
    Bridge,
    /// Beside the river, looking at the bridge's arches.
    BridgeSide,
    Mine,
    /// The stall-lined market square.
    Market,
    /// In the street in front of a house of this style.
    House(HouseStyle),
    /// At the foot of the stairs in a two storey building.
    Stairs,
    /// In the tavern, looking at the bar.
    Inn,
    /// Upstairs in the tavern, among the guest beds.
    Upstairs,
    /// In the general store, looking at the counter.
    Shop,
    /// In the smithy, looking at the forge.
    Forge,
    /// On a street where a footpath from a door joins it, looking down at the join.
    Street,
    /// On the town wall's walkway, looking along its stepped pieces.
    WallTop,
    /// Outside the town, far enough that the terrain is at a coarser level of detail.
    TownFar,
    /// Places in the first dwarven stronghold, see `hold_spot`.
    Hold(HoldSpot),
    /// Places in the first orc stronghold, see `camp_spot`.
    Camp(CampSpot),
    /// Places in the first goblin cove, see `cove_spot`.
    Cove(CoveSpot),
    /// Places in the first elven city, see `city_spot`.
    City(CitySpot),
    /// The country between the towns, see `country_spot`.
    Country(CountrySpot),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CountrySpot {
    /// Fields and a windmill outside a town's wall, from a little way off.
    Farms,
    /// Close by a windmill's sails.
    Windmill,
    /// On the road into a hamlet.
    Hamlet,
    /// Beside the highest road bridge, looking at its arches.
    Bridge,
    /// On the road, crossing that bridge.
    OnBridge,
    /// On the rim of a gorge, looking down into it.
    Gorge,
    /// Partway up a mountain trail, looking up it.
    Trail,
    /// On a beach below a coastal range, looking inland.
    Coast,
}

/// Where to stand for each country view.
fn country_spot(map: &WorldMap, s: CountrySpot) -> Option<(DVec3, f32, f32)> {
    let ground = |p: DVec2| DVec3::new(p.x, map.height_at(p.x, p.y) as f64, p.y);
    let dry = |p: DVec2| map.in_bounds(p.x, p.y) && map.water_at(p.x, p.y).is_none_or(|w| w < map.height_at(p.x, p.y) - 0.3);
    let xz = |v: DVec3| DVec2::new(v.x, v.z);
    let mills = || map.settlements.iter().flat_map(|t| t.structures.iter().filter(|s| matches!(s.kind, StructureKind::Windmill { .. })).map(move |s| (t, s)));
    match s {
        CountrySpot::Farms => {
            let (t, m) = mills().find(|(t, _)| t.wall_radius > 0.0)?;
            let mill = xz(m.pos);
            // Back from the mill, away from the town, so the fields, the mill and the wall line up.
            let away = (mill - t.center).normalize_or(DVec2::X);
            let side = away.perp();
            for k in 0..24 {
                let a = (k as f64 - 12.0) * 0.12;
                let at = mill + (away * a.cos() + side * a.sin()) * 110.0;
                if dry(at) {
                    return Some((ground(at), yaw_toward((t.center + mill) / 2.0 - at), 0.0));
                }
            }
            None
        }
        CountrySpot::Windmill => {
            let (_, m) = mills().next()?;
            let front = DVec2::new((m.yaw as f64).sin(), (m.yaw as f64).cos());
            let at = xz(m.pos) + front * 26.0 + front.perp() * 8.0;
            Some((ground(at), yaw_toward(xz(m.pos) - at), 0.22))
        }
        CountrySpot::Hamlet => {
            let t = map.settlements.iter().filter(|t| t.wall_radius <= 0.0).max_by_key(|t| t.buildings.len())?;
            let r = t.roads.first()?;
            let dir = (r.b - r.a).normalize_or(DVec2::X);
            let at = t.center + dir * 55.0;
            Some((ground(at), yaw_toward(t.center - at), -0.03))
        }
        CountrySpot::Bridge | CountrySpot::OnBridge => {
            // The bridge standing highest over its water.
            let b = map.roads.bridges.iter().max_by(|a, b| {
                let top = |s: &Structure| match &s.kind {
                    StructureKind::Bridge { ground, .. } => ground.first().copied().unwrap_or(0.0).max(ground.last().copied().unwrap_or(0.0)),
                    _ => 0.0,
                };
                top(a).total_cmp(&top(b))
            })?;
            let StructureKind::Bridge { length, .. } = &b.kind else { return None };
            let along = DVec2::new((b.yaw as f64).sin(), (b.yaw as f64).cos());
            let mid = xz(b.pos);
            if s == CountrySpot::OnBridge {
                let at = mid - along * (*length as f64 / 2.0 + 12.0);
                return Some((ground(at), yaw_toward(along), -0.04));
            }
            for k in 0..20 {
                for side in [1.0, -1.0] {
                    let at = mid + along.perp() * side * (40.0 + k as f64 * 6.0) + along * (k as f64 * 3.0);
                    if dry(at) {
                        let look = DVec3::new(mid.x, b.pos.y, mid.y) - ground(at);
                        let pitch = (look.y.atan2(DVec2::new(look.x, look.z).length())) as f32;
                        return Some((ground(at), yaw_toward(mid - at), pitch));
                    }
                }
            }
            None
        }
        CountrySpot::Gorge => {
            // A river cell with high dry ground a few cells to either side.
            let cell = map.cfg.cell as f64;
            let mut best: Option<(f32, DVec2, DVec2)> = None;
            for k in 0..map.river.len() {
                if map.river[k] <= 0.0 || map.biome[k] == Biome::Lake {
                    continue;
                }
                let p = DVec2::new((k % map.n) as f64 * cell, (k / map.n) as f64 * cell);
                let Some(w) = map.water_at(p.x, p.y) else { continue };
                for d in 0..8 {
                    let a = d as f64 / 8.0 * std::f64::consts::TAU;
                    let dir = DVec2::new(a.cos(), a.sin());
                    // A gorge's profile: a narrow floor beside the water, then walls on both sides.
                    let floor = |s: f64| map.base_height_at(p.x + dir.x * s, p.y + dir.y * s) - w;
                    let narrow = floor(8.0) < 3.0 && floor(-8.0) < 3.0;
                    let (rim, far) = (p + dir * 22.0, p - dir * 22.0);
                    let drop = (map.height_at(rim.x, rim.y) - w).min(map.height_at(far.x, far.y) - w);
                    if narrow && drop > best.map_or(8.0, |b| b.0) && dry(rim) && dry(far) && dry(rim + dir * 6.0) {
                        best = Some((drop, rim, p));
                    }
                }
            }
            let (_, rim, river) = best?;
            let at = rim + (rim - river).normalize() * 3.0;
            let look = ground(river) - ground(at);
            Some((ground(at), yaw_toward(river - at + (river - at).perp() * 0.8), (look.y.atan2(DVec2::new(look.x, look.z).length()) * 0.6) as f32))
        }
        CountrySpot::Trail => {
            let r = map.roads.routes.iter().filter(|r| r.kind == worldgen::roads::RouteKind::Trail).max_by(|a, b| a.length().total_cmp(&b.length()))?;
            let n = r.points.len();
            let at = r.points[n / 3];
            let ahead = r.points[(n / 3 + 6).min(n - 1)];
            let summit = *r.points.last()?;
            let look = ground(summit) - ground(at);
            let _ = ahead;
            Some((ground(at), yaw_toward(summit - at), (look.y.atan2(DVec2::new(look.x, look.z).length()) * 0.5) as f32))
        }
        CountrySpot::Coast => {
            // A dry spot near the sea with the land rising highest within a kilometer inland.
            let mut best: Option<(f32, DVec2, DVec2)> = None;
            let size = map.size() as f64;
            let step = 48.0;
            let mut z = step;
            while z < size {
                let mut x = step;
                while x < size {
                    let p = DVec2::new(x, z);
                    x += step;
                    let h = map.height_at(p.x, p.y);
                    if map.biome_at(p.x, p.y) != Biome::Beach || !(0.5..6.0).contains(&h) || !dry(p) || !(0..8).any(|d| map.is_ocean_at(p.x + (d as f64 * 0.785).cos() * 40.0, p.y + (d as f64 * 0.785).sin() * 40.0)) {
                        continue;
                    }
                    for d in 0..16 {
                        let a = d as f64 / 16.0 * std::f64::consts::TAU;
                        let q = p + DVec2::new(a.cos(), a.sin()) * 900.0;
                        let hq = map.height_at(q.x, q.y);
                        if best.is_none_or(|b| hq > b.0) {
                            best = Some((hq, p, q));
                        }
                    }
                }
                z += step;
            }
            let (_, p, q) = best?;
            Some((ground(p), yaw_toward(q - p), 0.12))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CitySpot {
    Gate,
    Plaza,
    Moonwell,
    Stair,
    Platform,
    Bridge,
    Council,
    Overview,
    House,
    Market,
    Shrine,
}

fn city_spot(map: &WorldMap, which: CitySpot) -> Option<(DVec3, f32, f32)> {
    use worldgen::grove::GroundKind;
    let c = map.cities.first()?;
    let piece = |kind: GroundKind| c.ground.iter().find(|g| g.kind == kind);
    let local = |pos: DVec3, yaw: f32, l: Vec3| pos + (Quat::from_rotation_y(yaw) * l).as_dvec3();
    let on_ground = |p: DVec3| DVec3::new(p.x, map.height_at(p.x, p.z) as f64, p.z);
    let flat = |p: DVec3| DVec2::new(p.x, p.z);
    let deck = c.deck();
    let center = c.center;
    let home = c.trees.get(1)?;
    let out = (flat(home.pos) - flat(center)).normalize();
    let (feet, at) = match which {
        CitySpot::Gate => {
            let g = piece(GroundKind::Gate)?;
            (on_ground(local(g.pos, g.yaw, Vec3::new(1.5, 0.0, 14.0))), g.pos + DVec3::Y * 5.0)
        }
        CitySpot::Plaza => {
            let p = flat(center) + out.perp() * 30.0;
            (on_ground(DVec3::new(p.x, 0.0, p.y)), center + DVec3::Y * 16.0)
        }
        CitySpot::Moonwell => {
            let w = piece(GroundKind::Moonwell)?;
            let d = (flat(center) - flat(w.pos)).normalize() * 9.0;
            (on_ground(w.pos + DVec3::new(d.x, 0.0, d.y)), w.pos + DVec3::Y * 1.0)
        }
        CitySpot::Stair => {
            let p = flat(home.pos) - out * (home.trunk as f64 + 7.0);
            (on_ground(DVec3::new(p.x, 0.0, p.y)), home.pos + DVec3::Y * 9.0)
        }
        CitySpot::Platform | CitySpot::Bridge => {
            let k = c.bridges.iter().position(|&(a, b)| a == 1 || b == 1)?;
            let (a, b) = c.bridge_ends(k);
            let (a, b) = if c.bridges[k].0 == 1 { (a, b) } else { (b, a) };
            let d = b - a;
            if which == CitySpot::Platform {
                (a - d.normalize() * 2.0, b + DVec3::Y * 1.0)
            } else {
                (a + d * 0.5, b + DVec3::Y * 1.5)
            }
        }
        CitySpot::Council => {
            let t = &c.trees[0];
            let r = t.trunk + 5.2;
            let a: f32 = 0.3 + 1.1;
            let feet = center + DVec3::new((a.sin() * r) as f64, deck - center.y, (a.cos() * r) as f64);
            let seat = center + DVec3::new((0.3f32.sin() * (t.trunk + 3.6)) as f64, deck - center.y + 1.2, (0.3f32.cos() * (t.trunk + 3.6)) as f64);
            (feet, seat)
        }
        CitySpot::Overview => {
            let p = flat(center) + out * 13.0;
            let q = flat(center) + out * 60.0;
            (DVec3::new(p.x, deck, p.y), DVec3::new(q.x, deck + 2.0, q.y))
        }
        CitySpot::House => {
            let h = piece(GroundKind::House)?;
            (local(h.pos, h.yaw, Vec3::new(0.4, 0.3, 1.6)), local(h.pos, h.yaw, Vec3::new(0.0, 1.0, -3.0)))
        }
        CitySpot::Market => {
            let m = piece(GroundKind::Market)?;
            (on_ground(local(m.pos, m.yaw, Vec3::new(2.0, 0.0, 9.0))), m.pos + DVec3::Y * 2.0)
        }
        CitySpot::Shrine => {
            let s = piece(GroundKind::Shrine)?;
            (on_ground(local(s.pos, s.yaw, Vec3::new(0.0, 0.0, 9.5))), s.pos + DVec3::Y * 2.8)
        }
    };
    Some(look(feet, at))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldSpot {
    Gate,
    GateHall,
    Stairs,
    GreatHall,
    Throne,
    Forge,
    Mead,
    Quarters,
    Room,
    Mine,
    Chasm,
    Lava,
}

/// Feet and target in the stronghold's frame for each spot.
fn hold_spot(map: &WorldMap, which: HoldSpot) -> Option<(DVec3, f32, f32)> {
    let h = map.strongholds.first()?;
    let d = -worldgen::hold::DEPTH;
    let (feet, at) = match which {
        HoldSpot::Gate => (Vec3::new(6.0, 0.03, 20.0), Vec3::new(0.0, 11.0, 0.0)),
        HoldSpot::GateHall => (Vec3::new(3.0, 0.0, -8.5), Vec3::new(0.0, 4.0, -34.0)),
        HoldSpot::Stairs => (Vec3::new(1.0, 0.0, -33.5), Vec3::new(0.0, d + 2.0, -56.0)),
        HoldSpot::GreatHall => (Vec3::new(2.0, d, -60.0), Vec3::new(0.0, d + 4.0, -126.0)),
        HoldSpot::Throne => (Vec3::new(5.0, d, -110.0), Vec3::new(0.0, d + 2.5, -126.0)),
        HoldSpot::Forge => (Vec3::new(21.0, d, -63.0), Vec3::new(44.0, d + 2.0, -70.0)),
        HoldSpot::Mead => (Vec3::new(-20.0, d, -59.0), Vec3::new(-43.0, d + 1.0, -71.0)),
        HoldSpot::Quarters => (Vec3::new(-19.5, d, -100.0), Vec3::new(-42.0, d + 1.0, -100.0)),
        HoldSpot::Room => (Vec3::new(-21.0, d, -96.0), Vec3::new(-22.6, d + 0.5, -91.5)),
        HoldSpot::Mine => (Vec3::new(20.0, d, -98.5), Vec3::new(60.0, d + 1.5, -100.0)),
        HoldSpot::Lava => (Vec3::new(10.5, d, -76.0), Vec3::new(12.8, d, -92.0)),
        HoldSpot::Chasm => (Vec3::new(34.5, d, -99.2), Vec3::new(46.0, d - 4.0, -101.0)),
    };
    Some(look(h.to_world(feet), h.to_world(at)))
}

/// Where to stand to look from `feet` at `target` with the eyes at standing height.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampSpot {
    Gate,
    GateTower,
    Wall,
    Fire,
    Hall,
    Throne,
    Hut,
    HutInside,
    Pit,
    Forge,
    Pen,
}

fn camp_spot(map: &WorldMap, which: CampSpot) -> Option<(DVec3, f32, f32)> {
    use worldgen::warcamp::{CampKind, GATE_FLOOR, WALKWAY};
    let c = map.warcamps.first()?;
    let piece = |kind: CampKind| c.pieces.iter().find(|g| g.kind == kind);
    let local = |pos: DVec3, yaw: f32, l: Vec3| pos + (Quat::from_rotation_y(yaw) * l).as_dvec3();
    let on_ground = |p: DVec3| DVec3::new(p.x, map.height_at(p.x, p.z) as f64, p.z);
    let up = |p: DVec3, h: f64| p + DVec3::Y * h;
    let (feet, at) = match which {
        CampSpot::Gate => {
            let g = piece(CampKind::Gate)?;
            (on_ground(local(g.pos, g.yaw, Vec3::new(3.0, 0.0, 22.0))), up(g.pos, 4.0))
        }
        CampSpot::GateTower => {
            let g = piece(CampKind::Gate)?;
            (local(g.pos, g.yaw, Vec3::new(5.2, GATE_FLOOR, 0.0)), up(c.center, 1.0))
        }
        CampSpot::Wall => {
            let t = piece(CampKind::Tower)?;
            (local(t.pos, t.yaw, Vec3::new(0.0, WALKWAY, -0.5)), up(local(t.pos, t.yaw, Vec3::new(-14.0, 0.0, -8.0)), 3.0))
        }
        CampSpot::Fire => {
            let g = piece(CampKind::Gate)?;
            let toward = (DVec2::new(g.pos.x, g.pos.z) - DVec2::new(c.center.x, c.center.z)).normalize();
            let p = DVec2::new(c.center.x, c.center.z) + toward * 14.0 + toward.perp() * 3.0;
            (on_ground(DVec3::new(p.x, 0.0, p.y)), up(c.center, 1.5))
        }
        CampSpot::Hall => {
            let h = piece(CampKind::Hall)?;
            (on_ground(local(h.pos, h.yaw, Vec3::new(3.0, 0.0, 24.0))), up(h.pos, 4.5))
        }
        CampSpot::Throne => {
            let h = piece(CampKind::Hall)?;
            (local(h.pos, h.yaw, Vec3::new(1.2, 0.25, 4.0)), local(h.pos, h.yaw, Vec3::new(0.0, 1.6, -8.6)))
        }
        CampSpot::Hut => {
            let h = piece(CampKind::Hut)?;
            (on_ground(local(h.pos, h.yaw, Vec3::new(1.5, 0.0, 8.5))), up(h.pos, 1.8))
        }
        CampSpot::HutInside => {
            let h = piece(CampKind::Hut)?;
            (local(h.pos, h.yaw, Vec3::new(0.0, 0.0, 1.8)), local(h.pos, h.yaw, Vec3::new(0.0, 0.4, -3.0)))
        }
        CampSpot::Pit => {
            let p = piece(CampKind::Pit)?;
            (on_ground(local(p.pos, p.yaw, Vec3::new(0.4, 0.0, 10.2))), up(local(p.pos, p.yaw, Vec3::new(0.0, 0.0, -3.0)), 0.2))
        }
        CampSpot::Forge => {
            let f = piece(CampKind::Forge)?;
            (on_ground(local(f.pos, f.yaw, Vec3::new(1.5, 0.0, 7.5))), up(f.pos, 1.2))
        }
        CampSpot::Pen => {
            let p = piece(CampKind::Pen)?;
            (on_ground(local(p.pos, p.yaw, Vec3::new(2.0, 0.0, 10.0))), up(p.pos, 0.3))
        }
    };
    Some(look(feet, at))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoveSpot {
    Gate,
    Causeway,
    Boss,
    BossInside,
    Shack,
    ShackInside,
    Walks,
    Dock,
    Workshop,
    Shaman,
}

fn cove_spot(map: &WorldMap, which: CoveSpot) -> Option<(DVec3, f32, f32)> {
    use worldgen::cove::CoveKind;
    let c = map.coves.first()?;
    let piece = |kind: CoveKind| c.pieces.iter().find(|g| g.kind == kind);
    let local = |pos: DVec3, yaw: f32, l: Vec3| pos + (Quat::from_rotation_y(yaw) * l).as_dvec3();
    let on_ground = |p: DVec3| DVec3::new(p.x, map.height_at(p.x, p.z) as f64, p.z);
    let up = |p: DVec3, h: f64| p + DVec3::Y * h;
    let (feet, at) = match which {
        CoveSpot::Gate => {
            let g = piece(CoveKind::Gate)?;
            (on_ground(local(g.pos, g.yaw, Vec3::new(1.5, 0.0, 12.0))), up(g.pos, 2.5))
        }
        CoveSpot::Causeway => {
            let w = piece(CoveKind::Walk)?;
            (local(w.pos, w.yaw, Vec3::new(0.0, 0.05, 1.5)), up(c.center, 3.0))
        }
        CoveSpot::Boss => {
            let b = piece(CoveKind::Boss)?;
            (local(b.pos, b.yaw, Vec3::new(1.0, 0.0, 5.0)), up(b.pos, 2.5))
        }
        CoveSpot::BossInside => {
            let b = piece(CoveKind::Boss)?;
            (local(b.pos, b.yaw, Vec3::new(0.3, 0.05, 2.0)), local(b.pos, b.yaw, Vec3::new(0.0, 1.0, -2.0)))
        }
        CoveSpot::Shack => {
            let s = piece(CoveKind::Shack)?;
            (local(s.pos, s.yaw, Vec3::new(0.0, 0.0, 6.5)), up(s.pos, 1.6))
        }
        CoveSpot::ShackInside => {
            let s = piece(CoveKind::Shack)?;
            (local(s.pos, s.yaw, Vec3::new(0.0, 0.05, 1.0)), local(s.pos, s.yaw, Vec3::new(-0.8, 0.5, -1.4)))
        }
        CoveSpot::Walks => {
            // The last boardwalk laid is one between two shacks.
            let w = c.pieces.iter().rev().find(|g| g.kind == CoveKind::Walk)?;
            (local(w.pos, w.yaw, Vec3::new(0.0, 0.05, 1.0)), local(w.pos, w.yaw, Vec3::new(0.0, 1.2, w.len)))
        }
        CoveSpot::Dock => {
            let d = piece(CoveKind::Dock)?;
            (local(d.pos, d.yaw, Vec3::new(4.0, 0.0, -6.0)), up(d.pos, -0.5))
        }
        CoveSpot::Workshop => {
            let w = piece(CoveKind::Workshop)?;
            (on_ground(local(w.pos, w.yaw, Vec3::new(1.0, 0.0, 7.0))), up(w.pos, 1.0))
        }
        CoveSpot::Shaman => {
            let s = piece(CoveKind::Shaman)?;
            (on_ground(local(s.pos, s.yaw, Vec3::new(1.0, 0.0, 6.0))), up(s.pos, 0.8))
        }
    };
    Some(look(feet, at))
}

fn look(feet: DVec3, target: DVec3) -> (DVec3, f32, f32) {
    let d = target - (feet + DVec3::Y * 1.6);
    let flat = DVec2::new(d.x, d.z);
    (feet, yaw_toward(flat), (d.y.atan2(flat.length())) as f32)
}

fn structures(t: &Settlement, f: impl Fn(&StructureKind) -> bool) -> Option<&Structure> {
    t.structures.iter().find(|s| f(&s.kind))
}

/// Spots in and around the first town.
fn town_spot(map: &WorldMap, which: Spot) -> Option<(DVec3, f32, f32)> {
    let t = map.settlements.first()?;
    let ground = |p: DVec3| DVec3::new(p.x, map.height_at(p.x, p.z).max(map.water_at(p.x, p.z).unwrap_or(f32::MIN)) as f64, p.z);
    let building = |kind: BuildingKind| t.buildings.iter().find(|b| b.kind == kind);
    // Inside a building: feet at a local spot on a floor, looking at another local spot.
    let inside = |b: &Building, from: Vec3, at: Vec3| Some(look(b.to_world(from), b.to_world(at)));
    match which {
        Spot::Street => {
            let b = t.buildings.iter().find(|b| b.kind == BuildingKind::House)?;
            let front = b.to_world(Vec3::new(0.0, 0.0, b.depth / 2.0 + 0.4));
            let out = (DVec2::new(front.x, front.z) - DVec2::new(b.pos.x, b.pos.z)).normalize();
            let along = DVec2::new(-out.y, out.x);
            let feet = DVec2::new(front.x, front.z) + out * 7.0 + along * 7.0;
            return Some(look(ground(DVec3::new(feet.x, 0.0, feet.y)), ground(DVec3::new(front.x + out.x * 4.0, 0.0, front.z + out.y * 4.0))));
        }
        Spot::WallTop => {
            let (s, length, pieces) = t.structures.iter().find_map(|s| match &s.kind {
                StructureKind::Wall { length, pieces } if *length > 20.0 && pieces.iter().all(Option::is_some) => Some((s, *length, pieces)),
                _ => None,
            })?;
            let k = pieces.len() / 3;
            let (_, mean) = pieces[k]?;
            let top = ((mean + blueprint::WALL_HEIGHT) * 2.0).round() / 2.0;
            let x = (k as f32 + 0.5) * length / pieces.len() as f32;
            return Some(look(s.to_world(Vec3::new(x, top, -0.3)), s.to_world(Vec3::new(length + 6.0, top - 3.0, 10.0))));
        }
        Spot::TownFar => {
            let g = t.structures.iter().find(|s| matches!(s.kind, StructureKind::Gate { .. }))?;
            let out = (DVec2::new(g.pos.x, g.pos.z) - t.center).normalize();
            let p = t.center + out * (t.wall_radius + 120.0) + DVec2::new(-out.y, out.x) * 40.0;
            return Some(look(ground(DVec3::new(p.x, 0.0, p.y)), DVec3::new(t.center.x, t.ground as f64 + 4.0, t.center.y)));
        }
        Spot::Gate => {
            let g = structures(t, |k| matches!(k, StructureKind::Gate { .. }))?;
            Some(look(ground(g.to_world(Vec3::new(4.0, 0.0, 24.0))), g.to_world(Vec3::new(0.0, 6.0, 0.0))))
        }
        Spot::Bridge | Spot::BridgeSide => {
            let b = structures(t, |k| matches!(k, StructureKind::Bridge { .. }))?;
            let StructureKind::Bridge { length, .. } = &b.kind else { return None };
            if which == Spot::Bridge {
                Some(look(ground(b.to_world(Vec3::new(0.0, 0.0, -length / 2.0 - 10.0))), b.to_world(Vec3::new(0.0, 2.0, 0.0))))
            } else {
                Some(look(ground(b.to_world(Vec3::new(16.0, 0.0, -length / 2.0 + 1.0))), b.to_world(Vec3::new(0.0, 1.0, 0.0))))
            }
        }
        Spot::Mine => {
            let m = structures(t, |k| matches!(k, StructureKind::Mine))?;
            Some(look(ground(m.to_world(Vec3::new(4.0, 0.0, 15.0))), m.to_world(Vec3::new(0.0, 2.0, 0.0))))
        }
        Spot::Market => {
            let stall = t.props.iter().find(|p| p.kind == worldgen::settlement::PropKind::Stall)?;
            let away = (DVec2::new(t.center.x - stall.pos.x, t.center.y - stall.pos.z)).normalize_or(DVec2::X);
            let feet = stall.pos + DVec3::new(away.x, 0.0, away.y) * 7.0 + DVec3::new(-away.y, 0.0, away.x) * 2.0;
            Some(look(ground(feet), stall.pos + DVec3::Y * 1.2))
        }
        Spot::House(style) => {
            let b = t.buildings.iter().find(|b| b.kind == BuildingKind::House && b.style == style)?;
            Some(look(ground(b.to_world(Vec3::new(2.0, 0.0, b.depth / 2.0 + 10.0))), b.to_world(Vec3::new(0.0, 3.5, 0.0))))
        }
        Spot::Stairs => {
            let b = t
                .buildings
                .iter()
                .find(|b| b.kind == BuildingKind::House && matches!(b.style, HouseStyle::Townhouse | HouseStyle::Manor))
                .or_else(|| building(BuildingKind::Shop))?;
            let (ix, iz) = (b.width / 2.0 - 0.3, b.depth / 2.0 - 0.3);
            inside(b, Vec3::new(-ix + 2.4, 0.0, iz - 0.7), Vec3::new(-ix + 0.5, 1.8, -iz + 1.5))
        }
        Spot::Inn => {
            let b = building(BuildingKind::Tavern)?;
            let (ix, iz) = (b.width / 2.0 - 0.3, b.depth / 2.0 - 0.3);
            inside(b, Vec3::new(ix - 1.2, 0.0, iz - 0.8), Vec3::new(-2.0, 1.2, -iz + 1.0))
        }
        Spot::Upstairs => {
            let b = building(BuildingKind::Tavern)?;
            let (ix, iz) = (b.width / 2.0 - 0.3, b.depth / 2.0 - 0.3);
            inside(b, Vec3::new(ix - 1.0, 4.2, iz - 0.8), Vec3::new(-1.0, 4.9, -iz + 1.0))
        }
        Spot::Shop => {
            let b = building(BuildingKind::Shop)?;
            let iz = b.depth / 2.0 - 0.3;
            inside(b, Vec3::new(1.2, 0.0, iz - 0.6), Vec3::new(-0.3, 1.1, -iz + 0.5))
        }
        Spot::Forge => {
            let b = building(BuildingKind::Smithy)?;
            let (ix, iz) = (b.width / 2.0 - 0.3, b.depth / 2.0 - 0.3);
            inside(b, Vec3::new(-1.6, 0.0, iz - 0.7), Vec3::new(ix - 0.9, 1.0, -b.depth / 4.0))
        }
        _ => None,
    }
}

/// Feet position, yaw and pitch for looking at a spot, searching outwards from the spawn.
pub fn spot(map: &WorldMap, which: Spot) -> Option<(DVec3, f32, f32)> {
    let spawn = DVec2::new(map.spawn[0] as f64, map.spawn[2] as f64);
    let ground = |p: DVec2| DVec3::new(p.x, map.height_at(p.x, p.y) as f64, p.y);
    let dry = |p: DVec2| map.in_bounds(p.x, p.y) && map.water_at(p.x, p.y).is_none() && map.height_at(p.x, p.y) > 0.5;
    if let Spot::Hold(s) = which {
        return hold_spot(map, s);
    }
    if let Spot::City(s) = which {
        return city_spot(map, s);
    }
    if let Spot::Camp(s) = which {
        return camp_spot(map, s);
    }
    if let Spot::Cove(s) = which {
        return cove_spot(map, s);
    }
    if let Spot::Country(s) = which {
        return country_spot(map, s);
    }
    if let Some(v) = town_spot(map, which) {
        return Some(v);
    }
    match which {
        Spot::Town | Spot::Room => {
            let t = map.settlements.first()?;
            if which == Spot::Room {
                let b = t.buildings.iter().find(|b| b.kind == BuildingKind::House).or(t.buildings.first())?;
                // Stand inside near the front wall, looking at the back.
                let front = b.to_world(Vec3::new(0.0, 0.0, b.depth / 2.0 - 1.4));
                let back = b.to_world(Vec3::new(0.0, 0.0, -b.depth / 2.0));
                let dir = DVec2::new(back.x - front.x, back.z - front.z);
                return Some((DVec3::new(front.x, b.pos.y + 0.05, front.z), yaw_toward(dir), -0.25));
            }
            let p = t.center + DVec2::new(14.0, 9.0);
            return Some((ground(p), yaw_toward(t.center - p), 0.05));
        }
        _ => {}
    }
    // Rings of points around the spawn, nearest first.
    let step = 24.0;
    for ring in 1..200 {
        let r = ring as f64 * step;
        let n = (r * std::f64::consts::TAU / step) as usize;
        for k in 0..n {
            let a = k as f64 / n as f64 * std::f64::consts::TAU;
            let p = spawn + DVec2::new(a.cos(), a.sin()) * r;
            if !map.in_bounds(p.x, p.y) {
                continue;
            }
            match which {
                Spot::River => {
                    let (i, j) = ((p.x / map.cfg.cell as f64) as usize, (p.y / map.cfg.cell as f64) as usize);
                    let k = map.idx(i.min(map.n - 1), j.min(map.n - 1));
                    if map.river[k] < 8.0 || map.biome[k] == Biome::Lake {
                        continue;
                    }
                    // Stand on the bank and look across the water.
                    for d in 0..12 {
                        let a = d as f64 / 12.0 * std::f64::consts::TAU;
                        let bank = p + DVec2::new(a.cos(), a.sin()) * 12.0;
                        if dry(bank) && dry(bank + (bank - p).normalize() * 3.0) {
                            return Some((ground(bank), yaw_toward(p - bank), -0.18));
                        }
                    }
                }
                Spot::Lake => {
                    if map.biome_at(p.x, p.y) != Biome::Lake {
                        continue;
                    }
                    // Walk out until dry land, then look back across the shore at an angle.
                    for d in 0..12 {
                        let a = d as f64 / 12.0 * std::f64::consts::TAU;
                        let dir = DVec2::new(a.cos(), a.sin());
                        let Some(k) = (1..40).find(|&k| dry(p + dir * k as f64 * 2.0)) else { continue };
                        let bank = p + dir * (k as f64 * 2.0 + 5.0);
                        if dry(bank) {
                            let side = DVec2::new(-dir.y, dir.x);
                            return Some((ground(bank), yaw_toward(-dir + side * 0.6), -0.22));
                        }
                    }
                }
                Spot::Swamp | Spot::Forest | Spot::Plains => {
                    let want = match which {
                        Spot::Swamp => Biome::Swamp,
                        Spot::Plains => Biome::Grassland,
                        _ => Biome::Forest,
                    };
                    let around = (0..8).all(|d| {
                        let a = d as f64 / 8.0 * std::f64::consts::TAU;
                        map.biome_at(p.x + a.cos() * 40.0, p.y + a.sin() * 40.0) == want
                    });
                    // Forests: in a thick stand of trees. Plains: open grass far from towns and roads.
                    let fits = match which {
                        Spot::Forest => {
                            let trees = worldgen::flora::near(map, p.x, p.y, 14.0).iter().filter(|g| matches!(g.plant, worldgen::flora::Plant::Tree(_))).count();
                            trees >= 14 && worldgen::flora::near(map, p.x, p.y, 1.5).is_empty()
                        }
                        Spot::Plains => map.settlements.iter().all(|t| t.center.distance(p) > t.radius + 250.0) && !map.keeps_clear(p.x, p.y) && map.flat_influence(p.x, p.y) < 0.1,
                        _ => true,
                    };
                    if map.biome_at(p.x, p.y) == want && around && dry(p) && fits {
                        return Some((ground(p), (a as f32) * 3.0, -0.05));
                    }
                }
                Spot::Snowfield => {
                    let white = (0..8).all(|d| {
                        let a = d as f64 / 8.0 * std::f64::consts::TAU;
                        worldgen::weather::white_ground(map, p.x + a.cos() * 12.0, p.y + a.sin() * 12.0)
                    });
                    // Flat enough to stand on, looking down the gentlest way so the snow shows against the land.
                    let h = map.height_at(p.x, p.y);
                    let flat = (0..8).all(|d| {
                        let a = d as f64 / 8.0 * std::f64::consts::TAU;
                        (map.height_at(p.x + a.cos() * 10.0, p.y + a.sin() * 10.0) - h).abs() < 5.5
                    });
                    if white && flat && dry(p) && worldgen::weather::white_ground(map, p.x, p.y) {
                        let down = (0..16)
                            .map(|d| d as f64 / 16.0 * std::f64::consts::TAU)
                            .min_by(|a, b| {
                                let at = |a: f64| map.height_at(p.x + a.cos() * 60.0, p.y + a.sin() * 60.0);
                                at(*a).total_cmp(&at(*b))
                            })
                            .unwrap_or(0.0);
                        return Some((ground(p), yaw_toward(DVec2::new(down.cos(), down.sin())), -0.05));
                    }
                }
                Spot::Mountain => {
                    let h = map.height_at(p.x, p.y);
                    let max = map.cfg.max_height;
                    if h > max * 0.28 && h < max * 0.4 && dry(p) {
                        // Look up the slope towards higher ground.
                        let best = (0..16)
                            .map(|d| {
                                let a = d as f64 / 16.0 * std::f64::consts::TAU;
                                let q = p + DVec2::new(a.cos(), a.sin()) * 300.0;
                                (map.height_at(q.x, q.y), q)
                            })
                            .max_by(|a, b| a.0.total_cmp(&b.0))?;
                        if best.0 > max * 0.55 {
                            return Some((ground(p), yaw_toward(best.1 - p), 0.22));
                        }
                    }
                }
                _ => return None,
            }
        }
    }
    None
}
