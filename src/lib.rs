//! Wayfire Engine: a small 3D engine whose runs can be scripted and checked without watching.
//! A game builds a `World` and calls `run`.

mod assets;
mod day;
mod front;
mod hud;
mod render;
mod script;
mod skin;
mod sound;
mod watch;
mod ways;
mod window;
mod world;

pub use assets::{load_model, simplified};
pub use front::{Front, logo, use_terminal};
pub use rapier3d::glamx as math;
pub use rapier3d::prelude::{ColliderBuilder, Pose, SharedShape};
pub use render::{Renderer, Stats};
pub use script::run_script;
pub use skin::{Bone, Skin};
pub use ways::Ways;
pub use world::{Batch, Camera, Controls, DT, Grass, Hit, Input, Lamp, Look, Mesh, Motion, Steer, Terrain, Vertex, World};

/// `--run FILE` plays a script with no window; with no arguments the game opens a window.
pub fn run(world: World) {
    run_with(Front::default(), move || world);
}

/// `run` for a game that takes a while to make its world: the window opens with `front`'s
/// title, icon and splash, and `build` makes the world behind the splash.
pub fn run_with(front: Front, build: impl FnOnce() -> World + 'static) {
    use_terminal();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => window::open(front, Box::new(build)),
        [flag, path] if flag == "--run" => {
            let code = match std::fs::read_to_string(path) {
                Ok(text) => run_script(build(), &text),
                Err(e) => {
                    eprintln!("cannot read {path}: {e}");
                    2
                }
            };
            std::process::exit(code);
        }
        _ => {
            eprintln!("usage: [--run SCRIPT]");
            std::process::exit(2);
        }
    }
}
