//! A leg of somebody who climbs. The boot stands on its toes on a hold and is as square to the shin as an
//! ankle lets it be; the knee is bent the one way a knee bends, in to the rock and round to its own side
//! as far as the rock and the hip ask for, and the thigh is rolled in the hip for it.

use super::*;
use std::f32::consts::{PI, TAU};

/// The turns of a hip and of an ankle, twisted, to the side and bent, in degrees: what a body off its feet
/// has (`ragdoll.rs`). To the side is outward here.
const HIP: [[f32; 2]; 3] = [[-35.0, 35.0], [-18.0, 48.0], [-18.0, 118.0]];
const ANKLE: [[f32; 2]; 3] = [[-18.0, 18.0], [-14.0, 14.0], [-40.0, 22.0]];
/// How far a foot is drawn up or let down before the heel goes with it instead.
const DRAWN_UP: [f32; 2] = [-24.0, 13.0];
/// And let down for a hold that is out of reach.
const TIPTOE: f32 = -30.0;
/// And how far it is where it is first set on a hold.
const SET: f32 = 5.0;
/// The nearest a sole set on toes comes to standing straight in to the rock, as a cosine.
const TOED: f32 = 0.17;
/// How far round to its own side a knee is by choice, and the furthest either way, in radians.
const ROUND: f32 = 0.52;
const ROUNDS: [f32; 2] = [0.0, 1.83];
/// How far toes are bent up from a boot.
const CURL: f32 = 0.6;
/// The share of its length a leg is stretched to before it gives.
const SOFT: f32 = 0.95;
/// Radians a second a knee is swung round at the most.
const SWUNG: f32 = 4.0;

/// One leg to be bent, all in one frame of the game's: of the world, or of a model that faces -z, its
/// right toward +x, whose legs hang straight down at rest.
#[derive(Clone, Copy, Debug)]
pub struct ClimbLeg {
    /// The right one.
    pub right: bool,
    /// How the hips are turned from how they are at rest, and where the thigh hangs from them.
    pub hips: Quat,
    pub hip: Vec3,
    /// Metres from there to the knee, and on to the ankle.
    pub thigh: f32,
    pub shin: f32,
    /// From the ankle at rest: the joint of the toes, and what of the sole under them stands on a hold.
    pub ball: Vec3,
    pub toes: Vec3,
    /// Straight in to the face, and to the right along it.
    pub into: Vec3,
    pub across: Vec3,
}

/// How it is bent.
#[derive(Clone, Copy, Debug)]
pub struct BentLeg {
    pub knee: Vec3,
    pub ankle: Vec3,
    /// The axis the knee turns about, which is +x at rest: the thigh is rolled to have its knee so.
    pub hinge: Vec3,
    /// How the boot is turned from rest, and how far its toes are bent up from it.
    pub boot: Quat,
    pub curl: f32,
    /// How far round to its own side the knee is, for the next step to go on from.
    pub round: f32,
    /// Radians the hip and the ankle are past what they turn, all told.
    pub past: f32,
}

/// A joint of three turns: how it lies at rest, X along the part and Z what it bends about.
struct Joint {
    lies: Quat,
    turns: [[f32; 2]; 3],
}

fn frame(x: Vec3, toward: Vec3) -> Quat {
    let z = x.cross(toward).normalize_or(Vec3::X);
    Quat::from_mat3(&Mat3::from_cols(x, z.cross(x), z))
}

impl Joint {
    fn new(along: Vec3, toward: Vec3, degrees: [[f32; 2]; 3]) -> Joint {
        Joint { lies: frame(along.normalize_or(Vec3::NEG_Y), toward), turns: degrees.map(|t| t.map(f32::to_radians)) }
    }

    /// The radians it is turned, `on` what it hangs from, as `ragdoll::Build::turned` tells them.
    fn turned(&self, on: Quat) -> [f32; 3] {
        let middle = self.turns.map(|[low, high]| (low + high) * 0.5);
        let seat = self.lies * Quat::from_rotation_z(middle[2]) * Quat::from_rotation_y(middle[1]);
        let off = seat.inverse() * on * self.lies;
        let wrapped = |a: f32| (a + PI).rem_euclid(TAU) - PI;
        let by = [off.x, off.y, off.z].map(|v| wrapped(2.0 * v.atan2(off.w)));
        std::array::from_fn(|k| by[k] + middle[k])
    }

    fn past(&self, turned: [f32; 3]) -> f32 {
        turned.iter().zip(self.turns).map(|(&t, [low, high])| (low - t).max(t - high).max(0.0)).sum()
    }
}

impl ClimbLeg {
    fn side(&self) -> f32 {
        if self.right { 1.0 } else { -1.0 }
    }

    fn joints(&self) -> [Joint; 2] {
        let mut hip = HIP;
        if self.right {
            // (about Y a turn to the left is the one over nothing)
            hip[1] = [-HIP[1][1], -HIP[1][0]];
        }
        [Joint::new(Vec3::NEG_Y, Vec3::NEG_Z, hip), Joint::new(self.ball, Vec3::Y, ANKLE)]
    }

    /// How far its toes are bent on rock that faces `rock`: flat on it, where that is not too far.
    pub fn curl(&self, boot: Quat, rock: Vec3) -> f32 {
        (-(boot * Vec3::NEG_Z).dot(rock)).clamp(0.0, 1.0).asin().min(CURL)
    }

    /// From the ankle to what stands on the hold.
    pub fn stands(&self, boot: Quat, curl: f32) -> Vec3 {
        boot * (self.ball + Quat::from_rotation_x(curl) * (self.toes - self.ball))
    }

    /// The knee and the ankle with the knee so far round.
    fn reach(&self, ankle: Vec3, round: f32) -> (Vec3, Vec3) {
        let along = (ankle - self.hip).normalize_or(Vec3::NEG_Y);
        let into = self.into.reject_from_normalized(along).normalize_or(self.across);
        let aside = into.cross(along);
        let aside = aside * if aside.dot(self.across) < 0.0 { -self.side() } else { self.side() };
        // (short of all it is long it comes to an end softly, or a knee that begins to bend would flick)
        let (off, soft) = (self.hip.distance(ankle), (self.thigh + self.shin) * SOFT);
        let left = self.thigh + self.shin - 0.004 - soft;
        let far = if off > soft { soft + left * (1.0 - ((soft - off) / left).exp()) } else { off };
        let far = far.max((self.thigh - self.shin).abs() + 0.01);
        let near = (self.thigh * self.thigh - self.shin * self.shin + far * far) / (2.0 * far);
        let pole = into * round.cos() + aside * round.sin();
        (self.hip + along * near + pole * (self.thigh * self.thigh - near * near).max(0.0).sqrt(), self.hip + along * far)
    }

    /// The axis of a knee there, and how the thigh and the shin are turned from rest with it.
    pub fn turns(&self, knee: Vec3, ankle: Vec3) -> (Vec3, [Quat; 2]) {
        let (thigh, shin) = ((knee - self.hip).normalize_or(Vec3::NEG_Y), (ankle - knee).normalize_or(Vec3::NEG_Y));
        let hinge = shin.cross(thigh).normalize_or(self.across);
        (hinge, [thigh, shin].map(|down| Quat::from_mat3(&Mat3::from_cols(hinge, -down, hinge.cross(-down)))))
    }

    /// How a boot is set on a hold at `on`, where the rock faces `rock`, for a leg that hangs as this one will
    /// when it is there: on its toes, square to the shin, its toes the way the knee goes; and down on its
    /// sole where the hold has room to stand on. `inside` is how much of a knee and an ankle so placed is in
    /// the rock, in metres.
    pub fn set(&self, on: Vec3, rock: Vec3, inside: impl Fn(Vec3, Vec3) -> f32) -> Quat {
        let joints = self.joints();
        let tried = (0..11).map(|k| {
            let round = k as f32 * 0.17;
            let mut ankle = on - self.into * 0.12;
            let mut boot = Quat::IDENTITY;
            for _ in 0..4 {
                let (knee, end) = self.reach(ankle, round);
                let (hinge, [_, shin]) = self.turns(knee, end);
                let mut sole = Quat::from_axis_angle(hinge, SET.to_radians()) * (shin * Vec3::Y);
                if sole.dot(-self.into) < TOED {
                    let flat = sole.reject_from_normalized(self.into).normalize_or(Vec3::Y);
                    sole = flat * (1.0 - TOED * TOED).sqrt() - self.into * TOED;
                }
                let off = sole.angle_between(rock);
                if off < 0.8 {
                    sole = Quat::IDENTITY.slerp(Quat::from_rotation_arc(sole, rock), (0.22 / off.max(1e-3)).min(1.0)) * sole;
                }
                let across = hinge.reject_from_normalized(sole).normalize_or(self.across);
                boot = Quat::from_mat3(&Mat3::from_cols(across, sole, across.cross(sole)));
                ankle = on - self.stands(boot, self.curl(boot, rock));
            }
            (self.cost(&joints, ankle, boot, round, None, &inside).0, boot)
        });
        tried.min_by(|a, b| a.0.total_cmp(&b.0)).map_or(Quat::IDENTITY, |t| t.1)
    }

    fn cost(&self, [hip, foot]: &[Joint; 2], ankle: Vec3, boot: Quat, round: f32, was: Option<f32>, inside: &impl Fn(Vec3, Vec3) -> f32) -> (f32, f32) {
        let (knee, end) = self.reach(ankle, round);
        let (_, [thigh, shin]) = self.turns(knee, end);
        let past = hip.past(hip.turned(self.hips.inverse() * thigh)) + foot.past(foot.turned(shin.inverse() * boot));
        let swung = was.map_or(0.0, |was| (round - was).abs());
        // (and out from under the hip)
        let inward = (0.03 - (knee - self.hip).dot(self.across) * self.side()).max(0.0);
        (past * 2.4 + (inside(knee, end) + inward) * 8.0 + end.distance(ankle) * 9.0 + (round - ROUND).abs() * 0.05 + swung * 0.15, past)
    }

    /// The boot of a knee so far round, its heel lifted from `boot` as far as the ankle and the length of the
    /// leg ask for; and where the ankle is then.
    fn lifted(&self, foot: &Joint, on: Vec3, rock: Vec3, boot: Quat, round: f32) -> (Quat, f32, Vec3) {
        let axis = boot * Vec3::X;
        let mut now = boot;
        for _ in 0..5 {
            let ankle = on - self.stands(now, self.curl(now, rock));
            let (knee, end) = self.reach(ankle, round);
            let shin = self.turns(knee, end).1[1];
            let [twist, aside, bent] = foot.turned(shin.inverse() * now);
            let [low, high] = DRAWN_UP.map(f32::to_radians);
            // (on tiptoe for a hold that is far)
            let by = bent - (bent.clamp(low, high) - end.distance(ankle) * 5.0).max(TIPTOE.to_radians());
            // and no more on its edge, or turned out, than an ankle goes
            let over = foot.past([twist, aside, 0.0]);
            if by.abs() < 0.004 && over < 0.004 {
                break;
            }
            now = Quat::from_axis_angle(axis, -by) * now;
            let (is, level) = (now * Vec3::X, shin * Vec3::X);
            now = Quat::IDENTITY.slerp(Quat::from_rotation_arc(is, level), (over / is.angle_between(level).max(0.01)).min(1.0)) * now;
        }
        let curl = self.curl(now, rock);
        (now, curl, on - self.stands(now, curl))
    }

    /// The leg with its toes `on` a place, over rock that faces `rock`, the boot turned as `set` had it or on
    /// the way there. `was` is how far round the knee was a step ago.
    pub fn bend(&self, on: Vec3, rock: Vec3, boot: Quat, was: Option<f32>, inside: impl Fn(Vec3, Vec3) -> f32) -> BentLeg {
        let joints = self.joints();
        // all the way round, for where a ledge is in the way of a little; and finely about where it is
        let about = (-3..=3).map(|k| was.unwrap_or(ROUND) + k as f32 * 0.07);
        let tried = (0..=9).map(|k| k as f32 * 0.2).chain(about).filter(|r| (ROUNDS[0]..=ROUNDS[1]).contains(r));
        let tried = tried.map(|round| {
            let (turned, _, ankle) = self.lifted(&joints[1], on, rock, boot, round);
            (self.cost(&joints, ankle, turned, round, was, &inside).0, round)
        });
        let best = tried.min_by(|a, b| a.0.total_cmp(&b.0)).map_or(ROUND, |t| t.1);
        let round = was.map_or(best, |was| was + ((best - was) * 0.2).clamp(-SWUNG * DT, SWUNG * DT));
        let (boot, curl, ankle) = self.lifted(&joints[1], on, rock, boot, round);
        let past = self.cost(&joints, ankle, boot, round, None, &|_, _| 0.0).1;
        let (knee, ankle) = self.reach(ankle, round);
        BentLeg { knee, ankle, hinge: self.turns(knee, ankle).0, boot, curl, round, past }
    }
}
