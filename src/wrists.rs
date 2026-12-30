//! The forearm's roll and what a wrist can do. A hand turned over at the end of a forearm that is
//! not would wring the skin between them to a stalk, so two bones along each forearm share the roll
//! between elbow and wrist; and a wrist can be told how far it is past what a person's does.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use rapier3d::glamx::{Mat4, Quat, Vec3};

use crate::hands::HandBones;
use crate::{Bone, Skin, World};

/// How a hand is turned from its forearm, in degrees: rolled with the palm down from facing the
/// body, thumb up; bent with the palm towards the forearm; and leant towards the thumb. `over` is
/// how far that is past what a person can do.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wrist {
    pub roll: f32,
    pub flex: f32,
    pub lean: f32,
    pub over: f32,
}

/// Degrees: the forearm's roll with the palm down and up, the wrist's flexion and extension, and
/// its lean towards the thumb and towards the little finger.
const ROLL: [f32; 2] = [80.0, 85.0];
const FLEX: [f32; 2] = [80.0, 70.0];
const LEAN: [f32; 2] = [20.0, 35.0];
/// Rolled further than this from the middle of its range, which no arm does, the forearm gives its
/// share up again, so that nothing jumps where one way round meets the other.
const GIVEN_UP: f32 = 170.0;

/// The bones of one arm.
#[derive(Clone, Copy)]
pub(crate) struct Arm {
    /// 0 is the left and 1 the right.
    side: usize,
    upper: usize,
    fore: usize,
    twists: Option<[usize; 2]>,
    hand: usize,
    /// Unit, of the hand as the model stands: along it, out of its palm, towards its thumb.
    along: Vec3,
    palm: Vec3,
    thumb: Vec3,
    /// From the wrist to the middle of what the hand closes on.
    grip: Vec3,
}

/// A wrist as it is turned, and what is to be turned about it for it to be no further than one goes.
struct Turned {
    wrist: Wrist,
    /// The forearm with no roll of its own, which way it goes, and the middle of what it rolls.
    plain: Quat,
    way: Vec3,
    middle: f32,
    /// The hand's roll about it, as it is and as far as it goes, and the hand turned so far and no further.
    spin: f32,
    held_spin: f32,
    held: Quat,
}

/// An elbow is swung no further than this many steps, of so many degrees, to spare a wrist; how many
/// degrees past what a joint does each degree of that has to be worth; and how much of the best of them
/// counts beside it, in degrees, so that nothing jumps from one to the other.
const SWUNG: i32 = 12;
const STEPS: f32 = 7.5;
const WORTH: f32 = 0.4;
const BESIDE: f32 = 2.5;
/// No elbow is swung by more degrees than this further, or back, than it was the frame before: two ways
/// round are as good as each other when a hand is turned far enough, and it would jump between them.
const FURTHER: f32 = 10.0;
/// What it costs an elbow to go into the ribs, in the same degrees, for half the width of the shoulders.
const RIBS: f32 = 150.0;

impl Skin {
    /// Two bones along each forearm, half way and at the wrist, which take the forearm's own pull
    /// on the skin by how far along it that is: what `settle_wrists` turns. For bones named as
    /// Mixamo names them. Call it as `add_bone`, after `remake_hands`. Returns how many forearms
    /// got them.
    pub fn add_twist_bones(&mut self, world: &mut World) -> usize {
        let mut given = 0;
        for side in 0..2 {
            let Some(HandBones { upper, fore, hand, along, across, palm, .. }) = self.hand_bones(side) else { continue };
            if self.wrists[side].is_some() || upper == fore {
                continue;
            }
            let (elbow, wrist) = (self.bones[fore].rest, self.bones[hand].rest);
            let name = self.bones[fore].name.clone();
            let twists = [(1, 0.5), (2, 1.0)].map(|(n, share)| {
                self.bones.push(Bone { name: format!("{name}Twist{n}"), parent: Some(fore), rest: elbow.lerp(wrist, share) });
                self.bones.len() - 1
            });
            let grip = self.grip_of(side);
            self.wrists[side] = Some(Arm { side, upper, fore, twists: Some(twists), hand, along, palm, thumb: -across, grip });
            given += 1;

            let (reach, chain) = (wrist - elbow, [fore, twists[0], twists[1]]);
            let mesh = &mut world.meshes[self.mesh];
            let back = self.by.inverse();
            mesh.skeleton.extend(twists.map(|t| (Some(fore), back.transform_point3(self.bones[t].rest))));
            for ((v, pull), held) in self.rest.iter().zip(&mut self.pulls).zip(&mut mesh.pulled) {
                let Some(k) = (0..4).find(|&k| pull.0[k] == fore && pull.1[k] > 0.0) else { continue };
                let t = ((Vec3::from_array(v.pos) - elbow).dot(reach) / reach.length_squared()).clamp(0.0, 1.0);
                let low = usize::from(t >= 0.5);
                let share = t * 2.0 - low as f32;
                // the further of the two takes the place of the weakest of the other three, whose
                // pull the rest make up
                let other = (0..4).filter(|&j| j != k).fold((k + 1) % 4, |a, j| if pull.1[j] < pull.1[a] { j } else { a });
                let weight = pull.1[k];
                (pull.0[k], pull.1[k]) = (chain[low], weight * (1.0 - share));
                (pull.0[other], pull.1[other]) = (chain[low + 1], weight * share);
                let total: f32 = pull.1.iter().sum();
                pull.1 = pull.1.map(|w| w / total);
                (held.bones, held.weights) = (pull.0.map(|b| b as u16), pull.1);
            }
        }
        given
    }

    /// The last step on any moves, for a skin that has its twist bones: the forearm and those two
    /// take a quarter, most and all of the hand's roll about the forearm, so that no joint wrings,
    /// and how each wrist is turned comes back, left then right. With `limited` a hand is first
    /// brought back to what a wrist can do, its fingers with it. Asked again of its own answer this
    /// changes nothing.
    pub fn settle_wrists(&self, moves: &mut [Mat4], limited: bool) -> [Option<Wrist>; 2] {
        self.wrists.map(|arm| arm.map(|arm| {
            let turned = self.settle(arm, moves, limited);
            if limited && turned.over > 0.0 {
                // a hand brought back by its bend has rolled a little with it
                self.settle(arm, moves, true);
            }
            turned
        }))
    }

    /// The middle of the palm, from the wrist.
    fn grip_of(&self, side: usize) -> Vec3 {
        self.hand_bones(side).map_or(Vec3::ZERO, |h| {
            let knuckles = (1..5).map(|f| self.bones[h.fingers[f][0]].rest).sum::<Vec3>() / 4.0;
            (knuckles - self.bones[h.hand].rest) * 0.85
        })
    }

    /// The bones of an arm, with its twist bones or without; none unless they are named as Mixamo names them.
    fn arm(&self, side: usize) -> Option<Arm> {
        let plain = || {
            let HandBones { upper, fore, hand, along, across, palm, .. } = self.hand_bones(side)?;
            (upper != fore).then(|| Arm { side, upper, fore, twists: None, hand, along, palm, thumb: -across, grip: self.grip_of(side) })
        };
        self.wrists[side].or_else(|| *self.arms[side].get_or_init(plain))
    }

    pub(crate) fn has_arms(&self) -> bool {
        (0..2).all(|side| self.arm(side).is_some())
    }

    /// How a wrist is turned with the shoulder, the elbow and itself at `joints`, the upper arm turned as
    /// `above` and the hand as `was`.
    fn turned(&self, arm: &Arm, [shoulder, elbow, wrist]: [Vec3; 3], above: Quat, was: Quat) -> Turned {
        let Arm { side, fore, hand, along, palm, thumb, .. } = *arm;
        let rest = |i: usize| self.bones[i].rest;
        let way = (wrist - elbow).normalize_or(Vec3::Y);
        let made = (rest(hand) - rest(fore)).normalize_or(Vec3::Y);
        // the forearm with no roll of its own: turned as the upper arm is, and swung to where it is
        let plain = (Quat::from_rotation_arc((above * made).normalize(), way) * above).normalize();
        // the hand from there: a roll about the forearm, and a bend before it
        let turned = plain.inverse() * was;
        let turned = if turned.w < 0.0 { -turned } else { turned };
        let spin = 2.0 * Vec3::new(turned.x, turned.y, turned.z).dot(made).atan2(turned.w);
        let bend = Quat::from_axis_angle(made, spin).inverse() * turned;

        // at neutral the palm faces as the elbow's hinge does on the left, and against it on the
        // right. A straight elbow has no hinge to measure from: there the model's own stands, and
        // the roll has no limits
        let upward = (elbow - shoulder).normalize_or(way);
        let sign = if side == 0 { 1.0 } else { -1.0 };
        let hinge = upward.cross(way) * sign;
        let still = plain * palm - way * (plain * palm).dot(way);
        let sure = ((upward.angle_between(way).to_degrees() - 15.0) / 15.0).clamp(0.0, 1.0);
        let neutral = still.cross(hinge).dot(way).atan2(still.dot(hinge));
        let from_neutral = (spin - neutral * sure + PI).rem_euclid(TAU) - PI;

        // the bend: where the hand points after it, towards the palm's side and towards the thumb
        let down = (palm - made * palm.dot(made)).normalize_or(made.any_orthonormal_vector());
        let aside = made.cross(down);
        let aside = if aside.dot(thumb) < 0.0 { -aside } else { aside };
        let points = bend * along;
        let roll = from_neutral.to_degrees() * sign;
        let flex = points.dot(down).atan2(points.dot(made)).to_degrees();
        let lean = points.dot(aside).clamp(-1.0, 1.0).asin().to_degrees();
        let out = (flex / FLEX[usize::from(flex < 0.0)]).hypot(lean / LEAN[usize::from(lean < 0.0)]);
        let bent_over = if out > 1.0 { flex.hypot(lean) * (1.0 - 1.0 / out) } else { 0.0 };
        let slack = (1.0 - sure) * 180.0;
        let [most, least] = [ROLL[0] + slack, -ROLL[1] - slack];
        let over = bent_over.max(roll - most).max(least - roll).max(0.0);

        let (mut held_spin, mut held) = (spin, was);
        if over > 1e-3 {
            held_spin += (roll.clamp(least, most) - roll).to_radians() * sign;
            let [flex, lean] = [flex, lean].map(|a| (a / out.max(1.0)).to_radians());
            let to = (made * flex.cos() + down * flex.sin()) * lean.cos() + aside * lean.sin();
            held = plain * Quat::from_axis_angle(made, held_spin) * Quat::from_rotation_arc(points, to.normalize()) * bend;
        }
        // the middle of the way a forearm goes is up to a quarter turn towards neutral
        let middle = neutral.sin() * sure * FRAC_PI_2;
        Turned { wrist: Wrist { roll, flex, lean, over }, plain, way, middle, spin, held_spin, held }
    }

    fn settle(&self, arm: Arm, moves: &mut [Mat4], limited: bool) -> Wrist {
        let Arm { upper, fore, hand, .. } = arm;
        let joints = [upper, fore, hand].map(|i| self.joint(moves, i));
        let [above, was] = [upper, hand].map(|i| Quat::from_mat4(&moves[i]));
        let Turned { wrist: told, plain, way, middle, mut spin, held_spin, held } = self.turned(&arm, joints, above, was);
        if limited && told.over > 1e-3 {
            spin = held_spin;
            // the hand and all that hangs from it, about the wrist
            self.swing(moves, hand, held * was.inverse());
        }
        let Some(twists) = arm.twists else { return told };
        // the skin's share is of the roll from where the forearm has none, taken the way round that
        // a forearm goes
        let from = (spin - middle + PI).rem_euclid(TAU) - PI;
        let given = GIVEN_UP.to_radians();
        let shared = middle + if from.abs() > given { from * (PI - from.abs()) / (PI - given) } else { from };
        let [_, elbow, wrist] = joints;
        for (bone, far, angle) in [(fore, 0.0, shared * 0.25), (twists[0], 0.5, shared * 0.625), (twists[1], 1.0, spin)] {
            let turn = Quat::from_axis_angle(way, angle) * plain;
            moves[bone] = Mat4::from_rotation_translation(turn, elbow.lerp(wrist, far) - turn * self.bones[bone].rest);
        }
        told
    }

    /// Both arms brought back to what a shoulder, an elbow and a wrist do. A hand stays where `asked` has
    /// it, by the middle of its palm, for it may be on something, or with something in hand (`holds`) by the
    /// middle of that: the elbow is swung about the line from
    /// the shoulder to the wrist as far as that helps, and only what is left of it turns the hand on what
    /// it holds. `swung` is how far each elbow was swung the frame before, if they were seen then, and comes
    /// to be how far it is. Gives by how many degrees the worse of them was past it.
    pub(crate) fn ease_arms(&self, asked: &[Mat4], moves: &mut [Mat4], swung: &mut Option<[f32; 2]>, holds: bool) -> f32 {
        let mut worst = 0.0f32;
        let before = swung.replace([0.0; 2]);
        for side in 0..2 {
            let (Some(arm), Some(shoulder)) = (self.arm(side), self.shoulder(side, moves)) else { continue };
            let bones = [arm.upper, arm.fore, arm.hand];
            let was = Quat::from_mat4(&asked[arm.hand]);
            let mut to = self.joint(asked, arm.hand);
            // (as thick as a haft or a handle)
            let grip = if holds { self.grip_at(side, 0.02).unwrap_or(arm.grip) } else { arm.grip };
            let on = to + was * grip;
            let past = |[s, e, w]: [Vec3; 3], above: Quat| {
                self.turned(&arm, [s, e, w], above, was).wrist.over + shoulder.past(e - s, w - e)
            };
            // how far the elbow and the middle of the forearm are in the ribs
            let trunk = [self.joint(moves, 0), (0..2).filter_map(|k| self.arm(k)).map(|a| self.joint(moves, a.upper)).sum::<Vec3>() * 0.5];
            let wide = trunk[1].distance(self.joint(moves, arm.upper));
            let deep = |[_, e, w]: [Vec3; 3]| {
                let off = |p: Vec3| {
                    let along = trunk[1] - trunk[0];
                    p.distance(trunk[0] + along * ((p - trunk[0]).dot(along) / along.length_squared().max(1e-6)).clamp(0.0, 1.0))
                };
                (wide - off(e)).max(wide - off(e.lerp(w, 0.5))).max(0.0)
            };
            let is = Quat::from_mat4(&moves[arm.hand]);
            self.swing(moves, arm.hand, was * is.inverse());
            let joints = bones.map(|i| self.joint(moves, i));
            let over = past(joints, Quat::from_mat4(&moves[arm.upper]));
            worst = worst.max(over);
            let last = before.map(|b| b[side]);
            if over < 0.1 && joints[2].distance(to) < 1e-3 && last.is_none_or(|by| by.abs() < 0.1) {
                // (the forearm's own roll always, or it would come and go with the rest of this)
                self.settle(arm, moves, true);
                continue;
            }
            let share = (over / 6.0).min(1.0);
            let mut turned = 0.0f32;
            for _ in 0..3 {
                let [s, e, _] = bones.map(|i| self.joint(moves, i));
                let above = Quat::from_mat4(&moves[arm.upper]);
                let line = (to - s).normalize_or(Vec3::NEG_Y);
                let turn = |by: f32| Quat::from_axis_angle(line, by.to_radians());
                let is = deep([s, e, to]);
                let costs: Vec<(f32, f32)> = (-SWUNG..=SWUNG)
                    .map(|k| {
                        let by = k as f32 * STEPS;
                        let joints = [s, s + turn(by) * (e - s), to];
                        let ribs = (deep(joints) - is).max(0.0) / wide.max(1e-3);
                        (by, past(joints, turn(by) * above) + by.abs() * WORTH + ribs * RIBS)
                    })
                    .collect();
                // the best of them, and those beside it by how near they come to it
                let best = costs.iter().map(|c| c.1).fold(f32::MAX, f32::min);
                let (sum, all) = costs.iter().fold((0.0, 0.0), |(sum, all), &(by, cost)| {
                    let counts = ((best - cost) / BESIDE).exp();
                    (sum + by * counts, all + counts)
                });
                let wants = turned + share * sum / all;
                let goes = last.map_or(wants, |last| wants.clamp(last - FURTHER, last + FURTHER));
                self.bend_arm(side, moves, to, turn(goes - turned) * (e - s));
                turned = goes;
                let joints = bones.map(|i| self.joint(moves, i));
                let held = self.turned(&arm, joints, Quat::from_mat4(&moves[arm.upper]), was).held;
                let is = Quat::from_mat4(&moves[arm.hand]);
                self.swing(moves, arm.hand, held * is.inverse());
                to = on - held * grip;
            }
            let e = self.joint(moves, arm.fore) - self.joint(moves, arm.upper);
            self.bend_arm(side, moves, to, e);
            swung.get_or_insert_default()[side] = turned;
            // (with the forearm where it has come to; and a hand brought back by its bend has rolled a little)
            for _ in 0..2 {
                self.settle(arm, moves, true);
            }
        }
        worst
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mesh, Vertex, world::Pulled};

    const FAT: f32 = 0.03;

    /// A left arm out to the side, palm down and thumb forward, with a tube of skin about its
    /// forearm that ends half on the hand.
    fn arm() -> (World, Skin) {
        let bone = |name: &str, parent, x: f32, z: f32| Bone { name: name.into(), parent, rest: Vec3::new(x, 0.0, z) };
        let mut bones = vec![bone("LeftArm", None, 0.0, 0.0), bone("LeftForeArm", Some(0), -0.3, 0.0), bone("LeftHand", Some(1), -0.55, 0.0)];
        for (f, finger) in ["Thumb", "Index", "Middle", "Ring", "Pinky"].into_iter().enumerate() {
            let mut parent = 2;
            for k in 1..=4 {
                bones.push(bone(&format!("LeftHand{finger}{k}"), Some(parent), -0.6 - 0.03 * k as f32, -0.05 + 0.02 * f as f32));
                parent = bones.len() - 1;
            }
        }
        let (mut rest, mut pulls) = (Vec::new(), Vec::new());
        for ring in 0..=25 {
            for k in 0..16 {
                let round = TAU * k as f32 / 16.0;
                let pos = [-0.3 - 0.01 * ring as f32, FAT * round.cos(), FAT * round.sin()];
                rest.push(Vertex { pos, normal: [0.0, 1.0, 0.0], color: [1.0; 3], uv: [0.0; 2] });
                pulls.push(if ring == 25 { ([1, 2, 0, 0], [0.5, 0.5, 0.0, 0.0]) } else { ([1, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]) });
            }
        }
        let mut world = World::new();
        let mut mesh = Mesh::new(rest.clone(), Vec::new(), None);
        mesh.pulled = vec![Pulled { bones: [0; 4], weights: [1.0, 0.0, 0.0, 0.0], hair: 0.0 }; rest.len()].into();
        let mesh = world.add_mesh(mesh);
        let mut skin = Skin::of(mesh, bones, rest, pulls);
        assert_eq!(skin.add_twist_bones(&mut world), 1);
        (world, skin)
    }

    /// Bone `from` and all after it turned by `turn` about `about`.
    fn turn(moves: &mut [Mat4], from: usize, about: Vec3, turn: Quat) {
        let by = Mat4::from_translation(about) * Mat4::from_quat(turn) * Mat4::from_translation(-about);
        moves.iter_mut().skip(from).for_each(|m| *m = by * *m);
    }

    #[test]
    fn a_hand_turned_over_does_not_wring_its_wrist() {
        let (mut world, skin) = arm();
        let wrist = skin.bones[2].rest;
        let mut was: Option<Vec<Mat4>> = None;
        for degrees in -170..=170 {
            let mut moves = vec![Mat4::IDENTITY; skin.bones.len()];
            turn(&mut moves, 2, wrist, Quat::from_rotation_x((degrees as f32).to_radians()));
            skin.settle_wrists(&mut moves, false);
            skin.pose(&mut world, &moves);
            let thin = world.mesh(skin.mesh).vertices.iter().map(|v| v.pos[1].hypot(v.pos[2])).fold(f32::MAX, f32::min);
            assert!(thin > 0.84 * FAT, "{degrees}: pinched to {thin}");
            let mut again = moves.clone();
            skin.settle_wrists(&mut again, false);
            let off = moves.iter().zip(&again).flat_map(|(a, b)| (*a - *b).to_cols_array()).fold(0.0, |m: f32, v| m.max(v.abs()));
            assert!(off < 1e-5, "{degrees}: asked again it moves {off}");
            if let Some(was) = &was {
                let step = moves.iter().zip(was).map(|(a, b)| Quat::from_mat4(a).angle_between(Quat::from_mat4(b)).to_degrees());
                assert!(step.fold(0.0, f32::max) < 3.0, "{degrees}: something jumps");
            }
            was = Some(moves);
        }
    }

    #[test]
    fn a_wrist_says_how_far_past_its_limits_it_is() {
        let (_, skin) = arm();
        let (elbow, hand) = (skin.bones[1].rest, 2);
        // the elbow bent forward, where neutral is the palm down; then the hand turned about the wrist
        let at = |way: Vec3, degrees: f32, limited: bool| {
            let mut moves = vec![Mat4::IDENTITY; skin.bones.len()];
            turn(&mut moves, 1, elbow, Quat::from_rotation_y(-PI / 2.0));
            let wrist = moves[hand].transform_point3(skin.bones[hand].rest);
            turn(&mut moves, hand, wrist, Quat::from_axis_angle(way, degrees.to_radians()));
            let wrist = skin.settle_wrists(&mut moves, limited)[0].expect("a wrist");
            (wrist, moves)
        };
        let (still, _) = at(Vec3::X, 0.0, false);
        assert!(still.over == 0.0 && still.roll.abs() < 0.1 && still.flex.abs() < 0.1 && still.lean.abs() < 0.1, "{still:?}");
        // forward is -Z: pronation is about it, flexion about -X
        let (rolled, _) = at(Vec3::NEG_Z, 120.0, false);
        assert!((rolled.roll - 120.0).abs() < 0.1 && (rolled.over - 40.0).abs() < 0.1, "{rolled:?}");
        let (bent, _) = at(Vec3::NEG_X, 100.0, false);
        assert!((bent.flex - 100.0).abs() < 0.1 && (bent.over - 20.0).abs() < 0.1, "{bent:?}");
        for (way, degrees) in [(Vec3::NEG_Z, 120.0), (Vec3::NEG_Z, -130.0), (Vec3::NEG_X, 100.0), (Vec3::Y, 60.0)] {
            let (_, mut held) = at(way, degrees, true);
            let now = skin.settle_wrists(&mut held, false)[0].expect("a wrist");
            assert!(now.over < 0.1, "held to its limits after {degrees} about {way}: {now:?}");
            // and the fingers came with the hand
            let [wrist, tip] = [hand, 9].map(|i| held[i].transform_point3(skin.bones[i].rest));
            let made = skin.bones[9].rest.distance(skin.bones[hand].rest);
            assert!((wrist.distance(tip) - made).abs() < 1e-5, "{} not {made}", wrist.distance(tip));
        }
    }
}
