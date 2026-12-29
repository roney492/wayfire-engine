//! What a body does that nothing asks of it: it breathes, comes to rest on one leg and then on the other,
//! looks about and at what is near, moves a hand or rolls a shoulder, and leans as it sets off, pulls up and
//! turns. Laid over any pose, from the moves of its bones alone, each body in its own time and manner.

use crate::math::{Mat4, Vec3};
use crate::skin::Bone;
use crate::world::DT;

/// The parts that are moved, by their places in `Rig::parts`.
const TRUNK: usize = 0;
const CHEST: usize = 1;
const NECK: usize = 2;
const HEAD: usize = 3;
const SHOULDER: usize = 4;
const HAND: usize = 6;
/// All but the feet, about the ground between the ankles.
const BODY: usize = 8;

/// Where the parts of a person are among the bones of a body.
pub struct Rig {
    joints: Vec<Vec3>,
    /// The bones that go with each part, its own first.
    parts: [Vec<usize>; 9],
    hips: usize,
    feet: [usize; 2],
    head: usize,
    /// Up, to their right and ahead as they stand at rest, as the moves take them.
    up: Vec3,
    right: Vec3,
    ahead: Vec3,
    /// And as the moves give them: up, ahead, and how high the hips stand over the ankles.
    upright: Vec3,
    faces: Vec3,
    tall: f32,
}

impl Rig {
    /// `bones` with their joints taken through `space` into where the moves take them from. None for a body
    /// that has not the parts of a person, by the names a rig of one usually has.
    pub fn of(bones: &[Bone], space: Mat4) -> Option<Rig> {
        let short = |name: &str| name.rsplit(':').next().unwrap_or(name).to_ascii_lowercase().replace('_', "");
        let names: Vec<String> = bones.iter().map(|b| short(&b.name)).collect();
        let find = |wanted: &[&str]| wanted.iter().find_map(|w| names.iter().position(|n| n == w));
        let hips = find(&["hips", "pelvis"])?;
        let spine = find(&["spine"])?;
        let chest = find(&["spine2", "chest", "spine1"])?;
        let neck = find(&["neck"])?;
        let head = find(&["head"])?;
        let shoulders = [find(&["leftshoulder"])?, find(&["rightshoulder"])?];
        let hands = [find(&["lefthand"])?, find(&["righthand"])?];
        let feet = [find(&["leftfoot"])?, find(&["rightfoot"])?];
        // (a bone's parent is always before it)
        let under = |root: usize| {
            let mut is = vec![false; bones.len()];
            for i in 0..bones.len() {
                is[i] = i == root || bones[i].parent.is_some_and(|p| is[p]);
            }
            (0..bones.len()).filter(|&i| is[i]).collect::<Vec<_>>()
        };
        let soles: Vec<usize> = feet.iter().flat_map(|&f| under(f)).collect();
        let body = (0..bones.len()).filter(|i| !soles.contains(i)).collect();
        let parts = [under(spine), under(chest), under(neck), under(head), under(shoulders[0]), under(shoulders[1]), under(hands[0]), under(hands[1]), body];
        let joints: Vec<Vec3> = bones.iter().map(|b| space.transform_point3(b.rest)).collect();
        let ankles = (bones[feet[0]].rest + bones[feet[1]].rest) * 0.5;
        let upright = (bones[head].rest - ankles).normalize_or(Vec3::Y);
        let across = bones[shoulders[1]].rest - bones[shoulders[0]].rest;
        let across = (across - upright * across.dot(upright)).normalize_or(Vec3::X);
        let faces = upright.cross(across);
        let [up, right, ahead] = [upright, across, faces].map(|way| space.transform_vector3(way).normalize_or(way));
        let tall = (bones[hips].rest - ankles).dot(upright).max(1e-3);
        Some(Rig { joints, parts, hips, feet, head, up, right, ahead, upright, faces, tall })
    }

    fn at(&self, moves: &[Mat4], bone: usize) -> Vec3 {
        moves[bone].transform_point3(self.joints[bone])
    }

    /// Turn `part` about `pivot` round `axis`, both where the moves have brought things to.
    fn turn(&self, moves: &mut [Mat4], part: usize, pivot: Vec3, axis: Vec3, angle: f32) {
        let axis = axis.normalize_or_zero();
        if angle.abs() < 1e-5 || axis == Vec3::ZERO {
            return;
        }
        let by = Mat4::from_translation(pivot) * Mat4::from_axis_angle(axis, angle) * Mat4::from_translation(-pivot);
        for &i in &self.parts[part] {
            moves[i] = by * moves[i];
        }
    }

    /// The same about the part's own joint.
    fn bend(&self, moves: &mut [Mat4], part: usize, axis: Vec3, angle: f32) {
        let joint = self.at(moves, self.parts[part][0]);
        self.turn(moves, part, joint, axis, angle);
    }
}

fn wrapped(angle: f32) -> f32 {
    (angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

impl crate::world::World {
    /// The places worth a look for the walker `but`: the heads of the others, and what drives by.
    pub fn worth_a_look(&self, but: &str) -> Vec<Vec3> {
        let mut seen = self.heads(but);
        seen.extend(self.car_places().into_iter().map(|(at, _, _)| {
            let y = self.height_at(at.x, at.y).unwrap_or(0.0);
            Vec3::new(at.x, y + 1.0, at.y)
        }));
        seen
    }
}

/// What one body is doing of its own, from one frame to the next.
pub struct Life {
    /// Radians the back is bowed, and the chin is carried up: a manner, and a mood.
    pub stoop: f32,
    pub chin: f32,
    /// Whether it looks about of its own.
    pub looks: bool,
    own: u32,
    dice: u32,
    t: f32,
    frame: Option<u64>,
    was: Option<(Vec3, f32)>,
    speed: f32,
    accel: f32,
    turning: f32,
    /// How much it stands, 0..1, eased.
    standing: f32,
    /// How much of it all shows, eased.
    shows: Option<f32>,
    /// The head's turn to the left and tip up from the pose, now and wanted, and a place it looks at.
    gaze: [f32; 2],
    to: [f32; 2],
    on: Option<Vec3>,
    till: f32,
}

impl Life {
    /// One of its own number: its time, its manner and what it takes an interest in go by that.
    pub fn new(own: u32) -> Life {
        let own = own.wrapping_mul(0x9e37_79b1) ^ (own >> 7) | 1;
        let mut life = Life { stoop: 0.0, chin: 0.0, looks: true, own, dice: own, t: 0.0, frame: None, was: None, speed: 0.0, accel: 0.0, turning: 0.0, standing: 0.0, shows: None, gaze: [0.0; 2], to: [0.0; 2], on: None, till: 0.0 };
        life.stoop = life.of(1) * 0.05 - 0.01;
        life.chin = life.of(2) * 0.08 - 0.04;
        life.till = 0.5 + 3.0 * life.of(3);
        life
    }

    /// A number of this one's, 0..1, the same each time it is asked.
    fn of(&self, which: u32) -> f32 {
        let x = (self.own ^ which.wrapping_mul(0x2545_f491)).wrapping_mul(0x9e37_79b1);
        ((x ^ x >> 15).wrapping_mul(0x85eb_ca6b) >> 8) as f32 / (1 << 24) as f32
    }

    fn roll(&mut self) -> f32 {
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 17;
        self.dice ^= self.dice << 5;
        (self.dice >> 8) as f32 / (1 << 24) as f32
    }

    /// Lay this frame's life over `moves`, those of a body with `rig` drawn at `place`. `around` are places
    /// in the world worth a look, and near ones keep it still; `much` is how much of it shows, 0 for one
    /// who is past it: a change of that is come to over half a second.
    pub fn lay(&mut self, rig: &Rig, moves: &mut [Mat4], place: Mat4, frame: u64, around: &[Vec3], much: f32) {
        let out = place.inverse().transform_vector3(Vec3::Y).normalize_or(rig.upright);
        let feet = (rig.at(moves, rig.feet[0]) + rig.at(moves, rig.feet[1])) * 0.5;
        let tall = rig.tall;
        let rise = (rig.at(moves, rig.hips) - feet).dot(out);
        let head = rig.at(moves, rig.head);
        let lying = (head - rig.at(moves, rig.hips)).normalize_or(out).dot(out) < 0.55;
        let here = place.transform_point3(feet);
        // (where they are turned to, not the hips: those swing with every step)
        let facing = place.transform_vector3(rig.faces);
        let yaw = facing.x.atan2(facing.z);
        let close = around.iter().any(|&p| {
            let off = (p - here) * Vec3::new(1.0, 0.0, 1.0);
            (0.06..0.75).contains(&off.length()) && (p.y - here.y).abs() < 2.0
        });

        // ---- time passes once a frame, however often it is posed in it
        let dt = self.frame.map_or(0.0, |last| (frame.saturating_sub(last)).min(12) as f32 * DT);
        self.frame = Some(frame);
        let much = *self.shows.insert(self.shows.map_or(much, |was| was + (much - was).clamp(-2.0 * dt, 2.0 * dt)));
        if self.was.is_none() {
            self.t = self.of(4) * 100.0;
            self.standing = if rise > 0.82 * tall { 1.0 } else { 0.0 };
            self.was = Some((here, yaw));
        }
        if dt > 0.0 {
            let (was, turned) = self.was.unwrap_or((here, yaw));
            let gone = ((here - was) * Vec3::new(1.0, 0.0, 1.0)).length();
            // (more than a metre in a frame or so is being put somewhere)
            if gone > 1.0 {
                (self.speed, self.accel, self.turning) = (0.0, 0.0, 0.0);
            } else {
                let ease = (5.0 * dt).min(1.0);
                let speed = self.speed + (gone / dt - self.speed) * ease;
                self.accel += ((speed - self.speed) / dt - self.accel) * ease;
                self.speed = speed;
                self.turning += ((wrapped(yaw - turned) / dt).clamp(-4.0, 4.0) - self.turning) * ease;
            }
            self.was = Some((here, yaw));
            // (the winded breathe quicker)
            self.t += dt * (1.0 + 0.5 * (self.speed - 2.5).clamp(0.0, 2.0) / 2.0);
            let upright = rise > 0.82 * tall && !lying && self.speed < 0.15 && !close;
            self.standing = (self.standing + if upright { dt / 1.2 } else { -dt / 0.3 }).clamp(0.0, 1.0);

            // ---- what to look at next
            self.till -= dt;
            let looking = self.looks && !lying && !close && self.speed < 2.5;
            if self.till <= 0.0 {
                self.till = 1.0 + 3.5 * self.roll() * (0.5 + self.of(5));
                let pick = self.roll();
                (self.on, self.to) = (None, [0.0; 2]);
                if pick < 0.4 {
                    let seen: Vec<Vec3> = around.iter().copied().filter(|&p| {
                        let way = p - here;
                        let flat = way.x.hypot(way.z);
                        flat > 1.0 && flat < 14.0 && wrapped(way.x.atan2(way.z) - yaw).abs() < 1.45
                    }).collect();
                    let which = (self.roll() * seen.len() as f32) as usize;
                    self.on = seen.get(which.min(seen.len().saturating_sub(1))).copied();
                }
                // (and where there is nothing to see, anywhere will do)
                if self.on.is_none() && pick < 0.85 {
                    self.to = [(self.roll() - 0.5) * 1.2, (self.roll() - 0.6) * 0.3];
                }
            }
            if let Some(at) = self.on {
                // (what moves is followed)
                self.on = around.iter().copied().min_by(|a, b| a.distance_squared(at).total_cmp(&b.distance_squared(at))).filter(|p| p.distance(at) < 1.5).or(Some(at));
            }
            let mut to = self.to;
            if let Some(at) = self.on {
                let eye = place.transform_point3(head);
                let way = at - eye;
                let now = place.transform_vector3(moves[rig.head].transform_vector3(rig.ahead)).normalize_or(facing);
                let left = wrapped(way.x.atan2(way.z) - now.x.atan2(now.z));
                let up = way.y.atan2(way.x.hypot(way.z)) - now.y.clamp(-1.0, 1.0).asin();
                to = if left.abs() > 1.9 { [0.0; 2] } else { [left, up] };
            }
            if !looking {
                to = [0.0; 2];
            }
            // (the eyes are round a turn before the body is)
            if !lying && !close {
                to[0] += (self.turning * 0.3).clamp(-0.45, 0.45);
            }
            let most = [0.85, 0.3];
            for k in 0..2 {
                let step = (to[k].clamp(-most[k], most[k]) - self.gaze[k]) * (6.0 * dt).min(1.0);
                self.gaze[k] += step.clamp(-2.4 * dt, 2.4 * dt);
            }
        }
        if much <= 0.0 {
            return;
        }

        let t = self.t;
        let wave = |seconds: f32, shift: f32| (t * std::f32::consts::TAU / seconds + shift * std::f32::consts::TAU).sin();
        let own = [self.of(6), self.of(7), self.of(8), self.of(9)];
        let posed = |moves: &[Mat4], bone: usize, axis: Vec3| moves[bone].transform_vector3(axis);
        let trunk = rig.parts[TRUNK][0];
        let chest = rig.parts[CHEST][0];
        let neck = rig.parts[NECK][0];

        // ---- on one leg and then on the other: the hips go over, and the shoulders stay near level
        let stands = self.standing * self.standing * (3.0 - 2.0 * self.standing) * much;
        if stands > 0.0 {
            let side = (2.5 * wave(9.0 + 8.0 * own[0], own[1])).tanh();
            let ground = (rig.at(moves, rig.feet[0]) + rig.at(moves, rig.feet[1])) * 0.5;
            let ahead = posed(moves, rig.hips, rig.ahead);
            rig.turn(moves, BODY, ground, ahead, 0.028 * side * stands);
            rig.turn(moves, BODY, ground, out, 0.03 * wave(13.0 + 9.0 * own[2], own[3]) * stands);
            rig.bend(moves, TRUNK, ahead, -0.025 * side * stands);
            let right = posed(moves, trunk, rig.right);
            rig.bend(moves, TRUNK, right, 0.012 * wave(7.0 + 6.0 * own[1], own[2]) * stands);
        }

        // ---- leaning into a turn, and into setting off and pulling up (from the waist: the feet stay put)
        if !lying && rise > 0.7 * tall && self.speed < 7.0 {
            let (ahead, right) = (posed(moves, trunk, rig.ahead), posed(moves, trunk, rig.right));
            let roll = -(self.speed * self.turning / 9.81).clamp(-0.12, 0.12) * much;
            let pitch = -(self.accel * 0.035).clamp(-0.06, 0.09) * much;
            rig.bend(moves, TRUNK, ahead, roll);
            rig.bend(moves, TRUNK, right, pitch);
            let (ahead, right) = (posed(moves, neck, rig.ahead), posed(moves, neck, rig.right));
            rig.bend(moves, NECK, ahead, -0.5 * roll);
            rig.bend(moves, NECK, right, -0.5 * pitch);
        }

        // ---- the back's own bow, the chin, and breath
        let right = posed(moves, trunk, rig.right);
        rig.bend(moves, TRUNK, right, -self.stoop * much);
        let breath = wave(3.4 + 1.8 * own[2], own[0]) * much;
        let right = posed(moves, chest, rig.right);
        rig.bend(moves, CHEST, right, 0.022 * breath);
        let right = posed(moves, neck, rig.right);
        rig.bend(moves, NECK, right, (self.stoop * 0.8 + self.chin) * much - 0.016 * breath);
        // shoulders rise with the breath, and now and then one is rolled
        let every = 11.0 + 13.0 * own[3];
        let round = ((t + own[1] * every).rem_euclid(every) / 1.4).min(1.0);
        let shrug = (round * std::f32::consts::PI).sin().max(0.0) * much;
        let which = usize::from(((t + own[1] * every) / every) as u32 % 2 == 1);
        for side in 0..2 {
            let lift = if side == 0 { 1.0 } else { -1.0 };
            let shoulder = rig.parts[SHOULDER + side][0];
            let ahead = posed(moves, shoulder, rig.ahead);
            let extra = if side == which { 0.09 * shrug } else { 0.0 };
            rig.bend(moves, SHOULDER + side, ahead, lift * (0.018 * (breath + much) + extra));
            // and the hands are never quite still
            let hand = rig.parts[HAND + side][0];
            let (ahead, up) = (posed(moves, hand, rig.ahead), posed(moves, hand, rig.up));
            let k = side as f32 * 0.37;
            rig.bend(moves, HAND + side, ahead, 0.07 * wave(5.0 + 4.0 * own[side], own[2] + k) * much);
            rig.bend(moves, HAND + side, up, 0.09 * wave(8.0 + 5.0 * own[side + 1], own[0] + k) * much);
        }

        // ---- the head: a little of its own, and where it looks; the neck takes part of the turn
        let left = (self.gaze[0] + 0.025 * wave(6.0 + 5.0 * own[0], own[3])) * much;
        let tip = (self.gaze[1] + 0.015 * wave(4.0 + 4.0 * own[3], own[2])) * much;
        rig.bend(moves, NECK, out, 0.4 * left);
        let right = posed(moves, neck, rig.right);
        rig.bend(moves, NECK, right, 0.4 * tip);
        rig.bend(moves, HEAD, out, 0.6 * left);
        let right = posed(moves, rig.head, rig.right);
        rig.bend(moves, HEAD, right, 0.6 * tip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stick of a person facing +Z, their right to -X.
    fn stick() -> Vec<Bone> {
        let list: [(&str, Option<usize>, [f32; 3]); 14] = [
            ("x:Hips", None, [0.0, 1.0, 0.0]),
            ("x:Spine", Some(0), [0.0, 1.1, 0.0]),
            ("x:Spine2", Some(1), [0.0, 1.3, 0.0]),
            ("x:Neck", Some(2), [0.0, 1.5, 0.0]),
            ("x:Head", Some(3), [0.0, 1.6, 0.0]),
            ("x:LeftShoulder", Some(2), [0.05, 1.45, 0.0]),
            ("x:RightShoulder", Some(2), [-0.05, 1.45, 0.0]),
            ("x:LeftHand", Some(5), [0.25, 0.8, 0.0]),
            ("x:RightHand", Some(6), [-0.25, 0.8, 0.0]),
            ("x:LeftLeg", Some(0), [0.1, 0.5, 0.0]),
            ("x:RightLeg", Some(0), [-0.1, 0.5, 0.0]),
            ("x:LeftFoot", Some(9), [0.1, 0.08, 0.0]),
            ("x:RightFoot", Some(10), [-0.1, 0.08, 0.0]),
            ("x:HeadTop", Some(4), [0.0, 1.8, 0.0]),
        ];
        list.into_iter().map(|(name, parent, at)| Bone { name: name.into(), parent, rest: Vec3::from(at) }).collect()
    }

    /// Where `bone`'s joint is after `frames` of standing with `around`, and where the head faces.
    fn lived(own: u32, frames: u64, around: &[Vec3]) -> (Vec<Vec<Vec3>>, Vec<f32>) {
        let bones = stick();
        let rig = Rig::of(&bones, Mat4::IDENTITY).unwrap();
        let mut life = Life::new(own);
        (life.stoop, life.chin) = (0.0, 0.0);
        let (mut places, mut faces) = (Vec::new(), Vec::new());
        for frame in 1..=frames {
            let mut moves = vec![Mat4::IDENTITY; bones.len()];
            life.lay(&rig, &mut moves, Mat4::IDENTITY, frame, around, 1.0);
            places.push((0..bones.len()).map(|i| rig.at(&moves, i)).collect());
            let face = moves[4].transform_vector3(Vec3::Z);
            faces.push(face.x.atan2(face.z));
        }
        (places, faces)
    }

    #[test]
    fn one_who_stands_is_never_quite_still_and_their_feet_stay_where_they_are() {
        let ((a, _), (b, _)) = (lived(1, 1800, &[]), lived(2, 1800, &[]));
        for i in [1, 4, 7] {
            let far = a.iter().map(|p| p[i].distance(a[0][i])).fold(0.0, f32::max);
            assert!(far > 0.004, "bone {i} moved {far}");
            assert!(a.windows(2).all(|w| w[0][i].distance(w[1][i]) < 0.02), "bone {i} jumps");
        }
        for i in [11, 12] {
            let far = a.iter().map(|p| p[i].distance(stick()[i].rest)).fold(0.0, f32::max);
            assert!(far < 0.006, "a foot moved {far}");
        }
        // left to themselves they look about
        assert!(lived(1, 3600, &[]).1.iter().any(|y| y.abs() > 0.3));
        // two are not in step
        assert!(a.iter().zip(&b).any(|(a, b)| a[4].distance(b[4]) > 0.01));
    }

    #[test]
    fn the_head_turns_to_what_is_beside_them_and_no_further_than_a_neck_goes() {
        // to their left, a few metres off
        let (_, faces) = lived(3, 3600, &[Vec3::new(4.0, 1.6, 1.0)]);
        let most = faces.iter().copied().fold(0.0, f32::max);
        assert!(most > 0.7 && faces.iter().all(|y| y.abs() < 1.2), "{most}");
        // and with someone against them they do not
        let (_, held) = lived(3, 1200, &[Vec3::new(4.0, 1.6, 1.0), Vec3::new(0.0, 1.6, 0.4)]);
        assert!(held.iter().all(|y| y.abs() < 0.1));
    }
}
