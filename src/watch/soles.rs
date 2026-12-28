//! A character on its feet whose soles go through what it stands on, as that is drawn.

use rapier3d::glamx::Vec3;
use rapier3d::parry::query::{Ray, RayCast};
use rapier3d::prelude::Pose;

use super::{Drawn, POSED_EVERY, Warning, Watch, posed};
use crate::World;
use crate::body::bent;
use crate::render::model_of;
use crate::world::stand::{LOW_STEP, STEP};

/// A sole further than this under what it stands on is told, in metres.
const THROUGH: f32 = 0.02;
/// The lowest this share of the model's height, from its lowest point up, is its soles.
const SOLE: f32 = 0.02;
/// An end that reaches this near the lowest, as a share of that height, is a foot.
const LOW: f32 = 0.15;
/// With the top of its leg lower over the foot than the first share of what it is as made, a character
/// lies; higher than the second it stands, and may be on a step.
const LIES: f32 = 0.5;
const STANDS: f32 = 0.75;
/// A drawn thing at least this far across is a floor; its top no more than so far over the sole.
const ACROSS: f32 = 0.4;
const OVER: f32 = 0.12;

impl Watch {
    pub(super) fn soles(&mut self, world: &World, out: &mut Vec<Warning>) {
        let floors: Vec<Drawn> = if world.frame % POSED_EVERY == 0 { self.drawn_things(world) } else { Vec::new() };
        for body in posed(world) {
            let name = body.name;
            let off_them = world.climbing(name).is_some() || world.swimming(name).is_some() || world.vault(name).is_some();
            let far = world.far_off(model_of(world, body.thing).w_axis.truncate());
            if off_them || far || world.on_ladder(name).is_some() || world.riding(name).is_some() || world.allowed("sunk", name) {
                continue;
            }
            let thing = &world.things[body.thing];
            let mesh = &world.meshes[thing.mesh];
            let model = model_of(world, body.thing);
            let at = model.w_axis.truncate();
            let made = |v: u32| mesh.vertices[v as usize].pos[1];
            let bottom = body.parts.iter().map(|p| p.a.y.min(p.b.y)).fold(f32::MAX, f32::min);
            let high = body.parts.iter().map(|p| p.a.y.max(p.b.y)).fold(f32::MIN, f32::max) - bottom;
            let mut base = None;
            for (i, foot) in body.parts.iter().enumerate() {
                let ends = !body.parts.iter().any(|other| other.joined == Some(i));
                let Some(leg) = foot.joined.and_then(|shin| body.parts[shin].joined) else { continue };
                let (Some((hip, ..)), true) = (body.at[leg], ends && foot.a.y.min(foot.b.y) < bottom + LOW * high) else { continue };
                let low = foot.vertices.iter().map(|&v| made(v)).fold(f32::MAX, f32::min);
                let sole = foot.vertices.iter().copied().filter(|&v| made(v) < low + SOLE * high);
                let mut points = bent(mesh, sole, model, &thing.bones);
                points.sort_by(|a, b| a.y.total_cmp(&b.y));
                let Some(lowest) = points.first() else { continue };
                let size = thing.bones.get(foot.bone).map_or(1.0, |m| (model * *m).y_axis.truncate().length());
                let up = (hip.y - lowest.y) / ((body.parts[leg].a.y - low) * size).max(0.01);
                if up < LIES {
                    continue;
                }
                let step = if up > STANDS { STEP } else { LOW_STEP };
                let base = *base.get_or_insert_with(|| world.stood_on(at));
                let stride = points.len().div_ceil(24).max(1);
                let places: Vec<Vec3> = points.into_iter().step_by(stride).collect();
                let reach = places.iter().map(|p| (p.x - at.x).hypot(p.z - at.z)).fold(0.1, f32::max);
                let solid = world.floors_near(at, reach, base);
                let under = |&p: &Vec3| {
                    let beside = [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z].map(|way| p + way * THROUGH);
                    // the side of a step that touches a boot is not over it
                    let floor = beside.map(|q| if solid.is_empty() { f32::MIN } else { world.underfoot(q, at, step, &solid) });
                    world.underfoot(p, at, step, &[]).max(floor.into_iter().fold(f32::MAX, f32::min)) - p.y
                };
                let mut deep = places.iter().map(under).fold(0.0, f32::max);
                let mut on = None;
                for floor in &floors {
                    let (from, to) = floor.takes_up;
                    let size = to - from;
                    let near = places.iter().any(|p| p.cmpgt(from - OVER).all() && p.cmplt(to + OVER).all());
                    if !near || !floor.stays || size.x.min(size.z) < ACROSS || world.allowed("through", floor.name) || world.allowed("sunk", floor.name) {
                        continue;
                    }
                    let into = floor.model.inverse();
                    let Some(triangles) = self.solids.triangles(world, floor.mesh) else { continue };
                    let under = |p: &Vec3| {
                        let ray = Ray::new(into.transform_point3(*p + Vec3::Y * OVER), into.transform_vector3(Vec3::NEG_Y));
                        let hit = triangles.cast_ray_and_get_normal(&Pose::IDENTITY, &ray, OVER, false);
                        // up through the bottom of it is into its side
                        let hit = hit.filter(|hit| !triangles.is_backface(hit.feature));
                        let faces = hit.map(|hit| (into.transpose().transform_vector3(hit.normal).normalize_or_zero().y, hit.time_of_impact));
                        faces.filter(|&(up, _)| up > 0.7).map_or(0.0, |(_, far)| OVER - far)
                    };
                    let far = places.iter().map(under).fold(0.0, f32::max);
                    if far > deep {
                        (deep, on) = (far, Some(floor.name));
                    }
                }
                if deep <= THROUGH {
                    continue;
                }
                let part = format!("{name}.{}", foot.name);
                let worst = self.worst.entry(("sunk", part.clone())).or_default();
                *worst = worst.max(deep);
                if self.told.insert(("sunk", part.clone(), String::new())) {
                    // (they are in order, the lowest first)
                    let p = places[0];
                    let on = on.or(world.name_below(Vec3::new(p.x, at.y + 0.3, p.z))).unwrap_or("nothing");
                    out.push(("sunk", format!("a={part} depth={deep:.2} on={on} at={:.1},{:.1},{:.1}", p.x, p.y, p.z)));
                }
            }
        }
    }
}
