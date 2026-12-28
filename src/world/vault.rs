//! A jump at something that stands in the way: a fence, a low wall, a log, a table. The engine finds
//! its top edge and how thick it is, and by those takes the jumper over it, or up on to it; one who
//! comes down on a rail in the air catches it, or balances there a moment and drops off. The way is
//! looked at beforehand, so that nobody is taken through anything, and where there is no way the jump
//! is a plain one. While it lasts the walker's capsule is a tucked one that passes over the top. A
//! game poses them by `World::vault`: what is held stays where it is in the world.

use super::*;

/// What is lower than this is walked up or jumped as it is; metres over the feet.
const LOW: f32 = 0.42;
/// Up to so high it is stepped over with no hand on it, up to the second a hand and the legs swung
/// over, and up to the last one hauls oneself up.
const HIGH: [f32; 3] = [0.62, 1.48, 2.15];
/// The most a jump can miss an edge by and still be caught in the air.
const CATCH: f32 = 1.5;
/// Thicker than this it is got up on to, not over.
const THIN: f32 = 0.65;
/// How far off the middle of a body it can start, at a stand, and the seconds of a run added to it.
const REACH: f32 = 0.7;
const LEAD: f32 = 0.42;
/// The tucked body: half its length without the ends, and its radius.
const HALF: f32 = 0.1;
const ROUND: f32 = 0.23;
/// How far before and past it the middle of the body goes up and comes down.
const OFF: f32 = 0.31;
/// Nobody jumps over what has a drop like this behind it, metres from its top.
const DROP: f32 = 2.6;
/// A fall faster than this is not caught.
const FAST: f32 = -7.5;
/// Loose things under this many kilograms give way instead.
const HEAVY: f32 = 60.0;
/// Seconds of balancing on a rail.
const SWAYS: f32 = 0.55;
/// The middle of a standing body over its feet.
const STANDS: f32 = 0.9 + HOVER;

/// How something is got over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    /// Over something low, with no hand on it, or up on to it with a foot.
    Step,
    /// A hand on the top and the legs swung over.
    Vault,
    /// Pulled up by the hands, over the top low, and down on the other side.
    Climb,
    /// Up on to it, to stand there.
    Mantle,
    /// Caught in the air and got over from there.
    Catch,
    /// Come down on: a moment's balance on it, and off.
    Perch,
}

/// Somebody on their way over something, for a game to pose them by.
#[derive(Clone, Copy, Debug)]
pub struct Vault {
    pub how: Over,
    /// How far they are: 0 to 1 coming up to it, to 2 going across the top, to 3 coming down.
    pub gone: f32,
    /// The way they go, over the ground.
    pub way: Vec3,
    /// The near edge of the top, where they cross it, and how far it is across there.
    pub edge: Vec3,
    pub thick: f32,
    /// How high the top is over where their feet were as they began.
    pub high: f32,
    /// Where a hand rests on the top, left and right.
    pub hands: [Vec3; 2],
    /// Where the feet come down.
    pub to: Vec3,
    /// Metres a second they came at it with.
    pub speed: f32,
    t: f32,
    ends: [f32; 3],
    /// The middle of the body at the four ends of the three parts, and how fast it goes there.
    at: [Vec3; 4],
    go: [Vec3; 4],
}

impl Vault {
    fn place(&self, t: f32) -> Vec3 {
        let k = (0..2).find(|&k| t < self.ends[k]).unwrap_or(2);
        let begun = if k == 0 { 0.0 } else { self.ends[k - 1] };
        let long = self.ends[k] - begun;
        let s = ((t - begun) / long).clamp(0.0, 1.0);
        let (s2, s3) = (s * s, s * s * s);
        self.at[k] * (2.0 * s3 - 3.0 * s2 + 1.0)
            + self.go[k] * long * (s3 - 2.0 * s2 + s)
            + self.at[k + 1] * (3.0 * s2 - 2.0 * s3)
            + self.go[k + 1] * long * (s3 - s2)
    }

    /// Whether this limb is a hand on the top.
    pub(super) fn holds(&self, (a, b, _): (Vec3, Vec3, f32)) -> bool {
        self.hands.iter().any(|hand| a.distance(*hand) < 0.22 && b.distance(*hand) < 0.22)
    }

    fn told(&mut self) {
        let k = (0..2).find(|&k| self.t < self.ends[k]).unwrap_or(2);
        let begun = if k == 0 { 0.0 } else { self.ends[k - 1] };
        self.gone = k as f32 + ((self.t - begun) / (self.ends[k] - begun)).clamp(0.0, 1.0);
    }
}

/// The top of what stands in the way.
struct Lip {
    /// The near edge, the way square over it, how high the highest of it is where a body passes, and
    /// how far it is across.
    edge: Vec3,
    way: Vec3,
    top: f32,
    thick: f32,
    hands: [Vec3; 2],
}

fn flat(v: Vec3) -> Vec3 {
    Vec3::new(v.x, 0.0, v.z)
}

fn right_of(way: Vec3) -> Vec3 {
    Vec3::new(-way.z, 0.0, way.x)
}

impl World {
    /// How a walker is getting over something, while they are.
    pub fn vault(&self, name: &str) -> Option<&Vault> {
        self.walker(name)?.vault.as_ref()
    }

    /// Whether one can get over or on to this: it stays where it is, and is not the ground.
    pub(in crate::world) fn stands_firm(&self, c: ColliderHandle, co: &Collider) -> bool {
        if co.is_sensor() || !co.is_enabled() || Some(co.user_data as usize) == self.ground || self.is_walker(c) || self.in_hands(co) {
            return false;
        }
        let Some(body) = co.parent().and_then(|b| self.physics.bodies.get(b)) else { return true };
        let hinged = self.hinges.iter().any(|h| Some(h.body) == co.parent());
        let slow = body.linvel().length() < 0.3 && body.angvel().length() < 0.3;
        !body.is_dynamic() || slow && (hinged || body.mass() > HEAVY)
    }

    /// Metres that the body of a walker, as `set_limbs` was last told it, is inside what stands firm,
    /// a hand that is on the top of something they are getting over aside.
    pub fn limbs_in(&self, name: &str) -> f32 {
        let Some(w) = self.walker(name) else { return 0.0 };
        let middle = self.physics.bodies[w.body].translation();
        let firm = |c: ColliderHandle, co: &Collider| self.stands_firm(c, co);
        let queries = self.physics.query_pipeline_with_filter(QueryFilter::default().predicate(&firm));
        let dispatcher = self.physics.narrow_phase.query_dispatcher();
        let limbs = w.soft.iter().map(|&(a, b, r)| (a + middle, b + middle, r));
        limbs
            .filter(|&limb| !w.vault.is_some_and(|v| v.holds(limb)))
            .flat_map(|(a, b, r)| {
                // (they are told as thick as leaves give way to)
                let limb = Capsule::new(a, b, r * 0.6);
                let met = queries.intersect_shape(Pose::IDENTITY, &limb).map(|(_, co)| {
                    let touch = dispatcher.contact(co.position(), &limb, co.shape(), 0.0).ok().flatten();
                    touch.map_or(0.0, |touch| -touch.dist)
                });
                met.collect::<Vec<_>>()
            })
            .fold(0.0, f32::max)
    }

    /// The first firm thing along a ray.
    fn firm(&self, from: Vec3, way: Vec3, reach: f32) -> Option<f32> {
        let firm = |c: ColliderHandle, co: &Collider| self.stands_firm(c, co);
        self.physics.cast_ray(&Ray::new(from, way), reach, true, QueryFilter::default().predicate(&firm)).map(|hit| hit.1)
    }

    /// How high the firm thing at this place reaches, looked for between two heights.
    fn top_at(&self, at: Vec3, from: f32, down: f32) -> Option<f32> {
        self.firm(Vec3::new(at.x, from, at.z), -Vec3::Y, from - down).map(|far| from - far)
    }

    /// The edge before one with these feet who goes `dir`, no further off than `reach`, its top no
    /// more than `most` over them.
    fn lip(&self, feet: Vec3, dir: Vec3, reach: f32, most: f32) -> Option<Lip> {
        // what is met first, at whatever height: a rail is a hand high
        let rays = ((most - LOW) / 0.09) as i32;
        let (first, high) = (0..=rays)
            .filter_map(|k| {
                let y = feet.y + LOW - 0.04 + k as f32 * 0.09;
                Some((self.firm(Vec3::new(feet.x, y, feet.z), dir, reach)?, y))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        // which way it faces: how much further off it is to one side than to the other
        let aside = right_of(dir);
        let off = |by: f32| self.firm(Vec3::new(feet.x, high, feet.z) + aside * by, dir, first + 0.5);
        // (the middle one of all the slopes from one to another: a post before the rails is no corner)
        let seen: Vec<(f32, f32)> = (-3..=3).filter_map(|k| Some((k as f32 * 0.1, off(k as f32 * 0.1)?))).collect();
        let mut leans: Vec<f32> = (0..seen.len())
            .flat_map(|a| (a + 1..seen.len()).map(move |b| (a, b)))
            .map(|(a, b)| (seen[b].1 - seen[a].1) / (seen[b].0 - seen[a].0))
            .collect();
        leans.sort_by(f32::total_cmp);
        let lean = leans.get(leans.len() / 2).copied().unwrap_or(0.0);
        let way = (dir - aside * lean).normalize();
        if way.dot(dir) < 0.5 {
            return None;
        }
        let met = Vec3::new(feet.x, 0.0, feet.z) + dir * first;
        let (up, down) = (feet.y + most + 0.12, feet.y + 0.3);
        let top_of = |by: f32, along: f32| self.top_at(met + right_of(way) * by + way * along, up, down).unwrap_or(f32::MIN);
        // along the line gone, and a shoulder's width each side, where a post may be higher
        let (mut last, mut top, mut middle) = (0.0, f32::MIN, f32::MIN);
        let mut gap = 0.0;
        for k in 0..=((THIN + 0.1) / 0.02) as i32 {
            let along = 0.01 + k as f32 * 0.02;
            let here = [-0.24, 0.0, 0.24].map(|by| top_of(by, along));
            let highest = here.into_iter().fold(f32::MIN, f32::max);
            if highest - feet.y < LOW {
                gap += 0.02;
                if gap > 0.12 {
                    break;
                }
                continue;
            }
            (gap, last) = (0.0, along);
            top = top.max(highest);
            middle = middle.max(here[1]);
        }
        // (over the feet of one in the air it can be lower)
        if middle == f32::MIN || top - feet.y > most {
            return None;
        }
        let edge = Vec3::new(met.x, middle, met.z);
        // how far across the top is there, to its middle, and how high: a rail is thinner than the post it is nailed to,
        // which may stand before it
        let over = |by: f32| {
            let tops = (-12..=(last.min(0.2) / 0.01) as i32).map(|k| 0.005 + k as f32 * 0.01).map(|along| (along, top_of(by, along)));
            let on: Vec<(f32, f32)> = tops.filter(|t| (t.1 - middle).abs() < 0.2).collect();
            let (first, end) = (on.first()?.0, on.last()?.0);
            Some((((first + end) * 0.5).min(first + 0.07), on.iter().map(|t| t.1).fold(f32::MIN, f32::max)))
        };
        // a shoulder's width out, or as near to that as the top is level for the breadth of a hand: one laid on a
        // rail close by a post would be in the post
        let hand = |side: f32| {
            let level = |by: f32| {
                let ys = [-0.07, 0.0, 0.07].map(|more| over(by * side + more).map_or(f32::MIN, |o| o.1));
                ys[1] > f32::MIN && ys.iter().all(|y| (y - ys[1]).abs() < 0.03)
            };
            let by = side * [0.21, 0.24, 0.18, 0.27, 0.15, 0.3, 0.12, 0.33, 0.09, 0.36].into_iter().find(|&by| level(by)).unwrap_or(0.21);
            let (along, y) = over(by).unwrap_or(((last * 0.5).min(0.07), middle));
            (edge + right_of(way) * by + way * along).with_y(y)
        };
        Some(Lip { edge, way, top, thick: last, hands: [hand(-1.0), hand(1.0)] })
    }

    /// What there is to stand on below a point. A ray down a seam of the ground can slip through it,
    /// so the ground is asked its height besides.
    fn floor_at(&self, from: Vec3) -> Option<f32> {
        let ground = self.height_at(from.x, from.z).filter(|&y| y < from.y);
        self.floor_below(from).into_iter().chain(ground).reduce(f32::max)
    }

    /// Whether the tucked body has room with its middle there.
    fn tucks(&self, i: usize, at: Vec3) -> bool {
        let stays = |_: ColliderHandle, c: &Collider| {
            c.parent().is_none_or(|b| {
                let body = &self.physics.bodies[b];
                !body.is_dynamic() || body.mass() > HEAVY || self.hinges.iter().any(|h| h.body == b)
            })
        };
        let filter = QueryFilter::default().exclude_rigid_body(self.walkers[i].body).exclude_sensors().predicate(&stays);
        let over = self.height_at(at.x, at.z).is_none_or(|ground| at.y - ground > HALF + ROUND);
        let shape = Capsule::new(Vec3::Y * -HALF, Vec3::Y * HALF, ROUND - 0.01);
        over && self.physics.query_pipeline_with_filter(filter).intersect_shape(Pose::from_translation(at), &shape).next().is_none()
    }

    /// Whether one can stand with their feet there, nobody else about.
    fn lands(&self, i: usize, feet: Vec3) -> bool {
        let apart = |w: &Walker| flat(self.feet_of(w) - feet).length() > 0.62 || (self.feet_of(w).y - feet.y).abs() > 1.7;
        self.walkers.iter().enumerate().all(|(j, w)| j == i || apart(w)) && self.fits(i, 0.6, Pose::from_translation(feet + Vec3::Y * STANDS))
    }

    /// The way over what is before walker `i`, if there is one.
    fn way_over(&self, i: usize, dir: Vec3, reach: f32, caught: bool) -> Option<Vault> {
        let w = &self.walkers[i];
        let from = self.physics.bodies[w.body].translation();
        let feet = from - Vec3::Y * STANDS;
        // (slantwise it is further along the way they look)
        let lip = self.lip(feet, dir, reach * 1.45, if caught { CATCH } else { HIGH[2] })?;
        let (way, high) = (lip.way, lip.top - feet.y);
        let speed = w.speed.min(5.0);
        let before = flat(lip.edge - from).dot(way);
        if before > reach {
            return None;
        }
        // on to it, if there is somewhere to stand, or over
        let on = lip.edge + way * 0.36;
        let on = Vec3::new(on.x, self.floor_at(Vec3::new(on.x, lip.top + 0.3, on.z))?, on.z);
        let up = lip.thick > THIN && (on.y - lip.top).abs() < 0.3;
        if lip.thick > THIN && !up {
            return None;
        }
        let how = match high {
            _ if caught => Over::Catch,
            h if h < HIGH[0] => Over::Step,
            _ if up => Over::Mantle,
            h if h < HIGH[1] => Over::Vault,
            _ => Over::Climb,
        };
        // how high the middle of the body passes over the top, how long it takes to get up there, and
        // how fast it goes across
        let run = ((speed - 1.0) / 3.0).clamp(0.0, 1.0);
        let (over, rises, pace) = match how {
            Over::Step => (0.58, 0.26, speed.clamp(1.8, 4.4)),
            Over::Vault => (0.56, 0.46 - 0.16 * run, speed.clamp(1.5, 3.6)),
            Over::Mantle => (0.72, 0.5 + 0.55 * (high - 0.6).max(0.0), 1.6),
            Over::Climb => (0.5, 0.5 + 0.5 * (high - 0.6).max(0.0), 1.2),
            _ => (0.5, 0.3 + 0.3 * high.max(0.0), speed.clamp(1.2, 2.4)),
        };
        let level = Vec3::Y * (lip.top + over);
        let line = |along: f32| flat(lip.edge) + way * along + level;
        let near = before.clamp(0.0, OFF);
        let first = line(-near);
        let taken = 2.0 * (before - near) / (speed + pace);
        let rises = rises.max(taken);
        // (who hauls themselves up does not spring there)
        let springs = if matches!(how, Over::Mantle | Over::Climb) { 1.4 } else { 2.0 };
        let start = if caught { w.fall } else { springs * (first.y - from.y) / rises };
        let ahead = dir * speed;
        let mut vault = Vault {
            how, gone: 0.0, way, edge: lip.edge, thick: lip.thick, high, hands: lip.hands, to: on, speed, t: 0.0,
            ends: [0.0; 3], at: [from, first, first, first], go: [ahead + Vec3::Y * start, way * pace, way * pace, Vec3::ZERO],
        };
        if up {
            let there = flat(on) + level;
            let across = 2.0 * flat(there - first).length() / pace;
            (vault.at[2], vault.at[3]) = (there, on + Vec3::Y * STANDS);
            vault.go[2] = way * 0.2;
            vault.ends = [rises, rises + across, rises + across + 0.34];
            vault.settle();
            return self.way_is_clear(i, &vault).then_some(vault);
        }
        vault.at[2] = line(lip.thick + OFF);
        let across = flat(vault.at[2] - first).length() / pace;
        [0.9, 0.6, 0.3, 0.1].into_iter().find_map(|far| {
            let floor = |along: f32| {
                let p = line(lip.thick + OFF + along);
                Some(Vec3::new(p.x, self.floor_at(p)?, p.z))
            };
            let drop = |to: Vec3| vault.at[2].y - STANDS - to.y;
            let falls = |to: Vec3| (2.0 * drop(to).max(0.0) / 9.81).sqrt().max(0.26);
            let to = floor((falls(floor(0.4)?) * pace * far).max(0.06))?;
            if lip.top - to.y > DROP || drop(to) < 0.0 {
                return None;
            }
            let mut vault = Vault { to, ..vault };
            vault.at[3] = to + Vec3::Y * STANDS;
            vault.ends = [rises, rises + across, rises + across + falls(to)];
            let on = flat(vault.at[3] - vault.at[2]) / falls(to);
            vault.go[3] = on - Vec3::Y * 2.0 * drop(to) / falls(to);
            vault.settle();
            self.way_is_clear(i, &vault).then_some(vault)
        })
    }

    /// Whether nothing is in the way of it, and there is room at the end.
    fn way_is_clear(&self, i: usize, vault: &Vault) -> bool {
        let steps = (vault.ends[2] / 0.03) as usize;
        // (it is in reach of what it starts beside)
        let from = (vault.ends[0] * 0.3 / 0.03) as usize;
        self.lands(i, vault.to) && (from..steps).all(|k| self.tucks(i, vault.place(k as f32 * 0.03)))
    }

    /// The rail that one who is coming down, or stands on nearly nothing, has under them: a point of
    /// its top, and the way off it.
    fn rail_under(&self, feet: Vec3, facing: f32) -> Option<(Vec3, Vec3)> {
        let ahead = Vec3::new(facing.sin(), 0.0, facing.cos());
        let (up, down) = (feet.y + 0.35, feet.y - 0.12);
        // on a floor there is something all round them
        let round = [ahead, -ahead, right_of(ahead), -right_of(ahead)];
        if round.into_iter().filter(|&way| self.top_at(feet + way * 0.25, up, down).is_some()).count() > 2 {
            return None;
        }
        // the way across it is the one in which it is soonest left
        (0..4)
            .filter_map(|k| {
                let way = Quat::from_rotation_y(k as f32 * std::f32::consts::FRAC_PI_4) * ahead;
                let on = |j: i32| self.top_at(feet + way * j as f32 * 0.025, up, down);
                let held: Vec<i32> = (-9..=9).filter(|&j| on(j).is_some()).collect();
                let (&a, &b) = (held.first()?, held.last()?);
                let wide = (b - a) as f32 * 0.025;
                if a == -9 || b == 9 || wide > 0.17 {
                    return None;
                }
                let middle = feet + way * (a + b) as f32 * 0.0125;
                let low = |by: f32| self.floor_at(middle + way * by + Vec3::Y * 0.3).is_some_and(|y| y < feet.y - LOW);
                let top = on((a + b).div_euclid(2))?;
                (low(0.35) && low(-0.35)).then_some((wide, Vec3::new(middle.x, top, middle.z), way))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, at, way)| (at, way))
    }

    /// Down on a rail: a moment on it, and off to whichever side there is room, for choice the way
    /// they face.
    fn balance(&self, i: usize) -> Option<Vault> {
        let w = &self.walkers[i];
        let from = self.physics.bodies[w.body].translation();
        let (rail, way) = self.rail_under(from - Vec3::Y * STANDS, w.facing)?;
        let on = rail + Vec3::Y * 0.66;
        [(1.0, 0.5), (-1.0, 0.5), (1.0, 0.75), (-1.0, 0.75)].into_iter().find_map(|(side, far)| {
            let way = way * side;
            let there = on + way * far;
            let to = Vec3::new(there.x, self.floor_at(there)?, there.z);
            let drop = on.y - STANDS - to.y;
            if rail.y - to.y > DROP || drop < 0.0 {
                return None;
            }
            let falls = (2.0 * drop / 9.81).sqrt().max(0.3);
            let aside = right_of(way) * 0.2;
            let vault = Vault {
                how: Over::Perch, gone: 0.0, way, edge: rail, thick: 0.0, high: 0.0, hands: [rail - aside, rail + aside], to, speed: 0.0, t: 0.0,
                ends: [0.2, 0.2 + SWAYS, 0.2 + SWAYS + falls],
                at: [from, on, on, to + Vec3::Y * STANDS],
                go: [Vec3::Y * w.fall.max(-2.0), Vec3::ZERO, Vec3::ZERO, way * far / falls - Vec3::Y * 2.0 * drop / falls],
            };
            // (they are on it: only the way off is looked at)
            let clear = (1..8).all(|k| self.tucks(i, vault.place(vault.ends[1] + falls * k as f32 / 8.0)));
            (clear && self.lands(i, to)).then_some(vault)
        })
    }

    /// If walker `i` jumps at something they can get over, comes down on it or is on the way over it,
    /// move them: true if so, and they do not walk.
    pub(super) fn get_over(&mut self, i: usize, order: &Steer) -> bool {
        let w = &self.walkers[i];
        if w.vault.is_none() {
            let aloft = !w.grounded && w.fall < 0.0 && w.fall > FAST;
            let jumps = order.jump && w.grounded;
            // (one that walks light keeps to the terrain, and is not looked under for a rail)
            let still = !w.light && w.grounded && w.speed < 0.3 && flat(order.go) == Vec3::ZERO;
            if !jumps && !aloft && !still || w.climbing.is_some() || w.loose.0 > 0.0 || self.riding(&w.name).is_some() {
                return false;
            }
            let feet = self.feet_of(w);
            if self.water_depth(feet) > 0.8 || self.load(&w.name).is_some_and(|(_, heavy)| heavy > 6.0) {
                return false;
            }
            let facing = Vec3::new(w.facing.sin(), 0.0, w.facing.cos());
            let dir = flat(order.go).try_normalize().unwrap_or(facing);
            let found = if jumps {
                self.way_over(i, dir, REACH + w.speed * LEAD, false)
            } else {
                // (now and then is enough for one who stands)
                let looks = aloft || (self.frame + i as u64) % 8 == 0;
                let perched = looks.then(|| self.balance(i)).flatten();
                perched.or_else(|| aloft.then(|| self.way_over(i, dir, 0.48, true)).flatten())
            };
            let Some(vault) = found else { return false };
            self.shape(i, SharedShape::capsule_y(HALF, ROUND), Pose::IDENTITY);
            self.walkers[i].vault = Some(vault);
        }
        let mut vault = self.walkers[i].vault.expect("set above");
        let was = vault.place(vault.t);
        vault.t += DT;
        vault.told();
        let (next, done) = (vault.place(vault.t), vault.t >= vault.ends[2]);
        let went = (next - was) / DT;
        let body = self.walkers[i].body;
        let w = &mut self.walkers[i];
        (w.velocity, w.speed) = (flat(went), flat(went).length());
        (w.grounded, w.fall) = (done, if done { 0.0 } else { went.y });
        let turn = (vault.way.x.atan2(vault.way.z) - w.facing + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU);
        w.facing += (turn - std::f32::consts::PI) * (12.0 * DT).min(1.0);
        w.vault = (!done).then_some(vault);
        self.physics.bodies[body].set_next_kinematic_translation(next);
        if done {
            self.stand_up(i, next);
        }
        true
    }

    /// The capsule one walks in again, at `at`.
    fn stand_up(&mut self, i: usize, at: Vec3) {
        self.shape(i, SharedShape::capsule_y(0.6, 0.3), Pose::IDENTITY);
        let collider = self.walkers[i].collider;
        self.physics.colliders[collider].set_position(Pose::from_translation(at));
    }

    /// Whatever they were getting over, they no longer are.
    pub(super) fn end_vault(&mut self, name: &str) {
        if let Some(i) = self.walkers.iter().position(|w| w.name == name && w.vault.is_some()) {
            self.walkers[i].vault = None;
            let at = self.physics.bodies[self.walkers[i].body].translation();
            self.stand_up(i, at);
        }
    }
}

impl Vault {
    /// No part of it swings back or past its end: the speeds along the ground are kept to what the
    /// distances allow.
    fn settle(&mut self) {
        let long = [self.ends[0], self.ends[1] - self.ends[0], self.ends[2] - self.ends[1]];
        for k in 0..4usize {
            let most = |j: usize| flat(self.at[j + 1] - self.at[j]).length() * 3.0 / long[j].max(0.01);
            let least = [k.checked_sub(1).map(most), (k < 3).then(|| most(k))].into_iter().flatten().fold(f32::MAX, f32::min);
            let along = flat(self.go[k]).clamp_length_max(least);
            self.go[k] = Vec3::new(along.x, self.go[k].y, along.z);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUN: Input = Input { forward: 1.0, run: true, ..NONE };
    const NONE: Input = Input { forward: 0.0, right: 0.0, turn: 0.0, look: 0.0, run: false, jump: false, dive: false };

    /// Level ground, somebody at the middle looking along z, and what `build` puts up.
    fn field(build: impl Fn(&mut World)) -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(64, 1.0, |_, _| 0.0));
        world.add_player(Vec3::ZERO, 0.0);
        world.set_speeds("player", 1.8, 4.8, 4.5);
        build(&mut world);
        (0..10).for_each(|_| world.step(&NONE));
        world
    }

    /// A rail fence across the way at `z`: posts a hand higher than its three rails.
    fn fence(world: &mut World, z: f32) {
        for k in -4..=4 {
            world.add_box(&format!("post{k}"), Vec3::new(k as f32 * 1.9, 0.64, z), Vec3::new(0.055, 0.64, 0.055), [1.0; 3], false);
        }
        for (k, y) in [0.42, 0.78, 1.12].into_iter().enumerate() {
            world.add_box(&format!("rail{k}"), Vec3::new(0.0, y, z + 0.07), Vec3::new(7.6, 0.055, 0.0175), [1.0; 3], false);
        }
    }

    /// Goes at it for `lead` steps, jumps, and keeps on for the rest of 200: how it was got over, and
    /// where they end. The body is in nothing all the while.
    fn jump(world: &mut World, lead: usize, input: Input) -> (Option<Over>, Vec3) {
        let mut how = None;
        for k in 0..200 {
            world.step(&Input { jump: k == lead, ..input });
            how = how.or(world.vault("player").map(|v| v.how));
            assert!(world.how_far_in("player") < 0.02, "{} m in at step {k}", world.how_far_in("player"));
            if k > lead + 5 && world.vault("player").is_none() && how.is_some() {
                break;
            }
        }
        (0..30).for_each(|_| world.step(&NONE));
        let m = world.player_motion().unwrap();
        assert!(m.grounded && world.vault("player").is_none(), "left at {}", m.feet);
        (how, m.feet)
    }

    #[test]
    fn a_fence_is_vaulted_from_every_angle_and_at_every_pace() {
        for x in [0.0, 0.2, 0.5, 0.95, 1.85] {
            for degrees in [-40.0, -20.0, 0.0, 25.0, 45.0f32] {
                for (lead, input) in [(0, NONE), (0, RUN), (4, RUN), (30, Input { run: false, ..RUN })] {
                    let mut world = field(|w| fence(w, 1.0));
                    let away = if input.run && lead == 0 { 0.55 } else { 0.0 };
                    let feet = Vec3::new(x, 0.0, if input.forward == 0.0 { 0.55 } else { away });
                    world.move_thing("player", Pose::from_translation(feet));
                    world.camera.yaw = degrees.to_radians();
                    (0..3).for_each(|_| world.step(&NONE));
                    let (how, at) = jump(&mut world, lead, input);
                    assert!(how == Some(Over::Vault) && at.z > 1.3 && at.y < 0.05, "{how:?} from {x} at {degrees}, {lead} {}: {at}", input.run);
                }
            }
        }
    }

    #[test]
    fn a_hand_is_laid_on_the_rail_and_not_by_a_post() {
        for k in 0..16 {
            let x = 1.5 + k as f32 * 0.05;
            let mut world = field(|w| fence(w, 1.0));
            world.move_thing("player", Pose::from_translation(Vec3::new(x, 0.0, 0.55)));
            (0..3).for_each(|_| world.step(&NONE));
            let hands = (0..40).find_map(|k| {
                world.step(&Input { jump: k == 0, ..NONE });
                world.vault("player").map(|v| v.hands)
            });
            for hand in hands.expect("over it") {
                assert!((hand.x - 1.9).abs() > 0.055 + 0.06 && (hand.y - 1.175).abs() < 0.01, "from {x}: {hand}");
                assert!((0.08..0.4).contains(&(hand.x - x).abs()), "from {x}: {hand}");
            }
        }
    }

    #[test]
    fn it_is_got_over_by_its_height_and_thickness() {
        // half its height, half its thickness, how, and whether one ends up on it
        for (high, thick, how, on) in [
            (0.12, 0.1, None, false),
            (0.26, 0.15, Some(Over::Step), false),
            (0.27, 0.8, Some(Over::Step), true),
            (0.5, 0.2, Some(Over::Vault), false),
            (0.5, 1.0, Some(Over::Mantle), true),
            (0.85, 0.12, Some(Over::Climb), false),
            (0.95, 1.0, Some(Over::Mantle), true),
            (1.4, 0.2, None, false),
        ] {
            let mut world = field(|w| w.add_box("wall", Vec3::new(0.0, high, 1.0 + thick), Vec3::new(3.0, high, thick), [1.0; 3], false));
            world.move_thing("player", Pose::from_translation(Vec3::Z * 0.45));
            (0..3).for_each(|_| world.step(&NONE));
            let (found, at) = jump(&mut world, 0, NONE);
            assert_eq!(found, how, "{high} high, {thick} thick");
            if on {
                assert!((at.y - 2.0 * high).abs() < 0.05, "{high} high: ends at {at}");
            } else if how.is_some() {
                assert!(at.y < 0.05 && at.z > 1.0 + 2.0 * thick, "{high} high: ends at {at}");
            }
        }
    }

    #[test]
    fn where_there_is_no_room_a_jump_is_a_plain_one() {
        // a wall behind it, a roof low over it, a deep drop beyond it, somebody stood there
        let wall = |w: &mut World| w.add_box("wall", Vec3::new(0.0, 1.5, 1.55), Vec3::new(3.0, 1.5, 0.1), [1.0; 3], false);
        let roof = |w: &mut World| w.add_box("roof", Vec3::new(0.0, 1.95, 1.0), Vec3::new(3.0, 0.05, 2.0), [1.0; 3], false);
        for more in [&wall as &dyn Fn(&mut World), &roof] {
            let mut world = field(|w| {
                fence(w, 1.0);
                more(w);
            });
            world.move_thing("player", Pose::from_translation(Vec3::Z * 0.5));
            (0..3).for_each(|_| world.step(&NONE));
            let (how, at) = jump(&mut world, 0, NONE);
            assert!(how.is_none() && at.z < 0.8, "{how:?} {at}");
        }
    }

    #[test]
    fn one_who_is_knocked_down_on_the_way_over_is_no_longer_on_it() {
        let mut world = field(|w| fence(w, 1.0));
        world.move_thing("player", Pose::from_translation(Vec3::Z * 0.5));
        (0..18).for_each(|k| world.step(&Input { jump: k == 3, ..NONE }));
        assert!(world.vault("player").is_some());
        world.tumble("player", Vec3::new(1.0, 1.0, -2.0));
        (0..5).for_each(|_| world.step(&NONE));
        assert!(world.vault("player").is_none() && world.tumbling("player").is_some());
    }

    #[test]
    fn a_light_walker_standing_on_a_rail_is_not_looked_under() {
        for light in [false, true] {
            let mut world = field(|w| fence(w, 1.0));
            world.add_walker("one", Vec3::new(0.5, 0.0, -2.0), 0.0);
            if light {
                world.set_light("one");
            }
            let i = world.walkers.iter().position(|w| w.name == "one").expect("added");
            let body = world.walkers[i].body;
            world.physics.bodies[body].set_translation(Vec3::new(0.5, 1.175 + STANDS, 1.07), true);
            world.walkers[i].grounded = true;
            // a step on which one who stands looks about
            world.frame = 800 - i as u64;
            assert_eq!(world.get_over(i, &Steer::default()), !light, "light {light}");
        }
    }

    #[test]
    fn one_who_comes_down_on_a_rail_gets_off_it() {
        // straight down on it, a little before and behind, and into it from the air
        for z in [0.75, 0.9, 1.0, 1.07, 1.15, 1.3] {
            for high in [1.2, 1.6, 2.4] {
                let mut world = field(|w| fence(w, 1.0));
                world.move_thing("player", Pose::from_translation(Vec3::new(0.5, high, z)));
                let mut deepest = 0.0f32;
                for _ in 0..150 {
                    world.step(&NONE);
                    deepest = deepest.max(world.how_far_in("player"));
                }
                let m = world.player_motion().unwrap();
                assert!(m.grounded && m.feet.y < 0.05 && deepest < 0.03, "from {high} at {z}: {} and {deepest} in", m.feet);
            }
        }
    }
}
