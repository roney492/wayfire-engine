//! Finding the way: a grid of open and solid squares over a patch of ground, and the turning points
//! of the shortest path across it.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use rapier3d::glamx::{IVec2, Vec2};

/// Squares a person can stand on. Make one with `World::ways`, or by hand with `Ways::new`.
pub struct Ways {
    low: Vec2,
    cell: f32,
    size: IVec2,
    open: Vec<bool>,
}

/// The eight neighbours, the four straight ones first.
const AROUND: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];

impl Ways {
    /// The ground from `low` to `high` (x, z) in squares `cell` wide, each open if `open` says so of
    /// its middle.
    pub fn new(low: Vec2, high: Vec2, cell: f32, mut open: impl FnMut(Vec2) -> bool) -> Ways {
        let size = ((high - low) / cell).ceil().as_ivec2().max(IVec2::ONE);
        let mut ways = Ways { low, cell, size, open: Vec::new() };
        ways.open = (0..size.x * size.y).map(|i| open(ways.centre(IVec2::new(i % size.x, i / size.x)))).collect();
        ways
    }

    fn centre(&self, id: IVec2) -> Vec2 {
        self.low + (id.as_vec2() + 0.5) * self.cell
    }

    fn square(&self, at: Vec2) -> IVec2 {
        ((at - self.low) / self.cell).floor().as_ivec2().clamp(IVec2::ZERO, self.size - 1)
    }

    fn index(&self, id: IVec2) -> usize {
        (id.y * self.size.x + id.x) as usize
    }

    fn inside(&self, id: IVec2) -> bool {
        id.cmpge(IVec2::ZERO).all() && id.cmplt(self.size).all()
    }

    fn free(&self, id: IVec2) -> bool {
        self.inside(id) && self.open[self.index(id)]
    }

    /// Whether this point is on the grid, a square in from its edge.
    pub fn has(&self, at: Vec2) -> bool {
        let high = self.low + self.size.as_vec2() * self.cell;
        at.cmpge(self.low + self.cell).all() && at.cmple(high - self.cell).all()
    }

    pub fn open_at(&self, at: Vec2) -> bool {
        self.open[self.index(self.square(at))]
    }

    /// Close the squares within `radius` of the line from `a` to `b`.
    pub fn block(&mut self, a: Vec2, b: Vec2, radius: f32) {
        let (low, high) = (self.square(a.min(b) - radius), self.square(a.max(b) + radius));
        for y in low.y..=high.y {
            for x in low.x..=high.x {
                let id = IVec2::new(x, y);
                let p = self.centre(id);
                let along = ((p - a).dot(b - a) / a.distance_squared(b).max(1e-6)).clamp(0.0, 1.0);
                if p.distance(a.lerp(b, along)) < radius {
                    let i = self.index(id);
                    self.open[i] = false;
                }
            }
        }
    }

    /// Can you walk straight from one to the other?
    pub fn clear(&self, a: Vec2, b: Vec2) -> bool {
        let steps = (a.distance(b) / (self.cell * 0.5)).ceil().max(1.0);
        (0..=steps as u32).all(|i| self.open_at(a.lerp(b, i as f32 / steps)))
    }

    fn nearest_free(&self, at: Vec2) -> IVec2 {
        let middle = self.square(at);
        if self.free(middle) {
            return middle;
        }
        for ring in 1..20 {
            let around = (-ring..=ring).flat_map(|y| (-ring..=ring).map(move |x| IVec2::new(x, y)));
            let edge = around.filter(|d| d.x.abs().max(d.y.abs()) == ring).map(|d| middle + d);
            let near = |id: &IVec2| self.centre(*id).distance_squared(at);
            if let Some(found) = edge.filter(|&id| self.free(id)).min_by(|a, b| near(a).total_cmp(&near(b))) {
                return found;
            }
        }
        middle
    }

    /// The squares of the shortest path (A*), or towards as near the goal as can be got.
    fn path(&self, from: IVec2, to: IVec2, shut: &[usize]) -> Vec<IVec2> {
        // costs in tenths of a square: 10 straight, 14 across
        let guess = |id: IVec2| {
            let d = (id - to).abs();
            10 * d.x.max(d.y) + 4 * d.x.min(d.y)
        };
        let free = |id: IVec2| self.free(id) && !shut.contains(&self.index(id));
        let mut cost = vec![i32::MAX; self.open.len()];
        let mut back = vec![usize::MAX; self.open.len()];
        let mut waiting = BinaryHeap::new();
        let start = self.index(from);
        cost[start] = 0;
        waiting.push(Reverse((guess(from), guess(from), start)));
        let mut best = (guess(from), start);
        while let Some(Reverse((total, left, at))) = waiting.pop() {
            let id = IVec2::new(at as i32 % self.size.x, at as i32 / self.size.x);
            if total > cost[at] + left {
                continue;
            }
            if left < best.0 {
                best = (left, at);
            }
            if id == to {
                break;
            }
            for (i, (dx, dy)) in AROUND.into_iter().enumerate() {
                let next = id + IVec2::new(dx, dy);
                // never across the corner of something solid
                if !free(next) || (i >= 4 && !(free(id + IVec2::new(dx, 0)) && free(id + IVec2::new(0, dy)))) {
                    continue;
                }
                let n = self.index(next);
                let new = cost[at] + if i < 4 { 10 } else { 14 };
                if new < cost[n] {
                    (cost[n], back[n]) = (new, at);
                    waiting.push(Reverse((new + guess(next), guess(next), n)));
                }
            }
        }
        let mut at = best.1;
        let mut out = Vec::new();
        while at != usize::MAX {
            out.push(IVec2::new(at as i32 % self.size.x, at as i32 / self.size.x));
            at = back[at];
        }
        out.reverse();
        out
    }

    fn points(&self, from: Vec2, to: Vec2, shut: &[usize]) -> Vec<Vec2> {
        let ids = self.path(self.nearest_free(from), self.nearest_free(to), shut);
        let straight = |a: IVec2, b: IVec2| {
            let (a, b) = (self.centre(a), self.centre(b));
            let steps = (a.distance(b) / (self.cell * 0.5)).ceil().max(1.0);
            (0..=steps as u32).all(|i| {
                let id = self.square(a.lerp(b, i as f32 / steps));
                self.free(id) && !shut.contains(&self.index(id))
            })
        };
        // pull the string tight: go straight to the farthest point that can be seen
        let mut out = Vec::new();
        let mut i = 0;
        while i + 1 < ids.len() {
            let mut j = ids.len() - 1;
            while j > i + 1 && !straight(ids[i], ids[j]) {
                j -= 1;
            }
            out.push(self.centre(ids[j]));
            i = j;
        }
        if out.last().is_none_or(|last| last.distance(to) < self.cell * 3.0) {
            out.pop();
            out.push(to);
        }
        out
    }

    /// Turning points from `from` to `to`. `to` itself is the last, even hard against something,
    /// unless there is no getting near it, when the path ends as near as it can.
    pub fn route(&self, from: Vec2, to: Vec2) -> Vec<Vec2> {
        self.points(from, to, &[])
    }

    /// The same with the ground within `radius` of `at` taken for this once: someone stands there.
    /// With no way round them it is the plain route, to be walked when they have gone.
    pub fn route_round(&self, from: Vec2, to: Vec2, at: Vec2, radius: f32) -> Vec<Vec2> {
        let (low, high) = (self.square(at - radius), self.square(at + radius));
        let shut: Vec<usize> = (low.y..=high.y)
            .flat_map(|y| (low.x..=high.x).map(move |x| IVec2::new(x, y)))
            .filter(|&id| {
                let p = self.centre(id);
                p.distance(at) < radius && p.distance(from) > 0.35
            })
            .map(|id| self.index(id))
            .collect();
        let round = self.points(from, to, &shut);
        if round.last() == Some(&to) { round } else { self.route(from, to) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wall across the middle of a 10 m square, with a gap at its right end.
    fn walled() -> Ways {
        Ways::new(Vec2::ZERO, Vec2::splat(10.0), 0.25, |p| !(p.y > 4.75 && p.y < 5.25 && p.x < 8.0))
    }

    fn walks(ways: &Ways, from: Vec2, route: &[Vec2]) -> bool {
        let points: Vec<Vec2> = std::iter::once(from).chain(route.iter().copied()).collect();
        points.windows(2).all(|leg| ways.clear(leg[0], leg[1]))
    }

    #[test]
    fn a_route_goes_round_what_is_solid() {
        let ways = walled();
        let (from, to) = (Vec2::new(2.0, 2.0), Vec2::new(2.0, 8.0));
        assert!(!ways.clear(from, to));
        let route = ways.route(from, to);
        assert_eq!(route.last(), Some(&to));
        assert!(route.len() < 6 && walks(&ways, from, &route), "{route:?}");
        assert!(route.iter().any(|p| p.x > 8.0), "through the gap: {route:?}");
        // straight where nothing is in the way
        assert_eq!(ways.route(from, Vec2::new(8.0, 3.0)), [Vec2::new(8.0, 3.0)]);
    }

    #[test]
    fn someone_standing_is_gone_round_and_a_blocked_goal_is_neared() {
        let ways = walled();
        let (from, to) = (Vec2::new(2.0, 2.0), Vec2::new(8.0, 2.0));
        let middle = Vec2::new(5.0, 2.0);
        let route = ways.route_round(from, to, middle, 0.8);
        assert!(route.iter().any(|p| (p.y - 2.0).abs() > 0.5), "{route:?}");
        // shut in on all sides: as near as can be got
        let mut shut = walled();
        shut.block(Vec2::new(0.0, 5.0), Vec2::new(10.0, 5.0), 0.3);
        let near = shut.route(from, Vec2::new(2.0, 8.0));
        let end = *near.last().unwrap();
        assert!(end.y < 5.0 && end.distance(Vec2::new(2.0, 4.6)) < 0.5, "{near:?}");
        // someone filling the only gap: the way through it all the same, not a dead end
        let (from, to, gap) = (Vec2::new(2.0, 2.0), Vec2::new(2.0, 8.0), Vec2::new(9.0, 5.0));
        assert_eq!(ways.route_round(from, to, gap, 1.6), ways.route(from, to));
    }
}
