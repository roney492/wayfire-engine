//! What a player notices from one moment to the next: a thing that jumps, or is there and then is
//! not; something at rest on nothing; and somebody standing in the middle of a bush.

use std::collections::{HashMap, HashSet};

use rapier3d::glamx::{Mat4, Vec3};
use rapier3d::parry::query::{Ray, RayCast};
use rapier3d::prelude::{Pose, RigidBodyHandle};

use super::{Warning, Watch, posed};
use crate::body::bent;
use crate::render::{model_of, projection};
use crate::{Look, Mesh, World};

/// A thing that moves more than this in a frame has not moved: it has jumped.
const JUMP: f32 = 0.4;
/// Nearer the camera than this, and in its view, a thing that jumps, comes or goes is seen to.
const NEAR: f32 = 15.0;
/// What is smaller than this every way comes and goes unseen.
const SMALL: f32 = 0.1;
/// What comes or goes this near somebody's middle line is what they took up or put down.
const REACH: f32 = 1.2;
/// Frames that nothing is said after the hour, a `put` or a leap of the player's moves things about.
const SETTLE: u64 = 60;
/// Frames between looks at what is held up and who is in a bush.
const SELDOM: u64 = 10;
/// A thing is held up if something is this far under it at most.
const UNDER: f32 = 0.05;
/// Its underside is asked at places no further apart than this, and no more of them than that.
const APART: f32 = 0.07;
const MOST: usize = 2000;
/// Two whose boxes differ by less than this every way are parts of one thing.
const SAME: f32 = 0.05;
/// So many seconds is a thing at rest, or a body standing, before it is asked what holds it up.
const THING: f32 = 2.0;
const BODY: f32 = 1.0;
/// A bush is leaves this high at least and at most.
const BUSH: [f32; 2] = [0.7, 2.5];
/// Somebody is in a bush when their middle line is nearer its middle than this and half its half
/// width: legs that only brush the leaves are not.
const LEGS: f32 = 0.3;

/// How long something has been where it is.
struct Rest {
    at: Mat4,
    since: u64,
    /// Looked at, since it came to rest.
    asked: bool,
}

#[derive(Default)]
pub(super) struct Notice {
    /// Where each thing was drawn a frame ago, none for one put away, and as which mesh.
    last: HashMap<RigidBodyHandle, (String, Option<Vec3>, (usize, u32))>,
    /// The scenery's count of changes a frame ago.
    scenery: u64,
    hour: Option<f32>,
    player: Option<Vec3>,
    quiet_until: u64,
    /// Set by the script as it moves something.
    pub(super) jumped: bool,
    rest: HashMap<RigidBodyHandle, Rest>,
}

impl Notice {
    /// Whether what moves just now was meant to.
    pub(super) fn quiet(&self, frame: u64) -> bool {
        frame < self.quiet_until
    }

    /// What moves about around now was meant to: say nothing of it for a while.
    pub(super) fn hush(&mut self, frame: u64) {
        self.quiet_until = frame + SETTLE;
        self.rest.clear();
    }
}

/// Places over the lower half of a mesh as drawn, the lowest first: all over it, not only at its
/// corners, so that two bearers under the middle of a plank are found.
fn underside(mesh: &Mesh, model: Mat4, middle: f32) -> Vec<Vec3> {
    let at = |i: u32| model.transform_point3(Vec3::from_array(mesh.vertices[i as usize].pos));
    let mut places = Vec::new();
    for face in mesh.indices.chunks_exact(3) {
        let [a, b, c] = [at(face[0]), at(face[1]), at(face[2])];
        if a.y.min(b.y).min(c.y) > middle {
            continue;
        }
        let longest = a.distance(b).max(b.distance(c)).max(c.distance(a));
        let n = (longest / APART).ceil().clamp(1.0, 64.0) as u32;
        for i in 0..=n {
            for j in 0..=n - i {
                let p = a + (b - a) * (i as f32 / n as f32) + (c - a) * (j as f32 / n as f32);
                if p.y <= middle {
                    places.push(p);
                }
            }
        }
    }
    places.sort_by(|a, b| a.y.total_cmp(&b.y));
    let stride = places.len().div_ceil(MOST).max(1);
    places.into_iter().step_by(stride).collect()
}

impl Watch {
    pub(super) fn notice(&mut self, world: &World, out: &mut Vec<Warning>) {
        self.pop(world, out);
        if world.frame % SELDOM == 0 {
            self.float(world, out);
            self.waded(world, out);
        }
    }

    /// The middle of a thing as drawn; none if it is put away.
    fn middle(&mut self, world: &World, thing: usize) -> Option<(Vec3, Vec3)> {
        let model = model_of(world, thing);
        let thin = world.things[thing].hidden || [model.x_axis, model.y_axis, model.z_axis].iter().any(|a| a.truncate().length() < 1e-4);
        (!thin).then(|| {
            let (low, high) = self.solids.takes_up(world, world.things[thing].mesh, model);
            ((low + high) * 0.5, high - low)
        })
    }

    fn pop(&mut self, world: &World, out: &mut Vec<Warning>) {
        let (eye, target) = world.camera();
        let view = projection(eye, target, 16.0 / 9.0);
        let seen = |at: Vec3| {
            let clip = view * at.extend(1.0);
            at.distance(eye) < NEAR && clip.w > 0.0 && clip.x.abs() <= clip.w && clip.y.abs() <= clip.w
        };
        let player = world.walker_motion("player").map(|m| m.feet);
        let leapt = player.zip(self.notice.player).is_some_and(|(now, was)| now.distance(was) > 1.0);
        let turned = world.hour.zip(self.notice.hour).is_some_and(|(now, was)| (now - was).abs() > 0.02);
        if leapt || turned || std::mem::take(&mut self.notice.jumped) {
            self.notice.hush(world.frame);
        }
        (self.notice.player, self.notice.hour) = (player, world.hour);
        // what comes or goes as scenery changes stands in for it: a tree for the one felled
        let swapped = std::mem::replace(&mut self.notice.scenery, world.scenery.version) != world.scenery.version;
        // the first look only learns what there is
        let quiet = world.frame < self.notice.quiet_until.max(SETTLE);
        let people: Vec<Vec3> = world.people().iter().map(|p| p.feet).collect();
        // somebody's hand may be on what is near their middle line, feet to head
        let by_someone = |at: Vec3| {
            people.iter().any(|&feet| at.distance(Vec3::new(feet.x, at.y.clamp(feet.y, feet.y + 1.8), feet.z)) < REACH)
        };
        let mut there = 0;
        let mut found = Vec::new();
        for (i, thing) in world.things.iter().enumerate() {
            // (a car is many parts on one body: it is watched by the one that bears its name)
            if matches!(thing.look, Look::Ground | Look::Water | Look::Falls) || world.is_car_part(i) {
                continue;
            }
            there += 1;
            let now = self.middle(world, i).filter(|(_, size)| size.max_element() >= SMALL).map(|(at, _)| at);
            let mesh = (thing.mesh, world.meshes.head(thing.mesh).revision);
            let (was, same) = match self.notice.last.get_mut(&thing.body) {
                Some(last) => {
                    let same = std::mem::replace(&mut last.2, mesh) == mesh;
                    (Some(std::mem::replace(&mut last.1, now)), same)
                }
                None => {
                    self.notice.last.insert(thing.body, (thing.name.clone(), now, mesh));
                    (None, false)
                }
            };
            let what = match (was, now) {
                // the middle of a mesh made anew moves with its shape, not with the thing
                (Some(Some(a)), Some(b)) if same && a.distance(b) > JUMP && (seen(a) || seen(b)) => Some(("jumped", b)),
                // new to the world, or back from being put away
                (None | Some(None), Some(b)) if !swapped && seen(b) && !by_someone(b) => Some(("appeared", b)),
                (Some(Some(a)), None) if !swapped && seen(a) && !by_someone(a) => Some(("vanished", a)),
                _ => None,
            };
            found.extend(what.map(|(how, at)| (thing.name.clone(), how, at)));
        }
        // each thing has a body of its own, so more than there are means that some have gone
        let mut gone: HashSet<RigidBodyHandle> = HashSet::new();
        if self.notice.last.len() > there {
            gone.extend(self.notice.last.keys());
            world.things.iter().filter(|t| !matches!(t.look, Look::Ground | Look::Water | Look::Falls)).for_each(|t| {
                gone.remove(&t.body);
            });
        }
        for body in gone {
            if let Some((name, Some(at), _)) = self.notice.last.remove(&body)
                && !swapped
                && seen(at)
                && !by_someone(at)
            {
                found.push((name, "vanished", at));
            }
        }
        if quiet {
            return;
        }
        // in an order that is the same every run
        found.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
        for (name, how, at) in found {
            if !world.allowed("pop", &name) && self.told.insert(("pop", name.clone(), how.into())) {
                out.push(("pop", format!("a={name} how={how} at={:.1},{:.1},{:.1}", at.x, at.y, at.z)));
            }
        }
    }

    /// What is drawn and may be by a thing whose box is this, as (mesh, where). Not the thing
    /// itself, nor another part of it: one that takes up exactly the same box, as bark over wood.
    fn around(&mut self, world: &World, low: Vec3, high: Vec3, but: Option<usize>) -> Vec<(usize, Mat4)> {
        let things = world.things.iter().enumerate().filter(|&(i, t)| {
            Some(i) != but
                && !matches!(t.look, Look::Ground | Look::Water | Look::Falls)
                && !world.is_person(t.body)
                && world.meshes.head(t.mesh).parts.is_empty()
                && !super::elsewhere(world, t)
        });
        let mut near: Vec<(usize, Mat4)> = things.map(|(i, t)| (t.mesh, model_of(world, i))).collect();
        let (from, to) = (low - UNDER, high + UNDER);
        near.extend(self.solids.near(world, from, to).into_iter().map(|(b, i)| (world.batches[b].levels[0].0, world.batches[b].instances[i])));
        near.retain(|&(mesh, model)| {
            let (a, b) = self.solids.takes_up(world, mesh, model);
            let same = (a - low).abs().max_element() < SAME && (b - high).abs().max_element() < SAME;
            !same && from.cmple(b).all() && to.cmpge(a).all()
        });
        near
    }

    /// Whether anything is within `UNDER` of one of the points, going `way` from it: something
    /// drawn or solid, and downwards the ground or water. `but` is the thing asked about.
    fn touching(&mut self, world: &World, points: &[Vec3], way: Vec3, near: &[(usize, Mat4)], but: Option<usize>) -> bool {
        let own = but.map(|i| world.things[i].body);
        points.iter().any(|&p| {
            let low = p.y - UNDER;
            if way.y < 0.0
                && (world.height_at(p.x, p.z).is_some_and(|ground| ground >= low)
                    || world.water_level().is_some_and(|water| water >= low))
            {
                return true;
            }
            // from a little short of it, so that what it has sunk into counts
            let (from, far) = (p - way * UNDER, UNDER * 2.0);
            world.solid_near(from, way, far, own) || near.iter().any(|&(mesh, model)| self.hit(world, mesh, model, from, way, far))
        })
    }

    /// Whether a ray from `from` along `way` meets the mesh as drawn within `far`.
    fn hit(&mut self, world: &World, mesh: usize, model: Mat4, from: Vec3, way: Vec3, far: f32) -> bool {
        let (low, high) = self.solids.takes_up(world, mesh, model);
        let to = from + way * far;
        if from.min(to).cmpgt(high).any() || from.max(to).cmplt(low).any() {
            return false;
        }
        let into = model.inverse();
        // the ray's own length carries the model's size, so `far` needs no scaling
        let ray = Ray::new(into.transform_point3(from), into.transform_vector3(way));
        self.solids.triangles(world, mesh).is_some_and(|t| t.cast_ray(&Pose::IDENTITY, &ray, far, false).is_some())
    }

    /// Things the game has placed, and posed bodies, that are at rest with nothing under them.
    fn float(&mut self, world: &World, out: &mut Vec<Warning>) {
        let mut asked = Vec::new();
        for (i, thing) in world.things.iter().enumerate() {
            // a loose thing lies on something, and what never moved was built where it is
            let body = &world.physics.bodies[thing.body];
            if !(thing.moved || body.is_kinematic())
                // it stands on its wheels, which are parts of it
                || world.is_car(thing.body)
                || world.is_boat(thing.body)
                || thing.look.clear() || matches!(thing.look, Look::Ground | Look::Water | Look::Foliage)
                || world.is_person(thing.body)
                || !world.meshes.head(thing.mesh).parts.is_empty()
                || super::elsewhere(world, thing)
            {
                continue;
            }
            let Some((_, size)) = self.middle(world, i) else { continue };
            // one that turns as it hangs, as a prize to pick up does, is meant to be there
            if size.max_element() >= SMALL && self.at_rest(world, thing.body, model_of(world, i), THING, 0.01) {
                asked.push(i);
            }
        }
        let mut limbs: Vec<(Vec3, Vec3, f32)> = world.bodies().into_iter().flatten().collect();
        limbs.extend(posed(world).iter().flat_map(|body| body.at.iter().flatten().copied()));
        for i in asked {
            let Some((middle, size)) = self.middle(world, i) else { continue };
            // a hand on it, or a body round it
            let (low, high) = (middle - size * 0.5, middle + size * 0.5);
            let touched = limbs.iter().any(|&(a, b, r)| {
                !(a.min(b) - r - 0.1).cmpgt(high).any() && !(a.max(b) + r + 0.1).cmplt(low).any()
            });
            if touched || world.allowed("float", &world.things[i].name) {
                continue;
            }
            let thing = &world.things[i];
            let model = model_of(world, i);
            let near = self.around(world, low, high, Some(i));
            // resting on something with any of its underside, or hung by its top
            let under = underside(&world.meshes[thing.mesh], model, middle.y);
            let top: Vec<Vec3> = std::iter::once(Vec3::new(middle.x, high.y, middle.z))
                .chain(world.meshes[thing.mesh].vertices.iter().map(|v| model.transform_point3(Vec3::from_array(v.pos))).filter(|p| p.y > high.y - 0.03).take(12))
                .collect();
            if !self.touching(world, &under, -Vec3::Y, &near, Some(i))
                && !self.touching(world, &top, Vec3::Y, &near, Some(i))
                && self.told.insert(("float", thing.name.clone(), String::new()))
            {
                out.push(("float", format!("a={} at={:.1},{:.1},{:.1}", thing.name, middle.x, low.y, middle.z)));
            }
        }
        self.floating_bodies(world, out);
    }

    /// Whether this has been where it is, and as it is, for `seconds`, the first time it has.
    fn at_rest(&mut self, world: &World, body: RigidBodyHandle, at: Mat4, seconds: f32, still: f32) -> bool {
        let fresh = || Rest { at, since: world.frame, asked: false };
        let rest = self.notice.rest.entry(body).or_insert_with(fresh);
        if !rest.at.abs_diff_eq(at, still) {
            *rest = fresh();
        }
        let due = !rest.asked && (world.frame - rest.since) as f32 * crate::DT >= seconds;
        rest.asked |= due;
        due
    }

    /// A posed body with nothing under any part of it: not a foot, nor the seat of one who sits.
    fn floating_bodies(&mut self, world: &World, out: &mut Vec<Warning>) {
        let bodies = posed(world);
        for (mine, body) in bodies.iter().enumerate() {
            let shown: Vec<(&crate::body::Part, (Vec3, Vec3, f32))> =
                body.parts.iter().zip(&body.at).filter_map(|(part, at)| at.map(|at| (part, at))).collect();
            if shown.is_empty() {
                continue;
            }
            let name = body.name;
            let middle = shown.iter().map(|(_, (a, b, _))| (*a + *b) * 0.5).sum::<Vec3>() / shown.len() as f32;
            // standing: it may bob and breathe, but goes nowhere
            if !self.at_rest(world, world.things[body.thing].body, Mat4::from_translation(middle), BODY, 0.15) {
                continue;
            }
            let thing = &world.things[body.thing];
            let (mesh, model) = (&world.meshes[thing.mesh], model_of(world, body.thing));
            // on hands and feet what is under one is the face
            let down = world.climbing(name).map_or(-Vec3::Y, |out| -out);
            let lowest: Vec<Vec3> = shown
                .iter()
                .filter_map(|(part, _)| {
                    let points = bent(mesh, part.vertices.iter().copied(), model, &thing.bones);
                    points.into_iter().max_by(|a, b| a.dot(down).total_cmp(&b.dot(down)))
                })
                .collect();
            // carried: another body has hold of it
            let carried = bodies.iter().enumerate().filter(|&(i, _)| i != mine).flat_map(|(_, o)| o.at.iter().flatten()).any(
                |&(a, b, r)| lowest.iter().any(|&p| p.distance(a + (b - a) * ((p - a).dot(b - a) / (b - a).length_squared().max(1e-9)).clamp(0.0, 1.0)) < r + 0.1),
            );
            if carried || world.allowed("float", name) || lowest.is_empty() {
                continue;
            }
            let (low, high) = lowest.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), &p| (a.min(p), b.max(p)));
            let near = self.around(world, low, high, None);
            if self.touching(world, &lowest, down, &near, None) {
                continue;
            }
            if self.told.insert(("float", name.into(), String::new())) {
                let bottom = lowest.iter().map(|p| p.y).fold(f32::MAX, f32::min);
                out.push(("float", format!("a={name} at={:.1},{bottom:.1},{:.1}", middle.x, middle.z)));
            }
        }
    }

    /// Somebody whose legs are in the middle of a bush.
    fn waded(&mut self, world: &World, out: &mut Vec<Warning>) {
        for person in world.people() {
            let middle = person.feet + Vec3::Y * 0.6;
            for batch in world.batches.iter().filter(|b| b.look == Look::Foliage) {
                let Some(&(mesh, _)) = batch.levels.first() else { continue };
                for &model in &batch.instances {
                    let root = model.w_axis.truncate();
                    if (root.x - middle.x).abs() > 3.0 || (root.z - middle.z).abs() > 3.0 {
                        continue;
                    }
                    let (low, high) = self.solids.takes_up(world, mesh, model);
                    let size = high - low;
                    let centre = (low + high) * 0.5;
                    let off = Vec3::new(middle.x - centre.x, 0.0, middle.z - centre.z).length();
                    if size.y < BUSH[0]
                        || size.y > BUSH[1]
                        || middle.y < low.y
                        || middle.y > high.y
                        || off > LEGS + size.x.min(size.z) * 0.25
                        || world.allowed("waded", &batch.name)
                    {
                        continue;
                    }
                    let place = format!("{}@{:.0},{:.0}", batch.name, centre.x, centre.z);
                    if self.told.insert(("waded", person.name.into(), place)) {
                        let at = person.feet;
                        out.push(("waded", format!("a={} b={} at={:.1},{:.1},{:.1}", person.name, batch.name, at.x, at.y, at.z)));
                    }
                }
            }
        }
    }
}
