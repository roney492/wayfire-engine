//! What blows do to a car. It is dented where it is struck, its glass crazes and a lamp breaks, the
//! motor loses power and smokes, and in the end it stops. `repair_car` puts it right.

use rapier3d::parry::query::RayCast;
use rapier3d::parry::shape::Cylinder;

use super::*;
use crate::{Matter, Struck};

/// A change of speed in one step, m/s, that does no harm, and the health each m/s above it takes.
const SOFT: f32 = 2.5;
const HARM: f32 = 0.045;
/// The most a blow pushes the skin in, metres, and how far round the place it does.
const DEEP: f32 = 0.3;
const ROUND: f32 = 0.85;
/// The most puffs of smoke in the air at once, from all cars.
const PUFFS: usize = 90;
const BATCH: &str = "car_smoke";

/// Smoke: where it is, how old, and a number of its own, 0 to 1.
pub(crate) struct Puff {
    at: Vec3,
    age: f32,
    own: f32,
}

/// 0 to 1, the same for the same place, so that a dent looks crumpled and not moulded.
fn rough(p: Vec3) -> f32 {
    ((p.x * 127.1 + p.y * 311.7 + p.z * 74.7).sin() * 43758.547).fract().abs()
}

impl World {
    /// Hurt a car at a place in the world, as a blow of this many m/s would: for what the engine
    /// does not see strike it, as a falling tree or a hammer. False for no such car.
    pub fn damage_car(&mut self, name: &str, at: Vec3, speed: f32) -> bool {
        let Some(i) = self.car_index(name) else { return false };
        let local = self.physics.bodies[self.cars.list[i].body].position().inverse_transform_point(at);
        self.hurt(i, local, (speed - SOFT).max(0.0) * HARM);
        true
    }

    /// Make a car as it was when new, and stand it on its wheels if it lies on its side or roof, facing
    /// much as it did. False for no such car.
    pub fn repair_car(&mut self, name: &str) -> bool {
        let Some(i) = self.car_index(name) else { return false };
        self.cars.list[i].health = 1.0;
        self.set_upright(name);
        if self.flat_tyres(name) != [false; 4] {
            self.set_flat_tyres(name, [false; 4]);
        }
        for (mesh, vertices) in std::mem::take(&mut self.cars.list[i].unhurt) {
            self.set_vertices(mesh, vertices);
        }
        true
    }

    /// The wheel a line meets before `far`: whose it is, how far along and the way its face lies.
    pub(crate) fn meets_wheel(&self, ray: &Ray, mut far: f32) -> Option<(String, f32, Vec3)> {
        let mut met = None;
        for car in &self.cars.list {
            let body = self.physics.bodies[car.body].position();
            // (a bike's four are two that are seen)
            let (each, thick) = if car.form.two { (2, 0.06) } else { (1, 0.16) };
            for wheel in car.control.wheels().iter().step_by(each) {
                let at = wheel.chassis_connection_point_cs - Vec3::Y * wheel.raycast_info().suspension_length;
                let at = if car.form.two { at.with_x(0.0) } else { at };
                // a short cylinder lying across the car
                let lying = *body * car.tilt() * Pose::from_parts(at, Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
                if let Some(hit) = Cylinder::new(thick, wheel.radius).cast_ray_and_get_normal(&lying, ray, far, true) {
                    far = hit.time_of_impact;
                    met = Some((car.name.clone(), far, hit.normal));
                }
            }
        }
        met
    }

    /// What a shot that struck a car met of its glass instead, the pane's own name for the car's.
    pub(crate) fn car_glass(&self, hit: &Struck) -> Option<Struck> {
        let car = self.cars.list.iter().find(|c| c.name == hit.name && hit.part.is_empty())?;
        let glass = self.things.iter().enumerate().filter(|(_, t)| t.body == car.body && t.look == Look::Glass);
        let met = glass.filter_map(|(i, t)| Some((&t.name, self.drawn_meets(t.mesh, crate::render::model_of(self, i), hit)?)));
        let (name, (at, normal)) = met.min_by(|a, b| (a.1.0 - hit.at).dot(hit.way).total_cmp(&(b.1.0 - hit.at).dot(hit.way)))?;
        Some(Struck { name: name.clone(), at, normal, matter: Matter::Glass, ..hit.clone() })
    }

    /// Let down the tyre at a point of the car `name`, as one shot through: that corner sits low and
    /// grips badly until `repair_car`. Gives which it was, 0 to 3 with the front two first, if there
    /// is a wheel there.
    pub fn flat_tyre(&mut self, name: &str, at: Vec3) -> Option<usize> {
        let car = &self.cars.list[self.car_index(name)?];
        let local = self.physics.bodies[car.body].position().inverse_transform_point(at);
        let off = |wheel: &rapier3d::control::Wheel| (wheel.chassis_connection_point_cs - Vec3::Y * wheel.raycast_info().suspension_length).distance(local);
        let (w, _) = car.control.wheels().iter().map(off).enumerate().filter(|&(_, d)| d < 0.6).min_by(|a, b| a.1.total_cmp(&b.1))?;
        let two = car.form.two;
        let mut flat = self.flat_tyres(name);
        flat[w] = true;
        flat[w ^ 1] |= two;
        self.set_flat_tyres(name, flat);
        Some(w)
    }

    /// Which tyres of the car `name` are flat, the front two first.
    pub fn flat_tyres(&self, name: &str) -> [bool; 4] {
        let mut flat = [false; 4];
        if let Some(i) = self.car_index(name) {
            let car = &self.cars.list[i];
            for (flat, wheel) in flat.iter_mut().zip(car.control.wheels()) {
                *flat = wheel.radius < car.form.wheel;
            }
        }
        flat
    }

    /// The same put back, as from a saved game.
    pub fn set_flat_tyres(&mut self, name: &str, flat: [bool; 4]) {
        let Some(i) = self.car_index(name) else { return };
        let car = &mut self.cars.list[i];
        for (wheel, flat) in car.control.wheels_mut().iter_mut().zip(flat) {
            wheel.radius = car.form.wheel * if flat { 0.81 } else { 1.0 };
        }
        // one left standing is frozen where it was: let it down
        self.unpark(i);
    }

    /// After the physics step: harm from what has just struck car `i`.
    pub(super) fn car_harm(&mut self, i: usize) {
        let car = &self.cars.list[i];
        if car.blow > SOFT {
            let at = self.struck_where(i);
            self.hurt(i, at, (car.blow - SOFT) * HARM);
        }
        // somebody run down leaves a mark on the bonnet, and no great harm
        let car = &self.cars.list[i];
        let pose = *self.physics.bodies[car.body].position();
        let soft: Vec<(Vec3, f32)> = self
            .cars
            .hits
            .iter()
            .filter(|h| h.car == car.name && h.speed > 6.0 && self.alive(&h.what))
            .map(|h| (pose.inverse_transform_point(h.at), (h.speed - 6.0) * 0.006))
            .collect();
        for (at, harm) in soft {
            let half = self.cars.list[i].form.half;
            self.hurt(i, at.clamp(Vec3::new(0.06 - half.x, -0.2, -half.y), Vec3::new(half.x - 0.06, 0.35, half.y)), harm);
        }
    }

    /// Where on car `i`, in its own terms, the blow of this step landed: where something presses
    /// hardest, or else the side it was pushed from.
    fn struck_where(&self, i: usize) -> Vec3 {
        let car = &self.cars.list[i];
        let body = &self.physics.bodies[car.body];
        let mut hardest: Option<(f32, Vec3)> = None;
        for &handle in body.colliders() {
            for pair in self.physics.narrow_phase.contact_pairs_with(handle) {
                for manifold in pair.manifolds() {
                    for point in &manifold.points {
                        let local = if pair.collider1 == handle { point.local_p1 } else { point.local_p2 };
                        let at = self.physics.colliders[handle].position() * local;
                        if point.data.impulse > hardest.map_or(0.0, |h| h.0) {
                            hardest = Some((point.data.impulse, body.position().inverse_transform_point(at)));
                        }
                    }
                }
            }
        }
        hardest.map_or_else(
            || {
                let from = (body.rotation().inverse() * -car.push).normalize_or(Vec3::Z);
                let out = (car.form.half.x / from.x.abs().max(1e-3)).min(car.form.half.y / from.z.abs().max(1e-3)).min(0.8 / from.y.abs().max(1e-3));
                from * out
            },
            |h| h.1,
        )
    }

    /// Take `harm` of a car's health (1 is all of it), at `at` in its own terms.
    fn hurt(&mut self, i: usize, at: Vec3, harm: f32) {
        if harm <= 0.0 {
            return;
        }
        let car = &mut self.cars.list[i];
        car.health = (car.health - harm).max(0.0);
        // ponytail: a bike shows no dents, as all of them are drawn from the same meshes; a copy of them for one that is hurt would
        if car.form.two {
            return;
        }
        let parts: Vec<(usize, Mat4, String)> = car
            .parts
            .iter()
            .filter(|(_, part)| matches!(part, Part::Still | Part::Door(_)))
            .filter_map(|(name, part)| self.things.iter().find(|t| t.name == *name).map(|t| (t.mesh, car.local(*part), name.clone())))
            .collect();
        let deep = (harm * 2.0).min(1.0) * DEEP;
        // towards the middle of the car
        let inward = (Vec3::new(0.0, at.y * 0.8, at.z * 0.5) - at).normalize_or(-Vec3::Y);
        for (mesh, local, name) in parts {
            let back = local.inverse();
            let was = self.meshes[mesh].vertices.clone();
            let mut vertices = was.clone();
            let glass = name.contains("glass");
            let lamp = name.ends_with("_lamps") || name.ends_with("_tail");
            let mut hit = false;
            for v in &mut vertices {
                let p = local.transform_point3(Vec3::from_array(v.pos));
                // lamps break from farther off than tin bends
                let near = (1.0 - p.distance(at) / if lamp { ROUND * 1.6 } else { ROUND }).max(0.0);
                if near == 0.0 {
                    continue;
                }
                hit = true;
                let by = deep * near * near * (0.5 + rough(p));
                v.pos = back.transform_point3(p + inward * by).to_array();
                let color = Vec3::from_array(v.color);
                v.color = if lamp && harm > 0.08 {
                    [0.015; 3]
                } else if glass {
                    // crazed: milky where it was struck
                    color.lerp(Vec3::new(0.75, 0.8, 0.85), (near * harm * 6.0).min(0.8) * rough(p * 3.0)).to_array()
                } else {
                    (color * (1.0 - near * (harm * 3.0).min(0.6) * rough(p * 7.0))).to_array()
                };
            }
            if !hit {
                continue;
            }
            // the light is to show the dents: the faces say again which way they look
            let mut normals = vec![Vec3::ZERO; vertices.len()];
            for t in self.meshes[mesh].indices.chunks_exact(3) {
                let [a, b, c] = [0, 1, 2].map(|k| Vec3::from_array(vertices[t[k] as usize].pos));
                let face = (b - a).cross(c - a);
                let face = if face.dot(Vec3::from_array(vertices[t[0] as usize].normal)) < 0.0 { -face } else { face };
                t.iter().for_each(|&k| normals[k as usize] += face);
            }
            for (v, n) in vertices.iter_mut().zip(normals) {
                if let Some(n) = n.try_normalize() {
                    v.normal = n.to_array();
                }
            }
            if !self.cars.list[i].unhurt.iter().any(|u| u.0 == mesh) {
                self.cars.list[i].unhurt.push((mesh, was));
            }
            self.set_vertices(mesh, vertices);
        }
    }

    /// What smoke is drawn with, made with the first car, before anything is drawn.
    pub(super) fn car_smoke_ready(&mut self) {
        if self.batches.iter().any(|b| b.name == BATCH) {
            return;
        }
        let mesh = self.add_mesh(Mesh::sheet([0.2, 0.2, 0.21]));
        self.add_batch(Batch { name: BATCH.into(), levels: vec![(mesh, 200.0)], instances: Vec::new(), look: Look::Smoke, shadows: false });
    }

    /// Smoke from whatever is badly hurt, once a step for all cars.
    pub(super) fn car_smoke(&mut self) {
        let frame = self.frame;
        let mut born = Vec::new();
        for car in &self.cars.list {
            // a puff every so many steps, the worse off the oftener
            let every = 2 + (car.health * 24.0) as u64;
            if car.health < 0.55 && (car.rpm > 0.0 || car.health < 0.25) && frame % every == 0 {
                let pose = self.physics.bodies[car.body].position();
                let aside = rough(Vec3::splat(frame as f32)) - 0.5;
                let at = pose * if car.form.two { Vec3::new(aside * 0.2, 0.65 - RIDE, 0.08) } else { Vec3::new(aside * 0.9, 0.45, 1.5) };
                born.push(Puff { at, age: 0.0, own: rough(Vec3::splat(frame as f32 + 0.5)) });
            }
        }
        if born.is_empty() && self.cars.smoke.is_empty() {
            return;
        }
        let wind = Vec3::new(0.35, 0.0, 0.15);
        for p in &mut self.cars.smoke {
            p.age += DT;
            p.at += (Vec3::Y * 0.9 + wind * p.age) * DT;
        }
        self.cars.smoke.retain(|p| p.age < 2.2);
        self.cars.smoke.extend(born);
        let spare = self.cars.smoke.len().saturating_sub(PUFFS);
        self.cars.smoke.drain(..spare);
        let puffs = self.cars.smoke.iter().map(|p| {
            // thickening at once, then swelling and thinning away
            let thick = 0.6 * (p.age / 0.15).min(1.0) * ((2.2 - p.age) / 1.8).min(1.0);
            Batch::puff(p.at, 0.14 + p.age * 0.4, thick, p.own)
        });
        let puffs = puffs.collect();
        self.move_batch(BATCH, puffs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(256, 2.0, |_, _| 1.0));
        world.add_car("car", Car::default(), Vec3::new(0.0, 1.0, -100.0), 0.0);
        world
    }

    fn drive(world: &mut World, frames: usize, throttle: f32) {
        world.drive("car", Drive { throttle, ..Default::default() });
        (0..frames).for_each(|_| world.step(&Input::default()));
    }

    /// The farthest forward any point of the skin reaches, and how much it has moved in all.
    fn skin(world: &World) -> (f32, Vec<[f32; 3]>) {
        let thing = world.things.iter().find(|t| t.name == "car").unwrap();
        let points: Vec<[f32; 3]> = world.meshes[thing.mesh].vertices.iter().map(|v| v.pos).collect();
        (points.iter().map(|p| p[2]).fold(f32::MIN, f32::max), points)
    }

    #[test]
    fn a_crash_dents_it_where_it_is_struck_and_repair_undoes_it() {
        let mut world = world();
        world.add_box("wall", Vec3::new(0.0, 2.0, -40.0), Vec3::new(6.0, 2.0, 0.5), [0.5; 3], false);
        let new = skin(&world).1;
        assert_eq!(world.value("car.health"), Some(100.0));
        drive(&mut world, 400, 1.0);
        let health = world.value("car.health").unwrap();
        assert!(health < 80.0, "{health}");
        let hurt = skin(&world).1;
        // the nose is bent, the tail is as it was
        let moved = |front: bool| {
            new.iter().zip(&hurt).filter(|(a, _)| (a[2] > 1.5) == front && (front || a[2] < -1.5)).map(|(a, b)| Vec3::from_array(*a).distance(Vec3::from_array(*b))).fold(0.0, f32::max)
        };
        assert!(moved(true) > 0.05 && moved(false) == 0.0, "front {} back {}", moved(true), moved(false));
        assert!(world.repair_car("car"));
        assert_eq!((world.value("car.health"), skin(&world).1 == new), (Some(100.0), true));
    }

    #[test]
    fn a_tyre_shot_through_sits_low_on_that_corner_until_repaired() {
        let mut world = world();
        drive(&mut world, 120, 0.0);
        let corner = Vec3::new(0.9, -0.6, 1.4);
        let high = |w: &World| (w.car("car").unwrap().at * corner).y;
        let level = high(&world);
        let wheel = world.car("car").unwrap().at * Vec3::new(crate::world::car::model::TRACK, -0.55, crate::world::car::model::BASE);
        assert_eq!(world.flat_tyre("car", wheel), Some(0));
        assert_eq!(world.flat_tyre("car", wheel + Vec3::Y * 2.0), None);
        drive(&mut world, 120, 0.0);
        assert!(level - high(&world) > 0.02, "{} {}", level, high(&world));
        assert_eq!(world.flat_tyres("car"), [true, false, false, false]);
        world.repair_car("car");
        assert_eq!(world.flat_tyres("car"), [false; 4]);
    }

    #[test]
    fn repair_stands_a_car_that_lies_on_its_side_back_on_its_wheels() {
        let mut world = world();
        drive(&mut world, 30, 0.0);
        let at = world.car("car").unwrap().at.translation;
        let over = Quat::from_rotation_y(1.0) * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        world.move_thing("car", Pose::from_parts(at + Vec3::Y, over));
        drive(&mut world, 180, 0.0);
        let up = |world: &World| (world.car("car").unwrap().at.rotation * Vec3::Y).y;
        assert!(up(&world) < 0.6, "{}", up(&world));
        assert!(world.repair_car("car"));
        drive(&mut world, 180, 0.0);
        let nose = world.car("car").unwrap().at.rotation * Vec3::Z;
        assert!(up(&world) > 0.95 && (nose.x.atan2(nose.z) - 1.0).abs() < 0.3, "{} {nose}", up(&world));
    }

    #[test]
    fn hurt_it_is_slower_smokes_and_at_last_stops() {
        let pace = |harm: f32| {
            let mut world = world();
            drive(&mut world, 30, 0.0);
            let nose = world.car("car").unwrap().at * Vec3::new(0.0, 0.0, 2.2);
            if harm > 0.0 {
                world.damage_car("car", nose, harm);
            }
            drive(&mut world, 180, 1.0);
            (world.car("car").unwrap().speed, world.value("car.health").unwrap(), world.cars.smoke.len(), world)
        };
        let (whole, _, none, _) = pace(0.0);
        let (hurt, health, smoke, _) = pace(SOFT + 0.7 / HARM);
        assert!(health < 32.0 && hurt < whole * 0.8 && smoke > 5 && none == 0, "{whole} {hurt} {health} {smoke}");
        let (dead, health, _, mut world) = pace(SOFT + 1.1 / HARM);
        assert!(health == 0.0 && dead.abs() < 0.5 && world.value("car.rpm") == Some(0.0), "{dead} {health}");
        world.repair_car("car");
        drive(&mut world, 120, 1.0);
        assert!(world.car("car").unwrap().speed > 4.0);
    }
}
