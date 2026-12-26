//! A soldier made in code: tubes and round shapes hung on fourteen bones, posed by where the hands
//! and feet are wanted.

use std::f32::consts::{PI, TAU};

use wayfire_engine::math::{Mat3, Mat4, Vec3};
use wayfire_engine::{Bone, Mesh, Motion, Skin, Vertex, World};

const HIPS: usize = 0;
const CHEST: usize = 1;
const HEAD: usize = 2;
/// The upper bone of each arm and leg, left then right; the lower one is next to it.
const ARMS: [usize; 2] = [3, 5];
const LEGS: [usize; 2] = [7, 10];
const SPEAR: usize = 13;
/// The name, the bone above and the joint of each. It faces +Z, so its left is +X.
const BONES: [(&str, usize, [f32; 3]); 14] = [
    ("hips", 0, [0.0, 0.95, 0.0]),
    ("chest", HIPS, [0.0, 1.1, 0.0]),
    ("head", CHEST, [0.0, 1.47, 0.0]),
    ("upper_arm_l", CHEST, [0.2, 1.4, 0.0]),
    ("forearm_l", 3, [0.24, 1.13, 0.0]),
    ("upper_arm_r", CHEST, [-0.2, 1.4, 0.0]),
    ("forearm_r", 5, [-0.24, 1.13, 0.0]),
    ("thigh_l", HIPS, [0.1, 0.9, 0.0]),
    ("shin_l", 7, [0.1, 0.5, 0.0]),
    ("foot_l", 8, [0.1, 0.1, 0.0]),
    ("thigh_r", HIPS, [-0.1, 0.9, 0.0]),
    ("shin_r", 10, [-0.1, 0.5, 0.0]),
    ("foot_r", 11, [-0.1, 0.1, 0.0]),
    ("spear", 6, [-0.27, 0.84, 0.0]),
];
const STROLL: f32 = 0.8;
const HANDS: [Vec3; 2] = [Vec3::new(0.27, 0.88, 0.0), Vec3::new(-0.27, 0.88, 0.0)];

fn joint(bone: usize) -> Vec3 {
    Vec3::from_array(BONES[bone].2)
}

#[derive(Default)]
struct Build {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    pulls: Vec<([usize; 4], [f32; 4])>,
}

impl Build {
    /// A closed tube through `rings`: the middle of each, its half widths, and how much of it hangs
    /// on `b` and not on `a`.
    fn tube(&mut self, a: usize, b: usize, color: [f32; 3], rings: &[(Vec3, f32, f32, f32)]) {
        const SIDES: u32 = 16;
        let from = self.vertices.len() as u32;
        let first = self.indices.len();
        let last = rings.len() - 1;
        for (i, &(at, wide, deep, share)) in rings.iter().enumerate() {
            let way = (rings[(i + 1).min(last)].0 - rings[i.saturating_sub(1)].0).normalize_or(Vec3::Y);
            let side = way.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::X);
            let front = side.cross(way);
            for s in 0..SIDES {
                let (sin, cos) = (TAU * s as f32 / SIDES as f32).sin_cos();
                let pos = at + side * cos * wide + front * sin * deep;
                self.vertices.push(Vertex { pos: pos.to_array(), normal: [0.0; 3], color, uv: [0.0; 2] });
                self.pulls.push(([a, b, 0, 0], [1.0 - share, share, 0.0, 0.0]));
            }
        }
        for i in 0..last as u32 {
            for s in 0..SIDES {
                let (p, q) = (from + i * SIDES + s, from + i * SIDES + (s + 1) % SIDES);
                self.indices.extend([p, p + SIDES, q, q, p + SIDES, q + SIDES]);
            }
        }
        for (ring, turn) in [(0, [1, 2]), (last as u32, [2, 1])] {
            let at = from + ring * SIDES;
            (0..SIDES - 2).for_each(|s| self.indices.extend([at, at + s + turn[0], at + s + turn[1]]));
        }
        // smooth: each corner faces as its triangles do together
        let mut sums = vec![Vec3::ZERO; self.vertices.len() - from as usize];
        for t in self.indices[first..].chunks_exact(3) {
            let [p, q, r] = [t[0], t[1], t[2]].map(|i| Vec3::from_array(self.vertices[i as usize].pos));
            t.iter().for_each(|&i| sums[(i - from) as usize] += (q - p).cross(r - p));
        }
        for (v, sum) in self.vertices[from as usize..].iter_mut().zip(sums) {
            v.normal = sum.normalize_or(Vec3::Y).to_array();
        }
    }

    /// A round lump on one bone, its poles at `at` plus and minus `up`.
    fn lump(&mut self, bone: usize, color: [f32; 3], at: Vec3, up: Vec3, wide: f32, deep: f32) {
        let ring = |i: i32| {
            let a = PI * (i as f32 / 10.0 - 0.5);
            (at + up * a.sin(), wide * a.cos().max(0.02), deep * a.cos().max(0.02), 0.0)
        };
        self.tube(bone, bone, color, &(0..=10).map(ring).collect::<Vec<_>>());
    }
}

/// One mesh for a whole side.
pub fn make(world: &mut World, cloth: [f32; 3]) -> Skin {
    let mut b = Build::default();
    let (skin, steel, leather, wool) = ([0.5, 0.29, 0.19], [0.17, 0.175, 0.185], [0.1, 0.055, 0.03], [0.16, 0.14, 0.11]);
    let trim = [0.55, 0.42, 0.16];
    let v = Vec3::new;
    for side in 0..2 {
        let out = if side == 0 { 1.0 } else { -1.0 };
        let (thigh, shin) = (LEGS[side], LEGS[side] + 1);
        let leg = |y: f32| v(0.1 * out, y, 0.0);
        b.tube(thigh, shin, wool, &[
            (leg(0.94), 0.085, 0.1, 0.0), (leg(0.78), 0.088, 0.1, 0.0), (leg(0.6), 0.068, 0.075, 0.1),
            (leg(0.5), 0.06, 0.066, 0.5), (leg(0.42), 0.058, 0.064, 0.9), (leg(0.3), 0.056, 0.062, 1.0),
        ]);
        b.tube(shin, shin + 1, leather, &[
            (leg(0.38), 0.072, 0.078, 0.0), (leg(0.26), 0.062, 0.07, 0.0), (leg(0.14), 0.05, 0.056, 0.3), (leg(0.06), 0.05, 0.06, 1.0),
        ]);
        b.lump(shin + 1, leather, v(0.1 * out, 0.045, 0.06), v(0.0, 0.0, 0.14), 0.052, 0.045);
        let (upper, fore) = (ARMS[side], ARMS[side] + 1);
        let arm = |t: f32| if t < 1.0 { joint(upper).lerp(joint(fore), t) } else { joint(fore).lerp(HANDS[side], t - 1.0) };
        b.tube(upper, fore, cloth, &[
            (arm(-0.12), 0.04, 0.045, 0.0), (arm(0.05), 0.072, 0.08, 0.0), (arm(0.5), 0.056, 0.06, 0.0), (arm(0.85), 0.05, 0.054, 0.2),
            (arm(1.0), 0.048, 0.052, 0.5), (arm(1.15), 0.048, 0.052, 0.8), (arm(1.5), 0.046, 0.05, 1.0),
        ]);
        b.tube(fore, fore, leather, &[(arm(1.4), 0.052, 0.056, 0.0), (arm(1.92), 0.038, 0.042, 0.0)]);
        b.lump(fore, skin, HANDS[side] - Vec3::Y * 0.04, Vec3::Y * 0.065, 0.035, 0.045);
        // a pad of steel on the shoulder
        b.lump(upper, steel, joint(upper) + v(0.02 * out, 0.02, 0.0), Vec3::Y * 0.075, 0.1, 0.105);
    }
    // a tunic from the neck to the thighs, belted
    let trunk = |y: f32| v(0.0, y, 0.0);
    b.tube(HIPS, CHEST, cloth, &[
        (trunk(0.66), 0.235, 0.19, 0.0), (trunk(0.8), 0.2, 0.165, 0.0), (trunk(0.98), 0.155, 0.12, 0.1), (trunk(1.08), 0.155, 0.118, 0.6),
        (trunk(1.22), 0.175, 0.13, 1.0), (trunk(1.34), 0.185, 0.13, 1.0), (trunk(1.42), 0.15, 0.11, 1.0), (trunk(1.47), 0.07, 0.07, 1.0),
    ]);
    b.tube(HIPS, CHEST, leather, &[(trunk(0.965), 0.165, 0.13, 0.1), (trunk(1.025), 0.165, 0.13, 0.2)]);
    b.tube(HIPS, HIPS, trim, &[(trunk(0.655), 0.24, 0.195, 0.0), (trunk(0.685), 0.234, 0.19, 0.0)]);
    // the head, a hood of mail round it and a helmet with a brim
    b.lump(HEAD, skin, v(0.0, 1.6, 0.02), Vec3::Y * 0.13, 0.085, 0.1);
    b.lump(HEAD, steel, v(0.0, 1.55, -0.025), Vec3::Y * 0.15, 0.108, 0.1);
    b.tube(HEAD, HEAD, steel, &[
        (v(0.0, 1.63, 0.0), 0.165, 0.18, 0.0), (v(0.0, 1.645, 0.0), 0.165, 0.18, 0.0), (v(0.0, 1.66, 0.0), 0.115, 0.13, 0.0),
        (v(0.0, 1.72, 0.0), 0.1, 0.115, 0.0), (v(0.0, 1.77, 0.0), 0.06, 0.07, 0.0), (v(0.0, 1.8, 0.0), 0.01, 0.01, 0.0),
    ]);
    // the shield on the left forearm, facing out, and the spear upright in the right hand
    let shield = v(0.31, 1.0, 0.0);
    let face = |t: f32| shield + Vec3::X * t;
    b.tube(ARMS[0] + 1, 0, trim, &[(face(-0.012), 0.35, 0.35, 0.0), (face(0.012), 0.35, 0.35, 0.0)]);
    b.tube(ARMS[0] + 1, 0, cloth, &[(face(0.0), 0.325, 0.325, 0.0), (face(0.02), 0.32, 0.32, 0.0), (face(0.045), 0.18, 0.18, 0.0)]);
    b.lump(ARMS[0] + 1, steel, face(0.04), Vec3::X * 0.05, 0.075, 0.075);
    let shaft = |t: f32| joint(SPEAR) + Vec3::Y * t;
    b.tube(SPEAR, 0, [0.2, 0.12, 0.06], &[(shaft(-0.85), 0.015, 0.015, 0.0), (shaft(1.15), 0.015, 0.015, 0.0)]);
    b.tube(SPEAR, 0, steel, &[(shaft(1.1), 0.02, 0.02, 0.0), (shaft(1.2), 0.045, 0.012, 0.0), (shaft(1.42), 0.003, 0.003, 0.0)]);

    let bones = BONES.iter().enumerate().map(|(i, &(name, above, at))| Bone {
        name: name.into(),
        parent: (i > 0).then_some(above),
        rest: Vec3::from_array(at),
    });
    Skin::new(world, bones.collect(), Mesh::new(b.vertices, b.indices, None), b.pulls)
}

/// The turn that takes what lies along `was` with its side to `was_side` to lie along `now` with its
/// side to `now_side`.
fn turned(was: Vec3, was_side: Vec3, now: Vec3, now_side: Vec3) -> Mat3 {
    let frame = |along: Vec3, side: Vec3| {
        let y = along.normalize_or(Vec3::Y);
        let x = side.reject_from_normalized(y).try_normalize().unwrap_or_else(|| y.any_orthonormal_vector());
        Mat3::from_cols(x, y, x.cross(y))
    };
    frame(now, now_side) * frame(was, was_side).transpose()
}

/// Where the middle joint of a limb is that reaches from `from` to `to`, bent towards `hint`; and
/// where it ends, if that is nearer.
fn bent(from: Vec3, to: Vec3, upper: f32, lower: f32, hint: Vec3) -> (Vec3, Vec3) {
    let way = (to - from).normalize_or(-Vec3::Y);
    let far = from.distance(to).clamp((upper - lower).abs() + 0.01, upper + lower - 0.002);
    let along = (upper * upper - lower * lower + far * far) / (2.0 * far);
    let out = hint.reject_from_normalized(way).normalize_or(way.any_orthonormal_vector());
    (from + way * along + out * (upper * upper - along * along).max(0.0).sqrt(), from + way * far)
}

/// Where the feet are in one round of a walk, in metres along the way and up, `phase` 0 to 1: down
/// and going back as fast as the body goes forward, then swung through.
fn step(phase: f32, stride: f32, down: f32) -> (f32, f32) {
    if phase < down {
        return (stride * (0.5 * down - phase), 0.0);
    }
    let t = (phase - down) / (1.0 - down);
    let ease = t * t * (3.0 - 2.0 * t);
    (stride * down * (ease - 0.5), (PI * t).sin() * 0.13)
}

/// Metres that one round of the walk takes him.
fn stride(speed: f32) -> f32 {
    1.25 + ((speed - 2.2) / 2.0).clamp(0.0, 1.0) * 0.7
}

/// The rounds of the walk in a second at this pace. Slower than a stroll it is the steps that get
/// shorter, down to none.
pub fn rounds(speed: f32) -> f32 {
    speed.max(STROLL) / stride(speed)
}

/// Pose a soldier for how he moves, `round` of a walk along. `level` is his spear, 0 upright to 1
/// held forward.
pub fn pose(world: &mut World, skin: &Skin, name: &str, motion: &Motion, round: f32, level: f32) {
    let Motion { facing, speed, feet, .. } = *motion;
    let stands = Mat4::from_translation(feet) * Mat4::from_rotation_y(facing);
    let going = (speed / STROLL).min(1.0);
    let fast = ((speed - 2.2) / 2.0).clamp(0.0, 1.0);
    let (stride, down) = (stride(speed), 0.56 - fast * 0.14);
    let way = Mat4::from_rotation_y(-facing).transform_vector3(motion.velocity).normalize_or(Vec3::Z);

    let mut moves = [Mat4::IDENTITY; BONES.len()];
    // a bone turned so, with its joint where the bone above has it
    let hang = |moves: &mut [Mat4; BONES.len()], bone: usize, turn: Mat3, joint_at: Vec3| {
        moves[bone] = Mat4::from_translation(joint_at) * Mat4::from_mat3(turn) * Mat4::from_translation(-joint(bone));
    };
    // where each ankle is wanted, on the ground there or swung over it
    let ankles = [0, 1].map(|side| {
        let out = if side == 0 { 1.0 } else { -1.0 };
        let (along, up) = step((round + 0.5 * side as f32).fract(), stride, down);
        let mut to = joint(LEGS[side] + 2) + way * along * going + Vec3::Y * up * going + Vec3::Z * out * 0.05 * (1.0 - going);
        let under = stands.transform_point3(to);
        to.y += (world.height_at(under.x, under.z).unwrap_or(feet.y) - feet.y).clamp(-0.4, 0.4);
        (to, up)
    });
    // the hips go down until both legs reach
    let long = joint(LEGS[0]).y - joint(LEGS[0] + 2).y - 0.01;
    let reach = |(to, _): (Vec3, f32)| to.y + (long * long - (to.x.abs() - 0.1).hypot(to.z).min(long).powi(2)).sqrt() - joint(LEGS[0]).y;
    let drop = reach(ankles[0]).min(reach(ankles[1])).min(-0.01);
    let lean = 0.05 * going + 0.16 * fast;
    let sway = (round * TAU).sin() * 0.1 * going;
    hang(&mut moves, HIPS, Mat3::from_rotation_y(sway) * Mat3::from_rotation_x(lean * 0.5), joint(HIPS) + Vec3::Y * drop);
    let at = moves[HIPS].transform_point3(joint(CHEST));
    hang(&mut moves, CHEST, Mat3::from_rotation_y(-sway - 0.35 * level) * Mat3::from_rotation_x(lean), at);
    let at = moves[CHEST].transform_point3(joint(HEAD));
    hang(&mut moves, HEAD, Mat3::from_rotation_x(lean * 0.3), at);

    for side in 0..2 {
        let out = if side == 0 { 1.0 } else { -1.0 };
        let (upper, lower) = (LEGS[side], LEGS[side] + 1);
        let (to, up) = ankles[side];
        let from = moves[HIPS].transform_point3(joint(upper));
        let (knee, ankle) = bent(from, to, joint(upper).distance(joint(lower)), joint(lower).distance(joint(lower + 1)), Vec3::Z);
        hang(&mut moves, upper, turned(-Vec3::Y, Vec3::X, knee - from, Vec3::X), from);
        hang(&mut moves, lower, turned(-Vec3::Y, Vec3::X, ankle - knee, Vec3::X), knee);
        // the toes hang as the foot is swung
        hang(&mut moves, lower + 1, Mat3::from_rotation_x(up * going * 3.0), ankle);

        let (upper, fore) = (ARMS[side], ARMS[side] + 1);
        let swing = (round * TAU + PI * side as f32).sin() * 0.05 * going;
        // the shield goes from the side to the front, and the spear from upright to level
        let (hand, shown) = if side == 0 {
            (Vec3::new(0.3, 1.02, 0.2 + swing).lerp(Vec3::new(0.02, 1.16, 0.4), level), Vec3::new(1.0, 0.0, 0.35).lerp(Vec3::new(0.15, 0.0, 1.0), level))
        } else {
            (Vec3::new(-0.36, 1.06, 0.24 + swing).lerp(Vec3::new(-0.33, 1.05, 0.12), level), -Vec3::X)
        };
        let from = moves[CHEST].transform_point3(joint(upper));
        let hint = Vec3::new(0.5 * out, -1.0, -0.6);
        let (elbow, hand) = bent(from, hand, joint(upper).distance(joint(fore)), joint(fore).distance(HANDS[side]), hint);
        hang(&mut moves, upper, turned(joint(fore) - joint(upper), Vec3::X * out, elbow - from, shown), from);
        let turn = turned(HANDS[side] - joint(fore), Vec3::X * out, hand - elbow, shown);
        hang(&mut moves, fore, turn, elbow);
    }
    let grip = moves[ARMS[1] + 1].transform_point3(joint(SPEAR));
    let points = Vec3::new(0.0, 1.0, 0.08).lerp(Vec3::new(0.03, 0.06, 1.0), level);
    hang(&mut moves, SPEAR, turned(Vec3::Y, Vec3::X, points, Vec3::X), grip);
    world.place_walker_model(name, stands);
    skin.bend(world, name, &moves);
}
