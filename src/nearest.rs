//! The nearest of many points, without looking at all of them.

use rapier3d::glamx::Vec3;
use rapier3d::parry::utils::hashmap::HashMap;

/// Points sorted into cells, to be asked which is the nearest to a place.
pub struct Nearest {
    points: Vec<Vec3>,
    cell: f32,
    cells: HashMap<[i32; 3], Vec<u32>>,
}

impl Nearest {
    /// Rings of cells looked through before all the points are: a place that is far from all of them is rare.
    const RINGS: i32 = 6;

    /// `cell` is how big the cells are: about as far as the nearest point is off.
    pub fn new(points: impl IntoIterator<Item = Vec3>, cell: f32) -> Nearest {
        let points: Vec<Vec3> = points.into_iter().collect();
        let mut cells: HashMap<[i32; 3], Vec<u32>> = HashMap::default();
        for (i, &p) in points.iter().enumerate() {
            cells.entry(Nearest::of(p, cell)).or_default().push(i as u32);
        }
        Nearest { points, cell, cells }
    }

    fn of(p: Vec3, cell: f32) -> [i32; 3] {
        (p / cell).to_array().map(|x| x.floor() as i32)
    }

    /// The number of the point nearest to `p`, the first of those that are as near; none if there are no points.
    pub fn to(&self, p: Vec3) -> Option<usize> {
        let far = |i: u32| (self.points[i as usize].distance_squared(p), i);
        let nearer = |a: (f32, u32), b: (f32, u32)| if (b.0, b.1) < (a.0, a.1) { b } else { a };
        let [x, y, z] = Nearest::of(p, self.cell);
        let mut best = (f32::INFINITY, u32::MAX);
        for ring in 0..=Nearest::RINGS {
            for (i, j, k) in (-ring..=ring).flat_map(|i| (-ring..=ring).flat_map(move |j| (-ring..=ring).map(move |k| (i, j, k)))) {
                if i.abs().max(j.abs()).max(k.abs()) == ring
                    && let Some(here) = self.cells.get(&[x + i, y + j, z + k])
                {
                    best = here.iter().map(|&i| far(i)).fold(best, nearer);
                }
            }
            // whatever is in the next ring is at least this far off
            if best.0 < (ring as f32 * self.cell).powi(2) {
                return Some(best.1 as usize);
            }
        }
        (0..self.points.len() as u32).map(far).reduce(nearer).map(|n| n.1 as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_the_one_that_looking_at_all_of_them_finds() {
        let mut seed = 7u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        let mut point = |wide: f32| Vec3::new(next() - 0.5, next() - 0.5, next() - 0.5) * wide;
        let points: Vec<Vec3> = (0..3000).map(|_| point(2.0)).collect();
        let sorted = Nearest::new(points.iter().copied(), 0.1);
        // among them, and well away from them all
        for p in (0..500).map(|i| point(if i % 5 == 0 { 9.0 } else { 2.2 })).collect::<Vec<_>>() {
            let all = (0..points.len()).min_by(|&a, &b| points[a].distance_squared(p).total_cmp(&points[b].distance_squared(p)));
            assert_eq!(sorted.to(p), all, "{p}");
        }
        assert_eq!(Nearest::new([], 1.0).to(Vec3::ZERO), None);
    }
}
