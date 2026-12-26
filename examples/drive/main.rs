//! A drive over rough country: E gets in and out, W A S D drive, Space is the handbrake, H the
//! horn and L the lights. A pad does the same with its north button, left stick, triggers, south
//! button, left stick pressed and d-pad right.
//!
//! `cargo run --release --example drive -- --run examples/drive/drive.txt` drives it by script.

use std::path::PathBuf;

use wayfire_engine::math::{Vec2, Vec3};
use wayfire_engine::{Car, Road, Terrain, World, run};

const CELLS: usize = 256;
const CELL: f32 = 2.0;

/// Flat by the start, then bumps, then hills, with a pond off to one side.
fn height(x: f32, z: f32) -> f32 {
    let off = ((x * x + z * z).sqrt() - 14.0).max(0.0);
    let rough = (off / 30.0).min(1.0);
    let hills = (x * 0.031).sin() * (z * 0.027).cos() * 6.0 + (x * 0.011 + 1.0).sin() * (z * 0.013).sin() * 9.0;
    let bumps = (x * 0.47).sin() * (z * 0.39).sin() * 0.16 + (x * 0.19 + z * 0.23).sin() * 0.25;
    let pond = 7.0 * (1.0 - (Vec2::new(x + 45.0, z - 30.0).length() / 22.0)).max(0.0);
    3.2 + rough * (hills.max(-1.6) + bumps) - pond
}

fn build() -> World {
    let mut world = World::new();
    let mut terrain = Terrain::from_fn(CELLS, CELL, height);
    // a gravel road north into the hills, and a dirt track west over the pond
    let line = |points: &[[f32; 2]]| points.iter().map(|&[x, z]| Vec2::new(x, z)).collect::<Vec<_>>();
    terrain.lay_road(&Road::gravel(line(&[[0.0, -12.0], [0.0, 50.0], [18.0, 85.0], [60.0, 110.0], [120.0, 115.0]])), 0.0);
    terrain.lay_road(&Road::dirt(line(&[[0.0, 8.0], [-12.0, 22.0], [-24.0, 30.0], [-68.0, 30.0], [-90.0, 42.0]])), 0.0);
    world.set_terrain(terrain);
    world.add_water(0.0, CELLS as f32 * CELL * 0.5);
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/valley");
    let ground = |kind: &str| ["moss", "rock", "sand", "snow"].map(|n| here.join(format!("textures/{n}_{kind}.jpg")));
    world.textures = Some(ground("color"));
    world.normals = Some(ground("normal"));
    world.sky = Some(here.join("assets/sky.hdr"));
    world.hour = Some(15.0);

    let floor = |x: f32, z: f32| Vec3::new(x, height(x, z), z);
    world.add_player(floor(1.9, -0.3), 0.0);
    world.add_car("car", Car::default(), floor(0.0, 0.0), 0.0);
    // things to knock about
    for i in 0..5 {
        let at = floor(8.0 + i as f32 * 0.9, 16.0) + Vec3::Y * 0.48;
        world.add_box(&format!("crate{i}"), at, Vec3::splat(0.4), [0.3, 0.16, 0.06], true);
    }

    world.on_step(|world| {
        // a script's `tell boot crate0` puts that crate in the back, and `tell door back` opens one
        if let Some(thing) = world.told("boot") {
            world.load_boot("car", &thing);
        }
        if let Some(door) = world.told("door") {
            world.open_door("car", &door, true);
        }
        if world.told("shut").is_some() {
            ["fl", "fr", "rl", "rr", "back"].iter().for_each(|d| {
                world.open_door("car", d, false);
            });
        }
        let Some(name) = world.riding("player").map(String::from) else {
            if world.car_near("player").is_some() {
                world.draw_text("E: get in", Vec2::new(24.0, 24.0), 26.0, [1.0; 4]);
            }
            return;
        };
        let Some(car) = world.car(&name) else { return };
        let gear = if car.gear < 0 { "R".to_string() } else { car.gear.to_string() };
        let said = format!("{:.0} km/h   gear {gear}   {:.0} rpm", car.speed.abs() * 3.6, car.rpm);
        world.draw_round_rect(Vec2::new(20.0, 20.0), Vec2::new(360.0, 48.0), 12.0, [0.0, 0.0, 0.0, 0.55]);
        world.draw_text(&said, Vec2::new(36.0, 30.0), 26.0, [1.0; 4]);
    });
    world
}

fn main() {
    run(build());
}
