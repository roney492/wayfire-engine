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

/// What the roads have done to a terrain.
#[derive(Default)]
pub(crate) struct Roads {
    /// A map of squares a metre each, `side` by `side`, row by row along z: how far each is outside
    /// the nearest road's edge (up to 8 m), how far from its middle, and what it is made of.
    pub(crate) side: usize,
    edge: Vec<f32>,
    middle: Vec<f32>,
    gravel: Vec<bool>,
    /// Grid points of the ground that a road has levelled, which later ones leave be.
    level: Vec<bool>,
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
/// `GRADE`, and clear of the water.
fn profile(line: &[Vec2], ground: &[f32], water: f32) -> Vec<f32> {
    let mut y: Vec<f32> = ground.iter().map(|&h| h.max(water + DECK)).collect();
    for _ in 0..3 {
        let was = y.clone();
        for i in 1..y.len() - 1 {
            let half = 10.min(i).min(was.len() - 1 - i);
            y[i] = was[i - half..=i + half].iter().sum::<f32>() / (2 * half + 1) as f32;
        }
    }
    for i in (1..y.len()).chain((0..y.len() - 1).rev()).collect::<Vec<_>>() {
        // going up the line first, then down it
        let before = if i > 0 && y[i - 1].is_finite() { i - 1 } else { i + 1 };
        let rise = GRADE * line[i].distance(line[before]);
        y[i] = y[i].clamp(y[before] - rise, y[before] + rise);
    }
    for (y, &ground) in y.iter_mut().zip(ground) {
        if ground < water + 0.2 {
            *y = y.max(water + DECK);
        }
    }
    y
}

impl Terrain {
    /// Level the ground along `road` and remember it, to be painted and bridged by
    /// `World::set_terrain`. Where the ground is under `water` it is left, and a bridge goes over.
    pub fn lay_road(&mut self, road: &Road, water: f32) {
        if road.points.len() < 2 {
            return;
        }
        let line = every_metre(&road.points);
        let ground: Vec<f32> = line.iter().map(|p| self.height_at(p.x, p.y)).collect();
        let top = profile(&line, &ground, water);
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
            if self.roads.level[k] || natural < water + 0.2 {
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
        self.paint(&line, road);
        // deck wherever the ground has fallen away beneath it
        let hollow: Vec<bool> = line.iter().zip(&top).map(|(p, &y)| self.height_at(p.x, p.y) < y - 0.45).collect();
        let at = |i: usize| Vec3::new(line[i].x, top[i], line[i].y);
        let mut i = 0;
        while i < line.len() {
            if !hollow[i] {
                i += 1;
                continue;
            }
            let end = (i..line.len()).find(|&j| !hollow[j]).unwrap_or(line.len());
            let (from, to) = (i.saturating_sub(3), (end + 2).min(line.len() - 1));
            let spans = (to - from).div_ceil(4).max(1);
            for s in 0..spans {
                let (a, b) = (from + (to - from) * s / spans, from + (to - from) * (s + 1) / spans);
                self.roads.bridges.push((at(a), at(b), road.width));
            }
            i = end;
        }
    }

    fn paint(&mut self, line: &[Vec2], road: &Road) {
        if self.roads.side == 0 {
            let side = (self.cells as f32 * self.cell).round() as usize;
            let roads = &mut self.roads;
            (roads.side, roads.edge, roads.middle, roads.gravel) = (side, vec![8.0; side * side], vec![8.0; side * side], vec![false; side * side]);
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
                    if d - half < self.roads.edge[k] {
                        (self.roads.edge[k], self.roads.middle[k], self.roads.gravel[k]) = (d - half, d, road.gravel);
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
        self.square(x, z).is_some_and(|k| self.roads.edge[k] < margin)
    }

    /// On a road: whether it is a gravel one.
    pub(crate) fn road_under(&self, x: f32, z: f32) -> Option<bool> {
        self.square(x, z).filter(|&k| self.roads.edge[k] < 0.2).map(|k| self.roads.gravel[k])
    }

    /// The road map as a picture for the ground to be painted from: red is how much is road, green
    /// how far from its middle (8 m for all of it), blue gravel. One square of nothing with no road.
    pub(crate) fn road_picture(&self) -> RgbaImage {
        let side = self.roads.side.max(1) as u32;
        RgbaImage::from_fn(side, side, |x, z| {
            let k = (z * side + x) as usize;
            let Some(&edge) = self.roads.edge.get(k) else { return image::Rgba([0, 255, 0, 255]) };
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            image::Rgba([byte(0.5 - edge), byte(self.roads.middle[k] / 8.0), if self.roads.gravel[k] { 255 } else { 0 }, 255])
        })
    }

    /// A way for a road from `from` to `to` that keeps to gentle ground, crosses as little water
    /// as it can, takes to a road already laid, and stays out of where `blocked` says.
    pub fn route(&self, from: Vec2, to: Vec2, water: f32, blocked: impl Fn(Vec2) -> bool) -> Option<Vec<Vec2>> {
        let half = self.half() - STEP;
        let n = (2.0 * half / STEP) as i32 + 1;
        let square = |p: Vec2| ((p + half) / STEP).round().as_ivec2().clamp(rapier3d::glamx::IVec2::ZERO, rapier3d::glamx::IVec2::splat(n - 1));
        let middle = |id: rapier3d::glamx::IVec2| id.as_vec2() * STEP - half;
        let index = |id: rapier3d::glamx::IVec2| (id.y * n + id.x) as usize;
        let (start, goal) = (square(from), square(to));
        let mut cost = vec![f32::MAX; (n * n) as usize];
        let mut back = vec![usize::MAX; (n * n) as usize];
        let mut waiting = BinaryHeap::new();
        cost[index(start)] = 0.0;
        waiting.push((Reverse(0u64), index(start)));
        while let Some((_, at)) = waiting.pop() {
            let id = rapier3d::glamx::IVec2::new(at as i32 % n, at as i32 / n);
            if id == goal {
                let mut way = vec![to];
                let mut k = back[at];
                while k != usize::MAX && k != index(start) {
                    way.push(middle(rapier3d::glamx::IVec2::new(k as i32 % n, k as i32 / n)));
                    k = back[k];
                }
                way.push(from);
                way.reverse();
                return Some(way);
            }
            let here = middle(id);
            let low = self.height_at(here.x, here.y);
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
                let next = id + rapier3d::glamx::IVec2::new(dx, dz);
                if next.x < 0 || next.y < 0 || next.x >= n || next.y >= n {
                    continue;
                }
                let there = middle(next);
                if next != goal && blocked(there) {
                    continue;
                }
                let high = self.height_at(there.x, there.y);
                let length = here.distance(there);
                let slope = (high.max(water + DECK) - low.max(water + DECK)) / length;
                let mut step = length * (1.0 + (slope / 0.09).powi(2));
                if high < water + 0.2 {
                    step *= 5.0;
                }
                if self.road_near(there.x, there.y, 0.0) {
                    step *= 0.35;
                }
                let new = cost[at] + step;
                let k = index(next);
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
        for (a, b, width) in spans {
            let way = b - a;
            let (length, middle) = (way.length(), (a + b) * 0.5);
            let turn = Quat::from_rotation_y(way.x.atan2(way.z)) * Quat::from_rotation_x(-(way.y / length.max(0.01)).asin());
            let wood = [0.1, 0.062, 0.035];
            let dark = [0.055, 0.035, 0.022];
            let half = Vec3::new(width * 0.5 + 0.35, 0.1, length * 0.5 + 0.06);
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
            let mesh = self.add_mesh(build.mesh(None));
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
    fn a_way_is_found_round_what_is_blocked() {
        let terrain = Terrain::from_fn(128, 2.0, |_, _| 1.0);
        let house = Vec2::new(0.0, 0.0);
        let way = terrain.route(Vec2::new(-50.0, 0.0), Vec2::new(50.0, 0.0), 0.0, |p| p.distance(house) < 12.0).unwrap();
        assert!(way.iter().all(|p| p.distance(house) >= 12.0), "{way:?}");
        assert_eq!((way[0], way[way.len() - 1]), (Vec2::new(-50.0, 0.0), Vec2::new(50.0, 0.0)));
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
