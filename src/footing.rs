//! Turning on the spot. A model turned as one piece spins like a turntable: instead, each foot stays
//! where it was put while the body comes round over it, and is then picked up and put down under it
//! again. The game bends the knees for its own rig; this only says how far round each foot is and how
//! high.

use std::f32::consts::{PI, TAU};

use crate::DT;

/// Seconds a foot takes to be picked up and put round.
const STEP: f32 = 0.22;
/// How far behind the facing a foot gets before it is stepped round, and the most it can be.
const BEHIND: f32 = 0.35;
const MOST: f32 = 1.0;
/// How high it is picked up, in metres.
const HIGH: f32 = 0.09;

/// A walker's two feet as it turns: [`Footing::update`] once a step. A new one stands as it faces, as
/// somebody just put somewhere does.
#[derive(Clone, Copy, Default, Debug)]
pub struct Footing {
    /// The step this was last asked at.
    seen: u64,
    facing: Option<f32>,
    lag: [f32; 2],
    /// Which foot is off the ground, and how far through its step.
    stepping: Option<(usize, f32)>,
}

impl Footing {
    /// At the world's step `frame` ([`crate::World::frame`]) the walker faces `facing`; `busy` while its feet are put where they belong by something else,
    /// as walking or falling does. For the left foot and the right: how far round from under the body
    /// it stands, in radians about the upright through the walker, and how high off the ground, in
    /// metres.
    pub fn update(&mut self, frame: u64, facing: f32, busy: bool) -> [(f32, f32); 2] {
        // not asked at the last step: it has been drawn some other way since, and stands as it faces
        if frame > std::mem::replace(&mut self.seen, frame) + 1 {
            *self = Self { seen: frame, ..Self::default() };
        }
        let by = self.facing.replace(facing).map_or(0.0, |was| (facing - was + PI).rem_euclid(TAU) - PI);
        self.lag = self.lag.map(|lag| (lag - by).clamp(-MOST, MOST));
        if busy {
            // eased back, and a foot already lifted still comes down: dropping it would snap the leg
            self.lag = self.lag.map(|lag| lag * (1.0 - 8.0 * DT));
        } else if self.stepping.is_none() {
            let side = usize::from(self.lag[1].abs() > self.lag[0].abs());
            self.stepping = (self.lag[side].abs() > BEHIND).then_some((side, 0.0));
        }
        let mut high = [0.0; 2];
        if let Some((side, was)) = self.stepping {
            let now = (was + DT / STEP).min(1.0);
            high[side] = (now * PI).sin().max(0.0) * HIGH;
            // (it comes to rest as it comes down, or it would be on the ground and still going)
            let left = |t: f32| 1.0 - t * t * (3.0 - 2.0 * t);
            self.lag[side] *= left(now) / left(was);
            self.stepping = (now < 1.0).then_some((side, now));
        }
        [(self.lag[0], high[0]), (self.lag[1], high[1])]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_on_the_spot_the_feet_step_round_and_a_planted_one_stays_put() {
        let mut footing = Footing::default();
        let (mut lifted, mut before): ([f32; 2], Option<[(f32, f32); 2]>) = ([0.0; 2], None);
        // half a turn over two seconds, across the seam at half a turn, then stood there
        for step in 0..180 {
            let facing = 2.0 + PI * (step as f32 / 120.0).min(1.0);
            let facing = (facing + PI).rem_euclid(TAU) - PI;
            let feet = footing.update(step, facing, false);
            // the way each foot points in the world
            let at = feet.map(|(round, high)| (facing + round, high));
            for side in 0..2 {
                lifted[side] = lifted[side].max(at[side].1);
                if let Some(before) = before
                    && at[side].1 == 0.0
                    && before[side].1 == 0.0
                {
                    let moved = (at[side].0 - before[side].0 + PI).rem_euclid(TAU) - PI;
                    assert!(moved.abs() < 1e-4, "step {step}: a planted foot turned {moved}");
                }
            }
            before = Some(at);
        }
        assert!(lifted.iter().all(|&high| high > 0.08), "both feet step: {lifted:?}");
        assert!(footing.update(180, 2.0 - PI, false).iter().all(|&(round, high)| round.abs() <= BEHIND && high == 0.0));
        // taken over mid-step, the foot in the air is put down and not dropped
        let mut feet = footing.update(181, 3.0 - PI, false);
        for step in 182..212 {
            let next = footing.update(step, 3.0 - PI, true);
            assert!((0..2).all(|side| (next[side].1 - feet[side].1).abs() < 0.035), "{feet:?} to {next:?}");
            feet = next;
        }
        // left unasked for a while and turned meanwhile, it stands square and does not jump back
        assert_eq!(footing.update(600, 0.5, false), [(0.0, 0.0); 2]);
    }
}
