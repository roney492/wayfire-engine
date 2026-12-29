//! No joint goes further than such a joint does. The physics has a limit in each, and a hard blow, or a
//! hand that has them by an arm, takes it well past that: what it has done is put right after each step,
//! on the bodies themselves, so that they are drawn where they are solid.

use super::*;
use crate::lay::Given;

/// Radians a second in which a joint that was past what it turns as they came off their feet comes back.
const COMES_BACK: f32 = 5.0;
/// So little past it, in radians, is let be, or whoever lies on a limb would never come to rest.
const LETS: f32 = 0.01;
/// From how far from the eye nobody sees at once that a hand is in a side, in metres.
const FAR: f32 = 25.0;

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
    /// The frame a pose of each was last held to the limits before it was drawn.
    held: HashMap<String, u64>,
    /// How far each of their elbows is swung, the frame that was, and how far the frame before.
    swung: HashMap<String, (u64, [f32; 2], Option<[f32; 2]>)>,
    /// And how each of their arms gave way to the rest of them, the same.
    off: HashMap<String, (u64, [Given; 2], Option<[Given; 2]>)>,
    /// And how each leans back from a wall, and how far off it they are drawn, the same.
    pub(in crate::world) leant: HashMap<String, (u64, (Quat, Vec3), Option<(Quat, Vec3)>)>,
    /// The last frame each was said to have hold of somebody, or to be had hold of.
    holds: HashMap<String, u64>,
    carried: HashMap<String, u64>,
    /// Whether a pose may ask for anything: `World::limit_poses`.
    free: bool,
}

impl Limits {
    pub(super) fn asked(&self, name: &str) -> f32 {
        self.asked.get(name).copied().unwrap_or(0.0).to_degrees()
    }
}

/// How far past each way of turning in a joint a pose may be, that a game gives: how a limb is twisted
/// about its length is hardly told by a pose, and a boot is on what it stands on or holds by, which it
/// would come off. `arms` for a body whose arms are not seen to by `Skin::ease_arms`.
fn posed(role: Role, arms: bool) -> [f32; 3] {
    const ANY: f32 = f32::INFINITY;
    // (some degrees more than one who is limp: they put themselves into it)
    const GIVES: f32 = 0.17;
    // (in a run the hips tip and the shoulders go with it: a thigh is 37 degrees behind, an arm 69)
    const SWINGS: f32 = 0.44;
    match role {
        Role::Trunk | Role::Neck | Role::Head => [0.1; 3],
        // (drawn up, as by one who climbs, a thigh goes further out than one that hangs)
        Role::Thigh => [ANY, 0.3, SWINGS],
        Role::Shin => [ANY, GIVES, GIVES],
        // (told by the way the elbow bends, and only roughly)
        Role::Arm if arms => [0.6, GIVES, SWINGS],
        Role::Forearm if arms => [ANY, GIVES, GIVES],
        Role::Hand if arms => [ANY, GIVES, 0.35],
        _ => [ANY; 3],
    }
}

impl World {
    /// Posed people go no further in any joint than a body does, as limp ones do not: that is so from the
    /// start, for whoever has the legs of a person by the names of their bones, and `false` here has every
    /// pose drawn as it is given. Animals and things are never held to anything.
    pub fn limit_poses(&mut self, on: bool) {
        self.limits.free = !on;
    }

    /// Whether the pose of this one was held to the limits already in this frame, and what has been done
    /// to it since is meant.
    pub(crate) fn held_already(&self, name: &str) -> bool {
        self.limits.held.get(name) == Some(&self.frame)
    }

    /// It has been, `before` it is drawn or as it is, and was so many degrees past them.
    pub(crate) fn held_to_limits(&mut self, name: &str, past: f32, before: bool) {
        let asked = self.limits.asked.entry(name.into()).or_default();
        *asked = asked.max(past.to_radians());
        if before {
            self.limits.held.insert(name.into(), self.frame);
        }
    }

    /// How far their elbows were swung to spare their wrists in the frame before this one.
    pub(crate) fn elbows_swung(&self, name: &str) -> Option<[f32; 2]> {
        let &(frame, now, before) = self.limits.swung.get(name)?;
        // (posed twice in a frame, only the last is seen)
        if frame == self.frame { before } else { (frame + 1 == self.frame).then_some(now) }
    }

    pub(crate) fn elbows_have_swung(&mut self, name: &str, now: [f32; 2]) {
        let before = self.elbows_swung(name);
        self.limits.swung.insert(name.into(), (self.frame, now, before));
    }

    /// The one of this name has another in their arms in this frame, or on their shoulder: before either is
    /// posed. Where the arms of the two are then is for the game to say: brought off their own clothes, one
    /// would go into the other. Nor is the one who is carried drawn off a wall alone, and out of those arms:
    /// a game keeps the two of them clear of it. (`keep_apart` says the first of both by itself.)
    pub fn has_hold(&mut self, name: &str, of: &str) {
        self.have_arms_round([name, of]);
        self.limits.carried.insert(of.into(), self.frame);
    }

    /// The same for two who stand with their arms round each other, each on their own feet: a wall still keeps
    /// both of them out.
    pub fn have_arms_round(&mut self, two: [&str; 2]) {
        for who in two {
            self.limits.holds.insert(who.into(), self.frame);
        }
    }

    /// Whether `name` is held by or holds another, this step or the last. Hands laid on somebody stay there only
    /// if nothing moves either body afterwards, so idle movement is left off meanwhile.
    pub fn arms_round(&self, name: &str) -> bool {
        self.limits.holds.get(name).is_some_and(|&at| at + 1 >= self.frame)
    }

    pub(in crate::world) fn is_carried(&self, name: &str) -> bool {
        self.limits.carried.get(name) == Some(&self.frame)
    }

    /// The forearms and the hands of the one of this name out of the rest of them, going on from the frame
    /// before this one.
    pub(crate) fn keep_off_itself(&mut self, name: &str, skin: &crate::Skin, moves: &mut [Mat4]) {
        let was = self.limits.off.remove(name);
        let before = was.and_then(|(frame, now, before)| if frame == self.frame { before } else { (frame + 1 == self.frame).then_some(now) });
        let mut now = before.clone().unwrap_or_default();
        // (and what is in a hand goes where the hand goes, into the arm that was moved after it was put there)
        let holds = self.limits.holds.get(name) == Some(&self.frame) || self.has_in_hand(name) || self.apart.iter().any(|(two, kept)| kept.frame + 1 >= self.frame && (two.0 == name || two.1 == name));
        // (far from the eye each arm is looked to in one frame of eight, not in the same ones for everybody)
        let i = self.thing_at(name);
        let off = i.map_or(0.0, |i| self.how_far(crate::render::model_of(self, i).w_axis.truncate()));
        let turn = off < FAR || (self.frame / 2 + i.unwrap_or(0) as u64).is_multiple_of(4);
        skin.keep_off_itself(moves, &mut now, turn.then_some(self.frame), holds);
        self.limits.off.insert(name.into(), (self.frame, now, before));
    }

    /// Bring the joints of a person who is posed, by what takes each bone from the mesh to where it is
    /// drawn, back to what they do, their `arms` too or all but those. Gives the most degrees one of them
    /// was past it; None for whoever is no person, or whose limbs the engine has.
    pub(crate) fn jointed(&mut self, name: &str, bones: &mut [Mat4], arms: bool) -> Option<f32> {
        if self.limits.free {
            return None;
        }
        let thing = &self.things[self.thing_at(name)?];
        let mesh = &self.meshes[thing.mesh];
        let build = self.limits.builds.entry((thing.mesh, mesh.revision));
        let build = build.or_insert_with(|| Build::of(mesh).filter(|b| b.upright).map(std::sync::Arc::new));
        let build = build.clone().filter(|b| b.of.len() == bones.len())?;
        // (hidden, or the engine has their limbs)
        if bones[build.links[0].bone].determinant().abs() < 1e-9 || self.dolls.iter().any(|d| d.name == name && !matches!(d.act, Act::Gives(_) | Act::Eases { .. })) {
            return None;
        }
        let (mut poses, keep) = build.read(bones, true);
        let was = poses.clone();
        let mut most = 0.0f32;
        for i in 1..poses.len() {
            let link = &build.links[i];
            let on = was[link.above].rotation.inverse() * was[i].rotation;
            let mut gives = posed(link.role, arms);
            if link.role == Role::Arm && let Some(fore) = build.links.iter().position(|l| l.above == i && l.role == Role::Forearm) {
                // an elbow that is nearly straight does not tell how the arm above it is twisted
                let way = |k: usize| was[k].rotation * build.links[k].lies * Vec3::X;
                gives[0] += std::f32::consts::PI * (1.0 - awake::smooth(0.2, 0.45, way(i).cross(way(fore)).length()));
            }
            let to = build.within(i, on, gives);
            most = most.max(to.angle_between(on));
            // (each joint stays where it is on the part above)
            let hung = was[link.above].inverse_transform_point(was[i].translation);
            let above = poses[link.above];
            poses[i] = Pose::from_parts(above * hung, (above.rotation * to).normalize());
        }
        if most > 1e-3 {
            let on: Vec<Mat4> = poses.iter().map(|p| p.to_mat4()).collect();
            for (bone, (k, &l)) in bones.iter_mut().zip(keep.iter().zip(&build.of)) {
                *bone = on[l] * *k;
            }
        }
        Some(most.to_degrees())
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
    fn a_hand_does_not_go_into_the_thigh_of_whoever_has_it() {
        let mut world = level();
        let skin = person_with_hands(&mut world);
        with(&mut world, &skin, "anna", Vec3::ZERO, 0.0);
        let bone = |name: &str| skin.bones.iter().position(|b| b.name.ends_with(name)).expect("a bone");
        let stands = stood(&skin);
        let thigh = skin.joint(&stands, bone("LeftUpLeg")).lerp(skin.joint(&stands, bone("LeftLeg")), 0.4);
        let mut last: Option<Vec<Mat4>> = None;
        let (mut quickest, mut told) = (0.0f32, Vec::new());
        // nowhere near it, then with its wrist nearly in the middle of the thigh, then away again
        for (to, off) in [(thigh + Vec3::new(0.3, 0.0, 0.1), true), (thigh + Vec3::new(0.03, 0.0, 0.04), false), (thigh + Vec3::new(0.3, 0.0, 0.1), true)] {
            let mut pose = stands.clone();
            skin.bend_arm(0, &mut pose, to, Vec3::new(1.0, 0.0, -0.5));
            let mut drawn = Vec::new();
            for _ in 0..60 {
                world.step(&Input::default());
                drawn = skin.jointed(&mut world, "anna", pose.clone());
                skin.bend(&mut world, "anna", &drawn);
            }
            let deep = world.skins_in("anna", "anna").first().map_or(0.0, |s| s.depth);
            let hand = |moves: &[Mat4]| skin.joint(moves, bone("LeftHand"));
            told.push((deep, hand(&drawn).distance(hand(&pose))));
            assert!(deep < 0.012, "{:?}", world.skins_in("anna", "anna"));
            assert!(!off || told.last().expect("told").1 < 0.002, "left where it is posed when it is in nothing: {told:?}");
            let _ = last.replace(drawn);
        }
        println!("{told:?}");
        // and through it, no quicker from step to step than an arm goes
        let mut was = last.expect("drawn");
        for step in 0..120 {
            let to = thigh + Vec3::new(0.3 * (step as f32 * 0.06).cos(), 0.0, 0.04);
            let mut pose = stands.clone();
            skin.bend_arm(0, &mut pose, to, Vec3::new(1.0, 0.0, -0.5));
            world.step(&Input::default());
            let on = skin.jointed(&mut world, "anna", pose);
            skin.bend(&mut world, "anna", &on);
            if step > 0 {
                quickest = on.iter().zip(&was).map(|(a, b)| Quat::from_mat4(a).angle_between(Quat::from_mat4(b))).fold(quickest, f32::max);
            }
            was = on;
        }
        assert!(quickest < 0.5, "{quickest} in a step");
        world.limit_poses(false);
        let mut pose = stands.clone();
        skin.bend_arm(0, &mut pose, thigh + Vec3::new(0.03, 0.0, 0.04), Vec3::new(1.0, 0.0, -0.5));
        world.step(&Input::default());
        skin.bend(&mut world, "anna", &pose);
        let deep = world.skins_in("anna", "anna").first().map_or(0.0, |s| s.depth);
        println!("{told:?}, {quickest:.2} in a step; {deep:.3} in as it is posed");
        assert!(deep > 0.03, "this pose is in it: {deep}");
    }

    #[test]
    fn a_pose_too_far_off_to_be_seen_is_let_be_and_put_right_once_it_is_come_to() {
        let mut world = level();
        let skin = person_with_hands(&mut world);
        with(&mut world, &skin, "anna", Vec3::ZERO, 0.0);
        let bone = |name: &str| skin.bones.iter().position(|b| b.name.ends_with(name)).expect("a bone");
        let mut pose = stood(&skin);
        let thigh = skin.joint(&pose, bone("LeftUpLeg")).lerp(skin.joint(&pose, bone("LeftLeg")), 0.4);
        skin.bend_arm(0, &mut pose, thigh + Vec3::new(0.03, 0.0, 0.04), Vec3::new(1.0, 0.0, -0.5));
        let deep = [60.0, 10.0].map(|far| {
            world.camera.fixed = Some((Vec3::new(0.0, 2.0, far), Vec3::Y));
            for _ in 0..60 {
                world.step(&Input::default());
                skin.bend(&mut world, "anna", &pose);
            }
            world.skins_in("anna", "anna").first().map_or(0.0, |s| s.depth)
        });
        assert!(deep[0] > 0.03 && deep[1] < 0.012, "{deep:?}");
    }

    #[test]
    fn a_forearm_does_not_go_through_the_other() {
        let mut world = level();
        let skin = person_with_hands(&mut world);
        with(&mut world, &skin, "anna", Vec3::ZERO, 0.0);
        let bone = |name: &str| skin.bones.iter().position(|b| b.name.ends_with(name)).expect("a bone");
        // the right forearm across her, well off her chest, and the left wrist in the middle of it
        let mut pose = stood(&skin);
        let ahead = skin.joint(&pose, bone("Spine1")) + Vec3::new(0.05, 0.0, 0.35);
        skin.bend_arm(1, &mut pose, ahead, Vec3::new(-1.0, -0.5, 0.0));
        let middle = skin.joint(&pose, bone("RightForeArm")).lerp(skin.joint(&pose, bone("RightHand")), 0.6);
        skin.bend_arm(0, &mut pose, middle, Vec3::new(1.0, -0.5, 0.0));
        let deep = |world: &World| world.skins_in("anna", "anna").first().map_or(0.0, |s| s.depth);
        for _ in 0..60 {
            world.step(&Input::default());
            skin.bend(&mut world, "anna", &pose);
        }
        let (kept, sunk) = (deep(&world), world.skins_in("anna", "anna"));
        world.limit_poses(false);
        world.step(&Input::default());
        skin.bend(&mut world, "anna", &pose);
        println!("{kept:.3} in, {:.3} as it is posed; {sunk:?}", deep(&world));
        assert!(kept < 0.012, "{sunk:?}");
        assert!(deep(&world) > 0.02, "this pose is in it: {}", deep(&world));

        // but whoever has something in their hands, or somebody, has their arms where the game put them:
        // what they hold was laid by those, and would be in an arm that is moved after it
        world.limit_poses(true);
        let settles = |world: &mut World, holds: &dyn Fn(&mut World)| {
            for _ in 0..60 {
                world.step(&Input::default());
                holds(world);
                skin.bend(world, "anna", &pose);
            }
            deep(world)
        };
        world.held_by("axe", Some("anna"));
        let with_axe = settles(&mut world, &|_| ());
        world.held_by("axe", None);
        let with_him = settles(&mut world, &|w| w.has_hold("anna", "him"));
        let free = settles(&mut world, &|_| ());
        println!("her forearm is {with_axe:.3} in the other with an axe, {with_him:.3} with him, {free:.3} with nothing");
        assert!(with_axe > 0.02 && with_him > 0.02 && free < 0.012);
    }

    #[test]
    fn a_pose_that_asks_too_much_is_drawn_as_far_as_a_body_goes_and_any_other_as_it_is() {
        let mut world = level();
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

    /// Nothing is asked for: a wrist turned too far comes back by itself, the hand staying where it was by
    /// the middle of its palm, for it may be on something, and nothing jumps as it is turned further.
    #[test]
    fn a_wrist_that_is_turned_too_far_comes_back_and_the_hand_stays_on_what_it_holds() {
        let mut world = level();
        let skin = person_with_hands(&mut world);
        with(&mut world, &skin, "anna", Vec3::ZERO, 0.0);
        let place = |of: &str| skin.bones.iter().position(|b| b.name.ends_with(of)).expect("a bone");
        let [upper, fore, hand, middle] = ["LeftArm", "LeftForeArm", "LeftHand", "LeftHandMiddle1"].map(place);
        // the upper arm down, the forearm to the front, thumb up; and the hand turned from there
        let pose = |turn: Quat| {
            let mut moves = stood(&skin);
            let arm = Quat::from_rotation_z(-1.4);
            for (top, turn) in [(upper, arm), (fore, Quat::from_rotation_x(-1.4)), (hand, turn)] {
                let joint = moves[top].transform_point3(skin.bones[top].rest);
                let by = if top == upper { turn * Quat::from_mat4(&moves[top]).inverse() } else { turn };
                let by = Mat4::from_translation(joint) * Mat4::from_quat(by) * Mat4::from_translation(-joint);
                (top..moves.len()).filter(|&b| skin.hangs(b, top)).for_each(|b| moves[b] = by * moves[b]);
            }
            moves
        };
        let palm = |moves: &[Mat4]| moves[hand].transform_point3(skin.bones[hand].rest.lerp(skin.bones[middle].rest, 0.85));
        for (about, what) in [(Vec3::Z, "rolled"), (Vec3::X, "bent"), (Vec3::Y, "leant")] {
            for way in [1.0f32, -1.0] {
                let mut was: Option<Vec<Mat4>> = None;
                let (mut most, mut quickest, mut left, mut off) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
                // (from how she stands, and no pose of the sweep before)
                (0..2).for_each(|_| world.step(&Input::default()));
                for degrees in 0..=130 {
                    let given = pose(Quat::from_axis_angle(about, way * (degrees as f32).to_radians()));
                    world.limits.asked.clear();
                    world.step(&Input::default());
                    skin.bend(&mut world, "anna", &given);
                    most = most.max(world.value("anna.asked").expect("asked"));
                    let now = drawn(&world, "anna").1;
                    // (past a right angle no hand is on anything)
                    if degrees <= 90 {
                        off = off.max(palm(&now).distance(palm(&given)));
                    }
                    if let Some(was) = &was {
                        let turned = |(a, b): (&Mat4, &Mat4)| Quat::from_mat4(a).angle_between(Quat::from_mat4(b)).to_degrees();
                        quickest = was.iter().zip(&now).map(turned).fold(quickest, f32::max);
                    }
                    let past = skin.ease_arms(&now, &mut now.clone(), &mut None, false);
                    // (a hand leant over by more than that towards its thumb leaves the upper arm twisted
                    // up to 18 degrees too far, its elbow being as far round as it is swung)
                    assert!(past < if degrees <= 110 { 1.5 } else { 20.0 }, "{what} {way} by {degrees}: {past} left");
                    left = left.max(past);
                    was = Some(now);
                }
                println!("{what} {way}: asked {most:.0}, left {left:.1}, the palm {off:.3} off, {quickest:.1} degrees in a step");
                assert!(most > 15.0, "{what} {way}: {most} past");
                assert!(off < 0.02, "{what} {way}: the palm is {off} m from where it was");
                assert!(quickest < 13.0, "{what} {way}: something turns {quickest} degrees for one");
            }
        }
        // what a game does after it has asked for it is meant, and one that wants its poses as they are has them
        let given = pose(Quat::from_rotation_z(1.9));
        let moves = skin.jointed(&mut world, "anna", given.clone());
        assert_ne!(moves, given);
        skin.bend(&mut world, "anna", &given);
        assert_eq!(drawn(&world, "anna").1, given, "held a second time in a frame");
        world.step(&Input::default());
        world.limit_poses(false);
        skin.bend(&mut world, "anna", &given);
        assert_eq!(drawn(&world, "anna").1, given, "not asked for");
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
