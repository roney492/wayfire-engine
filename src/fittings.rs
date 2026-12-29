//! What public buildings are full of, made to any size: words cut out as solid letters, walls of glass in a
//! frame with doors in them, and rows of seats. Each gives meshes and what of them is solid, for a game to
//! put together as it likes (`Mesh::with`) and to stand as a static thing or a batch.

use std::f32::consts::FRAC_PI_2;

use ab_glyph::{Font, OutlineCurve, Point, ScaleFont};

use crate::hud::font;
use crate::math::{Mat4, Quat, Vec2, Vec3};
use crate::{Mesh, Pose, SharedShape, Vertex};

/// How many straight pieces a curve of a letter is made of.
const PIECES: usize = 2;

/// A side of a letter, from one corner to the next: what is inside is to the right of it.
type Side = (Vec2, Vec2);

/// The sides of a glyph, in ems, from its place on the line.
fn sides(outline: &ab_glyph::Outline, em: f32) -> Vec<Side> {
    let at = |p: &Point| Vec2::new(p.x, p.y) / em;
    let mut sides = Vec::new();
    for curve in &outline.curves {
        let along: Box<dyn Fn(f32) -> Vec2> = match curve {
            OutlineCurve::Line(a, b) => {
                sides.push((at(a), at(b)));
                continue;
            }
            OutlineCurve::Quad(a, b, c) => {
                let (a, b, c) = (at(a), at(b), at(c));
                Box::new(move |t| a.lerp(b, t).lerp(b.lerp(c, t), t))
            }
            OutlineCurve::Cubic(a, b, c, d) => {
                let (a, b, c, d) = (at(a), at(b), at(c), at(d));
                Box::new(move |t| a.lerp(b, t).lerp(b.lerp(c, t), t).lerp(b.lerp(c, t).lerp(c.lerp(d, t), t), t))
            }
        };
        sides.extend((0..PIECES).map(|k| (along(k as f32 / PIECES as f32), along((k + 1) as f32 / PIECES as f32))));
    }
    sides.retain(|(a, b)| a.distance(*b) > 1e-5);
    sides
}

/// What the sides go round, in pieces with a level bottom and top: left and right below, left and right above.
fn filled(sides: &[Side]) -> Vec<[Vec2; 4]> {
    let mut levels: Vec<f32> = sides.iter().flat_map(|(a, b)| [a.y, b.y]).collect();
    levels.sort_by(f32::total_cmp);
    levels.dedup_by(|a, b| (*a - *b).abs() < 1e-5);
    let across = |k: usize, y: f32| {
        let (a, b) = sides[k];
        Vec2::new(a.x + (b.x - a.x) * ((y - a.y) / (b.y - a.y)).clamp(0.0, 1.0), y)
    };
    // the pieces that may still go on up: which sides they are between, and from where
    let mut open: Vec<(usize, usize, f32)> = Vec::new();
    let mut made = Vec::new();
    let mut close = |(l, r, from): (usize, usize, f32), to: f32| made.push([across(l, from), across(r, from), across(l, to), across(r, to)]);
    for band in levels.windows(2) {
        let middle = (band[0] + band[1]) * 0.5;
        let mut met: Vec<(f32, usize)> = (0..sides.len())
            .filter(|&k| (sides[k].0.y < middle) != (sides[k].1.y < middle))
            .map(|k| (across(k, middle).x, k))
            .collect();
        met.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut round, mut left, mut now) = (0, 0, Vec::new());
        for (_, k) in met {
            let was = round;
            round += if sides[k].1.y > sides[k].0.y { 1 } else { -1 };
            if was == 0 {
                left = k;
            } else if round == 0 {
                let from = open.iter().find(|o| (o.0, o.1) == (left, k)).map_or(band[0], |o| o.2);
                now.push((left, k, from));
            }
        }
        for gone in open.iter().filter(|o| !now.iter().any(|n| (n.0, n.1) == (o.0, o.1))) {
            close(*gone, band[0]);
        }
        open = now;
    }
    for last in open {
        close(last, levels[levels.len() - 1]);
    }
    made
}

impl Mesh {
    /// Words as solid letters, for signs that are sharp from however near: the engine's own font, its capitals
    /// `high` metres, facing +Z, their middle at the origin. They stand `deep` metres out from z 0 with their
    /// sides shaded; at 0 they are flat, and seen from the front only. No picture is needed. As a `Look::Unlit`
    /// batch they are a sign that is lit in the dark.
    pub fn lettering(text: &str, high: f32, deep: f32, color: [f32; 3]) -> Mesh {
        let font = font();
        let em = font.units_per_em().unwrap_or(1000.0);
        let unscaled = font.as_scaled(font.height_unscaled());
        let capitals = font.outline(font.glyph_id('H')).map_or(0.7, |o| sides(&o, em).iter().map(|s| s.0.y.max(s.1.y)).fold(0.0, f32::max));
        let (mut x, mut last) = (0.0, None);
        let mut letters: Vec<(f32, Vec<Side>)> = Vec::new();
        for letter in text.chars() {
            let id = font.glyph_id(letter);
            x += last.map_or(0.0, |before| unscaled.kern(before, id)) / em;
            if let Some(outline) = font.outline(id) {
                letters.push((x, sides(&outline, em)));
            }
            x += unscaled.h_advance(id) / em;
            last = Some(id);
        }
        let scale = high / capitals;
        let place = |from: f32, p: Vec2, z: f32| Vec3::new((from + p.x - x * 0.5) * scale, (p.y - capitals * 0.5) * scale, z);
        let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
        let mut quad = |corners: [Vec3; 4], normal: Vec3| {
            let from = mesh.vertices.len() as u32;
            mesh.vertices.extend(corners.map(|p| Vertex { pos: p.to_array(), normal: normal.to_array(), color, uv: [0.0; 2] }));
            mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|k| from + k));
        };
        for (from, sides) in &letters {
            for [a, b, c, d] in filled(sides) {
                quad([a, b, d, c].map(|p| place(*from, p, deep)), Vec3::Z);
            }
            if deep > 0.0 {
                for &(a, b) in sides {
                    let out = Vec3::new(a.y - b.y, b.x - a.x, 0.0).normalize_or(Vec3::Y);
                    quad([place(*from, b, 0.0), place(*from, a, 0.0), place(*from, a, deep), place(*from, b, deep)], out);
                }
            }
        }
        mesh
    }
}

/// The corners of a rectangle with its corners rounded off, seen from above, for `Mesh::slab`: `steps` pieces to
/// each corner.
pub fn rounded_rect(size: Vec2, radius: f32, steps: usize) -> Vec<Vec2> {
    let radius = radius.min(size.min_element() * 0.5);
    let steps = steps.max(1);
    let inner = size * 0.5 - Vec2::splat(radius);
    let corners = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)];
    corners.into_iter().enumerate().flat_map(|(k, (x, y))| {
        (0..=steps).map(move |i| inner * Vec2::new(x, y) + Vec2::from_angle((k as f32 + i as f32 / steps as f32) * FRAC_PI_2) * radius)
    }).collect()
}

/// The same for a counter whose front (+Z) is bowed out by `bow` in its middle; its back is straight.
pub fn bowed(size: Vec2, bow: f32, steps: usize) -> Vec<Vec2> {
    let steps = steps.max(2);
    let front = (0..=steps).map(|i| 1.0 - 2.0 * i as f32 / steps as f32).map(|t| Vec2::new(t * size.x, size.y) * 0.5 - Vec2::Y * bow * t * t);
    [Vec2::new(size.x, -size.y) * 0.5].into_iter().chain(front).chain([-size * 0.5]).collect()
}

impl Mesh {
    /// Something as high as it says with an outline of any kind that can be seen all over from its middle: a worktop,
    /// a plinth, a canopy, a wall that goes round. It stands on y 0. The edges at its top and its foot are rounded by
    /// `edge`, in `steps`; the corners of the outline that are sharp stay sharp.
    pub fn slab(outline: &[Vec2], high: f32, edge: f32, steps: usize, color: [f32; 3]) -> Mesh {
        let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
        let n = outline.len();
        if n < 3 {
            return mesh;
        }
        let turned = (0..n).map(|i| outline[i].perp_dot(outline[(i + 1) % n])).sum::<f32>() < 0.0;
        let line: Vec<Vec2> = if turned { outline.iter().rev().copied().collect() } else { outline.to_vec() };
        let out = |i: usize| -(line[(i + 1) % n] - line[i % n]).perp().normalize_or_zero();
        let edge = edge.clamp(0.0, high * 0.5);
        // how far in, how high, and how much its light is from the side and from above
        let rows: Vec<[f32; 4]> = if edge > 0.0 {
            let steps = steps.max(1);
            let arc = |k: usize| (k as f32 / steps as f32 * FRAC_PI_2).sin_cos();
            let foot = (0..=steps).map(|k| arc(k)).map(|(sin, cos)| [edge * (1.0 - sin), edge * (1.0 - cos), sin, -cos]);
            let head = (0..=steps).rev().map(|k| arc(k)).map(|(sin, cos)| [edge * (1.0 - sin), high - edge * (1.0 - cos), sin, cos]);
            foot.chain(head).collect()
        } else {
            vec![[0.0, 0.0, 1.0, 0.0], [0.0, high, 1.0, 0.0]]
        };
        let mut add = |at: Vec2, y: f32, normal: Vec3| {
            mesh.vertices.push(Vertex { pos: [at.x, y, at.y], normal: normal.to_array(), color, uv: [at.x, at.y] });
            mesh.vertices.len() as u32 - 1
        };
        // at each corner a column of points: two where it is sharp, for the light of either side
        let mut columns: Vec<[u32; 2]> = Vec::new();
        for i in 0..n {
            let (a, b) = (out(i + n - 1), out(i));
            let inward = (a + b) / (1.0 + a.dot(b)).max(0.2);
            let sides = if a.dot(b) < 0.8 { vec![a, b] } else { vec![(a + b).normalize_or(a)] };
            let firsts: Vec<u32> = sides.iter().map(|side| {
                let all: Vec<u32> = rows.iter().map(|[within, y, flat, up]| add(line[i] - inward * *within, *y, Vec3::new(side.x * flat, *up, side.y * flat))).collect();
                all[0]
            }).collect();
            columns.push([firsts[0], firsts[firsts.len() - 1]]);
        }
        let mut indices = Vec::new();
        for i in 0..n {
            let (a, b) = (columns[i][1], columns[(i + 1) % n][0]);
            for r in 0..rows.len() as u32 - 1 {
                indices.extend([a + r, a + r + 1, b + r + 1, a + r, b + r + 1, b + r]);
            }
        }
        let middle = line.iter().sum::<Vec2>() / n as f32;
        for (y, up) in [(0.0, -1.0f32), (high, 1.0)] {
            let hub = add(middle, y, Vec3::Y * up);
            for i in 0..n {
                let (a, b) = (out(i + n - 1), out(i));
                add(line[i] - (a + b) / (1.0 + a.dot(b)).max(0.2) * edge, y, Vec3::Y * up);
            }
            for i in 0..n as u32 {
                let (a, b) = (hub + 1 + i, hub + 1 + (i + 1) % n as u32);
                indices.extend(if up > 0.0 { [hub, b, a] } else { [hub, a, b] });
            }
        }
        mesh.indices = indices;
        mesh
    }

    /// A box with every edge rounded by `radius`, its middle at the origin: for furniture and whatever is seen from
    /// close by. It has 40 triangles more or less for each of the `steps` that its roundings have.
    pub fn rounded_box(size: Vec3, radius: f32, steps: usize, color: [f32; 3]) -> Mesh {
        let radius = radius.min(size.min_element() * 0.5);
        // (a little less at the top and the foot, or the corners would be drawn in past their own middles)
        let mut mesh = Mesh::slab(&rounded_rect(Vec2::new(size.x, size.z), radius, steps), size.y, radius * 0.85, steps, color);
        mesh.vertices.iter_mut().for_each(|v| v.pos[1] -= size.y * 0.5);
        mesh
    }
}

/// How wide words of `Mesh::lettering` are with capitals of this height.
pub fn lettering_width(text: &str, high: f32) -> f32 {
    let mesh = Mesh::lettering(text, high, 0.0, [1.0; 3]);
    let (low, far) = mesh.vertices.iter().fold((0.0f32, 0.0f32), |(l, h), v| (l.min(v.pos[0]), h.max(v.pos[0])));
    far - low
}

/// Something made of parts that are drawn in different ways, and what of it is solid.
pub struct Fitting {
    /// What is drawn as `Look::Plain`.
    pub mesh: Mesh,
    /// What is drawn as `Look::Glass`: empty where it has none.
    pub glass: Mesh,
    pub solids: Vec<(Pose, SharedShape)>,
}

/// A wall of glass `long` and `high`, facing +Z, its foot in the middle at the origin: panes of about `pane`
/// each way between posts and rails of `frame` colour, on a low kerb. `doors` are where the middle of each is
/// along it and how wide: two leaves that are shut, with a stronger frame round them and handles. All of it
/// is solid; for a door that opens leave a gap between two walls.
pub fn glass_wall(long: f32, high: f32, pane: Vec2, doors: &[(f32, f32)], frame: [f32; 3], tint: [f32; 3]) -> Fitting {
    const POST: f32 = 0.07;
    const DOOR: f32 = 2.3;
    let empty = || Mesh::new(Vec::new(), Vec::new(), None);
    let mut mesh = empty();
    let mut bar = |size: Vec3, at: Vec3| mesh = std::mem::replace(&mut mesh, empty()).with(Mesh::cuboid(size * 0.5, frame), Pose::from_translation(at));
    let top = DOOR.min(high - POST);
    // the lengths between the doors, and the panes in each
    let mut ends = vec![-long * 0.5];
    let mut doors = doors.to_vec();
    doors.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (x, wide) in &doors {
        ends.extend([x - wide * 0.5, x + wide * 0.5]);
    }
    ends.push(long * 0.5);
    for (k, piece) in ends.windows(2).enumerate() {
        let (from, to) = (piece[0], piece[1]);
        if to - from < 0.01 {
            continue;
        }
        let door = k % 2 == 1;
        let n = if door { 2 } else { ((to - from) / pane.x).round().max(1.0) as usize };
        for i in 0..=n {
            // (the leaves of a door meet, and have a gap between them)
            let (x, tall) = (from + (to - from) * i as f32 / n as f32, if door && i == 1 { top } else { high });
            let thick = if door && i != 1 { POST * 1.6 } else { POST };
            if door && i == 1 {
                for s in [-1.0, 1.0] {
                    bar(Vec3::new(0.05, tall, 0.05), Vec3::new(x + s * 0.032, tall * 0.5, 0.0));
                    bar(Vec3::new(0.03, 0.7, 0.03), Vec3::new(x + s * 0.13, 1.1, 0.08));
                }
            } else {
                bar(Vec3::new(thick, tall, thick * 1.4), Vec3::new(x.clamp((thick - long) * 0.5, (long - thick) * 0.5), tall * 0.5, 0.0));
            }
        }
        let wide = Vec3::new(to - from, 0.0, 0.0);
        let middle = Vec3::X * (from + to) * 0.5;
        bar(wide + Vec3::new(0.0, if door { 0.08 } else { 0.16 }, POST), middle + Vec3::Y * if door { 0.04 } else { 0.08 });
        if door {
            bar(wide + Vec3::new(0.0, POST * 1.6, POST * 1.8), middle + Vec3::Y * top);
        }
        let rows = (high / pane.y).round().max(1.0) as usize;
        for row in (1..=rows).filter(|&r| r == rows || !door) {
            bar(wide + Vec3::new(0.0, POST, POST), middle + Vec3::Y * (high * row as f32 / rows as f32 - POST * 0.5));
        }
    }
    let half = Vec2::new(long, high) * 0.5;
    let glass = Mesh::card(half, tint, None);
    let glass = empty().with(glass, Pose::from_translation(Vec3::Y * half.y));
    let solids = vec![(Pose::from_translation(Vec3::Y * half.y), SharedShape::cuboid(half.x, half.y, POST * 0.5))];
    Fitting { mesh, glass, solids }
}

/// How high the seats of `seat_row` are, and how far apart.
pub const SEAT_HIGH: f32 = 0.45;
pub const SEAT_WIDE: f32 = 0.62;

/// A row of so many seats on one beam, as in a waiting room, facing +Z: shells of `cloth` on legs of `metal`,
/// with an arm at each end and between each two. The middle of seat k is `(k + 0.5 - seats / 2) * SEAT_WIDE` along.
pub fn seat_row(seats: usize, cloth: [f32; 3], metal: [f32; 3]) -> Fitting {
    let empty = || Mesh::new(Vec::new(), Vec::new(), None);
    let mut mesh = empty();
    let mut part = |size: Vec3, at: Vec3, lean: f32, color: [f32; 3]| {
        mesh = std::mem::replace(&mut mesh, empty()).with(Mesh::cuboid(size * 0.5, color), Pose::from_parts(at, Quat::from_rotation_x(lean)));
    };
    let half = seats as f32 * SEAT_WIDE * 0.5;
    part(Vec3::new(half * 2.0, 0.07, 0.07), Vec3::new(0.0, 0.32, -0.05), 0.0, metal);
    for s in [-1.0f32, 1.0] {
        part(Vec3::new(0.05, 0.32, 0.07), Vec3::new(s * (half - 0.3), 0.17, -0.05), 0.0, metal);
        part(Vec3::new(0.06, 0.03, 0.56), Vec3::new(s * (half - 0.3), 0.015, -0.03), 0.0, metal);
    }
    for k in 0..seats {
        let x = (k as f32 + 0.5) * SEAT_WIDE - half;
        // the seat falls to the back a little and its front edge is rounded off; the back in two that bend
        part(Vec3::new(0.53, 0.06, 0.4), Vec3::new(x, SEAT_HIGH - 0.035, -0.02), 0.05, cloth);
        part(Vec3::new(0.53, 0.05, 0.1), Vec3::new(x, SEAT_HIGH - 0.045, 0.21), -0.35, cloth);
        part(Vec3::new(0.52, 0.28, 0.05), Vec3::new(x, SEAT_HIGH + 0.17, -0.245), -0.1, cloth);
        part(Vec3::new(0.52, 0.28, 0.045), Vec3::new(x, SEAT_HIGH + 0.43, -0.295), -0.26, cloth);
    }
    for k in 0..=seats {
        let x = k as f32 * SEAT_WIDE - half;
        part(Vec3::new(0.04, 0.035, 0.36), Vec3::new(x, SEAT_HIGH + 0.2, -0.04), 0.0, metal);
        part(Vec3::new(0.035, 0.32, 0.04), Vec3::new(x, SEAT_HIGH + 0.03, -0.18), 0.0, metal);
    }
    let solids = vec![(Pose::from_translation(Vec3::new(0.0, 0.62, -0.28)), SharedShape::cuboid(half, 0.36, 0.05))];
    Fitting { mesh, glass: empty(), solids }
}

impl Fitting {
    /// It moved, to be one of several that are put together.
    pub fn at(self, at: Pose) -> Fitting {
        let moved = |mesh: Mesh| Mesh::new(Vec::new(), Vec::new(), None).with(mesh, at);
        Fitting { mesh: moved(self.mesh), glass: moved(self.glass), solids: self.solids.into_iter().map(|(on, shape)| (at * on, shape)).collect() }
    }

    /// Stand it in the world as a thing of its own, its glass as another named `<name>_glass`.
    pub fn stand(self, world: &mut crate::World, name: &str, at: Pose) {
        let on = Mat4::from_rotation_translation(at.rotation, at.translation);
        let mesh = world.add_mesh(self.mesh);
        let solid = (!self.solids.is_empty()).then(|| (SharedShape::compound(self.solids), at));
        world.add_static(name, mesh, on, solid);
        if !self.glass.indices.is_empty() {
            let glass = world.add_mesh(self.glass);
            world.add_batch(crate::Batch { name: format!("{name}_glass"), levels: vec![(glass, 200.0)], instances: vec![on], look: crate::Look::Glass, shadows: false });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Terrain, World, run_script};

    fn faces(mesh: &Mesh) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        mesh.indices.chunks(3).map(|t| [0, 1, 2].map(|k| Vec3::from_array(mesh.vertices[t[k] as usize].pos)))
    }

    #[test]
    fn what_is_rounded_is_whole_faces_outwards_and_is_as_big_as_it_says() {
        let size = Vec3::new(1.6, 0.4, 0.8);
        let bow = bowed(Vec2::new(2.0, 0.9), 0.3, 8);
        let back: Vec<Vec2> = bow.iter().rev().copied().collect();
        let all = [
            (Mesh::rounded_box(size, 0.05, 3, [1.0; 3]), size),
            (Mesh::slab(&bow, 0.05, 0.02, 2, [1.0; 3]), Vec3::new(2.0, 0.05, 0.9)),
            (Mesh::slab(&back, 1.0, 0.0, 0, [1.0; 3]), Vec3::new(2.0, 1.0, 0.9)),
        ];
        for (mesh, size) in all {
            let at = |i: u32| Vec3::from_array(mesh.vertices[i as usize].pos);
            let (low, high) = mesh.vertices.iter().map(|v| Vec3::from_array(v.pos)).fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(p), h.max(p)));
            assert!((high - low).distance(size) < 1e-3, "{} for {size}", high - low);
            // every side of a triangle is that of another the other way round, and all look out
            let key = |p: Vec3| (p * 4000.0).round().as_ivec3().to_array();
            let mut sides = std::collections::BTreeMap::new();
            for t in mesh.indices.chunks_exact(3) {
                let [a, b, c] = [at(t[0]), at(t[1]), at(t[2])];
                let face = (b - a).cross(c - a);
                if face.length() < 1e-8 {
                    continue;
                }
                let light: Vec3 = t.iter().map(|&i| Vec3::from_array(mesh.vertices[i as usize].normal)).sum();
                assert!(face.normalize().dot(light.normalize()) > 0.5, "{a} {b} {c}");
                for (p, q) in [(a, b), (b, c), (c, a)] {
                    *sides.entry((key(p), key(q))).or_insert(0) += 1;
                    *sides.entry((key(q), key(p))).or_insert(0) -= 1;
                }
            }
            assert!(sides.values().all(|n| *n == 0), "it has a hole");
        }
    }

    #[test]
    fn letters_are_filled_but_for_their_holes_and_every_side_faces_out() {
        let flat = Mesh::lettering("O", 1.0, 0.0, [1.0; 3]);
        let inside = |mesh: &Mesh, p: Vec2| {
            faces(mesh).filter(|t| t.iter().all(|v| v.z == t[0].z)).any(|t| {
                let turn = |a: Vec3, b: Vec3| (b - a).truncate().perp_dot(p - a.truncate());
                turn(t[0], t[1]) >= 0.0 && turn(t[1], t[2]) >= 0.0 && turn(t[2], t[0]) >= 0.0
            })
        };
        assert!(!inside(&flat, Vec2::ZERO), "the hole of an O is open");
        let far = flat.vertices.iter().map(|v| v.pos[0]).fold(0.0, f32::max);
        assert!(inside(&flat, Vec2::new(far - 0.06, 0.0)) && !inside(&flat, Vec2::new(far + 0.02, 0.0)));
        // capitals are as high as was asked, about their middle
        let tall = Mesh::lettering("GOA 12", 2.0, 0.3, [1.0; 3]);
        let (low, high) = tall.vertices.iter().fold((9.0f32, -9.0f32), |(l, h), v| (l.min(v.pos[1]), h.max(v.pos[1])));
        assert!((low + 1.0).abs() < 0.06 && (high - 1.0).abs() < 0.06, "{low} to {high}");
        // each face is seen from the side its normal says, and a side's normal leads out of the letter
        for t in tall.indices.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|k| Vec3::from_array(tall.vertices[t[k] as usize].pos));
            let normal = Vec3::from_array(tall.vertices[t[0] as usize].normal);
            assert!((b - a).cross(c - a).dot(normal) >= -1e-6, "{a} {b} {c} turned from {normal}");
            if normal.z == 0.0 && (b - a).cross(c - a).length() > 1e-3 {
                let middle = (a + b + c).truncate() / 3.0;
                assert!(!inside(&tall, middle + normal.truncate() * 0.01), "{middle} leads in");
            }
        }
        // words are as wide as is said, and one with nothing to draw is empty
        assert!(lettering_width("GATE 1", 0.5) > lettering_width("GATE", 0.5) + 0.3);
        assert!(Mesh::lettering("  ", 1.0, 0.1, [1.0; 3]).indices.is_empty());
        // cheap enough for a building full of signs
        let count = Mesh::lettering("DEPARTURES", 1.0, 0.0, [1.0; 3]).indices.len() / 3;
        assert!(count < 900, "{count} triangles");
    }

    #[test]
    fn a_glass_wall_with_a_door_holds_whoever_walks_at_it_and_a_row_of_seats_too() {
        let place = |x: f32| {
            let mut world = World::new();
            world.set_terrain(Terrain::from_fn(32, 2.0, |_, _| 0.0));
            // (they look along -Z)
            world.add_player(Vec3::new(x, 0.0, 4.0), std::f32::consts::PI);
            glass_wall(9.0, 3.2, Vec2::new(1.5, 3.2), &[(2.0, 1.8)], [0.7; 3], [0.1, 0.3, 0.4]).stand(&mut world, "front", Pose::IDENTITY);
            seat_row(4, [0.1, 0.2, 0.3], [0.6; 3]).stand(&mut world, "seats", Pose::from_translation(Vec3::new(20.0, 0.0, 0.0)));
            world
        };
        for x in [-3.0, 2.0, 20.0] {
            assert_eq!(run_script(place(x), "wait 10\nforward 200\nexpect z > -0.2\nexpect z < 2\nexpect clips 0"), 0, "at {x}");
        }
        // and beside it one goes past
        assert_eq!(run_script(place(8.0), "wait 10\nforward 400\nexpect z < -2"), 0);
        let wall = glass_wall(9.0, 3.2, Vec2::new(1.5, 3.2), &[(2.0, 1.8)], [0.7; 3], [0.1, 0.3, 0.4]);
        let reach = wall.mesh.vertices.iter().fold((0.0f32, 0.0f32), |(x, y), v| (x.max(v.pos[0].abs()), y.max(v.pos[1])));
        assert!(reach.0 <= 4.501 && reach.1 <= 3.201, "{reach:?}");
    }
}
