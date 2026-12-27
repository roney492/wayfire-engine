//! What makes a blow between two bodies felt: both stop for a moment where they met, and the camera is
//! nudged the way it went. The fist on the skin and how the one struck gives are the game's to pose;
//! `rest_on` tells how far from the skin the fist is.

use super::*;

/// Seconds until the camera is furthest out; it is back in about six of them.
const OUT: f32 = 0.035;

#[derive(Default)]
pub(super) struct Impact {
    /// Who is stopped, and for how many seconds more.
    stops: Vec<(String, f32)>,
    /// How far the camera is nudged, in metres, and the seconds since.
    nudge: (Vec3, f32),
}

impl World {
    /// Two bodies have met: these walkers stay where they are for so many seconds, two to four frames
    /// for a punch, and what carries them, a [`World::knock`] or a [`World::stagger`], waits until
    /// then. The game holds their poses while [`World::stopped`] says so.
    pub fn hit_stop(&mut self, names: &[&str], seconds: f32) {
        for &name in names {
            self.impact.stops.retain(|(n, _)| n != name);
            self.impact.stops.push((name.into(), seconds));
        }
    }

    /// Whether this walker is in the moment of a [`World::hit_stop`].
    pub fn stopped(&self, name: &str) -> bool {
        self.impact.stops.iter().any(|(n, _)| n == name)
    }

    /// Nudge the camera `way`, in metres, and let it come back: a few centimetres for a blow. It moves
    /// what is seen and neither where the camera is aimed nor one a script has placed.
    pub fn nudge_camera(&mut self, way: Vec3) {
        self.impact.nudge = (way, 0.0);
    }

    pub(super) fn pass_impacts(&mut self) {
        self.impact.stops.retain_mut(|(_, left)| {
            *left -= DT;
            *left > 1e-4
        });
        self.impact.nudge.1 += DT;
    }

    /// Where the nudge has the camera now, from where it would be.
    pub(super) fn nudged(&self) -> Vec3 {
        let (way, t) = self.impact.nudge;
        let t = t / OUT;
        if t > 12.0 { Vec3::ZERO } else { way * t * (1.0 - t).exp() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_knock_waits_for_the_hit_stop_and_the_camera_comes_back() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(32, 1.0, |_, _| 0.0));
        world.add_player(Vec3::ZERO, 0.0);
        world.add_walker("anna", Vec3::Z * 2.0, 0.0);
        let run = |world: &mut World, frames: usize| (0..frames).for_each(|_| world.step(&Input::default()));
        run(&mut world, 10);
        let at = |world: &World| world.walker_motion("anna").expect("she is there").feet.z;
        let (from, eye) = (at(&world), world.camera().0);
        world.hit_stop(&["anna"], 3.0 * DT);
        world.knock("anna", Vec3::Z * 1.8);
        world.nudge_camera(Vec3::Z * 0.04);
        run(&mut world, 2);
        assert!(world.stopped("anna") && (at(&world) - from).abs() < 1e-3, "she stays where she was hit");
        assert!(world.camera().0.distance(eye) > 0.02, "the camera is nudged");
        run(&mut world, 30);
        assert!(!world.stopped("anna") && at(&world) > from + 0.4, "and then goes all the way: {}", at(&world) - from);
        assert!(world.camera().0.distance(eye) < 1e-3, "the camera is back");
    }
}
