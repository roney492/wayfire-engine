//! Where four feet are put as a body goes about. Each stays where it was set down until its turn
//! comes, then swings to where it will be wanted when it lands. How the body went is taken from where
//! it was a step ago, so that feet are put down the way it really goes, backwards and sideways too. One
//! that stands keeps its feet still: a foot is moved only when it is left well out of its place, one at
//! a time, and then no more. The game bends the legs to reach them.

use std::f32::consts::PI;

use rapier3d::glamx::Vec2;

use crate::{Gait, Pace};

const DT: f32 = 1.0 / 60.0;
/// Going slower than this, in metres a second at its feet, it stands, and shuffles its feet if it must.
const STANDS: f32 = 0.12;
/// How far a foot is out of its place, in strides, before one that stands moves it; and seconds that takes.
const OUT: f32 = 0.25;
const PUTS: f32 = 0.45;

/// How the beast is built.
#[derive(Clone, Copy, Debug)]
pub struct Build {
    /// Metres to the top of it, and to its hips.
    pub tall: f32,
    pub hip: f32,
    /// From its middle to its nose.
    pub long: f32,
    /// Metres it goes over a planted foot at a walk, and the furthest fore or aft of its place that a
    /// foot can be set down and still be reached.
    pub stride: f32,
    pub reach: f32,
    /// It runs with its hind feet together and its fore.
    pub bounds: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Tread {
    /// Its place under the body: metres to the side (+x) and ahead (+z).
    pub place: Vec2,
    /// Where it is on the ground, or over it by `lift` metres as it steps.
    pub at: Vec2,
    pub lift: f32,
    /// How far through its step it is; nothing for one that is down.
    pub swing: Option<f32>,
    from: Vec2,
    was: f32,
}

/// The four feet of one: hind left and right, then fore.
#[derive(Clone, Debug, Default)]
pub struct Treads {
    pub feet: [Tread; 4],
    /// How far through a stride it is, from 0 to 1, and how far it is into a gallop.
    pub cycle: f32,
    pub gallop: f32,
    pace: Pace,
    at: Vec2,
    yaw: f32,
    turning: f32,
    set: bool,
}

fn ahead(yaw: f32) -> Vec2 {
    Vec2::new(yaw.sin(), yaw.cos())
}

fn spot(at: Vec2, yaw: f32, place: Vec2) -> Vec2 {
    at + Vec2::new(yaw.cos(), -yaw.sin()) * place.x + ahead(yaw) * place.y
}

impl Treads {
    pub fn new(places: [Vec2; 4]) -> Treads {
        Treads { feet: places.map(|place| Tread { place, ..Default::default() }), ..Default::default() }
    }

    /// Every foot down where it stands.
    pub fn settle(&mut self, at: Vec2, yaw: f32) {
        for foot in &mut self.feet {
            *foot = Tread { place: foot.place, at: spot(at, yaw, foot.place), ..Default::default() };
        }
        (self.at, self.yaw, self.turning, self.set) = (at, yaw, 0.0, true);
    }

    /// A step of the world: the body is `at` (x, z) and faces `yaw`. Moved further than anything runs in
    /// a step, its feet are set down afresh.
    pub fn step(&mut self, build: &Build, at: Vec2, yaw: f32) {
        if !self.set || at.distance(self.at) > 0.5 {
            return self.settle(at, yaw);
        }
        let went = (at - self.at) / DT;
        let turned = (yaw - self.yaw + PI).rem_euclid(2.0 * PI) - PI;
        // one that turns to and fro is not turning
        self.turning += (turned / DT - self.turning) * 0.15;
        (self.at, self.yaw) = (at, yaw);
        let speed = went.length();

        let gait = Gait::at(speed, build.hip, build.bounds, self.pace);
        self.pace = gait.pace;
        let (run, duty) = (gait.pace > Pace::Walk, gait.duty);
        self.gallop += (f32::from(gait.pace == Pace::Run) - self.gallop) * (1.0 - (-6.0 * DT).exp());
        // how far the body goes over a planted foot: no further than its shortest leg can follow
        // (running, less of the reach, so that it need not crouch for it)
        let stride = (build.stride * gait.long).min(build.reach * if run { 1.5 } else { 1.8 });
        // turning, a hip goes round at about two thirds of the way to the nose
        let going = speed + self.turning.abs() * build.long * 0.65;
        let stands = going < STANDS;
        // strides a second: a foot is down while the body goes one stride over it
        let rate = if stands { 0.0 } else { (going * duty / stride).max(0.45) };
        self.cycle = (self.cycle + rate * DT).fract();
        let out = |foot: &Tread| foot.at.distance(spot(at, yaw, foot.place));
        // standing: the one furthest out of its place, once the others are down
        let puts = (stands && self.feet.iter().all(|f| f.swing.is_none()))
            .then(|| (0..4).max_by(|&a, &b| out(&self.feet[a]).total_cmp(&out(&self.feet[b]))))
            .flatten()
            .filter(|&i| out(&self.feet[i]) > stride * OUT);
        let time = if stands { PUTS } else { (1.0 - duty) / rate };
        let down = if stands { 0.0 } else { duty / rate };
        for (i, foot) in self.feet.iter_mut().enumerate() {
            let now = (self.cycle - gait.phases[i]).rem_euclid(1.0);
            // its turn has come, or it is left further behind than a leg can follow
            let turn = !stands && (now >= duty && foot.was < duty || out(foot) > stride * 0.75);
            if foot.swing.is_none() && (turn || puts == Some(i)) {
                (foot.swing, foot.from) = (Some(0.0), foot.at);
            }
            foot.was = now;
            let Some(through) = foot.swing else {
                // one whose step was cut short is still set down
                foot.lift = (foot.lift - 2.0 * build.tall * DT).max(0.0);
                continue;
            };
            let through = (through + DT / time).min(1.0);
            // where its place will be half way through the time it is next down, whichever way it goes
            // (a turn mostly stops before long, so no more than a little of it is counted on)
            let until = time * (1.0 - through) + 0.5 * down;
            let round = (self.turning * until).clamp(-0.3, 0.3);
            let land = spot(at + Vec2::from_angle(-round * 0.5).rotate(went) * until, yaw + round, foot.place);
            // what it makes for may move all at once (stopped short, breaking into a run): the foot
            // does not, nor does it rise higher all at once
            let to = foot.from.lerp(land, through * through * (3.0 - 2.0 * through));
            foot.at += (to - foot.at).clamp_length_max((going * 2.5 + 1.5) * DT);
            let high = (PI * through).sin() * build.tall * if run { 0.12 + 0.06 * self.gallop } else { 0.07 };
            let rises = (2.0 * build.tall + 0.3 * speed) * DT;
            foot.lift += (high - foot.lift).clamp(-rises, rises);
            foot.swing = (through < 1.0).then_some(through);
        }
    }

    /// Whether any foot is off the ground.
    pub fn stepping(&self) -> bool {
        self.feet.iter().any(|f| f.swing.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEEP: Build = Build { tall: 1.0, hip: 0.5, long: 0.6, stride: 0.4, reach: 0.25, bounds: false };

    fn stood() -> Treads {
        let mut treads = Treads::new([[0.15, -0.35], [-0.15, -0.35], [0.15, 0.35], [-0.15, 0.35]].map(Vec2::from));
        treads.settle(Vec2::ZERO, 0.0);
        treads
    }

    /// Frames with a foot in the air, of `frames` from the state it is in, at `at(frame)`.
    fn steps(treads: &mut Treads, frames: usize, at: impl Fn(usize) -> (Vec2, f32)) -> usize {
        (0..frames)
            .filter(|&i| {
                let (p, yaw) = at(i);
                treads.step(&SHEEP, p, yaw);
                treads.stepping()
            })
            .count()
    }

    #[test]
    fn one_that_stops_puts_its_feet_down_and_keeps_them_there() {
        let mut treads = stood();
        let last = Vec2::Y * 0.45 * 3.0;
        assert!(steps(&mut treads, 180, |i| (Vec2::Y * 0.45 * (i + 1) as f32 * DT, 0.0)) > 60, "it walks");
        steps(&mut treads, 120, |_| (last, 0.0));
        assert_eq!(steps(&mut treads, 1200, |_| (last, 0.0)), 0, "it marches on the spot");
        let out = treads.feet.iter().map(|f| f.at.distance(spot(last, 0.0, f.place))).fold(0.0, f32::max);
        assert!(out < 0.12, "a foot is left {out} m out of its place");
    }

    #[test]
    fn turning_to_and_fro_a_little_does_not_move_a_foot() {
        let mut treads = stood();
        assert_eq!(steps(&mut treads, 600, |i| (Vec2::ZERO, if i / 4 % 2 == 0 { 0.02 } else { 0.0 })), 0);
        // and round for good, all of them come round with it
        steps(&mut treads, 300, |i| (Vec2::ZERO, (i as f32 * 0.02).min(1.5)));
        for foot in treads.feet {
            assert!(foot.at.distance(spot(Vec2::ZERO, 1.5, foot.place)) < 0.12);
        }
    }

    #[test]
    fn feet_are_put_down_the_way_it_goes_backwards_and_sideways_too() {
        for way in [Vec2::Y, Vec2::NEG_Y, Vec2::X] {
            let mut treads = stood();
            let (mut past, mut landed) = (0.0, 0);
            for i in 0..360 {
                let at = way * 0.3 * i as f32 * DT;
                let was = treads.feet.map(|f| f.swing.is_some());
                treads.step(&SHEEP, at, 0.0);
                for (foot, was) in treads.feet.iter().zip(was) {
                    if was && foot.swing.is_none() {
                        past += (foot.at - spot(at, 0.0, foot.place)).dot(way);
                        landed += 1;
                    }
                }
            }
            assert!(landed > 8 && past / landed as f32 > 0.05, "going {way}: {landed} put down, {past} m past their places");
        }
    }
}
