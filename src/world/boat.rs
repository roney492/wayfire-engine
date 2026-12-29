//! A boat: a hull borne up by the water under it, rowed or driven by a motor, and those who sit in it.
//!
//! `world.add_boat("skiff", Boat { .. }, mesh, at, yaw)` puts one on the water, the player's own keys work
//! it once `embark` has put them in its first seat, and `boat("skiff")` says how it goes. The water is felt
//! at eight points of the hull, each where the surface is there and then, so that it sits, tips, comes back
//! and rides a wave by the same sum. The hull is solid as the game says: it knocks against what stands,
//! runs aground, and throws whoever it runs into as a car does (`car_hits`). The game draws those in it,
//! the oars and the wheel, by `boat_seat` and `BoatState`, and makes its sounds by `BoatBlow`.
//!
//! A script reads `skiff.speed`, `skiff.sits` (metres deeper than empty), `skiff.heel` and `skiff.pitch`
//! (degrees), `skiff.facing`, `skiff.health`, `skiff.riders`, `skiff.aground`, `skiff.blow` and
//! `skiff.in`: how deep the bodies of those who sit in it are in its hull.

use super::*;

/// Kilograms in a cubic metre of water, and in somebody who sits in a boat.
const WATER: f32 = 1000.0;
const RIDER: f32 = 75.0;
const GRAVITY: f32 = 9.81;
/// Where the water is felt, as shares of the hull's breadth and length from its middle, and how much of
/// the box round its waterline the hull fills.
const FELT: [[f32; 2]; 8] = [[0.3, 0.4], [-0.3, 0.4], [0.3, 0.14], [-0.3, 0.14], [0.3, -0.14], [-0.3, -0.14], [0.3, -0.4], [-0.3, -0.4]];
const FILLS: f32 = 0.7;
/// How much of what would just stop it bobbing the water takes.
const DAMPS: f32 = 0.45;
/// How much deeper one that is stove in sits, metres.
const SWAMPED: f32 = 0.1;
/// Farther than this from the player and the camera nobody sees one, and it lies still.
const AWAKE: f32 = 90.0;
/// Seconds to step to its side, to get in, and to get out again.
const STEP_TO: f32 = 0.35;
const BOARD: f32 = 1.5;
/// How much longer it takes to climb in out of the water, or to let oneself down into it.
const SOAKED: f32 = 1.5;
/// How far from where it is tied up a boat can be, in metres.
const ROPE: f32 = 3.0;
/// One is in reach of a hand this far from its side, and gets out on to what is no farther than this.
const NEAR: f32 = 1.5;
/// Slower than this one can step out of it on to something.
const STEADY: f32 = 1.2;
/// A loss of so much speed at once is a blow.
const BLOW: f32 = 0.35;

/// How a boat is driven.
#[derive(Clone, Copy, Debug)]
pub enum Power {
    /// A pair of oars: where the left one goes over the side, how far out from the middle a blade bites,
    /// the newtons of a pull at each, and the seconds of a stroke.
    Oars { lock: Vec3, blade: f32, pull: f32, stroke: f32 },
    /// A motor that swings to steer: where it pushes, and with how many newtons.
    Motor { at: Vec3, push: f32 },
}

/// A seat: the floor under it, and how far round from the way of the bow whoever sits there faces.
#[derive(Clone, Copy, Debug)]
pub struct Berth {
    pub floor: Vec3,
    pub turned: f32,
}

/// What a boat is made to be. Its own measure has the bow to +Z, +X to the left, and its origin in the
/// middle, on the water when nobody is in it.
#[derive(Clone)]
pub struct Boat {
    pub mass: f32,
    /// Length and breadth, and how high its sides stand over the water and its keel goes under.
    pub long: f32,
    pub wide: f32,
    pub side: f32,
    pub deep: f32,
    /// What the water holds it back by: newtons at a metre a second, along it and across, growing by the
    /// square of the speed.
    pub drag: [f32; 2],
    pub power: Power,
    /// The first is where it is worked from.
    pub berths: Vec<Berth>,
    /// What of it is solid.
    pub solids: Vec<(SharedShape, Pose)>,
    /// Metres a second it can strike something at and take no harm.
    pub tough: f32,
}

/// What is asked of a boat, for `World::steer_boat`: ahead 1 to back -1, left -1 to right 1, and whether
/// it is hurried.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Helm {
    pub ahead: f32,
    pub turn: f32,
    pub hurry: bool,
}

/// How an oar is held: how far through its sweep the grip is, -1 toward the stern to 1 toward the bow
/// at a pull ahead, and how far the blade is out of the water, 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Oar {
    pub sweep: f32,
    pub up: f32,
}

/// Something a boat has struck, or that struck it: the thing's name, how fast they met, and where.
#[derive(Clone, Debug)]
pub struct BoatBlow {
    pub what: String,
    pub speed: f32,
    pub at: Vec3,
}

/// How a boat is, from `World::boat`.
#[derive(Clone, Debug)]
pub struct BoatState {
    pub at: Pose,
    pub velocity: Vec3,
    /// Metres a second the way its bow points.
    pub speed: f32,
    pub facing: f32,
    /// How much of its push the motor gives, -1 to 1, and how far it is swung, to the right positive.
    pub revs: f32,
    pub steer: f32,
    /// The left oar and the right.
    pub oars: [Oar; 2],
    /// Strokes begun since it was made.
    pub strokes: u32,
    pub health: f32,
    /// How fast it slides over ground, 0 for one that floats free.
    pub aground: f32,
    /// What it struck in the last step, and how hard it came down on the water.
    pub blow: Option<BoatBlow>,
    pub slap: f32,
    /// Nobody is near, and it lies as it is.
    pub laid_up: bool,
}

/// Where somebody sits who is in a boat, for a game that poses them.
#[derive(Clone, Copy, Debug)]
pub struct BoatSeat {
    pub berth: usize,
    /// Where their feet are, and which way they face.
    pub floor: Vec3,
    pub facing: f32,
    /// How the boat is turned, tipped and rolled.
    pub turn: Quat,
    /// 0 sat to 1 on their feet beside the boat, and whether they are on the way in, not out.
    pub stood: f32,
    pub boarding: bool,
    /// Where beside it they come from or go to, whether that is the water, and which side of the boat it
    /// is on, 1 the left.
    pub beside: Vec3,
    pub wet: bool,
    pub side: f32,
}

#[derive(Clone, Copy)]
enum Going {
    In,
    Sat,
    Out,
}

struct Crew {
    walker: String,
    berth: usize,
    going: Going,
    time: f32,
    /// Where they were when they asked, and where they get in from or out to.
    from: Vec3,
    beside: Vec3,
    wet: bool,
    side: f32,
}

impl Crew {
    fn stood(&self) -> f32 {
        match self.going {
            Going::In => 1.0 - ((self.time - STEP_TO) / self.takes()).clamp(0.0, 1.0),
            Going::Sat => 0.0,
            Going::Out => (self.time / self.takes()).min(1.0),
        }
    }

    /// The seconds of getting in or out.
    fn takes(&self) -> f32 {
        if self.wet { BOARD * SOAKED } else { BOARD }
    }
}

struct Floating {
    name: String,
    spec: Boat,
    body: RigidBodyHandle,
    crew: Vec<Crew>,
    /// What a sitter's head and shoulders are solid as, by berth.
    heads: Vec<ColliderHandle>,
    asked: Helm,
    revs: f32,
    steer: f32,
    /// How far through a stroke the oars are, and how much of it each shows, back less than 0.
    phase: f32,
    pulls: [f32; 2],
    strokes: u32,
    health: f32,
    /// Where it is tied, and the way it lies there.
    moored: Option<(Vec2, f32)>,
    /// Nobody is near: it lies as it is.
    laid_up: bool,
    was: (Vec3, Vec3),
    aground: f32,
    blow: Option<BoatBlow>,
    slap: f32,
    /// What it last struck, and in which frame.
    told: (String, u64),
    looked: f32,
}

#[derive(Default)]
pub(super) struct Boats {
    list: Vec<Floating>,
}

fn eased(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A yaw brought to between -PI and PI.
fn wrapped(angle: f32) -> f32 {
    (angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

fn yaw_of(rotation: Quat) -> f32 {
    let ahead = rotation * Vec3::Z;
    ahead.x.atan2(ahead.z)
}

fn toward(from: f32, to: f32, by: f32) -> f32 {
    from + (to - from).clamp(-by, by)
}

impl Floating {
    /// Square metres of water that each of the felt points stands for.
    fn share(&self) -> f32 {
        self.spec.long * self.spec.wide * FILLS / FELT.len() as f32
    }

    /// Oar `k`, 0 the left, as it is held now.
    fn oar(&self, k: usize) -> Oar {
        let round = self.phase * std::f32::consts::TAU;
        let (much, way) = (self.pulls[k].abs(), self.pulls[k].signum());
        Oar { sweep: -round.cos() * way * much, up: 1.0 - much * eased(-0.1, 0.25, round.sin()) }
    }

    fn worked(&self) -> bool {
        self.crew.iter().any(|c| c.berth == 0) && self.crew.iter().all(|c| matches!(c.going, Going::Sat))
    }
}

impl World {
    /// A boat lying at `at`, on the water with nobody in it, its bow the way of `yaw` (zero is +Z), drawn
    /// as `mesh`. `remove_thing(name)` takes it away and `move_thing(name, ..)` moves it.
    pub fn add_boat(&mut self, name: &str, boat: Boat, mesh: usize, at: Vec3, yaw: f32) {
        if self.things.iter().any(|t| t.name == name) {
            return self.mistake(format!("add_boat {name}: there is a thing of that name already"));
        }
        let id = self.name_id(name) as u128;
        let (m, w, l) = (boat.mass, boat.wide, boat.long);
        // a shell, heavier at its edge than a slab is
        let inertia = Vec3::new(l * l / 9.0, (l * l + w * w) / 10.0, w * w / 5.0) * m;
        let body = RigidBodyBuilder::dynamic()
            .pose(Pose::from_parts(at, Quat::from_rotation_y(yaw)))
            .ccd_enabled(true)
            .can_sleep(false)
            .additional_mass_properties(MassProperties::new(Vec3::Y * (boat.side - boat.deep) * 0.3, m, inertia));
        let body = self.physics.insert_body(body);
        for (shape, place) in &boat.solids {
            let part = ColliderBuilder::new(shape.clone()).position(*place).density(0.0).friction(0.2).restitution(0.1);
            self.physics.insert_collider(part.user_data(id).collision_groups(loose_groups()), Some(body));
        }
        let heads = boat.berths.iter().map(|berth| {
            let part = ColliderBuilder::capsule_y(0.25, 0.2).translation(berth.floor + Vec3::Y * 0.87).density(0.0).enabled(false);
            self.physics.insert_collider(part.user_data(id).collision_groups(loose_groups()), Some(body))
        });
        let heads = heads.collect();
        self.things.push(Thing { name: name.into(), mesh, look: Look::Plain, body, local: Mat4::IDENTITY, moved: false, bones: Vec::new(), worn: Default::default(), sway: Default::default(), hidden: false, tint: [1.0; 4], wave: [0.0; 4] });
        self.boats.list.push(Floating {
            name: name.into(),
            spec: boat,
            body,
            crew: Vec::new(),
            heads,
            asked: Helm::default(),
            revs: 0.0,
            steer: 0.0,
            phase: 0.75,
            pulls: [0.0; 2],
            strokes: 0,
            health: 1.0,
            moored: None,
            laid_up: false,
            was: (at, Vec3::ZERO),
            aground: 0.0,
            blow: None,
            slap: 0.0,
            told: Default::default(),
            looked: 0.0,
        });
    }

    fn boat_index(&self, name: &str) -> Option<usize> {
        self.boats.list.iter().position(|b| b.name == name)
    }

    pub(crate) fn is_boat(&self, body: RigidBodyHandle) -> bool {
        self.boats.list.iter().any(|b| b.body == body)
    }

    /// The boat this walker is in, and which of its crew they are.
    fn embarked(&self, walker: &str) -> Option<(usize, usize)> {
        self.boats.list.iter().enumerate().find_map(|(i, b)| Some((i, b.crew.iter().position(|c| c.walker == walker)?)))
    }

    /// The boat this walker is in.
    pub fn in_boat(&self, walker: &str) -> Option<&str> {
        self.embarked(walker).map(|(i, _)| self.boats.list[i].name.as_str())
    }

    /// Who is in a boat, whoever works it first.
    pub fn crew(&self, boat: &str) -> Vec<&str> {
        let Some(i) = self.boat_index(boat) else { return Vec::new() };
        let mut crew: Vec<_> = self.boats.list[i].crew.iter().map(|c| (c.berth, c.walker.as_str())).collect();
        crew.sort();
        crew.into_iter().map(|c| c.1).collect()
    }

    /// How the boat of this name is.
    pub fn boat(&self, name: &str) -> Option<BoatState> {
        let boat = &self.boats.list[self.boat_index(name)?];
        let body = &self.physics.bodies[boat.body];
        let at = *body.position();
        Some(BoatState {
            at,
            velocity: body.linvel(),
            speed: body.linvel().dot(at.rotation * Vec3::Z),
            facing: yaw_of(at.rotation),
            revs: boat.revs,
            steer: boat.steer,
            oars: [0, 1].map(|k| boat.oar(k)),
            strokes: boat.strokes,
            health: boat.health,
            aground: boat.aground,
            blow: boat.blow.clone(),
            slap: boat.slap,
            laid_up: boat.laid_up,
        })
    }

    /// Where this walker sits, if they are in a boat.
    pub fn boat_seat(&self, walker: &str) -> Option<BoatSeat> {
        let (i, k) = self.embarked(walker)?;
        let boat = &self.boats.list[i];
        let crew = &boat.crew[k];
        let at = *self.physics.bodies[boat.body].position();
        let (floor, facing) = self.crew_at(i, k);
        Some(BoatSeat {
            berth: crew.berth,
            floor,
            facing,
            turn: at.rotation,
            stood: crew.stood(),
            boarding: matches!(crew.going, Going::In),
            beside: crew.beside,
            wet: crew.wet,
            side: crew.side,
        })
    }

    /// Work a boat that the player does not: what is given holds until the next call.
    pub fn steer_boat(&mut self, name: &str, helm: Helm) -> bool {
        let Some(i) = self.boat_index(name) else { return false };
        self.boats.list[i].asked = helm;
        true
    }

    /// Tie a boat up where it lies, or let it go. One that is tied is drawn back there by a slack rope.
    pub fn moor(&mut self, name: &str, tied: bool) -> bool {
        let Some(i) = self.boat_index(name) else { return false };
        let at = self.physics.bodies[self.boats.list[i].body].position();
        self.boats.list[i].moored = tied.then(|| (Vec2::new(at.translation.x, at.translation.z), yaw_of(at.rotation)));
        true
    }

    /// Give a boat a push over the water, in metres a second.
    pub fn shove_boat(&mut self, name: &str, by: Vec3) -> bool {
        let Some(i) = self.boat_index(name) else { return false };
        let body = &mut self.physics.bodies[self.boats.list[i].body];
        body.set_linvel(body.linvel() + by, true);
        true
    }

    /// How whole it is, 1 as new to 0 stove in: it goes the worse and sits the deeper the less.
    pub fn set_boat_health(&mut self, name: &str, health: f32) -> bool {
        let Some(i) = self.boat_index(name) else { return false };
        self.boats.list[i].health = health.clamp(0.0, 1.0);
        true
    }

    /// The nearest boat with a free seat whose side this walker stands or swims within reach of.
    pub fn boat_near(&self, walker: &str) -> Option<&str> {
        let w = self.walker(walker)?;
        let feet = self.feet_of(w);
        let swims = self.swimming(walker).is_some();
        let near = self.boats.list.iter().filter_map(|boat| {
            let at = self.physics.bodies[boat.body].position();
            let to = at.inverse_transform_point(feet);
            let off = Vec2::new((to.x.abs() - boat.spec.wide * 0.5).max(0.0), (to.z.abs() - boat.spec.long * 0.5).max(0.0)).length();
            let level = if swims { to.y < 0.0 } else { (-1.0..1.4).contains(&to.y) };
            let upright = (at.rotation * Vec3::Y).y > 0.7;
            (off < NEAR && level && upright && boat.crew.len() < boat.spec.berths.len()).then_some((off, boat.name.as_str()))
        });
        near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|n| n.1)
    }

    /// Put a walker into a boat: into its first seat if they are to work it, or else into the free one
    /// nearest them. They step to its side, or swim there, and climb in. False with no such seat free.
    pub fn embark(&mut self, name: &str, walker: &str, works: bool) -> bool {
        let Some(i) = self.boat_index(name) else { return false };
        let Some(from) = self.walker(walker).filter(|w| !w.held).map(|w| self.feet_of(w)) else { return false };
        if self.riding(walker).is_some() {
            return false;
        }
        let boat = &self.boats.list[i];
        let at = *self.physics.bodies[boat.body].position();
        let free = (0..boat.spec.berths.len()).filter(|&b| (b == 0) == works && boat.crew.iter().all(|c| c.berth != b));
        let far = |b: &usize| from.distance(at * boat.spec.berths[*b].floor);
        let Some(berth) = free.min_by(|a, b| far(a).total_cmp(&far(b))) else { return false };
        let wet = self.swimming(walker).is_some();
        let to = at.inverse_transform_point(from);
        let side = if to.x < 0.0 { -1.0 } else { 1.0 };
        let abreast = boat.spec.berths[berth].floor.z;
        let half = boat.spec.wide * 0.5;
        let beside = if wet {
            (at * Vec3::new(side * (half + 0.42), 0.0, abreast)).with_y(from.y)
        } else {
            // the best place to stand by the seat, or else they get in from where they are
            let there = [abreast, to.z.clamp(abreast - 0.8, abreast + 0.8)].into_iter().flat_map(|z| [0.3, 0.55, 0.8].map(|out| (z, out)));
            let stands = |(z, out): (f32, f32)| {
                let p = at * Vec3::new(side * (half + out), 0.0, z);
                let floor = self.floor_below(p.with_y(from.y + 0.6))?;
                let feet = p.with_y(floor + 0.02);
                ((floor - from.y).abs() < 0.4 && self.room_at(feet, 0.2)).then_some(feet)
            };
            there.into_iter().find_map(stands).unwrap_or(from)
        };
        self.let_go(walker);
        self.leave_water(walker);
        let boat = &mut self.boats.list[i];
        boat.crew.push(Crew { walker: walker.into(), berth, going: Going::In, time: 0.0, from, beside, wet, side });
        boat.looked = 10.0;
        self.place_crew(i);
        true
    }

    /// Let a walker out of the boat they are in: on to a jetty or a bank that is within a step of it when
    /// it lies steady, or else over its side into the water.
    pub(super) fn disembark(&mut self, walker: &str) -> bool {
        let Some((i, k)) = self.embarked(walker) else { return false };
        let crew = &self.boats.list[i].crew[k];
        match crew.going {
            Going::Out => return true,
            // half way in, they go back from where they are
            Going::In => {
                let done = crew.stood();
                let crew = &mut self.boats.list[i].crew[k];
                (crew.going, crew.time) = (Going::Out, done * crew.takes());
                return true;
            }
            Going::Sat => {}
        }
        let (beside, wet, side) = self.way_off(i, k);
        let crew = &mut self.boats.list[i].crew[k];
        (crew.going, crew.time, crew.beside, crew.wet, crew.side) = (Going::Out, 0.0, beside, wet, side);
        true
    }

    /// Whether this walker, sat in a boat, would step out of it on to something and not into the water.
    pub fn can_step_off(&self, walker: &str) -> bool {
        self.embarked(walker).is_some_and(|(i, k)| !self.way_off(i, k).1)
    }

    /// Where one of the crew gets out to, whether that is the water, and on which side.
    fn way_off(&self, i: usize, k: usize) -> (Vec3, bool, f32) {
        let boat = &self.boats.list[i];
        let body = &self.physics.bodies[boat.body];
        let at = *body.position();
        let sat = boat.spec.berths[boat.crew[k].berth].floor;
        let half = boat.spec.wide * 0.5;
        let level = self.water_at(at.translation.x, at.translation.z).unwrap_or(f32::MIN);
        let mut dry: Option<(f32, Vec3, f32)> = None;
        let places = [1.0, -1.0].into_iter().flat_map(|side| [0.0, 0.7, -0.7].into_iter().flat_map(move |dz| [0.3, 0.55, 0.8, 1.05].map(move |out| (side, dz, out))));
        for (side, dz, out) in places.filter(|_| body.linvel().length() < STEADY) {
            let p = at * Vec3::new(side * (half + out), 0.0, sat.z + dz);
            let Some(floor) = self.floor_below(p + Vec3::Y * 1.3) else { continue };
            // round feet on a slope touch it beside the middle, and so stand higher than the ground there
            let bare = self.height_at(p.x, p.z).is_some_and(|h| (h - floor).abs() < 0.05);
            let slope = if bare { 0.32 * (1.0 / self.normal_at(p.x, p.z).y.max(0.5) - 1.0) } else { 0.0 };
            let feet = p.with_y(floor + 0.02 + slope);
            let cost = out + dz.abs() * 0.5 + (level - floor).max(0.0) * 2.0;
            if (floor - (at * sat).y).abs() < 1.0 && floor > level - 0.6 && dry.is_none_or(|d| cost < d.0) && self.room_at(feet, 0.25) {
                dry = Some((cost, feet, side));
            }
        }
        if let Some((_, feet, side)) = dry {
            return (feet, false, side);
        }
        let water = |side: f32| {
            let p = at * Vec3::new(side * (half + 0.5), 0.0, sat.z);
            let bed = self.height_at(p.x, p.z).unwrap_or(f32::MIN);
            p.with_y((level - 1.2).max(bed + 0.02))
        };
        let own = if sat.x < -0.1 { -1.0 } else { 1.0 };
        let side = [own, -own].into_iter().find(|&side| self.room_at(water(side), 0.28)).unwrap_or(own);
        (water(side), true, side)
    }

    /// Everybody in it is thrown into the water beside it: their names.
    pub fn spill(&mut self, name: &str) -> Vec<String> {
        let Some(i) = self.boat_index(name) else { return Vec::new() };
        let thrown: Vec<String> = self.boats.list[i].crew.iter().map(|c| c.walker.clone()).collect();
        for walker in &thrown {
            self.throw_out(walker);
        }
        thrown
    }

    /// One of the crew is thrown into the water beside it.
    pub fn throw_out(&mut self, walker: &str) -> bool {
        let Some((i, k)) = self.embarked(walker) else { return false };
        let (beside, wet, _) = self.way_off(i, k);
        let over = beside + Vec3::Y * if wet { 0.9 } else { 0.0 };
        let yaw = self.boat_seat(walker).map_or(0.0, |s| s.facing);
        self.move_thing(walker, Pose::from_parts(over, Quat::from_rotation_y(yaw)));
        true
    }

    /// A walker whom the game puts somewhere else is no longer in their boat.
    pub(super) fn off_boat(&mut self, walker: &str) {
        let Some((i, k)) = self.embarked(walker) else { return };
        self.boats.list[i].crew.remove(k);
        self.release_walker(walker);
        self.seat_heads(i);
    }

    pub(super) fn remove_boat(&mut self, body: RigidBodyHandle) {
        let Some(i) = self.boats.list.iter().position(|b| b.body == body) else { return };
        let boat = self.boats.list.remove(i);
        for crew in &boat.crew {
            self.release_walker(&crew.walker);
        }
    }

    /// Where one of the crew would stand if they were out of it: for a game that saves while they are in.
    pub(super) fn boat_exit(&self, walker: &str) -> Option<Vec3> {
        self.embarked(walker).map(|(i, k)| self.way_off(i, k).0)
    }

    /// Who sits up in it is in the way of what is over it, as a low bridge.
    fn seat_heads(&mut self, i: usize) {
        let boat = &self.boats.list[i];
        for (berth, &head) in boat.heads.iter().enumerate() {
            let sat = boat.crew.iter().any(|c| c.berth == berth && matches!(c.going, Going::Sat));
            self.physics.colliders[head].set_enabled(sat);
        }
    }

    /// Where the feet of one of the crew are, and the way they face.
    fn crew_at(&self, i: usize, k: usize) -> (Vec3, f32) {
        let boat = &self.boats.list[i];
        let crew = &boat.crew[k];
        let at = *self.physics.bodies[boat.body].position();
        let berth = boat.spec.berths[crew.berth];
        let (sat, yaw) = (at * berth.floor, yaw_of(at.rotation));
        let ahead = wrapped(yaw + berth.turned);
        // to its side first
        let across = wrapped(yaw - crew.side * std::f32::consts::FRAC_PI_2);
        if matches!(crew.going, Going::In) && crew.time < STEP_TO {
            let share = crew.time / STEP_TO;
            return (crew.from.lerp(crew.beside, share), across);
        }
        let out = crew.stood();
        if out == 0.0 {
            return (sat, ahead);
        }
        let turned = wrapped(ahead + wrapped(across - ahead) * eased(0.0, 0.75, out));
        if crew.wet {
            // a swimmer lies along the way they face, and so along the boat and not into it
            let turned = wrapped(turned + wrapped(yaw - turned) * eased(0.82, 1.0, out));
            // up beside it until the hips are over its side, and then across
            let over = (at * Vec3::new(crew.side * boat.spec.wide * 0.5, boat.spec.side - 0.5, berth.floor.z)).y;
            let share = 1.0 - eased(0.12, 0.62, out);
            let flat = crew.beside.lerp(sat, share);
            let high = if out > 0.5 { over + (crew.beside.y - over) * eased(0.5, 1.0, out) } else { sat.y + (over - sat.y) * eased(0.0, 0.4, out) };
            return (flat.with_y(high), turned);
        }
        let share = 1.0 - eased(0.15, 0.95, out);
        let flat = crew.beside.lerp(sat, share);
        (flat.with_y(crew.beside.y + (sat.y - crew.beside.y) * (1.0 - eased(0.3, 0.9, out))), turned)
    }

    fn place_crew(&mut self, i: usize) {
        for k in 0..self.boats.list[i].crew.len() {
            let (feet, facing) = self.crew_at(i, k);
            let name = self.boats.list[i].crew[k].walker.clone();
            self.hold_at(&name, feet, facing);
        }
    }

    /// Before the physics step: what the water, the oars and the motor do to each boat.
    pub(super) fn work_boats(&mut self, input: &Input) {
        for i in 0..self.boats.list.len() {
            if self.lies_up(i) {
                continue;
            }
            let mut helm = self.boats.list[i].asked;
            let boat = &self.boats.list[i];
            if self.controls.on && boat.crew.iter().any(|c| c.berth == 0 && c.walker == "player") {
                let any = |keys: &[String]| keys.iter().any(|k| self.held(k));
                let pedals = any(&self.controls.gas) as i8 as f32 - any(&self.controls.brake) as i8 as f32;
                helm.ahead = (helm.ahead + input.forward + pedals).clamp(-1.0, 1.0);
                helm.turn = (helm.turn + input.right).clamp(-1.0, 1.0);
                helm.hurry |= input.run;
            }
            if !boat.worked() && boat.asked == Helm::default() || boat.health == 0.0 {
                helm = Helm::default();
            }
            self.work_boat(i, helm);
            // what is in its way is knocked out of it
            let (name, body, spec) = (self.boats.list[i].name.clone(), self.boats.list[i].body, &self.boats.list[i].spec);
            let (mass, half, top) = (spec.mass, Vec2::new(spec.wide, spec.long) * 0.5, spec.side + 0.75);
            let kept = self.run_into(&name, body, *self.physics.bodies[body].position(), mass, half, [-1.6, top]);
            self.boats.list[i].was.1 *= kept;
        }
    }

    /// Whether nobody is near enough to a boat for it to be worked out, and it lies as it is.
    fn lies_up(&mut self, i: usize) -> bool {
        let boat = &self.boats.list[i];
        let at = self.physics.bodies[boat.body].translation();
        let near = |p: Vec3| p.distance(at) < AWAKE;
        let seen = self.walker("player").is_none_or(|w| near(self.physics.bodies[w.body].translation())) || self.camera.fixed.is_some_and(|c| near(c.0));
        let up = !seen && boat.crew.is_empty() && boat.asked == Helm::default();
        if up != boat.laid_up {
            let kind = if up { RigidBodyType::KinematicPositionBased } else { RigidBodyType::Dynamic };
            let boat = &mut self.boats.list[i];
            (boat.laid_up, boat.blow, boat.slap, boat.aground) = (up, None, 0.0, 0.0);
            boat.was = (at, Vec3::ZERO);
            let body = &mut self.physics.bodies[boat.body];
            body.set_linvel(Vec3::ZERO, false);
            body.set_angvel(Vec3::ZERO, false);
            body.set_body_type(kind, true);
        }
        up
    }

    fn work_boat(&mut self, i: usize, helm: Helm) {
        let boat = &self.boats.list[i];
        let at = *self.physics.bodies[boat.body].position();
        let (up, ahead, left) = (at.rotation * Vec3::Y, at.rotation * Vec3::Z, at.rotation * Vec3::X);
        let weight = boat.spec.mass + RIDER * boat.crew.len() as f32;
        let (share, tall) = (boat.share(), boat.spec.side + boat.spec.deep);
        let empty = boat.spec.mass / (WATER * share * FELT.len() as f32);
        // the height of the water over each point, less what one that is stove in has let in
        let low = empty - SWAMPED * (1.0 - boat.health);
        let felt: [(Vec3, f32); FELT.len()] = FELT.map(|[x, z]| {
            let p = at * Vec3::new(x * boat.spec.wide, -low, z * boat.spec.long);
            (p, self.water_at(p.x, p.z).map_or(0.0, |level| (level - p.y).clamp(0.0, tall)))
        });
        // the weight of each, more and more of it the farther in they are, and never past its side
        let seats: Vec<(Vec3, f32)> = (0..boat.crew.len()).map(|k| {
            let mut spot = at.inverse_transform_point(self.crew_at(i, k).0);
            spot.x = spot.x.clamp(-boat.spec.wide * 0.3, boat.spec.wide * 0.3);
            (at * spot, 1.0 - eased(0.1, 0.9, boat.crew[k].stood()))
        }).collect();

        let boat = &mut self.boats.list[i];
        let whole = 0.35 + 0.65 * boat.health;
        let body = &mut self.physics.bodies[boat.body];
        let stiff = WATER * GRAVITY * share;
        let damp = 2.0 * (stiff * weight / FELT.len() as f32).sqrt() * DAMPS;
        let mut wet = 0.0;
        for (p, under) in felt {
            if under > 0.0 {
                wet += 1.0 / FELT.len() as f32;
                let rises = body.velocity_at_point(p).y;
                // the water pushes up and never pulls down
                let lift = (stiff * under - damp * rises).max(0.0);
                body.apply_impulse_at_point(Vec3::Y * lift * DT, p, true);
            }
        }
        for (p, share) in seats {
            body.apply_impulse_at_point(Vec3::NEG_Y * RIDER * share * GRAVITY * DT, p, true);
        }
        let velocity = body.linvel();
        let (along, across) = (velocity.dot(ahead), velocity.dot(left));
        let turning = body.angvel();
        let mut push = 0.0;
        if wet > 0.0 {
            // no more than stops it in the step
            let holds = |v: f32, k: f32, slow: f32| -(v * (k * v.abs() + slow)).clamp(-v.abs() * weight / DT, v.abs() * weight / DT);
            let [ka, kb] = boat.spec.drag;
            let drags = ahead * holds(along, ka, ka * 0.3) + left * holds(across, kb, kb * 0.3);
            body.apply_impulse(drags * wet * DT, true);
            // it turns no more easily than it goes sideways
            let round = kb * boat.spec.long.powi(3) / 40.0;
            let spin = turning.dot(up);
            let inertia = weight * boat.spec.long * boat.spec.long / 10.0;
            let slows = (spin * (round * spin.abs() + round * 0.6)).clamp(-spin.abs() * inertia / DT, spin.abs() * inertia / DT);
            body.apply_torque_impulse(-up * slows * wet * DT, true);
            // over on its side or its back it comes round again
            if up.y < 0.75 {
                let axis = up.cross(Vec3::Y).normalize_or(ahead);
                let rights = weight * GRAVITY * boat.spec.wide * 0.5;
                body.apply_torque_impulse((axis * rights - turning * rights * 0.35) * DT, true);
            }
        }
        match boat.spec.power {
            Power::Oars { lock, blade, pull, stroke } => {
                // the oar on the outside of a turn pulls, and the other backs with nobody going ahead
                let wants = [helm.ahead + helm.turn, helm.ahead - helm.turn].map(|w| w.clamp(-1.0, 1.0));
                let rows = wants.iter().any(|w| w.abs() > 0.1);
                let still = boat.pulls.iter().all(|p| p.abs() < 0.02);
                if rows && still {
                    // reach out first
                    boat.phase = 0.8;
                }
                for (pulls, want) in boat.pulls.iter_mut().zip(wants) {
                    // from ahead to back by way of rest
                    let to = if rows && *pulls * want >= 0.0 { want } else { 0.0 };
                    *pulls = toward(*pulls, to, 2.5 * DT);
                }
                if rows || !still {
                    let before = boat.phase;
                    boat.phase = (before + DT / stroke * if helm.hurry { 1.35 } else { 1.0 }).fract();
                    boat.strokes += u32::from(boat.phase < before && rows);
                }
                let bites = (boat.phase * std::f32::consts::TAU).sin().max(0.0) * std::f32::consts::FRAC_PI_2;
                for (k, side) in [1.0, -1.0].into_iter().enumerate() {
                    let force = pull * bites * boat.pulls[k] * whole * wet * if helm.hurry { 1.35 } else { 1.0 };
                    push += force;
                    body.apply_impulse_at_point(ahead * force * DT, at * Vec3::new(side * blade, 0.0, lock.z), true);
                }
            }
            Power::Motor { at: place, push: most } => {
                let back = if helm.ahead < 0.0 { 0.35 } else { 1.0 };
                boat.revs = toward(boat.revs, helm.ahead * back, 1.3 * DT);
                boat.steer = toward(boat.steer, helm.turn, 2.2 * DT);
                let swung = boat.steer * 0.5;
                // out of the water it drives nothing; the wash over it steers with the motor idle
                let deep = self.water.as_ref().is_some_and(|w| (at * place).y < w.level + 0.1);
                push = if deep { boat.revs * most * whole } else { 0.0 };
                let steers = 45.0 * along * along.abs() * f32::from(u8::from(deep));
                let force = ahead * push * swung.cos() + left * (push + steers) * swung.sin();
                body.apply_impulse_at_point(force * DT, (at * place).with_y(at.translation.y), true);
                // it leans into its turns, lifts its bow as it gathers way, and rides higher going fast
                let lean = -ahead * weight * along * turning.dot(up) * 0.75;
                let rear = -left * push * boat.spec.long * 0.55;
                body.apply_torque_impulse((lean + rear) * wet * DT, true);
                let planes = (along * along * 0.03).min(0.35) * weight * GRAVITY * wet;
                body.apply_impulse(Vec3::Y * planes * DT, true);
            }
        }
        // it does not go on up a beach by its way alone, and slides back down as it will
        if boat.aground > 0.0 && velocity.y > 0.01 {
            let speed = velocity.length();
            body.apply_impulse(-velocity * (weight * (DT * (5.0 + speed) / speed).min(1.0)), true);
        }
        // drawn back to where it is tied
        if let Some((spot, yaw)) = boat.moored {
            let here = Vec2::new(at.translation.x, at.translation.z);
            // one that a game has put somewhere else is tied up there
            let (spot, yaw) = if here.distance(spot) > ROPE { (here, yaw_of(at.rotation)) } else { (spot, yaw) };
            boat.moored = Some((spot, yaw));
            let off = spot - here;
            let pull = (off * weight * 0.8).clamp_length_max(weight * 0.6);
            body.apply_impulse(Vec3::new(pull.x, 0.0, pull.y) * DT, true);
            let back = wrapped(yaw - yaw_of(at.rotation)).clamp(-0.5, 0.5);
            body.apply_torque_impulse(Vec3::Y * back * weight * boat.spec.long * 0.6 * DT, true);
        }
        // what of its way is its own doing, so that the rest is a blow
        boat.was.1 += ahead * push / weight * DT;

        // the blades and the stern stir the water
        let mut stirs = Vec::new();
        match boat.spec.power {
            Power::Oars { lock, blade, stroke, .. } => {
                let begun = boat.phase * stroke < DT * 1.4;
                for (k, side) in [1.0, -1.0].into_iter().enumerate().filter(|(k, _)| begun && boat.pulls[*k].abs() > 0.5) {
                    stirs.push((at * Vec3::new(side * blade, 0.0, lock.z + 0.5 * boat.pulls[k]), 0.35));
                }
            }
            Power::Motor { at: place, .. } if self.frame.is_multiple_of(9) && boat.revs.abs() > 0.1 => {
                stirs.push((at * (place - Vec3::Z * 0.3), 0.3 + boat.revs.abs() * 0.7));
            }
            _ => {}
        }
        if along > 1.0 && self.frame.is_multiple_of((26.0 / along.min(8.0)) as u64 + 3) {
            stirs.push((at * Vec3::new(0.0, 0.0, boat.spec.long * 0.42), (0.15 + along * 0.08).min(0.9)));
        }
        for (p, strength) in stirs {
            self.ripple(p, strength);
        }
    }

    /// After the physics step: what each boat ran into, and everybody in it to where it has got to.
    pub(super) fn boats_after(&mut self, input: &Input) {
        for i in 0..self.boats.list.len() {
            if self.boats.list[i].laid_up {
                continue;
            }
            self.boat_struck(i);
            let boat = &mut self.boats.list[i];
            let body = &self.physics.bodies[boat.body];
            let (yaw, speed) = (yaw_of(body.position().rotation), body.linvel().dot(body.position().rotation * Vec3::Z));
            if boat.crew.iter().any(|c| c.walker == "player") {
                // the camera comes round behind it, unless it has just been turned by hand
                boat.looked = if input.turn != 0.0 || input.look != 0.0 { 0.0 } else { boat.looked + DT };
                if boat.looked > 1.2 && speed > 0.6 {
                    self.camera.yaw += wrapped(yaw - self.camera.yaw) * (speed.min(8.0) / 6.0 * DT).min(1.0);
                }
            }
            let mut off = Vec::new();
            for crew in &mut boat.crew {
                crew.time += DT;
                match crew.going {
                    Going::In if crew.time >= STEP_TO + crew.takes() => crew.going = Going::Sat,
                    Going::Out if crew.time >= crew.takes() => off.push((crew.walker.clone(), crew.beside)),
                    _ => {}
                }
            }
            self.seat_heads(i);
            self.place_crew(i);
            for (walker, feet) in off {
                let facing = self.boat_seat(&walker).map_or(yaw, |s| s.facing);
                self.move_thing(&walker, Pose::from_parts(feet, Quat::from_rotation_y(facing)));
            }
        }
    }

    /// What of its way a boat lost in the step, and to what.
    fn boat_struck(&mut self, i: usize) {
        let boat = &self.boats.list[i];
        let body = &self.physics.bodies[boat.body];
        let (at, now) = (*body.position(), body.linvel());
        let moved = at.translation.distance(boat.was.0) < 1.5;
        let lost = if moved { (now - boat.was.1).with_y(0.0).length() } else { 0.0 };
        let fell = if moved && boat.was.1.y < -0.7 { (now.y - boat.was.1.y - 0.35).max(0.0) } else { 0.0 };
        // what it touches, whatever stands before the ground under it
        let (mut met, mut ground): (Option<(usize, Vec3)>, bool) = (None, false);
        for &mine in body.colliders() {
            for pair in self.physics.narrow_phase.contact_pairs_with(mine).filter(|p| p.has_any_active_contact()) {
                let other = if pair.collider1 == mine { pair.collider2 } else { pair.collider1 };
                let Some(c) = self.physics.colliders.get(other) else { continue };
                let id = c.user_data as usize;
                let land = Some(id) == self.ground;
                ground |= land;
                if met.is_none() || !land {
                    let point = pair.find_deepest_contact().map_or(at.translation, |(_, p)| self.physics.colliders[pair.collider1].position() * p.local_p1);
                    met = Some((id, point));
                }
            }
        }
        let name = met.map(|(id, point)| (self.name(id).to_string(), point));
        let frame = self.frame;
        let boat = &mut self.boats.list[i];
        boat.was = (at.translation, now);
        boat.slap = fell;
        boat.aground = if ground { now.length() } else { 0.0 };
        boat.blow = None;
        let Some((what, at)) = name.filter(|_| lost > BLOW) else { return };
        // one blow is told once, though it is felt over several steps
        let harm = (lost - boat.spec.tough).max(0.0) * 0.07;
        boat.health = (boat.health - harm).max(0.0);
        if boat.told.0 != what || frame > boat.told.1 + 20 {
            boat.told = (what.clone(), frame);
            boat.blow = Some(BoatBlow { what, speed: lost, at });
        }
    }

    /// What a script reads of a boat.
    pub(super) fn boat_value(&self, name: &str, what: &str) -> Option<f32> {
        let i = self.boat_index(name)?;
        let boat = &self.boats.list[i];
        let body = &self.physics.bodies[boat.body];
        let at = body.position();
        let turn = at.rotation;
        Some(match what {
            "speed" => body.linvel().dot(turn * Vec3::Z),
            "drift" => body.linvel().dot(turn * Vec3::X),
            "sits" => self.water_at(at.translation.x, at.translation.z)? - at.translation.y,
            "heel" => (turn * Vec3::X).y.asin().to_degrees(),
            "pitch" => (turn * Vec3::Z).y.asin().to_degrees(),
            "upright" => (turn * Vec3::Y).y,
            "facing" => yaw_of(turn).to_degrees(),
            "health" => (boat.health * 100.0).ceil(),
            "riders" => boat.crew.len() as f32,
            "aground" => boat.aground,
            "blow" => boat.blow.as_ref().map_or(0.0, |b| b.speed),
            "strokes" => boat.strokes as f32,
            "laid_up" => boat.laid_up as u8 as f32,
            "in" => boat.crew.iter().filter_map(|c| self.sunk_in(boat.body, &boat.heads, &c.walker)).fold(0.0, f32::max),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Shore;

    fn skiff(power: Power) -> Boat {
        let half = Vec3::new(0.7, 0.25, 2.0);
        Boat {
            mass: 120.0,
            long: 4.0,
            wide: 1.4,
            side: 0.4,
            deep: 0.15,
            drag: [45.0, 900.0],
            power,
            berths: vec![Berth { floor: Vec3::new(0.0, 0.05, 0.1), turned: std::f32::consts::PI }, Berth { floor: Vec3::new(0.0, 0.05, -1.2), turned: 0.0 }],
            solids: vec![(SharedShape::cuboid(half.x, 0.1, half.z), Pose::from_translation(Vec3::Y * -0.05))],
            tough: 2.0,
        }
    }

    const OARS: Power = Power::Oars { lock: Vec3::new(0.72, 0.45, -0.1), blade: 1.9, pull: 160.0, stroke: 2.2 };
    const MOTOR: Power = Power::Motor { at: Vec3::new(0.0, -0.3, -2.0), push: 900.0 };

    /// Four metres of water, with a jetty 12 m ahead and a beach 30 m astern.
    fn lake(power: Power) -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(128, 1.0, |_, z| if z < -30.0 { (-30.0 - z) * 0.2 - 1.0 } else { -4.0 }));
        world.add_water(0.0, 64.0);
        let mesh = world.add_mesh(Mesh::cuboid(Vec3::new(0.7, 0.3, 2.0), [1.0; 3]));
        world.add_boat("skiff", skiff(power), mesh, Vec3::ZERO, 0.0);
        world.add_box("jetty", Vec3::new(0.0, 0.3, 13.0), Vec3::new(6.0, 0.3, 1.0), [1.0; 3], false);
        world
    }

    fn get(world: &World, what: &str) -> f32 {
        world.value(&format!("skiff.{what}")).unwrap_or_else(|| panic!("no {what}"))
    }

    fn run(world: &mut World, frames: u32) {
        (0..frames).for_each(|_| world.step(&Input::default()));
    }

    #[test]
    fn it_floats_level_at_its_own_height_and_deeper_with_somebody_in_it() {
        let mut world = lake(OARS);
        run(&mut world, 240);
        let (sits, heel, pitch) = (get(&world, "sits"), get(&world, "heel"), get(&world, "pitch"));
        assert!(sits.abs() < 0.005 && heel.abs() < 0.1 && pitch.abs() < 0.1, "{sits} {heel} {pitch}");
        world.add_player(Vec3::new(1.2, -1.35, 0.0), 0.0);
        assert!(world.embark("skiff", "player", true) && world.riding("player") == Some("skiff"));
        run(&mut world, 300);
        // 75 kg on 3.92 square metres of water
        let sits = get(&world, "sits");
        assert!((sits - 0.019).abs() < 0.004, "{sits}");
        assert!(world.boat_seat("player").is_some_and(|s| s.stood == 0.0 && (s.facing.abs() - std::f32::consts::PI).abs() < 0.05));
        assert!(world.clips.is_empty());
    }

    #[test]
    fn tipped_or_turned_over_it_comes_back() {
        for turned in [0.6f32, 1.5, 3.1, std::f32::consts::PI] {
            let mut world = lake(OARS);
            world.move_thing("skiff", Pose::from_parts(Vec3::Y * 0.2, Quat::from_rotation_z(turned)));
            run(&mut world, 600);
            assert!(get(&world, "upright") > 0.999 && get(&world, "sits").abs() < 0.01, "{turned}: {} {}", get(&world, "upright"), get(&world, "sits"));
        }
    }

    #[test]
    fn tied_up_it_is_drawn_back_and_put_elsewhere_it_stays_there() {
        let mut world = lake(OARS);
        world.moor("skiff", true);
        let from = world.boat("skiff").unwrap().at.translation;
        world.shove_boat("skiff", Vec3::X * 1.0);
        run(&mut world, 1200);
        let off = world.boat("skiff").unwrap().at.translation - from;
        assert!(off.with_y(0.0).length() < 0.3, "{off}");
        world.move_thing("skiff", Pose::from_translation(from + Vec3::X * 8.0));
        run(&mut world, 600);
        let off = world.boat("skiff").unwrap().at.translation - from;
        assert!((off.x - 8.0).abs() < 0.3 && off.z.abs() < 0.3, "{off}");
    }

    /// Not a check: `--ignored --nocapture` tells what a step costs without a boat, with one laid up
    /// far off, with one lying near and with one rowed.
    #[test]
    #[ignore]
    fn what_a_step_costs() {
        let time = |world: &mut World| {
            run(world, 300);
            let from = std::time::Instant::now();
            run(world, 6000);
            from.elapsed().as_secs_f64() * 1e6 / 6000.0
        };
        let mut world = lake(OARS);
        println!("near {:.1} us", time(&mut world));
        world.steer_boat("skiff", Helm { ahead: 0.3, turn: 1.0, ..Default::default() });
        println!("rowed {:.1} us", time(&mut world));
        world.steer_boat("skiff", Helm::default());
        run(&mut world, 1200);
        world.set_terrain(Terrain::from_fn(128, 4.0, |_, _| -4.0));
        world.add_player(Vec3::new(150.0, -1.0, 0.0), 0.0);
        println!("far {:.1} us, laid up {}", time(&mut world), get(&world, "laid_up"));
        world.remove_thing("skiff");
        println!("none {:.1} us", time(&mut world));
    }

    #[test]
    fn it_rides_a_wave() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(128, 2.0, |_, z| (-z * 0.05).clamp(-4.0, 2.0)));
        world.add_sea(0.0, 600.0, Shore { wave: 0.55, ..Default::default() });
        let mesh = world.add_mesh(Mesh::cuboid(Vec3::ONE, [1.0; 3]));
        world.add_boat("skiff", skiff(OARS), mesh, Vec3::new(0.0, 0.0, 60.0), 0.0);
        world.moor("skiff", true);
        run(&mut world, 300);
        let (mut low, mut high, mut worst, mut pitch) = (f32::MAX, f32::MIN, 0.0f32, 0.0f32);
        let (mut trough, mut crest) = (f32::MAX, f32::MIN);
        for _ in 0..1200 {
            run(&mut world, 1);
            let at = world.boat("skiff").unwrap().at.translation;
            let water = world.water_at(at.x, at.z).unwrap();
            (low, high) = (low.min(at.y), high.max(at.y));
            (trough, crest) = (trough.min(water), crest.max(water));
            (worst, pitch) = (worst.max(get(&world, "sits").abs()), pitch.max(get(&world, "pitch").abs()));
        }
        assert!(crest - trough > 0.08 && high - low > 0.8 * (crest - trough) && worst < 0.12 && pitch > 0.3 && pitch < 20.0, "{low}..{high}, off the water by {worst}, pitch {pitch}");
    }

    #[test]
    fn rowed_it_goes_and_turns_and_glides_to_rest() {
        let mut world = lake(OARS);
        world.steer_boat("skiff", Helm { ahead: 1.0, ..Default::default() });
        run(&mut world, 330);
        let speed = get(&world, "speed");
        assert!((1.2..2.6).contains(&speed) && get(&world, "strokes") >= 2.0, "{speed}");
        assert!(get(&world, "facing").abs() < 1.0);
        world.steer_boat("skiff", Helm { turn: 1.0, ..Default::default() });
        run(&mut world, 300);
        // to the right is to -X
        assert!(get(&world, "facing") < -25.0, "{}", get(&world, "facing"));
        world.steer_boat("skiff", Helm::default());
        run(&mut world, 900);
        assert!(get(&world, "speed").abs() < 0.1 && get(&world, "upright") > 0.99);
    }

    #[test]
    fn a_motor_drives_it_at_a_jetty_that_stops_and_hurts_it() {
        let mut world = lake(MOTOR);
        world.steer_boat("skiff", Helm { ahead: 1.0, ..Default::default() });
        let (mut struck, mut far) = (None, f32::MIN);
        for _ in 0..600 {
            run(&mut world, 1);
            let boat = world.boat("skiff").unwrap();
            struck = struck.or(boat.blow);
            far = far.max(boat.at.translation.z);
        }
        let struck = struck.expect("a blow");
        assert!(struck.what == "jetty" && struck.speed > 2.5, "{struck:?}");
        // its bow comes to the jetty's side at 12 and no farther
        assert!(far < 10.06 && get(&world, "health") < 100.0, "{far} {}", get(&world, "health"));
        assert!(world.clips.is_empty());
        world.steer_boat("skiff", Helm { ahead: -1.0, ..Default::default() });
        run(&mut world, 300);
        assert!(world.boat("skiff").unwrap().at.translation.z < 7.0);
    }

    #[test]
    fn it_runs_aground_and_backs_off_again() {
        let mut world = lake(MOTOR);
        world.move_thing("skiff", Pose::from_parts(Vec3::Z * -20.0, Quat::from_rotation_y(std::f32::consts::PI)));
        world.steer_boat("skiff", Helm { ahead: 1.0, ..Default::default() });
        run(&mut world, 900);
        let at = world.boat("skiff").unwrap().at.translation;
        assert!(at.z < -30.0 && at.is_finite() && get(&world, "speed") < 0.2 && get(&world, "upright") > 0.9, "{at} {}", get(&world, "speed"));
        world.steer_boat("skiff", Helm { ahead: -1.0, ..Default::default() });
        run(&mut world, 900);
        assert!(at.z > -38.0 && world.boat("skiff").unwrap().at.translation.z > -28.0, "{at} {}", world.boat("skiff").unwrap().at.translation);
    }

    #[test]
    fn one_steps_out_on_a_jetty_and_goes_over_the_side_on_open_water() {
        let mut world = lake(OARS);
        world.add_player(Vec3::new(1.3, -1.35, 0.0), 0.0);
        run(&mut world, 30);
        assert!(world.swimming("player").is_some() && world.boat_near("player") == Some("skiff"));
        assert!(world.embark("skiff", "player", true));
        run(&mut world, 120);
        assert!(!world.can_step_off("player") && world.get_out("player"));
        run(&mut world, 150);
        assert!(world.riding("player").is_none() && world.swimming("player").is_some());
        // side on to the jetty
        world.move_thing("skiff", Pose::from_parts(Vec3::Z * 11.1, Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)));
        world.move_thing("player", Pose::from_translation(Vec3::new(0.0, 0.62, 12.6)));
        run(&mut world, 30);
        assert!(world.boat_near("player") == Some("skiff") && world.embark("skiff", "player", true));
        run(&mut world, 150);
        assert!(world.can_step_off("player") && world.get_out("player"));
        run(&mut world, 150);
        let feet = world.player_motion().unwrap().feet;
        assert!(world.riding("player").is_none() && (feet.y - 0.6).abs() < 0.05 && feet.z > 12.0, "{feet}");
        let clips: Vec<_> = world.clips.iter().map(|(p, deep)| (world.name(p.0), world.name(p.1), deep)).collect();
        assert!(clips.is_empty(), "{clips:?}");
    }

    #[test]
    fn far_from_everybody_it_lies_still_and_wakes_where_it_was() {
        let mut world = lake(OARS);
        world.add_player(Vec3::new(2.0, -1.35, 0.0), 0.0);
        run(&mut world, 60);
        assert_eq!(get(&world, "laid_up"), 0.0);
        world.set_terrain(Terrain::from_fn(128, 4.0, |_, _| -4.0));
        world.move_thing("player", Pose::from_translation(Vec3::new(150.0, -1.0, 0.0)));
        run(&mut world, 60);
        assert_eq!(get(&world, "laid_up"), 1.0);
        world.move_thing("player", Pose::from_translation(Vec3::new(3.0, -1.35, 0.0)));
        run(&mut world, 60);
        assert!(get(&world, "laid_up") == 0.0 && get(&world, "sits").abs() < 0.03);
    }
}
