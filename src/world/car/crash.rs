//! What a car runs into that does not move: what it was, how hard, and whether it gave way.

use super::*;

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
        let (name, body, mass) = (car.name.clone(), car.body, car.spec.mass);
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
                flat > speed && within(at.x, 0.96 + round, lead.x) && within(at.z, 2.2 + round, lead.z) && at.y > -3.0 && at.y < 1.4
            });
            let Some(id) = found.map(|c| c.user_data as usize) else {
                k += 1;
                continue;
            };
            self.cars.breakable.swap_remove(k);
            let what = self.name(id).to_string();
            self.enable_solid(solid, false);
            let at = pose * Vec3::new(0.0, 0.0, 2.2f32.copysign(lead.z));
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
        let at = body.position() * Vec3::new(0.0, 0.0, 2.2f32.copysign(ahead));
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
