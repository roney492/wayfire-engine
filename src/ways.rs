//! Finding the way: a grid of open and solid squares over a patch of ground, and the turning points
//! of the shortest path across it.

use std::cell::{OnceCell, RefCell};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use rapier3d::glamx::{IVec2, Vec2};

/// Squares a person can stand on. Make one with `World::ways`, or by hand with `Ways::new`.
pub struct Ways {
    low: Vec2,
    cell: f32,
    size: IVec2,
    open: Vec<bool>,
    /// Which stretch of open ground each square is of, 0 for a solid one: found when first asked.
    parts: OnceCell<Vec<u32>>,
}

/// The eight neighbours, the four straight ones first.
const AROUND: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];

impl Ways {
    /// The ground from `low` to `high` (x, z) in squares `cell` wide, each open if `open` says so of
    /// its middle.
    pub fn new(low: Vec2, high: Vec2, cell: f32, mut open: impl FnMut(Vec2) -> bool) -> Ways {
        let size = ((high - low) / cell).ceil().as_ivec2().max(IVec2::ONE);
        let mut ways = Ways { low, cell, size, open: Vec::new(), parts: OnceCell::new() };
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
        self.parts.take();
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

    /// Whether there is any way at all from one to the other: soon told, however far apart they are.
    pub fn joined(&self, a: Vec2, b: Vec2) -> bool {
        let parts = self.parts.get_or_init(|| {
            let (mut parts, mut next) = (vec![0; self.open.len()], 0);
            for start in 0..self.open.len() {
                if !self.open[start] || parts[start] != 0 {
                    continue;
                }
                next += 1;
                parts[start] = next;
                let mut waiting = vec![start];
                while let Some(at) = waiting.pop() {
                    let id = IVec2::new(at as i32 % self.size.x, at as i32 / self.size.x);
                    for (dx, dy) in &AROUND[..4] {
                        let to = id + IVec2::new(*dx, *dy);
                        if self.free(to) && parts[self.index(to)] == 0 {
                            parts[self.index(to)] = next;
                            waiting.push(self.index(to));
                        }
                    }
                }
            }
            parts
        });
        let of = |p: Vec2| parts[self.index(self.nearest_free(p))];
        of(a) != 0 && of(a) == of(b)
    }

    /// Can you walk straight from one to the other?
    pub fn clear(&self, a: Vec2, b: Vec2) -> bool {
        along(a, b, self.cell).all(|p| self.open_at(p))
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
    fn path(&self, from: IVec2, to: IVec2, free: &dyn Fn(IVec2) -> bool) -> Vec<IVec2> {
        // costs in tenths of a square: 10 straight, 14 across
        let guess = |id: IVec2| {
            let d = (id - to).abs();
            10 * d.x.max(d.y) + 4 * d.x.min(d.y)
        };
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

    /// The turning points, and whether the path got to the goal. `free` says which squares may be
    /// trodden.
    fn points(&self, from: Vec2, to: Vec2, free: &dyn Fn(IVec2) -> bool) -> (Vec<Vec2>, bool) {
        let target = self.nearest_free(to);
        let ids = self.path(self.nearest_free(from), target, free);
        let got = ids.last() == Some(&target);
        let walkable = |a: Vec2, b: Vec2| along(a, b, self.cell).all(|p| free(self.square(p)));
        // pull the string tight: go straight to the farthest point that can be seen
        let mut out = Vec::new();
        let mut i = 0;
        while i + 1 < ids.len() {
            let mut j = ids.len() - 1;
            while j > i + 1 && !walkable(self.centre(ids[i]), self.centre(ids[j])) {
                j -= 1;
            }
            out.push(self.centre(ids[j]));
            i = j;
        }
        // The goal itself in place of the last square's middle, if it can be walked to from the
        // point before; after it, if it is hard against something. Never through a wall to it.
        if out.last().is_none_or(|last| last.distance(to) < self.cell * 3.0) {
            let before = if out.len() > 1 { out[out.len() - 2] } else { from };
            if !out.is_empty() && walkable(before, to) {
                out.pop();
                out.push(to);
            } else if got || walkable(out.last().copied().unwrap_or(from), to) {
                out.push(to);
            }
        }
        (out, got)
    }

    /// Turning points from `from` to `to`. `to` itself is the last, even hard against something,
    /// unless there is no getting near it, when the path ends as near as it can.
    pub fn route(&self, from: Vec2, to: Vec2) -> Vec<Vec2> {
        self.points(from, to, &|id| self.free(id)).0
    }

    /// The same with the ground within `radius` of `at` taken for this once: someone stands there.
    /// With no way round them it is the plain route, to be walked when they have gone.
    pub fn route_round(&self, from: Vec2, to: Vec2, at: Vec2, radius: f32) -> Vec<Vec2> {
        let round = self.route_past(from, to, |p| p.distance(at) < radius);
        round.unwrap_or_else(|| self.route(from, to))
    }

    /// Turning points for one running from `threat`, to somewhere well clear of it: straight away
    /// if that can be walked, else round to one side or the other, never close past `threat` or over
    /// what `blocked` says is taken. Empty if they are cornered.
    pub fn route_from(&self, from: Vec2, threat: Vec2, blocked: impl Fn(Vec2) -> bool) -> Vec<Vec2> {
        let away = (from - threat).normalize_or(Vec2::X);
        // no nearer than they are now, or one already beside it could not set out at all
        let near = from.distance(threat).min(1.8);
        let taken = |p: Vec2| p.distance(threat) < near || blocked(p);
        [0.0f32, 0.6, -0.6, 1.2, -1.2, 1.8, -1.8, 2.5, -2.5]
            .into_iter()
            .flat_map(|turn| [14.0, 8.0].map(|far| from + Vec2::from_angle(turn).rotate(away) * far))
            .filter_map(|to| self.route_past(from, to, &taken))
            .find(|way| way.last().is_some_and(|end| end.distance(threat) > from.distance(threat) + 3.0))
            .unwrap_or_default()
    }

    /// A route that keeps off every square whose middle `blocked` says is taken for this once, as by
    /// people standing about or what has been pushed into the way, or none if there is no such way.
    /// `blocked` is asked once a square at most, and never within 0.35 m of `from`.
    pub fn route_past(&self, from: Vec2, to: Vec2, blocked: impl Fn(Vec2) -> bool) -> Option<Vec<Vec2>> {
        let asked = RefCell::new(HashMap::new());
        let free = |id: IVec2| {
            self.free(id)
                && *asked.borrow_mut().entry(self.index(id)).or_insert_with(|| {
                    let p = self.centre(id);
                    p.distance(from) <= 0.35 || !blocked(p)
                })
        };
        let (way, got) = self.points(from, to, &free);
        got.then_some(way)
    }
}

/// Points from `a` to `b` half a square apart, both ends among them.
fn along(a: Vec2, b: Vec2, cell: f32) -> impl Iterator<Item = Vec2> {
    let steps = (a.distance(b) / (cell * 0.5)).ceil().max(1.0);
    (0..=steps as u32).map(move |i| a.lerp(b, i as f32 / steps))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wall across the middle of a 10 m square, with a gap at its right end.
    fn walled() -> Ways {
        Ways::new(Vec2::ZERO, Vec2::splat(10.0), 0.25, |p| !(p.y > 4.75 && p.y < 5.25 && p.x < 8.0))
    }

    #[test]
    fn one_who_runs_goes_round_the_wall_and_never_past_the_threat() {
        // a wall behind them as they face it, open only at its right end
        let ways = Ways::new(Vec2::splat(-16.0), Vec2::splat(16.0), 0.25, |p| !(p.y > 2.0 && p.y < 2.5 && p.x < 3.0));
        let (from, threat) = (Vec2::ZERO, Vec2::new(0.0, -1.0));
        let way = ways.route_from(from, threat, |_| false);
        let end = *way.last().expect("a way out");
        assert!(end.distance(threat) > 6.0 && way.iter().all(|p| p.distance(threat) > 0.9), "{way:?}");
        // shut in all round there is none
        let shut = Ways::new(Vec2::splat(-16.0), Vec2::splat(16.0), 0.25, |p| p.length() < 2.0);
        assert!(shut.route_from(from, threat, |_| false).is_empty());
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
        // and `route_past` says there is none
        assert_eq!(ways.route_past(from, to, |p| p.distance(gap) < 1.6), None);
        assert_eq!(ways.route_past(from, to, |_| false), Some(ways.route(from, to)));
    }

    #[test]
    fn a_goal_just_past_a_thin_wall_is_not_walked_to_through_it() {
        let from = Vec2::new(2.0, 2.0);
        // the wall right across, and the goal less than three squares beyond where one can get to
        let mut shut = walled();
        shut.block(Vec2::new(0.0, 5.0), Vec2::new(10.0, 5.0), 0.3);
        let to = Vec2::new(2.0, 5.3);
        let route = shut.route(from, to);
        assert!(walks(&shut, from, &route), "{route:?}");
        assert!(route.last().unwrap().y < 4.75 && route.last() != Some(&to), "{route:?}");
        assert_eq!(shut.route_past(from, to, |_| false), None);
        // with the gap open, it is got to the long way round, every leg of it clear
        let ways = walled();
        let route = ways.route(from, to);
        assert!(route.last() == Some(&to) && walks(&ways, from, &route), "{route:?}");
        // and a goal hard against the wall is still ended on
        let hard = Vec2::new(2.0, 4.8);
        assert_eq!(ways.route(from, hard).last(), Some(&hard));
    }
}
