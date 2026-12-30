//! Soles on what is under them. Whatever pose a game gives a character that is on its feet, none of
//! its soles goes through the ground as it is drawn, a floor or a step, and a foot that stands is on it:
//! the foot lies along what is under it, the knee bends or straightens, and the hips come down for
//! the lower foot.

use super::*;
use crate::Skin;

/// Something solid that stands more than this over the place a character is at is no step: the rail
/// of a chair, which a boot goes under.
pub(crate) const STEP: f32 = 0.25;
/// And over that of one who sits or crouches, whose feet are among the legs of what they sit on.
pub(crate) const LOW_STEP: f32 = 0.2;
/// Of a leg's length: with the hips lower than the first over the foot one lies, and with them higher
/// than the second one stands. Between them one sits, and only what is under the foot counts.
const LIES: f32 = 0.25;
const STANDS: f32 = 0.6;
/// A foot this high over its pose's own floor, or this fast, in metres and metres a second, is on its
/// way somewhere; at half of either and less it stands.
pub(crate) const LIFTED: f32 = 0.05;
const MOVES: f32 = 0.8;
/// The furthest a standing foot is let down, in metres.
const DOWN: f32 = 0.25;
/// What is done to a foot changes by no more than this in a frame, in metres and radians, or a knee
/// that is nearly straight snaps, and by `SWINGS` of what the foot goes in that frame, as the knee of
/// one that swings is bent; a sole that would be more than `SLACK` in the ground is out of it at once
/// all the same.
const EASES: f32 = 0.015;
const SWINGS: f32 = 0.2;
const TURNS: f32 = 0.15;
const SLACK: f32 = 0.01;
/// But not so fast that it turns a part of the leg further than this in a frame, in radians, unless the
/// pose does that itself: on the short leg of something small that runs a few centimetres are a lot.
const SNAPS: f32 = 0.45;
/// So a foot on its way is lifted before it meets a step: it looks this many frames ahead, and metres.
const AHEAD: usize = 12;
const REACH: f32 = 0.4;

/// A knee less than this share of its leg off the line from the hip to the ankle points nowhere of its
/// own: it goes the way the foot does.
const TELLS: f32 = 0.08;
/// How far a shin leans over its foot, from how it stands on it at rest, in radians: forwards, back and
/// to a side. A foot is laid along what is under it no further than that, and stands on its edge.
const ANKLE: [f32; 3] = [0.62, 0.9, 0.35];

/// How quickly a foot, and the body over both, go to where they are wanted: in time constants a second. They
/// speed up and slow down for it, as what has weight does, or a knee that is nearly straight pops.
const FOOT: f32 = 44.0;
const BODY: f32 = 13.0;

/// One step from `at`, going so many a second, towards `to`: there with no overshoot. Where it is, and how
/// fast it goes.
pub(crate) fn glides((at, goes): (f32, f32), to: f32, quick: f32) -> (f32, f32) {
    let goes = goes + ((to - at) * quick - 2.0 * goes) * quick * DT;
    (at + goes * DT, goes)
}

/// `t` of the way from `low` to `high`, 0 to 1, slow at either end.
fn smooth(low: f32, high: f32, t: f32) -> f32 {
    let t = ((t - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A point of a skin at rest, the four bones that pull it, and how hard each does.
type Point = (Vec3, [usize; 4], [f32; 4]);

/// One leg of a skinned character, for [`World::put_feet_down`].
pub struct Leg {
    /// Of each bone of the skin: 1 goes with the upper part of this leg, 2 with the lower, 3 with the
    /// foot, and 0 with none of them.
    part: Vec<u8>,
    /// The hip, the knee and the ankle at rest, and the bones that begin there.
    joints: [Vec3; 3],
    bones: [usize; 3],
    /// The skin of the foot: the lowest in each small square of it, and what comes to lie lowest when it
    /// is tipped.
    sole: Vec<Point>,
    /// Which of them are furthest left, right, back and front, and how high the lowest is.
    ends: [usize; 4],
    floor: f32,
    /// Which way the foot points at rest, which way the shin goes up from it, and whether the knee bends
    /// that way (1) or the other (-1).
    ahead: Vec3,
    shin: Vec3,
    bends: f32,
}

impl Leg {
    /// The leg of `skin` whose upper part, lower part and foot begin at these bones; bones between
    /// the lower part and the foot, as an animal's hock, go with the lower part. Call it after
    /// `Skin::transform`; none if no skin goes with it. A hoof whose bone is only the point of it is
    /// the lowest skin of the lower part.
    pub fn of(skin: &Skin, bones: [usize; 3]) -> Option<Leg> {
        let mut part = vec![0u8; skin.bones.len()];
        for (i, bone) in skin.bones.iter().enumerate() {
            let own = bones.iter().position(|&b| b == i).map(|k| k as u8 + 1);
            part[i] = own.or(bone.parent.map(|p| part[p])).unwrap_or(0);
        }
        let strongest = |w: &[f32; 4]| (1..4).fold(0, |best, k| if w[k] > w[best] { k } else { best });
        let skinned = skin.rest.iter().zip(&skin.pulls).map(|(v, &(by, w))| (part[by[strongest(&w)]], (Vec3::from_array(v.pos), by, w)));
        let lower: Vec<(u8, Point)> = skinned.filter(|&(part, _)| part >= 2).collect();
        let bottom = lower.iter().map(|(_, p)| p.0.y).fold(f32::MAX, f32::min);
        let sole = bottom + 0.06 * (skin.bones[bones[0]].rest.y - bottom);
        let foot: Vec<Point> = lower.into_iter().filter(|&(part, p)| part == 3 || p.0.y < sole).map(|(_, p)| p).collect();
        let furthest = |of: &[Point], way: Vec3| {
            (0..of.len()).max_by(|&a, &b| of[a].0.dot(way).total_cmp(&of[b].0.dot(way)))
        };
        // straight down, and to every side, down and up
        let mut found = vec![furthest(&foot, Vec3::NEG_Y)?];
        for down in [-0.6, 0.0, 0.6, 2.0] {
            for turn in 0..8 {
                let side = Quat::from_rotation_y(turn as f32 * std::f32::consts::FRAC_PI_4) * Vec3::X;
                found.extend(furthest(&foot, side - Vec3::Y * down));
            }
        }
        // and the lowest in each square of it, for what is under its middle and its edges
        let (low, high) = foot.iter().fold((Vec3::MAX, Vec3::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
        let mut squares: BTreeMap<(i32, i32), usize> = BTreeMap::new();
        for (i, (p, ..)) in foot.iter().enumerate() {
            let at = (*p - low) / (high - low).max_element().max(1e-6) * 16.0;
            let lowest = squares.entry((at.x as i32, at.z as i32)).or_insert(i);
            if p.y < foot[*lowest].0.y {
                *lowest = i;
            }
        }
        found.extend(squares.into_values());
        found.sort_unstable();
        found.dedup();
        let sole: Vec<_> = found.into_iter().map(|i| foot[i]).collect();
        let floor = sole.iter().map(|p| p.0.y).fold(f32::MAX, f32::min);
        // the ends of what is walked on, not of a toe cap over it
        let ends = [Vec3::NEG_X, Vec3::X, Vec3::Z, Vec3::NEG_Z].map(|way| furthest(&sole, way - Vec3::Y * 2.0).unwrap_or(0));
        let joints = bones.map(|b| skin.bones[b].rest);
        let middle = sole.iter().map(|p| p.0).sum::<Vec3>() / sole.len() as f32 - joints[2];
        let ahead = Vec3::new(middle.x, 0.0, middle.z).normalize_or_zero();
        let off = (joints[1] - joints[0]).reject_from((joints[2] - joints[0]).normalize_or(Vec3::NEG_Y));
        let bends = if off.dot(ahead) < -0.02 * joints[0].distance(joints[2]) { -1.0 } else { 1.0 };
        let shin = (joints[1] - joints[2]).normalize_or(Vec3::Y);
        Some(Leg { part, joints, bones, sole, ends, floor, ahead, shin, bends })
    }

    /// `foot`, how the foot is turned from rest, brought back to where an ankle lets it be under a shin
    /// that goes up along `up`; `share` of the way.
    fn ankled(&self, foot: Quat, up: Vec3, share: f32) -> Quat {
        let side = self.ahead.cross(Vec3::Y);
        let parts = |v: Vec3| (v.dot(self.ahead).atan2(v.y), v.dot(side).clamp(-1.0, 1.0).asin());
        let lean = (foot.inverse() * up).normalize_or(Vec3::Y);
        let ((ahead, aside), at_rest) = (parts(lean), parts(self.shin));
        let to = ((ahead - at_rest.0).clamp(-ANKLE[1], ANKLE[0]) + at_rest.0, (aside - at_rest.1).clamp(-ANKLE[2], ANKLE[2]) + at_rest.1);
        if share <= 0.0 || self.ahead == Vec3::ZERO || (to.0 - ahead).abs() + (to.1 - aside).abs() < 1e-5 {
            return foot;
        }
        let held = (self.ahead * to.0.sin() + Vec3::Y * to.0.cos()) * to.1.cos() + side * to.1.sin();
        foot * Quat::IDENTITY.slerp(Quat::from_rotation_arc(held.normalize(), lean), share)
    }
}

/// What was done to one foot: where the pose had its ankle, how far it went up, how it was turned, and
/// how the upper and lower part of its leg were turned as shown, of the model.
#[derive(Clone, Copy)]
struct Foot {
    ankle: Vec3,
    by: f32,
    /// How fast that goes up, in metres a second.
    goes: f32,
    turn: Quat,
    shown: [Quat; 2],
}

/// The feet of one character and how far its body went up and how fast, as last put down and the frame before that.
#[derive(Default)]
pub(crate) struct Stood {
    frame: u64,
    now: (Vec<Foot>, (f32, f32)),
    before: (Vec<Foot>, (f32, f32)),
}

/// Two bones from `hip` that reach for `to`, the joint between them on the side of `pole`: where that
/// joint and the far end come to be.
pub(super) fn reaches(hip: Vec3, to: Vec3, (upper, lower): (f32, f32), pole: Vec3) -> (Vec3, Vec3) {
    let along = (to - hip).normalize_or(Vec3::NEG_Y);
    let far = hip.distance(to).clamp((upper - lower).abs() + 0.001, upper + lower);
    let near = (upper * upper - lower * lower + far * far) / (2.0 * far);
    let aside = (pole - along * pole.dot(along)).normalize_or_zero();
    (hip + along * near + aside * (upper * upper - near * near).max(0.0).sqrt(), hip + along * far)
}

/// How far a leg `full` long goes for something `far` off: all the way while it is bent, and ever less of it as it
/// comes to be straight. One that goes all the way locks, and its knee pops as it is straight and as it bends again.
pub fn unlocked(far: f32, full: f32) -> f32 {
    let (from, most) = (0.97 * full, 0.998 * full);
    if far <= from { far } else { most - (most - from) * (-(far - from) / (most - from)).exp() }
}

/// `to`, or as near to it as a leg from `hip` goes that is not to lock, by that `share`.
pub(super) fn within(hip: Vec3, to: Vec3, long: (f32, f32), share: f32) -> Vec3 {
    let far = hip.distance(to).max(1e-6);
    hip + (to - hip) * (1.0 + (unlocked(far, long.0 + long.1) / far - 1.0) * share)
}

/// How the upper and the lower part of a limb are turned as its root, joint and end go from `was` to
/// `now`, with the joint on the side of the first pole and then of the second: the hinge between them
/// goes along, so that a kneecap is still where its knee bends.
pub(super) fn hinged(was: [Vec3; 3], now: [Vec3; 3], [from, to]: [Vec3; 2]) -> [Quat; 2] {
    let frame = |part: Vec3, [root, _, end]: [Vec3; 3], pole: Vec3| {
        let up = -part.normalize_or(Vec3::NEG_Y);
        let hinge = (end - root).cross(pole);
        let hinge = hinge.reject_from_normalized(up).try_normalize().unwrap_or_else(|| up.any_orthonormal_vector());
        Quat::from_mat3(&Mat3::from_cols(hinge, up, hinge.cross(up)))
    };
    [0, 1].map(|k| (frame(now[k + 1] - now[k], now, to) * frame(was[k + 1] - was[k], was, from).inverse()).normalize())
}

/// Of a foot that is down in its pose, how far it may be held from there, in metres and radians.
const HELD: f32 = 0.32;
const TWIST: f32 = 0.6;
/// How far one is held off before it is picked up and put where its pose has it: of one who stands, and of one who
/// goes, in metres; and in radians.
const STEPS: [f32; 2] = [0.07, 0.14];
const ROUND: f32 = 0.45;
/// Seconds that takes, at the most; and how quickly one that is on its way anyhow comes to its pose, in time
/// constants a second: from as fast as it went, or it would be off the ground at the full speed of a stride at once.
const STEPPED: f32 = 0.32;
const COMES: f32 = 18.0;
/// A sole this far over what is under it is not on it, however its pose has it: they are in the air.
const OFF: f32 = 0.25;

/// One foot of somebody on their feet (`World::hold_feet`): how its pose had it and how it was seen, in the world,
/// how far that was from the pose over the ground and about the upright, how far through being put back it is and
/// from how far off.
#[derive(Clone, Copy)]
struct Held {
    given: Mat4,
    seen: Mat4,
    off: Vec3,
    /// How fast that changes, in metres a second.
    goes: Vec3,
    turned: f32,
    step: Option<(f32, Vec3, f32)>,
    planted: f32,
}

/// The feet of one, and where they were stood, at the last step and the one before.
#[derive(Default)]
pub(crate) struct Shuffle {
    frame: u64,
    now: (Vec<Held>, Vec3),
    before: (Vec<Held>, Vec3),
}

impl World {
    /// Whether something else than the ground has their weight.
    fn off_feet(&self, name: &str) -> bool {
        self.climbing(name).is_some() || self.vault(name).is_some() || self.swimming(name).is_some() || self.on_ladder(name).is_some() || self.riding(name).is_some()
    }

    /// A foot that is down stays where it is, whatever `moves` does with it: as somebody sets off, stops, turns or
    /// goes to and fro in short steps, a pose half way between standing and walking carries both over the ground.
    /// One that its pose lifts comes to where that has it on its way through the air; and where one is left far
    /// behind, it is picked up and put back under them, one and then the other. To be asked of whoever is on their
    /// feet, in every step they are, before `put_feet_down` and with the same.
    pub fn hold_feet(&mut self, name: &str, legs: &[Leg], at: Mat4, moves: &mut [Mat4]) {
        self.feet_held(name, legs, at, moves, true);
    }

    /// For one who is on their feet no more, but lies down, say, or is posed by something that sees to them: what they
    /// were held off by is let go of in a moment, and not at once. To be asked in place of `hold_feet`, for half a second.
    pub fn free_feet(&mut self, name: &str, legs: &[Leg], at: Mat4, moves: &mut [Mat4]) {
        self.feet_held(name, legs, at, moves, false);
    }

    fn feet_held(&mut self, name: &str, legs: &[Leg], at: Mat4, moves: &mut [Mat4], holds: bool) {
        let holds = holds && !self.off_feet(name) && !self.arms_round(name);
        let level = |v: Vec3| Vec3::new(v.x, 0.0, v.z);
        let origin = at.w_axis.truncate();
        let mut feet = self.shuffles.remove(name).unwrap_or_default();
        if feet.frame != self.frame {
            feet.before = if feet.frame + 1 == self.frame { std::mem::take(&mut feet.now) } else { Default::default() };
            feet.frame = self.frame;
        }
        let gone = level(origin - feet.before.1);
        // (put somewhere else they stand as they are)
        let was = Some(&feet.before.0).filter(|b| b.len() == legs.len() && gone.length() < 0.3 && (origin.y - feet.before.1.y).abs() < 0.5);
        let speed = gone.length() / DT;
        let goes = smooth(0.1, 0.3, speed);
        let into = at.inverse();
        // (sooner where something else sees to them, that they may be where it wants them)
        let comes = if holds { COMES } else { 1.5 * COMES };
        let turning = |angle: f32| Quat::from_rotation_y(angle);
        let mut now: Vec<Held> = Vec::with_capacity(legs.len());
        for (k, leg) in legs.iter().enumerate() {
            let given = at * moves[leg.bones[2]];
            let ankle = given.transform_point3(leg.joints[2]);
            let Some(was) = was.map(|w| w[k]) else {
                now.push(Held { given, seen: given, off: Vec3::ZERO, goes: Vec3::ZERO, turned: 0.0, step: None, planted: 0.0 });
                continue;
            };
            // what of the sole is lowest, and how high: over the floor its pose is made for, or what is under it
            let lowest = |a: Vec3, b: Vec3| given.transform_point3(a).y.total_cmp(&given.transform_point3(b).y);
            let stands = leg.sole.iter().map(|p| p.0).min_by(|&a, &b| lowest(a, b)).unwrap_or(leg.joints[2]);
            let sole = given.transform_point3(stands);
            let low = into.transform_point3(sole).y - leg.floor;
            let over = self.floor_below(sole + Vec3::Y * STEP).map_or(1.0, |y| sole.y - y);
            let low = if over > OFF { over } else { low.min(over.max(0.0)) };
            // one that goes on ahead of the body is on its way, however low
            let ahead = level(sole - was.given.transform_point3(stands)).dot(gone) / gone.length_squared().max(1e-9);
            let planted = if holds { (1.0 - smooth(0.012, 0.035, low)) * (1.0 - goes * smooth(1.05, 1.6, ahead)) } else { 0.0 };
            // held as it was seen, or on its way back to its pose
            let faces = |m: &Mat4| level(m.transform_vector3(leg.ahead));
            let round = faces(&was.given).normalize_or(Vec3::Z).cross(faces(&given).normalize_or(Vec3::Z)).y.clamp(-1.0, 1.0).asin();
            let [x, z] = [(was.off.x, was.goes.x), (was.off.z, was.goes.z)].map(|at| glides(at, 0.0, comes).0);
            let (mut off, mut turned) = (Vec3::new(x, 0.0, z), was.turned * (-0.5 * comes * DT).exp());
            turned += ((was.turned - round).clamp(-TWIST, TWIST) - turned) * planted;
            let about = |turned: f32, off: Vec3| Mat4::from_translation(ankle + off) * Mat4::from_quat(turning(turned)) * Mat4::from_translation(-ankle) * given;
            let held = level(was.seen.transform_point3(stands) - about(turned, Vec3::ZERO).transform_point3(stands));
            off += (held.clamp_length_max(HELD) - off) * planted;
            let mut step = None;
            if let Some((t, from, round)) = was.step {
                let t = t + DT / (0.16 / speed.max(0.01)).clamp(0.1, STEPPED);
                let still = 1.0 - smooth(0.0, 1.0, t);
                (off, turned) = (from * still, round * still);
                step = (t < 1.0).then_some((t, from, round));
            }
            now.push(Held { given, seen: about(turned, off), off, goes: (off - was.off) / DT, turned, step, planted });
        }
        // one that has been left too far behind is put back, while the others stand
        if now.iter().all(|f| f.step.is_none() && f.planted > 0.5) {
            let far = |f: &Held| (f.off.length() / (STEPS[0] + (STEPS[1] - STEPS[0]) * goes)).max(f.turned.abs() / ROUND);
            if let Some(foot) = now.iter_mut().max_by(|a, b| far(a).total_cmp(&far(b))).filter(|f| far(f) > 1.0) {
                foot.step = Some((0.0, foot.off, foot.turned));
            }
        }
        for (leg, foot) in legs.iter().zip(&now) {
            if foot.off.length() < 1e-4 && foot.turned.abs() < 1e-4 {
                continue;
            }
            let [hip, knee, ankle]: [Vec3; 3] = std::array::from_fn(|k| (at * moves[leg.bones[k]]).transform_point3(leg.joints[k]));
            let up = foot.step.map_or(0.0, |(t, from, _)| (t * std::f32::consts::PI).sin() * (0.025 + 0.2 * from.length()));
            let line = hip + (ankle - hip) * ((knee - hip).dot(ankle - hip) / (ankle - hip).length_squared().max(1e-6));
            let ahead = level(foot.given.transform_vector3(leg.ahead)) * leg.bends * 0.01;
            let pole = turning(foot.turned * 0.5) * (knee - line + ahead);
            let long = (hip.distance(knee), knee.distance(ankle));
            let to = within(hip, ankle + foot.off + Vec3::Y * up, long, smooth(0.0, 0.015, foot.off.length()));
            let (bent, end) = reaches(hip, to, long, pole);
            let turns = hinged([hip, knee, ankle], [hip, bent, end], [knee - line + ahead, pole]);
            let about = |from: Vec3, to: Vec3, turn: Quat| into * Mat4::from_translation(to) * Mat4::from_quat(turn) * Mat4::from_translation(-from) * at;
            let parts = [about(hip, hip, turns[0]), about(knee, bent, turns[1]), about(ankle, end, turning(foot.turned))];
            for (m, &part) in moves.iter_mut().zip(&leg.part) {
                if part > 0 {
                    *m = parts[part as usize - 1] * *m;
                }
            }
        }
        feet.now = (now, origin);
        self.shuffles.insert(name.into(), feet);
    }

    /// What `at` stands on, unless that is the ground or nothing: a crate is stood on by who is on it,
    /// and is no step for who is beside it.
    pub(crate) fn stood_on(&self, at: Vec3) -> Option<RigidBodyHandle> {
        let (collider, y) = self.solid_below(at + Vec3::Y * 0.2)?;
        (y > at.y - 0.2).then(|| self.physics.colliders[collider].parent()).flatten()
    }

    /// Whether a collider is a floor or a step to somebody who stands on `base`: it stays where it is,
    /// and is not the ground, which is stood on as it is drawn.
    fn is_floor(&self, c: ColliderHandle, collider: &Collider, base: Option<RigidBodyHandle>) -> bool {
        collider.parent().is_none_or(|b| self.physics.bodies[b].is_fixed() || Some(b) == base)
            && !collider.is_sensor()
            && !collider.collision_groups().memberships.contains(UNSEEN)
            && self.ground.is_none_or(|ground| collider.user_data != ground as u128)
            && !self.is_walker(c)
            && !self.in_hands(collider)
    }

    /// The floors but the ground within `reach` metres of `at`, of somebody who stands on `base`.
    pub(crate) fn floors_near(&self, at: Vec3, reach: f32, base: Option<RigidBodyHandle>) -> Vec<&Collider> {
        let half = Vec3::new(reach, 1.0, reach);
        let near = Aabb::new(at - half, at + half);
        let within = self.physics.intersect_aabb_conservative(near, QueryFilter::default());
        within.filter(|&(c, collider)| self.is_floor(c, collider, base)).map(|(_, collider)| collider).collect()
    }

    /// How high what a sole at `p` would stand on is, of somebody at `at`: the ground as it is drawn, or
    /// one of `floors`, `step` over `at` at most.
    pub(crate) fn underfoot(&self, p: Vec3, at: Vec3, step: f32, floors: &[&Collider]) -> f32 {
        let ground = self.terrain.as_ref().filter(|t| t.covers(p.x, p.z)).map(|t| t.height_at(p.x, p.z));
        // ground far over them is that over a cellar
        let ground = ground.filter(|&y| y < at.y + 1.5).unwrap_or(f32::MIN);
        let down = Ray::new(Vec3::new(p.x, at.y + step, p.z), Vec3::NEG_Y);
        let hits = floors.iter().filter_map(|c| c.shape().cast_ray(c.position(), &down, step + 1.0, true));
        // what the way down begins inside of is beside them
        hits.filter(|&far| far > 0.0).fold(ground, |high, far| high.max(down.origin.y - far))
    }

    /// `moves`, where each bone of a skinned character is taken from rest (`Skin::bend`), with its
    /// soles put on what is under them, whatever the pose had them do: the last thing done to a pose
    /// before it is shown. `at` is what its model is drawn at, whose floor the pose was made for. One
    /// who lies is left as they are, as is one who climbs, swims or rides.
    pub fn put_feet_down(&mut self, name: &str, legs: &[Leg], at: Mat4, moves: &mut [Mat4]) {
        if self.far_off(at.w_axis.truncate()) || self.off_feet(name) {
            return;
        }
        let (origin, up, into) = (at.w_axis.truncate(), at.y_axis.truncate().normalize_or(Vec3::Y), at.inverse());
        let world: Vec<Mat4> = moves.iter().map(|&m| at * m).collect();
        let joints: Vec<[Vec3; 3]> =
            legs.iter().map(|leg| std::array::from_fn(|k| world[leg.bones[k]].transform_point3(leg.joints[k]))).collect();
        // how high the hips are over the lower foot, as a share of the leg
        let tall = joints.iter().map(|[hip, knee, ankle]| (hip.y - ankle.y) / (hip.distance(*knee) + knee.distance(*ankle)).max(0.01));
        let tall = tall.fold(0.0, f32::max);
        let (counts, stands) = (smooth(LIES, LIES + 0.1, tall), smooth(STANDS, STANDS + 0.15, tall));
        if counts == 0.0 {
            return;
        }
        // what was done the frame before, unless they were somewhere else; posed twice in a frame, as
        // by their day and then by what is done to them, only the last is seen
        let mut stood = self.stood.remove(name).unwrap_or_default();
        if stood.frame != self.frame {
            stood.before = if stood.frame + 1 == self.frame { std::mem::take(&mut stood.now) } else { Default::default() };
            stood.frame = self.frame;
        }
        let near = |(foot, [.., ankle]): (&Foot, &[Vec3; 3])| foot.ankle.distance(*ankle) < 0.4;
        let last = Some(&stood.before).filter(|b| b.0.len() == legs.len() && b.0.iter().zip(&joints).all(near));
        let step = LOW_STEP + (STEP - LOW_STEP) * stands;
        let base = self.stood_on(origin);
        let reach = joints.iter().map(|[.., ankle]| Vec2::new(ankle.x - origin.x, ankle.z - origin.z).length()).fold(0.0, f32::max);
        let floors = self.floors_near(origin, reach + 0.4, base);
        let under = |p: Vec3| self.underfoot(p, origin, step, &floors);
        // for each foot: how it is turned from how it was, how far its ankle goes up or down, and how
        // much it stands
        let mut feet = Vec::with_capacity(legs.len());
        for (k, (leg, [_, _, ankle])) in legs.iter().zip(&joints).enumerate() {
            let last = last.map(|l| l.0[k]);
            let shown = |&(p, by, w): &Point| -> Vec3 { (0..4).map(|k| world[by[k]].transform_point3(p) * w[k]).sum() };
            let sole: Vec<Vec3> = leg.sole.iter().map(shown).collect();
            let low = sole.iter().map(|&p| into.transform_point3(p).y).fold(f32::MAX, f32::min) - leg.floor;
            let goes = last.map_or(Vec3::ZERO, |l| *ankle - l.ankle);
            let fast = goes.length() / DT;
            let planted = stands * (1.0 - smooth(LIFTED * 0.5, LIFTED, low)) * (1.0 - smooth(MOVES * 0.5, MOVES, fast));
            let mut turn = Quat::IDENTITY;
            if planted > 0.0 {
                let [left, right, back, front] = leg.ends.map(|i| Vec3::new(sole[i].x, under(sole[i]), sole[i].z));
                let middle = (left + right + back + front) * 0.25;
                let lies = (front - back).cross(left - right).normalize_or(Vec3::Y);
                let lies = if lies.y < 0.0 { -lies } else { lies };
                // the edge of a step does not pass through the middle: a foot lies flat on top of it
                let even = (under(middle) - middle.y).abs() < 0.03 && lies.y > 0.6;
                let faces = (Quat::from_mat4(&world[leg.bones[2]]) * Vec3::Y).normalize_or(up);
                // a foot as made for level floor is laid along this one; one that is up on its toes is not
                let off = faces.angle_between(up) + faces.angle_between(lies) - up.angle_between(lies);
                if even {
                    let share = planted * (1.0 - smooth(0.05, 0.17, off));
                    turn = Quat::IDENTITY.slerp(Quat::from_rotation_arc(faces, lies), share);
                }
            }
            if let Some(l) = last {
                turn = l.turn.slerp(turn, (TURNS / l.turn.angle_between(turn).max(1e-4)).min(1.0));
            }
            // no further than its ankle goes under the shin as that was last seen
            let shin = last.map_or(into * world[leg.bones[1]], |l| Mat4::from_quat(l.shown[1])).transform_vector3(leg.shin);
            let foot = Quat::from_mat4(&world[leg.bones[2]]).normalize();
            turn = (leg.ankled(turn * foot, at.transform_vector3(shin).normalize_or(up), stands) * foot.inverse()).normalize();
            // what the lower part pulls does not turn with the foot
            let turned = sole.iter().zip(&leg.sole).map(|(&p, (_, by, w))| {
                let foot: f32 = (0..4).filter(|&k| leg.part[by[k]] == 3).map(|k| w[k]).sum();
                p.lerp(*ankle + turn * (p - *ankle), foot)
            });
            let deep = turned.map(|p| under(p) - p.y).fold(f32::MIN, f32::max);
            // and how deep the ends of it will be, less what it can be lifted by then
            let eases = EASES + SWINGS * goes.length();
            let mut soon = deep;
            for n in (2..=AHEAD).step_by(2).filter(|&n| goes.length() * n as f32 <= REACH && fast > MOVES * 0.5) {
                for p in leg.ends.map(|i| sole[i] + goes * n as f32) {
                    soon = soon.max(under(p) - p.y - eases * n as f32);
                }
            }
            let mut by = if soon >= 0.0 { soon * counts } else { deep * planted * (1.0 - smooth(DOWN * 0.6, DOWN, -deep)) };
            if let Some(l) = last {
                by = glides((l.by, l.goes), by, FOOT).0.clamp(l.by - eases, l.by + eases).max((deep - SLACK) * counts);
            }
            feet.push((turn, by, planted));
        }
        // the ground is higher than the pose has it under every foot: the whole body goes up
        let raise = feet.iter().map(|f| f.1).fold(f32::MAX, f32::min).max(0.0) * stands;
        // and it comes down as far as a standing foot is out of reach
        let drop = legs.iter().zip(&joints).zip(&feet).fold(0.0f32, |drop, ((_, [hip, knee, ankle]), &(_, by, planted))| {
            let to = *ankle + Vec3::Y * by;
            // no straighter than nearly, unless it was
            let full = hip.distance(*knee) + knee.distance(*ankle);
            let long = hip.distance(*ankle).max(full * 0.995);
            let aside = Vec2::new(to.x - hip.x, to.z - hip.z).length();
            let need = hip.y + raise - to.y - (long * long - aside * aside).max(0.0).sqrt();
            drop.max(need.min(DOWN) * planted)
        });
        let lift = last.map_or((raise - drop, 0.0), |l| {
            let (to, goes) = glides(l.1, raise - drop, BODY);
            (to.clamp(l.1.0 - EASES, l.1.0 + EASES), goes.clamp(-EASES / DT, EASES / DT))
        });
        let (lift, lifts) = lift;
        let body = Vec3::Y * lift;
        // where a leg's knee and ankle come to be with its ankle taken up so far, from where its hip is
        let bends = |leg: &Leg, [hip, knee, ankle]: [Vec3; 3], by: f32| {
            let from = hip + body;
            let long = (hip.distance(knee), knee.distance(ankle));
            // the knee keeps to the side it is on, and goes the way the foot points when it is on neither
            let off = (knee - hip).reject_from_normalized((ankle - hip).normalize_or(Vec3::NEG_Y));
            let ahead = Quat::from_mat4(&world[leg.bones[2]]) * leg.ahead * leg.bends;
            let tells = TELLS * (long.0 + long.1);
            let moved = smooth(0.0, 0.03, (by - lift).abs());
            let reached = smooth(0.0, 0.01, (by - lift).abs());
            let pole = off + ahead * (0.01 + (tells - off.length()).max(0.0) * moved);
            // out of reach it stays over its place, or it would slide
            let to = ankle + Vec3::Y * by;
            let aside = Vec2::new(to.x - from.x, to.z - from.z).length();
            let lowest = from.y - ((long.0 + long.1).powi(2) - aside * aside).max(0.0).sqrt();
            let (bent, end) = reaches(from, within(from, Vec3::new(to.x, to.y.max(lowest), to.z), long, reached), long, pole);
            (hinged([hip, knee, ankle], [from, bent, end], [pole; 2]), bent, end)
        };
        let still = Quat::from_mat4(&into);
        let mut shown = Vec::with_capacity(legs.len());
        for (k, ((leg, &joints), foot)) in legs.iter().zip(&joints).zip(&mut feet).enumerate() {
            let turned = |by: f32| {
                let (turns, ..) = bends(leg, joints, by);
                [0, 1].map(|part| (still * turns[part] * Quat::from_mat4(&world[leg.bones[part]])).normalize())
            };
            if let Some(l) = last.map(|l| l.0[k]) {
                let most = |by: f32| turned(by).iter().zip(&l.shown).map(|(a, b)| a.angle_between(*b)).fold(0.0, f32::max);
                // as it would be eased, or as before, or as the pose has it, whichever turns the leg least,
                // and from there as far as it may
                let eases = EASES + SWINGS * joints[2].distance(l.ankle);
                let eased = foot.1.clamp(l.by - eases, l.by + eases);
                let least = [eased, l.by, 0.0].into_iter().min_by(|&a, &b| most(a).total_cmp(&most(b))).unwrap_or(eased);
                let limit = most(least).max(SNAPS);
                if most(foot.1) > limit {
                    let (mut low, mut high) = (0.0, 1.0);
                    for _ in 0..6 {
                        let t = (low + high) * 0.5;
                        if most(least + (foot.1 - least) * t) > limit { high = t } else { low = t }
                    }
                    foot.1 = least + (foot.1 - least) * low;
                }
            }
            shown.push(turned(foot.1));
        }
        let kept = feet.iter().zip(&joints).zip(shown);
        let kept = kept.enumerate().map(|(k, ((&(turn, by, _), [.., ankle]), shown))| {
            let goes = last.map_or(0.0, |l| (by - l.0[k].by) / DT);
            Foot { ankle: *ankle, by, goes, turn, shown }
        });
        let kept = kept.collect();
        stood.now = (kept, (lift, lifts));
        self.stood.insert(name.into(), stood);
        if body.length() < 1e-4 && feet.iter().all(|&(turn, by, _)| by.abs() < 1e-4 && turn.w.abs() > 0.99999) {
            return;
        }
        let whole = into * Mat4::from_translation(body);
        let about = |from: Vec3, to: Vec3, turn: Quat| into * Mat4::from_translation(to) * Mat4::from_quat(turn) * Mat4::from_translation(-from);
        let mut takes: Vec<Mat4> = vec![whole; moves.len()];
        for ((leg, &joints), &(turn, by, _)) in legs.iter().zip(&joints).zip(&feet) {
            let [hip, knee, ankle] = joints;
            let ([upper, lower], bent, end) = bends(leg, joints, by);
            let parts = [about(hip, hip + body, upper), about(knee, bent, lower), about(ankle, end, turn)];
            for (take, &part) in takes.iter_mut().zip(&leg.part) {
                if part > 0 {
                    *take = parts[part as usize - 1];
                }
            }
        }
        for ((m, take), was) in moves.iter_mut().zip(takes).zip(world) {
            *m = take * was;
        }
    }
}

impl Skin {
    /// A hand that holds something, brought back to where `asked` has it after the body has been moved
    /// from there, as `World::put_feet_down` lowers it for a boot in a dip: `share` of the way, the
    /// elbow bending for it. What the hand holds was placed for `asked`, and would lie beside it.
    /// 0 is the left hand and 1 the right; nothing is done unless its bones are named as Mixamo names them.
    pub fn hold_on(&self, side: usize, asked: &[Mat4], moves: &mut [Mat4], share: f32) {
        let Some(bones) = self.hand_bones(side).filter(|b| share > 0.0 && b.upper != b.fore) else { return };
        let arm = [bones.upper, bones.fore, bones.hand];
        let [shoulder, elbow, wrist] = arm.map(|i| moves[i].transform_point3(self.bones[i].rest));
        let to = wrist.lerp(asked[bones.hand].transform_point3(self.bones[bones.hand].rest), share.min(1.0));
        if to.distance(wrist) < 1e-4 {
            return;
        }
        let long = (shoulder.distance(elbow), elbow.distance(wrist));
        let line = shoulder + (wrist - shoulder) * ((elbow - shoulder).dot(wrist - shoulder) / (wrist - shoulder).length_squared().max(1e-6));
        let (bent, end) = reaches(shoulder, to, long, elbow - line);
        let about = |from: Vec3, to: Vec3, turn: Quat| Mat4::from_translation(to) * Mat4::from_quat(turn) * Mat4::from_translation(-from);
        let swung = |a: Vec3, b: Vec3| Quat::from_rotation_arc(a.normalize_or(Vec3::NEG_Y), b.normalize_or(Vec3::NEG_Y));
        let takes = [
            about(shoulder, shoulder, swung(elbow - shoulder, bent - shoulder)),
            about(elbow, bent, swung(wrist - elbow, end - bent)),
            // turned as it was, or it would turn on what it holds
            about(wrist, end, Quat::IDENTITY),
        ];
        let mut part = vec![None; self.bones.len()];
        for (i, bone) in self.bones.iter().enumerate() {
            part[i] = arm.iter().position(|&b| b == i).or(bone.parent.and_then(|p| part[p]));
            if let Some(k) = part[i] {
                moves[i] = takes[k] * moves[i];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::tests::{Rigged, tube};
    use crate::{Bone, run_script};

    /// Hips on two legs, 0.2 apart, with boots 0.3 long whose soles are at 0.
    fn legged(world: &mut World) -> (Skin, Vec<Leg>) {
        let mut rig = Rigged::default();
        let mut bones = vec![Bone { name: "Hips".into(), parent: None, rest: Vec3::Y * 0.95 }];
        tube(&mut rig, 0, Vec3::Y * 0.95, Vec3::Y * 1.7, 0.12);
        for x in [-0.1, 0.1] {
            let first = bones.len();
            for (name, parent, y, z) in [("Leg", 0, 0.92, 0.0), ("Shin", first, 0.5, -0.01), ("Foot", first + 1, 0.09, 0.0)] {
                bones.push(Bone { name: format!("{name}{first}"), parent: Some(parent), rest: Vec3::new(x, y, z) });
            }
            tube(&mut rig, first, bones[first].rest, bones[first + 1].rest, 0.06);
            tube(&mut rig, first + 1, bones[first + 1].rest, bones[first + 2].rest, 0.05);
            tube(&mut rig, first + 2, Vec3::new(x, 0.04, 0.08), Vec3::new(x, 0.04, -0.22), 0.04);
        }
        let mut mesh = Mesh::new(rig.rest.clone(), rig.faces.clone(), None);
        mesh.parts = crate::body::fit(&bones, &rig.rest, &rig.pulls).into();
        mesh.pulled = rig.pulls.iter().map(|&(b, weights)| Pulled { bones: b.map(|b| b as u16), weights, hair: 0.0 }).collect();
        let skin = Skin::of(world.add_mesh(mesh), bones, rig.rest, rig.pulls);
        let legs = [[1, 2, 3], [4, 5, 6]].map(|leg| Leg::of(&skin, leg).expect("a boot"));
        (skin, legs.into())
    }

    /// Each bone turned so on the one above it, and the hips moved by `root`.
    fn posed(skin: &Skin, root: Vec3, turns: &[Quat]) -> Vec<Mat4> {
        let mut moves: Vec<Mat4> = Vec::new();
        for (bone, &turn) in skin.bones.iter().zip(turns) {
            let above = bone.parent.map_or(Mat4::from_translation(root), |p| moves[p]);
            moves.push(above * Mat4::from_translation(bone.rest) * Mat4::from_quat(turn) * Mat4::from_translation(-bone.rest));
        }
        moves
    }

    #[test]
    fn a_hand_stays_on_what_it_holds_when_the_body_goes_down() {
        for side in 0..2 {
            let (_, hand) = crate::hands::built_in(side);
            let name = ["Left", "Right"][side];
            // the arm above it: a chest, and an upper arm with the elbow a little bent
            let (elbow, wrist) = (hand.bones[0].rest, hand.bones[1].rest);
            let way = (wrist - elbow).normalize();
            let shoulder = elbow - (way + way.any_orthonormal_vector() * 0.4).normalize() * 0.28;
            let mut bones = vec![
                Bone { name: "Spine".into(), parent: None, rest: shoulder - way * 0.2 },
                Bone { name: format!("{name}Arm"), parent: Some(0), rest: shoulder },
            ];
            bones.extend(hand.bones.iter().map(|b| Bone { name: b.name.clone(), parent: Some(b.parent.map_or(1, |p| p + 2)), rest: b.rest }));
            let skin = Skin::of(hand.mesh, bones, Vec::new(), Vec::new());
            let asked = vec![Mat4::IDENTITY; skin.bones.len()];
            for lowered in [Vec3::NEG_Y * 0.02, Vec3::NEG_Y * 0.06, Vec3::Y * 0.03, Vec3::new(0.02, -0.03, 0.01)] {
                let mut moves = vec![Mat4::from_translation(lowered); skin.bones.len()];
                skin.hold_on(side, &asked, &mut moves, 1.0);
                let joint = |i: usize, of: usize| moves[of].transform_point3(skin.bones[i].rest);
                assert!(joint(1, 1).distance(shoulder + lowered) < 1e-4, "the shoulder goes with the body");
                for i in 3..skin.bones.len() {
                    let off = moves[i].transform_point3(skin.bones[i].rest).distance(skin.bones[i].rest);
                    assert!(off < 0.001, "side {side}, lowered {lowered}: {} is {off} off", skin.bones[i].name);
                }
                for (part, end) in [(1, 2), (2, 3)] {
                    assert!(joint(end, part).distance(joint(end, end)) < 1e-4, "side {side}: a joint comes apart");
                }
                // and half as sure of it, half way there
                let mut half = vec![Mat4::from_translation(lowered); skin.bones.len()];
                skin.hold_on(side, &asked, &mut half, 0.5);
                let off = half[3].transform_point3(wrist).distance(wrist);
                assert!((off - lowered.length() * 0.5).abs() < 0.001, "{off}");
            }
        }
    }

    /// How far each boot's skin is under what is there at the most, below nothing when over it. The side
    /// of a step is `aside` into a boot before it counts.
    fn deep(world: &World, skin: &Skin, legs: &[Leg], at: Mat4, moves: &[Mat4], aside: f32) -> Vec<f32> {
        let origin = at.w_axis.truncate();
        let floors = world.floors_near(origin, 2.0, None);
        let of = |leg: &Leg| {
            let own = skin.rest.iter().zip(&skin.pulls).filter(|(_, (by, _))| by[0] == leg.bones[2]);
            let points = own.map(|(v, (by, _))| (at * moves[by[0]]).transform_point3(Vec3::from_array(v.pos)));
            let round = [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z];
            let under = |p: Vec3| round.map(|way| world.underfoot(p + way * aside, origin, STEP, &floors)).into_iter().fold(f32::MAX, f32::min);
            points.map(|p| under(p) - p.y).fold(f32::MIN, f32::max)
        };
        legs.iter().map(of).collect()
    }

    #[test]
    fn no_sole_goes_into_the_ground_in_any_pose_and_a_standing_foot_is_on_it() {
        // level, a slope of 22 degrees, and one that steepens until it is drawn broken
        let grounds: [fn(f32, f32) -> f32; 3] = [|_, _| 0.0, |x, z| 0.1 * x + 0.4 * z, |_, z| 0.75 * z + 0.02 * z * z];
        for (g, ground) in grounds.into_iter().enumerate() {
            let mut world = World::new();
            world.set_terrain(Terrain::from_fn(32, 2.0, ground));
            // a step 0.16 high, and a wall
            world.add_box("step", Vec3::new(20.0, 0.08, 0.0), Vec3::new(1.0, 0.08, 0.5), [1.0; 3], false);
            world.add_box("wall", Vec3::new(20.0, 1.0, 1.2), Vec3::new(1.0, 1.0, 0.2), [1.0; 3], false);
            world.step(&Input::default());
            let (skin, legs) = legged(&mut world);
            let places = [(0.0, 0.0), (3.3, 5.1), (-7.7, 8.2), (20.0, -0.55), (20.4, 0.8)];
            for (k, &(x, z)) in places.iter().enumerate().filter(|&(k, _)| g == 0 || k < 3) {
                for step in 0..60 {
                    let wave = |by: f32, far: f32| (step as f32 * by + by * 7.0).sin() * far;
                    let stood = step == 0;
                    let far = if stood { 0.0 } else { 1.0 };
                    let mut turns = vec![Quat::from_rotation_x(wave(0.7, 0.5) * far)];
                    for side in 0..2 {
                        let s = side as f32 + 1.0;
                        turns.push(Quat::from_rotation_x(wave(0.31 * s, 0.6) * far) * Quat::from_rotation_z(wave(0.43 * s, 0.2) * far));
                        turns.push(Quat::from_rotation_x(-(wave(0.57 * s, 0.4) + 0.4) * far));
                        turns.push(Quat::from_rotation_x(wave(0.83 * s, 0.5) * far));
                    }
                    let floor = world.floor_below(Vec3::new(x, world.height_at(x, z).unwrap().max(0.0) + 0.3, z)).unwrap();
                    let at = Mat4::from_rotation_translation(Quat::from_rotation_y(step as f32 * 0.4), Vec3::new(x, floor, z));
                    let root = Vec3::Y * (wave(0.9, 0.1) - 0.05) * far;
                    let given = posed(&skin, root, &turns);
                    let mut moves = given.clone();
                    world.put_feet_down("nobody", &legs, at, &mut moves);
                    let deep = deep(&world, &skin, &legs, at, &moves, if k < 3 { 0.0 } else { 0.02 });
                    let what = format!("ground {g}, place {k}, step {step}: {deep:.4?}");
                    assert!(deep.iter().all(|&d| d < 0.01), "in it: {what}");
                    if stood && g < 2 {
                        assert!(deep.iter().all(|&d| d > -0.012), "over it: {what}");
                    }
                    for leg in &legs {
                        let joint = |moves: &[Mat4], k: usize| moves[leg.bones[k]].transform_point3(leg.joints[k]);
                        for k in 0..2 {
                            // where the part above ends is where the next begins, and none is longer
                            let end = moves[leg.bones[k]].transform_point3(leg.joints[k + 1]);
                            assert!(end.distance(joint(&moves, k + 1)) < 0.002, "a joint comes apart: {what}");
                        }
                    }
                }
            }
        }
    }

    /// Stood on a hillside whichever way they face, straight up or a little bent: no ankle goes further than one
    /// does, every knee points where its foot does, both boots are on the ground and neither is in it.
    #[test]
    fn on_a_steep_slope_ankles_and_knees_go_no_further_than_they_do() {
        for degrees in [0.0f32, 20.0, 35.0, 45.0] {
            let mut world = World::new();
            let rise = degrees.to_radians().tan();
            // (painted, or ground as steep as that is drawn broken)
            world.set_terrain(Terrain::from_fn(32, 2.0, move |_, z| rise * z).painted(|_, _| [0.5; 3]));
            let (skin, legs) = legged(&mut world);
            for (turned, bent) in (0..8).flat_map(|turn| [0.0, 0.3].map(|bent| (turn as f32 * std::f32::consts::FRAC_PI_4, bent))) {
                let name = format!("{turned} {bent}");
                let at = Mat4::from_rotation_y(turned);
                let leg = [Quat::from_rotation_x(bent), Quat::from_rotation_x(-2.0 * bent), Quat::from_rotation_x(bent)];
                let turns: Vec<Quat> = [Quat::IDENTITY].into_iter().chain(leg).chain(leg).collect();
                let mut moves = Vec::new();
                for _ in 0..60 {
                    world.step(&Input::default());
                    moves = posed(&skin, Vec3::NEG_Y * 0.83 * (1.0 - bent.cos()), &turns);
                    world.put_feet_down(&name, &legs, at, &mut moves);
                }
                let what = format!("{degrees} degrees, turned {turned:.2}, bent {bent}");
                let deep = deep(&world, &skin, &legs, at, &moves, 0.0);
                assert!(deep.iter().all(|&d| d < 0.015 && d > -0.03), "{what}: {deep:.3?} in the ground");
                for leg in &legs {
                    let [hip, knee, ankle] = [0, 1, 2].map(|k| moves[leg.bones[k]].transform_point3(leg.joints[k]));
                    let lean = Quat::from_mat4(&moves[leg.bones[2]]).inverse() * (knee - ankle).normalize();
                    let (ahead, aside) = ((-lean.z).atan2(lean.y), lean.x.asin());
                    assert!(ahead < ANKLE[0] + 0.1 && ahead > -ANKLE[1] - 0.1 && aside.abs() < ANKLE[2] + 0.1, "{what}: an ankle bends {ahead:.2} ahead and {aside:.2} aside");
                    let off = (knee - hip).reject_from_normalized((ankle - hip).normalize());
                    let way = Vec2::new(off.x, off.z);
                    assert!(off.length() < 0.03 || way.angle_to(Vec2::NEG_Y).abs() < 0.5, "{what}: a knee points along {way}");
                }
            }
        }
    }

    #[test]
    fn a_step_is_walked_up_and_down_with_no_knee_that_snaps() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(32, 2.0, |_, _| 0.0));
        world.add_box("step", Vec3::new(0.0, 0.08, 0.0), Vec3::new(1.0, 0.08, 0.5), [1.0; 3], false);
        let (skin, legs) = legged(&mut world);
        let mut was: Option<Vec<Mat4>> = None;
        for k in 0..240 {
            world.step(&Input::default());
            // 1.4 m/s, a step every 0.7 m
            let z = 1.6 - k as f32 * 1.4 * DT;
            let phase = z / 1.4 * std::f32::consts::TAU;
            let mut turns = vec![Quat::IDENTITY];
            for side in [0.0, std::f32::consts::PI] {
                let (swing, lifts) = ((phase + side).sin() * 0.4, (-(phase + side).cos()).max(0.0) * 0.9);
                turns.extend([Quat::from_rotation_x(swing + lifts * 0.5), Quat::from_rotation_x(-lifts), Quat::from_rotation_x(lifts * 0.5 - swing)]);
            }
            // the body goes up onto it as a walker does, over a few frames
            let up = 0.16 * smooth(0.75, 0.55, z.abs());
            let at = Mat4::from_translation(Vec3::new(0.0, up, z));
            let mut moves = posed(&skin, Vec3::ZERO, &turns);
            world.put_feet_down("anna", &legs, at, &mut moves);
            let deep = deep(&world, &skin, &legs, at, &moves, 0.02);
            assert!(deep.iter().all(|&d| d < 0.015), "in it at {z:.2}: {deep:.3?}");
            for (i, (a, b)) in was.iter().flatten().zip(&moves).enumerate() {
                let turned = Quat::from_mat4(a).angle_between(Quat::from_mat4(b)).to_degrees();
                assert!(turned < 30.0, "{} turns {turned:.0} degrees in a frame at {z:.2}", skin.bones[i].name);
            }
            was = Some(moves);
        }
    }

    /// Carried along with straight legs, as a walk is that has no more than begun, one foot or the other
    /// stands where it is all the same, and both are back under them when they stop.
    #[test]
    fn a_foot_that_is_stood_on_stays_where_it_is_while_the_body_goes_on() {
        let mut world = World::new();
        world.add_box("floor", Vec3::new(0.0, -0.5, 0.0), Vec3::new(9.0, 0.5, 9.0), [1.0; 3], false);
        let (skin, legs) = legged(&mut world);
        world.add_walker("anna", Vec3::ZERO, 0.0);
        let mut was: Option<(Vec3, [Vec3; 2])> = None;
        let (mut went, mut slid) = (0.0, 0.0);
        for k in 0..150 {
            // round and to and fro, as in a fight, and then not at all
            let way = Vec3::new((k as f32 * 0.05).sin(), 0.0, (k as f32 * 0.05).cos());
            world.steer("anna", Steer { go: if k < 120 { way } else { Vec3::ZERO }, ..Default::default() });
            world.step(&Input::default());
            let feet = world.walker_motion("anna").expect("anna").feet;
            let at = Mat4::from_translation(feet);
            let mut moves = vec![Mat4::IDENTITY; skin.bones.len()];
            world.hold_feet("anna", &legs, at, &mut moves);
            let ankles = [3, 6].map(|i| (at * moves[i]).transform_point3(skin.bones[i].rest));
            if let Some((from, last)) = was.replace((feet, ankles)).filter(|_| k < 120) {
                let over = |a: Vec3, b: Vec3| Vec2::new(a.x - b.x, a.z - b.z).length();
                went += over(feet, from);
                slid += over(ankles[0], last[0]).min(over(ankles[1], last[1]));
            }
        }
        assert!(went > 1.0 && slid < 0.15 * went, "{slid} m slid over {went}");
        let (feet, ankles) = was.expect("somebody");
        assert!(ankles.iter().all(|a| (a.x - feet.x).abs() < 0.1 + STEPS[0] && (a.z - feet.z).abs() < STEPS[0]), "{ankles:?} under {feet}");
    }

    /// A foot swung low over ground that rises under it all at once: it is out of the ground in a few
    /// frames, and no part of the leg turns so far in one of them that it snaps.
    #[test]
    fn a_foot_deep_in_the_ground_comes_out_without_a_snap() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(32, 2.0, |_, _| 0.0));
        let (skin, legs) = legged(&mut world);
        let (mut was, mut most, mut left): (Option<Vec<Mat4>>, f32, f32) = (None, 0.0, 0.0);
        for k in 0..30 {
            world.step(&Input::default());
            // from one frame to the next it is a third of a leg into it
            let at = Mat4::from_translation(Vec3::Y * if k < 10 { 0.0 } else { -0.3 });
            let mut moves = posed(&skin, Vec3::ZERO, &[Quat::IDENTITY; 7]);
            world.put_feet_down("anna", &legs, at, &mut moves);
            for (a, b) in was.iter().flatten().zip(&moves) {
                most = most.max(Quat::from_mat4(a).angle_between(Quat::from_mat4(b)).to_degrees());
            }
            left = deep(&world, &skin, &legs, at, &moves, 0.0).into_iter().fold(f32::MIN, f32::max);
            assert!(k < 16 || left < 0.015, "still {left:.3} in it {} frames on", k - 10);
            was = Some(moves);
        }
        assert!(most > 5.0 && most < 30.0, "{most:.0} degrees in a frame");
        assert!(left < 0.01, "{left}");
    }

    #[test]
    fn who_lies_is_left_as_they_are() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(16, 2.0, |_, _| 0.0));
        let (skin, legs) = legged(&mut world);
        let mut turns = vec![Quat::IDENTITY; 7];
        turns[0] = Quat::from_rotation_x(1.57);
        let given = posed(&skin, Vec3::NEG_Y * 0.9, &turns);
        let mut moves = given.clone();
        world.put_feet_down("nobody", &legs, Mat4::IDENTITY, &mut moves);
        assert_eq!(moves, given);
    }

    #[test]
    fn a_sole_in_the_ground_is_told_and_one_put_on_it_is_not() {
        let run = |ground: fn(f32, f32) -> f32, stands: bool, script: &str| {
            let mut world = World::new();
            world.set_terrain(Terrain::from_fn(16, 2.0, ground));
            // a floor that is drawn 4 cm over what it is solid at
            let mesh = world.add_mesh(Mesh::cuboid(Vec3::new(1.0, 0.05, 1.0), [1.0; 3]));
            let at = Mat4::from_translation(Vec3::new(6.0, -0.01, 0.0));
            world.add_static("boards", mesh, at, None);
            let (skin, legs) = legged(&mut world);
            world.add_static("anna", skin.mesh, Mat4::IDENTITY, None);
            world.add_player(Vec3::new(8.0, 0.0, 8.0), 0.0);
            let mut moves = posed(&skin, Vec3::ZERO, &[Quat::IDENTITY; 7]);
            if stands {
                world.put_feet_down("anna", &legs, Mat4::IDENTITY, &mut moves);
            }
            skin.bend(&mut world, "anna", &moves);
            run_script(world, script)
        };
        let slope: fn(f32, f32) -> f32 = |_, z| 0.3 * z;
        assert_eq!(run(|_, _| 0.0, false, "wait 10\nexpect warnings 0"), 0);
        assert_eq!(run(slope, false, "wait 10\nexpect warnings.sunk 2\nexpect warnings 2"), 0);
        assert_eq!(run(slope, true, "wait 10\nexpect warnings 0"), 0);
        assert_eq!(run(|_, _| 0.0, false, "wait 10\nput anna 6 0 0 0\nwait 10\nexpect warnings.sunk 2"), 0, "a floor as drawn");
    }
}
