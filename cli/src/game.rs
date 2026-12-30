//! The game as the server holds it: built, copied, run with `--live`, played and replayed.

use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

/// The longest a game may take to answer, loading or playing.
const PATIENCE: Duration = Duration::from_secs(600);
/// The most text one result carries, and the most pictures.
const TEXT: usize = 40_000;
const PICTURES: usize = 4;

/// What a tool gives back; `Err` for a result marked as an error.
pub type Outcome = Result<Vec<Value>, Vec<Value>>;

fn text(said: impl Into<String>) -> Value {
    json!({"type": "text", "text": tail(said.into())})
}

/// The end of what is too long to send.
fn tail(mut said: String) -> String {
    if said.len() > TEXT {
        let from = (said.len() - TEXT..said.len()).find(|&i| said.is_char_boundary(i)).unwrap_or(0);
        said = format!("[the start is left out]\n{}", &said[from..]);
    }
    said
}

fn error(said: impl Into<String>) -> Vec<Value> {
    vec![text(said)]
}

fn count(lines: usize) -> String {
    format!("{lines} line{}", if lines == 1 { "" } else { "s" })
}

/// A program to run that opens no console window of its own.
fn command(program: impl AsRef<OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    command
}

/// A script line that has been played, and where the world was after it (no state if not known).
#[derive(Clone)]
struct Line {
    text: String,
    frame: u64,
    state: String,
}

/// What came back of something sent: what was said, after which of its lines the world was where,
/// and how the game ended, if it did.
struct Answer {
    said: String,
    marks: Vec<(usize, u64, String)>,
    ended: Option<Ended>,
}

#[derive(PartialEq)]
enum Ended {
    /// At a line that asks what the world cannot do, such as a `put` of a name it does not have.
    Refused,
    Crashed,
}

/// A running game.
struct Game {
    child: Child,
    input: ChildStdin,
    output: Receiver<String>,
    complaints: Arc<Mutex<Vec<u8>>>,
    /// What it said of itself as it started.
    about: Value,
    frame: u64,
    state: String,
    /// `expect`s that failed and warnings given since this world began.
    failed: usize,
    warned: usize,
    /// The game has left, so no more frames pass.
    quit: bool,
}

impl Drop for Game {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        // the folder the engine made for its saves, which it had no chance to remove
        let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("wayfire-run-{}", self.child.id())));
    }
}

impl Game {
    /// `data` is what the game finds in its own folder; with none it finds nothing.
    fn start(program: &Path, home: &Path, data: Option<&Path>) -> Result<(Game, String), String> {
        let mut command = command(program);
        if let Some(data) = data {
            command.arg("--data").arg(data);
        }
        command.arg("--live").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        // the engine does this too; here it also covers a game that looks for its folder before `run`
        for name in ["APPDATA", "HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME"] {
            command.env(name, home);
        }
        let mut child = command.spawn().map_err(|e| format!("cannot start {}: {e}", program.display()))?;
        let (input, stdout, mut stderr) =
            (child.stdin.take().expect("piped"), child.stdout.take().expect("piped"), child.stderr.take().expect("piped"));
        let (send, output) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
                let line = String::from_utf8_lossy(&line).trim_end_matches('\r').to_string();
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        // read as it comes, or a game that complains a lot would stop to wait for a reader
        let complaints = Arc::new(Mutex::new(Vec::new()));
        let heard = complaints.clone();
        std::thread::spawn(move || {
            let mut piece = [0; 4096];
            while let Ok(n @ 1..) = stderr.read(&mut piece) {
                let mut heard = heard.lock().expect("no panic while held");
                heard.extend_from_slice(&piece[..n]);
                let over = heard.len().saturating_sub(TEXT);
                heard.drain(..over);
            }
        });
        let about = Value::Null;
        let state = String::new();
        let mut game = Game { child, input, output, complaints, about, frame: 0, state, failed: 0, warned: 0, quit: false };
        let loaded = game.answer();
        if loaded.ended.is_some() { Err(loaded.said) } else { Ok((game, loaded.said)) }
    }

    fn complaints(&self) -> String {
        String::from_utf8_lossy(&std::mem::take(&mut *self.complaints.lock().expect("no panic while held"))).into_owned()
    }

    /// Send script lines and wait until they are played, or the game ends.
    fn send(&mut self, script: &str) -> Answer {
        // a game that has gone cannot be written to, and `answer` says how it went
        let _ = writeln!(self.input, "{}", json!({"script": script}));
        self.answer()
    }

    fn answer(&mut self) -> Answer {
        let (mut said, mut marks) = (String::new(), Vec::new());
        loop {
            let line = match self.output.recv_timeout(PATIENCE) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => {
                    said += &format!("the game gave no answer in {} s and was stopped\n", PATIENCE.as_secs());
                    return Answer { said, marks, ended: Some(Ended::Crashed) };
                }
                Err(RecvTimeoutError::Disconnected) => {
                    let status = self.child.wait();
                    std::thread::sleep(Duration::from_millis(50));
                    let how = status.as_ref().map_or_else(|e| e.to_string(), |status| status.to_string());
                    said += &format!("the game ended ({how})\n{}", self.complaints());
                    let refused = status.is_ok_and(|s| s.code() == Some(2));
                    return Answer { said, marks, ended: Some(if refused { Ended::Refused } else { Ended::Crashed }) };
                }
            };
            let (printed, mark) = line.split_once('\u{1e}').map_or((line.as_str(), None), |(a, b)| (a, Some(b)));
            if mark.is_none() || !printed.is_empty() {
                self.failed += usize::from(printed.starts_with("fail "));
                self.warned += usize::from(printed.starts_with("warn "));
                self.quit |= printed.starts_with("quit frame=");
                said.push_str(printed);
                said.push('\n');
            }
            let Some(mark) = mark else { continue };
            if let Some(about) = mark.strip_prefix("ready ") {
                self.about = serde_json::from_str(about).unwrap_or_default();
                continue;
            }
            let mut words = mark.split(' ');
            let number = words.next().and_then(|w| w.parse().ok()).unwrap_or(0);
            self.frame = words.next().and_then(|w| w.parse().ok()).unwrap_or(self.frame);
            self.state = words.next().unwrap_or_default().to_string();
            if number == 0 {
                break;
            }
            marks.push((number, self.frame, self.state.clone()));
        }
        // what it wrote to stderr meanwhile, which may be a moment behind
        std::thread::sleep(Duration::from_millis(20));
        said.push_str(&self.complaints());
        Answer { said, marks, ended: None }
    }

    fn at(&self) -> String {
        format!("at frame={} failed={} warnings={} state={}", self.frame, self.failed, self.warned, self.state)
    }
}

pub struct Games {
    /// What `cargo build` is told.
    build: Vec<String>,
    /// The server's own folder among the temporary ones.
    work: PathBuf,
    /// The copy of the game that is run, and when the build it came from began.
    program: Option<(PathBuf, SystemTime)>,
    /// Where the engine that was built into it lies.
    engine: Option<PathBuf>,
    copies: u32,
    game: Option<Game>,
    played: Vec<Line>,
    /// What the game had saved as the played lines began, when they come from a bug report.
    data: Option<PathBuf>,
    /// Why there is no game, for `status`.
    stopped: &'static str,
    /// The last game crashed: the next `play` starts a fresh world.
    crashed: bool,
}

impl Drop for Games {
    fn drop(&mut self) {
        self.game = None;
        if let Some((program, _)) = &self.program {
            let _ = std::fs::remove_file(program);
        }
        let _ = std::fs::remove_dir_all(&self.work);
    }
}

impl Games {
    pub fn new(build: Vec<String>) -> Games {
        let work = std::env::temp_dir().join(format!("wayfire-live-{}", std::process::id()));
        let stopped = "nothing has been played yet";
        Games { build, work, program: None, engine: None, copies: 0, game: None, played: Vec::new(), data: None, stopped, crashed: false }
    }

    /// Run a tool; none if there is no such tool.
    pub fn call(&mut self, tool: &str, arguments: &Value) -> Option<Outcome> {
        Some(match tool {
            "play" => match arguments["script"].as_str() {
                Some(script) => self.play(script),
                None => Err(error("`script` is needed: script lines, one per line")),
            },
            "build" => self.build(arguments["resume"].as_bool().unwrap_or(true)),
            "rewind" => match arguments["frame"].as_u64() {
                Some(frame) => self.rewind(frame),
                None => Err(error("`frame` is needed: a whole number")),
            },
            "open_report" => {
                let before = arguments["before"].as_f64().unwrap_or(0.0).max(0.0);
                self.open_report(arguments["name"].as_str(), arguments["how"].as_str().unwrap_or("replay"), before)
            }
            "soak" => {
                let number = |name: &str, or: u64| arguments[name].as_u64().unwrap_or(or);
                let words = |name: &str| arguments[name].as_str().unwrap_or_default();
                self.soak(number("seconds", 300), number("seed", 1), number("jobs", 3), words("keys"), words("before"))
            }
            "shape" => match arguments["file"].as_str() {
                Some(file) => self.shape(file, arguments),
                None => Err(error("`file` is needed: a .shape file")),
            },
            "status" => Ok(vec![text(self.status())]),
            "stop" => {
                self.game = None;
                self.stopped = "stopped";
                let kept = count(self.played.len());
                Ok(vec![text(format!("stopped; {kept} played and kept, and `play` carries on from there"))])
            }
            _ => return None,
        })
    }

    pub fn sleep(&mut self) {
        if self.game.take().is_some() {
            self.stopped = "asleep after being idle; `play` carries on where it was";
        }
    }

    /// Whether what cargo would build here is a Wayfire game. A plugin has this server on in every
    /// folder, and it must not build and run some other program that happens to be there.
    // ponytail: looks for the name in one Cargo.toml; a virtual workspace that never names it is refused
    fn ours(&self) -> Result<(), String> {
        let named = self.build.iter().position(|a| a == "--manifest-path").and_then(|i| self.build.get(i + 1));
        let here = std::env::current_dir().unwrap_or_default();
        let nearest = || here.ancestors().map(|d| d.join("Cargo.toml")).find(|p| p.is_file());
        match named.map(PathBuf::from).or_else(nearest).and_then(|p| std::fs::read_to_string(p).ok()) {
            Some(toml) if toml.contains("wayfire-engine") => Ok(()),
            _ => Err("no Wayfire game here: work in a folder made by `wayfire new`, one whose Cargo.toml \
                      depends on wayfire-engine"
                .into()),
        }
    }

    /// Build the game: the copy of its program to run, and where the engine built into it lies.
    pub fn built(&mut self) -> Result<(PathBuf, Option<PathBuf>), String> {
        self.compile()?;
        Ok((self.program.as_ref().expect("just built").0.clone(), self.engine.clone()))
    }

    /// Build the game and copy its program, leaving what runs alone; else the compiler's words.
    fn compile(&mut self) -> Result<(), String> {
        self.ours()?;
        let begun = SystemTime::now();
        let built = command("cargo")
            .args(["build", "--release", "--message-format=json-render-diagnostics"])
            .args(&self.build)
            .output()
            .map_err(|e| format!("cannot run cargo: {e}"))?;
        if !built.status.success() {
            return Err(String::from_utf8_lossy(&built.stderr).into_owned());
        }
        let messages: Vec<Value> =
            String::from_utf8_lossy(&built.stdout).lines().filter_map(|line| serde_json::from_str(line).ok()).collect();
        let engine = messages.iter().find(|m| m["target"]["name"] == "wayfire_engine");
        self.engine = engine.and_then(|m| Some(Path::new(m["manifest_path"].as_str()?).parent()?.to_path_buf()));
        let program = messages
            .iter()
            .filter_map(|message| message["executable"].as_str().map(PathBuf::from))
            .next_back()
            .ok_or("cargo built no program: say which after `wayfire mcp`, such as --example NAME")?;
        self.copies += 1;
        let stem = program.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        // beside the program, so that what a game looks for near itself is still there
        let ours = format!("{stem}.live-{}-{}{}", std::process::id(), self.copies, std::env::consts::EXE_SUFFIX);
        let copy = program.with_file_name(ours);
        // sweep up after servers that could not, but only what is a day old: another server may be about
        // to start its own, or have let its game go to sleep
        let old_enough = |file: &std::fs::DirEntry| {
            let about = file.metadata().ok();
            let made = about.and_then(|m| Some(m.created().ok()?.max(m.modified().ok()?)));
            made.and_then(|m| m.elapsed().ok()).is_some_and(|age| age.as_secs() > 24 * 3600)
        };
        let left = program.parent().and_then(|folder| std::fs::read_dir(folder).ok());
        for old in left.into_iter().flatten().flatten() {
            let name = old.file_name().to_string_lossy().into_owned();
            let in_use = self.program.as_ref().is_some_and(|(p, _)| *p == old.path());
            if name.starts_with(&format!("{stem}.live-")) && !in_use && old_enough(&old) {
                let _ = std::fs::remove_file(old.path());
            }
        }
        std::fs::copy(&program, &copy).map_err(|e| format!("cannot copy {}: {e}", program.display()))?;
        self.program = Some((copy, begun));
        Ok(())
    }

    /// Start a fresh world and play in it what has been played; says how that went.
    fn restart(&mut self) -> Result<String, String> {
        self.game = None;
        let (program, _) = self.program.as_ref().expect("built before it is started");
        let (mut game, mut said) = Game::start(program, &self.work.join("home"), self.data.as_deref()).inspect_err(|_| {
            self.stopped = "it could not start";
        })?;
        // pictures are not taken again, so that those already taken stay as they were
        let before: Vec<Line> =
            self.played.iter().filter(|l| !l.text.starts_with("shot ")).cloned().collect();
        if !before.is_empty() {
            let script: Vec<&str> = before.iter().map(|l| l.text.as_str()).collect();
            let answer = game.send(&script.join("\n"));
            if answer.ended.is_some() {
                (self.stopped, self.crashed) = ("crashed", true);
                let why = "that was while the lines played before were being played again: `rewind` can stop \
                    short of it, and the next `play` starts a fresh world";
                return Err(format!("{said}{}{why}", answer.said));
            }
            let mut differs = None;
            self.played.clear();
            for (number, frame, state) in answer.marks {
                let was = &before[number - 1];
                if differs.is_none() && !was.state.is_empty() && (was.frame, &was.state) != (frame, &state) {
                    differs = Some(format!(
                        "differs from line {number}, `{}`: frame {frame} state {state}, before frame {} state {}",
                        was.text, was.frame, was.state
                    ));
                }
                self.played.push(Line { text: was.text.clone(), frame, state });
            }
            let how = match differs {
                Some(how) => format!(": the result {how}"),
                // lines never played here have nothing to be compared with
                None if before.iter().all(|l| l.state.is_empty()) => String::new(),
                None => ": the result is the same all the way".into(),
            };
            said += &format!("replayed {} to frame {}{how}\n", count(before.len()), game.frame);
            for line in answer.said.lines().filter(|l| l.starts_with("warn ") || l.starts_with("fail ")) {
                said += &format!("{line}\n");
            }
        }
        self.game = Some(game);
        Ok(said)
    }

    /// Have a game running.
    fn wake(&mut self) -> Result<String, String> {
        if self.game.is_some() {
            return Ok(String::new());
        }
        if std::mem::take(&mut self.crashed) {
            self.played.clear();
            self.data = None;
        }
        if self.program.is_none() {
            self.compile()?;
        }
        self.restart()
    }

    fn play(&mut self, script: &str) -> Outcome {
        let mut said = self.wake().map_err(error)?;
        let game = self.game.as_mut().expect("awake");
        let answer = game.send(script);
        let (at, quit) = (game.at(), game.quit);
        let lines: Vec<&str> = script.trim_start_matches('\u{feff}').lines().collect();
        for (number, frame, state) in answer.marks {
            self.played.push(Line { text: lines[number - 1].trim().to_string(), frame, state });
        }
        self.keep();
        said += &answer.said;
        if let Some(how) = answer.ended {
            self.game = None;
            said += if how == Ended::Refused {
                self.stopped = "it stopped at a line it could not do";
                "the next `play` carries on after the last line that was done"
            } else {
                (self.stopped, self.crashed) = ("crashed", true);
                "the next `play` starts a fresh world; `rewind` brings back one before this"
            };
            return Err(error(said));
        }
        if quit {
            said += "note: the game has quit, so no more frames pass; `rewind` or `build` starts another\n";
        }
        if self.changed() {
            said += "note: the source has changed since this build; `build` plays the new code\n";
        }
        let mut content = vec![text(format!("{said}{at}"))];
        content.extend(pictures(&answer.said));
        if answer.said.lines().any(|l| l.starts_with("refused: ")) { Err(content) } else { Ok(content) }
    }

    fn build(&mut self, resume: bool) -> Outcome {
        let old = self.program.clone();
        // the old game plays on until the new code compiles
        if let Err(e) = self.compile() {
            let still = if self.game.is_some() { "; the world as it was is still live" } else { "" };
            return Err(error(format!("it does not build{still}\n{e}")));
        }
        self.game = None;
        if let Some((old, _)) = old {
            let _ = std::fs::remove_file(old);
        }
        self.crashed = false;
        if !resume {
            self.played.clear();
            self.data = None;
        }
        let said = self.restart().map_err(error)?;
        self.keep();
        Ok(vec![text(format!("built\n{said}{}", self.game.as_ref().expect("started").at()))])
    }

    fn rewind(&mut self, frame: u64) -> Outcome {
        if self.played.is_empty() {
            return Err(error("nothing has been played"));
        }
        let mut kept = Vec::new();
        let mut at = 0;
        for line in &self.played {
            if line.frame <= frame {
                at = line.frame;
                kept.push(line.clone());
                continue;
            }
            if let Some(text) = first_frames(&line.text, frame - at) {
                kept.push(Line { text, frame, state: String::new() });
            }
            break;
        }
        self.played = kept;
        self.crashed = false;
        if self.program.is_none() {
            self.compile().map_err(error)?;
        }
        let said = self.restart().map_err(error)?;
        self.keep();
        Ok(vec![text(format!("{said}{}", self.game.as_ref().expect("started").at()))])
    }

    /// Bring back what a player reported with the bug key: the folder's own words and picture, and the
    /// world as it was then, or so many seconds `before`.
    fn open_report(&mut self, name: Option<&str>, how: &str, before: f64) -> Outcome {
        let folder = report_folder(Path::new("reports"), name).map_err(error)?;
        let read = |file: &str| {
            std::fs::read_to_string(folder.join(file)).map_err(|e| error(format!("cannot read {}: {e}", folder.join(file).display())))
        };
        let script = match how {
            "replay" => read("replay.txt")?,
            // a first step, in which the game sets itself up
            "scene" => format!("wait 1\n{}", read("scene.txt")?),
            _ => return Err(error("`how` is `replay` or `scene`")),
        };
        let all: u64 = script.lines().map(frames_of).sum();
        let until = if how == "replay" { all.saturating_sub((before * 60.0) as u64) } else { all };
        let says = std::fs::read_to_string(folder.join("says.txt")).unwrap_or_default();
        let mut told = format!("{}, {all} frames\n{says}", folder.display());
        let mut content: Vec<Value> = picture(&folder.join("picture.png")).into_iter().collect();
        if self.program.is_none() {
            self.compile().map_err(error)?;
        }
        self.played = lines_until(&script, until);
        self.data = Some(folder.join("data")).filter(|d| d.is_dir());
        self.crashed = false;
        let checks = self.played.iter().any(|l| is_check(&l.text));
        let went = self.restart();
        let failed = went.is_err();
        let said = went.unwrap_or_else(|e| e);
        // each check after the first that fails says the same
        let mut parted = None;
        for line in said.lines() {
            if line.starts_with("fail ") && line.contains(" expect=\"state ") {
                parted = parted.or(line.split(' ').find_map(|w| w.strip_prefix("frame=")));
            } else {
                told += &format!("{line}\n");
            }
        }
        if let Some(frame) = parted {
            told += &format!(
                "the replay parts from the recording at frame {frame} or in the 600 before it: another build or machine, or \
                 something in the game that is not the same each time; `how: \"scene\"` puts things where they were\n"
            );
        } else if checks && !failed {
            told += "the replay goes as the recording did, at every check\n";
        }
        // they have been made; after a fix the state is meant to be another
        self.played.retain(|l| !is_check(&l.text));
        self.keep();
        if let Some(game) = &self.game {
            told += &game.at();
        }
        content.insert(0, text(told));
        if failed { Err(content) } else { Ok(content) }
    }

    /// A model written as text: what the engine says of it, and its picture. While the game's code does
    /// not compile, the last program that did will do.
    fn shape(&mut self, file: &str, asked: &Value) -> Outcome {
        if let Err(e) = self.compile()
            && self.program.is_none()
        {
            return Err(error(e));
        }
        let (program, _) = self.program.as_ref().expect("just built, or before");
        std::fs::create_dir_all(&self.work).map_err(|e| error(e.to_string()))?;
        let shown = self.work.join("shape.png");
        let _ = std::fs::remove_file(&shown);
        let mut run = command(program);
        run.args(["--shape", file]);
        if asked["picture"].as_bool().unwrap_or(true) {
            run.arg("--picture").arg(&shown).args(["--open", &asked["open"].as_f64().unwrap_or(0.0).to_string()]);
        }
        if let Some(to) = asked["glb"].as_str() {
            run.args(["--glb", to]);
        }
        let ran = run.output().map_err(|e| error(format!("cannot start the game: {e}")))?;
        let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).lines().filter(|l| !l.contains("shape.png")).map(|l| format!("{l}\n")).collect::<String>();
        let mut content = vec![text(said(&ran.stdout) + &said(&ran.stderr))];
        content.extend(picture(&shown));
        // something wrong with the model is an answer; one that cannot be read is an error
        if matches!(ran.status.code(), Some(0 | 1)) { Ok(content) } else { Err(content) }
    }

    /// Random play in games of its own, with no window, from as many seeds as `jobs`: what it met, and a
    /// script for each thing found that does it again. `before` is what gets a game past its menus.
    pub fn soak(&mut self, seconds: u64, seed: u64, jobs: u64, keys: &str, before: &str) -> Outcome {
        self.compile().map_err(error)?;
        std::fs::create_dir_all(&self.work).map_err(|e| error(e.to_string()))?;
        let (program, _) = self.program.as_ref().expect("just built");
        let runs: Vec<(u64, PathBuf)> = (seed..seed + jobs.clamp(1, 6))
            .map(|seed| (seed, self.work.join(format!("soak-{seed}.txt"))))
            .collect();
        for (seed, script) in &runs {
            std::fs::write(script, format!("{}\nsoak {seconds} {seed} {keys}\n", before.trim_end())).map_err(|e| error(e.to_string()))?;
        }
        let (mut said, mut found) = (String::new(), Vec::new());
        let lanes = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4));
        let together = |scripts| side_by_side(program, scripts, lanes, &[], &|_, _, _, _| {});
        for ((seed, _), (told, _)) in runs.iter().zip(together(runs.iter().map(|(_, s)| s.clone()).collect())) {
            let lines = |start: &str| told.lines().filter(|l| l.starts_with(start)).map(|l| format!("{l}\n")).collect::<String>();
            said += &(lines("cover ") + &lines("soaked "));
            found.extend(told.lines().filter_map(|l| Some(PathBuf::from(l.strip_prefix("found ")?.split_once("script=")?.1))));
            if !told.contains("\nsoaked ") {
                let stopped = Path::new("found").join(format!("running-{seed}.txt"));
                if !stopped.exists() {
                    return Err(error(format!("{said}the game did not get as far as the soak\n{told}")));
                }
                let crash = stopped.with_file_name(format!("crash-{seed}.txt"));
                let _ = std::fs::rename(&stopped, &crash);
                let _ = std::fs::rename(long(&stopped), long(&crash));
                found.push(crash);
                said += &format!("seed={seed} crashed\n");
            }
        }
        // the same thing met from two seeds is one thing
        let mut kept: Vec<(String, PathBuf)> = Vec::new();
        for script in found {
            let what = std::fs::read_to_string(&script).unwrap_or_default().lines().next().map(what).unwrap_or_default();
            let crash = is_crash(&script);
            if !crash && kept.iter().any(|(other, _)| *other == what) {
                let _ = std::fs::remove_file(long(&script));
                let _ = std::fs::remove_file(script);
            } else {
                kept.push((what, script));
            }
        }
        // each again in a fresh game: the last episode alone if that is enough
        let again: Vec<PathBuf> = kept.iter().flat_map(|(_, s)| [s.clone(), long(s)]).collect();
        let went = together(again);
        for ((what_was, script), went) in kept.iter().zip(went.chunks(2)) {
            let same = |(told, code): &(String, Option<i32>)| {
                if is_crash(script) {
                    !matches!(code, Some(0..=2))
                } else {
                    told.lines().any(|l| l.starts_with("warn ") && what(l) == *what_was)
                }
            };
            let why = |told: &str| told.lines().find(|l| l.contains("panicked at")).unwrap_or("").to_string();
            let what = if is_crash(script) { why(&went[1].0) } else { what_was.clone() };
            if same(&went[0]) {
                let _ = std::fs::remove_file(long(script));
                said += &format!("found {what} script={}\n", script.display());
            } else if same(&went[1]) {
                let _ = std::fs::rename(long(script), script);
                said += &format!("found {what} script={} (the whole run up to it)\n", script.display());
            } else {
                said += &format!("found {what_was}, which did not come again: {}\n", long(script).display());
            }
        }
        said += &format!("{} found in {} s of play from {} seeds\n", kept.len(), seconds * runs.len() as u64, runs.len());
        if kept.is_empty() { Ok(vec![text(said)]) } else { Err(vec![text(said)]) }
    }

    /// Where the lines played are written: a script that `--run` plays.
    fn script(&self) -> PathBuf {
        self.work.join("played.txt")
    }

    fn keep(&self) {
        let lines: String = self.played.iter().map(|l| format!("{}\n", l.text)).collect();
        let _ = std::fs::create_dir_all(&self.work);
        let _ = std::fs::write(self.script(), lines);
    }

    /// Whether any source has been written since the program that runs was built.
    fn changed(&self) -> bool {
        let Some((_, built)) = &self.program else { return false };
        let engine = self.game.as_ref().and_then(|g| g.about["engine"].as_str());
        let here = std::env::current_dir().unwrap_or_default();
        changed_since(&here, *built)
            || engine.map(Path::new).is_some_and(|e| !e.starts_with(&here) && changed_since(e, *built))
    }

    fn status(&mut self) -> String {
        if self.game.as_mut().is_some_and(|g| !matches!(g.child.try_wait(), Ok(None))) {
            self.game = None;
            (self.stopped, self.crashed) = ("it ended on its own", true);
        }
        let mut said = match &self.game {
            Some(game) => {
                let memory = memory(game.child.id()).map_or("unknown".into(), |mb| format!("{mb} MB"));
                format!("running: yes, memory {memory}\n{}\n", game.at())
            }
            None => format!("running: no ({})\n", self.stopped),
        };
        if let Some((program, built)) = &self.program {
            let age = built.elapsed().unwrap_or_default().as_secs();
            let changed = if self.changed() { "yes" } else { "no" };
            said += &format!("program: {}\nbuilt {age} s ago, source changed since: {changed}\n", program.display());
            if console(program) == Some(true) {
                said += "a console window opens with it: `#![cfg_attr(all(windows, not(test)), windows_subsystem = \"windows\")]` stops that\n";
            }
        }
        if let Some(about) = self.game.as_ref().map(|g| &g.about) {
            let own = |default: &Value| if default.as_bool() == Some(true) { " (still the engine's)" } else { "" };
            said += &format!("window title: {}{}\n", about["title"], own(&about["default_title"]));
            said += &format!("icon{}\n", if own(&about["default_icon"]).is_empty() { ": the game's" } else { own(&about["default_icon"]) });
            said += &format!("engine source: {}\n", about["engine"].as_str().unwrap_or("unknown"));
        }
        said + &format!("played: {}, in {}", count(self.played.len()), self.script().display())
    }
}

/// The script with all that was played, beside the short one.
fn long(script: &Path) -> PathBuf {
    script.with_extension("long.txt")
}

fn is_crash(script: &Path) -> bool {
    script.file_name().is_some_and(|n| n.to_string_lossy().starts_with("crash-"))
}

/// What a `warn` line is about, less when, where and how much.
fn what(line: &str) -> String {
    let keeps = |w: &&str| *w == "clip" || ["kind=", "a=", "b="].iter().any(|k| w.starts_with(k));
    line.split(' ').filter(keeps).collect::<Vec<_>>().join(" ")
}

/// What a script's first lines, all comments, ask its game to be run with: the words from the `--`
/// on in a `` `-- --map island` `` there. None if they ask for nothing.
fn asks(script: &str) -> Vec<String> {
    let said = script.lines().take_while(|l| l.starts_with('#')).find_map(|l| Some(l.split_once("`-- ")?.1.split_once('`')?.0));
    said.map_or_else(Vec::new, |said| ["--"].into_iter().chain(said.split_whitespace()).map(String::from).collect())
}

/// Run scripts in games of their own, `lanes` at a time, in the order given; what each said, errors
/// last, and its exit code. `ended` is told of each as it ends: which, what it said, its code and the
/// seconds it took. A game is given what its script asks for in its first lines.
pub fn side_by_side(
    program: &Path,
    scripts: Vec<PathBuf>,
    lanes: usize,
    flags: &[&str],
    ended: &(dyn Fn(usize, &str, Option<i32>, f32) + Sync),
) -> Vec<(String, Option<i32>)> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = Mutex::new(vec![(String::new(), None); scripts.len()]);
    std::thread::scope(|scope| {
        for _ in 0..lanes {
            scope.spawn(|| {
                while let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                    && let Some(script) = scripts.get(i)
                {
                    let began = std::time::Instant::now();
                    let asked = asks(&std::fs::read_to_string(script).unwrap_or_default());
                    let ran = command(program).arg("--run").arg(script).args(flags).args(asked).stdin(Stdio::null()).output();
                    let told = ran.map_or_else(
                        |e| (e.to_string(), Some(2)),
                        |o| (String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr), o.status.code()),
                    );
                    ended(i, &told.0, told.1, began.elapsed().as_secs_f32());
                    done.lock().expect("no panic while held")[i] = told;
                }
            });
        }
    });
    done.into_inner().expect("no panic while held")
}

/// The folder of a report by its name in `reports` or its path; the newest if not said.
fn report_folder(reports: &Path, name: Option<&str>) -> Result<PathBuf, String> {
    if let Some(name) = name {
        let found = [reports.join(name), PathBuf::from(name)].into_iter().find(|f| f.join("says.txt").is_file());
        return found.ok_or(format!("there is no report {name}"));
    }
    let numbered = |e: std::fs::DirEntry| Some((e.file_name().to_str()?.parse::<u32>().ok()?, e.path()));
    let newest = std::fs::read_dir(reports).into_iter().flatten().flatten().filter_map(numbered).max();
    newest.map(|(_, folder)| folder).ok_or("there are no reports: F8 in the game's window saves one in `reports`".into())
}

/// Whether a line checks the state that a recording had.
fn is_check(line: &str) -> bool {
    line.starts_with("expect state ")
}

/// Words that a number follows and that hold no key for so many frames.
const NOT_HELD: [&str; 6] = ["hour", "shot", "turn", "wheel", "roll", "clock"];

/// How many frames a script line takes.
pub fn frames_of(line: &str) -> u64 {
    match line.split('#').next().unwrap_or("").split_whitespace().collect::<Vec<_>>()[..] {
        ["turn" | "wheel", _] | ["close"] => 1,
        [keys, count] if !NOT_HELD.contains(&keys) => count.parse().unwrap_or(0),
        _ => 0,
    }
}

/// The lines of a script up to a frame, not yet played.
fn lines_until(script: &str, until: u64) -> Vec<Line> {
    let (mut lines, mut frame) = (Vec::new(), 0);
    for line in script.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let takes = frames_of(line);
        let whole = frame + takes <= until;
        let text = if whole { Some(line.to_string()) } else { first_frames(line, until - frame) };
        frame = if whole { frame + takes } else { until };
        lines.extend(text.map(|text| Line { text, frame, state: String::new() }));
        if !whole {
            break;
        }
    }
    lines
}

/// The first `frames` of a line that holds keys for more than that many; none for any other line.
fn first_frames(line: &str, frames: u64) -> Option<String> {
    let words: Vec<&str> = line.split('#').next()?.split_whitespace().collect();
    match words[..] {
        [keys, count]
            if frames > 0
                && !NOT_HELD.contains(&keys)
                && count.parse::<u64>().is_ok_and(|n| n > frames) =>
        {
            Some(format!("{keys} {frames}"))
        }
        _ => None,
    }
}

/// The pictures that `shot` lines saved, as a result carries them.
fn pictures(said: &str) -> impl Iterator<Item = Value> {
    said.lines()
        .filter_map(|line| Some(line.strip_prefix("shot ")?.split_once(" file=")?.1))
        .filter_map(|file| picture(Path::new(file)))
        .take(PICTURES)
}

fn picture(file: &Path) -> Option<Value> {
    let kind = if file.extension().is_some_and(|e| e == "png") { "image/png" } else { "image/jpeg" };
    Some(json!({"type": "image", "data": base64(&std::fs::read(file).ok()?), "mimeType": kind}))
}

fn base64(bytes: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let all = three.iter().enumerate().fold(0u32, |all, (i, &b)| all | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= three.len() { SET[(all >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// Whether anything that goes into a program has been written in this folder since `when`.
fn changed_since(folder: &Path, when: SystemTime) -> bool {
    std::fs::read_dir(folder).into_iter().flatten().flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(kind) = entry.file_type() else { return false };
        if kind.is_dir() {
            !name.starts_with('.') && name != "target" && changed_since(&entry.path(), when)
        } else {
            (name.ends_with(".rs") || name.ends_with(".wgsl") || name == "Cargo.toml")
                && entry.metadata().and_then(|m| m.modified()).is_ok_and(|written| written > when)
        }
    })
}

/// Whether a Windows program opens a console window: its header's "subsystem".
fn console(program: &Path) -> Option<bool> {
    let bytes = std::fs::read(program).ok()?;
    if bytes.get(..2)? != b"MZ" {
        return None;
    }
    let header = u32::from_le_bytes(bytes.get(0x3c..0x40)?.try_into().ok()?) as usize;
    Some(bytes.get(header + 0x5c..header + 0x5e)? == [3, 0])
}

/// The megabytes a process holds.
fn memory(process: u32) -> Option<u64> {
    let kilobytes = if cfg!(windows) {
        let listed = command("tasklist").args(["/FI", &format!("PID eq {process}"), "/FO", "CSV", "/NH"]).output().ok()?;
        // the last of the quoted fields: "123,456 K"
        let field = String::from_utf8_lossy(&listed.stdout).trim().rsplit("\",\"").next()?.to_string();
        field.chars().filter(char::is_ascii_digit).collect::<String>().parse::<u64>().ok()?
    } else {
        let status = std::fs::read_to_string(format!("/proc/{process}/status")).ok()?;
        status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?.split_whitespace().next()?.parse().ok()?
    };
    Some(kilobytes / 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_project_is_neither_built_nor_run() {
        let toml = std::env::temp_dir().join(format!("wayfire-other-{}.toml", std::process::id()));
        std::fs::write(&toml, "[package]\nname = \"somebody-elses\"\n").expect("write");
        let mut games = Games::new(vec!["--manifest-path".into(), toml.display().to_string()]);
        assert!(games.compile().unwrap_err().contains("no Wayfire game"));
        let _ = std::fs::remove_file(toml);
    }

    #[test]
    fn a_script_is_run_with_what_its_first_lines_ask_for() {
        let script = "# covers: maps\n# The harbour, run with `-- --map island/harbour`: the boats.\nwait 45\n";
        assert_eq!(asks(script), ["--", "--map", "island/harbour"]);
        // no asking, and none after the first lines
        for script in ["# covers: farm\nwait 1\n", "wait 1\n# run with `-- --map island`\n"] {
            assert!(asks(script).is_empty(), "{script}");
        }
    }

    #[test]
    fn a_line_is_cut_at_a_frame_only_where_it_holds_keys() {
        assert_eq!(first_frames("forward+run 60 # to the door", 25).as_deref(), Some("forward+run 25"));
        for (line, frames) in [("forward 60", 0), ("forward 60", 60), ("turn 90", 1), ("hour 21", 1), ("expect z 1", 1)] {
            assert_eq!(first_frames(line, frames), None, "{line} {frames}");
        }
    }

    #[test]
    fn a_recording_is_cut_at_a_frame() {
        let script = "# made by hand\nwindow 800x600\nKeyW 30\n\nroll 2\nclock 1700000000\nturn 90\nwait 10\ntap KeyW\nKeyW 5\nclose";
        assert_eq!(script.lines().map(frames_of).sum::<u64>(), 47);
        let cut = |until| lines_until(script, until).iter().map(|l| (l.text.clone(), l.frame)).collect::<Vec<_>>();
        assert_eq!(cut(47).len(), 9);
        assert_eq!(cut(47)[8], ("close".into(), 47));
        assert_eq!(cut(12), [("window 800x600".into(), 0), ("KeyW 12".into(), 12)]);
        assert_eq!(cut(35).last(), Some(&("wait 4".into(), 35)));
    }

    #[test]
    fn base64_is_as_the_standard_has_it() {
        for (plain, coded) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(plain.as_bytes()), coded);
        }
    }
}
