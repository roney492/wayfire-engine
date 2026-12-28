//! A hand laid on the skin of a body, whatever shape it has there, and not on a round thing of about
//! that thickness: how deep the palm is in it, and the fingers closed until each lies on it.

use crate::math::{Mat4, Vec3};
use crate::{HandPose, Skin, World};

/// How big the cells are that a piece of skin is looked up by, and so how far from it is told.
const CELL: f32 = 0.05;
/// How deep a finger may press: flesh gives, and so does what is worn.
const PRESS: f32 = 0.004;
/// How far back a finger goes from straight, in degrees.
const BACK: f32 = 10.0;

/// A piece of a posed skin: its vertices, and which way each faces, by the cells of a box round them.
#[derive(Default)]
pub struct Flank {
    low: [i32; 3],
    size: [usize; 3],
    /// Where the vertices of each cell begin, and all of them.
    starts: Vec<u32>,
    points: Vec<(Vec3, Vec3)>,
}

impl Flank {
    pub fn new(points: impl Iterator<Item = (Vec3, Vec3)>) -> Flank {
        let mut points: Vec<(Vec3, Vec3)> = points.filter(|p| p.0.is_finite()).collect();
        if points.is_empty() {
            return Flank::default();
        }
        let low = cell(points.iter().fold(Vec3::MAX, |l, p| l.min(p.0)));
        let high = cell(points.iter().fold(Vec3::MIN, |h, p| h.max(p.0)));
        let mut flank = Flank { low, size: std::array::from_fn(|k| (high[k] - low[k]) as usize + 1), ..Flank::default() };
        let of = |p: &(Vec3, Vec3)| flank.index(cell(p.0)).unwrap_or(0);
        points.sort_by_key(of);
        let mut starts = vec![0u32; flank.size.iter().product::<usize>() + 1];
        for p in &points {
            starts[of(p) + 1] += 1;
        }
        for i in 1..starts.len() {
            starts[i] += starts[i - 1];
        }
        (flank.starts, flank.points) = (starts, points);
        flank
    }

    fn index(&self, at: [i32; 3]) -> Option<usize> {
        let mut index = 0;
        for k in 0..3 {
            let along = usize::try_from(at[k] - self.low[k]).ok().filter(|&x| x < self.size[k])?;
            index = index * self.size[k] + along;
        }
        Some(index)
    }

    /// How far `p` is under the skin, less than 0 for one that is outside. None with none of it near.
    pub fn depth(&self, p: Vec3) -> Option<f32> {
        let [x, y, z] = cell(p);
        let mut best: Option<(f32, Vec3, Vec3)> = None;
        // (its own cell first, and then of those about it the ones that reach nearer than what was found)
        let (below, above) = (p - Vec3::new(x as f32, y as f32, z as f32) * CELL, Vec3::new(x as f32, y as f32, z as f32) * CELL + CELL - p);
        for i in (0..27).map(|i| (i + 13) % 27) {
            let step = [i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1];
            let off = Vec3::from_array(std::array::from_fn(|k| [below[k], 0.0, above[k]][(step[k] + 1) as usize]));
            if best.is_some_and(|b| off.length_squared() > b.0) {
                continue;
            }
            let Some(index) = self.index([x + step[0], y + step[1], z + step[2]]) else { continue };
            for &(at, out) in &self.points[self.starts[index] as usize..self.starts[index + 1] as usize] {
                let far = at.distance_squared(p);
                if best.is_none_or(|b| far < b.0) {
                    best = Some((far, at, out));
                }
            }
        }
        let (far, at, out) = best?;
        // behind the skin there, and more behind it than beside it
        let (far, under) = (far.sqrt(), (at - p).dot(out));
        Some(if under > 0.5 * far { under } else { -far })
    }

    /// The deepest of these points.
    fn deepest(&self, points: impl Iterator<Item = Vec3>) -> Option<f32> {
        points.filter_map(|p| self.depth(p)).max_by(f32::total_cmp)
    }
}

fn cell(p: Vec3) -> [i32; 3] {
    (p / CELL).to_array().map(|x| x.floor() as i32)
}

impl Skin {
    /// The skin of the parts with any of `words` in their names, within so far of `middle`, as `moves`
    /// have it, stood at `at`.
    pub fn surface(&self, world: &World, moves: &[Mat4], at: Mat4, words: &[&str], middle: Vec3, within: f32) -> Flank {
        let mesh = world.mesh(self.mesh);
        let by: Vec<Mat4> = moves.iter().map(|&m| at * m * self.by).collect();
        // (none of a part whose limb is well out of reach: the skin about a joint is pulled a little off it)
        let near = |part: &&crate::body::Part| {
            let [a, b] = [part.a, part.b].map(|p| by[part.bone].transform_point3(p));
            let along = ((middle - a).dot(b - a) / (b - a).length_squared().max(1e-9)).clamp(0.0, 1.0);
            middle.distance(a.lerp(b, along)) < within + part.radius * 1.5 + 0.1
        };
        let parts = mesh.parts.iter().filter(|part| words.iter().any(|w| part.name.contains(w))).filter(near);
        // (a vertex is of one part)
        Flank::new(parts.flat_map(|part| &part.vertices).filter_map(|&i| {
            let (vertex, pull) = (&mesh.vertices[i as usize], &mesh.pulled[i as usize]);
            let mut turn = Mat4::ZERO;
            for (&bone, &weight) in pull.bones.iter().zip(&pull.weights) {
                turn += by[bone as usize] * weight;
            }
            let p = turn.transform_point3(Vec3::from_array(vertex.pos));
            (p.distance(middle) < within).then(|| (p, turn.transform_vector3(Vec3::from_array(vertex.normal)).normalize_or_zero()))
        }))
    }

    /// How far a hand is into that skin, less than 0 for how far it is off it: its palm, or its fingers
    /// by what is left of them in it when they are bent back as far as they go.
    pub fn palm_in(&self, moves: &[Mat4], side: usize, on: &Flank) -> Option<f32> {
        let (bones, flesh) = (self.hand_bones(side)?, self.palm_flesh(side)?);
        let by = moves[bones.hand] * Mat4::from_translation(self.bones[bones.hand].rest);
        let palm = on.deepest(flesh.iter().map(|&p| by.transform_point3(p)));
        let mut flat = HandPose::EASY;
        flat.bend = [[-BACK, 0.0, 0.0]; 4];
        let fingers = (1..5).filter_map(|f| on.deepest(self.finger_skin(side, f, &flat, moves[bones.hand]).into_iter()));
        // (off it, the palm tells)
        fingers.map(|deep| deep - PRESS).filter(|&deep| deep > 0.0).chain(palm).max_by(f32::total_cmp)
    }

    /// Close a hand on that skin: every finger from open until it lies along it, and the thumb out
    /// far enough to be on it too. A finger with none of it to meet hangs easy.
    pub fn close_on(&self, moves: &[Mat4], side: usize, on: &Flank) -> HandPose {
        let mut pose = HandPose::EASY;
        let Some(hand) = self.hand_bones(side).map(|h| h.hand) else { return pose };
        let deep = |finger: usize, pose: &HandPose| on.deepest(self.finger_skin(side, finger, pose, moves[hand]).into_iter()).unwrap_or(-1.0);
        const MOST: [f32; 3] = [85.0, 95.0, 55.0];
        for f in 0..4 {
            let with = |bend: [f32; 3]| {
                let mut tried = HandPose::EASY;
                tried.bend[f] = bend;
                tried
            };
            // in one even curve
            let curve = |k: f32| if k < 0.0 { [k, 0.0, 0.0] } else { [k, 0.9 * k, 0.5 * k] };
            let steps = (-5..=42).map(|k| k as f32 * 0.2 * BACK);
            // (by threes, and then the first of the three)
            let past = |bend: [f32; 3]| self.finger_skin(side, f + 1, &with(bend), moves[hand]).into_iter().any(|p| on.depth(p).is_some_and(|deep| deep > PRESS));
            let in_it = |&k: &f32| past(curve(k));
            let Some(third) = steps.clone().step_by(3).position(|k| in_it(&k)) else { continue };
            let met = steps.clone().skip((3 * third).saturating_sub(2)).find(in_it).expect("the third is in it");
            // (to a quarter of a degree, or it would twitch as they move)
            let (mut clear, mut into) = ((met - 0.2 * BACK).max(-BACK), met);
            for _ in 0..3 {
                let half = (clear + into) * 0.5;
                *(if past(curve(half)) { &mut into } else { &mut clear }) = half;
            }
            let mut bend = curve(clear);
            // and then the joints past the one that has come to it
            for k in [1, 2] {
                let mut step = 8.0;
                while step > 0.4 && bend[k] < MOST[k] {
                    let mut next = bend;
                    next[k] += step;
                    if past(next) {
                        step *= 0.5;
                    } else {
                        bend = next;
                    }
                }
            }
            pose.bend[f] = bend;
        }
        // the thumb turns away from the palm's side, and along the fingers or from them, until it is clear
        let thumbs = (0..=12).flat_map(|k| [5.0, -10.0, 20.0, -25.0].map(|across| [across, 5.0 - 5.0 * k as f32, 8.0, 5.0]));
        let mut best = f32::MAX;
        for thumb in thumbs {
            let deep = deep(0, &HandPose { thumb, ..pose });
            if deep < best {
                (best, pose.thumb) = (deep, thumb);
            }
            if deep <= PRESS {
                break;
            }
        }
        pose
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The skin of a leg `radius` thick about a line through `at` along `way`.
    fn leg(at: Vec3, way: Vec3, radius: f32) -> impl Iterator<Item = (Vec3, Vec3)> {
        let (a, b) = way.any_orthonormal_pair();
        (0..90).flat_map(move |i| {
            (0..64).map(move |k| {
                let (s, c) = (k as f32 / 64.0 * std::f32::consts::TAU).sin_cos();
                let out = a * c + b * s;
                (at + way * (i as f32 - 45.0) * 0.005 + out * radius, out)
            })
        })
    }

    #[test]
    fn a_hand_laid_on_two_legs_has_no_finger_in_them_and_every_finger_on_them() {
        for side in 0..2 {
            let (mut world, skin) = crate::hands::built_in(side);
            let [along, palm, across] = skin.hand_axes(side).expect("a hand");
            let bones = skin.hand_bones(side).expect("a hand");
            let wrist = skin.bones[bones.hand].rest;
            for (radius, apart) in [(0.05, 0.1), (0.075, 0.15), (0.075, 0.2), (0.1, 0.2)] {
                // the palm on the one, the fingers out over the other
                let at = wrist + along * 0.07 + palm * (radius + 0.03);
                let on = Flank::new(leg(at, across, radius).chain(leg(at + along * apart, across, radius)));
                let mut moves = vec![Mat4::IDENTITY; skin.bones.len()];
                for _ in 0..4 {
                    let deep = skin.palm_in(&moves, side, &on).expect("near it");
                    moves.iter_mut().for_each(|m| *m = Mat4::from_translation(palm * (PRESS - deep)) * *m);
                }
                let began = std::time::Instant::now();
                let pose = skin.close_on(&moves, side, &on);
                println!("in {:?}, {} points a finger", began.elapsed(), skin.finger_skin(side, 1, &pose, moves[bones.hand]).len());
                skin.shape_hand(&mut moves, side, &pose);
                skin.pose(&mut world, &moves);
                let deepest = world.mesh(skin.mesh).vertices.iter().filter_map(|v| on.depth(Vec3::from_array(v.pos))).fold(0.0, f32::max);
                let reach: Vec<f32> = (0..5).map(|f| on.deepest(skin.finger_skin(side, f, &pose, moves[bones.hand]).into_iter()).unwrap_or(-1.0)).collect();
                println!("side {side}, legs {radius} thick, {apart} apart: {deepest:.4} in, fingers {reach:.4?}, {pose:.0?}");
                assert!(deepest < 0.008, "{deepest} m in the leg");
                assert!(reach[1..].iter().all(|&f| f > -0.01), "a finger is off it: {reach:?}");
            }
        }
    }
}
