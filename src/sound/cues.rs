//! Sounds at moments of an animation: the axe as it bites, the trunk as it breaks.

use rapier3d::glamx::Vec3;

use crate::World;

/// The moments of one animation and the sound of each. Keep it beside the animation.
#[derive(Clone, Debug, Default)]
pub struct Cues {
    moments: Vec<(f32, String)>,
    /// It goes round, rather than starting again.
    round: bool,
    was: Option<f32>,
}

impl Cues {
    /// Moments in whatever the animation is counted in, seconds or a share of it.
    pub fn new<S: Into<String>>(moments: impl IntoIterator<Item = (f32, S)>) -> Cues {
        Cues { moments: moments.into_iter().map(|(t, name)| (t, name.into())).collect(), round: false, was: None }
    }

    /// For an animation that goes round and round: what lies between the last step and its end is
    /// still played when it is seen at its beginning again.
    pub fn round(self) -> Cues {
        Cues { round: true, ..self }
    }

    /// The animation has come to `t`: play what lies since the last call. Call it in every step. An
    /// animation that goes back has started again.
    pub fn reach(&mut self, world: &mut World, t: f32, at: Vec3, volume: f32) {
        let was = self.was.replace(t);
        let again = was.is_none_or(|was| t < was);
        for (moment, name) in &self.moments {
            let past = was.is_some_and(|was| *moment > was);
            let play = if again { *moment <= t || self.round && past } else { past && *moment <= t };
            if play {
                world.play_varied(name, at, volume);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_moment_is_heard_once_each_time_round() {
        let mut world = World::new();
        for name in ["bite", "fall"] {
            world.add_sound(name, ["a.wav"]);
        }
        let count = |world: &World| (world.value("heard.bite").unwrap(), world.value("heard.fall").unwrap());
        let mut cues = Cues::new([(0.4, "bite"), (0.98, "fall")]);
        for t in [0.0, 0.2, 0.39, 0.4, 0.4, 0.6] {
            cues.reach(&mut world, t, Vec3::ZERO, 1.0);
        }
        assert_eq!(count(&world), (1.0, 0.0));
        // a long step takes both; begun again half way, only what is passed is played
        cues.reach(&mut world, 1.0, Vec3::ZERO, 1.0);
        cues.reach(&mut world, 0.1, Vec3::ZERO, 1.0);
        assert_eq!(count(&world), (1.0, 1.0));
        let mut round = Cues::new([(0.0, "bite"), (0.98, "fall")]).round();
        for t in [0.5, 0.97, 0.01, 0.5] {
            round.reach(&mut world, t, Vec3::ZERO, 1.0);
        }
        assert_eq!(count(&world), (3.0, 2.0));
    }
}
