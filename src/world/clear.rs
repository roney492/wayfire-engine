//! Bodies out of steep ground. Whatever pose a game gives a character on a slope or a face, no head,
//! hand, shin or foot of it goes into the hill: the trunk and the head are bent back from it, the
//! elbows and knees swing clear, and a hand or a foot that is still in it comes out along the way the
//! ground faces.

use std::f32::consts::TAU;

use super::*;
use crate::Skin;

/// Ground at least this steep somewhere near is looked at, in degrees: what is flatter only feet
/// touch, which `put_feet_down` sees to.
const STEEP: f32 = 27.0;
/// Skin no deeper than this is left where it is, in metres.
const SKIN: f32 = 0.002;
/// The most a trunk and a head are bent back, in radians, and a hand or a foot is moved, in metres.
const BENT: f32 = 0.8;
const MOVED: f32 = 0.8;
/// How much of what was done the frame before is still done, where it is not wanted any more.
const KEPT: f32 = 0.95;
/// The most an elbow or a knee is swung round in a frame, in radians.
const SWUNG: f32 = 0.12;
/// And the most in all: further would be through the body.
const ROUND: f32 = 1.3;
/// But a knee is a hinge: of one on their feet it goes no further round than a hip turns it.
const KNEE: f32 = 0.35;
/// The most a hand or a foot is lifted about what it is on in a frame, in metres.
const LIFT: f32 = 0.05;
/// And the most in all, of one who climbs.
const HELD: f32 = 0.04;
/// And the most it is turned in one, in radians.
const TURN: f32 = 0.15;

/// The ground close about a place, taken once to be asked much of: the same as `World::height_at`.
pub struct GroundNear {
    low: Vec2,
    step: f32,
    side: usize,
    heights: Vec<f32>,
}

impl GroundNear {
    pub(super) fn new(terrain: &Terrain, at: Vec3, reach: f32) -> GroundNear {
        let half = terrain.cells as f32 * terrain.cell * 0.5;
        // in pieces only if any of it is broken into them: the rest is flat from corner to corner
        let cell = |v: f32| (((v + half) / terrain.cell).max(0.0) as usize).min(terrain.cells - 1);
        let mut cells = (cell(at.z - reach)..=cell(at.z + reach)).flat_map(|j| (cell(at.x - reach)..=cell(at.x + reach)).map(move |i| (i, j)));
        let cuts = if cells.any(|(i, j)| terrain.broken(i, j)) { terrain.cuts() } else { 1 };
        let (step, by) = (terrain.cell / cuts as f32, terrain.cuts() / cuts);
        let first = |v: f32| ((v - reach + half) / step).floor() as isize;
        let (left, top) = (first(at.x), first(at.z));
        let low = Vec2::new(left as f32, top as f32) * step - half;
        let side = (2.0 * reach / step).ceil() as usize + 2;
        let last = (terrain.cells * cuts) as isize;
        let on = |k: isize| k.clamp(0, last) as usize * by;
        let heights = (0..side * side).map(|k| terrain.rock(on(left + (k % side) as isize), on(top + (k / side) as isize)).0).collect();
        GroundNear { low, step, side, heights }
    }

    /// The height at a place and how it rises along x and along z; past its edge, of the edge.
    fn at(&self, x: f32, z: f32) -> (f32, Vec2) {
        let top = self.side as f32 - 1.001;
        let (u, v) = (((x - self.low.x) / self.step).clamp(0.0, top), ((z - self.low.y) / self.step).clamp(0.0, top));
        let (i, j) = (u as usize, v as usize);
        let (u, v) = (u - i as f32, v - j as f32);
        let h = |i: usize, j: usize| self.heights[j * self.side + i];
        // the two triangles that the ground itself has there
        if u + v <= 1.0 {
            let (near, dx, dz) = (h(i, j), h(i + 1, j) - h(i, j), h(i, j + 1) - h(i, j));
            (near + dx * u + dz * v, Vec2::new(dx, dz) / self.step)
        } else {
            let (far, dx, dz) = (h(i + 1, j + 1), h(i + 1, j + 1) - h(i, j + 1), h(i + 1, j + 1) - h(i + 1, j));
            (far - dx * (1.0 - u) - dz * (1.0 - v), Vec2::new(dx, dz) / self.step)
        }
    }

    pub fn height_at(&self, x: f32, z: f32) -> f32 {
        self.at(x, z).0
    }

    /// How far a point is over the ground, less than nothing when it is under it, and the way out: for
    /// one under a ledge or a crest, through the side of that when it is nearer than the top.
    pub fn over(&self, p: Vec3) -> (f32, Vec3) {
        let (y, rise) = self.at(p.x, p.z);
        let mut way = Vec3::new(-rise.x, 1.0, -rise.y).normalize();
        let mut over = (p.y - y) * way.y;
        if over < 0.0 {
            for side in [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z] {
                for k in 1..=16 {
                    let far = k as f32 * 0.05;
                    // no nearer than that, whatever is there
                    if far >= -over {
                        break;
                    }
                    let at = p + side * far;
                    let to = at.with_y(self.height_at(at.x, at.z)) - p;
                    if to.length() < -over {
                        (over, way) = (-to.length(), to.normalize_or(way));
                    }
                }
            }
        }
        (over, way)
    }

    /// How steep it is at its steepest, as rise over run.
    fn steepest(&self) -> f32 {
        let h = |i: usize, j: usize| self.heights[j * self.side + i];
        let all = (0..self.side - 1).flat_map(|j| (0..self.side - 1).map(move |i| (i, j)));
        all.map(|(i, j)| Vec2::new(h(i + 1, j) - h(i, j), h(i, j + 1) - h(i, j)).length()).fold(0.0, f32::max) / self.step
    }
}

/// A point of a skin at rest, the bones that pull it, and how hard.
type Point = (Vec3, [usize; 4], [f32; 4]);

/// The parts of a skinned character that are kept out of the ground, for [`World::keep_out_of_ground`].
pub struct Flesh {
    /// The waist and the neck at rest.
    joints: [Vec3; 2],
    /// Of each bone: whether it is over the waist, and over the neck.
    over: Vec<[bool; 2]>,
    /// The skin of the trunk and that of the head, arms and legs aside.
    trunk: [Vec<Point>; 2],
    limbs: Vec<Arm>,
}

struct Arm {
    /// Of each bone: 1 goes with the upper part, 2 with the lower, 3 with the hand or foot, 0 with none.
    part: Vec<u8>,
    joints: [Vec3; 3],
    bones: [usize; 3],
    /// The skin of each part.
    skin: [Vec<Point>; 3],
    /// Whether it is a leg: it hangs from under the waist.
    leg: bool,
}

impl Flesh {
    /// Of a skin whose hips and neck begin at these bones, and whose arms and legs each have an upper
    /// part, a lower part and a hand or foot that begin at such. Call it after `Skin::transform`.
    pub fn of(skin: &Skin, [hips, neck]: [usize; 2], limbs: &[[usize; 3]]) -> Flesh {
        let parent = |b: usize| skin.bones[b].parent;
        // the lowest bone of the back
        let mut waist = neck;
        while let Some(up) = parent(waist).filter(|&up| up != hips) {
            waist = up;
        }
        let mut over: Vec<[bool; 2]> = Vec::new();
        for (b, bone) in skin.bones.iter().enumerate() {
            let above = bone.parent.map_or([false; 2], |p| over[p]);
            over.push([above[0] || b == waist, above[1] || b == neck]);
        }
        let parts: Vec<Vec<u8>> = limbs
            .iter()
            .map(|bones| {
                let mut part = vec![0u8; skin.bones.len()];
                for (b, bone) in skin.bones.iter().enumerate() {
                    let own = bones.iter().position(|&own| own == b).map(|k| k as u8 + 1);
                    part[b] = own.or(bone.parent.map(|p| part[p])).unwrap_or(0);
                }
                part
            })
            .collect();
        let strongest = |w: &[f32; 4]| (1..4).fold(0, |best, k| if w[k] > w[best] { k } else { best });
        let foot: Vec<bool> = (0..skin.bones.len()).map(|b| limbs.iter().zip(&parts).any(|(l, part)| part[b] == 3 && parent(l[0]).is_none_or(|b| !over[b][0]))).collect();
        let mut middle = vec![(Vec3::ZERO, 0.0f32); skin.bones.len()];
        for (v, (by, w)) in skin.rest.iter().zip(&skin.pulls) {
            let middle = &mut middle[by[strongest(w)]];
            *middle = (middle.0 + Vec3::from_array(v.pos), middle.1 + 1.0);
        }
        // one point for each few centimetres of the skin of each bone, a hand's closer together: of a foot the
        // one that stands out the most, or the heel that goes into the ground first may be none of them
        let mut few: std::collections::BTreeMap<(usize, [i32; 3]), (f32, Point)> = Default::default();
        for (v, &(by, w)) in skin.rest.iter().zip(&skin.pulls) {
            let (p, bone) = (Vec3::from_array(v.pos), by[strongest(&w)]);
            let apart = if parts.iter().any(|part| part[bone] == 3) { 0.012 } else { 0.024 };
            let cell = (p / apart).floor().to_array().map(|c| c as i32);
            let out = if foot[bone] { p.distance(middle[bone].0 / middle[bone].1) } else { 0.0 };
            if few.get(&(bone, cell)).is_none_or(|(far, _)| out > *far) {
                few.insert((bone, cell), (out, (p, by, w)));
            }
        }
        let of = |own: &dyn Fn(usize) -> bool| few.iter().filter(|((b, _), _)| own(*b)).map(|(_, (_, p))| *p).collect::<Vec<Point>>();
        let bare = |b: usize| parts.iter().all(|part| part[b] == 0);
        let rest = |b: usize| skin.bones[b].rest;
        Flesh {
            joints: [rest(waist), rest(neck)],
            trunk: [of(&|b| bare(b) && !over[b][1]), of(&|b| bare(b) && over[b][1])],
            limbs: limbs
                .iter()
                .zip(&parts)
                .map(|(&bones, part)| Arm {
                    part: part.clone(),
                    joints: bones.map(rest),
                    bones,
                    leg: parent(bones[0]).is_none_or(|b| !over[b][0]),
                    skin: [1, 2, 3].map(|k| of(&|b| part[b] == k)),
                })
                .collect(),
            over,
        }
    }
}

/// What was done to one body to have it out of the ground: how far it went, how its back and its head
/// were turned, and for each arm and leg how far the hand or foot went, how far it was lifted about
/// what it is on, which of its skin that is, how far the elbow or knee was pushed, how far
/// round that has swung it, and how the hand or foot is turned.
#[derive(Clone)]
struct Done {
    body: Vec3,
    turns: [Quat; 2],
    limbs: Vec<(Vec3, Vec3, Option<usize>, Vec3, f32, Quat)>,
}

/// The same as last done, and the frame before that.
#[derive(Default)]
pub(crate) struct Kept {
    frame: u64,
    now: Option<Done>,
    before: Option<Done>,
}

/// The deepest of some skin: how deep, the way out, and where it is.
fn deepest(ground: &GroundNear, moves: &[Mat4], skin: &[Point]) -> Option<(f32, Vec3, Vec3)> {
    let mut found: Option<(f32, Vec3, Vec3)> = None;
    for (p, by, w) in skin {
        let p: Vec3 = (0..4).filter(|&k| w[k] > 0.0).map(|k| moves[by[k]].transform_point3(*p) * w[k]).sum();
        // (it is no deeper than it is under what is right above it)
        if ground.height_at(p.x, p.z) - p.y <= found.map_or(0.0, |f| f.0) {
            continue;
        }
        let (over, way) = ground.over(p);
        if -over > found.map_or(SKIN, |f| f.0) {
            found = Some((-over, way, p));
        }
    }
    found
}

fn shown(moves: &[Mat4], (p, by, w): &Point) -> Vec3 {
    (0..4).map(|k| moves[by[k]].transform_point3(*p) * w[k]).sum()
}

/// What of a hand or a foot is on the ground, or in it: what was, while it still is, or the nearest or
/// the deepest of its skin; none when it is in the air.
fn touching(ground: &GroundNear, moves: &[Mat4], skin: &[Point], was: Option<usize>) -> Option<usize> {
    let over = |k: usize| ground.over(shown(moves, &skin[k])).0;
    let nearest = || (0..skin.len()).map(|k| (over(k), k)).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|a| a.0 < 0.03);
    was.filter(|&k| over(k) < 0.05).or_else(|| nearest().map(|a| a.1))
}

/// Turned about a point.
fn about(from: Vec3, to: Vec3, turn: Quat) -> Mat4 {
    Mat4::from_translation(to) * Mat4::from_quat(turn) * Mat4::from_translation(-from)
}

impl World {
    /// The ground within `reach` metres of a place, to be asked many times over; none where there is none.
    pub fn ground_near(&self, at: Vec3, reach: f32) -> Option<GroundNear> {
        self.terrain.as_ref().map(|t| GroundNear::new(t, at, reach))
    }

    /// `moves`, where each bone of a skinned character is taken from rest (`Skin::bend`), with its body
    /// out of the ground wherever that is steep, whatever the pose had it do and whoever it is: done to
    /// a pose after `put_feet_down`. `at` is what its model is drawn at. One who swims or rides is
    /// left as they are. Gives how far any of it is in the ground still, in metres.
    pub fn keep_out_of_ground(&mut self, name: &str, flesh: &Flesh, at: Mat4, moves: &mut [Mat4]) -> f32 {
        if self.far_off(at.w_axis.truncate()) {
            return 0.0;
        }
        let nothing = Done { body: Vec3::ZERO, turns: [Quat::IDENTITY; 2], limbs: vec![Default::default(); flesh.limbs.len()] };
        let middle = (at * moves[0]).transform_point3(flesh.joints[0]);
        let free = self.swimming(name).is_some() || self.riding(name).is_some();
        let ground = self.ground_near(middle, 1.5).filter(|ground| !free && ground.steepest() >= STEEP.to_radians().tan());
        let Some(ground) = ground else {
            // (so that it is come to by degrees when they get to where it is steep)
            self.kept_out.insert(name.into(), Kept { frame: self.frame, now: Some(nothing), before: None });
            return 0.0;
        };
        let mut now: Vec<Mat4> = moves.iter().map(|&m| at * m).collect();
        let hands: Vec<[Vec3; 3]> = flesh.limbs.iter().map(|l| std::array::from_fn(|k| now[l.bones[k]].transform_point3(l.joints[k]))).collect();
        // what was done the frame before, unless they were somewhere else; posed twice in a frame, only
        // the last is seen
        let mut kept = self.kept_out.remove(name).unwrap_or_default();
        if kept.frame != self.frame {
            kept.before = if kept.frame + 1 == self.frame { kept.now.take() } else { None };
            kept.frame = self.frame;
        }
        // (at first there is nothing to go on from, and it is all done at once)
        let (swung, lifts, turns) = if kept.before.is_some() { (SWUNG, LIFT, TURN) } else { (TAU, MOVED, TAU) };
        // one who climbs keeps hold: the body comes off the ground sooner than a hand off its hold
        let most = if self.climbing(name).is_some() { HELD } else { MOVED };
        let knees = if self.climbing(name).is_some() { ROUND } else { KNEE };
        let mut done = kept.before.clone().filter(|d| d.limbs.len() == flesh.limbs.len()).unwrap_or(nothing);
        done.body *= KEPT;
        done.turns = done.turns.map(|turn| Quat::IDENTITY.slerp(turn, KEPT));
        for (to, lifted, _, out, ..) in &mut done.limbs {
            (*to, *lifted, *out) = (*to * KEPT, *lifted * KEPT, *out * KEPT);
        }
        // a hand or a foot that is on the ground turns about what of it is, when its limb is lifted
        let holds: Vec<Option<Vec3>> = flesh
            .limbs
            .iter()
            .zip(&mut done.limbs)
            .map(|(l, done)| {
                done.2 = touching(&ground, &now, &l.skin[2], done.2);
                done.2.map(|k| shown(&now, &l.skin[2][k]))
            })
            .collect();
        let joint = |now: &[Mat4], k: usize| {
            let bone = flesh.over.iter().position(|o| o[k]).expect("it has a back and a neck");
            now[bone].transform_point3(flesh.joints[k])
        };
        let mut moved = false;
        if done.body.length() > 1e-4 {
            moved = true;
            now.iter_mut().for_each(|m| *m = Mat4::from_translation(done.body) * *m);
        }
        for k in 0..2 {
            if done.turns[k].w.abs() < 0.999999 {
                moved = true;
                let from = joint(&now, k);
                let take = about(from, from, done.turns[k]);
                now.iter_mut().zip(&flesh.over).filter(|(_, over)| over[k]).for_each(|(m, _)| *m = take * *m);
            }
        }
        // the hips are lifted off it; the back is bent from it about the waist, and the head about the
        // neck, and what one cannot do the next below has to
        let mut sunk = 0.0;
        for again in 0..8 {
            for _ in 0..10 {
                let head = deepest(&ground, &now, &flesh.trunk[1]).map(|d| (d, 1));
                let Some(((deep, way, p), part)) = head.or_else(|| deepest(&ground, &now, &flesh.trunk[0]).map(|d| (d, 0))) else { break };
                moved = true;
                let bends = (0..=part).rev().find(|&k| {
                    let arm = p - joint(&now, k);
                    done.turns[k].angle_between(Quat::IDENTITY) < BENT * 0.75 && arm.reject_from_normalized(way).length() > 0.05
                });
                if let Some(k) = bends {
                    let from = joint(&now, k);
                    let arm = p - from;
                    let level = arm.reject_from_normalized(way);
                    let by = (deep / level.length()).min(0.25);
                    let turn = Quat::from_axis_angle(level.cross(way).normalize(), by);
                    done.turns[k] = (turn * done.turns[k]).normalize();
                    let take = about(from, from, turn);
                    now.iter_mut().zip(&flesh.over).filter(|(_, over)| over[k]).for_each(|(m, _)| *m = take * *m);
                } else {
                    done.body += way * deep;
                    let take = Mat4::from_translation(way * deep);
                    now.iter_mut().for_each(|m| *m = take * *m);
                }
            }
            let mut left: Option<(f32, Vec3)> = None;
            for (k, (limb, &[root, knee, end])) in flesh.limbs.iter().zip(&hands).enumerate() {
                let hold = holds[k];
                let (by, lifted, _, pushed, swung_by, turned_by) = &mut done.limbs[k];
                let (before, was_lifted, was_turned) = (*swung_by, *lifted, *turned_by);
                let mut to = end + *by;
                let from = now[limb.bones[0]].transform_point3(limb.joints[0]);
                // hands and feet stay where they were, though the body has moved
                let begun = now.clone();
                let (long, was) = ((root.distance(knee), knee.distance(end)), knee + (from - root) * 0.5);
                let mut out = was + *pushed;
                let mut turned = moved || by.length() + lifted.length() + pushed.length() > 1e-4 || was_turned.w.abs() < 0.99999;
                moved |= turned;
                // nor is a hand turned over what it is on in one
                let lift = |by: Vec3| (was_lifted + (by - was_lifted).clamp_length_max(lifts)).clamp_length_max(most);
                let mut clear = false;
                for round in 0..10 {
                    if turned {
                        let turn = hold.map_or(Quat::IDENTITY, |h| {
                            Quat::from_rotation_arc((end - h).normalize_or(Vec3::Y), (end + *lifted - h).normalize_or(Vec3::Y))
                        });
                        let turn = was_turned.slerp(turn, (turns / was_turned.angle_between(turn).max(1e-4)).min(1.0));
                        *turned_by = turn;
                        let wrist = hold.map_or(to + *lifted, |h| to + (h - end) + turn * (end - h));
                        let along = (wrist - from).normalize_or(Vec3::NEG_Y);
                        #[allow(unused_assignments)] // what is read is what the closure below sets
                        let mut pole = Vec3::ZERO;
                        let (bent, stop) = stand::reaches(from, wrist, long, {
                            // an elbow or a knee is swung round no quicker than one is
                            let given = (was - from).reject_from_normalized(along);
                            let wanted = (out - from).reject_from_normalized(along);
                            let round = given.cross(wanted).dot(along).atan2(given.dot(wanted));
                            let round = [round - TAU, round, round + TAU].into_iter().min_by(|a, b| (a - before).abs().total_cmp(&(b - before).abs()));
                            *swung_by = round.unwrap_or(before).clamp(before - swung, before + swung);
                            let most = if limb.leg { knees } else { ROUND };
                            *swung_by = swung_by.clamp(-most, most);
                            pole = Quat::from_axis_angle(along, *swung_by) * given;
                            pole
                        });
                        let own = |k: usize| begun[limb.bones[k]];
                        let at = |k: usize| own(k).transform_point3(limb.joints[k]);
                        let swung = |a: Vec3, b: Vec3| Quat::from_rotation_arc(a.normalize_or(Vec3::NEG_Y), b.normalize_or(Vec3::NEG_Y));
                        let joints = [at(0), at(1), at(2)];
                        let off = (joints[1] - joints[0]).reject_from_normalized((joints[2] - joints[0]).normalize_or(Vec3::NEG_Y));
                        // a kneecap goes with its knee; an all but straight leg has none to follow
                        let [upper, lower] = match limb.leg && off.length() > 0.01 {
                            true => stand::hinged(joints, [from, bent, stop], [off, pole]),
                            false => [swung(joints[1] - joints[0], bent - from), swung(joints[2] - joints[1], stop - bent)],
                        };
                        let takes = [about(joints[0], from, upper), about(joints[1], bent, lower), about(joints[2], stop, turn)];
                        for (b, &part) in limb.part.iter().enumerate().filter(|(_, part)| **part > 0) {
                            now[b] = takes[part as usize - 1] * begun[b];
                        }
                        to += stop - wrist;
                    }
                    let found = [0, 1, 2].map(|k| deepest(&ground, &now, &limb.skin[k]));
                    if found.iter().all(|f| f.is_none()) {
                        clear = true;
                        break;
                    }
                    (moved, turned) = (true, true);
                    if let Some((deep, way, p)) = found[0] {
                        out += way * (deep / (p.distance(from) / long.0).clamp(0.3, 1.0));
                        if round > 4 {
                            *lifted = lift(*lifted + way * deep);
                        }
                    }
                    if let Some((deep, way, p)) = found[1] {
                        out += way * (deep / (p.distance(end) / long.1).clamp(0.3, 1.0));
                        // what the elbow or the knee cannot do, the hand or the foot has to
                        if round > 2 {
                            *lifted = lift(*lifted + way * deep);
                        }
                    }
                    if let Some((deep, way, _)) = found[2] {
                        to += way * deep;
                    }
                    to = end + (to - end).clamp_length_max(MOVED);
                }
                if !turned {
                    (*swung_by, *turned_by) = (0.0, Quat::IDENTITY);
                }
                (*by, *pushed) = (to - end, (out - was).clamp_length_max(MOVED));
                if clear {
                    continue;
                }
                let still = limb.skin.iter().filter_map(|skin| deepest(&ground, &now, skin)).map(|(deep, way, _)| (deep, way));
                left = left.into_iter().chain(still).max_by(|a, b| a.0.total_cmp(&b.0));
            }
            // what no limb can reach out of, the whole body comes off for
            sunk = left.map_or(0.0, |l| l.0);
            let Some((deep, way)) = left.filter(|l| again < 7 && l.0 > 2.0 * SKIN) else { break };
            done.body += way * deep;
            let take = Mat4::from_translation(way * deep);
            now.iter_mut().for_each(|m| *m = take * *m);
        }
        kept.now = Some(done);
        self.kept_out.insert(name.into(), kept);
        if moved {
            let into = at.inverse();
            moves.iter_mut().zip(&now).for_each(|(m, now)| *m = into * *now);
        }
        // (one who was not touched has no more of them in it than that)
        let trunk = flesh.trunk.iter().filter(|_| moved).filter_map(|skin| deepest(&ground, &now, skin));
        trunk.fold(sunk, |far, d| far.max(d.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Bone;
    use crate::body::tests::{Rigged, tube};

    /// Somebody of tubes: hips, a back, a head, two arms and two legs, their soles at 0 and facing -Z.
    fn person(world: &mut World) -> (Skin, Flesh, Vec<Leg>) {
        let mut rig = Rigged::default();
        let mut bones: Vec<Bone> = Vec::new();
        let mut bone = |name: &str, parent: Option<usize>, x: f32, y: f32, z: f32| {
            bones.push(Bone { name: name.into(), parent, rest: Vec3::new(x, y, z) });
        };
        bone("Hips", None, 0.0, 0.95, 0.0);
        bone("Spine", Some(0), 0.0, 1.05, 0.0);
        bone("Neck", Some(1), 0.0, 1.5, 0.0);
        for (side, x) in [(0, -1.0f32), (1, 1.0)] {
            bone("Arm", Some(1), 0.2 * x, 1.42, 0.0);
            bone("ForeArm", Some(3 + side * 3), 0.24 * x, 1.14, 0.01);
            bone("Hand", Some(4 + side * 3), 0.26 * x, 0.88, 0.0);
        }
        for (side, x) in [(0, -1.0f32), (1, 1.0)] {
            bone("Leg", Some(0), 0.1 * x, 0.92, 0.0);
            bone("Shin", Some(9 + side * 3), 0.1 * x, 0.5, -0.01);
            bone("Foot", Some(10 + side * 3), 0.1 * x, 0.09, 0.0);
        }
        let at = |k: usize| bones[k].rest;
        tube(&mut rig, 0, at(0), at(1), 0.13);
        tube(&mut rig, 1, at(1), at(2), 0.13);
        tube(&mut rig, 2, Vec3::Y * 1.52, Vec3::Y * 1.72, 0.09);
        for side in 0..2 {
            let (arm, leg) = (3 + side * 3, 9 + side * 3);
            tube(&mut rig, arm, at(arm), at(arm + 1), 0.045);
            tube(&mut rig, arm + 1, at(arm + 1), at(arm + 2), 0.04);
            tube(&mut rig, arm + 2, at(arm + 2), at(arm + 2) - Vec3::Y * 0.17, 0.03);
            tube(&mut rig, leg, at(leg), at(leg + 1), 0.06);
            tube(&mut rig, leg + 1, at(leg + 1), at(leg + 2), 0.05);
            let x = at(leg + 2).x;
            tube(&mut rig, leg + 2, Vec3::new(x, 0.04, 0.08), Vec3::new(x, 0.04, -0.18), 0.04);
        }
        let mesh = Mesh::new(rig.rest.clone(), rig.faces.clone(), None);
        let skin = Skin::new(world, bones, mesh, rig.pulls);
        let flesh = Flesh::of(&skin, [0, 2], &[[3, 4, 5], [6, 7, 8], [9, 10, 11], [12, 13, 14]]);
        let legs = [[9, 10, 11], [12, 13, 14]].map(|leg| Leg::of(&skin, leg).expect("a boot"));
        (skin, flesh, legs.into())
    }

    /// Player and villager go up a wet bank one just needs hands on, and up faces of 50 and 70 degrees,
    /// in whatever pose: bent double, head down, knees and hands before them.
    #[test]
    fn nobody_has_any_part_of_them_in_a_steep_slope() {
        for degrees in [36.0f32, 41.0, 50.0, 70.0] {
            let mut world = World::new();
            let rise = degrees.to_radians().tan();
            world.set_terrain(Terrain::from_fn(64, 2.0, move |_, z| ((z - 2.0) * rise).clamp(0.0, 40.0)));
            world.add_player(Vec3::ZERO, 0.0);
            world.add_walker("anna", Vec3::new(3.0, 0.0, 0.0), 0.0);
            let (skin, flesh, legs) = person(&mut world);
            let (mut seen, mut was_in, mut worst) = (0, 0.0f32, (0.0f32, String::new()));
            for step in 0..1200 {
                world.steer("anna", Steer { go: Vec3::Z, ..Default::default() });
                world.step(&Input { forward: 1.0, ..Input::default() });
                for name in ["player", "anna"] {
                    let m = world.walker_motion(name).unwrap();
                    if m.feet.y < 1.5 || m.feet.y > 36.0 {
                        continue;
                    }
                    let at = Mat4::from_rotation_translation(Quat::from_rotation_y(m.facing + std::f32::consts::PI), m.feet);
                    let wave = |by: f32, from: f32, to: f32| from + (to - from) * ((step as f32 * by).sin() * 0.5 + 0.5);
                    // bowed towards the face, arms and knees out in front, the head up or down
                    let mut turns = vec![Quat::from_rotation_x(-wave(0.013, 0.0, 0.4)), Quat::from_rotation_x(-wave(0.021, 0.0, 0.7)), Quat::from_rotation_x(wave(0.033, -0.6, 0.6))];
                    for by in [0.017, 0.023] {
                        turns.extend([wave(by, 0.2, 2.2), wave(by * 1.7, 0.0, 1.2), wave(by * 2.3, -0.5, 0.5)].map(Quat::from_rotation_x));
                    }
                    for by in [0.019, 0.027] {
                        turns.extend([wave(by, 0.0, 1.4), -wave(by * 1.3, 0.0, 1.5), wave(by * 2.1, -0.4, 0.6)].map(Quat::from_rotation_x));
                    }
                    let mut moves: Vec<Mat4> = Vec::new();
                    for (bone, turn) in skin.bones.iter().zip(turns) {
                        let above = bone.parent.map_or(Mat4::IDENTITY, |p| moves[p]);
                        moves.push(above * Mat4::from_translation(bone.rest) * Mat4::from_quat(turn) * Mat4::from_translation(-bone.rest));
                    }
                    let deep = |world: &World, moves: &[Mat4]| {
                        let ground = world.ground_near(m.feet + Vec3::Y, 2.5).unwrap();
                        let each = skin.rest.iter().zip(&skin.pulls).map(|(v, (by, _))| {
                            let p = (at * moves[by[0]]).transform_point3(Vec3::from_array(v.pos));
                            (-ground.over(p).0, by[0])
                        });
                        each.max_by(|a, b| a.0.total_cmp(&b.0)).unwrap()
                    };
                    let shown = step >= 240 && step % 6 == 0;
                    if shown {
                        seen += 1;
                        was_in = was_in.max(deep(&world, &moves).0);
                    }
                    world.put_feet_down(name, &legs, at, &mut moves);
                    world.keep_out_of_ground(name, &flesh, at, &mut moves);
                    if !shown {
                        continue;
                    }
                    let (far, bone) = deep(&world, &moves);
                    if far > worst.0 {
                        worst = (far, format!("{name}'s {} at step {step}", skin.bones[bone].name));
                    }
                    // and they are in one piece
                    for (b, bone) in skin.bones.iter().enumerate().skip(1) {
                        let ends = [b, bone.parent.unwrap()].map(|k| moves[k].transform_point3(bone.rest));
                        assert!(ends[0].distance(ends[1]) < 0.003, "{degrees} degrees, step {step}: {} comes off", bone.name);
                    }
                }
            }
            println!("{degrees} degrees: {was_in:.3} m in as posed, {:.4} at most as shown, {} ({seen} seen)", worst.0, worst.1);
            assert!(seen > 60 && was_in > 0.1, "{degrees} degrees: it shows nothing");
            assert!(worst.0 < 0.02, "{degrees} degrees: {} is {:.3} m in the ground", worst.1, worst.0);
        }
    }

    #[test]
    fn ground_near_is_the_ground() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(32, 2.0, |x, z| (z * 1.3).max(0.0) + x * 0.2));
        let near = world.ground_near(Vec3::new(1.3, 0.0, 0.7), 1.5).unwrap();
        for k in 0..900 {
            let (x, z) = (1.3 - 1.5 + (k % 30) as f32 * 0.1, 0.7 - 1.5 + (k / 30) as f32 * 0.1);
            let (a, b) = (near.height_at(x, z), world.height_at(x, z).unwrap());
            assert!((a - b).abs() < 2e-3, "at {x}, {z}: {a} and {b}");
        }
    }
}
