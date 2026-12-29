//! One body laid on another by what is drawn of both. `Skin::felt` is a skin as it stands, to be felt
//! for; `lay_arm` bends an arm out of it and lays the hand on it, palm and fingers along it as it curves,
//! and `turn_off` turns a head, or anything else, out of it. Both take the moves a pose came to last, when
//! nothing is left that would move it again, and are the last thing done to them before `Skin::bend`. No
//! joint is bent further than a person's.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

use rapier3d::glamx::{Mat4, Quat, Vec3};

use crate::hand_pose::{Field, HandPose};
use crate::hands::HandBones;
use crate::skin::Pull;
use crate::touch::{BEARING, Limb, out_of};
use crate::{DT, Skin, Wrist};

/// How far apart the points of a skin are that are felt for, and the side of the cubes they are filed by.
const APART: f32 = 0.018;
const CELL: f32 = 0.036;
/// The side of the lumps its points are put in, to leave out at once what is nowhere near.
const LUMP: f32 = 0.08;
/// How far from a skin, and how deep in it, it is still felt.
const FAR: f32 = 2.0 * CELL;
/// What of an upper arm is nearer to its shoulder than this share of it is not kept out: the shoulder
/// itself would have to move.
const JOINT: f32 = 0.35;
/// An elbow bends no further than this, in degrees from straight.
const ELBOW: f32 = 145.0;
/// An upper arm is turned about itself no further than this either way, in degrees.
const TWISTED: f32 = 110.0;
/// No joint of an arm gives way by more than this in a step, in radians.
pub(crate) const QUICK: f32 = 0.25;
/// Nor does one that goes round somebody who lies still gather or lose more speed than this in a step.
pub(crate) const GATHERS: f32 = 0.05;
/// How much of the way it gave is left at the next step, for it to come back of itself; and how deep an arm
/// is still in something, in metres, for another way out to be looked for.
const KEPT: f32 = 0.8;
const CAUGHT: f32 = 0.01;
/// Sent further than this from how it is, in radians, it is looked whether the pose has a nearer way.
const SENT: f32 = 0.25;
/// What goes back by more than this has turned round; how much of the count of those is left at the next step;
/// past how many it trembles; and how many are counted at the most, or it would be long in getting on its way
/// again once it is sent somewhere for good.
const BACK: f32 = 0.004;
const FORGETS: f32 = 0.8;
const TREMBLES: f32 = 1.3;
const COUNTS: f32 = 2.5;
/// An arm that has lain on somebody for so many seconds goes over, in so many more, to following where it is
/// sent as on a spring so stiff, a share of the way each step, that does not swing past it and pulls no harder
/// for what is further off than `PULLS`, in radians: however that place jumps, the arm does not.
const LAIN: f32 = 0.3;
const RESTS: f32 = 1.0;
const SPRING: f32 = 0.03;
const PULLS: f32 = 0.1;
/// How far a hand that is laid on something is turned from how its pose has it, in radians; how far its
/// fingers lie back where that rises under them; how deep in it they may be, and the hand before it comes off.
const TILT: f32 = 0.8;
const LIES_BACK: f32 = 0.35;
const PRESSED: f32 = 0.003;
const SUNK: f32 = 0.006;

/// How each joint of an arm was turned from how its pose had it, to give way and to lie on something, at
/// the last step, for how many seconds it has lain there, and how each trembles: the next goes on from there.
#[derive(Clone, Default)]
pub struct Given(Vec<Quat>, Vec<Vec3>, f32, Vec<Tremble>);

/// How often a joint turned round of late, and which way it was last to go. What is sent to and fro between
/// two ways goes less and less of the way, and comes to rest between them.
#[derive(Clone, Copy, Default)]
pub struct Tremble(f32, Vec3);

impl Tremble {
    /// It is sent so far at this step, in radians about each axis, or as its end goes.
    pub fn sent(&mut self, off: Vec3) {
        self.0 *= FORGETS;
        if off.length() > BACK {
            self.0 = (self.0 + f32::from(u8::from(off.dot(self.1) < 0.0))).min(COUNTS);
            self.1 = off;
        }
    }

    /// How much of the way it is to go.
    pub fn share(&self) -> f32 {
        1.0 / (1.0 + 4.0 * (self.0 - TREMBLES).max(0.0))
    }
}

impl Given {
    /// Whether it is where its pose has it.
    pub(crate) fn is_none(&self) -> bool {
        self.0.iter().all(|turn| turn.w.abs() > 0.99999) && self.1.iter().all(|pace| pace.length_squared() < 1e-6)
    }
}

/// A vertex of a skin that is looked at.
pub(crate) struct Dot {
    at: Vec3,
    way: Vec3,
    pull: Pull,
    /// The bone that pulls it most.
    pub(crate) bone: usize,
    /// Which of the lumps of that bone's it is in.
    pub(crate) lump: usize,
}

/// Points of a skin near each other that one bone pulls: that and the middle of them.
pub(crate) struct Lump(usize, Vec3);

/// Those that are looked at, chosen once: one to a cube for each way the skin faces there; and their lumps.
pub(crate) type Dots = OnceCell<(Vec<Dot>, Vec<Lump>)>;

/// A skin as it stands at one moment: points of it and the way out of it at each.
pub struct Felt {
    /// In the order of the cubes they are in.
    points: Vec<(Vec3, Vec3)>,
    /// Where the points of each cube begin, x fastest and then y.
    from: Vec<u32>,
    /// The point nearest to the middle of each cube, once that has been asked.
    middles: Vec<OnceCell<Option<u32>>>,
    low: Vec3,
    size: [i32; 3],
}

impl Felt {
    pub(crate) fn of(points: Vec<(Vec3, Vec3)>) -> Felt {
        // (with cubes all round for as far as it is felt)
        let low = points.iter().fold(Vec3::MAX, |l, p| l.min(p.0)) - FAR;
        let high = points.iter().fold(Vec3::MIN, |h, p| h.max(p.0)) + FAR;
        let size = if points.is_empty() { [0; 3] } else { ((high - low) / CELL).to_array().map(|v| v as i32 + 1) };
        let place = |p: Vec3| {
            let [x, y, z] = ((p - low) / CELL).to_array().map(|v| v as usize);
            x + size[0] as usize * (y + size[1] as usize * z)
        };
        let mut from = vec![0u32; (size[0] * size[1] * size[2]) as usize + 1];
        points.iter().for_each(|p| from[place(p.0) + 1] += 1);
        (1..from.len()).for_each(|i| from[i] += from[i - 1]);
        let mut next = from.clone();
        let mut sorted = points.clone();
        for p in points {
            let at = &mut next[place(p.0)];
            sorted[*at as usize] = p;
            *at += 1;
        }
        Felt { points: sorted, middles: vec![OnceCell::new(); from.len()], from, low, size }
    }

    /// Which of the cubes one of its points is in.
    pub(crate) fn place(&self, p: Vec3) -> Option<usize> {
        self.cube(((p - self.low) / CELL).to_array().map(|v| v as i32))
    }

    fn cube(&self, at: [i32; 3]) -> Option<usize> {
        let within = (0..3).all(|k| at[k] >= 0 && at[k] < self.size[k]);
        within.then(|| (at[0] + self.size[0] * (at[1] + self.size[1] * at[2])) as usize)
    }

    /// The point nearest to `p`, which is in the cube `at`, if any is within reach or nearer than `best`.
    fn nearest(&self, p: Vec3, at: [i32; 3], best: Option<u32>) -> Option<u32> {
        let mut best = best.map(|i| (self.points[i as usize].0.distance_squared(p), i));
        for ring in 0..=(FAR / CELL) as i32 {
            // nothing in a ring further out is nearer than this
            if best.is_some_and(|b| b.0.sqrt() <= (ring - 1) as f32 * CELL) {
                break;
            }
            for x in -ring..=ring {
                for y in -ring..=ring {
                    let inner = x.abs() < ring && y.abs() < ring;
                    for z in (-ring..=ring).step_by(if inner { (2 * ring).max(1) as usize } else { 1 }) {
                        let Some(cube) = self.cube([at[0] + x, at[1] + y, at[2] + z]) else { continue };
                        for i in self.from[cube]..self.from[cube + 1] {
                            let far = self.points[i as usize].0.distance_squared(p);
                            if best.is_none_or(|b| far < b.0) {
                                best = Some((far, i));
                            }
                        }
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    /// How far `p` is out of the skin by one of its points, and the way that faces.
    pub(crate) fn off(&self, p: Vec3, i: u32) -> (f32, Vec3) {
        let (at, way) = self.points[i as usize];
        // beside the point it is off, the skin goes on as it faces there; round a corner it does not
        let off = (p - at).dot(way);
        (if off > 0.0 { off.max(p.distance(at) - APART) } else { off }, way)
    }

    /// The cube `p` is in, the middle of that, and the point nearest to the middle, which is found once.
    fn about(&self, p: Vec3) -> Option<([i32; 3], Vec3, u32)> {
        let at = ((p - self.low) / CELL).to_array().map(|v| v.floor() as i32);
        let middle = self.low + (Vec3::from_array(at.map(|v| v as f32)) + 0.5) * CELL;
        let near = *self.middles[self.cube(at)?].get_or_init(|| self.nearest(middle, at, None));
        Some((at, middle, near?))
    }

    /// How far `p` is out of the skin, less than nothing being in it, and the way out; none where there
    /// is no skin near.
    pub fn out(&self, p: Vec3) -> Option<(f32, Vec3)> {
        let i = self.by(p)?;
        Some(self.off(p, i))
    }

    /// The point of it that tells how far `p` is out.
    pub(crate) fn by(&self, p: Vec3) -> Option<u32> {
        let (at, middle, near) = self.about(p)?;
        // from some way off, the nearest to anywhere about there will do
        let far = self.points[near as usize].0.distance(middle) > CELL;
        if far { Some(near) } else { self.nearest(p, at, Some(near)) }
    }

    /// How deep `p` is in the skin and the way out; none where it is out of it, which is told at once
    /// of most.
    pub fn deep(&self, p: Vec3) -> Option<(f32, Vec3)> {
        let (_, middle, near) = self.about(p)?;
        // no corner of a cube is further from its middle than this
        if self.off(middle, near).0 > CELL * 0.87 {
            return None;
        }
        self.out(p).filter(|o| o.0 < 0.0).map(|(off, way)| (-off, way))
    }
}

/// Places as cubes they are in, to be asked at once whether any is about a place: a third of `far` to a side,
/// and all that are nearer than `far` count, and some that are a little further.
pub(crate) struct About {
    low: Vec3,
    cell: f32,
    rows: [usize; 2],
    /// A bit for each cube of a row along x.
    bits: Vec<u64>,
}

impl About {
    pub(crate) fn of(places: impl Iterator<Item = Vec3>, far: f32) -> About {
        let (places, cell) = (places.collect::<Vec<_>>(), far / 3.0);
        let low = places.iter().fold(Vec3::MAX, |l, &p| l.min(p)) - far - cell;
        let size = ((places.iter().fold(Vec3::MIN, |h, &p| h.max(p)) + far + cell - low) / cell).max(Vec3::ZERO);
        let rows = [size.y as usize + 1, size.z as usize + 1];
        let mut about = About { low, cell, rows, bits: vec![0; rows[0] * rows[1]] };
        for p in places {
            let (row, x) = about.cube(p).expect("it is in the box round them");
            // (one who is wider than there are bits is taken to be about all that is past those)
            about.bits[row] |= 0x7f << x.saturating_sub(3).min(57);
        }
        for step in [1, rows[0]] {
            let was = about.bits.clone();
            for (i, bits) in about.bits.iter_mut().enumerate() {
                (0..7).filter_map(|n| was.get((i + n * step).checked_sub(3 * step)?)).for_each(|b| *bits |= b);
            }
        }
        about
    }

    fn cube(&self, p: Vec3) -> Option<(usize, usize)> {
        let [x, y, z] = ((p - self.low) / self.cell).to_array();
        let within = x >= 0.0 && y >= 0.0 && z >= 0.0 && (y as usize) < self.rows[0] && (z as usize) < self.rows[1];
        within.then(|| (y as usize + self.rows[0] * z as usize, (x as usize).min(63)))
    }

    pub(crate) fn any(&self, p: Vec3) -> bool {
        self.cube(p).is_some_and(|(row, x)| self.bits[row] >> x & 1 == 1)
    }
}

/// The turn from pointing one way to another.
fn arc(from: Vec3, to: Vec3) -> Quat {
    Quat::from_rotation_arc(from.normalize_or(Vec3::Y), to.normalize_or(Vec3::Y))
}

/// A shoulder as the chest has it: how that is turned, and the ways up, to the front and out to the side at rest.
pub(crate) struct Shoulder {
    turned: Quat,
    up: Vec3,
    front: Vec3,
    outward: Vec3,
}

impl Shoulder {
    /// The way of an upper arm, from the shoulder, as near to `way` as a shoulder lets it: across the
    /// chest to half way past straight ahead, behind a hanging arm by 50 degrees and behind one held out
    /// by 25.
    pub(crate) fn within(&self, way: Vec3) -> Vec3 {
        let &Shoulder { turned, up, front, outward } = self;
        let from = turned.inverse() * way.normalize_or(-up);
        // no further that way than so much of its length, the rest of it going as it went
        let no_further = |from: Vec3, to: Vec3, most: f32, or: Vec3| {
            let rest = from - to * from.dot(to);
            if from.dot(to) <= most { from } else { to * most + rest.try_normalize().unwrap_or(or) * (1.0 - most * most).sqrt() }
        };
        let to = no_further(from, -front, 0.42 + 0.35 * (-from.dot(up)).clamp(0.0, 1.0), -up);
        // (nor across the back)
        let to = no_further(to, -outward, if to.dot(front) > 0.0 { 0.71 } else { 0.25 }, front);
        if to == from { way.normalize_or(-up) } else { turned * to }
    }

    /// How many degrees an arm with its upper part and its forearm going these ways is past what a
    /// shoulder does: where it points, and how it is turned about itself, which the way the elbow is bent
    /// tells, the surer the more it is.
    pub(crate) fn past(&self, upper: Vec3, fore: Vec3) -> f32 {
        let upper = upper.normalize_or(Vec3::NEG_Y);
        let aside = upper.angle_between(self.within(upper)).to_degrees();
        let on = self.turned.inverse() * upper;
        let bends = on.cross(self.turned.inverse() * fore.normalize_or(upper));
        // held out to the side an elbow bends to the front, and so it does from there wherever the arm goes
        let hinge = arc(self.outward, on) * self.outward.cross(self.front);
        let twisted = hinge.cross(bends).dot(on).atan2(hinge.dot(bends)).abs().to_degrees();
        let sure = ((bends.length() - 0.25) / 0.25).clamp(0.0, 1.0);
        aside + (twisted - TWISTED - (1.0 - sure) * 180.0).max(0.0)
    }
}

impl Dot {
    /// Where it is at rest, and the way the skin faces there.
    pub(crate) fn rest(&self) -> (Vec3, Vec3) {
        (self.at, self.way)
    }

    /// Whether it is on this upper arm, from its joint to the elbow at rest, and so near to the shoulder that it
    /// only goes where that does.
    pub(crate) fn on_shoulder(&self, &(upper, from, to): &(usize, Vec3, Vec3)) -> bool {
        self.bone == upper && (self.at - from).dot(to - from) < JOINT * from.distance_squared(to)
    }

    /// Whether it is in one of the lumps `near` has.
    pub(crate) fn within(&self, near: &[bool]) -> bool {
        near[self.lump]
    }

    /// Where it is as `moves` have it, in the model.
    pub(crate) fn shown(&self, moves: &[Mat4]) -> Vec3 {
        let (by, w) = &self.pull;
        (0..4).filter(|&k| w[k] > 0.0).map(|k| moves[by[k]].transform_point3(self.at) * w[k]).sum()
    }
}

impl Skin {
    pub(crate) fn dots(&self) -> &[Dot] {
        &self.lumped().0
    }

    fn lumped(&self) -> &(Vec<Dot>, Vec<Lump>) {
        self.felt.get_or_init(|| {
            let mut seen = HashSet::new();
            let place = |v: &crate::Vertex| (v.pos.map(|x| (x / APART).floor() as i32), v.normal.map(|n| n > 0.0));
            let chosen = self.rest.iter().zip(&self.pulls).filter(|(v, _)| seen.insert(place(v)));
            let (mut boxes, mut known) = (Vec::<(usize, Vec3, Vec3)>::new(), HashMap::new());
            let dots: Vec<Dot> = chosen.map(|(v, &pull)| {
                let most = (1..4).fold(0, |best, k| if pull.1[k] > pull.1[best] { k } else { best });
                let (at, bone) = (Vec3::from_array(v.pos), pull.0[most]);
                let lump = *known.entry((bone, v.pos.map(|x| (x / LUMP).floor() as i32))).or_insert(boxes.len());
                match boxes.get_mut(lump) {
                    Some(b) => (b.1, b.2) = (b.1.min(at), b.2.max(at)),
                    None => boxes.push((bone, at, at)),
                }
                Dot { at, way: Vec3::from_array(v.normal), pull, bone, lump }
            }).collect();
            (dots, boxes.into_iter().map(|(bone, low, high)| Lump(bone, (low + high) * 0.5)).collect())
        })
    }

    /// Where the middles of its lumps are as `moves` have them.
    pub(crate) fn middles(&self, moves: &[Mat4], at: Mat4) -> impl Iterator<Item = Vec3> {
        self.lumped().1.iter().map(move |l| at.transform_point3(moves[l.0].transform_point3(l.1)))
    }

    /// The bone each of its lumps is of, and the middle of that at rest.
    pub(crate) fn lumps(&self) -> impl Iterator<Item = (usize, Vec3)> {
        self.lumped().1.iter().map(|l| (l.0, l.1))
    }

    /// Those that hang on a bone `of` picks.
    pub(crate) fn dots_of(&self, of: impl Fn(usize) -> bool) -> impl Iterator<Item = &Dot> {
        let own: Vec<bool> = (0..self.bones.len()).map(of).collect();
        self.dots().iter().filter(move |d| own[d.bone])
    }

    /// Those of them that are in the lumps `near` has.
    pub(crate) fn dots_near<'a>(&'a self, near: &'a [bool], of: impl Fn(usize) -> bool) -> impl Iterator<Item = &'a Dot> {
        self.dots_of(of).filter(|d| d.within(near))
    }

    /// Whether bone `i` hangs on `top` or is it.
    pub(crate) fn hangs(&self, i: usize, top: usize) -> bool {
        std::iter::successors(Some(i), |&b| self.bones[b].parent).any(|b| b == top)
    }

    /// This skin as `moves` have it, stood `at` a place, to lay something on: what of it hangs on a bone
    /// that `but` is true for is left out, as an arm that is to give way itself.
    pub fn felt(&self, moves: &[Mat4], at: Mat4, but: impl Fn(usize) -> bool) -> Felt {
        self.felt_less(moves, at, |d| if but(d.bone) { f32::INFINITY } else { 0.0 })
    }

    /// The same with each point of it so much further in than it is drawn, in metres, or left out.
    pub(crate) fn felt_less(&self, moves: &[Mat4], at: Mat4, less: impl Fn(&Dot) -> f32) -> Felt {
        let points = self.dots().iter().filter(|d| less(d).is_finite()).map(|d| {
            let turned = moves[d.bone].transform_vector3(d.way);
            let way = at.transform_vector3(turned).normalize_or(Vec3::Y);
            (at.transform_point3(d.shown(moves)) - way * less(d), way)
        });
        Felt::of(points.collect())
    }

    pub(crate) fn joint(&self, moves: &[Mat4], i: usize) -> Vec3 {
        moves[i].transform_point3(self.bones[i].rest)
    }

    /// Turn bone `top` and all that hangs on it about its joint.
    pub(crate) fn swing(&self, moves: &mut [Mat4], top: usize, by: Quat) {
        let about = self.joint(moves, top);
        let by = Mat4::from_translation(about) * Mat4::from_quat(by) * Mat4::from_translation(-about);
        for i in top..moves.len() {
            if self.hangs(i, top) {
                moves[i] = by * moves[i];
            }
        }
    }

    /// Turn a hand back to no further than `TILT` from how it was `meant` to be turned.
    fn turn_near(&self, hand: usize, moves: &mut [Mat4], meant: Quat) {
        let is = Quat::from_mat4(&moves[hand]);
        let near = meant.slerp(is, (TILT / meant.angle_between(is).max(1e-6)).min(1.0));
        self.swing(moves, hand, near * is.inverse());
    }

    /// A shoulder, by the way the body faces there; none unless its bones are named as Mixamo names them.
    pub(crate) fn shoulder(&self, side: usize, moves: &[Mat4]) -> Option<Shoulder> {
        let [left, right] = [self.hand_bones(0)?.upper, self.hand_bones(1)?.upper];
        let carrier = self.bones[[left, right][side]].parent?;
        let rest = |i: usize| self.bones[i].rest;
        let across = (rest(right) - rest(left)).normalize_or(Vec3::X);
        let up = (rest(left) + rest(right)) * 0.5 - rest(0);
        let up = (up - across * up.dot(across)).normalize_or(Vec3::Y);
        let (front, outward) = (up.cross(across), if side == 0 { -across } else { across });
        Some(Shoulder { turned: Quat::from_mat4(&moves[carrier]), up, front, outward })
    }

    fn within_shoulder(&self, side: usize, moves: &[Mat4], way: Vec3) -> Vec3 {
        self.shoulder(side, moves).map_or(way, |s| s.within(way))
    }

    /// How far past what a shoulder lets it an upper arm is turned, 0 the left and 1 the right, in degrees.
    pub fn shoulder_over(&self, side: usize, moves: &[Mat4]) -> f32 {
        let Some(HandBones { upper, fore, .. }) = self.hand_bones(side) else { return 0.0 };
        let way = (self.joint(moves, fore) - self.joint(moves, upper)).normalize_or(Vec3::NEG_Y);
        way.angle_between(self.within_shoulder(side, moves, way)).to_degrees()
    }

    /// The wrist of an arm to `to`, its elbow towards `pole` from the shoulder, and the hand turned as
    /// it was.
    pub(crate) fn bend_arm(&self, side: usize, moves: &mut [Mat4], to: Vec3, pole: Vec3) {
        let Some(HandBones { upper, fore, hand, .. }) = self.hand_bones(side) else { return };
        let [from, elbow, wrist] = [upper, fore, hand].map(|i| self.joint(moves, i));
        if upper == fore {
            // a hand with no upper arm goes with all there is of it
            return moves.iter_mut().for_each(|m| *m = Mat4::from_translation(to - wrist) * *m);
        }
        let long = [from.distance(elbow), elbow.distance(wrist)];
        // no nearer than an elbow folds, and never quite straight
        let least = (long[0] * long[0] + long[1] * long[1] + 2.0 * long[0] * long[1] * ELBOW.to_radians().cos()).max(0.0).sqrt();
        let along = (to - from).normalize_or(Vec3::NEG_Y);
        let far = from.distance(to).clamp(least, long[0] + long[1] - 0.002);
        let near = (long[0] * long[0] - long[1] * long[1] + far * far) / (2.0 * far);
        let aside = (pole - along * pole.dot(along)).normalize_or(along.any_orthonormal_vector());
        let bent = from + along * near + aside * (long[0] * long[0] - near * near).max(0.0).sqrt();
        let held = Quat::from_mat4(&moves[hand]);
        self.swing(moves, upper, arc(elbow - from, self.within_shoulder(side, moves, bent - from)));
        let [elbow, wrist] = [fore, hand].map(|i| self.joint(moves, i));
        self.swing(moves, fore, arc(wrist - elbow, from + along * far - elbow));
        let turned = Quat::from_mat4(&moves[hand]);
        self.swing(moves, hand, held * turned.inverse());
    }

    /// Turn the bones of an `arm`, each on the one it hangs from.
    fn turn_arm(&self, arm: &[usize], moves: &mut [Mat4], turned: impl Fn(usize) -> Quat) {
        for (k, &bone) in arm.iter().enumerate() {
            let (rest, above) = (self.bones[bone].rest, self.bones[bone].parent.map_or(Mat4::IDENTITY, |p| moves[p]));
            moves[bone] = above * Mat4::from_translation(rest) * Mat4::from_quat(turned(k)) * Mat4::from_translation(-rest);
        }
    }

    /// An arm turned from how its pose has it by as much as it was `given` way.
    pub(crate) fn as_given(&self, side: usize, moves: &mut [Mat4], given: &Given) {
        let Some(HandBones { upper, .. }) = self.hand_bones(side).filter(|_| !given.is_none()) else { return };
        let arm: Vec<usize> = (upper..self.bones.len()).filter(|&b| self.hangs(b, upper)).collect();
        let posed: Vec<Quat> = arm.iter().map(|&b| self.local(moves, b)).collect();
        self.turn_arm(&arm, moves, |k| given.0[k] * posed[k]);
    }

    /// Put an arm, 0 the left and 1 the right, where it touches `other` and is not in it: bent out of it
    /// wherever its sleeve or its hand is further in than `give`, in metres, and the hand laid on it, palm
    /// and fingers, `lies` of the way. It goes on from how the arm was `given` way at the last step, and
    /// no faster than an arm moves: of two ways round it takes the one it is on, and does not jump.
    pub fn lay_arm(&self, side: usize, at: Mat4, moves: &mut [Mat4], other: &Felt, give: f32, lies: f32, given: &mut Given) {
        self.lay_arm_round(side, at, moves, other, None, give, lies, QUICK, given);
    }

    /// The same for an arm of one who is carried, or held some other way that `World::has_hold` tells of: bent out
    /// of `other` and of the rest of its own body as well, which nobody else sees to for those.
    /// With its hand `on` something, the elbow gives way before that does.
    #[allow(clippy::too_many_arguments)]
    pub fn free_arm(&self, side: usize, at: Mat4, moves: &mut [Mat4], other: &Felt, on: bool, give: f32, given: &mut Given) {
        let Some(beside) = self.beside(side, moves) else { return self.lay_arm(side, at, moves, other, give, 0.0, given) };
        let back = at.inverse();
        let deep = |dot: &Dot, p: Vec3| {
            let own = beside.deep(dot, back.transform_point3(p)).map(|(deep, way)| (deep, at.transform_vector3(way)));
            [other.deep(p), own].into_iter().flatten().max_by(|a, b| a.0.total_cmp(&b.0))
        };
        self.give_way(side, moves, QUICK, 0.0, given, |moves| {
            if on {
                self.keep_arm_off(side, at, moves, &deep, give, true, false);
            }
            self.keep_arm_off(side, at, moves, &deep, give, false, !on)
        });
    }

    /// The same for an arm that hangs limp and lies on nobody: it is pushed aside, gathering speed, not struck.
    pub fn push_arm(&self, side: usize, at: Mat4, moves: &mut [Mat4], other: &Felt, give: f32, given: &mut Given) {
        self.lay_arm_round(side, at, moves, other, None, give, 0.0, GATHERS, given);
    }

    /// The same for an arm that may be right through another, `round` the limbs and how thick its own two
    /// halves are: from the skin alone there is no telling which way is out of that, so it is swung clear of
    /// them first. And one that hangs straight, which has no elbow to give with, is swung from the shoulder.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn lay_arm_round(&self, side: usize, at: Mat4, moves: &mut [Mat4], other: &Felt, round: Option<(&[Limb], [f32; 2])>, give: f32, lies: f32, gathers: f32, given: &mut Given) {
        let Some(HandBones { upper, fore, hand, .. }) = self.hand_bones(side) else { return };
        let meant = Quat::from_mat4(&moves[hand]);
        self.give_way(side, moves, gathers, lies, given, |moves| {
            if let Some((limbs, thick)) = round {
                self.swing_clear([upper, fore, hand], side, at, moves, limbs, thick);
            }
            let deep = self.keep_arm_off(side, at, moves, &|_, p| other.deep(p), give, false, round.is_some());
            if lies <= 0.0 {
                return deep;
            }
            self.rest_hand(side, at, moves, other, lies, meant);
            self.keep_arm_off(side, at, moves, &|_, p| other.deep(p), give, lies > 0.99, round.is_some()).max(deep)
        });
    }

    /// An arm that gives way as `clears` has it, which bends it and gives how deep it is still in what it
    /// is to be out of: it goes on from how it was `given` way at the last step, and no faster than an arm
    /// moves. One that `lies` on somebody comes to rest there.
    pub(crate) fn give_way(&self, side: usize, moves: &mut [Mat4], gathers: f32, lies: f32, given: &mut Given, clears: impl Fn(&mut [Mat4]) -> f32) {
        let Some(HandBones { upper, hand, .. }) = self.hand_bones(side) else { return };
        let arm: Vec<usize> = (upper..self.bones.len()).filter(|&b| self.hangs(b, upper)).collect();
        let posed: Vec<Quat> = arm.iter().map(|&b| self.local(moves, b)).collect();
        given.0.resize(arm.len(), Quat::IDENTITY);
        given.1.resize(arm.len(), Vec3::ZERO);
        given.3.resize(arm.len(), Tremble::default());
        let meant = Quat::from_mat4(&moves[hand]);
        let lay = |moves: &mut [Mat4], share: f32| {
            self.turn_arm(&arm, moves, |k| Quat::IDENTITY.slerp(given.0[k], share) * posed[k]);
            self.turn_near(hand, moves, meant);
            clears(moves)
        };
        let mut anew = moves.to_vec();
        let deep = lay(moves, KEPT);
        // caught where there is no way out of it, or sent far, as through a leg that has come down on it and
        // out at the other side: over to where the pose alone would have it, if that is out of it or nearer by
        let most = |moves: &[Mat4], of: &dyn Fn(usize) -> Quat| arm.iter().enumerate().map(|(k, &b)| self.local(moves, b).angle_between(of(k))).fold(0.0, f32::max);
        let far = most(moves, &|k| given.0[k] * posed[k]) > SENT;
        if deep > CAUGHT || far {
            let alone = lay(&mut anew, 0.0);
            if alone < deep * 0.7 || far && alone < CAUGHT && most(&anew, &|k| posed[k]) < 0.5 * most(moves, &|k| posed[k]) {
                moves.copy_from_slice(&anew);
            }
        }
        given.2 = if lies >= 1.0 { given.2 + DT } else { 0.0 };
        let rests = ((given.2 - LAIN) / RESTS).clamp(0.0, 1.0);
        let rests = rests * rests * (3.0 - 2.0 * rests);
        for (k, &bone) in arm.iter().enumerate() {
            let to = (self.local(moves, bone) * posed[k].inverse()).normalize();
            // it gathers speed, and slows in time to stop there
            let turn = to * given.0[k].inverse();
            let off = (if turn.w < 0.0 { -turn } else { turn }).normalize().to_scaled_axis();
            // (one that is on its way to lie on somebody is not to be late: they come nearer)
            given.3[k].sent(off);
            let off = if lies > 0.0 { off } else { off * given.3[k].share() };
            let pace = off * (2.0 * gathers / off.length().max(1e-6)).sqrt().min(1.0);
            let more = (pace - given.1[k]).lerp(off.clamp_length_max(PULLS) * SPRING - given.1[k] * 2.0 * SPRING.sqrt(), rests);
            given.1[k] = (given.1[k] + more.clamp_length_max(gathers)).clamp_length_max(QUICK);
            given.0[k] = (Quat::from_scaled_axis(given.1[k]) * given.0[k]).normalize();
        }
        self.turn_arm(&arm, moves, |k| given.0[k] * posed[k]);
        self.settle_wrists(moves, true);
    }

    /// Swing an arm from its shoulder until neither half of it, so `thick`, is in any of those limbs.
    fn swing_clear(&self, bones: [usize; 3], side: usize, at: Mat4, moves: &mut [Mat4], limbs: &[Limb], thick: [f32; 2]) {
        let back = at.inverse();
        for _ in 0..6 {
            let [s, e, w] = bones.map(|i| at.transform_point3(self.joint(moves, i)));
            let halves = [(s.lerp(e, JOINT), e, thick[0]), (e, w, thick[1])];
            let deep = halves.iter().flat_map(|&half| limbs.iter().filter_map(move |&l| out_of(half, l).map(|(push, share)| (push, half.0.lerp(half.1, share)))));
            let Some((push, place)) = deep.max_by(|a, b| a.0.length_squared().total_cmp(&b.0.length_squared())).filter(|d| d.0.length() > 0.001) else { break };
            let by = arc(place - s, place - s + push);
            self.bend_arm(side, moves, back.transform_point3(s + by * (w - s)), back.transform_vector3(by * (e - s)));
        }
    }

    /// Bend an arm, 0 the left and 1 the right, out of `other` wherever its sleeve or its hand is further
    /// in than `give`, in metres: the elbow goes the way that is out, and the wrist no further than it has to.
    /// The hand keeps the way it is turned, as far as a wrist goes, and with
    /// `laid` it stays where it is too, as one that has been laid on something: the elbow alone gives way.
    /// Gives how deep the arm is still. One that is nearly straight `swings` from the shoulder, its elbow going
    /// nowhere by itself.
    // ponytail: out by the nearest side a few times over, from where the pose has the arm: a pose that
    // has it through the middle of a body comes out on either side of it
    #[allow(clippy::too_many_arguments)]
    fn keep_arm_off(&self, side: usize, at: Mat4, moves: &mut [Mat4], other: &dyn Fn(&Dot, Vec3) -> Option<(f32, Vec3)>, give: f32, laid: bool, swings: bool) -> f32 {
        let Some(HandBones { upper, fore, hand, .. }) = self.hand_bones(side) else { return 0.0 };
        let lower: Vec<bool> = (0..self.bones.len()).map(|b| self.hangs(b, fore)).collect();
        let dots: Vec<(&Dot, bool)> = self.dots_of(|b| self.hangs(b, upper) && !(laid && self.hangs(b, hand))).map(|d| (d, lower[d.bone])).collect();
        self.keep_dots_off(side, at, moves, &dots, other, give, laid, swings)
    }

    /// The same by those points of it, each of its upper arm or, if so told, of what hangs from its elbow.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn keep_dots_off(&self, side: usize, at: Mat4, moves: &mut [Mat4], dots: &[(&Dot, bool)], other: &dyn Fn(&Dot, Vec3) -> Option<(f32, Vec3)>, give: f32, laid: bool, swings: bool) -> f32 {
        let Some(HandBones { upper, fore, hand, .. }) = self.hand_bones(side) else { return 0.0 };
        let back = Quat::from_mat4(&at).inverse();
        // by every third point of it at first, and by all of them once those are out
        let (mut worst, mut before, mut each) = (0.0f32, f32::MAX, 3);
        for step in 0..10 {
            let [s, e, w] = [upper, fore, hand].map(|i| self.joint(moves, i));
            // for the upper arm and the forearm: the deepest there, and where the others would have the
            // elbow and the wrist go, the deeper the more they say
            let (mut elbow, mut wrist, mut weights) = (Vec3::ZERO, Vec3::ZERO, [0.0f32; 2]);
            let mut most = [0.0f32; 2];
            let mut ways = [Vec3::ZERO; 2];
            let mut places = [0.0f32; 2];
            for &(dot, lower) in dots.iter().step_by(each) {
                let p = dot.shown(moves);
                let (a, b) = if lower { (e, w) } else { (s, e) };
                let t = ((p - a).dot(b - a) / a.distance_squared(b)).clamp(0.0, 1.0);
                if !lower && t < JOINT {
                    continue;
                }
                let Some((deep, way)) = other(dot, at.transform_point3(p)) else { continue };
                let deep = deep - give;
                if deep > 0.0 {
                    let k = usize::from(lower);
                    let weight = deep * deep;
                    ways[k] += back * way * weight;
                    places[k] += t * weight;
                    weights[k] += weight;
                    most[k] = most[k].max(deep);
                }
            }
            worst = most[0].max(most[1]);
            // out of it, or held between two sides of it
            if worst < 0.0015 || worst > before - 0.0002 || step == 9 {
                if each == 1 {
                    break;
                }
                (each, before) = (1, f32::MAX);
                continue;
            }
            before = worst;
            if weights[0] > 0.0 {
                let t = places[0] / weights[0];
                let push = ways[0].normalize_or_zero() * most[0] / t.max(0.5);
                elbow += push;
                let straight = s.distance(w) / (s.distance(e) + e.distance(w)).max(1e-6);
                if swings && !laid {
                    wrist += push * ((straight - 0.92) / 0.06).clamp(0.0, 1.0);
                }
            }
            if weights[1] > 0.0 {
                let t = places[1] / weights[1];
                let push = ways[1].normalize_or_zero() * most[1];
                if laid {
                    elbow += push / (1.0 - t).max(0.4);
                } else {
                    let share = (1.0 - t) * (1.0 - t) + t * t;
                    (elbow, wrist) = (elbow + push * (1.0 - t) / share, wrist + push * t / share);
                }
            }
            self.bend_arm(side, moves, w + wrist, e + elbow - s);
        }
        self.settle_wrists(moves, true);
        worst
    }

    /// Lay a hand on `other`, `share` of the way: its palm turned to face the skin under it and brought
    /// on to it, however far off or in it was, and each finger and the thumb bent until they lie along it.
    /// The wrist bends no further than a wrist does, and the hand is turned as it was `meant` to be, near
    /// enough. Gives how its wrist is turned.
    fn rest_hand(&self, side: usize, at: Mat4, moves: &mut [Mat4], other: &Felt, share: f32, meant: Quat) -> Option<Wrist> {
        let HandBones { upper, fore, hand, fingers, along, across, palm } = self.hand_bones(side)?;
        if share <= 0.0 {
            return None;
        }
        let into = at.inverse();
        let turn_in = Quat::from_mat4(&into);
        let knuckles = self.joint_mean(&fingers);
        let rest = self.bones[hand].rest;
        let was: Vec<Quat> = fingers.iter().flatten().map(|&b| self.local(moves, b)).collect();
        for step in 0..3 {
            // the way the skin faces, about the heel, the middle and the knuckles of the palm
            let place = |f: f32| rest + (knuckles - rest) * f;
            let out = |f: f32| other.out(at.transform_point3(moves[hand].transform_point3(place(f)))).map(|o| o.1);
            let ways: Vec3 = [0.2, 0.6, 1.0, 1.4].into_iter().filter_map(out).sum();
            let turned = Quat::from_mat4(&moves[hand]);
            if step < 2 && ways != Vec3::ZERO {
                let facing = turn_in * ways.normalize();
                let by = arc(turned * palm, -facing);
                // (a hand that is on the way there is not turned over by what it goes past)
                let (axis, angle) = by.to_axis_angle();
                self.swing(moves, hand, Quat::from_axis_angle(axis, angle.min(0.6) * share));
                self.turn_near(hand, moves, meant);
            }
            let field = self.field(hand, [along, across, palm], at, moves, other);
            let lift = self.palm_gap(side, &field);
            let Some(lift) = lift else { continue };
            // down on to it from a little way off, and out of it from however deep
            let by = if lift > FAR { 0.0 } else { lift };
            let turned = Quat::from_mat4(&moves[hand]);
            let [s, e, w] = [upper, fore, hand].map(|i| self.joint(moves, i));
            self.bend_arm(side, moves, w + turned * palm * by * share, e - s);
        }
        let wrist = self.settle_wrists(moves, true)[side];
        let field = self.field(hand, [along, across, palm], at, moves, other);
        let laid = self.lie_along(side, &field, &HandPose::EASY);
        self.shape_hand(moves, side, &laid);
        if share < 1.0 {
            // part of the way there from how they were bent
            let now: Vec<Quat> = fingers.iter().flatten().map(|&b| self.local(moves, b)).collect();
            for (k, &bone) in fingers.iter().flatten().enumerate() {
                let above = Quat::from_mat4(&moves[self.bones[bone].parent.unwrap_or(hand)]);
                let turn = above * was[k].slerp(now[k], share);
                self.swing(moves, bone, turn * Quat::from_mat4(&moves[bone]).inverse());
            }
        }
        // where it rises under the fingers they lie back, and as far as that does not do the hand comes off it
        for finger in &fingers {
            self.turn_off(&finger[..3], at, moves, other, PRESSED, LIES_BACK * share, Quat::IDENTITY);
        }
        let dots: Vec<&Dot> = self.dots_of(|b| self.hangs(b, hand)).collect();
        for _ in 0..3 {
            let (deep, way) = self.deepest(&dots, at, moves, &|_, p| other.deep(p));
            if deep <= SUNK {
                break;
            }
            let [s, e, w] = [upper, fore, hand].map(|i| self.joint(moves, i));
            self.bend_arm(side, moves, w + turn_in * way * (deep - SUNK) * share, e - s);
        }
        wrist
    }

    fn joint_mean(&self, fingers: &[[usize; 4]; 5]) -> Vec3 {
        (1..5).map(|f| self.bones[fingers[f][0]].rest).sum::<Vec3>() / 4.0
    }

    /// How a bone is turned on the one it hangs from.
    fn local(&self, moves: &[Mat4], bone: usize) -> Quat {
        let above = self.bones[bone].parent.map_or(Quat::IDENTITY, |p| Quat::from_mat4(&moves[p]));
        (above.inverse() * Quat::from_mat4(&moves[bone])).normalize()
    }

    /// How high `other` stands before the palm of a hand, all about it.
    fn field(&self, hand: usize, axes: [Vec3; 3], at: Mat4, moves: &[Mat4], other: &Felt) -> Field {
        let (rest, place) = (self.bones[hand].rest, at * moves[hand]);
        let turned = Quat::from_mat4(&place);
        Field::of(axes, |p| {
            other.out(place.transform_point3(rest + p)).map(|(off, way)| (off, (turned.inverse() * way).normalize_or_zero()))
        })
    }

    /// Turn `bones`, each hanging on the one before, about their joints by as much of `by` each as makes all
    /// of it together.
    pub fn turn_by(&self, bones: &[usize], moves: &mut [Mat4], by: Quat) {
        let part = Quat::IDENTITY.slerp(by, 1.0 / bones.len().max(1) as f32);
        bones.iter().for_each(|&b| self.swing(moves, b, part));
    }

    /// Turn `bones`, each hanging on the one before, about their joints until none of what hangs on the
    /// first is deeper in `other` than `give`, together by no more than `most` radians: a neck and a head
    /// out of the face beside it. The turn that did it, to go on from at the next step, goes in and comes
    /// back.
    pub fn turn_off(&self, bones: &[usize], at: Mat4, moves: &mut [Mat4], other: &Felt, give: f32, most: f32, from: Quat) -> Quat {
        let Some(&top) = bones.first() else { return from };
        let dots: Vec<&Dot> = self.dots_of(|b| self.hangs(b, top)).collect();
        self.turn_out(bones, &dots, at, moves, &|_, p| other.deep(p), give, most, from)
    }

    /// How deep the deepest of `dots` are in what `deep` tells of, a bone and a place, and the way out of it: as
    /// deep as a few of them are, for one stray point moves nobody.
    pub(crate) fn deepest(&self, dots: &[&Dot], at: Mat4, moves: &[Mat4], deep: &impl Fn(usize, Vec3) -> Option<(f32, Vec3)>) -> (f32, Vec3) {
        let mut found: Vec<(f32, Vec3)> = dots.iter().filter_map(|dot| deep(dot.bone, at.transform_point3(dot.shown(moves)))).collect();
        found.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        let way: Vec3 = found.iter().map(|&(deep, out)| out * deep * deep).sum();
        (found.get(BEARING - 1).map_or(0.0, |f| f.0), way.normalize_or_zero())
    }

    /// `turn_off` for only so much of what hangs there, out of what `deep` tells of.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn turn_out(&self, bones: &[usize], dots: &[&Dot], at: Mat4, moves: &mut [Mat4], other: &impl Fn(usize, Vec3) -> Option<(f32, Vec3)>, give: f32, most: f32, from: Quat) -> Quat {
        let Some(&top) = bones.first() else { return from };
        let back = Quat::from_mat4(&at).inverse();
        let mut whole = from;
        self.turn_by(bones, moves, from);
        for _ in 0..8 {
            let about = self.joint(moves, top);
            let (mut deepest, mut round, mut weights, mut lever) = (0.0f32, Vec3::ZERO, 0.0f32, 0.0f32);
            for dot in dots {
                let p = dot.shown(moves);
                let Some((deep, way)) = other(dot.bone, at.transform_point3(p)) else { continue };
                let deep = deep - give;
                if deep > 0.0 {
                    let (arm, weight) = (p - about, deep * deep);
                    round += arm.cross(back * way) * weight;
                    lever += arm.length() * weight;
                    weights += weight;
                    deepest = deepest.max(deep);
                }
            }
            if deepest < 0.001 {
                break;
            }
            let by = Quat::from_axis_angle(round.normalize_or(Vec3::Z), (deepest / (lever / weights).max(0.08)).min(0.15));
            let next = (by * whole).normalize();
            let (axis, angle) = next.to_axis_angle();
            let next = Quat::from_axis_angle(axis, if angle > std::f32::consts::PI { angle - std::f32::consts::TAU } else { angle }.clamp(-most, most));
            self.turn_by(bones, moves, (next * whole.inverse()).normalize());
            whole = next;
        }
        whole
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mesh, World};

    /// A ball of skin to lay things on.
    fn ball(radius: f32, at: Vec3) -> Felt {
        let turn = std::f32::consts::PI / 60.0;
        let way = |i: i32, j: i32| {
            let ((a, b), (c, d)) = ((i as f32 * turn).sin_cos(), (j as f32 * turn).sin_cos());
            Vec3::new(a * c, b, a * d)
        };
        Felt::of((0..=60).flat_map(|i| (0..120).map(move |j| way(i, j))).map(|out| (at + out * radius, out)).collect())
    }

    #[test]
    fn a_point_is_as_far_out_of_a_skin_as_it_is() {
        let felt = ball(0.15, Vec3::ZERO);
        for far in [0.09, 0.12, 0.14, 0.16, 0.18, 0.21] {
            let (off, way) = felt.out(Vec3::new(0.6, 0.0, 0.8) * far).expect("it is near");
            assert!((off - (far - 0.15)).abs() < 0.004 && way.dot(Vec3::new(0.6, 0.0, 0.8)) > 0.98, "{off} at {far}");
            assert_eq!(felt.deep(Vec3::new(0.6, 0.0, 0.8) * far), (off < 0.0).then_some((-off, way)), "at {far}");
        }
        assert!(felt.out(Vec3::X * 0.4).is_none());
    }

    #[test]
    fn a_hand_is_laid_along_what_is_round() {
        for side in 0..2 {
            let (mut world, skin) = crate::hands::built_in(side);
            let HandBones { hand, along, palm, .. } = skin.hand_bones(side).expect("a hand");
            let wrist = skin.bones[hand].rest;
            // a back, or an arm: off the palm, or in it
            for (radius, off) in [(0.25, 0.02), (0.25, -0.02), (0.09, 0.01)] {
                let felt = ball(radius, wrist + along * 0.07 + palm * (radius + 0.02 + off));
                let mut moves = vec![Mat4::IDENTITY; skin.bones.len()];
                skin.rest_hand(side, Mat4::IDENTITY, &mut moves, &felt, 1.0, Quat::IDENTITY);
                skin.pose(&mut world, &moves);
                let middle = wrist + along * 0.07 + palm * (radius + 0.02 + off);
                let gaps: Vec<f32> = world.mesh(skin.mesh).vertices.iter().map(|v| Vec3::from_array(v.pos).distance(middle) - radius).collect();
                let deepest = gaps.iter().copied().fold(f32::MAX, f32::min);
                let near = gaps.iter().filter(|g| **g < 0.006).count();
                assert!(deepest > -0.006, "side {side}, {radius} round: {deepest} in it");
                assert!(near * 12 > gaps.len(), "side {side}, {radius} round: {near} of {} on it", gaps.len());
            }
        }
    }

    #[test]
    fn an_arm_is_bent_out_of_what_it_was_through_and_a_head_turned() {
        let (mut world, (bones, rig)) = (World::new(), crate::body::tests::rig());
        let skin = Skin::new(&mut world, bones, Mesh::new(rig.rest, rig.faces, None), rig.pulls);
        // the elbow, at x 0.46 and 1.4 up, is in a ball
        let felt = ball(0.12, Vec3::new(0.46, 1.3, 0.0));
        let mut moves = vec![Mat4::IDENTITY; skin.bones.len()];
        skin.turn_off(&[1], Mat4::IDENTITY, &mut moves, &felt, 0.004, 1.0, Quat::IDENTITY);
        let deepest = |moves: &[Mat4]| {
            let points = skin.dots().iter().map(|d| d.shown(moves));
            points.filter_map(|p| felt.out(p)).map(|o| o.0).fold(f32::MAX, f32::min)
        };
        assert!(deepest(&vec![Mat4::IDENTITY; moves.len()]) < -0.05);
        assert!(deepest(&moves) > -0.008, "{}", deepest(&moves));
    }

    /// The bones of a trunk with two arms held out, and hands on them for it to know them by.
    fn arms() -> Vec<crate::Bone> {
        let mut bones = vec![crate::Bone { name: "Spine".into(), parent: None, rest: Vec3::Y }];
        for (name, out) in [("Left", 1.0), ("Right", -1.0)] {
            let mut bone = |part: String, parent: usize, x: f32, z: f32| {
                bones.push(crate::Bone { name: format!("{name}{part}"), parent: Some(parent), rest: Vec3::new(out * x, 1.4, z) });
                bones.len() - 1
            };
            let upper = bone("Arm".into(), 0, 0.16, 0.0);
            let fore = bone("ForeArm".into(), upper, 0.46, 0.0);
            let hand = bone("Hand".into(), fore, 0.74, 0.0);
            for (f, finger) in ["Thumb", "Index", "Middle", "Ring", "Pinky"].into_iter().enumerate() {
                (1..5).fold(hand, |from, k| bone(format!("Hand{finger}{k}"), from, 0.8 + 0.03 * k as f32, 0.06 - 0.02 * f as f32));
            }
        }
        bones
    }

    #[test]
    fn an_arm_goes_out_of_what_it_is_in_and_back_without_a_jump() {
        let bones = arms();
        // a sleeve on the left arm, 4 cm round
        let mut skin = Skin::of(0, bones, Vec::new(), Vec::new());
        let HandBones { upper, fore, hand, .. } = skin.hand_bones(0).expect("a hand");
        for (k, turn) in (0..58).flat_map(|k| (0..12).map(move |j| (k, j as f32 * 0.524))) {
            let (x, way) = (0.16 + 0.01 * k as f32, Vec3::new(0.0, turn.cos(), turn.sin()));
            let bone = if x < skin.bones[fore].rest.x { upper } else { fore };
            let at = Vec3::new(x, 1.4, 0.0) + way * 0.04;
            skin.rest.push(crate::Vertex { pos: at.to_array(), normal: way.to_array(), color: [1.0; 3], uv: [0.0; 2] });
            skin.pulls.push(([bone; 4], [1.0, 0.0, 0.0, 0.0]));
        }
        let (mut given, mut last) = (Given::default(), vec![Mat4::IDENTITY; skin.bones.len()]);
        let deepest = |felt: &Felt, moves: &[Mat4]| skin.dots().iter().filter_map(|d| felt.deep(d.shown(moves))).map(|d| d.0).fold(0.0, f32::max);
        for step in 0..120 {
            // a ball that comes up from under the arm, through it to where it is as much over it as under, and is gone
            let felt = ball(0.1, Vec3::new(0.55, 1.22 + 0.004 * step.min(45) as f32, if step < 70 { 0.0 } else { 2.0 }));
            let mut moves = vec![Mat4::IDENTITY; skin.bones.len()];
            let before = deepest(&felt, &moves);
            skin.lay_arm(0, Mat4::IDENTITY, &mut moves, &felt, 0.003, 0.0, &mut given);
            for bone in [upper, fore, hand] {
                let [a, b] = [&last, &moves].map(|m| skin.local(m, bone));
                assert!(a.angle_between(b) < QUICK * 1.1, "step {step}: {} in one", a.angle_between(b));
            }
            assert!(step >= 70 || deepest(&felt, &moves) < 0.012, "step {step}: {} in it, {before} before", deepest(&felt, &moves));
            last = moves;
        }
        assert!([upper, fore].iter().all(|&b| Quat::from_mat4(&last[b]).angle_between(Quat::IDENTITY) < 0.03), "back where the pose has it");
    }

    #[test]
    fn an_arm_that_has_lain_a_while_and_is_sent_to_and_fro_comes_to_rest_and_one_that_is_sent_once_goes() {
        let skin = Skin::of(0, arms(), Vec::new(), Vec::new());
        let HandBones { upper, .. } = skin.hand_bones(0).expect("a hand");
        let (mut given, mut last) = (Given::default(), vec![Mat4::IDENTITY; skin.bones.len()]);
        for step in 0..240 {
            // up in the one step and down in the next, and then up for good
            let way = if step >= 120 || step % 2 == 0 { 0.2 } else { -0.2 };
            let mut moves = vec![Mat4::IDENTITY; skin.bones.len()];
            skin.give_way(0, &mut moves, QUICK, 1.0, &mut given, |moves| {
                let to = Quat::from_rotation_z(way) * Quat::from_mat4(&moves[upper]).inverse();
                skin.swing(moves, upper, to);
                0.0
            });
            let went = skin.local(&last, upper).angle_between(skin.local(&moves, upper));
            assert!(!(90..120).contains(&step) || went < 0.005, "{went} in step {step}, and 0.4 as it is sent");
            last = moves;
        }
        let off = skin.local(&last, upper).angle_between(Quat::from_rotation_z(0.2));
        assert!(off < 0.01, "{off} from where it was sent for good");
    }

    #[test]
    fn an_upper_arm_goes_no_further_than_a_shoulder_lets_it() {
        let skin = Skin::of(0, arms(), Vec::new(), Vec::new());
        let moves = vec![Mat4::IDENTITY; skin.bones.len()];
        // its left is the way of X, so it faces the way of Z
        let faces = Vec3::new(1.0, 1.0, -1.0);
        for side in 0..2 {
            let out = 1.0 - side as f32 * 2.0;
            // out, ahead, up and hanging, and a little across and behind
            for free in [[out, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [-out * 0.6, 0.0, -0.8], [0.0, -0.8, 0.6]] {
                let way = (Vec3::from_array(free) * faces).normalize();
                assert!(skin.within_shoulder(side, &moves, way).distance(way) < 1e-5, "side {side}, {way}");
            }
            // straight behind, straight across and across the back it does not go
            for (never, by) in [([0.0, 0.0, 1.0], 50.0), ([-out, 0.0, -0.2], 25.0), ([-out * 0.7, -0.5, 0.5], 15.0)] {
                let way = (Vec3::from_array(never) * faces).normalize();
                let is = skin.within_shoulder(side, &moves, way);
                assert!(is.angle_between(way).to_degrees() > by, "side {side}, {way} to {is}");
            }
        }
    }
}
