//! Two bodies kept out of each other, all of each of them, when either is posed: `World::keep_apart`, once
//! a frame for a pair that is near, the last thing done to their moves before they are smoothed (`Steady`) or
//! `Skin::bend`. It goes by the skin that is drawn and not by capsules, so what is meant to touch does:
//! what is in the other comes out until it is on it, and nothing that is not in it is moved.
//!
//! What each of them is made of is the points of its skin, filed by the bone that pulls them most: a part
//! is a bone, however small, and one with a nose or a lip has a bone for it (`Skin::add_bone`).

use rapier3d::glamx::{Mat4, Quat, Vec3};

use crate::hands::HandBones;
use crate::lay::{About, Dot, Felt, GATHERS, Given};
use crate::touch::Limb;
use crate::{Skin, World};

/// Skins that are no further in each other than this, in metres, touch.
const GIVE: f32 = 0.003;
/// How far a back leans and a neck bends out of it, and how much further in a step, in radians; and how
/// much of that is left at the next, for it to come back of itself.
const MOST: [f32; 2] = [0.35, 0.45];
const QUICK: [f32; 2] = [0.04, 0.08];
const KEPT: f32 = 0.85;
/// Nobody is asked to step aside for less than this, for they would by and by for what a back and a neck
/// can do; and no further in a step, in metres.
const STANDS: f32 = 0.002;
const STEP: f32 = 0.015;
/// How much of the thickness of two arms has to go through each other for one to be bent round the other.
const CORE: f32 = 0.6;
/// Only what of the one is no further than about this from the other is looked at, in metres.
const ABOUT: f32 = 0.2;
/// Two whose hips are further apart than this have nothing to do with each other, in metres.
const NEAR: f32 = 2.2;

/// One of two bodies, as it is posed and stood.
pub struct Posed<'a> {
    pub name: &'a str,
    pub skin: &'a Skin,
    /// What its model is drawn at, and what each bone is moved by, as `Skin::bend` takes it. Both are
    /// put to how the engine has the body while it is limp, and not moved.
    pub at: Mat4,
    pub moves: &'a mut [Mat4],
    /// How much of the way its left and its right hand are laid on the other, palm and fingers: 1 to hold
    /// somebody, 0 for hands that are only to be out of them.
    pub lies: [f32; 2],
}

/// Two parts, one's and the other's, by what the names of their bones have in them, that are meant to be
/// on each other, and how far in, in metres; `f32::INFINITY` leaves the two of them alone.
pub type Meant<'a> = (&'a str, &'a str, f32);

/// How one of them gave way at a step.
#[derive(Clone, Default)]
struct Done {
    /// Its back and its neck, and how they would be if they could go there at once.
    turns: [Quat; 2],
    to: [Quat; 2],
    arms: [Given; 2],
}

impl Done {
    /// As much further on its way as a back or a neck goes in a step.
    fn go_on(&mut self, part: usize) {
        let (now, to) = (self.turns[part], self.to[part]);
        self.turns[part] = now.slerp(to, (QUICK[part] / now.angle_between(to).max(1e-6)).min(1.0)).normalize();
    }
}

/// The same for both, as last done and the frame before that.
#[derive(Default)]
pub(super) struct Kept {
    pub(super) frame: u64,
    now: [Done; 2],
    before: Option<[Done; 2]>,
}

/// What each bone of one is kept out of: the other's skin, with what is meant to be in it left out.
struct Others {
    felts: Vec<Felt>,
    of: Vec<usize>,
}

impl Others {
    fn deep(&self, bone: usize, p: Vec3) -> Option<(f32, Vec3)> {
        self.felts[self.of[bone]].deep(p)
    }
}

/// How far each bone of one may be in each of the other's.
fn allowed(one: &Skin, other: &Skin, meant: &[Meant]) -> (Vec<Vec<f32>>, Vec<usize>) {
    let mut kinds: Vec<Vec<f32>> = Vec::new();
    // (most bones are meant for the same, and that is looked up once)
    let mut known: Vec<(Vec<bool>, usize)> = Vec::new();
    let of = one.bones.iter().map(|b| {
        let mine: Vec<bool> = meant.iter().map(|m| b.name.contains(m.0)).collect();
        if let Some(same) = known.iter().find(|k| k.0 == mine) {
            return same.1;
        }
        let lets = |o: &crate::Bone| meant.iter().zip(&mine).filter(|(m, mine)| **mine && o.name.contains(m.1)).map(|(m, _)| m.2 - GIVE).fold(0.0, f32::max);
        let kind: Vec<f32> = other.bones.iter().map(lets).collect();
        let at = kinds.iter().position(|k| *k == kind).unwrap_or_else(|| {
            kinds.push(kind);
            kinds.len() - 1
        });
        known.push((mine, at));
        at
    });
    let of = of.collect();
    (kinds, of)
}

/// The bones of a body by what they do when it gives way.
pub(super) struct Joints {
    /// The back from the waist up, and the neck and the head.
    pub(super) turn: [Vec<usize>; 2],
    /// Which of those a bone goes with, or 2 for the hips and the legs and 3 for the arms.
    pub(super) of: Vec<usize>,
    /// The upper arms, from joint to joint at rest.
    uppers: Vec<(usize, Vec3, Vec3)>,
}

impl Joints {
    pub(super) fn of(skin: &Skin) -> Joints {
        let named = |part: &str| (0..skin.bones.len()).filter(|&b| skin.bones[b].name.ends_with(part)).collect::<Vec<_>>();
        let back = [named("Spine"), named("Spine1"), named("Spine2")].concat();
        let neck = [named("Neck"), named("Head")].concat();
        let arms = (0..2).filter_map(|side| skin.hand_bones(side));
        let uppers: Vec<_> = arms.map(|h| (h.upper, skin.bones[h.upper].rest, skin.bones[h.fore].rest)).collect();
        let on = |b: usize, top: Option<&usize>| top.is_some_and(|&t| skin.hangs(b, t));
        let of = (0..skin.bones.len()).map(|b| match b {
            b if uppers.iter().any(|u| skin.hangs(b, u.0)) => 3,
            b if on(b, neck.first()) => 1,
            b if on(b, back.first()) => 0,
            _ => 2,
        });
        let of = of.collect();
        Joints { turn: [back, neck], of, uppers }
    }
}

impl World {
    /// Two bodies out of each other, every part of the one and every part of the other: what is in it
    /// comes out until it touches and no further, and what is on it, or off it, stays where its pose has
    /// it. The arms and the hands give way first, each its own, no further than an arm goes; then the
    /// necks and the backs lean from it, both of them alike. Feet are never moved: what is left is how far
    /// each of the two would have to stand from there, for the game to walk them. Parts
    /// that are `meant` to be on each other are let in as far as that. One who is limp or down is lain as
    /// they are, and the other gives way alone.
    ///
    /// To be called for the same two in the same order, once a frame: it goes on from how they gave way in
    /// the last, and nothing jumps. Arms are looked to in every frame. How to lean takes as long again, so the
    /// two take turns at that, and whether they stand too near is told in every other frame. `World::skins_in`
    /// tells how deep any part of the one is in the other.
    pub fn keep_apart(&mut self, mut two: [Posed; 2], meant: &[Meant]) -> [Vec3; 2] {
        let limp = [0, 1].map(|k| {
            let Some((at, moves)) = two[k].skin.limp(self, two[k].name) else { return false };
            two[k].at = at;
            two[k].moves.copy_from_slice(&moves);
            true
        });
        let hips = [0, 1].map(|k| (two[k].at * two[k].moves[0]).transform_point3(two[k].skin.bones[0].rest));
        let pair = (two[0].name.to_string(), two[1].name.to_string());
        let frame = self.frame;
        // (those who have parted are forgotten)
        self.apart.retain(|_, kept| kept.frame + 1 >= frame);
        if limp == [true; 2] || hips[0].distance(hips[1]) > NEAR {
            return [Vec3::ZERO; 2];
        }
        let mut kept = self.apart.remove(&pair).unwrap_or_default();
        if kept.frame != frame {
            // posed twice in a frame, only the last is seen
            kept.before = (kept.frame + 1 == frame).then(|| std::mem::take(&mut kept.now));
            kept.frame = frame;
        }
        let was = kept.before.clone().unwrap_or_default();
        let mut done = was.clone();

        let turned = meant.iter().map(|&(a, b, deep)| (b, a, deep)).collect::<Vec<_>>();
        let lets = [allowed(two[0].skin, two[1].skin, meant), allowed(two[1].skin, two[0].skin, &turned)];
        let joints = [0, 1].map(|k| Joints::of(two[k].skin));
        // whose turn it is to look for how to lean, both of them at first; the other goes on as it was going,
        // as one does by turns who has somebody limp
        let turns = [0, 1].map(|k| !limp[k] && (kept.before.is_none() || frame % 2 == k as u64));
        let posed = [0, 1].map(|k| two[k].moves.to_vec());
        let mut leant = [0, 1].map(|k| {
            if limp[k] || turns[k] {
                return false;
            }
            (0..2).for_each(|part| done[k].go_on(part));
            self.lean(&mut two[k], &joints[k], done[k].turns)
        });
        // most of them is nowhere near the other, as they are posed or as that came out in the last step
        let middles = [0, 1].map(|k| {
            let (skin, at, mut shown) = (two[k].skin, two[k].at, posed[k].clone());
            joints[k].turn.iter().zip(done[k].turns).for_each(|(bones, turn)| skin.turn_by(bones, &mut shown, turn));
            (0..2).for_each(|side| skin.as_given(side, &mut shown, &done[k].arms[side]));
            skin.middles(&shown, at).zip(skin.middles(&posed[k], at)).collect::<Vec<_>>()
        });
        let about = [0, 1].map(|k| About::of(middles[k].iter().flat_map(|&(a, b)| [a, b]), ABOUT));
        let near = [0, 1].map(|k| middles[k].iter().map(|&(a, b)| about[1 - k].any(a) || about[1 - k].any(b)).collect::<Vec<_>>());

        // the skin of the other for `k`, moved so: his arms are his to take away, but not his shoulders,
        // unless he can not
        let others = |two: &[Posed; 2], moves: &[Mat4], k: usize, arms: bool| {
            let (o, (kinds, of)) = (&two[1 - k], &lets[k]);
            let but = |d: &Dot| !arms && joints[1 - k].of[d.bone] == 3 && !joints[1 - k].uppers.iter().any(|u| d.on_shoulder(u));
            let felts = kinds.iter().map(|kind| o.skin.felt_less(moves, o.at, |d| if !d.within(&near[1 - k]) || but(d) { f32::INFINITY } else { kind[d.bone] })).collect();
            Others { felts, of: of.clone() }
        };

        // the backs and the necks, each half of it if both can: the first out of how the other is posed, the
        // other out of how the first has come to lean; and where they will have come to
        let mut comes = [if leant[0] { two[0].moves.to_vec() } else { posed[0].clone() }, posed[1].clone()];
        // (what each of them was kept out of, to go by again while the other has not leant)
        let mut bodies = [None, None];
        for k in 0..2 {
            if !turns[k] {
                continue;
            }
            let body = others(&two, &comes[1 - k], k, limp[1 - k]);
            let (skin, at) = (two[k].skin, two[k].at);
            for (part, bones) in joints[k].turn.iter().enumerate() {
                let dots: Vec<&Dot> = skin.dots_near(&near[k], |b| joints[k].of[b] == part).collect();
                let deep = |bone: usize, p: Vec3| body.deep(bone, p);
                let mine = if k == 0 && !limp[1] { 0.5 } else { 1.0 };
                let give = GIVE + (skin.deepest(&dots, at, &comes[k], &deep).0 - GIVE).max(0.0) * (1.0 - mine);
                let before = was[k].turns[part];
                let from = Quat::IDENTITY.slerp(before, KEPT);
                done[k].to[part] = skin.turn_out(bones, &dots, at, &mut comes[k], &deep, give, MOST[part], from);
                done[k].go_on(part);
            }
            bodies[k] = Some(body);
            leant[k] = self.lean(&mut two[k], &joints[k], done[k].turns);
        }

        // where that is not enough, they stand too near
        let mut steps = [Vec3::ZERO; 2];
        let k = usize::from(limp[0]);
        if turns[k] {
            let body = bodies[k].take().filter(|_| !leant[1 - k]);
            let body = body.unwrap_or_else(|| others(&two, two[1 - k].moves, k, limp[1 - k]));
            let dots: Vec<&Dot> = two[k].skin.dots_near(&near[k], |b| joints[k].of[b] != 3).collect();
            let (deep, way) = two[k].skin.deepest(&dots, two[k].at, &comes[k], &|bone, p| body.deep(bone, p));
            let step = way * (deep - GIVE - STANDS).clamp(0.0, STEP);
            steps[k] = if limp[1 - k] { step } else { step * 0.5 };
            steps[1 - k] = if limp[1 - k] { Vec3::ZERO } else { step * -0.5 };
            bodies[k] = Some(body);
        }

        // the arms last, for they hang from the rest: of whoever has hold of the other out of the body of
        // that one, and then of that one out of all there is of them, for an arm between a side and an arm
        // would have nowhere to go
        let holds = [0, 1].map(|k| two[k].lies[0] + two[k].lies[1]);
        let first = usize::from(holds[1] >= holds[0]);
        for k in [first, 1 - first] {
            if limp[k] {
                continue;
            }
            let all = k != first || limp[1 - k];
            let body = bodies[k].take().filter(|_| all == limp[1 - k] && !leant[1 - k]);
            let body = body.unwrap_or_else(|| others(&two, two[1 - k].moves, k, all));
            // (by the core of each: the skin of them settles the rest, and leaves no gap)
            let core = |k: usize| two[k].skin.limbs(self, two[k].moves, two[k].at).map(|(b, (p, q, thick))| (b, (p, q, thick * CORE)));
            let round: Vec<Limb> = core(1 - k).filter(|&(b, _)| all && joints[1 - k].of[b] == 3).map(|l| l.1).collect();
            let mine: Vec<(usize, Limb)> = core(k).collect();
            for side in 0..2 {
                let Some(HandBones { upper, fore, hand, .. }) = two[k].skin.hand_bones(side) else { continue };
                let thick = [upper, fore].map(|bone| mine.iter().find(|l| l.0 == bone).map_or(0.0, |l| l.1.2));
                let p = &mut two[k];
                // (most of the time none of it is near the other)
                let dots: Vec<&Dot> = p.skin.dots_near(&near[k], |b| p.skin.hangs(b, upper)).collect();
                let near = dots.iter().any(|d| body.felts[body.of[hand]].deep(p.at.transform_point3(d.shown(p.moves))).is_some());
                if !near && p.lies[side] == 0.0 && was[k].arms[side].is_none() {
                    continue;
                }
                p.skin.lay_arm_round(side, p.at, p.moves, &body.felts[body.of[hand]], Some((&round, thick)), GIVE, p.lies[side], if limp[1 - k] { GATHERS } else { crate::lay::QUICK }, &mut done[k].arms[side]);
            }
        }
        kept.now = done;
        self.apart.insert(pair, kept);
        steps
    }

    /// Lean the back and the neck of one, no further than those go. Gives whether there was any need to.
    fn lean(&mut self, one: &mut Posed, joints: &Joints, turns: [Quat; 2]) -> bool {
        if turns.iter().all(|turn| turn.angle_between(Quat::IDENTITY) < 1e-4) {
            return false;
        }
        joints.turn.iter().zip(turns).for_each(|(bones, turn)| one.skin.turn_by(bones, one.moves, turn));
        let mut on: Vec<Mat4> = one.moves.iter().map(|&m| m * one.skin.by).collect();
        self.jointed(one.name, &mut on, false);
        let off = one.skin.by.inverse();
        one.moves.iter_mut().zip(on).for_each(|(m, on)| *m = on * off);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::ragdoll::tests::{level, person_with_hands, stood, with};
    use super::*;
    use crate::{Input, Steady};
    use std::f32::consts::PI;

    /// Turn a bone and what hangs on it, for the poses of these.
    fn turn(skin: &Skin, moves: &mut [Mat4], bone: &str, by: Quat) {
        let bone = skin.bones.iter().position(|b| b.name.ends_with(bone)).expect("a bone");
        skin.swing(moves, bone, by);
    }

    fn deepest(world: &World, part: &str) -> f32 {
        world.skins_in("anna", "ben").iter().filter(|s| s.part.contains(part)).map(|s| s.depth).fold(0.0, f32::max)
    }

    /// Ben stands before Anna and faces her, so far off, each in a pose, for so many steps. Gives the
    /// furthest any bone turned in one.
    fn meet(world: &mut World, skin: &Skin, far: f32, poses: [&[Mat4]; 2], lies: [f32; 2], meant: &[Meant], steps: usize) -> f32 {
        with(world, skin, "anna", Vec3::ZERO, 0.0);
        with(world, skin, "ben", Vec3::Z * far, PI);
        let mut feet = [Vec3::ZERO, Vec3::Z * far];
        let (mut last, mut quickest) = (poses.map(<[Mat4]>::to_vec), 0.0f32);
        for step in 0..=steps {
            world.step(&Input::default());
            let mut moves = poses.map(<[Mat4]>::to_vec);
            let at = [0, 1].map(|k| Mat4::from_rotation_translation(Quat::from_rotation_y(k as f32 * PI), feet[k]));
            // (at first as they are posed)
            if step > 0 {
                let [a, b] = &mut moves;
                let one = Posed { name: "anna", skin, at: at[0], moves: a, lies };
                let other = Posed { name: "ben", skin, at: at[1], moves: b, lies: [0.0; 2] };
                let on = world.keep_apart([one, other], meant);
                (0..2).for_each(|k| feet[k] += on[k].with_y(0.0));
            }
            for (k, name) in ["anna", "ben"].into_iter().enumerate() {
                skin.bend(world, name, &moves[k]);
                world.place_thing(name, at[k]);
            }
            let turned = |(a, b): (&Mat4, &Mat4)| Quat::from_mat4(a).angle_between(Quat::from_mat4(b));
            quickest = last.iter().flatten().zip(moves.iter().flatten()).map(turned).fold(quickest, f32::max);
            last = moves;
        }
        quickest
    }

    #[test]
    fn two_who_stand_in_each_other_come_out_until_they_touch() {
        let mut world = level();
        let skin = person_with_hands(&mut world);
        let mut pose = stood(&skin);
        // the upper arm forward, which has the forearm in the other's side and through an arm
        turn(&skin, &mut pose, "LeftArm", Quat::from_rotation_x(-0.9));
        for far in [0.18, 0.22, 0.3] {
            meet(&mut world, &skin, far, [&pose, &pose], [0.0; 2], &[], 0);
            let before = deepest(&world, "");
            let quickest = meet(&mut world, &skin, far, [&pose, &pose], [0.0; 2], &[], 90);
            let (after, off) = (deepest(&world, ""), world.skins_off("anna", "", "ben").unwrap_or(9.0));
            println!("{far} m apart: {before:.3} in, then {after:.3}, {off:.4} off, {quickest:.2} in a step");
            assert!(before > 0.03 && after < 0.012, "{far}: {before} in, then {:?}", world.skins_in("anna", "ben"));
            assert!(off < 0.006, "{far}: they are {off} apart");
            assert!(quickest < 0.5, "{far}: {quickest} in a step");
        }
    }

    #[test]
    fn faces_that_are_meant_to_meet_do_and_others_do_not() {
        let mut world = level();
        let skin = person_with_hands(&mut world);
        let mut pose = stood(&skin);
        turn(&skin, &mut pose, "Neck", Quat::from_rotation_x(0.25));
        let head = skin.bones.iter().position(|b| b.name.ends_with("Head")).expect("a head");
        let mut told = Vec::new();
        for meant in [0.0, 0.012, f32::INFINITY] {
            meet(&mut world, &skin, 0.28, [&pose, &pose], [0.0; 2], &[("Head", "Head", meant)], 60);
            let turned = Quat::from_mat4(&world.things.iter().find(|t| t.name == "anna").expect("she is there").bones[head]);
            told.push((deepest(&world, "Head"), turned.angle_between(Quat::from_mat4(&pose[head]))));
        }
        println!("{told:?}");
        // (this head has sixteen sides: skin on skin is up to a centimetre in it)
        assert!(told[0].0 < 0.013 && told[0].1 > 0.02, "kept off, and on it: {told:?}");
        assert!((0.005..0.015).contains(&(told[1].0 - told[0].0)), "in as far as is meant: {told:?}");
        assert!(told[2].0 > 0.025 && told[2].1 < 1e-3, "left alone: {told:?}");
    }

    #[test]
    fn arms_that_hold_somebody_lie_on_their_back() {
        let mut world = level();
        let skin = person_with_hands(&mut world);
        let stands = stood(&skin);
        let mut holds = stands.clone();
        // round him under his arms, the hands off his back by some way and the forearms in his sides
        for (side, out) in [(0, 1.0), (1, -1.0)] {
            skin.bend_arm(side, &mut holds, Vec3::new(0.08 * out, 1.2, 0.44), Vec3::new(out, -0.3, 0.0));
        }
        meet(&mut world, &skin, 0.27, [&holds, &stands], [1.0; 2], &[], 60);
        for hand in ["LeftHand", "RightHand"] {
            let (deep, off) = (deepest(&world, hand), world.skins_off("anna", hand, "ben").unwrap_or(9.0));
            println!("{hand}: {deep:.3} in, {off:.4} off");
            assert!(deep < 0.012 && off < 0.006, "{hand}: {deep} in him, {off} off him");
        }
        // (her arms are as short as his shoulders are wide: past those they do not go round)
        let into = world.skins_in("anna", "ben").into_iter().filter(|s| s.into.contains("Spine")).map(|s| s.depth).fold(0.0, f32::max);
        assert!(into < 0.015, "{:?}", world.skins_in("anna", "ben"));
    }

    #[test]
    fn a_hand_does_not_go_into_one_who_lies_there() {
        let mut world = level();
        let skin = person_with_hands(&mut world);
        with(&mut world, &skin, "ben", Vec3::ZERO, 0.0);
        world.step(&Input::default());
        world.tumble("ben", Vec3::Z * 2.0);
        (0..240).for_each(|_| world.step(&Input::default()));
        let bone = |name: &str| skin.bones.iter().position(|b| b.name.ends_with(name)).expect("a bone");
        let (at, limp) = skin.limp(&world, "ben").expect("he is limp");
        let place = |name: &str| at.transform_point3(skin.joint(&limp, bone(name)));
        let (chest, along) = (place("Spine1").lerp(place("Neck"), 0.5), place("Neck") - place("Spine"));
        // beside him and facing him, a hand held out into his chest
        let mut pose = stood(&skin);
        turn(&skin, &mut pose, "LeftArm", Quat::from_rotation_x(-1.2));
        let facing = along.cross(Vec3::Y).normalize();
        let stands = [facing, -facing].map(|facing| {
            let turned = Quat::from_rotation_y(facing.x.atan2(facing.z));
            Mat4::from_rotation_translation(turned, chest + Vec3::Y * 0.08 - turned * skin.joint(&pose, bone("LeftHandMiddle1")))
        });
        // (on the side of him where nothing else of her is in him)
        world.add_static("anna", skin.mesh, stands[0], None);
        skin.bend(&mut world, "anna", &pose);
        let clear = world.skins_in("anna", "ben").iter().all(|s| s.part.contains("Left") && !s.part.contains("Leg"));
        let stand = stands[usize::from(!clear)];
        world.place_thing("anna", stand);
        for step in 0..40 {
            world.step(&Input::default());
            let mut moves = pose.clone();
            if step > 0 {
                let him = &mut vec![Mat4::IDENTITY; pose.len()];
                let one = Posed { name: "anna", skin: &skin, at: stand, moves: &mut moves, lies: [0.0; 2] };
                let on = world.keep_apart([one, Posed { name: "ben", skin: &skin, at: Mat4::IDENTITY, moves: him, lies: [0.0; 2] }], &[]);
                assert_eq!(on[1], Vec3::ZERO);
            }
            skin.bend(&mut world, "anna", &moves);
            if step == 0 {
                assert!(deepest(&world, "Hand") > 0.025, "{:?}", world.skins_in("anna", "ben"));
            }
        }
        let (deep, off) = (deepest(&world, ""), world.skins_off("anna", "LeftHand", "ben").unwrap_or(9.0));
        println!("{deep:.3} in him, {off:.4} off");
        assert!(deep < 0.01 && off < 0.02, "{off} off, {:?}", world.skins_in("anna", "ben"));
    }

    #[test]
    fn the_arm_of_one_who_is_carried_comes_out_of_their_own_thigh_and_a_hand_that_has_hold_stays() {
        use crate::world::ragdoll::tests::{person_with_hands, stood};
        let mut world = World::new();
        let skin = person_with_hands(&mut world);
        world.add_static("anna", skin.mesh, Mat4::IDENTITY, None);
        let bone = |name: &str| skin.bones.iter().position(|b| b.name.ends_with(name)).expect("a bone");
        let stands = stood(&skin);
        let thigh = skin.joint(&stands, bone("LeftUpLeg")).lerp(skin.joint(&stands, bone("LeftLeg")), 0.4);
        let mut pose = stands.clone();
        skin.bend_arm(0, &mut pose, thigh + Vec3::new(0.03, 0.0, 0.04), Vec3::new(1.0, 0.0, -0.5));
        // (the other of the two is far off)
        let other = skin.felt(&stands, Mat4::from_translation(Vec3::Z * 5.0), |_| false);
        let mut deep = |moves: Vec<Mat4>| {
            world.set_bones("anna", moves);
            world.skins_in("anna", "anna").first().map_or(0.0, |s| s.depth)
        };
        let posed = deep(pose.clone());
        let mut given = Given::default();
        for _ in 0..60 {
            let mut moves = pose.clone();
            skin.free_arm(0, Mat4::IDENTITY, &mut moves, &other, false, 0.003, &mut given);
            let left = deep(moves);
            assert!(posed > 0.03 && left < 0.012, "{posed} as it is posed, {left} left");
        }
        // one whose elbow alone is in the other gives way with that, and its hand stays
        let mut reach = stands.clone();
        let wrist = skin.joint(&stands, bone("LeftArm")) + Vec3::new(-0.05, -0.25, 0.3);
        skin.bend_arm(0, &mut reach, wrist, Vec3::new(1.0, -0.4, 0.0));
        let elbow = skin.joint(&reach, bone("LeftForeArm"));
        let post = skin.felt(&stands, Mat4::from_translation(elbow + Vec3::new(0.1, 0.0, -0.02) - thigh), |b| !skin.bones[b].name.ends_with("LeftUpLeg"));
        let gone = |on: bool| {
            let mut given = Given::default();
            let mut moves = reach.clone();
            for _ in 0..60 {
                moves.clone_from(&reach);
                skin.free_arm(0, Mat4::IDENTITY, &mut moves, &post, on, 0.003, &mut given);
            }
            (skin.joint(&moves, bone("LeftHand")).distance(wrist), skin.joint(&moves, bone("LeftForeArm")).distance(elbow))
        };
        let ((held, bent), (free, _)) = (gone(true), gone(false));
        assert!(bent > 0.01 && held < 0.02 && held <= free + 0.001, "hand {held} and {free}, elbow {bent}");
    }

    // (two real people who wrestle are put back by it for a step or two now and then, by up to 6 cm. Kept apart
    // after they are smoothed they are not, but are as deep in each other over the whole of it, for an arm
    // gives way no quicker, and then it is seen to snap: a forearm by 93 degrees in a step)
    #[test]
    fn smoothing_them_afterwards_hardly_puts_them_back_in_each_other() {
        let mut world = level();
        let skin = person_with_hands(&mut world);
        let at = [0, 1].map(|k| Mat4::from_rotation_translation(Quat::from_rotation_y(k as f32 * PI), Vec3::Z * 0.3 * k as f32));
        with(&mut world, &skin, "anna", Vec3::ZERO, 0.0);
        with(&mut world, &skin, "ben", Vec3::Z * 0.3, PI);
        // an arm of each flung into the other and back, quicker than anything is let turn
        let stands = stood(&skin);
        let mut into = stands.clone();
        turn(&skin, &mut into, "LeftArm", Quat::from_rotation_x(-0.9));
        turn(&skin, &mut into, "LeftForeArm", Quat::from_rotation_y(-0.7));
        let mut steady = [Steady::default(), Steady::default()];
        let (mut last, mut quickest, mut put_back, mut held) = (None::<[Vec<Mat4>; 2]>, 0.0f32, 0.0f32, 0);
        for step in 0..32 {
            world.step(&Input::default());
            let pose = if (6..26).contains(&step) { &into } else { &stands };
            let mut moves = ["anna", "ben"].map(|name| skin.jointed(&mut world, name, pose.clone()));
            let [a, b] = &mut moves;
            let one = Posed { name: "anna", skin: &skin, at: at[0], moves: a, lies: [0.0; 2] };
            world.keep_apart([one, Posed { name: "ben", skin: &skin, at: at[1], moves: b, lies: [0.0; 2] }], &[]);
            let drawn = |world: &mut World, moves: &[Vec<Mat4>; 2]| {
                (0..2).for_each(|k| skin.bend(world, ["anna", "ben"][k], &moves[k]));
                deepest(world, "")
            };
            let apart = drawn(&mut world, &moves);
            let smooth = [0, 1].map(|k| steady[k].keep(step + 1, &skin.bones, at[k], moves[k].clone()));
            held += usize::from(smooth != moves);
            put_back = put_back.max(drawn(&mut world, &smooth) - apart);
            let turned = |(a, b): (&Mat4, &Mat4)| Quat::from_mat4(a).angle_between(Quat::from_mat4(b));
            quickest = last.iter().flatten().flatten().zip(smooth.iter().flatten()).map(turned).fold(quickest, f32::max);
            last = Some(smooth);
        }
        println!("held back in {held} steps, {put_back:.4} deeper for it at the most, {quickest:.2} in a step");
        assert!(held >= 2 && put_back < 0.003 && quickest < 0.53, "{held} {put_back} {quickest}");
    }
}
