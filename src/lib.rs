//! Wayfire Engine: a small 3D engine whose runs can be scripted and checked without watching.
//! A game builds a `World` and calls `run`.

use std::path::{Path, PathBuf};

mod again;
mod alight;
mod shore;
pub use shore::Shore;
mod cover;
pub use cover::Cover;
mod android;
mod assets;
mod bench;
mod body;
mod cost;
mod crowd;
mod fine;
mod fittings;
mod flight;
mod fog;
mod day;
mod complexion;
mod dyed;
pub mod facade;
mod footing;
mod front;
mod garment;
mod hair;
mod handover;
mod hand_pose;
mod hands;
mod grade;
mod hud;
mod lay;
mod on_skin;
mod own;
mod pack;
pub mod pavement;
mod pieces;
mod life;
mod live;
mod loading;
mod nearest;
pub use loading::{breathe, loading};
pub use nearest::Nearest;
mod loose;
mod quality;
mod refine;
mod relief;
mod render;
mod report;
mod roam;
mod scenery;
mod script;
mod sculpt;
mod shape;
mod shortcuts;
mod skin;
mod skins;
mod slit;
mod soak;
mod soft;
mod sound;
mod spin;
mod spray;
mod strands;
mod fire;
mod struggle;
mod tail;
mod touch;
mod treads;
mod under;
mod volley;
mod solids;
mod watch;
mod water;
mod ways;
mod weather;
mod widgets;
mod wind;
pub use wind::Sways;
mod window;
mod world;
mod wrists;

#[cfg(target_os = "android")]
pub use android::{AndroidApp, run_android, run_android_with};
pub use alight::{Alighting, OUT_OF_SEAT, WayOut};
pub use assets::{Part, limit_textures, load_model, load_parts, simplified, simplified_smooth};
pub use flight::Flier;
pub use footing::Footing;
pub use front::{Front, Loading, icon_from, logo, use_terminal};
pub use hand_pose::HandPose;
pub use on_skin::Flank;
/// A picture, as `World::add_material` takes it and `World::repainted` paints it.
pub use image::RgbaImage;
pub use rapier3d::glamx as math;
pub use rapier3d::prelude::{ColliderBuilder, Pose, SharedShape};
pub use grade::Grade;
pub use quality::{Quality, Shadows};
pub use relief::Relief;
pub use render::{Renderer, Stats};
pub use roam::{Flight, Gait, Humour, Pace, Patience, Wander};
pub use scenery::Solid;
pub use script::run_script;
pub use sculpt::{Clay, Pulls};
pub use spray::Spray;
pub use fire::Fire;
pub use skin::blend::{Fade, Mask, Play, Stance};
pub use skin::{Bone, Clip, Skin};
pub use life::{Life, Rig};
pub use skins::Sunk;
pub use slit::Slit;
pub use wrists::Wrist;
pub use sound::{Audio, Bed, Cues, Footsteps, Group, Music, Outside, Underfoot, Voices, Volumes, When};
pub use handover::{Handover, Steady};
pub use fittings::{Fitting, SEAT_HIGH, SEAT_WIDE, bowed, glass_wall, lettering_width, rounded_rect, seat_row};
pub use lay::{Felt, Given, Tremble};
pub use struggle::{Struggle, Throes};
pub use touch::{Limb, Tops, reach_round, rest_on};
pub use treads::{Build, Tread, Treads};
pub use water::Splash;
pub use widgets::CardLook;
pub use world::shot::{Matter, Struck};
pub use volley::{Loose, Round, Volley};
pub use ways::Ways;
pub use weather::{Weather, Worn};
pub use world::convoy::{Convoy, Going, Underway, Vehicle};
pub use world::pursuit::{Seeker, Turn, Wanted};
pub use world::throng::{Cycle, Errand, Met, Passer, Pastime, Throng, Told};
pub use world::{
    Meant, Posed,
    Astride, Batch, BentLeg, Berth, Bike, Bird, Birds, Boat, BoatBlow, BoatSeat, BoatState, Cable, Camera, Car, CarCrash, CarHit, CarState, Climb, ClimbLeg, Controls, DT, Deed, Did, Doorway, Drive, Fit, Flesh, Graphics, Grass, Grip, GroundNear, Habit, Helm, Hit, Hold, Input, Lamp, Leg, Light, Look, Manner, MapView, Mesh, Motion, Mover, Oar, Over, Passing, Place, Post, Power, Road, Rungs, Seat, Sent, Spot, Steer, Stride, Surface,
    Swim, Terrain, Thrown, Tumble, Vault, Vertex, World, unlocked,
};

/// A colour as a screen has it (a Godot `Color`, a web colour) as the light it stands for: what a mesh's
/// colours, a tint and a [`Light`] are given in. The game's text and rectangles take a screen's as it is.
pub fn linear(screen: [f32; 3]) -> [f32; 3] {
    screen.map(hud::linear)
}

/// The folder a game keeps a player's things in, by the game's name: under `APPDATA` on Windows.
/// Under `--run` and `--live` it is an empty one made for that run, so that a script never reads or
/// changes what a person has saved.
pub fn data_dir(name: &str) -> PathBuf {
    let var = |v| std::env::var_os(v).map(PathBuf::from);
    let folder = var("APPDATA")
        .or_else(|| var("XDG_DATA_HOME"))
        .or_else(|| var("HOME").map(|home| home.join(".local/share")))
        .unwrap_or_else(|| ".".into())
        .join(name);
    report::remember(name, &folder);
    folder
}

/// Before the world of a script is made, point all that leads to the player's folders at an empty
/// one, also for a game that finds its own way there by these names. What is in `data` is put there
/// first.
fn sandbox(data: Option<&Path>) -> PathBuf {
    let home = std::env::temp_dir().join(format!("wayfire-run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    if let Some(data) = data
        && let Err(e) = report::copy(data, &home)
    {
        eprintln!("cannot copy {}: {e}", data.display());
        std::process::exit(2);
    }
    // not LOCALAPPDATA, where the graphics driver keeps the shaders it has compiled
    for name in ["APPDATA", "HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME"] {
        // SAFETY: the game has only just called `run`, and no other thread reads the environment
        unsafe { std::env::set_var(name, &home) };
    }
    home
}

/// `--run FILE` plays a script with no window (with `--no-pictures` its `look` and `shot` lines are
/// skipped, so no graphics card is used), `--live` plays script lines as they are sent (see
/// `cli/`), and `--smoke FRAMES` runs the splash and that many frames of the window's loop with no
/// window; with no arguments the game opens a window. `--data FOLDER` before the first two has the game
/// find in its own folder what is there, as in the `data` of a bug report. What follows a `--` is the game's to read.
/// `--bench` times the game while its world moves and writes a table (see `bench.rs`). `--shape` reads a
/// model written as text, checks it and draws it, with nothing of the game (see `shape.rs`).
pub fn run(world: World) {
    run_with(Front::default(), move || world);
}

/// `run` for a game that takes a while to make its world: the window opens with `front`'s
/// title, icon and splash, and `build` makes the world behind the splash.
pub fn run_with(front: Front, build: impl FnOnce() -> World + 'static) {
    use_terminal();
    script::begun();
    // where pictures are kept, before a script's run has its folders pointed elsewhere
    pack::folder();
    let args = ours(std::env::args().skip(1));
    let (data, args) = match args.as_slice() {
        [flag, folder, rest @ ..] if flag == "--data" => (Some(Path::new(folder)), rest),
        all => (None, all),
    };
    match args {
        [] if data.is_none() => window::open(front, Box::new(build)),
        [flag, path, rest @ ..]
            if flag == "--run" && rest.iter().all(|a| ["--accept", "--accept-new", "--no-pictures"].contains(&a.as_str())) =>
        {
            let home = sandbox(data);
            let has = |flag: &str| rest.iter().any(|a| a == flag);
            let accept = match () {
                _ if has("--accept-new") => script::Accept::New,
                _ if has("--accept") => script::Accept::Less,
                _ => script::Accept::No,
            };
            let pictures = !has("--no-pictures");
            world::UNDRAWN.set(!pictures);
            let code = script::run_file(build(), Path::new(path), accept, pictures);
            let _ = std::fs::remove_dir_all(home);
            std::process::exit(code);
        }
        [flag] if flag == "--live" => {
            let home = sandbox(data);
            let code = live::run(&front, build());
            let _ = std::fs::remove_dir_all(home);
            std::process::exit(code);
        }
        [flag, frames] if flag == "--smoke" && frames.parse::<u32>().is_ok_and(|n| n > 0) => {
            let home = sandbox(data);
            let code = window::smoke(front, Box::new(build), frames.parse().expect("just parsed"));
            let _ = std::fs::remove_dir_all(home);
            std::process::exit(code);
        }
        [flag, rest @ ..] if flag == "--shape" => std::process::exit(shape::tool::run(rest)),
        [flag, rest @ ..] if flag == "--bench" => std::process::exit(bench::run(rest, data, build)),
        _ => {
            eprintln!("usage: [[--data FOLDER] --run SCRIPT [--accept | --accept-new] [--no-pictures] | [--data FOLDER] --live | [--data FOLDER] --bench [SCRIPT] | --smoke FRAMES | --shape FILE.shape [--picture OUT.png] [--glb OUT.glb] [--open 0..1]] [-- the game's own flags]");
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
