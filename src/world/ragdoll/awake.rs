//! What one who is awake does of their own while they are thrown: hands out to what they fall on, the
//! chin off the ground, legs and arms beating the air on a long way down. And one who keeps their feet:
//! the trunk, the head and the arms give to a blow and come back to the pose the game has them in.

use super::*;

/// How hard the joints of one who is awake pull towards how they would be held, for each radian they
/// are off it, and what slows them on the way, for each radian a second: by what they carry.
const TONE: [f32; 2] = [90.0, 13.0];
/// The same for arms, in newton metres, and the most they pull: they take the weight of a body coming
/// down on them, and give under it.
const ARMS: [f32; 3] = [130.0, 9.0, 95.0];

impl Doll {
    /// How each link would be turned on the one above by one who sees the ground come, and how much
    /// they do about it, 0 to 1.
    fn braces(&self) -> (Vec<Option<Quat>>, f32) {
        let now = &self.now;
        let trunk = (self.poses[0].rotation * self.build.front).normalize();
        let (head, front) = (trunk * Vec3::Y, trunk * Vec3::Z);
        // the way they go over: as they move, or else as they lean
        let going = flat(now.velocity) + flat(head) * 2.0;
        let over = going.normalize_or(flat(front).normalize_or(Vec3::Z));
        let aloft = smooth(0.3, 0.7, now.airborne);
        let falls = smooth(0.15, 0.6, 1.0 - head.y).max(smooth(1.2, 3.0, now.velocity.length()));
        let beast = !self.build.upright;
        // (an animal kicks for as long as it is on its way)
        let speed = now.velocity.length();
        let awake = if beast { smooth(0.5, 2.0, speed) } else { falls * smooth(0.25, 1.0, speed) };
        let back = front.dot(over) < 0.0;
        let bent = |link: &Link, angle: f32| {
            let [low, high] = link.turns[2];
            link.lies * Quat::from_rotation_z(angle.to_radians().clamp(low, high)) * link.lies.inverse()
        };
        let on = (0..self.poses.len()).map(|i| {
            let link = &self.build.links[i];
            let above = self.poses[link.above].rotation;
            let side = (self.build.front.inverse() * (link.joint - self.build.links[0].joint)).x.signum();
            let beat = (now.t * 8.0 + side * 1.3).sin();
            let points = |world: Vec3| Quat::from_rotation_arc(link.lies * Vec3::X, (above.inverse() * world).normalize_or(link.lies * Vec3::X));
            let out = trunk * Vec3::X * side;
            Some(match link.role {
                Role::Leg => bent(link, 28.0 * (now.t * 8.0 + side * 0.9 + if link.joint.dot(self.build.front * Vec3::Z) > 0.0 { 2.2 } else { 0.0 }).sin()),
                Role::Neck | Role::Head if beast => bent(link, 12.0),
                Role::Trunk if beast => return None,
                Role::Trunk => bent(link, if back { 36.0 } else { 4.0 }),
                // the chin in when they go over backwards, and up when it is on to their face
                Role::Neck | Role::Head => bent(link, if back { 38.0 } else { -22.0 }),
                Role::Arm => {
                    let reach = over * if back { 0.5 } else { 0.75 } - Vec3::Y + out * 0.35;
                    let flail = out + trunk * Vec3::new(0.0, 0.25 + 0.5 * beat, 0.4);
                    points(reach.normalize().lerp(flail.normalize(), aloft))
                }
                Role::Forearm => bent(link, 22.0 + 25.0 * aloft),
                // the knees give, so that there is less far to fall
                Role::Thigh => bent(link, if back { 50.0 } else { 45.0 } + aloft * 25.0 * beat),
                Role::Shin => bent(link, 80.0 - aloft * 45.0),
                _ => return None,
            })
        });
        (on.collect(), awake)
    }
}

impl World {
    /// Out cold: from here on they do nothing about how they lie or fall, until they get up. One who
    /// has gone limp braces, reaches for what they fall on and beats the air, until this.
    pub fn faint(&mut self, name: &str) {
        if let Some(doll) = self.dolls.iter_mut().find(|d| d.name == name) {
            doll.awake = false;
        }
    }

    /// The joints of one who is awake pull towards how they would be.
    pub(super) fn brace(&mut self, doll: &Doll) {
        let Act::Limp { joints, .. } = &doll.act else { return };
        let (on, share) = if doll.awake { doll.braces() } else { (vec![None; joints.len() + 1], 0.0) };
        for (k, &joint) in joints.iter().enumerate() {
            let link = &doll.build.links[k + 1];
            let Some(joint) = self.physics.impulse_joints.get_mut(joint, false) else { continue };
            let aim = on[k + 1].map(|on| motor_angles(link.seat().inverse() * on * link.lies));
            for (n, axis) in [JointAxis::AngX, JointAxis::AngY, JointAxis::AngZ].into_iter().enumerate() {
                let (model, pulls, slows, most) = match link.role {
                    // (how it is twisted is left to it)
                    _ if n == 0 || share < 0.01 || aim.is_none() => (MotorModel::AccelerationBased, 0.0, FLESH, f32::MAX),
                    Role::Arm | Role::Forearm => (MotorModel::ForceBased, ARMS[0] * share, ARMS[1], ARMS[2]),
                    _ => (MotorModel::AccelerationBased, TONE[0] * share, FLESH + (TONE[1] - FLESH) * share, f32::MAX),
                };
                joint.data.set_motor_model(axis, model);
                joint.data.set_motor(axis, aim.map_or(0.0, |aim| aim[n]), 0.0, pulls, slows);
                joint.data.set_motor_max_force(axis, most);
            }
        }
    }
}

/// A turn as the motors of a joint measure it, about each axis.
fn motor_angles(turn: Quat) -> [f32; 3] {
    let turn = if turn.w < 0.0 { -turn } else { turn };
    [turn.x, turn.y, turn.z].map(|v| 2.0 * v.clamp(-1.0, 1.0).asin())
}

pub(super) fn smooth(from: f32, to: f32, at: f32) -> f32 {
    let t = ((at - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Seconds a blow is felt, and over how many at the end of them the last of it is let go.
const FEELS: f32 = 1.3;
const LETS_GO: f32 = 0.35;

/// Somebody on their feet who gives to a blow: a body for each part from the hips up, held to the pose
/// the game has them in by the joints.
pub(super) struct Gives {
    /// The hips first, which go as they are posed; None for a leg.
    bodies: Vec<Option<RigidBodyHandle>>,
    joints: Vec<Option<ImpulseJointHandle>>,
    /// How each link lies on its bone, and was last asked to be turned on the one above.
    seats: Vec<Pose>,
    aims: Vec<Quat>,
    left: f32,
    /// The frame a game has last asked for what is to be seen.
    asked: u64,
}

impl Gives {
    pub(super) fn handles(&self) -> impl Iterator<Item = RigidBodyHandle> + '_ {
        self.bodies.iter().flatten().copied()
    }
}

/// A bone's place, whatever its size.
fn rigid(m: Mat4) -> Pose {
    Pose::from_parts(m.w_axis.truncate(), m.to_scale_rotation_translation().1.normalize())
}

impl World {
    /// Somebody on their feet is struck at a point by what would send them off at this speed, and
    /// keeps their feet: the trunk, the head and the arms go with it, stopped by whatever is in the
    /// way, and come back to how the game has them. It goes with whatever pose they are in, and moves
    /// nobody from where they stand: that is `stagger`. One who is limp is sent on instead, and with
    /// more than `ragdolls` of them at it nothing is felt.
    ///
    /// What is seen is by `Skin::bend`; a game that dresses them asks `Skin::gives` first.
    pub fn flinch(&mut self, name: &str, velocity: Vec3, at: Vec3) {
        if self.limp(name).is_some() {
            return self.shove_limp(name, velocity, Some(at));
        }
        if let Some(w) = self.walker_mut(name) {
            w.reels = true;
        }
        let felt = |d: &Doll| matches!(d.act, Act::Gives(_));
        if self.dolls.iter().any(|d| d.name == name && !felt(d)) {
            return;
        }
        if !self.dolls.iter().any(|d| d.name == name) {
            if self.limp_now() >= self.ragdolls {
                return;
            }
            let Some(mut doll) = self.read_doll(name) else { return };
            self.hold_up(&mut doll);
            self.dolls.push(doll);
        }
        let doll = self.dolls.iter_mut().find(|d| d.name == name).expect("one that gives");
        let Act::Gives(gives) = &mut doll.act else { return };
        gives.left = FEELS;
        for (body, flesh) in gives.bodies.iter().zip(&doll.flesh).skip(1) {
            let Some(body) = body.map(|b| &mut self.physics.bodies[b]) else { continue };
            let (a, b, _) = flesh[0];
            let near = (-((body.position() * ((a + b) * 0.5)).distance(at) / 0.28).powi(2)).exp();
            body.set_linvel((body.linvel() + velocity * (0.8 * near)).clamp_length_max(8.0), true);
        }
    }

    /// Bodies for one who is held to a pose.
    fn hold_up(&mut self, doll: &mut Doll) {
        let id = self.name_id(&doll.name) as u128 | LIMP;
        let links = &doll.build.links;
        let mut legs = vec![false; links.len()];
        let (mut bodies, mut joints) = (Vec::new(), Vec::new());
        let aims = doll.turned();
        for (i, link) in links.iter().enumerate() {
            legs[i] = i > 0 && (legs[link.above] || matches!(link.role, Role::Thigh | Role::Leg | Role::Shin | Role::Foot | Role::Tail));
            if legs[i] {
                (bodies.push(None), joints.push(None));
                continue;
            }
            let body = if i == 0 { RigidBodyBuilder::kinematic_position_based() } else { RigidBodyBuilder::dynamic().gravity_scale(0.0).additional_solver_iterations(4) };
            let body = self.physics.insert_body(body.pose(doll.poses[i]).user_data(id));
            if i > 0 {
                for &(a, b, r) in &doll.flesh[i] {
                    let (long, mass) = (a.distance(b) + 2.0 * r, doll.weight * 6.0 * r * r * (a.distance(b) + r));
                    let flesh = ColliderBuilder::new(SharedShape::capsule(a, b, r))
                        .mass_properties(MassProperties::new((a + b) * 0.5, mass, Vec3::splat(mass * long * long / 9.0)))
                        .friction(0.4)
                        .collision_groups(car::keep::giving_groups())
                        .user_data(id);
                    self.physics.insert_collider(flesh, Some(body));
                }
            }
            bodies.push(Some(body));
            joints.push((i > 0).then(|| {
                let joint = GenericJointBuilder::new(JointAxesMask::LIN_AXES)
                    .local_frame1(Pose::from_translation(doll.joints[i]))
                    .contacts_enabled(false);
                self.physics.insert_impulse_joint(bodies[link.above].expect("only legs have none"), body, joint)
            }));
        }
        // no part of them is stopped by another: where the game has them they are in one another
        for i in 1..bodies.len() {
            for j in i + 1..bodies.len() {
                if let (Some(a), Some(b)) = (bodies[i], bodies[j])
                    && links[j].above != i
                {
                    self.physics.insert_impulse_joint(a, b, GenericJointBuilder::new(JointAxesMask::empty()).contacts_enabled(false));
                }
            }
        }
        let seats = links.iter().map(|l| rigid(doll.keep[l.bone]).inverse()).collect();
        doll.act = Act::Gives(Gives { bodies, joints, seats, aims, left: FEELS, asked: 0 });
    }

    /// What brings one who gives to a blow back to how the game has them: a spring at each joint, that
    /// turns all that hangs on it as one. A joint's own motor goes by the two parts that meet in it, and
    /// leaves a chest with a head and two arms on it bent back for as long as the blow is felt.
    pub(super) fn holds_up(&mut self, doll: &Doll) {
        let Act::Gives(gives) = &doll.act else { return };
        let links = &doll.build.links;
        let mut turns = vec![(Vec3::ZERO, Vec3::ZERO); links.len()];
        for (i, link) in links.iter().enumerate().skip(1) {
            let [Some(a), Some(b)] = [link.above, i].map(|i| gives.bodies[i].map(|b| &self.physics.bodies[b])) else { continue };
            // how fast it swings back, and how soon that is over
            let [swift, stiff]: [f32; 2] = match link.role {
                Role::Trunk => [9.0, 0.8],
                Role::Neck | Role::Head => [11.0, 0.8],
                _ => [10.0, 0.6],
            };
            let off = b.position().rotation * (a.position().rotation * gives.aims[i]).inverse();
            let off = if off.w < 0.0 { -off } else { off }.normalize().to_scaled_axis();
            let slows = 2.0 * stiff * swift;
            let back = (off * swift * swift + (b.angvel() - a.angvel()) * slows) / (1.0 + slows * DT + (swift * DT).powi(2));
            turns[i] = (back * -DT, b.translation());
        }
        for (i, body) in gives.bodies.iter().enumerate().skip(1) {
            let Some(body) = body.map(|b| &mut self.physics.bodies[b]) else { continue };
            let (mut on, middle) = (i, body.center_of_mass());
            while on > 0 {
                let (turn, joint) = turns[on];
                body.set_angvel(body.angvel() + turn, true);
                body.set_linvel(body.linvel() + turn.cross(middle - joint), true);
                on = links[on].above;
            }
        }
    }

    /// Whether one of this name is giving to a blow.
    pub(crate) fn flinches(&self, name: &str) -> bool {
        self.dolls.iter().any(|d| matches!(d.act, Act::Gives(_)) && d.name == name)
    }

    /// What is to be seen of a pose, `drawn[i]` taking bone `i` from the mesh at rest into the world,
    /// of one who gives to a blow. None for anybody else.
    pub(crate) fn given_way(&mut self, name: &str, drawn: &[Mat4], asked: bool) -> Option<Vec<Mat4>> {
        let doll = self.dolls.iter_mut().find(|d| d.name == name)?;
        let Act::Gives(gives) = &mut doll.act else { return None };
        // (what was asked for is as it is to be already)
        if !asked && gives.asked == self.frame || drawn.len() != doll.build.of.len() {
            return None;
        }
        if asked {
            gives.asked = self.frame;
        }
        let links = &doll.build.links;
        let to: Vec<Pose> = links.iter().zip(&gives.seats).map(|(l, seat)| rigid(drawn[l.bone]) * *seat).collect();
        let share = smooth(0.0, LETS_GO, gives.left);
        let mut seen = to.clone();
        // The bodies go with the pose, and the physics has only what a blow has put them off by: left to
        // follow it, arms would come long after how the game moves them.
        let mut goes = to.clone();
        for (i, link) in links.iter().enumerate().skip(1) {
            let on = to[link.above].rotation.inverse() * to[i].rotation;
            let hung = to[link.above].inverse_transform_point(to[i].translation);
            let (mut turn, mut turned) = (on, on);
            if let (Some(body), Some(above), Some(joint)) = (gives.bodies[i], gives.bodies[link.above], gives.joints[i]) {
                let is = |b: RigidBodyHandle| self.physics.bodies[b].position().rotation;
                let off = (gives.aims[i].inverse() * is(above).inverse() * is(body)).normalize();
                let off = if off.w < 0.0 { -off } else { off };
                (turn, turned) = (on * Quat::IDENTITY.slerp(off, share), on * off);
                gives.aims[i] = on;
                if let Some(joint) = self.physics.impulse_joints.get_mut(joint, false) {
                    joint.data.local_frame1 = Pose::from_translation(hung);
                }
            }
            for (chain, turn) in [(&mut seen, turn), (&mut goes, turned)] {
                let above = chain[link.above];
                chain[i] = Pose::from_parts(above * hung, (above.rotation * turn).normalize());
            }
        }
        for (&body, at) in gives.bodies.iter().zip(goes) {
            if let Some(body) = body {
                self.physics.bodies[body].set_position(at, true);
            }
        }
        let by: Vec<Mat4> = seen.iter().zip(&to).map(|(now, was)| (*now * was.inverse()).to_mat4()).collect();
        Some(drawn.iter().zip(&doll.build.of).map(|(m, &l)| by[l] * *m).collect())
    }
}

impl Gives {
    /// One step less of it; false once it is over.
    pub(super) fn goes_on(&mut self) -> bool {
        self.left -= DT;
        self.left > 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{draw, level, person, stood as arms_down, with};
    use super::*;

    /// How fast the head goes down as it comes to the ground, in metres a second.
    fn head_strikes(way: Vec3, awake: bool) -> f32 {
        let mut world = level();
        let skin = person(&mut world);
        with(&mut world, &skin, "anna", Vec3::ZERO, 0.0);
        world.tumble_struck("anna", way, Vec3::Y * 1.3);
        if !awake {
            world.faint("anna");
        }
        let head = |world: &World| {
            let doll = world.dolls.iter().find(|d| d.name == "anna").unwrap();
            let i = doll.build.links.iter().position(|l| l.role == Role::Head).unwrap();
            let (a, b, r) = doll.flesh[i][0];
            (doll.poses[i] * a).y.min((doll.poses[i] * b).y) - r
        };
        let mut was = head(&world);
        let mut worst = 0.0f32;
        for _ in 0..240 {
            world.step(&Input::default());
            let now = head(&world);
            if now < 0.12 {
                worst = worst.max((was - now) / DT);
            }
            was = now;
        }
        worst
    }

    #[test]
    fn one_who_is_awake_spares_their_head() {
        for way in [Vec3::Z, Vec3::NEG_Z, Vec3::X] {
            // (one fall more or less is chance)
            let mean = |awake: bool| [1.6, 2.2, 2.8, 3.4].map(|v| head_strikes(way * v + Vec3::Y * 0.3, awake)).iter().sum::<f32>() / 4.0;
            let (awake, out) = (mean(true), mean(false));
            // (on to the side the shoulder and a neck that bends no further have it out cold as well)
            let most = if way == Vec3::X { 4.0 } else { 0.6 * out };
            assert!(awake < most, "{way}: the head comes down at {awake} m/s, and at {out} out cold");
        }
    }

    #[test]
    fn one_who_keeps_their_feet_gives_to_a_blow_and_comes_back() {
        let mut world = level();
        let skin = person(&mut world);
        // a wall a hand's breadth from the elbow
        world.add_box("wall", Vec3::new(-0.45, 1.0, 0.0), Vec3::new(0.2, 2.0, 4.0), [0.5; 3], false);
        with(&mut world, &skin, "anna", Vec3::ZERO, 0.0);
        let bones = |world: &World| world.things.iter().find(|t| t.name == "anna").unwrap().bones.clone();
        let place = |of: &str| skin.bones.iter().position(|b| b.name.ends_with(of)).unwrap();
        for _ in 0..5 {
            world.step(&Input::default());
            draw(&mut world, &skin, "anna");
        }
        let stood = bones(&world);
        let turned = |now: &[Mat4], i: usize| Quat::from_mat4(&now[i]).angle_between(Quat::from_mat4(&stood[i])).to_degrees();
        for (at, way) in [(Vec3::new(0.0, 1.35, 0.15), Vec3::new(0.0, 0.0, -3.0)), (Vec3::new(0.2, 1.4, 0.0), Vec3::new(-3.0, 0.0, 0.0))] {
            world.flinch("anna", way, at);
            let (mut most, mut head, mut was) = (0.0f32, 0.0f32, bones(&world));
            for n in 0..90 {
                world.step(&Input::default());
                draw(&mut world, &skin, "anna");
                let now = bones(&world);
                (most, head) = (most.max(turned(&now, place("Spine1"))), head.max(turned(&now, place("Head"))));
                assert!(turned(&now, place("LeftFoot")) < 0.01 && turned(&now, place("Hips")) < 0.01, "the feet and the hips stay as they are posed");
                let leap = was.iter().zip(&now).map(|(a, b)| Quat::from_mat4(a).angle_between(Quat::from_mat4(b)).to_degrees()).fold(0.0, f32::max);
                assert!(leap < 20.0, "{leap} degrees in a step");
                let hand = (Mat4::from_translation(Vec3::ZERO) * now[place("RightHand")]).transform_point3(skin.bones[place("RightHand")].rest);
                assert!(hand.x > -0.37, "a hand in the wall at {hand}");
                // by itself, before it is let go
                assert!(n != 55 || turned(&now, place("Spine1")) < most * 0.5, "the chest is still bent");
                was = now;
            }
            assert!((5.0..45.0).contains(&most), "the chest gives {most} degrees");
            assert!(head < 70.0, "and the head {head}");
            assert!((0..stood.len()).all(|i| turned(&bones(&world), i) < 0.1), "as they stood");
            assert_eq!(world.value("anna.ragdoll"), Some(0.0));
            assert_eq!(world.value("ragdolls"), Some(0.0));
        }
        // and struck again, the game has her hands go to her face, each arm twisted as it likes
        world.flinch("anna", Vec3::new(0.0, 0.0, -2.0), Vec3::new(0.0, 1.4, 0.15));
        let mut hides = arms_down(&skin);
        for (b, bone) in skin.bones.iter().enumerate() {
            let side = bone.rest.x.signum();
            let to = match bone.name.trim_start_matches("rig:Left").trim_start_matches("rig:Right") {
                "Arm" => Vec3::new(-0.2 * side, 0.1, 1.0),
                "ForeArm" | "Hand" => Vec3::new(-0.5 * side, 0.9, -0.4),
                _ => continue,
            };
            let turn = Quat::from_axis_angle(to.normalize(), 2.6 * side) * Quat::from_rotation_arc(Vec3::X * side, to.normalize());
            let joint = hides[bone.parent.unwrap()].transform_point3(bone.rest);
            hides[b] = Mat4::from_rotation_translation(turn, joint - turn * bone.rest);
        }
        for _ in 0..50 {
            world.step(&Input::default());
            skin.bend(&mut world, "anna", &arms_down(&skin));
            skin.bend(&mut world, "anna", &hides);
        }
        assert_eq!(world.value("anna.ragdoll"), Some(4.0));
        for (b, (asked, seen)) in hides.iter().zip(bones(&world)).enumerate() {
            let off = Quat::from_mat4(asked).angle_between(Quat::from_mat4(&seen)).to_degrees();
            assert!(off < 15.0, "{} is {off} degrees from how the game has it", skin.bones[b].name);
        }
    }
}
