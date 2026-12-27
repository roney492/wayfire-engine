//! What is shot through the air: arrows, bolts, shells, missiles and plasma on their way, beams that
//! are there at once, and the flash of a blast over the area it takes, each with its sound. A game
//! says what flies and is told when it gets there; whom that hurts is the game's own business.
//!
//! A game keeps a `Volley` of its own and calls `step` once a step. A script reads `volley` (how
//! many are in the air), `blasts`, `beams`, `rounds_arrow` and so on (how many have been loosed) and
//! `heard.shot_arrow`, `heard.blast` and the rest.

use std::f32::consts::TAU;

use rapier3d::glamx::{Mat4, Quat, Vec3};

use crate::{Batch, Look, Mesh, Surface, Vertex, World};

/// Seconds the flash of a blast shows, and a beam.
const FLASH: f32 = 0.35;
const BEAM: f32 = 0.12;
/// Flashes at once.
const MOST: usize = 64;
/// The radius of the flash of one that only strikes.
const PIP: f32 = 0.35;
/// Frames before a sound is made again, so that a rank loosing together is not a wall of noise.
const AGAIN: u64 = 4;

/// What flies.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Round {
    Arrow,
    FireArrow,
    Bolt,
    Shell,
    Missile,
    Plasma,
}

impl Round {
    /// It follows its mark; the rest fly to where the mark was.
    pub fn homes(self) -> bool {
        matches!(self, Round::Missile | Round::Plasma)
    }

    /// How high it arcs over a flight this long.
    fn arc(self, far: f32) -> f32 {
        match self {
            Round::Arrow | Round::FireArrow => (far * 0.08).min(2.0),
            Round::Shell => (far * 0.18).min(4.0),
            _ => 0.0,
        }
    }

    fn sound(self) -> &'static str {
        match self {
            Round::Arrow | Round::FireArrow => "shot_arrow",
            Round::Bolt => "shot_bolt",
            Round::Shell => "shot_shell",
            Round::Missile => "shot_missile",
            Round::Plasma => "shot_plasma",
        }
    }

    fn count(self) -> &'static str {
        ["rounds_arrow", "rounds_firearrow", "rounds_bolt", "rounds_shell", "rounds_missile", "rounds_plasma"][self as usize]
    }
}

/// How a round is loosed.
#[derive(Clone, Copy, Debug)]
pub struct Loose {
    pub round: Round,
    pub from: Vec3,
    pub to: Vec3,
    /// Metres a second.
    pub speed: f32,
    /// The second of two colours, amber, for the other side's; cyan if not.
    pub warm: bool,
    /// 1 as it is made.
    pub size: f32,
    /// The radius it bursts over where it lands; 0 for one that only strikes.
    pub burst: f32,
}

struct Flight<T> {
    of: Loose,
    flown: f32,
    load: T,
}

impl<T> Flight<T> {
    /// Where it is `t` of the way, 0 to 1.
    fn at(&self, t: f32) -> Vec3 {
        let Loose { round, from, to, .. } = self.of;
        from.lerp(to, t) + Vec3::Y * round.arc(from.distance(to)) * 4.0 * t * (1.0 - t)
    }
}

/// The rounds in the air, each with what the game gave to have back when it gets there.
pub struct Volley<T> {
    flights: Vec<Flight<T>>,
    /// Where, how wide and how old.
    flashes: Vec<(Vec3, f32, f32)>,
    beams: Vec<(Vec3, Vec3, bool, f32)>,
    /// Loosed of each kind, and the blasts and beams there have been.
    loosed: [u32; 6],
    blasts: u32,
    zaps: u32,
    /// The frame each sound was last made.
    sounded: Vec<(&'static str, u64)>,
}

impl<T> Default for Volley<T> {
    fn default() -> Volley<T> {
        Volley { flights: Vec::new(), flashes: Vec::new(), beams: Vec::new(), loosed: [0; 6], blasts: 0, zaps: 0, sounded: Vec::new() }
    }
}

/// The batches, each with its half extents or radius, colour and glow.
const SHAFT: &str = "volley.shaft";
const HEAD: &str = "volley.head";
const FLETCH: &str = "volley.fletch";
const EMBER: &str = "volley.ember";
const BOLT: [&str; 2] = ["volley.bolt", "volley.bolt.warm"];
const PLASMA: [&str; 2] = ["volley.plasma", "volley.plasma.warm"];
const SHELL: &str = "volley.shell";
const MISSILE: &str = "volley.missile";
const RAY: [&str; 2] = ["volley.beam", "volley.beam.warm"];
const FLASHES: &str = "volley.flash";
const RING: &str = "volley.ring";

/// A flat ring 1 m in radius, lying level.
fn ring(color: [f32; 3]) -> Mesh {
    const SIDES: u32 = 48;
    let corner = |i: u32, out: f32| {
        let turn = TAU * i as f32 / SIDES as f32;
        Vertex { pos: [turn.cos() * out, 0.0, turn.sin() * out], normal: [0.0, 1.0, 0.0], color, uv: [0.0; 2] }
    };
    let vertices = (0..SIDES).flat_map(|i| [corner(i, 0.95), corner(i, 1.0)]).collect();
    let indices = (0..SIDES)
        .flat_map(|i| {
            let (a, b) = (i * 2, (i + 1) % SIDES * 2);
            [a, b, a + 1, b, b + 1, a + 1]
        })
        .collect();
    Mesh::new(vertices, indices, None)
}

/// `seconds` of a made sound: `wave` of the time and of a noise from -1 to 1.
fn made(seconds: f32, wave: impl Fn(f32, f32) -> f32) -> Vec<f32> {
    let mut seed = 0x2545_f491_u32;
    (0..(seconds * 44100.0) as u32)
        .map(|i| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let noise = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
            wave(i as f32 / 44100.0, noise).clamp(-1.0, 1.0)
        })
        .collect()
}

/// The meshes and sounds, made the first time anything is shot in this world.
fn ready(world: &mut World) {
    if world.batches.iter().any(|b| b.name == SHAFT) {
        return;
    }
    let cube = |half: [f32; 3], colour| Mesh::cuboid(Vec3::from_array(half), colour);
    let mut add = |name: &str, mut mesh: Mesh, glow: [f32; 3]| {
        if glow != [0.0; 3] {
            mesh.material = Some(world.add_surface(Surface { glow, ..Surface::default() }));
        }
        let mesh = world.add_mesh(mesh);
        world.add_batch(Batch { name: name.into(), levels: vec![(mesh, f32::MAX)], instances: Vec::new(), look: Look::Plain, shadows: false });
        // they are meant to go through what they are shot at
        world.allow("through", name);
    };
    add(SHAFT, Mesh::capsule(0.32, 0.03, [0.45, 0.3, 0.12]), [0.0; 3]);
    add(HEAD, cube([0.06, 0.1, 0.06], [0.75, 0.78, 0.85]), [0.15, 0.17, 0.2]);
    add(FLETCH, cube([0.09, 0.11, 0.01], [0.85, 0.85, 0.9]), [0.0; 3]);
    add(EMBER, Mesh::capsule(0.08, 0.11, [1.0, 0.45, 0.05]), [2.2, 0.8, 0.05]);
    for (name, colour, glow) in [(0, [0.45, 0.85, 1.0], [0.4, 1.6, 2.4]), (1, [1.0, 0.7, 0.35], [2.4, 1.1, 0.2])] {
        add(BOLT[name], Mesh::capsule(0.3, 0.07, colour), glow);
        add(PLASMA[name], Mesh::capsule(0.22, 0.12, colour), glow);
        add(RAY[name], cube([0.5; 3], colour), glow);
    }
    add(SHELL, Mesh::capsule(0.04, 0.16, [0.08, 0.08, 0.09]), [0.0; 3]);
    add(MISSILE, Mesh::capsule(0.24, 0.085, [0.55, 0.58, 0.62]), [0.0; 3]);
    add(FLASHES, Mesh::capsule(0.0, 1.0, [1.0, 0.45, 0.08]), [1.5, 0.5, 0.02]);
    add(RING, ring([1.0, 0.6, 0.2]), [1.1, 0.5, 0.05]);

    let sine = |hz: f32, t: f32| (TAU * hz * t).sin();
    let sounds: [(&str, Vec<f32>); 8] = [
        ("shot_arrow", made(0.18, |t, n| n * 0.22 * (-t * 40.0).exp() + sine(240.0, t) * 0.45 * (-t * 22.0).exp())),
        ("shot_bolt", made(0.18, |t, _| sine(900.0 - 2200.0 * t, t) * 0.45 * (-t * 18.0).exp())),
        ("shot_shell", made(0.4, |t, n| sine(110.0 - 110.0 * t, t) * 0.85 * (-t * 11.0).exp() + n * 0.4 * (-t * 35.0).exp())),
        ("shot_missile", made(0.55, |t, n| n * 0.35 * (t * 14.0).min(1.0) * (-t * 5.0).exp())),
        ("shot_plasma", made(0.35, |t, _| (TAU * 520.0 * t + 6.0 * sine(60.0, t)).sin() * 0.4 * (-t * 9.0).exp())),
        ("beam", made(0.16, |t, n| (sine(1400.0, t) * 0.3 + n * 0.1) * (-t * 20.0).exp())),
        ("thud", made(0.12, |t, n| n * 0.4 * (-t * 60.0).exp() + sine(140.0, t) * 0.45 * (-t * 30.0).exp())),
        ("blast", made(0.9, |t, n| sine(70.0 - 25.0 * t, t) * 0.75 * (-t * 4.0).exp() + n * 0.6 * (-t * 9.0).exp())),
    ];
    for (name, samples) in sounds {
        // a game's own sound of the name is left in place
        if world.loop_volume(name).is_none() {
            world.add_synth(name, samples);
        }
    }
}

impl<T> Volley<T> {
    /// How many are in the air.
    pub fn len(&self) -> usize {
        self.flights.len()
    }

    pub fn is_empty(&self) -> bool {
        self.flights.is_empty()
    }

    /// Forget all that is in the air. The next `step` shows nothing of it.
    pub fn clear(&mut self) {
        (self.flights.clear(), self.flashes.clear(), self.beams.clear());
    }

    fn sound(&mut self, world: &mut World, name: &'static str, at: Vec3, volume: f32) {
        let frame = world.frame;
        match self.sounded.iter_mut().find(|s| s.0 == name) {
            Some(last) if frame < last.1 + AGAIN => return,
            Some(last) => last.1 = frame,
            None => self.sounded.push((name, frame)),
        }
        world.play_varied(name, at, volume);
    }

    /// Loose one; `load` comes back from `step` when it gets there.
    pub fn shoot(&mut self, world: &mut World, of: Loose, load: T) {
        ready(world);
        self.loosed[of.round as usize] += 1;
        self.sound(world, of.round.sound(), of.from, 0.6);
        self.flights.push(Flight { of, flown: 0.0, load });
    }

    /// A ray from one point to another, there at once: what it does is done by the game now.
    pub fn beam(&mut self, world: &mut World, from: Vec3, to: Vec3, warm: bool) {
        ready(world);
        self.zaps += 1;
        self.sound(world, "beam", from, 0.5);
        self.beams.push((from, to, warm, 0.0));
        self.flash(to, PIP);
    }

    fn flash(&mut self, at: Vec3, radius: f32) {
        if self.flashes.len() == MOST {
            self.flashes.remove(0);
        }
        self.flashes.push((at, radius, 0.0));
    }

    /// A blast over `radius` metres: its flash, the ring of the area, the noise, and water thrown up
    /// if it is on water.
    pub fn blast(&mut self, world: &mut World, at: Vec3, radius: f32) {
        ready(world);
        self.blasts += 1;
        self.flash(at, radius.max(PIP * 2.0));
        self.sound(world, "blast", at, 0.9);
        if world.water_depth(at - Vec3::Y) > 0.0 {
            world.splash(at, (radius * 0.6).clamp(0.5, 2.0));
        }
    }

    /// A blow that lands without bursting: a pip of light and a thud.
    pub fn strike(&mut self, world: &mut World, at: Vec3) {
        ready(world);
        self.flash(at, PIP);
        self.sound(world, "thud", at, 0.5);
        if world.water_depth(at - Vec3::Y) > 0.0 {
            world.splash(at, 0.4);
        }
    }

    /// A pip of light and no sound: blades meeting, for a game that sounds its own blows.
    pub fn spark(&mut self, world: &mut World, at: Vec3) {
        ready(world);
        self.flash(at, PIP * 0.7);
    }

    /// One step on, and show what there is. Those that got there are given back with where that was,
    /// after they have burst or struck. A round that homes asks `aim` where its mark is now; none,
    /// for a mark that is gone, and it flies on to where it last was.
    pub fn step(&mut self, world: &mut World, seconds: f32, mut aim: impl FnMut(&T) -> Option<Vec3>) -> Vec<(T, Vec3)> {
        if world.batches.iter().all(|b| b.name != SHAFT) && self.flights.is_empty() && self.flashes.is_empty() {
            return Vec::new();
        }
        ready(world);
        let mut landed = Vec::new();
        let mut i = 0;
        while i < self.flights.len() {
            let f = &mut self.flights[i];
            if f.of.round.homes()
                && let Some(to) = aim(&f.load)
            {
                f.of.to = to;
            }
            f.flown += f.of.speed * seconds / f.of.from.distance(f.of.to).max(0.5);
            if f.flown < 1.0 {
                i += 1;
                continue;
            }
            let f = self.flights.remove(i);
            if f.of.burst > 0.0 {
                self.blast(world, f.of.to, f.of.burst);
            } else {
                self.strike(world, f.of.to);
            }
            landed.push((f.load, f.of.to));
        }
        self.flashes.iter_mut().for_each(|f| f.2 += seconds);
        self.flashes.retain(|f| f.2 < FLASH);
        self.beams.iter_mut().for_each(|b| b.3 += seconds);
        self.beams.retain(|b| b.3 < BEAM);
        self.show(world);
        landed
    }

    fn show(&self, world: &mut World) {
        let names = [SHAFT, HEAD, FLETCH, EMBER, BOLT[0], BOLT[1], PLASMA[0], PLASMA[1], SHELL, MISSILE, RAY[0], RAY[1], FLASHES, RING];
        let mut out: [Vec<Mat4>; 14] = Default::default();
        let mut put = |name: &str, at: Mat4| {
            if let Some(i) = names.iter().position(|&n| n == name) {
                out[i].push(at);
            }
        };
        for f in &self.flights {
            let Loose { round, warm, size, .. } = f.of;
            let t = f.flown.min(1.0);
            let here = f.at(t);
            let way = (f.at(t + 0.02) - here).normalize_or(Vec3::X);
            // all are made along Y
            let turn = Quat::from_rotation_arc(Vec3::Y, way);
            let along = |ahead: f32| Mat4::from_scale_rotation_translation(Vec3::splat(size), turn, here + way * ahead * size);
            let side = usize::from(warm);
            match round {
                Round::Arrow | Round::FireArrow => {
                    put(SHAFT, along(0.0));
                    put(HEAD, along(0.4));
                    put(FLETCH, along(-0.28));
                    put(FLETCH, along(-0.28) * Mat4::from_rotation_y(TAU / 4.0));
                    if round == Round::FireArrow {
                        put(EMBER, along(0.36));
                    }
                }
                Round::Bolt => put(BOLT[side], along(0.0)),
                Round::Plasma => put(PLASMA[side], along(0.0)),
                Round::Shell => put(SHELL, along(0.0)),
                Round::Missile => {
                    put(MISSILE, along(0.0));
                    put(EMBER, along(-0.42));
                }
            }
        }
        for &(from, to, warm, age) in &self.beams {
            let line = to - from;
            let thick = 0.09 * (1.0 - age / BEAM);
            let turn = Quat::from_rotation_arc(Vec3::Y, line.normalize_or(Vec3::Y));
            put(RAY[usize::from(warm)], Mat4::from_scale_rotation_translation(Vec3::new(thick, line.length(), thick), turn, (from + to) * 0.5));
        }
        for &(at, radius, age) in &self.flashes {
            let p = age / FLASH;
            let grown = 1.0 - (1.0 - p) * (1.0 - p);
            let ball = radius * 0.9 * grown * (1.0 - p);
            put(FLASHES, Mat4::from_scale_rotation_translation(Vec3::splat(ball), Quat::IDENTITY, at));
            // the area it takes, for one that takes one
            if radius > PIP {
                let out = radius * grown;
                put(RING, Mat4::from_scale_rotation_translation(Vec3::new(out, 1.0, out), Quat::IDENTITY, at - Vec3::Y * 0.8));
            }
        }
        for (name, instances) in names.into_iter().zip(out) {
            world.move_batch(name, instances);
        }
        world.report("volley", self.flights.len() as f32);
        world.report("blasts", self.blasts as f32);
        world.report("beams", self.zaps as f32);
        use Round::*;
        for round in [Arrow, FireArrow, Bolt, Shell, Missile, Plasma] {
            world.report(round.count(), self.loosed[round as usize] as f32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DT, run_script};

    #[test]
    fn rounds_fly_home_or_not_burst_over_their_area_and_are_heard() {
        let mut world = World::new();
        world.add_player(Vec3::ZERO, 0.0);
        let mut volley: Volley<u32> = Volley::default();
        let (from, to) = (Vec3::new(0.0, 1.0, -2.0), Vec3::new(0.0, 1.0, -12.0));
        let moved = Vec3::new(3.0, 1.0, -12.0);
        let mut got = [0.0, 0.0];
        world.on_step(move |w| {
            let loose = |round, burst| Loose { round, from, to, speed: 20.0, warm: false, size: 1.0, burst };
            match w.frame {
                5 => volley.shoot(w, loose(Round::Arrow, 0.0), 1),
                60 => volley.shoot(w, loose(Round::Missile, 2.0), 2),
                120 => volley.beam(w, from, to, true),
                _ => {}
            }
            for (load, at) in volley.step(w, DT, |_| Some(moved)) {
                got = [load as f32, at.x];
            }
            w.report("landed", got[0]);
            w.report("at_x", got[1]);
        });
        // the arrow flies to where its mark was, the missile to where it is now
        let script = "wait 10\nexpect rounds_arrow 1\nexpect volley 1\nexpect heard.shot_arrow 1\nexpect blasts 0\n\
                      wait 40\nexpect volley 0\nexpect landed 1\nexpect at_x 0\nexpect heard.thud 1\n\
                      wait 70\nexpect landed 2\nexpect at_x 3\nexpect blasts 1\nexpect heard.blast 1\nexpect heard.shot_missile 1\n\
                      wait 10\nexpect beams 1\nexpect heard.beam 1";
        assert_eq!(run_script(world, script), 0);
    }
}
