//! One who is limp taken hold of: the places hands have them by go where the hands go, and all the
//! rest of them hangs from those as it will.

use super::*;

/// A hand on one who is limp: on which bone, the place on it as it is taken hold of, and where the hand
/// has that place by the next step. Both in the world.
#[derive(Clone, Copy, Debug)]
pub struct Hold {
    pub bone: usize,
    pub at: Vec3,
    pub to: Vec3,
}

/// Farther than this in one step is no carrying: they have been put somewhere else, all of them.
const LEAPS: f32 = 0.5;

/// Newtons for each metre a place is off the hand that has it, what slows it on the way there, and the
/// most a hand pulls with, as a share of their weight. Arms and no winch: a limb that is caught under
/// them, or the ground against their back, holds them up instead of wringing a joint.
const PULLS: [f32; 3] = [20000.0, 900.0, 0.7];

/// The hands on one who is limp.
#[derive(Default)]
pub(super) struct Held {
    hands: Vec<RigidBodyHandle>,
    /// The game has said where they are to be since the last step.
    told: bool,
}

impl Held {
    pub(super) fn any(&self) -> bool {
        !self.hands.is_empty()
    }
}

impl World {
    /// Take hold of one who is off their feet, or go on holding them. They come up off the ground by
    /// these places alone, from however they lie, and hang limp from them. Call it each step, with the
    /// same places in the same order; the step after it is not called they are let go. Whoever walks
    /// is not in their way, and they not in theirs. False for one who is not limp.
    pub fn hold_limp(&mut self, name: &str, holds: &[Hold]) -> bool {
        let Some(k) = self.dolls.iter().position(|d| d.name == name && d.off_feet()) else { return false };
        let mut doll = self.dolls.remove(k);
        if !matches!(doll.act, Act::Limp { .. }) {
            // (whose fall was played has no limbs yet)
            self.embody(&mut doll, Vec3::ZERO, false, None);
        }
        let bodies = doll.handles();
        if doll.held.hands.len() != holds.len() {
            self.let_go_of(&mut doll);
            for hold in holds {
                let limb = bodies[doll.build.of[hold.bone]];
                let on = self.physics.bodies[limb].position().inverse_transform_point(hold.at);
                let hand = self.physics.insert_body(RigidBodyBuilder::kinematic_position_based().translation(hold.at));
                let mut joint = GenericJointBuilder::new(JointAxesMask::empty()).local_anchor2(on).contacts_enabled(false);
                for axis in [JointAxis::LinX, JointAxis::LinY, JointAxis::LinZ] {
                    let most = PULLS[2] * doll.weight * 9.81;
                    joint = joint.motor_model(axis, MotorModel::ForceBased).motor_position(axis, 0.0, PULLS[0], PULLS[1]).motor_max_force(axis, most);
                }
                self.physics.insert_impulse_joint(hand, limb, joint);
                doll.held.hands.push(hand);
            }
            self.solid_as(&bodies, car::keep::giving_groups());
            self.solver_as(&bodies, false);
            doll.lies = false;
        }
        let off: Vec<Vec3> = holds.iter().zip(&doll.held.hands).map(|(h, &hand)| h.to - self.physics.bodies[hand].translation()).collect();
        if off.iter().any(|by| by.length() > LEAPS) {
            let by = off.iter().sum::<Vec3>() / off.len() as f32;
            for &b in bodies.iter().chain(&doll.held.hands) {
                let body = &mut self.physics.bodies[b];
                body.set_translation(body.translation() + by, true);
            }
        }
        for (hold, &hand) in holds.iter().zip(&doll.held.hands) {
            self.physics.bodies[hand].set_next_kinematic_translation(hold.to);
        }
        for &b in &bodies {
            self.physics.bodies[b].wake_up(true);
        }
        doll.held.told = true;
        self.dolls.insert(k, doll);
        true
    }

    /// Before each step: whoever is no longer held falls.
    pub(super) fn holds_on(&mut self, doll: &mut Doll) {
        if doll.held.any() && !std::mem::take(&mut doll.held.told) {
            self.let_go_of(doll);
            let bodies = doll.handles();
            self.solid_as(&bodies, car::keep::living_groups());
            doll.now.t = 0.0;
        }
    }

    pub(super) fn let_go_of(&mut self, doll: &mut Doll) {
        for hand in doll.held.hands.drain(..) {
            self.physics.remove_body(hand);
        }
    }

    fn solid_as(&mut self, bodies: &[RigidBodyHandle], groups: InteractionGroups) {
        for c in bodies.iter().flat_map(|&b| self.physics.bodies[b].colliders().to_vec()).collect::<Vec<_>>() {
            self.physics.colliders[c].set_collision_groups(groups);
        }
    }

    pub(super) fn solver_as(&mut self, bodies: &[RigidBodyHandle], lies: bool) {
        for c in bodies.iter().flat_map(|&b| self.physics.bodies[b].colliders().to_vec()).collect::<Vec<_>>() {
            self.physics.colliders[c].set_solver_groups(car::keep::lying_groups(lies));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;

    /// Where each joint of her is.
    fn joints(world: &World) -> Vec<Vec3> {
        world.dolls[0].poses.iter().map(|p| p.translation).collect()
    }

    #[test]
    fn one_who_is_limp_is_lifted_from_where_she_lies_with_no_jump_and_hangs_from_the_hands() {
        for (way, played) in [(Vec3::Z, false), (Vec3::NEG_Z, false), (Vec3::Z, true)] {
            let mut world = level();
            let skin = person(&mut world);
            with(&mut world, &skin, "anna", Vec3::ZERO, 0.0);
            world.add_player(Vec3::new(0.0, 0.0, 4.0), 0.0);
            world.step(&Input::default());
            world.ragdolls = usize::from(!played);
            world.tumble("anna", way * 2.5);
            falls(&mut world, "anna", &[]);
            let bone = |name: &str| skin.bones.iter().position(|b| b.name.ends_with(name)).unwrap();
            let place = |world: &World, b: usize| {
                let doll = &world.dolls[0];
                doll.poses[doll.build.of[b]].translation
            };
            // by both her upper arms' joints on the chest, and over both knees
            let on = [("Spine1", "LeftArm"), ("Spine1", "RightArm"), ("LeftUpLeg", "LeftLeg"), ("RightUpLeg", "RightLeg")];
            let from: Vec<Hold> = on.iter().map(|(of, end)| { let at = place(&world, bone(end)); Hold { bone: bone(of), at, to: at } }).collect();
            let (mut was, mut most) = (joints(&world), 0.0f32);
            let mut last = vec![Vec3::ZERO; was.len()];
            for step in 0..150 {
                let up = Vec3::Y * 1.1 * (step as f32 / 120.0).min(1.0);
                let holds: Vec<Hold> = from.iter().map(|h| Hold { to: h.at + up, ..*h }).collect();
                assert!(world.hold_limp("anna", &holds));
                world.step(&Input::default());
                let now = joints(&world);
                // (an arm that slips off her falls as fast as it will: a jump is a step much longer than the last)
                let went: Vec<Vec3> = now.iter().zip(&was).map(|(a, b)| *a - *b).collect();
                most = most.max(went.iter().zip(&last).map(|(a, b)| a.length() - b.length()).fold(0.0, f32::max));
                (was, last) = (now, went);
                assert!(world.value("anna.apart").unwrap() < 0.05);
                // (a hand whips round on its wrist as its arm slips off her)
                assert!(world.value("anna.strained").unwrap() < 45.0);
            }
            assert!(most < 0.03, "a joint jumped {most}");
            // the hands have those places where they were told to be; the head and the shins hang
            for (h, (_, end)) in from.iter().zip(on) {
                let off = place(&world, bone(end)).distance(h.at + Vec3::Y * 1.1);
                assert!(off < 0.05, "{end} is {off} from the hand");
            }
            let high = |world: &World, name: &str| place(world, bone(name)).y;
            if way == Vec3::NEG_Z {
                // (on her back: knees do not bend the other way)
                assert!(high(&world, "LeftFoot") < high(&world, "LeftLeg") - 0.25, "her shins hang");
            }
            // let go, she falls, and comes to lie
            for _ in 0..300 {
                world.step(&Input::default());
            }
            assert!(high(&world, "Hips") < 0.3 && world.tumbling("anna").unwrap().still > 0.5);
            assert!(world.clips.is_empty(), "{:?}", world.clips);
        }
    }
}
