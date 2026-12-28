//! Nobody goes through a car: after each step whoever is in one that moves is put out of it, and
//! what they cannot be moved by, as against a wall, the car is.

use super::*;
use rapier3d::parry::query::contact;

/// Under the body and between the wheels, where nothing but people and animals is met: nobody lies
/// under a car that goes over them. From, to and half as wide.
pub(super) const SKIRT: [Vec3; 2] = [Vec3::new(-0.92, 0.16, -2.15), Vec3::new(0.92, 0.6, 2.2)];
/// A car slower than this has only what is off its feet put out of it: an arm may be in at the door.
const MOVES: f32 = 0.3;
/// Times that one step looks again, as one put out of the bonnet may be in the cabin.
const TRIES: usize = 6;
/// How far from a door the middle of whoever stands by it is kept: as thick as they are, and the frame.
const DOOR_ROOM: f32 = 0.3;

/// What is alive, and what only that meets.
pub(crate) const LIVING: Group = Group::GROUP_5;
const UNDER: Group = Group::GROUP_6;
const GIVING: Group = Group::GROUP_7;
const LYING: Group = Group::GROUP_8;

/// The groups of a body off its feet.
pub(in crate::world) fn living_groups() -> InteractionGroups {
    InteractionGroups::new(LOOSE | LIVING, Group::ALL, InteractionTestMode::And)
}

/// The groups of somebody on their feet who gives to a blow: stopped by what is about, and not by what
/// they or anybody else on their feet is solid by.
pub(in crate::world) fn giving_groups() -> InteractionGroups {
    InteractionGroups::new(GIVING, Group::ALL, InteractionTestMode::And)
}

/// And of whoever walks.
pub(in crate::world) fn walking_groups() -> InteractionGroups {
    InteractionGroups::new(Group::ALL, Group::ALL ^ GIVING, InteractionTestMode::And)
}

/// What a limb of one who lies there is pushed by: all but the solids of whoever walks. Those have no
/// end of force, and would press an arm into what it lies against: feet nudge it (`World::walk`).
pub(in crate::world) fn lying_groups(lies: bool) -> InteractionGroups {
    InteractionGroups::new(if lies { LYING } else { Group::ALL ^ LYING }, Group::ALL, InteractionTestMode::And)
}

/// And of whoever walks.
pub(in crate::world) fn stepping_groups() -> InteractionGroups {
    InteractionGroups::new(Group::ALL ^ LYING, Group::ALL ^ LYING, InteractionTestMode::And)
}

/// Whether this is a limb of one who is held, or gives to a blow: nobody's way is barred by it.
pub(in crate::world) fn is_giving(c: &Collider) -> bool {
    c.collision_groups().memberships == GIVING
}

pub(in crate::world) fn is_lying(c: &Collider) -> bool {
    c.solver_groups().memberships == LYING
}

/// Whether this is only there to be met: it holds up nothing and has no bulk.
pub(crate) fn is_skirt(c: &Collider) -> bool {
    c.collision_groups().memberships == UNDER
}

pub(super) fn skirt(form: &Form) -> ColliderBuilder {
    let [from, to] = form.skirt;
    let (middle, half) = ((from + to) * 0.5 - Vec3::Y * RIDE, (to - from) * 0.5);
    let groups = InteractionGroups::new(UNDER, LIVING, InteractionTestMode::And);
    ColliderBuilder::cuboid(half.x, half.y, half.z).translation(middle).density(0.0).friction(0.3).collision_groups(groups)
}

/// One that a car can meet.
#[derive(Clone)]
struct Living {
    name: String,
    body: RigidBodyHandle,
    /// Which walker, for one who is.
    walker: Option<usize>,
    /// Off their feet, and so moved by the physics; held by the game, and so not to be moved.
    over: bool,
    held: bool,
}

impl World {
    /// All that could be in a car: who rides in one is meant to be, and who has hold of a rider.
    fn living(&self) -> Vec<Living> {
        let hauls = |name: &str| self.cars.list.iter().flat_map(|c| c.seats.iter().flatten()).any(|r| r.haul.as_ref().is_some_and(|h| h.by == name));
        // (each limb of one who is limp is a body, and is put out of it by itself)
        let limp = |name: &str| self.limp(name).is_some();
        let limbs = self.limp_limbs().map(|(name, body)| Living { name: name.into(), body, walker: None, over: true, held: false });
        let people = self.walkers.iter().enumerate().filter(|(_, w)| self.riding(&w.name).is_none() && !hauls(&w.name) && !limp(&w.name)).map(|(k, w)| Living {
            name: w.name.clone(),
            body: w.body,
            walker: Some(k),
            over: w.tumble.is_some(),
            held: w.held && w.tumble.is_none(),
        });
        let beasts = self.things.iter().filter(|t| !t.bones.is_empty() && self.walker(&t.name).is_none() && !limp(&t.name) && self.physics.bodies.get(t.body).is_some_and(|b| !b.is_fixed()));
        people
            .chain(beasts.map(|t| {
                let over = self.flung.iter().any(|f| f.body == t.body);
                Living { name: t.name.clone(), body: t.body, walker: None, over, held: !over }
            }))
            .chain(limbs)
            .collect()
    }

    /// Every limb of it, as it was last posed, and what it is solid as.
    fn flesh(&self, one: &Living) -> Vec<(Pose, SharedShape)> {
        let at = *self.physics.bodies[one.body].position();
        let capsule = |(a, b, r): (Vec3, Vec3, f32)| (Pose::IDENTITY, SharedShape::capsule(a, b, r));
        let solid = |c: &ColliderHandle| {
            let c = &self.physics.colliders[*c];
            (at * c.position_wrt_parent().copied().unwrap_or(Pose::IDENTITY), c.shared_shape().clone())
        };
        if self.physics.bodies[one.body].user_data & ragdoll::LIMP != 0 {
            return self.physics.bodies[one.body].colliders().iter().map(solid).collect();
        }
        let Some(w) = one.walker.map(|k| &self.walkers[k]) else {
            let limbs = self.posed_limbs(usize::MAX).find(|l| l.0 == one.body).map(|l| l.2).unwrap_or_default();
            return limbs.into_iter().map(capsule).chain(self.physics.bodies[one.body].colliders().iter().map(solid)).collect();
        };
        let middle = at.translation;
        let mut all: Vec<_> = w.soft.iter().map(|&(a, b, r)| capsule((a + middle, b + middle, r))).collect();
        // (one held is solid as more than they are, so that nobody steps over them)
        if one.over {
            all.extend(w.limbs.iter().map(solid));
        } else if !w.held && w.soft.is_empty() {
            all.push(solid(&w.collider));
        }
        all
    }

    /// The deepest any of these is in the car's body: how far, and the way out of it.
    fn deepest(&self, car: RigidBodyHandle, flesh: &[(Pose, SharedShape)]) -> Option<(f32, Vec3, Vec3)> {
        self.deepest_but(car, &[], flesh)
    }

    /// The same, less some of what it is solid as.
    fn deepest_but(&self, car: RigidBodyHandle, but: &[ColliderHandle], flesh: &[(Pose, SharedShape)]) -> Option<(f32, Vec3, Vec3)> {
        let body = &self.physics.bodies[car];
        let hulls = body.colliders().iter().filter(|c| !but.contains(c)).map(|&c| &self.physics.colliders[c]);
        let mut worst: Option<(f32, Vec3, Vec3)> = None;
        for hull in hulls {
            let at = *body.position() * hull.position_wrt_parent().copied().unwrap_or(Pose::IDENTITY);
            for (pose, limb) in flesh {
                let Ok(Some(met)) = contact(&at, hull.shape(), pose, &**limb, 0.0) else { continue };
                if -met.dist > worst.map_or(0.0, |w| w.0) {
                    worst = Some((-met.dist, met.normal1, met.point1));
                }
            }
        }
        worst
    }

    /// How deep somebody who sits in this body is in what of it is solid, by their limbs as last drawn. `but`
    /// is what the sitters themselves are solid as.
    pub(in crate::world) fn sunk_in(&self, body: RigidBodyHandle, but: &[ColliderHandle], walker: &str) -> Option<f32> {
        let (k, w) = self.walkers.iter().enumerate().find(|(_, w)| w.name == walker)?;
        let one = Living { name: w.name.clone(), body: w.body, walker: Some(k), over: false, held: true };
        Some(self.deepest_but(body, but, &self.flesh(&one)).map_or(0.0, |met| met.0))
    }

    /// Whether this one could be in that car, near enough to be measured.
    fn may_meet(&self, car: RigidBodyHandle, one: &Living) -> bool {
        let (car, other) = (&self.physics.bodies[car], &self.physics.bodies[one.body]);
        car.translation().distance(other.translation()) < 5.0 && (one.over || car.linvel().length() > MOVES)
    }

    /// Who is in the body of a car that moves, or fell into it: the one, the car, how deep.
    pub(crate) fn in_cars(&self) -> Vec<(String, String, f32)> {
        if self.cars.list.is_empty() {
            return Vec::new();
        }
        let living = self.living();
        let met = self.cars.list.iter().flat_map(|car| living.iter().filter(|one| self.may_meet(car.body, one)).map(move |one| (car, one)));
        met.filter_map(|(car, one)| Some((one.name.clone(), car.name.clone(), self.deepest(car.body, &self.flesh(one))?.0))).collect()
    }

    /// Put whoever is in a car out of it.
    pub(in crate::world) fn keep_out_of_cars(&mut self, posed: bool) {
        if self.cars.list.is_empty() {
            return;
        }
        if !posed {
            self.cars.brushed.clear();
        }
        let living = self.living();
        for i in 0..self.cars.list.len() {
            let car = self.cars.list[i].body;
            for one in living.iter().filter(|one| self.may_meet(car, one)).cloned().collect::<Vec<_>>() {
                for _ in 0..TRIES {
                    let Some((deep, way, at)) = self.deepest(car, &self.flesh(&one)) else { break };
                    self.cars.brushed.insert(one.name.clone());
                    self.push_clear(i, &one, deep + 0.002, way, at);
                }
            }
        }
    }

    /// Whoever stands where a door is held open steps back before it. (One that opens for somebody who
    /// gets in or out has them where they are to be already.)
    pub(in crate::world) fn keep_off_doors(&mut self, i: usize) {
        let car = &self.cars.list[i];
        if !car.held_open.contains(&true) {
            return;
        }
        let held = car.held_open;
        let pose = *self.physics.bodies[car.body].position();
        let doors = car.doors;
        for one in self.living().into_iter().filter(|one| !one.over && !one.held && one.walker.is_some()) {
            for (door, &open) in doors.iter().enumerate().filter(|(door, _)| held[*door]) {
                let at = self.physics.bodies[one.body].translation();
                let local = pose.inverse_transform_point(at);
                if local.y.abs() > 1.2 {
                    continue;
                }
                let hinge = model::hinge(door).with_y(local.y);
                // along it as it is shut, from the hinge
                let shut = model::DOORS.get(door).map_or(Vec3::X * 1.51, |&(_, front, back)| Vec3::NEG_Z * (front - back));
                let along = Quat::from_rotation_y(-hinge.x.signum() * open * SWING) * shut;
                let nearest = hinge + along * ((local - hinge).dot(along) / along.length_squared()).clamp(0.0, 1.0);
                let off = local - nearest;
                let deep = DOOR_ROOM - off.length();
                if deep <= 0.0 {
                    continue;
                }
                let way = pose.rotation * off;
                let way = way.with_y(0.0).normalize_or_zero();
                // a step back, and not a jump
                let ends = at + way * self.free_way(&one, way, deep.min(4.0 * DT));
                self.physics.bodies[one.body].set_translation(ends, true);
                if let Some(k) = one.walker {
                    let solid = self.walkers[k].collider;
                    self.physics.colliders[solid].set_position(Pose::from_translation(ends));
                }
            }
        }
    }

    fn push_clear(&mut self, i: usize, one: &Living, deep: f32, way: Vec3, at: Vec3) {
        let car = self.cars.list[i].body;
        let pose = *self.physics.bodies[car].position();
        let mut push = way * deep;
        // never down into the ground; and one on their feet is not lifted on to the bonnet
        if way.y < -0.3 || !one.over && way.y.abs() > 0.3 {
            let local = pose.inverse_transform_point(at);
            let half = self.cars.list[i].form.half;
            let (side, end) = (half.x + 0.01 - local.x.abs(), half.y + 0.06 - local.z.abs());
            let out = if side < end { Vec3::X * local.x.signum() } else { Vec3::Z * local.z.signum() };
            let out = pose.rotation * out;
            push = Vec3::new(out.x, 0.0, out.z).normalize_or_zero() * side.min(end).clamp(0.02, 0.25);
        } else if !one.over {
            push.y = 0.0;
        }
        let far = push.length();
        let way = push.normalize_or_zero();
        let free = if one.held { 0.0 } else { self.free_way(one, way, far) };
        let ends = self.physics.bodies[one.body].translation() + way * free;
        let ground = self.height_at(ends.x, ends.z);
        let body = &mut self.physics.bodies[one.body];
        if free > 0.0 {
            let mut to = ends;
            if !one.over && let Some(ground) = ground {
                to.y = to.y.max(ground + 0.9 + HOVER);
            }
            body.set_translation(to, true);
            if let Some(w) = one.walker.map(|k| &self.walkers[k]).filter(|_| !one.over) {
                self.physics.colliders[w.collider].set_position(Pose::from_translation(to));
            }
        }
        let going = self.physics.bodies[car].velocity_at_point(at);
        // it is carried along by what it lies against, and not gone into again
        let body = &mut self.physics.bodies[one.body];
        let into = (body.linvel() - going).dot(way);
        if one.over && into < 0.0 {
            body.set_linvel(body.linvel() - way * into, true);
        }
        // and the game is told where that has them
        let (at, velocity) = (*body.position(), body.linvel());
        let now = match one.walker {
            Some(k) => self.walkers[k].tumble.as_mut(),
            None => self.flung.iter_mut().find(|f| f.body == one.body).map(|f| &mut f.now),
        };
        if let Some(now) = now {
            (now.at, now.velocity) = (at, velocity);
        }
        // what they could not give, the car does
        let left = far - free;
        if left > 1e-4 {
            let flat = Vec3::new(way.x, 0.0, way.z);
            let body = &mut self.physics.bodies[car];
            body.set_translation(body.translation() - flat * left, true);
            let on = body.linvel().dot(flat);
            if on > 0.0 {
                body.set_linvel(body.linvel() - flat * on, true);
            }
        }
    }

    /// How far one of them can go this way before something that does not give.
    fn free_way(&self, one: &Living, way: Vec3, far: f32) -> f32 {
        let firm = |c: ColliderHandle, collider: &Collider| {
            let body = collider.parent();
            !collider.is_sensor()
                && !self.is_walker(c)
                && body != Some(one.body)
                && body.is_none_or(|b| self.physics.bodies[b].is_fixed())
                && Some(collider.user_data as usize) != self.ground
        };
        let queries = self.physics.query_pipeline_with_filter(QueryFilter::default().predicate(&firm));
        let options = ShapeCastOptions { max_time_of_impact: far, stop_at_penetration: false, ..Default::default() };
        let from = self.physics.bodies[one.body].center_of_mass();
        let radius = if one.over { 0.16 } else { 0.28 };
        queries.cast_shape(&Pose::from_translation(from), way, &Ball::new(radius), options).map_or(far, |(_, hit)| hit.time_of_impact.min(far))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Somebody as a game poses them, arms a little out, turned by `turn` about their middle.
    fn person(turn: Quat) -> Vec<(Vec3, Vec3, f32)> {
        let limb = |a: [f32; 3], b: [f32; 3], r: f32| (turn * (Vec3::from(a) - Vec3::Y * 0.9), turn * (Vec3::from(b) - Vec3::Y * 0.9), r);
        let mut all = vec![limb([0.0, 0.95, 0.0], [0.0, 1.35, 0.0], 0.14), limb([0.0, 1.6, 0.0], [0.0, 1.65, 0.0], 0.11)];
        for s in [-1.0, 1.0] {
            all.push(limb([0.1 * s, 0.9, 0.0], [0.11 * s, 0.08, 0.0], 0.07));
            all.push(limb([0.2 * s, 1.4, 0.0], [0.38 * s, 0.85, 0.05], 0.045));
        }
        all
    }

    #[test]
    fn a_door_that_swings_has_whoever_stands_by_it_step_back() {
        for (door, x, z) in [("fl", 1.45, 0.1), ("fr", -1.45, 0.1), ("rl", 1.4, -0.9), ("back", 0.2, -2.7)] {
            let mut world = World::new();
            world.set_terrain(Terrain::from_fn(64, 2.0, |_, _| 0.0));
            world.add_car("car", Car::default(), Vec3::ZERO, 0.0);
            world.add_walker("anna", Vec3::new(x, 0.0, z), 0.0);
            for _ in 0..60 {
                world.step(&Input::default());
            }
            let stood = world.walker_motion("anna").expect("anna").feet;
            let (mut was, mut fastest) = (stood, 0.0f32);
            for open in [true, false] {
                world.open_door("car", door, open);
                for _ in 0..60 {
                    world.step(&Input::default());
                    let now = world.walker_motion("anna").expect("anna").feet;
                    fastest = fastest.max(now.distance(was));
                    was = now;
                }
            }
            let moved = was.distance(stood);
            println!("{door}: {moved:.2} m back, {fastest:.3} m in a step");
            assert!(moved > 0.05 && moved < 1.1, "{door}: {moved}");
            assert!(fastest < 0.08, "{door}: {fastest}");
        }
    }

    /// Run into anna at so many metres a second, with the car turned `slew` from the way it goes;
    /// thrown as a game throws her if `thrown`, else only shoved. Gives how deep she was in it at worst.
    fn meet(speed: f32, slew: f32, facing: f32, thrown: bool, off: f32, wall: bool) -> f32 {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(256, 2.0, |_, _| 0.0));
        world.add_car("car", Car::default(), Vec3::ZERO, slew);
        world.add_walker("anna", Vec3::new(off, 0.0, 6.0 + speed * 0.3), facing);
        if wall {
            world.add_box("wall", Vec3::new(0.0, 1.0, 7.0 + speed * 0.3), Vec3::new(6.0, 1.0, 0.2), [0.5; 3], false);
        }
        let mut worst: f32 = 0.0;
        let mut met = false;
        for step in 0..420 {
            if step == 30 {
                world.unpark(0);
            }
            if step >= 30 && !met {
                let body = world.cars.list[0].body;
                let body = &mut world.physics.bodies[body];
                let y = body.linvel().y;
                body.set_linvel(Vec3::new(0.0, y, speed), true);
                body.set_angvel(Vec3::ZERO, true);
            }
            world.drive("car", Drive { throttle: 0.01, ..Default::default() });
            world.step(&Input::default());
            for hit in world.car_hits().to_vec() {
                met |= wall || step > 200;
                if hit.what == "anna" && thrown && hit.throw != Vec3::ZERO {
                    world.tumble("anna", hit.throw);
                }
            }
            let turn = world.tumbling("anna").map_or(Quat::from_rotation_y(facing), |t| t.at.rotation);
            let at = world.physics.bodies[world.walker("anna").unwrap().body].translation();
            let limbs: Vec<_> = person(turn).into_iter().map(|(a, b, r)| (a + at, b + at, r)).collect();
            world.set_limbs("anna", &limbs);
            for (who, _, deep) in world.in_cars() {
                assert_eq!(who, "anna");
                worst = worst.max(deep);
            }
        }
        assert!(world.cars.struck.contains_key("anna"), "never met: {speed} {slew}");
        worst
    }

    #[test]
    fn no_limb_is_ever_in_a_car_whatever_its_speed_and_from_any_side() {
        let mut bad = Vec::new();
        for speed in [2.0, 5.0, 15.0, 30.0] {
            // its nose, its side and its tail first
            for slew in [0.0, PI / 2.0, PI] {
                // her front, side and back to it
                for facing in [PI, PI / 2.0, 0.0] {
                    for (thrown, off) in [(true, 0.0), (true, 0.8), (false, 0.3)] {
                        let deep = meet(speed, slew, facing, thrown, off, false);
                        if deep > 0.03 {
                            bad.push(format!("{speed} m/s slew {slew:.1} facing {facing:.1} thrown {thrown} off {off}: {deep:.2}"));
                        }
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{} in the car:\n{}", bad.len(), bad.join("\n"));
    }

    #[test]
    fn who_lies_in_its_way_is_not_driven_over() {
        for speed in [2.0, 5.0, 15.0, 30.0] {
            for turn in [0.0, PI / 2.0] {
                let mut world = World::new();
                world.set_terrain(Terrain::from_fn(256, 2.0, |_, _| 0.0));
                world.add_car("car", Car::default(), Vec3::ZERO, 0.0);
                let feet = Vec3::new(0.0, 0.0, 10.0 + speed);
                world.add_walker("anna", feet, 0.0);
                // on her back, along the road or across it
                let lies = Pose::from_parts(feet + Vec3::Y * 0.16, Quat::from_rotation_y(turn) * Quat::from_rotation_x(-PI / 2.0));
                let mut met = false;
                for step in 0..360 {
                    let body = world.cars.list[0].body;
                    if step == 30 {
                        world.unpark(0);
                    }
                    if step >= 30 && !met {
                        let body = &mut world.physics.bodies[body];
                        body.set_linvel(Vec3::new(0.0, body.linvel().y, speed), true);
                    }
                    world.drive("car", Drive { throttle: 0.01, ..Default::default() });
                    if world.tumbling("anna").is_none() {
                        let limbs: Vec<_> = person(lies.rotation).into_iter().map(|(a, b, r)| (a + lies.translation, b + lies.translation, r)).collect();
                        world.hold_walker("anna", feet, 0.0, &limbs);
                    }
                    world.step(&Input::default());
                    if let Some(hit) = world.car_hits().first().cloned().filter(|_| !met) {
                        met = true;
                        let throw = if hit.throw == Vec3::ZERO { hit.way * 1.3 } else { hit.throw };
                        world.tumble_from("anna", lies, throw);
                    }
                    let at = world.tumbling("anna").map_or(lies, |t| t.at);
                    let from = world.physics.bodies[world.walker("anna").unwrap().body].translation();
                    let limbs: Vec<_> = person(at.rotation).into_iter().map(|(a, b, r)| (a + at.translation, b + at.translation, r)).collect();
                    assert!(world.tumbling("anna").is_none() || from.distance(at.translation) < 0.01);
                    world.set_limbs("anna", &limbs);
                    let deep = world.in_cars().iter().map(|m| m.2).fold(0.0, f32::max);
                    assert!(deep < 0.04, "{speed} m/s, turned {turn:.1}, step {step}: {deep}");
                }
                assert!(met, "driven past at {speed}");
            }
        }
    }

    #[test]
    fn against_a_wall_it_is_the_car_that_stops() {
        for speed in [2.0, 8.0, 20.0] {
            let deep = meet(speed, 0.0, PI, speed > 3.0, 0.1, true);
            assert!(deep < 0.05, "{speed} m/s: {deep}");
        }
    }
}
