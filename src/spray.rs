//! Drops or puffs let go from one place over and over: a shower, a tap, a kettle, a fountain. Or all
//! at once wherever something happens: chips, sparks, a puff of dust. Where each one is follows from
//! the clock alone, so nothing is kept of them.

use rapier3d::glamx::{Mat4, Quat, Vec3};

use crate::{Batch, DT, Look, World};

/// Metres off which they are no longer drawn.
const SEEN: f32 = 60.0;
/// The most lots of one burst that are in the air at once: the oldest goes first.
const BURSTS: usize = 6;

#[derive(Clone, Copy)]
pub struct Spray {
    /// Where they leave from, within `mouth` metres of it.
    pub from: Vec3,
    pub mouth: f32,
    /// Metres a second they leave at, and by how much more or less that may be each way.
    pub way: Vec3,
    pub spread: Vec3,
    /// Metres a second a second downwards: 9.8 as water falls, below nothing for what rises.
    pub fall: f32,
    /// Seconds each one lasts.
    pub life: f32,
    /// How many are in the air at the most.
    pub count: u32,
    /// Half their width in metres, as they leave and as they end.
    pub size: [f32; 2],
    /// How thick a puff is at its thickest, 0 to 1. Drops have no use for it.
    pub thick: f32,
}

pub(crate) struct Spraying {
    pub(crate) name: String,
    spray: Spray,
    puffs: bool,
    /// The frame it was turned on, and off again.
    on: Option<u64>,
    off: u64,
    /// How many are in the air.
    pub(crate) live: u32,
    /// For a burst, when each lot was let go, where from and which way.
    bursts: Option<Vec<(u64, Vec3, Vec3)>>,
}

/// A number from 0 to 1 that goes with these two.
fn chance(a: u64, b: u64) -> f32 {
    let v = a.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ b.wrapping_add(1).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let v = (v ^ (v >> 30)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((v ^ (v >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

impl World {
    /// A spray, not yet running. With `Look::Smoke` each of them is a soft puff and `mesh` a
    /// `Mesh::sheet` in their colour; with any other look `mesh` is one drop, 1 m in half width with
    /// its length along Y, and each is turned the way it flies. A script reads `name.drops`.
    pub fn add_spray(&mut self, name: &str, mesh: usize, look: Look, spray: Spray) {
        self.add_particles(name, mesh, look, spray, None);
    }

    /// As `add_spray`, but `spray.count` of them go all at once wherever `burst` says, each lasting
    /// half to all of `spray.life`. `spray.from` is not used, and `spray.way` is added to the way
    /// `burst` is given.
    pub fn add_burst(&mut self, name: &str, mesh: usize, look: Look, spray: Spray) {
        self.add_particles(name, mesh, look, spray, Some(Vec::new()));
    }

    fn add_particles(&mut self, name: &str, mesh: usize, look: Look, spray: Spray, bursts: Option<Vec<(u64, Vec3, Vec3)>>) {
        let lots = if bursts.is_some() { BURSTS } else { 1 };
        let instances = vec![Mat4::from_scale(Vec3::ZERO); spray.count as usize * lots];
        self.add_batch(Batch { name: name.into(), levels: vec![(mesh, SEEN)], instances, look, shadows: false });
        let puffs = look == Look::Smoke;
        self.sprays.push(Spraying { name: name.into(), spray, puffs, on: None, off: 0, live: 0, bursts });
    }

    /// Let one lot of the burst `name` go from `from`, thrown `way` metres a second.
    pub fn burst(&mut self, name: &str, from: Vec3, way: Vec3) {
        let frame = self.frame;
        let Some(bursts) = self.sprays.iter_mut().find(|s| s.name == name).and_then(|s| s.bursts.as_mut()) else {
            return eprintln!("burst: no burst named {name}");
        };
        if bursts.len() == BURSTS {
            bursts.remove(0);
        }
        bursts.push((frame, from, way));
    }

    /// Turn a spray on or off. What is in the air when it is turned off flies on.
    pub fn set_spray(&mut self, name: &str, on: bool) {
        let frame = self.frame;
        let Some(s) = self.sprays.iter_mut().find(|s| s.name == name) else {
            return eprintln!("set_spray: no spray named {name}");
        };
        match (s.on, on) {
            (None, true) => (s.on, s.off) = (Some(frame), u64::MAX),
            // and turned on again before the last have landed, it runs on
            (Some(_), true) => s.off = u64::MAX,
            (Some(_), false) => s.off = s.off.min(frame),
            (None, false) => {}
        }
    }

    /// Where each drop of every running spray and burst is now.
    pub(crate) fn fly(&mut self) {
        let frame = self.frame;
        let now = frame as f32 * DT;
        let mut sprays = std::mem::take(&mut self.sprays);
        for s in &mut sprays {
            let p = s.spray;
            let life = p.life.max(DT);
            let mut live = 0;
            let mut instances = Vec::new();
            if let Some(bursts) = &mut s.bursts {
                if bursts.is_empty() && s.live == 0 {
                    continue;
                }
                bursts.retain(|&(born, ..)| (frame - born) as f32 * DT < life);
                for &(born, from, way) in bursts.iter() {
                    let age = (frame - born) as f32 * DT;
                    let lot = born << 20 ^ u64::from(from.x.to_bits() ^ from.z.to_bits());
                    for i in 0..p.count {
                        let turn = lot.wrapping_add(u64::from(i));
                        let lasts = life * (0.5 + 0.5 * chance(turn, 7));
                        if age >= lasts {
                            continue;
                        }
                        live += 1;
                        let (at, going) = flight(&p, from, p.way + way, turn, age);
                        // what falls comes to lie on the ground
                        let at = Vec3::new(at.x, at.y.max(self.height_at(at.x, at.z).unwrap_or(f32::MIN)), at.z);
                        instances.push(particle(&p, s.puffs, at, going, age / lasts, 1.0 - age / lasts, turn));
                    }
                }
                instances.resize(p.count as usize * BURSTS, Mat4::from_scale(Vec3::ZERO));
            } else {
                let Some(on) = s.on else { continue };
                let (on, off) = (on as f32 * DT, if s.off == u64::MAX { f32::MAX } else { s.off as f32 * DT });
                let (drawn, flying) = drops(&p, s.puffs, now, 0, (on, off));
                (instances, live) = (drawn, flying);
                if live == 0 && now >= off {
                    s.on = None;
                }
            }
            s.live = live;
            self.move_batch(&s.name, instances);
        }
        self.sprays = sprays;
    }
}

/// Where the one numbered `turn` is, `age` seconds after leaving `from` at about `way`, and the way it
/// is going.
fn flight(p: &Spray, from: Vec3, way: Vec3, turn: u64, age: f32) -> (Vec3, Vec3) {
    let either = |what| chance(turn, what) * 2.0 - 1.0;
    let way = way + p.spread * Vec3::new(either(0), either(1), either(2));
    let at = from + Vec3::new(either(3), either(4), either(5)) * p.mouth + way * age - Vec3::Y * 0.5 * p.fall * age * age;
    (at, (way - Vec3::Y * p.fall * age).normalize_or(Vec3::NEG_Y))
}

/// What is drawn of it, `share` of the way through its life; `thick` is how thick a puff is just now.
fn particle(p: &Spray, puff: bool, at: Vec3, going: Vec3, share: f32, thick: f32, turn: u64) -> Mat4 {
    let size = p.size[0] + (p.size[1] - p.size[0]) * share;
    if puff {
        Batch::puff(at, size, p.thick * thick, chance(turn, 6))
    } else {
        Mat4::from_scale_rotation_translation(Vec3::splat(size), Quat::from_rotation_arc(Vec3::Y, going), at)
    }
}

/// Where the drops of a spray that runs from `window.0` to `window.1` are at `now`, and how many are
/// in the air. `seed` sets one spray's drops apart from another's of the same shape.
pub(crate) fn drops(p: &Spray, puffs: bool, now: f32, seed: u64, window: (f32, f32)) -> (Vec<Mat4>, u32) {
    let (on, off) = window;
    let life = p.life.max(DT);
    let mut live = 0;
    let instances = (0..p.count)
        .map(|i| {
            let phase = life * i as f32 / p.count as f32;
            let age = (now - phase).rem_euclid(life);
            let born = now - age;
            if born < on || born >= off {
                return Mat4::from_scale(Vec3::ZERO);
            }
            live += 1;
            // another way each time round
            let turn = ((born / life).floor() as i64 as u64) << 20 | seed << 8 | u64::from(i);
            let either = |what| chance(turn, what) * 2.0 - 1.0;
            let way = p.way + p.spread * Vec3::new(either(0), either(1), either(2));
            let at = p.from + Vec3::new(either(3), either(4), either(5)) * p.mouth + way * age
                - Vec3::Y * 0.5 * p.fall * age * age;
            let share = age / life;
            let size = p.size[0] + (p.size[1] - p.size[0]) * share;
            if puffs {
                Batch::puff(at, size, p.thick * (share * std::f32::consts::PI).sin(), chance(turn, 6))
            } else {
                let going = (way - Vec3::Y * p.fall * age).normalize_or(Vec3::NEG_Y);
                Mat4::from_scale_rotation_translation(Vec3::splat(size), Quat::from_rotation_arc(Vec3::Y, going), at)
            }
        })
        .collect();
    (instances, live)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mesh, run_script};

    #[test]
    fn a_shower_runs_while_it_is_on_and_the_last_drops_still_land() {
        let mut world = World::new();
        world.add_player(Vec3::ZERO, 0.0);
        let drop = world.add_mesh(Mesh::cuboid(Vec3::new(1.0, 6.0, 1.0), [1.0; 3]));
        let head = Vec3::new(0.0, 2.0, 0.0);
        let shower = Spray { from: head, mouth: 0.05, way: Vec3::NEG_Y, spread: Vec3::splat(0.2), fall: 9.8, life: 0.5, count: 30, size: [0.003; 2], thick: 0.0 };
        world.add_spray("shower", drop, Look::Plain, shower);
        world.on_step(|w| {
            if w.frame == 30 || w.frame == 120 {
                w.set_spray("shower", w.frame == 30);
            }
            let low = (w.batches.iter().find(|b| b.name == "shower"))
                .map_or(0.0, |b| b.instances.iter().filter(|m| m.x_axis.length() > 0.0).map(|m| m.w_axis.y).fold(9.0, f32::min));
            w.report("lowest", low);
        });
        let script = "wait 20\nexpect shower.drops 0\nwait 50\nexpect shower.drops 30\nexpect lowest < 1.0\n\
                      wait 60\nexpect shower.drops > 1\nexpect shower.drops < 30\nwait 60\nexpect shower.drops 0";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn a_burst_goes_all_at_once_lies_on_the_ground_and_is_gone() {
        let mut world = World::new();
        world.set_terrain(crate::Terrain::from_fn(16, 1.0, |_, _| 0.0));
        world.add_player(Vec3::ZERO, 0.0);
        let chip = world.add_mesh(Mesh::cuboid(Vec3::new(1.0, 3.0, 1.0), [1.0; 3]));
        let chips = Spray { from: Vec3::ZERO, mouth: 0.02, way: Vec3::ZERO, spread: Vec3::splat(1.0), fall: 9.8, life: 1.0, count: 20, size: [0.005; 2], thick: 0.0 };
        world.add_burst("chips", chip, Look::Plain, chips);
        world.on_step(|w| {
            if w.frame == 30 {
                w.burst("chips", Vec3::new(1.0, 1.0, 1.0), Vec3::Y);
            }
            let low = (w.batches.iter().find(|b| b.name == "chips"))
                .map_or(0.0, |b| b.instances.iter().filter(|m| m.x_axis.length() > 0.0).map(|m| m.w_axis.y).fold(9.0, f32::min));
            w.report("lowest", low);
        });
        let script = "wait 20\nexpect chips.drops 0\nwait 12\nexpect chips.drops 20\nwait 25\n\
                      expect lowest < 0.5\nexpect lowest > -0.01\nwait 60\nexpect chips.drops 0";
        assert_eq!(run_script(world, script), 0);
    }
}
