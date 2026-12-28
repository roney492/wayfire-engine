//! `wayfire new <folder>` starts a game (`new.rs`).
//!
//! `wayfire apk` packs the game into a signed APK for Android and installs it (`apk.rs`).
//!
//! `wayfire mcp [cargo build arguments]`: an MCP server over stdio with which a coding agent plays
//! the game it is working on. It is started in the game's folder, and the arguments go to
//! `cargo build --release` to say which game: `wayfire mcp --example valley`.
//!
//! The server is a small process of its own, so that a game that crashes does not take the tools
//! with it, and it runs a copy of the game's program, so that the next build can overwrite the
//! program while a world is live. The copy is started with `--live` (see the engine's `live.rs`).
//! A world cannot be copied, so going back and carrying on after a rebuild are both done by playing
//! the same lines again in a fresh one.
//!
//! `wayfire test [--jobs N] [--changed] [--pictures] [cargo build arguments]`: the game's scripts,
//! several at once and with no pictures; it ends with 1 if one is broken and 3 if there are only new
//! warnings.
//!
//! `wayfire soak SECONDS [--seed N] [--jobs N] [--keys KeyE+KeyF] [--before FILE] [cargo build arguments]`:
//! random play that looks for bugs, from a terminal or a CI job. It ends with 1 if it found any.
//!
//! `wayfire bench [SCRIPT.txt] [--sizes WxH,WxH] [..] [cargo build arguments]`: frame time and fps of the
//! game as a table (the engine's `bench.rs`).
//!
//! `wayfire shape FILE.shape [--picture OUT.png] [--glb OUT.glb] [--open 0..1] [cargo build arguments]`: check a
//! model written as text and draw it (the engine's `docs/SHAPES.md`).

mod apk;
mod game;
mod new;

use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use game::{Games, frames_of, side_by_side};

/// The revision without a handshake, and the ones with `initialize`.
const MODERN: &str = "2026-07-28";
const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// A game not asked for anything this long is stopped; it comes back by replay.
const IDLE: Duration = Duration::from_secs(15 * 60);
const ABOUT: &str = "Play the Wayfire Engine game of this folder. `play` runs script lines in a world that \
    stays live between calls; after editing the code, `build` compiles and plays the same lines again.";
/// Said by this program about itself; the games made with it say nothing of the kind.
const CREDIT: &str = "Wayfire Engine, made with ♥ by Roney Dsilva";

fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("mcp") => {}
        Some("soak") => std::process::exit(soak(args.collect())),
        Some("new") => std::process::exit(start(args.collect())),
        Some("apk") => std::process::exit(apk::apk(args.collect())),
        Some("test") => std::process::exit(test(&args.collect::<Vec<_>>())),
        Some("bench") => std::process::exit(bench(args.collect())),
        Some("shape") => std::process::exit(shape(args.collect())),
        Some("--version" | "-V" | "version") => {
            println!("wayfire {}\n{CREDIT}", env!("CARGO_PKG_VERSION"));
            std::process::exit(0);
        }
        Some("--help" | "-h" | "help") => {
            println!("{}", help());
            std::process::exit(0);
        }
        _ => usage(),
    }
    let mut games = Games::new(args.filter(|a| a != "--").collect());
    let (send, asked) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if send.send(line).is_err() {
                break;
            }
        }
    });
    // one thing at a time, until the client closes its end
    loop {
        match asked.recv_timeout(IDLE) {
            Ok(line) => {
                if let Some(reply) = answer(&mut games, &line) {
                    println!("{reply}");
                    let _ = std::io::stdout().flush();
                }
            }
            Err(RecvTimeoutError::Timeout) => games.sleep(),
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

const SOAK: &str = "wayfire soak SECONDS [--seed N] [--jobs N] [--keys KeyE+KeyF] [--before FILE] [cargo build arguments]";

fn soak(args: Vec<String>) -> i32 {
    let usage = || {
        eprintln!("usage: {SOAK}");
        2
    };
    let mut args = args.into_iter();
    let Some(seconds) = args.next().and_then(|n| n.parse().ok()) else { return usage() };
    let (mut seed, mut jobs, mut keys, mut before, mut build) = (1, 3, String::new(), String::new(), Vec::new());
    while let Some(arg) = args.next() {
        let read = match arg.as_str() {
            "--seed" => args.next().and_then(|n| n.parse().ok()).map(|n| seed = n),
            "--jobs" => args.next().and_then(|n| n.parse().ok()).map(|n| jobs = n),
            "--keys" => args.next().map(|k| keys = k),
            "--before" => args.next().and_then(|file| std::fs::read_to_string(file).ok()).map(|script| before = script),
            _ => {
                build.push(arg);
                Some(())
            }
        };
        if read.is_none() {
            return usage();
        }
    }
    let went = Games::new(build.into_iter().filter(|a| a != "--").collect()).soak(seconds, seed, jobs, &keys, &before);
    let clean = went.is_ok();
    for part in went.unwrap_or_else(|e| e) {
        println!("{}", part["text"].as_str().unwrap_or_default());
    }
    i32::from(!clean)
}

/// `wayfire bench`: build the game of this folder and have it time itself with `--bench`. A script and
/// the options go to the game, the rest to cargo.
fn bench(args: Vec<String>) -> i32 {
    let (mut game, mut build) = (vec!["--bench".to_string()], Vec::new());
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if ["--sizes", "--msaa", "--shadows", "--scale", "--graphics"].contains(&arg.as_str()) {
            game.push(arg);
            game.extend(args.next());
        } else if arg.ends_with(".txt") {
            game.push(arg);
        } else if arg != "--" {
            build.push(arg);
        }
    }
    run_game(&game, build)
}

/// `wayfire shape`: the same for one model of it, with `--shape`.
fn shape(args: Vec<String>) -> i32 {
    let (mut game, mut build) = (vec!["--shape".to_string()], Vec::new());
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if ["--picture", "--glb", "--open"].contains(&arg.as_str()) {
            game.push(arg);
            game.extend(args.next());
        } else if arg.ends_with(".shape") {
            game.insert(1, arg);
        } else if arg != "--" {
            build.push(arg);
        }
    }
    run_game(&game, build)
}

/// Build the game of this folder and run it with these arguments, to its end.
fn run_game(game: &[String], build: Vec<String>) -> i32 {
    // kept to the end, as it removes the copy of the game it made
    let mut games = Games::new(build);
    let ran = games.built().and_then(|(program, _)| {
        std::process::Command::new(program).args(game).status().map_err(|e| format!("cannot start the game: {e}"))
    });
    match ran {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            eprintln!("{e}");
            2
        }
    }
}

const TEST: &str = "wayfire test [--jobs N] [--changed] [--pictures] [cargo build arguments]";

const ENDS: &str = "ends with 0 if all passed, 1 if one is broken, 3 if there are only new warnings, 2 if none ran";

/// `wayfire test`: every script of the game in this folder, several at once and with no pictures,
/// the longest first by what each took last time. Each script that is not broken notes what the game
/// and the engine then held, in `target/wayfire-test/green`; `--changed` runs only those with no
/// such note that still holds, and ends with 2 if that is none. A warning is told once, however many
/// scripts met it. `--pictures` takes the pictures too, one such script at a time. All that each said
/// is left in `target/wayfire-test`.
fn test(args: &[String]) -> i32 {
    // each game holds some 450 MB
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
    let (mut jobs, mut changed, mut pictures, mut build) = ((cores / 2).clamp(1, 6), false, false, Vec::new());
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--jobs" => jobs = args.next().and_then(|n| n.parse().ok()).filter(|&n| n > 0).unwrap_or_else(|| usage()),
            "--changed" => changed = true,
            "--pictures" => pictures = true,
            "--" => {}
            _ => build.push(arg.clone()),
        }
    }
    let mut scripts: Vec<_> = std::fs::read_dir("scripts")
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "txt"))
        .collect();
    scripts.sort();
    scripts.extend(Some("test.txt".into()).filter(|p: &PathBuf| p.is_file()));
    if scripts.is_empty() {
        eprintln!("no test.txt and no scripts/*.txt here");
        return 2;
    }
    let began = Instant::now();
    // taken before the game is looked at, so that what is written from here on counts as changed
    let looked = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_millis() as u64);
    let here = Path::new(".");
    let game = version(here);
    // once, so that what does not build is told once
    let mut games = Games::new(build);
    let (program, engine) = match games.built() {
        Ok(built) => built,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let built = began.elapsed().as_secs_f32();
    let text = |script: &Path| std::fs::read_to_string(script).unwrap_or_default();
    let logs = Path::new("target/wayfire-test");
    let green = logs.join("green");
    // an engine outside git is another one when its folder is another
    let engine_now =
        engine.as_ref().map(|at| version(at).unwrap_or_else(|| at.display().to_string())).unwrap_or_default();
    let mut passes: BTreeMap<String, Pass> = text(&green).lines().filter_map(pass).collect();
    if changed {
        let since = |(game, was, at): &Pass| {
            let at = UNIX_EPOCH + Duration::from_millis(*at);
            let engine_files = engine.as_ref().and_then(|folder| differs(folder, was, at));
            let same = engine_files.map_or(*was == engine_now, |files| !files.iter().any(|f| in_the_engine(f)));
            differs(here, game, at).filter(|_| same)
        };
        let all = scripts.len();
        scripts = due(&scripts, &passes, since, text);
        if scripts.is_empty() {
            eprintln!("0 of {all} scripts run: each has passed, and nothing it covers differs since");
            return 2;
        }
        println!("{} of {all} scripts to run: those with no pass that still holds", scripts.len());
    }
    if let Err(e) = std::fs::create_dir_all(logs) {
        eprintln!("cannot make {}: {e}", logs.display());
        return 2;
    }
    let name = |script: &Path| script.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let times = logs.join("times.txt");
    let known: BTreeMap<String, f32> = text(&times)
        .lines()
        .filter_map(|l| l.rsplit_once(' ').and_then(|(name, s)| Some((name.to_string(), s.parse().ok()?))))
        .collect();
    // a script not timed yet is guessed at from its frames
    let long = |script: &PathBuf| {
        let guess = || text(script).lines().map(frames_of).sum::<u64>() as f32 * 0.004;
        known.get(&name(script)).copied().unwrap_or_else(guess)
    };
    scripts.sort_by_cached_key(|script| std::cmp::Reverse((long(script) * 1000.0) as u64));
    let all = scripts.len();
    let (shown, quiet): (Vec<_>, Vec<_>) = scripts.into_iter().partition(|s| pictures && takes_pictures(&text(s)));
    // how each script went; each warning with its worst line and the scripts that met it
    let went = Mutex::new((Vec::new(), BTreeMap::<String, (f32, String, Vec<String>)>::new(), known.clone()));
    for (some, lanes, flags) in [(quiet, jobs, &["--no-pictures"][..]), (shown, 1, &[])] {
        let ended = |i: usize, told: &str, code: Option<i32>, seconds: f32| {
            let script: &PathBuf = &some[i];
            let log = logs.join(format!("{}.log", name(script)));
            let _ = std::fs::write(&log, told);
            let how = judged(told, code);
            let (word, why) = match how {
                Went::Passed => ("ok    ", Vec::new()),
                Went::Warned => ("warn  ", told.lines().filter(|l| l.starts_with("fail ")).collect()),
                Went::Broken => ("BROKEN", why(told)),
            };
            let mut line = format!("{word} {} {seconds:.1}s", script.display());
            if how != Went::Passed {
                line += &format!(" ({})", log.display());
            }
            for why in why {
                line += &format!("\n       {}", why.chars().take(200).collect::<String>());
            }
            println!("{line}");
            let mut went = went.lock().expect("no panic while held");
            for line in told.lines() {
                if let Some((what, measure)) = warning(line) {
                    let met = went.1.entry(what.to_string()).or_insert_with(|| (measure, line.to_string(), Vec::new()));
                    if measure > met.0 {
                        (met.0, met.1) = (measure, line.to_string());
                    }
                    met.2.push(name(script));
                }
            }
            went.0.push((script.clone(), how));
            went.2.insert(name(script), seconds);
        };
        side_by_side(&program, some.clone(), lanes, flags, &ended);
    }
    let (went, warnings, took) = went.into_inner().expect("no panic while held");
    let _ = std::fs::write(&times, took.iter().map(|(name, s)| format!("{name} {s:.1}\n")).collect::<String>());
    for (script, how) in &went {
        let script = script.to_string_lossy().into_owned();
        match &game {
            Some(game) if *how != Went::Broken => passes.insert(script, (game.clone(), engine_now.clone(), looked)),
            _ => passes.remove(&script),
        };
    }
    let noted = passes.iter().map(|(script, (game, engine, at))| format!("{script}\t{game}\t{engine}\t{at}\n"));
    let _ = std::fs::write(&green, noted.collect::<String>());
    // the most widespread first
    let mut warnings: Vec<_> = warnings.into_values().collect();
    warnings.sort_by_key(|(_, _, met)| std::cmp::Reverse(met.len()));
    if !warnings.is_empty() {
        println!("\nwarnings nobody has accepted ({}), each once with the scripts that met it:", warnings.len());
    }
    for (_, line, mut met) in warnings {
        met.sort();
        println!("  {line}  [{}: {}]", met.len(), met.join(" "));
    }
    let of = |how: Went| {
        let mut names: Vec<_> = went.iter().filter(|(_, went)| *went == how).map(|(script, _)| name(script)).collect();
        names.sort();
        names
    };
    let (broken, warned) = (of(Went::Broken), of(Went::Warned));
    for (what, names) in [("broken", &broken), ("only new warnings", &warned)] {
        if !names.is_empty() {
            println!("\n{what} ({}): {}", names.len(), names.join(" "));
        }
    }
    let seconds = began.elapsed().as_secs_f32();
    println!(
        "\n{} of {all} scripts passed, {} broken, {} with only new warnings, in {seconds:.0}s, {built:.0}s of it building",
        all - broken.len() - warned.len(),
        broken.len(),
        warned.len()
    );
    match (broken.is_empty(), warned.is_empty()) {
        (false, _) => 1,
        (true, false) => 3,
        (true, true) => 0,
    }
}

/// How a script went.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Went {
    Passed,
    /// Nothing failed but warnings: ones not accepted, or an `expect warnings`, which counts them all.
    Warned,
    /// An `expect` failed, the game made a mistake or crashed, or the script did not get to its end.
    Broken,
}

/// How a script went, by what it said and the code it ended with.
fn judged(told: &str, code: Option<i32>) -> Went {
    let finished = told.lines().any(|l| l.starts_with("done ") && !l.contains(" errors="));
    let failed = |l: &str| l.starts_with("fail ") && !l.contains("expect=\"warnings ");
    match code {
        _ if !finished || told.lines().any(failed) => Went::Broken,
        Some(0) => Went::Passed,
        // a 1 for no reason said here is not understood, so it is not passed over
        Some(1) if told.lines().any(|l| l.starts_with("fail ") || warning(l).is_some()) => Went::Warned,
        _ => Went::Broken,
    }
}

/// What a line tells of a warning nobody accepted, or one grown worse: what it is of, and how bad.
fn warning(line: &str) -> Option<(&str, f32)> {
    let said = line.strip_prefix("new warning: ").or_else(|| line.strip_prefix("worse warning: "))?;
    let said = said.split(", accepted at").next()?;
    let measured = said.rsplit_once(' ').and_then(|(what, measure)| Some((what, measure.parse().ok()?)));
    Some(measured.unwrap_or((said, 0.0)))
}

/// What the game and the engine held when a script was last not broken, and when that was, in
/// milliseconds since 1970.
type Pass = (String, String, u64);

/// A line of `green`: a script and its pass, between tabs.
fn pass(line: &str) -> Option<(String, Pass)> {
    let [script, game, engine, at] = line.split('\t').collect::<Vec<_>>()[..] else { return None };
    Some((script.into(), (game.into(), engine.into(), at.parse().ok()?)))
}

/// Of `scripts`, those with no pass that still holds: none yet, or what it covers has changed since.
/// `since` says which files differ from what a pass was of; none if it cannot say.
fn due(
    scripts: &[PathBuf],
    passes: &BTreeMap<String, Pass>,
    since: impl Fn(&Pass) -> Option<Vec<String>>,
    read: impl Fn(&Path) -> String,
) -> Vec<PathBuf> {
    // most passes are of one and the same run, so git is asked once for each
    let mut asked: BTreeMap<&Pass, Option<Vec<PathBuf>>> = BTreeMap::new();
    let still = |script: &&PathBuf| {
        let Some(pass) = passes.get(&*script.to_string_lossy()) else { return true };
        let covered = asked.entry(pass).or_insert_with(|| covering(scripts, &since(pass)?, &read));
        covered.as_ref().is_none_or(|some| some.contains(script))
    };
    scripts.iter().filter(still).cloned().collect()
}

/// What git says in `folder`; none if it cannot say.
fn git(folder: &Path, args: &[&str]) -> Option<String> {
    let said = std::process::Command::new("git").arg("-C").arg(folder).args(args).output().ok()?;
    said.status.success().then(|| String::from_utf8_lossy(&said.stdout).into_owned())
}

/// What `folder` holds now, as a commit git can compare with later: HEAD, or one made of the work not
/// yet committed, which leaves that work as it is. None where git cannot say.
fn version(folder: &Path) -> Option<String> {
    // `stash create` fails on a file written again with what it already held, until git has looked at it
    git(folder, &["update-index", "-q", "--refresh"]);
    // the commit this makes needs a name, which a machine nobody has committed on has none of
    let mut made = git(folder, &["-c", "user.name=wayfire", "-c", "user.email=wayfire@localhost", "stash", "create"])?;
    if made.trim().is_empty() {
        made = git(folder, &["rev-parse", "HEAD"])?;
    }
    Some(made.trim().to_string())
}

/// The files in `folder` that differ from that commit, committed since or not, and those git does not
/// follow that were written after `since`; none where git cannot say.
fn differs(folder: &Path, commit: &str, since: SystemTime) -> Option<Vec<String>> {
    let known = git(folder, &["diff", "--name-only", "--relative", commit, "--"])?;
    let new = git(folder, &["ls-files", "--others", "--exclude-standard"])?;
    // no commit holds these, so only their times tell; a copy keeps the time written, not the time made
    let written = |file: &&str| {
        let about = folder.join(file).metadata();
        let at = about.ok().and_then(|about| [about.modified(), about.created()].into_iter().flatten().max());
        at.is_none_or(|at| at >= since)
    };
    Some(known.lines().chain(new.lines().filter(written)).map(String::from).collect())
}

/// Whether a file of the engine's folder goes into a game.
fn in_the_engine(file: &str) -> bool {
    file.starts_with("src/") || file == "Cargo.toml"
}

/// The scripts for these changed files; none for all of them. A script names the source files it
/// covers on lines `# covers: farm chop` among its first, and a change no script covers runs all.
fn covering(scripts: &[PathBuf], changed: &[String], read: impl Fn(&Path) -> String) -> Option<Vec<PathBuf>> {
    let covers: Vec<String> = scripts
        .iter()
        .map(|script| {
            let first = read(script);
            let lines = first.lines().take_while(|l| l.starts_with('#'));
            lines.filter_map(|l| l.strip_prefix("# covers:")).collect::<Vec<_>>().join(" ")
        })
        .collect();
    let mut run = vec![false; scripts.len()];
    for file in changed {
        let path = Path::new(file);
        // words and pictures change no run
        if path.extension().is_some_and(|e| e == "md" || e == "png") {
            continue;
        }
        // a script or its accepted warnings; what else is under `scripts` is not run
        if path.starts_with("scripts") || path.file_stem().is_some_and(|s| s == "test") {
            for (script, run) in scripts.iter().zip(&mut run) {
                *run |= script.with_extension("") == path.with_extension("");
            }
            continue;
        }
        // src/houses/dress.rs is covered by `houses` or `dress`
        let names: Vec<&str> =
            path.strip_prefix("src").ok()?.iter().filter_map(|part| Path::new(part).file_stem()?.to_str()).collect();
        let mut any = false;
        for (words, run) in covers.iter().zip(&mut run) {
            if words.split_whitespace().any(|word| names.contains(&word)) {
                (*run, any) = (true, true);
            }
        }
        if !any {
            return None;
        }
    }
    Some(scripts.iter().zip(run).filter(|(_, run)| *run).map(|(script, _)| script.clone()).collect())
}

fn takes_pictures(script: &str) -> bool {
    let first = |line: &str| line.split('#').next().and_then(|code| code.split_whitespace().next()).map(String::from);
    script.lines().any(|line| matches!(first(line).as_deref(), Some("look" | "shot")))
}

/// The lines of a broken run that say why, or else its last ones; 8 at most. Warnings are told apart.
fn why(told: &str) -> Vec<&str> {
    let marks = ["fail ", "cannot ", "line ", "no value", "error:"];
    let says = |l: &&str| marks.iter().any(|mark| l.starts_with(mark)) || l.contains("panicked at");
    let mut lines: Vec<&str> = told.lines().filter(says).collect();
    // a mistake of the game's first: it comes last in what was said, and the expects may have failed by it
    lines.sort_by_key(|l| !l.starts_with("error:"));
    lines.truncate(8);
    if lines.is_empty() {
        lines = told.lines().collect();
        lines.drain(..lines.len().saturating_sub(8));
    }
    lines
}

fn help() -> String {
    format!("{CREDIT}\n\nusage: wayfire new [--plugin] <folder>\n       {TEST}\n           {ENDS}\n       wayfire mcp [cargo build arguments, such as --example NAME]\n       {SOAK}\n       {}\n       wayfire bench [SCRIPT.txt] [--sizes|--msaa|--shadows|--scale|--graphics LIST] [cargo build arguments]\n       wayfire shape FILE.shape [--picture OUT.png] [--glb OUT.glb] [--open 0..1] [cargo build arguments]\n       wayfire --help | --version", apk::USAGE)
}

fn usage() -> ! {
    eprintln!("{}", help());
    std::process::exit(2);
}

/// `wayfire new`: make the game and say what to do with it.
fn start(mut args: Vec<String>) -> i32 {
    let all = args.len();
    args.retain(|a| a != "--plugin");
    let plugin = args.len() < all;
    let [folder] = &args[..] else { usage() };
    match new::new_game(folder.as_ref(), new::engine_here().as_deref(), plugin) {
        Ok(game) => {
            // nowhere to go when the game was made where one stands
            let go = if std::env::current_dir().is_ok_and(|at| at == game) { String::new() } else { format!("  cd {folder}\n") };
            println!(
                "made {}\n\n{go}  cargo run --release -- --run test.txt   # its test, with no window\n  \
                 cargo run --release                     # play it\n  \
                 wayfire test                            # that and every scripts/*.txt (cargo install wayfire)\n  \
                 claude                                  # or ask a coding agent for your game\n\nThe first build compiles the engine and takes a few \
                 minutes, unless the engine is built already.",
                game.display()
            );
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn failure(id: &Value, code: i32, message: &str, data: Value) -> Value {
    let mut error = json!({"code": code, "message": message});
    if !data.is_null() {
        error["data"] = data;
    }
    json!({"jsonrpc": "2.0", "id": id, "error": error})
}

/// The reply to one message; none to a notification.
fn answer(games: &mut Games, line: &str) -> Option<Value> {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Some(failure(&Value::Null, -32700, "not JSON", Value::Null));
    };
    let (id, method) = (message.get("id")?, message.get("method")?.as_str()?);
    let params = &message["params"];
    // a modern client says which revision it speaks with every request
    let spoken = params["_meta"]["io.modelcontextprotocol/protocolVersion"].as_str();
    if let Some(spoken) = spoken.filter(|&v| v != MODERN) {
        let data = json!({"supported": [MODERN], "requested": spoken});
        return Some(failure(id, -32022, "Unsupported protocol version", data));
    }
    let info = json!({"name": "wayfire", "version": env!("CARGO_PKG_VERSION")});
    let mut result = match method {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().filter(|v| LEGACY.contains(v));
            json!({"protocolVersion": asked.unwrap_or(LEGACY[0]), "capabilities": {"tools": {}},
                "serverInfo": info, "instructions": ABOUT})
        }
        "server/discover" => json!({"supportedVersions": [MODERN], "capabilities": {"tools": {}},
            "instructions": ABOUT, "ttlMs": 3_600_000, "cacheScope": "public"}),
        "ping" => json!({}),
        "tools/list" => json!({"tools": tools(), "ttlMs": 3_600_000, "cacheScope": "public"}),
        "tools/call" => {
            let called = params["name"].as_str().unwrap_or_default();
            let Some(outcome) = games.call(called, &params["arguments"]) else {
                return Some(failure(id, -32602, &format!("Unknown tool: {called}"), Value::Null));
            };
            let is_error = outcome.is_err();
            json!({"content": outcome.unwrap_or_else(|e| e), "isError": is_error})
        }
        _ => return Some(failure(id, -32601, "Method not found", Value::Null)),
    };
    // what the modern revision asks of a result, which an older client passes over
    if method != "initialize" {
        result["resultType"] = json!("complete");
        result["_meta"] = json!({"io.modelcontextprotocol/serverInfo": info});
    }
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

fn tools() -> Value {
    let tool = |name: &str, description: &str, properties: Value, required: &[&str]| {
        let input = json!({"type": "object", "properties": properties, "required": required});
        json!({"name": name, "description": description, "inputSchema": input})
    };
    json!([
        tool(
            "play",
            "Run script lines in the live world, one per line: `forward 60`, `forward+run+jump 30`, `wait 30`, \
             `KeyE 1` (60 frames are a second), `turn 90`, `put player X Y Z YAW`, `mouse X Y`, `wheel 1`, \
             `print` (the player and what the game reports), `look`, `read` (text on screen), `listen`, `stats`, `hour 21`, `shot FILE.png [WxH]` (the \
             picture comes back with the result; 640x360 is enough to look at), `expect z > 1`, \
             `expect clips 0`, `expect text \"Paused\"`, \
             `focus off`, `close`. Returns what the lines said, warnings, what the game printed, and \
             `at frame= failed= warnings= state=`. The first call builds and starts the game.",
            json!({"script": {"type": "string", "description": "script lines"}}),
            &["script"],
        ),
        tool(
            "build",
            "Compile the game after editing it, and play the same lines again in the new one. Says whether \
             the result is the same or from which line and frame it differs. The old world stays if the \
             code does not compile.",
            json!({"resume": {"type": "boolean", "description": "false starts a fresh world", "default": true}}),
            &[],
        ),
        tool(
            "rewind",
            "Go back to a frame: a fresh world with the lines played up to it.",
            json!({"frame": {"type": "integer", "minimum": 0}}),
            &["frame"],
        ),
        tool(
            "open_report",
            "Open a bug report a player saved with F8 (or that a crash left) in `reports`: what was on screen, in words \
             and as a picture, and the world played again to that moment. Says whether the replay goes as the recording \
             did, and gives any warnings on the way.",
            json!({
                "name": {"type": "string", "description": "its folder, such as 003; the newest if left out"},
                "how": {"type": "string", "enum": ["replay", "scene"], "default": "replay",
                    "description": "replay plays every input again, exact on the same build; scene puts everything where \
                    it was, for a build that plays otherwise"},
                "before": {"type": "number", "minimum": 0, "default": 0, "description": "stop so many seconds before the \
                    report, to see it happen"}
            }),
            &[],
        ),
        tool(
            "soak",
            "Random play that looks for bugs, in games of its own with no window: walks into every kind of scenery and \
             loose thing, gets in people's way, climbs, wades, uses doors and presses the keys given. Returns what it met \
             and, for each thing found, a script in `found/` that does it again. Takes about as long as it takes to play \
             the seconds as fast as the game goes.",
            json!({
                "seconds": {"type": "integer", "minimum": 1, "default": 300, "description": "game time for each seed"},
                "seed": {"type": "integer", "minimum": 0, "default": 1, "description": "the first; other seeds play otherwise"},
                "jobs": {"type": "integer", "minimum": 1, "maximum": 6, "default": 3, "description": "how many seeds"},
                "keys": {"type": "string", "description": "the game's own keys to press, such as KeyE+KeyF+Digit1"},
                "before": {"type": "string", "description": "script lines played first, such as those past the menu"}
            }),
            &[],
        ),
        tool(
            "shape",
            "Read a model written as text (a .shape file: primitives, outlines, lathe, loft, cuts, bevels, mirrors, \
             parts that turn; the engine's docs/SHAPES.md), check it, and give a picture of it from the front, its left, \
             above and a corner. Says each part's size and place, whether it is watertight, and what is wrong with it: \
             what floats, flickers, or turns into the rest; a mistake is told by its line. No world is needed or changed.",
            json!({
                "file": {"type": "string", "description": "the .shape file"},
                "picture": {"type": "boolean", "default": true, "description": "false gives the words alone, which is quicker"},
                "open": {"type": "number", "minimum": 0, "maximum": 1, "default": 0, "description": "how far what turns is turned in the picture"},
                "glb": {"type": "string", "description": "a .glb file to write it to as well, for other programs"}
            }),
            &["file"],
        ),
        tool("status", "Whether a world is live, where it is, and facts about the game's program.", json!({}), &[]),
        tool("stop", "Stop the game and free its memory; the lines played are kept.", json!({}), &[]),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_runs_the_scripts_that_cover_it_and_an_unknown_one_all_of_them() {
        let scripts: Vec<PathBuf> = ["scripts/farm.txt", "scripts/walk.txt"].map(PathBuf::from).to_vec();
        let read = |script: &Path| match script.ends_with("farm.txt") {
            true => "# covers: farm chop\n# a garden\nwait 1\n".into(),
            false => "# a walk\nwait 1\n# covers: farm\n".into(),
        };
        let run = |changed: &[&str]| covering(&scripts, &changed.iter().map(|c| c.to_string()).collect::<Vec<_>>(), read);
        assert_eq!(run(&["src/farm.rs", "NOTES.md"]), Some(vec![scripts[0].clone()]));
        assert_eq!(run(&["src/chop/axe.rs", "scripts/walk.warnings"]), Some(scripts.clone()));
        assert_eq!(run(&["scripts/long/day.txt"]), Some(Vec::new()));
        assert_eq!(run(&["src/farm.rs", "src/main.rs"]), None, "a file no script covers");
        assert_eq!(run(&["Cargo.toml"]), None);
        assert!(takes_pictures("wait 1\n  look # round\n") && takes_pictures("shot a.png"));
        assert!(!takes_pictures("# look\nwait 1\nstats"));
    }

    #[test]
    fn what_changed_since_a_pass_is_seen_after_it_is_committed() {
        let folder = std::env::temp_dir().join(format!("wayfire-green-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let run = |args: &[&str]| {
            let who = ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "core.autocrlf=false"];
            assert!(git(&folder, &[&who[..], args].concat()).is_some(), "{args:?}");
        };
        let write = |text: &str| std::fs::write(folder.join("farm.rs"), text).unwrap();
        run(&["init", "-q"]);
        write("one");
        run(&["add", "."]);
        run(&["commit", "-qm", "one"]);
        let since = |was: &str| differs(&folder, was, UNIX_EPOCH).expect("a repository");
        let passed = version(&folder).unwrap();
        assert_eq!(since(&passed), Vec::<String>::new());
        write("two");
        assert_eq!(since(&passed), ["farm.rs"]);
        run(&["commit", "-qam", "two"]);
        assert_eq!(since(&passed), ["farm.rs"], "committed, it still differs from what passed");
        // a pass with work not yet committed is of that work
        write("three");
        let passed = version(&folder).unwrap();
        assert_eq!(since(&passed), Vec::<String>::new());
        write("two");
        assert_eq!(since(&passed), ["farm.rs"]);
        // written again with the same text is not a change, and does not stop the next pass
        std::thread::sleep(Duration::from_millis(1100));
        write("two");
        assert!(version(&folder).is_some());
        // one git does not follow has changed if it was written since
        let passed = version(&folder).unwrap();
        std::fs::write(folder.join("stray.txt"), "old").unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let looked = SystemTime::now();
        assert_eq!(differs(&folder, &passed, looked).unwrap(), Vec::<String>::new());
        std::thread::sleep(Duration::from_millis(50));
        std::fs::write(folder.join("stray.txt"), "new").unwrap();
        assert_eq!(differs(&folder, &passed, looked).unwrap(), ["stray.txt"]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_is_broken_is_told_from_what_only_warns() {
        let done = "done frames=9 expects=1 failed=0 warnings=1 state=0";
        let run = |said: &str, code| judged(&format!("{done}\n{said}"), code);
        let new = "new warning: body a=anna.LeftHand b=anna.Hips 0.06";
        let fail = |of: &str| format!("fail frame=3 line=2 expect=\"{of} == 0\" got=1.000\n{new}");
        assert_eq!(run("", Some(0)), Went::Passed);
        assert_eq!(run(new, Some(1)), Went::Warned);
        assert_eq!(run("worse warning: slide a=anna 2.15, accepted at 0.74", Some(1)), Went::Warned);
        assert_eq!(run(&fail("warnings"), Some(1)), Went::Warned);
        assert_eq!(run(&fail("warnings.held"), Some(1)), Went::Broken, "one kind asked about is an expect");
        assert_eq!(run(&fail("clips"), Some(1)), Went::Broken);
        assert_eq!(run("", Some(1)), Went::Broken, "no reason given");
        assert_eq!(run(new, Some(101)), Went::Broken, "a crash");
        assert_eq!(run(new, None), Went::Broken);
        assert_eq!(judged(new, Some(1)), Went::Broken, "no done line");
        assert_eq!(judged("", Some(0)), Went::Broken);
        assert_eq!(judged(&format!("{done} errors=1\n{new}"), Some(1)), Went::Broken, "the game's own mistake");
        assert_eq!(warning(new), Some(("body a=anna.LeftHand b=anna.Hips", 0.06)));
        assert_eq!(warning("worse warning: slide a=anna 2.15, accepted at 0.74"), Some(("slide a=anna", 2.15)));
        assert_eq!(warning("new warning: posed"), Some(("posed", 0.0)));
    }

    #[test]
    fn a_script_that_has_passed_runs_again_only_for_what_it_covers() {
        let scripts: Vec<PathBuf> = ["scripts/farm.txt", "scripts/swim.txt", "scripts/walk.txt"].map(PathBuf::from).to_vec();
        let read = |script: &Path| format!("# covers: {}", script.file_stem().unwrap().to_string_lossy());
        let passes: BTreeMap<_, _> = ["scripts/farm.txt\ta\tb\t1", "scripts/walk.txt\ta\tb\t1", "an old line"]
            .into_iter()
            .filter_map(pass)
            .collect();
        let run = |changed: Option<&str>| due(&scripts, &passes, |_| Some(vec![changed?.to_string()]), read);
        assert_eq!(run(Some("src/farm.rs")), scripts[..2], "farm is covered, swim never passed");
        assert_eq!(run(Some("NOTES.md")), scripts[1..2]);
        assert_eq!(run(Some("src/main.rs")), scripts, "covered by none");
        assert_eq!(run(None), scripts, "git cannot say");
    }

    #[test]
    fn a_notification_gets_no_reply_and_nonsense_an_error() {
        let mut games = Games::new(Vec::new());
        assert!(answer(&mut games, r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        let code = |games: &mut Games, line: &str| answer(games, line).expect("a reply")["error"]["code"].as_i64();
        assert_eq!(code(&mut games, "hello"), Some(-32700));
        assert_eq!(code(&mut games, r#"{"id":1,"method":"resources/list"}"#), Some(-32601));
        assert_eq!(code(&mut games, r#"{"id":1,"method":"tools/call","params":{"name":"fly"}}"#), Some(-32602));
    }
}
