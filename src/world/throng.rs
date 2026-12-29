//! A throng: the people of a place who are only passers-by. They walk along the ways they are given, or
//! stay where they are and do one thing, and are seen, gone round and stopped for, and no more: whoever is
//! to be talked with, struck or remembered is a walker (`World::add_walker`).
//!
//! What they do is worked out once, before the game starts, as rounds of poses, so that a step costs each
//! of them a place on a line and a look into a table. The further from the camera, the more seldom even
//! that; out of its sight more seldom again; and only those about the player are solid. Their meshes are
//! drawn lighter the smaller they are on screen (`World::thin_far_off`). On low graphics there are fewer.

use rapier3d::glamx::{Mat4, Quat, Vec2, Vec3};
use rapier3d::prelude::*;

use super::car::keep;
use super::stand::Leg;
use crate::{DT, Graphics, Skin, World};

/// Metres from the player within which one of them is solid, and past which they no longer are.
const SOLID: [f32; 2] = [9.0, 12.0];
/// Out to so many metres from the camera, one is moved and posed every so many steps.
const PACES: [(f32, u64); 4] = [(16.0, 1), (32.0, 2), (70.0, 4), (f32::MAX, 8)];
/// Metres from the camera within which their soles are put on what is under them.
const FEET: f32 = PACES[0].0;
/// And out of the camera's sight, further than the first of those.
const UNSEEN: u64 = 16;
/// Metres they look ahead for somebody in their way, and keep to the side of the line they walk.
const AHEAD: f32 = 1.5;
const SIDE: f32 = 0.55;
/// Seconds to go from one round to another.
const EASE: f32 = 0.3;

/// One way of moving, or of being still, that goes round and round.
pub struct Cycle {
    /// The bones as `World::set_bones` takes them, evenly spread over the time it takes.
    frames: Vec<Vec<Mat4>>,
    seconds: f32,
    /// Metres it takes them over the ground each time round, 0 for one who stays.
    far: f32,
}

/// A body that many of them share, with all that it can do.
pub struct Passer {
    pub mesh: usize,
    /// From the way the mesh faces to facing +Z.
    pub turn: Quat,
    pub rounds: Vec<Cycle>,
    /// Its legs, for the soles of those near the camera to be put on what is under them.
    pub legs: Vec<Leg>,
    /// From the skin as its bones have it to the skin as it was loaded (`Skin::transform`).
    off: Mat4,
}

impl Passer {
    pub fn new(mesh: usize, turn: Quat) -> Passer {
        Passer { mesh, turn, rounds: Vec::new(), legs: Vec::new(), off: Mat4::IDENTITY }
    }

    /// Work out a round of moves, as `Skin::bend` takes them, and give its number: it takes `seconds`, and
    /// goes `far` metres over the ground in that time. The limits a person's joints have hold for it too, and
    /// their arms are kept out of the rest of them: here, once, for these are not looked at again as they are
    /// drawn, wherever the camera is while they are made.
    pub fn round(&mut self, world: &mut World, skin: &Skin, moves: &[Vec<Mat4>], seconds: f32, far: f32) -> usize {
        const MODEL: &str = "throng model";
        if world.things.iter().all(|t| t.name != MODEL) {
            world.add_static(MODEL, self.mesh, Mat4::from_scale(Vec3::ZERO), None);
        }
        let mut moves = moves.to_vec();
        skin.keep_round_off_itself(&mut moves);
        let frames = moves
            .into_iter()
            .map(|moves| {
                let mut moves: Vec<Mat4> = moves.into_iter().map(|m| m * skin.by).collect();
                skin.hold_joints(world, MODEL, None, &mut moves, false);
                world.set_bones(MODEL, moves);
                world.things.iter().find(|t| t.name == MODEL).map(|t| t.bones.clone()).unwrap_or_default()
            })
            .collect();
        world.remove_thing(MODEL);
        self.off = skin.by.inverse();
        self.rounds.push(Cycle { frames, seconds: seconds.max(0.01), far });
        self.rounds.len() - 1
    }

    /// The first pose of a round, for one that stays in it.
    pub(super) fn still(&self, round: usize) -> Vec<Mat4> {
        self.rounds.get(round).and_then(|r| r.frames.first()).cloned().unwrap_or_default()
    }
}

/// What one of them is there for.
pub enum Errand {
    /// To stay at a place, facing `yaw`, going round `doing`. `at` is where the mesh's origin is and `tip` how
    /// it is laid down from standing; `solid` is what of it is in the way, from there.
    Stay { at: Vec3, yaw: f32, tip: Quat, doing: usize, solid: Option<(SharedShape, Pose)> },
    /// To go along a line on the ground, from its start again if it is a ring and otherwise back.
    Go { way: Vec<Vec2>, ring: bool, along: f32, speed: f32, walk: usize, stand: usize },
}

struct One {
    name: String,
    /// Where it was last among the things.
    thing: usize,
    build: usize,
    errand: Errand,
    /// The metres of the line at each of its points.
    miles: Vec<f32>,
    at: Vec3,
    yaw: f32,
    speed: f32,
    /// Metres along the line, and which way they go along it.
    along: f32,
    back: bool,
    /// Metres to the left of the line, and seconds that somebody has been in the way.
    aside: f32,
    waited: f32,
    /// The round they are at, how far through it, and how far come to it from `was`.
    doing: usize,
    phase: f32,
    come: f32,
    was: Vec<Mat4>,
    /// Whether it is posed at only some of the steps.
    seldom: bool,
    body: Option<ColliderHandle>,
}

/// All of them. The game keeps it, and steps it once a step.
pub struct Throng {
    builds: Vec<Passer>,
    ones: Vec<One>,
    /// How many of them there are on high graphics, and what share of those on low.
    pub most: usize,
    pub low: f32,
    told: Told,
}

/// What the last step took, for scripts to check.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Told {
    pub shown: usize,
    pub solid: usize,
    pub posed: usize,
}

/// Somebody or something that is not to be walked into: where, and how wide.
type Bar = (Vec2, f32);

fn flat(p: Vec3) -> Vec2 {
    Vec2::new(p.x, p.z)
}

/// The way that is ahead for a yaw, and the way to its left.
fn way_of(yaw: f32) -> (Vec2, Vec2) {
    (Vec2::new(yaw.sin(), yaw.cos()), Vec2::new(yaw.cos(), -yaw.sin()))
}

impl World {
    /// Where the feet are of everybody who walks and is in no car: the player, and those the game steers.
    pub fn walkers_afoot(&self) -> Vec<Vec3> {
        self.walkers.iter().filter(|w| self.riding(&w.name).is_none()).map(|w| self.feet_of(w)).collect()
    }
}

impl Throng {
    /// Lighter copies are made here of every mesh that is given.
    pub fn new(world: &mut World, builds: Vec<Passer>, most: usize) -> Throng {
        builds.iter().for_each(|b| world.thin_far_off(b.mesh));
        Throng { builds, ones: Vec::new(), most, low: 0.4, told: Told::default() }
    }

    /// One more of them. Those added first are the ones there are when there are few.
    pub fn add(&mut self, world: &mut World, build: usize, errand: Errand) {
        let name = format!("passer{}", self.ones.len());
        let (mut miles, mut along) = (Vec::new(), 0.0);
        let doing;
        let (mut at, mut yaw) = (Vec3::ZERO, 0.0);
        match &errand {
            Errand::Stay { at: there, yaw: facing, doing: what, .. } => (at, yaw, doing) = (*there, *facing, *what),
            Errand::Go { way, ring, along: from, stand, .. } => {
                let mut far = 0.0;
                miles.push(0.0);
                for i in 1..way.len() + usize::from(*ring) {
                    far += way[i - 1].distance(way[i % way.len()]);
                    miles.push(far);
                }
                if way.len() < 2 || far < 1.0 {
                    return world.mistake(format!("Throng::add: a way of {} points and {far} m is none", way.len()));
                }
                (along, doing) = (from.rem_euclid(far), *stand);
            }
        }
        if self.builds.get(build).is_none_or(|b| doing >= b.rounds.len()) {
            return world.mistake(format!("Throng::add: there is no build {build} with a round {doing}"));
        }
        world.add_static(&name, self.builds[build].mesh, Mat4::from_scale(Vec3::ZERO), None);
        let phase = (self.ones.len() as f32 * 0.618).fract();
        let thing = world.things.len() - 1;
        let one = One { name, thing, build, errand, miles, at, yaw, speed: 0.0, along, back: false, aside: SIDE, waited: 0.0, doing, phase, come: 1.0, was: Vec::new(), seldom: false, body: None };
        self.ones.push(one);
    }

    pub fn told(&self) -> Told {
        self.told
    }

    /// How many there are to be with the graphics as they are.
    pub fn wanted(&self, world: &World) -> usize {
        let most = self.most.min(self.ones.len());
        if world.graphics == Graphics::Low { (most as f32 * self.low).round() as usize } else { most }
    }

    /// Where those who are there stand, for whoever is to stop for them.
    pub fn places(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.ones[..self.told.shown].iter().map(|o| o.at)
    }

    /// Move them on, out of the way of cars and of `traffic`: where each is, which way it faces and how fast
    /// it goes. Call it once each step, not while the game is paused.
    pub fn step(&mut self, world: &mut World, traffic: &[(Vec2, f32, f32)]) {
        let wanted = self.wanted(world);
        self.told.posed = 0;
        let (eye, look) = world.games_camera();
        let look = (look - eye).normalize_or(Vec3::Z);
        let player = world.player_motion().map(|m| m.feet);
        // the player, the walkers and the cars, with how fast these go, and one another
        let mut bars: Vec<Bar> = world.walkers.iter().map(|w| (flat(world.physics.bodies[w.body].translation()), 0.35)).collect();
        let mut cars = world.car_places();
        cars.extend(traffic);
        for &(at, facing, _) in &cars {
            let (ahead, _) = way_of(facing);
            bars.extend([-1.3, 0.0, 1.3].map(|k| (at + ahead * k, 1.1)));
        }
        let others = bars.len();
        bars.extend(self.ones.iter().take(wanted).map(|o| (flat(o.at), 0.3)));
        let frame = world.frame();
        for (i, one) in self.ones.iter_mut().enumerate() {
            let build = &self.builds[one.build];
            if i >= wanted {
                if i < self.told.shown || frame <= 1 {
                    one.leave(world);
                }
                continue;
            }
            let off = one.at - eye;
            let far = off.length();
            // (their shadows may be seen when they are not)
            let seen = far < PACES[0].0 || off.dot(look) > far * 0.3;
            let every = if seen { PACES.iter().find(|p| far < p.0).map_or(1, |p| p.1) } else { UNSEEN };
            if (every > 1) != one.seldom {
                one.seldom = every > 1;
                if one.seldom { world.allow("gait", &one.name) } else { world.disallow("gait", &one.name) }
            }
            let fresh = i >= self.told.shown;
            if fresh || (frame + i as u64).is_multiple_of(every) {
                one.go(world, DT * every as f32, &bars, others + i, &cars, fresh, far);
                one.pose(world, build, DT * every as f32, far);
                self.told.posed += 1;
            }
            let near = player.map_or(f32::MAX, |p| p.distance(one.at));
            if one.body.is_none() && near < SOLID[0] {
                one.stand_in_the_way(world);
            } else if one.body.is_some() && near > SOLID[1] {
                one.give_way(world);
            }
        }
        self.told.shown = wanted;
        self.told.solid = self.ones.iter().filter(|o| o.body.is_some()).count();
        for (what, much) in [("shown", self.told.shown), ("solid", self.told.solid), ("posed", self.told.posed)] {
            world.report(&format!("throng.{what}"), much as f32);
        }
    }
}

impl One {
    /// Its number among the things, which changes when others are taken out.
    fn find(&mut self, world: &World) -> Option<usize> {
        if world.things.get(self.thing).is_none_or(|t| t.name != self.name) {
            self.thing = world.things.iter().position(|t| t.name == self.name)?;
        }
        Some(self.thing)
    }

    fn go(&mut self, world: &World, dt: f32, bars: &[Bar], me: usize, cars: &[(Vec2, f32, f32)], fresh: bool, far: f32) {
        let Errand::Go { way, ring, speed, walk, stand, .. } = &self.errand else { return };
        let long = *self.miles.last().expect("a way has points");
        // where the line is, and which way it goes
        let i = self.miles.partition_point(|&m| m <= self.along).clamp(1, self.miles.len() - 1);
        let (a, b) = (way[i - 1], way[i % way.len()]);
        let t = (self.along - self.miles[i - 1]) / (self.miles[i] - self.miles[i - 1]).max(1e-4);
        let on = (b - a).normalize_or(Vec2::Y) * if self.back { -1.0 } else { 1.0 };
        let left = Vec2::new(on.y, -on.x);
        // out of the way of a car that comes, to the side it is not on
        let here = flat(self.at);
        let mut aside = SIDE;
        for &(at, facing, fast) in cars {
            let (ahead, beside) = way_of(facing);
            let (ahead, off) = (ahead * fast.signum(), here - at);
            let (to, across) = (off.dot(ahead), off.dot(beside));
            if fast.abs() > 0.4 && (-2.5..6.0 + fast.abs() * 2.5).contains(&to) && across.abs() < 2.6 {
                aside = if beside.dot(left) * across >= 0.0 { 2.3 } else { -2.3 };
            }
        }
        // round one who will not go away, further out the longer it takes
        if self.waited > 1.2 {
            aside += 0.7 * (self.waited - 1.2).min(1.5);
        }
        let shift = (aside - self.aside).clamp(-1.4 * dt, 1.4 * dt);
        // somebody just ahead
        let step_to = on + left * (shift / dt).clamp(-0.6, 0.6);
        let ahead = step_to.normalize_or(on);
        let blocked = bars.iter().enumerate().any(|(k, &(at, wide))| {
            let off = at - here;
            let (to, across) = (off.dot(ahead), off.perp_dot(ahead).abs());
            k != me && to > 0.0 && to < AHEAD * 0.5 + wide && across < wide + 0.3
        });
        self.waited = if blocked { self.waited + dt } else { (self.waited - dt * 0.7).max(0.0) };
        let want = if blocked { 0.0 } else { *speed };
        self.speed += (want - self.speed).clamp(-5.0 * dt, 2.0 * dt);
        // one who is held up may still step aside, slowly
        self.aside += if blocked { shift * 0.35 } else { shift };
        self.along += self.speed * dt * if self.back { -1.0 } else { 1.0 };
        if *ring {
            self.along = self.along.rem_euclid(long);
        } else if self.along >= long || self.along <= 0.0 {
            self.along = self.along.clamp(0.0, long);
            self.back = self.along >= long;
        }
        let to = a.lerp(b, t.clamp(0.0, 1.0)) + left * self.aside;
        // a corner of the line, or turning back, is walked round
        let step = to - here;
        let most = (self.speed * 1.6 + 0.5) * dt;
        let now = if fresh || step.length() > 4.0 { to } else { here + step.clamp_length_max(most) };
        let facing = on.x.atan2(on.y);
        if fresh {
            self.yaw = facing;
        }
        let turn = (facing - self.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        self.yaw += turn * (6.0 * dt).min(1.0);
        // where the feet are put down it is as high as the ground; further off, as no foot is in a slope
        let high = |p: Vec2| world.height_at(p.x, p.y).unwrap_or(self.at.y);
        let middle = high(now);
        let feet = [on * 0.4 + left * 0.1, on * 0.4 - left * 0.1, left * 0.1 - on * 0.4, on * -0.4 - left * 0.1];
        let most = feet.iter().map(|&f| high(now + f)).fold(middle, f32::max);
        let lifted = ((far - FEET * 0.6) / (FEET * 0.4)).clamp(0.0, 1.0);
        self.at = Vec3::new(now.x, middle + (most - middle) * lifted, now.y);
        let doing = if self.speed > 0.25 { *walk } else { *stand };
        if doing != self.doing {
            self.doing = doing;
            self.come = 0.0;
        }
    }

    fn pose(&mut self, world: &mut World, build: &Passer, dt: f32, far: f32) {
        let Some(i) = self.find(world) else { return };
        let Some(round) = build.rounds.get(self.doing) else { return };
        // as far through a stride as the ground they have gone over
        self.phase = (self.phase + if round.far > 0.0 { self.speed * dt / round.far } else { dt / round.seconds }).fract();
        let count = round.frames.len();
        let x = self.phase * count as f32;
        let (a, b) = (&round.frames[x as usize % count], &round.frames[(x as usize + 1) % count]);
        let between = |a: &[Mat4], b: &[Mat4], t: f32| -> Vec<Mat4> { a.iter().zip(b).map(|(a, b)| *a + (*b - *a) * t).collect() };
        // (what is between two frames is not seen from further off)
        let mut bones = if far < PACES[1].0 { between(a, b, x.fract()) } else { a.clone() };
        if self.come < 1.0 && self.was.len() == bones.len() {
            self.come = (self.come + dt / EASE).min(1.0);
            bones = between(&self.was, &bones, self.come);
        }
        if self.come >= 1.0 {
            self.was.clone_from(&bones);
        }
        let tip = if let Errand::Stay { tip, .. } = self.errand { tip } else { Quat::IDENTITY };
        let stands = Pose::from_parts(self.at, Quat::from_rotation_y(self.yaw) * tip);
        if far < FEET && !build.legs.is_empty() {
            let drawn = stands.to_mat4() * Mat4::from_quat(build.turn);
            let by = build.off.inverse();
            bones.iter_mut().for_each(|m| *m *= build.off);
            world.put_feet_down(&self.name, &build.legs, drawn, &mut bones);
            bones.iter_mut().for_each(|m| *m *= by);
        }
        let thing = &mut world.things[i];
        (thing.bones, thing.hidden, thing.moved) = (bones, false, true);
        let body = &mut world.physics.bodies[thing.body];
        thing.local = Mat4::from_quat(build.turn);
        if self.body.is_some() {
            body.set_next_kinematic_position(stands);
        } else {
            body.set_position(stands, false);
        }
    }

    /// Solid from now on, to the player and what is thrown.
    fn stand_in_the_way(&mut self, world: &mut World) {
        let Some(i) = self.find(world) else { return };
        let (shape, at) = match &self.errand {
            Errand::Stay { solid: Some((shape, at)), .. } => (shape.clone(), *at),
            Errand::Stay { solid: None, .. } => return,
            Errand::Go { .. } => (SharedShape::capsule_y(0.6, 0.25), Pose::from_translation(Vec3::Y * 0.87)),
        };
        let (id, body) = (world.name_id(&self.name), world.things[i].body);
        world.physics.bodies[body].set_body_type(RigidBodyType::KinematicPositionBased, false);
        let collider = ColliderBuilder::new(shape).position(at).user_data(id as u128).collision_groups(keep::walking_groups()).solver_groups(keep::stepping_groups());
        self.body = Some(world.physics.insert_collider(collider, Some(body)));
    }

    fn give_way(&mut self, world: &mut World) {
        let Some(solid) = self.body.take() else { return };
        world.physics.remove_collider(solid);
        if let Some(i) = self.find(world) {
            let body = world.things[i].body;
            world.physics.bodies[body].set_body_type(RigidBodyType::Fixed, false);
        }
    }

    /// Not there any more, for now.
    fn leave(&mut self, world: &mut World) {
        self.give_way(world);
        if let Some(i) = self.find(world) {
            (world.things[i].hidden, world.things[i].moved) = (true, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bone, Input, Mesh, Terrain};

    /// Flat ground, the player at the middle, and passers-by to and fro on lines `z` metres off.
    fn street(lines: &[f32], most: usize) -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(200, 2.0, |_, _| 0.0));
        world.add_player(Vec3::ZERO, 0.0);
        let bones = vec![Bone { name: "all".into(), parent: None, rest: Vec3::ZERO }];
        let body = Mesh::capsule(0.6, 0.25, [0.5; 3]);
        let pulls = vec![([0; 4], [1.0, 0.0, 0.0, 0.0]); body.vertices.len()];
        let skin = Skin::new(&mut world, bones, body, pulls);
        let mut build = Passer::new(skin.mesh, Quat::IDENTITY);
        let up = |y: f32| vec![Mat4::from_translation(Vec3::Y * (0.87 + y))];
        let stand = build.round(&mut world, &skin, &[up(0.0)], 1.0, 0.0);
        let walk = build.round(&mut world, &skin, &[up(0.0), up(0.03)], 1.0, 1.4);
        let mut throng = Throng::new(&mut world, vec![build], most);
        for &z in lines {
            let way = vec![Vec2::new(-20.0, z), Vec2::new(20.0, z)];
            throng.add(&mut world, 0, Errand::Go { way, ring: false, along: 2.0, speed: 1.3, walk, stand });
        }
        world.on_step(move |w| {
            if !w.paused {
                throng.step(w, &[]);
            }
        });
        world
    }

    fn value(world: &World, name: &str) -> f32 {
        world.reports.get(name).copied().unwrap_or(0.0)
    }

    fn at(world: &World, name: &str) -> Vec3 {
        world.thing_pose(name).unwrap().translation
    }

    #[test]
    fn nobody_among_them_has_a_hand_in_their_own_thigh_wherever_they_were_made() {
        use crate::world::ragdoll::tests::{person_with_hands, stood};
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(400, 2.0, |_, _| 0.0));
        // (they are made at the middle of the map, further from the player than is looked at)
        world.add_player(Vec3::new(300.0, 0.0, 0.0), 0.0);
        let skin = person_with_hands(&mut world);
        let bone = |name: &str| skin.bones.iter().position(|b| b.name.ends_with(name)).expect("a bone");
        let stands = stood(&skin);
        let thigh = skin.joint(&stands, bone("LeftUpLeg")).lerp(skin.joint(&stands, bone("LeftLeg")), 0.4);
        let mut pose = |out: f32| {
            let mut pose = stands.clone();
            skin.bend_arm(0, &mut pose, thigh + Vec3::new(out, 0.0, 0.04), Vec3::new(1.0, 0.0, -0.5));
            pose
        };
        // in it all the while, and in and out of it by turns
        let swings: Vec<Vec<Mat4>> = (0..24).map(|k| pose(0.15 + 0.12 * (k as f32 / 24.0 * std::f32::consts::TAU).cos())).collect();
        let mut build = Passer::new(skin.mesh, Quat::IDENTITY);
        build.round(&mut world, &skin, &[pose(0.03)], 1.0, 0.0);
        build.round(&mut world, &skin, &swings, 1.0, 1.4);
        world.add_static("anna", skin.mesh, Mat4::from_translation(Vec3::new(300.0, 0.0, 3.0)), None);
        let mut deep = |bones: Vec<Mat4>| {
            world.set_bones("anna", bones);
            world.skins_in("anna", "anna").first().map_or(0.0, |s| s.depth)
        };
        assert!(deep(pose(0.03)) > 0.03, "this pose is in it");
        for frame in build.rounds.iter().flat_map(|r| &r.frames) {
            let deep = deep(frame.clone());
            assert!(deep < 0.015, "{deep}");
        }
        // and what goes round has no jump in it, its end to its beginning neither
        let round = &build.rounds[1].frames;
        let hand = |k: usize| skin.joint(&round[k % 24], bone("LeftHand"));
        let quickest = (0..24).map(|k| hand(k).distance(hand(k + 1))).fold(0.0, f32::max);
        assert!(quickest < 0.08, "{quickest} m from one frame to the next");
    }

    #[test]
    fn those_far_off_cost_no_physics_and_are_seldom_posed() {
        let mut world = street(&[4.0, 60.0, 61.0, 62.0, 63.0, 64.0, 65.0, 66.0, 67.0], 100);
        let before = world.physics.colliders.len();
        let (mut posed, mut solid) = (0.0, 0.0f32);
        for _ in 0..1200 {
            world.step(&Input::default());
            posed += value(&world, "throng.posed");
            solid = solid.max(value(&world, "throng.solid"));
            assert!(world.physics.colliders.len() <= before + 1);
        }
        assert_eq!(solid, 1.0, "only the one who passes by the player");
        // the one near at every step, and the eight far ones at a quarter of them or fewer
        assert!((1200.0..1200.0 + 8.0 * 320.0).contains(&posed), "{posed}");
        assert!(at(&world, "passer3").x > -5.0, "yet they get on: {}", at(&world, "passer3"));
    }

    #[test]
    fn there_are_as_many_as_the_graphics_allow() {
        let mut world = street(&[10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 24.0, 26.0, 28.0], 8);
        let shown = |world: &World| world.things.iter().filter(|t| t.name.starts_with("passer") && !t.hidden && t.local != Mat4::from_scale(Vec3::ZERO)).count();
        for (graphics, count) in [(Graphics::High, 8), (Graphics::Low, 3), (Graphics::High, 8)] {
            world.graphics = graphics;
            (0..3).for_each(|_| world.step(&Input::default()));
            assert_eq!((value(&world, "throng.shown"), shown(&world)), (count as f32, count));
        }
    }

    #[test]
    fn one_goes_round_who_stands_in_the_way() {
        let mut world = street(&[-0.3], 1);
        let mut least = f32::MAX;
        for _ in 0..1800 {
            world.step(&Input::default());
            least = least.min(flat(at(&world, "passer0")).length());
        }
        assert!(world.clips.is_empty(), "nobody walks into the player");
        assert!((0.55..1.6).contains(&least), "{least}");
        assert!(at(&world, "passer0").x > 3.0, "and gets past: {}", at(&world, "passer0"));
    }
}
