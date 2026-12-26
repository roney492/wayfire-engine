//! `soak SECONDS SEED [KEYS]`: random play that goes looking for trouble. It plays short episodes, each
//! made of script lines: walking into scenery and loose things, standing in the way of those who are on
//! their way somewhere, putting things there, steep ground, water, doors and the keys it is given.
//! For each new warning it writes the lines that led to it as a script in `found/`: a short one, with
//! the last episode alone, and a long one, with all that was played.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::PathBuf;

use rapier3d::glamx::Vec3;

use crate::{Look, World};

/// The widest slope, as the height of its normal, that one is put down on to walk from.
const GENTLE: f32 = 0.8;

pub(crate) struct Soak {
    seed: u64,
    chance: u64,
    keys: Vec<String>,
    /// The frame to stop at, and what the script did before the soak.
    until: u64,
    before: String,
    /// The lines of the episodes that are over, and of the one that is being played.
    all: String,
    episode: String,
    warned: Vec<(&'static str, String)>,
    cover: BTreeMap<String, u32>,
    found: BTreeMap<&'static str, u32>,
    /// The slowest step, in milliseconds, its frame, and how many took longer than a frame lasts.
    slowest: (f32, u64),
    slow: u32,
}

impl Soak {
    pub(crate) fn new(seconds: u32, seed: u64, keys: &[String], before: &str, world: &World) -> Soak {
        Soak {
            seed,
            chance: seed,
            keys: keys.to_vec(),
            until: world.frame + u64::from(seconds) * 60,
            before: before.into(),
            all: String::new(),
            episode: String::new(),
            warned: Vec::new(),
            cover: BTreeMap::new(),
            found: BTreeMap::new(),
            slowest: (0.0, 0),
            slow: 0,
        }
    }

    /// Splitmix64.
    fn roll(&mut self) -> u64 {
        self.chance = self.chance.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.chance;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.roll() % n.max(1) as u64) as usize
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * (self.roll() >> 40) as f32 / (1u64 << 24) as f32
    }

    pub(crate) fn warned(&mut self, kind: &'static str, line: String) {
        self.warned.push((kind, line));
    }

    pub(crate) fn took(&mut self, ms: f32, frame: u64) {
        if ms > self.slowest.0 {
            self.slowest = (ms, frame);
        }
        self.slow += u32::from(ms > 1000.0 * crate::DT);
    }

    /// The lines to play next, once what the last ones brought up is written down; none when the time
    /// is up, and then what to say.
    pub(crate) fn next(&mut self, world: &World) -> Result<String, String> {
        let mut said = String::new();
        for (kind, line) in std::mem::take(&mut self.warned) {
            let n = self.found.entry(kind).or_default();
            *n += 1;
            let name = format!("{kind}-{}-{n}", self.seed);
            let end = format!("expect warnings.{kind} 0\n");
            let _ = match self.write(&name, &line, &end) {
                Ok(script) => writeln!(said, "found kind={kind} script={}", script.display()),
                Err(e) => writeln!(said, "found kind={kind}, but cannot write it down: {e}"),
            };
        }
        print!("{said}");
        self.all += &std::mem::take(&mut self.episode);
        let running = format!("running-{}", self.seed);
        if world.quitting || world.frame >= self.until {
            for name in [format!("{running}.txt"), format!("{running}.long.txt")] {
                let _ = std::fs::remove_file(folder().join(name));
            }
            let mut told = String::from("cover");
            for (name, n) in &self.cover {
                let _ = write!(told, " {}={n}", name.replace(' ', "_"));
            }
            let (ms, frame) = self.slowest;
            let found: u32 = self.found.values().sum();
            let _ = write!(told, "\nsoaked seed={} found={found} slowest_ms={ms:.1} at_frame={frame} slow_steps={}", self.seed, self.slow);
            return Err(told);
        }
        self.episode = self.plan(world);
        // a crash ends everything at once, so what leads to it is written before it is played
        if let Err(e) = self.write(&running, "it stopped while this was played", "") {
            return Err(format!("cannot write in {}: {e}", folder().display()));
        }
        Ok(self.episode.clone())
    }

    fn write(&self, name: &str, why: &str, end: &str) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(folder())?;
        let short = folder().join(format!("{name}.txt"));
        std::fs::write(&short, format!("# {why}\n{}{}{end}", self.before, self.episode))?;
        std::fs::write(folder().join(format!("{name}.long.txt")), format!("# {why}\n{}{}{}{end}", self.before, self.all, self.episode))?;
        Ok(short)
    }

    fn covers(&mut self, name: &str) {
        *self.cover.entry(name.into()).or_default() += 1;
    }

    /// One episode, of a kind there is something for; with nothing at all, a walk.
    fn plan(&mut self, world: &World) -> String {
        for _ in 0..12 {
            let lines = match self.below(9) {
                0 | 1 => self.into_scenery(world),
                2 => self.into_thing(world),
                3 => self.in_the_way(world),
                4 => self.shoved(world),
                5 => self.steep(world),
                6 => self.wet(world),
                7 => self.door(world),
                _ => self.keys(world),
            };
            if let Some(lines) = lines {
                // so that the episode alone starts in the same light, with everyone about the same business
                let hour = world.hour.map_or(String::new(), |hour| format!("hour {hour}\n"));
                return hour + &lines;
            }
        }
        format!("turn {:.0}\nforward 120\n{}", self.between(-180.0, 180.0), self.wiggle())
    }

    /// Every way in turn, which gets anybody out who is not shut in.
    fn wiggle(&mut self) -> String {
        "forward 65\nright 65\nback 65\nleft 65\n".into()
    }

    /// Somewhere to stand so far from a point, on what is under it, and the line that puts the player
    /// there facing it.
    fn facing(&mut self, world: &World, target: Vec3, far: f32) -> Option<String> {
        for _ in 0..16 {
            let angle = self.between(0.0, std::f32::consts::TAU);
            let (x, z) = (target.x + angle.sin() * far, target.z + angle.cos() * far);
            let Some(feet) = floor(world, Vec3::new(x, target.y + 1.0, z)) else { continue };
            let ground = world.height_at(x, z)?;
            let gentle = feet.y > ground + 0.1 || world.normal_at(x, z).y > GENTLE;
            if gentle && world.water_depth(feet) < 0.6 && free(world, feet) && world.room_at(feet, 0.4) {
                return Some(put("player", feet + Vec3::Y * 0.02, target));
            }
        }
        None
    }

    /// Into something from a few steps off, over it and along it.
    fn bump(&mut self, world: &World, target: Vec3) -> Option<String> {
        let start = self.facing(world, target, 3.0)?;
        let way = ["forward 130", "forward+run 60", "forward 60\nforward+run+jump 40"][self.below(3)];
        let side = ["left", "right"][self.below(2)];
        Some(format!("{start}wait 10\n{way}\nforward+{side} 60\n{}", self.wiggle()))
    }

    fn into_scenery(&mut self, world: &World) -> Option<String> {
        let names: BTreeSet<&str> =
            world.batches.iter().filter(|b| !b.instances.is_empty() && !matches!(b.look, Look::Glass | Look::Smoke)).map(|b| b.name.as_str()).collect();
        // each kind as often as the next, however few there are of it
        let least = names.iter().map(|n| self.cover.get(*n).copied().unwrap_or(0)).min()?;
        let names: Vec<&str> = names.into_iter().filter(|n| self.cover.get(*n).copied().unwrap_or(0) == least).collect();
        let name = names[self.below(names.len())];
        let places: Vec<_> = world.batches.iter().filter(|b| b.name == name).flat_map(|b| &b.instances).collect();
        let at = places[self.below(places.len())].w_axis.truncate();
        let ground = world.height_at(at.x, at.z)?;
        self.covers(name);
        self.bump(world, Vec3::new(at.x, ground, at.z))
    }

    /// The things that lie about, by name and place.
    fn loose(world: &World) -> Vec<(&str, Vec3)> {
        let doors = world.hinged();
        let loose = |t: &&crate::world::Thing| {
            world.physics.bodies[t.body].is_dynamic() && !world.is_person(t.body) && !doors.contains(&t.name.as_str())
        };
        world.things.iter().filter(loose).map(|t| (t.name.as_str(), world.physics.bodies[t.body].translation())).collect()
    }

    fn into_thing(&mut self, world: &World) -> Option<String> {
        let things = Soak::loose(world);
        let (_, at) = *things.get(self.below(things.len()))?;
        self.covers("loose");
        self.bump(world, at)
    }

    /// Someone on their way, and the place two steps ahead of them.
    fn ahead(&mut self, world: &World) -> Option<(Vec3, Vec3)> {
        let going: Vec<_> = world
            .people()
            .iter()
            .filter(|p| p.name != "player" && !p.held)
            .filter_map(|p| Some((p.feet, p.to?)))
            .filter(|(feet, to)| Vec3::new(to.x - feet.x, 0.0, to.z - feet.z).length() > 4.0)
            .collect();
        let (feet, to) = *going.get(self.below(going.len()))?;
        let way = Vec3::new(to.x - feet.x, 0.0, to.z - feet.z).normalize();
        let there = feet + way * 1.8;
        let there = floor(world, there + Vec3::Y)?;
        // wide enough for a crate too, and nobody there
        (free(world, there) && world.room_at(there, 0.6)).then_some((there, feet))
    }

    fn in_the_way(&mut self, world: &World) -> Option<String> {
        let (there, feet) = self.ahead(world)?;
        self.covers("walkers");
        Some(format!("{}wait 900\n", put("player", there + Vec3::Y * 0.02, feet)))
    }

    fn shoved(&mut self, world: &World) -> Option<String> {
        let things = Soak::loose(world);
        let (name, _) = *things.get(self.below(things.len()))?;
        let (there, feet) = self.ahead(world)?;
        self.covers("shoved");
        Some(format!("{}wait 900\n", put(name, there + Vec3::Y * 0.6, feet)))
    }

    /// Somewhere on the ground that `fits`.
    fn ground(&mut self, world: &World, fits: impl Fn(Vec3, Vec3) -> bool) -> Option<Vec3> {
        let half = world.ground_half()? - 4.0;
        for _ in 0..200 {
            let (x, z) = (self.between(-half, half), self.between(-half, half));
            let at = Vec3::new(x, world.height_at(x, z)?, z);
            if fits(at, world.normal_at(x, z)) {
                return Some(at);
            }
        }
        None
    }

    fn steep(&mut self, world: &World) -> Option<String> {
        let at = self.ground(world, |at, normal| normal.y < 0.72 && normal.y > 0.2 && world.water_depth(at) == 0.0)?;
        self.covers("steep");
        let normal = world.normal_at(at.x, at.z);
        let start = put("player", at + Vec3::Y * 0.1, at - Vec3::new(normal.x, 0.0, normal.z));
        let side = ["left", "right"][self.below(2)];
        Some(format!("{start}forward 200\n{side} 60\nforward+run 80\njump 5\nwait 60\nback 150\n{}", self.wiggle()))
    }

    fn wet(&mut self, world: &World) -> Option<String> {
        let at = self.ground(world, |at, _| (0.1..0.6).contains(&world.water_depth(at)))?;
        self.covers("water");
        // on down the bed
        let normal = world.normal_at(at.x, at.z);
        let start = put("player", at + Vec3::Y * 0.02, at + Vec3::new(normal.x, 0.0, normal.z));
        Some(format!("{start}forward+run 200\nwait 60\nforward+jump 60\nleft 60\nback 200\n{}", self.wiggle()))
    }

    fn door(&mut self, world: &World) -> Option<String> {
        let doors = world.hinged();
        let name = *doors.get(self.below(doors.len()))?;
        let at = world.thing_pose(name)?.translation;
        let start = self.facing(world, at, 1.6)?;
        self.covers("doors");
        Some(format!("{start}wait 10\n{}forward+run 60\nback 30\nforward 60\nright 40\n{}", self.press(2), self.wiggle()))
    }

    /// So many of the keys, one after another.
    fn press(&mut self, times: usize) -> String {
        let mut lines = String::new();
        for _ in 0..times.min(self.keys.len() * times) {
            let which = self.below(self.keys.len());
            let key = self.keys[which].clone();
            let _ = writeln!(lines, "{key} {}\nwait {}", 1 + self.below(20), 5 + self.below(60));
        }
        lines
    }

    /// The game's own keys, near somebody or something.
    fn keys(&mut self, world: &World) -> Option<String> {
        if self.keys.is_empty() {
            return None;
        }
        // fixed things too: a lever is one
        let near: Vec<Vec3> = world
            .things
            .iter()
            .filter(|t| t.name != "player" && !matches!(t.look, Look::Ground | Look::Water))
            .filter_map(|t| Some(world.thing_pose(&t.name)?.translation))
            .collect();
        let at = *near.get(self.below(near.len()))?;
        let start = self.facing(world, at, 1.2)?;
        self.covers("keys");
        let (one, two) = (self.press(3), self.press(3));
        Some(format!("{start}wait 10\n{one}turn {:.0}\nforward 40\n{two}{}", self.between(-90.0, 90.0), self.wiggle()))
    }
}

/// The floor under a point; none if the point is inside something.
fn floor(world: &World, from: Vec3) -> Option<Vec3> {
    let y = world.floor_below(from)?;
    (y < from.y - 0.01).then_some(Vec3::new(from.x, y, from.z))
}

/// Whether nobody stands there, no door swings there, and it is level: on a chair one would be in the
/// table, whose top is no higher over the seat than a step.
fn free(world: &World, feet: Vec3) -> bool {
    let doors = world.hinged();
    let level = [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z]
        .iter()
        .all(|way| world.floor_below(feet + *way * 0.35 + Vec3::Y).is_some_and(|y| (y - feet.y).abs() < 0.25));
    level
        && world.people().iter().all(|p| p.name == "player" || p.feet.distance(feet) > 1.0)
        && doors.iter().filter_map(|d| world.thing_pose(d)).all(|d| d.translation.distance(feet) > 1.3)
}

fn folder() -> PathBuf {
    "found".into()
}

/// The line that puts something somewhere, facing a point.
fn put(name: &str, at: Vec3, toward: Vec3) -> String {
    let yaw = (toward.x - at.x).atan2(toward.z - at.z).to_degrees();
    format!("put \"{name}\" {} {} {} {yaw}\n", at.x, at.y, at.z)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::run_script;
    use crate::{Mesh, Terrain};
    use rapier3d::prelude::{Pose, SharedShape};

    /// Flat, with one thing in it, solid or not.
    fn scene(solid: bool) -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(24, 2.0, |_, _| 0.0));
        let mesh = world.add_mesh(Mesh::cuboid(Vec3::new(0.6, 1.0, 0.6), [1.0; 3]));
        let at = Vec3::new(3.0, 1.0, 5.0);
        let shape = solid.then(|| (SharedShape::cuboid(0.6, 1.0, 0.6), Pose::from_translation(at)));
        world.add_static("post", mesh, rapier3d::glamx::Mat4::from_translation(at), shape);
        world.add_box("crate", Vec3::new(3.0, 0.3, 1.0), Vec3::splat(0.3), [1.0; 3], true);
        world.add_player(Vec3::ZERO, 0.0);
        world
    }

    #[test]
    fn a_soak_writes_a_script_that_does_it_again_and_is_quiet_when_all_is_well() {
        // keys are pressed near things, and these walks go through one that is not solid
        assert_eq!(run_script(scene(true), "wait 5\nsoak 60 770 KeyE\nexpect warnings 0"), 0);
        assert!(!folder().join("running-770.txt").exists());
        assert_eq!(run_script(scene(false), "wait 5\nsoak 60 771 KeyE\nexpect warnings.through 1"), 0);
        let [short, long] = ["through-771-1.txt", "through-771-1.long.txt"].map(|name| folder().join(name));
        let script = std::fs::read_to_string(&long).expect("written");
        assert_eq!(run_script(scene(false), &script), 1, "it comes again");
        assert_eq!(run_script(scene(true), &script), 0, "and not once it is mended");
        assert!(std::fs::read_to_string(&short).expect("written").len() <= script.len());
        let _ = (std::fs::remove_file(short), std::fs::remove_file(long));
        let _ = std::fs::remove_dir(folder());
    }
}
