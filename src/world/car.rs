//! A car: four wheels on springs, an engine with a gearbox, and somebody at the wheel.
//!
//! `world.add_car("car", Car::default(), feet, yaw)` is all a game needs: E or the pad's north
//! button gets in and out by the driver's door, W A S D or the left stick drive (the triggers are
//! the throttle and the brake), Space is the handbrake, H the horn and L the lights.
//!
//! A game can do more: `ride` puts somebody in a free seat, `open_door` and `door_near` work the
//! doors, `load_boot` and `take_from_boot` the boot, `honk` and `headlights` the rest. A script reads
//! `car.speed`, `car.rpm`, `car.gear`, `car.occupied`, `car.riders`, `car.boot`, `car.health`,
//! `car.lights`, `car.brake`, `car.reversing`, `car.horn`, `car.door_fl` (`fr`, `rl`, `rr`,
//! `back`), `car.wheels`, `car.skid`, `car.road`, `car.facing` and `car.x`.
//!
//! `World::add_bike` adds the same on two wheels: see `bike.rs`.

pub(super) mod model;
mod bike;
mod crash;
mod damage;
pub(crate) mod keep;
mod sound;

use std::f32::consts::{PI, TAU};

use rapier3d::glamx::Mat3;
use rapier3d::control::{DynamicRayCastVehicleController, WheelTuning};

use super::*;
pub use bike::{Astride, Bike, Fit, Thrown};
pub use crash::CarCrash;
use model::{BASE, HELM, HELM_LEAN, HELM_RADIUS, RIDE, SEAT, TRACK, WHEEL};

/// The length of a spring with nothing on it, and how far it can be pressed or drawn from there.
const REST: f32 = 0.35;
const TRAVEL: f32 = 0.25;
const GEARS: [f32; 5] = [3.6, 2.2, 1.5, 1.15, 0.9];
const REVERSE: f32 = 3.4;
const FINAL: f32 = 4.6;
const IDLE: f32 = 800.0;
const REDLINE: f32 = 6000.0;
/// Seconds that a change of gear takes.
const SHIFT: f32 = 0.25;

/// What sets a bike apart from a car: in all else they are one thing. Lengths are from the middle of the
/// body, `RIDE` above the ground.
struct Form {
    /// It has two wheels: it leans, is got onto and not into, and can fall over.
    two: bool,
    wheel: f32,
    /// Where the wheels are: front left, front right, rear left, rear right.
    wheels: [[f32; 2]; 4],
    /// How hard the springs are, and how much the four are pressed at rest by its own weight.
    stiff: f32,
    sag: f32,
    /// Half as wide and as long as it is met.
    half: Vec2,
    hulls: fn() -> [Vec<Vec3>; 2],
    skirt: [Vec3; 2],
    /// Where its weight is, and how hard a kilogram of it is to turn.
    weight: Vec3,
    inertia: Vec3,
    /// How much the air holds it back.
    drag: f32,
    /// Where the motor breathes, and how high the mouth of one who sits in it is.
    intake: Vec3,
    mouth: f32,
    /// Where the headlights shine from.
    lamp: Vec3,
}

static CAR: Form = Form {
    two: false,
    wheel: WHEEL,
    wheels: [[TRACK, BASE], [-TRACK, BASE], [TRACK, -BASE], [-TRACK, -BASE]],
    stiff: 24.0,
    sag: 0.102,
    half: Vec2::new(0.96, 2.2),
    hulls,
    skirt: keep::SKIRT,
    // as a box its size, its weight low so that it does not roll over
    weight: Vec3::new(0.0, -0.32, 0.05),
    inertia: Vec3::new(1.6, 1.75, 0.75),
    drag: 1.8,
    // behind the grille and as high as the bonnet
    intake: Vec3::new(0.0, 1.1 - RIDE, 1.8),
    mouth: 1.62 - RIDE,
    lamp: Vec3::new(0.0, 1.05 - RIDE, 2.4),
};
/// The lamps that light: which, what the lit copy is called, whose lens it copies and its colour.
const LIT: [(usize, &str, &str, [f32; 3]); 4] = [
    (0, "beams", "lamp_head", [1.0, 0.95, 0.8]),
    (1, "tail_lit", "lamp_tail", [0.6, 0.02, 0.01]),
    (2, "brake_lit", "lamp_tail", [1.0, 0.05, 0.02]),
    (3, "reverse_lit", "lamp_reverse", [0.9, 0.92, 0.95]),
];

/// What a car is made to be, for `World::add_car`.
#[derive(Clone, Copy)]
pub struct Car {
    /// Its paint, linear red, green and blue.
    pub color: [f32; 3],
    /// Kilograms.
    pub mass: f32,
    /// Newton metres at the engine, at the most.
    pub torque: f32,
}

impl Default for Car {
    fn default() -> Car {
        Car { color: [0.16, 0.2, 0.09], mass: 1400.0, torque: 300.0 }
    }
}

/// What is done at the wheel, for `World::drive`: a car driven by a game or a script, not by keys.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Drive {
    /// Forward 1 to back -1. Against the way the car is going it brakes first.
    pub throttle: f32,
    /// Left -1 to right 1.
    pub steer: f32,
    pub handbrake: bool,
    pub horn: bool,
}

/// How a car is, from `World::car`.
#[derive(Clone, Copy)]
pub struct CarState {
    /// Its body: the middle of it, 0.9 m above the ground it stands on.
    pub at: Pose,
    /// The way its nose points, radians: 0 to +Z, growing to the left, as a walker's.
    pub facing: f32,
    /// Metres a second the way it faces; less than 0 backwards.
    pub speed: f32,
    /// The engine's turns a minute; 0 with nobody in it.
    pub rpm: f32,
    /// -1 is reverse, 1 to 5 the gears.
    pub gear: i8,
    /// How many of its wheels are on the ground.
    pub wheels: u8,
    /// How much its tyres slide, 0 to 1.
    pub skid: f32,
    /// 1 as new; at 0 the motor will not go. `damage_car` and `repair_car` change it.
    pub health: f32,
    /// Whether the horn is sounding, and the headlights on.
    pub horn: bool,
    pub lights: bool,
    /// For a bike: how far it leans, radians, to the left positive, and whether it lies on its side.
    pub lean: f32,
    pub down: bool,
}

/// Where somebody sits who is in a car, for a game that poses them.
#[derive(Clone, Copy)]
pub struct Seat {
    /// The floor under the seat, where `World::walker_motion` puts their feet, and the way they face.
    pub floor: Vec3,
    pub facing: f32,
    /// How the car is turned, tipped and rolled: a driver leans with it.
    pub turn: Quat,
    /// The middle of the steering wheel, the way its rim goes to the driver's left, and up it.
    pub helm: Vec3,
    pub left: Vec3,
    pub up: Vec3,
    pub helm_radius: f32,
    /// How far the steering wheel is turned, radians, to the right positive.
    pub turned: f32,
    /// At the wheel, and not one who only rides.
    pub driving: bool,
    /// How far out of the seat they are, 0 sat to 1 on their feet: climbing in or out, or hauled
    /// out by somebody. `floor`, `facing` and `turn` go with them, so a pose mixed from sitting to
    /// standing by this follows.
    pub hauled: f32,
}

/// Somebody or something a moving car has just struck, from `World::car_hits`.
#[derive(Clone)]
pub struct CarHit {
    pub car: String,
    /// A walker or a thing.
    pub what: String,
    pub at: Vec3,
    /// The car's velocity as it struck.
    pub way: Vec3,
    /// How fast they came together, metres a second.
    pub speed: f32,
    /// What it sends a walker or an animal off at, for `World::tumble`; nothing for one it only
    /// shoves aside. The car has lost what that takes.
    pub throw: Vec3,
}

/// Somebody a car meets faster than this is taken off their feet, slower only pushed aside.
const KNOCKS: f32 = 3.0;

#[derive(Default)]
pub(crate) struct Cars {
    list: Vec<Driven>,
    hits: Vec<CarHit>,
    crashes: Vec<CarCrash>,
    breakable: Vec<crash::Breakable>,
    /// The frame each was last struck, so that one blow is told once.
    struck: BTreeMap<String, u64>,
    /// Who had to be put out of a car's way in the last step.
    brushed: BTreeSet<String>,
    /// Every sound a car makes, by what it is of.
    sounds: Vec<(String, crate::sound::Samples)>,
    /// The smoke in the air, and whether there has been any.
    smoke: Vec<damage::Puff>,
    /// Who came off a bike in the last step.
    thrown: Vec<Thrown>,
    /// What goes along the roads by itself near the player: its body, and half its size.
    passing: Vec<(String, RigidBodyHandle, Vec3)>,
    /// The meshes that all bikes are drawn from: what each is called, and what of a bike it is.
    bike: Vec<(String, usize, Part)>,
}

impl Cars {
    /// Something that goes by itself from now on runs into whoever is in its way as a car does. Its body has
    /// its origin on the ground under its middle.
    pub(super) fn pass(&mut self, name: &str, body: RigidBodyHandle, half: Vec3) {
        self.passed(name);
        self.passing.push((name.into(), body, half));
    }

    pub(super) fn passed(&mut self, name: &str) {
        self.passing.retain(|p| p.0 != name);
    }
}

#[derive(Clone, Copy)]
enum Part {
    /// Fixed to the body.
    Still,
    Wheel(usize),
    Helm,
    /// A door or its glass, swung about its hinge: the four at the sides, then the one at the back.
    Door(usize),
    /// Lamps alight, shown only while they are: head, tail, brake and reverse.
    Lamp(usize),
    /// Of a bike: what turns with its bars, and what it rests on with nobody on it.
    Fork,
    Stand,
}

struct Driven {
    name: String,
    spec: Car,
    form: &'static Form,
    /// Where a bike turns and is held, for one of a game's own shape.
    fit: Fit,
    body: RigidBodyHandle,
    control: DynamicRayCastVehicleController,
    parts: Vec<(String, Part)>,
    /// The driver first, then beside them, then behind, as the doors are.
    seats: [Option<Rider>; 4],
    /// How far each door stands open, 0 to 1, and which the game holds open.
    doors: [f32; 5],
    held_open: [bool; 5],
    /// The headlights as asked, none for by themselves, and which lamps are alight.
    lights: Option<bool>,
    lamps: [bool; 4],
    braking: bool,
    /// Seconds the horn has yet to sound.
    honk: f32,
    boot: Vec<Stowed>,
    /// Seconds the door at the back has yet to stand open, for what was just put in or taken out.
    boot_time: f32,
    /// What `drive` asked, and what is done at the wheel this step.
    asked: Drive,
    drive: Drive,
    /// Radians the front wheels are turned, to the left positive.
    steer: f32,
    gear: i8,
    shifting: f32,
    rpm: f32,
    speed: f32,
    skid: f32,
    wheels: u8,
    /// How hard the motor is pulling, 0 to 1.
    load: f32,
    /// For the ear: where it was and how it went a step ago, whether it was running, and the frame
    /// it was last heard to be struck.
    was: (Vec3, Vec3),
    running: bool,
    struck_at: u64,
    /// 1 as new, 0 and it will not go.
    health: f32,
    /// Seconds until a motor that has drunk water starts again, counted once it is out of it.
    drowned: f32,
    /// The skins as they were before the first dent.
    unhurt: Vec<(usize, Vec<Vertex>)>,
    /// The change of its way that no engine or brake made this step, and which way it was.
    blow: f32,
    push: Vec3,
    /// Where it was left standing: nothing moves it until somebody gets in or puts it elsewhere.
    parked: Option<Pose>,
    still: f32,
    /// Seconds since the camera was last turned by hand.
    looked: f32,
    /// A bike's lean, to the left positive, whether it lies on its side, and what throwing those it struck
    /// took off its pace this step.
    lean: f32,
    down: bool,
    knock: f32,
    /// What of its last blows its rider still feels, for a bike.
    jar: f32,
    /// Nothing of it was heard after the last step; and it is left out of this one, as at `at_rest`.
    quiet: bool,
    idle: bool,
}

struct Rider {
    walker: String,
    /// Where their mesh sat in their body before they were put out of sight; none while they are
    /// still getting in at the door.
    local: Option<Mat4>,
    /// They want out, and get out once the car has stopped.
    leaving: bool,
    /// Where they stood when they asked to get in, and the seconds since.
    from: Vec3,
    time: f32,
    /// Seconds the door has been coming open to let them out.
    out: Option<f32>,
    /// The door they use: their seat's, or the other front one for a driver who came from that side.
    door: usize,
    /// Who has hold of them from outside.
    haul: Option<Haul>,
}

/// One being hauled out: by whom, where that one stood when they took hold, and the seconds since.
#[derive(Clone)]
struct Haul {
    by: String,
    from: Vec3,
    time: f32,
}

impl Rider {
    fn seated(&self) -> bool {
        self.local.is_some()
    }

    /// 0 sat to 1 on their feet, of their own accord: climbing in just after `time` starts again in
    /// the seat, or out once the door has had `ALIGHT` to open.
    fn stood(&self) -> f32 {
        match self.out {
            Some(out) => ((out - ALIGHT) / CLIMB).clamp(0.0, 1.0),
            None => (1.0 - self.time / CLIMB).clamp(0.0, 1.0),
        }
    }
}

struct Stowed {
    thing: String,
    /// Which of the places in the boot, and where its body rides there, in the car's own terms.
    place: usize,
    at: Pose,
    /// Its solids that were on, to be put back.
    solids: Vec<ColliderHandle>,
}

/// Where things ride in the boot: on its shelf, two across and two deep.
// ponytail: four places, no packing, and they weigh nothing; a load bed would want both
const BOOT: [[f32; 2]; 4] = [[0.42, -1.68], [-0.42, -1.68], [0.42, -1.86], [-0.42, -1.86]];

/// Getting in: the step to the door, and when they are in. Getting out: how long the door takes.
const STEP_TO: f32 = 0.35;
const BOARD: f32 = 0.7;
const ALIGHT: f32 = 0.4;
/// Seconds over the sill and down into the seat, and the same again out of it.
const CLIMB: f32 = 0.8;
/// Seconds it takes to haul somebody out of a seat and onto their feet, and the share of that after
/// which they are over the sill: until then driving off shakes the hold.
const HAUL: f32 = 1.8;
const OVER_SILL: f32 = 0.35;
/// Metres from the middle of the car, out from a door: where one comes up to it, how far in they go
/// to get a grip, and where the one hauled out comes to stand. Whoever hauls steps back to `BACKED`, or
/// as far as there is room, and the other always comes to stand `APART` from them.
const TAKE_HOLD: f32 = 1.3;
const GRIP: f32 = 1.14;
const DRAGGED_TO: f32 = 1.5;
const BACKED: f32 = 2.13;
const APART: f32 = 0.52;
/// Radians a door swings.
const SWING: f32 = 1.15;
const DOOR_NAMES: [&str; 5] = ["fl", "fr", "rl", "rr", "back"];

/// Which side seat `k` is on: 1 to the left (+X, facing +Z), -1 to the right.
fn side(k: usize) -> f32 {
    if k % 2 == 0 { 1.0 } else { -1.0 }
}

/// 0 at `from` and before, 1 at `to` and after, eased between.
fn eased(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The floor under seat `k`, and where one stands to get into it, in the car's own terms.
fn seat_at(k: usize) -> Vec3 {
    let side = if k % 2 == 0 { 1.0 } else { -1.0 };
    Vec3::new(side * SEAT.x, SEAT.y, SEAT.z - if k < 2 { 0.0 } else { 0.78 })
}

/// Seconds after the motor has been under water before it goes again.
const DRIES: f32 = 3.0;

/// The two solids of the car: the body with its bumpers cut up under, and the cabin on it.
fn hulls() -> [Vec<Vec3>; 2] {
    let both = |points: &[[f32; 2]], half: f32| {
        points.iter().flat_map(|&[z, y]| [Vec3::new(half, y - RIDE, z), Vec3::new(-half, y - RIDE, z)]).collect()
    };
    [
        both(&[[-2.22, 0.55], [-1.9, 0.52], [1.9, 0.52], [2.25, 0.55], [2.25, 1.15], [0.86, 1.26], [-2.22, 1.26]], 0.96),
        both(&[[0.86, 1.25], [0.6, 2.05], [-2.1, 2.05], [-2.1, 1.25]], 0.9),
    ]
}

/// A yaw brought to between -PI and PI.
fn wrapped(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

fn yaw_of(rotation: Quat) -> f32 {
    let ahead = rotation * Vec3::Z;
    ahead.x.atan2(ahead.z)
}

impl Driven {
    /// Where one stands to get in by door `k`, or onto a bike from that side.
    fn beside(&self, k: usize) -> Vec3 {
        if self.form.two { bike::beside(k) } else { Vec3::new(side(k) * 1.6, 0.0, if k < 2 { -0.5 } else { -1.3 }) }
    }

    /// Left standing, with nobody in it and nothing about it going on: it costs nothing until that ends.
    fn at_rest(&self) -> bool {
        let shut = self.doors == [0.0; 5] && self.held_open == [false; 5] && self.boot_time == 0.0;
        let dark = self.lights.unwrap_or(false) == self.lamps[0] && self.lamps[2..] == [false; 2];
        self.quiet && self.parked.is_some() && shut && dark && !self.drive.horn && self.boot.is_empty() && self.seats.iter().all(Option::is_none)
    }

    /// Where a part is in the body now.
    fn local(&self, part: Part) -> Mat4 {
        if self.form.two {
            return self.bike_local(part);
        }
        match part {
            Part::Still | Part::Fork | Part::Stand => Mat4::IDENTITY,
            Part::Wheel(w) => {
                let wheel = &self.control.wheels()[w];
                let at = wheel.chassis_connection_point_cs - Vec3::Y * wheel.raycast_info().suspension_length;
                // a car nobody has stepped yet stands on its springs
                let at = if wheel.raycast_info().suspension_length == 0.0 { at - Vec3::Y * (REST - self.form.sag) } else { at };
                Mat4::from_rotation_translation(Quat::from_rotation_y(wheel.steering) * Quat::from_rotation_x(wheel.rotation), at)
            }
            Part::Helm => Mat4::from_translation(HELM - Vec3::Y * RIDE)
                * Mat4::from_rotation_x(HELM_LEAN)
                * Mat4::from_rotation_z(-self.steer * 7.0),
            Part::Door(door) => {
                let hinge = model::hinge(door);
                Mat4::from_translation(hinge - Vec3::Y * RIDE) * Mat4::from_rotation_y(-hinge.x.signum() * self.doors[door] * SWING)
            }
            // just proud of the lens it lights
            Part::Lamp(k) if self.lamps[k] => Mat4::from_translation(match k {
                0 => Vec3::new(0.0, 0.0, 0.006),
                1 => Vec3::new(0.0, 0.0, -0.004),
                2 => Vec3::new(0.0, 0.0, -0.008),
                _ => Vec3::new(0.0, 0.0, -0.004),
            }),
            Part::Lamp(_) => Mat4::from_scale(Vec3::ZERO),
        }
    }
}

impl World {
    /// Where the cars are.
    pub(super) fn car_spots(&self) -> Vec<Vec3> {
        self.cars.list.iter().map(|c| self.physics.bodies[c.body].translation()).collect()
    }

    /// The body of a car or a bike on its springs, with nothing yet to be seen of it.
    fn on_wheels(&mut self, name: &str, car: Car, form: &'static Form, feet: Vec3, yaw: f32) -> Driven {
        let id = self.name_id(name) as u128;
        let at = Pose::from_parts(feet + Vec3::Y * (RIDE + 0.02), Quat::from_rotation_y(yaw));
        let body = RigidBodyBuilder::dynamic()
            .pose(at)
            .ccd_enabled(true)
            .can_sleep(false)
            .angular_damping(0.5)
            .additional_mass_properties(MassProperties::new(form.weight, car.mass, form.inertia * car.mass));
        let body = self.physics.insert_body(body);
        for hull in (form.hulls)() {
            let shape = SharedShape::convex_hull(&hull).expect("a car's solids are solid");
            let collider = ColliderBuilder::new(shape).density(0.0).friction(0.3).restitution(0.05).user_data(id);
            // loose, so that bushes let it in
            self.physics.insert_collider(collider.collision_groups(loose_groups()), Some(body));
        }
        self.physics.insert_collider(keep::skirt(form).user_data(id), Some(body));
        // else it has no mass until the physics have stepped, and wheels that feel the ground before that, as after
        // `find_solids`, are turned by what is no number, for good
        self.physics.bodies[body].recompute_mass_properties_from_colliders(&self.physics.colliders);

        let mut control = DynamicRayCastVehicleController::new(body);
        (control.index_up_axis, control.index_forward_axis) = (1, 2);
        let tuning = WheelTuning {
            suspension_stiffness: form.stiff,
            suspension_compression: 3.0,
            suspension_damping: 4.6,
            max_suspension_travel: TRAVEL,
            side_friction_stiffness: 1.0,
            friction_slip: 1.2,
            max_suspension_force: car.mass * 20.0,
        };
        let high = form.wheel - RIDE + REST - form.sag;
        for [x, z] in form.wheels {
            control.add_wheel(Vec3::new(x, high, z), -Vec3::Y, -Vec3::X, REST, form.wheel, &tuning);
        }

        Driven {
            name: name.into(),
            spec: car,
            form,
            fit: Fit::default(),
            body,
            control,
            parts: Vec::new(),
            seats: Default::default(),
            doors: [0.0; 5],
            held_open: [false; 5],
            lights: None,
            lamps: [false; 4],
            braking: false,
            honk: 0.0,
            boot: Vec::new(),
            boot_time: 0.0,
            asked: Drive::default(),
            drive: Drive::default(),
            steer: 0.0,
            gear: 1,
            shifting: 0.0,
            rpm: 0.0,
            speed: 0.0,
            skid: 0.0,
            wheels: 0,
            load: 0.0,
            was: (at.translation, Vec3::ZERO),
            running: false,
            struck_at: 0,
            health: 1.0,
            unhurt: Vec::new(),
            blow: 0.0,
            drowned: 0.0,
            push: Vec3::ZERO,
            parked: None,
            still: 0.0,
            looked: 0.0,
            lean: 0.0,
            down: false,
            knock: 0.0,
            jar: 0.0,
            quiet: false,
            idle: false,
        }
    }

    /// A car standing with its wheels on `feet`, its nose the way of `yaw` (zero is +Z). Its parts
    /// are things named `name`, `name_door_fl`, `name_wheel_rr` and so on; `remove_thing(name)`
    /// takes all of it away, and `move_thing(name, ..)` moves it, by the middle of its body.
    pub fn add_car(&mut self, name: &str, car: Car, feet: Vec3, yaw: f32) {
        if self.things.iter().any(|t| t.name == name) {
            return self.mistake(format!("add_car {name}: there is a thing of that name already"));
        }
        // what the head, tail, brake and reverse lamps give off alight
        let alight = [[2.6, 2.4, 1.9], [0.45, 0.012, 0.008], [3.0, 0.08, 0.04], [1.5, 1.6, 1.7]]
            .map(|glow| self.add_surface(Surface { glow, ..Default::default() }));
        let mut car = self.on_wheels(name, car, &CAR, feet, yaw);
        let (color, body) = (car.spec.color, car.body);
        let mut add = |world: &mut World, suffix: &str, mut mesh: Mesh, look: Look, part: Part| {
            let thing = if suffix.is_empty() { car.name.clone() } else { format!("{}_{suffix}", car.name) };
            // what is measured from the ground is put about the middle of the body
            if matches!(part, Part::Still | Part::Lamp(_)) {
                mesh.vertices.iter_mut().for_each(|v| v.pos[1] -= RIDE);
            }
            let mesh = world.add_mesh(mesh);
            // one sits in it and a hand is on its wheel
            world.allow("through", &thing);
            world.allow("hand", &thing);
            let local = car.local(part);
            car.parts.push((thing.clone(), part));
            world.things.push(Thing { name: thing, mesh, look, body, local, moved: false, bones: Vec::new(), worn: Default::default(), sway: Default::default(), hidden: false, tint: [1.0; 4], wave: [0.0; 4] });
        };
        // every material takes light as it is made to; glass is drawn as a pane
        let mut surfaces: Vec<(String, usize)> = Vec::new();
        let mut lit = Vec::new();
        for piece in model::pieces() {
            let (group, material) = (piece.group.as_str(), piece.material.as_str());
            let mut mesh = Mesh::new(piece.vertices, piece.indices, None);
            if material == "paint" {
                mesh.vertices.iter_mut().for_each(|v| v.color = color);
            }
            if material != "glass" {
                let surface = surfaces.iter().find(|s| s.0 == material).map(|s| s.1).unwrap_or_else(|| {
                    let id = self.add_surface(Surface { rough: piece.rough, metal: piece.metal, ..Default::default() });
                    surfaces.push((material.into(), id));
                    id
                });
                mesh.material = Some(surface);
            }
            // the lamps that light up have a copy of their lens to light
            for (k, suffix, lens, shade) in LIT {
                if group == "body" && material == lens {
                    let mut copy = Mesh::new(mesh.vertices.clone(), mesh.indices.clone(), Some(alight[k]));
                    copy.vertices.iter_mut().for_each(|v| v.color = shade);
                    lit.push((suffix, copy, k));
                }
            }
            // what each thing is called: `damage.rs` knows glass and lamps by their names
            let (part, whole, main) = match group {
                "body" => (Part::Still, "", "paint"),
                "boot" => (Part::Door(4), "door_back", "paint"),
                "helm" => (Part::Helm, "helm", "black"),
                _ => {
                    // doors and wheels are numbered as the `WHEELS` are
                    let corner = |prefix: &str| DOOR_NAMES[..4].iter().position(|&c| group.strip_prefix(prefix) == Some(c));
                    match (corner("door_"), corner("wheel_")) {
                        (Some(door), _) => (Part::Door(door), group, "paint"),
                        (_, Some(wheel)) => (Part::Wheel(wheel), group, "rubber"),
                        _ => continue,
                    }
                }
            };
            let suffix = match (whole, material) {
                _ if material == main => whole.to_string(),
                ("", "glass") => "glass".into(),
                (_, "glass") => format!("glass_{}", whole.trim_start_matches("door_")),
                ("", "lamp_head") => "lamps".into(),
                ("", "lamp_tail") => "tail".into(),
                ("", "lamp_reverse") => "reverse_lamps".into(),
                ("", other) => other.into(),
                (whole, other) => format!("{whole}_{other}"),
            };
            add(self, &suffix, mesh, if material == "glass" { Look::Glass } else { Look::Plain }, part);
        }
        for (suffix, mesh, k) in lit {
            add(self, suffix, mesh, Look::Plain, Part::Lamp(k));
        }
        self.cars.list.push(car);
        self.car_sounds_named(name, false);
        self.car_smoke_ready();
    }

    /// Draw a car or a bike as a game's own model has it. `dress` is given what each of its parts is called after the
    /// name (`""` for the body, `door_fl`, `glass_fl`, `wheel_rr`, `beams` ...) and the mesh that it is drawn as, and
    /// says which it is to be; with none that part is left out, but for the body. A part goes on doing what it did: a
    /// door swings, a pane breaks, a lamp lights, and what is struck is dented. Meshes are measured as those they
    /// stand in for: a door from the ground under its hinge, a wheel from its middle, and the body, with all that is
    /// fixed to it, from 0.9 m above the ground of a car, and from the ground under a bike.
    pub fn dress_car(&mut self, name: &str, mut dress: impl FnMut(&mut World, &str, usize) -> Option<usize>) -> bool {
        let Some(i) = self.car_index(name) else { return false };
        for (thing, _) in self.cars.list[i].parts.clone() {
            let Some(was) = self.thing_mesh(&thing) else { continue };
            match dress(self, thing[name.len()..].trim_start_matches('_'), was) {
                Some(mesh) => {
                    self.set_thing_mesh(&thing, mesh);
                }
                None if thing != name => {
                    self.things.retain(|t| t.name != thing);
                    self.cars.list[i].parts.retain(|p| p.0 != thing);
                    self.gone.insert(thing);
                }
                None => {}
            }
        }
        true
    }

    fn car_index(&self, name: &str) -> Option<usize> {
        self.cars.list.iter().position(|c| c.name == name)
    }

    /// The car this walker is in, and their seat: 0 at the wheel, 1 beside it, 2 and 3 behind.
    fn sat(&self, walker: &str) -> Option<(usize, usize)> {
        self.cars.list.iter().enumerate().find_map(|(i, c)| Some((i, c.seats.iter().position(|s| s.as_ref().is_some_and(|r| r.walker == walker))?)))
    }

    pub(crate) fn is_car(&self, body: RigidBodyHandle) -> bool {
        self.cars.list.iter().any(|c| c.body == body)
    }

    /// Whether this thing is a part of a car other than the one that bears the car's name.
    pub(crate) fn is_car_part(&self, thing: usize) -> bool {
        let thing = &self.things[thing];
        self.cars.list.iter().any(|c| c.body == thing.body && c.name != thing.name)
    }

    /// How the car of this name is.
    pub fn car(&self, name: &str) -> Option<CarState> {
        let car = &self.cars.list[self.car_index(name)?];
        let at = *self.physics.bodies[car.body].position();
        Some(CarState {
            at,
            facing: yaw_of(at.rotation),
            speed: car.speed,
            rpm: car.rpm,
            gear: car.gear,
            wheels: car.wheels,
            skid: car.skid,
            health: car.health,
            horn: car.drive.horn,
            lights: car.lamps[0],
            lean: car.lean,
            down: car.down,
        })
    }

    /// Every car: where it is, which way it faces and how fast it goes that way.
    pub(crate) fn car_places(&self) -> Vec<(Vec2, f32, f32)> {
        self.cars.list.iter().map(|c| (self.physics.bodies[c.body].position(), c.speed)).map(|(at, speed)| (Vec2::new(at.translation.x, at.translation.z), yaw_of(at.rotation), speed)).collect()
    }

    /// Drive a car that the player does not: what is given holds until the next call. For the
    /// player's own car it adds to the keys.
    pub fn drive(&mut self, name: &str, drive: Drive) -> bool {
        let Some(i) = self.car_index(name) else { return false };
        self.cars.list[i].asked = drive;
        if drive != Drive::default() {
            self.unpark(i);
        }
        true
    }

    /// Whether the motor has drunk water: it stops there, and starts again a while after it is out.
    pub fn is_stalled(&self, car: &str) -> bool {
        self.car_index(car).is_some_and(|i| self.cars.list[i].drowned > 0.0)
    }

    /// Whether the mouth of this walker is under water, swimming or sat in a car.
    pub fn mouth_under(&self, walker: &str) -> bool {
        if let Some((i, k)) = self.sat(walker) {
            let car = &self.cars.list[i];
            let seat = if car.form.two { car.fit.saddle } else { seat_at(k) };
            let mouth = self.physics.bodies[car.body].position() * seat.with_y(car.form.mouth);
            return self.water_level().is_some_and(|level| mouth.y < level);
        }
        self.swimming(walker).is_some_and(|s| s.under)
    }

    /// The car or the boat this walker is in, at the wheel or not.
    pub fn riding(&self, walker: &str) -> Option<&str> {
        self.sat(walker).map(|(i, _)| self.cars.list[i].name.as_str()).or_else(|| self.in_boat(walker))
    }

    /// Who is in a car, the driver first.
    pub fn riders(&self, car: &str) -> Vec<&str> {
        self.car_index(car).map_or(Vec::new(), |i| self.cars.list[i].seats.iter().flatten().map(|r| r.walker.as_str()).collect())
    }

    /// Where this walker sits, if they are in a car and have sat down.
    pub fn seat(&self, walker: &str) -> Option<Seat> {
        let (i, k) = self.sat(walker)?;
        let car = &self.cars.list[i];
        car.seats[k].as_ref().filter(|r| r.seated())?;
        if car.form.two {
            return self.astride(walker).map(|on| on.seat(-car.steer));
        }
        let pose = self.physics.bodies[car.body].position();
        let low = Vec3::Y * RIDE;
        let lean = Quat::from_rotation_x(HELM_LEAN);
        let (floor, turned, hauled) = self.sat_at(i, k);
        Some(Seat {
            floor,
            facing: wrapped(yaw_of(pose.rotation) + turned),
            turn: pose.rotation * Quat::from_rotation_y(turned),
            hauled,
            helm: pose * (HELM - low),
            left: pose.rotation * Vec3::X,
            up: pose.rotation * (lean * Vec3::Y),
            helm_radius: HELM_RADIUS,
            turned: -car.steer * 7.0,
            driving: k == 0,
        })
    }

    /// A car with nobody at its wheel that this walker stands close enough to get into.
    pub fn car_near(&self, walker: &str) -> Option<&str> {
        let w = self.walker(walker).filter(|w| !w.held)?;
        let feet = self.feet_of(w);
        let near = self.cars.list.iter().filter(|c| c.seats[0].is_none()).filter_map(|c| {
            let at = self.physics.bodies[c.body].position().inverse_transform_point(feet);
            let off = Vec2::new((at.x.abs() - c.form.half.x).max(0.0), (at.z.abs() - c.form.half.y).max(0.0)).length();
            // (a door that stands open has them stand further off)
            let reach = if c.held_open.contains(&true) { 1.5 } else { 1.1 };
            (off < reach && at.y.abs() < 2.2).then_some((c, off))
        });
        near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(c, _)| c.name.as_str())
    }

    /// The car door this walker stands by: the car, the door and whether it is held open. Doors are
    /// `"fl"`, `"fr"`, `"rl"`, `"rr"` and `"back"`, the one to the boot.
    pub fn door_near(&self, walker: &str) -> Option<(&str, &'static str, bool)> {
        let w = self.walker(walker).filter(|w| !w.held)?;
        let feet = self.feet_of(w);
        let doors = self.cars.list.iter().filter(|c| !c.form.two).flat_map(|c| {
            let at = self.physics.bodies[c.body].position().inverse_transform_point(feet);
            (0..5).filter(move |_| at.y.abs() < 2.2).map(move |d| {
                let middle = match model::DOORS.get(d) {
                    // by its handle, near its back edge, wherever it has swung to
                    Some(&(side, front, back)) => {
                        let handle = model::hinge(d) + Quat::from_rotation_y(-side * c.doors[d] * SWING) * Vec3::Z * (back + 0.14 - front);
                        Vec2::new(handle.x, handle.z)
                    }
                    None => Vec2::new(0.0, -2.3),
                };
                (c, d, Vec2::new(at.x, at.z).distance(middle))
            })
        });
        let (car, door, _) = doors.filter(|d| d.2 < 1.3).min_by(|a, b| a.2.total_cmp(&b.2))?;
        Some((car.name.as_str(), DOOR_NAMES[door], car.held_open[door]))
    }

    /// Put a walker at the wheel. They step to the door, it opens and they sit down: from then
    /// they are out of sight until the game poses them by `seat`.
    pub fn get_in(&mut self, car: &str, walker: &str) -> bool {
        let Some(i) = self.car_index(car).filter(|&i| !self.cars.list[i].down) else { return false };
        if !self.board(i, 0, walker) {
            return false;
        }
        self.unpark(i);
        true
    }

    /// Put a walker in the free seat beside or behind the driver's whose door is nearest them. False
    /// with none free.
    pub fn ride(&mut self, car: &str, walker: &str) -> bool {
        // ponytail: a bike takes nobody but its rider; a second would want a place and a pose of their own
        let Some(i) = self.car_index(car).filter(|&i| !self.cars.list[i].form.two) else { return false };
        let Some(from) = self.walker(walker).map(|w| self.feet_of(w)) else { return false };
        let pose = *self.physics.bodies[self.cars.list[i].body].position();
        let free = (1..4).filter(|&k| self.cars.list[i].seats[k].is_none());
        let off = |k: usize| from.distance(pose * self.cars.list[i].beside(k));
        let nearest = free.min_by(|&a, &b| off(a).total_cmp(&off(b)));
        nearest.is_some_and(|k| self.board(i, k, walker))
    }

    fn board(&mut self, i: usize, k: usize, walker: &str) -> bool {
        let ready = self.walker(walker).is_some_and(|w| !w.held);
        if !ready || self.cars.list[i].seats[k].is_some() || self.sat(walker).is_some() {
            return false;
        }
        self.let_go(walker);
        self.leave_water(walker);
        let from = self.walker(walker).map_or(Vec3::ZERO, |w| self.feet_of(w));
        // one who comes to the wheel from the other side gets in there and slides across
        let across = k == 0 && self.physics.bodies[self.cars.list[i].body].position().inverse_transform_point(from).x < 0.0;
        let door = if across { 1 } else { k };
        self.cars.list[i].seats[k] = Some(Rider { walker: walker.into(), local: None, leaving: false, from, time: 0.0, out: None, door, haul: None });
        if walker == "player" {
            self.camera.yaw = yaw_of(*self.physics.bodies[self.cars.list[i].body].rotation());
            self.camera.pitch = -0.2;
            self.cars.list[i].looked = 10.0;
        }
        self.step_in(i, k);
        true
    }

    /// One who is getting in steps to their door and, once it is open, sits down.
    fn step_in(&mut self, i: usize, k: usize) {
        let car = &self.cars.list[i];
        let Some(rider) = car.seats[k].as_ref().filter(|r| !r.seated()) else { return };
        let (name, from, time, door) = (rider.walker.clone(), rider.from, rider.time, rider.door);
        let pose = *self.physics.bodies[car.body].position();
        let two = car.form.two;
        // (nothing has to open for one who gets on a bike)
        if time < if two { STEP_TO } else { BOARD } {
            let feet = from.lerp(self.stepped(i, door), (time / STEP_TO).min(1.0));
            // turned to face the car, or the way the bike does
            let turned = if two { 0.0 } else { side(door) * PI / 2.0 };
            return self.hold_at(&name, feet, wrapped(yaw_of(pose.rotation) - turned));
        }
        let local = self.walker_thing(&name).map_or(Mat4::IDENTITY, |t| std::mem::replace(&mut t.local, Mat4::from_scale(Vec3::ZERO)));
        if let Some(rider) = &mut self.cars.list[i].seats[k] {
            (rider.local, rider.time) = (Some(local), 0.0);
        }
        self.place_rider(i, k);
    }

    /// Let a walker out of the car they are in, once it has stopped, or out of their boat.
    pub fn get_out(&mut self, walker: &str) -> bool {
        let Some((i, k)) = self.sat(walker) else { return self.disembark(walker) };
        match &mut self.cars.list[i].seats[k] {
            // somebody has hold of them already
            Some(rider) if rider.haul.is_some() => {}
            // half way in, they go back from where they are
            Some(rider) if rider.seated() => {
                if rider.out.is_none() && rider.stood() > 0.0 {
                    rider.out = Some(ALIGHT + rider.stood() * CLIMB);
                }
                rider.leaving = true;
            }
            // not in yet: they think better of it
            _ => self.eject(walker),
        }
        true
    }

    /// Hold a car door open, or let it shut: `"fl"`, `"fr"`, `"rl"`, `"rr"` or `"back"`. A door
    /// opens by itself for whoever gets in or out by it. False for no such car or door.
    pub fn open_door(&mut self, car: &str, door: &str, open: bool) -> bool {
        let Some(i) = self.car_index(car).filter(|&i| !self.cars.list[i].form.two) else { return false };
        let Some(door) = DOOR_NAMES.iter().position(|&d| d == door) else { return false };
        self.cars.list[i].held_open[door] = open;
        true
    }

    /// Turn a car's headlights on or off; `None` leaves them to come on with a driver in the dark.
    pub fn headlights(&mut self, car: &str, on: Option<bool>) -> bool {
        let Some(i) = self.car_index(car) else { return false };
        self.cars.list[i].lights = on;
        true
    }

    /// Sound a car's horn for a moment, whether or not anybody is in it.
    pub fn honk(&mut self, car: &str) -> bool {
        let Some(i) = self.car_index(car) else { return false };
        self.cars.list[i].honk = 0.6;
        true
    }

    /// Where the headlights that are on throw their light from, and which way over the ground.
    pub(crate) fn car_beams(&self) -> impl Iterator<Item = (Vec3, Vec2)> + '_ {
        self.cars.list.iter().filter(|c| c.lamps[0]).map(|c| {
            let pose = *self.physics.bodies[c.body].position();
            let ahead = pose.rotation * Vec3::Z;
            (pose * c.tilt() * c.form.lamp, Vec2::new(ahead.x, ahead.z).normalize_or(Vec2::Y))
        })
    }

    /// Doors swing to where they are wanted, with their sounds, and the lamps show what is done.
    fn doors_and_lights(&mut self, i: usize) {
        let dark = self.hour.is_some_and(|h| !(6.0..19.0).contains(&h));
        let car = &mut self.cars.list[i];
        let driven = car.seats[0].as_ref().is_some_and(|r| r.seated());
        let head = car.lights.unwrap_or(dark && driven);
        car.lamps = [head, head, driven && car.braking, car.rpm > 0.0 && car.gear < 0];
        car.boot_time = (car.boot_time - DT).max(0.0);
        let mut heard = Vec::new();
        for (door, open) in car.doors.iter_mut().enumerate().filter(|_| !car.form.two) {
            let by_it = |r: &Rider| r.door == door && (!r.seated() || r.out.is_some() || r.haul.is_some() || r.stood() > 0.0);
            let used = car.seats.iter().flatten().any(by_it) || (door == 4 && car.boot_time > 0.0);
            let was = *open;
            *open = (was + if car.held_open[door] || used { DT } else { -DT } * 3.0).clamp(0.0, 1.0);
            if was == 0.0 && *open > 0.0 {
                heard.push("door");
            } else if was > 0.0 && *open == 0.0 {
                heard.push("shut");
            }
        }
        let (name, at) = (car.name.clone(), self.physics.bodies[car.body].translation());
        for what in heard {
            self.play(&format!("{name}.{what}"), at, 0.7);
        }
    }

    /// Where this walker would stand on getting out: for a game that saves while they are in.
    pub fn exit_spot(&self, walker: &str) -> Option<Vec3> {
        self.sat(walker).map(|(i, k)| self.spot_out(i, k)).or_else(|| self.boat_exit(walker))
    }

    fn spot_out(&self, i: usize, k: usize) -> Vec3 {
        let pose = *self.physics.bodies[self.cars.list[i].body].position();
        let own = self.cars.list[i].beside(k);
        let room = [[own.x, own.z], [-own.x, own.z], [0.0, -3.0], [0.0, 3.0]].into_iter().find_map(|[x, z]| {
            let beside = pose * Vec3::new(x, 0.0, z);
            let floor = self.floor_below(beside + Vec3::Y * 1.0).or_else(|| self.height_at(beside.x, beside.z))?;
            let feet = Vec3::new(beside.x, floor + 0.02, beside.z);
            ((feet.y - beside.y).abs() < 2.0 && self.room_at(feet, 0.32)).then_some(feet)
        });
        // hemmed in all round: out onto the roof
        room.unwrap_or_else(|| pose * Vec3::new(0.0, 2.1 - RIDE, -0.6))
    }

    /// One in the car steps out, beside their door or wherever else there is room.
    fn leave(&mut self, i: usize, k: usize) {
        if self.cars.list[i].seats[k].is_none() {
            return;
        }
        let feet = self.alight_spot(i, k).unwrap_or_else(|| self.spot_out(i, k));
        let yaw = yaw_of(*self.physics.bodies[self.cars.list[i].body].rotation());
        let turned = if self.cars.list[i].form.two { 0.0 } else { side(k) * PI / 2.0 };
        self.put_out(i, k, feet, wrapped(yaw + turned));
    }

    /// Seat `k` empties, and who was in it stands at `feet` facing `yaw`.
    fn put_out(&mut self, i: usize, k: usize, feet: Vec3, yaw: f32) {
        let car = &mut self.cars.list[i];
        if k == 0 {
            car.lights = None;
        }
        let Some(rider) = car.seats[k].take() else { return };
        self.unseat(&rider);
        self.move_thing(&rider.walker, Pose::from_parts(feet, Quat::from_rotation_y(yaw)));
    }

    /// The ground `out` metres from the middle of car `i`, outside seat `k`'s own door, if there is
    /// room to stand on it.
    fn by_door(&self, i: usize, k: usize, out: f32) -> Option<Vec3> {
        let pose = *self.physics.bodies[self.cars.list[i].body].position();
        let two = self.cars.list[i].form.two;
        let off = Vec3::new(side(k) * out, 0.0, if two { bike::beside(k).z } else { seat_at(k).z });
        // (a bike on a bank is tipped, and is no nearer for that)
        let by = if two { pose.translation + Quat::from_rotation_y(yaw_of(pose.rotation)) * off } else { pose * off };
        let floor = self.floor_below(by + Vec3::Y).or_else(|| self.height_at(by.x, by.z))?;
        let feet = Vec3::new(by.x, floor + 0.02, by.z);
        ((floor - by.y).abs() < 2.0 && self.room_at(feet, 0.3)).then_some(feet)
    }

    /// Where the floor under seat `k`'s rider is, how far round from the car's way they are turned
    /// and how far out of the seat they are: in it unless they climb in or out, or are hauled.
    fn sat_at(&self, i: usize, k: usize) -> (Vec3, f32, f32) {
        let car = &self.cars.list[i];
        let pose = *self.physics.bodies[car.body].position();
        if car.form.two {
            return self.sat_astride(i);
        }
        let seat = seat_at(k) - Vec3::Y * RIDE;
        let sat = (pose * seat, 0.0, 0.0);
        let Some(rider) = car.seats[k].as_ref() else { return sat };
        let side = side(rider.door);
        let (u, turned, ground) = if let Some(haul) = &rider.haul {
            // round to face out of the door, then out over the sill and down onto their feet
            let u = (haul.time / HAUL).min(1.0);
            (u, side * PI / 2.0 * eased(0.0, OVER_SILL, u), self.hauled_to(i, k).map(|to| to[0]))
        } else {
            let u = rider.stood();
            if u == 0.0 {
                return sat;
            }
            match rider.out {
                Some(_) => (u, side * PI / 2.0 * eased(0.0, 0.6, u), self.alight_spot(i, k)),
                // in from where they stepped to, facing the car, and round to the front as they sit
                None => (u, -side * PI / 2.0 * eased(0.0, 1.0, u), Some(self.stepped(i, rider.door))),
            }
        };
        let ground = ground.unwrap_or_else(|| self.spot_out(i, k));
        let out = eased(0.2, 0.85, u);
        let sill = pose * Vec3::new(side * model::HALF, seat.y - 0.06, seat.z);
        ((pose * seat).lerp(sill, out).lerp(sill.lerp(ground, out), out), turned, u)
    }

    /// Where one stands to get in by `door`.
    fn stepped(&self, i: usize, door: usize) -> Vec3 {
        let car = &self.cars.list[i];
        let spot = *self.physics.bodies[car.body].position() * car.beside(door);
        let floor = self.floor_below(spot + Vec3::Y).or_else(|| self.height_at(spot.x, spot.z)).unwrap_or(spot.y - RIDE);
        Vec3::new(spot.x, floor + 0.02, spot.z)
    }

    /// Where one comes out of seat `k` onto their feet: as far from the car as there is room for.
    fn alight_spot(&self, i: usize, k: usize) -> Option<Vec3> {
        if self.cars.list[i].form.two {
            // on the side it leans to on its stand, if there is room
            return [0, 1].into_iter().find_map(|k| self.by_door(i, k, bike::beside(k).x.abs()));
        }
        [DRAGGED_TO, TAKE_HOLD].into_iter().find_map(|out| self.by_door(i, k, out))
    }

    /// Where one hauled out of seat `k` comes to stand, and where whoever hauls them does.
    fn hauled_to(&self, i: usize, k: usize) -> Option<[Vec3; 2]> {
        let pair = |back: f32| Some([self.by_door(i, k, (back - APART).max(TAKE_HOLD))?, self.by_door(i, k, back)?]);
        (0..5).find_map(|n| pair(BACKED - n as f32 * 0.08))
    }

    /// Where one stands outside to take hold of somebody sat in a car, by that one's own door, and
    /// the way they face there. None if they are not in one or there is no room to stand.
    pub fn at_their_door(&self, walker: &str) -> Option<(Vec3, f32)> {
        let (i, k) = self.sat(walker).filter(|&(i, _)| !self.cars.list[i].form.two)?;
        let yaw = yaw_of(*self.physics.bodies[self.cars.list[i].body].rotation());
        Some((self.by_door(i, k, TAKE_HOLD)?, wrapped(yaw - side(k) * PI / 2.0)))
    }

    /// `by`, stood at their door, takes hold of somebody sat in a car and hauls them out through it:
    /// they turn in the seat, come over the sill and find their feet outside, as `by` steps back.
    /// Both are held meanwhile, and posed by the game: the one hauled by `seat`, whose `hauled`
    /// says how far along it is. False unless the door stands open, the car is at rest, the one in
    /// it is sat down and `by` is at the door. Driving off before they are over the sill breaks it.
    pub fn haul_out(&mut self, walker: &str, by: &str) -> bool {
        let Some((i, k)) = self.sat(walker) else { return false };
        let car = &self.cars.list[i];
        let sat = car.seats[k].as_ref().is_some_and(|r| r.seated() && r.haul.is_none() && r.out.is_none() && r.stood() == 0.0);
        let open = car.doors[k] > 0.9 && car.speed.abs() < 0.8;
        let Some((spot, _)) = self.at_their_door(walker).filter(|_| sat && open) else { return false };
        let Some(from) = self.walker(by).filter(|w| !w.held).map(|w| self.feet_of(w)) else { return false };
        if (from - spot).length() > 0.7 || self.sat(by).is_some() {
            return false;
        }
        self.let_go(by);
        self.leave_water(by);
        if let Some(rider) = &mut self.cars.list[i].seats[k] {
            (rider.haul, rider.door, rider.leaving) = (Some(Haul { by: by.into(), from, time: 0.0 }), k, false);
        }
        true
    }

    /// Whoever is hauling this one out has to let go: one not yet over the sill sinks back into the
    /// seat, one who is tumbles the rest of the way out.
    pub fn unhand(&mut self, walker: &str) -> bool {
        let Some((i, k)) = self.sat(walker) else { return false };
        let Some(rider) = &mut self.cars.list[i].seats[k] else { return false };
        let Some(haul) = rider.haul.clone() else { return false };
        if haul.time < OVER_SILL * HAUL {
            rider.haul = None;
            self.release_walker(&haul.by);
            self.place_rider(i, k);
        } else {
            let (feet, yaw) = (self.spot_out(i, k), yaw_of(*self.physics.bodies[self.cars.list[i].body].rotation()));
            self.put_out(i, k, feet, yaw + side(k) * PI / 2.0);
        }
        true
    }

    /// One step of hauling somebody out of seat `k`.
    fn hauling(&mut self, i: usize, k: usize) {
        let car = &mut self.cars.list[i];
        let speed = car.speed.abs();
        let yaw = yaw_of(*self.physics.bodies[car.body].rotation());
        let Some(rider) = &mut car.seats[k] else { return };
        let Some(haul) = &mut rider.haul else { return };
        haul.time += DT;
        let (by, from, u, name) = (haul.by.clone(), haul.from, haul.time / HAUL, rider.walker.clone());
        if u < OVER_SILL && speed > 0.5 {
            // off before they had them out
            self.unhand(&name);
            return;
        }
        if u >= 1.0 {
            let feet = self.hauled_to(i, k).map(|to| to[0]).or_else(|| self.alight_spot(i, k)).unwrap_or_else(|| self.spot_out(i, k));
            return self.put_out(i, k, feet, wrapped(yaw + side(k) * PI / 2.0));
        }
        self.place_rider(i, k);
        // in to take hold, and back as the other comes out
        let to = self.hauled_to(i, k).map(|to| to[1]).or_else(|| self.by_door(i, k, DRAGGED_TO));
        if let (Some(hold), Some(to)) = (self.by_door(i, k, TAKE_HOLD), to) {
            // held there, so the car's side is no bar to going right in
            let hold = hold - self.physics.bodies[self.cars.list[i].body].rotation() * Vec3::X * side(k) * (TAKE_HOLD - GRIP);
            let feet = from.lerp(hold, eased(0.0, 0.2, u)).lerp(to, eased(0.32, 0.85, u));
            self.hold_at(&by, feet, wrapped(yaw - side(k) * PI / 2.0));
        }
    }

    /// A walker whom the game puts somewhere else is no longer in their car, and a thing no longer
    /// in its boot.
    pub(super) fn eject(&mut self, name: &str) {
        self.unload(name);
        self.off_boat(name);
        // nor has one hold of anybody any more
        for rider in self.cars.list.iter_mut().flat_map(|c| c.seats.iter_mut().flatten()) {
            if rider.haul.take_if(|h| h.by == name).is_some()
                && let Some(w) = self.walkers.iter_mut().find(|w| w.name == name)
            {
                w.held = false;
                self.physics.colliders[w.collider].set_enabled(true);
            }
        }
        let Some((i, k)) = self.sat(name) else { return };
        if let Some(rider) = self.cars.list[i].seats[k].take() {
            self.unseat(&rider);
        }
    }

    /// Give a walker back their legs and their looks.
    fn unseat(&mut self, rider: &Rider) {
        if let (Some(thing), Some(local)) = (self.walker_thing(&rider.walker), rider.local) {
            thing.local = local;
        }
        self.release_walker(&rider.walker);
        if let Some(haul) = &rider.haul {
            self.release_walker(&haul.by);
        }
    }

    /// Those in the car go where it goes: held, out of everything's way, their feet on its floor.
    fn place_rider(&mut self, i: usize, k: usize) {
        let car = &self.cars.list[i];
        let Some(rider) = &car.seats[k] else { return };
        let name = rider.walker.clone();
        let yaw = yaw_of(*self.physics.bodies[car.body].rotation());
        let (feet, turned, _) = self.sat_at(i, k);
        self.hold_at(&name, feet, wrapped(yaw + turned));
    }

    /// Keep a walker where the car has them: still, and out of everything's way.
    pub(super) fn hold_at(&mut self, name: &str, feet: Vec3, facing: f32) {
        let at = feet + Vec3::Y * (0.9 + HOVER);
        let Some(w) = self.walkers.iter_mut().find(|w| w.name == name) else { return };
        (w.held, w.fall, w.speed, w.grounded, w.steer) = (true, 0.0, 0.0, true, Steer::default());
        (w.facing, w.velocity, w.climbing, w.loose) = (facing, Vec3::ZERO, None, (0.0, Vec3::ZERO));
        self.physics.colliders[w.collider].set_enabled(false);
        self.physics.bodies[w.body].set_translation(at, true);
        for limb in w.limbs.drain(..) {
            self.physics.remove_collider(limb);
        }
    }

    /// Put a loose thing in a car's boot, out of somebody's hands if it is in them. Only a thing no
    /// bigger than can be carried, and never a walker nor anything with bones.
    pub fn load_boot(&mut self, car: &str, thing: &str) -> bool {
        let Some(i) = self.car_index(car).filter(|&i| !self.cars.list[i].form.two) else { return false };
        let Some(t) = self.things.iter().find(|t| t.name == thing) else { return false };
        let body = t.body;
        let living = !self.meshes.head(t.mesh).pulled.is_empty() || self.walkers.iter().any(|w| w.body == body);
        let loose = &self.physics.bodies[body];
        // one in somebody's hands is carried as a thing that nothing pushes
        if living || self.is_car(body) || !(loose.is_dynamic() || self.hands.holds_body(body)) || loose.mass() > super::hold::HEAVIEST {
            return false;
        }
        let (middle, half) = self.box_of(t);
        let free = (0..BOOT.len()).find(|&p| self.cars.list[i].boot.iter().all(|s| s.place != p));
        let Some(place) = free.filter(|_| half.max_element() <= super::hold::BIGGEST) else { return false };
        self.take_from_hands(thing);
        // upright, its middle over its place on the boot's floor
        let [x, z] = BOOT[place];
        let at = Pose::from_translation(Vec3::new(x, model::SHELF + half.y - RIDE, z) - middle);
        let solids: Vec<ColliderHandle> = self.physics.bodies[body].colliders().iter().copied().filter(|&c| self.physics.colliders[c].is_enabled()).collect();
        for &c in &solids {
            self.physics.colliders[c].set_enabled(false);
        }
        self.physics.bodies[body].set_body_type(RigidBodyType::KinematicPositionBased, true);
        let car = &mut self.cars.list[i];
        car.boot.push(Stowed { thing: thing.into(), place, at, solids });
        car.boot_time = 1.0;
        self.carry_boot(i);
        true
    }

    /// What is in a car's boot, the last put in last.
    pub fn stowed(&self, car: &str) -> Vec<&str> {
        self.car_index(car).map_or(Vec::new(), |i| self.cars.list[i].boot.iter().map(|s| s.thing.as_str()).collect())
    }

    /// Where a stowed thing would be if it were taken out: on the ground behind its car. A game that
    /// saves where things are saves a stowed one as being here.
    pub fn boot_spot(&self, thing: &str) -> Option<Pose> {
        let (car, stowed) = self.cars.list.iter().find_map(|c| Some((c, c.boot.iter().find(|s| s.thing == thing)?)))?;
        let pose = *self.physics.bodies[car.body].position();
        let (middle, half) = self.box_of(self.things.iter().find(|t| t.name == thing)?);
        let spot = pose * Vec3::new(BOOT[stowed.place][0], 0.0, -2.4 - half.z.max(half.x));
        let floor = self.floor_below(spot + Vec3::Y).or_else(|| self.height_at(spot.x, spot.z)).unwrap_or(spot.y - RIDE);
        let turned = Quat::from_rotation_y(yaw_of(pose.rotation));
        let centre = Vec3::new(spot.x, floor + half.y + 0.03, spot.z);
        Some(Pose::from_parts(centre - turned * middle, turned))
    }

    /// Take the last thing put into a car's boot out onto the ground behind it.
    pub fn unload_boot(&mut self, car: &str) -> Option<String> {
        let i = self.car_index(car)?;
        let name = self.cars.list[i].boot.last()?.thing.clone();
        let to = self.boot_spot(&name)?;
        self.unload(&name);
        let body = self.things.iter().find(|t| t.name == name)?.body;
        self.physics.bodies[body].set_position(to, true);
        self.cars.list[i].boot_time = 1.0;
        Some(name)
    }

    /// `who`, standing at the back of a car with empty hands, lifts the last thing out of its boot.
    pub fn take_from_boot(&mut self, car: &str, who: &str) -> Option<String> {
        let at_back = self.door_near(who).is_some_and(|(near, door, _)| near == car && door == "back");
        if !at_back || self.holding(who).is_some() {
            return None;
        }
        let name = self.unload_boot(car)?;
        self.take_up(who, &name);
        Some(name)
    }

    /// Out of the boot it is in, loose again where it is.
    fn unload(&mut self, thing: &str) {
        let found = self.cars.list.iter_mut().find_map(|c| {
            let at = c.boot.iter().position(|s| s.thing == thing)?;
            Some(c.boot.remove(at))
        });
        let Some(stowed) = found else { return };
        let Some(body) = self.things.iter().find(|t| t.name == thing).map(|t| t.body) else { return };
        for c in stowed.solids {
            self.physics.colliders[c].set_enabled(true);
        }
        let body = &mut self.physics.bodies[body];
        body.set_body_type(RigidBodyType::Dynamic, true);
        body.set_linvel(Vec3::ZERO, true);
        body.set_angvel(Vec3::ZERO, true);
    }

    /// What is in the boot goes where the car goes.
    fn carry_boot(&mut self, i: usize) {
        let things = &self.things;
        let car = &mut self.cars.list[i];
        // one that has been taken out of the world is gone from the boot
        car.boot.retain(|s| things.iter().any(|t| t.name == s.thing));
        let pose = *self.physics.bodies[car.body].position();
        for stowed in &car.boot {
            if let Some(thing) = things.iter().find(|t| t.name == stowed.thing) {
                self.physics.bodies[thing.body].set_position(pose * stowed.at, true);
            }
        }
    }

    fn unpark(&mut self, i: usize) {
        let car = &mut self.cars.list[i];
        (car.still, car.idle) = (0.0, false);
        if car.parked.take().is_some() {
            self.physics.bodies[car.body].set_body_type(RigidBodyType::Dynamic, true);
        }
    }

    /// Take a whole car out of the world.
    pub(super) fn remove_car(&mut self, body: RigidBodyHandle) {
        let Some(i) = self.cars.list.iter().position(|c| c.body == body) else { return };
        let spilt: Vec<String> = self.cars.list[i].boot.iter().map(|s| s.thing.clone()).collect();
        spilt.iter().for_each(|thing| self.unload(thing));
        let car = self.cars.list.remove(i);
        for rider in car.seats.iter().flatten() {
            self.unseat(rider);
        }
        self.things.retain(|t| t.body != body);
        self.physics.remove_body(body);
        self.hush_car(&car.name);
        self.gone.extend(car.parts.into_iter().map(|p| p.0));
    }

    /// The key that gets the player in and out. One that lies on its side is first set upright.
    fn enter_or_leave(&mut self) {
        if self.riding("player").is_some() {
            self.get_out("player");
            return;
        }
        let Some(name) = self.car_near("player").map(String::from) else { return };
        if !self.set_upright(&name) {
            self.get_in(&name, "player");
        }
    }

    /// Stand a car or a bike that lies on its side or roof on its wheels, facing much as it did. False
    /// for one that stands, and for no such car.
    pub fn set_upright(&mut self, name: &str) -> bool {
        let Some(i) = self.car_index(name) else { return false };
        let pose = *self.physics.bodies[self.cars.list[i].body].position();
        if (pose.rotation * Vec3::Y).y > 0.6 && !self.cars.list[i].down {
            return false;
        }
        // the nose, or if it points up or down, what the roof points along
        let ahead = pose.rotation * Vec3::Z;
        let ahead = if ahead.x.hypot(ahead.z) > 0.5 { ahead } else { pose.rotation * Vec3::Y };
        self.unpark(i);
        let turned = Quat::from_rotation_y(ahead.x.atan2(ahead.z));
        let mut to = pose.translation + Vec3::Y * 1.2;
        let body = self.cars.list[i].body;
        if self.cars.list[i].form.two {
            self.laid(i, false);
            // over the middle of where it lay, or as little from that as gets it clear of what it lies against
            let middle = pose * Vec3::new(0.0, 0.5 - RIDE, 0.0);
            let under = |c: ColliderHandle, co: &Collider| !self.is_walker(c) && co.parent() != Some(body);
            let floor = |at: Vec3| {
                let from = at + Vec3::Y * 0.6;
                self.physics.cast_ray(&Ray::new(from, -Vec3::Y), 3.0, true, QueryFilter::default().predicate(&under)).map(|(_, down)| from.y - down)
            };
            let level = floor(middle).unwrap_or(to.y - RIDE);
            let stood = |by: Vec3| {
                let at = middle + turned * by;
                let y = floor(at).filter(|y| (y - level).abs() < 0.4)?;
                let at = at.with_y(y + RIDE + 0.02);
                (!self.load_blocked(body, body, Pose::from_parts(at + Vec3::Y * 0.08, turned), true)).then_some(at)
            };
            let ways = (0..5).flat_map(|n| [Vec3::X, -Vec3::X, -Vec3::Z, Vec3::Z].map(|way| way * n as f32 * 0.3));
            to = ways.into_iter().find_map(stood).unwrap_or(middle.with_y(level + RIDE + 0.02));
        }
        let body = &mut self.physics.bodies[body];
        body.set_position(Pose::from_parts(to, turned), true);
        body.set_linvel(Vec3::ZERO, true);
        body.set_angvel(Vec3::ZERO, true);
        true
    }

    /// Before the physics step: what is asked of each car is turned into forces.
    pub(super) fn drive_cars(&mut self, input: &Input) {
        if self.controls.on && self.controls.enter.iter().any(|k| self.pressed(k)) {
            self.enter_or_leave();
        }
        if self.controls.on && self.controls.lights.iter().any(|k| self.pressed(k)) {
            if let Some((i, _)) = self.sat("player") {
                let car = &mut self.cars.list[i];
                car.lights = Some(!car.lamps[0]);
            }
        }
        self.cars.hits.clear();
        self.cars.crashes.clear();
        self.cars.thrown.clear();
        for i in 0..self.cars.list.len() {
            self.cars.list[i].idle = self.cars.list[i].at_rest();
            self.drive_one(i, input);
            if !self.cars.list[i].idle {
                self.break_ahead(i);
                self.crash(i);
            }
        }
        // (as heavy as such things are for their size)
        for (name, body, half) in self.cars.passing.clone() {
            // one that slides on its side is as wide there as it was high, and off to that side
            let at = *self.physics.bodies[body].position();
            let level = Quat::from_rotation_y(yaw_of(at.rotation));
            let top = level.inverse() * at.rotation * Vec3::Y;
            let pose = Pose::from_parts(at.translation + level * Vec3::X * (half.y * top.x), level);
            let wide = Vec2::new(half.x * top.y.abs() + half.y * top.x.abs(), half.z);
            self.run_into(&name, body, pose, half.x * half.y * half.z * 960.0, wide, [-0.2, half.y * 2.0]);
        }
    }

    /// Who and what moving cars have struck since the last step.
    pub fn car_hits(&self) -> &[CarHit] {
        &self.cars.hits
    }

    /// What is in the way of a car on the move is knocked out of it just before the car is there:
    /// people and animals are told of, and loose things fly.
    fn crash(&mut self, i: usize) {
        let car = &self.cars.list[i];
        let (name, body, mass, half) = (car.name.clone(), car.body, car.spec.mass, car.form.half);
        let kept = self.run_into(&name, body, *self.physics.bodies[body].position(), mass, half, [-1.4, 1.4]);
        let car = &mut self.cars.list[i];
        car.knock = (1.0 - kept) * car.was.1.length();
        car.was.1 *= kept;
    }

    /// The same for anything `half` as wide and long that meets what has its middle between `tops`, from
    /// its own, where `pose` has it. Gives how much of its way it has left after throwing them.
    pub(super) fn run_into(&mut self, name: &str, body: RigidBodyHandle, pose: Pose, mass: f32, half: Vec2, tops: [f32; 2]) -> f32 {
        let velocity = self.physics.bodies[body].linvel();
        if velocity.length() < 1.5 {
            return 1.0;
        }
        // how far it gets in four frames, in its own terms
        let lead = pose.rotation.inverse() * velocity * (4.0 * DT);
        // (`round` is how far it is from the middle of the other to its side and its end, as the car lies)
        let reaches = |middle: Vec3, round: Vec3| {
            let at = pose.inverse_transform_point(middle);
            let within = |at: f32, half: f32, lead: f32| at > -half + lead.min(0.0) && at < half + lead.max(0.0);
            within(at.x, half.x + round.x, lead.x) && within(at.z, half.y + round.z, lead.z) && at.y > tops[0] && at.y < tops[1]
        };
        // forward, and off to the side it is nearer
        let away = |middle: Vec3, by: f32| {
            let side = pose.inverse_transform_point(middle).x.signum();
            velocity * 1.1 + pose.rotation * Vec3::X * (side * by)
        };
        let closing = |middle: Vec3, theirs: Vec3| {
            let to = (middle - pose.translation).normalize_or_zero();
            (velocity - theirs).dot(to)
        };
        let frame = self.frame;
        // one of so many kilos goes off faster than the car is left going, so that it flies clear of it,
        // up, and to the side it is on: the heavier the less
        let thrown = |middle: Vec3, speed: f32, kilos: f32| {
            let share = mass / (mass + kilos);
            let side = pose.inverse_transform_point(middle).x;
            let aside = side.signum() * (side.abs() / 1.2).clamp(0.3, 1.0) * (0.6 + 0.12 * speed);
            let up = (0.8 + 0.25 * speed).min(4.5);
            (speed > KNOCKS).then(|| velocity * share * 1.35 + (pose.rotation * Vec3::X * aside + Vec3::Y * up) * share)
        };
        let mut lost = 0.0;
        // what throwing people and animals takes out of it, which is no blow to the car
        let mut spent = 0.0;
        for k in 0..self.walkers.len() {
            let w = &self.walkers[k];
            let middle = self.physics.bodies[w.body].translation();
            // (one held in a pose is not moved off by it, and so would be told of at every step)
            let lies = w.held && w.tumble.is_none_or(|t| t.still > 0.3 && self.limp(&w.name).is_some()) && !w.limbs.is_empty();
            let round = if lies { self.spread(w, pose) } else { (middle, Vec3::splat(0.32)) };
            let told = w.loose.0 > 0.0 || w.held && self.cars.struck.get(&w.name).is_some_and(|&last| frame <= last + 30);
            if told || w.tumble.is_some() && !lies || !(reaches(round.0, round.1) || self.cars.brushed.contains(&w.name)) || self.riding(&w.name).is_some() {
                continue;
            }
            // (into one that stands it is they who run)
            let speed = if velocity.length() < 0.5 { 0.0 } else { closing(middle, w.velocity) };
            if speed > 1.0 {
                let throw = thrown(middle, speed, super::tumble::WEIGHT).unwrap_or_default();
                spent += super::tumble::WEIGHT / mass;
                let w = &mut self.walkers[k];
                if !w.held {
                    let push = away(middle, 2.5);
                    w.loose = (0.35, Vec3::new(push.x, 0.0, push.z));
                }
                self.cars.struck.insert(w.name.clone(), frame);
                self.cars.hits.push(CarHit { car: name.into(), what: w.name.clone(), at: middle, way: velocity, speed, throw });
            }
        }
        for (k, thing) in self.things.iter().enumerate() {
            let other = &self.physics.bodies[thing.body];
            if other.is_fixed() || thing.body == body || self.is_boat(thing.body) || self.flung.iter().any(|f| f.body == thing.body) || self.walkers.iter().any(|w| w.body == thing.body) || self.hinges.iter().any(|h| h.body == thing.body) {
                continue;
            }
            let Some(&collider) = other.colliders().first() else { continue };
            let collider = &self.physics.colliders[collider];
            let size = collider.shape().compute_local_aabb();
            let (middle, half) = (*collider.position() * size.center(), size.half_extents());
            // a long one is met at its nose and not at its middle
            let lies = Mat3::from_quat(pose.rotation.inverse() * collider.position().rotation);
            let round = lies.x_axis.abs() * half.x + lies.y_axis.abs() * half.y + lies.z_axis.abs() * half.z;
            if !collider.is_enabled() || !reaches(middle, round) || self.is_car_part(k) {
                continue;
            }
            let speed = closing(middle, other.linvel());
            let fresh = self.cars.struck.get(&thing.name).is_none_or(|&last| frame > last + 30);
            if speed > 1.0 && fresh {
                self.cars.struck.insert(thing.name.clone(), frame);
                let alive = !self.meshes.head(thing.mesh).pulled.is_empty();
                let throw = thrown(middle, speed, other.mass()).filter(|_| alive).unwrap_or_default();
                if throw != Vec3::ZERO {
                    spent += other.mass() / (mass + other.mass());
                }
                self.cars.hits.push(CarHit { car: name.into(), what: thing.name.clone(), at: middle, way: velocity, speed, throw });
            }
        }
        // what is loose is thrown: the game moves what it holds itself, as an animal
        for hit in self.cars.hits.clone().iter().filter(|h| h.car == name) {
            // a bike goes over, whoever is on it
            if let Some(k) = self.car_index(&hit.what).filter(|&k| self.cars.list[k].form.two) {
                self.lay_over(k, velocity);
            }
            let Some(thing) = self.things.iter().find(|t| t.name == hit.what) else { continue };
            let other = &mut self.physics.bodies[thing.body];
            if other.is_dynamic() && other.mass() < 0.4 * mass && !self.hands.holds_body(thing.body) {
                let up = Vec3::Y * (velocity.length() * 0.15).min(2.5);
                other.set_linvel(away(hit.at, 1.5) + up, true);
                lost += other.mass() / mass;
            }
        }
        if lost + spent > 0.0 {
            let car = &mut self.physics.bodies[body];
            car.set_linvel(car.linvel() * (1.0 - lost.min(0.3)) * (1.0 - spent.min(0.5)), true);
        }
        1.0 - spent.min(0.5)
    }

    /// The middle of one held in a pose, as it lies, and how far from that to their ends as seen from `pose`.
    fn spread(&self, w: &Walker, pose: Pose) -> (Vec3, Vec3) {
        let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
        for (a, b, r) in self.held_limbs(w) {
            let (a, b) = (pose.inverse_transform_point(a), pose.inverse_transform_point(b));
            (low, high) = (low.min(a.min(b) - r), high.max(a.max(b) + r));
        }
        (pose.transform_point((low + high) * 0.5), (high - low) * 0.5)
    }

    /// Whether what a car has struck is somebody, or an animal: soft, and with bones.
    fn alive(&self, name: &str) -> bool {
        self.walkers.iter().any(|w| w.name == name) || self.things.iter().any(|t| t.name == name && !self.meshes.head(t.mesh).pulled.is_empty())
    }

    /// What there is under a wheel: its grip and how hard it is to roll over.
    fn footing(&self, at: Vec3) -> (f32, f32) {
        let wet = 1.0 - 0.2 * self.weather.wet;
        let road = self.terrain.as_ref().and_then(|t| t.road_under(at.x, at.z));
        let (grip, rolling) = match (road, self.water_level()) {
            // gravel rolls a little harder than beaten earth
            (Some(gravel), _) => (1.7, if gravel { 0.02 } else { 0.016 }),
            (None, Some(level)) if at.y < level - 0.03 => (0.7, 0.12 + (level - at.y).min(1.0) * 0.3),
            (None, Some(level)) if at.y < level + 0.45 => (0.85, 0.09),
            _ => (1.15, 0.04),
        };
        (grip * wet * (1.0 - 0.5 * self.weather.snowed), rolling)
    }

    fn drive_one(&mut self, i: usize, input: &Input) {
        self.cars.list[i].honk = (self.cars.list[i].honk - DT).max(0.0);
        let car = &self.cars.list[i];
        let mut drive = car.asked;
        drive.horn |= car.honk > 0.0;
        if self.controls.on && car.seats[0].as_ref().is_some_and(|d| d.walker == "player" && d.seated() && d.stood() == 0.0) {
            let any = |keys: &[String]| keys.iter().any(|k| self.held(k));
            let pedals = any(&self.controls.gas) as i8 as f32 - any(&self.controls.brake) as i8 as f32;
            drive.throttle = (drive.throttle + input.forward + pedals).clamp(-1.0, 1.0);
            drive.steer = (drive.steer + input.right).clamp(-1.0, 1.0);
            drive.handbrake |= input.jump;
            drive.horn |= any(&self.controls.horn);
        }
        if car.seats[0].as_ref().and_then(|d| d.haul.as_ref()).is_some_and(|h| h.time >= OVER_SILL * HAUL) {
            // half out of the door, they have neither wheel nor pedals
            drive = Drive { handbrake: true, ..Drive::default() };
        }
        if car.seats[0].as_ref().is_some_and(|d| d.leaving) {
            // brought to a stand, on the pedal and the handbrake
            let pedal = if car.speed.abs() > 1.0 { -car.speed.signum() } else { 0.0 };
            drive = Drive { throttle: pedal, handbrake: true, ..Drive::default() };
        }
        if let Some(left) = car.parked {
            // somebody has moved it
            if *self.physics.bodies[car.body].position() == left {
                (self.cars.list[i].drive, self.cars.list[i].braking) = (drive, false);
                return;
            }
            self.unpark(i);
            self.settle_down(i);
        }
        if self.cars.list[i].down {
            return self.lies(i, drive.horn);
        }
        let footing: [(f32, f32, bool); 4] = std::array::from_fn(|w| {
            let contact = self.cars.list[i].control.wheels()[w].raycast_info();
            let (grip, rolling) = self.footing(contact.contact_point_ws);
            (grip, rolling, contact.is_in_contact)
        });

        let frame = self.frame;
        let level = self.water_level();
        let car = &mut self.cars.list[i];
        car.drive = drive;
        let intake = (self.physics.bodies[car.body].position() * car.form.intake).y;
        car.drowned = if level.is_some_and(|level| intake < level) { DRIES } else { (car.drowned - DT).max(0.0) };
        let body = &mut self.physics.bodies[car.body];
        let velocity = body.linvel();
        let speed = velocity.dot(*body.rotation() * Vec3::Z);
        let mass = car.spec.mass;

        // the faster it goes, the less the wheels turn: a bike's no more than it can lean to
        let two = car.form.two;
        let most = if two { bike::most_steer(speed, footing.iter().map(|f| f.0).sum::<f32>() / 4.0) } else { 0.6 / (1.0 + speed.abs() / 11.0) };
        car.steer += (-drive.steer * most - car.steer).clamp(-2.0 * DT, 2.0 * DT);

        // against the way it goes, the pedal brakes
        let pedal = drive.throttle;
        let braking = if (pedal > 0.0 && speed < -0.8) || (pedal < 0.0 && speed > 0.8) { pedal.abs() } else { 0.0 };
        let power = if braking > 0.0 { 0.0 } else { pedal.abs() };
        if power > 0.0 && (pedal < 0.0) != (car.gear < 0) {
            (car.gear, car.shifting) = (if pedal < 0.0 { -1 } else { 1 }, SHIFT);
        }
        let ratio = |gear: i8| if gear < 0 { REVERSE } else { GEARS[gear as usize - 1] };
        let wheel = car.form.wheel;
        let turns = |gear: i8| speed.abs() / wheel * ratio(gear) * FINAL * 60.0 / TAU;
        car.shifting = (car.shifting - DT).max(0.0);
        if car.gear > 0 && car.shifting == 0.0 {
            if turns(car.gear) > 4600.0 && car.gear < 5 && power > 0.0 {
                (car.gear, car.shifting) = (car.gear + 1, SHIFT);
            } else if turns(car.gear) < 2000.0 && car.gear > 1 {
                (car.gear, car.shifting) = (car.gear - 1, SHIFT);
            }
        }
        let road = turns(car.gear);
        // the clutch slips at a walk, so the revs rise with the pedal; with nobody in it, it is off
        let running = car.health > 0.0 && car.drowned == 0.0 && (car.seats[0].as_ref().is_some_and(|d| d.seated()) || car.asked != Drive::default());
        car.braking = braking > 0.0 || (drive.handbrake && running);
        // (a bike is walked back on its rider's feet, and slowly)
        let walked = two && car.gear < 0;
        let revs = if running { road.max(IDLE + if walked { 0.0 } else { power * 1600.0 }).min(REDLINE) } else { 0.0 };
        car.rpm += (revs - car.rpm) * 0.2;
        car.load = power;
        let curve = (1.0 - ((car.rpm - 3400.0) / 5200.0).powi(2)).max(0.5);
        let mut force = if car.shifting > 0.0 || road >= REDLINE { 0.0 } else { car.spec.torque * curve * ratio(car.gear) * FINAL * 0.85 / wheel * power };
        if car.gear < 0 {
            force *= if walked && speed < -1.0 { 0.0 } else { -0.6 };
        }
        // hurt, it pulls less; badly hurt, it misses as well; with nothing left it does not go
        let misses = car.health < 0.35 && (frame / 14).wrapping_mul(2654435761) % 100 < 30;
        force *= if running { (0.35 + 0.65 * car.health) * if misses { 0.2 } else { 1.0 } } else { 0.0 };
        // newton seconds a step, at each wheel
        let mut brake = braking * mass * 10.0 * DT / 4.0;
        if power == 0.0 && braking == 0.0 && speed.abs() < 1.0 {
            brake = mass * 4.0 * DT / 4.0;
        }
        let (mut rolling, mut down) = (0.0, 0.0);
        for (w, wheel) in car.control.wheels_mut().iter_mut().enumerate() {
            let (grip, slow, touching) = footing[w];
            if touching {
                (rolling, down) = (rolling + slow, down + 0.25);
            }
            wheel.steering = if w < 2 { car.steer } else { 0.0 };
            (wheel.engine_force, wheel.brake) = (force / 4.0, brake);
            // one that is flat grips badly
            let grip = if wheel.radius < car.form.wheel { grip * 0.45 } else { grip };
            (wheel.friction_slip, wheel.side_friction_stiffness) = (grip, 1.0);
            if drive.handbrake && w >= 2 {
                // the back wheels lock, and slide
                (wheel.engine_force, wheel.brake) = (0.0, mass * 6.0 * DT / 2.0);
                (wheel.friction_slip, wheel.side_friction_stiffness) = (grip * 0.6, 0.45);
            }
        }
        // the air and the ground hold it back
        let resist = (car.form.drag * velocity.length_squared() + rolling * 0.25 * mass * 9.81 * if down > 0.0 { 1.0 } else { 0.0 }) * DT;
        body.apply_impulse(-velocity.normalize_or_zero() * resist.min(velocity.length() * mass * 0.5), true);

        // the wheels stand on what never moves, and on nothing else
        let ground = |_: ColliderHandle, c: &Collider| c.collision_groups().memberships == FIXED;
        let filter = QueryFilter::default().exclude_sensors().predicate(&ground);
        let queries = self.physics.broad_phase.as_query_pipeline_mut(
            self.physics.narrow_phase.query_dispatcher(),
            &mut self.physics.bodies,
            &mut self.physics.colliders,
            filter,
        );
        car.control.update_vehicle(DT, queries);
    }

    /// After the physics step: where the car has got to, and with it its parts and its driver.
    pub(super) fn cars_after(&mut self, input: &Input) {
        for i in 0..self.cars.list.len() {
            let car = &mut self.cars.list[i];
            if car.idle {
                continue;
            }
            let body = &self.physics.bodies[car.body];
            let (pose, velocity, turning) = (*body.position(), body.linvel(), body.angvel().length());
            let ahead = pose.rotation * Vec3::Z;
            car.speed = velocity.dot(ahead);
            // a blow shows as a change of its way that no engine or brake could make in a step,
            // unless it was put somewhere else
            car.push = velocity - car.was.1;
            let moved = car.parked.is_none() && pose.translation.distance(car.was.0) < 1.5;
            car.blow = if moved { car.push.length() } else { 0.0 };
            car.was = (pose.translation, velocity);
            if car.parked.is_none() {
                let wheels = car.control.wheels();
                car.wheels = wheels.iter().filter(|w| w.raycast_info().is_in_contact).count() as u8;
                let side = wheels
                    .iter()
                    .filter(|w| w.raycast_info().is_in_contact)
                    .map(|w| body.velocity_at_point(w.raycast_info().contact_point_ws).dot(w.axle()).abs())
                    .fold(0.0, f32::max);
                let locked = if car.drive.handbrake && car.wheels > 2 { ((car.speed.abs() - 2.0) / 5.0).clamp(0.0, 0.8) } else { 0.0 };
                car.skid = ((side - 1.2) / 4.0).clamp(0.0, 1.0).max(locked);
                // left alone and at rest, it stays where it is, however steep that is
                let resting = car.seats[0].is_none() && car.asked == Drive::default() && velocity.length() < 0.25 && turning < 0.2;
                car.still = if resting { car.still + DT } else { 0.0 };
                if car.still > 1.0 {
                    car.parked = Some(pose);
                    let body = &mut self.physics.bodies[car.body];
                    body.set_body_type(RigidBodyType::KinematicPositionBased, true);
                    body.set_linvel(Vec3::ZERO, false);
                    body.set_angvel(Vec3::ZERO, false);
                    (car.speed, car.skid, car.rpm) = (0.0, 0.0, 0.0);
                }
            }
            if car.form.two {
                self.leaned(i, moved);
            }
            for k in 0..4 {
                let car = &mut self.cars.list[i];
                let Some(rider) = &mut car.seats[k] else { continue };
                rider.time += DT;
                if !rider.seated() {
                    self.step_in(i, k);
                    continue;
                }
                if rider.walker == "player" {
                    // the camera comes round behind it as it goes, unless it has just been turned
                    car.looked = if input.turn != 0.0 || input.look != 0.0 { 0.0 } else { car.looked + DT };
                    if car.looked > 1.2 && car.speed > 2.0 {
                        let off = wrapped(yaw_of(pose.rotation) - self.camera.yaw);
                        self.camera.yaw += off * (car.speed.min(12.0) / 5.0 * DT).min(1.0);
                    }
                }
                if rider.haul.is_some() {
                    self.hauling(i, k);
                    continue;
                }
                // the door comes open, and they step out
                if rider.leaving && car.speed.abs() < 0.6 {
                    let out = rider.out.unwrap_or(if car.form.two { ALIGHT } else { 0.0 }) + DT;
                    (rider.out, rider.door) = (Some(out), k);
                    if out >= ALIGHT + CLIMB {
                        self.leave(i, k);
                        continue;
                    }
                }
                self.place_rider(i, k);
            }
            self.carry_boot(i);
        }
        for i in 0..self.cars.list.len() {
            if self.cars.list[i].idle {
                continue;
            }
            self.doors_and_lights(i);
            self.keep_off_doors(i);
            self.car_harm(i);
            self.crashed(i);
            self.car_sounds(i);
        }
        self.car_smoke();
        self.place_parts();
    }

    fn place_parts(&mut self) {
        for car in self.cars.list.iter().filter(|c| !c.idle) {
            for thing in self.things.iter_mut().filter(|t| t.body == car.body) {
                if let Some(&(_, part)) = car.parts.iter().find(|p| p.0 == thing.name) {
                    thing.local = car.local(part);
                    thing.hidden = car.form.two && !car.shown(part);
                }
            }
        }
    }

    /// What a script reads of a car.
    pub(super) fn car_value(&self, name: &str, what: &str) -> Option<f32> {
        if what == "driving" {
            return self.walker(name).map(|_| self.riding(name).is_some() as u8 as f32);
        }
        if what == "hauled" {
            return self.walker(name).map(|_| self.sat(name).map_or(0.0, |(i, k)| self.sat_at(i, k).2));
        }
        let car = &self.cars.list[self.car_index(name)?];
        Some(match what {
            "speed" => car.speed,
            "rpm" => car.rpm,
            "health" => (car.health * 100.0).ceil(),
            "gear" => car.gear as f32,
            "occupied" => car.seats[0].is_some() as u8 as f32,
            "riders" => car.seats.iter().flatten().count() as f32,
            "boot" => car.boot.len() as f32,
            "lights" => car.lamps[0] as u8 as f32,
            "brake" => car.lamps[2] as u8 as f32,
            "reversing" => car.lamps[3] as u8 as f32,
            "horn" => car.drive.horn as u8 as f32,
            door if door.starts_with("door_") => car.doors[DOOR_NAMES.iter().position(|&d| d == &door[5..])?],
            "wheels" => car.wheels as f32,
            "skid" => car.skid,
            "steer" => car.steer.to_degrees(),
            "parked" => car.parked.is_some() as u8 as f32,
            "lean" => car.lean.to_degrees(),
            "down" => car.down as u8 as f32,
            "road" => {
                let at = self.physics.bodies[car.body].translation();
                self.terrain.as_ref().is_some_and(|t| t.road_under(at.x, at.z).is_some()) as u8 as f32
            }
            "facing" => yaw_of(*self.physics.bodies[car.body].rotation()).to_degrees(),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Flat ground, rising at `slope` from z = 10 on, with a car at the start facing +Z and the
    /// player at its door.
    fn road(slope: f32) -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(128, 2.0, move |_, z| (z - 10.0).max(0.0) * slope));
        world.add_player(Vec3::new(2.0, 0.0, 0.0), 0.0);
        world.add_car("car", Car::default(), Vec3::ZERO, 0.0);
        play(&mut world, Input::default(), 90);
        world
    }

    fn play(world: &mut World, input: Input, frames: u32) {
        for _ in 0..frames {
            world.step(&input);
        }
    }

    #[test]
    fn a_car_is_drawn_as_a_game_has_it_and_its_parts_still_do_what_they_did() {
        let mut world = road(0.0);
        let own = world.add_mesh(Mesh::cuboid(Vec3::new(0.05, 0.3, 0.3), [1.0; 3]));
        let mut told = Vec::new();
        assert!(!world.dress_car("cart", |_, _, _| None));
        assert!(world.dress_car("car", |_, part, was| {
            told.push(part.to_string());
            match part {
                "" => None,
                "door_fl" | "beams" => Some(own),
                "wheel_fl" => Some(was),
                _ => None,
            }
        }));
        assert!(["", "glass_fl", "door_back", "wheel_rr", "tail_lit", "helm"].iter().all(|p| told.contains(&p.to_string())), "{told:?}");
        let left: Vec<&str> = world.things.iter().map(|t| t.name.as_str()).filter(|n| n.starts_with("car")).collect();
        assert_eq!(left.len(), 4, "the body is always there: {left:?}");
        assert_eq!(world.thing_mesh("car_door_fl"), Some(own));
        let place = |world: &World, name: &str| world.things.iter().find(|t| t.name == name).unwrap().local;
        let shut = place(&world, "car_door_fl");
        assert!(world.open_door("car", "fl", true) && place(&world, "car_beams").x_axis.length() == 0.0);
        world.headlights("car", Some(true));
        play(&mut world, Input::default(), 60);
        let open = place(&world, "car_door_fl");
        assert!(open.x_axis.dot(shut.x_axis) < 0.7 && place(&world, "car_beams").x_axis.length() > 0.9, "it swings, and the lamps light");
        world.damage_car("car", world.car("car").unwrap().at * Vec3::new(0.0, 0.0, 2.0), 20.0);
        assert!(world.repair_car("car") && world.remove_thing("car"));
    }

    fn tap(world: &mut World, key: &str) {
        world.keys_new.insert(key.into());
        play(world, Input::default(), 1);
    }

    fn get(world: &World, name: &str) -> f32 {
        world.value(name).unwrap_or_else(|| panic!("no {name}"))
    }

    const GO: Input = Input { forward: 1.0, right: 0.0, run: false, jump: false, dive: false, turn: 0.0, look: 0.0 };

    #[test]
    fn it_stands_on_its_wheels_and_is_parked() {
        let world = road(0.0);
        assert_eq!(get(&world, "car.parked"), 1.0);
        assert_eq!(get(&world, "car.wheels"), 4.0);
        // its middle rides where it was built to
        assert!((get(&world, "car.y") - RIDE).abs() < 0.05, "{}", get(&world, "car.y"));
        assert!(world.clips.is_empty());
    }

    #[test]
    fn its_wheels_are_there_when_the_ground_was_felt_before_the_first_step() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(64, 2.0, |x, _| 3.0 + x * 0.05));
        // as a game does that puts things where there is room for them
        world.find_solids();
        world.add_car("car", Car::default(), Vec3::new(20.0, 4.0, 30.0), 0.0);
        world.add_bike("bike", Bike::default(), Vec3::new(10.0, 3.5, 30.0), 0.0);
        play(&mut world, Input::default(), 3);
        for (i, thing) in world.things.iter().enumerate() {
            assert!(crate::render::model_of(&world, i).is_finite(), "{} is nowhere", thing.name);
        }
    }

    #[test]
    fn e_gets_in_it_drives_brakes_backs_and_lets_out() {
        let mut world = road(0.0);
        tap(&mut world, "KeyE");
        assert_eq!(get(&world, "player.driving"), 1.0);
        play(&mut world, Input::default(), 60);
        play(&mut world, GO, 240);
        let (z, speed) = (get(&world, "car.z"), get(&world, "car.speed"));
        assert!(z > 20.0 && speed > 12.0 && get(&world, "car.gear") > 1.0, "z {z} speed {speed}");
        // the player rides along
        assert!((get(&world, "player.z") - z).abs() < 0.5);
        // to the right is -X, facing +Z
        play(&mut world, Input { right: 1.0, ..GO }, 60);
        assert!(get(&world, "car.x") < -1.0 && get(&world, "car.facing") < -10.0, "x {}", get(&world, "car.x"));
        // back brakes, then goes backwards
        play(&mut world, Input { forward: -1.0, ..Default::default() }, 300);
        assert!(get(&world, "car.speed") < -2.0 && get(&world, "car.gear") == -1.0, "{}", get(&world, "car.speed"));
        play(&mut world, Input { jump: true, ..Default::default() }, 180);
        assert!(get(&world, "car.speed").abs() < 0.5, "the handbrake: {}", get(&world, "car.speed"));
        tap(&mut world, "KeyE");
        play(&mut world, Input::default(), 150);
        assert_eq!(get(&world, "player.driving"), 0.0);
        assert!(world.walker_motion("player").unwrap().grounded);
        let off = Vec2::new(get(&world, "player.x") - get(&world, "car.x"), get(&world, "player.z") - get(&world, "car.z")).length();
        assert!((1.2..3.5).contains(&off), "out beside it: {off}");
        assert_eq!(get(&world, "car.parked"), 1.0);
        assert!(world.clips.is_empty(), "{:?}", world.clips);
    }

    #[test]
    fn it_climbs_a_hill_and_stays_where_it_is_left_on_it() {
        let mut world = road(0.45);
        world.get_in("car", "player");
        play(&mut world, GO, 360);
        assert!(get(&world, "car.y") > 10.0, "{}", get(&world, "car.y"));
        play(&mut world, Input { jump: true, ..Default::default() }, 120);
        world.get_out("player");
        play(&mut world, Input::default(), 180);
        let z = get(&world, "car.z");
        play(&mut world, Input::default(), 300);
        assert!((get(&world, "car.z") - z).abs() < 0.01, "it rolled {}", get(&world, "car.z") - z);
    }

    /// A beast as a game has one: a mesh with bones, stood across the road and moved by hand.
    fn cow(world: &mut World, kilos: f32, at: Vec3, yaw: f32) {
        let mut mesh = crate::Mesh::cuboid(Vec3::new(0.3, 0.4, 1.0), [0.5; 3]);
        mesh.pulled = vec![Pulled { bones: [0; 4], weights: [1.0, 0.0, 0.0, 0.0], hair: 0.0 }; mesh.vertices.len()].into();
        let mesh = world.add_mesh(mesh);
        world.add_prop("cow", mesh, at, ColliderBuilder::cuboid(0.3, 0.45, 1.0).translation(Vec3::Y * 0.7).mass(kilos));
        world.pin("cow", true);
        world.move_thing("cow", Pose::from_parts(at, Quat::from_rotation_y(yaw)));
    }

    /// Drive at whatever stands 14 m off, throwing what it strikes: the hit, how it went and what of
    /// its speed the car kept.
    fn run_down(world: &mut World, who: &str, speed: f32) -> (CarHit, Tumble, f32) {
        let mut met = None;
        for _ in 0..900 {
            let going = get(world, "car.speed");
            world.drive("car", Drive { throttle: if met.is_none() && going < speed { 0.7 } else { 0.0 }, handbrake: met.is_some(), ..Default::default() });
            world.step(&Input::default());
            if let Some(hit) = world.car_hits().iter().find(|h| h.what == who).cloned().filter(|_| met.is_none()) {
                assert!(hit.throw != Vec3::ZERO, "only shoved at {}", hit.speed);
                world.tumble(who, hit.throw);
                met = Some((hit, world.car("car").unwrap().speed / going));
            }
            if let (Some((hit, kept)), Some(t)) = (&met, world.tumbling(who)) {
                let p = t.at.translation;
                assert!(p.y > world.height_at(p.x, p.z).unwrap() - 0.3, "under the ground at {p}");
                if t.still > 0.3 {
                    return (hit.clone(), t, *kept);
                }
            }
        }
        panic!("{who} was not struck or never came to rest");
    }

    #[test]
    fn who_is_run_into_is_thrown_the_way_the_car_was_going() {
        let mut world = road(0.0);
        world.add_walker("anna", Vec3::new(0.3, 0.0, 14.0), 0.0);
        let (hit, t, kept) = run_down(&mut world, "anna", 8.0);
        assert!(hit.throw.z > hit.way.z && hit.throw.y > 0.5, "{:?} after {:?}", hit.throw, hit.way);
        // well down the road, flat, and not in the car
        assert!(t.at.translation.z > 17.5 && (t.at.rotation * Vec3::Y).y.abs() < 0.4, "{t:?}");
        assert!(kept > 0.85, "{kept}");
        assert!(get(&world, "heard.car.thump") == 1.0 && get(&world, "heard.car.crash") == 0.0 && get(&world, "heard.car.bump") == 0.0);
    }

    #[test]
    fn a_beast_is_met_at_its_nose_thrown_and_stood_up_again() {
        for yaw in [0.0, PI / 2.0] {
            let mut world = road(0.0);
            cow(&mut world, 450.0, Vec3::new(0.2, 0.0, 14.0), yaw);
            let (hit, t, kept) = run_down(&mut world, "cow", 8.0);
            assert!(t.at.translation.z > 15.0, "{t:?}");
            // a heavy one takes some of its speed and is no wall
            assert!((0.6..0.95).contains(&kept) && hit.throw.z < hit.way.z * 1.2, "{kept} {:?}", hit.throw);
            assert!(get(&world, "heard.car.thump") == 1.0 && get(&world, "heard.car.crash") == 0.0, "yaw {yaw}");
            assert!(world.car("car").unwrap().health > 0.9);
            world.move_thing("cow", Pose::from_translation(t.at.translation.with_y(0.0)));
            assert!(world.tumbling("cow").is_none());
            let z = get(&world, "cow.z");
            play(&mut world, Input::default(), 60);
            assert_eq!(get(&world, "cow.z"), z, "pinned again");
        }
    }

    #[test]
    fn at_a_crawl_nobody_is_thrown() {
        let mut world = road(0.0);
        world.add_walker("anna", Vec3::new(0.3, 0.0, 6.0), 0.0);
        let mut met = false;
        for _ in 0..400 {
            let slow = get(&world, "car.speed") < 2.2;
            world.drive("car", Drive { throttle: if slow { 0.4 } else { 0.0 }, ..Default::default() });
            world.step(&Input::default());
            for hit in world.car_hits() {
                met |= hit.what == "anna";
                assert_eq!(hit.throw, Vec3::ZERO);
            }
        }
        assert!(met && get(&world, "anna.x") > 0.8);
    }

    #[test]
    fn a_car_that_stands_strikes_nobody_who_runs_into_it() {
        let mut world = road(0.0);
        world.move_thing("player", Pose::from_parts(Vec3::new(0.2, 0.0, 9.0), Quat::from_rotation_y(PI)));
        world.camera.yaw = PI;
        let mut fastest = 0.0_f32;
        for _ in 0..150 {
            world.step(&Input { run: true, ..GO });
            fastest = fastest.max(world.player_motion().unwrap().speed);
            assert!(world.car_hits().is_empty());
        }
        assert!(fastest > 3.5 && get(&world, "player.z") < 4.0, "{fastest} {}", get(&world, "player.z"));
    }

    #[test]
    fn people_and_loose_things_in_its_way_are_knocked_out_of_it() {
        let mut world = road(0.0);
        world.add_walker("anna", Vec3::new(0.3, 0.0, 14.0), 0.0);
        world.add_box("crate", Vec3::new(-0.3, 0.42, 26.0), Vec3::splat(0.4), [0.5; 3], true);
        world.drive("car", Drive { throttle: 1.0, ..Default::default() });
        let mut struck = Vec::new();
        for _ in 0..300 {
            world.step(&Input::default());
            struck.extend(world.car_hits().iter().map(|h| (h.what.clone(), h.speed)));
        }
        assert!(struck.iter().any(|(who, speed)| who == "anna" && *speed > 4.0), "{struck:?}");
        assert!(struck.iter().any(|(what, _)| what == "crate"), "{struck:?}");
        // both are out of its way, and it drove on
        assert!(get(&world, "anna.x") > 1.2 && get(&world, "car.z") > 40.0, "anna {} car {}", get(&world, "anna.x"), get(&world, "car.z"));
        assert!(world.clips.is_empty(), "{:?}", world.clips);
    }

    #[test]
    fn a_car_driven_into_deep_water_stops_there_and_its_driver_has_no_air() {
        let mut world = World::new();
        // down a ramp into three metres of water
        world.set_terrain(Terrain::from_fn(128, 2.0, |_, z| -(z - 20.0).clamp(0.0, 30.0) * 0.12));
        world.add_water(-0.4, 200.0);
        world.add_player(Vec3::new(2.0, 0.0, 0.0), 0.0);
        world.add_car("car", Car::default(), Vec3::ZERO, 0.0);
        play(&mut world, Input::default(), 90);
        world.get_in("car", "player");
        play(&mut world, Input::default(), 60);
        assert!(!world.is_stalled("car") && !world.mouth_under("player"));
        let gas = Input { forward: 1.0, ..Default::default() };
        play(&mut world, gas, 120);
        assert!(!world.is_stalled("car") && get(&world, "car.speed") > 1.0, "through the shallows it goes");
        // two metres down
        world.move_thing("car", Pose::from_translation(Vec3::new(0.0, -1.5, 39.0)));
        play(&mut world, gas, 90);
        assert!(world.is_stalled("car") && get(&world, "car.rpm") < 1.0, "it stops: {}", get(&world, "car.rpm"));
        let there = get(&world, "car.z");
        play(&mut world, gas, 300);
        assert!((get(&world, "car.z") - there).abs() < 1.0, "and does not go on: {there} {}", get(&world, "car.z"));
        // further down it is over their head; out on the road again they breathe, and it goes once dry
        world.move_thing("car", Pose::from_translation(Vec3::new(0.0, -2.9, 46.0)));
        play(&mut world, Input::default(), 30);
        assert!(world.mouth_under("player"));
        world.move_thing("car", Pose::from_translation(Vec3::new(0.0, 0.8, 0.0)));
        play(&mut world, Input::default(), 60);
        assert!(!world.mouth_under("player") && world.is_stalled("car"));
        play(&mut world, Input::default(), 180);
        assert!(!world.is_stalled("car"));
        play(&mut world, gas, 120);
        assert!(get(&world, "car.speed") > 1.0);
    }

    #[test]
    fn a_driver_put_somewhere_else_is_out_of_the_car() {
        let mut world = road(0.0);
        world.get_in("car", "player");
        assert!(world.exit_spot("player").unwrap().distance(Vec3::ZERO) < 3.5);
        world.move_thing("player", Pose::from_translation(Vec3::new(5.0, 0.0, 5.0)));
        play(&mut world, Input::default(), 30);
        assert_eq!(get(&world, "player.driving"), 0.0);
        assert!((get(&world, "player.x") - 5.0).abs() < 0.1 && world.walker_motion("player").unwrap().grounded);
    }

    #[test]
    fn it_is_driven_without_a_driver_and_removed_whole() {
        let mut world = road(0.0);
        world.drive("car", Drive { throttle: 1.0, ..Default::default() });
        play(&mut world, Input::default(), 120);
        assert!(get(&world, "car.speed") > 5.0);
        let things = world.things.len();
        assert!(world.remove_thing("car"));
        assert!(world.car("car").is_none() && world.things.len() < things - 10);
        play(&mut world, Input::default(), 10);
    }

    #[test]
    fn one_boards_by_the_door_and_the_doors_swing_and_shut() {
        let mut world = road(0.0);
        tap(&mut world, "KeyE");
        assert!(world.seat("player").is_none(), "not sat down yet");
        play(&mut world, Input::default(), 20);
        assert!(get(&world, "car.door_fl") > 0.5);
        // over the sill and down into the seat by degrees, and the car goes nowhere meanwhile
        play(&mut world, GO, 40);
        assert!(world.seat("player").is_some_and(|s| s.hauled > 0.1 && s.hauled < 0.9), "climbing in");
        assert!(get(&world, "car.speed").abs() < 0.1);
        play(&mut world, Input::default(), 80);
        assert!(world.seat("player").is_some_and(|s| s.driving && s.hauled == 0.0) && get(&world, "car.door_fl") == 0.0);
        tap(&mut world, "KeyE");
        play(&mut world, Input::default(), 10);
        assert!(get(&world, "car.door_fl") > 0.0 && get(&world, "player.driving") == 1.0, "the door first");
        play(&mut world, Input::default(), 40);
        assert!(world.seat("player").is_some_and(|s| s.hauled > 0.1 && s.hauled < 0.9), "climbing out");
        play(&mut world, Input::default(), 60);
        assert!(get(&world, "player.driving") == 0.0 && get(&world, "car.door_fl") == 0.0);
        assert!(world.door_near("player").is_some_and(|(car, door, open)| car == "car" && door == "fl" && !open));
        for door in ["fl", "fr", "rl", "rr", "back"] {
            assert!(world.open_door("car", door, true));
            play(&mut world, Input::default(), 30);
            assert_eq!(get(&world, &format!("car.door_{door}")), 1.0);
            world.open_door("car", door, false);
            play(&mut world, Input::default(), 30);
            assert_eq!(get(&world, &format!("car.door_{door}")), 0.0);
        }
        assert!(world.clips.is_empty(), "{:?}", world.clips);
    }

    #[test]
    fn one_outside_hauls_the_driver_out_by_an_open_door_only() {
        let mut world = road(0.0);
        world.add_walker("anna", Vec3::new(3.0, 0.0, 3.0), 0.0);
        world.get_in("car", "player");
        play(&mut world, Input::default(), 90);
        let (spot, facing) = world.at_their_door("player").unwrap();
        assert!(spot.x > 1.1 && facing < -1.0, "the driver's side: {spot}, {facing}");
        // not through a shut door, nor from where they stand
        world.move_thing("anna", Pose::from_parts(spot, Quat::from_rotation_y(facing)));
        play(&mut world, Input::default(), 5);
        assert!(!world.haul_out("player", "anna"), "through a shut door");
        world.open_door("car", "fl", true);
        play(&mut world, Input::default(), 30);
        world.move_thing("anna", Pose::from_translation(Vec3::new(4.0, 0.0, 0.0)));
        assert!(!world.haul_out("player", "anna"), "from over there");
        world.move_thing("anna", Pose::from_parts(spot, Quat::from_rotation_y(facing)));
        play(&mut world, Input::default(), 5);
        // driving off early shakes the hold, and they stay at the wheel
        assert!(world.haul_out("player", "anna"));
        // (an arm in at the door does not move the car aside as it rolls)
        let anna = world.walkers.iter().position(|w| w.name == "anna").unwrap();
        world.walkers[anna].soft = vec![(Vec3::Y * 0.4, Vec3::new(-0.6, 0.3, 0.0), 0.05)];
        let aside = get(&world, "car.x");
        play(&mut world, GO, 50);
        world.walkers[anna].soft.clear();
        assert!((get(&world, "car.x") - aside).abs() < 0.05, "from {aside} to {}", get(&world, "car.x"));
        assert!(get(&world, "player.driving") == 1.0 && get(&world, "player.hauled") == 0.0 && get(&world, "car.speed") > 1.0);
        play(&mut world, Input { jump: true, ..Default::default() }, 240);
        // held still, they come out bit by bit: no leap, and the car does not go
        let (spot, facing) = world.at_their_door("player").unwrap();
        world.move_thing("anna", Pose::from_parts(spot, Quat::from_rotation_y(facing)));
        play(&mut world, Input::default(), 5);
        assert!(world.haul_out("player", "anna"));
        let at = |world: &World| world.walker_motion("player").unwrap().feet;
        let (mut was, mut furthest, start) = (at(&world), 0.0f32, get(&world, "car.z"));
        for frame in 0..130 {
            play(&mut world, if frame > 60 { GO } else { Input::default() }, 1);
            furthest = furthest.max(at(&world).distance(was));
            was = at(&world);
        }
        assert!(get(&world, "player.driving") == 0.0 && furthest < 0.08, "a step of {furthest}");
        let (me, car) = (at(&world), world.car("car").unwrap().at.translation);
        assert!(me.x - car.x > 1.2 && me.y.abs() < 0.1, "stood outside their door: {me} of {car}");
        assert!((get(&world, "car.z") - start).abs() < 1.0, "it went off with them half out");
        assert!(world.walker_motion("anna").unwrap().feet.distance(me) > 0.4);
        assert!(world.walker_motion("player").unwrap().grounded && world.walker_motion("anna").unwrap().grounded);
        assert!(world.clips.is_empty(), "{:?}", world.clips);
    }

    #[test]
    fn others_ride_with_the_driver_and_get_out() {
        let mut world = road(0.0);
        world.add_walker("anna", Vec3::new(-2.0, 0.0, 0.0), 0.0);
        world.add_walker("ben", Vec3::new(2.0, 0.0, -1.3), 0.0);
        play(&mut world, Input::default(), 10);
        assert!(world.get_in("car", "player"));
        assert!(world.ride("car", "anna") && world.ride("car", "ben"));
        assert!(!world.ride("car", "anna"), "in already");
        play(&mut world, Input::default(), 60);
        play(&mut world, GO, 120);
        assert_eq!(world.riders("car"), ["player", "anna", "ben"]);
        assert!(get(&world, "car.z") > 5.0 && (get(&world, "anna.z") - get(&world, "car.z")).abs() < 1.5);
        assert!(world.seat("anna").is_some_and(|s| !s.driving));
        // they stay in until it has stopped
        world.get_out("anna");
        world.get_out("player");
        world.get_out("ben");
        play(&mut world, Input::default(), 300);
        assert!(world.riders("car").is_empty(), "{:?}", world.riders("car"));
        for who in ["player", "anna", "ben"] {
            assert!(world.walker_motion(who).unwrap().grounded, "{who}");
        }
        assert!(world.clips.is_empty(), "{:?}", world.clips);
    }

    #[test]
    fn things_ride_in_the_boot_and_people_never_do() {
        let mut world = road(0.0);
        world.add_box("crate", Vec3::new(0.0, 0.3, -4.0), Vec3::splat(0.25), [0.5; 3], true);
        world.add_walker("anna", Vec3::new(-2.0, 0.0, 0.0), 0.0);
        play(&mut world, Input::default(), 30);
        for living in ["anna", "player", "car", "car_wheel_fl", "nothing"] {
            assert!(!world.load_boot("car", living), "{living}");
        }
        assert!(world.load_boot("car", "crate"));
        assert_eq!(world.stowed("car"), ["crate"]);
        world.drive("car", Drive { throttle: 1.0, ..Default::default() });
        play(&mut world, Input::default(), 180);
        assert!(get(&world, "car.z") > 15.0 && (get(&world, "car.z") - get(&world, "crate.z") - 1.6).abs() < 0.6, "it went along");
        world.drive("car", Drive { handbrake: true, ..Default::default() });
        play(&mut world, Input::default(), 240);
        world.drive("car", Drive::default());
        play(&mut world, Input::default(), 90);
        assert_eq!(world.unload_boot("car").as_deref(), Some("crate"));
        play(&mut world, Input::default(), 90);
        assert!(get(&world, "car.boot") == 0.0 && get(&world, "car.z") - get(&world, "crate.z") > 2.3, "out behind");
        assert!(get(&world, "crate.y") < 0.6, "on the ground: {}", get(&world, "crate.y"));
        // and lifted out into one's hands by one who stands at the back
        world.load_boot("car", "crate");
        assert!(world.take_from_boot("car", "player").is_none(), "from across the field");
        let back = Vec3::new(get(&world, "car.x"), 0.0, get(&world, "car.z") - 2.9);
        world.move_thing("player", Pose::from_translation(back));
        play(&mut world, Input::default(), 20);
        assert_eq!(world.take_from_boot("car", "player").as_deref(), Some("crate"));
        play(&mut world, Input::default(), 90);
        assert_eq!(world.holding("player"), Some("crate"));
        assert!(world.load_boot("car", "crate") && world.holding("player").is_none());
        assert!(world.remove_thing("car") && world.thing_pose("crate").is_some());
        play(&mut world, Input::default(), 60);
    }

    #[test]
    fn its_lamps_show_what_it_does_and_its_horn_sounds() {
        let mut world = road(0.0);
        world.get_in("car", "player");
        play(&mut world, Input::default(), 60);
        assert_eq!(get(&world, "car.lights"), 0.0);
        world.hour = Some(22.0);
        play(&mut world, Input::default(), 2);
        assert_eq!(get(&world, "car.lights"), 1.0, "on by themselves at night");
        tap(&mut world, "KeyL");
        play(&mut world, Input::default(), 1);
        assert_eq!(get(&world, "car.lights"), 0.0);
        tap(&mut world, "KeyL");
        play(&mut world, Input::default(), 1);
        assert_eq!(get(&world, "car.lights"), 1.0);
        play(&mut world, GO, 90);
        assert_eq!(get(&world, "car.brake"), 0.0);
        play(&mut world, Input { forward: -1.0, ..Default::default() }, 5);
        assert_eq!(get(&world, "car.brake"), 1.0);
        play(&mut world, Input { forward: -1.0, ..Default::default() }, 240);
        assert_eq!(get(&world, "car.reversing"), 1.0);
        assert!(world.honk("car"));
        play(&mut world, Input::default(), 2);
        assert!(get(&world, "car.horn") == 1.0 && world.car("car").unwrap().horn);
        play(&mut world, Input::default(), 60);
        assert_eq!(get(&world, "car.horn"), 0.0);
    }
}
