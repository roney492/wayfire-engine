//! Getting about without getting stuck. A `Mover` is a body, long or round, that `World::go` takes
//! towards a goal a frame at a time: it keeps its whole length out of what is solid, goes round what
//! is in the way, backs out of where it cannot turn, and notices when it is getting nowhere.

use rapier3d::parry::query;

use super::*;

/// How near its middle or its nose is to a goal for it to be there.
const NEAR: f32 = 0.4;
/// Seconds of each of the steps a way is looked along, and how many of them.
const STEP: f32 = 0.2;
const STEPS: usize = 6;
/// The paces tried, of the one asked for: less than nothing is backwards.
const PACES: [f32; 6] = [1.0, 0.75, 0.5, 0.2, 0.0, -0.5];
/// For one that gathers speed: the headings tried instead, in radians to either side of its goal.
const ASIDE: [f32; 10] = [0.0, 0.3, -0.3, 0.65, -0.65, 1.1, -1.1, 1.7, -1.7, STRAIGHT];
/// And straight on as it faces, for one with something against its flank, whose tail would swing into it.
const STRAIGHT: f32 = 0.01;
const TURNS: [f32; 7] = [0.0, 0.25, -0.25, 0.5, -0.5, 1.0, -1.0];
/// Seconds it backs out for, once it has found no way forward.
const BACK: f32 = 3.0;
/// Seconds it may get no nearer where it is going, and nowhere much, before it looks for another
/// way; and seconds after which it does so however much it has moved.
const PATIENCE: f32 = 2.5;
const CIRCLING: f32 = 10.0;

/// How something that goes about by itself is built, and how it is getting on: keep one for each.
#[derive(Clone, Default)]
pub struct Mover {
    /// From its middle to its nose and to its tail, and from its middle to each flank, in metres.
    pub half: f32,
    pub wide: f32,
    /// The heights over its feet between which it is solid: what is lower is stepped over.
    pub low: f32,
    pub high: f32,
    /// How far before and behind its middle the ground tips it, for one on four legs, which lies along
    /// it (`World::lying`); nothing for one that stands upright on any slope.
    pub along: f32,
    /// The metres a second it wants to go, and the radians a second it can turn.
    pub pace: f32,
    pub turn: f32,
    /// How fast it gets up to its pace, in metres a second each second; nothing for 5, and to turn all
    /// at once. With this set its turns are eased into as well.
    pub gather: f32,
    /// Its goal is only on the way to another: it does not slow down for it.
    pub passes: bool,
    /// The most it goes backwards at one go, in metres, before it stops and tries to come round; nothing
    /// for as far as it likes.
    pub backs: f32,
    /// How far back it has gone, and the seconds it goes no further.
    backed: f32,
    halts: f32,
    speed: f32,
    spin: f32,
    /// The pace and turn it holds to (of `pace` and of `turn`), and the seconds it holds them yet.
    pick: (f32, f32),
    hold: f32,
    /// The way it last turned, which it keeps to unless the other is clearly better.
    side: f32,
    goal: Vec2,
    /// Turning points of a way round, when the straight one has not served.
    detour: Vec<Vec2>,
    /// What it is making for, the nearest it has been to that, where it was then, and the seconds
    /// since.
    making: Vec2,
    best: f32,
    mark: Vec2,
    since: f32,
    /// Times it has got nowhere on the way to this goal, and seconds it has yet to back out.
    stuck: u32,
    back: f32,
}

/// Where a mover is after a frame.
#[derive(Clone, Copy, Debug)]
pub struct Stride {
    pub at: Vec2,
    pub yaw: f32,
    /// Metres gone, less than nothing backwards, and radians turned.
    pub moved: f32,
    pub turned: f32,
    /// Its middle or its nose is at the goal.
    pub arrived: bool,
    /// Every way it tried came to nothing: give it somewhere else to go.
    pub given_up: bool,
}

impl Mover {
    /// Stop it dead, as what it did not see coming does; it looks for its way anew.
    pub fn halt(&mut self) {
        (self.speed, self.spin, self.hold) = (0.0, 0.0, 0.0);
    }
}

fn ahead(yaw: f32) -> Vec2 {
    Vec2::new(yaw.sin(), yaw.cos())
}

fn around(angle: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (angle + PI).rem_euclid(TAU) - PI
}

impl World {
    /// Where a body stands at `at` (x, z), facing `yaw` (+Z ahead), the ground felt for `along` before
    /// and behind its middle: tipped as the one is higher than the other, and never under the ground at
    /// its middle. Place a body so and a `Mover` with the same `along` keeps the whole of it clear.
    pub fn lying(&self, at: Vec2, yaw: f32, along: f32) -> Pose {
        let ground = |p: Vec2| self.height_at(p.x, p.y).unwrap_or(0.0);
        let (mut y, mut turned) = (ground(at), Quat::from_rotation_y(yaw));
        if along > 0.0 {
            let (front, back) = (ground(at + ahead(yaw) * along), ground(at - ahead(yaw) * along));
            y = y.max((front + back) * 0.5);
            turned *= Quat::from_rotation_x(-(front - back).atan2(2.0 * along));
            // on broken rock its ledges stand up between those
            if self.terrain.as_ref().is_some_and(|t| t.broken_at(at.x, at.y)) {
                let (fore, side) = (ahead(yaw) * along, ahead(yaw).perp() * along * 0.4);
                for k in 0..15 {
                    let (t, aside) = ((k % 5) as f32 * 0.5 - 1.0, (k / 5) as f32 - 1.0);
                    y = y.max(ground(at + fore * t + side * aside) - t * (front - back) * 0.5);
                }
            }
        }
        Pose::from_parts(Vec3::new(at.x, y, at.y), turned)
    }

    /// Take the walker or thing `me`, standing at `at` (x, z) and facing `yaw`, one frame towards
    /// `goal`. Put it where the answer says (`move_thing`, or `Steer` for a walker). Everything
    /// solid but the ground, doors and `me` is kept out of; `open` says what other ground it may
    /// not be on. `goal` may move a little from frame to frame, as one who is chased does. Ask
    /// after the first step.
    pub fn go(&self, me: &str, mover: &mut Mover, at: Vec2, yaw: f32, goal: Vec2, open: &dyn Fn(Vec2) -> bool) -> Stride {
        let mut stride = Stride { at, yaw, moved: 0.0, turned: 0.0, arrived: false, given_up: false };
        let id = self.names.iter().position(|n| n == me);
        let m = mover;
        if goal.distance(m.goal) > 1.0 {
            (m.stuck, m.back, m.since, m.best, m.side) = (0, 0.0, 0.0, f32::MAX, 0.0);
            m.detour.clear();
        }
        m.goal = goal;
        let nose = at + ahead(yaw) * m.half;
        let near = if m.passes { NEAR.max(m.speed * 0.2) } else { NEAR };
        if at.distance(goal) < near || nose.distance(goal) < near {
            if !m.passes {
                (m.speed, m.spin, m.hold) = (0.0, 0.0, 0.0);
            }
            stride.arrived = true;
            return stride;
        }
        while m.detour.first().is_some_and(|p| p.distance(at) < 0.6) {
            m.detour.remove(0);
        }
        let to = m.detour.first().copied().unwrap_or(goal);

        // no nearer than it has been for too long
        if to.distance(m.making) > 1.0 {
            m.best = f32::MAX;
        }
        m.making = to;
        let far = at.distance(to);
        if far < m.best - 0.25 {
            (m.best, m.mark, m.since) = (far, at, 0.0);
        }
        m.since += DT;
        if m.since > CIRCLING || (m.since > PATIENCE && at.distance(m.mark) < 1.5) {
            (m.since, m.best, m.hold) = (0.0, f32::MAX, 0.0);
            m.stuck += 1;
            match m.stuck {
                // a way round what is in between, and if that is no help, out of where it is
                1 | 3 => m.detour = self.way_round(id, m, at, goal, open),
                2 | 4 => m.back = BACK,
                _ => {
                    (m.stuck, m.speed) = (0, 0.0);
                    m.detour.clear();
                    stride.given_up = true;
                    return stride;
                }
            }
        }

        // as far into things as it is now, and no further (not a hair further each frame: two that
        // walk at each other would creep right through)
        let (body, turn) = (Mover { half: m.half, wide: m.wide, low: m.low, high: m.high, along: m.along, ..Default::default() }, m.turn);
        let now = self.into_solid(id, &body, at, yaw, open);
        // (one that gathers speed may be touching: a flank against somebody does not hold it)
        let touch = if m.gather > 0.0 { 0.02 } else { 0.001 };
        let free = |p: Vec2, y: f32| self.into_solid(id, &body, p, y, open) <= now.max(touch);
        m.hold -= DT;
        m.back = (m.back - DT).max(0.0);
        // one that has backed as far as it will stands a while before it backs again
        m.halts = (m.halts - DT).max(0.0);
        if m.backs > 0.0 && m.backed >= m.backs {
            (m.backed, m.halts, m.back, m.hold) = (0.0, 1.5, 0.0, 0.0);
        }
        let halts = m.halts > 0.0;
        let next = |pick: (f32, f32), from: Vec2, yaw: f32, dt: f32, speed: f32| {
            let yaw = yaw + pick.1 * turn * dt;
            (from + ahead(yaw) * speed * dt, yaw)
        };
        let (gather, brake) = if m.gather > 0.0 { (m.gather, m.gather * 1.6) } else { (5.0, 8.0) };
        // one that gathers speed does not run off the way it happens to face: it comes round first
        let gathers = m.gather > 0.0;
        let (pace, slow) = (m.pace, m.pace.min(1.2));
        let paced = |f: f32, p: Vec2, y: f32| {
            let facing = ahead(y).dot((to - p).normalize_or_zero()).max(0.0);
            if !gathers {
                f * pace
            } else if f > 0.0 {
                f * (slow + (pace - slow) * facing)
            } else {
                f * slow
            }
        };
        // how hard it turns there: at once towards the heading it has picked, or all along
        let steer = |pick: (f32, f32), p: Vec2, y: f32| {
            if !gathers || pick.0 < 0.0 {
                return pick.1;
            }
            if pick.1 == STRAIGHT {
                return 0.0;
            }
            let way = to - p;
            (around(way.x.atan2(way.y) + pick.1 - y) * 5.0 / turn.max(0.1)).clamp(-1.0, 1.0)
        };
        // `STEP` seconds on from there at that speed: where it is, or nothing if it is stopped on the way
        let on = |pick: (f32, f32), from: Vec2, yaw: f32, speed: f32| {
            let bits = if gathers { ((speed.abs() * STEP / 0.5).ceil() as usize).clamp(1, 6) } else { 1 };
            let (mut p, mut y) = (from, yaw);
            for _ in 0..bits {
                (p, y) = next((pick.0, steer(pick, p, y)), p, y, STEP / bits as f32, speed);
                if !free(p, y) {
                    return (p, y, false);
                }
            }
            (p, y, true)
        };
        let gathered = |f: f32, p: Vec2, y: f32, was: f32| {
            let wanted = paced(f, p, y);
            if gathers { was + (wanted - was).clamp(-brake * STEP, gather * STEP) } else { wanted }
        };
        if m.hold <= 0.0 || !on(m.pick, at, yaw, gathered(m.pick.0, at, yaw, m.speed)).2 {
            let mut best = (f32::MIN, (0.0, 0.0));
            for f in PACES {
                // (0.75 is only for one that gathers speed: the others keep to the paces they had)
                if m.back > 0.0 && f >= 0.0 && !halts || halts && f < 0.0 || f == 0.75 && m.gather == 0.0 {
                    continue;
                }
                for &w in if gathers && f >= 0.0 { &ASIDE[..] } else { &TURNS[..] } {
                    // (facing the right way already, there is nothing to be had by standing)
                    let idle = if gathers { ahead(yaw).dot((to - at).normalize_or_zero()) > 0.8 || w != 0.0 } else { w == 0.0 };
                    if f == 0.0 && idle {
                        continue;
                    }
                    let (mut p, mut y, mut reach, mut speed) = (at, yaw, 0, m.speed);
                    for _ in 0..STEPS {
                        speed = gathered(f, p, y, speed);
                        let (q, z, clear) = on((f, w), p, y, speed);
                        // there with its nose, as whoever is chased is reached and not run through
                        let there = (q + ahead(z) * m.half).distance(to) < NEAR + STEP * f * m.pace;
                        if !clear {
                            if there && f > 0.0 {
                                reach = STEPS;
                            }
                            break;
                        }
                        (p, y, reach) = (q, z, reach + 1);
                        if p.distance(to) < if gathers { NEAR.max(speed * 0.2) } else { NEAR } {
                            reach = STEPS;
                            break;
                        }
                    }
                    let faced = ahead(y).dot((to - p).normalize_or_zero());
                    // (a turn on the spot that would soon be shut is only a wriggle)
                    if reach == 0 || (f == 0.0 && reach < STEPS && faced < 0.95) {
                        continue;
                    }
                    // nearer and better faced, for as long as it is free; backwards only if it helps
                    let gained = (far - p.distance(to)) / (m.pace.max(0.1) * STEP * STEPS as f32);
                    let mut shut = (STEPS - reach) as f32 / STEPS as f32;
                    // what is further off than it takes to pull up need not slow it yet
                    let gone = at.distance(p);
                    if gathers && f > 0.0 && gone > speed * speed / (2.0 * brake) + 1.0 {
                        shut *= 0.25;
                    }
                    let mut score = if m.back > 0.0 {
                        // backing out: as far as it can, and round to where it is going
                        0.3 * faced - 2.0 * shut
                    } else {
                        gained + 0.7 * faced - 0.8 * shut - if f < 0.0 { 0.5 } else { 0.0 }
                    };
                    if (f, w) == m.pick {
                        score += 0.1;
                    }
                    // one held up does not face about from side to side
                    if w * m.side < 0.0 {
                        score -= 0.3;
                    }
                    if score > best.0 {
                        best = (score, (f, w));
                    }
                }
            }
            (m.pick, m.hold) = (best.1, 0.3);
            if best.1.1 != 0.0 {
                m.side = best.1.1.signum();
            }
        }

        // the frame itself: gathering and losing pace, never faster than the way to stop in
        let wanted = paced(m.pick.0, at, yaw);
        let wanted = if wanted > 0.0 && !m.passes { wanted.min(far * if m.gather > 0.0 { 1.5 } else { 3.0 } + 0.3) } else { wanted };
        m.speed += (wanted - m.speed).clamp(-brake * DT, gather * DT);
        let eased = steer(m.pick, at, yaw) - m.spin;
        m.spin += if m.gather > 0.0 { eased.clamp(-10.0 * DT, 10.0 * DT) } else { eased };
        let (step, turned) = next((m.pick.0, m.spin), at, yaw, DT, m.speed);
        // both, or the turn alone, or the step alone
        let driven = at + ahead(yaw) * m.speed * DT;
        if free(step, turned) {
            (stride.at, stride.yaw, stride.moved) = (step, turned, m.speed * DT);
        } else if turned != yaw && free(at, turned) {
            (stride.yaw, m.speed) = (turned, 0.0);
        } else if free(driven, yaw) && m.speed != 0.0 {
            (stride.at, stride.moved) = (driven, m.speed * DT);
        } else {
            (m.speed, m.hold) = (0.0, 0.0);
        }
        stride.turned = around(stride.yaw - yaw);
        m.backed = if stride.moved > 0.0 { 0.0 } else { m.backed - stride.moved };
        stride
    }

    /// How far the walker or thing `me`, built as `mover` says, would be into what is solid if it stood at
    /// `at` facing `yaw`: 0 where it fits, and one more for each end of it that is not `open`.
    pub fn crowds(&self, me: &str, mover: &Mover, at: Vec2, yaw: f32, open: &dyn Fn(Vec2) -> bool) -> f32 {
        self.into_solid(self.names.iter().position(|n| n == me), mover, at, yaw, open)
    }

    /// Metres that one so built, standing so, is into what is solid, and one more for each of its
    /// nose, middle and tail that is where `open` says it may not be.
    fn into_solid(&self, id: Option<usize>, m: &Mover, at: Vec2, yaw: f32, open: &dyn Fn(Vec2) -> bool) -> f32 {
        let half = ((m.high - m.low) * 0.5).max(0.1);
        let shape = SharedShape::round_cuboid((m.wide - 0.05).max(0.01), half - 0.05, (m.half - 0.05).max(0.01), 0.05);
        let place = self.lying(at, yaw, m.along) * Pose::from_translation(Vec3::Y * (m.low + half));
        let mut into = self.depth(id, &place, &shape);
        for end in [-1.0, 0.0, 1.0] {
            if !open(at + ahead(yaw) * m.half * end) {
                into += 1.0;
            }
        }
        into
    }

    /// Metres a shape so placed is into what is solid, all told.
    fn depth(&self, id: Option<usize>, place: &Pose, shape: &SharedShape) -> f32 {
        let solid = |_: ColliderHandle, c: &Collider| {
            let user = Some(c.user_data as usize);
            let swings = c.parent().is_some_and(|b| self.hinges.iter().any(|h| h.body == b));
            user != id && user != self.ground && !swings && !self.in_hands(c)
        };
        let filter = QueryFilter::default().predicate(&solid);
        let queries = self.physics.query_pipeline_with_filter(filter);
        queries
            .intersect_shape(*place, &**shape)
            .map(|(_, c)| match query::contact(place, &**shape, c.position(), c.shape(), 0.0) {
                Ok(Some(contact)) => (-contact.dist).max(0.001),
                _ => 0.05,
            })
            .sum()
    }

    /// Turning points of a way round, over the ground about the two of them, clear for one as wide
    /// as this one. Its length is seen to as it goes.
    fn way_round(&self, id: Option<usize>, m: &Mover, from: Vec2, to: Vec2, open: &dyn Fn(Vec2) -> bool) -> Vec<Vec2> {
        let low = from.min(to).max(from - 10.0) - 4.0;
        let high = from.max(to).min(from + 10.0) + 4.0;
        let half = ((m.high - m.low) * 0.5).max(0.1);
        let post = SharedShape::cylinder(half, m.wide + 0.1);
        let ways = Ways::new(low, high, 0.3, |p| {
            let y = self.height_at(p.x, p.y).unwrap_or(0.0) + m.low + half;
            open(p) && self.depth(id, &Pose::from_translation(Vec3::new(p.x, y, p.y)), &post) == 0.0
        });
        ways.route(from, to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A body as long and broad as a cow, sent from `from` to `goal`: the seconds it took to get
    /// there, if it did, and the furthest it was into anything on the way.
    fn sent(world: &World, from: Vec2, yaw: f32, goal: Vec2) -> (Option<f32>, f32, Vec2) {
        let mut cow = Mover { half: 1.15, wide: 0.4, low: 0.25, high: 1.2, pace: 1.2, turn: 1.1, ..Default::default() };
        let (mut at, mut yaw, mut deepest) = (from, yaw, 0.0f32);
        let start = world.into_solid(None, &cow, at, yaw, &|_| true);
        for frame in 0..60 * 60 {
            let step = world.go("cow", &mut cow, at, yaw, goal, &|_| true);
            (at, yaw) = (step.at, step.yaw);
            deepest = deepest.max(world.into_solid(None, &cow, at, yaw, &|_| true) - start);
            if step.arrived {
                return (Some(frame as f32 * DT), deepest, at);
            }
        }
        (None, deepest, at)
    }

    fn yard(solids: &[(SharedShape, Vec3)]) -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(32, 1.0, |_, _| 0.0));
        for (shape, at) in solids {
            world.add_solid("tree", shape.clone(), Pose::from_translation(*at));
        }
        // nothing is found before the first step
        world.step(&Input::default());
        world
    }

    fn wall(x: f32, z: f32, wide: f32, deep: f32) -> (SharedShape, Vec3) {
        (SharedShape::cuboid(wide, 1.0, deep), Vec3::new(x, 1.0, z))
    }

    fn trunk(x: f32, z: f32) -> (SharedShape, Vec3) {
        (SharedShape::cylinder(2.0, 0.3), Vec3::new(x, 2.0, z))
    }

    #[test]
    fn a_long_body_gets_past_a_tree_stood_in_its_way() {
        let world = yard(&[trunk(0.0, 3.0)]);
        // from a way back, and from with its nose against the trunk
        for from in [Vec2::new(0.0, -2.0), Vec2::new(0.0, 1.5), Vec2::new(0.1, 1.54)] {
            let (took, deepest, at) = sent(&world, from, 0.0, Vec2::new(0.0, 8.0));
            assert!(took.is_some_and(|t| t < 20.0) && deepest < 0.02, "from {from}: {took:?}, into {deepest}, at {at}");
        }
    }

    #[test]
    fn what_is_run_at_is_run_at_and_not_crept_up_to() {
        // somebody solid, 6 m from the nose, is the goal itself
        let world = yard(&[(SharedShape::capsule_y(0.6, 0.3), Vec3::new(0.0, 0.9, 7.15))]);
        let mut bull = Mover { half: 1.15, wide: 0.4, low: 0.25, high: 1.2, pace: 3.2, turn: 2.0, ..Default::default() };
        let (mut at, mut yaw, mut frames) = (Vec2::ZERO, 0.0, 0);
        while at.y + 1.15 < 6.7 && frames < 600 {
            let step = world.go("bull", &mut bull, at, yaw, Vec2::new(0.0, 7.15), &|_| true);
            (at, yaw, frames) = (step.at, step.yaw, frames + 1);
        }
        assert!(frames < 150, "{frames} frames for 5.5 m at 3.2 m/s, at {at}");
    }

    #[test]
    fn a_long_body_lies_along_a_slope_and_keeps_out_of_what_it_is_tipped_into() {
        // a rock level with the back of one walking up a slope of 27 degrees, and a wall at the top
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(32, 1.0, |_, z| z * 0.5));
        world.add_solid("wall", SharedShape::cuboid(4.0, 6.0, 0.2), Pose::from_translation(Vec3::new(0.0, 3.0, 6.0)));
        world.step(&Input::default());
        let mut cow = Mover { half: 1.15, wide: 0.4, low: 0.25, high: 1.4, along: 0.8, pace: 1.2, turn: 1.1, ..Default::default() };
        let (mut at, mut yaw) = (Vec2::new(0.0, 1.0), 0.0);
        for _ in 0..600 {
            let step = world.go("cow", &mut cow, at, yaw, Vec2::new(0.0, 9.0), &|_| true);
            (at, yaw) = (step.at, step.yaw);
            // the corners of it as it is placed
            let place = world.lying(at, yaw, 0.8);
            let nose = [0.25, 1.4].map(|y| place.transform_point(Vec3::new(0.0, y, 1.15)).z).into_iter().fold(f32::MIN, f32::max);
            assert!(nose < 5.82 || yaw.abs() > 0.02, "its nose is at {nose}, the wall at 5.8");
        }
        let place = world.lying(Vec2::new(0.0, 3.0), 0.0, 0.8);
        assert!(((place.rotation * Vec3::Z).y - 0.447).abs() < 0.01 && (place.translation.y - 1.5).abs() < 0.01, "{place:?}");
    }

    #[test]
    fn one_held_up_does_not_face_from_side_to_side() {
        // a passage, and a post stood in it: no way by for one as wide as a person
        let world = yard(&[wall(-0.55, 2.0, 0.1, 3.0), wall(0.55, 2.0, 0.1, 3.0), trunk(0.0, 2.0)]);
        let mut person = Mover { half: 0.3, wide: 0.3, low: 0.35, high: 1.6, pace: 1.1, turn: 3.0, ..Default::default() };
        let (mut at, mut yaw, mut last, mut reversals) = (Vec2::ZERO, 0.0, 0.0f32, 0);
        for _ in 0..900 {
            let step = world.go("anna", &mut person, at, yaw, Vec2::new(0.0, 4.0), &|_| true);
            if step.turned.abs() > 0.002 {
                reversals += usize::from(step.turned * last < 0.0);
                last = step.turned;
            }
            (at, yaw) = (step.at, step.yaw);
        }
        assert!(reversals <= 6, "{reversals} changes of side in 15 s, at {at}");
    }

    #[test]
    fn one_nosed_into_a_corner_backs_out_of_it() {
        // a pen open only behind it, too narrow to turn round in, with the goal beyond its end
        let world = yard(&[wall(-0.8, 0.0, 0.1, 2.0), wall(0.8, 0.0, 0.1, 2.0), wall(0.0, 2.0, 0.9, 0.1)]);
        let (took, deepest, at) = sent(&world, Vec2::new(0.0, 0.7), 0.0, Vec2::new(0.0, 6.0));
        assert!(took.is_some_and(|t| t < 30.0) && deepest < 0.02, "{took:?}, into {deepest}, at {at}");
    }

    #[test]
    fn two_sent_at_each_other_never_pass_into_one_another() {
        let mut world = yard(&[]);
        let mesh = world.add_mesh(crate::Mesh::cuboid(Vec3::splat(0.1), [1.0; 3]));
        let built = Mover { half: 0.6, wide: 0.2, low: 0.2, high: 0.8, pace: 2.0, turn: 2.0, ..Default::default() };
        let mut both: Vec<(&str, Mover, Vec2, f32, Vec2)> = vec![
            ("one", built.clone(), Vec2::new(0.0, -3.0), 0.0, Vec2::new(0.0, 3.0)),
            ("two", built, Vec2::new(0.02, 3.0), std::f32::consts::PI, Vec2::new(0.02, -3.0)),
        ];
        let place = |at: Vec2, yaw: f32| Pose::from_parts(Vec3::new(at.x, 0.0, at.y), Quat::from_rotation_y(yaw));
        for &(name, _, at, yaw, _) in &both {
            let shape = ColliderBuilder::cuboid(0.2, 0.3, 0.6).translation(Vec3::Y * 0.5);
            world.add_prop(name, mesh, Vec3::ZERO, shape);
            world.move_thing(name, place(at, yaw));
        }
        world.step(&Input::default());
        assert_eq!(world.how_far_in("one"), 0.0);
        for _ in 0..60 * 15 {
            for one in &mut both {
                let step = world.go(one.0, &mut one.1, one.2, one.3, one.4, &|_| true);
                (one.2, one.3) = (step.at, step.yaw);
                world.move_thing(one.0, place(step.at, step.yaw));
            }
            world.step(&Input::default());
            let (a, b) = (&both[0], &both[1]);
            let into = world.into_solid(world.names.iter().position(|n| n == a.0), &a.1, a.2, a.3, &|_| true);
            assert!(into < 0.02, "into each other by {into}: {} {}", a.2, b.2);
        }
        // put 10 cm into the flank of the other, it says so
        world.move_thing("one", place(Vec2::new(8.3, 0.0), 0.0));
        world.move_thing("two", place(Vec2::new(8.0, 0.0), 0.0));
        (0..2).for_each(|_| world.step(&Input::default()));
        assert!((world.how_far_in("one") - 0.1).abs() < 0.02, "{}", world.how_far_in("one"));
    }

    /// One that gathers speed, facing away from where it is going, with posts in between: it comes round
    /// before it runs, gets up to a good pace, and at no time is in a post or stops against one.
    #[test]
    fn a_fast_one_comes_round_first_and_dodges_what_is_in_its_way() {
        let mut world = World::new();
        world.set_terrain(crate::Terrain::from_fn(64, 2.0, |_, _| 0.0));
        for (x, z) in [(0.2, 9.0), (-2.4, 16.0), (2.2, 17.0), (0.0, 25.0)] {
            world.add_solid("post", SharedShape::cylinder(1.5, 0.3), Pose::from_translation(Vec3::new(x, 1.5, z)));
        }
        world.step(&crate::Input::default());
        let mut deer = Mover { half: 0.8, wide: 0.25, low: 0.4, high: 1.4, pace: 9.0, turn: 5.0, gather: 7.0, ..Default::default() };
        let (mut at, mut yaw, goal) = (Vec2::ZERO, std::f32::consts::PI, Vec2::new(0.0, 38.0));
        let (mut fastest, mut back, mut frames) = (0.0f32, 0.0f32, 0);
        loop {
            let step = world.go("deer", &mut deer, at, yaw, goal, &|_| true);
            (at, yaw) = (step.at, step.yaw);
            assert!(world.crowds("deer", &deer, at, yaw, &|_| true) < 0.021, "in a post at {at}");
            (fastest, back, frames) = (fastest.max(step.moved / DT), back.min(at.y), frames + 1);
            assert!(!step.given_up && frames < 60 * 12, "at {at} after {frames} frames");
            if step.arrived {
                break;
            }
        }
        assert!(fastest > 6.0, "only {fastest} m/s");
        assert!(back > -1.0, "ran {back} m the wrong way");
    }
}
