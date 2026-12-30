//! A convoy: the vehicles of a place that only pass by. Each goes round and round on a line in a lane of
//! its own, with both its axles on the ground there. They slow for bends, keep their distance and stop for
//! whoever is in front of them; nobody gets in: what is to be driven is a car (`World::add_car`).
//!
//! Whoever comes out in front of one too late for it to stop, it brakes for and goes round, where there is a
//! way round; on two wheels it goes round whoever stands there too. With no way left it runs into them
//! (`World::car_hits`), or goes down first, if it is of a kind that can: its rider is thrown, gets up, is
//! cross, picks it up and rides on.
//!
//! As with a throng, one costs a place on a line: the further from the camera the more seldom it is moved,
//! and only those near the player are solid. Riders are meshes in one pose that go with it, left out far
//! off, its wheels turn as fast as it goes, and on low graphics there are fewer of everything.

use rapier3d::glamx::{Mat4, Quat, Vec2, Vec3};
use rapier3d::prelude::*;

use super::car::keep;
use super::throng::between;
use crate::{DT, Graphics, Passer, World};

/// Metres from the player, over half its length, within which one is solid, and past which it is not.
const SOLID: [f32; 2] = [14.0, 18.0];
/// Out to so many metres from the camera, one is moved every so many steps.
const PACES: [(f32, u64); 3] = [(60.0, 1), (140.0, 2), (f32::MAX, 4)];
/// Metres from the camera to which its riders are drawn.
const RIDERS: f32 = 150.0;
/// Metres it stops short of somebody, and keeps from the one in front.
const SHORT: f32 = 2.0;
/// How far ahead it looks, and how much wider than itself it wants the way.
const AHEAD: f32 = 26.0;
const SPARE: f32 = 0.35;
/// Metres a second gained and lost in a second: getting away, slowing for what it sees, and at the worst.
const GAINS: f32 = 1.8;
const BRAKES: f32 = 3.0;
const HARDEST: f32 = 8.0;
/// Metres a second at which a bend of one metre's radius is taken; more by the root of it.
const BENDS: f32 = 1.5;
/// Metres a second to the side, and how much more of that in a second, going round somebody: on two wheels,
/// on more, and back again after.
const ROUND: [[f32; 2]; 3] = [[2.8, 7.0], [2.2, 6.0], [1.2, 2.5]];
/// Metres to either side of its lane that it goes at most, and how high a bank or a kerb it takes for that.
const WIDEST: f32 = 2.7;
const BANK: f32 = 0.35;
/// Metres a second at which it goes by whoever it went round, on two wheels and on more.
const PAST: [f32; 2] = [4.0, 5.5];
/// One slower than this stays up, and what the road takes off one that slides on its side, in a second.
const SLIPS: f32 = 3.0;
const SCRAPES: f32 = 5.0;
/// Seconds a rider takes to get up, is cross, lifts it and gets on; and metres a second on foot.
const UP: f32 = 1.7;
const CROSS: f32 = 2.8;
const LIFTS: f32 = 1.4;
const MOUNTS: f32 = 0.7;
const AFOOT: f32 = 1.4;

/// A kind of vehicle: its mesh faces +Z and stands on the ground at its origin.
pub struct Vehicle {
    pub mesh: usize,
    /// What of it is seen through, as `Look::Glass`: a mesh about the same origin.
    pub glass: Option<usize>,
    /// Half its width, height and length.
    pub half: Vec3,
    /// Metres between its axles, which are as far before its middle as behind it.
    pub axles: f32,
    /// Metres a second on a straight.
    pub speed: f32,
    /// How far it leans into a bend, in radians for a turn of one radian a second at full speed: 0 for all
    /// that is on more than two wheels.
    pub leans: f32,
    /// For one that can go down, the rounds its rider has for being cross, and for lifting it from its side
    /// from the first of it to the last; they walk by `Passer::gait`. Only one with one rider ever does.
    pub falls: Option<[usize; 2]>,
    /// Bodies that sit in it: whose, and which of their rounds' first pose. Their origin is the vehicle's.
    pub riders: Vec<(usize, usize)>,
    /// What turns as it goes, a mesh about its own middle: an axle with its wheels, or a wheel. And where in
    /// the vehicle that middle is, as high as the wheel is round.
    pub wheels: Vec<(usize, Vec3)>,
}

struct Lane {
    points: Vec<Vec2>,
    /// The metres of it at each point, and all of it.
    miles: Vec<f32>,
    long: f32,
    /// Whether it ends at its last point, and does not go on to its first.
    ends: bool,
}

impl Lane {
    fn of(points: Vec<Vec2>, ends: bool) -> Lane {
        let mut long = 0.0;
        let n = points.len();
        let miles = (0..n).map(|i| (long, long += if ends && i + 1 == n { 0.0 } else { points[i].distance(points[(i + 1) % n]) }).0).collect();
        Lane { points, miles, long, ends }
    }

    /// A closed one, with points close enough together for one that is sent to turn off or stop anywhere along it.
    fn round(points: Vec<Vec2>) -> Lane {
        let ends = points.iter().zip(points.iter().cycle().skip(1));
        let close = ends.flat_map(|(&a, &b)| {
            let parts = (a.distance(b) / 5.0).ceil().max(1.0);
            (0..parts as usize).map(move |k| a.lerp(b, k as f32 / parts))
        });
        Lane::of(close.collect(), false)
    }

    /// So many metres from its start, by the way it goes.
    fn on(&self, along: f32) -> f32 {
        if self.ends { along.clamp(0.0, self.long) } else { along.rem_euclid(self.long) }
    }

    fn at(&self, along: f32) -> Vec2 {
        let along = self.on(along);
        let i = self.miles.partition_point(|&m| m <= along).clamp(1, self.points.len());
        let (a, b) = (self.points[i - 1], self.points[i % self.points.len()]);
        if self.ends && i == self.points.len() {
            return a;
        }
        let next = self.miles.get(i).copied().unwrap_or(self.long);
        a.lerp(b, ((along - self.miles[i - 1]) / (next - self.miles[i - 1]).max(1e-4)).clamp(0.0, 1.0))
    }

    /// The way it goes there, and what is to the left of that.
    fn way(&self, along: f32) -> (Vec2, Vec2) {
        let on = (self.at(along + 0.5) - self.at(along - 0.5)).normalize_or(Vec2::Y);
        (on, Vec2::new(on.y, -on.x))
    }
}

/// Somebody or something in the way: where, how wide, which of the vehicles it is of, and whether it keeps to its
/// lane there, where only one that is off its round minds it.
struct Bar {
    at: Vec2,
    wide: f32,
    of: usize,
    keeps: bool,
}

/// A way off its round, for one that was sent: at so many metres a second at most, and then to wait there. Or back
/// onto it: so many metres on, it is so many metres along its round.
struct Trip {
    lane: Lane,
    speed: f32,
    back: Option<(f32, f32)>,
}

/// What the others need to know of one.
struct Taken {
    lane: usize,
    along: f32,
    half: Vec3,
    at: Vec2,
    way: Vec2,
}

/// One on its side, and what its rider is about.
struct Down {
    stage: Stage,
    /// Seconds of that.
    t: f32,
    /// 1 on its left side and -1 on its right, and how far it has turned about as it slid.
    side: f32,
    spun: f32,
    /// Who it went down for.
    cause: Vec2,
    /// Its rider on foot: where, which way they face, how far through their round, and how they were drawn
    /// as they began to get on.
    at: Vec3,
    yaw: f32,
    phase: f32,
    was: Vec<Mat4>,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Thrown,
    Rises,
    Cross,
    Walks,
    Lifts,
    Mounts,
}

impl Down {
    fn turn_to(&mut self, yaw: f32) {
        self.yaw += turn(self.yaw, yaw) * (7.0 * DT).min(1.0);
    }

    /// Where its rider is and how they are bent, for one who is not the engine's just now: `stands` is where
    /// the vehicle is.
    fn drawn(&self, kind: &Vehicle, riders: &[Passer], stands: Pose) -> Option<(Pose, Vec<Mat4>)> {
        let ([cross, lift], &(who, sits)) = (kind.falls?, kind.riders.first()?);
        let body = &riders[who];
        let at = Pose::from_parts(self.at, Quat::from_rotation_y(self.yaw));
        match self.stage {
            Stage::Thrown | Stage::Rises => None,
            Stage::Cross => Some((at, body.posed(cross, self.phase))),
            Stage::Walks => Some((at, body.posed(body.gait.0, self.phase))),
            Stage::Lifts => Some((at, body.through(lift, self.t / LIFTS))),
            Stage::Mounts => {
                let on = (self.t / MOUNTS).min(1.0);
                let on = on * on * (3.0 - 2.0 * on);
                Some((Pose::from_parts(at.translation.lerp(stands.translation, on), at.rotation.slerp(stands.rotation, on)), between(&self.was, &body.still(sits), on)))
            }
        }
    }
}

/// How one is getting on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Going {
    On,
    /// Round somebody who is in its way.
    Round,
    /// On its side, its rider thrown; that one on their feet and cross; and busy getting it up again.
    Down,
    Cross,
    Mends,
}

struct One {
    names: Vec<String>,
    /// Where they were last among the things.
    things: Vec<usize>,
    kind: usize,
    lane: usize,
    along: f32,
    speed: f32,
    pull: f32,
    yaw: f32,
    lean: f32,
    /// Metres its wheels have gone.
    gone: f32,
    at: Vec3,
    /// Seconds it has stood for somebody.
    waited: f32,
    /// Metres to the left of its lane, and how fast that grows; and whether it is on its way round somebody.
    aside: f32,
    drift: f32,
    round: bool,
    /// Near enough for how it goes down to be seen.
    close: bool,
    down: Option<Down>,
    body: Option<ColliderHandle>,
    trip: Option<Trip>,
    /// Whoever was in it is out of it.
    empty: bool,
}

/// One of them as it is now, for its sounds and for whoever is to mind it.
#[derive(Clone, Copy, Debug)]
pub struct Underway {
    pub kind: usize,
    pub at: Vec3,
    pub yaw: f32,
    pub speed: f32,
    /// How hard its engine pulls, 0 to 1, and the seconds it has been held up.
    pub pull: f32,
    pub waited: f32,
    pub going: Going,
}

/// All of them. The game keeps it, and steps it once a step.
pub struct Convoy {
    kinds: Vec<Vehicle>,
    riders: Vec<Passer>,
    name: String,
    /// The lanes with rounds first, so many, and then those that only one that is sent goes by.
    lanes: Vec<Lane>,
    used: usize,
    ones: Vec<One>,
    /// How many of them there are on high graphics, and what share of those on low.
    pub most: usize,
    pub low: f32,
    shown: usize,
    /// How many times one went round somebody, and one went down.
    rounds: u32,
    falls: u32,
}

fn flat(p: Vec3) -> Vec2 {
    Vec2::new(p.x, p.z)
}

fn turn(from: f32, to: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (to - from + PI).rem_euclid(TAU) - PI
}

impl Convoy {
    /// `lanes` are closed: the last point of each goes on to its first. Lighter copies of every mesh are
    /// made here.
    pub fn new(world: &mut World, kinds: Vec<Vehicle>, riders: Vec<Passer>, lanes: Vec<Vec<Vec2>>, most: usize) -> Convoy {
        kinds.iter().flat_map(|k| [Some(k.mesh), k.glass].into_iter().flatten().chain(k.wheels.iter().map(|w| w.0))).chain(riders.iter().map(|r| r.mesh)).for_each(|mesh| world.thin_far_off(mesh));
        let lanes: Vec<Lane> = lanes.into_iter().map(Lane::round).collect();
        Convoy { kinds, riders, name: "vehicle".into(), used: lanes.len(), lanes, ones: Vec::new(), most, low: 0.5, shown: 0, rounds: 0, falls: 0 }
    }

    /// What they are called, with a number after it, where a world has more than one convoy. Say it before the first.
    pub fn called(mut self, name: &str) -> Convoy {
        self.name = name.into();
        self
    }

    /// Closed lanes that nothing has its round on: side streets, for those that are sent (`send`).
    pub fn byways(&mut self, lanes: Vec<Vec<Vec2>>) {
        self.lanes.extend(lanes.into_iter().filter(|l| l.len() > 2).map(Lane::round));
    }

    /// One more, so many metres along a lane. Those added first are the ones there are when there are few.
    pub fn add(&mut self, world: &mut World, kind: usize, lane: usize, along: f32) {
        if self.kinds.get(kind).is_none() || self.lanes[..self.used].get(lane).is_none_or(|l| l.points.len() < 3 || l.long < 10.0) {
            return world.mistake(format!("Convoy::add: there is no kind {kind} or no lane {lane} long enough"));
        }
        let n = self.ones.len();
        let (mut names, mut things) = (vec![format!("{}{n}", self.name)], Vec::new());
        world.add_static(&names[0], self.kinds[kind].mesh, Mat4::from_scale(Vec3::ZERO), None);
        things.push(world.things.len() - 1);
        if let Some(glass) = self.kinds[kind].glass {
            let name = format!("{}{n}_glass", self.name);
            world.add_static(&name, glass, Mat4::from_scale(Vec3::ZERO), None);
            world.set_look(&name, crate::Look::Glass);
            // whoever sits behind it is seen through it, and not in it
            world.allow("through", &name);
            names.push(name);
            things.push(world.things.len() - 1);
        }
        for (k, &(who, _)) in self.kinds[kind].riders.iter().enumerate() {
            let name = format!("{}{n}_rider{k}", self.name);
            // they are carried: their legs are meant to be still
            world.allow("gait", &name);
            world.add_static(&name, self.riders[who].mesh, Mat4::from_scale(Vec3::ZERO), None);
            names.push(name);
            things.push(world.things.len() - 1);
        }
        for (k, &(mesh, _)) in self.kinds[kind].wheels.iter().enumerate() {
            names.push(format!("{}{n}_wheel{k}", self.name));
            world.add_static(&names[names.len() - 1], mesh, Mat4::from_scale(Vec3::ZERO), None);
            things.push(world.things.len() - 1);
        }
        self.ones.push(One { names, things, kind, lane, along, speed: 0.0, pull: 0.0, yaw: 0.0, lean: 0.0, gone: 0.0, at: Vec3::ZERO, waited: 0.0, aside: 0.0, drift: 0.0, round: false, close: false, down: None, body: None, trip: None, empty: false });
    }

    /// Off its round, by the lanes there are and from one to another where they meet, to where they come nearest
    /// to `to`, and to wait there; at so many metres a second at most. It goes round what is in its way where it can.
    /// Told again, it goes there from where it is. False if there is no way.
    pub fn send(&mut self, n: usize, to: Vec3, speed: f32) -> bool {
        self.sets_out(n, speed, false, |one, _| flat(to).distance(one))
    }

    /// One that was sent stops as soon as it can, and waits there. False if it is on its round.
    pub fn halt(&mut self, n: usize) -> bool {
        let Some(one) = self.ones.get_mut(n) else { return false };
        let Some(trip) = &mut one.trip else { return false };
        let stops = one.along + one.speed * one.speed / (2.0 * BRAKES) + self.kinds[one.kind].axles * 0.5 + 0.5;
        (trip.back, trip.lane.long) = (None, trip.lane.long.min(stops));
        true
    }

    /// Back to its round, and on.
    pub fn recall(&mut self, n: usize) {
        let Some(lane) = self.ones.get(n).filter(|o| o.trip.is_some()).map(|o| o.lane) else { return };
        let speed = self.kinds[self.ones[n].kind].speed;
        self.sets_out(n, speed, true, |_, of| if of == lane { 0.0 } else { f32::MAX });
    }

    /// Put one that is out of sight and far from `to` on a lane no nearer than `off` metres to it, where it is out of
    /// sight as well: as for one that is called from the other end of the place and would take too long. False, and
    /// nothing done, if it is in view, near enough already, or there is no such spot.
    pub fn bring(&mut self, world: &World, n: usize, to: Vec3, off: f32) -> bool {
        let (eye, look) = world.games_camera();
        let look = (look - eye).normalize_or(Vec3::Z);
        let hidden = |at: Vec3| {
            let line = at + Vec3::Y - eye;
            let far = line.length();
            line.dot(look) < far * 0.3 || world.first_hit(eye, line, far).is_some_and(|(_, met)| met < far - 6.0)
        };
        let far = |p: Vec2| p.distance(flat(to));
        if !self.ones.get(n).is_some_and(|o| o.down.is_none() && far(flat(o.at)) > off * 1.3 && hidden(o.at)) {
            return false;
        }
        let free = |p: Vec2| self.ones.iter().enumerate().all(|(k, o)| k == n || flat(o.at).distance(p) > 10.0);
        let mut spots: Vec<(usize, f32, Vec2)> = self.lanes[..self.used].iter().enumerate().flat_map(|(l, lane)| lane.points.iter().zip(&lane.miles).map(move |(&p, &along)| (l, along, p))).filter(|s| far(s.2) >= off).collect();
        // (rather on a lane that goes there than on the one beside it that comes from there)
        let off = |&(l, along, p): &(usize, f32, Vec2)| far(p) - 15.0 * (self.lanes[l].at(along + 1.0) - p).normalize_or_zero().dot((flat(to) - p).normalize_or_zero());
        spots.sort_by(|a, b| off(a).total_cmp(&off(b)));
        let there = |p: Vec2| Vec3::new(p.x, world.height_at(p.x, p.y).unwrap_or(to.y), p.y);
        let Some(&(lane, along, _)) = spots.iter().find(|s| free(s.2) && hidden(there(s.2))) else { return false };
        let kind = &self.kinds[self.ones[n].kind];
        let one = &mut self.ones[n];
        (one.lane, one.along, one.speed, one.trip) = (lane, along, kind.speed, None);
        (one.aside, one.drift, one.lean) = (0.0, 0.0, 0.0);
        one.yaw = one.put(world, kind, &self.lanes[lane], 0.0);
        true
    }

    /// Whether it stands where it was sent.
    pub fn waits(&self, n: usize) -> bool {
        self.ones.get(n).is_some_and(|o| o.trip.as_ref().is_some_and(|t| t.back.is_none() && t.lane.long - o.along < SHORT * 2.0) && o.speed < 0.3)
    }

    /// Whether anybody is in it: those who were are not drawn while they are out.
    pub fn crew(&mut self, n: usize, aboard: bool) {
        if let Some(one) = self.ones.get_mut(n) {
            one.empty = !aboard;
        }
    }

    /// The nearest way by the lanes from where it is to the point of them that is least `far` by where it is and
    /// of which lane, or the first of those that are nought; and to go `on` along that lane, as its round, or stay.
    // ponytail: every point of every lane is looked at as one sets out, which is a few thousand; keep the links
    // between lanes if many are sent at once.
    fn sets_out(&mut self, n: usize, speed: f32, on: bool, far: impl Fn(Vec2, usize) -> f32) -> bool {
        const MEETS: f32 = 7.0;
        let Some(one) = self.ones.get(n) else { return false };
        let (here, way) = (flat(one.at), Vec2::new(one.yaw.sin(), one.yaw.cos()));
        let nodes: Vec<(usize, usize, Vec2)> = self.lanes.iter().enumerate().flat_map(|(l, lane)| lane.points.iter().enumerate().map(move |(i, &p)| (l, i, p))).collect();
        let first: Vec<usize> = self.lanes.iter().scan(0, |sum, l| Some(std::mem::replace(sum, *sum + l.points.len()))).collect();
        let mut near = std::collections::HashMap::<(i32, i32), Vec<usize>>::new();
        let cell = |p: Vec2| ((p.x / MEETS).floor() as i32, (p.y / MEETS).floor() as i32);
        nodes.iter().enumerate().for_each(|(k, node)| near.entry(cell(node.2)).or_default().push(k));
        // far enough before it to have its wheels straight till then, and going its way
        let axles = self.kinds[one.kind].axles;
        let ahead = |k: &usize| {
            let (l, i, p) = nodes[*k];
            let on = (self.lanes[l].at(self.lanes[l].miles[i] + 1.0) - p).normalize_or_zero();
            let off = p - here;
            off.length() + if off.dot(way) < axles * 2.5 { 30.0 } else { 0.0 } + (1.0 - on.dot(way)) * 15.0
        };
        let Some(start) = (0..nodes.len()).min_by(|a, b| ahead(a).total_cmp(&ahead(b))) else { return false };
        let reach = |k: usize| far(nodes[k].2, nodes[k].0);
        let least = (0..nodes.len()).map(reach).fold(f32::MAX, f32::min);
        if least == f32::MAX {
            return false;
        }
        let mut gone = vec![f32::MAX; nodes.len()];
        let mut from = vec![usize::MAX; nodes.len()];
        let mut next = std::collections::BinaryHeap::from([(std::cmp::Reverse(0u32), start)]);
        gone[start] = 0.0;
        let mut end = None;
        while let Some((std::cmp::Reverse(at), k)) = next.pop() {
            if reach(k) <= least + 0.5 {
                end = Some(k);
                break;
            }
            if at as f32 > gone[k] * 10.0 + 1.0 {
                continue;
            }
            let (l, i, p) = nodes[k];
            let on = first[l] + (i + 1) % self.lanes[l].points.len();
            let (x, z) = cell(p);
            // (crossing from one lane to another costs what turning there takes, and right round more: there may be a
            // strip between the two)
            let ways = |k: usize| self.lanes[nodes[k].0].way(self.lanes[nodes[k].0].miles[nodes[k].1]).0;
            let others = (-1..=1).flat_map(|a| (-1..=1).map(move |b| (x + a, z + b))).filter_map(|c| near.get(&c)).flatten().map(|&j| (j, p.distance(nodes[j].2))).filter(|&(j, off)| off < MEETS && nodes[j].0 != l || off > 1.0 && off < MEETS && j.abs_diff(k) > 8);
            for (j, cost) in others.map(|(j, off)| (j, off + if ways(j).dot(ways(k)) < -0.5 { 45.0 } else { 8.0 })).chain([(on, p.distance(nodes[on].2))]) {
                if gone[k] + cost < gone[j] {
                    (gone[j], from[j]) = (gone[k] + cost, k);
                    next.push((std::cmp::Reverse((gone[j] * 10.0) as u32), j));
                }
            }
        }
        let Some(mut k) = end else { return false };
        // some way along its round, to have all its wheels on that before it is on it again
        let (round, i, _) = nodes[k];
        let next = |by: usize| self.lanes[round].points[(i + by) % self.lanes[round].points.len()];
        let mut points: Vec<Vec2> = if on { vec![next(3), next(2), next(1), nodes[k].2] } else { vec![nodes[k].2] };
        while from[k] != usize::MAX {
            k = from[k];
            points.push(nodes[k].2);
        }
        // from behind it, where its hind wheels are
        points.extend([here + way * axles * 2.0, here - way * axles]);
        points.reverse();
        points.dedup_by(|a, b| a.distance(*b) < 0.3);
        // the corners taken off, twice, but for its ends
        for _ in 0..2 {
            let (a, z) = (points[0], points[points.len() - 1]);
            points = [a].into_iter().chain(points.windows(2).flat_map(|w| [w[0].lerp(w[1], 0.25), w[0].lerp(w[1], 0.75)])).chain([z]).collect();
        }
        let lane = Lane::of(points, true);
        // (the middle of a piece is where it was when the corners are off)
        let (a, b) = (next(1), next(2));
        let back = on.then(|| {
            let middle = (a + b) * 0.5;
            let off = |k: &usize| lane.points[*k].distance(middle);
            let near = (0..lane.points.len()).rev().take(16).min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(0);
            let onward = (middle - lane.points[near]).dot((b - a).normalize_or_zero());
            (lane.miles[near] + onward, self.lanes[round].miles[(i + 1) % self.lanes[round].points.len()] + a.distance(b) * 0.5)
        });
        let one = &mut self.ones[n];
        (one.along, one.aside, one.drift) = (axles, 0.0, 0.0);
        one.trip = Some(Trip { lane, speed, back });
        true
    }

    /// How many there are to be with the graphics as they are.
    pub fn wanted(&self, world: &World) -> usize {
        let most = self.most.min(self.ones.len());
        if world.graphics == Graphics::Low { (most as f32 * self.low).round() as usize } else { most }
    }

    /// Those who are there, in the order they were added: the first is `vehicle0`, its rider `vehicle0_rider0`, if they are not `called` anything else.
    pub fn passing(&self) -> impl Iterator<Item = Underway> + '_ {
        self.ones[..self.shown].iter().map(|o| Underway { kind: o.kind, at: o.at, yaw: o.yaw, speed: o.speed, pull: o.pull, waited: o.waited, going: o.going() })
    }

    /// Where they are, which way they face and how fast they go, as `Throng::step` takes them. One that has
    /// stopped for somebody would go on, so that they get out of its way.
    pub fn places(&self) -> Vec<(Vec2, f32, f32)> {
        self.passing().map(|p| (flat(p.at), p.yaw, if p.waited > 0.0 { p.speed.max(0.6) } else { p.speed })).collect()
    }

    /// Move them on, and stop them for the player, for every walker, for cars and for `others`. Call it once
    /// each step, not while the game is paused.
    pub fn step(&mut self, world: &mut World, others: impl IntoIterator<Item = Vec3>) {
        let wanted = self.wanted(world);
        let (eye, look) = world.games_camera();
        let look = (look - eye).normalize_or(Vec3::Z);
        let player = world.player_motion().map(|m| m.feet);
        let mut bars: Vec<Bar> = world.walkers_afoot().into_iter().chain(others).map(|p| Bar { at: flat(p), wide: 0.3, of: usize::MAX, keeps: false }).collect();
        for (at, facing, _) in world.car_places() {
            bars.extend([-1.3, 0.0, 1.3].map(|k| Bar { at: at + Vec2::new(facing.sin(), facing.cos()) * k, wide: 1.0, of: usize::MAX, keeps: false }));
        }
        // and those of its own kind that are out of their lane, with whoever came off one
        for (of, o) in self.ones.iter().enumerate().take(self.shown) {
            let out = o.aside.abs() > 0.5 || o.down.is_some() || o.trip.is_some();
            bars.push(Bar { at: flat(o.at), wide: self.kinds[o.kind].half.x + 0.2, of, keeps: !out });
            bars.extend(o.down.as_ref().filter(|d| d.stage != Stage::Mounts).map(|d| Bar { at: flat(d.at), wide: 0.4, of, keeps: false }));
        }
        let taken: Vec<Taken> = self.ones.iter().take(wanted).map(|o| Taken { lane: if o.trip.is_some() { usize::MAX } else { o.lane }, along: o.along, half: self.kinds[o.kind].half, at: flat(o.at), way: Vec2::new(o.yaw.sin(), o.yaw.cos()) * o.speed }).collect();
        let struck: Vec<(String, Vec3)> = world.car_hits().iter().map(|h| (h.what.clone(), h.way)).collect();
        let frame = world.frame();
        let (mut waiting, mut moved, mut longest) = (0, 0, 0.0f32);
        for (i, one) in self.ones.iter_mut().enumerate() {
            let kind = &self.kinds[one.kind];
            if i >= wanted {
                if i < self.shown || frame <= 1 {
                    one.leave(world, kind);
                }
                continue;
            }
            let fresh = i >= self.shown;
            let far = one.at.distance(eye);
            one.close = far < PACES[0].0;
            let seen = far < 25.0 || (one.at - eye).dot(look) > far * 0.2;
            // (a solid one every step, or it would come on without its wheels between two of them)
            let every = if one.body.is_some() { 1 } else { PACES.iter().find(|p| far < p.0).map_or(1, |p| p.1) * if seen { 1 } else { 2 } };
            if let Some(hit) = struck.iter().find(|h| h.0 == one.names[0] && one.can_fall(kind)) {
                one.fall(world, kind, flat(one.at - hit.1), hit.1);
            }
            if fresh || one.down.is_some() || (frame + i as u64).is_multiple_of(every) {
                let was = (one.round, one.down.is_some());
                let trip = one.trip.take();
                let lane = trip.as_ref().map_or(&self.lanes[one.lane], |t| &t.lane);
                if one.down.is_some() {
                    one.mend(world, kind, lane, &self.riders);
                } else {
                    one.go(world, kind, lane, trip.as_ref().map(|t| (t.speed, t.back.is_none())), DT * every as f32, &bars, &taken, i, fresh);
                }
                match trip {
                    Some(Trip { back: Some((end, along)), .. }) if one.along >= end => one.along = self.lanes[one.lane].on(along + one.along - end),
                    trip => one.trip = trip,
                }
                self.rounds += u32::from(one.round && !was.0);
                self.falls += u32::from(one.down.is_some() && !was.1);
                one.stand(world, kind, &self.riders, far);
                moved += 1;
            }
            waiting += usize::from(one.waited > 0.0);
            longest = longest.max(one.waited);
            let near = player.map_or(f32::MAX, |p| p.distance(one.at) - kind.half.z);
            // (one that has gone down is not till its rider is up, who would stand on it, and the player clear of it)
            let clear = one.down.as_ref().is_none_or(|d| !matches!(d.stage, Stage::Thrown | Stage::Rises) && near > 0.4);
            if one.body.is_none() && near < SOLID[0] && clear {
                one.solid(world, kind);
            } else if one.body.is_some() && near > SOLID[1] {
                one.soft(world);
            }
        }
        self.shown = wanted;
        let solid = self.ones.iter().filter(|o| o.body.is_some()).count();
        for (what, much) in [("shown", wanted), ("solid", solid), ("waiting", waiting), ("moved", moved), ("rounds", self.rounds as usize), ("falls", self.falls as usize)] {
            world.report(&format!("convoy.{what}"), much as f32);
        }
        world.report("convoy.waited", longest);
    }
}

impl One {
    fn find(&mut self, world: &World, k: usize) -> Option<usize> {
        if world.things.get(self.things[k]).is_none_or(|t| t.name != self.names[k]) {
            self.things[k] = world.things.iter().position(|t| t.name == self.names[k])?;
        }
        Some(self.things[k])
    }

    fn going(&self) -> Going {
        match self.down.as_ref().map(|d| d.stage) {
            None if self.round => Going::Round,
            None => Going::On,
            Some(Stage::Thrown | Stage::Rises) => Going::Down,
            Some(Stage::Cross) => Going::Cross,
            Some(_) => Going::Mends,
        }
    }

    fn can_fall(&self, kind: &Vehicle) -> bool {
        kind.falls.is_some() && kind.riders.len() == 1 && self.close && self.down.is_none()
    }

    #[allow(clippy::too_many_arguments)]
    fn go(&mut self, world: &mut World, kind: &Vehicle, lane: &Lane, trip: Option<(f32, bool)>, dt: f32, bars: &[Bar], taken: &[Taken], me: usize, fresh: bool) {
        let here = lane.at(self.along);
        let nose = kind.half.z;
        // who is about, by the lane: metres on from the middle of it, metres to the left of the lane, and how
        // near to its own line that may be
        let near: Vec<&Bar> = bars.iter().filter(|b| b.of != me && !(b.keeps && trip.is_none()) && b.at.distance(here) < AHEAD + nose).collect();
        let mut seen: Vec<(f32, f32, f32, Vec2)> = Vec::new();
        if !near.is_empty() {
            let back = nose + 1.0;
            let line: Vec<(f32, Vec2)> = (0..=((AHEAD + nose + back) / 0.8) as usize).map(|k| k as f32 * 0.8 - back).map(|on| (on, lane.at(self.along + on))).collect();
            seen.extend(near.iter().filter_map(|b| {
                let &(on, p) = line.iter().min_by(|a, c| a.1.distance_squared(b.at).total_cmp(&c.1.distance_squared(b.at)))?;
                (p.distance(b.at) < WIDEST * 2.0 + b.wide).then(|| {
                    let (way, left) = lane.way(self.along + on);
                    (on + (b.at - p).dot(way), (b.at - p).dot(left), b.wide, b.at)
                })
            }));
        }
        let keeps = kind.half.x + SPARE;
        // the metres before its nose that are free of them, so far to the left of the lane (one beside its flank
        // does not hold it up)
        let free = |aside: f32| seen.iter().filter(|s| s.0 > nose - 0.6 && (s.1 - aside).abs() < keeps + s.2).map(|s| (s.0 - s.2 - nose).max(0.0)).fold(f32::MAX, f32::min);
        // back to its lane once whoever it went round is behind it
        let (low, high) = (self.aside.min(0.0), self.aside.max(0.0));
        let back = seen.iter().all(|s| s.0 < -nose - 0.5 || s.1 + s.2 + keeps < low || s.1 - s.2 - keeps > high);
        let mut to = if back { 0.0 } else { self.aside };
        let mut clear = free(to);
        let two = kind.leans > 0.0;
        let quick = ROUND[usize::from(!two)];
        let [side, grip] = if back && clear == f32::MAX { ROUND[2] } else { quick };
        let stops = self.speed * self.speed / (2.0 * HARDEST) + 0.4;
        let late = clear < stops;
        let mut past = f32::MAX;
        self.round = !back && self.aside.abs() > 0.3;
        // (one on more wheels only where it would have to brake as hard as it can)
        if clear < f32::MAX && (two || clear < stops * 1.7) {
            let gap = clear;
            // how far to that side it gets before it is there
            let gets = |sign: f32| {
                let t = gap / self.speed.max(1.0);
                let gone = self.drift * sign;
                let gains = ((quick[0] - gone) / quick[1]).clamp(0.0, t);
                gone * gains + 0.5 * quick[1] * gains * gains + quick[0] * (t - gains)
            };
            let off = |aside: f32| (aside - self.aside - self.drift * 0.3).abs();
            let sides = seen.iter().filter(|s| s.0 > nose - 0.6 && s.0 < gap + nose + 8.0).flat_map(|s| [1.0, -1.0].map(|sign| (s.1 + sign * (keeps + s.2 + 0.1), s.1 + sign * (kind.half.x + s.2 + 0.05))));
            let best = sides
                .filter(|&(aside, touches)| {
                    let sign = (aside - self.aside).signum();
                    aside.abs() < WIDEST && free(aside) > gap + 6.0 && (touches - self.aside) * sign < gets(sign) && self.way_round(world, kind, lane, aside, gap, taken, me)
                })
                .min_by(|a, b| off(a.0).total_cmp(&off(b.0)));
            if let Some((aside, _)) = best {
                (to, clear, self.round) = (aside, free(aside), true);
                past = (PAST[usize::from(!two)].powi(2) + 2.0 * BRAKES * gap).sqrt();
            } else if late && self.speed > SLIPS && self.can_fall(kind) {
                let cause = seen.iter().filter(|s| s.0 > nose - 0.6).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(here, |s| s.3);
                let (on, left) = lane.way(self.along);
                let way = on * self.speed + left * self.drift;
                return self.fall(world, kind, cause, Vec3::new(way.x, 0.0, way.y));
            }
        }
        let somebody = clear < f32::MAX;
        for (k, other) in taken.iter().enumerate() {
            let gap = (other.along - self.along).rem_euclid(lane.long);
            if k != me && trip.is_none() && other.lane == self.lane && gap < lane.long * 0.5 {
                clear = clear.min((gap - other.half.z - nose).max(0.0));
            }
        }
        // the sharpest bend it comes to while it could still slow for it
        let heading = |along: f32| {
            let on = lane.at(along + 1.0) - lane.at(along - 1.0);
            on.x.atan2(on.y)
        };
        let mut want = trip.map_or(kind.speed, |t| t.0).min(past);
        // one that is sent somewhere hurries, and in the bends too
        let sent = trip.is_some_and(|t| t.1);
        let (bends, gains) = if sent { (BENDS * 1.6, GAINS * 2.0) } else { (BENDS, GAINS) };
        if sent {
            want = want.min((2.0 * BRAKES * (lane.long - self.along - 0.5).max(0.0)).sqrt());
        }
        for k in 0..5 {
            let on = k as f32 * 3.0;
            let bend = turn(heading(self.along + on), heading(self.along + on + 3.0)).abs() / 3.0;
            want = want.min(((bends * bends / bend.max(1e-3)) + 2.0 * BRAKES * on * 0.5).sqrt());
        }
        want = want.min((2.0 * BRAKES * (clear - SHORT).max(0.0)).sqrt());
        if want < 0.3 {
            want = 0.0;
        }
        let was = self.speed;
        let brakes = if clear < SHORT || late { HARDEST } else { BRAKES * 1.6 };
        self.speed += (want - self.speed).clamp(-brakes * dt, gains * dt);
        self.pull = ((self.speed - was) / (gains * dt)).clamp(0.0, 1.0);
        self.waited = if somebody && self.speed < 0.2 { self.waited + dt } else { 0.0 };
        self.along = lane.on(self.along + self.speed * dt);
        self.gone += self.speed * dt;
        // to the side only as fast as its wheels take it there
        let side = side.min(self.speed * 0.7);
        self.drift += (((to - self.aside) * 6.0).clamp(-side, side) - self.drift).clamp(-grip * dt, grip * dt);
        self.aside += self.drift * dt;
        if to == 0.0 && self.aside.abs() < 0.01 {
            (self.aside, self.drift) = (0.0, 0.0);
        }
        let yaw = self.put(world, kind, lane, self.drift / self.speed.max(2.0));
        let turned = if fresh { 0.0 } else { turn(self.yaw, yaw) / dt };
        self.yaw = yaw;
        let lean = (-turned * kind.leans * self.speed / kind.speed.max(1.0)).clamp(-0.45, 0.45);
        self.lean += (lean - self.lean) * (5.0 * dt).min(1.0);
    }

    /// On the road as far to the left of its lane as it is now, going `bend` to the left for each metre on:
    /// gives which way it faces.
    fn put(&mut self, world: &World, kind: &Vehicle, lane: &Lane, bend: f32) -> f32 {
        let ends = [0.5, -0.5].map(|s| {
            let on = s * kind.axles;
            let p = lane.at(self.along + on);
            if self.aside == 0.0 { p } else { p + lane.way(self.along + on).1 * (self.aside + on * bend) }
        });
        let ends = ends.map(|p| Vec3::new(p.x, world.height_at(p.x, p.y).unwrap_or(self.at.y), p.y));
        let on = ends[0] - ends[1];
        self.at = (ends[0] + ends[1]) * 0.5;
        // over a crest its springs lift it: the ground between the axles is no higher than its middle
        self.at.y = self.at.y.max(world.height_at(self.at.x, self.at.z).unwrap_or(self.at.y) - 0.01);
        on.x.atan2(on.z)
    }

    /// Whether there is a way by whoever is `gap` metres before its nose, `aside` to the left of its lane: no
    /// wall, no bank, and none of the others there or on their way.
    #[allow(clippy::too_many_arguments)]
    fn way_round(&self, world: &World, kind: &Vehicle, lane: &Lane, aside: f32, gap: f32, taken: &[Taken], me: usize) -> bool {
        let (on, left) = lane.way(self.along);
        let past = self.speed.max(PAST[1]);
        let busy = taken.iter().enumerate().any(|(k, o)| {
            let off = o.at - flat(self.at);
            let (far, across, closing) = (off.dot(on), off.dot(left) + self.aside, past - o.way.dot(on));
            k != me && far > -kind.half.z - o.half.z && (across - aside).abs() < kind.half.x + o.half.x + SPARE && far - kind.half.z - o.half.z < gap + 3.0 + closing.max(0.0) * 1.5
        });
        let on_ground = |along: f32, aside: f32| {
            let p = lane.at(along) + lane.way(along).1 * aside;
            Vec3::new(p.x, world.height_at(p.x, p.y).unwrap_or(self.at.y), p.y)
        };
        let there = self.along + kind.half.z + gap + 1.0;
        let (from, to) = (on_ground(self.along + kind.half.z + 0.15, self.aside), on_ground(there, aside));
        let out = left * (aside - self.aside).signum() * kind.half.x;
        !busy && (to.y - on_ground(there, 0.0).y).abs() < BANK && [0.0, 1.0].iter().all(|&edge| {
            let from = from + Vec3::new(out.x, 0.0, out.y) * edge + Vec3::Y * 0.6;
            let way = to + Vec3::new(out.x, 0.0, out.y) * edge + Vec3::Y * 0.6 - from;
            world.first_hit(from, way, way.length()).is_none()
        })
    }

    /// Down on its side with this way on, its rider off it, for somebody at `cause`.
    fn fall(&mut self, world: &mut World, kind: &Vehicle, cause: Vec2, way: Vec3) {
        // (its rider would be in what it is solid by)
        if let Some(solid) = self.body.take() {
            world.physics.remove_collider(solid);
        }
        let turned = Quat::from_rotation_y(self.yaw);
        let (on, left) = (turned * Vec3::Z, turned * Vec3::X);
        let side = if (cause - flat(self.at)).dot(flat(left)) > 0.0 { -1.0 } else { 1.0 };
        (self.speed, self.drift) = (way.dot(on), way.dot(left));
        (self.waited, self.pull, self.round) = (0.0, 0.0, false);
        let rider = 1 + usize::from(kind.glass.is_some());
        if let Some(i) = self.find(world, rider) {
            let body = world.things[i].body;
            world.physics.bodies[body].set_body_type(RigidBodyType::KinematicPositionBased, false);
        }
        world.tumble(&self.names[rider], way + left * side * 0.8 + Vec3::Y * 1.2);
        self.down = Some(Down { stage: Stage::Thrown, t: 0.0, side, spun: 0.0, cause, at: self.at, yaw: self.yaw, phase: 0.0, was: Vec::new() });
    }

    /// How far over it lies.
    fn lies(kind: &Vehicle) -> f32 {
        (kind.half.y * 1.1).atan2(kind.half.x)
    }

    /// Where one stands who has hold of it, on the side it lies on, as far over as it is now, and which way they face.
    fn beside(&self, world: &World, kind: &Vehicle, side: f32) -> (Vec3, f32) {
        let left = Quat::from_rotation_y(self.yaw) * Vec3::X * side;
        let (high, wide) = self.lean.abs().sin_cos();
        let at = self.at + left * (kind.half.y * high + kind.half.x * wide + 0.35);
        (at.with_y(world.height_at(at.x, at.z).unwrap_or(at.y)), (-left.x).atan2(-left.z))
    }

    /// Where one stands up who lies at `at`: there, or by the nearest edge of what it covers as it lies on its side.
    fn clear_of(&self, world: &World, kind: &Vehicle, side: f32, at: Vec3) -> Option<Vec3> {
        const ROOM: f32 = 0.35;
        let turned = Quat::from_rotation_y(self.yaw);
        let (on, out) = (turned * Vec3::Z, turned * Vec3::X * side);
        let (along, off) = ((at - self.at).dot(on), (at - self.at).dot(out));
        let (half, near, far) = (kind.half.z + ROOM, -kind.half.x - ROOM, kind.half.y * 2.0 + ROOM);
        let ways = [half - along, half + along, far - off, off - near];
        let least = (0..4).min_by(|&a, &b| ways[a].total_cmp(&ways[b])).unwrap_or(0);
        world.stands_near(at + [on, -on, out, -out][least] * ways[least].max(0.0))
    }

    /// A step of being down: it slides till the road has taken all its way, and lies there till its rider
    /// has it up again.
    fn mend(&mut self, world: &mut World, kind: &Vehicle, lane: &Lane, riders: &[Passer]) {
        let Some(mut down) = self.down.take() else { return };
        let (Some([cross, lift]), Some(&(who, _))) = (kind.falls, kind.riders.first()) else { return };
        let (body, rider) = (&riders[who], self.names[1 + usize::from(kind.glass.is_some())].clone());
        let fast = self.speed.hypot(self.drift);
        if fast > 0.0 {
            let (on, left) = lane.way(self.along);
            let way = on * self.speed + left * self.drift;
            let met = world.first_hit(self.at + Vec3::Y * 0.35, Vec3::new(way.x, 0.0, way.y), kind.half.z).is_some();
            let kept = if met { 0.0 } else { (1.0 - SCRAPES * DT / fast).max(0.0) };
            (self.speed, self.drift) = (self.speed * kept, self.drift * kept);
            self.along = lane.on(self.along + self.speed * DT);
            self.aside += self.drift * DT;
            down.spun += down.side * fast * 0.12 * DT;
        }
        down.t += DT;
        let up = if down.stage == Stage::Lifts { (down.t / LIFTS).min(1.0) } else { f32::from(down.stage == Stage::Mounts) };
        let up = up * up * (3.0 - 2.0 * up);
        let lies = -down.side * One::lies(kind) * (1.0 - up);
        self.lean += (lies - self.lean) * if up > 0.0 { 1.0 } else { (9.0 * DT).min(1.0) };
        self.yaw = self.put(world, kind, lane, 0.0) + down.spun * (1.0 - up);
        let next = match down.stage {
            Stage::Thrown => {
                let now = world.tumbling(&rider);
                down.at = now.map_or(down.at, |n| n.at.translation);
                let still = now.is_none_or(|n| n.still > 0.5) && self.speed == 0.0 && self.drift == 0.0;
                still.then(|| {
                    let stands = self.clear_of(world, kind, down.side, down.at);
                    if world.get_up(&rider, stands, UP) { Stage::Rises } else { Stage::Cross }
                })
            }
            Stage::Rises => {
                let at = world.thing_pose(&rider).unwrap_or(Pose::from_translation(down.at));
                let ahead = at.rotation * Vec3::Z;
                (down.at, down.yaw) = (at.translation, ahead.x.atan2(ahead.z));
                world.rising(&rider).is_none().then_some(Stage::Cross)
            }
            Stage::Cross => {
                let to = down.cause - flat(down.at);
                down.turn_to(to.x.atan2(to.y));
                down.phase += DT / body.rounds.get(cross).map_or(1.0, |r| r.seconds);
                (down.t > CROSS).then_some(Stage::Walks)
            }
            Stage::Walks => {
                let (to, _) = self.beside(world, kind, down.side);
                let way = flat(to - down.at);
                let step = way.clamp_length_max(AFOOT * DT);
                down.at += Vec3::new(step.x, 0.0, step.y);
                down.turn_to(way.x.atan2(way.y));
                down.phase += step.length() / body.rounds.get(body.gait.0).map_or(1.0, |r| r.far.max(0.1));
                (way.length() < 0.05 || down.t > 12.0).then_some(Stage::Lifts)
            }
            Stage::Lifts => {
                let (at, yaw) = self.beside(world, kind, down.side);
                down.at = at;
                down.turn_to(yaw);
                (down.t >= LIFTS).then_some(Stage::Mounts)
            }
            Stage::Mounts => (down.t >= MOUNTS).then_some(Stage::Thrown),
        };
        if down.stage != Stage::Thrown {
            down.at.y = world.height_at(down.at.x, down.at.z).unwrap_or(down.at.y);
        }
        if let Some(next) = next {
            if down.stage == Stage::Mounts {
                (self.speed, self.drift) = (0.0, 0.0);
                return self.seated(world, 1 + usize::from(kind.glass.is_some()));
            }
            if next == Stage::Mounts {
                down.was = body.through(lift, 1.0);
            }
            (down.stage, down.t) = (next, 0.0);
        }
        self.down = Some(down);
    }

    /// Its rider is in their place again, and moved as one who is.
    fn seated(&mut self, world: &mut World, rider: usize) {
        self.soft(world);
        let Some(i) = self.find(world, rider) else { return };
        // (off the engine's hands, if they are still on them)
        world.end_tumble(&self.names[rider]);
        let thing = &mut world.things[i];
        thing.bones.clear();
        let body = thing.body;
        world.physics.bodies[body].set_body_type(RigidBodyType::Fixed, false);
    }

    fn stand(&mut self, world: &mut World, kind: &Vehicle, riders: &[Passer], far: f32) {
        let ends = [1.0, -1.0].map(|s| self.at + Quat::from_rotation_y(self.yaw) * Vec3::Z * kind.axles * 0.5 * s).map(|p| world.height_at(p.x, p.z).unwrap_or(p.y));
        let climb = ((ends[0] - ends[1]) / kind.axles.max(0.1)).atan();
        // one that does not lean has wheels on both sides, and goes with the slope across the road
        let tilt = if kind.leans > 0.0 { self.lean } else {
            let sides = [1.0, -1.0].map(|s| self.at + Quat::from_rotation_y(self.yaw) * Vec3::X * kind.half.x * 0.85 * s).map(|p| world.height_at(p.x, p.z).unwrap_or(p.y));
            ((sides[0] - sides[1]) / (kind.half.x * 1.7).max(0.1)).atan()
        };
        let stands = Pose::from_parts(self.at, Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(-climb) * Quat::from_rotation_z(tilt));
        // on foot its rider is where they have got to, and as they come off the engine has them
        let first = 1 + usize::from(kind.glass.is_some());
        let afoot = self.down.as_ref().map(|d| d.drawn(kind, riders, stands));
        // one that is solid comes to where it stands with the next step, and all that is on it is where it is
        let mut now = stands;
        for k in 0..self.names.len() {
            let Some(i) = self.find(world, k) else { continue };
            let thing = &mut world.things[i];
            thing.moved = true;
            thing.hidden = false;
            // it, its glass if it has any, those in it, and its wheels
            if let Some(wheel) = k.checked_sub(first + kind.riders.len()) {
                let middle = kind.wheels[wheel].1;
                thing.local = Mat4::from_rotation_translation(Quat::from_rotation_x(self.gone / middle.y.max(0.05)), middle);
                world.physics.bodies[thing.body].set_position(now, false);
                continue;
            }
            thing.hidden = k > 0 && far > RIDERS || k >= first && self.empty;
            if let Some(afoot) = afoot.as_ref().filter(|_| k >= first) {
                let Some((at, bones)) = afoot else { continue };
                (thing.bones, thing.local) = (bones.clone(), Mat4::from_quat(riders[kind.riders[k - first].0].turn));
                world.physics.bodies[thing.body].set_position(*at, false);
                continue;
            }
            if k >= first {
                let (who, round) = kind.riders[k - first];
                if thing.bones.is_empty() {
                    thing.bones = riders[who].still(round);
                }
                thing.local = Mat4::from_quat(riders[who].turn);
            } else {
                thing.local = Mat4::IDENTITY;
            }
            let body = &mut world.physics.bodies[thing.body];
            if k == 0 && body.is_kinematic() {
                now = *body.position();
                body.set_next_kinematic_position(stands);
            } else {
                body.set_position(now, false);
            }
        }
    }

    fn solid(&mut self, world: &mut World, kind: &Vehicle) {
        let Some(i) = self.find(world, 0) else { return };
        let (id, body) = (world.name_id(&self.names[0]), world.things[i].body);
        world.physics.bodies[body].set_body_type(RigidBodyType::KinematicPositionBased, false);
        // clear of the ground, which it goes over with its wheels
        let (low, half) = (0.36f32.min(kind.half.y * 0.45), kind.half);
        let shape = SharedShape::cuboid(half.x, half.y - low * 0.5, half.z);
        let collider = ColliderBuilder::new(shape).position(Pose::from_translation(Vec3::Y * (half.y + low * 0.5))).user_data(id as u128).collision_groups(keep::walking_groups()).solver_groups(keep::stepping_groups());
        self.body = Some(world.physics.insert_collider(collider, Some(body)));
        world.cars.pass(&self.names[0], body, kind.half);
    }

    fn soft(&mut self, world: &mut World) {
        if let Some(solid) = self.body.take() {
            world.physics.remove_collider(solid);
        }
        world.cars.passed(&self.names[0]);
        if let Some(i) = self.find(world, 0) {
            let body = &mut world.physics.bodies[world.things[i].body];
            // (where it was to go next is not gone to)
            let at = *body.position();
            body.set_position(at, false);
            body.set_body_type(RigidBodyType::Fixed, false);
        }
    }

    fn leave(&mut self, world: &mut World, kind: &Vehicle) {
        self.soft(world);
        (self.speed, self.waited, self.aside, self.drift, self.round) = (0.0, 0.0, 0.0, 0.0, false);
        (self.trip, self.empty) = (None, false);
        if self.down.take().is_some() {
            self.seated(world, 1 + usize::from(kind.glass.is_some()));
        }
        for k in 0..self.names.len() {
            if let Some(i) = self.find(world, k) {
                (world.things[i].hidden, world.things[i].moved) = (true, true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::ragdoll::tests::person;
    use crate::{Input, Mesh, Terrain};

    /// Flat ground, the player at `feet`, and so many vehicles on a long round whose near side is z = 0.
    fn road(feet: Vec3, count: usize) -> World {
        let (mut world, kind) = car(feet);
        let mut convoy = Convoy::new(&mut world, vec![kind], Vec::new(), vec![round()], count);
        // the first starts at the lane's first point, x = 60, and comes to x = 0 last of all
        (0..count).for_each(|k| convoy.add(&mut world, 0, 0, 230.0 + k as f32 * 30.0));
        world.on_step(move |w| convoy.step(w, []));
        world
    }

    fn round() -> Vec<Vec2> {
        let end = |from: f32, x: f32, z: f32| (0..=8).map(move |k| from + k as f32 * std::f32::consts::PI / 8.0).map(move |a| Vec2::new(x + a.sin() * 15.0, z - a.cos() * 15.0));
        end(0.0, 60.0, 15.0).chain(end(std::f32::consts::PI, -60.0, 15.0)).collect()
    }

    fn car(feet: Vec3) -> (World, Vehicle) {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(200, 2.0, |_, _| 0.0));
        world.add_player(feet, 0.0);
        let mesh = world.add_mesh(Mesh::cuboid(Vec3::new(0.9, 0.7, 2.0), [0.5; 3]));
        let glass = world.add_mesh(Mesh::cuboid(Vec3::new(0.7, 0.3, 0.8), [0.5; 3]));
        let kind = Vehicle { mesh, glass: Some(glass), half: Vec3::new(0.9, 0.7, 2.0), axles: 2.4, speed: 8.0, leans: 0.0, falls: None, riders: Vec::new(), wheels: vec![(glass, Vec3::new(0.0, 0.35, 1.2))] };
        (world, kind)
    }

    /// The same road with one on two wheels, and somebody with bones on it.
    fn bike(feet: Vec3) -> World {
        let (mut world, _) = car(feet);
        let mesh = world.add_mesh(Mesh::cuboid(Vec3::new(0.3, 0.8, 0.9), [0.5; 3]));
        let skin = person(&mut world);
        let mut rider = Passer::new(skin.mesh, Quat::IDENTITY);
        for (high, far) in [(0.0, 0.0), (0.0, 1.4), (0.0, 0.0), (0.0, 0.0)] {
            rider.round(&mut world, &skin, &[vec![Mat4::from_translation(Vec3::Y * high); skin.bones.len()]], 1.0, far);
        }
        rider.gait = (1, 0);
        let kind = Vehicle { mesh, glass: None, half: Vec3::new(0.36, 0.85, 0.95), axles: 1.4, speed: 8.0, leans: 0.3, falls: Some([2, 3]), riders: vec![(0, 0)], wheels: Vec::new() };
        let mut convoy = Convoy::new(&mut world, vec![kind], vec![rider], vec![round()], 1);
        convoy.add(&mut world, 0, 0, 230.0);
        world.on_step(move |w| convoy.step(w, []));
        world
    }

    /// Steps till it is so many metres before x = 0, and then the player is there.
    fn step_out(world: &mut World, before: f32) {
        let (mut last, mut steps) = (f32::MAX, 0);
        loop {
            world.step(&Input::default());
            let now = at(world, "vehicle0").x.abs();
            steps += 1;
            assert!(steps < 2400, "it never comes");
            if now < before && now < last && at(world, "vehicle0").z.abs() < 1.0 {
                break;
            }
            last = now;
        }
        world.move_thing("player", Pose::IDENTITY);
    }

    fn at(world: &World, name: &str) -> Vec3 {
        world.thing_pose(name).unwrap().translation
    }

    #[test]
    fn one_stops_for_whoever_is_on_the_road_and_goes_on_after() {
        let mut world = road(Vec3::ZERO, 1);
        let mut least = f32::MAX;
        for _ in 0..1800 {
            world.step(&Input::default());
            least = least.min(at(&world, "vehicle0").distance(world.player_motion().unwrap().feet));
        }
        assert!((2.6..6.5).contains(&least), "{least}");
        assert_eq!(world.reports["convoy.waiting"], 1.0);
        assert!(world.player_motion().unwrap().feet.length() < 0.2, "nobody is pushed");
        let stood = at(&world, "vehicle0");
        let pane = world.things.iter().find(|t| t.name == "vehicle0_glass").expect("it has its glass");
        assert!(pane.look == crate::Look::Glass && at(&world, "vehicle0_glass").distance(stood) < 0.01, "which goes with it");
        world.move_thing("player", Pose::from_translation(Vec3::new(0.0, 0.0, -9.0)));
        (0..240).for_each(|_| world.step(&Input::default()));
        assert!(at(&world, "vehicle0").distance(stood) > 8.0);
        assert_eq!(world.reports["convoy.waiting"], 0.0);
    }

    #[test]
    fn its_wheels_turn_by_the_ground_it_covers() {
        let mut world = road(Vec3::new(0.0, 0.0, -9.0), 1);
        let mark = |world: &World| {
            let wheel = world.things.iter().find(|t| t.name == "vehicle0_wheel0").expect("it has a wheel");
            // where a point at the front of the wheel is about its middle, seen from the side
            (wheel.local.transform_point3(Vec3::ZERO), wheel.local.transform_vector3(Vec3::Z))
        };
        (0..300).for_each(|_| world.step(&Input::default()));
        let (mut turned, mut gone, mut last) = (0.0, 0.0, (mark(&world).1, at(&world, "vehicle0")));
        let mut solid = 0.0;
        for _ in 0..400 {
            world.step(&Input::default());
            solid += world.reports["convoy.solid"];
            for (part, middle) in [("vehicle0_wheel0", Vec3::new(0.0, 0.35, 1.2)), ("vehicle0_glass", Vec3::ZERO)] {
                let (it, on) = (at(&world, part), world.thing_pose("vehicle0").unwrap().transform_point(middle));
                assert!(it.distance(on) < 1e-3, "{part} is left behind, or ahead: {it} for {on}, solid for {solid} steps");
            }
            let (middle, now) = mark(&world);
            assert!(middle.distance(Vec3::new(0.0, 0.35, 1.2)) < 1e-4);
            // the front of it goes down as it rolls on
            turned += last.0.cross(now).x.asin();
            gone += last.1.distance(at(&world, "vehicle0"));
            last = (now, at(&world, "vehicle0"));
        }
        assert!(solid > 60.0 && gone > 5.0 && (turned * 0.35 - gone).abs() < gone * 0.01, "{turned} for {gone} metres");
    }

    #[test]
    fn one_that_is_sent_goes_by_the_lanes_to_a_place_and_back_to_its_round() {
        let (mut world, kind) = car(Vec3::new(0.0, 0.0, -30.0));
        // a side street, that comes within a few metres of the far side of its round
        let far: Vec<Vec2> = round().into_iter().map(|p| p + Vec2::Y * 35.0).collect();
        let mut convoy = Convoy::new(&mut world, vec![kind], Vec::new(), vec![round()], 2);
        convoy.byways(vec![far]);
        [150.0, 60.0].into_iter().for_each(|along| convoy.add(&mut world, 0, 0, along));
        let convoy = std::rc::Rc::new(std::cell::RefCell::new(convoy));
        let mine = convoy.clone();
        world.on_step(move |w| mine.borrow_mut().step(w, []));
        (0..60).for_each(|_| world.step(&Input::default()));
        // by the side street, which is the only way there
        let to = Vec3::new(20.0, 0.0, 67.0);
        assert!(convoy.borrow_mut().send(0, to, 13.0));
        // (far off they are moved every other step only, twice as far)
        let (mut last, mut before, mut fastest) = (at(&world, "vehicle0"), at(&world, "vehicle0"), 0.0f32);
        for _ in 0..3600 {
            world.step(&Input::default());
            let now = at(&world, "vehicle0");
            fastest = fastest.max(now.distance(before) / DT / 2.0);
            (before, last) = (last, now);
            if convoy.borrow().waits(0) {
                break;
            }
        }
        assert!(last.distance(to) < 5.0 && convoy.borrow().waits(0), "it waits there: {last}");
        // told to stop on the way somewhere, it does
        assert!(!convoy.borrow_mut().halt(1), "that one is on its round");
        assert!(convoy.borrow_mut().send(0, Vec3::new(-20.0, 0.0, 67.0), 13.0));
        (0..150).for_each(|_| world.step(&Input::default()));
        assert!(convoy.borrow().ones[0].speed > 5.0 && convoy.borrow_mut().halt(0));
        let here = at(&world, "vehicle0");
        (0..240).for_each(|_| world.step(&Input::default()));
        last = at(&world, "vehicle0");
        assert!(last.distance(here) < 22.0 && convoy.borrow().waits(0), "{here} {last}");
        assert!((10.0..13.5).contains(&fastest), "sooner than it goes its round, and without a jump: {fastest}");
        convoy.borrow_mut().recall(0);
        let mut home = false;
        for _ in 0..3000 {
            world.step(&Input::default());
            let now = at(&world, "vehicle0");
            assert!(now.distance(last) < 27.0 * DT, "a jump at {now}");
            last = now;
            home |= now.z.abs() < 0.1 && now.x.abs() < 50.0;
        }
        assert!(home && !convoy.borrow().waits(0), "on its own round again: {last}");
        // brought nearer only while nobody is looking
        let near = |world: &World| at(world, "vehicle0").distance(Vec3::ZERO);
        let goes_far = |world: &mut World| (0..3000).find(|k| {
            world.step(&Input::default());
            *k > 120 && near(world) > 50.0
        });
        goes_far(&mut world).expect("the far end of its round");
        assert!(!convoy.borrow_mut().bring(&world, 0, Vec3::ZERO, 30.0), "in view");
        world.camera.yaw = std::f32::consts::PI;
        goes_far(&mut world).expect("the far end of its round again");
        assert!(convoy.borrow_mut().bring(&world, 0, Vec3::ZERO, 30.0));
        (0..4).for_each(|_| world.step(&Input::default()));
        assert!((29.0..45.0).contains(&near(&world)), "{}", near(&world));
        assert!(!convoy.borrow_mut().bring(&world, 0, Vec3::ZERO, 45.0), "near enough");
    }

    #[test]
    fn a_bike_goes_round_whoever_stands_there() {
        let mut world = bike(Vec3::ZERO);
        let (mut least, mut over) = (f32::MAX, 0.0f32);
        for _ in 0..1500 {
            world.step(&Input::default());
            assert!(world.car_hits().is_empty());
            let now = at(&world, "vehicle0");
            least = least.min(now.length());
            over = over.max((world.thing_pose("vehicle0").unwrap().rotation * Vec3::X).y.abs());
        }
        assert!((0.75..1.6).contains(&least), "{least}");
        assert!((0.02..0.5).contains(&over), "it leans into that: {over}");
        assert_eq!((world.reports["convoy.rounds"], world.reports["convoy.falls"], world.reports["convoy.waiting"]), (1.0, 0.0, 0.0));
        assert!(world.player_motion().unwrap().feet.length() < 0.2);
        let now = at(&world, "vehicle0");
        assert!(now.x.abs() > 20.0 && now.z.abs().min((now.z - 30.0).abs()) < 0.1, "and is back in its lane after, here or on the other side: {now}");
    }

    #[test]
    fn a_bike_that_cannot_stop_goes_down_and_its_rider_gets_it_up_again() {
        let mut world = bike(Vec3::new(0.0, 0.0, -9.0));
        step_out(&mut world, 3.4);
        let up = |world: &World| (world.thing_pose("vehicle0").unwrap().rotation * Vec3::Y).y;
        let (mut lowest, mut limp, mut struck) = (1.0f32, false, 0);
        for _ in 0..240 {
            world.step(&Input::default());
            lowest = lowest.min(up(&world));
            limp |= world.tumbling("vehicle0_rider0").is_some();
            struck += world.car_hits().iter().filter(|h| h.what == "player" && h.car == "vehicle0").count();
        }
        assert!(lowest < 0.5 && limp, "down, and its rider off it: {lowest}");
        assert_eq!(world.reports["convoy.falls"], 1.0);
        assert_eq!(struck, 1, "it slides into whoever stands there, and that is told once");
        let lay = at(&world, "vehicle0");
        world.move_thing("player", Pose::from_translation(Vec3::new(0.0, 0.0, -9.0)));
        let mut highest = 0.0f32;
        for _ in 0..1100 {
            world.step(&Input::default());
            if world.rising("vehicle0_rider0").is_some_and(|part| part > 0.5) {
                highest = highest.max(at(&world, "vehicle0_rider0").y);
            }
        }
        assert!(highest < 0.5, "they get up from the ground, not from on top of it: {highest}");
        assert!(up(&world) > 0.98 && world.tumbling("vehicle0_rider0").is_none());
        let (it, rider) = (world.thing_pose("vehicle0").unwrap(), world.thing_pose("vehicle0_rider0").unwrap());
        assert!(it.translation.distance(lay) > 8.0, "it goes on: {} from {lay}", it.translation);
        assert!(it.translation.distance(rider.translation) < 0.01 && it.rotation.dot(rider.rotation).abs() > 0.999, "with its rider on it");
    }

    #[test]
    fn a_car_swerves_if_it_is_late_and_runs_into_whoever_it_cannot_miss() {
        for walls in [false, true] {
            let (mut world, kind) = car(Vec3::new(0.0, 0.0, -9.0));
            if walls {
                let wall = world.add_mesh(Mesh::cuboid(Vec3::new(30.0, 1.0, 0.2), [0.5; 3]));
                for z in [-1.6, 1.6] {
                    world.add_static(&format!("wall{z}"), wall, Mat4::from_translation(Vec3::new(0.0, 1.0, z)), Some((SharedShape::cuboid(30.0, 1.0, 0.2), Pose::IDENTITY)));
                }
            }
            let mut convoy = Convoy::new(&mut world, vec![kind], Vec::new(), vec![round()], 1);
            convoy.add(&mut world, 0, 0, 230.0);
            world.on_step(move |w| convoy.step(w, []));
            step_out(&mut world, if walls { 5.9 } else { 8.9 });
            let mut struck = 0.0f32;
            for _ in 0..240 {
                world.step(&Input::default());
                struck = world.car_hits().iter().filter(|h| h.what == "player").fold(struck, |s, h| s.max(h.speed));
            }
            assert_eq!(world.reports["convoy.rounds"], if walls { 0.0 } else { 1.0 });
            assert!(if walls { struck > 1.5 } else { struck == 0.0 }, "walls {walls}: {struck}");
        }
    }

    #[test]
    fn they_keep_their_distance_and_cost_no_physics_far_off() {
        let mut world = road(Vec3::new(0.0, 0.0, -120.0), 6);
        let before = world.physics.colliders.len();
        for _ in 0..3000 {
            world.step(&Input::default());
            assert_eq!(world.physics.colliders.len(), before);
            let on: Vec<Vec3> = (0..6).map(|k| at(&world, &format!("vehicle{k}"))).collect();
            for i in 0..6 {
                assert!((0..i).all(|j| on[i].distance(on[j]) > 4.0), "{on:?}");
            }
        }
        world.graphics = Graphics::Low;
        world.step(&Input::default());
        assert_eq!(world.reports["convoy.shown"], 3.0);
        let away = |world: &World| world.things.iter().filter(|t| t.name.ends_with("_wheel0") && t.hidden).count();
        assert_eq!(away(&world), 3, "with their wheels");
        world.graphics = Graphics::High;
        world.step(&Input::default());
        assert_eq!(away(&world), 0, "and back with them");
    }

    #[test]
    fn far_from_the_player_one_still_stops_for_whoever_is_there() {
        let mut world = road(Vec3::new(0.0, 0.0, -190.0), 1);
        world.add_walker("somebody", Vec3::ZERO, 0.0);
        let mut least = f32::MAX;
        for _ in 0..1800 {
            world.step(&Input::default());
            least = least.min(at(&world, "vehicle0").length());
        }
        assert!((2.4..6.5).contains(&least), "{least}");
        assert_eq!((world.reports["convoy.waiting"], world.reports["convoy.solid"]), (1.0, 0.0));
    }
}
