//! What shots leave behind, and mending it.
//!
//! One list says it all: a mark, a hole, a crack or a patch, on what, where in its own frame, how big
//! and the number it is ragged by. Marks, cracks and patches are drawn from it and go where their
//! thing goes; a thing with holes has its mesh cut anew from a copy kept whole. `damage_text` is the
//! list for a saved game, `mend` takes from it, `clear_damage` empties it.
//!
//! Crockery breaks: the thing is put out of the world, not out of the game, and `clear_damage` stands
//! it where it was. Only what a game names with `set_tearable` has holes shot in it, and panes. The pane of a batch,
//! as the windows of a house drawn as one, becomes a thing of its own the first time it breaks. A
//! hole is let through by `shoot`; what is solid to walk into stays as it was.

use rapier3d::parry::query::RayCast;
use rapier3d::parry::shape::Triangle;

use super::*;
use crate::{Matter, Struck};

/// The most bullet marks kept unless a game says otherwise: the oldest go first.
const MARKS: usize = 300;
/// Metres either side of the face that was struck that a hole is cut through.
const DEPTH: f32 = 0.14;
/// The bare wood a splinter shows.
const BARE: [f32; 3] = [0.6, 0.43, 0.23];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Mark,
    Hole,
    Crack,
    Patch,
    Broken,
}

impl Kind {
    const ALL: [Kind; 5] = [Kind::Mark, Kind::Hole, Kind::Crack, Kind::Patch, Kind::Broken];
}

#[derive(Clone)]
struct Harmed {
    on: String,
    kind: Kind,
    matter: Matter,
    /// Where, and the way the face there looks, in the frame of the thing named `on`; where no thing
    /// has that name, as a wall that is only solid, in the world's.
    at: Vec3,
    out: Vec3,
    size: f32,
    seed: u32,
}

pub(super) struct Harm {
    pub(super) matter: HashMap<String, Matter>,
    /// What can have holes shot in it, and the way its grain runs in its mesh.
    tearable: HashMap<String, Vec3>,
    /// Shots that have landed: what each one does is ragged by its own number.
    pub(super) shots: u32,
    list: Vec<Harmed>,
    /// For what has been cut: the mesh it had, kept whole, and the copy of it that is cut.
    cut: HashMap<String, (usize, usize)>,
    /// Where each broken thing was.
    broken: HashMap<String, Pose>,
    marks: usize,
    /// The frame a muzzle flashed, and where.
    pub(super) flash: Option<(u64, Vec3)>,
}

impl Default for Harm {
    fn default() -> Harm {
        Harm { matter: HashMap::new(), tearable: HashMap::new(), shots: 0, list: Vec::new(), cut: HashMap::new(), broken: HashMap::new(), marks: MARKS, flash: None }
    }
}

/// Pieces the rim of a hole is walled in, round it.
const ROUND: u32 = 30;

/// A hole to cut, in mesh space.
struct Cut {
    at: Vec3,
    out: Vec3,
    /// Along the face, the way it splinters furthest.
    along: Vec3,
    across: Vec3,
    r: f32,
    /// How much longer than wide, along the grain.
    long: f32,
    seed: u32,
    wood: bool,
}

impl Cut {
    /// How far out the ragged edge is at an angle round the hole.
    fn edge(&self, angle: f32) -> f32 {
        let own = self.seed as f32 * 1.618;
        let torn = 0.2 * (3.0 * angle + own).sin() + 0.14 * (7.0 * angle + own * 2.3).sin() + 0.1 * (13.0 * angle + own * 4.1).sin();
        // long splinters where it runs with the grain
        let spikes = if self.wood { 0.45 * angle.cos().powi(6) * (11.0 * angle + own).sin().abs() } else { 0.25 * (5.0 * angle + own).sin().abs() };
        self.r * (1.0 + torn + spikes)
    }

    /// A point as the cut sees it: along the grain (shortened), across it and out of the face.
    fn seen(&self, p: Vec3) -> Vec3 {
        let d = p - self.at;
        Vec3::new(d.dot(self.along) / self.long, d.dot(self.across), d.dot(self.out))
    }

    /// The point at so far round the hole, `share` of the way to its edge, `deep` out of the face.
    fn round(&self, angle: f32, share: f32, deep: f32) -> Vec3 {
        let (sin, cos) = angle.sin_cos();
        let r = self.edge(angle) * share;
        self.at + self.along * (cos * r * self.long) + self.across * (sin * r) + self.out * deep
    }

    fn holds(&self, p: Vec3) -> bool {
        let q = self.seen(p);
        q.z.abs() < DEPTH && q.x.hypot(q.y) < self.edge(q.y.atan2(q.x))
    }

    /// Which of the `ROUND` pieces of the rim an angle is in.
    fn sector(angle: f32) -> u32 {
        (angle.rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * ROUND as f32) as u32 % ROUND
    }
}

/// How far the origin of the plane is from the triangle as it lies on it.
fn off(q: &[Vec3; 3]) -> f32 {
    let p = q.map(|q| Vec2::new(q.x, q.y));
    let side = |a: Vec2, b: Vec2| a.perp_dot(b);
    let sides = [side(p[0], p[1]), side(p[1], p[2]), side(p[2], p[0])];
    // a face seen edge on has no inside
    if (p[1] - p[0]).perp_dot(p[2] - p[0]).abs() > 1e-10 && (sides.iter().all(|&s| s >= 0.0) || sides.iter().all(|&s| s <= 0.0)) {
        return 0.0;
    }
    (0..3)
        .map(|k| {
            let (a, b) = (p[k], p[(k + 1) % 3]);
            let t = (-a).dot(b - a) / (b - a).length_squared().max(1e-12);
            (a + (b - a) * t.clamp(0.0, 1.0)).length()
        })
        .fold(f32::MAX, f32::min)
}

fn between(a: &Vertex, b: &Vertex) -> Vertex {
    let mid = |a: [f32; 3], b: [f32; 3]| [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5, (a[2] + b[2]) * 0.5];
    Vertex { pos: mid(a.pos, b.pos), normal: mid(a.normal, b.normal), color: mid(a.color, b.color), uv: [(a.uv[0] + b.uv[0]) * 0.5, (a.uv[1] + b.uv[1]) * 0.5] }
}

/// Take what lies in the hole out of a mesh, cutting fine the faces round it so the edge is ragged.
/// Gives how deep, out of the face, the pieces taken lay, and a bit for each piece of the rim where
/// something is left: at an edge of the thing there is nothing for a splinter to stand on.
fn cut_out(vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>, cut: &Cut) -> Option<([f32; 2], u32)> {
    let fine = (cut.r * 0.3).max(0.006);
    let reach = cut.r * 1.8;
    let mut kept = Vec::with_capacity(indices.len());
    let mut deep: Option<[f32; 2]> = None;
    for face in std::mem::take(indices).chunks_exact(3) {
        let whole = [face[0], face[1], face[2]];
        let mut stack = vec![(whole, 0u32)];
        while let Some((face, depth)) = stack.pop() {
            let q = face.map(|i| cut.seen(Vec3::from_array(vertices[i as usize].pos)));
            if q.iter().all(|q| q.z > DEPTH) || q.iter().all(|q| q.z < -DEPTH) || off(&q) > reach {
                kept.extend(face);
                continue;
            }
            let long = (0..3).max_by(|&a, &b| q[a].distance(q[(a + 1) % 3]).total_cmp(&q[b].distance(q[(b + 1) % 3]))).unwrap_or(0);
            if q[long].distance(q[(long + 1) % 3]) > fine && depth < 28 {
                let [a, b, c] = [face[long], face[(long + 1) % 3], face[(long + 2) % 3]];
                let mid = between(&vertices[a as usize], &vertices[b as usize]);
                let m = vertices.len() as u32;
                vertices.push(mid);
                stack.push(([a, m, c], depth + 1));
                stack.push(([m, b, c], depth + 1));
                continue;
            }
            let middle = face.iter().map(|&i| Vec3::from_array(vertices[i as usize].pos)).sum::<Vec3>() / 3.0;
            if cut.holds(middle) {
                let z = cut.seen(middle).z;
                deep = Some(deep.map_or([z, z], |[low, high]| [low.min(z), high.max(z)]));
            } else {
                kept.extend(face);
            }
        }
    }
    let mut rim = 0u32;
    for &i in &kept {
        let q = cut.seen(Vec3::from_array(vertices[i as usize].pos));
        let (angle, out) = (q.y.atan2(q.x), q.x.hypot(q.y));
        let edge = cut.edge(angle);
        if q.z.abs() < DEPTH && out > edge * 0.8 && out < edge + fine * 2.0 {
            rim |= 1 << Cut::sector(angle);
        }
    }
    *indices = kept;
    deep.map(|deep| (deep, rim))
}

/// A triangle seen from either side.
fn flake(vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>, corners: [Vec3; 3], color: [f32; 3]) {
    let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize_or(Vec3::Y);
    for (normal, order) in [(normal, [0, 1, 2]), (-normal, [0, 2, 1])] {
        let from = vertices.len() as u32;
        vertices.extend(corners.map(|c| Vertex { pos: c.to_array(), normal: normal.to_array(), color, uv: [0.0; 2] }));
        indices.extend(order.map(|k| from + k));
    }
}

/// `whole` with the holes cut in it, their sides walled and splinters standing round them.
fn torn(whole: &Mesh, cuts: &[Cut]) -> Mesh {
    let mut vertices = whole.vertices.clone();
    let mut indices = whole.indices.clone();
    let deep: Vec<_> = cuts.iter().map(|cut| cut_out(&mut vertices, &mut indices, cut)).collect();
    for (k, (cut, deep)) in cuts.iter().zip(deep).enumerate() {
        let Some(([low, high], rim)) = deep else { continue };
        if !cut.wood {
            continue;
        }
        // none of it hangs in the air of another hole
        let clear = |p: Vec3| !cuts.iter().enumerate().any(|(j, other)| j != k && other.holds(p));
        let shade = |n: u32| {
            let dim = 0.55 + 0.45 * ((n.wrapping_mul(2_654_435_761) ^ cut.seed) >> 24) as f32 / 255.0;
            BARE.map(|c| c * dim)
        };
        if high - low > 0.004 {
            for n in (0..ROUND).filter(|n| rim & (1 << n) != 0) {
                let [a, b] = [n, n + 1].map(|n| std::f32::consts::TAU * n as f32 / ROUND as f32);
                let [p, q, r, s] = [cut.round(a, 1.0, low), cut.round(b, 1.0, low), cut.round(b, 1.0, high), cut.round(a, 1.0, high)];
                if clear((p + r) * 0.5) {
                    flake(&mut vertices, &mut indices, [p, q, r], shade(n));
                    flake(&mut vertices, &mut indices, [p, r, s], shade(n));
                }
            }
        }
        // slivers along the grain, still hanging on by their ends
        for n in 0..10u32 {
            let own = (n.wrapping_mul(2_654_435_761) ^ cut.seed.wrapping_mul(97)) >> 16;
            let side = if n % 2 == 0 { 0.0 } else { std::f32::consts::PI };
            let angle = side + (own % 1000) as f32 / 1000.0 * 1.8 - 0.9;
            let deep = if n % 3 == 0 { low } else { high };
            let tip = cut.round(angle, 0.25 + (own % 300) as f32 / 1000.0, deep + 0.004);
            let [a, b] = [-0.13, 0.13].map(|d| cut.round(angle + d, 1.04, deep));
            if rim & (1 << Cut::sector(angle)) != 0 && clear(tip) {
                flake(&mut vertices, &mut indices, [a, b, tip], shade(n + 40));
            }
        }
    }
    Mesh::new(vertices, indices, whole.material)
}

/// A flat ragged star facing +Y, its points by turns at `inner` and `outer`.
fn star(points: u32, inner: f32, outer: f32, lift: f32, color: [f32; 3]) -> Mesh {
    let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
    let vertex = |at: Vec3| Vertex { pos: at.to_array(), normal: [0.0, 1.0, 0.0], color, uv: [0.0; 2] };
    mesh.vertices.push(vertex(Vec3::Y * lift));
    for k in 0..points {
        let angle = std::f32::consts::TAU * k as f32 / points as f32;
        let r = if k % 2 == 0 { outer * (1.0 + 0.3 * (k as f32 * 2.7).sin()) } else { inner };
        mesh.vertices.push(vertex(Vec3::new(angle.cos() * r, lift, angle.sin() * r)));
        mesh.indices.extend([0, 1 + (k + 1) % points, 1 + k]);
    }
    mesh
}

/// Cracks running out from where a pane was struck.
fn cracks() -> Mesh {
    let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
    let white = [0.9, 0.95, 1.0];
    let mut line = |a: Vec2, b: Vec2, wide: f32| {
        let side = (b - a).perp().normalize_or_zero() * wide;
        let from = mesh.vertices.len() as u32;
        for p in [a - side, a + side, b + side * 0.4, b - side * 0.4] {
            mesh.vertices.push(Vertex { pos: [p.x, 0.0, p.y], normal: [0.0, 1.0, 0.0], color: white, uv: [0.0; 2] });
        }
        mesh.indices.extend([0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2].map(|i| from + i));
    };
    const RAYS: usize = 11;
    let mut rings = [[Vec2::ZERO; RAYS]; 2];
    for ray in 0..RAYS {
        let angle = std::f32::consts::TAU * ray as f32 / RAYS as f32 + 0.25 * (ray as f32 * 3.1).sin();
        let mut at = Vec2::ZERO;
        for step in 1..=3 {
            let bent = angle + 0.22 * (ray as f32 * 1.7 + step as f32 * 4.3).sin();
            let to = Vec2::from_angle(bent) * (step as f32 / 3.0) * (0.75 + 0.25 * (ray as f32 * 5.9).sin());
            line(at, to, 0.016 / step as f32 + 0.004);
            at = to;
            if step < 3 {
                rings[step - 1][ray] = to;
            }
        }
    }
    for ring in rings {
        for ray in 0..RAYS {
            if ray % 4 != 3 {
                line(ring[ray], ring[(ray + 1) % RAYS], 0.008);
            }
        }
    }
    mesh
}

/// The mesh that stands for a kind of harm to a matter, one unit across to each side.
fn shape_of(kind: Kind, matter: Matter) -> Mesh {
    let holed = |ragged: u32, inner: f32, outer: f32, around: [f32; 3], middle: f32, dark: [f32; 3]| {
        star(ragged, inner, outer, 0.0, around).with(star(12, middle * 0.75, middle, 0.0006, dark), Pose::IDENTITY)
    };
    match (kind, matter) {
        (Kind::Crack, _) => cracks(),
        // new boards, nailed, paler than what is round them
        (Kind::Patch, Matter::Stone | Matter::Earth) => star(18, 0.92, 1.05, 0.006, [0.72, 0.7, 0.64]),
        (Kind::Patch, _) => {
            let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
            for (x, color) in [(-0.51, [0.72, 0.54, 0.31]), (0.51, [0.66, 0.49, 0.27])] {
                mesh = mesh.with(Mesh::cuboid(Vec3::new(0.49, 0.008, 1.0), color), Pose::from_translation(Vec3::X * x));
                for z in [-0.82, 0.82] {
                    let nail = Mesh::cuboid(Vec3::new(0.09, 0.003, 0.06), [0.08, 0.08, 0.09]);
                    mesh = mesh.with(nail, Pose::from_translation(Vec3::new(x, 0.01, z)));
                }
            }
            mesh
        }
        (_, Matter::Stone) => holed(14, 1.0, 1.7, [0.5, 0.48, 0.44], 0.55, [0.07, 0.065, 0.06]),
        (_, Matter::Metal) => holed(24, 0.95, 1.05, [0.7, 0.72, 0.76], 0.6, [0.03, 0.03, 0.035]),
        (_, Matter::Earth) => holed(12, 0.8, 1.6, [0.13, 0.085, 0.045], 0.6, [0.05, 0.03, 0.015]),
        (_, Matter::Cloth) => holed(8, 0.6, 0.8, [0.1, 0.09, 0.08], 0.45, [0.01, 0.01, 0.01]),
        _ => holed(18, 0.7, 1.9, [0.58, 0.42, 0.22], 0.62, [0.035, 0.022, 0.012]),
    }
}

/// The name of the batch that draws this kind of harm to this matter.
fn batch_of(kind: Kind, matter: Matter) -> String {
    match kind {
        Kind::Crack => "shot_cracks".into(),
        Kind::Patch => format!("shot_patch_{}", matter.name()),
        _ => format!("shot_mark_{}", matter.name()),
    }
}

impl World {
    /// Let holes be shot in the thing `name`. `grain` is the way its boards run in its mesh, which is
    /// the way it splinters: `Vec3::Y` for upright ones.
    pub fn set_tearable(&mut self, name: &str, grain: Vec3) {
        self.harm.tearable.insert(name.into(), grain.normalize_or(Vec3::Y));
    }

    /// The most bullet marks kept: the oldest go first.
    pub fn set_mark_limit(&mut self, most: usize) {
        self.harm.marks = most;
    }

    /// Where the thing named `on` is drawn, or nowhere in particular where no thing has that name.
    fn frame_of(&self, on: &str) -> Mat4 {
        self.things.iter().position(|t| t.name == on).map_or(Mat4::IDENTITY, |i| crate::render::model_of(self, i))
    }

    /// Where each harm is in the world, and the way it faces.
    fn harm_placed(&self) -> Vec<(Vec3, Vec3)> {
        // most are on walls, which are no thing, and a name is looked for once
        let mut frames: HashMap<&str, Mat4> = HashMap::new();
        self.harm
            .list
            .iter()
            .map(|harm| {
                let frame = *frames.entry(harm.on.as_str()).or_insert_with(|| self.frame_of(&harm.on));
                (frame.transform_point3(harm.at), frame.transform_vector3(harm.out).normalize_or(Vec3::Y))
            })
            .collect()
    }

    /// The holes as `shoot` passes through them: the middle of each and how far round it is open.
    pub(super) fn holes_in_the_world(&self) -> Vec<(Vec3, f32)> {
        if !self.harm.list.iter().any(|h| h.kind == Kind::Hole) {
            return Vec::new();
        }
        let placed = self.harm_placed();
        self.harm.list.iter().zip(placed).filter(|(h, _)| h.kind == Kind::Hole).map(|(h, (at, _))| (at, h.size * 1.1)).collect()
    }

    /// Note a harm at a point of the world, and give its place in the list.
    fn harm(&mut self, on: &str, kind: Kind, matter: Matter, at: Vec3, out: Vec3, size: f32) {
        let into = self.frame_of(on).inverse();
        let at = into.transform_point3(at);
        let out = into.transform_vector3(out).normalize_or(Vec3::Y);
        self.harm.list.push(Harmed { on: on.into(), kind, matter, at, out, size, seed: self.harm.shots });
        let marks = |h: &Harmed| matches!(h.kind, Kind::Mark | Kind::Crack);
        if self.harm.list.iter().filter(|h| marks(h)).count() > self.harm.marks
            && let Some(oldest) = self.harm.list.iter().position(marks)
        {
            self.harm.list.remove(oldest);
        }
    }

    /// Break what a shot met: it is out of the world until the damage is cleared.
    pub(super) fn break_thing(&mut self, on: &str, matter: Matter, at: Vec3) {
        if self.smash(on) {
            self.harm.list.push(Harmed { on: on.into(), kind: Kind::Broken, matter, at, out: Vec3::Y, size: 0.0, seed: self.harm.shots });
        }
    }

    fn smash(&mut self, on: &str) -> bool {
        if self.harm.broken.contains_key(on) {
            return false;
        }
        let Some(t) = self.things.iter().find(|t| t.name == on) else { return false };
        let body = &mut self.physics.bodies[t.body];
        let was = *body.position();
        body.set_translation(was.translation - Vec3::Y * 1000.0, false);
        body.set_enabled(false);
        self.harm.broken.insert(on.into(), was);
        true
    }

    fn unsmash(&mut self) {
        for (on, was) in std::mem::take(&mut self.harm.broken) {
            if let Some(t) = self.things.iter().find(|t| t.name == on) {
                let body = &mut self.physics.bodies[t.body];
                body.set_enabled(true);
                body.set_position(was, true);
                body.set_linvel(Vec3::ZERO, false);
                body.set_angvel(Vec3::ZERO, false);
            }
        }
    }

    pub(super) fn mark_at(&mut self, hit: &Struck, power: f32) {
        let size = 0.012 + 0.008 * power.min(3.0);
        let fixed = self.things.iter().find(|t| t.name == hit.name).is_none_or(|t| self.physics.bodies.get(t.body).is_some_and(|b| b.is_fixed()));
        // what is drawn may stand proud of what is solid: it is the first of it the round met, which
        // lies as it is drawn. Ground is under its grass, so there it is looked for from above.
        let earth = hit.matter == Matter::Earth;
        let (at, face) = if fixed { self.seen_at(hit.at, if earth { hit.normal } else { -hit.way }) } else { (hit.at, None) };
        let out = face.filter(|_| !earth).map_or(hit.normal, |n| if n.dot(hit.way) > 0.0 { -n } else { n });
        self.harm(&hit.name, Kind::Mark, hit.matter, at, out, size);
    }

    /// Where a shot's line meets what is drawn of a mesh at `model`, near the point it struck.
    pub(super) fn drawn_meets(&self, mesh: usize, model: Mat4, hit: &Struck) -> Option<(Vec3, Vec3)> {
        if model.determinant().abs() < 1e-12 {
            return None;
        }
        let into = model.inverse();
        let from = hit.at - hit.way * 0.3;
        // (as far along it as in the world: the way is not made a unit again)
        let ray = Ray::new(into.transform_point3(from), into.transform_vector3(hit.way));
        let vertices = &self.meshes[mesh].vertices;
        let mut best = None;
        let mut near = 0.6;
        for f in self.meshes[mesh].indices.chunks_exact(3) {
            let [a, b, c] = [f[0], f[1], f[2]].map(|i| Vec3::from_array(vertices[i as usize].pos));
            if let Some(t) = Triangle::new(a, b, c).cast_local_ray(&ray, near, false) {
                near = t;
                let normal = model.transform_vector3((b - a).cross(c - a)).normalize_or(-hit.way);
                best = Some((from + hit.way * t, if normal.dot(hit.way) > 0.0 { -normal } else { normal }));
            }
        }
        best
    }

    /// A hole where a shot met something that can have one; false for what cannot.
    pub(super) fn tear_at(&mut self, hit: &Struck, power: f32) -> bool {
        if !self.harm.tearable.contains_key(&hit.name) {
            return false;
        }
        let Some(i) = self.things.iter().position(|t| t.name == hit.name) else { return false };
        let model = crate::render::model_of(self, i);
        let (at, out) = self.drawn_meets(self.things[i].mesh, model, hit).unwrap_or((hit.at, hit.normal));
        let size = 0.02 + 0.02 * power.min(3.0);
        self.unpatch(at, size);
        self.harm(&hit.name, Kind::Hole, Matter::Wood, at, out, size);
        self.recut(&hit.name);
        true
    }

    /// Crack or break the pane a shot met: true when it broke. The first round cracks it and the
    /// next breaks it, unless it comes with a power of 2.8 or more. Something solid that is not
    /// drawn as a pane here, as the frame round one, is marked.
    pub(super) fn pane_at(&mut self, hit: &Struck, power: f32) -> bool {
        // a thing that is a pane, or the copy of a batch of panes that the line goes through
        let thing = self.things.iter().position(|t| t.name == hit.name && t.look == Look::Glass);
        let met = match thing {
            Some(i) => self.drawn_meets(self.things[i].mesh, crate::render::model_of(self, i), hit).map(|m| (hit.name.clone(), m)),
            None => {
                let copies = self.batches.iter().filter(|b| b.look == Look::Glass).flat_map(|b| {
                    let mesh = b.levels.first().map(|l| l.0);
                    b.instances.iter().enumerate().filter_map(move |(n, &m)| Some((b.name.as_str(), n, mesh?, m)))
                });
                let own = |t: &&Thing| t.name.starts_with("torn:") && t.look == Look::Glass;
                let torn = self.things.iter().enumerate().filter(|(_, t)| own(t));
                torn.map(|(i, t)| (t.name.clone(), t.mesh, crate::render::model_of(self, i)))
                    .chain(copies.map(|(name, n, mesh, m)| (format!("torn:{name}:{n}"), mesh, m)))
                    .find_map(|(name, mesh, model)| self.drawn_meets(mesh, model, hit).map(|m| (name, m)))
            }
        };
        let Some((on, (at, out))) = met else {
            self.mark_at(&Struck { matter: Matter::Wood, ..hit.clone() }, power);
            return false;
        };
        let cracked = self.harm.list.iter().zip(self.harm_placed()).any(|(h, (p, _))| h.kind == Kind::Crack && h.on == on && p.distance(at) < 0.5);
        if !cracked && power < 2.8 {
            self.own_thing(&on);
            self.harm(&on, Kind::Crack, Matter::Glass, at, out, 0.22);
            return false;
        }
        self.own_thing(&on);
        // the cracks there go with the glass
        let size = 0.3 + 0.06 * power.min(3.0);
        let gone: Vec<bool> = self.harm.list.iter().zip(self.harm_placed()).map(|(h, (p, _))| h.kind == Kind::Crack && h.on == on && p.distance(at) < size).collect();
        let mut gone = gone.into_iter();
        self.harm.list.retain(|_| !gone.next().unwrap_or(false));
        self.harm(&on, Kind::Hole, Matter::Glass, at, out, size);
        self.recut(&on);
        true
    }

    /// Take the patches off round a point: it has been struck again.
    fn unpatch(&mut self, at: Vec3, within: f32) {
        let off: Vec<bool> = self.harm.list.iter().zip(self.harm_placed()).map(|(h, (p, _))| h.kind == Kind::Patch && p.distance(at) < within + h.size).collect();
        let mut off = off.into_iter();
        self.harm.list.retain(|_| !off.next().unwrap_or(false));
    }

    /// Make the thing `torn:batch:copy` that stands for one copy of a batch, if it is not there yet:
    /// it takes the copy's place, and can then be cut.
    fn own_thing(&mut self, on: &str) {
        let Some(rest) = on.strip_prefix("torn:") else { return };
        if self.things.iter().any(|t| t.name == on) {
            return;
        }
        let Some((name, n)) = rest.rsplit_once(':').and_then(|(name, n)| Some((name, n.parse::<usize>().ok()?))) else { return };
        let Some(batch) = self.batches.iter().position(|b| b.name == name) else { return };
        let (Some(&(mesh, _)), Some(&at)) = (self.batches[batch].levels.first(), self.batches[batch].instances.get(n)) else { return };
        let look = self.batches[batch].look;
        self.add_static(on, mesh, at, None);
        if let Some(thing) = self.things.last_mut() {
            thing.look = look;
        }
        self.set_instance(batch, n, Mat4::ZERO);
    }

    /// Cut the mesh of the thing `on` anew from the whole one, with the holes the list has for it.
    fn recut(&mut self, on: &str) {
        self.own_thing(on);
        let Some(i) = self.things.iter().position(|t| t.name == on) else { return };
        let (whole, cut) = match self.harm.cut.get(on) {
            Some(&both) => both,
            None => {
                let whole = self.things[i].mesh;
                let m = &self.meshes[whole];
                let copy = Mesh::new(m.vertices.clone(), m.indices.clone(), m.material);
                let copy = self.add_mesh(copy);
                self.harm.cut.insert(on.into(), (whole, copy));
                (whole, copy)
            }
        };
        self.things[i].mesh = cut;
        let model = crate::render::model_of(self, i);
        let scale = model.x_axis.truncate().length().max(1e-4);
        let grain = self.harm.tearable.get(on).copied().unwrap_or(Vec3::Y);
        let cuts: Vec<Cut> = self
            .harm
            .list
            .iter()
            .filter(|h| h.kind == Kind::Hole && h.on == on)
            .map(|h| {
                let wood = h.matter != Matter::Glass;
                let flat = (grain - h.out * grain.dot(h.out)).normalize_or(h.out.any_orthonormal_vector());
                // glass breaks any way round
                let along = if wood { flat } else { Quat::from_axis_angle(h.out, h.seed as f32 * 2.4) * flat };
                let long = if wood { 1.9 } else { 1.0 };
                Cut { at: h.at, out: h.out, along, across: h.out.cross(along), r: h.size / scale, long, seed: h.seed, wood }
            })
            .collect();
        let mesh = torn(&self.meshes[whole], &cuts);
        self.set_mesh(cut, mesh);
    }

    /// Put the marks, cracks and patches where what they are on now is.
    pub(super) fn draw_harm(&mut self) {
        if let Some((frame, at)) = self.harm.flash
            && self.frame >= frame + 4
        {
            self.lamps.retain(|l| l.at != at);
            self.harm.flash = None;
        }
        let drawn = |b: &Batch| b.name.starts_with("shot_mark_") || b.name.starts_with("shot_patch_") || b.name == "shot_cracks";
        if self.harm.list.is_empty() && !self.batches.iter().any(|b| drawn(b) && !b.instances.is_empty()) {
            return;
        }
        let placed = self.harm_placed();
        let mut wanted: BTreeMap<String, (Kind, Matter, Vec<Mat4>)> = BTreeMap::new();
        let mut frames = HashMap::new();
        for (harm, (at, out)) in self.harm.list.iter().zip(placed) {
            if matches!(harm.kind, Kind::Hole | Kind::Broken) {
                continue;
            }
            let (turn, scale) = if harm.kind == Kind::Patch {
                // boards along the grain
                let frame: Mat4 = *frames.entry(harm.on.clone()).or_insert_with(|| self.frame_of(&harm.on));
                let grain = self.harm.tearable.get(&harm.on).copied().unwrap_or(Vec3::Y);
                let grain = frame.transform_vector3(grain);
                let along = (grain - out * grain.dot(out)).normalize_or(out.any_orthonormal_vector());
                let turn = Quat::from_mat3(&rapier3d::glamx::Mat3::from_cols(out.cross(along), out, along));
                let long = if harm.matter == Matter::Stone { 1.0 } else { 1.7 };
                (turn, Vec3::new(harm.size, 1.0, harm.size * long))
            } else {
                let spin = Quat::from_rotation_y(harm.seed as f32 * 2.4);
                (Quat::from_rotation_arc(Vec3::Y, out) * spin, Vec3::splat(harm.size))
            };
            let lift = if harm.kind == Kind::Patch { 0.006 } else { 0.0025 };
            let entry = wanted.entry(batch_of(harm.kind, harm.matter)).or_insert((harm.kind, harm.matter, Vec::new()));
            entry.2.push(Mat4::from_scale_rotation_translation(scale, turn, at + out * lift));
        }
        for (name, &(kind, matter, _)) in &wanted {
            if !self.batches.iter().any(|b| &b.name == name) {
                let mesh = self.add_mesh(shape_of(kind, matter));
                self.add_batch(Batch { name: name.clone(), levels: vec![(mesh, 60.0)], instances: Vec::new(), look: Look::Plain, shadows: false });
            }
        }
        let empty = |b: &Batch| (drawn(b) && !wanted.contains_key(&b.name) && !b.instances.is_empty()).then(|| b.name.clone());
        let none: Vec<String> = self.batches.iter().filter_map(empty).collect();
        for name in none {
            self.move_batch(&name, Vec::new());
        }
        for (name, (.., instances)) in wanted {
            if self.batches.iter().any(|b| b.name == name && b.instances != instances) {
                self.move_batch(&name, instances);
            }
        }
    }

    /// The nearest harm within `within` metres of `at` that has not been mended: where it is and what
    /// it is made of.
    pub fn damage_near(&self, at: Vec3, within: f32) -> Option<(Vec3, Matter)> {
        self.harm
            .list
            .iter()
            .zip(self.harm_placed())
            .filter(|(h, (p, _))| !matches!(h.kind, Kind::Patch | Kind::Broken) && p.distance(at) < within)
            .min_by(|a, b| a.1.0.distance(at).total_cmp(&b.1.0.distance(at)))
            .map(|(h, (p, _))| (p, h.matter))
    }

    /// Mend all within `within` metres of `at`: holes are closed and, with marks, patched over, and
    /// panes are whole again; marks on metal and in the ground are simply gone. Gives how many harms
    /// there were.
    pub fn mend(&mut self, at: Vec3, within: f32) -> usize {
        let near: Vec<bool> = self.harm.list.iter().zip(self.harm_placed()).map(|(h, (p, _))| !matches!(h.kind, Kind::Patch | Kind::Broken) && p.distance(at) < within).collect();
        let count = near.iter().filter(|&&n| n).count();
        if count == 0 {
            return 0;
        }
        let mut near = near.into_iter();
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.harm.list).into_iter().partition(|_| near.next().unwrap_or(false));
        self.harm.list = kept;
        let mut cut: Vec<&str> = gone.iter().filter(|h| h.kind == Kind::Hole).map(|h| h.on.as_str()).collect();
        cut.sort_unstable();
        cut.dedup();
        for on in cut {
            self.recut(on);
        }
        // holes first: a mark under a hole's patch needs none of its own
        let mut patches: Vec<Harmed> = Vec::new();
        for holes in [true, false] {
            for harm in gone.iter().filter(|h| (h.kind == Kind::Hole) == holes && !matches!(h.matter, Matter::Glass | Matter::Metal | Matter::Earth) && h.kind != Kind::Crack) {
                let size = harm.size * if holes { 1.9 } else { 2.2 };
                if !patches.iter().any(|p| p.on == harm.on && p.at.distance(harm.at) < p.size) {
                    patches.push(Harmed { kind: Kind::Patch, size, ..harm.clone() });
                }
            }
        }
        self.harm.list.extend(patches);
        count
    }

    /// All that shots have done, for a saved game.
    pub fn damage_text(&self) -> String {
        let three = |v: Vec3| format!("{},{},{}", v.x, v.y, v.z);
        let line = |h: &Harmed| {
            format!("{}|{}|{}|{}|{}|{}|{}", h.on, h.kind as u8, h.matter.name(), three(h.at), three(h.out), h.size, h.seed)
        };
        self.harm.list.iter().map(line).collect::<Vec<_>>().join(";")
    }

    /// Put back what `damage_text` gave, on a world built as the one it was taken from.
    pub fn restore_damage(&mut self, text: &str) {
        self.clear_damage();
        let three = |s: &str| {
            let v: Vec<f32> = s.split(',').filter_map(|n| n.parse().ok()).collect();
            (v.len() == 3).then(|| Vec3::new(v[0], v[1], v[2]))
        };
        for line in text.split(';') {
            let part: Vec<&str> = line.split('|').collect();
            let harm = (|| {
                let &[on, kind, matter, at, out, size, seed] = part.as_slice() else { return None };
                let kind = *Kind::ALL.get(kind.parse::<usize>().ok()?)?;
                Some(Harmed { on: on.into(), kind, matter: Matter::named(matter)?, at: three(at)?, out: three(out)?, size: size.parse().ok()?, seed: seed.parse().ok()? })
            })();
            if let Some(harm) = harm {
                self.harm.shots = self.harm.shots.max(harm.seed);
                self.own_thing(&harm.on);
                if harm.kind == Kind::Broken {
                    self.smash(&harm.on);
                }
                self.harm.list.push(harm);
            }
        }
        let mut cut: Vec<String> = self.harm.list.iter().filter(|h| h.kind == Kind::Hole).map(|h| h.on.clone()).collect();
        cut.sort_unstable();
        cut.dedup();
        for on in cut {
            self.recut(&on);
        }
        self.draw_harm();
    }

    /// Everything whole again, as for a new game.
    pub fn clear_damage(&mut self) {
        let cut: Vec<String> = self.harm.list.iter().filter(|h| h.kind == Kind::Hole).map(|h| h.on.clone()).collect();
        self.harm.list.clear();
        self.harm.shots = 0;
        self.unsmash();
        for on in cut {
            self.recut(&on);
        }
        self.draw_harm();
    }

    /// The count of each thing shots have left: a script reads `marks`, `holes`, `cracks`, `patches`.
    pub(super) fn harm_count(&self, what: &str) -> Option<usize> {
        let kind = match what {
            "marks" => Kind::Mark,
            "holes" => Kind::Hole,
            "cracks" => Kind::Crack,
            "patches" => Kind::Patch,
            "broken" => Kind::Broken,
            _ => return None,
        };
        Some(self.harm.list.iter().filter(|h| h.kind == kind).count())
    }

    pub(super) fn harm_numbers(&self) -> impl Iterator<Item = [f32; 5]> + '_ {
        self.harm.list.iter().map(|h| [h.at.x, h.at.y, h.at.z, h.size, h.kind as u8 as f32])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_script;

    /// A door of one big board and a house window drawn in a batch.
    fn house() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(32, 2.0, |_, _| 0.0));
        let door = world.add_mesh(Mesh::cuboid(Vec3::new(0.5, 1.0, 0.03), [0.3, 0.2, 0.1]));
        let shape = ColliderBuilder::cuboid(0.5, 1.0, 0.03);
        world.add_hinged("door", door, Pose::from_translation(Vec3::new(0.0, 1.0, 4.0)), shape, 18.0, [-1.5, 1.5]);
        world.set_tearable("door", Vec3::Y);
        let pane = world.add_mesh(Mesh::cuboid(Vec3::new(0.4, 0.5, 0.004), [0.7, 0.85, 0.9]));
        let batch = Batch { name: "windows".into(), levels: vec![(pane, 60.0)], instances: vec![Mat4::from_translation(Vec3::new(3.0, 1.5, 4.0))], look: Look::Glass, shadows: false };
        world.add_batch(batch);
        world.add_solid("window", SharedShape::cuboid(0.45, 0.55, 0.05), Pose::from_translation(Vec3::new(3.0, 1.5, 4.0)));
        world.set_matter("window", Matter::Glass);
        world.add_box("far", Vec3::new(0.0, 1.0, 8.0), Vec3::new(9.0, 1.0, 0.1), [0.4; 3], false);
        let cup = world.add_mesh(Mesh::cuboid(Vec3::splat(0.1), [0.8; 3]));
        world.add_prop("cup", cup, Vec3::new(-3.0, 0.1, 4.0), ColliderBuilder::cuboid(0.1, 0.1, 0.1));
        world.set_matter("cup", Matter::Crockery);
        world.add_player(Vec3::ZERO, 0.0);
        world
    }

    #[test]
    fn nothing_of_a_hole_at_an_edge_hangs_in_the_air() {
        let board = Mesh::cuboid(Vec3::new(0.3, 0.3, 0.02), [0.5; 3]);
        let cut = Cut { at: Vec3::new(0.28, 0.0, 0.02), out: Vec3::Z, along: Vec3::Y, across: Vec3::X, r: 0.06, long: 1.6, seed: 7, wood: true };
        let holed = torn(&board, &[cut]);
        assert!(holed.indices.len() > board.indices.len() + 60, "walls and splinters where there is board");
        assert!(holed.indices.iter().all(|&i| holed.vertices[i as usize].pos[0] < 0.32), "and no more than a splinter beyond it");
    }

    #[test]
    fn a_door_is_holed_shot_through_saved_and_mended_and_a_window_cracks_then_breaks() {
        let mut world = house();
        let mut saved = String::new();
        world.on_step(move |w| {
            let from = Vec3::new(0.0, 1.5, 0.0);
            let shot = |w: &World, at: Vec3| w.shoot("player", from, at - from, 80.0).expect("something there");
            let door = Vec3::new(0.1, 1.5, 4.0);
            let window = Vec3::new(3.0, 1.5, 4.0);
            if w.frame == 40 {
                let hit = shot(w, door);
                w.report("first", f32::from(u8::from(hit.name == "door")));
                w.shot_lands(&hit, 2.0);
                let through = shot(w, door);
                w.report("through", f32::from(u8::from(through.name == "far")));
                let beside = shot(w, door + Vec3::X * 0.2);
                w.report("beside", f32::from(u8::from(beside.name == "door")));
            }
            if w.frame == 50 {
                let hit = shot(w, window);
                w.shot_lands(&hit, 1.0);
            }
            if w.frame == 60 {
                let hit = shot(w, window + Vec3::X * 0.05);
                w.shot_lands(&hit, 1.0);
                let through = shot(w, window);
                w.report("out", f32::from(u8::from(through.name == "far")));
            }
            if w.frame == 65 {
                let hit = shot(w, w.thing_pose("cup").map_or(Vec3::ZERO, |p| p.translation));
                w.shot_lands(&hit, 1.0);
            }
            if let Some(cup) = w.thing_pose("cup") {
                w.report("cup", cup.translation.y);
            }
            if w.frame == 70 {
                saved = w.damage_text();
                w.clear_damage();
            }
            if w.frame == 80 {
                w.restore_damage(&saved);
            }
            if w.frame == 90 {
                let near = w.damage_near(door, 0.5).is_some();
                w.report("near", f32::from(u8::from(near)));
                w.mend(door, 0.5);
                w.mend(window, 1.0);
                let shut = shot(w, door);
                w.report("shut", f32::from(u8::from(shut.name == "door")));
            }
            let cut = w.things.iter().find(|t| t.name == "door").map_or(0, |t| w.meshes[t.mesh].indices.len());
            w.report("faces", cut as f32 / 3.0);
        });
        let script = "wait 45\nexpect first 1\nexpect through 1\nexpect beside 1\nexpect holes 1\nexpect faces > 100\n\
                      wait 10\nexpect cracks 1\nexpect holes 1\n\
                      wait 10\nexpect cracks 0\nexpect holes 2\nexpect out 1\n\
                      wait 10\nexpect holes 0\nexpect faces 12\nexpect cup > 0\n\
                      wait 10\nexpect holes 2\nexpect faces > 100\nexpect cup < -500\n\
                      wait 10\nexpect near 1\nexpect holes 0\nexpect patches 1\nexpect shut 1\nexpect faces 12";
        assert_eq!(run_script(world, script), 0);
    }
}
