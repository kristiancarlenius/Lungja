//! Roads across the land, found by a path search over the terrain that prefers gentle ground, follows roads
//! already laid, never wades through water and bridges rivers and gorges where it must.
//!
//! - Roads (dirt, with wheel ruts) join every human town and city, and the dwarven holds join that network.
//! - Orc strongholds and goblin coves get rougher tracks: to each other, race by race, and out to the nearest road.
//! - Elven cities are joined by flagstone paths, but only where the way stays inside the forest.
//! - Every great mountain has a trail to its summit: winding around it, straight up the fall line, or in
//!   switchbacks, and a trail from its foot to the nearest road or track.
//!
//! Roads are leveled into the ground a little (cut and fill), so they run graded instead of tilting with every slope.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use glam::DVec2;

use crate::biome::Biome;
use crate::map::{NO_WATER, WorldMap};
use crate::marks::MarkKind;
use crate::noise::smoothstep;
use crate::rng::Rng;
use crate::settlement::{Structure, StructureKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RouteKind {
    /// Human and dwarven roads: dirt with wheel ruts.
    Road,
    /// Orc tracks: trampled earth.
    Track,
    /// Goblin tracks: mud.
    Mire,
    /// Elven paths: pale flagstones.
    Elven,
    /// Mountain trails: a worn footpath.
    Trail,
}

impl RouteKind {
    /// Half the width, in meters.
    pub fn half(self) -> f32 {
        match self {
            RouteKind::Road => 2.5,
            RouteKind::Track => 1.9,
            RouteKind::Mire => 1.6,
            RouteKind::Elven => 1.3,
            RouteKind::Trail => 0.9,
        }
    }

    pub fn mark(self) -> MarkKind {
        match self {
            RouteKind::Road => MarkKind::DirtRoad,
            RouteKind::Track => MarkKind::Earth,
            RouteKind::Mire => MarkKind::Mud,
            RouteKind::Elven => MarkKind::Flagstone,
            RouteKind::Trail => MarkKind::Footpath,
        }
    }

    /// The steepest grade the route will take.
    fn max_slope(self) -> f32 {
        match self {
            RouteKind::Road => 0.2,
            RouteKind::Track | RouteKind::Mire => 0.28,
            RouteKind::Elven => 0.32,
            RouteKind::Trail => 0.55,
        }
    }

    /// Grades above this get expensive fast.
    fn easy_slope(self) -> f32 {
        match self {
            RouteKind::Road => 0.06,
            RouteKind::Trail => 0.15,
            _ => 0.09,
        }
    }
}

/// One route: its points, and for each piece between two points whether a bridge carries it.
#[derive(Debug, Clone)]
pub struct Route {
    pub kind: RouteKind,
    pub points: Vec<DVec2>,
    pub bridged: Vec<bool>,
}

impl Route {
    /// The route's pieces on the ground (not the bridges), as segments.
    pub fn segments(&self) -> impl Iterator<Item = (DVec2, DVec2)> + '_ {
        self.points.windows(2).zip(&self.bridged).filter(|(_, b)| !**b).map(|(w, _)| (w[0], w[1]))
    }

    pub fn length(&self) -> f64 {
        self.points.windows(2).map(|w| w[0].distance(w[1])).sum()
    }
}

#[derive(Debug, Clone, Default)]
pub struct Roads {
    pub routes: Vec<Route>,
    /// Stone bridges carrying routes over rivers and gorges.
    pub bridges: Vec<Structure>,
}

impl Roads {
    /// Trees and rocks keep off the bridges' ends.
    pub fn keeps_clear(&self, x: f64, z: f64) -> bool {
        let p = DVec2::new(x, z);
        self.bridges.iter().any(|b| match &b.kind {
            StructureKind::Bridge { length, .. } => DVec2::new(b.pos.x, b.pos.z).distance(p) < *length as f64 / 2.0 + 6.0,
            _ => false,
        })
    }

    /// The nearest point on any route of one of `kinds`, and its distance.
    pub fn nearest(&self, p: DVec2, kinds: &[RouteKind]) -> Option<(DVec2, f64)> {
        let mut best: Option<(DVec2, f64)> = None;
        for r in self.routes.iter().filter(|r| kinds.contains(&r.kind)) {
            for (a, b) in r.segments() {
                let q = closest(p, a, b);
                let d = q.distance(p);
                if best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((q, d));
                }
            }
        }
        best
    }
}

pub(crate) fn closest(p: DVec2, a: DVec2, b: DVec2) -> DVec2 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
    a + ab * t
}

// --- the search grid -----------------------------------------------------------------------------------------

/// A coarse grid over the world for the path search.
struct Grid {
    step: f64,
    m: usize,
    height: Vec<f32>,
    wet: Vec<bool>,
    forest: Vec<bool>,
    /// Inside towns, camps and the like: never crossed.
    blocked: Vec<bool>,
    /// Already on a route of each kind, cheaper to follow.
    road: Vec<u8>,
}

const DIRS: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];

#[derive(PartialEq)]
struct Open(f32, u32);
impl Eq for Open {}
impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Open {
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

impl Grid {
    fn new(map: &WorldMap) -> Self {
        let size = map.size() as f64;
        let step = if size > 9000.0 { 24.0 } else { 16.0 };
        let m = (size / step) as usize;
        let mut g = Grid {
            step,
            m,
            height: vec![0.0; m * m],
            wet: vec![false; m * m],
            forest: vec![false; m * m],
            blocked: vec![false; m * m],
            road: vec![0; m * m],
        };
        for j in 0..m {
            for i in 0..m {
                let k = j * m + i;
                let p = g.at(k);
                let h = map.base_height_at(p.x, p.y);
                g.height[k] = h;
                // Wet if water stands anywhere in the cell: a river one map cell wide must not slip between.
                let half = step / 2.0;
                let mut wet = h < 0.3;
                let probes = (step / map.cfg.cell as f64).ceil() as i32;
                for dj in -probes..=probes {
                    for di in -probes..=probes {
                        let q = p + DVec2::new(di as f64, dj as f64) * (half / probes as f64);
                        let hq = map.base_height_at(q.x, q.y);
                        wet |= map.water_at(q.x, q.y).is_some_and(|w| w > hq - 0.4);
                    }
                }
                g.wet[k] = wet;
                g.forest[k] = matches!(map.biome_at(p.x, p.y), Biome::Forest | Biome::Taiga | Biome::Swamp);
            }
        }
        // Inside walls, camps, coves, cities, holds and crypts.
        let mut zones: Vec<(DVec2, f64)> = Vec::new();
        for s in &map.settlements {
            if s.wall_radius > 0.0 {
                zones.push((s.center, s.wall_radius + 8.0));
            }
        }
        zones.extend(map.warcamps.iter().map(|w| (DVec2::new(w.center.x, w.center.z), w.radius + 4.0)));
        zones.extend(map.coves.iter().map(|c| (DVec2::new(c.center.x, c.center.z), c.radius + 4.0)));
        zones.extend(map.cities.iter().map(|c| (DVec2::new(c.center.x, c.center.z), crate::grove::RADIUS * 0.8)));
        zones.extend(map.dungeons.iter().map(|d| (DVec2::new(d.origin.x, d.origin.z), 30.0)));
        for (c, r) in zones {
            g.block_disc(c, r);
        }
        for h in &map.strongholds {
            // The mountain the halls are dug into.
            let out = DVec2::new((h.yaw as f64).sin(), (h.yaw as f64).cos());
            g.block_disc(DVec2::new(h.origin.x, h.origin.z) - out * 70.0, 62.0);
        }
        g
    }

    fn block_disc(&mut self, c: DVec2, r: f64) {
        let (i0, i1) = (((c.x - r) / self.step).floor().max(0.0) as usize, ((c.x + r) / self.step).ceil() as usize);
        let (j0, j1) = (((c.y - r) / self.step).floor().max(0.0) as usize, ((c.y + r) / self.step).ceil() as usize);
        for j in j0..=j1.min(self.m - 1) {
            for i in i0..=i1.min(self.m - 1) {
                let k = j * self.m + i;
                if self.at(k).distance(c) < r {
                    self.blocked[k] = true;
                }
            }
        }
    }

    fn at(&self, k: usize) -> DVec2 {
        DVec2::new((k % self.m) as f64 * self.step, (k / self.m) as f64 * self.step)
    }

    fn cell(&self, p: DVec2) -> Option<usize> {
        let (i, j) = ((p.x / self.step).round(), (p.y / self.step).round());
        (i >= 0.0 && j >= 0.0 && (i as usize) < self.m && (j as usize) < self.m).then(|| j as usize * self.m + i as usize)
    }

    fn open(&self, k: usize, kind: RouteKind) -> bool {
        !self.blocked[k] && !self.wet[k] && (kind != RouteKind::Elven || self.forest[k])
    }

    /// The cost of a step between neighbors, or None if the route cannot take it.
    fn step_cost(&self, a: usize, b: usize, dist: f64, kind: RouteKind) -> Option<f32> {
        if !self.open(b, kind) {
            return None;
        }
        let slope = (self.height[b] - self.height[a]).abs() / dist as f32;
        if slope > kind.max_slope() {
            return None;
        }
        let steep = slope / kind.easy_slope();
        let mut c = dist as f32 * (1.0 + steep * steep * 0.5);
        if self.road[b] & (1 << kind as u8) != 0 {
            c *= 0.35;
        } else if self.road[b] != 0 {
            c *= 0.7;
        }
        Some(c)
    }

    /// A bridge from `a` straight across water or a gorge in direction `d`: the cell on the far side and the cost.
    fn bridge(&self, a: usize, d: (i32, i32), kind: RouteKind) -> Option<(usize, f32)> {
        if matches!(kind, RouteKind::Trail) {
            return None;
        }
        let (i, j) = ((a % self.m) as i32, (a / self.m) as i32);
        let ha = self.height[a];
        let unit = ((d.0 * d.0 + d.1 * d.1) as f64).sqrt() * self.step;
        let max_cells = (60.0 / unit).floor() as i32;
        let mut seen_water = false;
        for s in 1..=max_cells {
            let (ni, nj) = (i + d.0 * s, j + d.1 * s);
            if ni < 0 || nj < 0 || ni >= self.m as i32 || nj >= self.m as i32 {
                return None;
            }
            let k = nj as usize * self.m + ni as usize;
            if self.blocked[k] {
                return None;
            }
            let gap = self.wet[k] || self.height[k] < ha - 4.0;
            if s == 1 && !gap {
                return None;
            }
            seen_water |= self.wet[k];
            if !gap {
                // Dry ground again: the far end, if it is about as high as this end and a river ran between.
                if !seen_water || (self.height[k] - ha).abs() > 4.5 || s < 2 || !self.open(k, kind) {
                    return None;
                }
                let span = s as f64 * unit;
                return Some((k, (span * 3.0 + 160.0) as f32));
            }
        }
        None
    }

    /// The cheapest route between two points, as grid cells with whether each step is a bridge.
    fn search(&self, from: DVec2, to: DVec2, kind: RouteKind, budget: usize) -> Option<Vec<(usize, bool)>> {
        let (start, goal) = (self.near_open(from, kind)?, self.near_open(to, kind)?);
        let n = self.m * self.m;
        let mut g = vec![f32::INFINITY; n];
        let mut came = vec![u32::MAX; n];
        let mut via_bridge = vec![false; n];
        let mut heap = BinaryHeap::new();
        let goal_p = self.at(goal);
        let h = |k: usize| (self.at(k).distance(goal_p) * 0.6) as f32;
        g[start] = 0.0;
        heap.push(Open(h(start), start as u32));
        let mut popped = 0;
        while let Some(Open(_, k)) = heap.pop() {
            let k = k as usize;
            if k == goal {
                let mut cells = vec![k];
                while came[*cells.last().unwrap()] != u32::MAX {
                    cells.push(came[*cells.last().unwrap()] as usize);
                }
                cells.reverse();
                // Each cell with whether the step out of it is a bridge.
                let out = (0..cells.len()).map(|i| (cells[i], i + 1 < cells.len() && via_bridge[cells[i + 1]])).collect();
                return Some(out);
            }
            popped += 1;
            if popped > budget {
                return None;
            }
            let (i, j) = ((k % self.m) as i32, (k / self.m) as i32);
            for d in DIRS {
                let (ni, nj) = (i + d.0, j + d.1);
                if ni < 0 || nj < 0 || ni >= self.m as i32 || nj >= self.m as i32 {
                    continue;
                }
                let nk = nj as usize * self.m + ni as usize;
                let dist = if d.0 != 0 && d.1 != 0 { self.step * std::f64::consts::SQRT_2 } else { self.step };
                let mut moves = Vec::with_capacity(2);
                if let Some(c) = self.step_cost(k, nk, dist, kind) {
                    moves.push((nk, c, false));
                }
                if let Some((far, c)) = self.bridge(k, d, kind) {
                    moves.push((far, c, true));
                }
                for (nk, c, bridge) in moves {
                    let ng = g[k] + c;
                    if ng < g[nk] {
                        g[nk] = ng;
                        came[nk] = k as u32;
                        via_bridge[nk] = bridge;
                        heap.push(Open(ng + h(nk), nk as u32));
                    }
                }
            }
        }
        None
    }

    /// The open cell nearest a point.
    fn near_open(&self, p: DVec2, kind: RouteKind) -> Option<usize> {
        let c = self.cell(p)?;
        if self.open(c, kind) {
            return Some(c);
        }
        let (i, j) = ((c % self.m) as i32, (c / self.m) as i32);
        for r in 1..6i32 {
            for dj in -r..=r {
                for di in -r..=r {
                    let (ni, nj) = (i + di, j + dj);
                    if ni < 0 || nj < 0 || ni >= self.m as i32 || nj >= self.m as i32 {
                        continue;
                    }
                    let k = nj as usize * self.m + ni as usize;
                    if self.open(k, kind) {
                        return Some(k);
                    }
                }
            }
        }
        None
    }

    /// Marks the cells along a route as road of its kind.
    fn paint(&mut self, route: &Route) {
        for w in route.points.windows(2) {
            let n = (w[0].distance(w[1]) / (self.step * 0.5)).ceil().max(1.0) as usize;
            for s in 0..=n {
                if let Some(k) = self.cell(w[0].lerp(w[1], s as f64 / n as f64)) {
                    self.road[k] |= 1 << route.kind as u8;
                }
            }
        }
    }
}

// --- turning a search into a route -------------------------------------------------------------------------

/// Smooths the corners of the grid path (keeping the bridges straight) and drops points that add nothing.
fn shape(grid: &Grid, cells: &[(usize, bool)], from: DVec2, to: DVec2, kind: RouteKind) -> Route {
    let mut pts: Vec<DVec2> = cells.iter().map(|c| grid.at(c.0)).collect();
    let mut flags: Vec<bool> = cells.iter().map(|c| c.1).collect();
    flags.pop();
    // The exact ends.
    pts.insert(0, from);
    flags.insert(0, false);
    pts.push(to);
    flags.push(false);
    // Split at the bridges, smooth each run on the ground, and join again.
    let mut out_pts: Vec<DVec2> = Vec::new();
    let mut out_flags: Vec<bool> = Vec::new();
    let mut run: Vec<DVec2> = vec![pts[0]];
    let flush = |run: &mut Vec<DVec2>, out_pts: &mut Vec<DVec2>, out_flags: &mut Vec<bool>| {
        let smooth = simplify(&chaikin(&chaikin(run)), 1.5);
        for (i, p) in smooth.iter().enumerate() {
            if i == 0 && !out_pts.is_empty() {
                continue;
            }
            if !out_pts.is_empty() {
                out_flags.push(false);
            }
            out_pts.push(*p);
        }
        run.clear();
    };
    for i in 0..flags.len() {
        if flags[i] {
            flush(&mut run, &mut out_pts, &mut out_flags);
            out_flags.push(true);
            out_pts.push(pts[i + 1]);
            run.push(pts[i + 1]);
        } else {
            run.push(pts[i + 1]);
        }
    }
    flush(&mut run, &mut out_pts, &mut out_flags);
    // A bridge flag after a flush pushes a duplicate start; drop zero length pieces.
    let mut points = vec![out_pts[0]];
    let mut bridged = Vec::new();
    for (i, p) in out_pts.iter().enumerate().skip(1) {
        if p.distance(*points.last().unwrap()) < 0.5 {
            if out_flags[i - 1] {
                if let Some(b) = bridged.last_mut() {
                    *b = true;
                }
            }
            continue;
        }
        points.push(*p);
        bridged.push(out_flags[i - 1]);
    }
    Route { kind, points, bridged }
}

fn chaikin(pts: &[DVec2]) -> Vec<DVec2> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut out = vec![pts[0]];
    for w in pts.windows(2) {
        out.push(w[0].lerp(w[1], 0.25));
        out.push(w[0].lerp(w[1], 0.75));
    }
    out.push(*pts.last().unwrap());
    out
}

/// Ramer-Douglas-Peucker, keeping pieces no longer than 24 m so the marks follow the ground.
fn simplify(pts: &[DVec2], tol: f64) -> Vec<DVec2> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0, pts.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let mut far = (0.0, a);
        for i in a + 1..b {
            let d = closest(pts[i], pts[a], pts[b]).distance(pts[i]);
            if d > far.0 {
                far = (d, i);
            }
        }
        if far.0 > tol {
            keep[far.1] = true;
            stack.push((a, far.1));
            stack.push((far.1, b));
        }
    }
    let kept: Vec<DVec2> = pts.iter().zip(&keep).filter(|(_, k)| **k).map(|(p, _)| *p).collect();
    let mut out = vec![kept[0]];
    for w in kept.windows(2) {
        let n = (w[0].distance(w[1]) / 24.0).ceil().max(1.0) as usize;
        for s in 1..=n {
            out.push(w[0].lerp(w[1], s as f64 / n as f64));
        }
    }
    out
}

// --- the network ---------------------------------------------------------------------------------------------

/// A place a route can start from: a point on its doorstep, and its middle.
#[derive(Clone, Copy)]
struct Node {
    at: DVec2,
    center: DVec2,
}

/// The doorstep of a place facing `toward`.
fn doorstep(map: &WorldMap, node: &Node, toward: DVec2, gates: &[(DVec2, DVec2)]) -> DVec2 {
    let want = (toward - node.center).normalize_or_zero();
    gates.iter().max_by(|a, b| a.1.dot(want).total_cmp(&b.1.dot(want))).map_or(node.at, |(g, out)| {
        let p = *g + *out * 34.0;
        if map.in_bounds(p.x, p.y) { p } else { node.at }
    })
}

/// Edges of a minimum spanning tree over the points, plus a few shortcuts that close loops.
fn network(points: &[DVec2], loops: bool) -> Vec<(usize, usize)> {
    let n = points.len();
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for a in 0..n {
        for b in a + 1..n {
            pairs.push((points[a].distance(points[b]), a, b));
        }
    }
    pairs.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(p: &mut [usize], mut a: usize) -> usize {
        while p[a] != a {
            p[a] = p[p[a]];
            a = p[a];
        }
        a
    }
    let mut edges = Vec::new();
    let mut extra = Vec::new();
    for &(d, a, b) in &pairs {
        let (ra, rb) = (root(&mut parent, a), root(&mut parent, b));
        if ra != rb {
            parent[ra] = rb;
            edges.push((a, b));
        } else if loops {
            extra.push((d, a, b));
        }
    }
    if loops {
        // Each place's nearest neighbor it is not yet joined to directly, if not much further than its links.
        for a in 0..n {
            let linked: Vec<usize> = edges.iter().filter_map(|&(x, y)| if x == a { Some(y) } else if y == a { Some(x) } else { None }).collect();
            let longest = linked.iter().map(|&b| points[a].distance(points[b])).fold(0.0, f64::max);
            if let Some(&(d, x, y)) = extra.iter().find(|(_, x, y)| (*x == a || *y == a) && !linked.contains(if *x == a { y } else { x })) {
                if d < longest * 1.5 && !edges.contains(&(x, y)) {
                    edges.push((x, y));
                }
            }
        }
    }
    edges
}

/// Lays every road, track, path and trail in the world. Runs once the towns, holds, cities, camps and coves are
/// built.
pub fn generate(map: &mut WorldMap) {
    let mut grid = Grid::new(map);
    let mut rng = Rng::new(map.cfg.seed ^ 0x40AD5);
    let budget = grid.m * grid.m;
    let mut routes: Vec<Route> = Vec::new();
    let add = |grid: &mut Grid, routes: &mut Vec<Route>, from: DVec2, to: DVec2, kind: RouteKind| -> bool {
        match grid.search(from, to, kind, budget) {
            Some(cells) if cells.len() > 1 => {
                let r = shape(grid, &cells, from, to, kind);
                grid.paint(&r);
                routes.push(r);
                true
            }
            _ => {
                log::info!("no {kind:?} from ({:.0}, {:.0}) to ({:.0}, {:.0})", from.x, from.y, to.x, to.y);
                false
            }
        }
    };

    // Human towns and dwarven holds: one network of roads.
    let mut places: Vec<(Node, Vec<(DVec2, DVec2)>)> = Vec::new();
    for s in map.settlements.iter().filter(|s| s.wall_radius > 0.0) {
        let gates: Vec<(DVec2, DVec2)> = s
            .structures
            .iter()
            .filter(|st| matches!(st.kind, StructureKind::Gate { .. }))
            .map(|st| (DVec2::new(st.pos.x, st.pos.z), DVec2::new((st.yaw as f64).sin(), (st.yaw as f64).cos())))
            .collect();
        let at = gates.first().map_or(s.center + DVec2::X * (s.wall_radius + 30.0), |(g, o)| *g + *o * 34.0);
        places.push((Node { at, center: s.center }, gates));
    }
    for h in &map.strongholds {
        let out = DVec2::new((h.yaw as f64).sin(), (h.yaw as f64).cos());
        let gate = DVec2::new(h.origin.x, h.origin.z);
        places.push((Node { at: gate + out * 24.0, center: gate - out * 10.0 }, Vec::new()));
    }
    let centers: Vec<DVec2> = places.iter().map(|p| p.0.center).collect();
    let mut edges = network(&centers, true);
    edges.sort_by(|a, b| centers[a.0].distance(centers[a.1]).total_cmp(&centers[b.0].distance(centers[b.1])));
    for (a, b) in edges {
        let from = doorstep(map, &places[a].0, centers[b], &places[a].1);
        let to = doorstep(map, &places[b].0, centers[a], &places[b].1);
        add(&mut grid, &mut routes, from, to, RouteKind::Road);
    }

    // Elven paths, inside the forest only.
    let elves: Vec<DVec2> = map.cities.iter().map(|c| DVec2::new(c.center.x, c.center.z)).collect();
    for (a, b) in network(&elves, false) {
        let d = (elves[b] - elves[a]).normalize_or_zero();
        let edge = crate::grove::RADIUS * 0.8 + 12.0;
        add(&mut grid, &mut routes, elves[a] + d * edge, elves[b] - d * edge, RouteKind::Elven);
    }

    // Orc and goblin tracks: between their own places, then out to the nearest road.
    let orcs: Vec<(DVec2, DVec2)> = map
        .warcamps
        .iter()
        .map(|w| {
            let c = DVec2::new(w.center.x, w.center.z);
            let gate = w.gates().next().map_or(c + DVec2::X * (w.radius + 12.0), |g| DVec2::new(g.pos.x, g.pos.z) + DVec2::new((g.yaw as f64).sin(), (g.yaw as f64).cos()) * 16.0);
            (c, gate)
        })
        .collect();
    let coves: Vec<(DVec2, f64)> = map.coves.iter().map(|c| (DVec2::new(c.center.x, c.center.z), c.radius + 14.0)).collect();
    let orc_points: Vec<DVec2> = orcs.iter().map(|o| o.0).collect();
    for (a, b) in network(&orc_points, false) {
        add(&mut grid, &mut routes, orcs[a].1, orcs[b].1, RouteKind::Track);
    }
    let cove_points: Vec<DVec2> = coves.iter().map(|c| c.0).collect();
    for (a, b) in network(&cove_points, false) {
        let d = (coves[b].0 - coves[a].0).normalize_or_zero();
        add(&mut grid, &mut routes, coves[a].0 + d * coves[a].1, coves[b].0 - d * coves[b].1, RouteKind::Mire);
    }
    let roads = Roads { routes: routes.clone(), bridges: Vec::new() };
    for &(_, gate) in &orcs {
        if let Some((q, d)) = roads.nearest(gate, &[RouteKind::Road]) {
            if d < 4000.0 {
                add(&mut grid, &mut routes, gate, q, RouteKind::Track);
            }
        }
    }
    for &(c, r) in &coves {
        if let Some((q, d)) = roads.nearest(c, &[RouteKind::Road, RouteKind::Track]) {
            if d < 4000.0 {
                let dir = (q - c).normalize_or_zero();
                add(&mut grid, &mut routes, c + dir * r, q, RouteKind::Mire);
            }
        }
    }

    // A trail up every great mountain.
    for trail in trails(map, &mut rng) {
        let foot = trail[0];
        let ground: Vec<RouteKind> = vec![RouteKind::Road, RouteKind::Track, RouteKind::Mire, RouteKind::Elven];
        let near = Roads { routes: routes.clone(), bridges: Vec::new() }.nearest(foot, &ground);
        let bridged = vec![false; trail.len() - 1];
        let route = Route { kind: RouteKind::Trail, points: trail, bridged };
        grid.paint(&route);
        routes.push(route);
        if let Some((q, d)) = near {
            if d < 2500.0 && d > 20.0 {
                add(&mut grid, &mut routes, foot, q, RouteKind::Trail);
            }
        }
    }

    // Bridges where the routes jump.
    let mut bridges = Vec::new();
    for r in &routes {
        for (w, b) in r.points.windows(2).zip(&r.bridged) {
            if *b {
                if let Some(s) = crate::outskirts::bridge_between(map, w[0], w[1], rng.next_u64()) {
                    bridges.push(s);
                }
            }
        }
    }
    let total: f64 = routes.iter().map(|r| r.length()).sum();
    log::info!("{} routes, {:.1} km, {} bridges", routes.len(), total / 1000.0, bridges.len());
    grade(map, &routes);
    map.roads = Roads { routes, bridges };
}

/// Levels the ground under the routes toward a smoothed height along each, so they run graded: cut into
/// slopes and built up over dips. Leaves towns, water and the bridges alone.
fn grade(map: &mut WorldMap, routes: &[Route]) {
    let cell = map.cfg.cell as f64;
    let n = map.n;
    let mut target = vec![0.0f32; n * n];
    let mut weight = vec![0.0f32; n * n];
    for r in routes {
        if r.kind == RouteKind::Trail {
            continue;
        }
        // Heights along the route every 4 m, smoothed over about 40 m.
        let mut samples: Vec<(DVec2, f32, bool)> = Vec::new();
        for (w, b) in r.points.windows(2).zip(&r.bridged) {
            let steps = (w[0].distance(w[1]) / 4.0).ceil().max(1.0) as usize;
            for s in 0..steps {
                let p = w[0].lerp(w[1], s as f64 / steps as f64);
                samples.push((p, map.base_height_at(p.x, p.y), *b));
            }
        }
        let k = 5;
        let reach = r.kind.half() as f64 + 5.0;
        for i in 0..samples.len() {
            if samples[i].2 {
                continue;
            }
            let lo = i.saturating_sub(k);
            let hi = (i + k).min(samples.len() - 1);
            let smooth = samples[lo..=hi].iter().map(|s| s.1).sum::<f32>() / (hi - lo + 1) as f32;
            let p = samples[i].0;
            let (i0, i1) = (((p.x - reach) / cell).floor().max(0.0) as usize, ((p.x + reach) / cell).ceil() as usize);
            let (j0, j1) = (((p.y - reach) / cell).floor().max(0.0) as usize, ((p.y + reach) / cell).ceil() as usize);
            for j in j0..=j1.min(n - 1) {
                for ii in i0..=i1.min(n - 1) {
                    let q = DVec2::new(ii as f64 * cell, j as f64 * cell);
                    let d = q.distance(p) as f32;
                    let w = 1.0 - smoothstep(r.kind.half() + 1.0, reach as f32, d);
                    let kk = j * n + ii;
                    if w > weight[kk] {
                        weight[kk] = w;
                        target[kk] = smooth;
                    }
                }
            }
        }
    }
    for k in 0..n * n {
        let w = weight[k] * 0.75;
        if w <= 0.0 || map.water[k] > NO_WATER {
            continue;
        }
        let q = ((k % n) as f64 * cell, (k / n) as f64 * cell);
        if map.flat_influence(q.0, q.1) > 0.05 || map.terrain_hole(q.0, q.1) {
            continue;
        }
        map.height[k] += (target[k] - map.height[k]) * w;
    }
}

// --- mountain trails ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
enum Climb {
    /// Round and round the mountain, rising as it goes.
    Spiral,
    /// Straight up the fall line.
    Straight,
    /// Zigzag switchbacks up the fall line.
    Switchback,
}

/// Trails up the great mountains, each from its foot to its summit.
fn trails(map: &WorldMap, rng: &mut Rng) -> Vec<Vec<DVec2>> {
    let step = 24.0;
    let size = map.size() as f64;
    let m = (size / step) as usize;
    let h = |i: usize, j: usize| map.base_height_at(i as f64 * step, j as f64 * step);
    let floor = (map.cfg.max_height * 0.3).max(180.0);
    // Summits: the highest point for 500 m around.
    let reach = (500.0 / step) as i64;
    let mut peaks: Vec<(f32, DVec2)> = Vec::new();
    for j in 1..m - 1 {
        for i in 1..m - 1 {
            let hh = h(i, j);
            if hh < floor {
                continue;
            }
            let mut top = true;
            'scan: for dj in -reach..=reach {
                for di in -reach..=reach {
                    let (ni, nj) = (i as i64 + di, j as i64 + dj);
                    if ni < 0 || nj < 0 || ni >= m as i64 || nj >= m as i64 || (di == 0 && dj == 0) {
                        continue;
                    }
                    if h(ni as usize, nj as usize) > hh {
                        top = false;
                        break 'scan;
                    }
                }
            }
            if top {
                peaks.push((hh, DVec2::new(i as f64 * step, j as f64 * step)));
            }
        }
    }
    peaks.sort_by(|a, b| b.0.total_cmp(&a.0));
    let most = ((size / 8192.0).powi(2) * 9.0).round().clamp(4.0, 16.0) as usize;
    let mut chosen: Vec<DVec2> = Vec::new();
    for (_, p) in peaks {
        if chosen.len() >= most {
            break;
        }
        if chosen.iter().all(|c| c.distance(p) > 1300.0) {
            chosen.push(p);
        }
    }
    log::info!("{} summits chosen for trails", chosen.len());
    let mut out = Vec::new();
    for summit in chosen {
        let style = [Climb::Spiral, Climb::Straight, Climb::Switchback][rng.below(3)];
        let fall = fall_line(map, summit);
        if fall.len() < 10 {
            continue;
        }
        let path = match style {
            Climb::Straight => fall.iter().rev().copied().collect(),
            Climb::Switchback => switchbacks(&fall, rng.range(28.0, 45.0) as f64, rng.range(55.0, 80.0) as f64),
            Climb::Spiral => spiral(summit, *fall.last().unwrap(), if rng.chance(0.5) { 1.0 } else { -1.0 }, rng.range(1.3, 2.2) as f64),
        };
        // Cut the trail where it would wade or step off a cliff; keep the longest piece that reaches the summit.
        let mut piece: Vec<DVec2> = Vec::new();
        for p in path {
            let dry = map.in_bounds(p.x, p.y) && map.water_at(p.x, p.y).is_none_or(|w| w < map.height_at(p.x, p.y) - 0.3);
            // The steep top is a scramble, but still the way up; only water breaks a trail.
            if !dry {
                piece.clear();
            } else {
                piece.push(p);
            }
        }
        if piece.len() > 10 && piece.last().is_some_and(|p| p.distance(summit) < 40.0) {
            log::info!("{style:?} trail up the mountain at ({:.0}, {:.0}), {} points", summit.x, summit.y, piece.len());
            out.push(simplify(&piece, 0.6));
        }
    }
    out
}

/// Down the steepest way from a summit until the ground levels out: summit first.
fn fall_line(map: &WorldMap, summit: DVec2) -> Vec<DVec2> {
    let mut p = summit;
    let top = map.base_height_at(p.x, p.y);
    let mut out = vec![p];
    let mut flat = 0;
    for _ in 0..400 {
        let e = 6.0;
        let gx = map.base_height_at(p.x + e, p.y) - map.base_height_at(p.x - e, p.y);
        let gz = map.base_height_at(p.x, p.y + e) - map.base_height_at(p.x, p.y - e);
        let g = DVec2::new(gx as f64, gz as f64) / (2.0 * e);
        if g.length() < 1e-4 {
            break;
        }
        p -= g.normalize() * 8.0;
        let hh = map.base_height_at(p.x, p.y);
        if !map.in_bounds(p.x, p.y) || map.water_at(p.x, p.y).is_some() {
            break;
        }
        out.push(p);
        flat = if g.length() < 0.12 { flat + 1 } else { 0 };
        if flat >= 4 || hh < top - 700.0 || hh < 20.0 {
            break;
        }
    }
    out
}

/// Zigzags across a fall line (given summit first): the trail turns every `period` meters, swinging `swing` meters
/// to each side. Foot first.
fn switchbacks(fall: &[DVec2], swing: f64, period: f64) -> Vec<DVec2> {
    let up: Vec<DVec2> = fall.iter().rev().copied().collect();
    let mut out = Vec::new();
    let mut s = 0.0;
    for w in up.windows(2) {
        let len = w[0].distance(w[1]);
        let dir = (w[1] - w[0]) / len.max(1e-6);
        let side = DVec2::new(-dir.y, dir.x);
        let mut t = 0.0;
        while t < len {
            let along = s + t;
            // A triangle wave, flattened at the turns.
            let phase = (along / period).fract();
            let tri = if phase < 0.5 { phase * 4.0 - 1.0 } else { 3.0 - phase * 4.0 };
            // Narrower near the summit.
            let total = up.len() as f64 * 8.0;
            let narrow = (1.0 - along / total).clamp(0.25, 1.0);
            out.push(w[0] + dir * t + side * tri * swing * narrow);
            t += 2.5;
        }
        s += len;
    }
    out.push(*up.last().unwrap());
    out
}

/// Around and around the mountain from its foot (at `foot`) to its summit, `turns` times.
fn spiral(summit: DVec2, foot: DVec2, turn: f64, turns: f64) -> Vec<DVec2> {
    let r_foot = summit.distance(foot).max(60.0);
    let a0 = (foot - summit).y.atan2((foot - summit).x);
    let total = turns * std::f64::consts::TAU;
    let mut out = Vec::new();
    let mut a = 0.0;
    while a < total {
        let r = r_foot + (12.0 - r_foot) * (a / total);
        out.push(summit + DVec2::new((a0 + turn * a).cos(), (a0 + turn * a).sin()) * r);
        a += 4.0 / r.max(12.0);
    }
    out.push(summit);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{WorldConfig, generate};

    #[test]
    fn one_continent_with_roads_bridges_and_trails() {
        let map = generate(WorldConfig { seed: 2, ..Default::default() }, &|_, _| {});
        // One piece of land.
        let n = map.n;
        let mut seen = vec![false; n * n];
        let start = (0..n * n).find(|&k| map.height[k] > 0.0).unwrap();
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(k) = stack.pop() {
            let (i, j) = (k % n, k / n);
            for (di, dj) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                let (ni, nj) = (i as i32 + di, j as i32 + dj);
                if ni >= 0 && nj >= 0 && (ni as usize) < n && (nj as usize) < n {
                    let nk = nj as usize * n + ni as usize;
                    if !seen[nk] && map.height[nk] > 0.0 {
                        seen[nk] = true;
                        stack.push(nk);
                    }
                }
            }
        }
        let land = (0..n * n).filter(|&k| map.height[k] > 0.0).count();
        assert_eq!(land, seen.iter().filter(|s| **s).count(), "the land is in more than one piece");

        // Every walled town has a road from one of its gates.
        let towns: Vec<_> = map.settlements.iter().filter(|s| s.wall_radius > 0.0).collect();
        assert!(towns.len() >= 3, "only {} towns", towns.len());
        for t in &towns {
            let reached = map.roads.routes.iter().filter(|r| r.kind == RouteKind::Road).any(|r| [r.points[0], *r.points.last().unwrap()].iter().any(|p| p.distance(t.center) < t.wall_radius + 60.0));
            assert!(reached, "no road reaches {}", t.name);
        }

        // Roads never wade: off the bridges, the ground is dry.
        let mut wet = 0;
        let mut samples = 0;
        for r in map.roads.routes.iter().filter(|r| r.kind != RouteKind::Trail) {
            for (a, b) in r.segments() {
                let steps = (a.distance(b) / 4.0).ceil() as usize;
                for s in 0..=steps {
                    let p = a.lerp(b, s as f64 / steps.max(1) as f64);
                    samples += 1;
                    if map.water_at(p.x, p.y).is_some_and(|w| w > map.height_at(p.x, p.y) + 0.3) {
                        wet += 1;
                    }
                }
            }
        }
        eprintln!("{} routes, {} bridges, {wet} of {samples} road samples under water", map.roads.routes.len(), map.roads.bridges.len());
        assert!((wet as f64) < samples as f64 * 0.003, "{wet} of {samples} road samples are under water");
        assert!(!map.roads.bridges.is_empty(), "no bridges");

        // Trails reach summits.
        let trails: Vec<_> = map.roads.routes.iter().filter(|r| r.kind == RouteKind::Trail).collect();
        assert!(!trails.is_empty(), "no mountain trails");
    }
}
