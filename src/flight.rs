//! What flies by itself along a path that is told as it goes: a fly-past, an escort, an aeroplane going
//! over. A `Flier` is sent to a place (`toward`), or keeps station beside what is itself moving (`beside`),
//! and gets there as an aeroplane does: turning no harder than it may, banked into its turns, its nose up
//! when it is slow. `pose` is where its model is to be drawn, nose to +z.

use std::f32::consts::{PI, TAU};

use rapier3d::glamx::{Mat4, Quat, Vec3};

/// The bank of a turn is never more than this, and comes on no faster than so much of it a second.
const BANK: f32 = 1.35;
const ROLLS: f32 = 3.0;
/// Under this speed it flies with its nose up, so much at a standstill.
const SLOW: f32 = 90.0;
const NOSE_UP: f32 = 0.22;

#[derive(Clone, Copy, Debug, Default)]
pub struct Flier {
    pub at: Vec3,
    /// Metres a second.
    pub going: Vec3,
    /// Which way its nose points, radians about +y from +z, and how far it is up.
    pub yaw: f32,
    pub pitch: f32,
    /// How far laid over, radians: the left wing (+x) down.
    pub bank: f32,
    /// How fast the bank is coming on or off, radians a second: what moves its control surfaces.
    pub roll: f32,
}

impl Flier {
    pub fn new(at: Vec3, going: Vec3) -> Flier {
        let mut flier = Flier { at, going, yaw: going.x.atan2(going.z), ..Flier::default() };
        flier.attitude(Vec3::ZERO, 1.0);
        flier
    }

    /// One step of `dt` seconds toward `to` at `speed`, its way changed by no more than `pull` metres a
    /// second in a second.
    pub fn toward(&mut self, to: Vec3, speed: f32, pull: f32, dt: f32) {
        let way = (to - self.at).normalize_or(self.going.normalize_or(Vec3::Z));
        self.pulled(way * speed - self.going, pull, dt);
    }

    /// One step of keeping station at `place`, which itself goes at `with`: it closes on it and settles
    /// there without going past.
    pub fn beside(&mut self, place: Vec3, with: Vec3, pull: f32, dt: f32) {
        // a spring to the place that is damped enough not to swing
        let change = (place - self.at) * 0.5 + (with - self.going) * 1.5;
        self.pulled(change, pull, dt);
    }

    fn pulled(&mut self, change: Vec3, pull: f32, dt: f32) {
        let change = change.clamp_length_max(pull * dt);
        self.going += change;
        self.at += self.going * dt;
        self.attitude(change / dt, dt);
    }

    fn attitude(&mut self, gained: Vec3, dt: f32) {
        let level = Vec3::new(self.going.x, 0.0, self.going.z);
        let speed = level.length();
        // (nearly standing, it goes on facing as it did)
        if speed > 3.0 {
            let turn = (level.x.atan2(level.z) - self.yaw + PI).rem_euclid(TAU) - PI;
            self.yaw += turn.clamp(-2.0 * dt, 2.0 * dt);
        }
        // the lift of its wings holds it up and pulls it round at once
        let aside = gained.dot(Vec3::new(self.yaw.cos(), 0.0, -self.yaw.sin()));
        let bank = (aside / 9.81).atan().clamp(-BANK, BANK);
        let now = self.bank + (bank - self.bank).clamp(-ROLLS * dt, ROLLS * dt);
        (self.roll, self.bank) = ((now - self.bank) / dt, now);
        let slow = (1.0 - self.going.length() / SLOW).clamp(0.0, 1.0);
        let pitch = self.going.y.atan2(speed.max(20.0)) + NOSE_UP * slow;
        self.pitch += (pitch - self.pitch) * (1.0 - (-4.0 * dt).exp());
    }

    /// Where its model is drawn, one whose nose looks to +z and whose left wing is at +x.
    pub fn pose(&self) -> Mat4 {
        let turned = Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(-self.pitch) * Quat::from_rotation_z(-self.bank);
        Mat4::from_rotation_translation(turned, self.at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_turns_banked_and_settles_beside_what_moves() {
        let dt = 1.0 / 60.0;
        // told to go to its left, it lays its left wing down
        let mut flier = Flier::new(Vec3::ZERO, Vec3::Z * 100.0);
        for _ in 0..60 {
            flier.toward(Vec3::new(2000.0, 0.0, 100.0), 100.0, 30.0, dt);
        }
        assert!(flier.bank > 0.5 && flier.yaw > 0.1 && (flier.pose().transform_vector3(Vec3::X)).y < -0.3, "{flier:?}");
        // and it ends up flying along beside one that goes at a walk, without overrunning it
        let with = Vec3::Z * 15.0;
        let mut place = Vec3::new(12.0, 50.0, 0.0);
        let mut flier = Flier::new(Vec3::new(0.0, 50.0, -150.0), Vec3::Z * 120.0);
        let mut furthest = f32::MIN;
        for _ in 0..1800 {
            place += with * dt;
            flier.beside(place, with, 40.0, dt);
            furthest = furthest.max(flier.at.z - place.z);
        }
        assert!(flier.at.distance(place) < 0.5 && flier.going.distance(with) < 0.2 && furthest < 60.0, "{:?} from {place}, {furthest} past", flier);
        assert!(flier.pitch > 0.1 && flier.bank.abs() < 0.05);
    }
}
