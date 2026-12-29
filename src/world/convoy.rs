//! A convoy: the vehicles of a place that only pass by. Each goes round and round on a line in a lane of
//! its own, with both its axles on the ground there. They slow for bends, keep their distance and stop for
//! whoever is in front of them; nobody gets in, and nothing breaks: what is to be driven is a car
//! (`World::add_car`).
//!
//! As with a throng, one costs a place on a line: the further from the camera the more seldom it is moved,
//! and only those near the player are solid. Riders are meshes in one pose that go with it, left out far
//! off, and on low graphics there are fewer of everything.

use rapier3d::glamx::{Mat4, Quat, Vec2, Vec3};
use rapier3d::prelude::*;

use super::car::keep;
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
    /// How far it leans into a bend, in radians for a turn of one radian a second at full speed.
    pub leans: f32,
    /// Bodies that sit in it: whose, and which of their rounds' first pose. Their origin is the vehicle's.
    pub riders: Vec<(usize, usize)>,
}

struct Lane {
    points: Vec<Vec2>,
    /// The metres of it at each point, and all of it.
    miles: Vec<f32>,
    long: f32,
}

impl Lane {
    fn at(&self, along: f32) -> Vec2 {
        let along = along.rem_euclid(self.long);
        let i = self.miles.partition_point(|&m| m <= along).clamp(1, self.points.len());
        let (a, b) = (self.points[i - 1], self.points[i % self.points.len()]);
        let next = self.miles.get(i).copied().unwrap_or(self.long);
        a.lerp(b, ((along - self.miles[i - 1]) / (next - self.miles[i - 1]).max(1e-4)).clamp(0.0, 1.0))
    }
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
    at: Vec3,
    /// Seconds it has stood for somebody.
    waited: f32,
    body: Option<ColliderHandle>,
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
}

/// All of them. The game keeps it, and steps it once a step.
pub struct Convoy {
    kinds: Vec<Vehicle>,
    riders: Vec<Passer>,
    lanes: Vec<Lane>,
    ones: Vec<One>,
    /// How many of them there are on high graphics, and what share of those on low.
    pub most: usize,
    pub low: f32,
    shown: usize,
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
        kinds.iter().flat_map(|k| [Some(k.mesh), k.glass]).flatten().chain(riders.iter().map(|r| r.mesh)).for_each(|mesh| world.thin_far_off(mesh));
        let measured = |points: Vec<Vec2>| {
            let mut long = 0.0;
            let miles = (0..points.len()).map(|i| (long, long += points[i].distance(points[(i + 1) % points.len()])).0).collect();
            Lane { points, miles, long }
        };
        Convoy { kinds, riders, lanes: lanes.into_iter().map(measured).collect(), ones: Vec::new(), most, low: 0.5, shown: 0 }
    }

    /// One more, so many metres along a lane. Those added first are the ones there are when there are few.
    pub fn add(&mut self, world: &mut World, kind: usize, lane: usize, along: f32) {
        if self.kinds.get(kind).is_none() || self.lanes.get(lane).is_none_or(|l| l.points.len() < 3 || l.long < 10.0) {
            return world.mistake(format!("Convoy::add: there is no kind {kind} or no lane {lane} long enough"));
        }
        let n = self.ones.len();
        let (mut names, mut things) = (vec![format!("vehicle{n}")], Vec::new());
        world.add_static(&names[0], self.kinds[kind].mesh, Mat4::from_scale(Vec3::ZERO), None);
        things.push(world.things.len() - 1);
        if let Some(glass) = self.kinds[kind].glass {
            let name = format!("vehicle{n}_glass");
            world.add_static(&name, glass, Mat4::from_scale(Vec3::ZERO), None);
            world.set_look(&name, crate::Look::Glass);
            // whoever sits behind it is seen through it, and not in it
            world.allow("through", &name);
            names.push(name);
            things.push(world.things.len() - 1);
        }
        for (k, &(who, _)) in self.kinds[kind].riders.iter().enumerate() {
            let name = format!("vehicle{n}_rider{k}");
            // they are carried: their legs are meant to be still
            world.allow("gait", &name);
            world.add_static(&name, self.riders[who].mesh, Mat4::from_scale(Vec3::ZERO), None);
            names.push(name);
            things.push(world.things.len() - 1);
        }
        self.ones.push(One { names, things, kind, lane, along, speed: 0.0, pull: 0.0, yaw: 0.0, lean: 0.0, at: Vec3::ZERO, waited: 0.0, body: None });
    }

    /// How many there are to be with the graphics as they are.
    pub fn wanted(&self, world: &World) -> usize {
        let most = self.most.min(self.ones.len());
        if world.graphics == Graphics::Low { (most as f32 * self.low).round() as usize } else { most }
    }

    /// Those who are there.
    pub fn passing(&self) -> impl Iterator<Item = Underway> + '_ {
        self.ones[..self.shown].iter().map(|o| Underway { kind: o.kind, at: o.at, yaw: o.yaw, speed: o.speed, pull: o.pull, waited: o.waited })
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
        let mut bars: Vec<(Vec2, f32)> = world.walkers_afoot().into_iter().chain(others).map(|p| (flat(p), 0.3)).collect();
        for (at, facing, _) in world.car_places() {
            bars.extend([-1.3, 0.0, 1.3].map(|k| (at + Vec2::new(facing.sin(), facing.cos()) * k, 1.0)));
        }
        let taken: Vec<(usize, f32, f32)> = self.ones.iter().take(wanted).map(|o| (o.lane, o.along, self.kinds[o.kind].half.z)).collect();
        let frame = world.frame();
        let (mut waiting, mut moved, mut longest) = (0, 0, 0.0f32);
        for (i, one) in self.ones.iter_mut().enumerate() {
            let (kind, lane) = (&self.kinds[one.kind], &self.lanes[one.lane]);
            if i >= wanted {
                if i < self.shown || frame <= 1 {
                    one.leave(world);
                }
                continue;
            }
            let fresh = i >= self.shown;
            let far = one.at.distance(eye);
            let seen = far < 25.0 || (one.at - eye).dot(look) > far * 0.2;
            let every = PACES.iter().find(|p| far < p.0).map_or(1, |p| p.1) * if seen { 1 } else { 2 };
            if fresh || (frame + i as u64).is_multiple_of(every) {
                one.go(world, kind, lane, DT * every as f32, &bars, &taken, i, fresh);
                one.stand(world, kind, &self.riders, far);
                moved += 1;
            }
            waiting += usize::from(one.waited > 0.0);
            longest = longest.max(one.waited);
            let near = player.map_or(f32::MAX, |p| p.distance(one.at) - kind.half.z);
            if one.body.is_none() && near < SOLID[0] {
                one.solid(world, kind);
            } else if one.body.is_some() && near > SOLID[1] {
                one.soft(world);
            }
        }
        self.shown = wanted;
        let solid = self.ones.iter().filter(|o| o.body.is_some()).count();
        for (what, much) in [("shown", wanted), ("solid", solid), ("waiting", waiting), ("moved", moved)] {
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

    #[allow(clippy::too_many_arguments)]
    fn go(&mut self, world: &World, kind: &Vehicle, lane: &Lane, dt: f32, bars: &[(Vec2, f32)], taken: &[(usize, f32, f32)], me: usize, fresh: bool) {
        let here = lane.at(self.along);
        // how much of the way before its nose is free: of people, where the lane goes, and of the one in front
        let mut clear = f32::MAX;
        let near: Vec<_> = bars.iter().filter(|b| b.0.distance(here) < AHEAD + kind.half.z).collect();
        if !near.is_empty() {
            let steps = ((AHEAD + kind.half.z) / 0.8) as usize;
            // (one beside its flank does not hold it up)
            let held = (0..steps).map(|k| k as f32 * 0.8).filter(|on| *on > kind.half.z - 0.6).find(|on| {
                let p = lane.at(self.along + on);
                near.iter().any(|(at, wide)| at.distance(p) < kind.half.x + SPARE + wide)
            });
            if let Some(on) = held {
                clear = (on - kind.half.z).max(0.0);
            }
        }
        let somebody = clear < f32::MAX;
        for (k, &(other, along, half)) in taken.iter().enumerate() {
            let gap = (along - self.along).rem_euclid(lane.long);
            if k != me && other == self.lane && gap < lane.long * 0.5 {
                clear = clear.min((gap - half - kind.half.z).max(0.0));
            }
        }
        // the sharpest bend it comes to while it could still slow for it
        let heading = |along: f32| {
            let on = lane.at(along + 1.0) - lane.at(along - 1.0);
            on.x.atan2(on.y)
        };
        let mut want = kind.speed;
        for k in 0..5 {
            let on = k as f32 * 3.0;
            let bend = turn(heading(self.along + on), heading(self.along + on + 3.0)).abs() / 3.0;
            want = want.min(((BENDS * BENDS / bend.max(1e-3)) + 2.0 * BRAKES * on * 0.5).sqrt());
        }
        want = want.min((2.0 * BRAKES * (clear - SHORT).max(0.0)).sqrt());
        if want < 0.3 {
            want = 0.0;
        }
        let was = self.speed;
        let brakes = if clear < SHORT { HARDEST } else { BRAKES * 1.6 };
        self.speed += (want - self.speed).clamp(-brakes * dt, GAINS * dt);
        self.pull = ((self.speed - was) / (GAINS * dt)).clamp(0.0, 1.0);
        self.waited = if somebody && self.speed < 0.2 { self.waited + dt } else { 0.0 };
        self.along = (self.along + self.speed * dt).rem_euclid(lane.long);
        let ends = [1.0, -1.0].map(|s| lane.at(self.along + s * kind.axles * 0.5));
        let ends = ends.map(|p| Vec3::new(p.x, world.height_at(p.x, p.y).unwrap_or(self.at.y), p.y));
        let on = ends[0] - ends[1];
        let yaw = on.x.atan2(on.z);
        let turned = if fresh { 0.0 } else { turn(self.yaw, yaw) / dt };
        self.yaw = yaw;
        self.at = (ends[0] + ends[1]) * 0.5;
        // over a crest its springs lift it: the ground between the axles is no higher than its middle
        self.at.y = self.at.y.max(world.height_at(self.at.x, self.at.z).unwrap_or(self.at.y) - 0.01);
        let lean = (-turned * kind.leans * self.speed / kind.speed.max(1.0)).clamp(-0.45, 0.45);
        self.lean += (lean - self.lean) * (5.0 * dt).min(1.0);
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
        for k in 0..self.names.len() {
            let Some(i) = self.find(world, k) else { continue };
            let thing = &mut world.things[i];
            thing.moved = true;
            thing.hidden = k > 0 && far > RIDERS;
            // it, its glass if it has any, and those in it
            let first = 1 + usize::from(kind.glass.is_some());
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
            if k == 0 && self.body.is_some() {
                body.set_next_kinematic_position(stands);
            } else {
                body.set_position(stands, false);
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
    }

    fn soft(&mut self, world: &mut World) {
        let Some(solid) = self.body.take() else { return };
        world.physics.remove_collider(solid);
        if let Some(i) = self.find(world, 0) {
            let body = world.things[i].body;
            world.physics.bodies[body].set_body_type(RigidBodyType::Fixed, false);
        }
    }

    fn leave(&mut self, world: &mut World) {
        self.soft(world);
        (self.speed, self.waited) = (0.0, 0.0);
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
    use crate::{Input, Mesh, Terrain};

    /// Flat ground, the player at `feet`, and so many vehicles on a long round whose near side is z = 0.
    fn road(feet: Vec3, count: usize) -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(200, 2.0, |_, _| 0.0));
        world.add_player(feet, 0.0);
        let mesh = world.add_mesh(Mesh::cuboid(Vec3::new(0.9, 0.7, 2.0), [0.5; 3]));
        let glass = world.add_mesh(Mesh::cuboid(Vec3::new(0.7, 0.3, 0.8), [0.5; 3]));
        let kind = Vehicle { mesh, glass: Some(glass), half: Vec3::new(0.9, 0.7, 2.0), axles: 2.4, speed: 8.0, leans: 0.0, riders: Vec::new() };
        let round = |from: f32, x: f32, z: f32| (0..=8).map(move |k| from + k as f32 * std::f32::consts::PI / 8.0).map(move |a| Vec2::new(x + a.sin() * 15.0, z - a.cos() * 15.0));
        let lane = round(0.0, 60.0, 15.0).chain(round(std::f32::consts::PI, -60.0, 15.0)).collect();
        let mut convoy = Convoy::new(&mut world, vec![kind], Vec::new(), vec![lane], count);
        // the first starts at the lane's first point, x = 60, and comes to x = 0 last of all
        (0..count).for_each(|k| convoy.add(&mut world, 0, 0, 230.0 + k as f32 * 30.0));
        world.on_step(move |w| convoy.step(w, []));
        world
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
