//! Birds: flocks that peck about, sit on branches and roofs, swim, soar, and are up and away when
//! somebody comes too near or something bangs. They are made and moved here, all in one mesh; a game
//! says what kinds there are, where each flock is at home and where it can come down, and plays the
//! sounds of what they do.
//!
//! ```ignore
//! let mut birds = Birds::new(7);
//! birds.spots.push(Spot::ground(world, meadow, 3.0, 8, 1).unwrap());
//! birds.spots.push(Spot::perch(vec![branch, other_branch]));
//! birds.flock(sparrow(), 8, meadow, 90.0);
//! birds.settle(world); // once, after the last flock
//! world.on_step(move |world| {
//!     for did in birds.step(world, &[]) { /* play a call, a flutter, a splash */ }
//! });
//! world.make_noise(at, 80.0); // a bang: all within 80 m are off
//! ```

use std::f32::consts::{PI, TAU};

use super::*;

/// Drawn no further off than this many times their span; the largest are seen from the furthest.
const SEEN: f32 = 420.0;
/// Drawn with a plainer body further off than so many times their length.
const PLAIN: f32 = 60.0;
/// Seconds a noise is heard for, in steps.
const HEARD: u64 = 2;
/// Metres one that flies looks ahead for what is in its way, and how often it looks, in steps.
const AHEAD: f32 = 11.0;
const LOOKS: usize = 6;
/// Seconds a dead one lies there, and until another has come in its place.
const LIES: f32 = 90.0;
const RETURNS: f32 = 300.0;
/// How dark it is that they go to roost and are quiet, by the clock.
const DUSK: f32 = 20.0;
const DAWN: f32 = 5.4;

/// A kind of bird. Lengths are in metres, of the whole bird; the other measures of its body are in
/// lengths of its trunk.
#[derive(Clone, Debug)]
pub struct Bird {
    pub name: String,
    /// The trunk from breast to tail, and the open wings from tip to tip.
    pub long: f32,
    pub span: f32,
    /// How thick the trunk is, and how long the neck, the bill, the tail and the legs are.
    pub fat: f32,
    pub neck: f32,
    pub bill: f32,
    pub tail: f32,
    pub legs: f32,
    /// How upright it sits, in radians.
    pub upright: f32,
    /// Colours of the back, the belly, the head, the wings and their ends, and the bill and legs.
    pub back: [f32; 3],
    pub belly: [f32; 3],
    pub head: [f32; 3],
    pub wing: [f32; 3],
    pub tips: [f32; 3],
    pub bare: [f32; 3],
    /// The colour of a cock's or a hen's comb and wattles, if it has them.
    pub comb: Option<[f32; 3]>,
    /// Metres a second in the air and on foot.
    pub flies: f32,
    pub walks: f32,
    /// It hops, both feet at once.
    pub hops: bool,
    /// Wingbeats a second, and the share of the way it holds its wings still.
    pub beats: f32,
    pub glides: f32,
    /// How high it goes on its way, in metres.
    pub high: f32,
    /// How near somebody walking may come, in metres; sooner for one who runs.
    pub wary: f32,
    /// Seconds between two calls of one bird.
    pub calls: f32,
    pub habit: Habit,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Habit {
    /// From the ground to a perch and back, all together.
    Flocks,
    /// From water to water.
    Swims,
    /// In wide circles high up, and never down.
    Soars,
    /// About a yard on foot; it can only flutter. It goes to its perch at night.
    Struts,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Ground,
    Perch,
    Water,
}

/// Somewhere a flock can come down: a seat for each bird.
#[derive(Clone, Debug)]
pub struct Spot {
    pub place: Place,
    pub seats: Vec<Vec3>,
    /// No longer there, as a branch is not when its tree is felled.
    pub gone: bool,
}

impl Spot {
    /// Seats on a branch, a ridge, a rail. Where each has something solid just under it, that is what
    /// it is set down on once the world is there, by `Birds::settle`.
    pub fn perch(seats: Vec<Vec3>) -> Spot {
        Spot { place: Place::Perch, seats, gone: false }
    }

    /// Open, level ground round `at`, `wide` metres each way, for `count`; none where there is not.
    pub fn ground(world: &World, at: Vec2, wide: f32, count: usize, seed: u64) -> Option<Spot> {
        let mut rng = Rng(seed ^ 0x5eed);
        let seats: Vec<Vec3> = (0..count * 8)
            .filter_map(|_| open_ground(world, at + Vec2::from_angle(rng.f() * TAU) * rng.f().sqrt() * wide))
            .take(count)
            .collect();
        (seats.len() == count).then_some(Spot { place: Place::Ground, seats, gone: false })
    }

    /// Open water round `at`, at least a hand deep.
    pub fn water(world: &World, at: Vec2, wide: f32, count: usize, seed: u64) -> Option<Spot> {
        let mut rng = Rng(seed ^ 0xd0c5);
        let level = world.water_level()?;
        let seats: Vec<Vec3> = (0..count * 8)
            .map(|_| at + Vec2::from_angle(rng.f() * TAU) * rng.f().sqrt() * wide)
            .filter(|p| afloat(world, *p))
            .map(|p| Vec3::new(p.x, level, p.y))
            .take(count)
            .collect();
        (seats.len() == count).then_some(Spot { place: Place::Water, seats, gone: false })
    }

    fn middle(&self) -> Vec3 {
        self.seats.iter().sum::<Vec3>() / self.seats.len().max(1) as f32
    }
}

fn afloat(world: &World, p: Vec2) -> bool {
    world.water_level().is_some_and(|level| world.height_at(p.x, p.y).is_some_and(|bed| bed < level - 0.25))
}

/// The ground at a point, if a bird can stand there and has the sky over it.
fn open_ground(world: &World, p: Vec2) -> Option<Vec3> {
    let y = world.height_at(p.x, p.y)?;
    let dry = world.water_level().is_none_or(|level| y > level + 0.05);
    let bare = world.first_hit(Vec3::new(p.x, y + 8.0, p.y), Vec3::NEG_Y, 9.0).is_some_and(|(_, far)| (far - 8.0).abs() < 0.12);
    (dry && bare && world.level_at(p.x, p.y) > 0.86).then_some(Vec3::new(p.x, y, p.y))
}

/// What one did in a step, for its sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Did {
    pub at: Vec3,
    /// The flock, by the number `flock` gave.
    pub flock: usize,
    pub what: Deed,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Deed {
    Calls,
    /// It called out in fright.
    Startled,
    TakesOff,
    /// Off the water or onto it.
    Splashes,
    /// Dead, it struck the ground.
    Drops,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Doing {
    /// Down at its seat or near it: where it walks or swims to, and the seconds it still looks about
    /// (over 0) or pecks (under 0).
    Down { to: Vec3, still: f32 },
    /// On its way to its seat, and for how long.
    Up { long: f32 },
    /// Shot, and falling.
    Falls,
    Lies { left: f32 },
    /// Not there, until as many seconds have gone.
    Gone { left: f32 },
}

#[derive(Clone, Debug)]
struct One {
    flock: usize,
    /// Which of the seats of a spot it takes.
    seat: usize,
    at: Vec3,
    velocity: Vec3,
    yaw: f32,
    pitch: f32,
    roll: f32,
    doing: Doing,
    /// Seconds until it goes up, once it has made up its mind to.
    leaves: Option<f32>,
    /// Where it swerves to, round what is in its way.
    swerve: Vec3,
    /// How open the wings are and how far through a beat; how much it beats them.
    open: f32,
    beat: f32,
    works: f32,
    /// How far it stands on its legs, bends down to peck, and turns its head.
    stands: f32,
    pecks: f32,
    looks: f32,
    look_to: f32,
    stride: f32,
    call: f32,
    /// Seconds a runner is still afraid, and what of.
    fear: f32,
    from: Vec3,
}

struct Flock {
    kind: usize,
    home: Vec3,
    range: f32,
    /// The spot it is at or on its way to, and the seconds until it thinks of another.
    spot: Option<usize>,
    stays: f32,
    /// The middle of the ring that one that soars goes round.
    ring: Vec3,
}

/// What each corner of a bird is of, and where on it.
#[derive(Clone, Copy)]
enum Part {
    Body,
    /// So far up the neck.
    Neck(f32),
    Head,
    /// How far out from the root to the tip, how far ahead when open, how much it hangs at the back, and
    /// which face; `at` and `normal` are as it lies shut.
    Wing { side: f32, along: f32, ahead: f32, sag: f32, face: f32 },
    /// So far down the leg.
    Leg { side: f32, down: f32 },
}

struct Corner {
    part: Part,
    at: Vec3,
    normal: Vec3,
    color: [f32; 3],
}

struct Rng(u64);

impl Rng {
    fn f(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((x ^ (x >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }

    fn range(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.f()
    }
}

/// All the birds of a world.
pub struct Birds {
    pub spots: Vec<Spot>,
    kinds: Vec<Bird>,
    /// Each flock's bird as seen from near, and plainer from afar.
    models: Vec<[(Vec<Corner>, Vec<u32>); 2]>,
    flocks: Vec<Flock>,
    birds: Vec<One>,
    /// Each flock's mesh as seen from near, and the plainer one: only one with a bird in it that shows is
    /// changed and sent to the card.
    meshes: Vec<[usize; 2]>,
    /// Which of its two models each bird was last drawn with.
    drawn: Vec<Option<usize>>,
    rng: Rng,
    clock: usize,
    /// Where those that frighten were at the last step, for how fast they come.
    were: Vec<Vec3>,
}

impl World {
    /// A loud noise at a place, as a shot, a crash or a tree coming down, that whatever lives within
    /// `far` metres takes fright at: birds do by themselves, and a game's animals can ask `noises`.
    pub fn make_noise(&mut self, at: Vec3, far: f32) {
        let frame = self.frame;
        self.noises.retain(|n| frame < n.2 + HEARD);
        self.noises.push((at, far, frame));
    }

    /// The noises of this step and the last: where, and how far off they are heard.
    pub fn noises(&self) -> impl Iterator<Item = (Vec3, f32)> + '_ {
        self.noises.iter().filter(|n| self.frame < n.2 + HEARD).map(|n| (n.0, n.1))
    }
}

fn turned(from: f32, to: f32) -> f32 {
    (to - from + PI).rem_euclid(TAU) - PI
}

fn eased(from: &mut f32, to: f32, rate: f32) {
    *from += (to - *from) * (rate * DT).min(1.0);
}

impl Birds {
    /// None yet. The same seed and the same world give the same birds.
    pub fn new(seed: u64) -> Birds {
        Birds { spots: Vec::new(), kinds: Vec::new(), models: Vec::new(), flocks: Vec::new(), birds: Vec::new(), meshes: Vec::new(), drawn: Vec::new(), rng: Rng(seed), clock: 0, were: Vec::new() }
    }

    /// `count` of a kind that keep within `range` metres of `home`. Gives the flock's number.
    pub fn flock(&mut self, kind: Bird, count: usize, home: Vec3, range: f32) -> usize {
        let flock = self.flocks.len();
        self.models.push([model(&kind, true), model(&kind, false)]);
        let calls = kind.calls;
        self.kinds.push(kind);
        self.flocks.push(Flock { kind: flock, home, range, spot: None, stays: 0.0, ring: home });
        for seat in 0..count {
            let call = self.rng.range(0.0, calls);
            self.birds.push(One {
                flock, seat, at: home, velocity: Vec3::ZERO, yaw: self.rng.range(-PI, PI), pitch: 0.0, roll: 0.0,
                doing: Doing::Down { to: home, still: self.rng.range(0.5, 4.0) }, leaves: None, swerve: Vec3::ZERO,
                open: 0.0, beat: self.rng.f() * TAU, works: 0.0, stands: 1.0, pecks: 0.0, looks: 0.0, look_to: 0.0, stride: 0.0,
                call, fear: 0.0, from: Vec3::ZERO,
            });
        }
        flock
    }

    /// Set the perches on what is under them, put each flock down at one of its spots, and make the
    /// meshes they are drawn with. Once, when the world and all the flocks are there.
    pub fn settle(&mut self, world: &mut World) {
        for spot in self.spots.iter_mut().filter(|s| s.place == Place::Perch) {
            for seat in &mut spot.seats {
                if let Some(y) = world.floor_below(*seat + Vec3::Y * 0.4).filter(|y| (y - seat.y).abs() < 0.4) {
                    seat.y = y;
                }
            }
        }
        for f in 0..self.flocks.len() {
            let habit = self.kinds[self.flocks[f].kind].habit;
            self.flocks[f].stays = self.rng.range(8.0, 45.0);
            self.flocks[f].spot = self.choose(world, f, None, &[], false);
            let (home, range, spot) = (self.flocks[f].home, self.flocks[f].range, self.flocks[f].spot);
            for i in 0..self.birds.len() {
                if self.birds[i].flock != f {
                    continue;
                }
                let at = match habit {
                    Habit::Soars => {
                        self.birds[i].doing = Doing::Up { long: 0.0 };
                        home + Vec3::Y * self.kinds[f].high
                    }
                    Habit::Struts => (0..40)
                        .find_map(|_| open_ground(world, Vec2::new(home.x, home.z) + Vec2::from_angle(self.rng.f() * TAU) * self.rng.f() * range))
                        .unwrap_or(home),
                    // with nowhere to go it is not there
                    _ => match spot {
                        Some(spot) => self.seat(spot, self.birds[i].seat),
                        None => {
                            self.birds[i].doing = Doing::Gone { left: f32::MAX };
                            home
                        }
                    },
                };
                let one = &mut self.birds[i];
                one.at = at;
                if let Doing::Down { to, .. } = &mut one.doing {
                    *to = at;
                }
            }
        }
        for f in 0..self.flocks.len() {
            let meshes = [0, 1].map(|i| {
                let (corners, faces) = &self.models[f][i];
                let (mut vertices, mut indices) = (Vec::new(), Vec::new());
                for _ in 0..self.size(f) {
                    indices.extend(faces.iter().map(|i| i + vertices.len() as u32));
                    vertices.extend(corners.iter().map(|c| Vertex { pos: [0.0; 3], normal: [0.0, 1.0, 0.0], color: c.color, uv: [0.0; 2] }));
                }
                let mesh = world.add_mesh(Mesh::new(vertices, indices, None));
                world.add_static(&format!("birds{f}_{i}"), mesh, Mat4::IDENTITY, None);
                mesh
            });
            self.meshes.push(meshes);
        }
        self.drawn = vec![None; self.birds.len()];
        self.draw(world);
    }

    fn seat(&self, spot: usize, seat: usize) -> Vec3 {
        let seats = &self.spots[spot].seats;
        seats[seat % seats.len()]
    }

    fn size(&self, flock: usize) -> usize {
        self.birds.iter().filter(|b| b.flock == flock).count()
    }

    /// A spot for a flock to go to: within its range, room for all, nobody near it or in it, and
    /// rather away from what it is afraid of. `roost` is only where it can spend the night.
    fn choose(&mut self, world: &World, flock: usize, from: Option<Vec3>, feared: &[(Vec3, f32)], roost: bool) -> Option<usize> {
        let (kind, f) = (&self.kinds[flock], &self.flocks[flock]);
        let count = self.size(flock);
        let at = f.spot.map_or(f.home, |s| self.spots[s].middle());
        let raining = world.weather.rain > 0.3;
        let mut best: Option<(f32, usize)> = None;
        for (i, spot) in self.spots.iter().enumerate() {
            let suits = match kind.habit {
                Habit::Flocks => spot.place == Place::Perch || spot.place == Place::Ground && !roost && !raining,
                Habit::Swims => spot.place == Place::Water,
                Habit::Soars => false,
                Habit::Struts => spot.place == Place::Perch && roost,
            };
            let taken = self.flocks.iter().enumerate().any(|(k, other)| k != flock && other.spot == Some(i));
            let middle = spot.middle();
            let far = middle.distance(f.home);
            if spot.gone || !suits || taken || spot.seats.len() < count || far > f.range || Some(i) == f.spot {
                continue;
            }
            if feared.iter().any(|(p, _)| p.distance(middle) < kind.wary * 2.0) {
                continue;
            }
            let away = from.map_or(0.0, |from| {
                let near = middle.distance(from);
                if near < kind.wary * 3.0 { -200.0 } else { (at - from).normalize_or_zero().dot((middle - at).normalize_or_zero()) * 40.0 }
            });
            // not always the same two, nor further than need be
            let score = away - middle.distance(at) * 0.25 + self.rng.f() * 60.0;
            if best.is_none_or(|b| score > b.0) {
                best = Some((score, i));
            }
        }
        best.map(|b| b.1)
    }

    /// A step of them all. `feared` is where what they fear is besides people and cars, as a game's
    /// animals. Gives what they did that can be heard.
    pub fn step(&mut self, world: &mut World, feared: &[Vec3]) -> Vec<Did> {
        let mut did = Vec::new();
        if self.birds.is_empty() {
            return did;
        }
        self.clock += 1;
        // who is about, and how fast they go; one put somewhere else has not run there
        let mut about: Vec<Vec3> = world.walkers.iter().map(|w| world.feet_of(w)).collect();
        about.extend(world.car_spots());
        about.extend(feared);
        let known = self.were.len() == about.len();
        let feared: Vec<(Vec3, f32)> = about
            .iter()
            .enumerate()
            .map(|(i, p)| (*p, if known { p.distance(self.were[i]) / DT } else { 0.0 }))
            .map(|(p, speed)| (p, if speed > 60.0 { 0.0 } else { speed }))
            .collect();
        self.were = about;
        let noises: Vec<(Vec3, f32)> = world.noises().collect();
        let hour = world.hour.unwrap_or(12.0);
        let night = !(DAWN..DUSK).contains(&hour);
        let hush = if night { 0.06 } else { 1.0 } * (1.0 - world.weather.rain * 1.6).clamp(0.08, 1.0);

        self.frights(world, &feared, &noises, night, &mut did);
        self.minds(world, &feared, night);
        for i in 0..self.birds.len() {
            let mut one = self.birds[i].clone();
            let kind = self.kinds[one.flock].clone();
            match one.doing {
                Doing::Down { to, still } => self.down(world, &mut one, &kind, (to, still), night, &mut did),
                Doing::Up { long } if kind.habit == Habit::Soars => self.soar(world, &mut one, &kind, long),
                Doing::Up { long } => self.up(world, i, &mut one, &kind, long, &mut did),
                Doing::Falls => {
                    one.velocity.y -= 9.8 * DT;
                    one.velocity *= 1.0 - 0.5 * DT;
                    one.at += one.velocity * DT;
                    one.roll += 6.0 * DT;
                    one.open = 0.6;
                    let floor = world.floor_below(one.at + Vec3::Y * 0.6).unwrap_or(f32::MIN).max(world.water_level().unwrap_or(f32::MIN));
                    if one.at.y <= floor {
                        let wet = world.water_level().is_some_and(|level| floor <= level);
                        one.at.y = floor;
                        // on its back, its legs in the air
                        (one.roll, one.pitch, one.open, one.stands) = (PI * 0.92, 0.0, 0.35, 0.0);
                        one.doing = Doing::Lies { left: LIES };
                        if wet {
                            world.splash(one.at, 0.3);
                        }
                        did.push(Did { at: one.at, flock: one.flock, what: if wet { Deed::Splashes } else { Deed::Drops } });
                    }
                }
                Doing::Lies { left } => {
                    one.doing = if left > 0.0 { Doing::Lies { left: left - DT } } else { Doing::Gone { left: RETURNS } };
                }
                Doing::Gone { left } if left > 0.0 => one.doing = Doing::Gone { left: left - DT },
                Doing::Gone { .. } => {
                    // another joins them, from over the hill
                    let f = &self.flocks[one.flock];
                    let from = f.home + Quat::from_rotation_y(self.rng.f() * TAU) * Vec3::Z * f.range.max(120.0);
                    let ground = world.height_at(from.x, from.z).unwrap_or(f.home.y);
                    one.at = Vec3::new(from.x, ground + kind.high + 6.0, from.z);
                    (one.velocity, one.roll, one.open, one.leaves) = (Vec3::ZERO, 0.0, 1.0, None);
                    one.doing = Doing::Up { long: 0.0 };
                    if kind.habit == Habit::Struts {
                        one.at = f.home;
                        one.doing = Doing::Down { to: f.home, still: 1.0 };
                    }
                }
            }
            if matches!(one.doing, Doing::Down { .. } | Doing::Up { .. }) {
                one.call -= DT * hush;
                if one.call <= 0.0 {
                    one.call = kind.calls * self.rng.range(0.4, 1.6);
                    did.push(Did { at: one.at, flock: one.flock, what: Deed::Calls });
                }
            }
            self.birds[i] = one;
        }
        self.draw(world);
        did
    }

    /// Who sees or hears something to fear. One that does takes the flock with it, those nearest to
    /// it first.
    fn frights(&mut self, world: &World, feared: &[(Vec3, f32)], noises: &[(Vec3, f32)], night: bool, did: &mut Vec<Did>) {
        for f in 0..self.flocks.len() {
            let kind = self.kinds[f].clone();
            let mut first: Option<(Vec3, Vec3)> = None;
            for one in self.birds.iter_mut().filter(|b| b.flock == f && matches!(b.doing, Doing::Down { .. })) {
                // half asleep they let one nearer; from up on a branch they mind less
                let calm = if night { 0.5 } else { 1.0 };
                let near = feared.iter().find(|(p, speed)| {
                    let off = *p - one.at;
                    let far = Vec3::new(off.x, off.y * 1.6, off.z).length();
                    far < kind.wary * calm * (0.45 + 0.22 * speed).min(2.2)
                });
                let heard = noises.iter().find(|(p, far)| p.distance(one.at) < *far);
                let Some(from) = near.or(heard).map(|n| n.0) else { continue };
                if kind.habit == Habit::Struts {
                    if one.fear <= 0.0 {
                        did.push(Did { at: one.at, flock: f, what: Deed::Startled });
                    }
                    (one.fear, one.from) = (1.6, from);
                } else if one.leaves.is_none() {
                    first = Some((one.at, from));
                }
            }
            let Some((at, from)) = first.filter(|_| kind.habit != Habit::Soars) else { continue };
            did.push(Did { at, flock: f, what: Deed::Startled });
            let spot = self.choose(world, f, Some(from), feared, night).or_else(|| self.choose(world, f, Some(from), &[], false));
            if spot.is_some() {
                (self.flocks[f].spot, self.flocks[f].stays) = (spot, self.rng.range(25.0, 70.0));
            }
            for i in 0..self.birds.len() {
                let late = self.birds[i].at.distance(at) * 0.05 + self.rng.f() * 0.25;
                let one = &mut self.birds[i];
                if one.flock == f && matches!(one.doing, Doing::Down { .. }) && one.leaves.is_none() {
                    (one.leaves, one.from) = (Some(late), from);
                }
            }
        }
        // a hawk goes and circles elsewhere
        for (f, flock) in self.flocks.iter_mut().enumerate().filter(|(f, _)| self.kinds[*f].habit == Habit::Soars) {
            if let Some((p, _)) = noises.iter().find(|(p, far)| self.birds.iter().any(|b| b.flock == f && b.at.distance(*p) < *far)) {
                let away = Vec3::new(flock.home.x - p.x, 0.0, flock.home.z - p.z).normalize_or(Vec3::X);
                (flock.ring, flock.stays) = (*p + away * flock.range, 60.0);
            }
        }
    }

    /// What each flock means to do next when nothing frightens it.
    fn minds(&mut self, world: &World, feared: &[(Vec3, f32)], night: bool) {
        for f in 0..self.flocks.len() {
            let habit = self.kinds[f].habit;
            self.flocks[f].stays -= DT;
            let spot = self.flocks[f].spot;
            if habit == Habit::Soars {
                if self.flocks[f].stays <= 0.0 {
                    let (home, range) = (self.flocks[f].home, self.flocks[f].range);
                    let to = Quat::from_rotation_y(self.rng.f() * TAU) * Vec3::Z * range * self.rng.f().sqrt();
                    (self.flocks[f].ring, self.flocks[f].stays) = (home + to, self.rng.range(30.0, 80.0));
                }
                continue;
            }
            let place = spot.map(|s| self.spots[s].place);
            let gone = spot.is_some_and(|s| self.spots[s].gone);
            let rain = habit == Habit::Flocks && world.weather.rain > 0.3 && place == Some(Place::Ground);
            // to roost, in from the rain, off a branch that is no more, or only somewhere else
            let roost = night && habit != Habit::Swims && place != Some(Place::Perch);
            let bored = self.flocks[f].stays <= 0.0 && !night && habit != Habit::Struts && world.weather.rain < 0.6;
            let wakes = habit == Habit::Struts && !night && spot.is_some();
            if wakes {
                self.flocks[f].spot = None;
            }
            if !(roost || rain || gone || bored) || wakes || self.clock % 20 != f % 20 {
                continue;
            }
            // not while some of them are still on their way
            if !gone && self.birds.iter().any(|b| b.flock == f && matches!(b.doing, Doing::Up { .. })) {
                continue;
            }
            self.flocks[f].stays = self.rng.range(20.0, 75.0);
            let to = self.choose(world, f, None, feared, night);
            if to.is_none() && !gone {
                continue;
            }
            self.flocks[f].spot = to.or_else(|| self.choose(world, f, None, &[], false));
            if habit == Habit::Struts {
                continue;
            }
            for i in 0..self.birds.len() {
                let late = self.rng.f() * if gone { 0.3 } else { 1.8 };
                let one = &mut self.birds[i];
                if one.flock == f && matches!(one.doing, Doing::Down { .. }) && one.leaves.is_none() {
                    (one.leaves, one.from) = (Some(late), one.at);
                }
            }
        }
    }

    /// On the ground, a perch or the water.
    fn down(&mut self, world: &mut World, one: &mut One, kind: &Bird, (mut to, mut still): (Vec3, f32), night: bool, did: &mut Vec<Did>) {
        let spot = self.flocks[one.flock].spot;
        if let Some(left) = &mut one.leaves {
            *left -= DT;
            if *left <= 0.0 && spot.is_some() {
                let away = one.at - one.from;
                let away = Vec3::new(away.x, 0.0, away.z).normalize_or(Quat::from_rotation_y(one.yaw) * Vec3::Z);
                let swims = afloat(world, Vec2::new(one.at.x, one.at.z)) && kind.habit == Habit::Swims;
                one.velocity = away * kind.flies * 0.2 + Vec3::Y * 2.2;
                (one.leaves, one.works) = (None, 1.0);
                one.doing = Doing::Up { long: 0.0 };
                if swims {
                    world.splash(one.at, 0.35);
                    did.push(Did { at: one.at, flock: one.flock, what: Deed::Splashes });
                }
                did.push(Did { at: one.at, flock: one.flock, what: Deed::TakesOff });
                return;
            }
        }
        let place = match kind.habit {
            Habit::Struts => if spot.is_some() { Place::Perch } else { Place::Ground },
            _ => spot.map_or(Place::Ground, |s| self.spots[s].place),
        };
        let seat = spot.map_or(one.at, |s| self.seat(s, one.seat));
        let mut pace = kind.walks;
        one.fear = (one.fear - DT).max(0.0);
        let afraid = one.fear > 0.0;
        let off = |p: Vec3, q: Vec3| Vec2::new(q.x - p.x, q.z - p.z);
        let arrived = off(one.at, to).length() < 0.06;
        match (kind.habit, place) {
            (Habit::Struts, _) if afraid => {
                pace *= 4.5;
                still = 0.0;
                // straight away from it, or as near to that as there is room for
                if arrived || self.clock % 10 == one.seat % 10 {
                    let away = off(one.from, one.at).normalize_or(Vec2::X);
                    let ways = [0.0f32, 0.5, -0.5, 1.0, -1.0, 1.6, -1.6, 2.4, -2.4];
                    let open = ways.iter().find_map(|a| self.walk_to(world, one.at, Vec2::from_angle(*a).rotate(away) * 1.6, kind));
                    to = open.unwrap_or(one.at);
                }
            }
            // to its perch for the night: on foot to below it, and up with a flutter
            (Habit::Struts, Place::Perch) => {
                to = seat;
                still = 0.0;
                let far = off(one.at, seat).length();
                if far < 0.9 && one.at.y < seat.y - 0.02 || far < 0.05 {
                    one.at += (seat - one.at).clamp_length_max(1.4 * DT);
                    one.works = if one.at.distance(seat) > 0.05 { 1.0 } else { 0.0 };
                    one.open = one.works;
                    (one.velocity, pace) = (Vec3::ZERO, 0.0);
                }
            }
            (_, Place::Perch) => (to, pace) = (one.at, 0.0),
            _ => {}
        }
        // look about, peck, and go a little way
        if still > 0.0 {
            still = (still - DT).max(0.0);
            if still == 0.0 && place == Place::Ground && !night {
                still = -self.rng.range(0.5, 2.4);
            } else if still == 0.0 {
                still = if place == Place::Perch { self.rng.range(1.0, 5.0) } else { -0.02 };
            }
        } else if still < 0.0 {
            still = (still + DT).min(0.0);
            if still == 0.0 {
                let round = match (kind.habit, place) {
                    (Habit::Struts, _) => 3.0,
                    (_, Place::Water) => 5.0,
                    _ => 0.9,
                };
                let step = Vec2::from_angle(self.rng.f() * TAU) * self.rng.range(0.25, 1.0) * round;
                let (middle, keeps) = if kind.habit == Habit::Struts { (self.flocks[one.flock].home, self.flocks[one.flock].range) } else { (seat, round * 1.3) };
                let mut there = Vec2::new(one.at.x, one.at.z) + step;
                let out = there - Vec2::new(middle.x, middle.z);
                if out.length() > keeps {
                    there = Vec2::new(middle.x, middle.z) + out.normalize() * keeps * 0.8;
                }
                to = match place {
                    Place::Water if afloat(world, there) => Vec3::new(there.x, one.at.y, there.y),
                    Place::Water => one.at,
                    _ => self.walk_to(world, one.at, there - Vec2::new(one.at.x, one.at.z), kind).unwrap_or(one.at),
                };
            }
        } else if arrived && !afraid {
            still = self.rng.range(0.4, if place == Place::Water { 5.0 } else { 1.8 });
        }
        one.pecks += ((if still < 0.0 && place == Place::Ground { 1.0 } else { 0.0 }) - one.pecks) * (9.0 * DT).min(1.0);

        let way = off(one.at, to);
        if way.length() > 0.02 && pace > 0.0 && (still == 0.0 || afraid) {
            let turn = turned(one.yaw, way.x.atan2(way.y));
            one.yaw += turn.clamp(-9.0 * DT, 9.0 * DT);
            // round first, then on
            let gone = if turn.abs() < 0.8 { (pace * DT).min(way.length()) } else { 0.0 };
            let step = way.normalize() * gone;
            (one.at.x, one.at.z) = (one.at.x + step.x, one.at.z + step.y);
            one.stride += gone / (kind.long * 0.55);
            if place == Place::Water && gone > 0.0 && (self.clock + one.seat * 13) % 50 == 0 {
                world.ripple(one.at, 0.12);
            }
        }
        let floor = match place {
            Place::Water => world.water_level(),
            Place::Perch if kind.habit != Habit::Struts || off(one.at, seat).length() < 0.95 => None,
            _ => world.height_at(one.at.x, one.at.z),
        };
        if let Some(floor) = floor {
            eased(&mut one.at.y, floor, 14.0);
        }
        one.velocity = Vec3::ZERO;
        if self.clock % 40 == one.seat * 7 % 40 && self.rng.f() < 0.5 {
            one.look_to = self.rng.range(-1.1, 1.1);
        }
        eased(&mut one.looks, if one.pecks > 0.4 { 0.0 } else { one.look_to }, 10.0);
        if !(kind.habit == Habit::Struts && one.works > 0.0) {
            eased(&mut one.open, if afraid { 0.45 } else { 0.0 }, 8.0);
            one.works = if afraid { 0.7 } else { 0.0 };
        }
        one.works *= if place == Place::Perch || afraid { 1.0 } else { 0.0 };
        one.beat += TAU * kind.beats * DT * one.works;
        eased(&mut one.pitch, if place == Place::Water { 0.02 } else { kind.upright }, 8.0);
        eased(&mut one.roll, 0.0, 10.0);
        eased(&mut one.stands, if place == Place::Water { 0.0 } else if night { 0.35 } else { 1.0 }, 6.0);
        one.doing = Doing::Down { to, still };
    }

    /// Where it gets to on foot, going `by`: on the ground, not into anything nor into the water.
    fn walk_to(&self, world: &World, at: Vec3, by: Vec2, kind: &Bird) -> Option<Vec3> {
        let to = open_ground(world, Vec2::new(at.x + by.x, at.z + by.y))?;
        let from = at + Vec3::Y * (kind.long * 0.6).max(0.12);
        let way = to - at;
        let clear = world.first_hit(from, way, way.length() + kind.long).is_none();
        clear.then_some(to)
    }

    /// In the air, on the way to its seat.
    fn up(&mut self, world: &mut World, i: usize, one: &mut One, kind: &Bird, long: f32, did: &mut Vec<Did>) {
        let Some(spot) = self.flocks[one.flock].spot else {
            one.doing = Doing::Gone { left: 5.0 };
            return;
        };
        let seat = self.seat(spot, one.seat);
        let to = seat - one.at;
        let level = Vec2::new(to.x, to.z).length();
        let far = to.length();
        let ground = |p: Vec3| world.height_at(p.x, p.z).unwrap_or(seat.y).max(world.water_level().unwrap_or(f32::MIN));
        let close = far < 1.4;
        if close {
            // the last of it straight onto the seat
            let want = to.normalize_or_zero() * (far * 3.2).clamp(0.35, 3.0);
            one.velocity = one.velocity.lerp(want, (9.0 * DT).min(1.0));
        } else {
            // up as high as the way is worth, then down on it from above
            let on = Vec3::new(to.x, 0.0, to.z).normalize_or_zero();
            let mut high = seat.y + (level * 0.35).min(kind.high);
            if level > 7.0 {
                high = high.max(ground(one.at + on * 5.0) + 3.5).max(ground(one.at + on * 14.0) + 3.5);
            }
            let aim = on * level.min(9.0) + Vec3::Y * (high - one.at.y);
            let speed = kind.flies.min(1.2 + (6.0 * far).sqrt());
            let mut want = aim.normalize_or(Vec3::Y) * speed;
            // with the others, and not into them
            let (mut apart, mut along, mut middle, mut count) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, 0.0);
            for (k, other) in self.birds.iter().enumerate() {
                if k == i || other.flock != one.flock || !matches!(other.doing, Doing::Up { .. }) {
                    continue;
                }
                let off = one.at - other.at;
                let near = off.length();
                if near < 14.0 {
                    (along, middle, count) = (along + other.velocity, middle + other.at, count + 1.0);
                }
                let room = kind.span * 2.2;
                if near < room {
                    apart += off.normalize_or(Vec3::Y) * (room - near) / room;
                }
            }
            if count > 0.0 && level > 12.0 {
                want = want.lerp(along / count, 0.35) + (middle / count - one.at).clamp_length_max(4.0) * 0.3;
            }
            want += apart * kind.flies * 0.7;
            // a wall, a trunk or a hill in the way: over it and to the side
            if self.clock % LOOKS == i % LOOKS {
                let way = one.velocity.normalize_or(on);
                let reach = AHEAD.min(far * 0.8);
                one.swerve = match world.first_hit(one.at - Vec3::Y * 0.3, way, reach).or_else(|| world.first_hit(one.at + Vec3::Y * 0.1, way, reach)) {
                    Some((_, off)) => {
                        let side = Vec3::new(way.z, 0.0, -way.x) * if one.seat % 2 == 0 { 1.0 } else { -1.0 };
                        (Vec3::Y * 1.2 + side * 0.8 - way * 0.4) * kind.flies * (1.4 - off / reach)
                    }
                    None => one.swerve * 0.4,
                };
            }
            want += one.swerve;
            let change = want - one.velocity;
            one.velocity += change.clamp_length_max((9.0 + kind.flies) * DT);
            // right before it, straight up
            let near = 0.25 + one.velocity.length() * DT * 3.0;
            let hits = |low: f32| world.first_hit(one.at - Vec3::Y * low, one.velocity, near).is_some();
            if one.swerve.length_squared() > 1.0 && (hits(0.12) || hits(-0.05)) {
                one.velocity = Vec3::Y * kind.flies * 0.5;
            }
        }
        one.at += one.velocity * DT;
        // never under the ground, whatever it flies round
        let floor = ground(one.at) + if level > 3.0 { 0.4 } else { 0.0 };
        if one.at.y < floor {
            one.at.y = floor;
            one.velocity.y = one.velocity.y.max(0.0);
        }

        let way = Vec2::new(one.velocity.x, one.velocity.z);
        let before = one.yaw;
        if way.length() > 0.4 {
            one.yaw += turned(one.yaw, way.x.atan2(way.y)) * (7.0 * DT).min(1.0);
        }
        let turn = turned(before, one.yaw) / DT;
        eased(&mut one.roll, (-turn * 0.35).clamp(-0.9, 0.9), 6.0);
        // nose up as it brakes onto its seat
        let climbs = (one.velocity.y / one.velocity.length().max(1.0)).clamp(-0.7, 0.9);
        eased(&mut one.pitch, if far < 2.6 { 0.75 } else { climbs * 0.7 }, 7.0);
        eased(&mut one.open, 1.0, 14.0);
        let effort = if long < 1.2 || far < 3.0 { 1.0 } else if climbs > 0.12 { 0.85 } else { 0.7 };
        // beats a while and glides a while, each in its own time
        let rests = ((long * 0.55 + one.seat as f32 * 0.37).fract()) < kind.glides && climbs < 0.15 && long > 1.5 && far > 4.0;
        eased(&mut one.works, if rests { 0.0 } else { effort }, 9.0);
        one.beat += TAU * kind.beats * DT * if long < 1.0 || far < 2.0 { 1.35 } else { 1.0 };
        eased(&mut one.stands, if far < 1.6 && kind.habit != Habit::Swims { 1.0 } else { -1.0 }, 8.0);
        eased(&mut one.pecks, 0.0, 10.0);
        eased(&mut one.looks, 0.0, 10.0);
        one.doing = Doing::Up { long: long + DT };
        if far < 0.05 {
            one.at = seat;
            one.velocity = Vec3::ZERO;
            one.doing = Doing::Down { to: seat, still: self.rng.range(0.6, 2.0) };
            if self.spots[spot].place == Place::Water {
                world.splash(seat, 0.25);
                did.push(Did { at: seat, flock: one.flock, what: Deed::Splashes });
            }
        } else if long > 60.0 {
            // it cannot get there: the flock thinks again
            self.flocks[one.flock].stays = 0.0;
            one.doing = Doing::Up { long: 2.0 };
            one.at.y += 3.0;
        }
    }

    /// Round and round, high up, hardly moving a wing.
    fn soar(&mut self, world: &World, one: &mut One, kind: &Bird, long: f32) {
        let ring = self.flocks[one.flock].ring;
        let off = Vec3::new(one.at.x - ring.x, 0.0, one.at.z - ring.z);
        let wide = 16.0 + 7.0 * (long * 0.05 + one.seat as f32).sin() + 9.0 * one.seat as f32;
        let out = off.normalize_or(Vec3::X);
        // onto the ring and along it
        let on = Vec3::new(-out.z, 0.0, out.x) + out * ((wide - off.length()) / wide).clamp(-3.0, 1.0);
        let ground = world.height_at(one.at.x, one.at.z).unwrap_or(0.0);
        let high = ground.max(0.0) + kind.high + 6.0 * (long * 0.07).sin();
        let mut want = on.normalize_or(Vec3::Z) * kind.flies;
        want.y = (high - one.at.y).clamp(-1.5, 2.2);
        one.velocity += (want - one.velocity).clamp_length_max(5.0 * DT);
        one.at += one.velocity * DT;
        let before = one.yaw;
        one.yaw += turned(one.yaw, one.velocity.x.atan2(one.velocity.z)) * (3.0 * DT).min(1.0);
        eased(&mut one.roll, (-turned(before, one.yaw) / DT * 0.9).clamp(-0.6, 0.6), 2.0);
        eased(&mut one.pitch, one.velocity.y * 0.04, 2.0);
        // a few strokes now and then, and to gain height
        let strokes = (long * 0.085 + one.seat as f32 * 0.3).fract() < 0.13 || want.y > 1.8;
        eased(&mut one.works, if strokes { 0.75 } else { 0.0 }, 4.0);
        one.beat += TAU * kind.beats * DT;
        (one.open, one.stands) = (1.0, -1.0);
        eased(&mut one.looks, 0.5 * (long * 0.4).sin(), 2.0);
        one.doing = Doing::Up { long: long + DT };
    }

    /// How many there are of a flock: down, in the air, and dead or gone.
    pub fn count(&self, flock: usize) -> [usize; 3] {
        let mut all = [0; 3];
        for one in self.birds.iter().filter(|b| b.flock == flock) {
            all[match one.doing {
                Doing::Down { .. } => 0,
                Doing::Up { .. } => 1,
                _ => 2,
            }] += 1;
        }
        all
    }

    /// Where each living one of a flock is.
    pub fn places(&self, flock: usize) -> impl Iterator<Item = Vec3> + '_ {
        self.birds.iter().filter(move |b| b.flock == flock && matches!(b.doing, Doing::Down { .. } | Doing::Up { .. })).map(|b| b.at)
    }

    /// What a flock is of.
    pub fn kind(&self, flock: usize) -> &Bird {
        &self.kinds[flock]
    }

    pub fn flocks(&self) -> usize {
        self.flocks.len()
    }

    /// The first living bird that a shot from `from` going `way` meets within `reach` metres, and how
    /// far off it is; `spread` is how far a shot may miss by. What else is in the way is not looked at.
    pub fn first_hit(&self, from: Vec3, way: Vec3, reach: f32, spread: f32) -> Option<(usize, f32)> {
        let way = way.normalize_or_zero();
        let met = self.birds.iter().enumerate().filter_map(|(i, one)| {
            let kind = &self.kinds[one.flock];
            let middle = one.at + Vec3::Y * kind.long * 0.5;
            let along = (middle - from).dot(way);
            let alive = matches!(one.doing, Doing::Down { .. } | Doing::Up { .. });
            (alive && along > 0.0 && along < reach && middle.distance(from + way * along) < kind.long * 0.5 + spread).then_some((i, along))
        });
        met.min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// This bird was hit: it drops dead, going the way it was struck, and in time another takes its
    /// place. Gives its flock. The rest take fright at the noise, not at this.
    pub fn hit(&mut self, bird: usize, push: Vec3) -> Option<usize> {
        let one = self.birds.get_mut(bird).filter(|b| matches!(b.doing, Doing::Down { .. } | Doing::Up { .. }))?;
        one.velocity = one.velocity * 0.5 + push;
        (one.doing, one.leaves, one.stands) = (Doing::Falls, None, 0.0);
        Some(one.flock)
    }

    /// All of them back where they began: another game.
    pub fn reset(&mut self, world: &World) {
        for f in 0..self.flocks.len() {
            let spot = self.flocks[f].spot;
            let kind = self.kinds[f].clone();
            for i in 0..self.birds.len() {
                if self.birds[i].flock != f || !matches!(self.birds[i].doing, Doing::Falls | Doing::Lies { .. } | Doing::Gone { .. }) {
                    continue;
                }
                let at = spot.map(|s| self.seat(s, self.birds[i].seat)).or_else(|| open_ground(world, Vec2::new(self.flocks[f].home.x, self.flocks[f].home.z)));
                let one = &mut self.birds[i];
                (one.roll, one.pitch, one.open) = (0.0, 0.0, 0.0);
                if let Some(at) = at {
                    (one.at, one.doing) = (at, Doing::Down { to: at, still: 1.0 });
                }
                if kind.habit == Habit::Soars {
                    one.at = self.flocks[f].home + Vec3::Y * kind.high;
                    one.doing = Doing::Up { long: 0.0 };
                }
            }
        }
    }

    fn draw(&mut self, world: &mut World) {
        let (eye, target) = world.camera();
        let ahead = (target - eye).normalize_or_zero();
        // how far each mesh is gone through, and whether anything in it moved
        let mut gone = vec![[(0, false); 2]; self.meshes.len()];
        for (one, drawn) in self.birds.iter().zip(&mut self.drawn) {
            let Some(meshes) = self.meshes.get(one.flock) else { continue };
            let kind = &self.kinds[one.flock];
            let off = one.at - eye;
            let far = off.length();
            // nor behind you, but for one near enough for its shadow to be seen
            let out = far > SEEN * kind.span.min(1.0) || far > 25.0 && off.dot(ahead) < 0.0;
            let which = (!out && !matches!(one.doing, Doing::Gone { .. })).then_some(usize::from(far > PLAIN * kind.long));
            let posed = which.map(|_| Posed::of(one, kind));
            for (i, (corners, _)) in self.models[one.flock].iter().enumerate() {
                let (from, changed) = &mut gone[one.flock][i];
                let own = &mut world.meshes[meshes[i]].vertices[*from..*from + corners.len()];
                *from += corners.len();
                if let Some(posed) = posed.as_ref().filter(|_| which == Some(i)) {
                    for (v, c) in own.iter_mut().zip(corners) {
                        let (pos, normal) = posed.place(kind, c);
                        (v.pos, v.normal) = (pos.to_array(), normal.to_array());
                    }
                    *changed = true;
                } else if *drawn == Some(i) {
                    // nothing of it: all its corners in one point
                    own.iter_mut().for_each(|v| v.pos = [0.0; 3]);
                    *changed = true;
                }
            }
            *drawn = which;
        }
        let moved = gone.iter().flatten().zip(self.meshes.iter().flatten()).filter(|((_, changed), _)| *changed);
        for (_, &mesh) in moved {
            world.meshes[mesh].revision += 1;
            world.meshes[mesh].lighter.clear();
        }
    }
}

/// How high the middle of the trunk is over the feet, in trunks, on straight legs.
fn stands(kind: &Bird) -> f32 {
    kind.legs + kind.fat * 0.75
}

/// How thick the trunk is so far along it, from the breast to the tail.
fn girth(kind: &Bird, t: f32) -> f32 {
    kind.fat * 0.5 * (PI * t.clamp(0.0, 1.0).powf(0.72)).sin().max(0.0).powf(0.62)
}

/// Where along the trunk that is: +Z is ahead.
fn along(t: f32) -> f32 {
    0.42 - t * 0.92
}

/// How far out along a wing its wrist is.
const WRIST: f32 = 0.42;

struct Posed {
    /// From the trunk's own space, in trunks, to the world.
    body: Mat4,
    head: Mat4,
    neck: Vec3,
    feet: [Vec3; 2],
    /// The way the feet point.
    ahead: Vec3,
    long: f32,
    /// How open, and the angles of the inner and the outer half of a wing.
    open: f32,
    lift: [f32; 2],
}

impl Posed {
    fn of(one: &One, kind: &Bird) -> Posed {
        let long = kind.long;
        let up = one.stands.clamp(0.0, 1.0);
        // sat low its legs are bent; on the water it is in it
        let mut high = stands(kind) * long * (0.45 + 0.55 * up);
        let swims = kind.habit == Habit::Swims;
        if swims && matches!(one.doing, Doing::Down { .. }) {
            high = high * up + kind.fat * 0.16 * long * (1.0 - up);
        }
        if matches!(one.doing, Doing::Lies { .. }) {
            high = kind.fat * 0.4 * long;
        }
        let walking = (one.stride * TAU).sin();
        let hop = if kind.hops && matches!(one.doing, Doing::Down { .. }) { (one.stride * PI).sin().abs() * 0.16 * long } else { 0.0 };
        let beats = one.works * one.open;
        let bob = -(one.beat.sin()) * 0.05 * beats * long;
        let yaw = Quat::from_rotation_y(one.yaw);
        let middle = one.at + Vec3::Y * (high + hop + bob);
        // bent down to peck, on its hips
        let pitch = one.pitch - one.pecks * (0.55 + one.pitch);
        let turn = yaw * Quat::from_rotation_x(-pitch) * Quat::from_rotation_z(one.roll);
        let body = Mat4::from_scale_rotation_translation(Vec3::splat(long), turn, middle);

        let neck = Vec3::new(0.0, kind.fat * 0.18, 0.3);
        let flying = (-one.stands).clamp(0.0, 1.0);
        let root = body.transform_point3(neck);
        let stretch = Vec3::new(0.0, 0.85, 0.5).lerp(Vec3::new(0.0, 0.12, 1.0), flying).lerp(Vec3::new(0.0, -0.75, 0.65), one.pecks).normalize();
        let own = matches!(one.doing, Doing::Lies { .. } | Doing::Falls);
        let face = if own { turn } else { yaw * Quat::from_rotation_y(one.looks) * Quat::from_rotation_x(one.pecks * 0.9) };
        let reach = (kind.neck + 0.16) * long;
        let mut crown = root + if own { turn } else { yaw * Quat::from_rotation_y(one.looks * 0.4) } * stretch * reach;
        if one.pecks > 0.0 {
            // the bill to the ground, not through it
            crown.y = crown.y.max(one.at.y + (kind.bill * 0.8 + 0.06) * long);
        }
        let head = Mat4::from_scale_rotation_translation(Vec3::splat(long), face, crown);

        let feet = [-1.0f32, 1.0].map(|side| {
            let hip = body.transform_point3(Vec3::new(side * 0.13, -kind.fat * 0.3, -0.06));
            let trailing = body.transform_point3(Vec3::new(side * 0.1, -kind.fat * 0.42, -0.42));
            let swing = if kind.hops { 0.0 } else { walking * side };
            let stood = one.at + yaw * Vec3::new(side * 0.13, 0.0, swing * 0.2) * long + Vec3::Y * (hop + (swing.max(0.0) * 0.07 * long));
            if own {
                hip + turn * Vec3::NEG_Y * kind.legs * long
            } else {
                trailing.lerp(stood, up)
            }
        });
        // up slowly and folded, down hard and wide
        let swing = one.beat.sin();
        let (deep, rest) = (0.85 * beats, 0.10 + 0.06 * one.open);
        let lift = [rest + deep * swing, rest * 0.5 + deep * 0.9 * (one.beat - 0.9).sin() - 0.35 * beats * one.beat.cos().max(0.0)];
        Posed { body, head, neck: root, feet, ahead: yaw * Vec3::Z, long, open: one.open.clamp(0.0, 1.0), lift }
    }

    fn place(&self, kind: &Bird, c: &Corner) -> (Vec3, Vec3) {
        match c.part {
            Part::Body => (self.body.transform_point3(c.at), self.body.transform_vector3(c.normal).normalize_or(Vec3::Y)),
            Part::Head => (self.head.transform_point3(c.at), self.head.transform_vector3(c.normal).normalize_or(Vec3::Y)),
            Part::Neck(t) => {
                let normal = self.body.transform_vector3(c.normal).lerp(self.head.transform_vector3(c.normal), t);
                (self.neck.lerp(self.head.w_axis.truncate(), t) + normal * c.at.x, normal.normalize_or(Vec3::Y))
            }
            Part::Leg { side, down } => {
                let foot = self.feet[usize::from(side > 0.0)];
                let hip = self.body.transform_point3(Vec3::new(side * 0.13, -kind.fat * 0.3, -0.06));
                let aside = self.ahead.cross(Vec3::Y);
                (hip.lerp(foot, down) + (aside * c.at.x + self.ahead * c.at.z + Vec3::Y * c.at.y) * self.long, c.normal)
            }
            Part::Wing { side, along: s, ahead, sag, face } => {
                let half = kind.span * 0.5 / kind.long;
                // open: out from the shoulder, bent up or down there and at the wrist
                let (inner, outer) = (s.min(WRIST) * half, (s - WRIST).max(0.0) * half);
                let (a, b) = (self.lift[0], self.lift[0] + self.lift[1]);
                let out = Vec2::new(a.cos() * inner + b.cos() * outer, a.sin() * inner + b.sin() * outer);
                let shoulder = kind.fat * 0.36;
                let bend = if s > WRIST { b } else { a };
                let wide = Vec3::new(side * (shoulder + out.x), kind.fat * 0.2 + out.y - sag, ahead);
                let above = Vec3::new(-side * bend.sin(), bend.cos(), 0.0) * face;
                let open = self.open * self.open * (3.0 - 2.0 * self.open);
                let normal = self.body.transform_vector3(c.normal.lerp(above, open)).normalize_or(Vec3::Y);
                let thick = 0.012 * face * self.long;
                (self.body.transform_point3(c.at.lerp(wide, open)) + normal * thick.abs() * 0.5, normal)
            }
        }
    }
}

/// The corners of a kind of bird and the triangles between them; fewer of them if not `fine`.
fn model(kind: &Bird, fine: bool) -> (Vec<Corner>, Vec<u32>) {
    let (mut corners, mut faces) = (Vec::<Corner>::new(), Vec::<u32>::new());
    let mix = |a: [f32; 3], b: [f32; 3], t: f32| (Vec3::from_array(a).lerp(Vec3::from_array(b), t.clamp(0.0, 1.0))).to_array();
    // rows of corners, each joined to the one before
    let mut skin = |rows: Vec<Vec<Corner>>, corners: &mut Vec<Corner>| {
        let wide = rows[0].len() as u32;
        for (r, row) in rows.into_iter().enumerate() {
            let from = corners.len() as u32;
            corners.extend(row);
            if r > 0 {
                for k in 0..wide - 1 {
                    let (a, b) = (from - wide + k, from + k);
                    faces.extend([a, b, b + 1, a, b + 1, a + 1]);
                }
            }
        }
    };
    let sides = if fine { 14 } else { 6 };
    let rows = |most: usize, few: usize| if fine { most } else { few };
    let ring = |k: usize| (TAU * k as f32 / sides as f32).sin_cos();
    // the trunk, the belly fuller than the back
    let trunk = (0..=rows(14, 6)).map(|r| {
        let t = r as f32 / rows(14, 6) as f32;
        let (g, slope) = (girth(kind, t), (girth(kind, t + 0.03) - girth(kind, t - 0.03)) / 0.06);
        (0..=sides)
            .map(|k| {
                let (sin, cos) = ring(k);
                let at = Vec3::new(sin * g, cos * g * if cos < 0.0 { 1.1 } else { 0.95 } + kind.fat * 0.08 * t, along(t));
                Corner { part: Part::Body, at, normal: Vec3::new(sin, cos, slope * 0.9).normalize_or(Vec3::Y), color: mix(kind.belly, kind.back, cos * 1.3 + 0.55) }
            })
            .collect()
    });
    skin(trunk.collect(), &mut corners);
    // the neck, from inside the breast to the head
    let thick = |t: f32| (kind.fat * 0.30 * (1.0 - t) + 0.10 * t) * if kind.neck > 0.25 { 0.85 } else { 1.0 };
    let neck = (0..=rows(4, 1)).map(|r| {
        let t = r as f32 / rows(4, 1) as f32;
        (0..=sides)
            .map(|k| {
                let (sin, cos) = ring(k);
                // round the way it goes, which is up and ahead
                let normal = Vec3::new(sin, cos * 0.5, -cos * 0.85).normalize();
                Corner { part: Part::Neck(t), at: Vec3::new(thick(t), 0.0, 0.0), normal, color: mix(mix(kind.belly, kind.back, 0.5 + cos), kind.head, t * 1.6) }
            })
            .rev()
            .collect()
    });
    skin(neck.collect(), &mut corners);
    // the head, and the bill out of it
    let skull = 0.155;
    let head = (0..=rows(6, 4)).map(|r| {
        let (up, wide) = (PI * r as f32 / rows(6, 4) as f32).sin_cos();
        (0..=sides)
            .map(|k| {
                let (sin, cos) = ring(k);
                let normal = Vec3::new(sin * up, cos * up, wide);
                Corner { part: Part::Head, at: normal * Vec3::new(skull * 0.88, skull * 0.92, skull * 1.1), normal, color: kind.head }
            })
            .collect()
    });
    skin(head.collect(), &mut corners);
    let bill = (0..=2).map(|r| {
        let t = r as f32 / 2.0;
        let flat = if kind.habit == Habit::Swims { 1.5 } else { 0.8 };
        (0..=6)
            .map(|k| {
                let (sin, cos) = (TAU * k as f32 / 6.0).sin_cos();
                let r = 0.062 * (1.0 - t * if flat > 1.0 { 0.35 } else { 0.95 });
                let hook = if kind.habit == Habit::Soars { -0.05 * t * t } else { -0.02 * t };
                Corner { part: Part::Head, at: Vec3::new(sin * r * flat, cos * r * (2.0 - flat).max(0.45) - 0.02 + hook, skull * 0.95 + kind.bill * t), normal: Vec3::new(sin, cos, 0.2).normalize(), color: kind.bare }
            })
            .collect()
    });
    skin(bill.collect(), &mut corners);
    // the comb over the skull and the wattle under the bill, each a thin blade of two faces
    for (color, high, side) in kind.comb.iter().flat_map(|c| [(*c, 1.0f32, 1.0f32), (*c, 1.0, -1.0), (*c, -0.8, 1.0), (*c, -0.8, -1.0)]) {
        let blade = (0..=6).map(|r| {
            let t = r as f32 / 6.0;
            let z = if high > 0.0 { skull * (1.0 - 1.7 * t) } else { skull * (1.05 - 0.6 * t) };
            let tall = (PI * t).sin() * 0.11 * if high > 0.0 && r % 2 == 1 { 1.35 } else { 1.0 };
            let root = high.signum() * skull * 0.7;
            let mut row: Vec<Corner> = [0.0, 1.0]
                .map(|u| Corner { part: Part::Head, at: Vec3::new(side * 0.014 * (1.0 - u), root + high * tall * u + high.signum() * 0.02 * u, z), normal: Vec3::new(side, 0.3, 0.0).normalize(), color })
                .into();
            if side < 0.0 {
                row.reverse();
            }
            row
        });
        skin(blade.collect(), &mut corners);
    }
    // an eye to each side: a dark bead
    for side in [-1.0f32, 1.0].into_iter().filter(|_| fine) {
        let middle = Vec3::new(side * skull * 0.78, skull * 0.22, skull * 0.48);
        let eye = (0..=1).map(|r| {
            (0..=6)
                .map(|k| {
                    let (sin, cos) = (TAU * k as f32 / 6.0 * side).sin_cos();
                    let out = Vec3::new(side * if r == 0 { 0.022 } else { 0.0 }, 0.0, 0.0);
                    let wide = if r == 0 { 0.0 } else { 0.030 };
                    Corner { part: Part::Head, at: middle + out + Vec3::new(0.0, cos, -sin) * wide, normal: Vec3::new(side, 0.3, 0.3).normalize(), color: [0.01; 3] }
                })
                .rev()
                .collect()
        });
        skin(eye.collect(), &mut corners);
    }
    // the tail: a fan, seen from above and below
    for face in [1.0f32, -1.0] {
        let fan = (0..=2).map(|r| {
            let t = r as f32 / 2.0;
            let mut row: Vec<Corner> = (0..=4)
                .map(|k| {
                    let u = k as f32 / 2.0 - 1.0;
                    let up = kind.fat * 0.14 + if kind.habit == Habit::Struts { t * 0.34 } else { 0.03 * t };
                    let at = Vec3::new(u * (0.06 + 0.13 * t), up + face * 0.008 - u * u * 0.03, -0.40 - t * kind.tail * (1.0 - 0.18 * u * u));
                    Corner { part: Part::Body, at, normal: Vec3::new(0.0, face, if kind.habit == Habit::Struts { 0.6 * face } else { 0.0 }).normalize(), color: mix(kind.wing, kind.tips, t) }
                })
                .collect();
            if face > 0.0 {
                row.reverse();
            }
            row
        });
        skin(fan.collect(), &mut corners);
    }
    // the wings, each with an upper and an under side
    for side in [-1.0f32, 1.0] {
        for face in [1.0f32, -1.0] {
            let wing = (0..=rows(8, 4)).map(|r| {
                let s = r as f32 / rows(8, 4) as f32;
                let mut row: Vec<Corner> = (0..=3)
                    .map(|k| {
                        let across = k as f32 / 3.0;
                        let color = mix(kind.wing, kind.tips, ((s - 0.55) * 2.4).max((across - 0.6) * 1.6));
                        let color = if face < 0.0 { mix(color, kind.belly, 0.35) } else { color };
                        let chord = 0.52 * (1.0 - 0.55 * s * s) * (1.0 - s.powi(8) * 0.75);
                        let front = 0.22 + 0.10 * (s / WRIST).min(1.0) - 0.42 * (s - WRIST).max(0.0).powf(1.3);
                        // shut: laid back along the side
                        let t = 0.24 + 0.72 * s;
                        let round = girth(kind, t.min(0.86));
                        let low = 0.62 - across * (1.0 - 0.75 * s) * 0.85;
                        let at = Vec3::new(side * (round * (1.0 - low * low).sqrt() * 1.04 + 0.012), round * low + kind.fat * 0.08 * t, along(t) - 0.06 * s);
                        let part = Part::Wing { side, along: s, ahead: front - across * chord, sag: 0.05 * across * across, face };
                        Corner { part, at, normal: Vec3::new(side * face, 0.25 * low, 0.0), color }
                    })
                    .collect();
                if side * face < 0.0 {
                    row.reverse();
                }
                row
            });
            skin(wing.collect(), &mut corners);
        }
    }
    // the legs, and three toes on each
    for side in [-1.0f32, 1.0] {
        let r = 0.022;
        let leg = (0..=2).map(|row| {
            let down = row as f32 / 2.0;
            (0..=4)
                .map(|k| {
                    let (sin, cos) = (TAU * k as f32 / 4.0).sin_cos();
                    Corner { part: Part::Leg { side, down }, at: Vec3::new(sin, 0.0, cos) * r * (1.6 - down * 0.6), normal: Vec3::new(sin, 0.0, cos), color: kind.bare }
                })
                .collect()
        });
        skin(leg.collect(), &mut corners);
        for toe in [-0.6f32, 0.0, 0.6].into_iter().filter(|_| fine) {
            let (sin, cos) = toe.sin_cos();
            let foot = (0..=1).map(|row| {
                let t = row as f32;
                [-1.0f32, 1.0]
                    .map(|u| Corner {
                        part: Part::Leg { side, down: 1.0 },
                        at: Vec3::new(sin * t * 0.13 + u * 0.018 * cos, 0.012, cos * t * 0.13 - u * 0.018 * sin),
                        normal: Vec3::Y,
                        color: kind.bare,
                    })
                    .into_iter()
                    .collect()
            });
            skin(foot.collect(), &mut corners);
        }
    }
    (corners, faces)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sparrow() -> Bird {
        Bird {
            name: "sparrow".into(), long: 0.12, span: 0.24, fat: 0.55, neck: 0.1, bill: 0.12, tail: 0.4, legs: 0.3, upright: 0.5,
            back: [0.3, 0.2, 0.1], belly: [0.6; 3], head: [0.3, 0.2, 0.1], wing: [0.25, 0.17, 0.1], tips: [0.1; 3], bare: [0.2; 3], comb: Some([0.6, 0.0, 0.0]),
            flies: 8.0, walks: 0.5, hops: true, beats: 13.0, glides: 0.3, high: 8.0, wary: 5.0, calls: 6.0, habit: Habit::Flocks,
        }
    }

    /// Level ground with two meadows, a rail and a pond, and somebody a good way off.
    fn country() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(100, 2.0, |x, z| if Vec2::new(x - 40.0, z).length() < 14.0 { -1.0 } else { 1.0 }));
        world.add_water(0.0, 100.0);
        world.add_box("rail", Vec3::new(0.0, 2.5, 30.0), Vec3::new(3.0, 0.1, 0.1), [1.0; 3], false);
        world.add_player(Vec3::new(-60.0, 1.0, -60.0), 0.0);
        world.hour = Some(12.0);
        world.step(&Input::default());
        world
    }

    fn rail() -> Spot {
        Spot::perch((0..8).map(|i| Vec3::new(i as f32 * 0.7 - 2.4, 2.7, 30.0)).collect())
    }

    fn run(world: &mut World, birds: &mut Birds, steps: usize, mut each: impl FnMut(&World, &Birds)) -> Vec<Did> {
        let mut did = Vec::new();
        for _ in 0..steps {
            world.step(&Input::default());
            did.extend(birds.step(world, &[]));
            each(world, birds);
        }
        did
    }

    fn meadows(world: &World, birds: &mut Birds) {
        for (i, at) in [Vec2::new(0.0, 0.0), Vec2::new(-30.0, 10.0), Vec2::new(5.0, 45.0)].into_iter().enumerate() {
            birds.spots.push(Spot::ground(world, at, 2.0, 7, i as u64).expect("open ground"));
        }
    }

    #[test]
    fn a_flock_is_up_when_somebody_comes_near_and_comes_down_somewhere_else() {
        let mut world = country();
        let mut birds = Birds::new(3);
        meadows(&world, &mut birds);
        let flock = birds.flock(sparrow(), 7, Vec3::Y, 80.0);
        birds.settle(&mut world);
        birds.flocks[flock].stays = 1e6;
        let was = birds.flocks[flock].spot.expect("down somewhere");
        run(&mut world, &mut birds, 200, |_, _| ());
        assert_eq!(birds.count(flock), [7, 0, 0], "nobody near, they stay");
        // walking up to them
        let there = birds.spots[was].middle();
        world.move_thing("player", Pose::from_parts(there + Vec3::new(3.0, 0.0, 0.0), Quat::IDENTITY));
        birds.flocks[flock].stays = 1e6;
        let did = run(&mut world, &mut birds, 90, |_, _| ());
        assert_eq!(birds.count(flock), [0, 7, 0], "all of them, not only the nearest");
        assert_eq!(did.iter().filter(|d| d.what == Deed::Startled).count(), 1);
        assert_eq!(did.iter().filter(|d| d.what == Deed::TakesOff).count(), 7);
        run(&mut world, &mut birds, 60 * 25, |world, birds| {
            for p in birds.places(0) {
                assert!(p.y > world.height_at(p.x, p.z).unwrap() - 0.02, "in the ground at {p}");
            }
        });
        assert_eq!(birds.count(flock), [7, 0, 0], "down again");
        let spot = birds.flocks[flock].spot.unwrap();
        assert_ne!(spot, was);
        for (i, p) in birds.places(flock).enumerate() {
            assert!(p.distance(birds.seat(spot, i)) < 1.6, "at its own seat, to peck about");
        }
    }

    #[test]
    fn a_bang_sends_up_those_who_hear_it_and_no_others() {
        let mut world = country();
        let mut birds = Birds::new(5);
        meadows(&world, &mut birds);
        birds.spots.push(Spot::ground(&world, Vec2::new(-80.0, 80.0), 2.0, 7, 9).unwrap());
        let near = birds.flock(sparrow(), 7, Vec3::new(0.0, 1.0, 20.0), 50.0);
        let far = birds.flock(sparrow(), 7, Vec3::new(-80.0, 1.0, 80.0), 10.0);
        birds.settle(&mut world);
        (birds.flocks[0].stays, birds.flocks[1].stays) = (1e6, 1e6);
        let at = birds.spots[birds.flocks[near].spot.unwrap()].middle();
        world.make_noise(at + Vec3::new(25.0, 0.0, 0.0), 32.0);
        run(&mut world, &mut birds, 100, |_, _| ());
        assert_eq!((birds.count(near)[1], birds.count(far)[1]), (7, 0));
        assert_eq!(world.noises().count(), 0, "heard once");
    }

    #[test]
    fn they_fly_over_what_is_in_the_way() {
        let mut world = country();
        let half = Vec3::new(9.0, 3.0, 0.4);
        world.add_box("wall", Vec3::new(0.0, 4.0, 14.0), half, [1.0; 3], false);
        let mut birds = Birds::new(8);
        birds.spots.push(Spot::ground(&world, Vec2::new(0.0, 0.0), 2.0, 7, 1).unwrap());
        birds.spots.push(rail());
        let flock = birds.flock(sparrow(), 7, Vec3::Y, 80.0);
        birds.settle(&mut world);
        let mut trips = 0;
        for _ in 0..6 {
            birds.flocks[flock].stays = 0.0;
            let was = birds.flocks[flock].spot;
            run(&mut world, &mut birds, 60 * 14, |_, birds| {
                for p in birds.places(0) {
                    let off = (p - Vec3::new(0.0, 4.0, 14.0)).abs() - half;
                    assert!(off.max_element() > -0.02, "in the wall at {p}");
                }
            });
            trips += usize::from(birds.flocks[flock].spot != was);
            assert_eq!(birds.count(flock), [7, 0, 0]);
        }
        assert!(trips >= 4, "{trips}");
        // on the rail they stand on top of it
        if birds.spots[birds.flocks[flock].spot.unwrap()].place == Place::Perch {
            assert!(birds.places(flock).all(|p| (p.y - 2.6).abs() < 0.01));
        }
    }

    #[test]
    fn ducks_keep_to_the_water_and_splash_as_they_leave_it() {
        let mut world = country();
        let mut birds = Birds::new(2);
        for (i, at) in [Vec2::new(34.0, 0.0), Vec2::new(46.0, 2.0)].into_iter().enumerate() {
            birds.spots.push(Spot::water(&world, at, 3.0, 4, i as u64).expect("a pond"));
        }
        assert!(Spot::water(&world, Vec2::ZERO, 3.0, 4, 1).is_none(), "not on land");
        let duck = Bird { name: "duck".into(), long: 0.3, span: 0.85, habit: Habit::Swims, hops: false, wary: 6.0, ..sparrow() };
        let flock = birds.flock(duck, 4, Vec3::new(40.0, 0.0, 0.0), 30.0);
        birds.settle(&mut world);
        birds.flocks[flock].stays = 1e6;
        run(&mut world, &mut birds, 600, |world, birds| {
            assert!(birds.places(0).all(|p| p.y.abs() < 0.01 && afloat(world, Vec2::new(p.x, p.z))));
        });
        let at = birds.places(flock).next().unwrap();
        world.make_noise(at, 40.0);
        let did = run(&mut world, &mut birds, 60 * 20, |_, _| ());
        assert!(did.iter().filter(|d| d.what == Deed::Splashes).count() >= 8, "off it and onto it again");
        assert_eq!(birds.count(flock), [4, 0, 0]);
    }

    #[test]
    fn hens_run_and_go_round_the_house_and_up_to_roost() {
        let mut world = country();
        world.add_box("shed", Vec3::new(3.0, 2.0, 0.0), Vec3::new(1.0, 1.0, 1.0), [1.0; 3], false);
        world.step(&Input::default());
        let mut birds = Birds::new(4);
        birds.spots.push(rail());
        let hen = Bird { name: "hen".into(), long: 0.28, span: 0.6, habit: Habit::Struts, hops: false, wary: 2.5, ..sparrow() };
        let flock = birds.flock(hen, 4, Vec3::new(0.0, 1.0, 22.0), 9.0);
        birds.flocks[flock].home = Vec3::new(0.0, 1.0, 0.0);
        birds.flocks[flock].range = 6.0;
        birds.settle(&mut world);
        let shed = |p: Vec3| ((p - Vec3::new(3.0, 1.0, 0.0)).abs() - Vec3::ONE).max_element();
        let mut walked = 0.0;
        let mut was: Vec<Vec3> = birds.places(flock).collect();
        run(&mut world, &mut birds, 60 * 40, |_, birds| {
            for (p, w) in birds.places(0).zip(&mut was) {
                walked += p.distance(*w);
                *w = p;
                assert!(shed(p) > 0.0, "in the shed at {p}");
                assert!(Vec2::new(p.x, p.z).length() < 7.0, "out of the yard at {p}");
            }
        });
        assert!(walked > 20.0, "they go about: {walked}");
        // somebody comes: they run, and do not fly
        let at = birds.places(flock).next().unwrap();
        world.move_thing("player", Pose::from_parts(at + Vec3::new(0.8, 0.0, 0.0), Quat::IDENTITY));
        run(&mut world, &mut birds, 120, |_, _| ());
        assert!(birds.places(flock).next().unwrap().distance(at) > 1.5);
        assert_eq!(birds.count(flock), [4, 0, 0]);
        // at night they go up onto the rail
        world.move_thing("player", Pose::from_parts(Vec3::new(-60.0, 1.0, -60.0), Quat::IDENTITY));
        birds.flocks[flock].range = 60.0;
        world.hour = Some(22.0);
        run(&mut world, &mut birds, 60 * 100, |_, _| ());
        assert!(birds.places(flock).all(|p| p.y > 2.5), "{:?}", birds.places(flock).collect::<Vec<_>>());
    }

    #[test]
    fn a_shot_one_falls_and_another_comes_in_time() {
        let mut world = country();
        let mut birds = Birds::new(6);
        meadows(&world, &mut birds);
        let flock = birds.flock(sparrow(), 7, Vec3::Y, 80.0);
        birds.settle(&mut world);
        let at = birds.places(flock).next().unwrap();
        let from = at + Vec3::new(0.0, 0.06, -20.0);
        let (bird, far) = birds.first_hit(from, Vec3::Z, 100.0, 0.02).expect("met");
        assert!((far - 20.0).abs() < 3.0);
        assert!(birds.first_hit(from, Vec3::NEG_Z, 100.0, 0.02).is_none());
        assert_eq!(birds.hit(bird, Vec3::new(0.0, 1.0, 4.0)), Some(flock));
        assert_eq!(birds.hit(bird, Vec3::ZERO), None, "once");
        let did = run(&mut world, &mut birds, 120, |_, _| ());
        assert!(did.iter().any(|d| d.what == Deed::Drops));
        assert_eq!(birds.count(flock)[2], 1);
        let steps = ((LIES + RETURNS + 40.0) / DT) as usize;
        run(&mut world, &mut birds, steps, |_, _| ());
        assert_eq!(birds.count(flock)[2], 0);
    }

    #[test]
    fn a_hawk_goes_round_high_up_and_all_corners_of_all_birds_are_somewhere() {
        let mut world = country();
        let mut birds = Birds::new(1);
        meadows(&world, &mut birds);
        let hawk = Bird { name: "hawk".into(), long: 0.4, span: 1.2, habit: Habit::Soars, high: 45.0, flies: 11.0, ..sparrow() };
        let up = birds.flock(hawk, 1, Vec3::Y, 60.0);
        birds.flock(sparrow(), 7, Vec3::Y, 80.0);
        birds.settle(&mut world);
        let all = |world: &World, birds: &Birds| birds.meshes.iter().flatten().flat_map(|&m| world.mesh(m).vertices.clone()).collect::<Vec<_>>();
        let mut gone = 0.0;
        let mut was = birds.places(up).next().unwrap();
        run(&mut world, &mut birds, 60 * 60, |world, birds| {
            let p = birds.places(0).next().unwrap();
            assert!((30.0..70.0).contains(&p.y), "{p}");
            gone += p.distance(was);
            was = p;
            for v in all(world, birds) {
                assert!(Vec3::from_array(v.pos).is_finite() && Vec3::from_array(v.normal).is_finite());
            }
        });
        assert!(gone > 400.0, "{gone}");
        // stood on the ground, nothing of them is in it
        world.camera.fixed = Some((Vec3::new(0.0, 3.0, -5.0), Vec3::ZERO));
        birds.flocks[1].stays = 1e6;
        run(&mut world, &mut birds, 60 * 30, |_, _| ());
        if birds.count(1)[0] == 7 && birds.spots[birds.flocks[1].spot.unwrap()].place == Place::Ground {
            let low = all(&world, &birds).iter().filter(|v| v.pos != [0.0; 3]).map(|v| v.pos[1]).fold(f32::MAX, f32::min);
            assert!(low > 0.97, "{low}");
        }
    }

    /// What eighty birds cost a frame: `cargo test --release cost_of_birds -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement"]
    fn cost_of_birds() {
        let mut world = country();
        let mut birds = Birds::new(1);
        meadows(&world, &mut birds);
        for i in 0..12 {
            birds.spots.extend(Spot::ground(&world, Vec2::new(-80.0 + i as f32 * 9.0, -30.0), 2.0, 7, i));
        }
        (0..12).for_each(|_| drop(birds.flock(sparrow(), 7, Vec3::Y, 120.0)));
        birds.settle(&mut world);
        world.camera.fixed = Some((Vec3::new(0.0, 6.0, -60.0), Vec3::ZERO));
        let (mut step, mut draw) = (0.0, 0.0);
        for i in 0..1200 {
            world.step(&Input::default());
            if i % 200 == 0 {
                world.make_noise(Vec3::Y, 200.0);
            }
            let from = std::time::Instant::now();
            birds.step(&mut world, &[]);
            step += from.elapsed().as_secs_f64();
            let from = std::time::Instant::now();
            birds.draw(&mut world);
            draw += from.elapsed().as_secs_f64();
        }
        println!("{:.3} ms a step for {} birds, {:.3} of it drawing", step / 1.2, birds.birds.len(), draw / 1.2);
    }
}
