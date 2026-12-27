//! Shapes made in code and not modelled: a soft body round a skeleton, and things turned as on a
//! wheel, round or nearly square, as a bowl, a tub or a basin.

use std::collections::BTreeMap;

use rapier3d::glamx::{Vec2, Vec3};

use crate::{Mesh, Vertex};

/// One soft piece of a body: a capsule whose ends may differ in thickness, pulled by one bone.
#[derive(Clone, Copy)]
pub struct Clay {
    pub bone: usize,
    pub from: Vec3,
    pub to: Vec3,
    /// Its radius at `from` and at `to`.
    pub radius: [f32; 2],
    /// Front to back over side to side, along Z: 1 is round, 0.6 as a chest is.
    pub deep: f32,
}

impl Clay {
    /// How far outside this piece `p` is; below zero inside.
    fn off(&self, p: Vec3) -> f32 {
        let axis = self.to - self.from;
        let t = ((p - self.from).dot(axis) / axis.length_squared().max(1e-9)).clamp(0.0, 1.0);
        let mut away = p - (self.from + axis * t);
        away.z /= self.deep;
        (away.length() - (self.radius[0] + (self.radius[1] - self.radius[0]) * t)) * self.deep.min(1.0)
    }

    fn bounds(&self, margin: f32) -> (Vec3, Vec3) {
        let wide = self.radius[0].max(self.radius[1]);
        let by = Vec3::new(wide, wide, wide * self.deep.max(1.0)) + Vec3::splat(margin);
        (self.from.min(self.to) - by, self.from.max(self.to) + by)
    }
}

/// The lesser of two, rounded off where they are within `k` of each other.
fn soft_min(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b + (a - b) * h - k * h * (1.0 - h)
}

/// Which four bones pull each vertex and how hard, which add up to 1, as `Skin::new` takes them.
pub type Pulls = Vec<([usize; 4], [f32; 4])>;

impl Mesh {
    /// One smooth skin round all of `pieces`, run together where they come within `blend` metres of
    /// each other, its corners about `cell` apart: a body, a creature, a glove. Each vertex has the
    /// colour `color` gives for its place, so whatever it wears is on it from the start, and is pulled
    /// by the bones of the pieces it lies on; give both to `Skin::new` for it to be posed.
    pub fn sculpted(pieces: &[Clay], blend: f32, cell: f32, color: impl Fn(Vec3) -> [f32; 3]) -> (Mesh, Pulls) {
        let (mut vertices, mut indices, mut pulls) = (Vec::new(), Vec::new(), Pulls::new());
        if pieces.is_empty() || cell.is_nan() || cell <= 0.0 {
            return (Mesh::new(vertices, indices, None), pulls);
        }
        let blend = blend.max(1e-4);
        let margin = blend + 2.0 * cell;
        let (low, high) = (pieces.iter().map(|c| c.bounds(margin)))
            .fold((Vec3::MAX, Vec3::MIN), |(lo, hi), (a, b)| (lo.min(a), hi.max(b)));
        let size = ((high - low) / cell).ceil().as_uvec3() + 2;
        let [nx, ny, nz] = [size.x as usize, size.y as usize, size.z as usize];
        let at = |i: usize, j: usize, k: usize| low + Vec3::new(i as f32, j as f32, k as f32) * cell;
        let index = |i: usize, j: usize, k: usize| (k * ny + j) * nx + i;
        // each piece is only asked about near itself
        let mut field = vec![margin; nx * ny * nz];
        for piece in pieces {
            let (a, b) = piece.bounds(margin);
            let first = ((a - low) / cell).floor().max(Vec3::ZERO).as_uvec3();
            let last = ((b - low) / cell).ceil().as_uvec3().min(size - 1);
            for k in first.z as usize..=last.z as usize {
                for j in first.y as usize..=last.y as usize {
                    for i in first.x as usize..=last.x as usize {
                        let here = &mut field[index(i, j, k)];
                        *here = soft_min(*here, piece.off(at(i, j, k)), blend);
                    }
                }
            }
        }
        // surface nets: a vertex to every cell the surface passes through, a square to every edge
        let mut made = vec![u32::MAX; nx * ny * nz];
        let corner = |n: usize| [n & 1, n >> 1 & 1, n >> 2 & 1];
        for k in 0..nz - 1 {
            for j in 0..ny - 1 {
                for i in 0..nx - 1 {
                    let value: [f32; 8] = std::array::from_fn(|n| {
                        let [x, y, z] = corner(n);
                        field[index(i + x, j + y, k + z)]
                    });
                    if value.iter().all(|&v| v < 0.0) || value.iter().all(|&v| v >= 0.0) {
                        continue;
                    }
                    let (mut sum, mut count) = (Vec3::ZERO, 0.0);
                    for a in 0..8 {
                        for axis in [1, 2, 4] {
                            let b = a | axis;
                            if b != a && (value[a] < 0.0) != (value[b] < 0.0) {
                                let t = value[a] / (value[a] - value[b]);
                                let place = |n: usize| {
                                    let [x, y, z] = corner(n);
                                    at(i + x, j + y, k + z)
                                };
                                sum += place(a).lerp(place(b), t);
                                count += 1.0;
                            }
                        }
                    }
                    let p: Vec3 = sum / count;
                    // outwards is where the field grows
                    let slope = Vec3::new(
                        value.iter().enumerate().map(|(n, v)| if n & 1 == 1 { *v } else { -v }).sum(),
                        value.iter().enumerate().map(|(n, v)| if n & 2 == 2 { *v } else { -v }).sum(),
                        value.iter().enumerate().map(|(n, v)| if n & 4 == 4 { *v } else { -v }).sum(),
                    );
                    made[index(i, j, k)] = vertices.len() as u32;
                    let normal = slope.normalize_or(Vec3::Y).to_array();
                    vertices.push(Vertex { pos: p.to_array(), normal, color: color(p), uv: [0.0; 2] });
                    pulls.push(pulled(pieces, p, blend));
                }
            }
        }
        let step = [1, nx, nx * ny];
        for k in 1..nz - 1 {
            for j in 1..ny - 1 {
                for i in 1..nx - 1 {
                    let here = index(i, j, k);
                    for axis in 0..3 {
                        let (a, b) = (field[here], field[here + step[axis]]);
                        if (a < 0.0) == (b < 0.0) {
                            continue;
                        }
                        // the four cells round this edge, going round it the way of the axis
                        let (u, v) = (step[(axis + 1) % 3], step[(axis + 2) % 3]);
                        let quad = [made[here - u - v], made[here - v], made[here], made[here - u]];
                        if quad.contains(&u32::MAX) {
                            continue;
                        }
                        let [p, q, r, s] = quad;
                        indices.extend(if a < 0.0 { [p, q, r, p, r, s] } else { [p, r, q, p, s, r] });
                    }
                }
            }
        }
        (Mesh::new(vertices, indices, None), pulls)
    }

    /// Rings joined one to the next, as clay on a wheel: a tub, a basin, a bowl, a jug, a cushion.
    /// Each ring is its middle and its half widths along X and Z, and `square` is how square they all
    /// are: 2 is an ellipse, 8 nearly a rectangle. Go up the outside and down the inside for a vessel.
    /// A ring given twice makes a sharp edge there, and one of no width closes the end.
    pub fn turned(rings: &[(Vec3, Vec2)], square: f32, color: [f32; 3]) -> Mesh {
        const AROUND: usize = 40;
        let power = 2.0 / square.max(1.0);
        let point = |ring: usize, i: usize| {
            let (middle, half) = rings[ring];
            let a = std::f32::consts::TAU * (i % AROUND) as f32 / AROUND as f32;
            let shaped = |v: f32| v.abs().powf(power) * v.signum();
            middle + Vec3::new(shaped(a.cos()) * half.x, 0.0, -shaped(a.sin()) * half.y)
        };
        let same = |a: usize, b: usize| rings[a] == rings[b];
        let round = |ring: usize, i: usize| point(ring, i + 1) - point(ring, i + AROUND - 1);
        let (mut vertices, mut indices) = (Vec::new(), Vec::new());
        for ring in 0..rings.len() {
            // a sharp edge is told from each side of it alone
            let before = ring.checked_sub(1).filter(|&b| !same(b, ring)).unwrap_or(ring);
            let after = Some(ring + 1).filter(|&a| a < rings.len() && !same(a, ring)).unwrap_or(ring);
            // the middle of a closed end has nothing round it: it is turned by the ring beside it
            let closed = rings[ring].1.min_element() <= 0.0;
            let beside = if before != ring { before } else { after };
            for i in 0..AROUND {
                let around = round(if closed { beside } else { ring }, i);
                let along = point(after, i) - point(before, i);
                let normal = around.cross(along).normalize_or(Vec3::Y);
                vertices.push(Vertex { pos: point(ring, i).to_array(), normal: normal.to_array(), color, uv: [0.0; 2] });
            }
        }
        for ring in 0..rings.len().saturating_sub(1) {
            if same(ring, ring + 1) {
                continue;
            }
            for i in 0..AROUND {
                let n = |r: usize, i: usize| (r * AROUND + i % AROUND) as u32;
                let [a, b, c, d] = [n(ring, i), n(ring, i + 1), n(ring + 1, i + 1), n(ring + 1, i)];
                indices.extend([a, b, c, a, c, d]);
            }
        }
        Mesh::new(vertices, indices, None)
    }
}

/// The bones of the pieces `p` lies on, the nearer the harder.
fn pulled(pieces: &[Clay], p: Vec3, blend: f32) -> ([usize; 4], [f32; 4]) {
    let near = pieces.iter().map(|c| c.off(p)).fold(f32::MAX, f32::min);
    let mut bones: BTreeMap<usize, f32> = BTreeMap::new();
    for piece in pieces {
        let w = (-(piece.off(p) - near) / (blend * 0.6)).exp();
        let held = bones.entry(piece.bone).or_default();
        *held = held.max(w);
    }
    let mut most: Vec<(usize, f32)> = bones.into_iter().filter(|&(_, w)| w > 0.01).collect();
    most.sort_by(|a, b| b.1.total_cmp(&a.1));
    most.truncate(4);
    let all: f32 = most.iter().map(|m| m.1).sum();
    let mut out = ([0; 4], [0.0; 4]);
    for (i, (bone, w)) in most.into_iter().enumerate() {
        (out.0[i], out.1[i]) = (bone, w / all);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every triangle faces the way its corners say, and, told by places, every side of one is met
    /// by the side of another going the other way.
    fn check(mesh: &Mesh, closed: bool) {
        let place = |i: u32| mesh.vertices[i as usize].pos.map(|x| (x * 1e5).round() as i64);
        let mut sides: BTreeMap<_, i32> = BTreeMap::new();
        for t in mesh.indices.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from_array(mesh.vertices[i as usize].pos));
            let face = (b - a).cross(c - a);
            let told: Vec3 = t.iter().map(|&i| Vec3::from_array(mesh.vertices[i as usize].normal)).sum();
            assert!(face.length() < 1e-7 || face.dot(told) > 0.0, "{a} {b} {c} faces in");
            for (from, to) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (from, to) = (place(from), place(to));
                if from != to {
                    *sides.entry((from.min(to), from.max(to))).or_default() += if from < to { 1 } else { -1 };
                }
            }
        }
        assert!(!closed || sides.values().all(|&n| n == 0), "a hole in it");
    }

    #[test]
    fn an_arm_is_one_closed_skin_pulled_by_its_two_bones() {
        let (shoulder, elbow, wrist) = (Vec3::ZERO, Vec3::X * 0.3, Vec3::X * 0.55);
        let piece = |bone, from, to, a, b| Clay { bone, from, to, radius: [a, b], deep: 1.0 };
        let arm = [piece(0, shoulder, elbow, 0.05, 0.04), piece(1, elbow, wrist, 0.04, 0.025)];
        let red = [1.0, 0.0, 0.0];
        let (mesh, pulls) = Mesh::sculpted(&arm, 0.02, 0.01, |p| if p.x < 0.1 { red } else { [1.0; 3] });
        check(&mesh, true);
        assert!(mesh.vertices.len() > 500 && pulls.len() == mesh.vertices.len());
        for (v, (bones, weights)) in mesh.vertices.iter().zip(&pulls) {
            assert!((weights.iter().sum::<f32>() - 1.0).abs() < 1e-5);
            let x = v.pos[0];
            assert_eq!(v.color == red, x < 0.1, "{x}");
            if x < 0.2 {
                assert_eq!(bones[0], 0, "{x}");
            } else if x > 0.4 {
                assert_eq!(bones[0], 1, "{x}");
            }
            // on the skin, and no further out than the pieces
            assert!(Vec2::new(v.pos[1], v.pos[2]).length() < 0.06 && (-0.07..0.6).contains(&x), "{:?}", v.pos);
        }
        // half and half at the elbow
        let elbow = mesh.vertices.iter().zip(&pulls).find(|(v, _)| (v.pos[0] - 0.3).abs() < 0.004).expect("a ring there");
        assert!(elbow.1.1[0] < 0.75, "{:?}", elbow.1.1);
    }

    #[test]
    fn a_turned_bowl_is_closed_and_faces_out() {
        let ring = |y: f32, x: f32| (Vec3::Y * y, Vec2::new(x, x * 0.6));
        // up the outside, over the lip and down the inside, closed at both ends
        let rings = [ring(0.0, 0.0), ring(0.0, 0.2), ring(0.0, 0.2), ring(0.3, 0.3), ring(0.3, 0.3), ring(0.3, 0.25),
            ring(0.3, 0.25), ring(0.05, 0.18), ring(0.05, 0.18), ring(0.05, 0.0)];
        for square in [2.0, 6.0] {
            let bowl = Mesh::turned(&rings, square, [1.0; 3]);
            check(&bowl, true);
            let widest = bowl.vertices.iter().map(|v| v.pos[0]).fold(0.0, f32::max);
            assert!((widest - 0.3).abs() < 1e-5);
            // the floor inside faces up
            let floor = bowl.vertices.iter().filter(|v| (v.pos[1] - 0.05).abs() < 1e-5 && v.pos[0].abs() < 0.01 && v.pos[2].abs() < 0.01);
            assert!(floor.clone().count() > 0 && floor.into_iter().all(|v| v.normal[1] > 0.5));
        }
    }
}
