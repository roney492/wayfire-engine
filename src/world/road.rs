//! Roads over the terrain. They are laid before the ground is given to the world: the ground is
//! levelled along them so that a car runs smoothly, they are painted into it as earth or gravel,
//! they cross water on wooden bridges, and no grass grows on them.
//!
//! ```ignore
//! let way = terrain.route(from, to, 0.0, |p| p.distance(house) < 11.0).unwrap();
//! terrain.lay_road(&Road::dirt(way), 0.0); // 0.0 is the water's level
//! world.set_terrain(terrain);
//! ```

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use super::car::model::Build;
use super::*;

/// The steepest a road goes.
const GRADE: f32 = 0.14;
/// The slope of the banks of a cutting and of an embankment.
const BANK: f32 = 0.7;
/// Metres the deck of a bridge stands over the water.
const DECK: f32 = 0.9;
/// The squares `route` looks for a way over, in metres.
const STEP: f32 = 4.0;
/// Streets that share ground: how often each is moved towards the others, how hard, and how much each point is held to
/// where it would be by itself, all against how alike two points a metre apart are moved.
const ROUNDS: usize = 400;
const HOLD: f32 = 0.05;
const BACK: f32 = 0.0002;

#[derive(Clone)]
pub struct Road {
    /// The line down its middle, over the ground (x, z).
    pub points: Vec<Vec2>,
    /// Metres across.
    pub width: f32,
    /// Grey chippings; else earth worn into two ruts with grass between.
    pub gravel: bool,
}

impl Road {
    pub fn dirt(points: Vec<Vec2>) -> Road {
        Road { points, width: 3.2, gravel: false }
    }

    pub fn gravel(points: Vec<Vec2>) -> Road {
        Road { points, width: 3.8, gravel: true }
    }
}

/// Metres up to 16 either way, half a millimetre fine: a map has millions of them.
#[derive(Clone, Copy)]
struct Metres(i16);

impl Metres {
    fn of(v: f32) -> Metres {
        Metres((v * 2000.0).round() as i16)
    }

    fn get(self) -> f32 {
        self.0 as f32 / 2000.0
    }
}

/// What the roads have done to a terrain.
#[derive(Default)]
pub(crate) struct Roads {
    /// A map of squares a metre each, `side` by `side`, row by row along z: how far each is outside
    /// the nearest road's edge (up to 8 m), how far from its middle, and what it is made of.
    pub(crate) side: usize,
    edge: Vec<Metres>,
    middle: Vec<Metres>,
    gravel: Vec<bool>,
    /// Grid points of the ground that a road has levelled, which later ones leave be.
    pub(super) level: Vec<bool>,
    /// Lengths of deck: the two ends on the road's top, and the width.
    pub(crate) bridges: Vec<(Vec3, Vec3, f32)>,
}

/// The line through `points`, a point every metre or so.
fn every_metre(points: &[Vec2]) -> Vec<Vec2> {
    let mut line = vec![points[0]];
    for pair in points.windows(2) {
        let n = pair[0].distance(pair[1]).ceil().max(1.0) as usize;
        line.extend((1..=n).map(|i| pair[0].lerp(pair[1], i as f32 / n as f32)));
    }
    // corners rounded off, the ends staying put
    for _ in 0..3 {
        let was = line.clone();
        for i in 1..line.len() - 1 {
            let half = 5.min(i).min(line.len() - 1 - i);
            line[i] = was[i - half..=i + half].iter().sum::<Vec2>() / (2 * half + 1) as f32;
        }
    }
    line
}

/// How high the road's top is at each point of `line`: the ground smoothed, never steeper than
/// `GRADE`, clear of the water, and at the height of a road already there where it runs on one.
fn profile(line: &[Vec2], ground: &[f32], water: f32, laid: &[Option<f32>]) -> Vec<f32> {
    let mut y: Vec<f32> = ground.iter().zip(laid).map(|(&h, laid)| laid.unwrap_or(h.max(water + DECK))).collect();
    for _ in 0..3 {
        let was = y.clone();
        for i in (1..y.len() - 1).filter(|&i| laid[i].is_none()) {
            let half = 10.min(i).min(was.len() - 1 - i);
            y[i] = was[i - half..=i + half].iter().sum::<f32>() / (2 * half + 1) as f32;
        }
    }
    // up the line, then back down it
    let up = (1..y.len()).map(|i| (i, i - 1));
    let down = (0..y.len() - 1).rev().map(|i| (i, i + 1));
    for (i, before) in up.chain(down).filter(|&(i, _)| laid[i].is_none()) {
        let rise = GRADE * line[i].distance(line[before]);
        y[i] = y[i].clamp(y[before] - rise, y[before] + rise);
    }
    for i in (0..y.len()).filter(|&i| laid[i].is_none() && ground[i] < water + 0.2) {
        y[i] = y[i].max(water + DECK);
    }
    y
}

/// How far `p` is from the middle line of a deck, over the ground; far if it is past its ends.
fn off_deck(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let (p, a, b) = (Vec2::new(p.x, p.z), Vec2::new(a.x, a.z), Vec2::new(b.x, b.z));
    let along = (p - a).dot(b - a) / (b - a).length_squared().max(1e-6);
    if (-0.1..=1.1).contains(&along) { p.distance(a.lerp(b, along)) } else { f32::MAX }
}

/// A point of the ground's grid with a road near it.
#[derive(Clone, Copy)]
struct Near {
    k: usize,
    /// How far outside what the road levels: less than none on it.
    out: f32,
    /// The point of the road it is by, and how far on from that one towards the next.
    i: usize,
    part: f32,
}

impl Near {
    /// How high the road is there.
    fn high(&self, top: &[f32]) -> f32 {
        top[self.i] + (top[self.i + 1] - top[self.i]) * self.part
    }
}

impl Terrain {
    /// Level the ground along `road` and remember it, to be painted and bridged by
    /// `World::set_terrain`. Where the ground is under `water` it is left, and a bridge goes over.
    /// Gives the line it took down the middle, its corners rounded, a point every metre or so.
    pub fn lay_road(&mut self, road: &Road, water: f32) -> Vec<Vec2> {
        if road.points.len() < 2 {
            return Vec::new();
        }
        let line = every_metre(&road.points);
        let ground: Vec<f32> = line.iter().map(|p| self.lie_at(p.x, p.y)).collect();
        // where it runs on one laid before, over ground or deck, it goes at that one's height
        let laid: Vec<Option<f32>> = line
            .iter()
            .zip(&ground)
            .map(|(&p, &ground)| {
                let deck = self.roads.bridges.iter().find_map(|&(a, b, width)| {
                    let at = Vec3::new(p.x, 0.0, p.y);
                    (off_deck(at, a, b) < width * 0.5).then(|| {
                        let (from, to) = (Vec2::new(a.x, a.z), Vec2::new(b.x, b.z));
                        a.y + (b.y - a.y) * ((p - from).dot(to - from) / (to - from).length_squared().max(1e-6)).clamp(0.0, 1.0)
                    })
                });
                deck.or_else(|| self.road_near(p.x, p.y, 0.0).then_some(ground))
            })
            .collect();
        let top = profile(&line, &ground, water, &laid);
        let (half, n) = (road.width * 0.5, self.cells as isize);
        // flat a little past the edges, so that no wheel hangs off a cell that slopes
        let flat = half + self.cell * 0.75;
        let reach = ((flat + 10.0) / self.cell).ceil() as isize;
        // for each grid point in reach: the nearest point of the line
        let mut near: HashMap<usize, (f32, usize)> = HashMap::new();
        for (i, p) in line.iter().enumerate() {
            let (ci, cj) = (((p.x + self.half()) / self.cell).round() as isize, ((p.y + self.half()) / self.cell).round() as isize);
            for gj in (cj - reach).max(0)..=(cj + reach).min(n) {
                for gi in (ci - reach).max(0)..=(ci + reach).min(n) {
                    let at = Vec2::new(gi as f32, gj as f32) * self.cell - self.half();
                    let (k, d) = ((gj * (n + 1) + gi) as usize, at.distance(*p));
                    let best = near.entry(k).or_insert((d, i));
                    if d < best.0 {
                        *best = (d, i);
                    }
                }
            }
        }
        self.roads.level.resize(self.heights.len(), false);
        for (k, (d, i)) in near {
            let natural = self.heights[k];
            // the bed of a river is left, to be bridged; marsh and shore are filled
            if self.roads.level[k] || natural < water - 0.3 {
                continue;
            }
            if d <= flat {
                self.heights[k] = top[i];
                self.roads.level[k] = true;
            } else {
                let room = (d - flat) * BANK;
                self.heights[k] = natural.clamp(top[i] - room, top[i] + room);
            }
        }
        self.weigh();
        self.paint(&line, road);
        self.deck(&line, &top, &ground, road.width, water);
        line
    }

    /// Level the ground along the streets of a town as `lay_road` does along one road, but all of them at once: what is
    /// levelled for two of them, where they meet or cross or run side by side, is at one height, and each comes to it
    /// bit by bit from the height it has by itself. (One after the other, the first would keep what they share, and
    /// there would be a step beside it.) What was levelled before stays as it is.
    pub fn lay_roads(&mut self, roads: &[Road], water: f32) -> Vec<Vec<Vec2>> {
        let roads: Vec<&Road> = roads.iter().filter(|road| road.points.len() > 1).collect();
        let lines: Vec<Vec<Vec2>> = roads.iter().map(|road| every_metre(&road.points)).collect();
        let grounds: Vec<Vec<f32>> = lines.iter().map(|line| line.iter().map(|p| self.lie_at(p.x, p.y)).collect()).collect();
        // how high each is by itself, the points of all of them in one row
        let own: Vec<f32> = lines.iter().zip(&grounds).flat_map(|(line, ground)| profile(line, ground, water, &vec![None; line.len()])).collect();
        let mut near = Vec::new();
        let mut from = 0;
        for (road, line) in roads.iter().zip(&lines) {
            self.along(line, from, road.width * 0.5 + self.cell * 0.75, &mut near);
            from += line.len();
        }
        near.sort_by(|a, b| a.k.cmp(&b.k).then(a.out.total_cmp(&b.out)).then(a.i.cmp(&b.i)));
        self.roads.level.resize(self.heights.len(), false);

        // what is levelled for more than one, or was before
        let shared: Vec<(Option<f32>, &[Near])> = near
            .chunk_by(|a, b| a.k == b.k)
            .map(|of| (self.roads.level[of[0].k].then(|| self.heights[of[0].k]), &of[..of.partition_point(|at| at.out <= self.cell)]))
            .filter(|(before, of)| of.len() > usize::from(before.is_none()))
            .collect();
        let mut top = own.clone();
        let mut pulls = vec![[0.0f32; 2]; top.len()];
        let mut passed: Vec<[f32; 2]> = Vec::new();
        for _ in 0..ROUNDS {
            pulls.fill([0.0; 2]);
            for (before, of) in &shared {
                let level = before.unwrap_or_else(|| of.iter().map(|at| at.high(&top)).sum::<f32>() / of.len() as f32);
                for at in *of {
                    let by = level - at.high(&top);
                    for (i, share) in [(at.i, 1.0 - at.part), (at.i + 1, at.part)] {
                        pulls[i][0] += by * share;
                        pulls[i][1] += share;
                    }
                }
            }
            // each is moved as its neighbours are, a little less, and towards what it shares: solved from one end of
            // a road, by what the next would have of it, and then back
            let mut from = 0;
            for line in &lines {
                let all = from..from + line.len();
                passed.clear();
                for i in all.clone() {
                    let [by, much] = pulls[i];
                    let to = HOLD * (much * (top[i] - own[i]) + by);
                    let [share, sum] = passed.last().copied().unwrap_or([0.0; 2]);
                    let beside = [i > all.start, i + 1 < all.end].map(|there| f32::from(u8::from(there)));
                    let whole = BACK + HOLD * much + beside[0] + beside[1] - share;
                    passed.push([1.0 / whole, (to + sum) / whole]);
                }
                let mut moved = 0.0;
                for (i, [share, sum]) in all.zip(&passed).rev() {
                    moved = sum + share * moved;
                    top[i] = own[i] + moved;
                }
                from += line.len();
            }
        }

        for of in near.chunk_by(|a, b| a.k == b.k) {
            let k = of[0].k;
            // the bed of a river is left, to be bridged
            if self.roads.level[k] || self.heights[k] < water - 0.3 {
                continue;
            }
            let on = &of[..of.partition_point(|at| at.out <= 0.0)];
            self.roads.level[k] = !on.is_empty();
            self.heights[k] = if on.is_empty() {
                of.iter().fold(self.heights[k], |high, at| high.clamp(at.high(&top) - at.out * BANK, at.high(&top) + at.out * BANK))
            } else {
                // the more a road's the farther it is inside its edge, so that from one to the next there is no step
                let (sum, share) = on.iter().fold((0.0, 0.0), |(sum, share), at| (sum + at.high(&top) * (0.01 - at.out), share + 0.01 - at.out));
                sum / share
            };
        }
        self.weigh();
        let mut from = 0;
        for ((road, line), ground) in roads.iter().zip(&lines).zip(&grounds) {
            self.paint(line, road);
            self.deck(line, &top[from..from + line.len()], ground, road.width, water);
            from += line.len();
        }
        lines
    }

    /// The grid points a road comes near to, `flat` being how far to each side it levels and `from` the number of its
    /// first point. One that it levels is given for each time that it comes by.
    fn along(&self, line: &[Vec2], from: usize, flat: f32, near: &mut Vec<Near>) {
        let (n, wide) = (self.cells as isize, ((flat + 10.0) / self.cell).ceil() as isize);
        // of each the last time it came by, and which piece of the line that was
        let mut last: HashMap<usize, (Near, usize)> = HashMap::new();
        for (i, pair) in line.windows(2).enumerate() {
            let way = pair[1] - pair[0];
            let [ci, cj] = [pair[0].x, pair[0].y].map(|v| ((v + self.half()) / self.cell).round() as isize);
            for (gi, gj) in ((cj - wide).max(0)..=(cj + wide).min(n)).flat_map(|gj| ((ci - wide).max(0)..=(ci + wide).min(n)).map(move |gi| (gi, gj))) {
                let at = Vec2::new(gi as f32, gj as f32) * self.cell - self.half();
                let part = ((at - pair[0]).dot(way) / way.length_squared().max(1e-6)).clamp(0.0, 1.0);
                let here = Near { k: (gj * (n + 1) + gi) as usize, out: at.distance(pair[0] + way * part) - flat, i: from + i, part };
                let (best, piece) = last.entry(here.k).or_insert((here, i));
                let close = here.out <= self.cell;
                if close && best.out <= self.cell && *piece + 1 < i {
                    near.push(std::mem::replace(best, here));
                } else if here.out < best.out {
                    *best = here;
                }
                if close {
                    *piece = i;
                }
            }
        }
        near.extend(last.into_values().map(|(near, _)| near).filter(|near| near.out <= 10.0));
    }

    /// Deck wherever the ground is far under a road's top.
    fn deck(&mut self, line: &[Vec2], top: &[f32], ground: &[f32], width: f32, water: f32) {
        // deck wherever the ground has fallen away beneath it over water, or into a gully; a
        // shallow dip on dry ground, as beside an earlier road, is simply driven through
        let under: Vec<f32> = line.iter().zip(top).map(|(p, &y)| y - self.lie_at(p.x, p.y)).collect();
        let hollow: Vec<bool> = under.iter().zip(ground).map(|(&d, &g)| d > 1.2 || d > 0.35 && g < water + 0.2).collect();
        let at = |i: usize| Vec3::new(line[i].x, top[i], line[i].y);
        let old = self.roads.bridges.len();
        let mut i = 0;
        while i < line.len() {
            if !hollow[i] {
                i += 1;
                continue;
            }
            let end = (i..line.len()).find(|&j| !hollow[j]).unwrap_or(line.len());
            let (mut from, mut to) = (i.saturating_sub(3), (end + 2).min(line.len() - 1));
            // out to where the ground comes up to the deck, or its end would be a step to hit
            while from > 0 && under[from] > 0.08 {
                from -= 1;
            }
            while to < line.len() - 1 && under[to] > 0.08 {
                to += 1;
            }
            let spans = (to - from).div_ceil(4).max(1);
            for s in 0..spans {
                let (a, b) = (from + (to - from) * s / spans, from + (to - from) * (s + 1) / spans);
                let (a, b) = (at(a), at(b));
                // one road run along another crosses by the deck that is there
                let decked = |p: Vec3| self.roads.bridges[..old].iter().any(|d| off_deck(p, d.0, d.1) < 0.6);
                if ![a, (a + b) * 0.5, b].into_iter().all(decked) {
                    self.roads.bridges.push((a, b, width));
                }
            }
            i = to.max(end);
        }
    }

    /// Squares a side of a map of the ground, a metre each.
    pub(crate) fn map_side(&self) -> usize {
        (self.cells as f32 * self.cell).round() as usize
    }

    fn paint(&mut self, line: &[Vec2], road: &Road) {
        if self.roads.side == 0 {
            let side = self.map_side();
            let roads = &mut self.roads;
            (roads.side, roads.edge, roads.middle, roads.gravel) = (side, vec![Metres::of(8.0); side * side], vec![Metres::of(8.0); side * side], vec![false; side * side]);
        }
        let (side, half) = (self.roads.side as isize, road.width * 0.5);
        let origin = -(side as f32) * 0.5;
        let reach = half + 2.0;
        for pair in line.windows(2) {
            let (low, high) = ((pair[0].min(pair[1]) - reach - origin).floor(), (pair[0].max(pair[1]) + reach - origin).ceil());
            for z in (low.y as isize).max(0)..(high.y as isize).min(side) {
                for x in (low.x as isize).max(0)..(high.x as isize).min(side) {
                    let p = Vec2::new(x as f32 + 0.5, z as f32 + 0.5) + origin;
                    let way = pair[1] - pair[0];
                    let along = ((p - pair[0]).dot(way) / way.length_squared().max(1e-6)).clamp(0.0, 1.0);
                    let d = p.distance(pair[0] + way * along);
                    let k = (z * side + x) as usize;
                    if d - half < self.roads.edge[k].get() {
                        (self.roads.edge[k], self.roads.middle[k], self.roads.gravel[k]) = (Metres::of(d - half), Metres::of(d), road.gravel);
                    }
                }
            }
        }
    }

    /// The square of the road map that `x`, `z` is in.
    fn square(&self, x: f32, z: f32) -> Option<usize> {
        let side = self.roads.side as f32;
        let (i, j) = ((x + side * 0.5).floor(), (z + side * 0.5).floor());
        (i >= 0.0 && j >= 0.0 && i < side && j < side).then(|| j as usize * self.roads.side + i as usize)
    }

    /// Whether `x`, `z` is on a road or within `margin` metres (up to 2) of its edge.
    pub fn road_near(&self, x: f32, z: f32, margin: f32) -> bool {
        self.square(x, z).is_some_and(|k| self.roads.edge[k].get() < margin)
    }

    /// How far a point is outside the edge of the nearest road (below 0 on it), smooth from one
    /// square of the road map to the next, and whether that road is gravel; none away from any.
    pub(super) fn road_off(&self, x: f32, z: f32) -> Option<(f32, bool)> {
        let at = self.square(x, z)?;
        let (u, v) = ((x - 0.5).floor(), (z - 0.5).floor());
        let edge = |i: f32, j: f32| self.square(u + i + 0.5, v + j + 0.5).map_or(8.0, |k| self.roads.edge[k].get());
        let (a, b) = (x - 0.5 - u, z - 0.5 - v);
        let row = |j: f32| edge(0.0, j) * (1.0 - a) + edge(1.0, j) * a;
        let off = row(0.0) * (1.0 - b) + row(1.0) * b;
        (off < 3.0).then_some((off, self.roads.gravel[at]))
    }

    /// On a road: whether it is a gravel one.
    pub(crate) fn road_under(&self, x: f32, z: f32) -> Option<bool> {
        self.square(x, z).filter(|&k| self.roads.edge[k].get() < 0.2).map(|k| self.roads.gravel[k])
    }

    /// The road map as a picture for the ground to be painted from: red is how much is road, green
    /// how far from its middle (8 m for all of it), blue gravel, and what is laid of sand in alpha. One square of
    /// nothing with neither.
    pub(crate) fn road_picture(&self) -> RgbaImage {
        let side = if self.sand.is_empty() && self.worn.is_empty() { self.roads.side.max(1) } else { self.map_side() } as u32;
        RgbaImage::from_fn(side, side, |x, z| {
            let k = (z * side + x) as usize;
            let sand = self.sand.get(k).copied().unwrap_or(255);
            // (blue up to 0.45 is how far it is worn bare, and over it chippings)
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            let worn = self.worn_square(k);
            let Some(edge) = self.roads.edge.get(k).map(|e| e.get()) else { return image::Rgba([0, 255, byte(worn * 0.45), sand]) };
            let chippings = self.roads.gravel[k] && (edge < 1.5 || self.worn.is_empty());
            image::Rgba([byte(0.5 - edge), byte(self.roads.middle[k].get() / 8.0), if chippings { 255 } else { byte(worn * 0.45) }, sand])
        })
    }

    /// How far a square of the map is worn bare, 0 to 1: by what a game says, and on the shoulders of roads, where any was
    /// said.
    fn worn_square(&self, k: usize) -> f32 {
        let Some(&worn) = self.worn.get(k) else { return 0.0 };
        let shoulder = self.roads.edge.get(k).map_or(0.0, |edge| 1.0 - (edge.get() - 0.2) / 1.8);
        (worn as f32 / 255.0).max(shoulder.clamp(0.0, 1.0))
    }

    /// The same of a place.
    pub(crate) fn worn_at(&self, x: f32, z: f32) -> f32 {
        let side = self.map_side();
        let [i, j] = [x, z].map(|v| (v + side as f32 * 0.5).clamp(0.0, side as f32 - 1.0) as usize);
        self.worn_square(j * side + i)
    }

    /// A way for a road from `from` to `to` that keeps to gentle ground, crosses as little water
    /// as it can, takes to a road already laid, turns no sharper than a car can, and stays out of
    /// where `blocked` says.
    pub fn route(&self, from: Vec2, to: Vec2, water: f32, blocked: impl Fn(Vec2) -> bool) -> Option<Vec<Vec2>> {
        use rapier3d::glamx::IVec2;
        // round in order, so that the difference of two is how far it turns, in eighths
        const WAYS: [(i32, i32); 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];
        let half = self.half() - STEP;
        let n = (2.0 * half / STEP) as i32 + 1;
        let square = |p: Vec2| ((p + half) / STEP).round().as_ivec2().clamp(IVec2::ZERO, IVec2::splat(n - 1));
        let middle = |id: IVec2| id.as_vec2() * STEP - half;
        let place = |state: usize| IVec2::new((state / 9) as i32 % n, (state / 9) as i32 / n);
        // where it is and the way it came there; 8 for the start, which may set off any way
        let state = |id: IVec2, way: usize| (id.y * n + id.x) as usize * 9 + way;
        let (start, goal) = (state(square(from), 8), square(to));
        let mut cost = vec![f32::MAX; (n * n) as usize * 9];
        let mut back = vec![usize::MAX; (n * n) as usize * 9];
        let mut waiting = BinaryHeap::new();
        cost[start] = 0.0;
        waiting.push((Reverse(0u64), start));
        while let Some((_, at)) = waiting.pop() {
            let (id, came) = (place(at), at % 9);
            if id == goal {
                let mut way = vec![to];
                let mut k = back[at];
                while k != usize::MAX && k != start {
                    way.push(middle(place(k)));
                    k = back[k];
                }
                way.push(from);
                way.reverse();
                return Some(way);
            }
            let here = middle(id);
            let low = self.lie_at(here.x, here.y);
            for (heading, (dx, dz)) in WAYS.into_iter().enumerate() {
                let turn = if came == 8 { 0 } else { (heading + 8 - came) % 8 };
                let turn = turn.min(8 - turn);
                let next = id + IVec2::new(dx, dz);
                // a square's step on and then back the way it came is no road
                if turn > 2 || next.x < 0 || next.y < 0 || next.x >= n || next.y >= n {
                    continue;
                }
                let there = middle(next);
                if next != goal && blocked(there) {
                    continue;
                }
                let high = self.lie_at(there.x, there.y);
                let length = here.distance(there);
                let slope = (high.max(water + DECK) - low.max(water + DECK)) / length;
                let mut step = length * (1.0 + (slope / 0.09).powi(2));
                if high < water + 0.2 {
                    step *= 5.0;
                }
                if self.road_near(there.x, there.y, 0.0) {
                    step *= 0.35;
                }
                let new = cost[at] + step + [0.0, 2.0, 12.0][turn];
                let k = state(next, heading);
                if new < cost[k] {
                    (cost[k], back[k]) = (new, at);
                    let left = new + there.distance(to) * 0.6;
                    waiting.push((Reverse((left * 100.0) as u64), k));
                }
            }
        }
        None
    }
}

impl World {
    /// Whether `x`, `z` is on a road or within `margin` metres (up to 2) of one: for keeping trees,
    /// rocks and fences off it.
    pub fn road_near(&self, x: f32, z: f32, margin: f32) -> bool {
        self.terrain.as_ref().is_some_and(|t| t.road_near(x, z, margin))
    }

    /// The decks, rails and piers of the bridges, solid and drawn.
    pub(super) fn build_bridges(&mut self) {
        let Some(terrain) = &self.terrain else { return };
        let spans = terrain.roads.bridges.clone();
        for (i, &(a, b, width)) in spans.iter().enumerate() {
            let way = b - a;
            let (length, middle) = (way.length(), (a + b) * 0.5);
            let turn = Quat::from_rotation_y(way.x.atan2(way.z)) * Quat::from_rotation_x(-(way.y / length.max(0.01)).asin());
            let wood = [0.1, 0.062, 0.035];
            let dark = [0.055, 0.035, 0.022];
            let half = Vec3::new(width * 0.5 + 0.6, 0.1, length * 0.5 + 0.06);
            let mut build = Build::default();
            let at = |x: f32, y: f32, z: f32| Mat4::from_translation(Vec3::new(x, y, z));
            // planks, with the gaps between them showing as darker ones
            let planks = (length / 0.32).ceil().max(1.0) as usize;
            for p in 0..planks {
                let z = -length * 0.5 + (p as f32 + 0.5) * length / planks as f32;
                let color = if p % 2 == 0 { wood } else { [wood[0] * 0.8, wood[1] * 0.8, wood[2] * 0.8] };
                build.boxed(at(0.0, -0.1, z), Vec3::new(half.x, 0.1, length / planks as f32 * 0.47), color);
            }
            let mut solids = vec![(Pose::from_translation(Vec3::new(0.0, -0.15, 0.0)), SharedShape::cuboid(half.x, 0.15, half.z))];
            for side in [1.0, -1.0] {
                let x = side * (half.x - 0.08);
                // no rail where it would stand in the way over another deck, as where roads fork
                let in_the_way = [-0.5, 0.0, 0.5].into_iter().any(|k| {
                    let p = middle + turn * Vec3::new(x, 0.0, length * k);
                    spans.iter().enumerate().any(|(j, d)| j != i && off_deck(p, d.0, d.1) < d.2 * 0.5 - 0.2 && (p.y - d.0.y).abs() < 1.5)
                });
                if in_the_way {
                    build.boxed(at(side * width * 0.35, -0.3, 0.0), Vec3::new(0.1, 0.12, half.z), dark);
                    continue;
                }
                build.boxed(at(x, 0.82, 0.0), Vec3::new(0.06, 0.05, half.z), dark);
                build.boxed(at(x, 0.42, 0.0), Vec3::new(0.035, 0.035, half.z), dark);
                build.boxed(at(x, 0.42, -length * 0.5 + 0.1), Vec3::new(0.07, 0.45, 0.07), dark);
                // a beam under the planks
                build.boxed(at(side * width * 0.35, -0.3, 0.0), Vec3::new(0.1, 0.12, half.z), dark);
                solids.push((Pose::from_translation(Vec3::new(x, 0.45, 0.0)), SharedShape::cuboid(0.07, 0.45, half.z)));
            }
            // a pier down to the bed at the far end
            let bed = self.terrain.as_ref().map_or(middle.y, |t| t.height_at(b.x, b.z));
            let deep = (b.y - 0.3 - bed) * 0.5;
            if deep > 0.3 {
                for side in [1.0, -1.0] {
                    let top = turn.inverse() * (b - middle) + Vec3::new(side * width * 0.35, -0.3 - deep, -0.15);
                    build.boxed(Mat4::from_translation(top) * Mat4::from_quat(turn.inverse()), Vec3::new(0.13, deep + 0.1, 0.13), dark);
                }
            }
            let mesh = build.mesh(self.bridge_material);
            let mesh = self.add_mesh(if self.bridge_material.is_some() { mesh.grained(2.0) } else { mesh });
            let pose = Pose::from_parts(middle, turn);
            self.add_static("bridge", mesh, Mat4::from_rotation_translation(turn, middle), Some((SharedShape::compound(solids), pose)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ridge across the middle and a river east of it.
    fn land(x: f32, z: f32) -> f32 {
        let ridge = (14.0 - z.abs()).max(0.0) * 0.6;
        if (x - 40.0).abs() < 9.0 { -2.0 } else { 1.0 + if x < 20.0 { ridge } else { 0.0 } }
    }

    #[test]
    fn a_road_is_level_enough_to_drive_and_nothing_grows_on_it() {
        let mut terrain = Terrain::from_fn(128, 2.0, land);
        terrain.lay_road(&Road::dirt(vec![Vec2::new(0.0, -60.0), Vec2::new(0.0, 60.0)]), 0.0);
        let mut last = terrain.height_at(0.0, -55.0);
        for z in -54..55 {
            let y = terrain.height_at(0.0, z as f32);
            assert!((y - last).abs() < GRADE + 0.05, "at {z}: {last} to {y}");
            // and level across
            assert!((terrain.height_at(1.4, z as f32) - y).abs() < 0.2, "across at {z}");
            last = y;
        }
        assert!(terrain.road_near(0.5, 10.0, 0.0) && !terrain.road_near(6.0, 10.0, 0.5));
        assert_eq!(terrain.road_under(0.0, 0.0), Some(false));
        assert!(terrain.roads.bridges.is_empty());
    }

    #[test]
    fn streets_laid_together_meet_with_no_step() {
        // on a hill that falls to one side, across the ground's squares at an angle: the two ways of a wide street, one
        // that crosses both, and one that comes up to them and goes back down beside itself
        let way = Vec2::new(0.4, 1.0).normalize();
        let at = |along: f32, off: f32| way * along + way.perp() * off;
        for apart in [7.0, 8.0, 10.0, 12.0, 14.0] {
            let mut terrain = Terrain::from_fn(128, 2.0, |x, z| 20.0 + Vec2::new(x, z).dot(way.perp()) * 0.12);
            let ways = [-0.5, 0.5].map(|side| (-20..=20).map(|k| at(k as f32 * 3.0, side * apart)).collect::<Vec<_>>());
            let across = (-20..=20).map(|k| at(20.0, k as f32 * 3.0)).collect();
            let back = (-20..=-2).map(|k| at(-20.0, k as f32 * 3.0)).chain((-20..=-2).rev().map(|k| at(-29.0, k as f32 * 3.0))).collect();
            let roads: Vec<Road> = ways.into_iter().chain([across, back]).map(|points| Road { points, width: 7.0, gravel: true }).collect();
            let lines = terrain.lay_roads(&roads, 0.0);
            assert!(lines.len() == 4 && terrain.roads.bridges.is_empty());
            for (road, line) in lines.iter().enumerate() {
                for pair in line.windows(2) {
                    let side = (pair[1] - pair[0]).normalize_or_zero().perp() * 3.0;
                    let high = [Vec2::ZERO, side, -side].map(|off| [pair[0], pair[1]].map(|p| terrain.height_at(p.x + off.x, p.y + off.y)));
                    for [here, next] in high {
                        assert!((here - next).abs() < 0.15, "{apart} m apart, road {road}: {here} to {next} at {}", pair[0]);
                    }
                    assert!((high[1][0] - high[2][0]).abs() < 0.2, "{apart} m apart, road {road} leans by {} at {}", high[1][0] - high[2][0], pair[0]);
                }
            }
        }
    }

    #[test]
    fn a_way_is_found_round_what_is_blocked() {
        let terrain = Terrain::from_fn(128, 2.0, |_, _| 1.0);
        let house = Vec2::new(0.0, 0.0);
        let way = terrain.route(Vec2::new(-50.0, 0.0), Vec2::new(50.0, 0.0), 0.0, |p| p.distance(house) < 12.0).unwrap();
        assert!(way.iter().all(|p| p.distance(house) >= 12.0), "{way:?}");
        assert_eq!((way[0], way[way.len() - 1]), (Vec2::new(-50.0, 0.0), Vec2::new(50.0, 0.0)));
    }

    #[test]
    fn a_shallow_dip_on_dry_ground_gets_no_bridge() {
        // a trench 1 m deep that the road may not fill, as ground levelled by an earlier road is not
        let trench = |x: f32| (x - 20.0).abs() < 3.0;
        let mut terrain = Terrain::from_fn(128, 2.0, |x, _| if trench(x) { 1.0 } else { 2.0 });
        terrain.roads.level = (0..terrain.heights.len()).map(|k| terrain.heights[k] < 1.5).collect();
        terrain.lay_road(&Road::dirt(vec![Vec2::new(-20.0, 0.0), Vec2::new(60.0, 0.0)]), 0.0);
        assert!(terrain.height_at(20.0, 0.0) < 1.5 && terrain.roads.bridges.is_empty(), "{:?}", terrain.roads.bridges);
    }

    #[test]
    fn a_car_drives_a_road_over_a_bridge() {
        let mut terrain = Terrain::from_fn(128, 2.0, land);
        terrain.lay_road(&Road::gravel(vec![Vec2::new(10.0, 40.0), Vec2::new(70.0, 40.0)]), 0.0);
        assert!(!terrain.roads.bridges.is_empty());
        // the river bed is left
        assert!(terrain.height_at(40.0, 40.0) < -1.5);
        let mut world = World::new();
        world.set_terrain(terrain);
        world.add_water(0.0, 128.0);
        let feet = Vec3::new(14.0, world.height_at(14.0, 40.0).unwrap(), 40.0);
        world.add_car("car", Car::default(), feet, std::f32::consts::FRAC_PI_2);
        world.drive("car", Drive { throttle: 0.6, ..Default::default() });
        let mut lowest = f32::MAX;
        for _ in 0..600 {
            world.step(&Input::default());
            lowest = lowest.min(world.value("car.y").unwrap());
            if world.value("car.x").unwrap() > 60.0 {
                break;
            }
        }
        let (x, y) = (world.value("car.x").unwrap(), world.value("car.y").unwrap());
        assert!(x > 60.0 && lowest > 1.2, "x {x} y {y} lowest {lowest}");
    }
}
