//! Getting up as somebody was recorded doing it: over on to their front, both hands flat on the ground
//! and their weight on them, a foot under them, and up. What of them is on the ground in the recording
//! stays where it is put down, on whatever ground is there.

use super::*;
use crate::Skin;
use crate::world::stand::{hinged, reaches, within};

/// One who turns over: their arms before the chest, and their legs together.
const TUCKED: Stance = Stance { lean: 0.0, curl: 0.0, nod: 0.0, arm: [0.3, -0.75, 0.6], roll: 0.0, elbow: 118.0, thigh: [0.04, -1.0, 0.05], knee: 12.0, flat: false };
/// Seconds of finding their hands' places, and of turning over all the way as well.
const SETTLES: f32 = 0.4;
const TURNS: f32 = 0.8;
/// For somebody 1.76 m tall: nearer the ground than this a hand or a foot is on it, if it goes slower
/// than so many metres a second; and seconds of coming down on to it, and off it again.
const DOWN: f32 = 0.07;
const SLOW: f32 = 0.5;
const LANDS: f32 = 0.16;

/// One moment of it, the ground at nought, and each bone on its link.
struct Moment {
    hips: Pose,
    on: Vec<Quat>,
    keep: Vec<Mat4>,
}

/// A hand or a foot: its limb from the shoulder or the hip down, and at each moment where on the ground
/// it is put, and how far it is.
struct End {
    limb: [usize; 3],
    put: Vec<(Vec3, f32)>,
}

pub(super) struct Recorded {
    moments: Vec<Moment>,
    ends: Vec<End>,
    /// How they lay, and what turns their hips from there to how it begins.
    lay: Moment,
    tucked: Vec<Quat>,
    turns: Vec3,
    /// How far that takes them along the ground, and what faces the recording their way.
    goes: Vec3,
    faced: Quat,
    /// Seconds until it begins.
    over: f32,
    /// How the ground under them faces.
    ground: Vec3,
    /// How many hands are on it now.
    pub(super) bears: usize,
}

/// The same bone between two moments.
fn mix(a: &Mat4, b: &Mat4, t: f32) -> Mat4 {
    let ((s, r, p), (to_s, to_r, to_p)) = (a.to_scale_rotation_translation(), b.to_scale_rotation_translation());
    Mat4::from_scale_rotation_translation(s.lerp(to_s, t), r.slerp(to_r, t), p.lerp(to_p, t))
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Skin {
    /// `World::get_up` by a recording: `moments` of it evenly over so many `seconds`, each as `bend`
    /// takes them, from lying on the front, or near it, to standing. They turn over on to their front
    /// for it first, and that takes up to a second more. One who does not lie, or goes on four legs,
    /// gets up as by `World::get_up`.
    pub fn get_up(&self, world: &mut World, name: &str, seconds: f32, moments: &[Vec<Mat4>]) -> bool {
        let moments: Vec<Vec<Mat4>> = moments.iter().map(|m| m.iter().map(|&m| m * self.by).collect()).collect();
        world.gets_up(name, None, seconds, &moments)
    }
}

impl Doll {
    fn is_arm(&self, i: usize) -> bool {
        matches!(self.build.links[i].role, Role::Arm | Role::Forearm | Role::Hand)
    }

    fn is_limb(&self, i: usize) -> bool {
        self.is_arm(i) || matches!(self.build.links[i].role, Role::Thigh | Role::Shin | Role::Foot)
    }

    /// How low one link is over a plane.
    fn low(&self, i: usize, at: Pose, (ground, faces): (Vec3, Vec3)) -> f32 {
        self.flesh[i].iter().map(|&(a, b, r)| (at * a - ground).dot(faces).min((at * b - ground).dot(faces)) - r).fold(f32::MAX, f32::min)
    }

    /// How low the arms are over a plane, and all the rest of them.
    fn lows(&self, poses: &[Pose], plane: (Vec3, Vec3)) -> [f32; 2] {
        let mut lows = [f32::MAX; 2];
        for (i, &at) in poses.iter().enumerate() {
            let low = &mut lows[usize::from(self.is_arm(i))];
            *low = low.min(self.low(i, at, plane));
        }
        lows
    }

    /// What they get up by, if they lie; `scale` is from the mesh to the world.
    fn recorded(&self, moves: &[Vec<Mat4>], scale: f32, seconds: f32) -> Option<Recorded> {
        let head = self.lies().rotation * Vec3::Y;
        if !self.build.upright || head.y > 0.8 || moves.len() < 2 || moves.iter().any(|m| m.len() < self.build.of.len()) {
            return None;
        }
        let read = |moves: &Vec<Mat4>| {
            // (each as it is drawn, and not as its elbows and knees tell it, as in `Build::read`: that may be
            // half a turn about the limb from one moment to the next, and there is nothing to turn between)
            let drawn: Vec<Mat4> = moves.iter().map(|&m| Mat4::from_scale(Vec3::splat(scale)) * m).collect();
            let links = &self.build.links;
            let at = |l: &Link| Pose::from_parts(drawn[l.bone].transform_point3(l.joint), drawn[l.bone].to_scale_rotation_translation().1.normalize());
            let poses: Vec<Pose> = links.iter().map(at).collect();
            let keep = drawn.iter().zip(&self.build.of).map(|(by, &l)| poses[l].to_mat4().inverse() * *by).collect();
            let on = (0..poses.len()).map(|i| poses[links[i].above].rotation.inverse() * poses[i].rotation).collect();
            Moment { hips: poses[0], on, keep }
        };
        let moments: Vec<Moment> = moves.iter().map(read).collect();
        let step = seconds / (moments.len() - 1) as f32;
        let ends = self.puts_down(&moments, step);
        let lay = Moment { hips: self.poses[0], on: self.turned(), keep: self.keep.clone() };
        Some(Recorded { moments, ends, lay, tucked: self.build.stance(&TUCKED, 0.0).1, turns: Vec3::ZERO, goes: Vec3::ZERO, faced: Quat::IDENTITY, over: 0.0, ground: Vec3::Y, bears: 0 })
    }

    /// Where each hand and foot is on the ground in a recording with `step` seconds between two moments.
    fn puts_down(&self, moments: &[Moment], step: f32) -> Vec<End> {
        let links = &self.build.links;
        let tall = self.build.tall * self.keep[links[0].bone].x_axis.truncate().length() / 1.76;
        let placed: Vec<Vec<Pose>> = moments.iter().map(|m| self.placed(m.hips, &m.on)).collect();
        let floor: Vec<f32> = placed.iter().map(|p| self.lows(p, (Vec3::ZERO, Vec3::Y))[0]).collect();
        let ends = (1..links.len()).filter(|&i| matches!(links[i].role, Role::Hand | Role::Foot));
        let ends = ends.map(|i| (i, [links[links[i].above].above, links[i].above, i])).filter(|(_, limb)| limb[0] != 0);
        let ends = ends.map(|(i, limb)| {
            let at: Vec<Vec3> = placed.iter().map(|p| p[i].translation).collect();
            let over = |k: usize| {
                let of = self.flesh[i].iter().map(|&(a, b, r)| (placed[k][i] * a).y.min((placed[k][i] * b).y) - r);
                of.fold(f32::MAX, f32::min) - floor[k]
            };
            let down: Vec<bool> = (0..at.len())
                .map(|k| {
                    let (a, b) = (k.saturating_sub(1), (k + 1).min(at.len() - 1));
                    over(k) < DOWN * tall && at[a].distance(at[b]) < SLOW * tall * step * (b - a) as f32
                })
                .collect();
            // from when to when it is, and the middle of where
            let mut held: Vec<(usize, usize, Vec3)> = Vec::new();
            for k in (0..at.len()).filter(|&k| down[k]) {
                match held.last_mut() {
                    // (a moment's doubt is no step)
                    Some(last) if (k - last.1) as f32 * step < 0.15 => last.1 = k,
                    _ => held.push((k, k, Vec3::ZERO)),
                }
            }
            for (from, to, middle) in &mut held {
                *middle = at[*from..=*to].iter().sum::<Vec3>() / (*to + 1 - *from) as f32;
            }
            let put = (0..at.len()).map(|k| {
                let far = |&(from, to, _): &(usize, usize, Vec3)| from.saturating_sub(k).max(k.saturating_sub(to));
                let Some(n) = (0..held.len()).min_by_key(|&n| far(&held[n])) else { return (at[k], 0.0) };
                // (half way to where it is put next it is on its way there)
                let gap = |n: usize| (held[n + 1].0 - held[n].1) as f32 * 0.5;
                let room = if k > held[n].1 && n + 1 < held.len() { gap(n) } else if k < held[n].0 && n > 0 { gap(n - 1) } else { f32::MAX };
                (held[n].2, smooth(1.0 - far(&held[n]) as f32 / (LANDS / step).min(room).max(1.0)))
            });
            End { limb, put: put.collect() }
        });
        ends.collect()
    }
}

impl Recorded {
    /// How far turned over they are at `t`, and the moments to be between, and how far.
    fn at(&self, t: f32, end: f32) -> (f32, usize, f32) {
        let over = smooth(t / self.over);
        let k = ((t - self.over) / (end - self.over)).clamp(0.0, 1.0) * (self.moments.len() - 1) as f32;
        let first = (k as usize).min(self.moments.len() - 2);
        (over, first, k - first as f32)
    }
}

impl World {
    /// Ready one who is to get up by a recording, if they lie and there is room for it: how, the seconds
    /// it takes them, where their feet are at the end of it, and where they then stand.
    pub(super) fn begins(&self, doll: &Doll, moves: &[Vec<Mat4>], scale: f32, seconds: f32) -> Option<(Recorded, f32, [Vec3; 2])> {
        let mut by = doll.recorded(moves, scale, seconds)?;
        let hips = doll.poses[0].translation;
        let (ground, faces) = self.lying_on(hips);
        let tilt = Quat::from_rotation_arc(Vec3::Y, faces);
        let up = |turn: Quat| turn * doll.build.front * Vec3::Y;
        let yaw = |v: Vec3| v.x.atan2(v.z);
        let head = up(doll.poses[0].rotation);
        let first = by.moments[0].hips;
        let round = |k: usize, n: usize| Quat::from_rotation_y(k as f32 / n as f32 * std::f32::consts::TAU);
        // as they lie if that will do, or else with their head another way, or shifted along the ground
        let mut ways: Vec<(f32, Quat, Vec3)> = Vec::new();
        for turn in [0.0f32, 0.5, -0.5, 1.0, -1.0, 1.6, -1.6, 2.4, -2.4, std::f32::consts::PI] {
            let faced = Quat::from_rotation_y(yaw(head) - yaw(up(first.rotation)) + turn);
            ways.push((turn.abs(), faced, Vec3::ZERO));
            ways.extend([0.25, 0.5, 0.8].iter().flat_map(|&far| (0..8).map(move |k| (turn.abs() + 1.5 * far, faced, round(k, 8) * Vec3::Z * far))));
        }
        ways.sort_by(|a, b| a.0.total_cmp(&b.0));

        // where the ends of them come to at some moments of it
        let parts: Vec<(Vec3, Vec<(Vec3, f32)>)> = by.moments.iter().step_by((by.moments.len() / 7).max(1)).map(|m| {
            let poses = doll.placed(Pose::from_parts(m.hips.translation, m.hips.rotation), &m.on);
            let low = doll.lows(&poses, (Vec3::ZERO, Vec3::Y))[0];
            let from = first.translation.with_y(low);
            let ends = (0..poses.len()).filter(|&i| !matches!(doll.build.links[i].role, Role::Trunk | Role::Neck));
            let ends = ends.filter_map(|i| doll.flesh[i].last().map(|&(_, b, r)| (poses[i] * b - from, r))).collect();
            (m.hips.translation - from, ends)
        }).collect();
        // (what is lower than this is stepped over)
        const OVER: f32 = 0.22;
        let clear = |from: Vec3, to: Vec3, r: f32| self.first_hit(from, to - from, from.distance(to) + 0.5 * r).is_none();
        let fits = |faced: Quat, along: Vec3| {
            let at = flat(hips - ground) + along;
            let put = |p: Vec3| ground + tilt * (at + faced * p.with_y(p.y.max(OVER)));
            clear(ground + tilt * Vec3::Y * OVER, ground + tilt * (at + Vec3::Y * OVER), 0.3)
                && parts.iter().all(|(hips, ends)| ends.iter().all(|&(end, r)| clear(put(*hips), put(end), r)))
        };
        let tall = doll.build.tall * scale;
        for (_, faced, off) in ways {
            let begins = tilt * faced * first.rotation;
            let turns = (begins * doll.poses[0].rotation.inverse()).normalize().to_scaled_axis();
            // half a turn is as far either way
            let other = turns - turns.normalize_or_zero() * std::f32::consts::TAU;
            let sides = if turns.length() > 2.4 { vec![turns, other] } else { vec![turns] };
            for turns in sides {
                let along = flat(head).normalize_or(Vec3::X);
                let goes = along.cross(Vec3::Y) * turns.dot(along) * 0.085 * tall + off;
                if fits(faced, goes) {
                    (by.turns, by.goes, by.faced, by.ground) = (turns, goes, faced, faces);
                    by.over = SETTLES + TURNS * (turns.length() / std::f32::consts::PI).max(off.length() / 0.8).min(1.6);
                    let last = &by.moments[by.moments.len() - 1];
                    let stands = doll.feet(&doll.placed(last.hips, &last.on));
                    let feet = hips + goes + flat(faced * (stands - first.translation));
                    let end = by.over + seconds;
                    return Some((by, end, [feet, self.stands_near(feet).unwrap_or(feet)]));
                }
            }
        }
        None
    }

    /// One step of getting up by a recording.
    pub(super) fn plays_recorded(&self, doll: &mut Doll, play: &mut Play) {
        let end = play.keys[play.keys.len() - 1].0;
        let Some(by) = &mut play.recorded else { return };
        play.t += DT;
        let (over, k, part) = by.at(play.t, end);
        let (a, b) = (&by.moments[k], &by.moments[k + 1]);
        let first = by.moments[0].hips.translation;
        let height = |m: &Moment| m.hips.translation.y;
        let stood = ((height(a) + (height(b) - height(a)) * part - first.y) / (height(&by.moments[by.moments.len() - 1]) - first.y).max(0.1)).clamp(0.0, 1.0);

        // where they are along the ground, and somewhere to stand is come to all the way
        let gone = by.goes * over + flat(play.feet[1] - play.feet[0]) * smooth(play.t / end);
        let at = play.hips + gone + by.faced * flat(a.hips.translation.lerp(b.hips.translation, part) - first);
        let (ground, faces) = self.lying_on(at.with_y(doll.poses[0].translation.y));
        by.ground = by.ground.lerp(faces, 0.15).normalize_or(Vec3::Y);
        let tilt = Quat::IDENTITY.slerp(Quat::from_rotation_arc(Vec3::Y, by.ground), 1.0 - stood);

        // turned over about themselves, all their limbs close to them on the way
        let mut hips = tilt * by.faced * a.hips.rotation.slerp(b.hips.rotation, part);
        let mut on: Vec<Quat> = a.on.iter().zip(&b.on).map(|(a, b)| a.slerp(*b, part)).collect();
        doll.keep = a.keep.iter().zip(&b.keep).map(|(a, b)| mix(a, b, part)).collect();
        if over < 1.0 {
            hips = Quat::from_scaled_axis(by.turns * over) * by.lay.hips.rotation;
            let tucks = ((by.over - SETTLES) / TURNS).min(1.0) * smooth(2.0 * over.min(1.0 - over));
            for i in 1..on.len() {
                on[i] = by.lay.on[i].slerp(on[i], over);
                if doll.is_limb(i) {
                    on[i] = on[i].slerp(by.tucked[i], tucks);
                }
            }
            doll.keep = by.lay.keep.iter().zip(&doll.keep).map(|(a, b)| mix(a, b, over)).collect();
        }
        let mut poses = doll.placed(Pose::from_parts(at, hips.normalize()), &on);

        // the lowest of them on the ground, but for an arm that bears them: that is put there by itself
        // (turned most of the way first: a hand sent there sooner goes through its own shoulder)
        let lands = smooth((over - 0.6) / 0.4);
        let put: Vec<(Vec3, f32)> = by.ends.iter().map(|e| (e.put[k].0.lerp(e.put[k + 1].0, part), (e.put[k].1 + (e.put[k + 1].1 - e.put[k].1) * part) * lands)).collect();
        let hands = by.ends.iter().zip(&put).filter(|(e, _)| doll.is_arm(e.limb[2]));
        by.bears = hands.clone().filter(|(_, p)| p.1 >= 1.0).count();
        let [body, arms] = doll.lows(&poses, (ground, faces));
        // (each arm for itself: one that is still under them as the other is put down has them lie on it, or it would
        // go into the ground)
        let under = |e: &End| e.limb.iter().map(|&i| doll.low(i, poses[i], (ground, faces))).fold(f32::MAX, f32::min);
        let on_arms = hands.map(|(e, p)| (body - under(e)).max(0.0) * (1.0 - p.1)).reduce(f32::max).unwrap_or((body - arms).max(0.0));
        let low = body - on_arms;
        // (from how they lay, which may not have been on the plane of the ground)
        let up = -low / faces.y.max(0.3) * (play.t / 0.3).min(1.0);
        for pose in &mut poses {
            pose.translation.y += up;
        }

        let plane = |p: Vec3| ground.y - flat(p - ground).dot(faces) / faces.y.max(0.3);
        for (end, &(to, share)) in by.ends.iter().zip(&put).filter(|(_, p)| p.1 > 0.0) {
            let [upper, lower, last] = end.limb;
            let is = [upper, lower, last].map(|i| poses[i].translation);
            let to = play.hips + gone + by.faced * flat(to - first);
            // the ground there, if it is not the edge of what they lie on
            let there = plane(to);
            let (on, _) = self.lying_on(to.with_y(there + 0.1));
            let there = if (on.y - there).abs() < 0.2 { on.y } else { there };
            let mut turn = poses[last].rotation;
            let to = if doll.is_arm(last) {
                // the palm flat on it, the fingers the way they point and past their head
                let lies = doll.build.links[last].lies;
                let head = by.faced * by.moments[0].hips.rotation * doll.build.front * Vec3::Y;
                let ahead = (turn * lies * Vec3::X + head).reject_from_normalized(faces).normalize_or(faces.any_orthonormal_vector());
                turn = turn.slerp(carried([lies * Vec3::X, lies * Vec3::Y], [ahead, -faces]), share);
                let under = doll.low(last, Pose::from_parts(Vec3::ZERO, turn), (Vec3::ZERO, faces)) / faces.y.max(0.3);
                to.with_y(there - under)
            } else {
                to.with_y(is[2].y + there - plane(is[2]))
            };
            // (nor does it lock on the way: a limb that is straight there throws its elbow or its knee out as it bends again)
            let long = (is[0].distance(is[1]), is[1].distance(is[2]));
            let to = within(is[0], is[2].lerp(to, share), long, (4.0 * share).min(1.0));
            // (one that is all but straight does not tell which way it bends: a knee to the front, an elbow back)
            let bends = poses[0].rotation * doll.build.front * if doll.is_arm(last) { Vec3::NEG_Z } else { Vec3::Z };
            let pole = (is[1] - is[0].lerp(is[2], 0.5) + bends * 0.05 * share).normalize_or(bends);
            let (joint, tip) = reaches(is[0], to, long, pole);
            let by = hinged(is, [is[0], joint, tip], [pole, pole]);
            poses[upper].rotation = (by[0] * poses[upper].rotation).normalize();
            poses[lower] = Pose::from_parts(joint, (by[1] * poses[lower].rotation).normalize());
            poses[last] = Pose::from_parts(tip, turn);
        }
        doll.now.velocity = (poses[0].translation - doll.poses[0].translation) / DT;
        doll.poses = poses;
        doll.now.t += DT;
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{draw, drawn, falls, level, person_with_hands, with};
    use super::*;

    /// A getting up out of our own heads: a push up off the hands, on to the knees, a squat, and up, as
    /// `Skin::bend` takes it.
    fn made_up(world: &mut World, skin: &Skin) -> Vec<Vec<Mat4>> {
        with(world, skin, "model", Vec3::new(20.0, 0.0, 0.0), 0.0);
        world.step(&Input::default());
        let doll = world.read_doll("model").unwrap();
        let kneels = || Stance { lean: 92.0, ..KNEELS };
        let keys = [(0, ON_FACE), (12, kneels()), (24, kneels()), (36, SQUATS), (50, STANDS)].map(|(k, stance)| (k, doll.build.stance(&stance, 0.7)));
        (0..=50)
            .map(|k| {
                let n = keys.iter().position(|key| key.0 >= k).unwrap().max(1);
                let ((from, a), (to, b)) = (&keys[n - 1], &keys[n]);
                let part = smooth((k - from) as f32 / (to - from) as f32);
                let on: Vec<Quat> = a.1.iter().zip(&b.1).map(|(a, b)| a.slerp(*b, part)).collect();
                let mut poses = doll.placed(Pose::from_parts(Vec3::ZERO, a.0.slerp(b.0, part)), &on);
                // the trunk comes back over the hands, which stay beside where the shoulders were
                let mut shift = -flat((poses[3].translation + poses[9].translation) * 0.5);
                shift += Vec3::Y * -doll.lows(&poses, (Vec3::ZERO, Vec3::Y))[0];
                if n == 1 {
                    shift += flat(poses[0].rotation * doll.build.front * Vec3::Y).normalize() * 0.2 * (1.0 - part);
                }
                poses.iter_mut().for_each(|pose| pose.translation += shift);
                for (side, [upper, lower, hand]) in [(-1.0, [3, 4, 5]), (1.0, [9, 10, 11])] {
                    if k <= 24 {
                        let is = [upper, lower, hand].map(|i| poses[i].translation);
                        let out = flat(poses[9].translation - poses[3].translation).normalize() * side;
                        let up = -flat(poses[0].rotation * doll.build.front * Vec3::Y).normalize();
                        let (elbow, wrist) = reaches(is[0], out * 0.24 + Vec3::Y * 0.04, (is[0].distance(is[1]), is[1].distance(is[2])), up + out);
                        let by = hinged(is, [is[0], elbow, wrist], [up + out; 2]);
                        poses[upper].rotation = by[0] * poses[upper].rotation;
                        poses[lower] = Pose::from_parts(elbow, by[1] * poses[lower].rotation);
                        poses[hand].translation = wrist;
                    }
                }
                doll.keep.iter().zip(&doll.build.of).map(|(keep, &l)| poses[l].to_mat4() * *keep).collect()
            })
            .collect()
    }

    #[test]
    fn who_gets_up_by_a_recording_has_both_hands_flat_on_the_ground_and_then_stands() {
        // from their back, their face and their side, along a wall, with the head to one, and on a slope
        let (along, ahead) = (Vec3::new(0.7, 0.0, 0.0), Vec3::new(0.0, 0.0, -1.9));
        for (way, facing, wall, steep) in [(-3.0, 0.0, None, 0.0), (3.0, 0.0, None, 0.0), (2.0, 1.5, None, 0.0), (-3.0, 0.0, Some(along), 0.0), (-3.0, 0.0, Some(ahead), 0.0), (-3.0, 0.0, None, 0.3)] {
            let mut world = level();
            if steep > 0.0 {
                world.set_terrain(Terrain::from_fn(128, 0.5, |x, _| steep * x));
            }
            let skin = person_with_hands(&mut world);
            let out = wall.map(|at| (at, -at.normalize()));
            if let Some((at, out)) = out {
                world.add_box("wall", at + Vec3::Y * 1.5, out.abs() * 0.1 + (Vec3::new(1.0, 0.0, 1.0) - out.abs()) * 4.0 + Vec3::Y * 1.5, [0.5; 3], false);
            }
            let moments = made_up(&mut world, &skin);
            with(&mut world, &skin, "anna", Vec3::ZERO, facing);
            world.step(&Input::default());
            world.tumble("anna", Vec3::new(0.0, 0.8, way));
            falls(&mut world, "anna", &[]);
            assert!(skin.get_up(&mut world, "anna", 2.5, &moments));
            let (mut was, mut up, mut bore) = (drawn(&world, "anna"), 0, [0; 2]);
            let named = |end: &str| skin.bones.iter().position(|b| b.name.ends_with(end)).unwrap();
            let hand = [named("LeftHand"), named("RightHand")];
            let mut held = [None::<Vec3>; 2];
            let mut shown = was.1.clone();
            for step in 0..300 {
                world.step(&Input::default());
                if world.rising("anna").is_none() {
                    draw(&mut world, &skin, "anna");
                    world.ease_up();
                    up += 1;
                }
                let now = drawn(&world, "anna");
                let at = |b: usize| (now.0 * now.1[b]).transform_point3(skin.bones[b].rest);
                if world.rising("anna").is_some() {
                    // (as a game draws them: the skin of neither hand in the ground, whatever its wrist does)
                    let (_, moves) = skin.limp(&world, "anna").unwrap();
                    skin.bend(&mut world, "anna", &moves);
                    let now = drawn(&world, "anna");
                    for hand in ["LeftHand", "RightHand"] {
                        let deep = world.value(&format!("anna.{hand}.in.ground")).unwrap();
                        // (they may have lain with it a little in)
                        assert!(deep < if step < 18 { 0.03 } else { 0.01 }, "{way} {wall:?} {steep} step {step}: the skin of the {hand} is {deep:.3} in the ground");
                    }
                    for (bone, (now, was)) in skin.bones.iter().zip(now.1.iter().zip(&shown)) {
                        let turned = Quat::from_mat4(now).angle_between(Quat::from_mat4(was)).to_degrees();
                        assert!(turned < 30.0, "{way} {wall:?} {steep} step {step}: {} snaps by {turned} degrees", bone.name);
                    }
                    shown = now.1;
                }
                for (b, bone) in skin.bones.iter().enumerate() {
                    // (fingers go by their skin, above)
                    if hand.iter().any(|&h| b != h && skin.hangs(b, h)) {
                        continue;
                    }
                    let far = at(b).distance((was.0 * was.1[b]).transform_point3(bone.rest));
                    assert!(far < 0.1, "{way} step {step}: {} leapt {far} m", bone.name);
                    let over = at(b).y - steep * at(b).x;
                    assert!(over > -0.02, "{way} step {step}: {} under the ground by {over}", bone.name);
                    assert!(out.is_none_or(|(wall, out)| (at(b) - wall).dot(out) > 0.1), "{way} step {step}: {} in the wall {wall:?} at {}", bone.name, at(b));
                }
                // while they are put down, the hands neither slide nor leave the ground, and lie flat
                let put: Vec<f32> = world.dolls.iter().filter_map(|d| if let Act::Rises(play) = &d.act { play.recorded.as_ref().map(|by| (by, play)) } else { None }).flat_map(|(by, play)| {
                    let (over, k, _) = by.at(play.t, play.keys[0].0);
                    [0, 1].map(|side| if over < 1.0 { 0.0 } else { by.ends.iter().filter(|e| e.limb[2] == if side == 0 { 5 } else { 11 }).map(|e| e.put[k].1.min(e.put[k + 1].1)).sum() })
                }).collect();
                for side in 0..2 {
                    if put.get(side).is_some_and(|&p| p == 1.0) {
                        let p = at(hand[side]);
                        assert!(p.distance(*held[side].get_or_insert(p)) < 0.01 && p.y - steep * p.x < 0.08, "{way} step {step}: a hand on the ground at {p}, first {held:?}");
                        let palm = (now.0 * now.1[hand[side]]).transform_vector3(Vec3::NEG_Y).normalize();
                        assert!(palm.dot(Vec3::new(steep, -1.0, 0.0).normalize()) > 0.95, "{way} step {step}: the palm faces {palm}");
                        bore[side] += 1;
                        assert!(world.value("anna.bears") > Some(0.0));
                    } else {
                        held[side] = None;
                    }
                }
                was = now;
            }
            assert!(bore[0] > 20 && bore[1] > 20 && up > 60, "{way} {wall:?}: {bore:?} {up}");
            let m = world.walker_motion("anna").unwrap();
            assert!(m.grounded, "{}", m.feet);
            let head = (was.0 * was.1[4]).transform_point3(skin.bones[4].rest);
            assert!(head.y - m.feet.y > 1.4, "her head is at {head}");
        }
    }
}
