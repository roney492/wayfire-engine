//! Going on hands and feet over ground too steep to stand on. One hand or foot moves at a time while
//! the other three hold, each on a ledge or a knob within its reach; the body is hauled on as it
//! goes, and rests a moment when it has got there. What is held stays where it is in the world, so
//! a game that puts palms and soles on `World::climb`'s holds has nobody sliding up a face.

use super::*;

mod leg;
pub use leg::{BentLeg, ClimbLeg};

/// Where the hands and the feet are for one at rest, from the point of the face behind the middle of
/// them: metres up the face, and out to their side. The feet are so far under the hips and apart that
/// the knees are bent half way, in to the rock and out to their own sides.
const HIGH: f32 = 0.74;
const LOW: f32 = -0.62;
const ASIDE: [f32; 2] = [0.2, 0.22];
/// How far off the rock the hips hang, on a face just too steep to walk and on the steepest: as far as
/// knees that bend in to the rock have room for.
const HIPS: [f32; 2] = [0.48, 0.43];
/// How far past that a hand or foot reaches on: up or down the face, and across it.
const REACH: [f32; 2] = [0.4, 0.33];
/// The most the body is hauled in one move, as far as leaves none that holds further than `LIMB` from
/// its place, stretched out or drawn up, or `ASIDE_LIMB` to a side, a leg drawn up, left
/// out to its side and left under the other hip no further than `KNEE`; and what is too near to be worth a move, in metres.
const HAUL: f32 = 0.22;
const LIMB: [f32; 2] = [0.18, 0.36];
const KNEE: [f32; 3] = [0.28, 0.22, 0.13];
/// How far past its place a hand or foot may still be when the body has come after it.
const AFTER: f32 = 0.18;
const AFTER_DOWN: f32 = 0.08;
const ASIDE_LIMB: f32 = 0.3;
const NEAR: f32 = 0.09;
/// How far round from the way the face faces the rock under a hand or a boot is taken to face, in radians.
const LAID: f32 = 0.85;
/// Seconds a hand or foot takes to its next hold, and the body then rests, on a face just too steep
/// to walk; and how much more on the steepest.
const SWING: [f32; 2] = [0.27, 0.2];
const SETTLE: [f32; 2] = [0.06, 0.1];
/// Metres a second a hand or foot goes on the whole, at the most: a far hold takes longer.
const PACE: f32 = 1.7;
/// How far a body is moved off its climb by what it meets and is still on the same one.
const SAME: f32 = 0.3;
/// The order they go in: right hand, left foot, left hand, right foot.
const TURNS: [usize; 4] = [1, 2, 0, 3];

/// Somebody on hands and feet on a face.
#[derive(Clone, Copy, Debug)]
pub struct Climb {
    /// The point of the face behind the middle of their body, and the way the face faces there: both
    /// of the face as a whole, its ledges and knobs evened out.
    pub at: Vec3,
    pub out: Vec3,
    /// Left hand, right hand, left foot, right foot.
    pub limbs: [Grip; 4],
    /// Steps this move has gone on for, and how many it takes; how far the body goes in it.
    step: (u32, u32),
    haul: Vec3,
    /// Steps still to rest, and whose turn it is after that.
    rest: u32,
    turn: usize,
    /// Moves in a row that have got the body no further.
    vain: u32,
}

/// What one hand or foot holds, or is on its way to.
#[derive(Clone, Copy, Debug)]
pub struct Grip {
    /// The point of the rock the palm or the sole is on, and the way the rock faces there; or in
    /// between two such, off the rock.
    pub at: Vec3,
    pub out: Vec3,
    /// How far on its way it is, 0 to 1; none while it holds.
    pub moving: Option<f32>,
    from: (Vec3, Vec3),
    to: (Vec3, Vec3),
    /// How far off the face the way there goes, to be clear of what is between.
    over: f32,
}

fn eased(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Grip {
    /// The point of the rock it is going to or is on already, and the way the rock faces there.
    pub fn to(&self) -> (Vec3, Vec3) {
        self.to
    }
}

impl Climb {
    /// Up the face, and to the right of one who faces it.
    pub fn ways(&self) -> (Vec3, Vec3) {
        ways(self.out)
    }

    /// How far the body goes on in all in the move that is on; nothing when none is.
    pub fn haul(&self) -> Vec3 {
        if self.step.1 > 0 { self.haul } else { Vec3::ZERO }
    }

    /// Where the middle between the hips is to be, for the legs to be bent as legs are (`ClimbLeg`).
    pub fn hips(&self) -> Vec3 {
        let hard = eased((self.out.y.clamp(-1.0, 1.0).acos().to_degrees() - 42.0) / 26.0);
        self.at + self.out * (HIPS[0] + (HIPS[1] - HIPS[0]) * hard)
    }
}

fn ways(out: Vec3) -> (Vec3, Vec3) {
    let up = (Vec3::Y - out * out.y).normalize_or(Vec3::Y);
    (up, up.cross(out).normalize_or(Vec3::X))
}

/// Where that hand or foot is when at rest, up the face and to the right.
fn place(limb: usize) -> Vec2 {
    let side = if limb % 2 == 0 { -1.0 } else { 1.0 };
    Vec2::new(side * ASIDE[limb / 2], if limb < 2 { HIGH } else { LOW })
}

impl World {
    /// How a walker on hands and feet holds the face, to be posed by; none for one who is on none.
    pub fn climb(&self, name: &str) -> Option<&Climb> {
        let w = self.walker(name)?;
        w.climbing.and(w.climb.as_ref())
    }

    /// The face about a point with its ledges and knobs evened out: a point of it, and the way it faces.
    fn face_about(&self, x: f32, z: f32) -> (Vec3, Vec3) {
        let h = |x: f32, z: f32| self.height_at(x, z).unwrap_or(0.0);
        let mut at = [[0.0; 5]; 5];
        for (j, row) in at.iter_mut().enumerate() {
            for (i, y) in row.iter_mut().enumerate() {
                *y = h(x + (i as f32 - 2.0) * 0.23, z + (j as f32 - 2.0) * 0.23);
            }
        }
        let sum = |f: &dyn Fn(usize, usize) -> f32| (0..25).map(|k| f(k % 5, k / 5) * at[k / 5][k % 5]).sum::<f32>();
        // the plane that lies nearest to them all
        let slope = |f: &dyn Fn(usize, usize) -> f32| sum(f) / (50.0 * 0.23);
        let (dx, dz) = (slope(&|i, _| i as f32 - 2.0), slope(&|_, j| j as f32 - 2.0));
        (Vec3::new(x, sum(&|_, _| 1.0) / 25.0, z), Vec3::new(-dx, 1.0, -dz).normalize())
    }

    /// The point of the rock behind `p`, looked for along the way the face faces, and the way the
    /// rock faces there. Over a crest and at the foot of a face what is under or over `p` is nearer.
    fn rock_behind(&self, p: Vec3, out: Vec3) -> (Vec3, Vec3) {
        let over = |p: Vec3| p.y - self.height_at(p.x, p.z).unwrap_or(p.y);
        let level = |p: Vec3| Vec3::new(p.x, p.y - over(p), p.z);
        let from = p + out * 0.8;
        let mut at = level(p);
        if over(from) > 0.0 {
            // first past the surface, then nearer and nearer to it
            let gone = |k: i32| from - out * (k as f32 * 0.16);
            if let Some(k) = (1..=10).find(|&k| over(gone(k)) <= 0.0) {
                let (mut above, mut under) = (gone(k - 1), gone(k));
                for _ in 0..5 {
                    let half = above.midpoint(under);
                    if over(half) > 0.0 { above = half } else { under = half }
                }
                let behind = level(above.midpoint(under));
                if behind.distance(p) < at.distance(p) {
                    at = behind;
                }
            }
        }
        let h = |x: f32, z: f32| self.height_at(x, z).unwrap_or(0.0);
        let e = 0.06;
        let mut faces = Vec3::new(h(at.x - e, at.z) - h(at.x + e, at.z), 2.0 * e, h(at.x, at.z - e) - h(at.x, at.z + e)).normalize();
        // or what never moves and lies on it, as a boulder does; not what the eye sees through
        let still = |c: ColliderHandle, co: &Collider| {
            Some(co.user_data as usize) != self.ground
                && !self.is_walker(c)
                && co.parent().is_some_and(|b| self.physics.bodies[b].is_fixed())
                && !co.collision_groups().memberships.contains(UNSEEN)
        };
        let filter = QueryFilter::default().predicate(&still);
        let queries = self.physics.query_pipeline_with_filter(filter);
        let near = from.distance(at);
        if let Some((_, hit)) = queries.cast_ray_and_get_normal(&Ray::new(from, (at - from).normalize_or(-out)), near, false)
            && hit.time_of_impact > 0.2
        {
            (at, faces) = (from + (at - from).normalize_or(-out) * hit.time_of_impact, hit.normal);
        }
        // no further round from the face as a whole than a hand or a boot is laid
        let round = faces.angle_between(out);
        (at, if round > LAID { out.lerp(faces, LAID / round).normalize_or(out) } else { faces })
    }

    /// The best thing to hold within a hand's breadth or two of `about`: what stands out of the face,
    /// and what has a top to it. They go on `ahead`.
    fn hold_near(&self, about: Vec3, ahead: Vec3, out: Vec3, limb: usize, limbs: &[Grip; 4]) -> (Vec3, Vec3) {
        let (up, right) = ways(out);
        let mut best = (f32::MIN, (about, out));
        for k in 0..25 {
            let (a, b) = ((k % 5) as f32 - 2.0, (k / 5) as f32 - 2.0);
            let (at, faces) = self.rock_behind(about + right * (a * 0.07) + up * (b * 0.09), out);
            let off = at - about;
            let along = off - out * off.dot(out);
            let crowded = (0..4).filter(|&o| o != limb).any(|o| limbs[o].at.distance(at) < 0.22);
            // nor deep in a hollow, where the body does not come after it
            let hollow = (-0.1 - off.dot(out)).max(0.0);
            // a boot wants room for its toes before the rock goes on up
            let toes = at - Vec3::new(out.x, 0.0, out.z).normalize_or_zero() * 0.1;
            let stubbed = if limb < 2 { 0.0 } else { (self.height_at(toes.x, toes.z).unwrap_or(at.y) - at.y - 0.08).clamp(0.0, 0.3) };
            // a hand is no nearer the middle than asked: that is where the chest will be; nor a foot, whose
            // knee would come across
            let aside = off.dot(right) * if limb % 2 == 0 { -1.0 } else { 1.0 };
            let inward = (-aside).max(0.0);
            // nor over a bulge that the forearm would go through on its way to the shoulder
            let bulge = if limb < 2 {
                let shoulder = about - ahead * REACH[0] - up * 0.3 + out * 0.4;
                let over = |t: f32| {
                    let p = at.lerp(shoulder, t);
                    (self.height_at(p.x, p.z).unwrap_or(p.y) - p.y) * out.y + 0.06
                };
                [0.25, 0.5].map(over).into_iter().fold(0.0, f32::max).min(0.3)
            } else {
                0.0
            };
            // no further on than an arm or a leg goes
            let far = (along.dot(ahead) - 0.05).max(0.0);
            let score = (faces.y - out.y) * 0.8 + off.dot(out).clamp(-0.25, 0.25) * 1.5 - along.length_squared() * 7.0 - far * 9.0 - stubbed * 2.0 - inward * 3.0 - hollow * 8.0 - bulge * 6.0 - if crowded { 2.0 } else { 0.0 };
            if score > best.0 {
                best = (score, (at, faces));
            }
        }
        best.1
    }

    /// Hands and feet laid on the face where somebody comes to it.
    fn begin_climb(&self, body: Vec3, lean: Vec3) -> Climb {
        let p = body - Vec3::Y * 0.6 - lean * CLEAR;
        let (at, out) = self.face_about(p.x, p.z);
        let bare = Grip { at, out, moving: None, from: (at, out), to: (at, out), over: 0.0 };
        let mut climb = Climb { at, out, limbs: [bare; 4], step: (0, 0), haul: Vec3::ZERO, rest: 20, turn: 0, vain: 0 };
        let (up, right) = climb.ways();
        for limb in 0..4 {
            let to = place(limb);
            let held = self.hold_near(at + right * to.x + up * to.y, Vec3::ZERO, out, limb, &climb.limbs);
            climb.limbs[limb] = Grip { at: held.0, out: held.1, moving: None, from: held, to: held, over: 0.0 };
        }
        climb
    }

    /// One step of walker `i` on the face, who would go `wish`: how far their body goes.
    pub(super) fn climb_on(&mut self, i: usize, lean: Vec3, wish: Vec3) -> Vec3 {
        let body = self.physics.bodies[self.walkers[i].body].translation();
        let mut climb = match self.walkers[i].climb.take() {
            // (put somewhere else meanwhile, or up and back on it further along, its holds are not here)
            Some(climb) if { let off = body - climb.out * CLEAR - climb.at; Vec2::new(off.x, off.z).length() < SAME } => climb,
            _ => self.begin_climb(body, lean),
        };
        // something may have stood in the body's way: where it is, is where it is
        let p = body - Vec3::Y * 0.6 - climb.out * CLEAR;
        (climb.at.x, climb.at.z) = (p.x, p.z);
        climb.rest = climb.rest.saturating_sub(1);
        let hard = eased((lean.y.clamp(-1.0, 1.0).acos().to_degrees() - HANDS) / 32.0);
        if climb.step.1 == 0 && climb.rest == 0 && wish.length() > 0.1 {
            self.next_move(&mut climb, lean, wish, hard);
        }
        let mut went = Vec3::ZERO;
        if climb.step.1 > 0 {
            let (step, of) = climb.step;
            // the hand goes first and the body after it, both there at the end
            let body = |step: u32| eased((step as f32 / of as f32 - 0.15) / 0.85);
            went = climb.haul * (body(step + 1) - body(step));
            let limb = climb.limbs.iter_mut().find(|l| l.moving.is_some()).expect("one is on its way");
            let t = (step + 1) as f32 / of as f32;
            let s = eased(t);
            let faces = limb.from.1.lerp(limb.to.1, s).normalize_or(climb.out);
            let off = climb.out * (limb.over * (s * std::f32::consts::PI).sin());
            (limb.at, limb.out, limb.moving) = (limb.from.0.lerp(limb.to.0, s) + off, faces, Some(t));
            climb.step.0 += 1;
            if climb.step.0 == of {
                (limb.at, limb.out, limb.moving) = (limb.to.0, limb.to.1, None);
                climb.step = (0, 0);
                climb.rest = ((SETTLE[0] + SETTLE[1] * hard) / DT).round() as u32;
            }
        }
        // the face as it is there; they are got to it gently, from however they came
        let (at, out) = self.face_about(p.x + went.x, p.z + went.z);
        let still = went == Vec3::ZERO;
        let turned = if still { climb.out } else { climb.out.lerp(out, 0.12).normalize() };
        let want = at + turned * CLEAR + Vec3::Y * 0.6;
        (climb.at, climb.out) = (at, turned);
        self.walkers[i].climb = Some(climb);
        (want - body).clamp_length_max(1.6 * DT)
    }

    /// The next hand or foot whose turn it is sets off for a hold further on, and the body with it.
    fn next_move(&self, climb: &mut Climb, lean: Vec3, wish: Vec3, hard: f32) {
        let (up, right) = climb.ways();
        let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z).normalize_or_zero();
        // over the ground the way asked, as the face has it
        let asked = Vec2::new(wish.dot(flat(right)), wish.dot(-flat(lean)));
        let way = asked.normalize_or_zero();
        let ahead = Vec2::new(way.x * REACH[1], way.y * REACH[0]);
        let on_face = |p: Vec3| {
            let off = p - climb.at;
            Vec2::new(off.dot(right), off.dot(up))
        };
        for k in 0..8 {
            let limb = TURNS[(climb.turn + k) % 4];
            // how far on the body can go before one that holds is a limb's length behind
            let mut room = f32::MAX;
            for l in (0..4).filter(|&l| l != limb) {
                let off = on_face(climb.limbs[l].at) - place(l);
                let (along, across) = (off.dot(way), off.perp_dot(way));
                let long = if way.y.abs() < 0.3 { ASIDE_LIMB } else { LIMB[usize::from(place(l).y * way.y > 0.0)] };
                let knee = if way.y.abs() >= 0.3 { 0 } else if place(l).x * way.x > 0.0 { 2 } else { 1 };
                let long = if l < 2 { long } else { long.min(KNEE[knee]) };
                room = room.min((along + (long * long - across * across).max(0.0).sqrt()).max(0.0));
            }
            // it reaches no further than will be in reach still once the body has come after
            // (a foot let down hangs from a leg that is no longer than it is)
            let far = if limb >= 2 && way.y < -0.3 { room.min(HAUL) + AFTER_DOWN } else { room + AFTER };
            let mut to = place(limb) + ahead.clamp_length_max(far);
            // a hand or a foot does not cross to the other's side
            let side = place(limb).x.signum();
            to.x = side * (to.x * side).max(if limb < 2 { 0.15 } else { 0.17 });
            let there = climb.at + right * to.x + up * to.y;
            // where nothing does, as at an edge, the bare rock will have to
            let any = k >= 4;
            let held = if any { self.rock_behind(there, climb.out) } else { self.hold_near(there, right * way.x + up * way.y, climb.out, limb, &climb.limbs) };
            let gone = on_face(held.0) - on_face(climb.limbs[limb].at);
            if !any && (gone.length() < NEAR || gone.dot(way) < -0.05) {
                continue;
            }
            let from = (climb.limbs[limb].at, climb.limbs[limb].out);
            // what stands out between the two is gone over
            let over = (1..8).map(|k| {
                let s = k as f32 / 8.0;
                let p = from.0.lerp(held.0, s);
                (self.rock_behind(p, climb.out).0 - p).dot(climb.out) / (s * std::f32::consts::PI).sin()
            });
            let over = over.fold(0.0, f32::max).min(0.3) + 0.07;
            climb.limbs[limb] = Grip { at: from.0, out: from.1, moving: Some(0.0), from, to: held, over };
            climb.turn = (climb.turn + k + 1) % 4;
            // the body goes to the middle of what will hold it, and no way but the one asked
            let mean = (0..4).map(|l| on_face(climb.limbs[l].to.0) - place(l)).sum::<Vec2>() / 4.0;
            let mut far = mean.dot(way).clamp(0.0, HAUL.min(room));
            climb.vain = if far > 0.02 { 0 } else { climb.vain + 1 };
            if climb.vain > 3 {
                far = 0.1;
            }
            let on = way * far;
            let aside = (mean - way * mean.dot(way)).clamp_length_max(0.03);
            let haul = on + aside;
            climb.haul = right * haul.x + up * haul.y;
            let quick = asked.length().clamp(0.4, 1.0) * if way.y < 0.3 { 1.2 } else { 1.0 };
            let takes = ((SWING[0] + SWING[1] * hard) / quick).max(gone.length() / PACE);
            climb.step = (0, (takes / DT).round() as u32);
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Flat, then a face of so many degrees from z = 2 up to a flat top, `high` over it.
    fn face(degrees: f32, high: f32) -> World {
        let mut world = World::new();
        let rise = degrees.to_radians().tan();
        world.set_terrain(Terrain::from_fn(64, 2.0, move |_, z| ((z - 2.0) * rise).clamp(0.0, high)));
        world.add_player(Vec3::ZERO, 0.0);
        world
    }

    /// Over the top of faces of every steepness, wherever they are gone at: nobody hangs there.
    #[test]
    fn a_climber_gets_over_the_top() {
        for degrees in [45.0, 50.0, 55.0, 60.0, 65.0, 70.0, 75.0] {
            for x in [-3.0, 0.4, 2.1, 5.0, 7.7] {
                let mut world = face(degrees, 4.0);
                world.move_thing("player", Pose::from_translation(Vec3::new(x, 0.0, 0.0)));
                (0..3000).for_each(|_| world.step(&Input { forward: 1.0, ..Default::default() }));
                let feet = world.player_motion().unwrap().feet;
                assert!(world.climbing("player").is_none() && feet.y > 3.9, "{degrees} degrees at {x}: {feet}");
            }
        }
    }

    /// Metres a second along the face, going up it for ten seconds. On the way: what holds stays put
    /// and is on the rock, one moves at a time, and the body goes only while one does.
    fn up(degrees: f32, input: Input) -> (f32, World) {
        let mut world = face(degrees, 30.0);
        for _ in 0..900 {
            world.step(&Input { forward: 1.0, ..Default::default() });
        }
        let begun = *world.climb("player").expect("on the face");
        let mut was = begun;
        for _ in 0..600 {
            world.step(&input);
            let now = *world.climb("player").expect("on the face");
            let moving = now.limbs.iter().filter(|l| l.moving.is_some()).count();
            assert!(moving <= 1, "{moving} at a time");
            for (a, b) in was.limbs.iter().zip(&now.limbs).filter(|(a, b)| a.moving.is_none() && b.moving.is_none()) {
                assert_eq!(a.at, b.at, "a hold slipped");
                assert!((b.at.y - world.height_at(b.at.x, b.at.z).unwrap()).abs() < 0.02, "a hold off the rock");
            }
            if moving == 0 && was.limbs.iter().all(|l| l.moving.is_none()) {
                assert!(now.at.distance(was.at) < 1e-3, "{} m with nothing moving", now.at.distance(was.at));
            }
            // near enough to be reached
            for (limb, l) in now.limbs.iter().enumerate() {
                let (up, right) = now.ways();
                let off = Vec2::new((l.at - now.at).dot(right), (l.at - now.at).dot(up)) - place(limb);
                assert!(off.length() < 0.6, "limb {limb} is {off} from its place");
            }
            was = now;
        }
        ((was.at - begun.at).length() / 10.0, world)
    }

    /// What a climber's legs, bent by `ClimbLeg`, came to at worst.
    #[derive(Debug, Default)]
    struct Legs {
        /// Metres a knee was in from under its own hip, and how near the two came across the body.
        inward: f32,
        apart: f32,
        /// The furthest round from straight in to the rock, in degrees; how far hip and ankle were past
        /// what they turn, on the whole and at worst.
        round: f32,
        past: [f32; 2],
        /// Metres the toes were from what they stood on, and a knee was in the rock.
        off: f32,
        deep: f32,
        /// Metres a second a knee went by the hips.
        quick: f32,
    }

    /// Somebody of ordinary legs on that face, their hips where they are to be, chest in to the rock.
    fn legs(world: &mut World, input: Input, steps: usize) -> Legs {
        let mut most = Legs { apart: f32::MAX, ..Default::default() };
        let mut set = [None::<(Vec3, Quat, Quat)>; 2];
        let mut clear = 0.0;
        let (mut round, mut knees, mut shown) = ([None; 2], [None::<Vec3>; 2], [Quat::IDENTITY; 2]);
        for _ in 0..steps {
            world.step(&input);
            let climb = *world.climb("player").expect("on the face");
            let ground = world.ground_near(climb.at, 1.7).unwrap();
            let (up, right) = climb.ways();
            let spine = up * 0.97 - climb.out * 0.24;
            let hips = Quat::from_mat3(&Mat3::from_cols(right, spine, right.cross(spine)));
            let (mut at, mut sunk, mut short) = ([Vec3::ZERO; 2], 0.0, 0f32);
            for side in 0..2 {
                let way = side as f32 * 2.0 - 1.0;
                let leg = ClimbLeg {
                    right: side == 1,
                    hips,
                    hip: climb.hips() + climb.out * clear + hips * Vec3::new(0.095 * way, -0.06, 0.0),
                    thigh: 0.42,
                    shin: 0.38,
                    ball: Vec3::new(0.0, -0.09, -0.12),
                    toes: Vec3::new(0.0, -0.12, -0.17),
                    into: -climb.out,
                    across: right,
                };
                let deep = |p: Vec3, thick: f32| (thick - ground.over(p).0).max(0.0);
                let inside = |hip: Vec3, knee: Vec3, ankle: Vec3| deep(knee, 0.07) + deep(hip.lerp(knee, 0.6), 0.08) + deep(knee.midpoint(ankle), 0.05);
                let grip = climb.limbs[2 + side];
                let (hold, rock) = grip.to();
                if set[side].is_none_or(|s| s.0 != hold) {
                    let then = ClimbLeg { hip: leg.hip + climb.haul(), ..leg };
                    let boot = then.set(hold, rock, |knee, ankle| inside(then.hip, knee, ankle));
                    set[side] = Some((hold, set[side].map_or(boot, |_| shown[side]), boot));
                }
                let (_, was, to) = set[side].unwrap();
                let boot = was.slerp(to, grip.moving.map_or(1.0, eased));
                let bent = leg.bend(grip.at, grip.out, boot, round[side], |knee, ankle| inside(leg.hip, knee, ankle));
                (round[side], shown[side]) = (Some(bent.round), bent.boot);
                at[side] = bent.knee;
                sunk += inside(leg.hip, bent.knee, bent.ankle) * 1.5;
                if grip.moving.is_none() {
                    let off = (bent.ankle + leg.stands(bent.boot, bent.curl)).distance(grip.at);
                    most.off = most.off.max(off);
                    short = off.max(short);
                }
                let by = bent.knee - leg.hip;
                if let Some(was) = knees[side].replace(by) {
                    most.quick = most.quick.max(was.distance(by) / DT);
                }
                most.inward = most.inward.max(-by.dot(right) * way);
                most.round = most.round.max(bent.round.abs().to_degrees());
                most.past[0] += bent.past.to_degrees() / (2 * steps) as f32;
                most.past[1] = most.past[1].max(bent.past.to_degrees());
                most.deep = most.deep.max(deep(bent.knee, 0.05));
            }
            // (the hips hang further off where the knees have no room, as far as the boots let them)
            clear += if short > 0.004 { -clear * 12.0 * DT } else { (sunk.min(0.12) - clear) * 3.0 * DT };
            most.apart = most.apart.min((at[1] - at[0]).dot(right));
        }
        most
    }

    /// Up, down, to both sides and at rest, on faces of every steepness, smooth and in ledges: a knee bends in
    /// to the rock and out to its own side and never across the other, no hip or ankle goes past what the
    /// engine's joints do, and the toes stay on their holds.
    #[test]
    fn a_climber_s_legs_bend_as_legs_do() {
        let mut faults = Vec::new();
        let ways = [("up", 1.0, 0.0, 700), ("rest", 0.0, 0.0, 60), ("right", 0.0, 1.0, 400), ("left", 0.0, -1.0, 400), ("down", -1.0, 0.0, 400)];
        for (degrees, ledges) in [(45.0f32, 0.0), (52.0, 0.0), (60.0, 0.0), (70.0, 0.0), (58.0, 0.12), (66.0, 0.1)] {
            let mut world = face(degrees, 30.0);
            if ledges > 0.0 {
                let rise = degrees.to_radians().tan();
                world.set_terrain(Terrain::from_fn(400, 0.15, move |x, z| {
                    let y = ((z - 2.0) * rise).clamp(0.0, 30.0);
                    if y > 0.0 { y + ledges * (y * 7.0 + x * 1.3).sin() } else { 0.0 }
                }));
            }
            for _ in 0..700 {
                world.step(&Input { forward: 1.0, ..Default::default() });
            }
            for (what, forward, right, steps) in ways {
                let most = legs(&mut world, Input { forward, right, ..Default::default() }, steps);
                println!("{degrees} degrees, ledges {ledges}, {what}: {most:.3?}");
                for (holds, wrong) in [
                    (most.inward < 0.02 && most.apart > 0.15, "the knees cross"),
                    // (at 90 it would be bent straight out to its side)
                    (most.round < 85.0, "a knee is bent the wrong way"),
                    (most.past[0] < 6.0 && most.past[1] < 35.0, "a joint is past what it does"),
                    (most.off < 0.015, "the toes are off their hold"),
                    (most.quick < 4.5, "a knee jumps"),
                ] {
                    if !holds {
                        faults.push(format!("{degrees} degrees, ledges {ledges}, {what}: {wrong}"));
                    }
                }
            }
        }
        assert!(faults.is_empty(), "{faults:#?}");
    }

    #[test]
    fn a_face_is_climbed_hold_by_hold_and_slower_the_steeper() {
        let ahead = Input { forward: 1.0, ..Default::default() };
        let [easy, hard] = [48.0, 70.0].map(|d| up(d, ahead).0);
        println!("{easy:.3} m/s at 48 degrees, {hard:.3} at 70");
        assert!((0.2..0.5).contains(&easy) && (0.12..0.35).contains(&hard) && hard < easy * 0.8, "{easy} {hard}");
        for (what, input) in [("down", Input { forward: -1.0, ..Default::default() }), ("across", Input { right: 1.0, ..Default::default() })] {
            let speed = up(60.0, input).0;
            println!("{speed:.3} m/s {what}");
            assert!(speed > 0.08, "{what} at {speed}");
        }
        // let go of the keys: the hand or foot on its way gets there, and all is still
        let mut world = up(60.0, ahead).1;
        (0..60).for_each(|_| world.step(&Input::default()));
        let rests = *world.climb("player").unwrap();
        (0..60).for_each(|_| world.step(&Input::default()));
        let now = world.climb("player").unwrap();
        assert!(now.limbs.iter().all(|l| l.moving.is_none()) && now.at.distance(rests.at) < 1e-3);
        // further along the face, as after a slip from the top of it, all four are where the body is
        let begun = *now;
        let on = world.walkers[0].body;
        let body = world.physics.bodies[on].translation() + begun.ways().0 * 0.8;
        world.physics.bodies[on].set_translation(body, true);
        world.step(&Input::default());
        let now = world.climb("player").expect("on it still");
        let nearer = (0..4).map(|l| now.limbs[l].at.distance(now.at) - begun.limbs[l].at.distance(begun.at)).fold(f32::MIN, f32::max);
        assert!(now.at.distance(begun.at) > 0.6 && nearer < 0.3, "{nearer}: its holds are left behind");
    }
}
