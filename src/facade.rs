//! What the fronts and roofs of buildings are put together from, made to any size: walls with openings that
//! go in, arches, mouldings, columns, balusters, shades, awnings, roofs with eaves, sheets on posts and dishes.
//! Each is a mesh of plain colours that faces +Z with its foot at the origin unless it says otherwise, for a
//! game to put together (`Mesh::with`), to lay its own pictures on (`Mesh::tiled`) and, where there are many of
//! one, to stand as a batch. Only what can be seen has faces: nothing has a back where it meets the wall.

use std::f32::consts::{PI, TAU};

use crate::math::{Quat, Vec2, Vec3};
use crate::{Mesh, Pose, Vertex};

/// How far the reveal of an opening usually goes in.
pub const REVEAL: f32 = 0.2;

fn none() -> Mesh {
    Mesh::new(Vec::new(), Vec::new(), None)
}

/// A flat face with its corners in order, against the clock as one looks at it.
fn face(mesh: &mut Mesh, corners: &[Vec3], color: [f32; 3]) {
    let from = mesh.vertices.len() as u32;
    let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize_or(Vec3::Y).to_array();
    mesh.vertices.extend(corners.iter().map(|p| Vertex { pos: p.to_array(), normal, color, uv: [0.0; 2] }));
    mesh.indices.extend((1..corners.len() as u32 - 1).flat_map(|k| [from, from + k, from + k + 1]));
}

/// The triangles of a flat shape whose outline goes against the clock and may go in again between two of its corners.
fn filled(outline: &[Vec2]) -> Vec<[u32; 3]> {
    let turn = |a: u32, b: u32, c: u32| {
        let [a, b, c] = [a, b, c].map(|k| outline[k as usize]);
        (b - a).perp_dot(c - b)
    };
    let (mut left, mut all): (Vec<u32>, _) = ((0..outline.len() as u32).collect(), Vec::new());
    while left.len() > 2 {
        // a corner that sticks out and has no other within it is cut off
        let n = left.len();
        let ear = (0..n).find(|&k| {
            let [a, b, c] = [left[(k + n - 1) % n], left[k], left[(k + 1) % n]];
            let clear = |&p: &u32| p == a || p == b || p == c || [(a, b), (b, c), (c, a)].iter().any(|&(from, to)| turn(from, to, p) <= 0.0);
            turn(a, b, c) > 0.0 && left.iter().all(clear)
        });
        let Some(k) = ear else { break };
        all.push([left[(k + n - 1) % n], left[k], left[(k + 1) % n]]);
        left.remove(k);
    }
    all
}

/// The front of a wall from left, foot, right and top, so far out.
fn front(mesh: &mut Mesh, [l, b, r, t]: [f32; 4], z: f32, color: [f32; 3]) {
    if r - l > 0.004 && t - b > 0.004 {
        face(mesh, &[Vec3::new(l, b, z), Vec3::new(r, b, z), Vec3::new(r, t, z), Vec3::new(l, t, z)], color);
    }
}

/// A box from a low to a high corner, without the sides that are said to be hidden: those to -X, +X, -Y, +Y, -Z and +Z.
fn block(mesh: &mut Mesh, a: Vec3, b: Vec3, hidden: [bool; 6], color: [f32; 3]) {
    let p = |x: bool, y: bool, z: bool| Vec3::new(if x { b.x } else { a.x }, if y { b.y } else { a.y }, if z { b.z } else { a.z });
    let sides = [
        [p(false, false, false), p(false, false, true), p(false, true, true), p(false, true, false)],
        [p(true, false, true), p(true, false, false), p(true, true, false), p(true, true, true)],
        [p(false, false, false), p(true, false, false), p(true, false, true), p(false, false, true)],
        [p(false, true, true), p(true, true, true), p(true, true, false), p(false, true, false)],
        [p(true, false, false), p(false, false, false), p(false, true, false), p(true, true, false)],
        [p(false, false, true), p(true, false, true), p(true, true, true), p(false, true, true)],
    ];
    for (side, _) in sides.iter().zip(hidden).filter(|s| !s.1) {
        face(mesh, side, color);
    }
}

/// Something round about the upright with so many sides, smooth: `outline` is (radius, height) from the foot up.
fn round(mesh: &mut Mesh, outline: &[(f32, f32)], sides: u32, at: Vec3, color: [f32; 3]) {
    for band in outline.windows(2) {
        let ((r0, y0), (r1, y1)) = (band[0], band[1]);
        let from = mesh.vertices.len() as u32;
        for s in 0..=sides {
            let (sin, cos) = (TAU * s as f32 / sides as f32).sin_cos();
            let normal = Vec3::new(cos * (y1 - y0), r0 - r1, sin * (y1 - y0)).normalize_or(Vec3::Y).to_array();
            mesh.vertices.extend([(r0, y0), (r1, y1)].map(|(r, y)| Vertex { pos: (at + Vec3::new(cos * r, y, sin * r)).to_array(), normal, color, uv: [0.0; 2] }));
        }
        mesh.indices.extend((0..sides).map(|s| from + s * 2).flat_map(|a| [a, a + 1, a + 3, a, a + 3, a + 2]));
    }
}

/// A piece of wall `size` big with openings in it, each its left, foot, right and top from the middle of the wall's foot:
/// the openings go through, and their sides go `deep` in, in a colour of their own; 0 leaves the sides out, for what
/// stands in them to have. They must not be over or under one another.
pub fn pierced(size: Vec2, openings: &[[f32; 4]], deep: f32, color: [f32; 3], sides: [f32; 3]) -> Mesh {
    let (mut mesh, half) = (none(), size.x * 0.5);
    let mut openings = openings.to_vec();
    openings.sort_by(|a, b| a[0].total_cmp(&b[0]));
    if openings.is_empty() {
        front(&mut mesh, [-half, 0.0, half, size.y], 0.0, color);
    }
    let mut from = -half;
    for (k, &[l, b, r, t]) in openings.iter().enumerate() {
        // each has the wall about it as a ring of eight corners, halfway to the next one
        let to = openings.get(k + 1).map_or(half, |next| (r + next[0]) * 0.5);
        let first = mesh.vertices.len() as u32;
        for [x0, y0, x1, y1] in [[from, 0.0, to, size.y], [l, b, r, t]] {
            mesh.vertices.extend([(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| Vertex { pos: [x, y, 0.0], normal: [0.0, 0.0, 1.0], color, uv: [0.0; 2] }));
        }
        for (side, _) in (0..4u32).zip([b, to - r, size.y - t, l - from]).filter(|s| s.1 > 0.004) {
            let next = (side + 1) % 4;
            mesh.indices.extend([side, next, 4 + next, side, 4 + next, 4 + side].map(|i| first + i));
        }
        from = to;
        if deep > 0.0 {
            mesh = mesh.with(reveal(Vec2::new(r - l, t - b), deep, sides), Pose::from_translation(Vec3::new((l + r) * 0.5, b, 0.0)));
        }
    }
    mesh
}

/// The four sides of an opening `size` big, going `deep` in from z 0, seen from the front.
pub fn reveal(size: Vec2, deep: f32, color: [f32; 3]) -> Mesh {
    let (mut mesh, w, h) = (none(), size.x * 0.5, size.y);
    let p = |x: f32, y: f32, z: f32| Vec3::new(x, y, -z * deep);
    for corners in [
        [p(-w, 0.0, 0.0), p(w, 0.0, 0.0), p(w, 0.0, 1.0), p(-w, 0.0, 1.0)],
        [p(-w, h, 1.0), p(w, h, 1.0), p(w, h, 0.0), p(-w, h, 0.0)],
        [p(-w, 0.0, 0.0), p(-w, 0.0, 1.0), p(-w, h, 1.0), p(-w, h, 0.0)],
        [p(w, 0.0, 1.0), p(w, 0.0, 0.0), p(w, h, 0.0), p(w, h, 1.0)],
    ] {
        face(&mut mesh, &corners, color);
    }
    mesh
}

/// A piece of wall `size` big with a way through it under a round arch, `wide` and straight up to `spring`: its front,
/// its back `deep` behind it, and the inside of the arch. `sides` is how many pieces the round is made of.
pub fn arch(size: Vec2, wide: f32, spring: f32, deep: f32, sides: usize, color: [f32; 3]) -> Mesh {
    let (mut mesh, half, r) = (none(), size.x * 0.5, wide * 0.5);
    // (lower than half a round where there is no room for one)
    let rise = r.min(size.y - spring - 0.05);
    let on = |k: usize| {
        let a = PI - PI * k as f32 / sides as f32;
        Vec2::new(a.cos() * r, spring + a.sin() * rise)
    };
    for (z, turn) in [(0.0, 1.0f32), (-deep, -1.0)] {
        let mut flat = |[a, b, c, d]: [Vec2; 4]| {
            let corners = [a, b, c, d].map(|p| Vec3::new(p.x * turn, p.y, z));
            face(&mut mesh, &corners, color);
        };
        for s in [-1.0f32, 1.0] {
            let (l, r) = if s < 0.0 { (-half, -r) } else { (r, half) };
            if r - l > 0.01 {
                flat([Vec2::new(l, 0.0), Vec2::new(r, 0.0), Vec2::new(r, size.y), Vec2::new(l, size.y)]);
            }
        }
        for k in 0..sides {
            let (a, b) = (on(k), on(k + 1));
            flat([a, b, Vec2::new(b.x, size.y), Vec2::new(a.x, size.y)]);
        }
    }
    let mut line = vec![Vec2::new(-r, 0.0)];
    line.extend((0..=sides).map(on));
    line.push(Vec2::new(r, 0.0));
    for w in line.windows(2).filter(|w| w[0].distance(w[1]) > 0.001) {
        let at = |p: Vec2, z: f32| Vec3::new(p.x, p.y, z);
        face(&mut mesh, &[at(w[0], 0.0), at(w[0], -deep), at(w[1], -deep), at(w[1], 0.0)], color.map(|c| c * 0.9));
    }
    mesh
}

/// A moulding `long` metres along X about the origin: a cornice, a coping, a band between floors, a sill. `outline`
/// is how far out and how high up its edge goes, from where it leaves the wall at its foot to where it is back at
/// the wall on top; its ends are closed.
pub fn moulding(outline: &[Vec2], long: f32, color: [f32; 3]) -> Mesh {
    let (mut mesh, half) = (none(), long * 0.5);
    let at = |x: f32, p: Vec2| Vec3::new(x, p.y, p.x);
    for w in outline.windows(2) {
        face(&mut mesh, &[at(-half, w[0]), at(half, w[0]), at(half, w[1]), at(-half, w[1])], color);
    }
    for (s, normal) in [(1.0f32, [1.0, 0.0, 0.0]), (-1.0, [-1.0, 0.0, 0.0])] {
        let from = mesh.vertices.len() as u32;
        mesh.vertices.extend(outline.iter().map(|&p| Vertex { pos: at(half * s, p).to_array(), normal, color, uv: [0.0; 2] }));
        let turn = |[a, b, c]: [u32; 3]| if s > 0.0 { [a, c, b] } else { [a, b, c] };
        mesh.indices.extend(filled(outline).into_iter().flat_map(turn).map(|k| from + k));
    }
    mesh
}

/// The outline of a cornice that comes `out` metres out and is `high`: a cove under a flat edge, sloped on top.
pub fn cornice(out: f32, high: f32) -> Vec<Vec2> {
    [(0.0, 0.0), (out * 0.35, high * 0.12), (out * 0.5, high * 0.42), (out * 0.94, high * 0.5), (out, high * 0.86), (0.0, high)].map(|(x, y)| Vec2::new(x, y)).to_vec()
}

/// A column `high` metres and `thick` across on a base and under a capital: round, or square with its corners off.
pub fn column(high: f32, thick: f32, round_one: bool, color: [f32; 3]) -> Mesh {
    let (mut mesh, r, w) = (none(), thick * 0.5, thick * 0.68);
    let mut plate = |low: f32, top: f32, w: f32| block(&mut mesh, Vec3::new(-w, low, -w), Vec3::new(w, top, w), [false, false, low < 0.01, top > high - 0.01, false, false], color);
    plate(0.0, 0.16, w);
    plate(high - 0.14, high, w);
    plate(high - 0.24, high - 0.14, w * 0.88);
    if round_one {
        round(&mut mesh, &[(r * 1.12, 0.16), (r * 1.1, 0.24), (r, 0.27), (r * 0.86, high - 0.24)], 12, Vec3::ZERO, color);
    } else {
        // (a square with its corners off is a round of eight sides, wide by turns)
        let c = r * 0.72;
        let ring = [(-c, r), (c, r), (r, c), (r, -c), (c, -r), (-c, -r), (-r, -c), (-r, c)];
        for k in 0..8 {
            let ((x0, z0), (x1, z1)) = (ring[k], ring[(k + 1) % 8]);
            face(&mut mesh, &[Vec3::new(x0, 0.16, z0), Vec3::new(x1, 0.16, z1), Vec3::new(x1, high - 0.24, z1), Vec3::new(x0, high - 0.24, z0)], color);
        }
    }
    mesh
}

/// A balustrade `long` along X and `high`: turned balusters between a foot and a handrail, with a post at each end. With
/// `sides` 3 the balusters are for far off.
pub fn balustrade(long: f32, high: f32, sides: u32, color: [f32; 3]) -> Mesh {
    let (mut mesh, half) = (none(), long * 0.5);
    let shut = [false; 6];
    block(&mut mesh, Vec3::new(-half, 0.0, -0.08), Vec3::new(half, 0.1, 0.08), shut, color);
    block(&mut mesh, Vec3::new(-half, high - 0.1, -0.1), Vec3::new(half, high, 0.1), shut, color);
    for s in [-1.0, 1.0] {
        let x = s * (half - 0.09);
        block(&mut mesh, Vec3::new(x - 0.09, 0.1, -0.09), Vec3::new(x + 0.09, high - 0.1, 0.09), [false, false, true, true, false, false], color);
    }
    let (from, tall) = (half - 0.18, high - 0.2);
    let count = ((from * 2.0) / 0.24).round().max(1.0) as usize;
    for k in 0..count {
        let at = Vec3::new((k as f32 + 0.5) / count as f32 * from * 2.0 - from, 0.1, 0.0);
        let outline = [(0.05, 0.0), (0.035, tall * 0.08), (0.075, tall * 0.34), (0.03, tall * 0.7), (0.05, tall)];
        round(&mut mesh, &outline, sides, at, color);
    }
    mesh
}

/// What keeps the sun and the rain off a window, over it at y 0 and `wide`: a slab that falls to its front, on brackets.
pub fn hood(wide: f32, out: f32, color: [f32; 3]) -> Mesh {
    let mut mesh = moulding(&[Vec2::new(0.0, 0.0), Vec2::new(out, -0.1), Vec2::new(out, -0.02), Vec2::new(0.0, 0.1)], wide, color);
    for s in [-1.0, 1.0] {
        let bracket = moulding(&[Vec2::new(0.0, -0.3), Vec2::new(0.08, -0.26), Vec2::new(out * 0.7, -0.07), Vec2::new(0.0, 0.0)], 0.09, color.map(|c| c * 0.92));
        mesh = mesh.with(bracket, Pose::from_translation(Vec3::X * s * (wide * 0.5 - 0.16)));
    }
    mesh
}

/// A frame of slabs round a window from its foot: a shade over it, a fin down each side and a shelf under it, `out` from the wall.
pub fn box_frame(size: Vec2, out: f32, thick: f32, color: [f32; 3]) -> Mesh {
    let (mut mesh, w, h) = (none(), size.x * 0.5, size.y);
    let back = [false, false, false, false, true, false];
    block(&mut mesh, Vec3::new(-w - thick, h, 0.0), Vec3::new(w + thick, h + thick, out), back, color);
    block(&mut mesh, Vec3::new(-w - thick, -thick, 0.0), Vec3::new(w + thick, 0.0, out), back, color);
    for s in [-1.0, 1.0] {
        let x = s * (w + thick * 0.5);
        block(&mut mesh, Vec3::new(x - thick * 0.5, 0.0, 0.0), Vec3::new(x + thick * 0.5, h, out), [false, false, true, true, true, false], color);
    }
    mesh
}

/// An awning of cloth `long` along X, let down from y 0 at the wall to `drop` under it so far `out`, in stripes of two
/// colours with a hem that hangs in rounds, on two arms.
pub fn awning(long: f32, out: f32, drop: f32, cloth: [[f32; 3]; 2]) -> Mesh {
    let (mut mesh, half) = (none(), long * 0.5);
    let count = (long / 0.42).round().max(2.0) as usize;
    for k in 0..count {
        let (a, b) = (k as f32 / count as f32 * long - half, (k + 1) as f32 / count as f32 * long - half);
        let (color, low, middle) = (cloth[k % 2], -drop, (a + b) * 0.5);
        let (tl, tr, bl, br) = (Vec3::new(a, 0.0, 0.0), Vec3::new(b, 0.0, 0.0), Vec3::new(a, low, out), Vec3::new(b, low, out));
        let hem = [bl - Vec3::Y * 0.1, Vec3::new(middle, low - 0.2, out), br - Vec3::Y * 0.1];
        face(&mut mesh, &[bl, br, tr, tl], color);
        face(&mut mesh, &[tl, tr, br, bl], color.map(|c| c * 0.62));
        face(&mut mesh, &[bl, hem[0], hem[1], hem[2], br], color);
        face(&mut mesh, &[br, hem[2], hem[1], hem[0], bl], color.map(|c| c * 0.62));
    }
    for s in [-1.0f32, 1.0] {
        let arm = (Vec3::new(s * (half - 0.05), -drop - 0.02, 0.0), Vec3::new(s * (half - 0.05), -drop - 0.02, out));
        block(&mut mesh, arm.0 - Vec3::new(0.015, 0.015, 0.0), arm.1 + Vec3::new(0.015, 0.015, 0.0), [false; 6], [0.35; 3]);
    }
    mesh
}

/// A roof: what is of tiles, what is of wood or plaster (the boards at its edge, its underside and its gables), and
/// corners that hold all of it, for `SharedShape::convex_hull`.
pub struct Roof {
    pub tiles: Mesh,
    pub under: Mesh,
    pub corners: Vec<Vec3>,
}

/// A roof over walls that reach `half` each way from the origin, its underside where they end at y 0: `eave` past them
/// and up to `rise`, less steep over the eaves than above them. Hipped at both its ends, or with a gable at each in
/// the colour of the walls. The ridge goes the longer way.
pub fn roof(half: Vec2, eave: f32, rise: f32, gabled: bool, tile: [f32; 3], wood: [f32; 3], wall: [f32; 3]) -> Roof {
    if half.y > half.x {
        let q = Pose::from_rotation(Quat::from_rotation_y(PI * 0.5));
        let made = roof(Vec2::new(half.y, half.x), eave, rise, gabled, tile, wood, wall);
        return Roof { tiles: none().with(made.tiles, q), under: none().with(made.under, q), corners: made.corners.into_iter().map(|p| q * p).collect() };
    }
    /// How thick the edge of it is.
    const EDGE: f32 = 0.14;
    let (mut tiles, mut under) = (none(), none());
    let ex = half.x + if gabled { eave * 0.6 } else { eave };
    let low = -eave * 0.32;
    // rings of it from the edge up: how far in from it, and how high
    let knee = (eave * 1.5).min((half.y + eave) * 0.45);
    let rings = [(0.0, low + EDGE), (knee, low + EDGE + knee * 0.40), (half.y + eave, rise)];
    let corner = |(inward, y): (f32, f32), sx: f32, sz: f32| Vec3::new(sx * if gabled { ex } else { ex - inward }, y, sz * (half.y + eave - inward));
    for (k, pair) in rings.windows(2).enumerate() {
        for s in [1.0f32, -1.0] {
            // the long sides, no two of them quite as light
            let shade = tile.map(|c| c * if s > 0.0 { 1.0 } else { 0.93 } * [0.96, 1.0][k]);
            face(&mut tiles, &[corner(pair[0], -s, s), corner(pair[0], s, s), corner(pair[1], s, s), corner(pair[1], -s, s)], shade);
            if !gabled {
                let mut ring = vec![corner(pair[0], s, s), corner(pair[0], s, -s), corner(pair[1], s, -s)];
                if k == 0 {
                    ring.push(corner(pair[1], s, s));
                }
                face(&mut tiles, &ring, tile.map(|c| c * if s > 0.0 { 0.97 } else { 1.03 }));
            }
        }
    }
    // caps along the ridge and the hips, in three faces
    let mut cap = |a: Vec3, b: Vec3| {
        let along = (b - a).normalize_or(Vec3::X);
        let side = along.cross(Vec3::Y).normalize_or(Vec3::Z);
        let up = side.cross(along);
        let edge = [side * 0.17 - up * 0.02, side * 0.08 + up * 0.11, side * -0.08 + up * 0.11, side * -0.17 - up * 0.02];
        for w in edge.windows(2) {
            face(&mut tiles, &[a + w[0], b + w[0], b + w[1], a + w[1]], tile.map(|c| c * 0.82));
        }
    };
    let ridge = [corner(rings[2], -1.0, 0.0), corner(rings[2], 1.0, 0.0)];
    if ridge[0].distance(ridge[1]) > 0.1 {
        cap(ridge[0], ridge[1]);
    }
    if !gabled {
        for (sx, sz) in [(1.0f32, 1.0f32), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
            cap(corner(rings[0], sx, sz), corner(rings[1], sx, sz));
            cap(corner(rings[1], sx, sz), corner(rings[2], sx, sz));
        }
    }
    // the board at its edge, and the underside from there up to the walls
    let edge = |sx: f32, sz: f32, y: f32| Vec3::new(sx * ex, y, sz * (half.y + eave));
    let inner = |sx: f32, sz: f32| Vec3::new(sx * half.x, 0.0, sz * half.y);
    for s in [1.0f32, -1.0] {
        face(&mut under, &[edge(-s, s, low), edge(s, s, low), edge(s, s, low + EDGE), edge(-s, s, low + EDGE)], wood);
        face(&mut under, &[inner(-s, s), inner(s, s), edge(s, s, low), edge(-s, s, low)], wood.map(|c| c * 0.8));
        if !gabled {
            face(&mut under, &[edge(s, s, low), edge(s, -s, low), edge(s, -s, low + EDGE), edge(s, s, low + EDGE)], wood);
            face(&mut under, &[inner(s, s), inner(s, -s), edge(s, -s, low), edge(s, s, low)], wood.map(|c| c * 0.8));
            continue;
        }
        // a gable of wall, and boards down the edge of the tiles before it
        let line: Vec<Vec3> = rings.iter().map(|&r| corner(r, s, s)).chain(rings.iter().rev().skip(1).map(|&r| corner(r, s, -s))).collect();
        for w in line.windows(2) {
            let down = Vec3::Y * 0.2;
            face(&mut under, &[w[0], w[0] - down, w[1] - down, w[1]], wood);
            face(&mut under, &[w[1], w[1] - down, w[0] - down, w[0]], wood);
            let back = Vec3::X * s * (half.x - ex);
            face(&mut under, &[w[0] - Vec3::Y * 0.02, w[0] - Vec3::Y * 0.02 + back, w[1] - Vec3::Y * 0.02 + back, w[1] - Vec3::Y * 0.02], wood.map(|c| c * 0.7));
        }
        let at = |p: Vec3| Vec3::new(s * half.x, p.y, p.z);
        // (as high as the tiles are over the wall it stands on)
        let end = |z: f32| Vec3::new(s * half.x, low + EDGE + eave.min(knee) * 0.40, z * half.y);
        let mut gable = vec![inner(s, s), inner(s, -s), end(-s)];
        gable.extend(line.iter().rev().filter(|p| p.z.abs() < half.y - 0.01).map(|&p| at(p)));
        gable.push(end(s));
        face(&mut under, &gable, wall);
    }
    let corners = [-1.0f32, 1.0].iter().flat_map(|&s| [edge(s, 1.0, low), edge(s, -1.0, low), edge(s, 1.0, low + EDGE), edge(s, -1.0, low + EDGE), corner(rings[1], s, 1.0), corner(rings[1], s, -1.0), corner(rings[2], s, 0.0)]).collect();
    Roof { tiles, under, corners }
}

/// A roof of metal sheets on posts, open at its sides, as stands over a terrace or a yard: `size` big, its posts `high`,
/// with a fall to both sides of a ridge along X. Gives the sheets and the posts with what they carry.
pub fn canopy(size: Vec2, high: f32, sheet: [f32; 3], steel: [f32; 3]) -> [Mesh; 2] {
    let (mut sheets, mut frame, w, d) = (none(), none(), size.x * 0.5, size.y * 0.5);
    let rise = d * 0.24;
    let (over, fall) = (0.3, 0.3 * rise / d);
    for s in [1.0f32, -1.0] {
        let p = |x: f32, up: bool, y: f32| if up { Vec3::new(x * (w + over), high + rise + y, 0.0) } else { Vec3::new(x * (w + over), high - fall + y, s * (d + over)) };
        face(&mut sheets, &[p(-s, false, 0.0), p(s, false, 0.0), p(s, true, 0.0), p(-s, true, 0.0)], sheet);
        face(&mut sheets, &[p(-s, true, -0.03), p(s, true, -0.03), p(s, false, -0.03), p(-s, false, -0.03)], sheet.map(|c| c * 0.55));
        // its edge
        face(&mut sheets, &[p(-s, false, -0.12), p(s, false, -0.12), p(s, false, 0.0), p(-s, false, 0.0)], sheet.map(|c| c * 0.8));
        block(&mut frame, Vec3::new(-w, high - 0.09, s * d - 0.04), Vec3::new(w, high, s * d + 0.04), [false; 6], steel);
        // (the ties go across at both ends)
        block(&mut frame, Vec3::new(s * w - 0.04, high - 0.09, -d), Vec3::new(s * w + 0.04, high, d), [false; 6], steel);
        let posts = (size.x / 3.2).ceil().max(1.0) as usize;
        for k in 0..=posts {
            let x = size.x * k as f32 / posts as f32 - w;
            block(&mut frame, Vec3::new(x - 0.04, 0.0, s * d - 0.04), Vec3::new(x + 0.04, high - 0.09, s * d + 0.04), [false, false, true, true, false, false], steel);
        }
    }
    [sheets, frame]
}

/// A dish for signals from the sky, `across` metres, that looks up along +Z from a post: a bowl with a rim, the horn
/// on its three arms, and what holds it. The post's foot is at the origin.
pub fn dish(across: f32, color: [f32; 3], steel: [f32; 3]) -> Mesh {
    const RINGS: usize = 4;
    const SIDES: usize = 20;
    let (r, deep) = (across * 0.5, across * 0.16);
    let mut bowl = none();
    let on = |k: usize, s: usize, off: f32| {
        let (t, a) = (k as f32 / RINGS as f32, TAU * s as f32 / SIDES as f32);
        Vertex { pos: [a.cos() * r * t, a.sin() * r * t, deep * t * t + off], normal: (Vec3::new(-a.cos() * t * 0.6, -a.sin() * t * 0.6, 1.0)).normalize().to_array(), color, uv: [0.0; 2] }
    };
    for inside in [true, false] {
        let from = bowl.vertices.len() as u32;
        for k in 0..=RINGS {
            for s in 0..=SIDES {
                let v = on(k, s, if inside { 0.0 } else { -0.03 });
                let normal = if inside { v.normal } else { v.normal.map(|n| -n) };
                bowl.vertices.push(Vertex { normal, color: if inside { color } else { color.map(|c| c * 0.7) }, ..v });
            }
        }
        for (k, s) in (0..RINGS as u32).flat_map(|k| (0..SIDES as u32).map(move |s| (k, s))) {
            let row = SIDES as u32 + 1;
            let (a, b, c, d) = (from + k * row + s, from + (k + 1) * row + s, from + (k + 1) * row + s + 1, from + k * row + s + 1);
            bowl.indices.extend(if inside { [a, b, c, a, c, d] } else { [a, c, b, a, d, c] });
        }
    }
    let rim = |s: usize| Vec3::from_array(on(RINGS, s, 0.0).pos);
    for s in 0..SIDES {
        let (a, b, out) = (rim(s), rim(s + 1), 1.03);
        let (c, d) = (Vec3::new(a.x * out, a.y * out, a.z - 0.03), Vec3::new(b.x * out, b.y * out, b.z - 0.03));
        face(&mut bowl, &[a, c, d, b], color.map(|c| c * 0.85));
    }
    let horn = Vec3::Z * (across * 0.42);
    let mut bar = |a: Vec3, b: Vec3, thick: f32| {
        let mut one = none();
        block(&mut one, Vec3::new(-thick, -thick, 0.0), Vec3::new(thick, thick, a.distance(b)), [false; 6], steel);
        bowl = std::mem::replace(&mut bowl, none()).with(one, Pose::from_parts(a, Quat::from_rotation_arc(Vec3::Z, (b - a).normalize_or(Vec3::Z))));
    };
    for k in 0..3 {
        bar(rim((k * SIDES / 3 + SIDES / 12) % SIDES), horn, across * 0.008);
    }
    bar(horn - Vec3::Z * across * 0.05, horn + Vec3::Z * across * 0.05, across * 0.035);
    // it hangs on the top of a post with three feet
    let high = r * 0.95 + 0.25;
    let mut all = none().with(bowl, Pose::from_parts(Vec3::new(0.0, high, 0.12), Quat::from_rotation_x(-0.72)));
    let mut bar = |a: Vec3, b: Vec3, thick: f32| {
        let mut one = none();
        block(&mut one, Vec3::new(-thick, -thick, 0.0), Vec3::new(thick, thick, a.distance(b)), [false; 6], steel);
        all = std::mem::replace(&mut all, none()).with(one, Pose::from_parts(a, Quat::from_rotation_arc(Vec3::Z, (b - a).normalize_or(Vec3::Z))));
    };
    bar(Vec3::ZERO, Vec3::new(0.0, high, 0.0), across * 0.025 + 0.012);
    for k in 0..3 {
        let a = TAU * k as f32 / 3.0 + 0.5;
        bar(Vec3::new(a.cos() * r * 0.6, 0.0, a.sin() * r * 0.6), Vec3::Y * high * 0.55, across * 0.014 + 0.008);
    }
    all
}

/// The stones at the corner of a building, `high` metres of them, long and short by turns: the corner is the origin,
/// its walls go to -X and to -Z from there. `stones` 1 is one plain strip on each wall, for far off.
pub fn quoins(high: f32, stones: usize, color: [f32; 3]) -> Mesh {
    let mut mesh = none();
    let each = high / stones.max(1) as f32;
    let gap = if stones > 1 { 0.02 } else { 0.0 };
    for k in 0..stones.max(1) {
        // (what is long on the one wall is short on the other)
        let (x, z) = if stones < 2 { (0.42, 0.42) } else if k % 2 == 0 { (0.54, 0.32) } else { (0.32, 0.54) };
        let (low, top, out) = (k as f32 * each + gap, (k + 1) as f32 * each - gap, 0.045);
        let shut = stones < 2;
        block(&mut mesh, Vec3::new(-x, low, 0.0), Vec3::new(out, top, out), [false, true, shut, shut, true, false], color);
        block(&mut mesh, Vec3::new(0.0, low, -z), Vec3::new(out, top, out), [true, false, shut, shut, false, true], color);
    }
    mesh
}

/// A flat pier on a wall from the ground to `high`, on a base and under a capital, `out` from the wall.
pub fn pilaster(high: f32, wide: f32, out: f32, color: [f32; 3]) -> Mesh {
    let (mut mesh, w) = (none(), wide * 0.5);
    let back = [false, false, true, true, true, false];
    block(&mut mesh, Vec3::new(-w, 0.0, 0.0), Vec3::new(w, high, out), back, color);
    for (low, top, more) in [(0.0, high * 0.055, 0.05), (high * 0.955, high * 0.985, 0.05)] {
        block(&mut mesh, Vec3::new(-w - more, low, 0.0), Vec3::new(w + more, top, out + more), [false, false, false, false, true, false], color);
    }
    mesh
}

/// The outline of what goes up in the middle of a wall round a roof, `half` as wide as it is and `high`: a curve with
/// shoulders, steps, or a flat gable. From the right foot over its top to the left one, for `moulding`.
pub fn crest(kind: usize, half: f32, high: f32) -> Vec<Vec2> {
    let side: &[(f32, f32)] = match kind % 3 {
        0 => &[(1.0, 0.0), (1.0, 0.45), (0.94, 0.6), (0.62, 0.72), (0.36, 0.92), (0.0, 1.0)],
        1 => &[(1.0, 0.0), (1.0, 0.4), (0.7, 0.4), (0.7, 0.7), (0.4, 0.7), (0.4, 1.0), (0.0, 1.0)],
        _ => &[(1.0, 0.0), (1.0, 0.36), (0.0, 1.0)],
    };
    let at = |s: f32, p: &(f32, f32)| Vec2::new(s * p.0 * half, p.1 * high);
    side.iter().map(|p| at(1.0, p)).chain(side.iter().rev().skip(1).map(|p| at(-1.0, p))).collect()
}

/// A window that stands on a slope of a roof: its tiles, its walls, and what is dark in it. Its front is at z 0, its foot at
/// y 0, `wide` and `high` to its eaves; it goes back as far as a slope that rises `steep` to the metre takes to be over it.
pub fn dormer(wide: f32, high: f32, steep: f32, tile: [f32; 3], wall: [f32; 3], dark: [f32; 3]) -> [Mesh; 3] {
    let (mut tiles, mut walls, mut inside) = (none(), none(), none());
    let (w, up, over) = (wide * 0.5, wide * 0.3, 0.16);
    let back = |y: f32| -y / steep.max(0.05);
    let p = |x: f32, y: f32, z: f32| Vec3::new(x, y, z);
    // the front with a gable, and a side that ends on the slope
    face(&mut walls, &[p(-w, 0.0, 0.0), p(w, 0.0, 0.0), p(w, high, 0.0), p(0.0, high + up, 0.0), p(-w, high, 0.0)], wall);
    face(&mut walls, &[p(w, 0.0, 0.0), p(w, high, back(high)), p(w, high, 0.0)], wall.map(|c| c * 0.92));
    face(&mut walls, &[p(-w, 0.0, 0.0), p(-w, high, 0.0), p(-w, high, back(high))], wall.map(|c| c * 0.92));
    // louvres before the dark
    front(&mut inside, [-w * 0.62, high * 0.16, w * 0.62, high * 0.92], 0.012, dark);
    for k in 0..4 {
        let y = high * (0.2 + 0.18 * k as f32);
        face(&mut walls, &[p(-w * 0.62, y, 0.05), p(w * 0.62, y, 0.05), p(w * 0.62, y + high * 0.1, 0.015), p(-w * 0.62, y + high * 0.1, 0.015)], wall.map(|c| c * 0.8));
    }
    let fall = up / w * over;
    for s in [1.0f32, -1.0] {
        let (edge, ridge) = (p(s * (w + over), high - fall, over), p(0.0, high + up + 0.02, over));
        let (far_edge, far_ridge) = (edge.with_z(back(high - fall)), ridge.with_z(back(high + up)));
        let turn = |all: [Vec3; 4]| if s > 0.0 { all } else { [all[3], all[2], all[1], all[0]] };
        face(&mut tiles, &turn([edge, far_edge, far_ridge, ridge]), tile);
        let low = Vec3::Y * 0.08;
        face(&mut tiles, &turn([ridge - low, far_ridge - low, far_edge - low, edge - low]), tile.map(|c| c * 0.5));
        face(&mut walls, &turn([edge - low, edge, ridge, ridge - low]), wall.map(|c| c * 0.8));
    }
    [tiles, walls, inside]
}

/// A balcony that has been shut in: a front `long` along X and `out` from the wall, a low wall with panes over it in frames
/// and a flat roof, from the floor of the balcony up. Gives the walls and frames, and the glass.
pub fn glazed(long: f32, out: f32, high: f32, wall: [f32; 3], frame: [f32; 3], glass: [f32; 3]) -> [Mesh; 2] {
    let (mut solid, mut panes, w) = (none(), none(), long * 0.5);
    const SILL: f32 = 0.86;
    let top = high - 0.12;
    let back = [false, false, false, false, true, false];
    block(&mut solid, Vec3::new(-w, 0.0, 0.0), Vec3::new(w, SILL, out), back, wall);
    block(&mut solid, Vec3::new(-w - 0.12, top, 0.0), Vec3::new(w + 0.12, high, out + 0.14), back, wall);
    // the glass a little in from the wall under it
    let (gx, gz) = (w - 0.05, out - 0.05);
    let sides = [([Vec2::new(-gx, gz), Vec2::new(gx, gz)], (long / 0.85).round().max(2.0) as usize), ([Vec2::new(gx, gz), Vec2::new(gx, 0.0)], 1), ([Vec2::new(-gx, 0.0), Vec2::new(-gx, gz)], 1)];
    for ([a, b], count) in sides {
        let at = |t: f32, y: f32| { let p = a.lerp(b, t); Vec3::new(p.x, y, p.y) };
        face(&mut panes, &[at(0.0, SILL), at(1.0, SILL), at(1.0, top), at(0.0, top)], glass);
        for k in 0..=count {
            let p = at(k as f32 / count as f32, 0.0);
            block(&mut solid, p + Vec3::new(-0.03, SILL, -0.03), p + Vec3::new(0.03, top, 0.03), [false, false, true, true, false, false], frame);
        }
        let (low, far) = (at(0.0, 0.0).min(at(1.0, 0.0)), at(0.0, 0.0).max(at(1.0, 0.0)));
        let y = SILL + (top - SILL) * 0.68;
        block(&mut solid, low + Vec3::new(-0.025, y, -0.025), far + Vec3::new(0.025, y + 0.05, 0.025), [false; 6], frame);
    }
    [solid, panes]
}

/// A heater for water that the sun warms, as stands on a flat roof: a panel that leans back on a frame, looking to +Z, and
/// a drum along its top. Gives the panel, and the drum with the frame.
pub fn sun_heater(wide: f32, panel: [f32; 3], drum: [f32; 3], steel: [f32; 3]) -> [Mesh; 2] {
    let (mut flat, mut rest, w) = (none(), none(), wide * 0.5);
    let (foot, head) = (Vec3::new(0.0, 0.22, 0.72), Vec3::new(0.0, 1.22, -0.72));
    let at = |x: f32, p: Vec3, up: f32| Vec3::new(x, p.y + up, p.z);
    face(&mut flat, &[at(-w, foot, 0.0), at(w, foot, 0.0), at(w, head, 0.0), at(-w, head, 0.0)], panel);
    face(&mut rest, &[at(-w, head, -0.07), at(w, head, -0.07), at(w, foot, -0.07), at(-w, foot, -0.07)], steel.map(|c| c * 0.5));
    face(&mut rest, &[at(-w, foot, -0.07), at(w, foot, -0.07), at(w, foot, 0.0), at(-w, foot, 0.0)], steel);
    for s in [-1.0f32, 1.0] {
        let x = s * w;
        let side = [at(x, foot, -0.07), at(x, head, -0.07), at(x, head, 0.0), at(x, foot, 0.0)];
        face(&mut rest, &if s > 0.0 { side } else { [side[3], side[2], side[1], side[0]] }, steel);
        for (z, high) in [(0.6, 0.24), (-0.66, 1.14)] {
            block(&mut rest, Vec3::new(x * 0.86 - 0.025, 0.0, z - 0.025), Vec3::new(x * 0.86 + 0.025, high, z + 0.025), [false, false, true, true, false, false], steel);
        }
    }
    let mut round_one = none();
    round(&mut round_one, &[(0.0, -w * 0.94), (0.24, -w * 0.94), (0.24, w * 0.94), (0.0, w * 0.94)], 10, Vec3::ZERO, drum);
    let rest = rest.with(round_one, Pose::from_parts(Vec3::new(0.0, head.y + 0.22, head.z - 0.06), Quat::from_rotation_z(-PI * 0.5)));
    [flat, rest]
}

/// The outline of a building's foot that reaches `half` each way, against the clock from above as one looks down with +Z
/// to the foot of the page: each corner whole where `cut` is 0, cut off by so much, or round in `steps` pieces. The corners are
/// those to (+X, +Z), (+X, -Z), (-X, -Z) and (-X, +Z).
pub fn footprint(half: Vec2, cut: [f32; 4], steps: usize) -> Vec<Vec2> {
    let steps = steps.max(1);
    let mut line = Vec::new();
    for (k, (sx, sz)) in [(1.0f32, 1.0f32), (1.0, -1.0), (-1.0, -1.0), (-1.0, 1.0)].into_iter().enumerate() {
        let (corner, c) = (half * Vec2::new(sx, sz), cut[k]);
        if c < 0.01 {
            line.push(corner);
            continue;
        }
        let middle = corner - Vec2::new(sx, sz) * c;
        for i in 0..=steps {
            // (0 looks to +Z, and a quarter further on to +X)
            let a = (k as f32 + i as f32 / steps as f32) * PI * 0.5;
            line.push(middle + Vec2::new(a.sin(), a.cos()) * c);
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn faces(mesh: &Mesh) -> impl Iterator<Item = ([Vec3; 3], Vec3)> + '_ {
        mesh.indices.chunks(3).map(|t| ([0, 1, 2].map(|k| Vec3::from_array(mesh.vertices[t[k] as usize].pos)), Vec3::from_array(mesh.vertices[t[0] as usize].normal)))
    }

    /// How much of it is seen from the front.
    fn seen(mesh: &Mesh) -> f32 {
        faces(mesh).filter(|f| f.1.z > 0.99).map(|([a, b, c], _)| (b - a).cross(c - a).length() * 0.5).sum()
    }

    fn all() -> Vec<(&'static str, Mesh)> {
        let c = [0.5; 3];
        let [over, tiled] = [true, false].map(|gabled| roof(Vec2::new(5.0, 3.0), 0.7, 2.0, gabled, c, c, c));
        let [sheets, frame] = canopy(Vec2::new(6.0, 4.0), 2.4, c, c);
        let [dormer_tiles, dormer_walls, dark] = dormer(1.3, 1.0, 0.6, c, c, c);
        let [closed, panes] = glazed(3.0, 1.0, 2.7, c, c, c);
        let [panel, drum] = sun_heater(1.8, c, c, c);
        vec![
            ("pierced", pierced(Vec2::new(4.0, 3.0), &[[-1.0, 1.0, 1.0, 2.0]], 0.2, c, c)),
            ("arch", arch(Vec2::new(3.0, 3.0), 2.0, 1.6, 0.3, 8, c)),
            ("cornice", moulding(&cornice(0.5, 0.3), 4.0, c)),
            ("round column", column(3.0, 0.4, true, c)),
            ("square column", column(3.0, 0.4, false, c)),
            ("balustrade", balustrade(3.0, 0.9, 6, c)),
            ("hood", hood(1.8, 0.6, c)),
            ("box frame", box_frame(Vec2::new(1.6, 1.4), 0.5, 0.1, c)),
            ("awning", awning(3.0, 1.2, 0.5, [c, c])),
            ("gabled tiles", over.tiles),
            ("gabled under", over.under),
            ("hipped tiles", tiled.tiles),
            ("hipped under", tiled.under),
            ("sheets", sheets),
            ("frame", frame),
            ("dish", dish(2.0, c, c)),
            ("quoins", quoins(3.0, 8, c)),
            ("far quoins", quoins(3.0, 1, c)),
            ("pilaster", pilaster(3.0, 0.4, 0.1, c)),
            ("curved crest", moulding(&crest(0, 2.0, 1.4), 0.3, c)),
            ("stepped crest", moulding(&crest(1, 2.0, 1.4), 0.3, c)),
            ("dormer tiles", dormer_tiles),
            ("dormer walls", dormer_walls),
            ("dormer inside", dark),
            ("glazed", closed),
            ("panes", panes),
            ("panel", panel),
            ("drum", drum),
        ]
    }

    #[test]
    fn every_face_is_seen_from_the_side_that_its_normal_says() {
        for (name, mesh) in all() {
            assert!(!mesh.indices.is_empty() && mesh.vertices.len() < 1500, "{name}: {} points", mesh.vertices.len());
            for ([a, b, c], normal) in faces(&mesh) {
                assert!((normal.length() - 1.0).abs() < 1e-3, "{name}: a normal of {normal}");
                assert!((b - a).cross(c - a).dot(normal) >= -1e-5, "{name}: {a} {b} {c} is turned from {normal}");
            }
        }
    }

    #[test]
    fn what_ends_at_a_side_looks_out_of_it() {
        for (name, mesh) in [("moulding", moulding(&cornice(0.5, 0.3), 4.0, [1.0; 3])), ("hood", hood(4.0, 0.6, [1.0; 3])), ("balustrade", balustrade(4.0, 0.9, 6, [1.0; 3]))] {
            for (corners, normal) in faces(&mesh).filter(|f| f.0.iter().all(|p| (p.x.abs() - 2.0).abs() < 1e-4 && p.x == f.0[0].x)) {
                assert!(normal.x * corners[0].x > 0.0, "{name}: {corners:?} looks to {normal}");
            }
        }
    }

    #[test]
    fn a_wall_is_open_where_its_openings_are_and_whole_everywhere_else() {
        let wall = pierced(Vec2::new(6.0, 3.0), &[[1.0, 0.9, 2.2, 2.1], [-2.0, 0.0, -1.0, 2.2]], 0.0, [1.0; 3], [1.0; 3]);
        assert!((seen(&wall) - (18.0 - 1.2 * 1.2 - 1.0 * 2.2)).abs() < 1e-3, "{}", seen(&wall));
        // an arch takes out what is under it: its straight part and half a round
        let wall = arch(Vec2::new(4.0, 3.2), 2.0, 1.8, 0.3, 24, [1.0; 3]);
        assert!((seen(&wall) - (12.8 - 3.6 - PI * 0.5)).abs() < 0.02, "{}", seen(&wall));
    }

    /// What looks out of it, by how far each face is from the middle along its normal.
    #[test]
    fn what_stands_free_looks_outwards() {
        let c = [0.5; 3];
        let [tiles, walls, _] = dormer(1.3, 1.0, 0.6, c, c, c);
        let up = faces(&tiles).filter(|f| f.1.y > 0.3).count();
        assert!(up == 4, "{up} faces of a dormer's tiles look up");
        for ([a, ..], n) in faces(&walls).filter(|f| f.1.x.abs() > 0.9) {
            assert!(n.x * a.x > 0.0, "a side of a dormer at {a} looks to {n}");
        }
        for ([a, ..], n) in faces(&glazed(3.0, 1.0, 2.7, c, c, c)[1]) {
            assert!(n.x * a.x > 0.0 || n.z > 0.9, "a pane at {a} looks to {n}");
        }
        let [panel, _] = sun_heater(1.8, c, c, c);
        assert!(faces(&panel).all(|f| f.1.y > 0.3 && f.1.z > 0.3), "the sun is up and before it");
    }

    #[test]
    fn a_footprint_goes_once_round_and_loses_its_cut_corners() {
        let half = Vec2::new(5.0, 4.0);
        let area = |line: &[Vec2]| (0..line.len()).map(|k| line[k].perp_dot(line[(k + 1) % line.len()])).sum::<f32>().abs() * 0.5;
        assert_eq!(footprint(half, [0.0; 4], 1), [Vec2::new(5.0, 4.0), Vec2::new(5.0, -4.0), Vec2::new(-5.0, -4.0), Vec2::new(-5.0, 4.0)]);
        let cut = footprint(half, [2.0, 0.0, 0.0, 1.0], 1);
        assert!(cut.len() == 6 && (area(&cut) - (80.0 - 2.0 - 0.5)).abs() < 1e-3, "{cut:?}");
        let round = footprint(half, [2.0, 0.0, 2.0, 0.0], 12);
        assert!((area(&round) - (80.0 - 2.0 * (4.0 - PI))).abs() < 0.05, "{}", area(&round));
        for line in [cut, round] {
            for k in 0..line.len() {
                let [a, b, c] = [0, 1, 2].map(|i| line[(k + i) % line.len()]);
                assert!((b - a).perp_dot(c - b) < 0.0 && a.distance(b) > 0.1, "it turns back at {b}");
            }
        }
    }

    #[test]
    fn a_roof_is_over_all_of_its_walls_and_goes_the_longer_way() {
        for (half, gabled) in [(Vec2::new(6.0, 3.0), false), (Vec2::new(3.0, 6.0), true), (Vec2::new(4.0, 4.0), false)] {
            let made = roof(half, 0.6, 2.2, gabled, [1.0; 3], [1.0; 3], [1.0; 3]);
            let top = made.tiles.vertices.iter().map(|v| Vec3::from_array(v.pos)).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
            assert!((2.2..2.5).contains(&top.y), "{top}");
            // straight up from a wall's corner there are tiles
            for (x, z) in [(half.x - 0.1, half.y - 0.1), (-half.x + 0.1, 0.0), (0.0, 0.0), (0.0, half.y + 0.3)] {
                let over = faces(&made.tiles).any(|([a, b, c], n)| {
                    let [a, b, c] = [a, b, c].map(|p| Vec2::new(p.x, p.z));
                    let p = Vec2::new(x, z);
                    let turn = [(a, b), (b, c), (c, a)].map(|(from, to)| (to - from).perp_dot(p - from));
                    n.y > 0.1 && (turn.iter().all(|t| *t >= -1e-4) || turn.iter().all(|t| *t <= 1e-4))
                });
                assert!(over, "nothing over {x} {z} of {half}");
            }
            assert!(made.corners.iter().all(|p| p.x.abs() < half.x + 0.7 && p.z.abs() < half.y + 0.7));
        }
    }
}
