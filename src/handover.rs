//! Handing a body over from one way of moving it to another: from walking to being knocked back, from
//! somebody's arms to its own feet. The two never quite agree on the pose, and shown one after the
//! other every limb jumps. What they disagree by is taken at the moment they change and let go of over a
//! moment, so the new pose begins where the last one was seen.

use rapier3d::glamx::{Mat4, Quat, Vec3};

use crate::DT;
use crate::skin::Bone;

/// One for each body: [`Handover::begin`] when something else takes it, and every pose through
/// [`Handover::over`] on its way to the skin.
#[derive(Clone, Default)]
pub struct Handover {
    /// The pose as last seen.
    last: Vec<Mat4>,
    /// For each bone, how far it was from where the new pose has it, turned and moved, against its parent.
    off: Vec<(Quat, Vec3)>,
    left: f32,
    takes: f32,
    begins: bool,
}

/// How each bone sits on its parent: how it is turned, and where its joint is.
fn hinges(bones: &[Bone], moves: &[Mat4]) -> Vec<(Quat, Vec3)> {
    let world: Vec<(Quat, Vec3)> =
        bones.iter().zip(moves).map(|(bone, m)| (Quat::from_mat4(m), m.transform_point3(bone.rest))).collect();
    let on = |(i, bone): (usize, &Bone)| match bone.parent {
        Some(p) => {
            let back = world[p].0.inverse();
            (back * world[i].0, back * (world[i].1 - world[p].1))
        }
        None => world[i],
    };
    bones.iter().enumerate().map(on).collect()
}

impl Handover {
    /// Something else poses it from the next pose on, which is come to over `seconds`.
    pub fn begin(&mut self, seconds: f32) {
        (self.takes, self.begins) = (seconds, true);
    }

    /// `moves`, where each of `bones` is taken from rest, as they are to be shown at this step.
    pub fn over(&mut self, bones: &[Bone], mut moves: Vec<Mat4>) -> Vec<Mat4> {
        if std::mem::take(&mut self.begins) && self.last.len() == moves.len() {
            let pairs = hinges(bones, &self.last).into_iter().zip(hinges(bones, &moves));
            self.off = pairs.map(|(was, now)| ((was.0 * now.0.inverse()).normalize(), was.1 - now.1)).collect();
            self.left = self.takes;
        }
        if self.left > 0.0 {
            let share = self.left / self.takes;
            let share = share * share * (3.0 - 2.0 * share);
            let mut world: Vec<(Quat, Vec3)> = Vec::with_capacity(moves.len());
            for (i, (turned, at)) in hinges(bones, &moves).into_iter().enumerate() {
                let (off, moved) = self.off[i];
                let (turned, at) = (Quat::IDENTITY.slerp(off, share) * turned, at + moved * share);
                let (turned, at) = bones[i].parent.map_or((turned, at), |p| (world[p].0 * turned, world[p].1 + world[p].0 * at));
                moves[i] = Mat4::from_rotation_translation(turned, at - turned * bones[i].rest);
                world.push((turned, at));
            }
            self.left -= DT;
        }
        self.last.clone_from(&moves);
        moves
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An arm of three bones, each turned by `by` on the one before.
    fn arm(bones: &[Bone], by: f32) -> Vec<Mat4> {
        let mut at = Vec3::Y * by;
        let pose = |i: usize| {
            let turned = Quat::from_rotation_z(by * (i + 1) as f32);
            if i > 0 {
                at += Quat::from_rotation_z(by * i as f32) * Vec3::X * 0.3;
            }
            Mat4::from_rotation_translation(turned, at - turned * bones[i].rest)
        };
        (0..bones.len()).map(pose).collect()
    }

    #[test]
    fn a_new_pose_begins_where_the_last_was_seen_and_no_bone_jumps() {
        let bone = |i: usize| Bone { name: format!("b{i}"), parent: i.checked_sub(1), rest: Vec3::X * 0.3 * i as f32 };
        let bones: Vec<Bone> = (0..3).map(bone).collect();
        let mut body = Handover::default();
        let mut was = body.over(&bones, arm(&bones, 0.2));
        assert_eq!(was, arm(&bones, 0.2), "left alone it is shown as it is given");
        body.begin(0.2);
        for step in 0..16 {
            // the new pose goes on moving meanwhile
            let given = arm(&bones, -0.7 - 0.01 * step as f32);
            let now = body.over(&bones, given.clone());
            for i in 0..3 {
                let turned = Quat::from_mat4(&was[i]).angle_between(Quat::from_mat4(&now[i])).to_degrees();
                assert!(turned < 25.0, "bone {i} turns {turned} degrees at step {step}");
            }
            let long = now[1].transform_point3(bones[1].rest).distance(now[2].transform_point3(bones[2].rest));
            assert!((long - 0.3).abs() < 1e-4, "the bone is {long} long");
            if step > 12 {
                assert!(now.iter().zip(&given).all(|(a, b)| a.abs_diff_eq(*b, 1e-5)), "it ends as given");
            }
            was = now;
        }
    }
}
