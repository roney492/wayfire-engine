//! How characters move from one frame to the next: a planted foot that slides over the ground, and a
//! bone that turns further in one frame than a body can.

use std::collections::HashMap;

use rapier3d::glamx::{Mat4, Quat, Vec3};

use super::{Warning, Watch, posed};
use crate::render::model_of;
use crate::world::stand::{LIFTED, STEP};
use crate::{DT, World};

/// A bone that turns more than this in a frame has snapped, in degrees. A punch or a sprint stays
/// under it.
const SNAP: f32 = 30.0;
/// A joint that goes further than this in a frame from where the bone above holds it has snapped
/// too, however little it turns, in metres.
const LEAP: f32 = 0.25;
/// A planted foot that goes more than this for each metre its body does is sliding.
const SLIDE: f32 = 0.5;
/// Judged over this much ground covered with a foot down, in metres.
const OVER: f32 = 1.5;
/// A foot is down while it rises and falls slower than this, in metres a second.
const STILL: f32 = 0.3;
/// An end whose rest lies this near the lowest end's, as a share of the model's height, is a foot.
const LOW: f32 = 0.15;

/// Where a foot stands: the middle of one that lies flat. A hoof is under a shin that leans as it
/// is walked over: where it stands is its end.
fn stands(a: Vec3, b: Vec3) -> Vec3 {
    let upright = (a.y - b.y).abs() > 0.7 * a.distance(b);
    if !upright { a.midpoint(b) } else if a.y < b.y { a } else { b }
}

/// What is remembered of one character from the frame before.
#[derive(Default)]
pub(super) struct Gait {
    turns: Vec<Quat>,
    /// Each joint: how far it is off the bone above, in the model, and where it is in the world.
    joints: Vec<(Vec3, Vec3)>,
    at: Vec3,
    /// The way its model is stood.
    stood: Quat,
    /// Its feet and where they were.
    feet: Vec<(usize, Vec3)>,
    slid: f32,
    went: f32,
}

impl Watch {
    pub(super) fn gait(&mut self, world: &World, quiet: bool, out: &mut Vec<Warning>) {
        if quiet {
            self.gaits.clear();
            return;
        }
        let mut now = HashMap::new();
        for body in posed(world) {
            // one at the wheel is carried: their legs are meant to be still
            // (and one far off, who may be posed at only some of the steps, is let be)
            let far = world.far_off(model_of(world, body.thing).w_axis.truncate());
            if far || world.riding(body.name).is_some() || world.allowed("gait", body.name) {
                self.gaits.remove(body.name);
                continue;
            }
            let thing = &world.things[body.thing];
            // every bone, and not only those with a part of their own: a finger snaps as an arm does
            let turns: Vec<Quat> = thing.bones.iter().map(|m| m.to_scale_rotation_translation().1).collect();
            let model = model_of(world, body.thing);
            let (size, stood, at) = model.to_scale_rotation_translation();
            let skeleton = &world.meshes.head(thing.mesh).skeleton;
            let joint = |(m, &(above, rest)): (&Mat4, &(Option<usize>, Vec3))| {
                let here = m.transform_point3(rest);
                let held = above.and_then(|p| thing.bones.get(p)).map_or(rest, |p| p.transform_point3(rest));
                ((here - held) * size, model.transform_point3(here))
            };
            let joints: Vec<(Vec3, Vec3)> = thing.bones.iter().zip(skeleton).map(joint).collect();
            let pulled = &world.meshes.head(thing.mesh).pulled;
            let pulls = |bone: usize| pulled.iter().any(|v| v.bones.iter().zip(v.weights).any(|(&b, w)| b as usize == bone && w > 0.0));
            // a bone with no part goes by the name of the nearest above that has one
            let named = |mut bone: usize| loop {
                if let Some(part) = body.parts.iter().find(|p| p.bone == bone) {
                    break part.name.clone();
                }
                match skeleton.get(bone).and_then(|b| b.0) {
                    Some(above) => bone = above,
                    None => break format!("bone{bone}"),
                }
            };
            let was = self.gaits.remove(body.name).filter(|g| g.turns.len() == turns.len() && g.at.distance(at) < 0.4);
            let fresh = was.is_none();
            let mut gait = was.unwrap_or_default();
            if !fresh {
                for (bone, (a, b)) in gait.turns.iter().zip(&turns).enumerate() {
                    // in the model and in the world: one lain down the other way round in the same
                    // place has not moved, and nor has one put to face another way
                    let seen = (gait.stood * *a).angle_between(stood * *b);
                    let turned = a.angle_between(*b).min(seen).to_degrees();
                    // a joint that turns no further than it may and is all at once somewhere else
                    let leapt = gait.joints.get(bone).zip(joints.get(bone)).map_or(0.0, |(a, b)| a.0.distance(b.0).min(a.1.distance(b.1)));
                    // what pulls no skin is not seen, however it goes: a handle the rig is moved by
                    if (turned <= SNAP && leapt <= LEAP) || !pulls(bone) {
                        continue;
                    }
                    let part = named(bone);
                    if turned > SNAP {
                        let worst = self.worst.entry(("snap", format!("{}.{part}", body.name))).or_default();
                        *worst = worst.max(turned);
                        if self.told.insert(("snap", body.name.into(), part.clone())) {
                            out.push(("snap", format!("a={}.{part} degrees={turned:.0} at={:.1},{:.1},{:.1}", body.name, at.x, at.y, at.z)));
                        }
                    }
                    if leapt > LEAP && self.told.insert(("leap", body.name.into(), part.clone())) {
                        out.push(("snap", format!("a={}.{part} metres={leapt:.2} at={:.1},{:.1},{:.1}", body.name, at.x, at.y, at.z)));
                    }
                }
            }
            // of the parts nothing hangs from, the ones that reach lowest in the model as it was made
            let ends: Vec<usize> =
                (0..body.parts.len()).filter(|&i| !body.parts.iter().any(|other| other.joined == Some(i))).collect();
            let low = |i: usize| body.parts[i].a.y.min(body.parts[i].b.y);
            let bottom = ends.iter().map(|&i| low(i)).fold(f32::MAX, f32::min);
            let top = body.parts.iter().map(|p| p.a.y.max(p.b.y)).fold(f32::MIN, f32::max);
            let feet: Vec<(usize, Vec3)> = ends
                .iter()
                .filter(|&&i| low(i) < bottom + LOW * (top - bottom))
                .filter_map(|&i| body.at[i].map(|(a, b, _)| (i, stands(a, b))))
                .collect();
            // how far over the ground a foot that is down has gone: in a run all are in the air for a time,
            // and one hangs still there as it swings. Down is as high as it is made to stand, over the floor
            // the body is on or a step under the foot
            let slips = |&(i, here): &(usize, Vec3)| {
                let there = gait.feet.iter().find(|f| f.0 == i)?.1;
                let made = stands(model.transform_point3(body.parts[i].a), model.transform_point3(body.parts[i].b)).y - at.y;
                let floor = world.floor_below(here + Vec3::Y * STEP).map_or(at.y, |y| y.max(at.y));
                let down = (here.y - there.y).abs() < STILL * DT && here.y - floor < made + LIFTED;
                down.then(|| Vec3::new(here.x - there.x, 0.0, here.z - there.z).length())
            };
            // one that swings low is no slide while another stands: of those that are down, the stillest
            if let Some(slid) = feet.iter().filter_map(slips).min_by(f32::total_cmp)
                && !fresh
                // (one off their feet slides, and is meant to)
                && world.tumbling(body.name).is_none()
                // (nor has one who is carried a foot on anything)
                && world.floor_below(at + Vec3::Y * STEP).is_none_or(|y| at.y - y < STEP)
            {
                let went = Vec3::new(at.x - gait.at.x, 0.0, at.z - gait.at.z).length();
                // only what goes somewhere: a shifting of the weight is no walk
                // and no climber, whose lowest foot may be the one that reaches
                if went > 0.2 * DT && world.climbing(body.name).is_none() {
                    gait.went += went;
                    gait.slid += slid;
                }
            }
            if gait.went >= OVER {
                let slide = gait.slid / gait.went;
                if slide > SLIDE {
                    let worst = self.worst.entry(("slide", body.name.into())).or_default();
                    *worst = worst.max(slide);
                    if self.told.insert(("slide", body.name.into(), String::new())) {
                        out.push(("slide", format!("a={} per_metre={slide:.2} at={:.1},{:.1},{:.1}", body.name, at.x, at.y, at.z)));
                    }
                }
                (gait.went, gait.slid) = (0.0, 0.0);
            }
            (gait.turns, gait.joints, gait.at, gait.stood, gait.feet) = (turns, joints, at, stood, feet);
            now.insert(body.name.to_string(), gait);
        }
        self.gaits = now;
    }
}
