//! What a game costs while its world moves: the step and the picture, frame after frame, with no
//! screen to wait for. The script word `bench` times them. `--bench [SCRIPT]` plays a script
//! (`bench.txt` if there is one) once for each row of settings, each time in a new game, so that
//! every row is of the same frames, and writes one table.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Instant;

use crate::quality::{Quality, of};
use crate::{Graphics, Input, Renderer, World};

/// What a game run for one row is told: `size=WxH` and the settings that are not the game's own.
pub(crate) const ROW: &str = "WAYFIRE_BENCH_ROW";
/// Played when the game has no `bench.txt`: a second to settle, then ten in which the camera goes
/// once round.
const PLAIN: &str = "wait 60\nbench around 600";
const SIZES: [&str; 3] = ["1920x1080", "1280x720", "2560x1440"];
/// With no setting asked for, each of these is tried alone at the first size.
const CHANGES: [&str; 7] = ["msaa=4", "shadows=low", "shadows=off", "scale=0.5", "bounce=off", "hair=off", "graphics=low"];
const USAGE: &str = "--bench [SCRIPT.txt] [--sizes WxH,WxH] [--msaa 1,4] [--shadows off,low,high] [--scale 0.5,1] [--bounce off,on] [--hair off,on] [--graphics low,high]";

fn size_of(text: &str) -> Option<(u32, u32)> {
    let (width, height) = text.split_once('x')?;
    let side = |s: &str| s.parse().ok().filter(|n| (1..=8192).contains(n));
    Some((side(width)?, side(height)?))
}

/// The script and the rows that the arguments after `--bench` ask for.
fn asked(args: &[String]) -> Result<(Option<&str>, Vec<String>), String> {
    let (mut script, mut sizes, mut lists) = (None, SIZES.to_vec(), Vec::new());
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        let Some(name) = arg.strip_prefix("--") else {
            script = Some(arg);
            continue;
        };
        let values: Vec<&str> = args.next().ok_or(format!("{arg} needs a value"))?.split(',').collect();
        let fits = |value: &&str| match name {
            "sizes" => size_of(value).is_some(),
            "graphics" => ["low", "high"].contains(value),
            _ => Quality::default().set(name, value),
        };
        if let Some(wrong) = values.iter().find(|v| !fits(v)) {
            return Err(format!("cannot read {arg} {wrong}"));
        }
        if name == "sizes" { sizes = values } else { lists.push((name, values)) }
    }
    let mut rows: Vec<String> = sizes.iter().map(|size| format!("size={size}")).collect();
    if lists.is_empty() {
        rows.extend(CHANGES.map(|change| format!("size={} {change}", sizes[0])));
    }
    for (name, values) in lists {
        rows = rows.iter().flat_map(|row| values.iter().map(move |value| format!("{row} {name}={value}"))).collect();
    }
    Ok((script, rows))
}

/// `--bench`: in the game that was started, the table; in one it starts for a row, that row.
pub(crate) fn run(args: &[String], data: Option<&Path>, build: impl FnOnce() -> World) -> i32 {
    let (script, rows) = match asked(args) {
        Ok(asked) => asked,
        Err(e) => {
            eprintln!("{e}\nusage: {USAGE}");
            return 2;
        }
    };
    let script = script.or_else(|| Path::new("bench.txt").is_file().then_some("bench.txt"));
    let text = match script.map(std::fs::read_to_string).transpose() {
        Ok(text) => text.unwrap_or_else(|| PLAIN.into()),
        Err(e) => {
            eprintln!("cannot read {}: {e}", script.unwrap_or_default());
            return 2;
        }
    };
    if std::env::var_os(ROW).is_none() {
        return all(&rows);
    }
    let home = crate::sandbox(data);
    let code = crate::script::run_script(build(), &text);
    let _ = std::fs::remove_dir_all(home);
    code
}

/// Each row in a game of its own, and then the table. The `expect`s of the script are judged in the
/// first row, so put the size a budget is for first.
fn all(rows: &[String]) -> i32 {
    let mut found = Vec::new();
    let mut code = 0;
    for (n, row) in rows.iter().enumerate() {
        eprintln!("{}/{}: {row}", n + 1, rows.len());
        let ran = std::env::current_exe().and_then(|program| {
            Command::new(program).args(std::env::args_os().skip(1)).env(ROW, row).stdin(Stdio::null()).output()
        });
        let ran = match ran {
            Ok(ran) => ran,
            Err(e) => {
                eprintln!("cannot run the game again: {e}");
                return 2;
            }
        };
        let told = String::from_utf8_lossy(&ran.stdout);
        let lines: Vec<String> = told.lines().filter(|l| l.starts_with("bench ")).map(String::from).collect();
        if !matches!(ran.status.code(), Some(0 | 1)) || lines.is_empty() {
            eprintln!("{told}{}no figures from this row ({})", String::from_utf8_lossy(&ran.stderr), ran.status);
            return 2;
        }
        if n == 0 && !ran.status.success() {
            told.lines().filter(|l| l.starts_with("fail ")).for_each(|l| println!("{l}"));
            eprint!("{}", String::from_utf8_lossy(&ran.stderr));
            code = 1;
        }
        found.push(lines);
    }
    write(&table(&found));
    code
}

/// Where the table goes: a port with no console sends it elsewhere from here.
fn write(table: &str) {
    println!("{table}");
}

/// One table of what each row's game said: a `bench` line for each `bench` in the script.
fn table(found: &[Vec<String>]) -> String {
    const COLUMNS: [(&str, &str); 14] = [
        ("size", "size"),
        ("msaa", "msaa"),
        ("shadows", "shadows"),
        ("scale", "scale"),
        ("bounce", "bounce"),
        ("hair", "hair"),
        ("graphics", "graphics"),
        ("step_ms", "step ms"),
        ("step_p99_ms", "step p99"),
        ("frame_ms", "frame ms"),
        ("p95_ms", "p95"),
        ("p99_ms", "p99"),
        ("worst_ms", "worst"),
        ("fps", "fps"),
    ];
    let value = |line: &str, name: &str| {
        let words = line.split(" card=").next().unwrap_or_default().split(' ');
        words.filter_map(|w| w.split_once('=')).find(|w| w.0 == name).map_or(String::new(), |w| w.1.to_string())
    };
    let first = found.first().and_then(|lines| lines.first()).map_or("", String::as_str);
    let card = first.split_once(" card=").map_or("unknown", |(_, card)| card);
    let scenes = found.iter().map(Vec::len).max().unwrap_or(0);
    // with several `bench` lines in a script, each row says which it is of and how long that was
    let many = scenes > 1;
    let mut rows: Vec<Vec<String>> = vec![COLUMNS.iter().map(|c| c.1.to_string()).collect()];
    if many {
        rows[0].splice(0..0, ["scene".into(), "frames".into()]);
    }
    for scene in 0..scenes {
        for line in found.iter().filter_map(|lines| lines.get(scene)) {
            let mut row: Vec<String> = COLUMNS.iter().map(|c| value(line, c.0)).collect();
            if many {
                row.splice(0..0, [(scene + 1).to_string(), value(line, "frames")]);
            }
            rows.push(row);
        }
    }
    let wide: Vec<usize> = (0..rows[0].len()).map(|i| rows.iter().map(|r| r[i].len()).max().unwrap_or(0)).collect();
    rows.insert(1, wide.iter().map(|&w| "-".repeat(w)).collect());
    let line = |row: &Vec<String>| {
        let cells: String = row.iter().zip(&wide).map(|(cell, &w)| format!(" {cell:>w$} |")).collect();
        format!("|{cells}")
    };
    let each = if many { String::new() } else { format!("{} frames a row; ", value(first, "frames")) };
    format!(
        "graphics card: {card}\n{each}a frame is one step and one picture, the card waited for, no vsync; times in ms\n\n{}",
        rows.iter().map(line).collect::<Vec<_>>().join("\n")
    )
}

/// The value that `share` of the sorted ones do not go over.
fn percentile(sorted: &[f32], share: f32) -> f32 {
    sorted[((sorted.len() as f32 * share).ceil() as usize).clamp(1, sorted.len()) - 1]
}

fn mean(times: &[f32]) -> f32 {
    times.iter().sum::<f32>() / times.len() as f32
}

/// The script word `bench`: so many live frames, each a step and a picture drawn as the window draws
/// it, with the keys held. `around` turns the camera once round meanwhile. Says what they took and
/// leaves it in the world, for `expect`; none if the game has left.
pub(crate) fn word(
    r: &mut Renderer,
    world: &mut World,
    mut input: Input,
    keys: &[String],
    frames: u32,
    around: bool,
) -> Option<String> {
    let row = std::env::var(ROW).unwrap_or_default();
    let told = |name: &str| row.split(' ').find_map(|w| w.split_once('=').filter(|w| w.0 == name).map(|w| w.1));
    let (width, height) = told("size").and_then(size_of).unwrap_or((1920, 1080));
    let graphics = told("graphics").map(|g| if g == "low" { Graphics::Low } else { Graphics::High });
    if around {
        input.turn = std::f32::consts::TAU / frames as f32;
    }
    let was = world.window;
    world.resized(width, height);
    world.draw_ground();
    world.graphics = graphics.unwrap_or(world.graphics);
    r.fit(world);
    let out = crate::render::target(&r.device, (width, height), r.format, wgpu::TextureUsages::RENDER_ATTACHMENT);
    let view = out.create_view(&Default::default());
    let (mut color, mut depth) = (r.color_view(width, height), r.depth_view(width, height));
    let mut picture = |r: &mut Renderer, world: &World| {
        let anew = r.fit(world);
        r.time_passes(true);
        if anew {
            (color, depth) = (r.color_view(width, height), r.depth_view(width, height));
        }
        r.draw(world, (width, height), &color, Some(&view), None, &depth);
        r.overlay(world, &out);
        r.device.poll(wgpu::PollType::wait_indefinitely()).expect("the graphics device stopped");
    };
    // what the card needs is sent to it first, and is no part of a frame
    picture(r, world);
    picture(r, world);
    world.hold_only(keys);
    r.card_ms();
    let (mut steps, mut wholes, mut owns) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..frames {
        if world.quitting {
            break;
        }
        let (began, own) = (Instant::now(), crate::cost::own_ms());
        world.step(&input);
        steps.push(began.elapsed().as_secs_f32() * 1000.0);
        // a game may set its own at every step
        world.graphics = graphics.unwrap_or(world.graphics);
        picture(r, world);
        wholes.push(began.elapsed().as_secs_f32() * 1000.0);
        let own = (crate::cost::own_ms() - own) as f32;
        owns.push(own + r.card_ms().unwrap_or(0.0));
    }
    r.time_passes(false);
    world.resized(was.0, was.1);
    if wholes.is_empty() {
        return None;
    }
    let (step, frame) = (mean(&steps), mean(&wholes));
    steps.sort_by(f32::total_cmp);
    wholes.sort_by(f32::total_cmp);
    let own = mean(&owns);
    owns.sort_by(f32::total_cmp);
    let figures = [
        ("step_ms", step),
        ("step_p99_ms", percentile(&steps, 0.99)),
        ("frame_ms", frame),
        ("p95_ms", percentile(&wholes, 0.95)),
        ("p99_ms", percentile(&wholes, 0.99)),
        ("worst_ms", percentile(&wholes, 1.0)),
        ("fps", 1000.0 / frame),
        // the work alone, of the program and of the card, whatever else the PC is at
        ("own_ms", own),
        ("own_p99_ms", percentile(&owns, 0.99)),
        ("own_worst_ms", percentile(&owns, 1.0)),
    ];
    let quality: Quality = of(world);
    let mut line = format!(
        "bench frames={} size={width}x{height} msaa={} shadows={:?} scale={} bounce={} hair={} graphics={:?}",
        wholes.len(),
        r.samples,
        quality.shadows,
        quality.scale,
        if quality.bounce { "on" } else { "off" },
        if quality.hair { "on" } else { "off" },
        world.graphics,
    )
    .to_lowercase();
    for (name, value) in figures {
        let places = if name == "fps" { 0 } else { 2 };
        line += &format!(" {name}={value:.places$}");
    }
    line += &format!(" state={:016x}", world.fingerprint());
    figures.into_iter().for_each(|(name, value)| world.time(name, value));
    let software = if r.software.is_some() { " (software, not a graphics card)" } else { "" };
    Some(line + &format!(" card={}{software}", r.card))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &str) -> Vec<String> {
        text.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn the_rows_asked_for() {
        let plain = asked(&[]).unwrap();
        assert_eq!((plain.0, plain.1.len()), (None, SIZES.len() + CHANGES.len()));
        assert_eq!(plain.1[0], "size=1920x1080");
        assert_eq!(plain.1[3], "size=1920x1080 msaa=4");
        let given = args("walk.txt --sizes 64x64,32x32 --msaa 1,4 --shadows off");
        let (script, rows) = asked(&given).unwrap();
        assert_eq!(script, Some("walk.txt"));
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0], "size=64x64 msaa=1 shadows=off");
        assert_eq!(rows[3], "size=32x32 msaa=4 shadows=off");
        for wrong in ["--msaa 2", "--sizes 64", "--sizes 0x9", "--shadows", "--colour red", "--graphics medium"] {
            assert!(asked(&args(wrong)).is_err(), "{wrong}");
        }
    }

    #[test]
    fn one_table_of_all_rows_with_the_card() {
        let line = |size, fps| format!("bench frames=600 size={size} msaa=4 step_ms=1.00 fps={fps} card=Some Card 9");
        let made = table(&[vec![line("64x64", 100)], vec![line("32x32", 2000)]]);
        assert!(made.starts_with("graphics card: Some Card 9\n600 frames a row;"), "{made}");
        assert_eq!(made.lines().filter(|l| l.starts_with('|')).count(), 4, "{made}");
        assert!(made.lines().last().unwrap().contains("| 32x32 |"), "{made}");
        assert!(made.ends_with("| 2000 |"), "{made}");
        // two `bench` lines in the script: the rows of the first, then those of the second
        let both = table(&[vec![line("64x64", 100), line("64x64", 7)]]);
        assert!(both.contains("scene | frames |") && both.lines().last().unwrap().starts_with("|     2 |    600 |"), "{both}");
    }

    #[test]
    fn times_are_no_part_of_what_was_played() {
        let mut world = World::new();
        let before = world.fingerprint();
        world.timed = vec![("fps", 60.0)];
        assert_eq!((world.value("fps"), world.fingerprint()), (Some(60.0), before));
    }

    #[test]
    fn percentiles_are_of_the_slowest() {
        let times: Vec<f32> = (1..=200).map(|n| n as f32).collect();
        assert_eq!([0.95, 0.99, 1.0].map(|share| percentile(&times, share)), [190.0, 198.0, 200.0]);
        assert_eq!(percentile(&[7.0], 0.95), 7.0);
    }

    #[test]
    fn the_word_is_a_line_of_play_with_bench_before_it() {
        assert!(crate::script::parse("bench wait 5\nbench around 600\nbench forward+run+KeyE 10").is_ok());
        for wrong in ["bench 600", "bench wait 0", "bench turn 90", "bench wheel 1", "bench hour 5", "bench fly 5", "bench wait"] {
            assert!(crate::script::parse(wrong).is_err(), "{wrong}");
        }
    }

    /// Every setting through both ways of drawing: the card refuses what is built wrong.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn every_setting_draws_and_is_timed() {
        use crate::{Front, Shadows};
        use rapier3d::glamx::Vec3;

        fn world(quality: Quality) -> World {
            let mut world = World::new();
            world.add_box("box", Vec3::new(0.0, 1.0, 3.0), Vec3::ONE, [1.0, 0.0, 0.0], false);
            world.add_player(Vec3::ZERO, 0.0);
            world.quality = quality;
            world
        }
        let small = Quality { shadows: Shadows::Off, scale: 0.25, bounce: false, hair: false, ..Quality::default() };
        let folder = std::env::temp_dir().join(format!("wayfire-bench-{}", std::process::id()));
        let timed = format!(
            "bench around 3\nexpect frame_ms > 0\nexpect own_ms > 0\nexpect own_worst_ms > 0\nexpect step_ms >= 0\nexpect p99_ms > 0\nstats 64x64\n\
             shot \"{}\" 64x64 raw\nexpect fps > 0",
            folder.join("a.png").display()
        );
        let others = [Quality { shadows: Shadows::Low, scale: 0.5, ..Quality::default() }, Quality { msaa: 1, ..Quality::default() }];
        for quality in [small, others[0], others[1]] {
            assert_eq!(crate::run_script(world(quality), &timed), 0, "{quality:?}");
        }
        assert_eq!(crate::run_script(world(small), "bench wait 2\nexpect frame_ms < 0"), 1);
        // the window's loop, changed by the game as it plays
        let build = move || {
            let mut game = world(small);
            game.on_step(move |w| {
                w.quality = if w.frame() < 3 { small } else if w.frame() < 5 { Quality::default() } else { Quality { msaa: 4, ..small } };
            });
            game
        };
        assert_eq!(crate::window::smoke(Front::default(), Box::new(build), 8), 0);
        let _ = std::fs::remove_dir_all(folder);
    }
}
