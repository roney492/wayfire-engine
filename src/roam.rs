//! What lives out of doors: where it wanders to, where it runs for cover, how its legs go at the
//! speed it goes at, and how much it will put up with. A game poses it and says what it feels; a
//! [`Mover`](crate::Mover) takes it there.

use rapier3d::glamx::{Vec2, Vec3, Vec3Swizzles};

use crate::{Ways, World};

/// Places remembered, and how far off one of them has to be to count as somewhere else.
const RECALLS: usize = 10;
const ELSEWHERE: f32 = 60.0;
const TRIES: usize = 28;

/// Where one has been of late, so that it goes on over the country and does not circle one patch.
#[derive(Clone, Debug, Default)]
pub struct Wander {
    /// Somewhere it does not go further from than so many metres, if it can help it.
    pub about: Option<(Vec2, f32)>,
    been: Vec<Vec2>,
}

impl Wander {
    /// The way to its next place, from `near[0]` to `near[1]` metres off: of those it can get to, the
    /// one furthest from where it has been. `pick` gives numbers from 0 to 1 at random. Empty if there
    /// is nowhere.
    pub fn next(&mut self, ways: &Ways, at: Vec2, near: [f32; 2], pick: &mut dyn FnMut() -> f32) -> Vec<Vec2> {
        if self.been.last().is_none_or(|p| p.distance(at) > near[0].max(3.0)) {
            self.been.push(at);
            if self.been.len() > RECALLS {
                self.been.remove(0);
            }
        }
        let mut best: Option<(f32, Vec2)> = None;
        for _ in 0..TRIES {
            let far = near[0] + (near[1] - near[0]) * pick();
            let to = at + Vec2::from_angle(std::f32::consts::TAU * pick()) * far;
            if !ways.has(to) || !ways.open_at(to) || !ways.joined(at, to) {
                continue;
            }
            let fresh = self.been.iter().map(|p| p.distance(to)).fold(ELSEWHERE, f32::min);
            let over = self.about.map_or(0.0, |(middle, round)| (middle.distance(to) - round).max(0.0));
            let score = fresh - over + 6.0 * pick();
            if best.is_none_or(|b| score > b.0) {
                best = Some((score, to));
            }
        }
        best.map_or_else(Vec::new, |(_, to)| ways.route(at, to))
    }
}

/// How one runs for it.
#[derive(Clone, Copy, Debug)]
pub struct Flight {
    /// How far it means to get.
    pub far: [f32; 2],
    /// What being out of sight is worth to it, in metres further off: 0 runs in the open.
    pub hides: f32,
    /// How far it swerves to either side on the way, in metres.
    pub swerves: f32,
}

impl World {
    /// The way out for the walker or thing `me` at `at`, from something at `threat`: never back past
    /// it, to where it cannot be seen from there if it hides. Empty if it is cornered.
    pub fn refuge(&self, me: &str, ways: &Ways, at: Vec2, threat: Vec2, flight: Flight, pick: &mut dyn FnMut() -> f32) -> Vec<Vec2> {
        let off = (at - threat).normalize_or(Vec2::X);
        let ground = |p: Vec2, up: f32| Vec3::new(p.x, self.height_at(p.x, p.y).unwrap_or(0.0) + up, p.y);
        let eye = ground(threat, 1.6);
        // it bolts the way it is facing, if that is no worse
        let faces = self.thing_pose(me).map_or(Vec2::ZERO, |p| (p.rotation * Vec3::Z).xz().normalize_or_zero());
        let mut found: Vec<(f32, Vec2)> = Vec::new();
        for _ in 0..TRIES {
            // mostly straight away from it, and to either side as far as square on
            let turn = (pick() - pick()) * 1.7;
            let to = at + Vec2::from_angle(turn).rotate(off) * (flight.far[0] + (flight.far[1] - flight.far[0]) * pick());
            if !ways.has(to) || !ways.open_at(to) || !ways.joined(at, to) {
                continue;
            }
            let there = ground(to, 0.35) - eye;
            let hidden = flight.hides > 0.0 && self.first_hit(eye, there, there.length() - 0.3).is_some_and(|(name, _)| name != me);
            found.push((to.distance(threat) + 4.0 * faces.dot((to - at).normalize_or_zero()) + if hidden { flight.hides } else { 0.0 }, to));
        }
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        // and of the best, the one that keeps furthest from it on the way
        let near = at.distance(threat).min(2.5) * 0.9;
        let passes = |way: &[Vec2]| {
            let (mut last, mut least) = (at, f32::MAX);
            for &p in way {
                let leg = p - last;
                let on = ((threat - last).dot(leg) / leg.length_squared().max(1e-6)).clamp(0.0, 1.0);
                least = least.min((last + leg * on).distance(threat));
                last = p;
            }
            least
        };
        let routes = found.iter().take(8).filter_map(|&(score, to)| {
            let way = ways.route_past(at, to, |p| p.distance(threat) < near)?;
            // a long way round to a place close by is no way out
            let long = way.iter().fold((at, 0.0), |(last, sum), &p| (p, sum + last.distance(p))).1;
            Some((score + 3.0 * passes(&way).min(5.0) - 0.7 * (long - at.distance(to)), way))
        });
        let way = routes.max_by(|a, b| a.0.total_cmp(&b.0)).map(|r| r.1);
        let Some(way) = way else { return Vec::new() };
        swerving(ways, at, &way, flight.swerves, pick)
    }
}

/// A way with bends put into its long legs, each still over open ground.
fn swerving(ways: &Ways, from: Vec2, way: &[Vec2], by: f32, pick: &mut dyn FnMut() -> f32) -> Vec<Vec2> {
    let (mut out, mut last, mut side) = (Vec::new(), from, if pick() < 0.5 { 1.0 } else { -1.0 });
    for &to in way {
        let leg = to - last;
        let bends = if by > 0.0 { (leg.length() / 6.0).floor().min(4.0) as usize } else { 0 };
        for k in 1..=bends {
            let on = last + leg * (k as f32 / (bends + 1) as f32);
            let p = on + leg.normalize_or_zero().perp() * side * by * (0.4 + 0.6 * pick());
            if ways.has(p) && ways.open_at(p) && ways.clear(out.last().copied().unwrap_or(from), p) && ways.clear(p, to) {
                out.push(p);
                side = -side;
            }
        }
        out.push(to);
        last = to;
    }
    out
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd)]
pub enum Pace {
    #[default]
    Walk,
    Trot,
    Run,
}

/// How four legs go at some speed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gait {
    pub pace: Pace,
    /// The share of a stride that each foot is on the ground.
    pub duty: f32,
    /// How far through its stride each foot is behind the first: hind left and right, fore left and
    /// right.
    pub phases: [f32; 4],
    /// How long a stride is, of one at a walk.
    pub long: f32,
}

impl Gait {
    /// For one whose hips are `hip` metres up, going `speed` metres a second, that went at `was` a
    /// moment ago. The longer the legs, the faster it goes before it has to trot, or run: as with every
    /// beast, large and small. `bounds` for one that runs with its hind feet together and its fore.
    pub fn at(speed: f32, hip: f32, bounds: bool, was: Pace) -> Gait {
        // a hill or a step slower does not change it back and forth
        let quick = speed.abs() / (9.81 * hip.max(0.05)).sqrt();
        let from = |gait: Pace, line: f32| line * if was >= gait { 0.88 } else { 1.0 };
        let (trots, runs) = (from(Pace::Trot, 0.62), from(Pace::Run, 1.5));
        let part = |low: f32, high: f32| ((quick - low) / (high - low)).clamp(0.0, 1.0);
        if quick < trots {
            Gait { pace: Pace::Walk, duty: 0.67 - 0.05 * part(0.0, trots), phases: [0.0, 0.5, 0.25, 0.75], long: 1.0 }
        } else if quick < runs {
            let on = part(trots, runs);
            Gait { pace: Pace::Trot, duty: 0.5 - 0.14 * on, phases: [0.0, 0.5, 0.5, 0.0], long: 1.15 + 0.35 * on }
        } else {
            let on = part(runs, runs * 2.2);
            let phases = if bounds { [0.0, 0.1, 0.5, 0.6] } else { [0.0, 0.18, 0.42, 0.6] };
            Gait { pace: Pace::Run, duty: 0.32 - 0.12 * on, phases, long: 1.6 + 0.3 * on }
        }
    }
}

/// What it makes of being bothered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Humour {
    Calm,
    /// It has had nearly enough, and shows it.
    Warns,
    Attacks,
}

/// How much one has been provoked: it adds up, and wears off if it is let alone.
#[derive(Clone, Copy, Debug)]
pub struct Patience {
    /// 0 is content, 1 has had enough.
    pub anger: f32,
    /// How much of it wears off in a second.
    pub fades: f32,
    attacks: bool,
}

impl Patience {
    /// It warns from here, and is calm again below that.
    const WARNS: f32 = 0.45;
    const CALMS: f32 = 0.25;

    pub fn new(fades: f32) -> Patience {
        Patience { anger: 0.0, fades, attacks: false }
    }

    pub fn provoke(&mut self, by: f32) {
        self.anger = (self.anger + by).clamp(0.0, 1.6);
    }

    /// A step of `dt` seconds. One that attacks goes on until it is calm or has `vented`.
    pub fn step(&mut self, dt: f32) -> Humour {
        self.anger = (self.anger - self.fades * dt).max(0.0);
        self.attacks = self.anger >= 1.0 || self.attacks && self.anger > Self::CALMS;
        self.humour()
    }

    pub fn humour(&self) -> Humour {
        match self.anger {
            _ if self.attacks => Humour::Attacks,
            a if a >= Self::WARNS => Humour::Warns,
            _ => Humour::Calm,
        }
    }

    /// It has had its go at them: so much of its anger is spent.
    pub fn vent(&mut self, by: f32) {
        self.anger = (self.anger - by).max(0.0);
        self.attacks = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Pose as At, SharedShape, Terrain};

    /// Numbers that are the same every time.
    fn dice() -> impl FnMut() -> f32 {
        let mut seed = 7u32;
        move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32
        }
    }

    #[test]
    fn it_wanders_over_all_the_country_it_can_get_to() {
        // 400 m across, with a river down the middle
        let ways = Ways::new(Vec2::splat(-200.0), Vec2::splat(200.0), 2.0, |p| (p.x - 20.0).abs() > 6.0);
        let (mut wander, mut pick, mut at) = (Wander::default(), dice(), Vec2::new(-100.0, 0.0));
        let (mut low, mut high) = (at, at);
        for _ in 0..40 {
            let way = wander.next(&ways, at, [30.0, 90.0], &mut pick);
            let mut last = at;
            for &p in &way {
                assert!(ways.clear(last, p), "through the river from {last} to {p}");
                last = p;
            }
            assert!(!way.is_empty() && last.x < 14.0);
            at = last;
            (low, high) = (low.min(at), high.max(at));
        }
        assert!((high - low).cmpgt(Vec2::new(150.0, 300.0)).all(), "only from {low} to {high}");
    }

    #[test]
    fn one_that_hides_runs_to_where_it_is_not_seen() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(64, 2.0, |_, _| 0.0));
        for x in [-8.0, 6.0] {
            world.add_solid("hut", SharedShape::cuboid(3.0, 2.0, 0.5), At::from_translation(Vec3::new(x, 2.0, 14.0)));
        }
        world.step(&crate::Input::default());
        let ways = Ways::new(Vec2::splat(-60.0), Vec2::splat(60.0), 1.0, |p| world.first_hit(Vec3::new(p.x, 5.0, p.y), Vec3::NEG_Y, 4.0).is_none());
        let (mut pick, threat) = (dice(), Vec2::new(0.0, -10.0));
        let flight = Flight { far: [12.0, 26.0], hides: 30.0, swerves: 2.0 };
        for _ in 0..10 {
            let way = world.refuge("fox", &ways, Vec2::ZERO, threat, flight, &mut pick);
            let end = *way.last().expect("a way out");
            let to = Vec3::new(end.x, 0.35, end.y) - Vec3::new(threat.x, 1.6, threat.y);
            assert!(world.first_hit(Vec3::new(threat.x, 1.6, threat.y), to, to.length()).is_some_and(|h| h.0 == "hut"), "seen at {end}");
            assert!(way.iter().all(|p| p.distance(threat) > 5.0));
        }
    }

    #[test]
    fn small_ones_trot_and_run_where_large_ones_still_walk() {
        let gait = |v: f32, hip: f32| Gait::at(v, hip, false, Pace::Walk).pace;
        assert_eq!((gait(0.8, 0.3), gait(1.6, 0.3), gait(4.0, 0.3)), (Pace::Walk, Pace::Trot, Pace::Run));
        assert_eq!((gait(1.6, 1.1), gait(3.0, 1.1), gait(5.5, 1.1)), (Pace::Walk, Pace::Trot, Pace::Run));
        // and one at the line does not change at every step
        let line = 0.62 * (9.81f32 * 0.3).sqrt();
        assert_eq!(Gait::at(line * 0.95, 0.3, false, Pace::Trot).pace, Pace::Trot);
        // the faster, the less each foot is down
        let mut last = 1.0;
        for v in [0.3, 1.0, 1.8, 2.4, 3.0, 5.0, 8.0] {
            let duty = Gait::at(v, 0.3, true, Pace::Walk).duty;
            assert!(duty < last, "{v}: {duty}");
            last = duty;
        }
    }

    #[test]
    fn it_warns_then_attacks_and_calms_down() {
        let mut cow = Patience::new(0.05);
        assert_eq!(cow.step(0.1), Humour::Calm);
        cow.provoke(0.5);
        assert_eq!(cow.step(0.1), Humour::Warns);
        cow.provoke(0.6);
        assert_eq!(cow.step(0.1), Humour::Attacks);
        cow.vent(0.6);
        assert_eq!(cow.step(0.1), Humour::Warns);
        assert_eq!(cow.step(10.0), Humour::Calm);
    }
}
