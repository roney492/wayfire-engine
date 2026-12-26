//! The person you play: Farpost's hiker, moving as its recorded people do.
//! The model and the clips belong to Farpost and are read from its folder; without them the
//! player is the rogue of `rogue.rs`. The retargeting follows farpost/skin.gd. On top of the recording,
//! the legs are bent to put each boot on what is under it, and a jump has its own poses.

use std::error::Error;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};

use wayfire_engine::math::{Mat4, Quat, Vec3};
use wayfire_engine::{DT, Motion, Skin, World};

/// From the top of the head to the joint of the toes.
const HEIGHT: f32 = 1.78;
/// How far above the player's feet, and below them, a boot is put. Past this it is a wall or a drop.
const UP: f32 = 0.45;
const DOWN: f32 = 0.6;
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
    /// How far the hands are closed, 0..1.
    fist: f32,
}

impl Pose {
    fn read(row: &[f32]) -> Pose {
        let turn = |at: usize| Quat::from_xyzw(row[at], row[at + 1], row[at + 2], row[at + 3]).normalize();
        Pose {
            root: Vec3::from_slice(row),
            turns: [3, 7, 11, 39, 43].map(turn),
            limbs: std::array::from_fn(|i| Vec3::from_slice(&row[15 + 3 * i..]).normalize()),
            fist: 0.0,
        }
    }

    /// The one recorded was slighter than the hiker and put one foot in front of the other on the edges
    /// of the soles: on his legs the knees rubbed and the shins crossed. The legs swing fore and aft
    /// alone, each knee and foot under its own hip, and a foot only pitches.
    fn part_the_legs(&mut self) {
        for leg in &mut self.limbs[4..] {
            leg.x = 0.0;
            *leg = leg.normalize();
        }
        for foot in &mut self.turns[3..] {
            let toes = *foot * Vec3::NEG_Z;
            *foot = Quat::from_rotation_x(toes.y.atan2(-toes.z));
        }
    }

    /// Running, he held his open hands together before his chest. The elbows go out to the sides, the
    /// forearms drive ahead and not across, and the hands are half closed.
    fn drive_the_arms(&mut self) {
        for (arm, side) in self.limbs[..4].chunks_mut(2).zip([-1.0, 1.0]) {
            arm[0].x += side * 0.22;
            arm[1].x *= 0.45;
        }
        self.limbs[..4].iter_mut().for_each(|limb| *limb = limb.normalize());
        self.fist = 1.0;
    }

    /// `t` of the way from this pose to `other`.
    fn mix(&self, other: &Pose, t: f32) -> Pose {
        Pose {
            root: self.root.lerp(other.root, t),
            turns: std::array::from_fn(|i| self.turns[i].slerp(other.turns[i], t)),
            limbs: std::array::from_fn(|i| self.limbs[i].lerp(other.limbs[i], t).normalize_or_zero()),
            fist: self.fist + (other.fist - self.fist) * t,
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
        // nor how the one recorded happened to hold their head
        let level = frames.iter().fold(Quat::from_xyzw(0.0, 0.0, 0.0, 0.0), |sum, f| {
            let head = f.turns[2];
            sum + if sum.dot(head) < 0.0 { -head } else { head }
        });
        let level = level.normalize().inverse();
        for frame in &mut frames {
            frame.root -= mean;
            frame.turns[2] = level * frame.turns[2];
            frame.part_the_legs();
            if name == "run" {
                frame.drive_the_arms();
            }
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
    /// The same for a joint of a finger, and more as the hand closes.
    Curl(f32),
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
    /// How much of a stride shows in place of standing, and how much of the run in place of the walk.
    under_way: f32,
    running: f32,
    /// How far through the stride, 0..1.
    phase: f32,
    /// How far the legs are turned from the facing, eased.
    turned: f32,
    /// Thigh, shin and foot bones of the left leg and the right.
    legs: [[usize; 3]; 2],
    /// The boots' soles at rest. They go with the foot bones.
    soles: [Vec<Vec3>; 2],
    /// Under each boot: the ground's height above the player's feet, its rise ahead and to the right.
    ground: [Vec3; 2],
    /// The height of the player's feet at the last step.
    height: f32,
    /// Seconds off the ground, and whether that is long or fast enough to be a jump or a fall.
    airtime: f32,
    flying: bool,
    /// Metres a second upwards, as last seen while flying.
    climb: f32,
    /// How much of the jump pose shows, 0..1.
    air: f32,
    /// How hard the last landing was, 0..1, and the seconds since.
    impact: f32,
    since: f32,
}

/// Two bones hanging from `hip` and reaching for `to`: where the joint between them and the far end
/// come to be, the joint bent towards `pole`. Out of reach, the leg is straight towards it.
fn reach(hip: Vec3, to: Vec3, thigh: f32, shin: f32, pole: Vec3) -> (Vec3, Vec3) {
    let along = (to - hip).normalize_or(Vec3::NEG_Y);
    let far = hip.distance(to).clamp((thigh - shin).abs() + 0.01, thigh + shin - 0.001);
    let near = (thigh * thigh - shin * shin + far * far) / (2.0 * far);
    let aside = (pole - along * pole.dot(along)).normalize_or_zero();
    let knee = hip + along * near + aside * (thigh * thigh - near * near).max(0.0).sqrt();
    (knee, hip + along * far)
}

/// The ground under a boot whose ankle is at `at`: its height above `level`, and its rise ahead and
/// to the right, as rise over run. It is also looked for `ahead` metres in front, for a foot on its way.
fn under(world: &World, at: Vec3, facing: Quat, level: f32, ahead: f32) -> Vec3 {
    let (forward, right) = (facing * Vec3::NEG_Z, facing * Vec3::X);
    let look = |(f, r): (f32, f32)| {
        let p = at + forward * f + right * r;
        let y = world.floor_below(Vec3::new(p.x, level + UP + 0.15, p.z)).map_or(0.0, |y| y - level);
        if (-DOWN..=UP).contains(&y) { y } else { 0.0 }
    };
    // the middle, the toe, the heel and both edges
    let spots = [(0.0, 0.0), (0.15, 0.0), (-0.07, 0.0), (0.0, 0.07), (0.0, -0.07)];
    let found = spots.map(look);
    // a slope passes through the middle, 0.07 in from the back look; the edge of a step does not, and
    // the sole rests on top of it
    let slope = |front: f32, back: f32, run: f32| {
        let rise = (front - back) / run;
        let bend = found[0] - (back + rise * 0.07);
        if bend.abs() < 0.03 && rise.abs() < 1.2 { rise } else { 0.0 }
    };
    let (rise, tilt) = (slope(found[1], found[2], 0.22), slope(found[3], found[4], 0.14));
    let height = spots.iter().zip(found).map(|(&(f, r), y)| y - rise * f - tilt * r).fold(f32::MIN, f32::max);
    // what is ahead counts only as far as it stands above the slope here, as a step does
    Vec3::new(height.max(look((ahead, 0.0)) - rise * ahead), rise, tilt)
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
        let sized = Mat4::from_scale_rotation_translation(Vec3::splat(scale), turn, Vec3::Y * (-sole * scale));
        skin.transform(sized);
        skin.grow_hair(world);
        // the model's fingers are webbed to one another: hands with fingers of their own, as bare as his face
        let face = at(&skin, "Head")? + Vec3::new(0.0, 0.05, -0.09);
        skin.remake_hands(world, |p| p.distance(face) < 0.05);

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
                        drives[i] = Drive::Curl(way * more * bend);
                    }
                }
            }
        }
        // standing: the legs as modelled, the arms hanging with the elbows a little bent
        let mut stand = Pose { root: Vec3::ZERO, turns: [Quat::IDENTITY; 5], limbs: [Vec3::NEG_Y; 8], fist: 0.0 };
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
        let mut legs = [[0; 3]; 2];
        for (bones, side) in legs.iter_mut().zip(["Left", "Right"]) {
            for (bone, part) in bones.iter_mut().zip(["UpLeg", "Leg", "Foot"]) {
                *bone = find(&skin, &format!("{side}{part}"))?;
            }
        }
        let soles = [-1.0, 1.0].map(|side| {
            let vertices = world.mesh(skin.mesh).vertices.iter().map(|v| sized.transform_point3(Vec3::from_array(v.pos)));
            vertices.filter(|p| p.y < 0.06 && p.x * side > 0.0).collect()
        });
        let height = world.player_motion().map_or(0.0, |m| m.feet.y);
        Ok(Hiker {
            skin,
            drives,
            stand,
            walk,
            run,
            leg,
            middle,
            speed: 0.0,
            under_way: 0.0,
            running: 0.0,
            phase: 0.0,
            turned: 0.0,
            legs,
            soles,
            ground: [Vec3::ZERO; 2],
            height,
            airtime: 0.0,
            flying: false,
            climb: 0.0,
            air: 0.0,
            impact: 0.0,
            since: 9.0,
        })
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
                Drive::Curl(by) => above * Quat::from_rotation_z(by * (1.0 + 3.0 * pose.fist)),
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

    /// Notice leaving the ground and coming back to it, `climb` metres a second upwards.
    fn follow_jump(&mut self, grounded: bool, climb: f32) {
        self.airtime = if grounded { 0.0 } else { self.airtime + DT };
        // a jump counts at once; coming off a bump or running down a slope only if it lasts
        let flying = !grounded && (self.flying || self.airtime > 0.15 || climb > 2.0 || climb < -3.0);
        self.since += DT;
        if flying {
            self.climb = climb;
        } else if self.flying {
            self.impact = ((-self.climb - 1.5) / 4.0).clamp(0.0, 1.0);
            self.since = 0.0;
        }
        self.flying = flying;
        // (no faster than arms can go)
        self.air += ((flying as u8 as f32 - self.air) * 14.0).clamp(-8.0, 8.0) * DT;
    }

    /// Off the ground: legs pushing off on the way up, knees raised at the top, reaching on the way down.
    fn leap(&self) -> Pose {
        let up = ((self.climb - 1.0) / 3.0).clamp(0.0, 1.0);
        let down = ((-self.climb - 0.5) / 3.5).clamp(0.0, 1.0);
        let at = |pushing: f32, top: f32, landing: f32| pushing * up + top * (1.0 - up - down) + landing * down;
        // a running jump holds the stride open, the leg that was coming forward in front
        let lead = usize::from((self.phase + 0.25).fract() >= 0.5);
        let open = (self.speed / 3.0).min(1.0);
        let swing = Quat::from_rotation_x;
        let mut pose = self.stand;
        for side in 0..2 {
            let split = if side == lead { open } else { -open };
            let out = if side == 0 { -1.0 } else { 1.0 };
            // radians forward of hanging down
            let thigh = at(0.05, 0.9, 0.35) + 0.45 * split;
            let shin = at(-0.2, -0.75, -0.15) + 0.25 * split;
            pose.limbs[4 + 2 * side] = swing(thigh) * self.stand.limbs[4 + 2 * side];
            pose.limbs[5 + 2 * side] = swing(shin) * self.stand.limbs[5 + 2 * side];
            pose.turns[3 + side] = swing(at(-0.7, -0.4, 0.1));
            // arms thrown up, then held out for balance
            let (raise, elbow) = (at(1.9, 0.9, 0.4), at(0.5, 0.9, 0.6));
            let wide = Quat::from_rotation_z(out * at(0.2, 0.7, 0.7)) * Vec3::NEG_Y;
            pose.limbs[2 * side] = swing(raise) * wide;
            pose.limbs[2 * side + 1] = swing(raise + elbow) * wide;
        }
        pose
    }

    /// Put the boots on what is under them: the hips come down for the lower one and the legs bend
    /// to suit. `rose` is how far the player's feet went up this step, `give` how far a landing
    /// pushes the hips down.
    fn plant(&mut self, world: &World, m: &Motion, mut pose: Pose, run: f32, rose: f32, give: f32) -> Pose {
        let moves = self.moves(&pose);
        let joint = |i: usize| moves[i].transform_point3(self.skin.bones[i].rest);
        let facing = Quat::from_rotation_y(m.facing + PI);
        let planted = 1.0 - self.air;
        let low: [f32; 2] = std::array::from_fn(|side| {
            let carried = moves[self.legs[side][2]];
            self.soles[side].iter().map(|&p| carried.transform_point3(p).y).fold(f32::MAX, f32::min)
        });
        // a foot is always on the ground when walking; a run leaves it, but never goes under
        let lowest = low[0].min(low[1]);
        let lift = planted * if lowest < 0.0 { -lowest } else { -lowest * (1.0 - run) };

        // the ground moves no faster than this under a boot, so that nothing snaps at an edge
        let most = (1.5 + m.speed) * DT;
        for side in 0..2 {
            let ankle = joint(self.legs[side][2]);
            // a foot in its swing looks ahead, so that it is up before a step is there
            let ahead = 0.4 * ((low[side] + lift) / 0.05).clamp(0.0, 1.0) * m.speed.min(1.0);
            let found = if self.flying {
                Vec3::ZERO
            } else {
                under(world, m.feet + facing * ankle, facing, m.feet.y, ahead)
            };
            let g = &mut self.ground[side];
            // the ground stays where it is while the player steps up or down over it
            if m.grounded && self.since > 0.0 {
                g.x = (g.x - rose).clamp(-DOWN, DOWN);
            }
            g.x += (found.x - g.x).clamp(-most, most);
            g.y += (found.y - g.y) * (12.0 * DT);
            g.z += (found.z - g.z) * (12.0 * DT);
        }

        let body = lift + planted * self.ground[0].x.min(self.ground[1].x) - give;
        for (side, [thigh, shin, foot]) in self.legs.into_iter().enumerate() {
            let (hip, knee, ankle) = (joint(thigh), joint(shin), joint(foot));
            let g = self.ground[side];
            // which way the ground faces, in the model, which looks along -Z
            let up = Vec3::new(-g.z, 1.0, g.y).normalize();
            // the recording's ankle, as high above the ground here as it was above level ground
            let on_it = Vec3::new(ankle.x, g.x + (ankle.y + lift) / up.y, ankle.z);
            let to = (ankle + Vec3::Y * lift).lerp(on_it, planted);
            let from = hip + Vec3::Y * body;
            // the knee keeps the way it bends in the recording, and forwards when the leg is straight
            let pole = knee - (hip + ankle) * 0.5 + Vec3::NEG_Z * 0.05;
            let (bent, end) = reach(from, to, hip.distance(knee), knee.distance(ankle), pole);
            pose.limbs[4 + 2 * side] = (bent - from).normalize();
            pose.limbs[5 + 2 * side] = (end - bent).normalize();
            pose.turns[3 + side] = Quat::from_rotation_arc(Vec3::Y, Vec3::Y.lerp(up, planted).normalize()) * pose.turns[3 + side];
        }
        pose.root.y += body / self.leg;
        pose
    }

    fn animate(&mut self, world: &mut World) {
        let Some(mut m) = world.player_motion() else { return };
        // there is no swimming pose here, but who swims is not falling
        m.grounded |= world.swimming("player").is_some();
        self.speed += (m.speed - self.speed) * (10.0 * DT);
        // walking up to 2 m/s, running from 4
        let toward = |now: f32, to: f32| now + (to.clamp(0.0, 1.0) - now).clamp(-6.0 * DT, 6.0 * DT);
        self.under_way = toward(self.under_way, self.speed / 1.2);
        self.running = toward(self.running, (self.speed - 2.0) / 2.0);
        let run = self.running;
        let stride = |clip: &Clip| clip.speed * self.leg * clip.period;
        // the feet cover the ground they are on: no sliding, and no stepping in the air
        let (turned, back) = m.legs();
        self.turned += (turned - self.turned) * (10.0 * DT);
        if m.grounded {
            let metres = stride(&self.walk) + (stride(&self.run) - stride(&self.walk)) * run;
            let on = DT * m.speed / metres;
            self.phase = (self.phase + if back { -on } else { on }).rem_euclid(1.0);
        }
        let rose = m.feet.y - self.height;
        self.height = m.feet.y;
        self.follow_jump(m.grounded, rose / DT);
        let mut going = self.walk.at(self.phase).mix(&self.run.at(self.phase), run);
        // the legs go the way the body does, which is not always the way it faces
        let turn = Quat::from_rotation_y(self.turned);
        going.limbs[4..].iter_mut().for_each(|limb| *limb = turn * *limb);
        going.turns[3..].iter_mut().for_each(|foot| *foot = turn * *foot);
        let mut pose = self.stand.mix(&going, self.under_way).mix(&self.leap(), self.air);

        // the knees give after a landing: quickly down, more slowly up, deeper the harder it was
        let x = self.since / 0.1;
        let dip = self.impact * x * (1.0 - x).exp() * (1.0 - 0.6 * run);
        pose.turns[1] = Quat::from_rotation_x(-0.5 * dip) * pose.turns[1];
        for arm in &mut pose.limbs[..4] {
            *arm = Quat::from_rotation_x(0.6 * dip) * *arm;
        }

        let pose = self.plant(world, &m, pose, run, rose, 0.2 * dip);
        let moves = self.moves(&pose);
        self.skin.bend(world, "player", &moves);
        // poses face -Z, the engine's people +Z at a facing of zero
        let facing = Quat::from_rotation_y(m.facing + PI);
        world.place_player_model(Mat4::from_rotation_translation(facing, m.feet));
        // each boot as low as its sole goes, so that a step sounds as it comes down
        let soles = std::array::from_fn(|side| {
            let carried = moves[self.legs[side][2]];
            let low = self.soles[side].iter().map(|&p| carried.transform_point3(p).y).fold(f32::MAX, f32::min);
            let ankle = carried.transform_point3(self.skin.bones[self.legs[side][2]].rest);
            m.feet + facing * ankle.with_y(low)
        });
        world.place_feet("player", soles);
    }
}

/// Farpost's hiker for who has that game, where `FARPOST` says or else, from the source folder,
/// beside it: a download looks nowhere it is not told to. Anyone else gets the rogue in `assets`.
pub fn add(world: &mut World, assets: &Path, download: bool) {
    let farpost = std::env::var_os("FARPOST")
        .map(PathBuf::from)
        .or_else(|| (!download).then(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../farpost")));
    if let Some(farpost) = farpost.filter(|f| f.is_dir()) {
        match Hiker::load(world, &farpost) {
            Ok(mut hiker) => {
                world.set_player_model(hiker.skin.mesh);
                hiker.animate(world);
                world.on_step(move |world| hiker.animate(world));
                return;
            }
            Err(e) => eprintln!("no hiker: {e}"),
        }
    }
    if let Err(e) = crate::rogue::add(world, assets) {
        eprintln!("the player stays a capsule: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever is recorded, he runs like a man: feet and knees under his hips, soles flat to the
    /// ground, elbows out and forearms ahead.
    #[test]
    fn a_recording_whose_legs_cross_is_run_with_them_apart() {
        let foot = |side: f32| Quat::from_rotation_y(side * 0.2) * Quat::from_rotation_x(-0.5) * Quat::from_rotation_z(side * 0.45);
        let (level, tilted) = (Quat::IDENTITY.to_array(), Quat::from_rotation_z(0.2).to_array());
        let mut row = vec![0.0; 3];
        row.extend([level, level, tilted].concat());
        for side in [-1.0f32, 1.0] {
            row.extend([side * 0.05, -0.8, 0.6, side * -0.45, 0.0, -0.9]);
        }
        for side in [-1.0f32, 1.0] {
            row.extend([side * -0.2, -0.9, -0.4, side * -0.15, -0.9, 0.4]);
        }
        row.extend([foot(-1.0).to_array(), foot(1.0).to_array()].concat());
        let data = serde_json::json!({ "clips": { "run": { "frames": [row], "period": 0.7, "speed": 4.0 } } });
        let pose = Clip::read(&data, "run").unwrap().at(0.0);
        assert!(pose.limbs[4..].iter().all(|leg| leg.x == 0.0 && leg.y < -0.8), "{:?}", pose.limbs);
        for (foot, side) in pose.turns[3..].iter().zip([-1.0, 1.0]) {
            let (up, toes) = (*foot * Vec3::Y, *foot * Vec3::NEG_Z);
            assert!(up.x.abs() < 1e-5 && toes.y < -0.4, "{side}: sole up {up}, toes {toes}");
        }
        assert!(pose.limbs[0].x < -0.2 && pose.limbs[2].x > 0.2, "elbows out: {:?}", pose.limbs);
        assert!(pose.limbs[1].x < 0.25 && pose.limbs[3].x > -0.25, "forearms ahead: {:?}", pose.limbs);
        assert!((pose.turns[2] * Vec3::Y).x.abs() < 1e-5, "the head is level");
    }

    #[test]
    fn a_leg_reaches_its_target_and_keeps_its_bones() {
        let (hip, thigh, shin) = (Vec3::new(0.1, 0.9, 0.0), 0.45, 0.42);
        for to in [Vec3::new(0.1, 0.1, 0.0), Vec3::new(0.25, 0.4, -0.3), Vec3::new(0.0, 0.5, 0.25), Vec3::new(0.1, -1.0, -0.5)] {
            let (knee, ankle) = reach(hip, to, thigh, shin, Vec3::NEG_Z);
            assert!((hip.distance(knee) - thigh).abs() < 1e-5 && (knee.distance(ankle) - shin).abs() < 1e-5, "{to}");
            assert!((knee - hip.midpoint(ankle)).z < 0.0, "the knee bends forwards: {to}");
            if hip.distance(to) < thigh + shin - 0.001 {
                assert!(ankle.distance(to) < 1e-5, "{to} is within reach, not {ankle}");
            } else {
                assert!((ankle - hip).normalize().distance((to - hip).normalize()) < 1e-5, "straight towards {to}");
            }
        }
    }
}
