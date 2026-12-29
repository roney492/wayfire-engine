//! A bike: what a car is, on two wheels. `world.add_bike("bike", Bike::default(), feet, yaw)` is all a
//! game needs: it is got on and off, ridden, heard, lit and hurt by the same keys and calls as a car.
//!
//! It leans into its bends and is balanced on a slope, rests on a stand when nobody is on it, and in a
//! hard crash its rider comes off (`World::thrown`, for the game to `tumble` them) and it slides on its
//! side until `set_upright` stands it up. `World::astride` says where a rider's hands, seat and feet go.
//! A script reads `bike.lean` (degrees, to the left positive) and `bike.down` besides what a car has.

use super::*;

/// Of bike.shape, from the ground under its middle: the point the front turns about and how far that line
/// leans back, the top of the saddle, the middle of the left grip and the way it goes outward, the left
/// foot's rest, and the middle of a wheel.
const HEAD: Vec3 = Vec3::new(0.0, 0.95, 0.32);
const RAKE: f32 = 0.471;
const SADDLE: Vec3 = Vec3::new(0.0, 0.8, -0.2);
const GRIP: Vec3 = Vec3::new(0.311, 1.042, 0.2255);
const GRIP_WAY: Vec3 = Vec3::new(0.857, -0.07, -0.511);
const REST: Vec3 = Vec3::new(0.21, 0.3, 0.02);
const BASE: f32 = 0.68;
const WHEEL: f32 = 0.31;
/// Half as thick as a tyre: it rolls over from side to side about the middle of that.
const TYRE: f32 = 0.05;

/// How far it leans on its stand, on its rider's foot, and in a bend at the most.
const ON_STAND: f32 = 0.17;
const ON_FOOT: f32 = 0.07;
const MOST: f32 = 0.8;
/// How high the head of its rider is, from the line it leans about.
const HEAD_AT: f32 = 1.6;
/// How upright it still is when it counts as fallen.
const LIES: f32 = 0.5;
/// How much of its way it loses all at once, m/s, that has its rider off, and what counts as at once: the share of a
/// blow that is still felt a step later.
const FALLS: f32 = 5.0;
const FELT: f32 = 0.75;

pub(super) static BIKE: Form = Form {
    two: true,
    wheel: WHEEL,
    // It stands on four, close together and with its weight low between them, so that the physics never has to
    // balance it: what is seen, and who is on it, leans.
    wheels: [[0.2, BASE], [-0.2, BASE], [0.2, -BASE], [-0.2, -BASE]],
    stiff: 45.0,
    sag: 0.0545,
    half: Vec2::new(0.36, 1.0),
    hulls,
    skirt: [Vec3::new(-0.12, 0.1, -0.95), Vec3::new(0.12, 0.4, 0.95)],
    weight: Vec3::new(0.0, 0.14 - RIDE, 0.0),
    inertia: Vec3::new(0.4, 0.4, 0.1),
    drag: 0.4,
    intake: Vec3::new(0.0, 0.62 - RIDE, 0.0),
    mouth: 1.5 - RIDE,
    lamp: Vec3::new(0.0, 0.9 - RIDE, 0.6),
};

/// Where a bike turns and is held: of the engine's own at first, and else as the model has it that a game draws one as
/// (`World::dress_car`). From the ground under its middle, +Z forward; what there are two of are the left one.
#[derive(Clone, Copy, Debug)]
pub struct Fit {
    /// The point the front turns about, and how far that line leans back, radians.
    pub head: Vec3,
    pub rake: f32,
    /// The top of the saddle.
    pub saddle: Vec3,
    /// The middle of a grip, and the way it goes outward.
    pub grip: Vec3,
    pub along: Vec3,
    /// The top of the rest for a foot.
    pub rest: Vec3,
}

impl Default for Fit {
    fn default() -> Fit {
        Fit { head: HEAD, rake: RAKE, saddle: SADDLE, grip: GRIP, along: GRIP_WAY, rest: REST }
    }
}

/// What a bike is made to be, for `World::add_bike`.
#[derive(Clone, Copy)]
pub struct Bike {
    /// Its paint, linear red, green and blue.
    pub color: [f32; 3],
    /// Kilograms, its rider among them.
    pub mass: f32,
    /// Newton metres at the engine, at the most.
    pub torque: f32,
    pub fit: Fit,
}

impl Default for Bike {
    fn default() -> Bike {
        Bike { color: [0.25, 0.015, 0.012], mass: 230.0, torque: 36.0, fit: Fit::default() }
    }
}

/// Where somebody is who is on a bike, for a game that poses them. What there are two of are the left one,
/// then the right.
#[derive(Clone, Copy, Debug)]
pub struct Astride {
    /// Under them: between the wheels while they ride, on the ground beside it as they get on or off.
    pub floor: Vec3,
    pub facing: f32,
    /// How the bike is turned, tipped and leaned.
    pub turn: Quat,
    /// The top of the saddle, where they sit.
    pub saddle: Vec3,
    /// The middle of each grip and the way it goes from the middle of the bike, turned as the bars are.
    pub grips: [Vec3; 2],
    pub along: [Vec3; 2],
    /// The tops of the rests for the feet.
    pub rests: [Vec3; 2],
    /// How far off it they are: 0 sat to 1 stood beside it, and which side that is, 1 the left and -1 the right.
    pub off: f32,
    pub side: f32,
}

impl Astride {
    /// The same as somebody in a car is told of, `turned` being how far the bars are.
    pub(super) fn seat(&self, turned: f32) -> Seat {
        let [left, right] = self.grips;
        Seat {
            floor: self.floor,
            facing: self.facing,
            turn: self.turn,
            helm: (left + right) * 0.5,
            left: (left - right).normalize_or(self.turn * Vec3::X),
            up: self.turn * Vec3::Y,
            helm_radius: left.distance(right) * 0.5,
            turned,
            driving: true,
            hauled: self.off,
        }
    }
}

/// Somebody who has come off a bike, from `World::thrown`. They stand where they sat, and are for the game to
/// send off at `way`, by `World::tumble`.
#[derive(Clone, Debug)]
pub struct Thrown {
    pub bike: String,
    pub who: String,
    pub way: Vec3,
}

/// Where one stands to get on, by its left or its right.
pub(super) fn beside(k: usize) -> Vec3 {
    Vec3::new(side(k) * 0.7, 0.0, -0.15)
}

/// How far the front can be turned at this speed: to a bend its tyres hold, and that can be leaned to.
pub(super) fn most_steer(speed: f32, grip: f32) -> f32 {
    let pull = (grip * 0.75).min(0.95) * 9.81;
    (2.0 * BASE * pull / (speed * speed).max(0.1)).min(0.6)
}

fn hulls() -> [Vec<Vec3>; 2] {
    let both = |points: &[[f32; 2]], half: f32| points.iter().flat_map(|&[z, y]| [half, -half].map(|x| Vec3::new(x, y - RIDE, z))).collect();
    [
        both(&[[-0.98, 0.32], [-0.6, 0.24], [0.6, 0.24], [0.98, 0.32], [0.9, 0.55], [-1.0, 0.6]], 0.09),
        both(&[[-0.6, 0.5], [0.35, 0.5], [0.4, 0.92], [0.1, 0.95], [-0.62, 0.78]], 0.13),
    ]
}

fn matrix(at: Pose) -> Mat4 {
    Mat4::from_rotation_translation(at.rotation, at.translation)
}

impl Driven {
    /// How it leans over the line its tyres stand on, in the terms of its body.
    pub(super) fn tilt(&self) -> Pose {
        let foot = Vec3::Y * (TYRE - RIDE);
        let turn = Quat::from_rotation_z(-self.lean);
        Pose::from_parts(foot - turn * foot, turn)
    }

    /// The ground under its middle, which its model is measured from, leaned with it.
    fn stands(&self) -> Pose {
        self.tilt() * Pose::from_translation(Vec3::NEG_Y * RIDE)
    }

    /// The point its front turns about, turned as that is.
    fn steered(&self) -> Pose {
        let about = Vec3::new(0.0, self.fit.rake.cos(), -self.fit.rake.sin());
        self.stands() * Pose::from_parts(self.fit.head, Quat::from_axis_angle(about, self.steer))
    }

    pub(super) fn bike_local(&self, part: Part) -> Mat4 {
        matrix(match part {
            Part::Fork | Part::Lamp(0) => self.steered(),
            Part::Wheel(w) => {
                // up and down as the springs of its pair are pressed
                let wheels = self.control.wheels();
                let high = |w: usize| {
                    let long = wheels[w].raycast_info().suspension_length;
                    wheels[w].chassis_connection_point_cs.y - if long == 0.0 { super::REST - self.form.sag } else { long }
                };
                let at = Vec3::new(0.0, (high(w) + high(w ^ 1)) * 0.5 + RIDE, self.form.wheels[w][1]);
                let from = if w < 2 { self.steered() * Pose::from_translation(-self.fit.head) } else { self.stands() };
                from * Pose::from_parts(at, Quat::from_rotation_x(wheels[w].rotation))
            }
            _ => self.stands(),
        })
    }

    pub(super) fn shown(&self, part: Part) -> bool {
        match part {
            Part::Lamp(k) => self.lamps[k],
            Part::Stand => self.seats[0].is_none() && !self.down && self.speed.abs() < 0.5,
            _ => true,
        }
    }
}

impl World {
    /// A bike standing with its wheels on `feet`, its nose the way of `yaw` (zero is +Z). All that is said of
    /// a car goes for it too, but it has no doors, no boot and one seat. Its parts are things named `name`,
    /// `name_fork`, `name_wheel_f` and so on, and all bikes are drawn from the same meshes.
    pub fn add_bike(&mut self, name: &str, bike: Bike, feet: Vec3, yaw: f32) {
        if self.things.iter().any(|t| t.name == name) {
            return self.mistake(format!("add_bike {name}: there is a thing of that name already"));
        }
        if self.cars.bike.is_empty() {
            self.cars.bike = self.bike_meshes();
        }
        let spec = Car { color: bike.color, mass: bike.mass, torque: bike.torque };
        let mut made = self.on_wheels(name, spec, &BIKE, feet, yaw);
        (made.lean, made.fit) = (ON_STAND, bike.fit);
        for (suffix, mesh, part) in self.cars.bike.clone() {
            let thing = if suffix.is_empty() { name.to_string() } else { format!("{name}_{suffix}") };
            // one sits on it, with hands on its grips
            self.allow("through", &thing);
            self.allow("hand", &thing);
            let [r, g, b] = if suffix == "paint" { bike.color } else { [1.0; 3] };
            made.parts.push((thing.clone(), part));
            self.things.push(Thing { name: thing, mesh, look: Look::Plain, body: made.body, local: made.local(part), moved: false, bones: Vec::new(), worn: Default::default(), sway: Default::default(), hidden: !made.shown(part), tint: [r, g, b, 1.0], wave: [0.0; 4] });
        }
        self.cars.list.push(made);
        self.car_sounds_named(name, true);
        self.car_smoke_ready();
    }

    fn bike_meshes(&mut self) -> Vec<(String, usize, Part)> {
        let parts = self.add_shape_text("bike.shape", include_str!("bike.shape")).expect("the bike's model is sound");
        let mut out: Vec<(String, usize, Part)> = Vec::new();
        for made in parts {
            let of: &[(&str, Part)] = match made.name.as_str() {
                "body" => &[("", Part::Still)],
                "fork" => &[("fork", Part::Fork)],
                "wheel" => &[("wheel_f", Part::Wheel(0)), ("wheel_r", Part::Wheel(2))],
                "stand" => &[("stand", Part::Stand)],
                "head_lit" => &[("beams", Part::Lamp(0))],
                "tail_lit" => &[("tail_lit", Part::Lamp(1))],
                "brake_lit" => &[("brake_lit", Part::Lamp(2))],
                _ => &[("paint", Part::Still)],
            };
            for &(suffix, part) in of {
                // a part of two materials is two meshes, the second called after what it is made of
                let suffix = if out.iter().any(|o| o.0 == suffix) { format!("{suffix}_metal").trim_start_matches('_').to_string() } else { suffix.to_string() };
                out.push((suffix, made.mesh, part));
            }
        }
        out
    }

    /// Where this walker is on the bike they ride, once they have begun to get on.
    pub fn astride(&self, walker: &str) -> Option<Astride> {
        let (i, k) = self.sat(walker)?;
        let car = &self.cars.list[i];
        let rider = car.seats[k].as_ref().filter(|r| car.form.two && r.seated())?;
        let body = *self.physics.bodies[car.body].position();
        let (on, bars) = (body * car.stands(), body * car.steered());
        let both = |p: Vec3| [p, p.with_x(-p.x)];
        let (floor, _, off) = self.sat_astride(i);
        Some(Astride {
            floor,
            facing: yaw_of(body.rotation),
            turn: on.rotation,
            saddle: on * car.fit.saddle,
            grips: both(car.fit.grip).map(|p| bars * (p - car.fit.head)),
            along: both(car.fit.along).map(|way| bars.rotation * way),
            rests: both(car.fit.rest).map(|p| on * p),
            off,
            side: side(rider.door),
        })
    }

    /// What `sat_at` says, for a bike: under the saddle, or on the way there from beside it.
    pub(super) fn sat_astride(&self, i: usize) -> (Vec3, f32, f32) {
        let car = &self.cars.list[i];
        let sat = *self.physics.bodies[car.body].position() * car.stands() * car.fit.saddle.with_y(0.0);
        let Some(rider) = car.seats[0].as_ref().filter(|r| r.stood() > 0.0) else { return (sat, 0.0, 0.0) };
        let off = rider.stood();
        let ground = match rider.out {
            Some(_) => self.alight_spot(i, 0).unwrap_or_else(|| self.spot_out(i, 0)),
            None => self.stepped(i, rider.door),
        };
        (sat.lerp(ground, eased(0.1, 0.95, off)), 0.0, off)
    }

    /// After the physics step, for a bike: it leans to the bend it takes, and whoever is on one that is stopped
    /// dead comes off. `moved` is that it got where it is by itself.
    pub(super) fn leaned(&mut self, i: usize, moved: bool) {
        if !moved && self.cars.list[i].parked.is_none() {
            self.settle_down(i);
        }
        let car = &mut self.cars.list[i];
        car.jar = car.jar * FELT + car.blow + car.knock;
        let car = &self.cars.list[i];
        let body = &self.physics.bodies[car.body];
        let (pose, velocity) = (*body.position(), body.linvel());
        let ridden = car.seats[0].as_ref().is_some_and(Rider::seated);
        if !car.down && ((pose.rotation * Vec3::Y).y < LIES || ridden && car.jar > FALLS) {
            return self.lay_over(i, velocity - car.push);
        }
        if car.down {
            let car = &mut self.cars.list[i];
            (car.wheels, car.skid) = (0, (velocity.length() / 6.0).min(0.6));
            return;
        }
        // what it is pressed down by, as it feels it: its weight, and the bend
        let left = (pose.rotation * Vec3::X).with_y(0.0).normalize_or_zero();
        let pull = pose.rotation.inverse() * (Vec3::Y * 9.81 + left * car.speed * body.angvel().y);
        let slow = (1.0 - car.speed.abs() / 1.5).max(0.0);
        let rest = slow * if ridden { ON_FOOT } else { ON_STAND };
        let mut want = pull.x.atan2(pull.y).clamp(-MOST, MOST);
        // and no further than there is room for its rider's head and shoulders, by a wall or beside a car
        if want.abs() > 0.1 {
            let solid = |c: ColliderHandle, other: &Collider| !self.is_walker(c) && other.parent() != Some(car.body);
            let filter = QueryFilter::default().exclude_sensors().predicate(&solid);
            let ray = Ray::new(pose.translation + Vec3::Y * (1.1 - RIDE), left * want.signum());
            if let Some((_, far)) = self.physics.cast_ray(&ray, HEAD_AT + 0.25, true, filter) {
                want = want.signum() * want.abs().min(((far - 0.25) / HEAD_AT).clamp(0.0, 1.0).asin());
            }
        }
        let car = &mut self.cars.list[i];
        want += rest;
        car.lean += (want - car.lean) * (1.0 - (-9.0 * DT).exp());
    }

    /// A bike goes over, and whoever is on it off it, the way they were going.
    pub(super) fn lay_over(&mut self, i: usize, way: Vec3) {
        if self.cars.list[i].down {
            return;
        }
        self.unpark(i);
        if let Some(who) = self.cars.list[i].seats[0].as_ref().map(|r| r.walker.clone()) {
            let (floor, ..) = self.sat_astride(i);
            let facing = yaw_of(*self.physics.bodies[self.cars.list[i].body].rotation());
            self.put_out(i, 0, floor, facing);
            let up = (1.0 + 0.15 * way.length()).min(3.5);
            self.cars.thrown.push(Thrown { bike: self.cars.list[i].name.clone(), who, way: way * 0.85 + Vec3::Y * up });
        }
        self.laid(i, true);
        let car = &mut self.cars.list[i];
        let (tilt, over) = (car.tilt(), if car.lean < 0.0 { -1.0 } else { 1.0 });
        car.lean = 0.0;
        // it goes on from how it leaned, over to that side
        let body = &mut self.physics.bodies[car.body];
        let pose = *body.position() * tilt;
        body.set_position(pose, true);
        body.set_angvel(body.angvel() * 0.3 - pose.rotation * Vec3::Z * (over * 2.8), true);
    }

    /// Lying, its weight is where a bike's is, and not down between the wheels that hold it up.
    pub(super) fn laid(&mut self, i: usize, down: bool) {
        let car = &mut self.cars.list[i];
        car.down = down;
        let weight = if down { Vec3::new(0.0, 0.55 - RIDE, 0.0) } else { car.form.weight };
        let mass = MassProperties::new(weight, car.spec.mass, car.form.inertia * car.spec.mass);
        self.physics.bodies[car.body].set_additional_mass_properties(mass, true);
    }

    /// A bike that has been put somewhere stands or lies as it was put.
    pub(super) fn settle_down(&mut self, i: usize) {
        let car = &self.cars.list[i];
        let lies = (self.physics.bodies[car.body].rotation() * Vec3::Y).y < LIES;
        if car.form.two && lies != car.down {
            self.laid(i, lies);
            self.cars.list[i].lean = if lies { 0.0 } else { ON_STAND };
        }
    }

    /// Before the physics step, for a bike on its side: the motor dies, and it slides as anything does.
    pub(super) fn lies(&mut self, i: usize, horn: bool) {
        let car = &mut self.cars.list[i];
        (car.drive, car.braking, car.load) = (Drive { horn, ..Default::default() }, false, 0.0);
        car.rpm *= 0.85;
    }

    /// Who has come off a bike since the last step.
    pub fn thrown(&self) -> &[Thrown] {
        &self.cars.thrown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(world: &mut World, input: Input, frames: u32) {
        (0..frames).for_each(|_| world.step(&input));
    }

    #[test]
    fn a_bike_is_got_on_leans_into_its_bends_throws_its_rider_at_a_wall_and_is_stood_up_again() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(256, 2.0, |_, _| 0.0));
        world.add_player(Vec3::new(1.0, 0.0, 0.0), 0.0);
        world.add_bike("bike", Bike::default(), Vec3::ZERO, 0.0);
        let fit = Fit { saddle: Vec3::new(0.0, 0.9, -0.3), ..Fit::default() };
        world.add_bike("other", Bike { fit, ..Bike::default() }, Vec3::new(8.0, 0.0, 0.0), 0.0);
        let meshes = |world: &World, name: &str| -> Vec<usize> { world.things.iter().filter(|t| t.name.starts_with(name)).map(|t| t.mesh).collect() };
        assert!(meshes(&world, "bike").len() > 6 && meshes(&world, "bike") == meshes(&world, "other"), "drawn from the same meshes");
        play(&mut world, Input::default(), 120);
        let get = |world: &World, what: &str| world.value(what).unwrap_or_else(|| panic!("no {what}"));
        assert!(get(&world, "bike.parked") == 1.0 && (get(&world, "bike.y") - RIDE).abs() < 0.03, "{}", get(&world, "bike.y"));
        assert!((get(&world, "bike.lean") - 9.7).abs() < 1.0, "on its stand: {}", get(&world, "bike.lean"));
        assert!(world.cars.list.iter().all(|c| c.idle), "and costs nothing there");
        let put = world.thing_pose("bike").unwrap();
        assert!(world.move_thing("bike", put));
        play(&mut world, Input::default(), 90);
        assert!(world.thing_pose("bike").unwrap().translation.distance(put.translation) < 0.01, "put back where it was");
        // no doors, no boot, nobody behind
        assert!(!world.open_door("bike", "fl", true) && !world.ride("bike", "player") && world.door_near("player").is_none());

        world.keys_new.insert("KeyE".into());
        play(&mut world, Input::default(), 100);
        let on = world.astride("player").expect("on it");
        assert!(on.off == 0.0 && (on.saddle.y - 0.8).abs() < 0.05 && on.grips[0].x - on.grips[1].x > 0.55, "{on:?}");
        let go = Input { forward: 1.0, ..Default::default() };
        play(&mut world, go, 150);
        assert!(get(&world, "bike.speed") > 9.0 && get(&world, "bike.lean").abs() < 2.0, "{} {}", get(&world, "bike.speed"), get(&world, "bike.lean"));
        // to the right, and it leans there as far as its pace and its bend ask, still on its wheels
        play(&mut world, Input { right: 1.0, ..Default::default() }, 45);
        let (speed, turning) = (get(&world, "bike.speed"), world.physics.bodies[world.cars.list[0].body].angvel().y);
        let lean = -(speed * turning / 9.81).atan().to_degrees();
        assert!(lean > 20.0 && (get(&world, "bike.lean") + lean).abs() < 6.0, "{lean} {}", get(&world, "bike.lean"));
        assert!(get(&world, "bike.wheels") == 4.0 && get(&world, "bike.skid") < 0.3 && get(&world, "bike.facing") < -15.0);
        assert!(world.astride("player").unwrap().saddle.y < 0.78, "its rider with it");
        // but not into what stands there
        let (at, lean) = (world.car("bike").unwrap().at, get(&world, "bike.lean"));
        let by = at * Pose::from_translation(Vec3::new(-0.9, 0.0, 4.0));
        world.add_static("side", 0, Mat4::from_scale(Vec3::ZERO), Some((SharedShape::cuboid(0.2, 2.0, 5.0), by)));
        play(&mut world, Input { right: 0.3, ..Default::default() }, 12);
        assert!(get(&world, "bike.lean") > lean + 5.0, "{lean} {}", get(&world, "bike.lean"));
        world.remove_thing("side");
        play(&mut world, Input { forward: -1.0, ..Default::default() }, 150);
        assert!((-1.6..0.1).contains(&get(&world, "bike.speed")), "walked back: {}", get(&world, "bike.speed"));

        // into a wall
        let (at, way) = (world.car("bike").unwrap().at, world.car("bike").unwrap().at.rotation * Vec3::Z);
        let wall = at.translation + way * 30.0;
        let mesh = world.add_mesh(Mesh::cuboid(Vec3::new(8.0, 2.0, 0.3), [0.5; 3]));
        let wall = Pose::from_parts(wall, at.rotation);
        world.add_static("wall", mesh, matrix(wall), Some((SharedShape::cuboid(8.0, 2.0, 0.3), wall)));
        let mut off = None;
        for _ in 0..400 {
            world.step(&go);
            if let Some(thrown) = world.thrown().first().cloned() {
                world.tumble(&thrown.who, thrown.way);
                off = Some(thrown);
                break;
            }
        }
        let off = off.expect("they come off");
        assert!(off.who == "player" && off.way.dot(way) > 5.0 && world.riding("player").is_none(), "{off:?}");
        play(&mut world, Input::default(), 240);
        assert!(get(&world, "bike.down") == 1.0 && get(&world, "bike.parked") == 1.0 && get(&world, "bike.rpm") == 0.0);
        assert!(get(&world, "bike.health") < 95.0 && !world.get_in("bike", "player"), "it lies there");
        let up = |world: &World| (world.car("bike").unwrap().at.rotation * Vec3::Y).y;
        assert!(up(&world) < 0.4, "{}", up(&world));
        // it lies against something, and is stood up clear of that
        let lay = world.car("bike").unwrap().at;
        let nose = lay.rotation * Vec3::Z;
        let turned = Quat::from_rotation_y(nose.x.atan2(nose.z));
        let post = Pose::from_parts(lay * Vec3::new(0.0, 0.5 - RIDE, 0.0) + turned * Vec3::X * 0.45, turned);
        world.add_static("post", mesh, Mat4::from_scale(Vec3::ZERO), Some((SharedShape::cuboid(0.3, 2.0, 0.3), post)));
        world.move_thing("player", Pose::from_translation(Vec3::X));
        play(&mut world, Input::default(), 1);
        world.clips.clear();
        world.overlapping.clear();
        assert!(world.set_upright("bike"));
        play(&mut world, Input::default(), 120);
        assert!(world.clips.is_empty(), "{:?}", world.clips);
        assert!(up(&world) > 0.98 && get(&world, "bike.down") == 0.0 && get(&world, "bike.wheels") == 4.0);
        // a bike left standing is no wall to a car
        world.add_car("car", Car::default(), Vec3::new(8.0, 0.0, -20.0), 0.0);
        world.drive("car", Drive { throttle: 0.6, ..Default::default() });
        play(&mut world, Input::default(), 240);
        assert!(get(&world, "other.down") == 1.0 && get(&world, "car.z") > 3.0, "{}", get(&world, "car.z"));
        assert!(world.clips.is_empty(), "{:?}", world.clips);
    }
}
