//! Closing a hand round what it holds: each finger's joints are turned until its sides come against
//! the thing and no further, round a rod that lies across the palm (a haft, a cup) or round a ball; or
//! until it lies along whatever is before the palm (`lie_along`, for lay.rs).

use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
use std::f32::consts::TAU;

use rapier3d::glamx::{Mat4, Quat, Vec3};

use crate::Skin;
use crate::hands::HandBones;

/// The angles of one hand's joints, in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HandPose {
    /// Each finger's knuckle, middle and end joint, index first: bent towards the palm from
    /// straight.
    pub bend: [[f32; 3]; 4],
    /// The thumb: turned across the palm and out from it, from where the model has it, and its
    /// middle and end joints bent from straight.
    pub thumb: [f32; 4],
    /// How far the thumb is rolled about itself at its root, to face the fingers.
    pub roll: f32,
    /// How far the fingers are brought together, from 0, as the model has them spread, to side by side
    /// at 1; a little over that and their tips touch.
    pub together: f32,
}

impl HandPose {
    pub const FLAT: HandPose = HandPose { bend: [[0.0; 3]; 4], thumb: [0.0; 4], roll: 0.0, together: 0.0 };
    /// Open and flat, the fingers side by side and the thumb along them: to slap, to salute, to wave.
    pub const PALM: HandPose =
        HandPose { bend: [[4.0, 6.0, 4.0]; 4], thumb: [18.0, 0.0, 5.0, 5.0], roll: 0.0, together: 1.25 };
    /// As a hand hangs.
    pub const EASY: HandPose = HandPose {
        bend: [[12.0, 20.0, 12.0], [16.0, 26.0, 16.0], [20.0, 30.0, 18.0], [24.0, 34.0, 20.0]],
        thumb: [5.0, 5.0, 10.0, 10.0],
        roll: 0.0,
        together: 0.0,
    };
}

/// What has been measured of the hands and worked out for them: forgotten when the skin changes.
#[derive(Default)]
pub(crate) struct Grips {
    shapes: [OnceCell<Option<Shape>>; 2],
    closed: RefCell<BTreeMap<Asked, HandPose>>,
    fists: [OnceCell<HandPose>; 2],
}

/// A hand, what it was to close round and how it was before, each rounded.
type Asked = (usize, [i32; 4], [i32; 3], [u32; 18]);

/// What closing a hand needs to know of it, as the model stands. Places are from the wrist.
struct Shape {
    /// Unit: from the wrist to the knuckles, from the index finger to the little one, and out of
    /// the palm.
    along: Vec3,
    across: Vec3,
    palm: Vec3,
    /// Each finger's four joints, thumb first.
    joints: [[Vec3; 4]; 5],
    /// How far each bone of a finger is from its skin on the palm's side.
    thick: [[f32; 3]; 5],
    /// What each finger's joints turn about (the thumb's, its middle and end), and how much each is
    /// bent as the model stands, in radians.
    hinge: [Vec3; 5],
    bent: [[f32; 3]; 5],
    /// How far about the palm's way each finger is turned from the middle one, in radians: they fan out.
    fan: [f32; 5],
    /// What the thumb turns about to come across the palm and out from it.
    turns: [Vec3; 2],
    /// The palm's skin.
    flesh: Vec<Vec3>,
    /// Points of each finger's skin, thumb first.
    dots: [Vec<Dot>; 5],
    /// The same, one to every few millimetres.
    few: [Vec<Dot>; 5],
}

/// A vertex of a finger's skin.
#[derive(Clone, Copy)]
struct Dot {
    at: Vec3,
    /// How much of its pull is not the finger's, then each of the finger's three bones'.
    weights: [f32; 4],
    /// Which of the three pulls it most.
    bone: usize,
    /// Whether it is on the side that closes on things.
    face: bool,
}

impl Shape {
    /// The joints of finger `f` (1 to 4) bent this much from straight, its tip, and how each bone
    /// is turned from rest.
    fn finger(&self, f: usize, angle: [f32; 3]) -> ([Vec3; 4], [Quat; 3]) {
        let mut turn = Quat::IDENTITY;
        let turns = std::array::from_fn(|k| {
            turn *= Quat::from_axis_angle(self.hinge[f], angle[k] - self.bent[f][k]);
            turn
        });
        (self.chain(f, turns), turns)
    }

    /// The same for the thumb, as `HandPose::thumb` and `roll` have it.
    fn thumb(&self, angle: [f32; 4], roll: f32) -> ([Vec3; 4], [Quat; 3]) {
        let mut turn = Quat::IDENTITY;
        let turns = std::array::from_fn(|k| {
            turn *= self.thumb_turn(k, angle, roll);
            turn
        });
        (self.chain(0, turns), turns)
    }

    /// Where the joints of a finger so turned are.
    fn chain(&self, f: usize, turns: [Quat; 3]) -> [Vec3; 4] {
        let joints = self.joints[f];
        let mut out = [joints[0]; 4];
        for k in 0..3 {
            out[k + 1] = out[k] + turns[k] * (joints[k + 1] - joints[k]);
        }
        out
    }

    /// Where a dot of finger `f` so turned is.
    fn turned(&self, f: usize, dot: &Dot, at: &[Vec3; 4], turns: &[Quat; 3]) -> Vec3 {
        (0..3).fold(dot.at * dot.weights[0], |p, k| p + (at[k] + turns[k] * (dot.at - self.joints[f][k])) * dot.weights[k + 1])
    }

    /// Whether the skin that closes on things is off `thing` along bone `k` of finger `f` so turned, and
    /// along those after it.
    fn clears(&self, f: usize, k: usize, thing: &impl Near, (at, turns): ([Vec3; 4], [Quat; 3])) -> bool {
        // (every other dot, a few millimetres apart, is enough of what is soft)
        self.dots[f].iter().filter(|d| d.face && d.bone >= k).step_by(2).all(|d| thing.gap(self.turned(f, d, &at, &turns)) > 0.0005)
    }

    /// How near the skin that closes on things comes to `thing`, or to the bones `also` with that
    /// much flesh, along each bone of finger `f` so turned; and how near any of its skin comes to
    /// `thing`, below zero being in it.
    fn gaps(&self, f: usize, thing: &impl Near, so: ([Vec3; 4], [Quat; 3]), also: &[(Vec3, Vec3, f32)]) -> ([f32; 3], f32) {
        self.gaps_of(&self.dots[f], f, thing, so, also)
    }

    /// The same of some of its points.
    fn gaps_of(&self, dots: &[Dot], f: usize, thing: &impl Near, (at, turns): ([Vec3; 4], [Quat; 3]), also: &[(Vec3, Vec3, f32)]) -> ([f32; 3], f32) {
        let (mut near, mut deepest) = ([0.05f32; 3], 0.05f32);
        for dot in dots {
            let p = self.turned(f, dot, &at, &turns);
            let gap = thing.gap(p);
            deepest = deepest.min(gap);
            if dot.face {
                let also = also.iter().map(|&(a, b, thick)| from_segment(p, a, b) - thick);
                near[dot.bone] = near[dot.bone].min(also.fold(gap, f32::min));
            }
        }
        (near, deepest)
    }

    fn thumb_turn(&self, k: usize, [across, out, middle, end]: [f32; 4], roll: f32) -> Quat {
        match k {
            0 => {
                let long = (self.joints[0][3] - self.joints[0][0]).normalize_or(self.along);
                // (rolled the same way about on either hand)
                let about = if self.across.cross(self.palm).dot(self.along) > 0.0 { long } else { -long };
                Quat::from_axis_angle(self.turns[0], across) * Quat::from_axis_angle(self.turns[1], out) * Quat::from_axis_angle(about, roll)
            }
            1 => Quat::from_axis_angle(self.hinge[0], middle - self.bent[0][1]),
            _ => Quat::from_axis_angle(self.hinge[0], end - self.bent[0][2]),
        }
    }

    /// The middle of the four knuckles.
    fn knuckles(&self) -> Vec3 {
        (1..5).map(|f| self.joints[f][0]).sum::<Vec3>() / 4.0
    }

    /// Whether a ball `thick` about `p` is in the flesh of the palm.
    fn in_palm(&self, p: Vec3, thick: f32, deep: f32) -> bool {
        let knuckles = self.knuckles();
        let half = (self.joints[4][0] - self.joints[1][0]).dot(self.across).abs() * 0.5;
        let [x, y, z] = [self.along, self.across, self.palm].map(|way| p.dot(way));
        let beside = y - knuckles.dot(self.across);
        x > 0.0 && x < knuckles.dot(self.along) && beside > -half * 0.6 && beside < half && z < deep + thick - 0.004 && z > -0.02
    }
}

/// A thing to close round: a rod through `at` lying `along`, or a ball there with `along` nothing.
struct Thing {
    at: Vec3,
    along: Vec3,
    radius: f32,
}

/// What a hand comes against.
trait Near {
    /// How far `p`, from the wrist as the model stands, is from its surface, below zero being in it.
    fn gap(&self, p: Vec3) -> f32;
}

/// What stands before a palm, as heights over it: over a grid along the hand and across it, how far out
/// of the palm the surface is there, and how squarely it faces the palm.
pub(crate) struct Field {
    axes: [Vec3; 3],
    heights: [[(f32, f32); Field::WIDE]; Field::LONG],
}

impl Field {
    const LONG: usize = 11;
    const WIDE: usize = 8;
    const STEP: f32 = 0.024;
    /// Where the grid begins, along the hand and across it, from the wrist.
    const FROM: [f32; 2] = [-0.03, -0.084];
    /// As far as there is taken to be something where nothing was felt, over an edge as far as beside it.
    const NONE: f32 = 0.09;

    /// `axes` are the way along the hand, across it and out of its palm; `out` says how far a place is
    /// out of the surface and which way that faces.
    pub(crate) fn of(axes: [Vec3; 3], out: impl Fn(Vec3) -> Option<(f32, Vec3)>) -> Field {
        let mut heights = [[(Field::NONE, 1.0); Field::WIDE]; Field::LONG];
        for (i, row) in heights.iter_mut().enumerate() {
            let mut z = 0.0;
            for (k, height) in row.iter_mut().enumerate() {
                let foot = axes[0] * (Field::FROM[0] + i as f32 * Field::STEP) + axes[1] * (Field::FROM[1] + k as f32 * Field::STEP);
                for _ in 0..3 {
                    let Some((off, way)) = out(foot + axes[2] * z) else { break };
                    let square = -way.dot(axes[2]);
                    if square < 0.25 {
                        z = 0.0;
                        *height = (Field::NONE, 1.0);
                        break;
                    }
                    z = (z + off / square).clamp(-0.12, Field::NONE);
                    *height = (z, square);
                }
            }
        }
        Field { axes, heights }
    }
}

impl Near for Field {
    fn gap(&self, p: Vec3) -> f32 {
        let place = |k: usize, count: usize| {
            let at = ((p.dot(self.axes[k]) - Field::FROM[k]) / Field::STEP).clamp(0.0, count as f32 - 1.001);
            (at as usize, at.fract())
        };
        let ((i, u), (k, v)) = (place(0, Field::LONG), place(1, Field::WIDE));
        let mix = |of: fn(&(f32, f32)) -> f32| {
            let h = |i: usize, k: usize| of(&self.heights[i][k]);
            (h(i, k) * (1.0 - v) + h(i, k + 1) * v) * (1.0 - u) + (h(i + 1, k) * (1.0 - v) + h(i + 1, k + 1) * v) * u
        };
        (mix(|h| h.0) - p.dot(self.axes[2])) * mix(|h| h.1)
    }
}

impl Near for Thing {
    fn gap(&self, p: Vec3) -> f32 {
        let from = p - self.at;
        (from - self.along * from.dot(self.along)).length() - self.radius
    }
}

fn from_segment(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let way = b - a;
    let t = ((p - a).dot(way) / way.length_squared().max(1e-12)).clamp(0.0, 1.0);
    p.distance(a + way * t)
}

/// The angles, each between a low and a high of degrees, that `cost` likes best: tried a step apart,
/// then a quarter of a step apart as far as half a step about the best. `cost` is told the
/// least so far, and need not go into what cannot be under it. Returned in degrees; none if it allows none.
fn best<const N: usize>(ranges: [(f32, f32, f32); N], cost: impl Fn([f32; N], f32) -> Option<f32>) -> Option<[f32; N]> {
    let search = |ranges: [(f32, f32, f32); N]| {
        let counts = ranges.map(|(low, high, step)| ((high - low) / step).round() as usize + 1);
        let mut found: Option<(f32, [f32; N])> = None;
        let all = counts.iter().product::<usize>();
        // (by leaps, which come upon a good one early; a prime no count has in it, so to each once)
        for n in 0..all {
            let mut n = n * 7919 % all;
            let angles: [f32; N] = std::array::from_fn(|i| {
                let k = n % counts[i];
                n /= counts[i];
                ranges[i].0 + ranges[i].2 * k as f32
            });
            if let Some(c) = cost(angles, found.map_or(f32::MAX, |f| f.0))
                && found.is_none_or(|(least, _)| c < least)
            {
                found = Some((c, angles));
            }
        }
        found.map(|f| f.1)
    };
    let rough = search(ranges)?;
    search(std::array::from_fn(|i| {
        let (low, high, step) = ranges[i];
        ((rough[i] - step * 0.5).max(low), (rough[i] + step * 0.5).min(high), step / 4.0)
    }))
}

impl Skin {
    fn shape(&self, side: usize) -> Option<&Shape> {
        self.grips.shapes[side].get_or_init(|| self.measure(side)).as_ref()
    }

    fn measure(&self, side: usize) -> Option<Shape> {
        let HandBones { hand, fingers: chains, along, across, palm, .. } = self.hand_bones(side)?;
        let wrist = self.bones[hand].rest;
        let joints = chains.map(|c| c.map(|b| self.bones[b].rest - wrist));
        let at = |i: usize| Vec3::from_array(self.rest[i].pos) - wrist;
        // (of a whole body, the few vertices that are looked at over and over)
        let ours: Vec<usize> = (0..self.rest.len()).filter(|&i| self.pulls[i].0.iter().any(|&b| b == hand || chains.iter().flatten().any(|&c| c == b))).collect();
        let pulled = |i: usize, bone: usize| (0..4).filter(|&k| self.pulls[i].0[k] == bone).map(|k| self.pulls[i].1[k]).sum::<f32>();
        let thick = std::array::from_fn(|f| {
            std::array::from_fn(|k| {
                let (a, b) = (joints[f][k], joints[f][k + 1]);
                let (way, long) = ((b - a).normalize_or(along), a.distance(b));
                // the thumb's pad faces across the palm as much as out of it
                let face = if f == 0 { (palm + across).normalize() } else { palm };
                let mut out: Vec<f32> = ours.iter().copied()
                    .filter(|&i| pulled(i, chains[f][k]) >= 0.5)
                    .filter_map(|i| {
                        let from = at(i) - a;
                        let t = from.dot(way);
                        let off = from - way * t;
                        (t > 0.1 * long && t < 0.9 * long && off.dot(face) > 0.5 * off.length()).then(|| off.length())
                    })
                    .collect();
                out.sort_by(f32::total_cmp);
                out.get(out.len() * 4 / 5).copied().unwrap_or(0.009)
            })
        });
        // the angle from one way to another about `about`
        let angle = |about: Vec3, from: Vec3, to: Vec3| {
            let [a, b] = [from, to].map(|v| v - about * v.dot(about));
            a.cross(b).dot(about).atan2(a.dot(b))
        };
        let reach = joints[0][3] - joints[0][0];
        let hinge: [Vec3; 5] = std::array::from_fn(|f| match f {
            0 => reach.cross(across + palm).normalize_or(along),
            _ => (joints[f][3] - joints[f][0]).cross(palm).normalize_or(across),
        });
        let bent = std::array::from_fn(|f| {
            let j = joints[f];
            let bones = [j[1] - j[0], j[2] - j[1], j[3] - j[2]];
            let knuckle = if f == 0 { 0.0 } else { angle(hinge[f], j[0], bones[0]).clamp(-0.35, 0.35) };
            [knuckle, angle(hinge[f], bones[0], bones[1]), angle(hinge[f], bones[1], bones[2])]
        });
        let fan = std::array::from_fn(|f| match f {
            0 => 0.0,
            _ => angle(palm, joints[2][3] - joints[2][0], joints[f][3] - joints[f][0]),
        });
        let turns = [reach.cross(across).normalize_or(palm), reach.cross(palm).normalize_or(across)];
        let flesh = ours.iter().copied().filter(|&i| pulled(i, hand) >= 0.5).map(at).collect();
        let dots = std::array::from_fn(|f| {
            let face = if f == 0 { (palm + across).normalize() } else { palm };
            // all that faces what is held, and of the rest the farthest out by bone, by fifth of its
            // length and by eighth of the way round
            let mut found: BTreeMap<(usize, usize, usize), (f32, Dot)> = BTreeMap::new();
            let mut facing = Vec::new();
            for &i in &ours {
                let [a, b, c, tip] = chains[f].map(|bone| pulled(i, bone));
                let own = [a, b, c + tip];
                let total: f32 = own.iter().sum();
                if total < 0.2 {
                    continue;
                }
                let bone = (0..3).max_by(|&a, &b| own[a].total_cmp(&own[b])).unwrap_or(0);
                let (from, to) = (joints[f][bone], joints[f][bone + 1]);
                let way = (to - from).normalize_or(along);
                let t = (at(i) - from).dot(way) / from.distance(to).max(1e-6);
                let off = (at(i) - from) - way * (at(i) - from).dot(way);
                let side = off.normalize_or_zero();
                let round = side.dot(way.cross(face)).atan2(side.dot(face)) / TAU * 8.0 + 8.5;
                let slot = (bone, ((t.clamp(0.0, 1.0) * 5.0) as usize).min(4), round as usize % 8);
                // the root of the first bone is the palm's own
                let faces = side.dot(face) > 0.5 && (bone > 0 || t > 0.3);
                let dot = Dot { at: at(i), weights: [1.0 - total, own[0], own[1], own[2]], bone, face: faces };
                if side.dot(face) > 0.0 {
                    facing.push(dot);
                    continue;
                }
                let kept = found.entry(slot).or_insert((off.length(), dot));
                if off.length() > kept.0 {
                    *kept = (off.length(), dot);
                }
            }
            facing.extend(found.into_values().map(|(_, dot)| dot));
            facing
        });
        let few = std::array::from_fn(|f| {
            let mut seen = std::collections::HashSet::new();
            let all: &[Vec<Dot>; 5] = &dots;
            all[f].iter().filter(|d| seen.insert((d.at / 0.009).to_array().map(|x| x.floor() as i32))).copied().collect()
        });
        Some(Shape { along, across, palm, joints, thick, hinge, bent, fan, turns, flesh, dots, few })
    }

    /// Where the middle of a thing `radius` thick lies when this hand holds it across its palm,
    /// from the wrist as the model stands: against the flesh, just short of the knuckles. 0 is the
    /// left hand and 1 the right; none unless its bones are named as Mixamo names them.
    pub fn grip_at(&self, side: usize, radius: f32) -> Option<Vec3> {
        let shape = self.shape(side)?;
        let knuckles = shape.knuckles();
        let (knuckle, y) = (knuckles.dot(shape.along), knuckles.dot(shape.across));
        let x = (knuckle - 0.008 - radius * 0.35).max(knuckle * 0.5);
        let under = shape.flesh.iter().filter(|p| (p.dot(shape.along) - x).abs() < 0.012 && (p.dot(shape.across) - y).abs() < 0.03);
        // the middle depth of the palm's skin there: its deepest is the ball of the thumb, which gives
        let mut deep: Vec<f32> = under.map(|p| p.dot(shape.palm)).filter(|&d| d > 0.0).collect();
        deep.sort_by(f32::total_cmp);
        let deep = deep.get(deep.len() / 2).copied().unwrap_or(0.01);
        Some(shape.along * x + shape.across * y + shape.palm * (deep + radius - 0.002))
    }

    /// The pose of a hand closed on a thing `radius` thick: a rod through `at` lying `along`, or a
    /// ball there with no `along`, both from the wrist as the model stands. A finger that cannot
    /// reach it keeps the shape it has in `from`.
    pub fn close_hand(&self, side: usize, from: &HandPose, at: Vec3, along: Option<Vec3>, radius: f32) -> HandPose {
        let Some(shape) = self.shape(side) else { return *from };
        // rounded to 2 mm, and the radius up to the next 2: a thing that grows or shrinks in the hand
        // is worked out a few times only, and no finger is brought into it by the rounding
        let rounded = |v: f32| (v * 500.0).round() as i32;
        let along = along.map_or(Vec3::ZERO, Vec3::normalize_or_zero);
        let mut bits = [0; 18];
        for (bit, angle) in bits.iter_mut().zip(from.bend.as_flattened().iter().chain(&from.thumb).chain([&from.roll, &from.together])) {
            *bit = angle.to_bits();
        }
        let [x, y, z] = at.to_array().map(rounded);
        let asked = (side, [x, y, z, (radius * 500.0 - 0.01).ceil() as i32], along.to_array().map(|v| (v * 100.0).round() as i32), bits);
        if let Some(&pose) = self.grips.closed.borrow().get(&asked) {
            return pose;
        }
        let radius = asked.1[3] as f32 / 500.0;
        let thing = Thing { at: Vec3::new(x as f32, y as f32, z as f32) / 500.0, along, radius };
        let mut pose = *from;
        // a finger closes from its root out: each joint in turn until it, or what is past it, is
        // pressed a millimetre into the thing. One sinew bends the middle joint and the end one, so the
        // end goes half as far while the middle bends, and then as far as it can. The knuckle stops
        // short of all it could do where that leaves the finger round the thing in one even curve: bent
        // to its utmost it leaves nothing to the middle joint, and the finger is a square hook
        for f in 1..5 {
            const MOST: [f32; 3] = [90.0, 110.0, 80.0];
            let near = |a: [f32; 3]| shape.gaps(f, &thing, shape.finger(f, a.map(f32::to_radians)), &[]).0;
            // (all that can stop a joint is the skin that closes on things, from it on)
            let stops = |k: usize, a: [f32; 3]| {
                let (at, turns) = shape.finger(f, a.map(f32::to_radians));
                shape.dots[f].iter().any(|d| d.face && d.bone >= k && thing.gap(shape.turned(f, d, &at, &turns)) < -0.001)
            };
            let closed = |first: f32, most: [f32; 3], follows: bool| {
                let mut a = [first, 0.0, 0.0];
                for k in 0..3 {
                    while a[k] < most[k] {
                        let mut next = a;
                        next[k] += 2.0;
                        if k == 1 {
                            next[2] = if follows { next[1] * 0.5 } else { -10.0 };
                        }
                        if stops(k, next) {
                            break;
                        }
                        a = next;
                    }
                }
                a
            };
            // skin off the thing, as metres, the more so where it is seen to be, and how far from an even curve
            let cost = |a: [f32; 3]| {
                let off: f32 = near(a).iter().map(|gap| (gap - 0.001).max(0.0) + 5.0 * (gap - 0.002).max(0.0)).sum();
                off + 3e-5 * ((a[1] - a[0]).abs() + (a[2] - a[1] * 0.6).abs())
            };
            let full = closed(-10.0, MOST, true);
            // the end lies back instead where, following, it would come against the thing first and
            // hold the middle off it
            let ways = (0..16).map(|n| {
                // (it has been that far already)
                let knuckle = full[0] - 6.0 * (n / 2) as f32;
                closed(knuckle.max(-10.0), [knuckle, MOST[1], MOST[2]], n % 2 == 0)
            });
            let a = ways.fold((cost(full), full), |best, a| if cost(a) < best.0 { (cost(a), a) } else { best }).1;
            if near(a).into_iter().fold(f32::MAX, f32::min) < 0.012 {
                pose.bend[f - 1] = a;
            }
        }
        // the thumb after the fingers, which it must not go into
        let fingers = [1, 2].map(|f| (shape.finger(f, pose.bend[f - 1].map(f32::to_radians)).0, shape.thick[f]));
        // and may rest on, over what is held
        let backs: Vec<(Vec3, Vec3, f32)> = fingers.iter().flat_map(|&(at, thick)| (0..2).map(move |k| (at[k], at[k + 1], thick[k]))).collect();
        let knuckle = shape.knuckles().dot(shape.along);
        let under = shape.flesh.iter().filter(|p| (p.dot(shape.along) - knuckle * 0.7).abs() < 0.012);
        let deep = under.map(|p| p.dot(shape.palm)).fold(0.01, f32::max);
        let thick = shape.thick[0];
        let end: Vec<Dot> = shape.dots[0].iter().filter(|d| d.face && d.bone == 2).copied().collect();
        // what going into it by more than 2 mm costs
        let into = |deepest: f32| 20.0 * (-0.002 - deepest).max(0.0);
        // wide open round a thick thing, over the fingers round a thin one, and farther over round a
        // handle. A thumb does not reach so far round anything thicker
        let handle = along != Vec3::ZERO && radius < 0.025;
        let [turn, lift] = if handle { [(-45.0, 60.0), (-45.0, 75.0)] } else { [(-30.0, 60.0), (-40.0, 50.0)] };
        let found = best([(turn.0, turn.1, 10.0), (lift.0, lift.1, 10.0), (0.0, 60.0, 10.0), (-10.0, 80.0, 10.0)], |a, least| {
            let odd = 5e-5 * ((a[0] - 30.0).abs() + (a[1] - 25.0).abs()) + 1e-5 * ((a[2] - 25.0).abs() + (a[3] - 25.0).abs());
            if odd >= least {
                return None;
            }
            let (p, turns) = shape.thumb(a.map(f32::to_radians), from.roll.to_radians());
            // round a handle it comes over from the other side: its end past the middle of the rod,
            // seen from the palm, not under it beside the first finger
            let past = |j: Vec3| (j - thing.at).dot(shape.palm);
            if handle && (past(p[3]) < radius * 0.5 + 0.001 || past(p[2]) < 0.0) {
                return None;
            }
            let own = [(p[1].lerp(p[2], 0.5), thick[1]), (p[2], thick[1]), (p[2].lerp(p[3], 0.5), thick[2]), (p[3], thick[2])];
            let crosses = own.iter().any(|&(at, mine)| {
                fingers.iter().any(|(f, theirs)| (1..3).any(|k| from_segment(at, f[k], f[k + 1]) < mine + theirs[k] - 0.003))
            });
            if crosses || own[1..].iter().any(|&(at, mine)| shape.in_palm(at, mine, deep)) {
                return None;
            }
            // (most are ruled out by its end alone)
            let (near, deepest) = shape.gaps_of(&end, 0, &thing, (p, turns), &backs);
            if 2.0 * near[2].max(0.0) + into(deepest) + odd >= least {
                return None;
            }
            let (near, deepest) = shape.gaps(0, &thing, (p, turns), &backs);
            Some(2.0 * near[2].max(0.0) + near[1].max(0.0) + into(deepest) + odd)
        });
        if let Some(found) = found {
            pose.thumb = found;
        }
        self.grips.closed.borrow_mut().insert(asked, pose);
        pose
    }

    /// How far the flat of a palm is from what is before it, less than nothing being in it.
    pub(crate) fn palm_gap(&self, side: usize, field: &Field) -> Option<f32> {
        let shape = self.shape(side)?;
        let knuckle = shape.knuckles().dot(shape.along);
        let faces = shape.flesh.iter().filter(|p| p.dot(shape.palm) > 0.0 && (0.0..knuckle).contains(&p.dot(shape.along)));
        let mut gaps: Vec<f32> = faces.map(|&p| field.gap(p)).collect();
        gaps.sort_by(f32::total_cmp);
        // (the ball of the thumb gives a little)
        gaps.get(gaps.len() / 25).copied()
    }

    /// The pose of a hand whose palm is on something: each finger and the thumb bent, from lying back a
    /// little, until they come to lie along it, and no further than a hand at rest where it falls away.
    pub(crate) fn lie_along(&self, side: usize, field: &Field, from: &HandPose) -> HandPose {
        let Some(shape) = self.shape(side) else { return *from };
        const STEP: f32 = 9.0;
        // the furthest of a joint's angles that leaves it off the surface: by steps, then between two
        let furthest = |low: f32, high: f32, clear: &dyn Fn(f32) -> bool| {
            let (mut at, mut next) = (low, low + STEP);
            while next < high && clear(next) {
                (at, next) = (next, next + STEP);
            }
            let (mut end, mut low) = (next.min(high), at);
            if clear(end) {
                return end;
            }
            for _ in 0..5 {
                let middle = (low + end) * 0.5;
                if clear(middle) { low = middle } else { end = middle }
            }
            low
        };
        let mut pose = *from;
        for f in 1..5 {
            const MOST: [f32; 3] = [40.0, 45.0, 30.0];
            let mut a = [-18.0, 0.0, 0.0];
            for k in 0..3 {
                let clear = |angle: f32| {
                    let mut next = a;
                    next[k] = angle;
                    shape.clears(f, k, field, shape.finger(f, next.map(f32::to_radians)))
                };
                a[k] = furthest(a[k], MOST[k], &clear);
            }
            pose.bend[f - 1] = a;
        }
        let clear = |angle: f32| shape.gaps(0, field, shape.thumb([0.0, angle, 8.0, 8.0].map(f32::to_radians), 0.0), &[]).1 > 0.0;
        pose.thumb = [0.0, furthest(-30.0, 25.0, &clear), 8.0, 8.0];
        pose
    }

    /// A closed fist, to hit with: the fingers rolled up into the palm and the thumb across the first two.
    pub fn fist(&self, side: usize) -> HandPose {
        *self.grips.fists[side].get_or_init(|| {
            let bend = [[80.0, 100.0, 60.0], [83.0, 100.0, 60.0], [86.0, 100.0, 60.0], [89.0, 98.0, 60.0]];
            let mut pose = HandPose { bend, thumb: [20.0, 0.0, 30.0, 40.0], roll: 0.0, together: 0.0 };
            let Some(shape) = self.shape(side) else { return pose };
            let fingers = [1, 2].map(|f| (shape.finger(f, bend[f - 1].map(f32::to_radians)).0, shape.thick[f]));
            let thick = shape.thick[0];
            // on the outside of their middle bones
            let over = fingers.map(|(at, by)| at[1].lerp(at[2], 0.6) + shape.palm * (by[1] + thick[2]));
            let found = best([(-40.0, 80.0, 20.0), (-20.0, 80.0, 20.0), (0.0, 60.0, 20.0), (0.0, 80.0, 20.0), (-80.0, 80.0, 20.0)], |[across, out, middle, end, roll], _| {
                let p = shape.thumb([across, out, middle, end].map(f32::to_radians), roll.to_radians()).0;
                let own = [(p[1].lerp(p[2], 0.5), thick[1]), (p[2], thick[1]), (p[2].lerp(p[3], 0.5), thick[2]), (p[3], thick[2])];
                let into = own.iter().any(|&(at, mine)| {
                    fingers.iter().any(|(f, theirs)| (0..3).any(|k| from_segment(at, f[k], f[k + 1]) < mine + theirs[k] - 0.004))
                });
                (!into).then(|| p[2].distance(over[0]) + 1.5 * p[3].distance(over[1]) + 1e-5 * (middle + end + roll.abs()))
            });
            if let Some([thumb @ .., roll]) = found {
                (pose.thumb, pose.roll) = (thumb, roll);
            }
            pose
        })
    }

    /// The turns of a hand's fifteen joints for a pose, each from its parent's as the model stands:
    /// index finger to little one, three each, then the thumb's three.
    pub fn hand_turns(&self, side: usize, pose: &HandPose) -> [Quat; 15] {
        let Some(shape) = self.shape(side) else { return [Quat::IDENTITY; 15] };
        std::array::from_fn(|i| match i {
            0..12 => {
                let (f, k) = (i / 3 + 1, i % 3);
                let bend = Quat::from_axis_angle(shape.hinge[f], pose.bend[f - 1][k].to_radians() - shape.bent[f][k]);
                // (as far as they are straight: closed, they lie side by side as it is)
                if k == 0 { Quat::from_axis_angle(shape.palm, -shape.fan[f] * pose.together) * bend } else { bend }
            }
            _ => shape.thumb_turn(i - 12, pose.thumb.map(f32::to_radians), pose.roll.to_radians()),
        })
    }

    /// Points of the skin of a palm, from the wrist as the model stands.
    pub(crate) fn palm_flesh(&self, side: usize) -> Option<&[Vec3]> {
        Some(&self.shape(side)?.flesh)
    }

    /// Where points of the skin of a finger are, the thumb first, with the hand in a pose and its bone
    /// moved so.
    pub(crate) fn finger_skin(&self, side: usize, f: usize, pose: &HandPose, hand: Mat4) -> Vec<Vec3> {
        let (Some(shape), Some(bones)) = (self.shape(side), self.hand_bones(side)) else { return Vec::new() };
        let turns = self.hand_turns(side, pose);
        let first = if f == 0 { 12 } else { (f - 1) * 3 };
        let mut above = Mat4::IDENTITY;
        let by: [Mat4; 3] = std::array::from_fn(|k| {
            let joint = shape.joints[f][k];
            above = above * Mat4::from_translation(joint) * Mat4::from_quat(turns[first + k]) * Mat4::from_translation(-joint);
            above
        });
        let onto = hand * Mat4::from_translation(self.bones[bones.hand].rest);
        let place = |dot: &Dot| onto.transform_point3((0..3).fold(dot.at * dot.weights[0], |p, k| p + by[k].transform_point3(dot.at) * dot.weights[k + 1]));
        shape.few[f].iter().map(place).collect()
    }

    /// Set the moves of a hand's finger bones for a pose, from the move of the hand bone.
    pub fn shape_hand(&self, moves: &mut [Mat4], side: usize, pose: &HandPose) {
        let Some(HandBones { hand, fingers, .. }) = self.hand_bones(side) else { return };
        let turns = self.hand_turns(side, pose);
        for (f, chain) in fingers.iter().enumerate() {
            let first = if f == 0 { 12 } else { (f - 1) * 3 };
            let mut above = moves[hand];
            for (k, &bone) in chain.iter().enumerate() {
                // the last is only the tip
                if k < 3 {
                    let joint = self.bones[bone].rest;
                    above = above * Mat4::from_translation(joint) * Mat4::from_quat(turns[first + k]) * Mat4::from_translation(-joint);
                }
                moves[bone] = above;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handle_lies_in_the_palm_with_the_fingers_and_thumb_round_it() {
        for side in 0..2 {
            let (mut world, skin) = crate::hands::built_in(side);
            let HandBones { hand, fingers, across, palm, .. } = skin.hand_bones(side).expect("a hand");
            let (wrist, radius) = (skin.bones[hand].rest, 0.016);
            let at = skin.grip_at(side, radius).expect("a hand");
            let pose = skin.close_hand(side, &HandPose::EASY, at, Some(across), radius);
            let mut moves = vec![Mat4::IDENTITY; skin.bones.len()];
            skin.shape_hand(&mut moves, side, &pose);
            skin.pose(&mut world, &moves);
            let axis = across.normalize();
            let from = |p: Vec3| {
                let d = p - wrist - at;
                d - axis * d.dot(axis)
            };
            let skinned: Vec<Vec3> = world.mesh(skin.mesh).vertices.iter().map(|v| Vec3::from_array(v.pos)).collect();
            let gap = |p: &Vec3| from(*p).length() - radius;
            let of = |bone: usize| {
                let pulls = &skin.pulls;
                (0..skinned.len()).filter(move |&i| (0..4).any(|k| pulls[i].0[k] == bone && pulls[i].1[k] > 0.5))
            };
            for f in 1..5 {
                let root = skin.bones[fingers[f][0]].rest;
                let under = skinned.iter().filter(|&&p| p.distance(root) < 0.018 && (p - root).dot(palm) > 0.0);
                let near = under.map(gap).fold(f32::MAX, f32::min);
                assert!(near <= 0.01, "side {side}: the root of finger {f} is {near} off the handle");
                for k in 0..3 {
                    let near = of(fingers[f][k]).map(|i| gap(&skinned[i])).fold(f32::MAX, f32::min);
                    assert!(near <= 0.005, "side {side}: bone {k} of finger {f} is {near} off the handle, {pose:?}");
                }
            }
            let tip = moves[fingers[0][3]].transform_point3(skin.bones[fingers[0][3]].rest);
            let past = from(tip).dot(palm);
            assert!(past >= 0.008, "side {side}: the thumb ends {past} past the middle, {pose:?}");
            // round the handle from every side: no wide stretch with no skin by it
            let (up, round) = (palm, axis.cross(palm).normalize());
            let mut angles: Vec<f32> =
                skinned.iter().filter(|p| gap(p) < 0.008).map(|&p| from(p).dot(round).atan2(from(p).dot(up)).to_degrees()).collect();
            angles.sort_by(f32::total_cmp);
            let widest = angles.windows(2).map(|w| w[1] - w[0]).fold(360.0 - angles[angles.len() - 1] + angles[0], f32::max);
            assert!(widest <= 60.0, "side {side}: open over {widest} degrees, {pose:?}");
        }
    }

    #[test]
    fn a_fist_is_closed_with_the_thumb_over_the_fingers() {
        for side in 0..2 {
            let (_, skin) = crate::hands::built_in(side);
            let HandBones { fingers, palm, across, .. } = skin.hand_bones(side).expect("a hand");
            let pose = skin.fist(side);
            let mut moves = vec![Mat4::IDENTITY; skin.bones.len()];
            skin.shape_hand(&mut moves, side, &pose);
            let at = fingers.map(|chain| chain.map(|b| moves[b].transform_point3(skin.bones[b].rest)));
            for finger in &at[1..] {
                let long: f32 = finger.windows(2).map(|w| w[0].distance(w[1])).sum();
                assert!(finger[0].distance(finger[3]) < 0.45 * long, "side {side}: a finger {} of its length out", finger[0].distance(finger[3]) / long);
            }
            // outside the first finger's middle bone, and across it
            let (end, first) = (at[0][3], at[1][1].lerp(at[1][2], 0.5));
            assert!((end - first).dot(palm) > 0.0 && (end - first).dot(across) > -0.005, "side {side}: {end} by {first}, {pose:?}");
        }
    }

    #[test]
    fn a_flat_hand_has_its_fingers_side_by_side() {
        for side in 0..2 {
            let (_, skin) = crate::hands::built_in(side);
            let HandBones { fingers, palm, .. } = skin.hand_bones(side).expect("a hand");
            let ways = |pose: &HandPose| {
                let mut moves = vec![Mat4::IDENTITY; skin.bones.len()];
                skin.shape_hand(&mut moves, side, pose);
                [1, 2, 3, 4].map(|f| {
                    let [root, .., tip] = fingers[f].map(|b| moves[b].transform_point3(skin.bones[b].rest));
                    (tip - root).normalize()
                })
            };
            for way in ways(&HandPose::PALM) {
                let apart = way.angle_between(ways(&HandPose::PALM)[1]).to_degrees();
                assert!(apart < 6.0 && way.dot(palm).abs() < 0.25, "side {side}: {apart} degrees apart, {way}");
            }
            assert_ne!(ways(&HandPose::FLAT), ways(&HandPose::PALM));
        }
    }

    #[test]
    fn a_hand_closes_on_what_it_holds_and_does_not_go_into_it() {
        for side in 0..2 {
            let (mut world, skin) = crate::hands::built_in(side);
            let began = std::time::Instant::now();
            let HandBones { hand, fingers, across, .. } = skin.hand_bones(side).expect("a hand");
            let wrist = skin.bones[hand].rest;
            for (radius, ball) in [(0.007, false), (0.018, false), (0.032, false), (0.038, false), (0.04, true)] {
                let at = skin.grip_at(side, radius).expect("a hand");
                let along = (!ball).then_some(across);
                let pose = skin.close_hand(side, &HandPose::EASY, at, along, radius);
                let mut moves = vec![Mat4::IDENTITY; skin.bones.len()];
                skin.shape_hand(&mut moves, side, &pose);
                skin.pose(&mut world, &moves);
                // how far each vertex is from the thing's surface
                let off: Vec<f32> = world
                    .mesh(skin.mesh)
                    .vertices
                    .iter()
                    .map(|v| {
                        let from = Vec3::from_array(v.pos) - wrist - at;
                        (from - along.map_or(Vec3::ZERO, |a| a * from.dot(a))).length() - radius
                    })
                    .collect();
                let deepest = off.iter().copied().fold(f32::MAX, f32::min);
                let of = |chain: [usize; 4]| {
                    let pulls = &skin.pulls;
                    (0..off.len()).filter(move |&i| (0..4).any(|k| pulls[i].1[k] > 0.5 && chain.contains(&pulls[i].0[k])))
                };
                let mut near = fingers.map(|chain| of(chain).map(|i| off[i]).fold(f32::MAX, f32::min));
                // a thumb may rest on the fingers round a thin thing instead
                let posed = |i: usize| Vec3::from_array(world.mesh(skin.mesh).vertices[i].pos);
                for i in of(fingers[0]) {
                    for j in of(fingers[1]).chain(of(fingers[2])) {
                        near[0] = near[0].min(posed(i).distance(posed(j)) - 0.002);
                    }
                }
                let said = format!("side {side}, radius {radius}, ball {ball}: deepest {deepest}, fingers {near:?}, {pose:?}");
                println!("{said} after {:?}", began.elapsed());
                // the ball of the thumb gives a few millimetres to what is pressed into the palm
                assert!(deepest > -0.0055, "{said}");
                assert!(near.iter().all(|&n| n < 0.003), "{said}");
            }
        }
    }
}
