//! What people hold or wear - a tool in the hand, a long gun on the back - has a shape of its own,
//! and is kept out of everything: bodies and hair, walls, doors, furniture, trees, cars and the
//! ground. A tool picked up with `pick_up` is looked after by the engine; of anything else a game
//! places itself it says who has it with `held_by` or `worn_by`, and `keep_clear` says where it can
//! be without being in anything. A scripted run warns `held` when something is in something.

use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use super::*;
use crate::body::{Kind, Part};
use crate::render::model_of;
use crate::solids::Solids;
use crate::watch::{Body, posed};

/// How deep the item may be in a skin: clothes give a little, and it rests on them.
const SOFT: f32 = 0.028;
/// And how deep where it is chosen to be: bodies move on between the choosing and the drawing.
const SNUG: f32 = 0.012;
/// But for the holder's own trunk, head and legs, which a butt or a sling is meant to rest on.
const NESTLED: f32 = 0.022;
/// And the holder's own arm, which presses what it holds to the side and gives.
const PRESSED: f32 = 0.035;
/// And how deep there where it is chosen to be.
const SLEEVED: f32 = 0.028;
/// And how far short of its own surface it is taken to be against what is hard.
const TOUCH: f32 = 0.012;
/// How far round the place it is gripped the hand reaches.
const FIST: f32 = 0.04;
/// Points of the item this near where its holder's hand closes are held, not stuck in the hand.
const GRIP: f32 = 0.09;
/// The most points of the item asked whether they are inside a body.
const ASKED: usize = 96;
/// How far apart the vertices of a skin that are looked at: enough to tell inside from out.
const APART: f32 = 0.02;
/// How far the hair of a body, and what else is loose of it, is from its limbs at the most.
const HANGS: f32 = 0.35;
/// The most of the way to where it must go that it is eased in a step.
const EASE: f32 = 0.3;

#[derive(Default)]
pub(crate) struct Kept {
    /// By thing: who has it, and whether it is worn.
    who: BTreeMap<String, (String, bool)>,
    /// By mesh and its revision.
    items: HashMap<(usize, u32), Item>,
    samples: HashMap<(usize, u32), Arc<Sample>>,
    solids: Solids,
    /// By the first of the things moved together, and whether worn: the frame, the way that last
    /// served, and the move as seen from the pivot.
    last: HashMap<(String, bool), (u64, usize, Mat4)>,
}

/// A thing's own shape, in its own frame: points spread over its surface, and capsules along it.
#[derive(Clone)]
struct Item {
    points: Vec<Vec3>,
    bits: Vec<(Vec3, Vec3, f32)>,
}

impl Item {
    fn of(mesh: &Mesh) -> Item {
        let corner = |i: u32| Vec3::from_array(mesh.vertices[i as usize].pos);
        let faces: Vec<[Vec3; 3]> = mesh.indices.chunks_exact(3).map(|f| [corner(f[0]), corner(f[1]), corner(f[2])]).collect();
        let area = |f: &[Vec3; 3]| (f[1] - f[0]).cross(f[2] - f[0]).length() * 0.5;
        let total: f32 = faces.iter().map(area).sum();
        // over the surface, so that a long plain box is as well known as a finely made one
        let many = ((total / 2.5e-4) as usize).clamp(96, 320);
        let (mut points, mut upto, mut at) = (Vec::with_capacity(many), 0.0, 0);
        for face in &faces {
            upto += area(face);
            while at < many && (at as f32 + 0.5) / many as f32 * total <= upto {
                let (mut u, mut v) = ((0.5 + at as f32 * 0.754_877_7) % 1.0, (0.5 + at as f32 * 0.569_840_3) % 1.0);
                if u + v > 1.0 {
                    (u, v) = (1.0 - u, 1.0 - v);
                }
                points.push(face[0] + (face[1] - face[0]) * u + (face[2] - face[0]) * v);
                at += 1;
            }
        }
        let bits = bits(&points);
        Item { points, bits }
    }
}

/// The vertices of a body's skin that are looked at, by its parts, and those of its hair.
struct Sample {
    skin: Vec<Vec<u32>>,
    hair: Vec<u32>,
}

/// One vertex to a cube of `APART` for each way it faces, of a mesh drawn `size` times as big:
/// all of them are many times the work to pose, and tell no more.
fn sample(mesh: &Mesh, size: f32) -> Sample {
    let cell = APART / size.max(1e-6);
    let mut seen = HashSet::new();
    let mut first = |v: u32, hair: bool| {
        let at = &mesh.vertices[v as usize];
        seen.insert((at.pos.map(|x| (x / cell).floor() as i32), at.normal.map(|n| n > 0.0), hair))
    };
    let skin = mesh.parts.iter().map(|p| p.vertices.iter().copied().filter(|&v| first(v, false)).collect()).collect();
    let loose = (0..mesh.pulled.len() as u32).filter(|&v| mesh.hair.is_some() && mesh.pulled[v as usize].hair > 0.2);
    let hair = loose.filter(|&v| first(v, true)).collect();
    Sample { skin, hair }
}

/// The direction the points lie along most, not counting `not`.
fn longest(points: &[Vec3], middle: Vec3, not: Vec3) -> Vec3 {
    let off = |p: Vec3| (p - middle) - not * (p - middle).dot(not);
    let far = points.iter().map(|&p| off(p)).max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
    let mut axis = far.unwrap_or(Vec3::Y).normalize_or(Vec3::Y);
    for _ in 0..16 {
        axis = points.iter().map(|&p| off(p) * off(p).dot(axis)).sum::<Vec3>().normalize_or(axis);
    }
    axis
}

/// Capsules along the longest way through the points, a hand's breadth each: one where it is round,
/// two or three side by side where it is deeper than it is thick, as a stock or an axe head is.
fn bits(points: &[Vec3]) -> Vec<(Vec3, Vec3, f32)> {
    if points.is_empty() {
        return Vec::new();
    }
    let middle = points.iter().sum::<Vec3>() / points.len() as f32;
    let along = longest(points, middle, Vec3::ZERO);
    let wide = longest(points, middle, along);
    let thin = along.cross(wide);
    let span = |of: &[Vec3], axis: Vec3| {
        of.iter().map(|&p| (p - middle).dot(axis)).fold((f32::MAX, f32::MIN), |(l, h), x| (l.min(x), h.max(x)))
    };
    let (low, high) = span(points, along);
    let slices = (((high - low) / 0.1).ceil() as usize).clamp(1, 16);
    let long = (high - low) / slices as f32;
    let mut bits = Vec::new();
    for k in 0..slices {
        let (from, to) = (low + long * k as f32, low + long * (k + 1) as f32);
        let here: Vec<Vec3> = points.iter().copied().filter(|&p| (from..=to).contains(&(p - middle).dot(along))).collect();
        if here.is_empty() {
            continue;
        }
        let ((w0, w1), (t0, t1)) = (span(&here, wide), span(&here, thin));
        let radius = ((t1 - t0) * 0.5).min((w1 - w0) * 0.5).max(0.006);
        let across = ((w1 - w0) * 0.5 - radius).max(0.0);
        let lines = 1 + (across / radius / 1.5).ceil().min(2.0) as usize;
        for i in 0..lines {
            let w = (w0 + w1) * 0.5 + if lines == 1 { 0.0 } else { across * (2.0 * i as f32 / (lines - 1) as f32 - 1.0) };
            let on = middle + wide * w + thin * ((t0 + t1) * 0.5);
            bits.push((on + along * from, on + along * to, radius));
        }
    }
    bits
}

/// The bodies as they are posed, and where the skin of each part is, worked out once if asked.
struct Skins<'a> {
    bodies: Vec<Body<'a>>,
    samples: Vec<Arc<Sample>>,
    /// Each vertex of each part of a body: where, and which way it faces.
    skin: Vec<Vec<OnceCell<Vec<(Vec3, Vec3)>>>>,
    hair: Vec<OnceCell<Vec<Vec3>>>,
}

/// Where some of the vertices of a posed skin are, and which way each faces.
fn skinned(world: &World, thing: usize, vertices: impl Iterator<Item = u32>) -> Vec<(Vec3, Vec3)> {
    let (model, held) = (model_of(world, thing), &world.things[thing]);
    let mesh = &world.meshes[held.mesh];
    vertices
        .map(|i| {
            let (vertex, pull) = (&mesh.vertices[i as usize], &mesh.pulled[i as usize]);
            let mut by = Mat4::ZERO;
            for (&bone, &weight) in pull.bones.iter().zip(&pull.weights) {
                by += *held.bones.get(bone as usize).unwrap_or(&Mat4::IDENTITY) * weight;
            }
            let by = model * by;
            (by.transform_point3(Vec3::from_array(vertex.pos)), by.transform_vector3(Vec3::from_array(vertex.normal)).normalize_or_zero())
        })
        .collect()
}

fn from_line(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let along = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-9)).clamp(0.0, 1.0);
    p.distance(a.lerp(b, along))
}

/// What is asked of: these things drawn at these places, had by `holder`.
struct Asked<'a> {
    /// Each thing's shape, and where it is.
    items: &'a [(Item, Mat4)],
    holder: &'a str,
    worn: bool,
    /// The holder's hands and arms are looked at too: not when they are about to move with it.
    arms: bool,
    /// How deep in a skin or the ground it may be, and how far short of its own surface it is taken
    /// to be against what is hard.
    soft: f32,
    /// The same for the holder's own body but its arms, and for those.
    own: f32,
    arm: f32,
    touch: f32,
    /// Where the hand is that has it, which is not to be in a wall either.
    fist: Option<Vec3>,
}

impl World {
    /// `holder` has `thing` in their hands, placed by the game; `None` puts it by.
    pub fn held_by(&mut self, thing: &str, holder: Option<&str>) {
        self.had(thing, holder, false);
    }

    /// `holder` wears `thing`, as a rifle on the back; `None` puts it by.
    pub fn worn_by(&mut self, thing: &str, holder: Option<&str>) {
        self.had(thing, holder, true);
    }

    /// Whether this one has anything in their hands: what they carry, or what the game places there.
    pub(crate) fn has_in_hand(&self, holder: &str) -> bool {
        self.holding(holder).is_some() || self.kept.who.values().any(|(who, worn)| who == holder && !worn)
    }

    fn had(&mut self, thing: &str, holder: Option<&str>, worn: bool) {
        match holder {
            Some(holder) => _ = self.kept.who.insert(thing.into(), (holder.into(), worn)),
            None => _ = self.kept.who.remove(thing),
        }
    }

    fn item(&self, kept: &mut Kept, name: &str) -> Option<(usize, Item)> {
        let i = self.thing_at(name)?;
        let mesh = self.things[i].mesh;
        let item = kept.items.entry((mesh, self.meshes.head(mesh).revision)).or_insert_with(|| Item::of(&self.meshes[mesh]));
        Some((i, item.clone()))
    }

    /// Pick the vertices of any skin not yet looked at.
    fn sample_bodies(&mut self) {
        let mut samples = std::mem::take(&mut self.kept.samples);
        for (i, thing) in self.things.iter().enumerate() {
            let mesh = self.meshes.head(thing.mesh);
            if !mesh.parts.is_empty() && !thing.bones.is_empty() {
                let size = || model_of(self, i).x_axis.truncate().length();
                samples.entry((thing.mesh, mesh.revision)).or_insert_with(|| {
                    let passing = self.meshes.passing(thing.mesh);
                    Arc::new(sample(passing.as_ref().unwrap_or_else(|| &self.meshes[thing.mesh]), size()))
                });
            }
        }
        self.kept.samples = samples;
    }

    fn skins(&self) -> Skins<'_> {
        let bodies = posed(self);
        let sample = |body: &Body| {
            let mesh = self.things[body.thing].mesh;
            self.kept.samples[&(mesh, self.meshes.head(mesh).revision)].clone()
        };
        let samples = bodies.iter().map(sample).collect();
        let skin = bodies.iter().map(|b| b.parts.iter().map(|_| OnceCell::new()).collect()).collect();
        let hair = bodies.iter().map(|_| OnceCell::new()).collect();
        Skins { bodies, samples, skin, hair }
    }

    /// The first thing found that these are inside, and how deep.
    fn within(&self, solids: &mut Solids, skins: &Skins, ask: &Asked) -> Option<(String, f32)> {
        let placed: Vec<Vec3> = ask.items.iter().flat_map(|(item, at)| item.points.iter().map(|&p| at.transform_point3(p))).collect();
        if placed.is_empty() {
            return None;
        }
        let low = placed.iter().fold(Vec3::MAX, |l, &p| l.min(p));
        let high = placed.iter().fold(Vec3::MIN, |h, &p| h.max(p));
        if let Some(ground) = &self.terrain {
            let under = placed.iter().filter(|p| ground.covers(p.x, p.z)).map(|p| ground.height_at(p.x, p.z) - p.y).fold(0.0, f32::max);
            if under > ask.soft {
                return Some(("ground".into(), under));
            }
        }
        // bodies and hair
        let hands: Vec<(Vec3, Vec3, f32)> = skins
            .bodies
            .iter()
            .filter(|b| b.name == ask.holder && !ask.worn)
            .flat_map(|b| b.parts.iter().zip(&b.at).filter(|(p, _)| p.kind == Kind::Hand).filter_map(|(_, &at)| at))
            .collect();
        let gripped = |p: Vec3| hands.iter().any(|&(a, b, r)| from_line(p, a, b) < r + GRIP);
        for (who, body) in skins.bodies.iter().enumerate() {
            // (nobody who is nowhere near it, nor the hair of any of them)
            let beside = |&(a, b, r): &(Vec3, Vec3, f32)| (a.min(b) - r - HANGS).cmple(high).all() && (a.max(b) + r + HANGS).cmpge(low).all();
            if !body.at.iter().flatten().any(beside) {
                continue;
            }
            let mine = body.name == ask.holder;
            let asked = |part: &Part| !(mine && !ask.arms && (part.kind == Kind::Hand || part.name.contains("Arm")));
            // the points near any part of this body, and the part each is nearest to the middle of
            let mut near: Vec<(f32, Vec3, usize)> = Vec::new();
            for (i, part) in body.parts.iter().enumerate() {
                let Some((a, b, r)) = body.at[i] else { continue };
                let reach = r + 0.04;
                if !asked(part) || (a.min(b) - reach).cmpgt(high).any() || (a.max(b) + reach).cmplt(low).any() {
                    continue;
                }
                for (k, &p) in placed.iter().enumerate() {
                    let far = from_line(p, a, b);
                    if far < reach && !(mine && gripped(p)) {
                        near.push((far - r, p, k * 64 + i.min(63)));
                    }
                }
            }
            if near.len() >= 3 {
                near.sort_by(|x, y| x.0.total_cmp(&y.0));
                // once each, deepest first
                let mut seen = vec![false; placed.len()];
                near.retain(|n| !std::mem::replace(&mut seen[n.2 / 64], true));
                // the skin of all the parts by it: of one part alone, the open ends give the wrong answer
                let (from, to) = (low - 0.2, high + 0.2);
                let of = |i: usize| {
                    let near = asked(&body.parts[i]) && body.at[i].as_ref().is_none_or(beside);
                    let skin = || skinned(self, body.thing, skins.samples[who].skin[i].iter().copied());
                    near.then(|| skins.skin[who][i].get_or_init(skin).iter().map(move |&(at, out)| (at, out, i)))
                };
                let close: Vec<(Vec3, Vec3, usize)> =
                    (0..body.parts.len()).filter_map(of).flatten().filter(|v| v.0.cmpge(from).all() && v.0.cmple(to).all()).collect();
                // inside: behind the face of the skin that is nearest, and not by a little
                let mut deep: Vec<(f32, usize)> = near
                    .iter()
                    .take(ASKED)
                    .filter_map(|&(_, p, _)| {
                        let &(at, out, part) = close.iter().min_by(|x, y| x.0.distance_squared(p).total_cmp(&y.0.distance_squared(p)))?;
                        // how far behind the skin there: the way to the nearest vertex looked at is longer
                        let (far, under) = (at.distance(p), (at - p).dot(out));
                        let name = body.parts[part].name.to_lowercase();
                        let arm = name.contains("arm") || name.contains("hand");
                        let soft = if !mine { ask.soft } else if arm { ask.arm } else { ask.own };
                        (under > soft && under > 0.5 * far).then_some((under, part))
                    })
                    .collect();
                if deep.len() >= 3 {
                    deep.sort_by(|x, y| y.0.total_cmp(&x.0));
                    return Some((format!("{}.{}", body.name, body.parts[deep[2].1].name), deep[2].0));
                }
            }
            let mesh = &self.meshes[self.things[body.thing].mesh];
            if mesh.hair.is_some() {
                let hair = skins.hair[who].get_or_init(|| {
                    skinned(self, body.thing, skins.samples[who].hair.iter().copied()).into_iter().map(|h| h.0).collect()
                });
                for (item, at) in ask.items {
                    for &(a, b, r) in &item.bits {
                        let (a, b, r) = (at.transform_point3(a), at.transform_point3(b), r - TOUCH * 0.5);
                        let (from, to) = (a.min(b) - r, a.max(b) + r);
                        let hair = hair.iter().filter(|p| p.cmpge(from).all() && p.cmple(to).all());
                        if hair.filter(|&&p| from_line(p, a, b) < r).count() >= 3 {
                            return Some((format!("{}.hair", body.name), r));
                        }
                    }
                }
            }
        }
        // what is hard: every drawn thing and copy of scenery that is near
        let capsules: Vec<(Vec3, Vec3, f32)> = ask
            .items
            .iter()
            .flat_map(|(item, at)| item.bits.iter().map(|&(a, b, r)| (at.transform_point3(a), at.transform_point3(b), (r - ask.touch).max(0.004))))
            .chain(ask.fist.map(|f| (f, f, FIST)))
            .collect();
        solids.file(self);
        let (low, high) = ask.fist.map_or((low, high), |f| (low.min(f - FIST), high.max(f + FIST)));
        let apart = |(from, to): (Vec3, Vec3)| low.cmpgt(to).any() || high.cmplt(from).any();
        for (i, thing) in self.things.iter().enumerate() {
            if matches!(thing.look, Look::Ground | Look::Water | Look::Falls | Look::Smoke | Look::Fish)
                || self.gives_way(&thing.name, thing.look)
                || self.is_person(thing.body)
                || !self.meshes.head(thing.mesh).parts.is_empty()
                || thing.hidden
                || !thing.bones.is_empty()
                || self.kept.who.contains_key(&thing.name)
                || thing.name == "birds"
                || self.hands.in_hand(&thing.name)
            {
                continue;
            }
            let model = model_of(self, i);
            if !apart(solids.takes_up(self, thing.mesh, model)) && solids.meets(self, thing.mesh, model, &capsules) {
                return Some((thing.name.clone(), TOUCH));
            }
        }
        for (b, i) in solids.near(self, low, high) {
            let batch = &self.batches[b];
            let (mesh, model) = (batch.levels[0].0, batch.instances[i]);
            if !apart(solids.takes_up(self, mesh, model)) && solids.meets(self, mesh, model, &capsules) {
                return Some((batch.name.clone(), TOUCH));
            }
        }
        None
    }

    /// How a part of one drawn body lies against another's, by every vertex of both as they are posed
    /// now: how deep the deepest of it is inside the other's skin, and how far off the nearest of it
    /// is, 0 once it touches. `parts` and `of` say which parts, by any of the words in their names.
    /// None when either is not there. It is many times the work of `keep_clear`: for checks.
    pub fn skin_against(&self, who: &str, parts: &[&str], other: &str, of: &[&str]) -> Option<(f32, f32)> {
        // (of the other no more than the parts that are anywhere near it)
        let drawn = |name: &str, words: &[&str], by: Option<(Vec3, f32)>| {
            let thing = self.things.iter().position(|t| t.name == name && !t.bones.is_empty())?;
            let mesh = &self.meshes[self.things[thing].mesh];
            let model = model_of(self, thing);
            let near = |p: &&crate::body::Part| by.is_none_or(|(middle, within)| {
                let at = model * *self.things[thing].bones.get(p.bone).unwrap_or(&Mat4::IDENTITY);
                let [a, b] = [p.a, p.b].map(|p| at.transform_point3(p));
                from_line(middle, a, b) < within + p.radius * at.x_axis.truncate().length() * 1.5 + 0.1
            });
            let of = mesh.parts.iter().filter(|p| words.iter().any(|w| p.name.contains(w))).filter(near);
            // (a vertex is of one part)
            let mut skin = skinned(self, thing, of.flat_map(|p| p.vertices.iter().copied()));
            skin.retain(|v| by.is_none_or(|(middle, within)| v.0.distance(middle) < within));
            (!skin.is_empty()).then_some(skin)
        };
        let mine = drawn(who, parts, None)?;
        let middle = mine.iter().map(|v| v.0).sum::<Vec3>() / mine.len() as f32;
        let round = mine.iter().map(|v| v.0.distance(middle)).fold(0.0, f32::max);
        let theirs = drawn(other, of, Some((middle, round + 0.12)))?;
        // by cells, so that each looks only at what is by it
        const CELL: f32 = 0.06;
        let cell = |p: Vec3| (p / CELL).to_array().map(|x| x.floor() as i32);
        let mut cells: HashMap<[i32; 3], Vec<(Vec3, Vec3)>> = HashMap::new();
        for &v in &theirs {
            cells.entry(cell(v.0)).or_default().push(v);
        }
        let (mut deep, mut off) = (0.0f32, f32::MAX);
        for (p, _) in mine {
            let [x, y, z] = cell(p);
            let near = (0..27).filter_map(|i| cells.get(&[x + i % 3 - 1, y + i / 3 % 3 - 1, z + i / 9 - 1])).flatten();
            let Some(&(on, out)) = near.min_by(|a, b| a.0.distance_squared(p).total_cmp(&b.0.distance_squared(p))) else { continue };
            // behind the skin there, and more behind it than beside it
            let (far, under) = (on.distance(p), (on - p).dot(out));
            if under > 0.5 * far {
                (deep, off) = (deep.max(under), 0.0);
            } else {
                off = off.min(far);
            }
        }
        Some((deep, off))
    }

    /// Where `things`, drawn together at `at` and had by `holder`, can be without being in anything:
    /// the move in the world to give them, and whatever goes with them, the one that changes least.
    /// What is in the hands is drawn back, its far end (from `pivot`, where it is gripped) raised,
    /// lowered or turned across; what is worn, with `away` the way out from the wearer, is stood off,
    /// swung and tipped. `None` when there is nowhere for it, and it should be put by.
    pub fn keep_clear(&mut self, things: &[&str], at: Mat4, holder: &str, pivot: Vec3, away: Option<Vec3>) -> Option<Mat4> {
        self.kept_from(things, at, holder, pivot, away, false)
    }

    /// The same for what is in the hands of one who has been posed and drawn with it: out of their own
    /// sleeves as well, where there is a way to be.
    pub fn keep_clear_of_arms(&mut self, things: &[&str], at: Mat4, holder: &str, pivot: Vec3) -> Option<Mat4> {
        self.kept_from(things, at, holder, pivot, None, true)
    }

    fn kept_from(&mut self, things: &[&str], at: Mat4, holder: &str, pivot: Vec3, away: Option<Vec3>, sleeves: bool) -> Option<Mat4> {
        // eased from the pivot, which goes where the holder goes; an old way is no way to ease from
        let key = (things.first().map_or_else(String::new, |n| (*n).into()), away.is_some());
        let (to_world, from_world) = (Mat4::from_translation(pivot), Mat4::from_translation(-pivot));
        let was = self.kept.last.get(&key).filter(|l| self.frame <= l.0 + 3).map(|l| (l.1, to_world * l.2 * from_world));
        // (as it was, in most steps, where nobody is near enough to see)
        if let Some((_, moved)) = was.filter(|_| !self.frame.is_multiple_of(8) && self.far_off(pivot)) {
            self.kept.last.entry(key).and_modify(|l| l.0 = self.frame);
            return Some(moved);
        }
        self.sample_bodies();
        let mut kept = std::mem::take(&mut self.kept);
        let items: Vec<(Item, Mat4)> = things.iter().filter_map(|n| Some((self.item(&mut kept, n)?.1, at))).collect();
        // the things asked about are not in each other's way, while they are asked about
        let lent: Vec<&str> = things.iter().copied().filter(|n| !kept.who.contains_key(*n)).collect();
        for name in &lent {
            kept.who.insert((*name).into(), (holder.into(), away.is_some()));
        }
        let mut solids = std::mem::take(&mut kept.solids);
        self.kept = kept;
        // (the skins are the same whichever way is asked)
        let skins = self.skins();
        let mut found = if sleeves { self.clear_way(&mut solids, &skins, &items, at, holder, pivot, away, was, true) } else { None };
        if found.is_none() {
            found = self.clear_way(&mut solids, &skins, &items, at, holder, pivot, away, was, false);
        }
        drop(skins);
        self.kept.solids = solids;
        for name in lent {
            self.kept.who.remove(name);
        }
        match found {
            Some((way, moved)) => {
                self.kept.last.insert(key, (self.frame, way, from_world * moved * to_world));
                Some(moved)
            }
            None => {
                self.kept.last.remove(&key);
                None
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn clear_way(&self, solids: &mut Solids, skins: &Skins, items: &[(Item, Mat4)], at: Mat4, holder: &str, pivot: Vec3, away: Option<Vec3>, was: Option<(usize, Mat4)>, sleeves: bool) -> Option<(usize, Mat4)> {
        let clear = |solids: &mut Solids, moved: Mat4| {
            let items: Vec<(Item, Mat4)> = items.iter().map(|(item, _)| (item.clone(), moved * at)).collect();
            self.within(solids, skins, &Asked { items: &items, holder, worn: away.is_some(), arms: away.is_some() || sleeves, soft: SNUG, own: NESTLED, arm: if sleeves { SLEEVED } else { SNUG }, touch: 0.0, fist: away.is_none().then(|| moved.transform_point3(pivot)) }).is_none()
        };
        let ways = self.ways_clear(items, holder, pivot, away);
        // as it would be, else as last time, else whichever changes least
        let tried = [0].into_iter().chain(was.map(|w| w.0)).chain(1..ways.len());
        let way = tried.filter(|&i| i < ways.len()).find(|&i| clear(solids, ways[i]))?;
        let mut moved = ways[way];
        if let Some((_, from)) = was {
            // eased there, if it is in nothing on the way
            let (to_world, from_world) = (Mat4::from_translation(pivot), Mat4::from_translation(-pivot));
            let (_, turn, place) = (from_world * from * to_world).to_scale_rotation_translation();
            let (_, to_turn, to_place) = (from_world * moved * to_world).to_scale_rotation_translation();
            let part = to_world * Mat4::from_rotation_translation(turn.slerp(to_turn, EASE), place.lerp(to_place, EASE)) * from_world;
            if !part.abs_diff_eq(moved, 0.002) && clear(solids, part) {
                moved = part;
            }
        }
        Some((way, moved))
    }

    /// The moves to try, least first.
    fn ways_clear(&self, items: &[(Item, Mat4)], holder: &str, pivot: Vec3, away: Option<Vec3>) -> Vec<Mat4> {
        let about = |c: Vec3, axis: Vec3, degrees: f32| {
            Mat4::from_translation(c) * Mat4::from_quat(Quat::from_axis_angle(axis, degrees.to_radians())) * Mat4::from_translation(-c)
        };
        let placed = || items.iter().flat_map(|(item, at)| item.points.iter().map(|&p| at.transform_point3(p)));
        let far = placed().max_by(|a, b| a.distance_squared(pivot).total_cmp(&b.distance_squared(pivot))).unwrap_or(pivot + Vec3::Z);
        let along = (far - pivot).normalize_or(Vec3::Z);
        if let Some(away) = away {
            let away = away.normalize_or(Vec3::Z);
            let count = placed().count().max(1) as f32;
            let middle = placed().sum::<Vec3>() / count;
            let tip = away.cross(along).normalize_or(Vec3::X);
            // out from the back, round on it, and the ends off it
            const WORN: [(f32, f32, f32); 18] = [
                (0.0, 0.0, 0.0), (0.025, 0.0, 0.0), (0.05, 0.0, 0.0), (0.03, 25.0, 0.0), (0.03, -25.0, 0.0), (0.08, 0.0, 0.0),
                (0.05, 0.0, 12.0), (0.05, 0.0, -12.0), (0.04, 50.0, 0.0), (0.04, -50.0, 0.0), (0.08, 30.0, 0.0), (0.08, -30.0, 0.0),
                (0.12, 0.0, 0.0), (0.05, 75.0, 0.0), (0.05, -75.0, 0.0), (0.12, 50.0, 0.0), (0.12, -50.0, 0.0), (0.18, 0.0, 0.0),
            ];
            return WORN.iter().map(|&(out, round, tipped)| Mat4::from_translation(away * out) * about(middle, away, round) * about(middle, tip, tipped)).collect();
        }
        let face = self.walker_motion(holder).map_or(0.0, |m| m.facing);
        let (ahead, right) = (Vec3::new(face.sin(), 0.0, face.cos()), Vec3::new(-face.cos(), 0.0, face.sin()));
        // raising turns the far end up
        let raise = along.cross(Vec3::Y).normalize_or(right);
        // (drawn back, to the right, raised, turned across, lowered): turned about the grip before
        // drawn back, which takes the arms back with it, the far end up before down, where the hips
        // and legs are, and last of all upright or down in front of the body, for a tight spot
        const HELD: [(f32, f32, f32, f32, f32); 30] = [
            (0.0, 0.0, 0.0, 0.0, 0.0), (0.0, 0.05, 0.0, 0.0, 0.0), (0.0, 0.0, 15.0, 0.0, 0.0), (0.0, 0.04, 0.0, 15.0, 0.0),
            (0.05, 0.04, 0.0, 0.0, 0.0), (0.0, 0.05, 30.0, 0.0, 0.0), (0.0, 0.1, 0.0, 30.0, 0.0), (0.1, 0.06, 15.0, 0.0, 0.0),
            (0.0, 0.06, 55.0, 0.0, 0.0), (0.1, 0.08, 35.0, 0.0, 0.0), (0.05, 0.08, 30.0, 45.0, 0.0), (0.0, 0.08, 75.0, 0.0, 0.1),
            (0.1, 0.1, 60.0, 0.0, 0.1), (0.1, 0.12, 55.0, 60.0, 0.1), (0.16, 0.12, 80.0, 0.0, 0.2), (0.18, 0.16, 80.0, 60.0, 0.2),
            (0.0, 0.16, 88.0, -30.0, 0.15), (0.22, 0.18, 86.0, 0.0, 0.25), (0.0, 0.0, -15.0, 0.0, 0.0), (0.0, 0.05, -30.0, 0.0, 0.0),
            (0.05, 0.08, -50.0, 0.0, 0.0), (0.0, 0.08, -70.0, 0.0, 0.0), (0.05, 0.12, -55.0, -40.0, 0.1), (0.12, 0.12, -75.0, 0.0, 0.0),
            (0.1, 0.0, 85.0, 0.0, 0.35), (0.2, 0.05, 88.0, 45.0, 0.4), (0.1, 0.2, 88.0, 0.0, 0.35), (0.1, 0.2, -80.0, 0.0, 0.1),
            (0.2, 0.25, -85.0, 30.0, 0.0), (0.15, -0.1, 80.0, -60.0, 0.35),
        ];
        HELD.iter()
            .map(|&(back, side, up, across, down)| {
                Mat4::from_translation(right * side - ahead * back - Vec3::Y * down) * about(pivot, raise, up) * about(pivot, Vec3::Y, across)
            })
            .collect()
    }

    /// Everything held or worn that is inside something: the thing, what it is in, how deep and where.
    pub(crate) fn held_in(&mut self) -> Vec<(String, String, f32, Vec3)> {
        self.sample_bodies();
        let mut kept = std::mem::take(&mut self.kept);
        let mut had: Vec<(String, String, bool)> = kept.who.iter().map(|(t, (w, worn))| (t.clone(), w.clone(), *worn)).collect();
        had.extend(self.hands.tools_in_hand().into_iter().map(|(thing, who)| (thing, who, false)));
        let found: Vec<(Item, usize, String, bool, String)> = had
            .into_iter()
            .filter_map(|(name, who, worn)| {
                let (i, item) = self.item(&mut kept, &name)?;
                Some((item, i, who, worn, name))
            })
            .collect();
        let mut solids = std::mem::take(&mut kept.solids);
        self.kept = kept;
        let skins = self.skins();
        let out = found
            .into_iter()
            .filter_map(|(item, i, who, worn, name)| {
                let at = model_of(self, i);
                // put away
                if at.determinant().abs() < 1e-9 || at.w_axis.y < -100.0 {
                    return None;
                }
                let (what, depth) = self.within(&mut solids, &skins, &Asked { items: &[(item, at)], holder: &who, worn, arms: true, soft: SOFT, own: SOFT, arm: PRESSED, touch: TOUCH, fist: None })?;
                Some((name, what, depth, at.w_axis.truncate()))
            })
            .collect();
        self.kept.solids = solids;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Terrain;

    #[test]
    fn what_is_held_into_a_wall_is_told_and_is_drawn_out_of_it() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(16, 2.0, |_, _| 0.0));
        world.add_player(Vec3::ZERO, 0.0);
        let wall = world.add_mesh(Mesh::cuboid(Vec3::new(2.0, 2.0, 0.05), [1.0; 3]));
        world.add_static("wall", wall, Mat4::from_translation(Vec3::new(0.0, 1.0, 1.0)), None);
        // a metre of wood, gripped at its near end and pointed through the wall
        let pole = world.add_mesh(Mesh::cuboid(Vec3::new(0.03, 0.03, 0.5), [1.0; 3]));
        let grip = Vec3::new(0.0, 1.2, 0.3);
        let at = Mat4::from_translation(grip + Vec3::Z * 0.5);
        world.add_static("pole", pole, at, None);
        assert!(world.held_in().is_empty(), "nobody has it yet");
        world.held_by("pole", Some("player"));
        assert_eq!(world.held_in().first().map(|f| (f.0.as_str(), f.1.as_str())), Some(("pole", "wall")));
        let moved = world.keep_clear(&["pole"], at, "player", grip, None).expect("somewhere to be");
        assert_ne!(moved, Mat4::IDENTITY);
        world.place_thing("pole", moved * at);
        assert_eq!(world.held_in(), Vec::new());
        // and left as it is where there is nothing
        world.place_thing("wall", Mat4::from_translation(Vec3::new(0.0, 1.0, 9.0)));
        world.frame += 100;
        assert_eq!(world.keep_clear(&["pole"], at, "player", grip, None), Some(Mat4::IDENTITY));
    }
}
