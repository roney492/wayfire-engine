//! The person you play: Farpost's hiker, moving as its recorded people do.
//! The model and the clips belong to Farpost and are read from its folder; without them the
//! player stays a capsule. The retargeting follows farpost/skin.gd.

use std::error::Error;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};

use wayfire_engine::math::{Mat4, Quat, Vec3};
use wayfire_engine::{DT, Skin, World};

/// From the top of the head to the joint of the toes.
const HEIGHT: f32 = 1.78;
const KEYS: &str = "root:3 hips:4 chest:4 head:4 upper_l:3 fore_l:3 upper_r:3 fore_r:3 \
                    thigh_l:3 shin_l:3 thigh_r:3 shin_r:3 foot_l:4 foot_r:4";
/// Bones that aim where a recorded limb points, in the clips' order, and the joint each points to.
const LIMBS: [[&str; 2]; 8] = [
    ["LeftArm", "LeftForeArm"],
    ["LeftForeArm", "LeftHand"],
    ["RightArm", "RightForeArm"],
    ["RightForeArm", "RightHand"],
    ["LeftUpLeg", "LeftLeg"],
    ["LeftLeg", "LeftFoot"],
    ["RightUpLeg", "RightLeg"],
    ["RightLeg", "RightFoot"],
];

/// One moment of a person facing -Z with +X to the right. Turns are away from standing.
#[derive(Clone, Copy)]
struct Pose {
    /// Where the hips are, in leg lengths.
    root: Vec3,
    /// Hips, chest, head, left foot, right foot.
    turns: [Quat; 5],
    /// The way each of `LIMBS` points.
    limbs: [Vec3; 8],
}

impl Pose {
    fn read(row: &[f32]) -> Pose {
        let turn = |at: usize| Quat::from_xyzw(row[at], row[at + 1], row[at + 2], row[at + 3]).normalize();
        Pose {
            root: Vec3::from_slice(row),
            turns: [3, 7, 11, 39, 43].map(turn),
            limbs: std::array::from_fn(|i| Vec3::from_slice(&row[15 + 3 * i..]).normalize()),
        }
    }

    /// `t` of the way from this pose to `other`.
    fn mix(&self, other: &Pose, t: f32) -> Pose {
        Pose {
            root: self.root.lerp(other.root, t),
            turns: std::array::from_fn(|i| self.turns[i].slerp(other.turns[i], t)),
            limbs: std::array::from_fn(|i| self.limbs[i].lerp(other.limbs[i], t).normalize_or_zero()),
        }
    }
}

/// One stride, starting as the left foot lands.
struct Clip {
    frames: Vec<Pose>,
    /// Seconds a stride takes.
    period: f32,
    /// Leg lengths a second.
    speed: f32,
}

impl Clip {
    fn read(data: &serde_json::Value, name: &str) -> Result<Clip, Box<dyn Error>> {
        let clip = &data["clips"][name];
        let number = |key: &str| clip[key].as_f64().ok_or(format!("clip {name} has no {key}"));
        let rows: Vec<Vec<f32>> = serde_json::from_value(clip["frames"].clone())?;
        if rows.is_empty() || rows.iter().any(|row| row.len() != 47) {
            return Err(format!("clip {name} has no frames of 47 numbers").into());
        }
        let mut frames: Vec<Pose> = rows.iter().map(|row| Pose::read(row)).collect();
        // only how the hips move about their average matters
        let mean = frames.iter().map(|f| f.root).sum::<Vec3>() / frames.len() as f32;
        for frame in &mut frames {
            frame.root -= mean;
        }
        Ok(Clip { frames, period: number("period")? as f32, speed: number("speed")? as f32 })
    }

    /// The pose `phase` of the way through the stride, 0..1.
    fn at(&self, phase: f32) -> Pose {
        let at = phase * self.frames.len() as f32;
        let i = at as usize % self.frames.len();
        self.frames[i].mix(&self.frames[(i + 1) % self.frames.len()], at.fract())
    }
}

/// What turns a bone.
#[derive(Clone, Copy)]
enum Drive {
    /// Goes with its parent.
    Along,
    /// One of the pose's turns.
    Turn(usize),
    /// This share of the way from hips to chest.
    Spine(f32),
    Neck,
    /// Always bent this much from its parent: downwards on the left side when positive.
    Bent(f32),
    /// One of `LIMBS`, and the way it points at rest.
    Limb(usize, Vec3),
}

struct Hiker {
    skin: Skin,
    drives: Vec<Drive>,
    stand: Pose,
    walk: Clip,
    run: Clip,
    /// Thigh and shin, in metres.
    leg: f32,
    /// Between the hip joints at rest.
    middle: Vec3,
    /// Metres a second, eased so that poses do not snap.
    speed: f32,
    /// How far through the stride, 0..1.
    phase: f32,
}

impl Hiker {
    fn load(world: &mut World, farpost: &Path) -> Result<Hiker, Box<dyn Error>> {
        let path = farpost.join("assets/mocap/clips.json");
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let data: serde_json::Value = serde_json::from_str(&text)?;
        let keys: Vec<&str> = data["keys"].as_array().into_iter().flatten().filter_map(|k| k.as_str()).collect();
        if keys.join(" ") != KEYS {
            return Err(format!("{}: the frames are laid out differently", path.display()).into());
        }
        let (walk, run) = (Clip::read(&data, "walk")?, Clip::read(&data, "run")?);

        let mut skin = Skin::load(world, &farpost.join("models/people/hiker.glb"))?;
        for bone in &mut skin.bones {
            // "mixamorig:Hips" -> "Hips"
            bone.name = bone.name.trim_start_matches("mixamorig").trim_start_matches([':', '_']).into();
        }
        let find = |skin: &Skin, name: &str| {
            skin.bones.iter().position(|b| b.name == name).ok_or(format!("the model has no bone {name}"))
        };
        let at = |skin: &Skin, name: &str| find(skin, name).map(|i| skin.bones[i].rest);

        // turn the right hand side to +X, make it HEIGHT tall and stand it on its soles
        let across = at(&skin, "RightUpLeg")? - at(&skin, "LeftUpLeg")?;
        let scale = HEIGHT / (at(&skin, "HeadTop_End")?.y - at(&skin, "LeftToe_End")?.y);
        let sole = world.mesh(skin.mesh).vertices.iter().map(|v| v.pos[1]).fold(f32::MAX, f32::min);
        let turn = Quat::from_rotation_y(across.z.atan2(across.x));
        skin.transform(Mat4::from_scale_rotation_translation(Vec3::splat(scale), turn, Vec3::Y * (-sole * scale)));

        let mut drives = vec![Drive::Along; skin.bones.len()];
        for (name, drive) in [
            ("Hips", Drive::Turn(0)),
            ("Spine", Drive::Spine(0.34)),
            ("Spine1", Drive::Spine(0.67)),
            ("Spine2", Drive::Spine(1.0)),
            ("Neck", Drive::Neck),
            ("Head", Drive::Turn(2)),
            // collar bones dropped, so the shoulders are not square
            ("LeftShoulder", Drive::Bent(0.2)),
            ("RightShoulder", Drive::Bent(-0.2)),
            ("LeftFoot", Drive::Turn(3)),
            ("RightFoot", Drive::Turn(4)),
        ] {
            drives[find(&skin, name)?] = drive;
        }
        // a resting hand is a little curled, the little finger most
        for (side, way) in [("Left", 1.0), ("Right", -1.0)] {
            for (finger, more) in [("Index", 0.8), ("Middle", 1.0), ("Ring", 1.12), ("Pinky", 1.25)] {
                for (joint, bend) in [(1, 0.16), (2, 0.27), (3, 0.2)] {
                    if let Ok(i) = find(&skin, &format!("{side}Hand{finger}{joint}")) {
                        drives[i] = Drive::Bent(way * more * bend);
                    }
                }
            }
        }
        // standing: the legs as modelled, the arms hanging with the elbows a little bent
        let mut stand = Pose { root: Vec3::ZERO, turns: [Quat::IDENTITY; 5], limbs: [Vec3::NEG_Y; 8] };
        for (i, [bone, next]) in LIMBS.into_iter().enumerate() {
            let along = (at(&skin, next)? - at(&skin, bone)?).normalize();
            drives[find(&skin, bone)?] = Drive::Limb(i, along);
            stand.limbs[i] = along;
        }
        for (i, side) in [(0, -1.0), (2, 1.0)] {
            stand.limbs[i] = Vec3::new(side * 0.03, -1.0, 0.0).normalize();
            stand.limbs[i + 1] = Vec3::new(side * 0.02, -1.0, -0.22).normalize();
        }

        let (hip, knee, ankle) = (at(&skin, "LeftUpLeg")?, at(&skin, "LeftLeg")?, at(&skin, "LeftFoot")?);
        let leg = hip.distance(knee) + knee.distance(ankle);
        let middle = (hip + at(&skin, "RightUpLeg")?) * 0.5;
        Ok(Hiker { skin, drives, stand, walk, run, leg, middle, speed: 0.0, phase: 0.0 })
    }

    /// Where `pose` takes each bone's flesh from rest.
    fn moves(&self, pose: &Pose) -> Vec<Mat4> {
        let [hips, chest, head, ..] = pose.turns;
        let bones = &self.skin.bones;
        let mut turns: Vec<Quat> = Vec::with_capacity(bones.len());
        let mut joints: Vec<Vec3> = Vec::with_capacity(bones.len());
        let mut moves = Vec::with_capacity(bones.len());
        for (bone, drive) in bones.iter().zip(&self.drives) {
            let (above, joint) = match bone.parent {
                Some(p) => (turns[p], joints[p] + turns[p] * (bone.rest - bones[p].rest)),
                // the recording places the middle between the hip joints
                None => (Quat::IDENTITY, self.middle + pose.root * self.leg + hips * (bone.rest - self.middle)),
            };
            let turn = match *drive {
                Drive::Along => above,
                Drive::Turn(i) => pose.turns[i],
                Drive::Spine(share) => hips.slerp(chest, share),
                Drive::Neck => chest.slerp(head, 0.5),
                Drive::Bent(by) => above * Quat::from_rotation_z(by),
                Drive::Limb(i, along) => {
                    // the clothes are thicker than a capture suit: hold the upper arms a little out
                    let out = match i {
                        0 => Quat::from_rotation_z(-0.09),
                        2 => Quat::from_rotation_z(0.09),
                        _ => Quat::IDENTITY,
                    };
                    Quat::from_rotation_arc(above * along, out * pose.limbs[i]) * above
                }
            };
            turns.push(turn);
            joints.push(joint);
            moves.push(Mat4::from_rotation_translation(turn, joint - turn * bone.rest));
        }
        moves
    }

    fn animate(&mut self, world: &mut World) {
        let Some(m) = world.player_motion() else { return };
        self.speed += (m.speed - self.speed) * (10.0 * DT);
        // walking up to 2 m/s, running from 4
        let run = ((self.speed - 2.0) / 2.0).clamp(0.0, 1.0);
        let stride = |clip: &Clip| clip.speed * self.leg * clip.period;
        // the feet cover the ground they are on: no sliding, and no stepping in the air
        if m.grounded {
            let metres = stride(&self.walk) + (stride(&self.run) - stride(&self.walk)) * run;
            self.phase = (self.phase + DT * m.speed / metres).fract();
        }
        let going = self.walk.at(self.phase).mix(&self.run.at(self.phase), run);
        let pose = self.stand.mix(&going, (self.speed / 1.2).clamp(0.0, 1.0));
        self.skin.pose(world, &self.moves(&pose));

        // a foot is always on the ground when walking; a run leaves it, but never goes under
        let low = world.mesh(self.skin.mesh).vertices.iter().map(|v| v.pos[1]).fold(f32::MAX, f32::min);
        let lift = if low < 0.0 { -low } else { -low * (1.0 - run) };
        // poses face -Z, the engine's people +Z at a facing of zero
        let facing = Quat::from_rotation_y(m.facing + PI);
        world.place_player_model(Mat4::from_rotation_translation(facing, m.feet + Vec3::Y * lift));
    }
}

pub fn add(world: &mut World) {
    let farpost = std::env::var_os("FARPOST")
        .map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../farpost"), PathBuf::from);
    match Hiker::load(world, &farpost) {
        Ok(mut hiker) => {
            world.set_player_model(hiker.skin.mesh);
            hiker.animate(world);
            world.on_step(move |world| hiker.animate(world));
        }
        Err(e) => eprintln!("no hiker, the player stays a capsule: {e}"),
    }
}
