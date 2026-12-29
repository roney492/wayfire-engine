//! Paved ways seen from near by: a cross-section swept along a line over whatever is under it, the ground or a
//! deck. Carriageways, kerbs, footpaths, drains, crash barriers and paint are each a flat face of the section,
//! with its rows of one picture that they all share; those that can be stood on are solid as they are drawn.

use rapier3d::glamx::{Vec2, Vec3};
use rapier3d::prelude::SharedShape;

use crate::{Mesh, Vertex};

/// Faces wider than this are swept in parts, so that the ground under them does not come through.
const WIDEST: f32 = 1.7;

/// One flat face of a cross-section, from one of its edges to the other: each edge is metres to the left of the
/// line, and metres over what is under it. It is seen from the left of the way from `from` to `to`: with the
/// faces given from right to left, floors are seen from above and kerbs from the road.
#[derive(Clone, Copy)]
pub struct Face {
    pub from: Vec2,
    pub to: Vec2,
    /// The rows of the picture at those edges, as parts of its height.
    pub rows: [f32; 2],
    pub color: [f32; 3],
    /// Whether it is stood on and run into. What lies flat on the ground need not be: the ground holds it up.
    pub solid: bool,
}

/// To the left of the way the line goes at one of its points, with z to the south.
pub fn left(line: &[Vec2], i: usize) -> Vec2 {
    let way = (line[(i + 1).min(line.len() - 1)] - line[i.max(1) - 1]).normalize_or(Vec2::Y);
    Vec2::new(way.y, -way.x)
}

/// Sweep a section along `line`. `section(i)` is the faces at its point `i`, as many and in the same order at every
/// point; one that is none at either end of a piece of the line is left out of that piece. `under(p)` is the height
/// there, and `along` the metres of the way before `line` begins, of which the picture covers `long` at a time.
/// What is drawn, and what of it is solid, are told from `origin`.
pub fn sweep(line: &[Vec2], section: impl Fn(usize) -> Vec<Option<Face>>, under: impl Fn(Vec2) -> f32, along: f32, long: f32, origin: Vec3) -> (Mesh, Option<SharedShape>) {
    let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
    let (mut points, mut faces) = (Vec::new(), Vec::new());
    let mut far = along;
    let mut here = if line.len() > 1 { section(0) } else { Vec::new() };
    for i in 0..line.len().saturating_sub(1) {
        let next = section(i + 1);
        let to = far + line[i].distance(line[i + 1]);
        let lefts = [left(line, i), left(line, i + 1)];
        for (a, b) in here.iter().zip(&next) {
            let (Some(a), Some(b)) = (a, b) else { continue };
            let parts = ((a.to.x - a.from.x).abs().max((b.to.x - b.from.x).abs()) / WIDEST).ceil().max(1.0) as usize;
            let corner = |k: usize, face: &Face, t: f32| {
                let edge = face.from.lerp(face.to, t);
                let p = line[i + k] + lefts[k] * edge.x;
                Vec3::new(p.x, under(p) + edge.y, p.y) - origin
            };
            // the way it is seen from, by the section itself
            let slope = a.to - a.from + b.to - b.from;
            let side = Vec3::new(lefts[0].x, 0.0, lefts[0].y);
            let seen = (side * -slope.y + Vec3::Y * slope.x).normalize_or(Vec3::Y);
            for part in 0..parts {
                let [s, t] = [part, part + 1].map(|k| k as f32 / parts as f32);
                let at = [corner(0, a, s), corner(0, a, t), corner(1, b, t), corner(1, b, s)];
                let mut normal = (at[2] - at[0]).cross(at[3] - at[1]).normalize_or(seen);
                if normal.dot(seen) < 0.0 {
                    normal = -normal;
                }
                let turned = (at[1] - at[0]).cross(at[2] - at[0]) + (at[2] - at[0]).cross(at[3] - at[0]);
                let order: [u32; 6] = if turned.dot(normal) < 0.0 { [0, 2, 1, 0, 3, 2] } else { [0, 1, 2, 0, 2, 3] };
                let row = |face: &Face, t: f32| face.rows[0] + (face.rows[1] - face.rows[0]) * t;
                let uv = [[far, row(a, s)], [far, row(a, t)], [to, row(b, t)], [to, row(b, s)]];
                let from = mesh.vertices.len() as u32;
                for (k, (p, [u, v])) in at.into_iter().zip(uv).enumerate() {
                    let color = if k < 2 { a.color } else { b.color };
                    mesh.vertices.push(Vertex { pos: p.to_array(), normal: normal.to_array(), color, uv: [u / long, v] });
                }
                mesh.indices.extend(order.map(|k| from + k));
                if a.solid && b.solid {
                    let from = points.len() as u32;
                    points.extend(at);
                    faces.extend([[order[0], order[1], order[2]], [order[3], order[4], order[5]]].map(|f| f.map(|k| from + k)));
                }
            }
        }
        (here, far) = (next, to);
    }
    let solid = (!faces.is_empty()).then(|| SharedShape::trimesh(points, faces).ok()).flatten();
    (mesh, solid)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A footpath on the right of a road, its kerb, and the road, over a slope: the floors are seen from above, the
    /// kerb from the road, everything follows what is under it, and only what was asked to be is solid.
    #[test]
    fn a_section_is_swept_over_what_is_under_it() {
        let face = |from: [f32; 2], to: [f32; 2], solid| Some(Face { from: from.into(), to: to.into(), rows: [0.0, 1.0], color: [1.0; 3], solid });
        let section = |_| vec![face([-5.0, 0.15], [-3.1, 0.15], true), face([-3.1, 0.15], [-3.0, 0.0], true), face([-3.0, 0.0], [3.0, 0.0], false)];
        let line: Vec<Vec2> = (0..=10).map(|k| Vec2::new(k as f32 * 2.0, 0.0)).collect();
        let (mesh, solid) = sweep(&line, section, |p| p.x * 0.1, 0.0, 8.0, Vec3::ZERO);
        for v in &mesh.vertices {
            let over = v.pos[1] - v.pos[0] * 0.1;
            assert!((-0.001..=0.151).contains(&over), "{over} over");
        }
        for three in mesh.indices.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|k| &mesh.vertices[three[k] as usize]);
            let [p, q, r] = [a, b, c].map(|v| Vec3::from_array(v.pos));
            let normal = Vec3::from_array(a.normal);
            assert!((q - p).cross(r - p).dot(normal) > 0.0, "wound against its normal");
            // (going east with z south, its right is +z and its road side is -z)
            assert!(normal.y > 0.5 || normal.z < -0.5, "{normal}");
        }
        // 10 pieces of two faces, the footpath in two parts
        assert_eq!(solid.expect("some of it").as_trimesh().expect("triangles").indices().len(), 10 * 3 * 2);
    }
}
