//! The bug key: what a person was doing, kept so that a script can do it again. `Recorder` writes down
//! what reaches the world before each step, in the words of a script; `save` puts that in a folder of
//! `reports/` with a picture, where everything is and what the game had saved as it started.

use std::collections::BTreeSet;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use image::RgbaImage;
use rapier3d::glamx::{Vec2, Vec3};

use crate::World;
use crate::script::{is_key, state};

/// Frames between two checks that a replay still goes as the recording did.
const CHECK: u64 = 600;
/// What a game saves is kept in memory from its start: no file over this, in bytes, nor more in all.
const MOST: usize = 32 << 20;

/// Everything that reached the world since its start, as script lines. What it holds besides is as a
/// script has it before its first line, so that only changes are written.
pub(crate) struct Recorder {
    lines: String,
    /// The keys down in the frames not written yet, and how many those are.
    held: BTreeSet<String>,
    frames: u32,
    window: (u32, u32),
    clock: (u64, u64),
    unfocused: bool,
    mouse: Option<Vec2>,
    sticks: [Vec2; 2],
}

impl Recorder {
    pub(crate) fn new() -> Recorder {
        Recorder {
            lines: String::new(),
            held: BTreeSet::new(),
            frames: 0,
            window: (1280, 720),
            clock: (0, 0),
            unfocused: false,
            mouse: None,
            sticks: [Vec2::ZERO; 2],
        }
    }

    /// The step about to be made, with all that has come since the last.
    pub(crate) fn before_step(&mut self, world: &World) {
        let mut new = String::new();
        if world.window != self.window {
            self.window = world.window;
            let _ = writeln!(new, "window {}x{}", self.window.0, self.window.1);
        }
        if world.clock != self.clock {
            self.clock = world.clock;
            let _ = writeln!(new, "clock {}", self.clock.0);
        }
        if world.unfocused != self.unfocused {
            self.unfocused = world.unfocused;
            new += if self.unfocused { "focus off\n" } else { "focus on\n" };
        }
        if world.mouse != self.mouse {
            self.mouse = world.mouse;
            let _ = match self.mouse {
                Some(at) => writeln!(new, "mouse {} {}", at.x, at.y),
                None => writeln!(new, "mouse off"),
            };
        }
        for (side, name) in ["left", "right"].into_iter().enumerate() {
            let at = world.sticks[side];
            if at != self.sticks[side] {
                self.sticks[side] = at;
                let _ = writeln!(new, "stick {name} {} {} exact", at.x, at.y);
            }
        }
        if world.wheel_new != 0.0 {
            let _ = writeln!(new, "roll {}", world.wheel_new);
        }
        if world.drag_new != Vec2::ZERO && !world.free_mouse {
            let _ = writeln!(new, "drag {} {}", world.drag_new.x, world.drag_new.y);
        }
        for (name, what) in &world.told {
            let _ = writeln!(new, "tell {name} {what}");
        }
        // a key that no script can name is left out, or none of it could be played
        let held: BTreeSet<String> =
            world.keys_down.union(&world.keys_new).filter(|k| is_key(k)).cloned().collect();
        // down already, and pressed once more since
        for key in world.keys_new.iter().filter(|k| self.held.contains(*k)) {
            let _ = writeln!(new, "tap {key}");
        }
        if world.closing {
            self.flush();
            self.lines += &new;
            self.lines += "close\n";
        } else if new.is_empty() && held == self.held {
            self.frames += 1;
        } else {
            self.flush();
            self.lines += &new;
            (self.held, self.frames) = (held, 1);
        }
    }

    /// The step has been made.
    pub(crate) fn after_step(&mut self, world: &World) {
        if world.frame.is_multiple_of(CHECK) {
            self.flush();
            let _ = writeln!(self.lines, "expect state {:016x}", world.fingerprint());
        }
    }

    /// Write down the frames that have not been. The keys stay as they are: a line that names them
    /// again does not press them again.
    fn flush(&mut self) {
        if self.frames > 0 {
            let keys: Vec<&str> = self.held.iter().map(String::as_str).collect();
            let keys = if keys.is_empty() { "wait".into() } else { keys.join("+") };
            let _ = writeln!(self.lines, "{keys} {}", self.frames);
            self.frames = 0;
        }
    }
}

/// What a game had saved as it started: the name it gave `data_dir`, and each file there by its path.
struct Data {
    name: String,
    files: Vec<(PathBuf, Vec<u8>)>,
    /// Files too big to keep.
    left: Vec<PathBuf>,
}

static DATA: Mutex<Vec<Data>> = Mutex::new(Vec::new());

/// Keep what is in a game's folder, the first time it asks where that is.
pub(crate) fn remember(name: &str, folder: &Path) {
    // a panic elsewhere does not spoil a list that is only added to
    let mut kept = DATA.lock().unwrap_or_else(|e| e.into_inner());
    if kept.iter().any(|d| d.name == name) {
        return;
    }
    let (mut files, mut left, mut room) = (Vec::new(), Vec::new(), MOST);
    for file in files_in(folder) {
        let inside = file.strip_prefix(folder).expect("found in it").to_path_buf();
        let size = std::fs::metadata(&file).map_or(usize::MAX, |m| m.len() as usize);
        match std::fs::read(&file) {
            Ok(bytes) if size <= room => {
                room -= size;
                files.push((inside, bytes));
            }
            _ => left.push(inside),
        }
    }
    kept.push(Data { name: name.into(), files, left });
}

/// Every file in a folder and the folders in it, in order; none if it is not there.
fn files_in(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut entries: Vec<_> = std::fs::read_dir(folder).into_iter().flatten().flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => found.extend(files_in(&entry.path())),
            Ok(kind) if kind.is_file() => found.push(entry.path()),
            _ => {}
        }
    }
    found
}

/// Copy all that is in one folder to another, which is made if need be.
pub(crate) fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::read_dir(from)?;
    std::fs::create_dir_all(to)?;
    for file in files_in(from) {
        let there = to.join(file.strip_prefix(from).expect("found in it"));
        std::fs::create_dir_all(there.parent().expect("a file is in a folder"))?;
        std::fs::copy(file, there)?;
    }
    Ok(())
}

/// Write a report into a new folder of `reports`, numbered after the last, and say which. After a
/// `crash` the world is part way through a step, so it has no fingerprint to come to.
pub(crate) fn save(
    reports: &Path,
    world: &mut World,
    picture: Option<RgbaImage>,
    about: &str,
    crash: bool,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(reports)?;
    // they hold what a player has saved, so git leaves them alone
    let ignore = reports.join(".gitignore");
    if !ignore.exists() {
        std::fs::write(ignore, "*\n")?;
    }
    let numbers = std::fs::read_dir(reports)?.flatten().filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok());
    let folder = reports.join(format!("{:03}", numbers.max().unwrap_or(0) + 1));
    std::fs::create_dir(&folder)?;

    let state = world.fingerprint();
    if let Some(recorder) = &mut world.recorder {
        recorder.flush();
        let mut replay = String::from("# Everything done since the game started. Play it with --data on the folder `data` beside it.\n");
        replay += &recorder.lines;
        if !crash {
            let _ = writeln!(replay, "expect state {state:016x}");
        }
        std::fs::write(folder.join("replay.txt"), replay)?;
    }
    let mut says = String::from(about);
    let _ = writeln!(says, "engine {} program {}", env!("CARGO_PKG_VERSION"), program());
    says += &around(world);
    for data in DATA.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        for (file, bytes) in &data.files {
            let there = folder.join("data").join(&data.name).join(file);
            std::fs::create_dir_all(there.parent().expect("a file is in a folder"))?;
            std::fs::write(there, bytes)?;
        }
        for file in &data.left {
            let _ = writeln!(says, "left out of data, as too big or not readable: {}", file.display());
        }
    }
    std::fs::create_dir_all(folder.join("data"))?;
    std::fs::write(folder.join("says.txt"), says)?;
    std::fs::write(folder.join("scene.txt"), scene(world))?;
    if let Some(picture) = picture {
        picture.save(folder.join("picture.png")).map_err(std::io::Error::other)?;
    }
    Ok(folder)
}

/// Which build this is, as a replay is only exact on the same one: its size and when it was made.
fn program() -> String {
    let made = std::env::current_exe().and_then(std::fs::metadata).and_then(|m| Ok((m.len(), m.modified()?)));
    made.map_or("unknown".into(), |(size, when)| {
        let since = when.duration_since(std::time::UNIX_EPOCH).map_or(0, |s| s.as_secs());
        format!("bytes={size} built={since}")
    })
}

/// In words, with no picture taken: the player, the camera, the text on screen, what has gone into
/// what, and what is near.
fn around(world: &World) -> String {
    let mut out = format!("{}\n", state(world));
    let (eye, target) = world.camera();
    let _ = writeln!(out, "camera at={:.2},{:.2},{:.2} to={:.2},{:.2},{:.2}", eye.x, eye.y, eye.z, target.x, target.y, target.z);
    if let Some(hour) = world.hour {
        let _ = writeln!(out, "hour {hour:.2}");
    }
    for (at, size, text) in world.texts() {
        let _ = writeln!(out, "text at={:.0},{:.0} size={size} {text:?}", at.x, at.y);
    }
    for (&(a, b), depth) in &world.clips {
        let _ = writeln!(out, "clip a={} b={} depth={depth:.3}", world.name(a), world.name(b));
    }
    let from = world.player_motion().map_or(eye, |m| m.feet);
    let mut near: Vec<(f32, &str, Vec3)> = world
        .things
        .iter()
        .filter_map(|t| {
            let at = world.thing_pose(&t.name)?.translation;
            Some((at.distance(from), t.name.as_str(), at))
        })
        .filter(|&(far, name, _)| far < 30.0 && name != "player")
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (far, name, at) in near.into_iter().take(40) {
        let _ = writeln!(out, "near name={name} distance={far:.1} at={:.2},{:.2},{:.2}", at.x, at.y, at.z);
    }
    out
}

/// Lines that put everyone and everything that can move where it is, in any build that still has
/// it, and the camera where it was. What the game keeps for itself is not in it.
fn scene(world: &World) -> String {
    let mut out = String::from("# Where everything was, for a game that is past its menus. `camera follow` gives the camera back.\n");
    let mut told = BTreeSet::new();
    for thing in &world.things {
        let body = &world.physics.bodies[thing.body];
        // a name can be put only once, and one with a quote in it not at all
        if (body.is_fixed() && !thing.moved) || thing.name.contains('"') || !told.insert(thing.name.as_str()) {
            continue;
        }
        let Some(pose) = world.thing_pose(&thing.name) else { continue };
        let (at, turned) = (pose.translation, pose.rotation);
        let _ = write!(out, "put \"{}\" {} {} {} ", thing.name, at.x, at.y, at.z);
        let _ = if world.is_person(thing.body) {
            let ahead = turned * Vec3::Z;
            writeln!(out, "{}", ahead.x.atan2(ahead.z).to_degrees())
        } else {
            writeln!(out, "{} {} {} {}", turned.x, turned.y, turned.z, turned.w)
        };
    }
    if let Some(hour) = world.hour {
        let _ = writeln!(out, "hour {hour}");
    }
    let (eye, target) = world.camera();
    let _ = writeln!(out, "camera {} {} {} {} {} {}", eye.x, eye.y, eye.z, target.x, target.y, target.z);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Input, Terrain, run_script};

    /// A game that reads all there is to read, and says in its reports what it has read.
    fn game() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(64, 2.0, |x, z| (x * 0.2).sin() + (z * 0.15).cos()));
        world.add_box("old crate", Vec3::new(0.3, 2.5, 3.0), Vec3::splat(0.4), [1.0; 3], true);
        world.add_player(Vec3::new(0.0, 1.2, 0.0), 0.0);
        let mut sum = [0.0; 7];
        world.on_step(move |w| {
            sum[0] += w.pressed("KeyE") as u8 as f32;
            sum[1] += w.held("KeyE") as u8 as f32;
            sum[2] += w.wheel();
            sum[3] += w.mouse().map_or(0.5, |m| m.x) * 0.01 + w.screen().x * 0.001;
            sum[4] += w.left_stick().x + w.right_stick().y + w.focused() as u8 as f32;
            sum[5] = (w.clock() % 100_000) as f32;
            sum[6] += w.told("more").map_or(0.0, |more| more.parse().unwrap());
            if w.pressed("Tab") {
                w.free_mouse = !w.free_mouse;
            }
            for (name, value) in ["pressed", "held", "wheel", "mouse", "sticks", "clock", "told"].into_iter().zip(sum) {
                w.report(name, value);
            }
        });
        world
    }

    /// Hands at the controls, as chance has it, between one step and the next.
    fn fumble(world: &mut World, chance: &mut impl FnMut(u32) -> u32) {
        const KEYS: [&str; 7] = ["KeyW", "KeyD", "KeyE", "Space", "ShiftLeft", "Tab", "MouseLeft"];
        if chance(6) == 0 {
            world.hold(KEYS[chance(7) as usize]);
        }
        if chance(6) == 0 {
            world.release(KEYS[chance(7) as usize]);
        }
        if chance(3) == 0 {
            world.drag_new += Vec2::new(chance(90) as f32 / 7.0 - 6.0, chance(50) as f32 / 9.0 - 3.0);
        }
        match chance(60) {
            11 => world.tell("more", &chance(9).to_string()),
            0 => world.mouse = Some(Vec2::new(chance(1280) as f32 / 3.0, 7.7)),
            1 => world.mouse = None,
            2 => world.wheel_new += 0.3,
            3 => world.sticks[chance(2) as usize] = Vec2::new(0.1 * chance(9) as f32, 1.0 / 3.0),
            4 => world.sticks = [Vec2::ZERO; 2],
            5 => world.focus(false),
            6 | 7 => world.focus(true),
            8 => world.resized(800 + chance(900), 700),
            9 => world.set_clock(1_700_000_000 + u64::from(chance(9000))),
            // let go and pressed again before a step has seen it up
            10 => {
                world.hold("KeyE");
                world.release("KeyE");
                world.hold("KeyE");
            }
            _ => {}
        }
    }

    #[test]
    fn what_was_done_by_hand_is_done_again_by_the_script() {
        for seed in 1..=8u32 {
            let mut state = seed;
            let mut chance = |below: u32| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 8) % below
            };
            let mut world = game();
            world.recorder = Some(Recorder::new());
            for _ in 0..1500 {
                fumble(&mut world, &mut chance);
                world.step(&Input::default());
            }
            assert!(world.value("pressed").unwrap() > 10.0 && world.value("clock").unwrap() > 0.0);
            let recorder = world.recorder.as_mut().unwrap();
            recorder.flush();
            let mut script = recorder.lines.clone();
            assert_eq!(script.matches("expect state").count(), 2);
            let _ = writeln!(script, "expect state {:016x}\nexpect frame 1500", world.fingerprint());
            assert_eq!(run_script(game(), &script), 0, "seed {seed}");
            // and one that goes otherwise is told
            assert_eq!(run_script(game(), &format!("KeyW 7\n{script}")), 1);
        }
    }

    /// A lake with a school that moves by itself, in a game that counts the breath held and lets bubbles go.
    fn lake() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(64, 1.0, |x, _| -5.0 + (x * 0.3).sin()));
        world.add_water(0.0, 32.0);
        world.add_player(Vec3::new(0.0, -1.35, 0.0), 0.0);
        let mesh = world.add_mesh(crate::Mesh::cuboid(Vec3::splat(0.1), [1.0; 3]));
        let school = |at: Vec3| vec![rapier3d::glamx::Mat4::from_translation(at)];
        let look = crate::Look::Fish;
        let levels = vec![(mesh, 20.0)];
        world.add_batch(crate::Batch { name: "school".into(), levels, instances: school(Vec3::ZERO), look, shadows: false });
        let (mut held, mut fish) = (0.0, Vec3::new(2.0, -3.0, 2.0));
        world.on_step(move |w| {
            let Some(m) = w.player_motion() else { return };
            let under = w.swimming("player").is_some_and(|s| s.under);
            held = if under { held + crate::DT } else { 0.0 };
            fish += (fish - m.feet).normalize_or_zero() * 0.01;
            w.move_batch("school", school(fish));
            if under && w.frame.is_multiple_of(50) {
                w.bubbles(m.feet, 6, 0.1);
            }
            w.report("breath", held);
        });
        world
    }

    #[test]
    fn a_dive_is_done_again_by_its_report() {
        let mut world = lake();
        world.recorder = Some(Recorder::new());
        let ways = [("KeyC", 200), ("KeyW", 90), ("Space", 40), ("ControlLeft", 130), ("KeyD", 77), ("PadEast", 60)];
        for (key, frames) in ways {
            world.hold(key);
            for _ in 0..frames {
                world.drag_new += Vec2::new(1.3, -0.4);
                world.step(&Input::default());
            }
            if key != "KeyW" {
                world.release(key);
            }
        }
        assert!(world.value("under") == Some(1.0) && world.value("breath").unwrap() > 3.0, "{:?}", world.value("breath"));
        let reports = std::env::temp_dir().join(format!("wayfire-report-dive-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&reports);
        let folder = save(&reports, &mut world, None, "", false).unwrap();
        let replay = std::fs::read_to_string(folder.join("replay.txt")).unwrap();
        assert_eq!(run_script(lake(), &format!("{replay}expect under 1\n")), 0);
        std::fs::remove_dir_all(&reports).unwrap();
    }

    #[test]
    fn a_report_holds_what_it_takes_to_come_back() {
        let home = std::env::temp_dir().join(format!("wayfire-report-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let saves = home.join("saves");
        std::fs::create_dir_all(saves.join("slots")).unwrap();
        std::fs::write(saves.join("slots/one.sav"), "as it started").unwrap();
        remember("report-test", &saves);
        std::fs::write(saves.join("slots/one.sav"), "as it went on").unwrap();
        remember("report-test", &saves);

        let mut world = game();
        world.recorder = Some(Recorder::new());
        world.hold("KeyW");
        (0..200).for_each(|_| world.step(&Input::default()));
        let reports = home.join("reports");
        let first = save(&reports, &mut world, None, "fps=60\n", false).unwrap();
        world.step(&Input::default());
        let second = save(&reports, &mut world, Some(RgbaImage::new(4, 4)), "", true).unwrap();
        assert_eq!((first.file_name().unwrap(), second.file_name().unwrap()), ("001".as_ref(), "002".as_ref()));

        let read = |folder: &Path, name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
        assert_eq!(read(&first, "data/report-test/slots/one.sav"), "as it started");
        assert_eq!(run_script(game(), &read(&first, "replay.txt")), 0);
        // saving once does not change what is saved next: the key is still down, and pressed once
        assert!(read(&second, "replay.txt").ends_with("KeyW 200\nKeyW 1\n"), "{}", read(&second, "replay.txt"));
        assert!(second.join("picture.png").exists() && !first.join("picture.png").exists());
        let says = read(&first, "says.txt");
        assert!(says.starts_with("fps=60\n") && says.contains("near name=old crate"), "{says}");
        // the scene puts things there without playing: the crate has been pushed out of its place
        let mut again = game();
        let (x, z) = (world.value("x").unwrap(), world.value("old crate.z").unwrap());
        assert!(z > 3.3, "{z}");
        again.step(&Input::default());
        let script = format!("{}expect x > {}\nexpect x < {}\n", read(&second, "scene.txt"), x - 0.01, x + 0.01);
        assert_eq!(run_script(again, &script), 0);

        // `--data` puts the folder back
        copy(&first.join("data"), &home.join("back")).unwrap();
        assert_eq!(std::fs::read_to_string(home.join("back/report-test/slots/one.sav")).unwrap(), "as it started");
        assert!(copy(&home.join("nowhere"), &home.join("back")).is_err());
        std::fs::remove_dir_all(&home).unwrap();
    }
}
