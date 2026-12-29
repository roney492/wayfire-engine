//! Seeking somebody and answering for what they do: who is wanted (`Wanted`), from being seen at it until those
//! who look for them have lost them or have hold of them, and the way there for one who is after them
//! (`Seeker`). Who the pursuers are, what they do when they get there and what it costs are the game's.

use rapier3d::glamx::{Vec2, Vec3};

use crate::{DT, Ways, World};

/// Metres at which one is known who is in plain view, and at which they are noticed even from behind.
const SEES: f32 = 45.0;
const FEELS: f32 = 5.0;
/// How far about its middle a pursuer knows the ground, and how far from there it goes before it looks anew.
const KNOWN: f32 = 18.0;
const STALE: f32 = 9.0;
/// Seconds between two thoughts about the way.
const THINKS: f32 = 0.5;

fn flat(p: Vec3) -> Vec2 {
    Vec2::new(p.x, p.z)
}

impl World {
    /// Whether one whose eyes are at `eye`, and who faces `yaw`, has somebody at `at` in view: near enough,
    /// not behind them, and nothing solid between but what is right by the one looked at, as a car's door is.
    pub fn catches_sight(&self, eye: Vec3, yaw: f32, at: Vec3) -> bool {
        let line = at - eye;
        let far = line.length();
        let ahead = Vec2::new(yaw.sin(), yaw.cos()).dot(flat(line).normalize_or_zero()) > -0.1;
        far < SEES && (ahead || far < FEELS) && self.first_hit(eye, line, far).is_none_or(|(_, met)| far - met < 1.8)
    }
}

/// What has just come of it for one who may be wanted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    Wanted,
    /// Nobody has seen them for long enough.
    Lost,
    /// Somebody has had hold of them for long enough.
    Caught,
}

/// Whether somebody is wanted, how badly, and where they were last seen.
pub struct Wanted {
    /// Seconds out of sight after which they are let go, and that a pursuer has to be by them to have them.
    pub forgets: f32,
    pub holds: f32,
    /// How near a pursuer has to be for that, and how fast they may go and still be held, in metres a second.
    pub reach: f32,
    pub slow: f32,
    how_badly: f32,
    seen: Vec3,
    unseen: f32,
    held: f32,
    new: bool,
}

impl Wanted {
    pub fn new(forgets: f32, holds: f32) -> Wanted {
        Wanted { forgets, holds, reach: 1.5, slow: 2.5, how_badly: 0.0, seen: Vec3::ZERO, unseen: 0.0, held: 0.0, new: false }
    }

    /// Somebody has seen them do something, there: it adds up.
    pub fn did(&mut self, how_bad: f32, at: Vec3) {
        self.new |= self.how_badly == 0.0;
        self.how_badly += how_bad;
        (self.seen, self.unseen) = (at, 0.0);
    }

    /// Nought for one who is not wanted.
    pub fn how_badly(&self) -> f32 {
        self.how_badly
    }

    /// Where to look for them, while they are wanted.
    pub fn last_seen(&self) -> Option<Vec3> {
        (self.how_badly > 0.0).then_some(self.seen)
    }

    /// Seconds since anybody has seen them, and how much of the time it takes to have them has gone by.
    pub fn unseen(&self) -> f32 {
        self.unseen
    }

    pub fn held(&self) -> f32 {
        (self.held / self.holds).min(1.0)
    }

    /// Nobody looks for them any more.
    pub fn drop(&mut self) {
        (self.how_badly, self.unseen, self.held, self.new) = (0.0, 0.0, 0.0, false);
    }

    /// A step of it. `at` is where they stand and `speed` how fast they go; `after` are those after them, by
    /// where they stand, which way they face and whether they are on foot, to lay hands on them.
    pub fn step(&mut self, world: &World, at: Vec3, speed: f32, after: &[(Vec3, f32, bool)]) -> Option<Turn> {
        if self.how_badly == 0.0 {
            return None;
        }
        if std::mem::take(&mut self.new) {
            return Some(Turn::Wanted);
        }
        let chest = Vec3::Y * 1.2;
        if after.iter().any(|&(p, yaw, _)| world.catches_sight(p + Vec3::Y * 1.55, yaw, at + chest)) {
            (self.seen, self.unseen) = (at, 0.0);
        } else {
            self.unseen += DT;
        }
        let by = |p: Vec3| flat(p).distance(flat(at)) < self.reach && (p.y - at.y).abs() < 1.2;
        let held = speed < self.slow && after.iter().any(|&(p, _, foot)| foot && by(p));
        self.held = if held { self.held + DT } else { (self.held - DT).max(0.0) };
        let turn = if self.held >= self.holds {
            Turn::Caught
        } else if self.unseen >= self.forgets {
            Turn::Lost
        } else {
            return None;
        };
        self.drop();
        Some(turn)
    }
}

/// The way for one on foot who is after somebody: straight at them while nothing is between, and else round what is.
#[derive(Default)]
pub struct Seeker {
    /// The ground it knows, and its middle.
    ways: Option<(Ways, Vec2)>,
    path: Vec<Vec2>,
    wait: f32,
}

impl Seeker {
    /// Which way to go from `here` to get to `to`, over the ground, or nought at it. Call it each step.
    pub fn step(&mut self, world: &World, here: Vec3, to: Vec3) -> Vec3 {
        let (from, goal) = (flat(here), flat(to));
        if from.distance(goal) < 0.2 {
            return Vec3::ZERO;
        }
        self.wait -= DT;
        if self.wait <= 0.0 {
            self.wait = THINKS;
            self.path = self.think(world, here, to);
        }
        while self.path.len() > 1 && self.path[0].distance(from) < 0.45 {
            self.path.remove(0);
        }
        // (it may have moved since)
        let next = if self.path.len() > 1 { self.path[0] } else { goal };
        let way = (next - from).normalize_or_zero();
        Vec3::new(way.x, 0.0, way.y)
    }

    fn think(&mut self, world: &World, here: Vec3, to: Vec3) -> Vec<Vec2> {
        let (from, goal) = (flat(here), flat(to));
        // as wide as they are, at the knee and at the chest
        let line = goal - from;
        let side = line.perp().normalize_or_zero() * 0.3;
        let far = line.length().min(KNOWN);
        let clear = [0.45, 1.2].into_iter().all(|high| [-1.0, 1.0].into_iter().all(|s| {
            let at = here + Vec3::new(side.x * s, high, side.y * s);
            world.first_hit(at, to - here, far).is_none()
        }));
        if clear {
            return vec![goal];
        }
        if self.ways.as_ref().is_none_or(|w| w.1.distance(from) > STALE) {
            let ground = |p: Vec2| {
                let y = world.floor_below(Vec3::new(p.x, here.y + 1.0, p.y))?;
                ((y - here.y).abs() < 1.6 + 0.35 * p.distance(from)).then_some(y)
            };
            self.ways = Some((world.ways(from - KNOWN, from + KNOWN, 0.3, 0.3, ground), from));
        }
        let (ways, middle) = self.ways.as_ref().expect("just made");
        // what is further off is made for as far as is known
        let off = goal - middle;
        let most = off.abs().max_element() / (KNOWN - 1.0);
        let end = if most > 1.0 { middle + off / most } else { goal };
        let mut path = ways.route(from, end);
        if most > 1.0 {
            path.push(goal);
        }
        path
    }
}

#[cfg(test)]
mod tests {
    use rapier3d::glamx::Mat4;
    use rapier3d::prelude::SharedShape;

    use super::*;
    use crate::{Pose, Terrain};

    /// Flat ground with a wall 12 m long across the way from the origin to +Z, 6 m off.
    fn walled() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(65, 1.0, |_, _| 0.0));
        let wall = world.add_mesh(crate::Mesh::cuboid(Vec3::new(6.0, 1.5, 0.15), [0.5; 3]));
        let at = Vec3::new(0.0, 1.5, 6.0);
        world.add_static("wall", wall, Mat4::from_translation(at), Some((SharedShape::cuboid(6.0, 1.5, 0.15), Pose::from_translation(at))));
        world.add_player(Vec3::new(0.0, 0.0, 12.0), 0.0);
        world.step(&crate::Input::default());
        world
    }

    #[test]
    fn a_pursuer_goes_round_what_is_in_the_way() {
        let world = walled();
        let (mut seeker, to) = (Seeker::default(), Vec3::new(0.0, 0.0, 12.0));
        let (mut at, mut gone, mut wide) = (Vec3::ZERO, 0.0, 0.0f32);
        while at.distance(to) > 0.6 && gone < 40.0 {
            at += seeker.step(&world, at, to) * 4.0 * DT;
            gone += 4.0 * DT;
            wide = wide.max(at.x.abs());
            assert!((at.z - 6.0).abs() > 0.3 || at.x.abs() > 6.0, "through the wall at {at}");
        }
        assert!(gone < 21.0 && wide > 6.0, "{gone} m by way of {wide}");
        // and straight at them once nothing is between
        let way = seeker.step(&world, Vec3::new(3.0, 0.0, 9.0), to);
        assert!(way.z > 0.0);
    }

    #[test]
    fn one_who_is_wanted_is_lost_out_of_sight_and_caught_within_reach() {
        let world = walled();
        let at = Vec3::new(0.0, 0.0, 12.0);
        let seconds = |wanted: &mut Wanted, speed: f32, after: &[(Vec3, f32, bool)]| {
            (1..2000).find_map(|k| wanted.step(&world, at, speed, after).filter(|t| *t != Turn::Wanted).map(|t| (t, k as f32 * DT)))
        };
        let mut wanted = Wanted::new(8.0, 1.0);
        // nobody looks for one who has done nothing
        assert_eq!(seconds(&mut wanted, 0.0, &[(at, 0.0, true)]), None);
        wanted.did(1.0, at);
        assert_eq!(wanted.step(&world, at, 0.0, &[]), Some(Turn::Wanted));
        // behind the wall they are out of sight
        let (turn, t) = seconds(&mut wanted, 0.0, &[(Vec3::ZERO, 0.0, true)]).expect("lost");
        assert!(turn == Turn::Lost && (t - 8.0).abs() < 0.1 && wanted.last_seen().is_none(), "{turn:?} after {t}");
        // in plain view they are not lost, nor held from there
        wanted.did(1.0, at);
        let near = at + Vec3::new(0.0, 0.0, 8.0);
        assert_eq!(seconds(&mut wanted, 0.0, &[(near, std::f32::consts::PI, true)]), None);
        assert!(wanted.last_seen() == Some(at) && wanted.how_badly() == 1.0);
        // nor by one who runs past, nor from a car, but by one who stands there
        let by = at + Vec3::X;
        assert_eq!(seconds(&mut wanted, 5.0, &[(by, 0.0, true)]), None);
        assert_eq!(seconds(&mut wanted, 0.0, &[(by, 0.0, false)]), None);
        let (turn, t) = seconds(&mut wanted, 0.0, &[(by, 0.0, true)]).expect("caught");
        assert!(turn == Turn::Caught && (t - 1.0).abs() < 0.1, "{turn:?} after {t}");
    }
}
