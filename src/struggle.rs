//! Somebody held who does not want to be. A sine on every limb is a machine: a person fights in
//! bursts, a different way each time, and hangs there for breath between them. This says what they are
//! about at each step, and the game bends its own rig to it.

use crate::DT;

/// Seconds a burst lasts, and the breather after it, from the shortest to the longest.
const BURST: (f32, f32) = (1.0, 2.8);
const BREATHER: (f32, f32) = (0.7, 2.3);

/// What somebody is doing to get free, at one step. All of it is eased: nothing here jumps.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Throes {
    /// How hard they are at it, 0..1; about 0.15 between bursts.
    pub effort: f32,
    /// How far they push themselves off whoever holds them, both hands against them, 0..1.
    pub push: f32,
    /// Left and right hand: how far it is drawn back to hit, 0 when it is against them, 0..1.
    pub raise: [f32; 2],
    /// Left and right knee: how far it is drawn up to kick, 0..1.
    pub kick: [f32; 2],
    /// How far the trunk is wrung round, -1..1.
    pub twist: f32,
    /// Where the head turns: aside -1..1, and up 0..1.
    pub look: [f32; 2],
    /// Set on the one step a burst begins.
    pub begins: bool,
}

/// One part's move: it starts and stops gently, stays a while, and is then given another.
#[derive(Clone, Copy, Default)]
struct Move {
    from: f32,
    to: f32,
    t: f32,
    takes: f32,
    stays: f32,
}

impl Move {
    fn now(&self) -> f32 {
        let s = if self.takes > 0.0 { (self.t / self.takes).min(1.0) } else { 1.0 };
        // the smoothest way there is from rest to rest, as an arm goes
        self.from + (self.to - self.from) * s * s * s * (10.0 - 15.0 * s + 6.0 * s * s)
    }

    /// On by a step; whether it is over.
    fn step(&mut self) -> bool {
        self.t += DT;
        self.t >= self.takes + self.stays
    }

    fn go(&mut self, to: f32, takes: f32, stays: f32) {
        *self = Move { from: self.now(), to, t: 0.0, takes, stays };
    }
}

/// How a burst is fought.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// Both hands against them, and straighten.
    Push,
    /// Fists on their back.
    Beat,
    /// Wring round to slide off, legs going.
    Wring,
}

/// One for each held: [`Struggle::step`] once a step.
#[derive(Clone)]
pub struct Struggle {
    seed: u64,
    way: Way,
    fighting: bool,
    /// Seconds left of the burst or the breather.
    left: f32,
    effort: f32,
    push: Move,
    raise: [Move; 2],
    kick: [Move; 2],
    twist: Move,
    look: [Move; 2],
}

impl Struggle {
    /// The same `seed` struggles the same way, so that a script plays out as it did.
    pub fn new(seed: u64) -> Struggle {
        Struggle {
            seed: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
            way: Way::Beat,
            fighting: false,
            left: 0.0,
            effort: 0.0,
            push: Move::default(),
            raise: Default::default(),
            kick: Default::default(),
            twist: Move::default(),
            look: Default::default(),
        }
    }

    fn rand(&mut self, (low, high): (f32, f32)) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        low + (high - low) * ((self.seed >> 40) as f32 / (1u64 << 24) as f32)
    }

    /// The next step of it, `will` 0..1 being how much fight there is in them: 0 is out cold.
    pub fn step(&mut self, will: f32) -> Throes {
        self.left -= DT;
        let mut begins = false;
        if will <= 0.0 {
            // all of it sinks back, and they start with a burst when they come round
            (self.fighting, self.left) = (false, 0.0);
        } else if self.left <= 0.0 {
            self.fighting = !self.fighting;
            begins = self.fighting;
            let span = if self.fighting { BURST } else { BREATHER };
            self.left = self.rand(span);
            if self.fighting {
                let ways = [Way::Push, Way::Beat, Way::Wring];
                let same = ways.iter().position(|&w| w == self.way).unwrap_or(0);
                // never the same twice running
                self.way = ways[(same + 1 + usize::from(self.rand((0.0, 1.0)) > 0.5)) % 3];
            }
        }
        let to = will * if self.fighting { 1.0 } else { 0.15 };
        self.effort += (to - self.effort).clamp(-1.6 * DT, 4.0 * DT);
        let (way, fighting) = (self.way, self.fighting);

        if self.push.step() || begins {
            let takes = self.rand((0.3, 0.6));
            let stays = self.rand((0.1, 0.7));
            let to = match way {
                _ if !fighting => 0.0,
                Way::Push => self.rand((0.6, 1.0)),
                _ => self.rand((0.0, 0.35)),
            };
            self.push.go(to, takes, stays);
        }
        for side in 0..2 {
            if self.raise[side].step() {
                // down hard, and up again slower: never both arms at once
                let up = self.raise[side].to > 0.0;
                let other = self.raise[1 - side].to > 0.0;
                let hits = fighting && way == Way::Beat && !up && !other;
                let (takes, stays) = match (up, fighting) {
                    (true, _) => (self.rand((0.13, 0.19)), self.rand((0.05, 0.4))),
                    (false, true) => (self.rand((0.24, 0.4)), self.rand((0.0, 0.08))),
                    (false, false) => (0.3, self.rand((0.1, 0.5))),
                };
                let to = if hits { self.rand((0.45, 1.0)) } else { 0.0 };
                self.raise[side].go(to, takes, stays);
            }
            if self.kick[side].step() {
                let up = self.kick[side].to > 0.3;
                let most = if way == Way::Push { 0.6 } else { 1.0 };
                let (to, takes, stays) = match (fighting, up) {
                    (true, false) => (self.rand((0.35, most)), self.rand((0.2, 0.42)), self.rand((0.0, 0.18))),
                    (true, true) => (self.rand((0.0, 0.2)), self.rand((0.16, 0.34)), self.rand((0.0, 0.35))),
                    // a leg let hang, now and then drawn up a little
                    (false, _) => (self.rand((0.0, 0.12)), self.rand((0.5, 0.9)), self.rand((0.4, 1.6))),
                };
                self.kick[side].go(to, takes, stays);
            }
        }
        if self.twist.step() || begins {
            let most = if way == Way::Wring { 1.0 } else { 0.4 };
            let round = -self.twist.to.signum() * self.rand((0.3, 1.0)) * most;
            let (takes, stays) = (self.rand((0.35, 0.7)), self.rand((0.05, 0.5)));
            self.twist.go(if fighting { round } else { round * 0.15 }, takes, stays);
        }
        for part in 0..2 {
            if self.look[part].step() {
                let (takes, stays) = (self.rand((0.25, 0.7)), self.rand((0.2, 1.4)));
                // up to see where they are being taken, and let hang when tired
                let lift = if fighting { self.rand((0.3, 1.0)) } else { self.rand((0.0, 0.5)) };
                let aside = self.rand((-1.0, 1.0)) * if fighting { 1.0 } else { 0.4 };
                self.look[part].go([aside, lift][part], takes, stays);
            }
        }
        // in proportion to how hard they are at it, so that it all starts and dies away together
        let e = self.effort;
        Throes {
            effort: e,
            push: self.push.now() * e,
            raise: self.raise.map(|m| m.now() * e.min(will)),
            kick: self.kick.map(|m| m.now() * e.max(0.5 * will).min(1.0)),
            twist: self.twist.now() * e,
            look: self.look.map(|m| m.now() * (0.4 * will + 0.6 * e)),
            begins,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minute(seed: u64) -> Vec<Throes> {
        let mut held = Struggle::new(seed);
        (0..3600).map(|_| held.step(1.0)).collect()
    }

    /// How alike a run of numbers is to itself `lag` steps on: 1 for a sine at its own period.
    fn alike(x: &[f32], lag: usize) -> f32 {
        let mean = x.iter().sum::<f32>() / x.len() as f32;
        let all: f32 = x.iter().map(|v| (v - mean).powi(2)).sum();
        x.iter().zip(&x[lag..]).map(|(a, b)| (a - mean) * (b - mean)).sum::<f32>() / all
    }

    #[test]
    fn it_comes_in_bursts_with_pauses_and_keeps_no_beat() {
        for seed in 1..6 {
            let all = minute(seed);
            let share = |of: &dyn Fn(&Throes) -> bool| all.iter().filter(|t| of(t)).count() as f32 / all.len() as f32;
            assert!((0.15..0.6).contains(&share(&|t| t.effort > 0.8)), "{seed}: hard at it {}", share(&|t| t.effort > 0.8));
            assert!(share(&|t| t.effort < 0.3) > 0.2, "{seed}: resting {}", share(&|t| t.effort < 0.3));
            let bursts = all.iter().filter(|t| t.begins).count();
            assert!((9..30).contains(&bursts), "{seed}: {bursts} bursts a minute");
            // from half a second on, past what is only the same movement still under way
            let kicks: Vec<f32> = all.iter().map(|t| t.kick[0]).collect();
            let worst = (30..240).map(|lag| alike(&kicks, lag)).fold(0.0, f32::max);
            assert!(worst < 0.45, "{seed}: a leg keeps time, {worst}");
            // each hand hits, and hardly ever both at once
            for side in 0..2 {
                assert!(share(&|t| t.raise[side] > 0.3) > 0.02, "{seed}: hand {side} never hits");
            }
            assert!(share(&|t| t.raise[0] > 0.4 && t.raise[1] > 0.4) < 0.01, "{seed}: both hands up");
        }
    }

    #[test]
    fn nothing_jumps_and_one_out_cold_hangs_still() {
        let of = |t: &Throes| [t.push, t.raise[0], t.raise[1], t.kick[0], t.kick[1], t.twist, t.look[0], t.look[1]];
        for pair in minute(3).windows(2) {
            for (a, b) in of(&pair[0]).into_iter().zip(of(&pair[1])) {
                assert!((a - b).abs() < 0.26, "{a} to {b} in a step");
            }
        }
        assert_ne!(minute(1)[600..900], minute(2)[600..900], "two people do not struggle alike");
        assert_eq!(minute(1), minute(1), "but a script plays out as it did");
        let mut cold = Struggle::new(4);
        assert!((0..600).all(|_| cold.step(0.0) == Throes::default()));
    }
}
