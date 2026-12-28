//! Swimming: a walker out of their depth floats with the head up, treads water or strokes along, and
//! stands again where the feet find the bed. At a bank too steep to wade out by, or a jetty, they
//! haul themselves out. While they swim their capsule lies along the body, so that head and feet
//! stay solid. They dive with `Controls::dive`, rise with the jump and drift up by themselves. The
//! game poses them by what `World::swimming` says.

use super::*;

/// Water this deep is swum, and in water shallower than `LEAVE` one stands again.
pub(super) const ENTER: f32 = 1.35;
const LEAVE: f32 = 1.15;
/// How far under the surface the soles of one who floats upright are.
const FLOAT: f32 = 1.35;
/// Metres a second at an easy stroke and at a fast one.
const PACE: [f32; 2] = [1.15, 2.2];
/// Metres a second gained, and lost at rest, in a second; and how fast one turns, in radians.
const GATHER: f32 = 2.4;
const GLIDE: f32 = 1.3;
const TURNS: f32 = 3.2;
/// The body as it lies: half its length without the ends, its radius, and how far its middle is over
/// the soles of one who floats upright.
const LONG: f32 = 0.65;
const THICK: f32 = 0.3;
const LIES: f32 = 1.05;
/// Slower than this at a full stroke something is in the way. Seconds of pushing against it before climbing out, how far ahead there has to be somewhere to
/// stand, and how high over the water that can be.
const STOPPED: f32 = 0.2;
const PUSH: f32 = 0.25;
const AHEAD: f32 = 1.2;
const LEDGE: f32 = 1.2;
/// Metres a second a diver goes down, up, and drifts up when asked for neither; and how fast they
/// take that speed up, a second.
const DOWN: f32 = 1.2;
const UP: f32 = 1.4;
const DRIFT: f32 = 0.15;
const TAKES: f32 = 3.0;
/// How much lower than on the surface a diver lies over the soles, so that the bed is within reach,
/// and how fast they get there, metres a second.
const LOWER: f32 = 0.6;
const SINKS: f32 = 1.4;
/// With the soles this far under the surface the mouth is under too.
const MOUTH: f32 = 1.6;

/// What a swimmer is doing, for a game to pose them by.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Swim {
    /// Stroking along; otherwise treading water.
    pub going: bool,
    /// At the fast stroke.
    pub fast: bool,
    /// Climbing out on to something.
    pub out: bool,
    /// The mouth is under the surface.
    pub under: bool,
    /// How much lower than on the surface the body lies over `feet`, 0 to 0.6 m: a diver goes down
    /// to the bed, and `feet` does not go into it.
    pub low: f32,
    /// Metres a second upwards.
    pub rise: f32,
}

/// On the way out of the water: the middle of the body from here to there, and if there is a steep
/// face, the way it faces.
#[derive(Clone, Copy)]
struct Haul {
    from: Vec3,
    to: Vec3,
    face: Option<Vec3>,
    /// How far through it is, 0 to 1, and how many seconds it takes.
    t: f32,
    seconds: f32,
}

/// How a walker is getting on in deep water.
#[derive(Default)]
pub(super) struct Afloat {
    swim: Option<Swim>,
    /// Metres a second over the ground.
    over: Vec3,
    /// The capsule is lying down: there is room for it.
    lying: bool,
    /// Under the surface because they want to be, and how much lower they lie for it.
    diving: bool,
    low: f32,
    time: f32,
    pushing: f32,
    haul: Option<Haul>,
    /// How far the camera's target is over where it would be for one who walks.
    pub(super) eye: f32,
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The capsule of a swimmer whose heading this is, measured from the middle of the body, for one who
/// lies so much lower than on the surface.
fn laid(facing: f32, low: f32) -> Pose {
    let along = Quat::from_rotation_y(facing) * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
    Pose::from_parts(Vec3::Y * (LIES - low - 0.9 - HOVER), along)
}

impl World {
    /// What a walker in water too deep to stand in is doing; none for one who is not swimming. They
    /// swim by themselves from 1.35 m of water and stand again in 1.15: pose them so.
    /// `walker_motion`'s `feet` is where the soles would be of one floating upright.
    pub fn swimming(&self, name: &str) -> Option<Swim> {
        self.walker(name)?.water.swim
    }

    /// Take a walker out of the water, before they are put somewhere or held in a pose.
    pub(super) fn leave_water(&mut self, name: &str) {
        self.end_vault(name);
        if let Some(i) = self.walkers.iter().position(|w| w.name == name && w.water.swim.is_some()) {
            self.upright(i);
            self.walkers[i].water = Afloat::default();
        }
    }

    /// Give a walker the capsule they walk in.
    fn upright(&mut self, i: usize) {
        self.shape(i, SharedShape::capsule_y(0.6, 0.3), Pose::IDENTITY);
        self.physics.colliders[self.walkers[i].collider].set_enabled(true);
        self.walkers[i].water.lying = false;
    }

    pub(super) fn shape(&mut self, i: usize, shape: SharedShape, at: Pose) {
        let w = &self.walkers[i];
        let body = *self.physics.bodies[w.body].position();
        let collider = &mut self.physics.colliders[w.collider];
        collider.set_shape(shape);
        collider.set_position_wrt_parent(at);
        // it looks about from there before the next step of the physics
        collider.set_position(body * at);
    }

    /// Whether nothing but what is loose is in the way of a walker's capsule there.
    pub(super) fn fits(&self, i: usize, half: f32, at: Pose) -> bool {
        let stays = |_: ColliderHandle, c: &Collider| c.parent().is_none_or(|b| !self.physics.bodies[b].is_dynamic());
        let filter = QueryFilter::default().exclude_rigid_body(self.walkers[i].body).predicate(&stays);
        let thick = THICK - 0.005;
        // the physics does not test a height field for this, so the ground is asked how far off it is
        let clear = |p: Vec3| {
            let h = |x: f32, z: f32| self.height_at(x, z).unwrap_or(f32::MIN);
            let (e, high) = (0.05, h(p.x, p.z));
            let faces = Vec3::new(h(p.x - e, p.z) - h(p.x + e, p.z), 2.0 * e, h(p.x, p.z - e) - h(p.x, p.z + e));
            (p.y - high) * faces.normalize_or(Vec3::Y).y > thick
        };
        if self.terrain.is_some() && !(-2..=2).all(|k| clear(at * (Vec3::Y * half * k as f32 * 0.5))) {
            return false;
        }
        let shape = Capsule::new(Vec3::Y * -half, Vec3::Y * half, thick);
        self.physics.query_pipeline_with_filter(filter).intersect_shape(at, &shape).next().is_none()
    }

    /// One frame of a walker's swimming; false for one who has the ground to walk on.
    pub(super) fn swim(&mut self, i: usize, order: &Steer) -> bool {
        let Some(level) = self.water_level() else { return false };
        let follow = 1.0 - (-18.0 * DT).exp();
        let w = &self.walkers[i];
        let (body, feet) = (w.body, self.feet_of(w));
        let from = self.physics.bodies[body].translation();
        // how deep the water is there
        let depth = |p: Vec3| self.height_at(p.x, p.z).map_or(f32::MAX, |bed| level - bed);
        let wish = Vec3::new(order.go.x, 0.0, order.go.z).clamp_length_max(1.0);
        let way = wish.normalize_or_zero();
        if w.water.swim.is_none() {
            if level - feet.y < LEAVE || depth(feet) < ENTER {
                self.walkers[i].water.eye *= 1.0 - follow;
                return false;
            }
            let w = &mut self.walkers[i];
            let ahead = if way == Vec3::ZERO { Vec3::new(w.facing.sin(), 0.0, w.facing.cos()) } else { way };
            w.water = Afloat { swim: Some(Swim::default()), over: ahead * w.speed, eye: w.water.eye, ..Default::default() };
            (w.climbing, w.loose) = (None, (0.0, Vec3::ZERO));
            self.ripple(feet, 0.6);
        } else if w.water.haul.is_none() && level - feet.y < 0.5 {
            // lifted clear of the water
            self.upright(i);
            self.walkers[i].water.swim = None;
            return false;
        }

        let next = match self.walkers[i].water.haul {
            Some(haul) => self.haul(i, haul),
            None => self.stroke(i, order, wish, way, level),
        };
        let w = &mut self.walkers[i];
        // the camera looks at the surface, whatever the body does under it, or at one who dives, and
        // comes and goes gently
        let height = self.camera.height;
        let was = from.y + height + w.water.eye;
        let to = match w.water.swim {
            Some(_) if w.water.diving => next.y + height - w.water.low - 0.1,
            Some(s) if !s.out => level + height - 0.15,
            _ => next.y + height,
        };
        w.water.eye = was + (to - was) * follow - next.y - height;
        w.velocity = Vec3::new(next.x - from.x, 0.0, next.z - from.z) / DT;
        w.speed = w.velocity.length();
        self.physics.bodies[body].set_next_kinematic_translation(next);
        true
    }

    /// Turn, float and stroke: where the middle of the body goes to.
    fn stroke(&mut self, i: usize, order: &Steer, wish: Vec3, way: Vec3, level: f32) -> Vec3 {
        let w = &self.walkers[i];
        let body = w.body;
        let from = self.physics.bodies[body].translation();
        // the body turns, and lies down, only where there is room for its length
        let (facing, was_lying) = (w.facing, w.water.lying);
        let mut turned = facing;
        if let Some(to) = order.face.or((way != Vec3::ZERO).then(|| way.x.atan2(way.z))) {
            let turn = (to - facing + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
            turned += turn.clamp(-TURNS * DT, TURNS * DT);
        }
        // the waves lift one
        let still = level;
        let level = self.water_at(from.x, from.z).unwrap_or(level);
        // down on the surface rather than up from the bed: `rest` is where one floats
        let bed = self.height_at(from.x, from.z).unwrap_or(f32::MIN);
        let rest = (level - FLOAT + (w.water.time * 2.1).sin() * 0.02).max(bed) + 0.9 + HOVER;
        let diving = order.dive || w.water.diving && from.y < rest - 0.03;
        // as low as asked, but over whatever ground there is from the hands to the feet
        let sunk = if diving { (w.water.low + SINKS * DT).min(LOWER) } else { (w.water.low - SINKS * DT).max(0.0) };
        let ahead = Vec3::new(facing.sin(), 0.0, facing.cos());
        let highest = (-4..=4)
            .filter_map(|k| self.height_at(from.x + ahead.x * 0.25 * k as f32, from.z + ahead.z * 0.25 * k as f32))
            .fold(f32::MIN, f32::max);
        let low = sunk.min((from.y - 0.9 - HOVER + LIES - highest - THICK - 0.1).max(0.0));
        let room = |facing: f32| self.fits(i, LONG, Pose::from_translation(from) * laid(facing, low));
        let (heading, lying) = if room(turned) {
            (turned, true)
        } else if was_lying && room(facing) {
            (facing, true)
        } else {
            (turned, false)
        };
        if lying {
            self.shape(i, SharedShape::capsule_y(LONG, THICK), laid(heading, low));
        } else if was_lying {
            self.upright(i);
        }

        let w = &mut self.walkers[i];
        (w.facing, w.water.lying, w.grounded) = (heading, lying, false);
        (w.water.diving, w.water.low) = (diving, low);
        w.water.time += DT;
        let most = if order.run { way * PACE[1] } else { wish * PACE[0] };
        let rate = if way == Vec3::ZERO { GLIDE } else { GATHER };
        w.water.over += (most - w.water.over).clamp_length_max(rate * DT);
        // the water bears one up, and stops a fall quickly; a diver goes the way they want
        w.fall += if diving {
            let want = if order.dive { -DOWN } else if order.jump { UP } else { DRIFT };
            (want - w.fall) * TAKES * DT
        } else {
            ((rest - from.y) * 10.0 - w.fall * 4.0) * DT
        };
        if w.fall < if diving { -1.5 } else { -1.0 } {
            w.fall *= (-5.0 * DT).exp();
        }
        let desired = (w.water.over + Vec3::Y * w.fall) * DT;
        let mut controller = w.controller;
        (controller.snap_to_ground, controller.autostep) = (None, None);

        let collider = &self.physics.colliders[w.collider];
        let (shape, pose) = (collider.shared_shape().clone(), *collider.position());
        let filter = QueryFilter::default().exclude_rigid_body(body);
        let mut hits = Vec::new();
        let queries = self.physics.query_pipeline_with_filter(filter);
        let moved = controller.move_shape(DT, &queries, shape.as_ref(), &pose, desired, |hit| hits.push(hit)).translation;
        let mut queries = self.physics.broad_phase.as_query_pipeline_mut(
            self.physics.narrow_phase.query_dispatcher(),
            &mut self.physics.bodies,
            &mut self.physics.colliders,
            filter,
        );
        controller.solve_character_collision_impulses(DT, &mut queries, shape.as_ref(), 70.0, &hits);

        let mut next = from + moved;
        if let Some(ground) = self.terrain.as_ref().filter(|g| g.covers(from.x, from.z)) {
            // the ground's edge is a wall and nobody goes under it, as for one who walks
            let edge = (ground.half() - 0.3).max(0.0);
            (next.x, next.z) = (next.x.clamp(-edge, edge), next.z.clamp(-edge, edge));
            next.y = next.y.max(ground.height_at(next.x, next.z) + 0.9);
        }
        let went = next - from;
        let w = &mut self.walkers[i];
        // what stops one takes the speed away
        w.water.over = (Vec3::new(went.x, 0.0, went.z) / DT).clamp_length_max(w.water.over.length());
        if (went.y - desired.y).abs() > 0.001 {
            w.fall = went.y / DT;
        }
        let held = way != Vec3::ZERO && way.dot(went) < STOPPED * wish.length() * DT;
        w.water.pushing = if held { w.water.pushing + DT } else { 0.0 };
        let (blocked, going) = (w.water.pushing > PUSH, way != Vec3::ZERO && lying && !held);
        let under = low > LOWER * 0.5 || level - (next.y - 0.9 - HOVER) > MOUTH;
        let was_under = w.water.swim.is_some_and(|s| s.under);
        w.water.swim = Some(Swim { going, fast: going && order.run, out: false, under, low, rise: went.y / DT });
        if under != was_under {
            self.ripple(next, 0.5);
        }

        // the feet have found the bed
        let bed = self.height_at(next.x, next.z).unwrap_or(f32::MIN);
        if still - bed < LEAVE && self.room_at(Vec3::new(next.x, bed, next.z), 0.25) {
            next.y = self.resting(next.x, next.z, next.y);
            self.stand(i, None);
        } else if blocked && !diving && let Some(haul) = self.way_out(i, from, way, level) {
            // nothing is bumped into on the way: where it ends has been looked at
            self.physics.colliders[self.walkers[i].collider].set_enabled(false);
            let w = &mut self.walkers[i];
            (w.water.haul, w.water.swim, w.fall) = (Some(haul), Some(Swim { out: true, ..Default::default() }), 0.0);
            return from;
        }
        next
    }

    /// On their feet again, or with hands and feet on a face that faces so.
    fn stand(&mut self, i: usize, face: Option<Vec3>) {
        self.upright(i);
        let w = &mut self.walkers[i];
        (w.climbing, w.grounded, w.fall) = (face, true, 0.0);
        w.water = Afloat { eye: w.water.eye, ..Default::default() };
    }

    /// Against a bank, a rock or a jetty: the shallows or the ledge just beyond, if there is room to
    /// stand there, or else a face to climb.
    fn way_out(&self, i: usize, from: Vec3, way: Vec3, level: f32) -> Option<Haul> {
        let haul = |to: Vec3, face| {
            let seconds = 0.5 + 0.2 * (to.y - from.y).max(0.0);
            Some(Haul { from, to, face, t: 0.0, seconds })
        };
        let ahead = from + way * AHEAD;
        let ray = Ray::new(Vec3::new(ahead.x, level + LEDGE, ahead.z), -Vec3::Y);
        let queries = self.physics.query_pipeline_with_filter(QueryFilter::only_fixed());
        if let Some((_, hit)) = queries.cast_ray_and_get_normal(&ray, LEDGE + LEAVE, true)
            && hit.time_of_impact > 0.01
            && hit.normal.y > HANDS.to_radians().cos()
        {
            let mut to = ray.point_at(hit.time_of_impact) + Vec3::Y * (0.9 + HOVER);
            // on a slope the round end of the capsule rests higher
            to.y += 0.3 * (1.0 / hit.normal.y - 1.0);
            let over = Vec3::new(from.x, to.y + 0.05, from.z);
            let clear = |p: Vec3| self.fits(i, 0.6, Pose::from_translation(p));
            if clear(to + Vec3::Y * 0.05) && (to.y < from.y || clear(over)) {
                return haul(to, None);
            }
        }
        // the nearest of the face that is near enough the surface
        let near = (1..=8).map(|k| from + way * 0.25 * k as f32);
        let on = near.into_iter().find(|p| self.height_at(p.x, p.z).is_some_and(|h| h > level - 0.8))?;
        let face = self.normal_at(on.x, on.z);
        let into = -Vec3::new(face.x, 0.0, face.z).normalize_or_zero();
        let steep = (HANDS..=SHEER).contains(&face.y.clamp(-1.0, 1.0).acos().to_degrees());
        if !steep || way.dot(into) < 0.5 {
            return None;
        }
        haul(Vec3::new(on.x, self.resting(on.x, on.z, from.y), on.z), Some(face))
    }

    /// Up first and then over.
    fn haul(&mut self, i: usize, mut haul: Haul) -> Vec3 {
        haul.t += DT / haul.seconds;
        let mut next = haul.from.lerp(haul.to, ease(haul.t));
        next.y = haul.from.y + (haul.to.y - haul.from.y) * ease(haul.t / 0.55);
        let toward = haul.face.map_or(haul.to - haul.from, |n| -n);
        let w = &mut self.walkers[i];
        let turn = toward.x.atan2(toward.z) - w.facing;
        let turn = (turn + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        w.facing += turn * 12.0 * DT;
        w.water.haul = Some(haul);
        if haul.t >= 1.0 {
            self.stand(i, haul.face);
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_script;

    /// Dry ground at -Z going down at so many degrees to a bed 4 m under the water.
    fn shore(degrees: f32) -> World {
        let mut world = World::new();
        let fall = degrees.to_radians().tan();
        world.set_terrain(Terrain::from_fn(128, 0.5, move |_, z| (1.0 - (z + 10.0) * fall).clamp(-4.0, 1.0)));
        world.add_water(0.0, 32.0);
        world.add_player(Vec3::new(0.0, 1.0, -12.0), 0.0);
        world
    }

    #[test]
    fn deep_water_is_swum_and_waded_out_of() {
        let script = "wait 30\nexpect swimming 0\nforward 700\nexpect swimming 1\nexpect grounded false\nexpect depth > 1.3\n\
                      expect depth < 1.4\nwait 120\nexpect swimming 1\nexpect depth > 1.3\nexpect depth < 1.4\n\
                      back 1100\nexpect swimming 0\nexpect grounded true\nexpect y > 1.8\nexpect clips 0\nexpect warnings 0";
        assert_eq!(run_script(shore(20.0), script), 0);
    }

    #[test]
    fn a_swimmer_has_an_easy_stroke_and_a_fast_one() {
        let mut world = shore(20.0);
        let gone = |world: &mut World, forward: f32, run: bool| {
            let input = Input { forward, run, ..Default::default() };
            (0..120).for_each(|_| world.step(&input));
            let z = world.value("z").expect("the player");
            (0..60).for_each(|_| world.step(&input));
            world.value("z").expect("the player") - z
        };
        world.move_thing("player", Pose::from_translation(Vec3::new(0.0, -1.35, 8.0)));
        let (still, easy, fast) = (gone(&mut world, 0.0, false), gone(&mut world, 1.0, false), gone(&mut world, 1.0, true));
        assert!(still.abs() < 0.01 && (easy - 1.15).abs() < 0.03 && (fast - 2.2).abs() < 0.03, "{still} {easy} {fast}");
        assert!(world.swimming("player").is_some_and(|s| s.going && s.fast && !s.under && !s.out));
    }

    /// Back and forth over the depths where one starts and stops swimming: it does not change from step to step.
    #[test]
    fn at_the_edge_of_ones_depth_it_does_not_flicker() {
        let mut world = shore(8.0);
        let (mut was, mut at) = (false, Vec::new());
        for step in 0..3000 {
            let forward = if step < 1200 { 1.0 } else if step / 20 % 2 == 0 { 1.0 } else { -1.0 };
            world.step(&Input { forward: if step == 0 { 0.0 } else { forward }, ..Default::default() });
            let is = world.swimming("player").is_some();
            if is != was {
                at.push(step);
            }
            was = is;
            if step == 1199 {
                // to just inside of it, where one still walks
                world.move_thing("player", Pose::from_translation(Vec3::new(0.0, -1.3, 6.366)));
                (at, was) = (Vec::new(), false);
            }
        }
        assert!(at.len() <= 2 && at.windows(2).all(|c| c[1] - c[0] > 60), "changes at {at:?}");
        assert!(world.clips.is_empty());
    }

    /// From 9 m up, a dive goes under and comes up again; the camera stays over the water.
    #[test]
    fn a_fall_into_deep_water_comes_up_again() {
        let mut world = shore(20.0);
        world.move_thing("player", Pose::from_translation(Vec3::new(0.0, 9.0, 14.0)));
        let mut lowest = 0.0f32;
        for _ in 0..400 {
            world.step(&Input::default());
            let m = world.player_motion().expect("the player");
            lowest = lowest.min(m.feet.y);
            assert!(m.feet.y > -4.05, "through the bed: {}", m.feet.y);
            assert!(world.camera().0.y > 0.2, "the camera is under: {}", world.camera().0);
        }
        let feet = world.player_motion().expect("the player").feet.y;
        assert!(lowest < -2.0 && (feet + 1.35).abs() < 0.05, "{lowest} {feet}");
        assert!(world.swimming("player").is_some() && world.clips.is_empty());
    }

    /// Banks too steep to wade out by are climbed out on, and so is a jetty with nothing but its
    /// side in the water; a wall is not.
    #[test]
    fn steep_banks_and_a_jetty_are_climbed_out_on() {
        for degrees in [35.0, 45.0, 55.0, 70.0] {
            let mut world = shore(degrees);
            world.move_thing("player", Pose::from_translation(Vec3::new(0.0, -1.35, 0.0)));
            let script = "wait 60\nexpect swimming 1\nback 1800\nexpect swimming 0\nexpect y > 1.8\nexpect clips 0\nexpect warnings 0";
            assert_eq!(run_script(world, script), 0, "{degrees} degrees");
            // and down it again into the water
            let script = "wait 30\nforward 900\nexpect swimming 1\nexpect depth > 1.3\nexpect clips 0\nexpect warnings 0";
            assert_eq!(run_script(shore(degrees), script), 0, "in, {degrees} degrees");
        }
        for (high, swimming, y) in [(0.6, 0, 1.4), (3.0, 1, -1.0)] {
            let mut world = shore(20.0);
            world.add_box("jetty", Vec3::new(0.0, high - 2.5, 20.0), Vec3::new(3.0, 2.5, 2.0), [1.0; 3], false);
            world.move_thing("player", Pose::from_translation(Vec3::new(0.0, -1.35, 14.0)));
            let script = format!("wait 60\nforward 270\nexpect swimming {swimming}\nexpect y > {y}\nexpect clips 0\nexpect warnings 0");
            assert_eq!(run_script(world, &script), 0, "{high} m high");
        }
    }

    /// Head and feet are solid: one stops with the head at a wall and does not turn through it.
    #[test]
    fn a_swimmer_is_as_long_as_they_lie() {
        let mut world = shore(20.0);
        world.add_box("wall", Vec3::new(0.0, 0.0, 20.0), Vec3::new(8.0, 5.0, 1.0), [1.0; 3], false);
        world.move_thing("player", Pose::from_translation(Vec3::new(0.0, -1.35, 14.0)));
        let script = "wait 60\nforward 420\nexpect swimming 1\nexpect z < 18.06\nexpect z > 17.9\nleft 60\nforward+left 60\nexpect clips 0";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn one_who_is_held_or_put_ashore_is_as_they_were() {
        let mut world = shore(20.0);
        world.move_thing("player", Pose::from_translation(Vec3::new(0.0, -1.35, 14.0)));
        (0..60).for_each(|_| world.step(&Input::default()));
        assert!(world.swimming("player").is_some());
        world.hold_walker("player", Vec3::new(0.0, 1.0, -12.0), 0.0, &[]);
        assert!(world.swimming("player").is_none());
        world.release_walker("player");
        assert_eq!(run_script(world, "wait 60\nexpect swimming 0\nexpect y > 1.9\nexpect y < 1.94\nexpect grounded true\nexpect clips 0"), 0);
    }
}
