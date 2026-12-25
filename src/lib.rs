//! Wayfire Engine: a small 3D engine whose runs can be scripted and checked without watching.
//! A game builds a `World` and calls `run`.

use std::path::PathBuf;

mod assets;
mod day;
mod front;
mod garment;
mod hud;
mod live;
mod render;
mod script;
mod skin;
mod sound;
mod watch;
mod water;
mod ways;
mod weather;
mod window;
mod world;

pub use assets::{load_model, simplified};
pub use front::{Front, logo, use_terminal};
pub use rapier3d::glamx as math;
pub use rapier3d::prelude::{ColliderBuilder, Pose, SharedShape};
pub use render::{Renderer, Stats};
pub use script::run_script;
pub use skin::{Bone, Skin};
pub use water::Splash;
pub use ways::Ways;
pub use weather::{Weather, Worn};
pub use world::{Batch, Camera, Controls, DT, Grass, Hit, Input, Lamp, Look, Mesh, Motion, Steer, Terrain, Vertex, World};

/// The folder a game keeps a player's things in, by the game's name: under `APPDATA` on Windows.
/// Under `--run` and `--live` it is an empty one made for that run, so that a script never reads or
/// changes what a person has saved.
pub fn data_dir(name: &str) -> PathBuf {
    let var = |v| std::env::var_os(v).map(PathBuf::from);
    var("APPDATA")
        .or_else(|| var("XDG_DATA_HOME"))
        .or_else(|| var("HOME").map(|home| home.join(".local/share")))
        .unwrap_or_else(|| ".".into())
        .join(name)
}

/// Before the world of a script is made, point all that leads to the player's folders at an empty
/// one, also for a game that finds its own way there by these names.
fn sandbox() -> PathBuf {
    let home = std::env::temp_dir().join(format!("wayfire-run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    // not LOCALAPPDATA, where the graphics driver keeps the shaders it has compiled
    for name in ["APPDATA", "HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME"] {
        // SAFETY: the game has only just called `run`, and no other thread reads the environment
        unsafe { std::env::set_var(name, &home) };
    }
    home
}

/// `--run FILE` plays a script with no window, `--live` plays script lines as they are sent (see
/// `cli/`), and `--smoke FRAMES` runs the splash and that many frames of the window's loop with no
/// window; with no arguments the game opens a window. What follows a `--` is the game's to read.
pub fn run(world: World) {
    run_with(Front::default(), move || world);
}

/// `run` for a game that takes a while to make its world: the window opens with `front`'s
/// title, icon and splash, and `build` makes the world behind the splash.
pub fn run_with(front: Front, build: impl FnOnce() -> World + 'static) {
    use_terminal();
    let args = ours(std::env::args().skip(1));
    match args.as_slice() {
        [] => window::open(front, Box::new(build)),
        [flag, path] if flag == "--run" => {
            let home = sandbox();
            let code = match std::fs::read_to_string(path) {
                Ok(text) => run_script(build(), &text),
                Err(e) => {
                    eprintln!("cannot read {path}: {e}");
                    2
                }
            };
            let _ = std::fs::remove_dir_all(home);
            std::process::exit(code);
        }
        [flag] if flag == "--live" => {
            let home = sandbox();
            let code = live::run(&front, build());
            let _ = std::fs::remove_dir_all(home);
            std::process::exit(code);
        }
        [flag, frames] if flag == "--smoke" && frames.parse::<u32>().is_ok_and(|n| n > 0) => {
            let home = sandbox();
            let code = window::smoke(front, Box::new(build), frames.parse().expect("just parsed"));
            let _ = std::fs::remove_dir_all(home);
            std::process::exit(code);
        }
        _ => {
            eprintln!("usage: [--run SCRIPT | --live | --smoke FRAMES] [-- the game's own flags]");
            std::process::exit(2);
        }
    }
}

/// The engine's own arguments: those before a `--`.
fn ours(args: impl Iterator<Item = String>) -> Vec<String> {
    args.take_while(|a| a != "--").collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_follows_two_dashes_is_the_games() {
        let args = ["--run", "walk.txt", "--", "--level", "3"].map(String::from);
        assert_eq!(super::ours(args.into_iter()), ["--run", "walk.txt"]);
    }
}
