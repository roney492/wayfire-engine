//! No joint goes further than such a joint does. The physics has a limit in each, and a hard blow, or a
//! hand that has them by an arm, takes it well past that: what it has done is put right after each step,
//! on the bodies themselves, so that they are drawn where they are solid.

use super::*;

/// Radians a second in which a joint that was past what it turns as they came off their feet comes back.
const COMES_BACK: f32 = 5.0;
/// So little past it, in radians, is let be, or whoever lies on a limb would never come to rest.
const LETS: f32 = 0.01;

impl Build {
    /// How far past what it turns each joint is.
    pub(super) fn slack(&self, poses: &[Pose]) -> Vec<[f32; 3]> {
        (0..self.links.len())
            .map(|i| {
                let link = &self.links[i];
                let turned = if i == 0 { [0.0; 3] } else { self.turned(i, poses[link.above].rotation.inverse() * poses[i].rotation) };
                std::array::from_fn(|k| (link.turns[k][0] - turned[k]).max(turned[k] - link.turns[k][1]).max(0.0))
            })
            .collect()
    }

    /// The turn of a link on the one above it that is nearest to `on` and no further than the joint goes.
    pub(super) fn within(&self, i: usize, on: Quat, slack: [f32; 3]) -> Quat {
        let link = &self.links[i];
        if i == 0 {
            return on;
        }
        // where a limb points is told apart from how it is twisted, where any twist will do
        if slack[0] == f32::INFINITY {
            let off = link.seat().inverse() * on * link.lies;
            let twist = Quat::from_xyzw(off.x, 0.0, 0.0, off.w).normalize();
            if !twist.is_nan() {
                let on = link.seat() * off * twist.inverse() * link.lies.inverse();
                let held = self.within(i, on, [std::f32::consts::TAU, slack[1], slack[2]]);
                return (held * link.lies * twist * link.lies.inverse()).normalize();
            }
        }
        let turned = self.turned(i, on);
        let held: [f32; 3] = std::array::from_fn(|k| {
            let [low, high] = link.turns[k];
            turned[k].clamp(low - slack[k], high + slack[k])
        });
        if held == turned {
            return on;
        }
        // (back from the angles as `about` tells them)
        let [x, y, z] = std::array::from_fn(|k| ((held[k] - (link.turns[k][0] + link.turns[k][1]) * 0.5) * 0.5).tan());
        (link.seat() * Quat::from_xyzw(x, y, z, 1.0).normalize() * link.lies.inverse()).normalize()
    }
}

/// How people are jointed, by mesh, and what has been asked of them.
#[derive(Default)]
pub(in crate::world) struct Limits {
    builds: HashMap<(usize, u32), Option<std::sync::Arc<Build>>>,
    asked: HashMap<String, f32>,
    /// Whether poses are held to the limits too: `World::limit_poses`.
    poses: bool,
}

impl Limits {
    pub(super) fn asked(&self, name: &str) -> f32 {
        self.asked.get(name).copied().unwrap_or(0.0).to_degrees()
    }
}

/// How far past each way of turning in a joint a pose may be, that a game gives: how a wrist is turned
/// is for `Skin::settle_wrists`, how a limb is twisted about its length is hardly told by a pose, and a
/// boot is on what it stands on or holds by, which it would come off.
fn posed(role: Role) -> [f32; 3] {
    const ANY: f32 = f32::INFINITY;
    // (some degrees more than one who is limp: a hand or a boot is on something, and would come off it)
    const GIVES: f32 = 0.17;
    // (in a run the hips tip and the shoulders go with it: a thigh is 37 degrees behind, an arm 69)
    const SWINGS: f32 = 0.44;
    match role {
        Role::Trunk | Role::Neck | Role::Head => [LETS; 3],
        // (told by the way the elbow bends, and only roughly)
        Role::Arm => [0.6, GIVES, SWINGS],
        // (drawn up, as by one who climbs, a thigh goes further out than one that hangs)
        Role::Thigh => [ANY, 0.3, SWINGS],
        Role::Shin | Role::Forearm => [ANY, GIVES, GIVES],
        _ => [ANY; 3],
    }
}

impl World {
    /// Hold posed people to the limits of their joints as well as limp ones. Off until a game's poses keep
    /// within them: a hand or a boot that is fitted to something comes off it when a joint is held back.
    pub fn limit_poses(&mut self, on: bool) {
        self.limits.poses = on;
    }

    /// Bring the joints of a person who is posed, by what takes each bone from the mesh to where it is
    /// drawn, back to what they do.
    pub(crate) fn jointed(&mut self, name: &str, bones: &mut Vec<Mat4>) {
        if !self.limits.poses {
            return;
        }
        let Some(thing) = self.things.iter().find(|t| t.name == name) else { return };
        let key = (thing.mesh, self.meshes[thing.mesh].revision);
        let mesh = &self.meshes[thing.mesh];
        let build = self.limits.builds.entry(key).or_insert_with(|| Build::of(mesh).filter(|b| b.upright).map(std::sync::Arc::new));
        let Some(build) = build.clone().filter(|b| b.of.len() == bones.len()) else { return };
        // (hidden, or the engine has their limbs)
        if bones[build.links[0].bone].determinant().abs() < 1e-9 || self.dolls.iter().any(|d| d.name == name && !matches!(d.act, Act::Gives(_) | Act::Eases { .. })) {
            return;
        }
        // (a climber's legs are fitted to the holds: held back, the boot would come off the face)
        let climbs = self.climbing(name).is_some();
        let (mut poses, keep) = build.read(bones, true);
        let was = poses.clone();
        let mut most = 0.0f32;
        for i in 1..poses.len() {
            let link = &build.links[i];
            let on = was[link.above].rotation.inverse() * was[i].rotation;
            let free = climbs && matches!(link.role, Role::Thigh | Role::Shin);
            let to = build.within(i, on, if free { [f32::INFINITY; 3] } else { posed(link.role) });
            most = most.max(to.angle_between(on));
            // (each joint stays where it is on the part above)
            let hung = was[link.above].inverse_transform_point(was[i].translation);
            let above = poses[link.above];
            poses[i] = Pose::from_parts(above * hung, (above.rotation * to).normalize());
        }
        if most > 1e-3 {
            let asked = self.limits.asked.entry(name.into()).or_default();
            *asked = asked.max(most);
            let on: Vec<Mat4> = poses.iter().map(|p| p.to_mat4()).collect();
            for (bone, (k, &l)) in bones.iter_mut().zip(keep.iter().zip(&build.of)) {
                *bone = on[l] * *k;
            }
        }
    }
}

impl Doll {
    /// One step less of what the joints were past their turns by.
    pub(super) fn slacken(&mut self) {
        self.slack.iter_mut().flatten().for_each(|s| *s = (*s - COMES_BACK * DT).max(0.0));
    }
}

impl World {
    /// Put back whatever joint is past what it turns. What hangs from it turns one way about it and the
    /// rest of them the other, each the less the heavier it is, and they stop going on past it.
    pub(super) fn keep_in_joint(&mut self, doll: &mut Doll) {
        let Act::Limp { bodies, .. } = &doll.act else { return };
        let bodies = bodies.clone();
        doll.slacken();
        let links = &doll.build.links;
        let mut poses: Vec<Pose> = bodies.iter().map(|&b| *self.physics.bodies[b].position()).collect();
        let mut hangs: Vec<f32> = bodies.iter().map(|&b| self.physics.bodies[b].mass()).collect();
        for i in (1..links.len()).rev() {
            hangs[links[i].above] += hangs[i];
        }
        let mut moved = false;
        for i in 1..links.len() {
            let above = links[i].above;
            let on = poses[above].rotation.inverse() * poses[i].rotation;
            let slack = doll.slack[i].map(|s| s + LETS);
            let to = doll.build.within(i, on, slack);
            let back = (poses[above].rotation * to * poses[i].rotation.inverse()).normalize();
            let (axis, angle) = back.to_axis_angle();
            let (axis, angle) = if angle > std::f32::consts::PI { (-axis, std::f32::consts::TAU - angle) } else { (axis, angle) };
            if angle < 1e-4 {
                continue;
            }
            moved = true;
            let share = 1.0 - hangs[i] / hangs[0];
            let joint = poses[i].translation;
            let (down, up) = (Quat::from_axis_angle(axis, angle * share), Quat::from_axis_angle(axis, -angle * (1.0 - share)));
            let mut below = vec![false; links.len()];
            for k in 0..links.len() {
                below[k] = k == i || k > i && below[links[k].above];
                let by = if below[k] { down } else { up };
                poses[k] = Pose::from_parts(joint + by * (poses[k].translation - joint), (by * poses[k].rotation).normalize());
            }
            // and no further that way
            let going = [i, above].map(|k| self.physics.bodies[bodies[k]].angvel());
            let past = -(going[0] - going[1]).dot(axis);
            if past > 0.0 {
                let heft = [i, above].map(|k| self.physics.bodies[bodies[k]].mass_properties().local_mprops.principal_inertia().max_element());
                let all = (heft[0] + heft[1]).max(1e-9);
                self.physics.bodies[bodies[i]].set_angvel(going[0] + axis * past * heft[1] / all, true);
                self.physics.bodies[bodies[above]].set_angvel(going[1] - axis * past * heft[0] / all, true);
            }
        }
        if moved {
            for (pose, &b) in poses.iter().zip(&bodies) {
                self.physics.bodies[b].set_position(*pose, true);
            }
        }
        doll.poses = poses;
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::super::*;
    use std::collections::BTreeMap;

    /// The most each kind of joint was past what it turns in any of these, in degrees: twisted, to the
    /// side and bent; and how far the whole back was bent, forward and backward.
    #[derive(Default)]
    struct Told {
        past: BTreeMap<String, [f32; 3]>,
        back: [f32; 2],
    }

    impl Told {
        fn see(&mut self, world: &World) {
            let Some(doll) = world.dolls.first() else { return };
            let on = doll.turned();
            for i in 1..on.len() {
                let link = &doll.build.links[i];
                let turned = doll.build.turned(i, on[i]);
                let most = self.past.entry(format!("{:?}", link.role)).or_default();
                for k in 0..3 {
                    let [low, high] = link.turns[k];
                    most[k] = most[k].max((low - turned[k]).max(turned[k] - high).to_degrees());
                }
            }
            let bend = doll.back_bent().to_degrees();
            self.back = [self.back[0].max(bend), self.back[1].min(bend)];
        }

        fn most(&self) -> f32 {
            self.past.values().flatten().copied().fold(0.0, f32::max)
        }
    }

    fn told(what: &str, told: &Told) {
        let past: Vec<String> = told.past.iter().map(|(role, by)| format!("{role} {:.0}/{:.0}/{:.0}", by[0], by[1], by[2])).collect();
        println!("{what}: most {:.1}, back {:.0} to {:.0}; {}", told.most(), told.back[1], told.back[0], past.join(", "));
    }

    fn slope(steep: f32) -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(256, 0.5, move |_, z| -(z - 1.0).max(0.0) * steep));
        world
    }

    #[test]
    fn a_pose_that_asks_too_much_is_drawn_as_far_as_a_body_goes_and_any_other_as_it_is() {
        let mut world = level();
        world.limit_poses(true);
        let skin = person(&mut world);
        with(&mut world, &skin, "anna", Vec3::ZERO, 0.0);
        world.step(&Input::default());
        assert_eq!(world.value("anna.asked"), Some(0.0));
        assert_eq!(drawn(&world, "anna").1, stood(&skin), "as she is posed");
        let place = |of: &str| skin.bones.iter().position(|b| b.name.ends_with(of)).expect("a bone");
        // a knee the wrong way, a neck and a back bent right back, an elbow the wrong way, a thigh up her back
        for (of, turn) in [
            ("LeftLeg", Quat::from_rotation_x(-0.9)),
            ("Head", Quat::from_rotation_x(-1.6)),
            ("Spine1", Quat::from_rotation_x(-1.3)),
            ("RightUpLeg", Quat::from_rotation_x(1.2)),
            ("LeftForeArm", Quat::from_rotation_y(1.0)),
        ] {
            let bone = place(of);
            let mut moves = vec![Mat4::IDENTITY; skin.bones.len()];
            let joint = skin.bones[bone].rest;
            for b in 0..moves.len() {
                let mut up = Some(b);
                while let Some(u) = up.filter(|&u| u != bone) {
                    up = skin.bones[u].parent;
                }
                if up.is_some() {
                    moves[b] = Mat4::from_translation(joint) * Mat4::from_quat(turn) * Mat4::from_translation(-joint);
                }
            }
            skin.bend(&mut world, "anna", &moves);
            let now = drawn(&world, "anna").1;
            let left = Quat::from_mat4(&now[bone]).to_axis_angle().1.to_degrees();
            let asked = world.value("anna.asked").expect("asked");
            println!("{of}: {left:.0} of {:.0}, asked {asked:.0} past", turn.to_axis_angle().1.to_degrees());
            // (an elbow is as bent as it was, the upper arm turned so that it is bent the way it goes)
            let went = Quat::from_mat4(&now[bone]).angle_between(turn).to_degrees();
            assert!(asked > 15.0 && went > 15.0, "{of} is bent {left}");
            world.limits.asked.clear();
            // and what is drawn asks nothing more, nor comes apart
            skin.bend(&mut world, "anna", &now);
            assert!(world.value("anna.asked").expect("asked") < 0.5, "{of} again");
            let at = |b: usize, p: Vec3| now[b].transform_point3(p);
            for (b, bone) in skin.bones.iter().enumerate() {
                assert!(bone.parent.is_none_or(|p| at(p, bone.rest).distance(at(b, bone.rest)) < 1e-3), "{} is off", bone.name);
            }
            world.limits.asked.clear();
        }
    }

    #[test]
    fn no_joint_of_one_who_is_hit_dropped_or_held_goes_past_what_a_body_does() {
        let mut worst = 0.0f32;
        for speed in [4.0, 8.0, 14.0, 22.0, 30.0] {
            for steep in [0.0, 0.5] {
                let mut all = Told::default();
                for facing in [0.0, 1.57, 3.14, 4.5] {
                    // by a bumper at the knees, by a bonnet at the hips and at the head
                    for high in [0.5, 1.0, 1.6] {
                        let mut world = slope(steep);
                        let skin = person(&mut world);
                        with(&mut world, &skin, "anna", Vec3::ZERO, facing);
                        world.step(&Input::default());
                        world.tumble_struck("anna", Vec3::new(0.0, 0.15 * speed, speed), Vec3::new(0.05, high, -0.1));
                        for step in 0..360 {
                            world.step(&Input::default());
                            // (as she stood her hands were further round than a wrist goes)
                            if step > 20 {
                                all.see(&world);
                            }
                        }
                    }
                }
                told(&format!("hit at {speed}, on a slope of {steep}"), &all);
                worst = worst.max(all.most());
            }
        }
        for high in [2.0, 6.0, 12.0] {
            let mut all = Told::default();
            for (k, facing) in [0.0, 1.57, 3.14].into_iter().enumerate() {
                let mut world = level();
                let skin = person(&mut world);
                with(&mut world, &skin, "anna", Vec3::Y * high, facing);
                world.step(&Input::default());
                world.tumble("anna", Vec3::new(k as f32, 0.0, 2.5));
                for step in 0..360 {
                    world.step(&Input::default());
                    if step > 20 {
                        all.see(&world);
                    }
                }
            }
            told(&format!("dropped {high}"), &all);
            worst = worst.max(all.most());
        }
        // by both wrists, by an ankle, under the back and the knees, and by the waist, swung about
        let bys: [&[&str]; 4] = [&["LeftHand", "RightHand"], &["LeftFoot"], &["Spine1", "LeftLeg", "RightLeg"], &["Hips"]];
        for by in bys {
            let mut all = Told::default();
            for way in [Vec3::Z, Vec3::NEG_Z] {
                let mut world = level();
                let skin = person(&mut world);
                with(&mut world, &skin, "anna", Vec3::ZERO, 0.0);
                world.step(&Input::default());
                world.tumble("anna", way * 2.5);
                falls(&mut world, "anna", &[]);
                let from: Vec<Hold> = by
                    .iter()
                    .map(|name| {
                        let bone = skin.bones.iter().position(|b| b.name.ends_with(name)).expect("a bone");
                        let doll = &world.dolls[0];
                        let at = doll.poses[doll.build.of[bone]].translation;
                        Hold { bone, at, to: at }
                    })
                    .collect();
                for step in 0..360 {
                    let t = step as f32 * DT;
                    let to = Vec3::new((t * 2.5).sin() * 0.8, 1.3 * (t / 1.5).min(1.0), 0.0);
                    let holds: Vec<Hold> = from.iter().map(|h| Hold { to: h.at + to, ..*h }).collect();
                    assert!(world.hold_limp("anna", &holds));
                    world.step(&Input::default());
                    all.see(&world);
                }
            }
            told(&format!("held by {by:?}"), &all);
            worst = worst.max(all.most());
        }
        assert!(worst < 3.0, "a joint went {worst} degrees past what it turns");
    }
}
