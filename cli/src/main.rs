//! `wayfire new <folder>` starts a game (`new.rs`).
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

mod game;
mod new;

use std::io::{BufRead, Write};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use serde_json::{Value, json};

use game::Games;

/// The revision without a handshake, and the ones with `initialize`.
const MODERN: &str = "2026-07-28";
const LEGACY: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// A game not asked for anything this long is stopped; it comes back by replay.
const IDLE: Duration = Duration::from_secs(15 * 60);
const ABOUT: &str = "Play the Wayfire Engine game of this folder. `play` runs script lines in a world that \
    stays live between calls; after editing the code, `build` compiles and plays the same lines again.";

fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("mcp") => {}
        Some("new") => std::process::exit(start(args.next(), args.next())),
        Some("test") => std::process::exit(test(&args.collect::<Vec<_>>())),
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

/// `wayfire test`: every script of the game in this folder, one after another.
fn test(build: &[String]) -> i32 {
    let mut scripts: Vec<_> = std::fs::read_dir("scripts")
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "txt"))
        .collect();
    scripts.sort();
    scripts.extend(Some("test.txt".into()).filter(|p: &std::path::PathBuf| p.is_file()));
    if scripts.is_empty() {
        eprintln!("no test.txt and no scripts/*.txt here");
        return 2;
    }
    let cargo = |first: &str| {
        let mut cargo = std::process::Command::new("cargo");
        cargo.args([first, "--release", "-q"]).args(build);
        cargo
    };
    // once, so that what does not build is told once
    if !cargo("build").status().is_ok_and(|s| s.success()) {
        return 2;
    }
    let mut failed = 0;
    for script in &scripts {
        let ran = cargo("run").arg("--").arg("--run").arg(script).output();
        let passed = ran.as_ref().is_ok_and(|o| o.status.success());
        println!("{} {}", if passed { "ok  " } else { "FAIL" }, script.display());
        if !passed {
            failed += 1;
            let said = ran.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
            for line in said.lines().filter(|l| l.starts_with("fail") || l.starts_with("new warning")).take(8) {
                println!("       {line}");
            }
        }
    }
    println!("{} of {} scripts passed", scripts.len() - failed, scripts.len());
    i32::from(failed > 0)
}

fn usage() -> ! {
    eprintln!("usage: wayfire new <folder>\n       wayfire test [cargo build arguments]\n       wayfire mcp [cargo build arguments, such as --example NAME]");
    std::process::exit(2);
}

/// `wayfire new`: make the game and say what to do with it.
fn start(folder: Option<String>, more: Option<String>) -> i32 {
    let (Some(folder), None) = (folder, more) else { usage() };
    match new::new_game(folder.as_ref(), new::engine_here().as_deref()) {
        Ok(game) => {
            println!(
                "made {}\n\n  cd {folder}\n  cargo run --release -- --run test.txt   # its test, with no window\n  \
                 cargo run --release                     # play it\n  claude                                  \
                 # or ask a coding agent for your game\n\nThe first build compiles the engine and takes a few \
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
        tool("status", "Whether a world is live, where it is, and facts about the game's program.", json!({}), &[]),
        tool("stop", "Stop the game and free its memory; the lines played are kept.", json!({}), &[]),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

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
