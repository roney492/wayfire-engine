//! The server over a pipe, as a client uses it.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

struct Server {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    asked: u64,
}

/// What a tool gave back.
struct Told {
    error: bool,
    text: String,
    content: Vec<Value>,
}

impl Server {
    fn start(build: &[&str]) -> Server {
        let mut child = Command::new(env!("CARGO_BIN_EXE_wayfire"))
            .arg("mcp")
            .args(build)
            .current_dir(root())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the server starts");
        let input = child.stdin.take();
        let output = BufReader::new(child.stdout.take().expect("piped"));
        Server { child, input, output, asked: 0 }
    }

    fn say(&mut self, message: Value) {
        writeln!(self.input.as_mut().expect("open"), "{message}").expect("the server listens");
    }

    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.asked += 1;
        self.say(json!({"jsonrpc": "2.0", "id": self.asked, "method": method, "params": params}));
        let mut line = String::new();
        self.output.read_line(&mut line).expect("the server answers");
        let reply: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("not a message ({e}): {line}"));
        assert_eq!(reply["id"], self.asked, "{reply}");
        reply
    }

    fn tool(&mut self, name: &str, arguments: Value) -> Told {
        let reply = self.ask("tools/call", json!({"name": name, "arguments": arguments}));
        let content = reply["result"]["content"].as_array().unwrap_or_else(|| panic!("{reply}")).clone();
        let text = content.iter().filter_map(|c| c["text"].as_str()).collect();
        let error = reply["result"]["isError"].as_bool().expect("says whether it failed");
        println!("--- {name}{}\n{text}", if error { " (error)" } else { "" });
        Told { error, text, content }
    }

    fn play(&mut self, script: &str) -> Told {
        self.tool("play", json!({"script": script}))
    }

    /// Close the server's input, which ends it.
    fn close(mut self) {
        self.input = None;
        assert!(self.child.wait().expect("it ends").success());
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // asked to end first, so that it stops its game
        self.input = None;
        for _ in 0..100 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let _ = self.child.kill();
    }
}

fn names(listed: &Value) -> Vec<&str> {
    listed["result"]["tools"].as_array().expect("tools").iter().filter_map(|t| t["name"].as_str()).collect()
}

const TOOLS: [&str; 8] = ["play", "build", "rewind", "open_report", "soak", "shape", "status", "stop"];

#[test]
fn it_speaks_both_handshakes() {
    // before 2026-07-28: `initialize`, then the rest
    let mut old = Server::start(&[]);
    let client = json!({"name": "test", "version": "1"});
    let hello = old.ask("initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": client}));
    assert_eq!(hello["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(hello["result"]["serverInfo"]["name"], "wayfire");
    assert!(hello["result"]["capabilities"]["tools"].is_object());
    // the notification gets no answer: the next line read is the ping's
    old.say(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    assert!(old.ask("ping", json!({}))["result"].is_object());
    assert_eq!(names(&old.ask("tools/list", json!({}))), TOOLS);
    old.close();

    // from 2026-07-28: no handshake, and the revision goes with each request
    let mut new = Server::start(&[]);
    let spoken = |version: &str| {
        json!({"_meta": {"io.modelcontextprotocol/protocolVersion": version,
            "io.modelcontextprotocol/clientCapabilities": {}}})
    };
    let found = new.ask("server/discover", spoken("2026-07-28"));
    assert_eq!(found["result"]["supportedVersions"], json!(["2026-07-28"]));
    assert_eq!(found["result"]["resultType"], "complete");
    assert_eq!(found["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "wayfire");
    let listed = new.ask("tools/list", spoken("2026-07-28"));
    assert_eq!(names(&listed), TOOLS);
    assert!(listed["result"]["ttlMs"].is_u64() && listed["result"]["cacheScope"] == "public");
    let refused = new.ask("tools/list", spoken("1999-01-01"));
    assert_eq!(refused["error"]["code"], -32022);
    assert_eq!(refused["error"]["data"]["requested"], "1999-01-01");
    new.close();
}

/// A game of its own, written among the examples for as long as the test runs.
struct Sample(PathBuf);

impl Sample {
    const SOURCE: &str = r#"
use wayfire_engine::math::Vec3;
use wayfire_engine::{Front, Pose, Terrain, World};

const NUDGE: f32 = 0.0;

fn build() -> World {
    let mut world = World::new();
    world.set_terrain(Terrain::from_fn(64, 2.0, |_, _| 0.0));
    world.add_box("crate", Vec3::new(3.0, 0.5, 6.0), Vec3::splat(0.5), [0.5, 0.3, 0.1], true);
    world.add_player(Vec3::ZERO, 0.0);
    let mut frame = 0;
    world.on_step(move |world| {
        frame += 1;
        if frame == 91 && NUDGE != 0.0 {
            world.move_thing("crate", Pose::from_translation(Vec3::new(NUDGE, 0.5, 6.0)));
        }
        if world.pressed("F8") {
            let saves = wayfire_engine::data_dir("mcp-test");
            println!("saves={}", saves.display());
            println!("saved={}", std::fs::read_to_string(saves.join("one.sav")).unwrap_or_default());
        }
        if world.pressed("F9") {
            panic!("boom");
        }
    });
    world
}

fn main() {
    wayfire_engine::run_with(Front::default(), build)
}
"#;

    fn write(&self, source: &str) {
        std::fs::write(self.0.join("main.rs"), source).expect("the example is written");
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
        // and what was built of it, which would else gather in `target`
        let name = self.0.file_name().expect("named").to_string_lossy().into_owned();
        let built = Path::new(env!("CARGO_BIN_EXE_wayfire")).ancestors().nth(2).expect("in target");
        for file in [name.clone(), format!("{name}.exe"), format!("{name}.pdb"), format!("{name}.d")] {
            let _ = std::fs::remove_file(built.join("release/examples").join(file));
        }
    }
}

/// The value after `name=` in the line that says where the world is.
fn at<'a>(told: &'a Told, name: &str) -> &'a str {
    let line = told.text.lines().rev().find(|l| l.starts_with("at frame=")).unwrap_or_else(|| panic!("{}", told.text));
    line.split(' ').find_map(|word| word.strip_prefix(name)?.strip_prefix('=')).expect("in the line")
}

#[test]
#[ignore = "builds a game and needs a GPU: cargo test --release -p wayfire -- --ignored"]
fn it_plays_a_game_through_a_crash_and_a_rebuild() {
    let name = format!("_mcp_test_{}", std::process::id());
    let sample = Sample(root().join("examples").join(&name));
    std::fs::create_dir_all(&sample.0).expect("a folder for the example");
    sample.write(Sample::SOURCE);
    let mut server = Server::start(&["--example", &name, "--offline", "-j", "2"]);

    // a script is played, and the picture it asks for comes back with the result
    let picture = Path::new(env!("CARGO_TARGET_TMPDIR")).join("mcp-shot.png");
    let picture = picture.to_string_lossy().replace('\\', "/");
    let first = server.play(&format!("forward 90\nF8 1\nshot {picture} 320x180\nprint"));
    assert!(!first.error);
    assert_eq!((at(&first, "frame"), at(&first, "failed")), ("91", "0"));
    let image = first.content.iter().find(|c| c["type"] == "image").expect("a picture");
    assert_eq!(image["mimeType"], "image/png");
    assert!(image["data"].as_str().expect("data").starts_with("iVBOR"), "a PNG in base64");
    // the game's saves are in a folder made for the run, not among the player's
    let saves = first.text.lines().find_map(|l| l.strip_prefix("saves=")).expect("the game said where");
    assert!(saves.contains("wayfire-run-"), "{saves}");
    let state = at(&first, "state").to_string();

    let failed = server.play("expect y > 1000");
    assert!(!failed.error && at(&failed, "failed") == "1");

    let status = server.tool("status", json!({}));
    let after = |label: &str| {
        status.text.lines().find_map(|l| l.strip_prefix(label)).unwrap_or_else(|| panic!("no {label}")).to_string()
    };
    assert!(status.text.starts_with("running: yes, memory "));
    let program = PathBuf::from(after("program: "));

    // the lines kept are a script that gives the same result without the server
    let played = after("played: ");
    let played = played.split_once(" in ").expect("how many, and where").1;
    let run = Command::new(&program).arg("--run").arg(played).output().expect("the game runs a script");
    let done = String::from_utf8_lossy(&run.stdout);
    assert!(done.contains(&format!("state={state}")), "{done}");

    // the same source built again plays the same
    sample.write(Sample::SOURCE);
    let again = server.tool("build", json!({}));
    assert!(!again.error && again.text.contains("the result is the same all the way"));
    assert_eq!(at(&again, "state"), state);

    // a change shows from which line it differs
    sample.write(&Sample::SOURCE.replace("NUDGE: f32 = 0.0", "NUDGE: f32 = -3.0"));
    let differs = server.tool("build", json!({}));
    assert!(differs.text.contains("differs from line 2, `F8 1`"));

    // code that does not compile leaves the world as it was
    sample.write("fn main() { nonsense }");
    let broken = server.tool("build", json!({}));
    assert!(broken.error && broken.text.contains("nonsense") && broken.text.contains("still live"));
    let still = server.play("wait 1");
    assert!(!still.error && at(&still, "frame") == "92" && still.text.contains("the source has changed"));
    sample.write(Sample::SOURCE);
    assert!(!server.tool("build", json!({})).error);

    // a line the world cannot do keeps what was done before it
    let refused = server.play("wait 3\nput nothing 0 0 0");
    assert!(refused.error && refused.text.contains("nothing to move named nothing"));
    let on = server.play("wait 1");
    assert_eq!(at(&on, "frame"), "96");

    // a game that panics does not take the server with it
    let boom = server.play("F9 1");
    assert!(boom.error && boom.text.contains("boom"), "{}", boom.text);
    assert!(server.tool("status", json!({})).text.starts_with("running: no (crashed)"));
    // what was played before the crash can be had back
    let back = server.tool("rewind", json!({"frame": 91}));
    assert!(!back.error);
    assert_eq!((at(&back, "frame"), at(&back, "state")), ("91", state.as_str()));
    // to the middle of a line that holds keys
    let half = server.tool("rewind", json!({"frame": 30}));
    assert_eq!(at(&half, "frame"), "30");

    // stopped, the next `play` carries on
    assert!(!server.tool("stop", json!({})).error);
    assert!(server.tool("status", json!({})).text.starts_with("running: no (stopped)"));
    let woken = server.play("wait 1");
    assert_eq!(at(&woken, "frame"), "31");

    // and after a crash the next `play` is a fresh world
    assert!(server.play("F9 1").error);
    let fresh = server.play("wait 1");
    assert_eq!(at(&fresh, "frame"), "1");

    // a player's report: what was saved is there again, and the same keys come to the same state
    let report = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("report-{}", std::process::id()));
    std::fs::create_dir_all(report.join("data/mcp-test")).expect("a folder for the report");
    std::fs::write(report.join("data/mcp-test/one.sav"), "as it was").expect("written");
    std::fs::write(report.join("says.txt"), "fps=60\n").expect("written");
    std::fs::write(report.join("replay.txt"), format!("forward 90\nF8 1\nexpect state {state}\nwait 60\n")).expect("written");
    std::fs::write(report.join("scene.txt"), "put \"crate\" 1 5 6 0 0 0 1\nput \"player\" -2 0 4 90\n").expect("written");
    let name = report.to_string_lossy().into_owned();
    let opened = server.tool("open_report", json!({"name": name}));
    assert!(!opened.error && opened.text.contains("fps=60"), "{}", opened.text);
    assert!(opened.text.contains("goes as the recording did") && at(&opened, "frame") == "151");
    assert!(server.play("F8 1").text.contains("saved=as it was"), "the game finds what it had saved");
    let earlier = server.tool("open_report", json!({"name": name, "before": 1.5}));
    assert_eq!(at(&earlier, "frame"), "61");
    std::fs::write(report.join("replay.txt"), "forward 80\nexpect state 0123\nwait 9\nexpect state 0123\n").expect("written");
    let parted = server.tool("open_report", json!({"name": name}));
    assert!(!parted.error && parted.text.contains("parts from the recording at frame 80"), "{}", parted.text);
    let scene = server.tool("open_report", json!({"name": name, "how": "scene"}));
    assert!(!scene.error);
    assert_eq!(at(&server.play("expect x -2\nexpect z 4\nexpect crate.y 5"), "failed"), "0");
    std::fs::write(report.join("replay.txt"), "wait 5\nF9 1\n").expect("written");
    let crash = server.tool("open_report", json!({"name": name}));
    assert!(crash.error && crash.text.contains("boom"), "{}", crash.text);
    let short = server.tool("open_report", json!({"name": name, "before": 0.05}));
    assert!(!short.error && at(&short, "frame") == "3", "{}", short.text);
    assert!(server.tool("open_report", json!({"name": "nowhere"})).error);
    let _ = std::fs::remove_dir_all(report);

    server.close();
    assert!(!program.exists(), "the copy of the game is removed: {}", program.display());
}
