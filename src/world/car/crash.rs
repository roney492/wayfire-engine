//! What a car runs into that does not move: what it was, how hard, and whether it gave way.

use super::*;
use crate::world::shot::Matter;

/// Something fixed a car has just run into, from `World::car_crashes`. Loose things and those who
/// walk are in `World::car_hits`.
#[derive(Clone, Debug)]
pub struct CarCrash {
    pub car: String,
    /// The name of what was struck: `ground` for the land.
    pub what: String,
    /// What `add_solid` gave for it.
    pub solid: Solid,
    /// The end of the car that met it.
    pub at: Vec3,
    /// The car's velocity as it struck.
    pub way: Vec3,
    /// Metres a second they came together: for what stopped it, the way it took off the car.
    pub speed: f32,
    /// It gave way and is switched off: see `World::breaks`.
    pub broke: bool,
}

/// A fixed thing that a car fast enough goes through.
pub(crate) struct Breakable {
    solid: Solid,
    round: f32,
    speed: f32,
    kilos: f32,
}

impl World {
    /// Let a car that comes at `solid` faster than `speed` metres a second break it off instead of
    /// stopping dead at it, as at a sapling or a fence post. It is `round` metres about where it
    /// stands, and takes as much of the car's way as `kilos` would. It is switched off and
    /// `car_crashes` says so, for the game to show it falling.
    pub fn breaks(&mut self, solid: Solid, round: f32, speed: f32, kilos: f32) {
        self.cars.breakable.push(Breakable { solid, round, speed, kilos });
    }

    /// What moving cars have run into since the last step that does not move.
    pub fn car_crashes(&self) -> &[CarCrash] {
        &self.cars.crashes
    }

    /// Before the physics step: what gives way to car `i` goes, just before the car is there.
    pub(super) fn break_ahead(&mut self, i: usize) {
        let car = &self.cars.list[i];
        let (name, body, mass, half) = (car.name.clone(), car.body, car.spec.mass, car.form.half);
        let pose = *self.physics.bodies[body].position();
        let mut velocity = self.physics.bodies[body].linvel();
        if velocity.length() < 1.5 {
            return;
        }
        let lead = pose.rotation.inverse() * velocity * (4.0 * DT);
        let within = |at: f32, half: f32, lead: f32| at > -half + lead.min(0.0) && at < half + lead.max(0.0);
        let mut k = 0;
        while k < self.cars.breakable.len() {
            let Breakable { solid, round, speed, kilos } = self.cars.breakable[k];
            let flat = Vec3::new(velocity.x, 0.0, velocity.z).length();
            let found = self.physics.colliders.get(solid.0).filter(|c| c.is_enabled()).filter(|c| {
                let at = pose.inverse_transform_point(c.position().translation);
                flat > speed && within(at.x, half.x + round, lead.x) && within(at.z, half.y + round, lead.z) && at.y > -3.0 && at.y < 1.4
            });
            let Some(id) = found.map(|c| c.user_data as usize) else {
                k += 1;
                continue;
            };
            self.cars.breakable.swap_remove(k);
            let what = self.name(id).to_string();
            self.enable_solid(solid, false);
            let at = pose * Vec3::new(0.0, 0.0, half.y.copysign(lead.z));
            self.cars.crashes.push(CarCrash { car: name.clone(), what, solid, at, way: velocity, speed: flat, broke: true });
            velocity *= mass / (mass + kilos);
            self.physics.bodies[body].set_linvel(velocity, true);
        }
    }

    /// After the physics step: what car `i` ran into to be jolted so.
    pub(super) fn crashed(&mut self, i: usize) {
        let car = &self.cars.list[i];
        if car.blow <= 0.9 || self.cars.crashes.iter().any(|c| c.car == car.name) {
            return;
        }
        let body = &self.physics.bodies[car.body];
        let mut met: Option<(ColliderHandle, usize)> = None;
        for &mine in body.colliders() {
            for pair in self.physics.narrow_phase.contact_pairs_with(mine) {
                if !pair.has_any_active_contact() {
                    continue;
                }
                let other = if pair.collider1 == mine { pair.collider2 } else { pair.collider1 };
                let Some(c) = self.physics.colliders.get(other) else { continue };
                if c.parent().is_some_and(|p| !self.physics.bodies[p].is_fixed()) {
                    continue;
                }
                let id = c.user_data as usize;
                // what stands, before the ground under it
                if met.is_none_or(|(_, was)| self.name(was) == "ground") {
                    met = Some((other, id));
                }
            }
        }
        let Some((handle, id)) = met else { return };
        let way = body.linvel() - car.push;
        let ahead = (body.position().rotation * Vec3::Z).dot(way);
        let at = body.position() * Vec3::new(0.0, 0.0, car.form.half.y.copysign(ahead));
        let crash = CarCrash { car: car.name.clone(), what: self.name(id).to_string(), solid: Solid(handle), at, way, speed: car.blow, broke: false };
        // one blow is told once, though it is felt over several steps
        let told = format!("{} {:?}", crash.car, handle.into_raw_parts());
        if self.cars.struck.get(&told).is_none_or(|&last| self.frame > last + 30) {
            self.cars.struck.insert(told, self.frame);
            self.cars.crashes.push(crash);
        }
    }

    /// What is heard of a car striking something of this name.
    pub(super) fn crash_sound(&self, what: &str) -> &'static str {
        match self.harm.matter.get(what) {
            Some(Matter::Wood | Matter::Leaves) => "splinter",
            Some(Matter::Metal) => "crash",
            Some(Matter::Glass | Matter::Crockery) => "shatter",
            Some(Matter::Cloth | Matter::Flesh) => "thump",
            Some(Matter::Stone | Matter::Earth | Matter::Water) => "crunch",
            None if what == "ground" => "crunch",
            None => "crash",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A car driven flat out at a wooden post 30 m off that gives way above `gives` m/s: what it ran
    /// into, how far it got, and how often wood and metal were heard.
    fn drive_at(gives: f32) -> (Vec<CarCrash>, f32, f32, f32) {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(256, 2.0, |_, _| 1.0));
        world.set_matter("sapling", Matter::Wood);
        let post = world.add_solid("sapling", SharedShape::cylinder(1.5, 0.15), Pose::from_translation(Vec3::new(0.0, 2.5, -150.0)));
        world.breaks(post, 0.15, gives, 200.0);
        world.add_car("car", Car::default(), Vec3::new(0.0, 1.5, -180.0), 0.0);
        let mut met = Vec::new();
        for _ in 0..360 {
            world.drive("car", Drive { throttle: 1.0, ..Default::default() });
            world.step(&Input::default());
            met.extend(world.car_crashes().to_vec());
            let at = world.car("car").unwrap().at.translation;
            world.camera.fixed = Some((at + Vec3::new(0.0, 2.0, -3.0), at));
        }
        let heard = |what: &str| world.value(&format!("heard.car.{what}")).unwrap_or(0.0);
        (met, world.car("car").unwrap().at.translation.z, heard("splinter"), heard("crash"))
    }

    #[test]
    fn a_fast_car_breaks_a_post_and_goes_on_and_a_post_that_holds_stops_it_with_a_wooden_blow() {
        let (met, got, wood, metal) = drive_at(4.0);
        assert!(met.len() == 1 && met[0].broke && met[0].what == "sapling" && got > -140.0, "{met:?} {got}");
        assert!(wood >= 1.0 && metal == 0.0, "{wood} {metal}");
        let (met, got, wood, metal) = drive_at(100.0);
        assert!(met.iter().any(|c| !c.broke && c.what == "sapling") && got < -150.0, "{met:?} {got}");
        assert!(wood >= 1.0 && metal == 0.0, "{wood} {metal}");
    }
}
