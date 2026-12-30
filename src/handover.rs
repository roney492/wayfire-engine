//! Handing a body over from one way of moving it to another: from walking to being knocked back, from
//! somebody's arms to its own feet. The two never quite agree on the pose, and shown one after the
//! other every limb jumps. What they disagree by is taken at the moment they change and let go of over a
//! moment, so the new pose begins where the last one was seen, and as fast as it was going: a limb that is
//! stopped dead and set off again is as much of a jerk as one that jumps. A pose that leaps by itself, as an arm does
//! that has two ways round and takes the other, is taken for a new one.

use rapier3d::glamx::{Mat4, Quat, Vec3};

use crate::DT;
use crate::skin::Bone;

/// The cosine of the turn of a bone in one step that no body makes, 60 degrees, and the seconds it is
/// come to over instead.
const LEAP: f32 = 0.5;
const EASED: f32 = 0.2;
/// No body on its feet goes further in one step, in metres.
const STEP: f32 = 0.2;
/// What a bone was turning at goes on into the new pose, up to this many radians a second, and what the body was
/// going at, up to this many metres: a blow is not followed through into whatever comes after it.
const CARRIES: [f32; 2] = [4.0, 0.5];

/// One for each body: [`Handover::begin`] when something else takes it, and every pose through
/// [`Handover::over`] on its way to the skin.
#[derive(Clone, Default)]
pub struct Handover {
    /// The pose as last seen, in the world, and as seen the step before.
    last: Vec<Mat4>,
    before: Vec<Mat4>,
    /// The pose as last given, in the world.
    given: Vec<Mat4>,
    /// Where the body was stood then.
    stood: Mat4,
    /// For each bone, how far it was from how the new pose has it: turned, and its joint moved on its parent.
    off: Vec<(Quat, Vec3)>,
    /// How fast each bone goes on turning away from the new pose, as an axis with its length in radians a second,
    /// and the body from its place; and whether the new pose's own speed has still to be taken off that:
    /// that of the body too, unless it has only gone on a step.
    going: Vec<Vec3>,
    drifts: Vec3,
    fresh: Option<bool>,
    left: f32,
    takes: f32,
    begins: bool,
}

/// How each bone is turned, and where its joint is on its parent.
fn joints(bones: &[Bone], moves: &[Mat4]) -> Vec<(Quat, Vec3)> {
    let world: Vec<(Quat, Vec3)> =
        bones.iter().zip(moves).map(|(bone, m)| (Quat::from_mat4(m), m.transform_point3(bone.rest))).collect();
    let on = |(i, bone): (usize, &Bone)| match bone.parent {
        Some(p) => (world[i].0, world[p].0.inverse() * (world[i].1 - world[p].1)),
        None => world[i],
    };
    bones.iter().enumerate().map(on).collect()
}

/// `share` of a turn, the way round its sign says: up to half of one, or from there to a whole one.
pub(crate) fn part(turn: Quat, share: f32) -> Quat {
    let axis = Vec3::new(turn.x, turn.y, turn.z);
    Quat::from_axis_angle(axis.normalize_or(Vec3::Y), 2.0 * axis.length().atan2(turn.w) * share)
}

/// A small turn as an axis as long as its angle.
fn axis_of(turn: Quat) -> Vec3 {
    let turn = if turn.w < 0.0 { -turn } else { turn };
    let axis = Vec3::new(turn.x, turn.y, turn.z);
    axis.normalize_or_zero() * 2.0 * axis.length().atan2(turn.w)
}

/// How fast each bone turned from `was` to `now`, a step later, told in the frame of `at`; and how fast the first went.
fn rates(bones: &[Bone], was: &[Mat4], now: &[Mat4], at: Mat4) -> (Vec<Vec3>, Vec3) {
    let into = Quat::from_mat4(&at).inverse();
    let turns = was.iter().zip(now).map(|(a, b)| into * axis_of(Quat::from_mat4(b) * Quat::from_mat4(a).inverse()) / DT);
    let went = now[0].transform_point3(bones[0].rest) - was[0].transform_point3(bones[0].rest);
    (turns.collect(), into * went / DT)
}

/// What is left of a difference, and of a speed, `t` of the way through: neither begins or ends with a jerk.
fn dies_down(t: f32) -> [f32; 2] {
    let (t, cube) = (t.clamp(0.0, 1.0), t.clamp(0.0, 1.0).powi(3));
    [1.0 - cube * (10.0 - 15.0 * t + 6.0 * t * t), t - cube * (6.0 - 8.0 * t + 3.0 * t * t)]
}

impl Handover {
    /// Something else poses it from the next pose on, which is come to over `seconds`.
    pub fn begin(&mut self, seconds: f32) {
        (self.takes, self.begins) = (seconds, true);
    }

    /// `moves`, where each of `bones` is taken from rest by a body stood `at` this place, as they are to
    /// be shown at this step. It is the body in the world that does not jump, also where the place does:
    /// one who has lain with the head one way may get up facing the other.
    pub fn over(&mut self, bones: &[Bone], at: Mat4, mut moves: Vec<Mat4>) -> Vec<Mat4> {
        let given: Vec<Mat4> = moves.iter().map(|&m| at * m).collect();
        // (one and two cosines is what the axes of a turn have in common)
        let turned = |a: &Mat4, b: &Mat4| (a.x_axis.dot(b.x_axis) + a.y_axis.dot(b.y_axis) + a.z_axis.dot(b.z_axis) - 1.0) * 0.5;
        let leaps = !self.begins
            && self.given.len() == given.len()
            && self.given.iter().zip(&given).any(|(a, b)| turned(a, b) < LEAP);
        if leaps {
            self.begin(EASED);
        }
        // the new pose is known to move by its second step: only what they went faster than it is carried on
        if let Some(goes_on) = self.fresh.take()
            && !self.begins
            && self.given.len() == given.len()
        {
            let (turns, goes) = rates(bones, &self.given, &given, at);
            for (going, turns) in self.going.iter_mut().zip(turns) {
                *going = (*going - turns).clamp_length_max(CARRIES[0]);
            }
            self.drifts = if goes_on { Vec3::ZERO } else { (self.drifts - goes).clamp_length_max(CARRIES[1]) };
        }
        self.given = given;
        if std::mem::take(&mut self.begins) && self.last.len() == moves.len() {
            // (a pose that leaps while the last leap is still being come to has no speed that means anything)
            let known = self.before.len() == moves.len() && !(leaps && self.left > 0.0);
            let (turns, goes) = if known { rates(bones, &self.before, &self.last, at) } else { (vec![Vec3::ZERO; moves.len()], Vec3::ZERO) };
            // (where they have only gone on a step, they went with it: a pose that leaps again and again
            // would leave them behind by all they walk meanwhile)
            let on = self.stood.inverse() * at;
            let goes_on = leaps && on.w_axis.truncate().length() < STEP && turned(&on, &Mat4::IDENTITY) > 0.9;
            let back = if goes_on { self.stood.inverse() } else { at.inverse() };
            let last: Vec<Mat4> = self.last.iter().map(|&m| back * m).collect();
            self.off.clear();
            self.going = turns.into_iter().map(|turn| turn.clamp_length_max(CARRIES[0])).collect();
            self.drifts = if goes_on { Vec3::ZERO } else { goes };
            self.fresh = known.then_some(goes_on);
            for (i, (was, now)) in joints(bones, &last).into_iter().zip(joints(bones, &moves)).enumerate() {
                let turn = (was.0 * now.0.inverse()).normalize();
                // the short way round, but a body turned about goes round in one piece, not each bone its own way
                let turn = if turn.w < 0.0 { -turn } else { turn };
                let apart = bones[i].parent.map_or(1.0, |p| self.off[p].0.dot(turn));
                self.off.push((if apart < -0.7 { -turn } else { turn }, was.1 - now.1));
            }
            // the step that they are seen at now is one on from the last
            for (off, going) in self.off.iter_mut().zip(&self.going) {
                off.0 = (Quat::from_scaled_axis(*going * DT) * off.0).normalize();
            }
            self.off[0].1 += self.drifts.clamp_length_max(10.0) * DT;
            // put somewhere else altogether it is simply there
            self.left = if self.off[0].1.length() < 1.0 { self.takes } else { 0.0 };
        }
        if self.left > 0.0 {
            let [share, on] = dies_down(1.0 - self.left / self.takes);
            let on = on * self.takes;
            let mut world: Vec<(Quat, Vec3)> = Vec::with_capacity(moves.len());
            for (i, (turned, joint)) in joints(bones, &moves).into_iter().enumerate() {
                let (off, moved) = self.off[i];
                let drifts = if i == 0 { self.drifts * on } else { Vec3::ZERO };
                let turned = (Quat::from_scaled_axis(self.going[i] * on) * part(off, share) * turned).normalize();
                let joint = joint + moved * share + drifts;
                let joint = bones[i].parent.map_or(joint, |p| world[p].1 + world[p].0 * joint);
                moves[i] = Mat4::from_rotation_translation(turned, joint - turned * bones[i].rest);
                world.push((turned, joint));
            }
            self.left -= DT;
        }
        std::mem::swap(&mut self.last, &mut self.before);
        self.last.clear();
        self.last.extend(moves.iter().map(|&m| at * m));
        self.stood = at;
        moves
    }
}

/// How far a bone turns in one step at the most, in degrees: the forearm of a hard blow does not get there,
/// and what does is no movement but two poses that do not agree.
const QUICKEST: f32 = 29.8;

/// How much faster a bone turns on its parent from one step to the next at the most, in radians a step: a blow
/// gathers less than this, and what gathers more is a pose that jumps.
const GAINS: f32 = 0.07;
/// How quickly it comes to where it jumped to instead, in time constants a second.
const COMES: f32 = 12.0;
/// One that goes on as fast for so many steps does go as fast as that.
const GOES_ON: u8 = 3;
/// How much of the speed it had it may take up again a step later: a blow that is checked for a moment, and goes on, is
/// no jump.
const RECALLS: f32 = 0.85;

/// A bone on its parent: how the pose has it, how that turned in the last step, how far it is seen from there and how
/// fast that changes, and how many steps in a row it was told to jump the same way.
#[derive(Clone, Copy)]
struct Calm {
    given: Quat,
    turns: Vec3,
    /// The fastest it turned lately.
    quick: f32,
    off: Vec3,
    goes: Vec3,
    again: (u8, Vec3),
}

impl Calm {
    fn new(given: Quat) -> Calm {
        Calm { given, turns: Vec3::ZERO, quick: 0.0, off: Vec3::ZERO, goes: Vec3::ZERO, again: (0, Vec3::ZERO) }
    }

    /// A step later the pose has it like that. One that is told to jump goes on as it went, and what it is off by
    /// dies down: where it only flicks over and back nothing is seen of it.
    fn step(self, given: Quat) -> Calm {
        let Calm { given: was, turns, quick, mut off, mut goes, again: (mut again, way) } = self;
        let turned = axis_of(given * was.inverse());
        goes -= (off * COMES + 2.0 * goes) * COMES * DT;
        off += goes * DT;
        let more = turned - turns;
        let quick = turns.length().max(quick * RECALLS);
        if turned.length() < quick + GAINS || more.length() < GAINS {
            return Calm { given, turns: turned, quick, off, goes, again: (0, way) };
        }
        again = if more.dot(way) > 0.0 { again + 1 } else { 1 };
        if again >= GOES_ON {
            return Calm { given, turns: turned, quick, off, goes, again: (0, more) };
        }
        off = axis_of(Quat::from_scaled_axis(turns) * Quat::from_scaled_axis(off) * was * given.inverse());
        Calm { given, turns, quick, off, goes, again: (again, more) }
    }

    fn seen(&self) -> Quat {
        (Quat::from_scaled_axis(self.off) * self.given).normalize()
    }
}

/// The last thing before the skin, whatever has posed a body: nothing of it snaps from where it was seen the
/// step before. A bone whose pose jumps comes there in a moment, from as fast as it was going; one that is told to
/// turn further than a bone can comes after as fast as it can, and what hangs from it is carried along as it is held.
#[derive(Clone, Default)]
pub struct Steady {
    step: u64,
    /// Each bone on its parent, the step before and at this one.
    calm: [Vec<Calm>; 2],
    /// The pose as seen the step before and at this one, in the world.
    before: Vec<Mat4>,
    now: Vec<Mat4>,
}

impl Steady {
    /// `moves` as they are to be seen at this `step`, of a body stood `at` this place. Asked more than once
    /// in a step, as by one who poses it after another, only the last counts.
    pub fn keep(&mut self, step: u64, bones: &[Bone], at: Mat4, mut moves: Vec<Mat4>) -> Vec<Mat4> {
        if self.step != step {
            // (not seen the step before, it is simply there)
            let [was, now] = &mut self.calm;
            if self.step + 1 == step {
                std::mem::swap(&mut self.before, &mut self.now);
                std::mem::swap(was, now);
            } else {
                self.before.clear();
                was.clear();
            }
            self.step = step;
        }
        self.keep_calm(bones, at, &mut moves);
        self.now.clear();
        self.now.extend(moves.iter().map(|&m| at * m));
        let cosine = |a: &Mat4, b: &Mat4| (a.x_axis.dot(b.x_axis) + a.y_axis.dot(b.y_axis) + a.z_axis.dot(b.z_axis) - 1.0) * 0.5;
        let most = QUICKEST.to_radians();
        let there = |a: &Mat4, b: &Mat4| a.transform_point3(bones[0].rest).distance(b.transform_point3(bones[0].rest)) < 1.0;
        if self.before.len() != moves.len()
            || !there(&self.before[0], &self.now[0])
            || self.before.iter().zip(&self.now).all(|(a, b)| cosine(a, b) >= most.cos())
        {
            return moves;
        }
        let given = joints(bones, &self.now);
        let mut seen: Vec<(Quat, Vec3)> = Vec::with_capacity(moves.len());
        for (i, &(turned, joint)) in given.iter().enumerate() {
            let (to, joint) = match bones[i].parent {
                Some(p) => (seen[p].0 * given[p].0.inverse() * turned, seen[p].1 + seen[p].0 * joint),
                None => (turned, joint),
            };
            let was = Quat::from_mat4(&self.before[i]);
            let turned = was.slerp(to, (most / was.angle_between(to).max(most)).min(1.0)).normalize();
            seen.push((turned, joint));
            self.now[i] = Mat4::from_rotation_translation(turned, joint - turned * bones[i].rest);
        }
        let back = at.inverse();
        moves.iter_mut().zip(&self.now).for_each(|(m, now)| *m = back * *now);
        moves
    }

    /// `moves` with no bone jumping on the one it hangs from.
    fn keep_calm(&mut self, bones: &[Bone], at: Mat4, moves: &mut [Mat4]) {
        let [was, now] = &mut self.calm;
        let given: Vec<Quat> = moves.iter().map(Quat::from_mat4).collect();
        // (put somewhere else, they are simply there)
        let there = self.before.first().is_some_and(|b| b.transform_point3(bones[0].rest).distance((at * moves[0]).transform_point3(bones[0].rest)) < 1.0);
        let on = |i: usize| bones[i].parent.map_or(given[i], |p| given[p].inverse() * given[i]).normalize();
        now.clear();
        now.extend((0..moves.len()).map(|i| was.get(i).filter(|_| there).map_or(Calm::new(on(i)), |was| was.step(on(i)))));
        if now.iter().all(|c| c.off.length_squared() < 1e-6) {
            return;
        }
        let mut seen: Vec<(Quat, Vec3)> = Vec::with_capacity(moves.len());
        for i in 0..moves.len() {
            let joint = moves[i].transform_point3(bones[i].rest);
            let (turned, joint) = match bones[i].parent {
                Some(p) => (seen[p].0 * now[i].seen(), seen[p].1 + seen[p].0 * (given[p].inverse() * (joint - moves[p].transform_point3(bones[p].rest)))),
                None => (now[i].seen(), joint),
            };
            seen.push((turned.normalize(), joint));
        }
        for ((m, &(turned, joint)), bone) in moves.iter_mut().zip(&seen).zip(bones) {
            *m = Mat4::from_rotation_translation(turned, joint - turned * bone.rest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pose_that_leaps_by_itself_is_come_to_and_a_quick_one_is_shown_as_it_is() {
        let bone = |i: usize| Bone { name: format!("b{i}"), parent: i.checked_sub(1), rest: Vec3::X * 0.3 * i as f32 };
        let bones: Vec<Bone> = (0..3).map(bone).collect();
        let mut body = Handover::default();
        let mut was = body.over(&bones, Mat4::IDENTITY, arm(&bones, 0.0));
        for step in 1..4 {
            let quick = arm(&bones, 0.3 * step as f32);
            was = body.over(&bones, Mat4::IDENTITY, quick.clone());
            assert_eq!(was, quick, "52 degrees in a step at the end of it is not a leap");
        }
        for step in 0..14 {
            // over to the other side, and it goes on being given there
            let given = arm(&bones, 0.1);
            let now = body.over(&bones, Mat4::IDENTITY, given.clone());
            let most = (0..3).map(|i| Quat::from_mat4(&was[i]).angle_between(Quat::from_mat4(&now[i])).to_degrees()).fold(0.0, f32::max);
            assert!(most < 30.0, "{most} degrees in step {step}");
            assert!(step < 12 || now.iter().zip(&given).all(|(a, b)| a.abs_diff_eq(*b, 1e-4)), "it gets there");
            was = now;
        }
    }

    #[test]
    fn one_who_walks_is_not_left_behind_by_a_pose_that_keeps_leaping() {
        let bone = |i: usize| Bone { name: format!("b{i}"), parent: i.checked_sub(1), rest: Vec3::X * 0.3 * i as f32 };
        let bones: Vec<Bone> = (0..3).map(bone).collect();
        let mut body = Handover::default();
        for step in 0..60 {
            let at = Mat4::from_translation(Vec3::Z * 0.07 * step as f32);
            let mut given = arm(&bones, 0.0);
            // the last of them flicks over and back
            let turned = Quat::from_rotation_y(if step % 2 == 0 { 0.0 } else { 1.5 });
            given[2] = Mat4::from_rotation_translation(turned, bones[2].rest - turned * bones[2].rest);
            let now = body.over(&bones, at, given);
            let behind = now[0].transform_point3(Vec3::ZERO).length();
            assert!(behind < 0.001, "{behind} m behind at step {step}");
        }
    }

    #[test]
    fn nothing_snaps_whatever_it_is_told_and_what_is_quick_is_left_alone() {
        let bone = |i: usize| Bone { name: format!("b{i}"), parent: i.checked_sub(1), rest: Vec3::X * 0.3 * i as f32 };
        let bones: Vec<Bone> = (0..3).map(bone).collect();
        let mut body = Steady::default();
        let turned = |a: &[Mat4], b: &[Mat4]| (0..3).map(|i| Quat::from_mat4(&a[i]).angle_between(Quat::from_mat4(&b[i])).to_degrees()).fold(0.0, f32::max);
        let mut was = body.keep(1, &bones, Mat4::IDENTITY, arm(&bones, 0.0));
        for step in 2..5 {
            // (it gathers its speed, as a blow does)
            let quick = arm(&bones, [0.05, 0.15, 0.3][step as usize - 2]);
            was = body.keep(step, &bones, Mat4::IDENTITY, quick.clone());
            assert_eq!(was, quick, "26 degrees in a step is as quick as a blow");
        }
        let given = arm(&bones, -0.5);
        for step in 5..65 {
            // drawn first by what it would be doing, and then by what is done to it
            body.keep(step, &bones, Mat4::IDENTITY, arm(&bones, 0.9));
            let now = body.keep(step, &bones, Mat4::IDENTITY, given.clone());
            assert!(turned(&was, &now) < 29.9, "{} degrees in step {step}", turned(&was, &now));
            let long = now[1].transform_point3(bones[1].rest).distance(now[2].transform_point3(bones[2].rest));
            assert!((long - 0.3).abs() < 1e-4, "the bone is {long} long");
            assert!(step < 55 || turned(&now, &given) < 0.1, "it gets there");
            was = now;
        }
        // and put somewhere else altogether, or not seen for a while, it is simply there
        assert_eq!(body.keep(65, &bones, Mat4::from_translation(Vec3::Z * 9.0), arm(&bones, 0.9)), arm(&bones, 0.9));
        assert_eq!(body.keep(75, &bones, Mat4::IDENTITY, given.clone()), given);
    }

    #[test]
    fn a_pose_that_jumps_a_little_is_come_to_and_a_flick_is_not_seen() {
        let bone = |i: usize| Bone { name: format!("b{i}"), parent: i.checked_sub(1), rest: Vec3::X * 0.3 * i as f32 };
        let bones: Vec<Bone> = (0..3).map(bone).collect();
        // the end of an arm that is told each of these angles in turn, and how fast that gathers speed at the most
        let shown = |angle: &dyn Fn(usize) -> f32| {
            let mut body = Steady::default();
            let hand: Vec<Vec3> =
                (0..90).map(|k| body.keep(k as u64 + 1, &bones, Mat4::IDENTITY, arm(&bones, angle(k)))[2].transform_point3(bones[2].rest)).collect();
            let most = hand.windows(3).map(|p| (p[2] - 2.0 * p[1] + p[0]).length() / DT / DT).fold(0.0, f32::max);
            (hand, most)
        };
        let hangs = |by: f32| arm(&bones, by)[2].transform_point3(bones[2].rest);
        let (hand, most) = shown(&|k| if k < 20 { 0.0 } else { 0.2 });
        assert!(most < 35.0 && hand[80].distance(hangs(0.2)) < 1e-3, "{most} m/s2, {}", hand[80]);
        let (hand, most) = shown(&|k| if k == 20 { 0.3 } else { 0.0 });
        assert!(most < 0.5 && hand[80].distance(hangs(0.0)) < 1e-3, "a flick: {most} m/s2");
        // what is quick and gathers its speed is shown as it is
        let blow = |k: usize| 0.012 * (k as f32 - 20.0).clamp(0.0, 6.0).powi(2);
        let (hand, _) = shown(&blow);
        assert!((0..90).all(|k| hand[k].distance(hangs(blow(k))) < 1e-4), "a blow is not held back");
    }

    #[test]
    fn a_hand_held_still_stays_still_while_the_arm_under_it_comes_round() {
        let bone = |i: usize| Bone { name: format!("b{i}"), parent: i.checked_sub(1), rest: Vec3::X * 0.3 * i as f32 };
        let bones: Vec<Bone> = (0..3).map(bone).collect();
        let posed = |twist: f32| {
            let mut moves = arm(&bones, 0.1);
            let elbow = moves[1].transform_point3(bones[1].rest);
            let turned = Quat::from_rotation_x(twist) * Quat::from_mat4(&moves[1]);
            moves[1] = Mat4::from_rotation_translation(turned, elbow - turned * bones[1].rest);
            let wrist = moves[1].transform_point3(bones[2].rest);
            let hand = Quat::from_rotation_y(1.0);
            moves[2] = Mat4::from_rotation_translation(hand, wrist - hand * bones[2].rest);
            moves
        };
        let mut body = Handover::default();
        let hand = Quat::from_mat4(&body.over(&bones, Mat4::IDENTITY, posed(0.0))[2]);
        for step in 0..20 {
            // most of half a turn at once, and on from there
            let now = body.over(&bones, Mat4::IDENTITY, posed(2.8 + 0.5 * step.min(4) as f32));
            assert!(Quat::from_mat4(&now[2]).angle_between(hand) < 0.01, "step {step}");
        }
    }

    /// An arm of three bones, each turned by `by` on the one before.
    fn arm(bones: &[Bone], by: f32) -> Vec<Mat4> {
        let mut at = Vec3::Y * by;
        let pose = |i: usize| {
            let turned = Quat::from_rotation_z(by * (i + 1) as f32);
            if i > 0 {
                at += Quat::from_rotation_z(by * i as f32) * Vec3::X * 0.3;
            }
            Mat4::from_rotation_translation(turned, at - turned * bones[i].rest)
        };
        (0..bones.len()).map(pose).collect()
    }

    #[test]
    fn a_limb_that_is_moving_is_not_stopped_dead_by_a_new_pose() {
        let bone = |i: usize| Bone { name: format!("b{i}"), parent: i.checked_sub(1), rest: Vec3::X * 0.3 * i as f32 };
        let bones: Vec<Bone> = (0..3).map(bone).collect();
        let mut body = Handover::default();
        let mut hand = Vec::new();
        for step in 0..60 {
            // an arm that swings at a radian a second, and one that hangs still from the twentieth step on
            let given = if step < 20 { arm(&bones, step as f32 * DT) } else { arm(&bones, -0.4) };
            if step == 20 {
                body.begin(0.4);
            }
            hand.push(body.over(&bones, Mat4::IDENTITY, given)[2].transform_point3(bones[2].rest));
        }
        let most = hand.windows(3).skip(1).map(|p| (p[2] - 2.0 * p[1] + p[0]).length() / DT / DT).fold(0.0, f32::max);
        assert!(most < 25.0, "{most} m/s2");
        assert!(hand[50].distance(hand[59]) < 1e-5, "and it comes to rest");
    }

    #[test]
    fn a_new_pose_begins_where_the_last_was_seen_and_no_bone_jumps() {
        let bone = |i: usize| Bone { name: format!("b{i}"), parent: i.checked_sub(1), rest: Vec3::X * 0.3 * i as f32 };
        let bones: Vec<Bone> = (0..3).map(bone).collect();
        let mut body = Handover::default();
        // and it is stood elsewhere and the other way round from that step on
        let (before, after) = (Mat4::from_translation(Vec3::X * 3.0), Mat4::from_rotation_translation(Quat::from_rotation_z(3.0), Vec3::X * 3.2));
        let mut was = body.over(&bones, before, arm(&bones, 0.2));
        assert_eq!(was, arm(&bones, 0.2), "left alone it is shown as it is given");
        was.iter_mut().for_each(|m| *m = before * *m);
        body.begin(0.25);
        for step in 0..20 {
            // the new pose goes on moving meanwhile
            let given = arm(&bones, -0.7 - 0.01 * step as f32);
            let now: Vec<Mat4> = body.over(&bones, after, given.clone()).into_iter().map(|m| after * m).collect();
            for i in 0..3 {
                let turned = Quat::from_mat4(&was[i]).angle_between(Quat::from_mat4(&now[i])).to_degrees();
                assert!(turned < 35.0, "bone {i} turns {turned} degrees at step {step}");
            }
            let long = now[1].transform_point3(bones[1].rest).distance(now[2].transform_point3(bones[2].rest));
            assert!((long - 0.3).abs() < 1e-4, "the bone is {long} long");
            assert!(was[0].transform_point3(Vec3::ZERO).distance(now[0].transform_point3(Vec3::ZERO)) < 0.12, "nor does it leap");
            if step > 16 {
                assert!(now.iter().zip(&given).all(|(a, b)| a.abs_diff_eq(after * *b, 1e-4)), "it ends as given");
            }
            was = now;
        }
    }
}
