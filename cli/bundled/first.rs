//! A first game: find the three gems. Walk with W A S D or the left stick, run with Shift, jump
//! with Space. `wayfire new` starts a game with this file in it.

// no console window opens with the game
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

use wayfire_engine::math::{Mat4, Quat, Vec2, Vec3};
use wayfire_engine::{DT, Mesh, Terrain, World, run};

/// Where the gems lie, x and z. The player starts at 0, 0, looking along +Z.
const GEMS: [[f32; 2]; 3] = [[0.0, 6.0], [0.0, 10.0], [5.0, 12.0]];

fn build() -> World {
    let mut world = World::new();
    // 128 m of rolling ground
    world.set_terrain(Terrain::from_fn(64, 2.0, |x, z| (x * 0.08).sin() * (z * 0.06).cos() * 1.2));
    let ground = |world: &World, x: f32, z: f32| world.height_at(x, z).unwrap_or(0.0);

    // a gem is drawn but not solid: it is walked into to be picked up
    let gem = world.add_mesh(Mesh::cuboid(Vec3::splat(0.18), [0.02, 0.5, 0.8]));
    let mut left: Vec<(String, Vec3)> = Vec::new();
    for (i, [x, z]) in GEMS.into_iter().enumerate() {
        let (name, at) = (format!("gem{i}"), Vec3::new(x, ground(&world, x, z) + 0.7, z));
        world.add_static(&name, gem, Mat4::from_translation(at), None);
        left.push((name, at));
    }

    // things to push, and a wall to walk round
    for (i, x) in [-2.0, -3.0].into_iter().enumerate() {
        let at = Vec3::new(x, ground(&world, x, 4.0) + 0.42, 4.0);
        world.add_box(&format!("crate{i}"), at, Vec3::splat(0.4), [0.3, 0.16, 0.06], true);
    }
    let at = Vec3::new(3.0, ground(&world, 3.0, 8.0) + 0.6, 8.0);
    world.add_box("wall", at, Vec3::new(0.3, 0.8, 1.5), [0.22, 0.2, 0.18], false);

    world.add_player(Vec3::new(0.0, ground(&world, 0.0, 0.0), 0.0), 0.0);

    // the game itself: run after every frame of 1/60 s
    let mut turned = 0.0;
    world.on_step(move |world| {
        turned += DT * 2.0;
        let feet = world.player_motion().map(|m| m.feet);
        left.retain(|(name, at)| {
            world.place_thing(name, Mat4::from_rotation_translation(Quat::from_rotation_y(turned), *at));
            let near = feet.is_some_and(|f| Vec2::new(f.x - at.x, f.z - at.z).length() < 0.9);
            if near {
                world.remove_thing(name);
            }
            !near
        });

        // what a script reads with `print` and `expect gems 3`
        let found = GEMS.len() - left.len();
        world.report("gems", found as f32);

        // drawn anew each frame, on a screen 720 units high
        world.draw_round_rect(Vec2::new(20.0, 20.0), Vec2::new(220.0, 48.0), 12.0, [0.0, 0.0, 0.0, 0.55]);
        world.draw_text(&format!("Gems {found} of {}", GEMS.len()), Vec2::new(36.0, 30.0), 26.0, [1.0; 4]);
        if left.is_empty() {
            let said = "You found them all!";
            let at = (world.screen() - world.text_size(said, 48.0)) * 0.5;
            world.draw_text(said, at, 48.0, [1.0, 0.85, 0.4, 1.0]);
        }
    });
    world
}

fn main() {
    run(build());
}
