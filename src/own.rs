//! A body kept out of itself: a forearm and a hand that a pose has in their own trunk, head, legs or
//! other arm are bent out of them, for everybody who is posed (`Skin::bend`, `Skin::gives`), with nothing to set up.
//!
//! The rest of a body moves with its bones, so its skin is filed once as it is at rest, and a place is
//! brought back to that by the bone it is asked about: nothing is made anew from step to step.

use std::cell::{Cell, OnceCell};

use rapier3d::glamx::{Mat4, Quat, Vec3};

use crate::Skin;
use crate::lay::{Dot, Felt, Given, QUICK};

/// How far an arm may press into the rest of its own body, in metres: flesh gives, and so do clothes.
const PRESS: f32 = 0.006;
/// One that is no further in than this is let be, unless it is giving way already.
const BEGINS: f32 = 0.01;
/// A lump of an arm and one of the rest of the body whose middles are further apart than this do not
/// touch, however the arm gives way in a step, in metres; and no part of a forearm and a hand is
/// further than the other from the middle of them.
const ABOUT: f32 = 0.15;
const LONG: f32 = 0.3;
/// The side of the cubes that each keep which point of the skin is nearest.
const FINE: f32 = 0.012;
const UNASKED: u16 = u16::MAX;
const NOWHERE: u16 = u16::MAX - 1;

/// A body at rest: its skin, the bone that has each point of it, and the lumps it is of but for its hands'.
pub(crate) struct Own {
    felt: Felt,
    of: Vec<usize>,
    lumps: Vec<(usize, Vec3)>,
    /// Which arm a bone is of, if it is.
    arm: Vec<Option<usize>>,
    /// Those of each forearm and hand, by their places among all of the skin's, and their points.
    arms: [(Vec<(usize, usize, Vec3)>, Vec<u32>); 2],
    low: Vec3,
    size: [usize; 3],
    /// The point nearest to the middle of each cube, once that has been asked. (Of a skin with more points than
    /// it can name those past them are looked for each time.)
    near: Vec<Cell<u16>>,
}

/// Found once, when it is first asked for; none for whoever has no arms.
pub(crate) type Kept = OnceCell<Option<Own>>;

impl Own {
    fn of(skin: &Skin) -> Option<Own> {
        let bones = [skin.hand_bones(0)?, skin.hand_bones(1)?];
        // (hands hold one another)
        let holds = |b: usize| bones.iter().any(|h| skin.hangs(b, h.hand));
        let arm = (0..skin.bones.len()).map(|b| bones.iter().position(|h| skin.hangs(b, h.upper))).collect();
        let mut dots: Vec<&Dot> = skin.dots_of(|_| true).collect();
        let felt = Felt::of(dots.iter().map(|d| d.rest()).collect());
        // (in the order those are filed in)
        dots.sort_by_key(|d| felt.place(d.rest().0));
        let arms = [0, 1].map(|side| {
            let fore = bones[side].fore;
            let lumps = skin.lumps().enumerate().filter(|l| skin.hangs(l.1.0, fore)).map(|(i, (bone, at))| (i, bone, at)).collect();
            (lumps, skin.dots().iter().enumerate().filter(|d| skin.hangs(d.1.bone, fore)).map(|d| d.0 as u32).collect())
        });
        let lumps = skin.lumps().filter(|l| !holds(l.0)).collect();
        // (a place in the body is in the box round its skin)
        let low = dots.iter().fold(Vec3::MAX, |l, d| l.min(d.rest().0));
        let high = dots.iter().fold(Vec3::MIN, |h, d| h.max(d.rest().0));
        let size = ((high - low).max(Vec3::ZERO) / FINE).to_array().map(|v| v as usize + 1);
        Some(Own { of: dots.iter().map(|d| d.bone).collect(), felt, lumps, arm, arms, low, size, near: vec![Cell::new(UNASKED); size.iter().product()] })
    }

    /// How deep a place is in what this bone has of the body at rest, and the way out. Where the nearest
    /// of the skin is another's, that one tells.
    fn deep(&self, bone: usize, p: Vec3) -> Option<(f32, Vec3)> {
        let at = (p - self.low) / FINE;
        if at.cmplt(Vec3::ZERO).any() {
            return None;
        }
        let [x, y, z] = at.to_array().map(|v| v as usize);
        if x >= self.size[0] || y >= self.size[1] || z >= self.size[2] {
            return None;
        }
        let near = &self.near[x + self.size[0] * (y + self.size[1] * z)];
        let i = match near.get() {
            UNASKED => {
                let found = self.felt.by(self.low + (Vec3::new(x as f32, y as f32, z as f32) + 0.5) * FINE);
                near.set(found.map_or(NOWHERE, |i| u16::try_from(i).ok().filter(|&i| i < NOWHERE).unwrap_or(UNASKED)));
                found?
            }
            NOWHERE => return None,
            i => u32::from(i),
        };
        if self.of[i as usize] != bone {
            return None;
        }
        let (off, way) = self.felt.off(p, i);
        (off < 0.0).then_some((-off, way))
    }
}

/// What of the rest of a body, as it is posed, one of its arms is near.
pub(crate) struct Beside<'a> {
    own: &'a Own,
    /// The bones, and what moves each and moves it back.
    bones: Vec<(usize, Mat4, Mat4)>,
    /// Which of those each lump of the skin is near, a bit each: none that is not of the forearm or the hand.
    near: Vec<u64>,
}

impl Beside<'_> {
    /// How deep a point of the arm is in the rest of the body where it is now, and the way out.
    pub(crate) fn deep(&self, dot: &Dot, p: Vec3) -> Option<(f32, Vec3)> {
        let mut left = self.near[dot.lump];
        let mut deepest: Option<(f32, Vec3)> = None;
        while left != 0 {
            let (bone, on, back) = &self.bones[left.trailing_zeros() as usize];
            left &= left - 1;
            if let Some((deep, way)) = self.own.deep(*bone, back.transform_point3(p)) && deepest.is_none_or(|d| d.0 < deep) {
                deepest = Some((deep, on.transform_vector3(way).normalize_or(Vec3::Y)));
            }
        }
        deepest
    }
}

impl Skin {
    pub(crate) fn beside(&self, side: usize, moves: &[Mat4]) -> Option<Beside<'_>> {
        let own = self.own.get_or_init(|| Own::of(self)).as_ref()?;
        let middle = self.joint(moves, self.hand_bones(side)?.hand);
        let (mut bones, mut about) = (Vec::<(usize, Mat4, Mat4)>::new(), Vec::<(usize, Vec3)>::new());
        for &(bone, at) in own.lumps.iter().filter(|l| own.arm[l.0].is_none_or(|arm| arm != side)) {
            let at = moves[bone].transform_point3(at);
            if at.distance_squared(middle) < (LONG + ABOUT) * (LONG + ABOUT) {
                let known = bones.iter().position(|b| b.0 == bone).unwrap_or_else(|| {
                    bones.push((bone, moves[bone], moves[bone].inverse()));
                    bones.len() - 1
                });
                about.push((known, at));
            }
        }
        let mut near = vec![0u64; self.lumps().count()];
        for &(i, bone, at) in &own.arms[side].0 {
            let at = moves[bone].transform_point3(at);
            near[i] = about.iter().filter(|a| a.1.distance_squared(at) < ABOUT * ABOUT).fold(0, |near, a| near | 1 << a.0.min(63));
        }
        Some(Beside { own, bones, near })
    }

    /// The same for a round of moves that is worked out once and gone round and round, or for one pose: as
    /// it is once the arms have come to be out of the rest of it, for it is not looked at again.
    pub(crate) fn keep_round_off_itself(&self, round: &mut [Vec<Mat4>]) {
        // (enough for an arm to come from right through the trunk, and to follow what it goes along)
        let turns = (120 / round.len().max(1)).max(12) as u64;
        let mut given = <[Given; 2]>::default();
        let mut frame = 0;
        // the second time round its end is come to as its beginning was
        for last in [false, true] {
            for moves in round.iter_mut() {
                let mut now = moves.clone();
                for turn in 0..turns {
                    now.clone_from(moves);
                    self.keep_off_itself(&mut now, &mut given, Some(frame), false);
                    frame += 1;
                    // (each arm has been looked at all over)
                    if turn >= 5 && given.iter().all(Given::is_none) {
                        break;
                    }
                }
                if last {
                    *moves = now;
                }
            }
            if !last && given.iter().all(Given::is_none) && round.len() == 1 {
                return;
            }
        }
    }

    /// An arm half way from how it `was` to how `moves` have it, joint by joint.
    fn halfway(&self, side: usize, was: &[Mat4], moves: &mut [Mat4]) {
        let Some(upper) = self.hand_bones(side).map(|h| h.upper) else { return };
        let is = moves.to_vec();
        for i in (upper..self.bones.len()).filter(|&b| self.hangs(b, upper)) {
            let Some(above) = self.bones[i].parent else { continue };
            let on = |moves: &[Mat4]| Quat::from_mat4(&moves[above]).inverse() * Quat::from_mat4(&moves[i]);
            let turn = (Quat::from_mat4(&moves[above]) * on(was).slerp(on(&is), 0.5)).normalize();
            let rest = self.bones[i].rest;
            moves[i] = Mat4::from_rotation_translation(turn, moves[above].transform_point3(rest) - turn * rest);
        }
    }

    /// Its forearms and hands out of the rest of it, as `moves` have it, no faster than arms go: from how
    /// they were `given` way at the last step. The two take turns, a `frame` each, and of one that is in
    /// nothing a third is looked at when it is its turn. One who `holds` somebody has their arms between the
    /// two of them, with nowhere to go but into the other: those are let be. With no frame both stay as they
    /// gave way, which costs next to nothing.
    // ponytail: not a hand out of the other, nor a leg out of the other, for hands are clasped and legs
    // crossed on purpose; and an upper arm lies against its own side
    pub(crate) fn keep_off_itself(&self, moves: &mut [Mat4], given: &mut [Given; 2], frame: Option<u64>, holds: bool) {
        // (the one whose turn it is out of how the other has come to be)
        let turn = frame.map_or(0, |frame| (frame % 2) as usize);
        for side in [1 - turn, turn] {
            let given = &mut given[side];
            let Some(frame) = frame.filter(|_| side == turn) else {
                if !given.is_none() {
                    self.as_given(side, moves, given);
                    self.settle_wrists(moves, true);
                }
                continue;
            };
            let Some(beside) = self.beside(side, moves) else { continue };
            let dots = beside.own.arms[side].1.iter().map(|&i| (&self.dots()[i as usize], true));
            let dots: Vec<(&Dot, bool)> = dots.filter(|d| beside.near[d.0.lump] != 0).collect();
            let mut some = dots.iter().skip((frame / 2 % 3) as usize).step_by(3);
            if given.is_none() && (holds || !some.any(|d| beside.deep(d.0, d.0.shown(moves)).is_some_and(|o| o.0 > BEGINS))) {
                *given = Given::default();
                continue;
            }
            let mut was = moves.to_vec();
            self.as_given(side, &mut was, given);
            self.give_way(side, moves, QUICK, 0.0, given, |moves| self.keep_dots_off(side, Mat4::IDENTITY, moves, &dots, &|dot, p| if holds { None } else { beside.deep(dot, p) }, PRESS, false, false));
            // it has two frames for this step: half of it now and the rest in the next, or it would go by jerks (but arms
            // round somebody are where they are to be)
            if !holds {
                self.halfway(side, &was, moves);
                self.settle_wrists(moves, true);
            }
        }
    }
}
