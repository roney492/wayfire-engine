//! Clothes and flesh that give. Where a hand, an arm, a chest, a seat or a bed lies against a character, the skin
//! there goes in ahead of it, as deep as that is in it, in a dent with a soft edge and a low rim, and it comes back
//! when it is let go. No cloth is worked out: what presses is told to the card as a few lines, each the underside of
//! something, and every vertex over one goes down to it (`shader.wgsl`). All of it is found by itself, from the
//! skins as they are drawn; `World::give` says how much, and `NAME.pressed` how deep, in metres.
//!
//! Clothes crease too, and no more cloth is worked out for that than for a dent: the shader has folds where a
//! joint is bent, which it tells by how the bones of a vertex part, and rings round a dent. Who has bones told as
//! giving has them: so everybody with hands who is near enough is told, pressed or not.

use std::cell::OnceCell;
use std::collections::BTreeMap;

use rapier3d::glamx::{Mat4, Vec3};
use rapier3d::parry::query::ClosestPoints;
use rapier3d::parry::query::details::closest_points_segment_segment;
use rapier3d::parry::shape::Segment;
use rapier3d::prelude::{Collider, ColliderHandle, Pose, QueryFilter};

use crate::body::{Kind, Part, bent, capsule};
use crate::render::model_of;
use crate::world::Pulled;
use crate::{Mesh, World};

/// As deep as a dent goes, in metres: what is deeper in shows through.
const DEEP: f32 = 0.035;
/// And how it goes there, as `shader.wgsl` has it: metres over which it begins, how far out a rim stands round it, and
/// how far in what lies behind the skin goes along.
const BLEND: f32 = 0.006;
const RIM: f32 = 0.012;
const UNDER: f32 = 0.045;
/// Metres from the camera past which nobody could see one.
const NEAR: f32 = 8.0;
/// How many things press on one body at once: the deepest of them.
const MOST: usize = 36;
/// How many points of a part are looked at, and of a piece of a finger.
const ASKED: usize = 160;
const FEW: usize = 64;
/// Capsules this much further apart than they are thick may still touch: a skin stands out of its own.
const MARGIN: f32 = 0.04;
/// Every so many steps it is all found anew; in between, a dent goes with the bone it is on.
const EVERY: u64 = 2;
/// And what does not move of itself, every so many.
const SOLIDS: u64 = 4;
/// How much of a dent that is no longer pressed is left by the next time.
const LEFT: f32 = 0.78;
/// The radius of the edge a dent has round what is flat; and the least and the most, round a finger and a belly.
const EDGE: f32 = 0.03;
const EDGES: [f32; 2] = [0.018, 0.09];
/// No bones.
const NONE: [f32; 2] = [-1.0; 2];

/// The underside of what presses: a line along the middle of it, the way it presses, half of how wide it is before
/// it curves away and how round it does, how deep the skin is pushed, and which bones it leaves alone: its
/// own, on whoever presses on themselves, and those of a limb that it is under.
#[derive(Clone, Copy)]
pub(crate) struct Press {
    /// Which thing or solid it is of, and which part.
    by: (usize, usize),
    ends: [Vec3; 2],
    into: Vec3,
    wide: f32,
    edge: f32,
    depth: f32,
    own: [f32; 4],
    /// The bone that carries the dent once it is let go, and where it is on that.
    on: usize,
    kept: [Vec3; 3],
}

/// One thing, what presses on it, and which of its bones carry what gives.
type Told = (usize, Vec<[[f32; 4]; 4]>, Vec<f32>);

/// Who is pressed, and by what.
#[derive(Default)]
pub(crate) struct Yields {
    of: Vec<(usize, String, Vec<Press>)>,
    /// What is looked at of each mesh.
    sampled: BTreeMap<usize, Sampled>,
    /// As the card takes them, by the thing: also for what is worn over the skin.
    told: Vec<Told>,
    /// Milliseconds a step this takes, of late: `soft_ms` in a script.
    pub took: f32,
}

impl Yields {
    pub fn told(&self, thing: usize) -> (&[[[f32; 4]; 4]], &[f32]) {
        self.told.iter().find(|t| t.0 == thing).map_or((&[], &[]), |t| (&t.1, &t.2))
    }

    pub fn numbers(&self) -> impl Iterator<Item = &[f32; 4]> {
        self.told.iter().flat_map(|t| t.1.iter().flatten())
    }

    /// How deep it is pressed where that is deepest: `DEEP` and no more.
    pub fn deepest(&self, thing: usize) -> f32 {
        self.of.iter().filter(|o| o.0 == thing).flat_map(|o| &o.2).map(|p| p.depth).fold(0.0, f32::max)
    }
}

/// How much a part gives, against another that does: not hands, faces and feet, nor forearms, whose sleeves would go
/// into the wrist.
fn gives(part: &Part) -> f32 {
    match part.kind {
        Kind::Hand | Kind::Head | Kind::Forearm => 0.0,
        Kind::Other if ["foot", "toe", "paw", "neck"].iter().any(|n| part.name.to_lowercase().contains(n)) => 0.0,
        Kind::Other => 1.0,
    }
}

/// Where what presses on a skin has a place `at` on it: `shader.wgsl`'s `given`, but for which way it faces. For
/// checking what shows through.
fn given(mut at: Vec3, pull: &Pulled, presses: &[[[f32; 4]; 4]], gives: &[f32]) -> Vec3 {
    let share = |of: &dyn Fn(usize) -> f32| pull.bones.iter().zip(&pull.weights).map(|(&b, w)| of(b as usize) * w).sum::<f32>();
    let gives = share(&|b| gives.get(b).copied().unwrap_or(0.0));
    let smooth = |x: f32| x.clamp(0.0, 1.0).powi(2) * (3.0 - 2.0 * x.clamp(0.0, 1.0));
    let (mut rise, mut most, mut dented) = (Vec3::ZERO, 0.0, 0.0f32);
    for &[a, b, into, own] in presses {
        let (wide, bend, depth) = (a[3], b[3], into[3]);
        let [a, b, into] = [a, b, into].map(|v| Vec3::new(v[0], v[1], v[2]));
        let off = off_line(at, Segment::new(a, b));
        let aside = ((off - into * off.dot(into)).length() - wide).max(0.0);
        let over = -off.dot(into) - aside * aside * bend;
        if gives <= 0.0 || !(-0.06..=depth + UNDER).contains(&over) {
            continue;
        }
        let beside = 1.0 - smooth((aside - 0.5 / bend - 0.01) / 0.02);
        let much = gives * beside * (1.0 - smooth((over - depth) / UNDER)) * (1.0 - share(&|b| if (own[0]..=own[1]).contains(&(b as f32)) || (own[2]..=own[3]).contains(&(b as f32)) { 1.0 } else { 0.0 }));
        let soft = ((over + BLEND) / (2.0 * BLEND)).clamp(0.0, 1.0);
        let out_by = (-over).max(0.0) / RIM;
        let rim = 0.2 * depth.min(0.02) * (1.0 - out_by).exp() * out_by * much;
        if rim > most {
            (rise, most) = (into, rim);
        }
        dented = dented.max(soft);
        at += into * if over > BLEND { over } else { soft * soft * BLEND } * much;
    }
    at - rise * most * (1.0 - dented)
}

/// A vertex at rest, the way it faces, and what pulls it.
type Sample = (Vec3, Vec3, Pulled);

/// Some vertices of each part of a mesh, side by side: picked out of all of it each time, most of the time goes on
/// waiting for them.
struct Sampled {
    /// Which make of the mesh this is of.
    of: (u32, usize),
    parts: Vec<Vec<Sample>>,
    /// The hands in pieces, `joined` to the part each is of: the palm, and each finger in two.
    fingers: Vec<(Part, Vec<Sample>)>,
}

impl Sampled {
    fn new(mesh: &Mesh) -> Sampled {
        let some = |all: &[u32], most: usize| -> Vec<Sample> {
            let of = |&i: &u32| (Vec3::from_array(mesh.vertices[i as usize].pos), Vec3::from_array(mesh.vertices[i as usize].normal), mesh.pulled[i as usize]);
            all.iter().step_by(all.len().div_ceil(most).max(1)).map(of).collect()
        };
        let mut fingers = Vec::new();
        for (k, hand) in mesh.parts.iter().enumerate().filter(|p| p.1.kind == Kind::Hand) {
            let mut pieces: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
            for &i in &hand.vertices {
                let pull = &mesh.pulled[i as usize];
                let bone = (0..4).fold(0, |best, k| if pull.weights[k] > pull.weights[best] { k } else { best });
                // the last two of the bones from the hand down to that one, which is the first or the second of a finger
                let chain: Vec<usize> = std::iter::successors(Some(pull.bones[bone] as usize), |&b| mesh.skeleton[b].0.filter(|_| b != hand.bone)).collect();
                pieces.entry(chain[chain.len().saturating_sub(3)]).or_default().push(i);
            }
            for (bone, vertices) in pieces.into_iter().filter(|p| p.1.len() >= 6) {
                let points: Vec<Vec3> = vertices.iter().map(|&i| Vec3::from_array(mesh.vertices[i as usize].pos)).collect();
                let (a, b, radius) = capsule(&points);
                let few = some(&vertices, FEW);
                fingers.push((Part { bone, name: hand.name.clone(), kind: Kind::Hand, joined: Some(k), a, b, radius, vertices }, few));
            }
        }
        Sampled { of: Sampled::make(mesh), parts: mesh.parts.iter().map(|p| some(&p.vertices, ASKED)).collect(), fingers }
    }

    fn make(mesh: &Mesh) -> (u32, usize) {
        (mesh.made, mesh.vertices.len())
    }
}

/// A place on a skin, and the way it faces there.
type Point = (Vec3, Vec3);

/// A character as it is drawn now.
struct Drawn<'a> {
    thing: usize,
    mesh: &'a Mesh,
    sampled: &'a Sampled,
    model: Mat4,
    bones: &'a [Mat4],
    /// Each part's capsule, in the world, and how much it gives.
    parts: Vec<(Segment, f32, f32)>,
    /// Some of the skin of each, once it was asked for.
    skins: Vec<OnceCell<Vec<Point>>>,
}

/// What may press: a part or a piece of one, its capsule and its skin.
struct Presser<'a> {
    by: (usize, usize),
    axis: Segment,
    radius: f32,
    firm: f32,
    skin: &'a [Point],
    own: [f32; 2],
}

impl Drawn<'_> {
    fn skin(&self, part: usize) -> &[Point] {
        self.skins[part].get_or_init(|| self.posed(&self.sampled.parts[part]))
    }

    /// These as they are drawn.
    fn posed(&self, all: &[Sample]) -> Vec<Point> {
        let of = |(at, normal, pull): &Sample| {
            let by = pull.bones.iter().zip(&pull.weights).filter(|w| *w.1 > 0.0).fold(Mat4::ZERO, |by, (&bone, &weight)| by + self.bones[bone as usize] * weight);
            (self.model.transform_point3(by.transform_point3(*at)), self.model.transform_vector3(by.transform_vector3(*normal)))
        };
        all.iter().map(of).collect()
    }

    fn capsule(&self, part: &Part) -> (Segment, f32) {
        let held = self.model * self.bones[part.bone];
        (Segment::new(held.transform_point3(part.a), held.transform_point3(part.b)), part.radius * held.determinant().abs().cbrt())
    }

    /// A dent where the bone that has it is now.
    fn carry(&self, press: &mut Press) {
        let held = self.model * self.bones[press.on];
        press.ends = [0, 1].map(|k| held.transform_point3(press.kept[k]));
        press.into = held.transform_vector3(press.kept[2]).normalize_or(press.into);
    }

    /// And it is that bone's to carry from here.
    fn keep(&self, press: &mut Press) {
        let back = (self.model * self.bones[press.on]).inverse();
        press.kept = [back.transform_point3(press.ends[0]), back.transform_point3(press.ends[1]), back.transform_vector3(press.into)];
    }

    /// The bones of a part and all that hangs on it, which come after one another: the first and the last.
    fn hangs(&self, part: usize) -> [f32; 2] {
        let top = self.mesh.parts[part].bone;
        let under = |b: usize| std::iter::successors(Some(b), |&b| self.mesh.skeleton[b].0).any(|b| b == top);
        [top as f32, (top..self.mesh.skeleton.len()).take_while(|&b| under(b)).last().unwrap_or(top) as f32]
    }

    /// Whether it is somebody, who has clothes to fold: they have hands.
    fn folds(&self) -> bool {
        self.mesh.parts.iter().any(|p| p.kind == Kind::Hand)
    }

    /// Whether two parts are one limb or lie next to one another: these do not press on each other.
    fn joined(&self, a: usize, b: usize) -> bool {
        let up = |i: usize| std::iter::successors(Some(i), |&k| self.mesh.parts[k].joined).take(4);
        up(a).any(|k| k == b) || up(b).any(|k| k == a)
    }
}

/// The way from the nearest place on a line to `p`.
fn off_line(p: Vec3, line: Segment) -> Vec3 {
    let (long, off) = (line.b - line.a, p - line.a);
    off - long * (off.dot(long) / long.length_squared().max(1e-8)).clamp(0.0, 1.0)
}

/// How far the skin `on` is past the underside of a press: as deep as the deepest of it but for one stray point is; or,
/// under what is as thin as a finger and may have no point of it there, as what is beside that says it is.
fn sunk<'a>(on: impl Iterator<Item = &'a Point>, [a, b]: [Vec3; 2], into: Vec3, wide: f32, edge: f32) -> f32 {
    let (mut most, mut sum, mut count) = ([f32::MIN; 2], 0.0, 0.0);
    for (p, normal) in on {
        let off = off_line(*p, Segment::new(a, b));
        let (over, faces) = (-off.dot(into), -normal.dot(into) / normal.length().max(1e-6));
        // (what faces the way it presses is the other side of them)
        if over.abs() > 0.08 || faces < 0.3 {
            continue;
        }
        let aside = ((off + into * over).length() - wide).max(0.0);
        let near = (1.0 - (aside / 0.03).powi(2)).max(0.0).powi(2);
        if edge < 0.035 && faces > 0.7 {
            (sum, count) = (sum + over * near, count + near);
        }
        let deep = over - aside * aside / (2.0 * edge);
        if deep > most[1] {
            most = if deep > most[0] { [deep, most[0]] } else { [most[0], deep] };
        }
    }
    if count > 0.5 { most[1].max(sum / count) } else { most[1] }
}

/// The underside of these points of something that lies along `along` from `from` and presses `into`: its two ends,
/// and half of how wide it is there, but for what is round about it.
fn underside(points: &[Point], from: Vec3, along: Vec3, into: Vec3, radius: f32) -> Option<([Vec3; 2], f32)> {
    let (long, across) = (along.length(), into.cross(along).normalize_or_zero());
    let way = along / long.max(1e-6);
    // the lowest of each half of it
    let [mut a, mut b] = [f32::MIN; 2];
    for off in points.iter().map(|p| p.0 - from) {
        let half = if off.dot(way) > long * 0.5 { &mut b } else { &mut a };
        *half = half.max(off.dot(into));
    }
    let (a, b) = if a == f32::MIN { (b, b) } else if b == f32::MIN { (a, a) } else { (a, b) };
    if a == f32::MIN {
        return None;
    }
    let deep = a.max(b);
    let (mut least, mut most) = (f32::MAX, f32::MIN);
    for off in points.iter().map(|p| p.0 - from).filter(|off| off.dot(into) > deep - 0.015) {
        (least, most) = (least.min(off.dot(across)), most.max(off.dot(across)));
    }
    let middle = from + across * (least + most) * 0.5;
    Some(([middle + into * a, middle + along + into * b], ((most - least) * 0.5 - 0.6 * (2.0 * radius * 0.015).sqrt()).max(0.004)))
}


impl Drawn<'_> {
    /// The skin near something so thick along `axis`, and of which part each point is: not of those next to part `of`,
    /// when it is their own.
    fn near(&self, axis: Segment, radius: f32, of: Option<usize>) -> Vec<(Point, usize)> {
        let mut found = Vec::new();
        for (t, &(along, thick, soft)) in self.parts.iter().enumerate() {
            let apart = || matches!(closest_points_segment_segment(&Pose::IDENTITY, &axis, &along, radius + thick + MARGIN), ClosestPoints::Disjoint);
            if soft > 0.0 && !of.is_some_and(|k| self.joined(k, t)) && !apart() {
                found.extend(self.skin(t).iter().filter(|p| off_line(p.0, axis).length_squared() < (radius + 0.08).powi(2)).map(|&p| (p, t)));
            }
        }
        found
    }

    /// What `it` does to that much of the skin, if it is in it.
    fn pressed(&self, near: &[(Point, usize)], it: &Presser, give: f32) -> Option<Press> {
        let long = it.axis.b - it.axis.a;
        // the way the skin faces that is furthest in it, and the part that has the nearest of that
        let (mut faces, mut all, mut most) = (Vec3::ZERO, 0.0, (0.0, 0));
        for &((p, normal), t) in near {
            let share = (1.0 - off_line(p, it.axis).length() / (it.radius + 0.03)).max(0.0).powi(2);
            faces += normal.normalize_or_zero() * share;
            all += share;
            if share > most.0 {
                most = (share, t);
            }
        }
        // (between two sides of them it presses neither way)
        let into = (-faces).try_normalize().filter(|_| faces.length() > 0.3 * all)?;
        let way = long.normalize_or_zero();
        // (one that points at them presses with its end; and none is as round there as a capsule)
        let flat = into - way * into.dot(way);
        let (into, long, from) = if flat.length_squared() > 0.25 { (flat.normalize(), long + way * it.radius, it.axis.a - way * it.radius * 0.5) } else { (into, into.any_orthonormal_vector() * 0.01, if way.dot(into) > 0.0 { it.axis.b } else { it.axis.a }) };
        let (ends, wide) = underside(it.skin, from, long, into, it.radius)?;
        let edge = (it.radius + 0.012).clamp(EDGES[0], EDGES[1]);
        // (what is behind it, as their arm over a hand on their side, is not what it presses on)
        let middle = (it.axis.a + it.axis.b) * 0.5;
        let ahead: Vec<bool> = self.parts.iter().map(|part| off_line(middle, part.0).dot(into) < 0.0).collect();
        let deep = sunk(near.iter().filter(|p| ahead[p.1]).map(|p| &p.0), ends, into, wide, edge);
        if deep <= 0.0 {
            return None;
        }
        let on = self.mesh.parts[most.1].bone;
        let mut last = usize::MAX;
        let over = near.iter().filter(|p| std::mem::replace(&mut last, p.1) != p.1 && !ahead[p.1]).map(|p| self.hangs(p.1)).find(|h| !(h[0]..=h[1]).contains(&(on as f32))).unwrap_or(NONE);
        // two that are both soft each give their share of it
        let soft = self.parts[most.1].2;
        let depth = (deep * soft / (soft + it.firm) * give).min(DEEP);
        Some(Press { by: it.by, ends: ends.map(|p| p - into * (deep - depth)), into, wide, edge, depth, own: [it.own[0], it.own[1], over[0], over[1]], on, kept: [Vec3::ZERO; 3] })
    }
}

impl World {
    /// All of a skin as it is drawn, with what presses on it.
    pub(crate) fn dented(&self, thing: usize) -> Vec<Vec3> {
        let (mesh, model) = (&self.meshes[self.things[thing].mesh], model_of(self, thing));
        let (presses, gives) = self.yields.told(thing);
        let at = bent(mesh, 0..mesh.vertices.len() as u32, Mat4::IDENTITY, &self.things[thing].bones);
        at.into_iter().zip(&mesh.pulled).map(|(p, pull)| model.transform_point3(given(p, pull, presses, gives))).collect()
    }

    /// Find what presses on everybody near enough to be seen to give.
    pub(crate) fn press_soft(&mut self) {
        let began = std::time::Instant::now();
        let mut was = std::mem::take(&mut self.yields);
        let mut now = Yields { sampled: std::mem::take(&mut was.sampled), ..Yields::default() };
        let eye = self.camera().0;
        let near: Vec<usize> = if self.give > 0.0 { (0..self.things.len()).filter(|&i| self.near_enough(i, eye)).collect() } else { Vec::new() };
        for &i in &near {
            let mesh = &self.meshes[self.things[i].mesh];
            let sampled = now.sampled.entry(self.things[i].mesh).or_insert_with(|| Sampled::new(mesh));
            if sampled.of != Sampled::make(mesh) {
                *sampled = Sampled::new(mesh);
            }
        }
        let drawn: Vec<Drawn> = near.iter().map(|&i| self.drawn(i, &now.sampled[&self.things[i].mesh])).collect();
        if !self.frame.is_multiple_of(EVERY) {
            for body in &drawn {
                let name = &self.things[body.thing].name;
                let Some(k) = was.of.iter().position(|o| &o.1 == name) else {
                    if body.folds() {
                        self.tell_yields(body, &[], &mut now.told);
                    }
                    continue;
                };
                let (_, name, mut presses) = was.of.swap_remove(k);
                presses.iter_mut().for_each(|p| body.carry(p));
                self.tell_yields(body, &presses, &mut now.told);
                now.of.push((body.thing, name, presses));
            }
        } else {
            for body in &drawn {
                let name = &self.things[body.thing].name;
                let before = was.of.iter().position(|o| &o.1 == name).map_or(Vec::new(), |i| was.of.swap_remove(i).2);
                let presses = self.pressing(body, &drawn, before);
                if !presses.is_empty() || body.folds() {
                    self.tell_yields(body, &presses, &mut now.told);
                }
                if !presses.is_empty() {
                    now.of.push((body.thing, name.clone(), presses));
                }
            }
        }
        now.took = was.took + (began.elapsed().as_secs_f32() * 1e3 - was.took) / 60.0;
        self.yields = now;
    }

    /// Whether this is somebody with bones who could be seen to give.
    fn near_enough(&self, i: usize, eye: Vec3) -> bool {
        let thing = &self.things[i];
        let mesh = self.meshes.head(thing.mesh);
        if mesh.parts.is_empty() || thing.bones.len() < mesh.skeleton.len() || thing.hidden || self.hides(i) {
            return false;
        }
        let first = model_of(self, i) * thing.bones[mesh.parts[0].bone];
        // (hidden, by a size of nothing)
        first.transform_point3(mesh.parts[0].a).distance_squared(eye) < NEAR * NEAR && first.determinant().abs() > 1e-6
    }

    fn drawn<'a>(&'a self, i: usize, sampled: &'a Sampled) -> Drawn<'a> {
        let (thing, mesh) = (&self.things[i], &self.meshes[self.things[i].mesh]);
        let mut body = Drawn { thing: i, mesh, sampled, model: model_of(self, i), bones: &thing.bones, parts: Vec::new(), skins: vec![OnceCell::new(); mesh.parts.len()] };
        body.parts = mesh.parts.iter().map(|part| (body.capsule(part), gives(part))).map(|((axis, radius), gives)| (axis, radius, gives)).collect();
        body
    }

    /// All that presses on one body, with what is left of what did.
    fn pressing(&self, body: &Drawn, all: &[Drawn], before: Vec<Press>) -> Vec<Press> {
        let mut found: Vec<Press> = Vec::new();
        for other in all {
            let itself = other.thing == body.thing;
            // (nobody reaches further)
            if other.parts[0].0.a.distance_squared(body.parts[0].0.a) > 4.0 {
                continue;
            }
            for (k, part) in other.mesh.parts.iter().enumerate() {
                if itself && !matches!(part.kind, Kind::Hand | Kind::Forearm) {
                    continue;
                }
                let ((axis, radius, firm), own) = (other.parts[k], if itself { other.hangs(k) } else { NONE });
                let near = body.near(axis, radius, itself.then_some(k));
                if near.is_empty() {
                    continue;
                }
                let pieces = other.sampled.fingers.iter().enumerate().filter(|p| p.1.0.joined == Some(k));
                let mut whole = true;
                for (n, (piece, few)) in pieces {
                    whole = false;
                    let (axis, radius) = other.capsule(piece);
                    found.extend(body.pressed(&near, &Presser { by: (other.thing, 1000 + n), axis, radius, firm, skin: &other.posed(few), own }, self.give));
                }
                if whole {
                    found.extend(body.pressed(&near, &Presser { by: (other.thing, k), axis, radius, firm, skin: other.skin(k), own }, self.give));
                }
            }
        }
        let solids = self.frame.is_multiple_of(SOLIDS);
        if solids {
            self.solids_press(body, &mut found);
        }
        for mut old in before {
            let was = old.ends[0];
            body.carry(&mut old);
            if let Some(press) = found.iter_mut().find(|f| f.by == old.by) {
                // it follows a little late, and what is lifted off it more so, as what is soft does
                let share = if press.depth > old.depth { 0.7 } else { 0.4 };
                press.ends = [0, 1].map(|k| old.ends[k].lerp(press.ends[k], share));
                press.into = old.into.lerp(press.into, share).normalize_or(press.into);
                press.wide = old.wide + (press.wide - old.wide) * share;
                press.depth = old.depth + (press.depth - old.depth) * share;
            } else if !solids && old.by.0 >= self.things.len() {
                found.push(old);
            } else if old.depth * LEFT > 0.0008 && old.ends[0].distance_squared(was) < 0.04 {
                // let go, it comes back; and whoever is put somewhere else has none of it
                old.ends = old.ends.map(|p| p - old.into * old.depth * (1.0 - LEFT));
                old.depth *= LEFT;
                found.push(old);
            }
        }
        found.iter_mut().for_each(|p| body.keep(p));
        found.sort_by(|a, b| b.depth.total_cmp(&a.depth));
        found.truncate(MOST);
        found
    }

    /// Seats, beds and walls on whoever is against them. (Not the ground: what lies in that shows on no side.)
    fn solids_press(&self, body: &Drawn, found: &mut Vec<Press>) {
        let other = |c: ColliderHandle, collider: &Collider| collider.is_enabled() && !collider.is_sensor() && collider.shape().as_heightfield().is_none() && !self.is_walker(c) && !self.in_hands(collider);
        let queries = self.physics.query_pipeline_with_filter(QueryFilter::default().predicate(&other));
        for (t, &(along, thick, _)) in body.parts.iter().enumerate().filter(|p| p.1.2 > 0.0) {
            let middle = (along.a + along.b) * 0.5;
            if queries.project_point(middle, thick + MARGIN + along.length() * 0.5, true).is_none() {
                continue;
            }
            let near = [along.a, middle, along.b].map(|p| {
                let (c, on) = queries.project_point(p, thick + MARGIN, true)?;
                let out = p - on.point;
                (!on.is_inside && out.length_squared() > 1e-6).then(|| (c, on.point, out.normalize()))
            });
            let Some(&(collider, at, into)) = near.iter().flatten().min_by(|a, b| a.1.distance_squared(along.a).total_cmp(&b.1.distance_squared(along.a))) else { continue };
            // as far along it as the same face goes
            let of: Vec<Vec3> = near.iter().flatten().filter(|n| n.0 == collider && n.2.dot(into) > 0.95).map(|n| n.1).collect();
            let ends = [at, *of.last().unwrap_or(&at)].map(|p| p + into * (at - p).dot(into));
            let deep = sunk(body.skin(t).iter(), ends, into, thick, EDGE);
            if deep > 0.0 {
                let depth = (deep * self.give).min(DEEP);
                let ends = ends.map(|p| p - into * (deep - depth));
                found.push(Press { by: (usize::MAX - t, 0), ends, into, wide: thick, edge: EDGE, depth, own: [-1.0; 4], on: body.mesh.parts[t].bone, kept: [Vec3::ZERO; 3] });
            }
        }
    }

    /// What the card is told of one, and of what they have on over it.
    fn tell_yields(&self, body: &Drawn, presses: &[Press], told: &mut Vec<Told>) {
        // each bone gives as the nearest part it hangs on does
        let of = |b: usize| std::iter::successors(Some(b), |&b| body.mesh.skeleton[b].0).find_map(|b| body.mesh.parts.iter().position(|p| p.bone == b));
        let gives: Vec<f32> = (0..body.mesh.skeleton.len()).map(|b| if of(b).is_none_or(|t| body.parts[t].2 > 0.0) { 1.0 } else { 0.0 }).collect();
        for (i, worn) in self.things.iter().enumerate() {
            let mesh = self.meshes.head(worn.mesh);
            let over = mesh.parts.is_empty() && !mesh.pulled.is_empty() && !worn.hidden && worn.bones.first().is_some_and(|b| b.abs_diff_eq(body.bones[0], 0.01));
            if i != body.thing && !over {
                continue;
            }
            let model = model_of(self, i);
            if !model.abs_diff_eq(body.model, 0.01) {
                continue;
            }
            let back = model.inverse();
            let size = back.determinant().abs().cbrt();
            let one = |p: &Press| {
                let [a, b] = p.ends.map(|p| back.transform_point3(p));
                let into = back.transform_vector3(p.into).normalize_or(Vec3::Y);
                [a.extend(p.wide * size).to_array(), b.extend(1.0 / (2.0 * p.edge * size)).to_array(), into.extend(p.depth * size).to_array(), p.own]
            };
            told.push((i, presses.iter().map(one).collect(), gives.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bone, Skin, Vertex};

    /// A post on one bone, `wide` in radius, from `low` to `high` up it.
    fn post(world: &mut World, bone: &str, wide: f32, [low, high]: [f32; 2]) -> Skin {
        let (mut vertices, mut indices) = (Vec::new(), Vec::new());
        const ROUND: u32 = 32;
        for (ring, k) in (0..=20).flat_map(|r| (0..ROUND).map(move |k| (r, k))) {
            let (sin, cos) = (k as f32 * std::f32::consts::TAU / ROUND as f32).sin_cos();
            let pos = [cos * wide, low + (high - low) * ring as f32 / 20.0, sin * wide];
            vertices.push(Vertex { pos, normal: [cos, 0.0, sin], color: [1.0; 3], uv: [0.0; 2] });
            if ring < 20 {
                let (a, b) = (ring * ROUND + k, ring * ROUND + (k + 1) % ROUND);
                indices.extend([a, a + ROUND, b, b, a + ROUND, b + ROUND]);
            }
        }
        let pulls = vec![([0; 4], [1.0, 0.0, 0.0, 0.0]); vertices.len()];
        Skin::new(world, vec![Bone { name: bone.into(), parent: None, rest: Vec3::Y * low }], Mesh::new(vertices, indices, None), pulls)
    }

    #[test]
    fn a_hand_dents_a_trunk_which_comes_back() {
        let mut world = World::new();
        world.camera.fixed = Some((Vec3::new(0.0, 1.0, 2.0), Vec3::ZERO));
        let (trunk, hand) = (post(&mut world, "Spine", 0.15, [0.0, 0.6]), post(&mut world, "Hand", 0.03, [0.2, 0.4]));
        world.add_static("anna", trunk.mesh, Mat4::IDENTITY, None);
        world.add_static("ben", hand.mesh, Mat4::IDENTITY, None);
        trunk.bend(&mut world, "anna", &[Mat4::IDENTITY]);
        let at = |world: &mut World, x: f32| {
            hand.bend(world, "ben", &[Mat4::from_translation(Vec3::X * x)]);
            (0..EVERY).for_each(|_| world.step(&Default::default()));
            (world.value("anna.pressed").expect("hers"), world.value("ben.pressed").expect("his"))
        };
        assert_eq!(at(&mut world, 0.25), (0.0, 0.0), "beside her");
        // one with hands has clothes to fold, and the card is told of their bones with nothing pressing
        let told = |name: &str| !world.yields.told(world.things.iter().position(|t| t.name == name).expect("there")).1.is_empty();
        assert!(told("ben") && !told("anna"));
        // 1.5 cm into her: she gives all of that, as far as the points looked at tell, and the hand none
        let (her, his) = at(&mut world, 0.165);
        assert!((0.006..0.017).contains(&her) && his == 0.0, "{her} {his}");
        // so none of it shows through, though the two are in one another
        let [deep, shows] = ["ben.in.anna", "ben.through.anna"].map(|asked| world.value(asked).expect("both are drawn"));
        assert!(deep > 0.012 && shows < 0.005, "{deep} {shows}");
        // but no deeper than flesh goes: past that it does
        let deepest = (0..8).fold(0.0, |_, _| at(&mut world, 0.12).0);
        assert!((deepest - DEEP).abs() < 0.001, "{deepest}");
        assert!(world.value("ben.through.anna").expect("both") > 0.01);
        assert!(world.yields.told.iter().flat_map(|t| &t.1).all(|p| p[2][3] <= DEEP));
        // and let go it comes back, over a few steps and not at once
        let back: Vec<f32> = (0..60).map(|_| at(&mut world, 0.5).0).collect();
        assert!(back[2] > 0.002 && back.windows(2).all(|w| w[1] <= w[0]) && back[59] == 0.0, "{back:?}");
        world.give = 0.0;
        assert_eq!(at(&mut world, 0.165).0, 0.0, "not asked to");
    }

    /// `given` is worked out twice, here and on the card, by the same numbers.
    #[test]
    fn the_card_dents_as_it_is_checked() {
        let shader = include_str!("shader.wgsl");
        for (name, value) in [("BLEND", BLEND), ("RIM", RIM), ("UNDER", UNDER)] {
            assert!(shader.contains(&format!("const {name} = {value};")), "{name}");
        }
    }

    #[test]
    fn a_seat_flattens_who_sits_on_it() {
        let mut world = World::new();
        world.camera.fixed = Some((Vec3::new(0.0, 1.0, 2.0), Vec3::ZERO));
        let trunk = post(&mut world, "Hips", 0.15, [0.0, 0.6]);
        world.add_static("anna", trunk.mesh, Mat4::IDENTITY, None);
        world.add_box("seat", Vec3::new(0.0, -0.5, 0.0), Vec3::new(1.0, 0.5, 1.0), [1.0; 3], false);
        // lying along it, a centimetre in
        let lies = Mat4::from_translation(Vec3::Y * 0.14) * Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2);
        trunk.bend(&mut world, "anna", &[lies]);
        (0..SOLIDS).for_each(|_| world.step(&Default::default()));
        let deep = world.value("anna.pressed").expect("hers");
        assert!((deep - 0.01).abs() < 0.004, "{deep}");
    }
}
