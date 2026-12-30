//! Bodies off their feet, limb by limb. Any thing with a skeleton that `World::tumble` takes off its
//! feet falls as its limbs do: a solid for each part that has flesh, joined as the bones are and bent
//! no further than such a joint bends. What each part is, and so how it bends, is told by the names
//! rigs give their bones: nothing is set up for a character.
//!
//! The physics moves no more than `World::ragdolls` of them at once, those nearest the camera; the
//! rest play a fall, and lie. All of them get up from however they lie by `World::get_up`, or as somebody
//! was recorded doing it by `Skin::get_up`.

use super::*;
use crate::handover::Handover;

mod awake;
mod beasts;
mod held;
mod limits;
mod recorded;
pub(super) use limits::Limits;
pub use held::Hold;

/// Set in the `user_data` of the solids and the bodies of whoever is limp. A name's number is below it.
pub(super) const LIMP: u128 = 1 << 100;
/// Metres that the flesh of one who is limp gives to what it is pressed on.
const PRESSED: f32 = 0.015;
/// A part of the trunk whose joint is this near that of the part it hangs from, as a share of the
/// body's length, is one with it.
const NEAR: f32 = 0.06;
/// What slows a limb in its joint, for each radian a second: flesh, and no oil.
const FLESH: f32 = 4.0;
/// Slower than this, in metres a second, is at rest, whatever limb it is.
const RESTS: f32 = 0.3;
const LONGEST: f32 = 12.0;
const FASTEST: f32 = 45.0;
/// Seconds of a fall that is played.
const FALLS: f32 = 0.75;
/// Seconds over which the game's next pose is come to from how the body last was.
const EASED: f32 = 0.35;

/// What a part is, by its bone's name.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Role {
    Trunk,
    Neck,
    Head,
    Collar,
    Arm,
    Forearm,
    Hand,
    Thigh,
    Shin,
    Foot,
    /// Any part of an animal's leg.
    Leg,
    Tail,
    Other,
}

fn role(name: &str, above: Option<Role>) -> Role {
    let name = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    // ponytail: by the names rigs use, as `body::Kind` is; a part named otherwise bends a little every way
    if has(&["neck"]) {
        Role::Neck
    } else if has(&["head"]) {
        Role::Head
    } else if has(&["tail"]) {
        Role::Tail
    } else if has(&["hand", "wrist"]) {
        Role::Hand
    } else if has(&["forearm", "lowerarm", "lower_arm", "elbow"]) {
        Role::Forearm
    } else if has(&["shoulder", "clavicle", "collar"]) {
        Role::Collar
    } else if has(&["arm"]) {
        Role::Arm
    } else if has(&["foot", "ankle", "paw", "hoof"]) {
        Role::Foot
    } else if has(&["upleg", "upperleg", "upper_leg", "thigh"]) {
        Role::Thigh
    } else if has(&["shin", "calf", "lowerleg", "lower_leg", "knee"]) {
        Role::Shin
    } else if has(&["leg"]) {
        if above == Some(Role::Thigh) { Role::Shin } else { Role::Leg }
    } else if has(&["hip", "pelvis", "spine", "chest", "torso", "belly", "waist", "body", "root"]) {
        Role::Trunk
    } else {
        Role::Other
    }
}

/// One part of a body that moves of its own.
struct Link {
    /// The link it hangs from, always an earlier one; the first is the hips, and hangs from none.
    above: usize,
    role: Role,
    /// The bone that carries it, and where its joint is on the mesh at rest.
    bone: usize,
    joint: Vec3,
    /// How its joint lies at rest: X along the part, Y the way it bends, Z what it bends about.
    lies: Quat,
    /// The radians it can be twisted, moved to the side and bent, from how it is at rest.
    turns: [[f32; 2]; 3],
    /// The capsules it is made of, on the mesh at rest, and the bone each hangs on.
    flesh: Vec<(usize, Vec3, Vec3, f32)>,
}

impl Link {
    /// The joint as the link above has it: in the middle of all it turns, from where what it is turned
    /// each way is told apart best.
    fn seat(&self) -> Quat {
        let [_, side, bend] = self.turns.map(|[low, high]| (low + high) * 0.5);
        self.lies * Quat::from_rotation_z(bend) * Quat::from_rotation_y(side)
    }
}

/// A mesh's body as links.
struct Build {
    links: Vec<Link>,
    /// The link that carries each bone.
    of: Vec<usize>,
    /// Turns the way it faces at rest from +Z.
    front: Quat,
    /// The most it measures, on the mesh.
    tall: f32,
    /// On two legs.
    upright: bool,
    /// The last link of each leg.
    stands: Vec<usize>,
}

/// How a body holds itself at a moment of a fall or of getting up. Angles are in degrees, and
/// directions out to the side, up and to the front as the trunk has them.
struct Stance {
    /// The hips leaning, forward over zero, and each joint of the back and the neck bent.
    lean: f32,
    curl: f32,
    nod: f32,
    arm: [f32; 3],
    /// The upper arm turned about itself, by which the forearm goes up past the head over zero, and not
    /// to the front.
    roll: f32,
    elbow: f32,
    thigh: [f32; 3],
    knee: f32,
    /// The soles flat on the ground.
    flat: bool,
}

const ON_BACK: Stance = Stance { lean: -90.0, curl: 2.0, nod: 5.0, arm: [0.75, -0.65, -0.1], roll: 0.0, elbow: 25.0, thigh: [0.16, -1.0, 0.08], knee: 14.0, flat: false };
const ON_FACE: Stance = Stance { lean: 90.0, curl: -3.0, nod: -12.0, arm: [0.8, 0.35, 0.1], roll: 80.0, elbow: 70.0, thigh: [0.14, -1.0, 0.02], knee: 10.0, flat: false };
const SITS: Stance = Stance { lean: -14.0, curl: 12.0, nod: 8.0, arm: [0.42, -0.8, -0.42], roll: 0.0, elbow: 12.0, thigh: [0.16, 0.42, 1.0], knee: 92.0, flat: true };
const KNEELS: Stance = Stance { lean: 78.0, curl: 2.0, nod: -20.0, arm: [0.12, 0.08, 1.0], roll: 0.0, elbow: 8.0, thigh: [0.14, -0.12, 1.0], knee: 92.0, flat: false };
const SQUATS: Stance = Stance { lean: 48.0, curl: 9.0, nod: -12.0, arm: [0.3, -0.55, 0.75], roll: 0.0, elbow: 35.0, thigh: [0.2, 0.42, 1.0], knee: 118.0, flat: true };
const STANDS: Stance = Stance { lean: 0.0, curl: 0.0, nod: 0.0, arm: [0.16, -1.0, 0.03], roll: 0.0, elbow: 10.0, thigh: [0.05, -1.0, 0.0], knee: 2.0, flat: true };

fn flat(v: Vec3) -> Vec3 {
    Vec3::new(v.x, 0.0, v.z)
}

/// The rotation about each axis of a turn, by itself.
fn about(turn: Quat) -> [f32; 3] {
    let wrapped = |a: f32| (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    [turn.x, turn.y, turn.z].map(|v| wrapped(2.0 * v.atan2(turn.w)))
}

/// The turn that takes the directions `x`, and `y` as near as may be, from one pair to another.
fn carried(from: [Vec3; 2], to: [Vec3; 2]) -> Quat {
    let basis = |[x, y]: [Vec3; 2]| {
        let z = x.cross(y).normalize_or(x.any_orthonormal_vector());
        Quat::from_mat3(&Mat3::from_cols(x, z.cross(x), z))
    };
    (basis(to) * basis(from).inverse()).normalize()
}

impl Build {
    /// None for a mesh with no skeleton to speak of.
    fn of(mesh: &Mesh) -> Option<Build> {
        let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
        for part in &mesh.parts {
            (low, high) = (low.min(part.a.min(part.b) - part.radius), high.max(part.a.max(part.b) + part.radius));
        }
        let tall = (high - low).max_element();
        let mut roles: Vec<Role> = Vec::new();
        let mut in_link: Vec<usize> = Vec::new();
        let mut links: Vec<Link> = Vec::new();
        for part in &mesh.parts {
            let mut role = role(&part.name, part.joined.map(|p| roles[p]));
            // (the first of all is the trunk, whatever it is called)
            if links.is_empty() {
                role = Role::Trunk;
            }
            roles.push(role);
            let joint = mesh.skeleton.get(part.bone)?.1;
            let above = part.joined.map_or(0, |p| in_link[p]);
            let flesh = (part.bone, part.a, part.b, part.radius);
            if let Some(on) = links.get_mut(above) {
                let middle = matches!(role, Role::Trunk | Role::Neck | Role::Head);
                let near = joint.distance(on.joint) < NEAR * tall;
                let small = part.a.distance(part.b) + 2.0 * part.radius < NEAR * tall;
                if role == Role::Collar || middle && near || small || matches!(on.role, Role::Hand | Role::Foot | Role::Head) {
                    on.flesh.push(flesh);
                    if on.role == Role::Neck {
                        on.role = role;
                    }
                    in_link.push(above);
                    continue;
                }
            }
            in_link.push(links.len());
            links.push(Link { above, role, bone: part.bone, joint, lies: Quat::IDENTITY, turns: [[0.0; 2]; 3], flesh: vec![flesh] });
        }
        if links.len() < 4 {
            return None;
        }
        let mut of = vec![0; mesh.skeleton.len()];
        for (b, (parent, _)) in mesh.skeleton.iter().enumerate() {
            let part = mesh.parts.iter().position(|p| p.bone == b);
            of[b] = part.map(|p| in_link[p]).or(parent.map(|p| of[p])).unwrap_or(0);
        }
        let upright = links.iter().any(|l| l.role == Role::Thigh);
        // it faces the way its feet point, or if it goes on four the way from its hips to its head
        let far = |l: &Link| l.flesh.iter().flat_map(|f| [f.1, f.2]).max_by(|a, b| a.distance(l.joint).total_cmp(&b.distance(l.joint))).unwrap_or(l.joint);
        let feet = links.iter().filter(|l| l.role == Role::Foot).map(|l| far(l) - l.joint).sum::<Vec3>();
        let head = links.iter().rev().find(|l| matches!(l.role, Role::Head | Role::Neck)).map_or(Vec3::Z, |l| l.joint - links[0].joint);
        let ahead = flat(if upright { feet } else { head }).normalize_or(Vec3::Z);
        let last = |i: usize| matches!(links[i].role, Role::Foot | Role::Shin | Role::Leg) && !links.iter().skip(1).any(|l| l.above == i);
        let stands = (1..links.len()).filter(|&i| last(i)).collect();
        let mut build = Build { front: Quat::from_rotation_y(ahead.x.atan2(ahead.z)), links, of, tall, upright, stands };
        build.bend(ahead, far);
        Some(build)
    }

    /// How each joint lies and how far it turns.
    fn bend(&mut self, ahead: Vec3, far: impl Fn(&Link) -> Vec3) {
        let along: Vec<Vec3> = (0..self.links.len())
            .map(|i| {
                let link = &self.links[i];
                let next = match link.role {
                    Role::Arm => Some(Role::Forearm),
                    Role::Forearm => Some(Role::Hand),
                    Role::Thigh => Some(Role::Shin),
                    Role::Shin => Some(Role::Foot),
                    role => Some(role),
                };
                let on = self.links.iter().skip(i + 1).find(|l| l.above == i && Some(l.role) == next);
                let to = match (on, link.role) {
                    (Some(on), _) => on.joint,
                    (None, Role::Trunk | Role::Neck | Role::Head) if self.upright => link.joint + Vec3::Y,
                    _ => far(link),
                };
                (to - link.joint).normalize_or(Vec3::Y)
            })
            .collect();
        let of = |roles: &[Role]| self.links.iter().skip(1).filter(|l| roles.contains(&l.role)).count().max(1) as f32;
        let (backs, necks) = (of(&[Role::Trunk]), of(&[Role::Neck, Role::Head]));
        for i in 1..self.links.len() {
            let (d, role) = (along[i], self.links[i].role);
            let toward = match role {
                Role::Shin => -ahead,
                Role::Foot | Role::Tail => Vec3::Y,
                Role::Hand => -Vec3::Y,
                Role::Trunk | Role::Neck | Role::Head if !self.upright => Vec3::Y,
                _ => ahead,
            };
            // (a hand held out to the front, a foot that hangs)
            let toward = if d.dot(toward).abs() > 0.95 { d.any_orthonormal_vector() } else { toward };
            let z = d.cross(toward).normalize();
            // over zero, `side` goes this way: up for an arm, out for a leg
            let raise = if role == Role::Thigh { flat(self.links[i].joint - self.links[0].joint) } else { Vec3::Y };
            let way = if raise.dot(-z) < 0.0 { -1.0 } else { 1.0 };
            let lift = d.y.clamp(-1.0, 1.0).asin().to_degrees();
            // twisted, to the side and bent
            let mut turns: [[f32; 2]; 3] = match role {
                // (what a whole back does, and a whole neck, whatever number of joints a rig has in it)
                Role::Trunk if self.upright => [[-35.0, 35.0], [-30.0, 30.0], [-25.0, 65.0]].map(|t| t.map(|t| t / backs)),
                Role::Neck | Role::Head if self.upright => [[-65.0, 65.0], [-38.0, 38.0], [-45.0, 45.0]].map(|t| t.map(|t| t / necks)),
                Role::Arm => [[-80.0, 80.0], [-88.0 - lift, 80.0 - lift], [-55.0, 115.0]],
                Role::Forearm => [[-4.0, 4.0], [-4.0, 4.0], [0.0, 142.0]],
                Role::Hand => [[-70.0, 70.0], [-25.0, 25.0], [-60.0, 60.0]],
                Role::Thigh => [[-35.0, 35.0], [-18.0, 48.0], [-18.0, 118.0]],
                Role::Shin => [[-5.0, 5.0], [-4.0, 4.0], [0.0, 138.0]],
                Role::Foot => [[-18.0, 18.0], [-14.0, 14.0], [-40.0, 22.0]],
                Role::Leg => [[-10.0, 10.0], [-14.0, 14.0], [-50.0, 50.0]],
                Role::Tail => [[-10.0, 10.0], [-40.0, 40.0], [-40.0, 40.0]],
                Role::Trunk => [[-14.0, 14.0], [-22.0, 22.0], [-16.0, 16.0]],
                _ => [[-30.0, 30.0], [-30.0, 30.0], [-30.0, 30.0]],
            };
            if way < 0.0 {
                turns[1] = [-turns[1][1], -turns[1][0]];
            }
            if matches!(role, Role::Forearm | Role::Shin) {
                // a limb made a little bent straightens, and no further
                let from = along[self.links[i].above];
                let bent = from.cross(d).dot(z).atan2(from.dot(d)).to_degrees();
                turns[2] = turns[2].map(|t| t - bent);
            }
            if role == Role::Leg && self.links[self.links[i].above].role == Role::Leg {
                // on four legs a joint goes on the way it is made bent, and little past straight
                let from = along[self.links[i].above];
                let bent = from.cross(d).dot(z).atan2(from.dot(d)).to_degrees();
                if bent.abs() > 4.0 {
                    let on = [-bent.abs() - 6.0, 95.0];
                    turns = [[-6.0, 6.0], [-8.0, 8.0], if bent > 0.0 { on } else { [-on[1], -on[0]] }];
                }
            }
            self.links[i].lies = carried([Vec3::X, Vec3::Y], [d, toward]);
            self.links[i].turns = turns.map(|t| t.map(f32::to_radians));
        }
    }

    /// The radians a link is turned in its joint, twisted, to the side and bent.
    fn turned(&self, i: usize, on: Quat) -> [f32; 3] {
        let link = &self.links[i];
        let off = about(link.seat().inverse() * on * link.lies);
        std::array::from_fn(|k| off[k] + (link.turns[k][0] + link.turns[k][1]) * 0.5)
    }

    /// The most any joint is past what it turns, in radians.
    fn strained(&self, poses: &[Pose]) -> f32 {
        let past = |i: usize| {
            let turned = self.turned(i, poses[self.links[i].above].rotation.inverse() * poses[i].rotation);
            let of = turned.iter().zip(&self.links[i].turns);
            of.map(|(t, [low, high])| (low - t).max(t - high)).fold(0.0, f32::max)
        };
        (1..self.links.len()).map(past).fold(0.0, f32::max)
    }

    /// Where each link is as the thing is drawn, `drawn[i]` taking bone `i` from the mesh at rest into
    /// the world, and each bone as it stays on its link.
    /// `posed` for a pose that a game twists the limbs of as it likes: only the elbow and the knee tell there.
    fn read(&self, drawn: &[Mat4], posed: bool) -> (Vec<Pose>, Vec<Mat4>) {
        let mut poses: Vec<Pose> = self
            .links
            .iter()
            .map(|l| {
                let by = drawn[l.bone];
                Pose::from_parts(by.transform_point3(l.joint), by.to_scale_rotation_translation().1.normalize())
            })
            .collect();
        // An elbow bends one way about one axis, and a game that poses arms by where they point has it
        // bend about any. The way the limb is bent tells how the upper part of it is really turned: the
        // skin stays twisted on it as it was drawn.
        for low in 1..self.links.len() {
            let up = self.links[low].above;
            if !matches!(self.links[low].role, Role::Forearm | Role::Shin) || up == 0 {
                continue;
            }
            let hinge = self.links[low].lies;
            let upper = self.links[low].joint - self.links[up].joint;
            let on = poses[up].rotation * upper.normalize();
            let goes = poses[low].rotation * (hinge * Vec3::X);
            let across = on.cross(goes);
            if across.length() > 0.14 {
                let turn = carried([upper.normalize(), hinge * Vec3::Z], [on, across.normalize()]);
                // (`carried` keeps the second as near as may be, which is the axis itself here)
                let off = poses[up].rotation.angle_between(turn);
                // (half a turn off, a knee is bent the wrong way)
                if off < 1.75 || posed && (off < 2.6 || self.links[low].role == Role::Forearm) {
                    poses[up].rotation = turn;
                }
            }
            let has = poses[up].rotation * (hinge * Vec3::X);
            poses[low].rotation = (Quat::from_rotation_arc(has, goes) * poses[up].rotation).normalize();
        }
        let keep = drawn.iter().zip(&self.of).map(|(by, &l)| poses[l].to_mat4().inverse() * *by).collect();
        (poses, keep)
    }

    /// How each link is turned on the one above it in a stance, and how the hips are, faced to `yaw`.
    fn stance(&self, of: &Stance, yaw: f32) -> (Quat, Vec<Quat>) {
        let hips = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(of.lean.to_radians()) * self.front.inverse();
        let mut world = vec![hips; self.links.len()];
        let mut on = vec![Quat::IDENTITY; self.links.len()];
        for i in 1..self.links.len() {
            let link = &self.links[i];
            let bent = |angle: f32| link.lies * Quat::from_rotation_z(angle.to_radians()) * link.lies.inverse();
            // which side of the body it is on
            let side = (self.front.inverse() * (link.joint - self.links[0].joint)).x.signum();
            let point = |to: [f32; 3]| {
                let to = self.front * Vec3::new(to[0] * side, to[1], to[2]).normalize();
                Quat::from_rotation_arc(link.lies * Vec3::X, to)
            };
            on[i] = match link.role {
                Role::Trunk => bent(of.curl),
                Role::Neck | Role::Head => bent(of.nod),
                Role::Arm => {
                    let arm = point(of.arm);
                    Quat::from_axis_angle(arm * link.lies * Vec3::X, -of.roll.to_radians() * side) * arm
                }
                Role::Forearm => bent(of.elbow),
                Role::Thigh => point(of.thigh),
                Role::Shin => bent(of.knee),
                Role::Foot if of.flat => (world[link.above].inverse() * Quat::from_rotation_y(yaw) * self.front.inverse()).normalize(),
                Role::Foot => bent(-30.0),
                _ => Quat::IDENTITY,
            };
            // (no knee is bent further than it goes)
            let turned = self.turned(i, on[i]);
            if matches!(link.role, Role::Shin | Role::Forearm) && turned[2] < link.turns[2][0] {
                on[i] = bent(link.turns[2][0].to_degrees());
            }
            world[i] = world[link.above] * on[i];
        }
        (hips, on)
    }
}

/// A fall or a getting up that is played: stances come to one after another.
struct Play {
    t: f32,
    /// The seconds at which each is come to, how the hips are turned in it, and each link on its own.
    keys: Vec<(f32, Quat, Vec<Quat>)>,
    /// The hips where they are until this moment, and then the feet over where they stand up.
    planted: f32,
    hips: Vec3,
    feet: [Vec3; 2],
    /// Metres a second the feet still go along the ground, and the hips up or down.
    slides: Vec3,
    falling: f32,
    /// Not by stances, but as somebody was recorded.
    recorded: Option<Box<recorded::Recorded>>,
}

enum Act {
    /// The physics has them: a body for each link, and a joint for each but the first.
    Limp { bodies: Vec<RigidBodyHandle>, joints: Vec<ImpulseJointHandle> },
    Falls(Play),
    /// At the end of a fall that was played.
    Lies,
    Rises(Play),
    /// On their feet, and the game's pose come to from the last of getting up.
    Eases { over: Box<Handover>, bones: Vec<crate::Bone>, scale: f32, left: f32, given: Vec<Mat4>, shown: Vec<Mat4> },
    /// On their feet all along, giving to a blow.
    Gives(awake::Gives),
}

/// One who is off their feet with a skeleton.
pub(super) struct Doll {
    pub(super) name: String,
    /// The body of the thing itself, which goes where the hips go.
    owner: RigidBodyHandle,
    build: Build,
    poses: Vec<Pose>,
    /// The joint of each link on the one above, and each bone on its link.
    joints: Vec<Vec3>,
    keep: Vec<Mat4>,
    /// Each link's capsules in its own frame.
    flesh: Vec<Vec<(Vec3, Vec3, f32)>>,
    /// The thing's body as it is on the hips: only the place, for a walker.
    seat: Pose,
    act: Act,
    pub(super) now: Tumble,
    weight: f32,
    /// What they have lost of how they were going in the landing they are in, and steps since the last
    /// of it.
    lost: (f32, u32),
    /// They lie there, and are not a wall to whoever walks into them.
    lies: bool,
    held: held::Held,
    /// How far past what it turns each joint was as they came off their feet, twisted, to the side and
    /// bent, and still may be: it comes back in a moment, and not at once.
    slack: Vec<[f32; 3]>,
    /// They do what they can about how they fall.
    awake: bool,
}

impl Doll {
    /// Every link's place, from the hips' and how each is turned on the one above.
    fn placed(&self, hips: Pose, on: &[Quat]) -> Vec<Pose> {
        let mut poses = vec![hips; on.len()];
        for i in 1..on.len() {
            let above = poses[self.build.links[i].above];
            poses[i] = Pose::from_parts(above * self.joints[i], (above.rotation * on[i]).normalize());
        }
        poses
    }

    fn turned(&self) -> Vec<Quat> {
        (0..self.poses.len()).map(|i| self.poses[self.build.links[i].above].rotation.inverse() * self.poses[i].rotation).collect()
    }

    /// How far the back is bent from the hips to the chest, in radians, forward over zero.
    #[cfg(test)]
    fn back_bent(&self) -> f32 {
        let links = &self.build.links;
        let Some(chest) = links.iter().position(|l| l.role == Role::Arm).map(|i| links[i].above) else { return 0.0 };
        let on = self.build.front.inverse() * self.poses[0].rotation.inverse() * self.poses[chest].rotation * self.build.front;
        let up = on * Vec3::Y;
        up.z.atan2(up.y)
    }

    fn capsules<'a>(&'a self, poses: &'a [Pose]) -> impl Iterator<Item = (Vec3, Vec3, f32)> + 'a {
        self.flesh.iter().zip(poses).flat_map(|(of, at)| of.iter().map(move |&(a, b, r)| (*at * a, *at * b, r)))
    }

    /// The middle of what they stand on, over the ground.
    fn feet(&self, poses: &[Pose]) -> Vec3 {
        let of = &self.build.stands;
        if of.is_empty() { poses[0].translation } else { of.iter().map(|&i| poses[i].translation).sum::<Vec3>() / of.len() as f32 }
    }

    /// What each bone is moved by, for a thing that stands at `model`.
    fn moves(&self, model: Mat4) -> Vec<Mat4> {
        let back = model.inverse();
        let on: Vec<Mat4> = self.poses.iter().map(|p| back * p.to_mat4()).collect();
        self.keep.iter().zip(&self.build.of).map(|(k, &l)| on[l] * *k).collect()
    }

    /// How the trunk lies, as `Tumble::at`.
    fn lies(&self) -> Pose {
        Pose::from_parts(self.poses[0].translation, (self.poses[0].rotation * self.build.front).normalize())
    }

    fn handles(&self) -> Vec<RigidBodyHandle> {
        match &self.act {
            Act::Limp { bodies, .. } => bodies.clone(),
            Act::Gives(gives) => gives.handles().collect(),
            _ => Vec::new(),
        }
    }

    fn off_feet(&self) -> bool {
        matches!(self.act, Act::Limp { .. } | Act::Falls(_) | Act::Lies)
    }
}

impl World {
    /// Take one with a skeleton off their feet, limb by limb. `tips` for one who was on them: they go
    /// over. `hit` is where they were struck, which goes first. False if it has no skeleton.
    pub(super) fn go_limp(&mut self, name: &str, velocity: Vec3, tips: bool, hit: Option<Vec3>) -> bool {
        let velocity = velocity.clamp_length_max(FASTEST);
        let Some(mut doll) = self.doll_of(name, velocity) else { return false };
        // the farthest from the camera play their fall, if there are too many
        let eye = self.camera().0;
        let far = |d: &Doll| d.poses[0].translation.distance(eye);
        let mut awake: Vec<usize> = (0..self.dolls.len()).filter(|&k| self.stirs(&self.dolls[k]) && !self.dolls[k].held.any()).collect();
        awake.sort_by(|&a, &b| far(&self.dolls[a]).total_cmp(&far(&self.dolls[b])));
        let mut room = awake.len() < self.ragdolls;
        if !room && let Some(&last) = awake.last().filter(|&&k| far(&self.dolls[k]) > far(&doll)) {
            let mut dolls = std::mem::take(&mut self.dolls);
            self.play_fall(&mut dolls[last]);
            self.dolls = dolls;
            room = true;
        }
        if room {
            self.embody(&mut doll, velocity, tips, hit);
        } else {
            self.play_fall(&mut doll);
        }
        if let Some(w) = self.walkers.iter_mut().find(|w| w.name == name) {
            w.tumble = Some(doll.now);
        }
        self.dolls.push(doll);
        true
    }

    /// One with a skeleton as they are drawn, limb by limb, and nobody's but the engine's from here on.
    fn doll_of(&mut self, name: &str, velocity: Vec3) -> Option<Doll> {
        let mut doll = self.read_doll(name)?;
        // whatever they were at is over
        self.end_doll(name);
        while let Some(k) = self.dolls.iter().position(|d| d.name == name) {
            let mut was = self.dolls.remove(k);
            self.disembody(&mut was);
        }
        let i = self.things.iter().position(|t| t.name == name)?;
        let (owner, hips) = (doll.owner, doll.poses[0]);
        if self.walker(name).is_some() {
            // out of the water, out of whatever pose, with nothing in the hands; and what the thing is
            // drawn from goes with the hips from now on
            let model = model_of(self, i);
            let m = self.walker_motion(name)?;
            self.hold_walker(name, m.feet, m.facing, &[]);
            self.physics.bodies[owner].set_position(Pose::from_translation(hips.translation), true);
            self.things[i].local = Mat4::from_translation(-hips.translation) * model;
        } else {
            if !self.pin(name, true) {
                return None;
            }
            doll.seat = hips.inv_mul(self.physics.bodies[owner].position());
            for &c in self.physics.bodies[owner].colliders() {
                self.physics.colliders[c].set_enabled(false);
            }
        }
        (doll.now.at, doll.now.velocity) = (doll.lies(), velocity);
        Some(doll)
    }

    /// The same, and nothing is done about it.
    fn read_doll(&self, name: &str) -> Option<Doll> {
        let i = self.things.iter().position(|t| t.name == name)?;
        let build = Build::of(&self.meshes[self.things[i].mesh])?;
        let model = model_of(self, i);
        let rest = Mat4::IDENTITY;
        let drawn: Vec<Mat4> = (0..build.of.len()).map(|b| model * *self.things[i].bones.get(b).unwrap_or(&rest)).collect();
        // (hidden, as one who rides in a car is)
        if drawn[build.links[0].bone].determinant().abs() < 1e-9 {
            return None;
        }
        let (poses, keep) = build.read(&drawn, false);
        let joints = build.links.iter().zip(&poses).map(|(l, p)| poses[l.above].inverse_transform_point(p.translation)).collect();
        let flesh = build.links.iter().map(|l| {
            let of = l.flesh.iter().map(|&(bone, a, b, r)| (keep[bone].transform_point3(a), keep[bone].transform_point3(b), r * keep[bone].x_axis.truncate().length()));
            of.collect()
        });
        let flesh: Vec<Vec<(Vec3, Vec3, f32)>> = flesh.collect();
        let walks = self.walker(name).is_some();
        let owner = self.things[i].body;
        let tall = build.tall * keep[build.links[0].bone].x_axis.truncate().length();
        let weight = if walks { tumble::WEIGHT * (tall / 1.75).powi(2).clamp(0.2, 1.6) } else { self.physics.bodies[owner].mass().max(1.0) };
        let (act, now) = (Act::Lies, Tumble::default());
        let slack = build.slack(&poses);
        Some(Doll { name: name.into(), owner, build, poses, joints, keep, flesh, seat: Pose::IDENTITY, act, now, weight, lost: (0.0, 0), lies: false, held: Default::default(), slack, awake: true })
    }

    /// How the thing of this name is drawn while the engine has its limbs, off its feet or getting up:
    /// where it stands, and what each bone is moved by.
    pub(crate) fn limbs_of(&self, name: &str) -> Option<(Mat4, Vec<Mat4>)> {
        let doll = self.dolls.iter().find(|d| d.name == name && !matches!(d.act, Act::Eases { .. } | Act::Gives(_)))?;
        let model = model_of(self, self.things.iter().position(|t| t.name == name)?);
        Some((model, doll.moves(model)))
    }

    /// Whether the physics is at work on this one.
    fn stirs(&self, doll: &Doll) -> bool {
        doll.handles().iter().any(|&b| !self.physics.bodies[b].is_sleeping())
    }

    /// The bodies and joints of one who goes limp as they now are.
    fn embody(&mut self, doll: &mut Doll, velocity: Vec3, tips: bool, hit: Option<Vec3>) {
        let id = self.name_id(&doll.name) as u128 | LIMP;
        let bulk = |of: &Vec<(Vec3, Vec3, f32)>| of.iter().map(|&(a, b, r)| r * r * (a.distance(b) + 1.33 * r)).sum::<f32>();
        // (nothing so light on something so heavy that the joint gives)
        let whole: f32 = doll.flesh.iter().map(bulk).sum();
        let share: Vec<f32> = doll.flesh.iter().map(|f| (bulk(f) / whole).max(0.012)).collect();
        let middle = doll.poses[0].translation;
        let over = Vec3::Y.cross(flat(velocity).normalize_or(-Vec3::Z));
        // (one who is off their feet as it is does not tip over)
        let spin = if tips && (doll.lies().rotation * Vec3::Y).y > 0.7 { over * (0.9 * velocity.length()).clamp(0.8, 3.5) * if hit.is_some() { 0.4 } else { 1.0 } } else { Vec3::ZERO };
        // what was struck goes first, and takes the rest with it
        let near: Vec<f32> = doll.poses.iter().zip(&doll.flesh).map(|(p, f)| hit.map_or(0.0, |h| (-((*p * ((f[0].0 + f[0].1) * 0.5)).distance(h) / 0.3).powi(2)).exp())).collect();
        let most: f32 = near.iter().zip(&share).map(|(n, s)| n * s).sum::<f32>().max(0.08);
        let mut bodies = Vec::new();
        for (i, at) in doll.poses.iter().enumerate() {
            let going = velocity * if hit.is_some() { 0.6 + 0.4 * near[i] / most } else { 1.0 };
            let body = RigidBodyBuilder::dynamic()
                .pose(*at)
                .linvel((going + spin.cross(at.translation - middle)).clamp_length_max(FASTEST))
                .angvel(spin)
                .linear_damping(0.05)
                .angular_damping(0.4)
                .ccd_enabled(true)
                .additional_solver_iterations(4)
                .additional_pgs_iterations(3)
                .user_data(id);
            let body = self.physics.insert_body(body);
            let total = bulk(&doll.flesh[i]);
            for &(a, b, r) in &doll.flesh[i] {
                let mass = doll.weight * share[i] * r * r * (a.distance(b) + 1.33 * r) / total;
                // (as hard to turn about its length as end over end: a joint hardly holds what spins freely)
                let long = a.distance(b) + 2.0 * r;
                let heft = MassProperties::new((a + b) * 0.5, mass, Vec3::splat(mass * long * long / 9.0));
                let flesh = ColliderBuilder::new(SharedShape::capsule(a, b, r))
                    .mass_properties(heft)
                    .friction(0.9)
                    .restitution(0.0)
                    // (the skin is a little further out than the bones' capsules, and more so in clothes)
                    .contact_skin(0.012)
                    .collision_groups(car::keep::living_groups())
                    .user_data(id);
                self.physics.insert_collider(flesh, Some(body));
            }
            bodies.push(body);
        }
        let mut joints = Vec::new();
        for i in 1..bodies.len() {
            let link = &doll.build.links[i];
            let mut joint = GenericJointBuilder::new(JointAxesMask::LIN_AXES)
                .local_frame1(Pose::from_parts(doll.joints[i], link.seat()))
                .local_frame2(Pose::from_parts(Vec3::ZERO, link.lies))
                .contacts_enabled(false);
            for (axis, turns) in [JointAxis::AngX, JointAxis::AngY, JointAxis::AngZ].into_iter().zip(link.turns) {
                let half = (turns[1] - turns[0]) * 0.5;
                joint = joint.limits(axis, [-half, half]).motor_model(axis, MotorModel::AccelerationBased).motor_velocity(axis, 0.0, FLESH);
            }
            joints.push(self.physics.insert_impulse_joint(bodies[link.above], bodies[i], joint));
        }
        // an arm drawn against the ribs, or thighs together, do not burst apart
        let at = |i: usize| doll.flesh[i].iter().map(|&(a, b, r)| (doll.poses[i] * a, doll.poses[i] * b, r)).collect::<Vec<_>>();
        for i in 0..bodies.len() {
            for j in i + 1..bodies.len() {
                let (one, other) = (at(i), at(j));
                if doll.build.links[j].above != i && one.iter().any(|&a| other.iter().any(|&b| crate::body::overlap(a, b) > 0.0)) {
                    let loose = GenericJointBuilder::new(JointAxesMask::empty()).contacts_enabled(false);
                    self.physics.insert_impulse_joint(bodies[i], bodies[j], loose);
                }
            }
        }
        let limbs: Vec<ColliderHandle> = bodies.iter().flat_map(|&b| self.physics.bodies[b].colliders().to_vec()).collect();
        if let Some(w) = self.walkers.iter_mut().find(|w| w.name == doll.name) {
            w.limbs = limbs;
        }
        doll.act = Act::Limp { bodies, joints };
        // whoever is posed with an arm in a wall starts with it out
        self.keep_whole(doll);
    }

    /// The physics lets go of one who was limp.
    fn disembody(&mut self, doll: &mut Doll) {
        self.let_go_of(doll);
        for body in doll.handles() {
            self.physics.remove_body(body);
        }
        if let Act::Gives(_) = doll.act {
            // (what a walker is solid by was not theirs)
        } else if let Some(w) = self.walkers.iter_mut().find(|w| w.name == doll.name) {
            w.limbs.clear();
        }
        doll.act = Act::Lies;
    }

    /// What is under a point that somebody could lie on: the height of it, and the way it faces. What
    /// goes by, and what has come to where they are, as a car does, is not under them.
    fn lying_on(&self, at: Vec3) -> (Vec3, Vec3) {
        let from = at + Vec3::Y * 0.4;
        let came = |co: &Collider| {
            let body = co.parent().map(|b| &self.physics.bodies[b]).filter(|b| b.is_dynamic());
            body.is_some_and(|b| b.linvel().length() > 1.0 || co.shape().contains_point(co.position(), from))
        };
        let under = |c: ColliderHandle, co: &Collider| !self.is_walker(c) && !self.in_hands(co) && !came(co);
        let queries = self.physics.query_pipeline_with_filter(QueryFilter::default().predicate(&under));
        let Some((c, hit)) = queries.cast_ray_and_get_normal(&Ray::new(from, -Vec3::Y), 100.0, true) else {
            // (a ray can slip between two cells of the ground)
            return (at.with_y(self.height_at(at.x, at.z).unwrap_or(at.y - 1.0)), self.normal_at(at.x, at.z));
        };
        let ground = Some(self.physics.colliders[c].user_data as usize) == self.ground;
        let faces = if ground { self.normal_at(at.x, at.z) } else { hit.normal };
        // (nobody lies along a wall)
        (at.with_y(from.y - hit.time_of_impact), if faces.y > 0.5 { faces } else { Vec3::Y })
    }

    /// From here on their fall is played: over the way they go, on to their back or their face, by
    /// which they are nearer to, and where there is room.
    fn play_fall(&mut self, doll: &mut Doll) {
        self.disembody(doll);
        let velocity = doll.now.velocity;
        let ahead = doll.lies().rotation * Vec3::Z;
        let feet = doll.feet(&doll.poses);
        let ground = self.lying_on(feet).0;
        let way = flat(velocity).normalize_or(-flat(ahead).normalize_or(Vec3::Z));
        let room = |turn: f32| {
            let way = Quat::from_rotation_y(turn) * way;
            (self.sent(ground, way, 2.0).wall.unwrap_or(2.0), way)
        };
        let ways = [0.0, 0.8, -0.8, 1.6, -1.6, 2.4, -2.4, 3.1].map(room);
        let (clear, way) = ways.into_iter().fold((0.0, way), |best, one| if one.0 > best.0 + 0.2 { one } else { best });
        // on to their face if that is the way they face
        let front = flat(ahead).dot(way) > 0.0 || ahead.y < -0.7;
        let yaw = if front { way.x.atan2(way.z) } else { (-way.x).atan2(-way.z) };
        let (hips, on) = if doll.build.upright {
            doll.build.stance(if front { &ON_FACE } else { &ON_BACK }, yaw)
        } else {
            doll.beast_lies(way)
        };
        let slides = way * flat(velocity).length().min((clear - 1.6).max(0.0) * 3.0);
        let keys = vec![(0.0, doll.poses[0].rotation, doll.turned()), (FALLS, hips, on)];
        doll.act = Act::Falls(Play { t: 0.0, keys, planted: 0.0, hips: doll.poses[0].translation, feet: [feet; 2], slides, falling: velocity.y, recorded: None });
    }

    /// Get up in so many `seconds` from however one lies, whether they fell or the game has them so,
    /// and stand: `to` is where, or else as near as there is room. `tumbling` is over, and `rising`
    /// until they are on their feet. A walker then walks again, and a thing the game moves by hand is
    /// where it stands. The pose the game gives next is come to with no jump. False for one who has no
    /// skeleton, or is getting up as it is.
    pub fn get_up(&mut self, name: &str, to: Option<Vec3>, seconds: f32) -> bool {
        self.gets_up(name, to, seconds, &[])
    }

    /// The same, by a recording if there is one and they lie on something.
    fn gets_up(&mut self, name: &str, to: Option<Vec3>, seconds: f32, moments: &[Vec<Mat4>]) -> bool {
        if self.rising(name).is_some() {
            return false;
        }
        let mut doll = match self.dolls.iter().position(|d| d.name == name && d.off_feet()) {
            Some(k) => self.dolls.remove(k),
            None => match self.doll_of(name, Vec3::ZERO) {
                Some(doll) => doll,
                None => return false,
            },
        };
        self.disembody(&mut doll);
        let scale = self.thing_at(name).map_or(1.0, |i| model_of(self, i).x_axis.truncate().length());
        if let Some((by, end, feet)) = to.is_none().then(|| self.begins(&doll, moments, scale, seconds)).flatten() {
            let keys = vec![(end, Quat::IDENTITY, Vec::new())];
            let hips = doll.poses[0].translation;
            doll.act = Act::Rises(Play { t: 0.0, keys, planted: 0.0, hips, feet, slides: Vec3::ZERO, falling: 0.0, recorded: Some(Box::new(by)) });
            return self.starts_up(name, doll);
        }
        let at = doll.lies();
        let (head, front) = (at.rotation * Vec3::Y, at.rotation * Vec3::Z);
        let keys = if doll.build.upright {
            // from the back they sit up, facing where their feet are; from the front they push up
            let back = front.y > -0.2;
            let to = if head.y > 0.8 { front } else if back { -head } else { head };
            let yaw = to.x.atan2(to.z);
            let first = doll.build.stance(if back { &SITS } else { &KNEELS }, yaw);
            let (squats, stands) = (doll.build.stance(&SQUATS, yaw), doll.build.stance(&STANDS, yaw));
            vec![(0.0, doll.poses[0].rotation, doll.turned()), (0.42, first.0, first.1), (0.68, squats.0, squats.1), (1.0, stands.0, stands.1)]
        } else {
            doll.beast_rises()
        };
        let keys: Vec<_> = keys.into_iter().map(|(t, hips, on)| (t * seconds.max(0.1), hips, on)).collect();
        // where the feet are once they are under them, and where there is room to stand up on them
        let hips = doll.poses[0].translation;
        let planted = keys[1].0;
        let then = doll.placed(Pose::from_parts(hips, keys[1].1), &keys[1].2);
        let feet = doll.feet(&then);
        let stand = to.or_else(|| self.stands_near(feet.with_y(hips.y))).unwrap_or(feet);
        doll.act = Act::Rises(Play { t: 0.0, keys, planted, hips, feet: [feet, stand], slides: Vec3::ZERO, falling: 0.0, recorded: None });
        self.starts_up(name, doll)
    }

    fn starts_up(&mut self, name: &str, doll: Doll) -> bool {
        if let Some(w) = self.walkers.iter_mut().find(|w| w.name == name) {
            (w.tumble, w.velocity) = (None, Vec3::ZERO);
        }
        self.dolls.push(doll);
        true
    }

    /// How much of getting up is done, 0 to 1, for one who is.
    pub fn rising(&self, name: &str) -> Option<f32> {
        self.dolls.iter().find(|d| d.name == name).and_then(|d| match &d.act {
            Act::Rises(play) => Some(play.t / play.keys[play.keys.len() - 1].0),
            _ => None,
        })
    }

    /// How far one who is getting up has come from how they lay to what is done for that, 0 to 1, and the middle of them.
    pub(crate) fn stirs_to_rise(&self, name: &str) -> Option<(f32, Vec3)> {
        let doll = self.dolls.iter().find(|d| d.name == name)?;
        let Act::Rises(play) = &doll.act else { return None };
        Some((awake::smooth(0.0, 0.3, play.t), doll.poses[0].translation))
    }

    /// How high the ground is under a point that may be a little in it; none for one that is in a wall.
    pub(crate) fn ground_at(&self, p: Vec3) -> Option<f32> {
        // (looked for from so far over it, or nearer where that is in something, as what it is under)
        let from = |up: f32| Some(self.lying_on(p + Vec3::Y * (up - 0.4)).0.y).filter(|&high| high < p.y + up - 0.001);
        [0.4, 0.2, 0.1, 0.05].into_iter().find_map(from)
    }

    /// How one who is limp is getting on.
    pub(super) fn limp(&self, name: &str) -> Option<Tumble> {
        self.dolls.iter().find(|d| d.name == name && d.off_feet()).map(|d| d.now)
    }

    /// Give one who is limp already another blow, of so many metres a second for the whole of them.
    pub(super) fn shove_limp(&mut self, name: &str, velocity: Vec3, hit: Option<Vec3>) {
        let Some(doll) = self.dolls.iter().find(|d| d.name == name) else { return };
        for b in doll.handles() {
            let body = &mut self.physics.bodies[b];
            let near = hit.map_or(1.0, |h| 0.6 + 1.6 * (-(body.center_of_mass().distance(h) / 0.35).powi(2)).exp());
            body.set_linvel((body.linvel() + velocity * near).clamp_length_max(FASTEST), true);
        }
    }

    /// Whatever it was doing, it is the game's again.
    pub(super) fn end_doll(&mut self, name: &str) {
        let Some(k) = self.dolls.iter().position(|d| d.name == name) else { return };
        if matches!(self.dolls[k].act, Act::Eases { .. } | Act::Gives(_)) {
            return;
        }
        let mut doll = self.dolls.remove(k);
        self.disembody(&mut doll);
        if !self.things.iter().any(|t| t.name == name && t.body == doll.owner) {
            return;
        }
        if let Some(w) = self.walkers.iter_mut().find(|w| w.name == name) {
            (w.tumble, w.velocity, w.low) = (None, Vec3::ZERO, None);
        } else {
            for &c in self.physics.bodies[doll.owner].colliders() {
                self.physics.colliders[c].set_enabled(true);
            }
        }
        self.ease(doll);
    }

    /// What the game poses them in from now on is come to from how they are.
    fn ease(&mut self, mut doll: Doll) {
        let Some(i) = self.things.iter().position(|t| t.name == doll.name) else { return };
        let scale = doll.keep[doll.build.links[0].bone].x_axis.truncate().length();
        let skeleton = &self.meshes.head(self.things[i].mesh).skeleton;
        let bones: Vec<crate::Bone> = skeleton.iter().map(|&(parent, rest)| crate::Bone { name: String::new(), parent, rest: rest * scale }).collect();
        let mut over = Box::new(Handover::default());
        let shown = self.things[i].bones.clone();
        over.over(&bones, model_of(self, i), shown.iter().map(|&m| m * Mat4::from_scale(Vec3::splat(1.0 / scale))).collect());
        over.begin(EASED);
        doll.act = Act::Eases { over, bones, scale, left: EASED, given: Vec::new(), shown };
        self.dolls.push(doll);
    }

    /// Nobody goes through the ground or a wall: a limb that a hard blow or its joint has pulled to the
    /// other side of what never moves is put back to this one.
    fn keep_whole(&mut self, doll: &mut Doll) {
        let Act::Limp { bodies, .. } = &doll.act else { return };
        let bodies = bodies.clone();
        for i in 0..bodies.len() {
            let mut at = *self.physics.bodies[bodies[i]].position();
            let mut push = Vec3::ZERO;
            for &(a, b, r) in &doll.flesh[i] {
                // (nor is somebody who stands there a wall)
                let still = |h: ColliderHandle, c: &Collider| {
                    Some(c.user_data as usize) != self.ground && !self.is_walker(h) && c.parent().is_none_or(|b| self.physics.bodies[b].is_fixed())
                };
                let filter = QueryFilter::default().groups(car::keep::living_groups()).exclude_sensors().predicate(&still);
                // along the bone, from the side that the link above is on
                let ends = if i == 0 { [at * a, at * b] } else { [at.translation, if a.length() > b.length() { at * a } else { at * b }] };
                let above = doll.build.links[i].above;
                let from = if i == 0 { ends[0] } else { doll.poses[above] * ((doll.flesh[above][0].0 + doll.flesh[above][0].1) * 0.5) };
                for (from, to) in [(from, ends[0]), (ends[0], ends[1])] {
                    let (from, to) = (from + push, to + push);
                    let way = to - from;
                    let far = way.length();
                    if far < 0.01 {
                        continue;
                    }
                    if let Some((_, hit)) = self.physics.cast_ray_and_get_normal(&Ray::new(from, way / far), far, false, filter)
                        && hit.time_of_impact > 1e-3
                        && hit.normal.dot(way) < 0.0
                    {
                        let met = from + way / far * hit.time_of_impact;
                        push += hit.normal * ((met - to).dot(hit.normal) + r * 0.6);
                    }
                }
                for end in [at * a, at * b] {
                    let end = end + push;
                    let Some(y) = self.height_at(end.x, end.z).filter(|_| self.terrain.as_ref().is_some_and(|t| t.covers(end.x, end.z))) else { continue };
                    let way = self.normal_at(end.x, end.z);
                    let over = (end.y - y) * way.y;
                    push += way * (r - PRESSED - over).max(0.0);
                }
                // and nor does it sink in from the side, as the physics lets it for a while where the
                // rest of them bears down on it: not in what stands there, nor in a heavy loose thing
                let bears = |h: ColliderHandle, c: &Collider| {
                    let heavy = |b: &RigidBody| b.is_fixed() || b.is_dynamic() && b.user_data & LIMP == 0 && b.mass() > 4.0;
                    Some(c.user_data as usize) != self.ground && !self.is_walker(h) && !self.in_hands(c) && c.parent().is_none_or(|b| heavy(&self.physics.bodies[b]))
                };
                let filter = QueryFilter::default().groups(car::keep::living_groups()).exclude_sensors().predicate(&bears);
                let flesh = Capsule::new(at * a, at * b, r);
                for (_, other) in self.physics.query_pipeline_with_filter(filter).intersect_shape(Pose::from_translation(push), &flesh) {
                    let pose = Pose::from_translation(push);
                    let touch = self.physics.narrow_phase.query_dispatcher().contact(&pose.inv_mul(other.position()), &flesh, other.shape(), 0.0);
                    // (what is through it is put back by the line of its bone)
                    if let Some(touch) = touch.ok().flatten().filter(|t| -t.dist < 1.5 * r) {
                        push -= touch.normal1 * (-touch.dist - PRESSED).max(0.0);
                    }
                }
            }
            if push != Vec3::ZERO {
                let body = &mut self.physics.bodies[bodies[i]];
                at.translation += push;
                body.set_translation(at.translation, true);
                let way = push.normalize();
                let into = body.linvel().dot(way);
                if into < 0.0 {
                    body.set_linvel(body.linvel() - way * into, true);
                }
            }
            doll.poses[i] = at;
        }
    }

    /// Before the physics steps, for what it has met is told by its solids: those who are over it. One
    /// who has given to a blow for long enough, and whoever has been taken out of the world.
    pub(super) fn limbs_over(&mut self) {
        let mut dolls = std::mem::take(&mut self.dolls);
        dolls.retain_mut(|d| {
            let there = self.things.iter().any(|t| t.name == d.name && t.body == d.owner);
            let over = if let Act::Gives(gives) = &mut d.act { !gives.goes_on() } else { false };
            if !there || over {
                self.disembody(d);
                return false;
            }
            self.holds_on(d);
            self.holds_up(d);
            true
        });
        self.dolls = dolls;
    }

    /// After the physics has stepped: how each of them is getting on.
    pub(super) fn limbs_go(&mut self) {
        let mut dolls = std::mem::take(&mut self.dolls);
        for doll in &mut dolls {
            match &doll.act {
                Act::Limp { .. } => self.limb_by_limb(doll),
                Act::Falls(_) | Act::Rises(_) => self.plays(doll),
                Act::Lies => (doll.now.t, doll.now.still, doll.now.struck) = (doll.now.t + DT, doll.now.still + DT, 0.0),
                Act::Eases { .. } | Act::Gives(_) => {}
            }
        }
        self.dolls = dolls;
    }

    fn limb_by_limb(&mut self, doll: &mut Doll) {
        doll.now.t += DT;
        doll.now.struck = 0.0;
        let bodies = doll.handles();
        if !self.stirs(doll) {
            doll.now.still += DT;
            doll.now.velocity = Vec3::ZERO;
            return;
        }
        self.keep_in_joint(doll);
        self.keep_whole(doll);
        let (mut going, mut fastest) = (Vec3::ZERO, 0.0f32);
        let mut touches = false;
        for &b in &bodies {
            let body = &self.physics.bodies[b];
            going += body.linvel() * body.mass() / doll.weight;
            fastest = fastest.max(body.linvel().length());
            touches |= body.colliders().iter().any(|&c| self.physics.contact_pairs_with(c).any(|p| p.has_any_active_contact() && self.of_another(p, b)));
        }
        let now = &mut doll.now;
        // a body meets the ground limb after limb, and that is one landing: it is told once nothing more
        // has been lost for a moment, or a fall on to the feet and then the back would be two small ones
        // (what sliding takes is no blow)
        let lost = if touches { (now.velocity - going - Vec3::Y * 9.81 * DT).length() } else { 0.0 };
        if lost > 0.2 {
            doll.lost = (doll.lost.0 + lost, 0);
        } else if doll.lost.0 > 0.0 {
            doll.lost.1 += 1;
        }
        if doll.lost.1 > 3 {
            (now.struck, doll.lost) = (doll.lost.0, (0.0, 0));
        }
        now.hardest = now.hardest.max(now.struck);
        now.airborne = if touches { 0.0 } else { now.airborne + DT };
        now.velocity = going;
        let p = doll.poses[0].translation;
        let feet = Vec3::new(p.x, self.height_at(p.x, p.z).unwrap_or(p.y), p.z);
        now.afloat = self.water_depth(feet) > swim::ENTER && self.water_level().is_some_and(|level| p.y < level + 0.1);
        let rests = touches && going.length() < RESTS && fastest < 2.0 * RESTS;
        let over = now.t > LONGEST && touches;
        now.still = if (rests || over) && !doll.held.any() { now.still + DT } else { 0.0 };
        let lies = touches && going.length() < 2.0 && (doll.lies || now.still > 0.2);
        if lies != doll.lies {
            doll.lies = lies;
            self.solver_as(&bodies, lies);
        }
        // flesh does not roll on down the hill, and what twitches comes to lie still
        let (turn, slide) = if now.still > 1.0 { (12.0, 4.0) } else if touches { (2.5, 0.3) } else { (0.4, 0.05) };
        let level = self.water_level();
        // whoever has lain still for long enough is let sleep, and costs nothing: what trembles unseen
        // never would be. The physics does it, and not we: it lets all who touch sleep and wake together,
        // so a heap is not woken by turns, and nobody sinks from under whoever stands against them
        let tired = doll.now.still > 1.0;
        for &b in &bodies {
            let body = &mut self.physics.bodies[b];
            body.activation_mut().normalized_linear_threshold = if tired { 10.0 } else { RigidBodyActivation::default_normalized_linear_threshold() };
            let wet = level.is_some_and(|l| body.translation().y < l);
            body.set_angular_damping(if wet { turn.max(3.0) } else { turn });
            body.set_linear_damping(if wet { 2.0 } else { slide });
            body.set_gravity_scale(if wet { 0.15 } else { 1.0 }, false);
            if body.linvel().length() > FASTEST {
                let slower = body.linvel().clamp_length_max(FASTEST);
                body.set_linvel(slower, true);
            }
        }
        if doll.now.still < 1.0 {
            self.brace(doll);
        }
    }

    /// Whether what this pair touches is not of the same body as `b`.
    fn of_another(&self, pair: &ContactPair, b: RigidBodyHandle) -> bool {
        let id = self.physics.bodies[b].user_data;
        [pair.collider1, pair.collider2].iter().any(|&c| self.physics.colliders[c].user_data != id)
    }

    /// One step of a fall, or of getting up, that is played.
    fn plays(&mut self, doll: &mut Doll) {
        let rises = matches!(doll.act, Act::Rises(_));
        let (Act::Falls(mut play) | Act::Rises(mut play)) = std::mem::replace(&mut doll.act, Act::Lies) else { return };
        if play.recorded.is_some() {
            self.plays_recorded(doll, &mut play);
            doll.act = Act::Rises(play);
            return;
        }
        play.t += DT;
        let next = play.keys.iter().position(|k| k.0 >= play.t).unwrap_or(play.keys.len() - 1).max(1);
        let ((from, turn, on), (to, turn_to, on_to)) = (&play.keys[next - 1], &play.keys[next]);
        let part = ((play.t - from) / (to - from)).clamp(0.0, 1.0);
        // one who falls goes faster and faster; one who gets up starts and ends gently
        let part = if rises { part * part * (3.0 - 2.0 * part) } else { part * part };
        doll.slacken();
        let turned = on.iter().zip(on_to).enumerate().map(|(i, (a, b))| doll.build.within(i, a.slerp(*b, part), doll.slack[i]));
        let turned: Vec<Quat> = turned.collect();
        // (who falls comes to lie along the ground, be it a slope)
        let slope = if rises { Quat::IDENTITY } else { Quat::from_rotation_arc(Vec3::Y, self.lying_on(doll.poses[0].translation).1) };
        let hips = turn.slerp(slope * *turn_to, part);
        play.feet[0] += play.slides * DT;
        play.slides *= 1.0 - 4.0 * DT;
        let end = play.keys[play.keys.len() - 1].0;
        let mut poses = doll.placed(Pose::from_parts(play.hips, hips), &turned);
        // over the feet, wherever they are to be by now
        let there = if rises { ((play.t - play.planted) / (end - play.planted)).clamp(0.0, 1.0) } else { 0.0 };
        let feet = play.feet[0].lerp(play.feet[1], if rises { there } else { 0.0 });
        let off = if play.t >= play.planted { flat(feet - doll.feet(&poses)) } else { Vec3::ZERO };
        // and with the lowest of them on the ground
        let at = play.hips + off;
        let (ground, normal) = self.lying_on(at.with_y(doll.poses[0].translation.y));
        let low = doll.capsules(&poses).map(|(a, b, r)| ((a + off - ground).dot(normal)).min((b + off - ground).dot(normal)) - r).fold(f32::MAX, f32::min);
        let mut up = -low / normal.y.max(0.3);
        if !rises {
            play.falling -= 9.81 * DT;
            let falls = doll.poses[0].translation.y + play.falling * DT - play.hips.y;
            if falls > up {
                up = falls;
                doll.now.airborne += DT;
            } else {
                doll.now.struck = if doll.now.airborne > 0.2 { -play.falling } else { 0.0 };
                (play.falling, doll.now.airborne) = (0.0, 0.0);
            }
        } else {
            // from how they lay, which may not have been on the plane of the ground
            up *= (play.t / 0.3).min(1.0);
        }
        for pose in &mut poses {
            pose.translation += off + Vec3::Y * up;
        }
        doll.now.velocity = (poses[0].translation - doll.poses[0].translation) / DT;
        doll.poses = poses;
        doll.now.t += DT;
        doll.now.hardest = doll.now.hardest.max(doll.now.struck);
        let done = play.t >= end && (rises || doll.now.airborne == 0.0 && play.slides.length() < 0.1);
        doll.act = match (done, rises) {
            (false, false) => Act::Falls(play),
            (false, true) | (true, true) => Act::Rises(play),
            (true, false) => Act::Lies,
        };
    }

    /// The limbs are drawn, and are told of, where they now are. After the last of what moves them.
    pub(super) fn show_limbs(&mut self) {
        let mut dolls = std::mem::take(&mut self.dolls);
        let mut up: Vec<String> = Vec::new();
        for doll in &mut dolls {
            let moves = match &doll.act {
                Act::Limp { bodies, .. } => {
                    for (pose, &b) in doll.poses.iter_mut().zip(bodies) {
                        *pose = *self.physics.bodies[b].position();
                    }
                    self.stirs(doll) || doll.now.t < 2.0 * DT
                }
                Act::Falls(_) | Act::Rises(_) => true,
                Act::Lies => doll.now.still < 2.0 * DT,
                Act::Eases { .. } | Act::Gives(_) => false,
            };
            if !moves {
                continue;
            }
            doll.now.at = doll.lies();
            let hips = doll.poses[0];
            let walker = self.walkers.iter().position(|w| w.name == doll.name);
            let body = &mut self.physics.bodies[doll.owner];
            body.set_position(if walker.is_some() { Pose::from_translation(hips.translation) } else { hips * doll.seat }, true);
            if walker.is_none() && doll.off_feet() {
                doll.now.at = *body.position();
            }
            if let Some(k) = walker {
                let limbs: Vec<_> = doll.capsules(&doll.poses).map(|(a, b, r)| (a - hips.translation, b - hips.translation, r)).collect();
                let w = &mut self.walkers[k];
                w.low = limbs.iter().map(|&(a, b, r)| a.y.min(b.y) - r).reduce(f32::min);
                w.soft = limbs;
                (w.velocity, w.speed, w.grounded) = (doll.now.velocity, 0.0, doll.now.airborne < 0.1);
                if doll.off_feet() {
                    w.tumble = Some(doll.now);
                }
            }
            let Some(i) = self.things.iter().position(|t| t.name == doll.name) else { continue };
            self.things[i].bones = doll.moves(model_of(self, i));
            if let Act::Rises(play) = &doll.act
                && play.t >= play.keys[play.keys.len() - 1].0
            {
                up.push(doll.name.clone());
            }
        }
        self.dolls = dolls;
        for name in up {
            self.stands_up(&name);
        }
    }

    /// The end of getting up: on their feet, and the game's again.
    fn stands_up(&mut self, name: &str) {
        let Some(doll) = self.dolls.iter().find(|d| d.name == name) else { return };
        let Act::Rises(play) = &doll.act else { return };
        let ahead = flat(doll.lies().rotation * Vec3::Z);
        let facing = Quat::from_rotation_y(ahead.x.atan2(ahead.z));
        let mut feet = play.feet[1];
        // (on a slope the round end of what stands there rests higher than its middle)
        let (on, faces) = self.lying_on(feet.with_y(doll.poses[0].translation.y));
        feet.y = on.y + 0.3 * (1.0 / faces.y.max(0.5) - 1.0);
        let i = self.things.iter().position(|t| t.name == name).expect("one that is shown");
        let model = model_of(self, i);
        // (ends the doll, and starts the ease)
        if self.walker(name).is_some() {
            self.release_walker(name);
            self.move_thing(name, Pose::from_parts(feet, facing));
            // drawn where they were until the game poses them
            self.place_thing(name, model);
        } else {
            self.end_doll(name);
        }
    }

    /// After the game has posed them: what it gives is come to from how they were.
    pub(super) fn ease_up(&mut self) {
        let mut dolls = std::mem::take(&mut self.dolls);
        dolls.retain_mut(|doll| {
            let Act::Eases { over, bones, scale, left, given, shown } = &mut doll.act else { return true };
            let Some(i) = self.things.iter().position(|t| t.name == doll.name) else { return false };
            let now = &self.things[i].bones;
            if now.len() != bones.len() {
                return false;
            }
            // (a game that has not posed them since has what was shown)
            if *now != *shown {
                *given = now.clone();
            }
            if given.is_empty() {
                return true;
            }
            let (big, small) = (Mat4::from_scale(Vec3::splat(*scale)), Mat4::from_scale(Vec3::splat(1.0 / *scale)));
            let eased = over.over(bones, model_of(self, i), given.iter().map(|&m| m * small).collect());
            *shown = eased.into_iter().map(|m| m * big).collect();
            self.things[i].bones = shown.clone();
            *left -= DT;
            *left > -DT
        });
        self.dolls = dolls;
    }

    /// The limbs of whoever is limp, each as a body: what a car meets.
    pub(super) fn limp_limbs(&self) -> impl Iterator<Item = (&str, RigidBodyHandle)> + '_ {
        self.dolls.iter().filter(|d| d.off_feet()).flat_map(|d| d.handles().into_iter().map(move |b| (d.name.as_str(), b)))
    }

    /// What a script reads of one who is limp: `ragdoll` (1 by the physics, 2 a fall that is played, 3
    /// getting up, 4 on their feet and giving to a blow), `still` (seconds at rest), `bears` (how
    /// many hands are on the ground with their weight on them as they get up by a recording), `strained` (the most a joint is past what it turns, in
    /// degrees), `apart` (the most one has come out of itself, in metres), `asked` (the most degrees a
    /// pose the game has given them so far was past what a body does, which is not how it is drawn).
    pub(super) fn limp_value(&self, name: &str, of: &str) -> Option<f32> {
        let doll = self.dolls.iter().find(|d| d.name == name);
        match of {
            "ragdoll" => Some(doll.map_or(0.0, |d| match d.act {
                Act::Limp { .. } => 1.0,
                Act::Falls(_) | Act::Lies => 2.0,
                Act::Rises(_) => 3.0,
                Act::Eases { .. } => 0.0,
                Act::Gives(_) => 4.0,
            })),
            "bears" => Some(doll.map_or(0.0, |d| match &d.act {
                Act::Rises(Play { recorded: Some(by), .. }) => by.bears as f32,
                _ => 0.0,
            })),
            "lain" => Some(doll.filter(|d| d.off_feet()).map_or(0.0, |d| d.now.still)),
            "asked" => Some(self.limits.asked(name)),
            "strained" => Some(doll.filter(|d| d.off_feet()).map_or(0.0, |d| d.build.strained(&d.poses).to_degrees())),
            "apart" => Some(doll.map_or(0.0, |d| {
                let off = |i: usize| (d.poses[d.build.links[i].above] * d.joints[i]).distance(d.poses[i].translation);
                (1..d.poses.len()).map(off).fold(0.0, f32::max)
            })),
            _ => None,
        }
    }

    /// How many the physics is moving limb by limb now.
    pub(super) fn limp_now(&self) -> usize {
        self.dolls.iter().filter(|d| self.stirs(d)).count()
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::body::tests::{Rigged, tube};
    use crate::{Bone, Skin};

    /// A person of 1.76 m with their arms held out to the sides, facing +Z.
    pub(in crate::world) fn person(world: &mut World) -> Skin {
        let mut bones: Vec<Bone> = Vec::new();
        let mut skin = Rigged::default();
        let mut add = |name: &str, parent: Option<usize>, at: [f32; 3], to: [f32; 3], r: f32| {
            bones.push(Bone { name: name.into(), parent, rest: Vec3::from(at) });
            tube(&mut skin, bones.len() - 1, Vec3::from(at), Vec3::from(to), r);
            bones.len() - 1
        };
        let hips = add("rig:Hips", None, [0.0, 0.96, 0.0], [0.0, 1.04, 0.0], 0.13);
        let spine = add("rig:Spine", Some(hips), [0.0, 1.06, 0.0], [0.0, 1.16, 0.0], 0.12);
        let chest = add("rig:Spine1", Some(spine), [0.0, 1.2, 0.0], [0.0, 1.42, 0.0], 0.13);
        let neck = add("rig:Neck", Some(chest), [0.0, 1.47, 0.0], [0.0, 1.54, 0.0], 0.05);
        add("rig:Head", Some(neck), [0.0, 1.56, 0.0], [0.0, 1.72, 0.02], 0.09);
        for (side, s) in [("Left", 1.0), ("Right", -1.0)] {
            let arm = add(&format!("rig:{side}Arm"), Some(chest), [0.17 * s, 1.42, 0.0], [0.44 * s, 1.42, 0.0], 0.045);
            let fore = add(&format!("rig:{side}ForeArm"), Some(arm), [0.45 * s, 1.42, 0.0], [0.69 * s, 1.42, 0.01], 0.038);
            add(&format!("rig:{side}Hand"), Some(fore), [0.7 * s, 1.42, 0.01], [0.86 * s, 1.42, 0.01], 0.04);
            let thigh = add(&format!("rig:{side}UpLeg"), Some(hips), [0.1 * s, 0.92, 0.0], [0.1 * s, 0.52, 0.01], 0.075);
            let shin = add(&format!("rig:{side}Leg"), Some(thigh), [0.1 * s, 0.5, 0.01], [0.1 * s, 0.12, 0.0], 0.055);
            add(&format!("rig:{side}Foot"), Some(shin), [0.1 * s, 0.09, 0.0], [0.1 * s, 0.04, 0.17], 0.04);
        }
        Skin::new(world, bones, Mesh::new(skin.rest, skin.faces, None), skin.pulls)
    }

    /// Her with fingers, for whatever goes by those to know a hand.
    pub(in crate::world) fn person_with_hands(world: &mut World) -> Skin {
        let mut skin = person(world);
        for (side, s) in [("Left", 1.0), ("Right", -1.0)] {
            for (f, finger) in ["Thumb", "Index", "Middle", "Ring", "Pinky"].into_iter().enumerate() {
                let mut under = skin.bones.iter().position(|b| b.name.ends_with(&format!("{side}Hand"))).expect("a hand");
                for k in 1..=4 {
                    let joint = Vec3::new((0.76 + 0.02 * k as f32) * s, 1.42, 0.06 - 0.025 * f as f32);
                    under = skin.add_bone(world, &format!("rig:{side}Hand{finger}{k}"), under, joint, |_| 0.0);
                }
            }
        }
        skin
    }

    /// How a game stands her: her arms down, by where they point.
    pub(in crate::world) fn stood(skin: &Skin) -> Vec<Mat4> {
        let mut moves = vec![Mat4::IDENTITY; skin.bones.len()];
        for (b, bone) in skin.bones.iter().enumerate() {
            let side = bone.rest.x.signum();
            let turn = if bone.name.ends_with("Arm") || bone.name.ends_with("Hand") {
                let bent = if bone.name.ends_with("ForeArm") || bone.name.ends_with("Hand") { 0.35 } else { 0.0 };
                Quat::from_rotation_arc(Vec3::X * side, Vec3::new(0.12 * side, -1.0, bent).normalize())
            } else {
                Quat::IDENTITY
            };
            let joint = bone.parent.map_or(bone.rest, |p| moves[p].transform_point3(bone.rest));
            moves[b] = Mat4::from_rotation_translation(turn, joint - turn * bone.rest);
        }
        moves
    }

    /// Somebody of this mesh on their feet.
    pub(in crate::world) fn with(world: &mut World, skin: &Skin, name: &str, feet: Vec3, facing: f32) {
        world.add_walker(name, feet, facing);
        world.set_walker_model(name, skin.mesh);
        draw(world, skin, name);
    }

    /// Where they are placed, and what each bone is moved by.
    pub(super) fn drawn(world: &World, name: &str) -> (Mat4, Vec<Mat4>) {
        let i = world.things.iter().position(|t| t.name == name).unwrap();
        (model_of(world, i), world.things[i].bones.clone())
    }

    /// As the game draws them each step they are on their feet.
    pub(super) fn draw(world: &mut World, skin: &Skin, name: &str) {
        let m = world.walker_motion(name).unwrap();
        world.place_thing(name, Mat4::from_rotation_translation(Quat::from_rotation_y(m.facing), m.feet));
        skin.bend(world, name, &stood(skin));
    }

    pub(in crate::world) fn level() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(128, 0.5, |_, _| 0.0));
        world
    }

    /// The axis of every limb, in the world.
    fn axes(world: &World, name: &str) -> Vec<(Vec3, Vec3, f32)> {
        let doll = world.dolls.iter().find(|d| d.name == name).expect("off their feet");
        doll.capsules(&doll.poses).collect()
    }

    pub(super) struct Fell {
        /// The most a joint was past what it turns, in degrees, for a tenth of a second or so, as flesh
        /// gives in a blow, and out of itself, in metres.
        pub(super) strained: f32,
        pub(super) apart: f32,
        steps: usize,
    }

    /// The joints that are 5 degrees or more past what they turn: twisted, to the side and bent, of what.
    fn past(world: &World, name: &str) -> String {
        let doll = world.dolls.iter().find(|d| d.name == name).expect("off their feet");
        let on = doll.turned();
        let of = (1..on.len()).map(|i| (&doll.build.links[i], doll.build.turned(i, on[i])));
        let past = of.filter(|(l, t)| (0..3).any(|k| t[k] < l.turns[k][0] - 0.09 || t[k] > l.turns[k][1] + 0.09));
        past.map(|(l, t)| format!("{:?} {:.0?} of {:.0?}; ", l.role, t.map(f32::to_degrees), l.turns.map(|t| t.map(f32::to_degrees)))).collect()
    }

    /// Until at rest: with nothing under the ground on the way, nor through any of the boxes given
    /// by their middles and halves.
    pub(super) fn falls(world: &mut World, name: &str, boxes: &[(Vec3, Vec3)]) -> Fell {
        let mut fell = Fell { strained: 0.0, apart: 0.0, steps: 0 };
        let (mut long, mut hard) = (0.0f32, 0.0f32);
        for step in 0..1500 {
            world.step(&Input::default());
            let now = world.tumbling(name).expect("off her feet");
            let value = |of: &str| world.value(&format!("{name}.{of}")).unwrap();
            if step > 20 {
                hard = hard.max(value("strained"));
                long += (value("strained") - long) * 0.1;
                fell.strained = fell.strained.max(long);
                fell.apart = fell.apart.max(value("apart"));
            }
            for (a, b, r) in axes(world, name) {
                for p in [a, b, (a + b) * 0.5] {
                    let ground = world.height_at(p.x, p.z).unwrap();
                    assert!(p.y > ground - 0.01, "step {step}: {:.2} under the ground, a limb {r:.2} thick", ground - p.y);
                    for (middle, half) in boxes {
                        let out = (p - *middle).abs() - *half;
                        assert!(out.max_element() > -0.02, "step {step}: {:.2} in a wall, a limb {r:.2} thick at {p}", -out.max_element());
                    }
                }
            }
            if now.still > 0.5 {
                assert!(value("strained") < 12.0, "lies with joints past what they turn: {}", past(world, name));
                assert!(hard < 70.0, "a joint gave {hard} degrees");
                fell.steps = step;
                return fell;
            }
        }
        panic!("never at rest: {:?}", world.tumbling(name));
    }

    #[test]
    fn a_skeleton_is_told_part_by_part() {
        let mut world = level();
        let skin = person(&mut world);
        let build = Build::of(&world.meshes[skin.mesh]).expect("a body");
        let roles: Vec<Role> = build.links.iter().map(|l| l.role).collect();
        use Role::*;
        assert_eq!(roles[..3], [Trunk, Trunk, Head], "{roles:?}");
        assert_eq!(roles[3..], [Arm, Forearm, Hand, Thigh, Shin, Foot, Arm, Forearm, Hand, Thigh, Shin, Foot]);
        assert!(build.upright && (build.front * Vec3::Z).z > 0.99 && build.stands.len() == 2);
        // an elbow bends to the front and a knee to the back, on both sides
        for (i, way) in [(4, 1.0), (10, 1.0), (7, -1.0), (13, -1.0)] {
            let link = &build.links[i];
            let bent = link.lies * Quat::from_rotation_z(1.0) * Vec3::X;
            assert!(bent.z * way > 0.7, "{:?} bends to {bent}", link.role);
        }
        // and an arm goes further down than up, whichever side it is on
        for i in [3, 9] {
            let link = &build.links[i];
            let [low, high] = link.turns[1].map(|t| (link.lies * Quat::from_rotation_y(t) * Vec3::X).y);
            assert!(low.min(high) < -0.99 && low.max(high) > 0.95, "{low} {high}");
        }
    }

    #[test]
    fn who_goes_limp_is_drawn_as_they_stood_and_bends_no_further_than_a_body_does() {
        for (way, facing) in [(Vec3::new(0.0, 0.8, 3.0), 0.0), (Vec3::new(3.0, 1.0, 0.0), 0.0), (Vec3::new(0.0, 0.5, -4.0), 0.6), (Vec3::new(0.0, 3.0, 9.0), 2.0)] {
            let mut world = level();
            let skin = person(&mut world);
            with(&mut world, &skin, "anna", Vec3::ZERO, facing);
            for _ in 0..5 {
                world.step(&Input::default());
                draw(&mut world, &skin, "anna");
            }
            let was = drawn(&world, "anna");
            world.tumble("anna", way);
            world.step(&Input::default());
            let now = drawn(&world, "anna");
            for (b, bone) in skin.bones.iter().enumerate() {
                let far = (was.0 * was.1[b]).transform_point3(bone.rest).distance((now.0 * now.1[b]).transform_point3(bone.rest));
                assert!(far < 0.03 + way.length() * 3.0 * DT, "{} leapt {far} m", bone.name);
            }
            let fell = falls(&mut world, "anna", &[]);
            assert!(fell.strained < 18.0 && fell.apart < 0.1, "{way}: {} degrees past, {} m apart", fell.strained, fell.apart);
            let t = world.tumbling("anna").unwrap();
            assert!((t.at.rotation * Vec3::Y).y.abs() < 0.45, "she lies: {t:?}");
            // and then costs nothing
            for _ in 0..240 {
                world.step(&Input::default());
            }
            assert_eq!(world.value("ragdolls"), Some(0.0), "asleep");
            assert_eq!(world.value("anna.ragdoll"), Some(1.0));
            assert!(world.clips.is_empty(), "{:?}", world.clips);
        }
    }

    #[test]
    fn nothing_goes_through_the_ground_or_a_wall_at_the_speed_of_a_car() {
        // a wall 12 cm thick, a post, and a rail to fold over
        let shapes = [(Vec3::new(0.0, 1.5, 2.0), Vec3::new(4.0, 1.5, 0.06)), (Vec3::new(0.0, 1.5, 1.5), Vec3::new(0.09, 1.5, 0.09)), (Vec3::new(0.0, 0.45, 1.4), Vec3::new(3.0, 0.45, 0.05))];
        for (k, shape) in shapes.into_iter().enumerate() {
            for speed in [4.0, 9.0, 18.0, 30.0] {
                for facing in [0.0, 1.4, 3.1] {
                    let mut world = level();
                    let skin = person(&mut world);
                    world.add_box("wall", shape.0, shape.1, [0.5; 3], false);
                    with(&mut world, &skin, "anna", Vec3::new(0.05, 0.0, 0.0), facing);
                    world.step(&Input::default());
                    world.tumble("anna", Vec3::new(0.0, 1.5, speed));
                    let fell = falls(&mut world, "anna", &[shape]);
                    assert!(fell.apart < 0.2, "shape {k} at {speed}, facing {facing}: {} m apart", fell.apart);
                    if k == 0 {
                        assert!(world.tumbling("anna").unwrap().at.translation.z < 2.0, "through the wall at {speed}");
                    }
                }
            }
        }
    }

    #[test]
    fn off_a_height_and_down_a_slope_they_come_to_rest() {
        for speed in [2.0, 6.0] {
            let mut world = World::new();
            world.set_terrain(Terrain::from_fn(256, 0.5, |_, z| -(z - 1.0).clamp(0.0, 12.0)));
            let skin = person(&mut world);
            with(&mut world, &skin, "anna", Vec3::ZERO, 0.0);
            world.step(&Input::default());
            world.tumble("anna", Vec3::new(0.0, 1.0, speed));
            falls(&mut world, "anna", &[]);
        }
        let mut world = level();
        let skin = person(&mut world);
        let ledge = (Vec3::new(0.0, 2.0, -2.0), Vec3::new(3.0, 2.0, 2.3));
        world.add_box("ledge", ledge.0, ledge.1, [0.5; 3], false);
        with(&mut world, &skin, "anna", Vec3::new(0.0, 4.0, 0.0), 0.0);
        world.step(&Input::default());
        world.tumble("anna", Vec3::new(0.0, 0.5, 2.5));
        falls(&mut world, "anna", &[ledge]);
        let t = world.tumbling("anna").unwrap();
        assert!(t.at.translation.y < 0.6 && t.hardest > 5.0, "{t:?}");
    }

    #[test]
    fn who_gets_up_ends_standing_where_there_is_room_with_no_leap_on_the_way() {
        // on her back, on her face and on her side; and against a wall
        for (way, facing, wall) in [(-3.0, 0.0, false), (3.0, 0.0, false), (2.0, 1.5, false), (4.0, 0.0, true)] {
            let mut world = level();
            let skin = person(&mut world);
            if wall {
                world.add_box("wall", Vec3::new(0.0, 1.5, 1.5), Vec3::new(4.0, 1.5, 0.1), [0.5; 3], false);
            }
            with(&mut world, &skin, "anna", Vec3::ZERO, facing);
            world.step(&Input::default());
            world.tumble("anna", Vec3::new(0.0, 0.8, way));
            falls(&mut world, "anna", &[]);
            assert!(world.get_up("anna", None, 2.0));
            assert!(world.tumbling("anna").is_none());
            let mut was = drawn(&world, "anna");
            let mut up = 0;
            for step in 0..240 {
                world.step(&Input::default());
                if world.rising("anna").is_none() {
                    draw(&mut world, &skin, "anna");
                    world.ease_up();
                    up += 1;
                }
                let now = drawn(&world, "anna");
                for (b, bone) in skin.bones.iter().enumerate() {
                    let at = (now.0 * now.1[b]).transform_point3(bone.rest);
                    let far = at.distance((was.0 * was.1[b]).transform_point3(bone.rest));
                    assert!(far < 0.09, "{way} step {step}: {} leapt {far} m", bone.name);
                    assert!(at.y > -0.02, "{way} step {step}: {} under the ground at {at}", bone.name);
                }
                was = now;
            }
            assert!(up > 60, "{up}");
            let m = world.walker_motion("anna").unwrap();
            assert!(m.grounded && m.feet.y.abs() < 0.05 && (!wall || m.feet.z < 1.1), "{}", m.feet);
            let head = (was.0 * was.1[4]).transform_point3(skin.bones[4].rest);
            assert!(head.y > 1.5, "her head is at {head}");
            assert_eq!(world.value("anna.ragdoll"), Some(0.0));
            assert!(world.clips.is_empty(), "{:?}", world.clips);
        }
    }

    #[test]
    fn who_gets_up_on_a_slope_stands_on_it_and_not_in_it() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(128, 0.5, |_, z| -0.7 * z));
        let skin = person(&mut world);
        with(&mut world, &skin, "anna", Vec3::ZERO, 0.0);
        world.step(&Input::default());
        world.tumble("anna", Vec3::new(0.0, 0.5, 2.0));
        falls(&mut world, "anna", &[]);
        assert!(world.get_up("anna", None, 2.0));
        for _ in 0..240 {
            world.step(&Input::default());
        }
        assert!(world.rising("anna").is_none() && world.walker_motion("anna").unwrap().grounded);
        assert!(world.clips.is_empty(), "{:?}", world.clips);
    }

    #[test]
    fn a_fall_that_is_played_ends_with_the_body_on_what_is_under_it() {
        // on the level, down a slope, with a car where they are and with one that goes by under them (half
        // its height, and its speed); on to the face and on to the back
        for (grade, car) in [(0.0, None), (0.4, None), (0.0, Some((2.0, 0.0))), (0.0, Some((0.3, 5.0)))] {
            for yaw in [0.0, std::f32::consts::PI] {
                let mut world = World::new();
                world.set_terrain(Terrain::from_fn(128, 0.5, move |_, z| -grade * z));
                world.ragdolls = 0;
                let skin = person(&mut world);
                with(&mut world, &skin, "anna", Vec3::ZERO, yaw);
                world.step(&Input::default());
                if let Some((half, _)) = car {
                    world.add_box("car", Vec3::Y * half, Vec3::new(30.0, half, 4.0), [1.0; 3], true);
                }
                world.tumble("anna", Vec3::new(0.0, 0.5, 2.0));
                assert_eq!(world.value("anna.ragdoll"), Some(2.0));
                for _ in 0..300 {
                    if let Some((_, speed)) = car {
                        let body = world.things.iter().find(|t| t.name == "car").expect("just added").body;
                        world.physics.bodies[body].set_linvel(Vec3::X * speed, true);
                    }
                    world.step(&Input::default());
                }
                let up = Vec3::new(0.0, 1.0, grade).normalize();
                let doll = &world.dolls[0];
                let trunk = doll.build.links.iter().zip(&doll.flesh).zip(&doll.poses).filter(|((link, _), _)| link.role == Role::Trunk);
                for ((_, of), at) in trunk {
                    let gap = of.iter().map(|&(a, b, r)| (*at * a).dot(up).min((*at * b).dot(up)) - r).fold(f32::MAX, f32::min);
                    assert!((-0.02..0.08).contains(&gap), "a part of the trunk is {gap} m off a grade of {grade}, faced to {yaw}, with a car {car:?}");
                }
            }
        }
    }

    #[test]
    fn no_more_go_limp_at_once_than_the_game_allows_and_the_rest_lie_down_all_the_same() {
        let mut world = level();
        world.ragdolls = 5;
        let skin = person(&mut world);
        world.camera.fixed = Some((Vec3::new(0.0, 3.0, -8.0), Vec3::ZERO));
        let names: Vec<String> = (0..20).map(|k| format!("p{k}")).collect();
        for (k, name) in names.iter().enumerate() {
            with(&mut world, &skin, name, Vec3::new((k % 5) as f32 * 1.6 - 3.0, 0.0, (k / 5) as f32 * 2.0), k as f32);
        }
        world.step(&Input::default());
        // the far ones first, and give way to the near
        for name in names.iter().rev() {
            world.tumble(name, Vec3::new(0.0, 0.5, 2.5));
        }
        assert_eq!(world.value("ragdolls"), Some(5.0));
        assert!(names[..5].iter().all(|n| world.value(&format!("{n}.ragdoll")) == Some(1.0)), "the nearest row");
        for _ in 0..400 {
            world.step(&Input::default());
        }
        for name in &names {
            let t = world.tumbling(name).expect("off their feet");
            assert!(t.still > 0.5 && t.at.translation.y < 0.25, "{name}: {t:?}");
            for (a, b, _) in axes(&world, name) {
                assert!(a.y.min(b.y) > -0.02, "{name} in the ground");
            }
            assert!(world.get_up(name, None, 2.0));
        }
        for _ in 0..200 {
            world.step(&Input::default());
        }
        assert!(names.iter().all(|n| world.walker_motion(n).unwrap().grounded));
    }

    /// Run with `--ignored --nocapture`: what a step takes while 200 fall within two seconds.
    #[test]
    #[ignore = "a measurement"]
    fn what_a_battle_costs() {
        for most in [0, 24, 48, 200] {
            let mut world = level();
            world.ragdolls = most;
            let skin = person(&mut world);
            world.camera.fixed = Some((Vec3::new(0.0, 6.0, -14.0), Vec3::ZERO));
            let names: Vec<String> = (0..200).map(|k| format!("p{k}")).collect();
            for (k, name) in names.iter().enumerate() {
                with(&mut world, &skin, name, Vec3::new((k % 20) as f32 * 1.3 - 12.0, 0.0, (k / 20) as f32 * 1.3 - 6.0), k as f32);
            }
            let timed = |world: &mut World| {
                let from = std::time::Instant::now();
                world.step(&Input::default());
                from.elapsed().as_secs_f32() * 1000.0
            };
            let before = (0..60).map(|_| timed(&mut world)).sum::<f32>() / 60.0;
            let (mut all, mut worst, mut at_once) = (0.0, 0.0f32, 0);
            for step in 0..180 {
                for name in names.iter().skip(step * 5 / 3).take(2) {
                    if world.tumbling(name).is_none() {
                        world.tumble(name, Vec3::new((step as f32).sin(), 0.4, (step as f32).cos()) * 3.0);
                    }
                }
                let took = timed(&mut world);
                (all, worst, at_once) = (all + took, worst.max(took), at_once.max(world.limp_now()));
            }
            for _ in 0..360 {
                world.step(&Input::default());
            }
            let after = (0..60).map(|_| timed(&mut world)).sum::<f32>() / 60.0;
            println!("at most {most}: {before:.2} ms a step on their feet, {:.2} as they fall ({worst:.2} at worst, {at_once} at once), {after:.2} once they lie", all / 180.0);
        }
    }

    #[test]
    fn one_who_lies_in_the_way_shuts_nobody_in() {
        for (from, walls) in [(Vec3::X, false), (Vec3::Z, false), (Vec3::Z, true), (Vec3::NEG_Z, true)] {
            for aside in [0.0, 0.25, -0.5] {
                let mut world = level();
                let skin = person(&mut world);
                if walls {
                    // along a passage, with no way round her
                    for side in [-0.75, 0.75] {
                        world.add_box("wall", Vec3::new(side, 1.0, 0.0), Vec3::new(0.2, 2.0, 12.0), [0.5; 3], false);
                    }
                }
                with(&mut world, &skin, "anna", Vec3::ZERO, 0.0);
                world.tumble("anna", Vec3::new(0.0, 0.3, -2.0));
                falls(&mut world, "anna", &[]);
                let lies = world.tumbling("anna").unwrap().at.translation;
                // straight at her, from close by
                let across = Vec3::new(from.z, 0.0, from.x) * if walls { 0.0 } else { aside };
                world.add_walker("bea", (lies - from * 1.4 + across).with_y(0.0), 0.0);
                for _ in 0..360 {
                    world.steer("bea", Steer { go: from, ..Default::default() });
                    world.step(&Input::default());
                    assert!(world.tumbling("anna").unwrap().velocity.length() < 3.0, "trodden on, and not shot off");
                }
                let past = (world.walker_motion("bea").unwrap().feet - lies).dot(from);
                assert!(past > 1.2, "walls {walls}, {aside}: only {past} past her");
            }
        }
    }

    /// Whoever stands against them wakes them every step: they are not to go down through the ground a
    /// little at each.
    #[test]
    fn one_who_lies_does_not_sink_under_who_stands_there() {
        for round in 0..12 {
            for far in [0.35, 0.45, 0.55] {
                let mut world = level();
                let skin = person(&mut world);
                with(&mut world, &skin, "anna", Vec3::ZERO, 0.0);
                world.tumble("anna", Vec3::new(0.0, 0.3, -2.0));
                falls(&mut world, "anna", &[]);
                let lies = world.tumbling("anna").unwrap().at.translation;
                let (x, z) = (round as f32 / 12.0 * std::f32::consts::TAU).sin_cos();
                world.add_walker("bea", (lies + Vec3::new(x, 0.0, z) * far).with_y(0.0), 0.0);
                for step in 0..360 {
                    world.step(&Input::default());
                    let low = axes(&world, "anna").iter().map(|(a, b, r)| a.y.min(b.y) - r).fold(f32::MAX, f32::min);
                    assert!(low > -0.01, "{low} m under the ground at step {step}, {far} m from who stands there, round {round}");
                }
                // and once alone again costs nothing
                world.hold_walker("bea", (lies + Vec3::new(x, 0.0, z) * 4.0).with_y(0.0), 0.0, &[]);
                for _ in 0..240 {
                    world.step(&Input::default());
                }
                assert_eq!(world.value("ragdolls"), Some(0.0), "asleep, {far} m, round {round}");
            }
        }
    }

    #[test]
    fn a_blow_takes_what_it_strikes_first() {
        let mut world = level();
        let skin = person(&mut world);
        with(&mut world, &skin, "anna", Vec3::ZERO, 0.0);
        world.step(&Input::default());
        world.tumble_struck("anna", Vec3::new(0.0, 0.0, -3.0), Vec3::new(0.0, 1.62, 0.1));
        for _ in 0..8 {
            world.step(&Input::default());
        }
        let at = |part: &str| world.part_middle("anna", part).unwrap().z;
        assert!(at("Head") < at("Hips") - 0.12, "head {} hips {}", at("Head"), at("Hips"));
    }
}
