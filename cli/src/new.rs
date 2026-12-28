//! `wayfire new <folder>`: a small game that runs, its first test, and what a coding agent needs to
//! work on it: the MCP server, the engine's skills and notes.

use std::path::{Component, Path, PathBuf};

const GAME: &str = include_str!("../bundled/first.rs");
const TEST: &str = include_str!("../bundled/test.txt");
const NOTES: &str = include_str!("new/CLAUDE.md");
/// The skills that are about making a game; `measure` is about the engine.
const SKILLS: [(&str, &str); 4] = [
    ("playtest", include_str!("../bundled/playtest.md")),
    ("build-a-game", include_str!("../bundled/build-a-game.md")),
    ("fix-a-report", include_str!("../bundled/fix-a-report.md")),
    ("make-a-model", include_str!("../bundled/make-a-model.md")),
];
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// Where the engine's source is, if this program was built from a folder of it that is there to be
/// used: not one `cargo install` fetched, which cargo may sweep away.
pub fn engine_here() -> Option<PathBuf> {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).parent()?;
    let fetched = engine.components().any(|c| c.as_os_str() == "checkouts");
    (!fetched && engine.join("src/lib.rs").is_file()).then(|| engine.to_path_buf())
}

/// A folder's name as a package's: lower case letters, digits, `-` and `_`, a letter first.
fn package(folder: &Path) -> Result<String, String> {
    let name = folder.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_lowercase().replace(' ', "-");
    let fits = name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    // the engine's own programs are built into the same folder
    if !fits || ["wayfire", "wayfire-engine", "test"].contains(&name.as_str()) {
        return Err(format!("\"{name}\" cannot name a game: letters, digits, - and _, a letter first, and not wayfire"));
    }
    Ok(name)
}

/// The way from one folder to another, both absolute; `to` itself if there is none, as across drives.
fn way(from: &Path, to: &Path) -> String {
    let (a, b): (Vec<Component>, Vec<Component>) = (from.components().collect(), to.components().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    // nothing in common but the drive, or not even that
    let path = if same < 2 {
        to.to_path_buf()
    } else {
        a[same..].iter().map(|_| Component::ParentDir).chain(b[same..].iter().copied()).collect()
    };
    path.to_string_lossy().replace('\\', "/")
}

/// `skill` with a word on where the engine is, after the lines that name it.
fn here(skill: &str, engine: &str) -> String {
    let word = format!(
        "> This game is not in the engine's folder. Paths below such as `src/world.rs` and `examples/valley` are\n\
         > the engine's, at `{engine}`. The game is `src/main.rs`, run without `--example`:\n\
         > `cargo run --release -- --run test.txt`.\n\n"
    );
    let skill = skill.replace("\r\n", "\n");
    match skill.match_indices("---\n").nth(1) {
        Some((at, mark)) => {
            let (front, rest) = skill.split_at(at + mark.len());
            format!("{front}\n{word}{}", rest.trim_start())
        }
        None => word + &skill,
    }
}

/// Every file of the new game, by its path in the folder. With the Claude Code plugin, which brings the
/// server and the skills, `plugin` leaves those two out, or each would be there twice.
fn files(folder: &Path, name: &str, engine: Option<&Path>, plugin: bool) -> Vec<(String, String)> {
    let near = engine.map(|e| way(folder, e));
    let engine_said = near.clone().unwrap_or_else(|| REPOSITORY.into());
    let from = match &near {
        Some(path) => format!("path = {}", toml_string(path)),
        // the release this `wayfire` is of, so a later change to the engine cannot break a game by itself
        None => format!("git = {}, tag = \"v{}\"", toml_string(REPOSITORY), env!("CARGO_PKG_VERSION")),
    };
    let mut notes = NOTES.replace("\r\n", "\n").replace("{name}", name).replace("{engine}", &engine_said);
    let mut agents = "Read `CLAUDE.md`, and the skills in `.claude/skills/`.\n";
    if plugin {
        notes = notes
            .replace("(`.mcp.json`)", "(the plugin's)")
            .replace("See the `playtest` skill.", "See the `wayfire:playtest` skill.")
            .replace(
                "Skills: `build-a-game`, `playtest`, `make-a-model`, `fix-a-report`.",
                "Skills, from the plugin: `wayfire:build-a-game`, `wayfire:playtest`, `wayfire:make-a-model`, `wayfire:fix-a-report`. Paths in\n\
                 them such as `src/world.rs` and `examples/valley` are the engine's; the game is run without `--example`.",
            );
        agents = "Read `CLAUDE.md`.\n";
    }
    let mut files = vec![
        (
            "Cargo.toml".into(),
            format!(
                "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\npublish = false\n\n\
                 [dependencies]\nwayfire-engine = {{ {from} }}\n\n[profile.release]\ndebug = false\n\n\
                 # a game of its own, also when its folder is inside another project\n[workspace]\n"
            ),
        ),
        ("src/main.rs".into(), GAME.into()),
        ("test.txt".into(), TEST.into()),
        ("CLAUDE.md".into(), notes),
        ("AGENTS.md".into(), agents.into()),
        (".gitignore".into(), "/target\n/reports\n/*.png\n".into()),
    ];
    let server = match &near {
        Some(path) => serde_json::json!({"command": "cargo",
            "args": ["run", "--release", "-q", "--manifest-path", format!("{path}/cli/Cargo.toml"), "--", "mcp"]}),
        // installed with `cargo install`, the program is on the path
        None => serde_json::json!({"command": "wayfire", "args": ["mcp"]}),
    };
    let server = serde_json::json!({"mcpServers": {"wayfire": server}});
    if !plugin {
        files.push((".mcp.json".into(), format!("{server:#}\n")));
        for (skill, text) in SKILLS {
            files.push((format!(".claude/skills/{skill}/SKILL.md"), here(text, &engine_said)));
        }
    }
    if let Some(path) = &near {
        // one build folder with the engine: what it has compiled is not compiled again
        let target = toml_string(&format!("{path}/target"));
        files.push((".cargo/config.toml".into(), format!("[build]\ntarget-dir = {target}\n")));
    }
    files
}

fn toml_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Make the game. The folder may hold other things, but nothing the game would be written over.
pub fn new_game(folder: &Path, engine: Option<&Path>, plugin: bool) -> Result<PathBuf, String> {
    let said = |e: std::io::Error| format!("{}: {e}", folder.display());
    let folder = std::path::absolute(folder).map_err(said)?;
    // `..` taken out by hand: the way to the engine is worked out from the names
    let folder = folder.components().fold(PathBuf::new(), |mut so_far, part| {
        match part {
            Component::ParentDir => {
                so_far.pop();
            }
            part => so_far.push(part),
        }
        so_far
    });
    let name = package(&folder)?;
    let files = files(&folder, &name, engine, plugin);
    let lock = engine.map(|e| e.join("Cargo.lock"));
    let written = files.iter().map(|(path, _)| path.as_str()).chain(lock.is_some().then_some("Cargo.lock"));
    let there: Vec<&str> = written.filter(|path| folder.join(path).symlink_metadata().is_ok()).collect();
    if !there.is_empty() {
        return Err(format!("{} has {} already, which would be written over", folder.display(), there.join(", ")));
    }
    for (path, text) in files {
        let file = folder.join(path);
        std::fs::create_dir_all(file.parent().expect("in the folder")).map_err(said)?;
        std::fs::write(&file, text).map_err(said)?;
    }
    // the engine's lock file, so that the game builds with what the engine was built with, and offline
    if let Some(lock) = lock {
        let _ = std::fs::copy(lock, folder.join("Cargo.lock"));
    }
    Ok(folder)
}

#[cfg(test)]
mod tests {
    /// The published package holds copies of files from the engine's folder; they stay the same.
    #[test]
    fn the_bundled_copies_are_the_originals() {
        let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for (copy, original) in [
            ("bundled/first.rs", "examples/first/main.rs"),
            ("bundled/test.txt", "examples/first/test.txt"),
            ("bundled/playtest.md", ".claude/skills/playtest/SKILL.md"),
            ("bundled/build-a-game.md", ".claude/skills/build-a-game/SKILL.md"),
            ("bundled/fix-a-report.md", ".claude/skills/fix-a-report/SKILL.md"),
            ("bundled/make-a-model.md", ".claude/skills/make-a-model/SKILL.md"),
            ("credit.res", "credit/credit.res"),
            ("LICENSE", "LICENSE"),
            ("NOTICE", "NOTICE"),
        ] {
            // outside the engine's folder there is nothing to compare with
            let Ok(from) = std::fs::read(here.join("..").join(original)) else { continue };
            let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
            let copied = std::fs::read(here.join(copy)).expect(copy);
            assert_eq!(text(copied), text(from), "copy {original} to cli/{copy}");
        }
    }

    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wayfire-new-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_new_game_has_what_an_agent_needs_and_finds_the_engine() {
        let dir = temp("parts");
        let game = new_game(&dir.join("My Game"), engine_here().as_deref(), false).expect("made");
        let read = |file: &str| std::fs::read_to_string(game.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert!(read("Cargo.toml").contains("name = \"my-game\""));
        let server: serde_json::Value = serde_json::from_str(&read(".mcp.json")).expect("json");
        let args = server["mcpServers"]["wayfire"]["args"].as_array().expect("args");
        let manifest = args.iter().filter_map(|a| a.as_str()).find(|a| a.ends_with("cli/Cargo.toml")).expect("manifest");
        assert!(game.join(manifest).is_file(), "{manifest} from {}", game.display());
        let skill = read(".claude/skills/playtest/SKILL.md");
        assert!(skill.starts_with("---\nname: playtest") && skill.contains("not in the engine's folder"));
        for file in ["src/main.rs", "test.txt", "CLAUDE.md", "AGENTS.md", ".gitignore", "Cargo.lock"] {
            assert!(!read(file).is_empty(), "{file}");
        }
        assert!(!read("CLAUDE.md").contains('{'), "all filled in");
        // and never over what is there
        assert!(new_game(&game, None, false).unwrap_err().contains("src/main.rs"));
        std::fs::remove_dir_all(dir).expect("removed");
    }

    #[test]
    fn what_else_is_in_the_folder_stays_and_only_what_would_be_written_over_refuses() {
        let dir = temp("held").join("held");
        let put = |file: &str| {
            std::fs::create_dir_all(dir.join(file).parent().expect("in it")).expect("folder");
            std::fs::write(dir.join(file), "mine").expect("written");
        };
        for file in [".git/HEAD", ".claude/settings.local.json", "notes.md"] {
            put(file);
        }
        new_game(&dir, None, false).expect("made beside them");
        assert_eq!(std::fs::read_to_string(dir.join("notes.md")).expect("kept"), "mine");
        std::fs::remove_dir_all(&dir).expect("removed");
        put("test.txt");
        assert!(new_game(&dir, None, false).unwrap_err().contains("test.txt"));
        assert!(!dir.join("Cargo.toml").exists(), "nothing is written when it refuses");
        std::fs::remove_dir_all(dir.parent().expect("temp")).expect("removed");
    }

    #[test]
    fn with_the_plugin_there_is_no_second_server_or_skills() {
        let dir = temp("plugin");
        let game = new_game(&dir.join("herd"), None, true).expect("made");
        assert!(!game.join(".mcp.json").exists() && !game.join(".claude").exists());
        let notes = std::fs::read_to_string(game.join("CLAUDE.md")).expect("written");
        assert!(notes.contains("wayfire:playtest") && notes.contains("wayfire:make-a-model") && !notes.contains(".mcp.json"), "{notes}");
        std::fs::remove_dir_all(dir).expect("removed");
    }

    #[test]
    fn with_no_folder_of_the_engine_it_is_fetched() {
        let dir = temp("fetched");
        let game = new_game(&dir.join("herd"), None, false).expect("made");
        let manifest = std::fs::read_to_string(game.join("Cargo.toml")).expect("written");
        assert!(manifest.contains("git = \"https://github.com/"), "{manifest}");
        assert!(!game.join(".cargo").exists() && !game.join("Cargo.lock").exists());
        std::fs::remove_dir_all(dir).expect("removed");
    }

    #[test]
    fn names_that_cannot_be_are_refused_and_ways_are_short() {
        for bad in ["9lives", "wayfire", "a.b", ""] {
            assert!(package(Path::new(bad)).is_err(), "{bad}");
        }
        assert_eq!(way(Path::new("/a/b/game"), Path::new("/a/b/engine")), "../engine");
        assert_eq!(way(Path::new("/x/game"), Path::new("/y/engine")), "/y/engine");
    }

    /// The whole way: made, built, and its own test passed.
    #[test]
    #[ignore = "builds a game: cargo test --release -- --ignored"]
    fn the_new_game_builds_and_passes_its_test() {
        let dir = temp("built");
        let engine = engine_here().expect("the tests are run in the engine's folder");
        let game = new_game(&dir.join("first"), Some(&engine), false).expect("made");
        let ran = std::process::Command::new("cargo")
            .args(["test", "--release", "--offline", "--quiet"])
            .current_dir(&game)
            .status()
            .expect("cargo");
        assert!(ran.success(), "{}", game.display());
        std::fs::remove_dir_all(dir).expect("removed");
    }
}
