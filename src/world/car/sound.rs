//! What a car sounds like, made here from numbers, so a game needs no recordings: the motor by its
//! revs and load, the tyres on what is under them, a skid, the horn, starting, bumps, crashes and bodies.
//! Each is a sound named after its car (`car.motor`, `car.horn`), which `add_sound` of that name
//! replaces with a recording.

use std::f32::consts::TAU;

use super::*;
use crate::sound::{RATE, Samples, held_small};

/// The revs the motor is made at; it is played faster or slower for others.
pub(crate) const REVS: f32 = 1500.0;
/// What the tyres are heard on.
pub(crate) const SURFACES: [&str; 5] = ["grass", "dirt", "gravel", "stone", "water"];

/// -1 to 1, the same every time.
fn hiss(mut seed: u32) -> impl FnMut() -> f32 {
    move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// What is left of a sound above `hz` taken off.
fn below(sound: &mut [f32], hz: f32) {
    let share = 1.0 - (-TAU * hz / RATE as f32).exp();
    let mut was = 0.0;
    for v in sound {
        was += (*v - was) * share;
        *v = was;
    }
}

fn loudest(mut sound: Vec<f32>, peak: f32) -> Vec<f32> {
    let most = sound.iter().fold(1e-6f32, |m, v| m.max(v.abs()));
    sound.iter_mut().for_each(|v| *v *= peak / most);
    sound
}

/// `seconds` of `f`, which is given the time.
fn made(seconds: f32, mut f: impl FnMut(f32) -> f32) -> Vec<f32> {
    (0..(seconds * RATE as f32) as usize).map(|i| f(i as f32 / RATE as f32)).collect()
}

/// A loop with no click where it comes round: its last tenth is faded into its start.
fn round(mut sound: Vec<f32>) -> Vec<f32> {
    let n = sound.len() / 10;
    let end = sound.split_off(sound.len() - n);
    for (i, v) in end.into_iter().enumerate() {
        let k = i as f32 / n as f32;
        sound[i] = sound[i] * k + v * (1.0 - k);
    }
    sound
}

/// Four cylinders firing in turn, no two quite alike, or one alone. `hard` is the motor pulling: brighter
/// and rougher.
pub(crate) fn motor(hard: bool, alone: bool) -> Vec<f32> {
    // two turns of the shaft fire all four
    let firing = (RATE as f32 / (REVS / 60.0 * 2.0)).round() as usize;
    let mut noise = hiss(if hard { 11 } else { 7 });
    let mut sound: Vec<f32> = (0..firing * 16)
        .map(|i| {
            let (cylinder, t) = ((i / firing) % 4, (i % firing) as f32 / RATE as f32);
            let weight = if alone { [1.0, 0.0, 0.0, 0.0] } else { [1.0, 0.82, 0.93, 0.76] }[cylinder];
            let thud = (TAU * 95.0 * t).sin() + 0.6 * (TAU * 190.0 * t).sin();
            let bark = if hard { 0.6 * (TAU * 410.0 * t).sin() + 0.18 * noise() } else { 0.05 * noise() };
            let whole = (i % (firing * 4)) as f32 / (firing * 4) as f32;
            weight * (thud + bark) * (-t * if hard { 120.0 } else { 170.0 }).exp() + 0.25 * (TAU * whole).sin()
        })
        .collect();
    below(&mut sound, if hard { 1500.0 } else { 900.0 });
    loudest(sound, 0.8)
}

/// Tyres rolling on one of `SURFACES`.
pub(crate) fn tyres(surface: &str) -> Vec<f32> {
    let mut noise = hiss(23 + surface.len() as u32 * 977);
    let (rumble, grit, stones, bright): (f32, f32, f32, f32) = match surface {
        "grass" => (0.5, 1.0, 0.0, 650.0),
        "dirt" => (1.0, 0.6, 0.004, 450.0),
        "gravel" => (0.6, 0.7, 0.03, 1700.0),
        "stone" => (1.2, 0.4, 0.0, 1100.0),
        _ => (0.4, 1.0, 0.0, 1900.0), // water
    };
    let mut low = made(1.6, |_| noise());
    below(&mut low, 140.0);
    let mut ping = 0.0f32;
    let mut sound = made(1.6, |_| {
        // chippings thrown up, each a click that dies at once
        if noise().abs() < stones {
            ping = noise();
        }
        ping *= 0.985;
        noise() * grit + ping * 3.0
    });
    below(&mut sound, bright);
    below(&mut sound, bright);
    for (i, v) in sound.iter_mut().enumerate() {
        *v += low[i] * rumble * 6.0;
        if surface == "water" {
            // slapping and splashing, coming and going
            let t = i as f32 / RATE as f32;
            *v *= 0.6 + 0.4 * (TAU * 7.5 * t).sin() * (TAU * 3.125 * t).cos();
        }
    }
    loudest(round(sound), 0.7)
}

/// A tyre howling as it slides.
pub(crate) fn skid() -> Vec<f32> {
    let mut noise = hiss(41);
    let mut grain = made(1.0, |_| noise());
    below(&mut grain, 2000.0);
    let mut i = 0;
    let sound = made(1.0, |t| {
        let waver = 0.35 * (TAU * 6.0 * t).sin() + 0.2 * (TAU * 13.0 * t).sin();
        let howl = (TAU * 880.0 * t + waver * 9.0).sin() + 0.5 * (TAU * 1320.0 * t + waver * 13.0).sin();
        i += 1;
        howl + grain[i - 1] * 0.35
    });
    loudest(round(sound), 0.6)
}

/// Notes sounded at once: two for a car's horn, one for a bike's. Whole turns in a second, so that it goes round.
pub(crate) fn horn(notes: &[f32]) -> Vec<f32> {
    let note = |hz: f32, t: f32| (1..6).map(|k| (TAU * hz * k as f32 * t).sin() / k as f32).sum::<f32>();
    loudest(made(1.0, |t| notes.iter().map(|&hz| note(hz, t)).sum()), 0.6)
}

/// Sheet metal struck hard: the blow, the ringing and what breaks after it.
pub(crate) fn crash() -> Vec<f32> {
    let mut noise = hiss(53);
    let mut bits = 0.0f32;
    let sound = made(1.1, |t| {
        let blow = noise() * (-t * 9.0).exp() * 1.6;
        let ring: f32 = [173.0, 521.0, 1187.0, 2633.0].iter().map(|&hz| (TAU * hz * t).sin()).sum::<f32>() * (-t * 11.0).exp() * 0.18;
        if noise().abs() < 0.0015 * (-t * 3.0).exp() {
            bits = noise();
        }
        bits *= 0.99;
        blow + ring + bits
    });
    loudest(sound, 0.95)
}

/// Wood struck: the thud of the panel and the fibres letting go, thick at first. Nothing rings.
pub(crate) fn splinter() -> Vec<f32> {
    let mut noise = hiss(97);
    let mut crack = 0.0f32;
    let mut sound = made(0.9, |t| {
        let thud = (TAU * 64.0 * t).sin() * (-t * 14.0).exp() + noise() * (-t * 30.0).exp();
        if noise().abs() < 0.004 * (-t * 5.0).exp() {
            crack = noise().signum();
        }
        crack *= 0.96;
        thud + crack * 0.8
    });
    below(&mut sound, 2200.0);
    loudest(sound, 0.95)
}

/// Stone or earth struck: a dull blow and grit.
pub(crate) fn crunch() -> Vec<f32> {
    let mut noise = hiss(101);
    let mut sound = made(0.6, |t| (TAU * 52.0 * t).sin() * (-t * 16.0).exp() + noise() * (-t * 12.0).exp() * 0.7);
    below(&mut sound, 900.0);
    loudest(sound, 0.95)
}

/// Glass or crockery struck: the break, then the pieces coming down one by one.
pub(crate) fn shatter() -> Vec<f32> {
    let mut noise = hiss(107);
    let (mut ping, mut pitch) = (0.0f32, 3000.0);
    let sound = made(0.8, |t| {
        if noise().abs() < 0.0025 * (-t * 3.0).exp() {
            (ping, pitch) = (1.0, 2200.0 + 2600.0 * noise().abs());
        }
        ping *= 0.992;
        noise() * (-t * 40.0).exp() + ping * (TAU * pitch * t).sin() * 0.6
    });
    loudest(sound, 0.9)
}

/// A dull knock: a wheel coming down, or a light touch.
pub(crate) fn bump() -> Vec<f32> {
    let mut noise = hiss(61);
    let mut sound = made(0.3, |t| ((TAU * 68.0 * t).sin() + 0.5 * noise()) * (-t * 18.0).exp());
    below(&mut sound, 700.0);
    loudest(sound, 0.9)
}

/// Somebody run into: a body's weight against the bonnet, soft and low, with nothing in it that rings.
pub(crate) fn thump() -> Vec<f32> {
    let mut noise = hiss(67);
    let mut sound = made(0.45, |t| {
        let deep = (TAU * (52.0 + 60.0 * (-t * 40.0).exp()) * t).sin() * (-t * 13.0).exp();
        // and the give of cloth and flesh after it
        deep + noise() * (0.9 * (-t * 45.0).exp() + 0.25 * (-(t - 0.07).abs() * 40.0).exp())
    });
    below(&mut sound, 320.0);
    loudest(sound, 0.95)
}

/// A door's catch letting go.
pub(crate) fn latch() -> Vec<f32> {
    let mut noise = hiss(83);
    loudest(made(0.12, |t| (noise() * 0.6 + (TAU * 900.0 * t).sin()) * ((-t * 90.0).exp() + 0.5 * (-(t - 0.06).abs() * 200.0).exp())), 0.6)
}

/// A door swung to.
pub(crate) fn slam() -> Vec<f32> {
    let mut noise = hiss(89);
    let mut sound = made(0.35, |t| ((TAU * 110.0 * t).sin() + 0.4 * (TAU * 320.0 * t).sin() + noise() * 0.7) * (-t * 26.0).exp());
    below(&mut sound, 1800.0);
    loudest(sound, 0.9)
}

/// The starter turning it over, and it catching.
pub(crate) fn starter() -> Vec<f32> {
    let mut noise = hiss(71);
    let sound = made(0.8, |t| {
        if t < 0.55 {
            let turn = 0.55 + 0.45 * (TAU * 9.0 * t).sin();
            ((TAU * 210.0 * t).sin() + 0.4 * noise()) * turn * 0.5
        } else {
            let since = t - 0.55;
            ((TAU * 55.0 * since).sin() + 0.5 * noise()) * (-since * 9.0).exp()
        }
    });
    loudest(sound, 0.7)
}

/// What a bike has in place of a car's sound of the same name after this.
const BIKE: &str = "bike_";

/// Every sound a car or a bike makes, made once and shared by all of them.
pub(crate) fn all() -> Vec<(String, Samples)> {
    let mut all = vec![
        ("motor".into(), motor(false, false)),
        ("pull".into(), motor(true, false)),
        ("skid".into(), skid()),
        ("horn".into(), horn(&[405.0, 510.0])),
        (format!("{BIKE}motor"), motor(false, true)),
        (format!("{BIKE}pull"), motor(true, true)),
        (format!("{BIKE}horn"), horn(&[466.0])),
        ("crash".into(), crash()),
        ("bump".into(), bump()),
        ("splinter".into(), splinter()),
        ("crunch".into(), crunch()),
        ("shatter".into(), shatter()),
        ("thump".into(), thump()),
        ("start".into(), starter()),
        ("door".into(), latch()),
        ("shut".into(), slam()),
    ];
    all.extend(SURFACES.iter().map(|s| (format!("tyres_{s}"), tyres(s))));
    all.into_iter().map(|(name, sound): (String, Vec<f32>)| (name, held_small(&sound))).collect()
}

impl World {
    /// Name a new car's sounds, or a new bike's.
    pub(super) fn car_sounds_named(&mut self, car: &str, two: bool) {
        if self.cars.sounds.is_empty() {
            self.cars.sounds = all();
        }
        let all = self.cars.sounds.clone();
        for (what, sound) in &all {
            let own = all.iter().any(|(other, _)| other.strip_prefix(BIKE) == Some(what));
            match what.strip_prefix(BIKE) {
                Some(what) if two => self.add_made(&format!("{car}.{what}"), sound.clone()),
                None if !(two && own) => self.add_made(&format!("{car}.{what}"), sound.clone()),
                _ => {}
            }
        }
    }

    /// Stop the loops of one car.
    pub(super) fn hush_car(&mut self, car: &str) {
        let own = format!("{car}.");
        self.sounds.loops.iter_mut().filter(|(name, _)| name.starts_with(&own)).for_each(|(_, l)| l.1 = 0.0);
    }

    /// No car is heard while the game is paused.
    pub(crate) fn hush_cars(&mut self) {
        for i in 0..self.cars.list.len() {
            self.hush_car(&self.cars.list[i].name.clone());
        }
    }

    /// What is under a wheel, for the ear.
    fn surface(&self, at: Vec3, on: Option<ColliderHandle>) -> &'static str {
        if self.water_level().is_some_and(|level| at.y < level - 0.03) {
            return "water";
        }
        // a floor or a bridge's deck
        let built = on.and_then(|c| self.physics.colliders.get(c)).is_some_and(|c| c.shape().as_heightfield().is_none());
        let Some(terrain) = self.terrain.as_ref().filter(|_| !built) else { return "stone" };
        match terrain.road_under(at.x, at.z) {
            Some(true) => "gravel",
            Some(false) => "dirt",
            None if self.water_level().is_some_and(|level| at.y < level + 0.45) => "dirt",
            None if self.level_at(at.x, at.z) < 0.82 => "stone",
            None => "grass",
        }
    }

    /// After the physics step: what is heard of car `i`, from where it is.
    pub(super) fn car_sounds(&mut self, i: usize) {
        let car = &self.cars.list[i];
        let body = &self.physics.bodies[car.body];
        let at = body.translation();
        let (name, rpm, load, speed, skid, horn) = (car.name.clone(), car.rpm, car.load, car.speed.abs(), car.skid, car.drive.horn);
        let (running, parked) = (car.rpm > 100.0, car.parked.is_some());
        let under = car.control.wheels().iter().map(|w| w.raycast_info()).find(|w| w.is_in_contact).map(|w| (w.contact_point_ws, w.ground_object));
        let surface = under.filter(|_| !parked).map(|(point, on)| self.surface(point, on));
        let sound = |what: &str| format!("{name}.{what}");

        let jolt = car.blow;
        // what is light does not show in how it goes, but is heard; and a body is heard as a body
        let hardest = |alive: bool| self.cars.hits.iter().filter(|h| h.car == name && self.alive(&h.what) == alive).map(|h| h.speed).fold(0.0, f32::max);
        let (struck, body) = (hardest(false) * 0.35, hardest(true));
        let loose = self.cars.hits.iter().filter(|h| h.car == name && !self.alive(&h.what)).max_by(|a, b| a.speed.total_cmp(&b.speed)).map(|h| self.crash_sound(&h.what));
        let blow = jolt.max(struck);
        let ready = self.frame >= car.struck_at + 15;
        let met = self.cars.crashes.iter().find(|c| c.car == name).map(|c| (self.crash_sound(&c.what), c.broke, c.speed));
        if running && !car.running {
            self.play(&sound("start"), at, 0.8);
        }
        if body > 0.0 {
            self.play(&sound("thump"), at, (body / 11.0).clamp(0.2, 1.0));
            // no metal is heard with it
            self.cars.list[i].struck_at = self.frame + 15;
        } else if let Some((given, true, speed)) = met {
            self.play(&sound(given), at, (speed / 10.0).clamp(0.5, 1.0));
            self.cars.list[i].struck_at = self.frame;
        } else if blow > 0.9 && ready {
            let hard = met.map(|m| m.0).or(loose).unwrap_or("crash");
            self.play(&sound(if blow > 3.5 { hard } else { "bump" }), at, (blow / 7.0).clamp(0.25, 1.0));
            self.cars.list[i].struck_at = self.frame;
        }
        let car = &mut self.cars.list[i];
        car.running = running;

        let loud = if running { (0.35 + 0.35 * (rpm - IDLE) / (REDLINE - IDLE)).clamp(0.0, 0.7) } else { 0.0 };
        let pitch = (rpm / REVS).max(0.3);
        for (what, volume) in [("motor", loud * (1.0 - 0.7 * load)), ("pull", loud * load * 1.3)] {
            self.set_loop(&sound(what), Some(at), volume.min(1.0));
            self.set_pitch(&sound(what), pitch);
        }
        let pace = (speed / 18.0).min(1.0);
        for on in SURFACES {
            let volume = if surface == Some(on) && speed > 0.4 { 0.08 + 0.34 * pace } else { 0.0 };
            self.set_loop(&sound(&format!("tyres_{on}")), Some(at), volume);
            self.set_pitch(&sound(&format!("tyres_{on}")), 0.75 + 0.3 * pace);
        }
        // tyres howl on what is hard, and only scrape on what gives
        let howl = match surface {
            Some("stone" | "gravel") => 1.0,
            Some("dirt") => 0.6,
            Some("water") | None => 0.0,
            _ => 0.35,
        };
        self.set_loop(&sound("skid"), Some(at), skid * (speed / 8.0).min(1.0) * howl);
        self.set_loop(&sound("horn"), Some(at), if horn { 0.9 } else { 0.0 });
        self.cars.list[i].quiet = parked && !running && !horn;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_of_a_car_can_be_heard_and_no_two_surfaces_alike() {
        let all: Vec<(String, Vec<f32>)> = all().into_iter().map(|(name, s)| (name, s.iter().map(|&v| v as f32 / i16::MAX as f32).collect())).collect();
        assert_eq!(all.len(), 16 + SURFACES.len());
        for (name, sound) in &all {
            let loud = sound.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(loud > 0.5 && loud <= 1.0, "{name}: {loud}");
        }
        // what runs all the while is not mostly hiss: the energy of its steps against its own
        for (name, sound) in all.iter().filter(|(name, _)| name.ends_with("motor") || name.ends_with("pull") || name.starts_with("tyres_")) {
            let energy: f32 = sound.iter().map(|v| v * v).sum();
            let steps: f32 = sound.windows(2).map(|w| (w[1] - w[0]) * (w[1] - w[0])).sum();
            assert!(steps / energy < 0.3, "{name} hisses: {}", steps / energy);
        }
        // how often each surface crosses nothing: how bright it is
        let bright: Vec<usize> = SURFACES.iter().map(|s| tyres(s).windows(2).filter(|w| w[0] * w[1] < 0.0).count()).collect();
        for (i, a) in bright.iter().enumerate() {
            assert!(bright.iter().skip(i + 1).all(|b| a.abs_diff(*b) > a / 20), "{bright:?}");
        }
    }

    #[test]
    fn a_car_is_heard_by_what_it_does() {
        let mut terrain = Terrain::from_fn(256, 2.0, |_, _| 1.0);
        terrain.lay_road(&Road::gravel(vec![Vec2::new(0.0, -200.0), Vec2::new(0.0, 200.0)]), 0.0);
        let mut world = World::new();
        world.set_terrain(terrain);
        world.add_car("car", Car::default(), Vec3::new(0.0, 1.0, -180.0), 0.0);
        let run = |world: &mut World, frames: usize, drive: Drive| {
            world.drive("car", drive);
            (0..frames).for_each(|_| world.step(&Input::default()));
            // heard from just behind it, wherever it has got to
            let at = world.car("car").unwrap().at.translation;
            world.camera.fixed = Some((at + Vec3::new(0.0, 2.0, -3.0), at));
        };
        let heard = |world: &World, what: &str| world.value(&format!("loop.car.{what}")).unwrap();
        let played = |world: &World, what: &str| world.value(&format!("heard.car.{what}")).unwrap();
        run(&mut world, 90, Drive::default());
        assert_eq!((heard(&world, "motor"), heard(&world, "pull"), played(&world, "start")), (0.0, 0.0, 0.0));

        run(&mut world, 60, Drive { horn: true, ..Default::default() });
        assert!(heard(&world, "motor") > 0.1 && heard(&world, "horn") > 0.1);
        assert_eq!(played(&world, "start"), 1.0);
        let idle = world.value("pitch.car.motor").unwrap();

        run(&mut world, 150, Drive { throttle: 1.0, ..Default::default() });
        assert!(world.value("pitch.car.motor").unwrap() > idle * 1.8, "{idle} {:?}", world.value("pitch.car.motor"));
        assert!(heard(&world, "pull") > heard(&world, "motor"));
        assert!(heard(&world, "tyres_gravel") > 0.1);
        assert_eq!((heard(&world, "tyres_grass"), heard(&world, "skid"), heard(&world, "horn")), (0.0, 0.0, 0.0));

        run(&mut world, 30, Drive { handbrake: true, steer: 1.0, ..Default::default() });
        assert!(heard(&world, "skid") > 0.1, "{}", heard(&world, "skid"));

        // put down on the grass it is not a blow, and the tyres are other
        let crashes = played(&world, "crash") + played(&world, "bump");
        world.move_thing("car", Pose::from_parts(Vec3::new(60.0, 2.0, 0.0), Quat::IDENTITY));
        run(&mut world, 2, Drive::default());
        assert_eq!(played(&world, "crash") + played(&world, "bump"), crashes);
        world.add_box("wall", Vec3::new(60.0, 2.0, 60.0), Vec3::new(4.0, 2.0, 0.5), [0.5; 3], false);
        run(&mut world, 100, Drive { throttle: 1.0, ..Default::default() });
        assert!(heard(&world, "tyres_grass") > 0.1 && heard(&world, "tyres_gravel") == 0.0);
        run(&mut world, 300, Drive { throttle: 1.0, ..Default::default() });
        assert!(played(&world, "crash") >= 1.0, "{:?}", world.car("car").map(|c| c.at.translation));

        world.remove_thing("car");
        assert_eq!((heard(&world, "motor"), heard(&world, "pull")), (0.0, 0.0));
    }
}
