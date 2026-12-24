//! What the valley sounds like: steps by what is underfoot, landings, knocks, wind, birds and the
//! river. The clips are Farpost's.

use std::path::{Path, PathBuf};

use wayfire_engine::math::Vec3;
use wayfire_engine::{DT, World};

use super::Valley;

/// Each sound, its clip in assets/sounds and how many takes there are: `x.wav`, `x_2.wav` ...
const CLIPS: [(&str, &str, usize); 9] = [
    ("step_grass", "step_grass", 4),
    ("step_sand", "step_dirt", 4),
    ("step_rock", "step_rock", 4),
    ("step_wood", "step_wood", 3),
    ("land", "land", 2),
    ("knock", "punch_wood", 3),
    ("wind", "wind", 1),
    ("birds", "bird", 6),
    // Farpost has no running water; its rain, played quietly, stands in
    ("water", "rain", 1),
];
/// The ground is drawn as sand up to about this height (shader.wgsl); the water is at zero.
const SAND: f32 = 1.2;

fn takes(assets: &Path, clip: &str, count: usize) -> impl Iterator<Item = PathBuf> {
    let file = move |n| if n == 1 { format!("{clip}.wav") } else { format!("{clip}_{n}.wav") };
    (1..=count).map(move |n| assets.join("sounds").join(file(n)))
}

fn underfoot(world: &World, feet: Vec3) -> &'static str {
    match world.name_below(feet + Vec3::Y * 0.3) {
        Some("ground") if feet.y < SAND => "step_sand",
        Some("ground") | None => "step_grass",
        Some("rock") => "step_rock",
        // crates, barrels, the stool, the cabin
        Some(_) => "step_wood",
    }
}

pub fn add(world: &mut World, assets: &Path) {
    for (name, clip, count) in CLIPS {
        world.add_sound(name, takes(assets, clip, count));
    }
    world.set_loop("wind", None, 0.3);
    world.set_loop("birds", None, 0.35);

    // metres walked since the last step, and frames since the feet left the floor
    let (mut walked, mut in_air) = (0.0, 0);
    world.on_step(move |world| {
        for hit in world.hits().to_vec() {
            world.play("knock", hit.at, (hit.speed / 4.0).min(1.0));
        }
        let Some(m) = world.player_motion() else { return };
        // the river from the point of it level with the player, gone by 80 m
        let river = Vec3::new(Valley::river(m.feet.z as f64) as f32, 0.0, m.feet.z);
        let loud = (1.0 - (m.feet.x - river.x).abs() / 80.0).max(0.0);
        world.set_loop("water", Some(river), 0.8 * loud);
        if !m.grounded {
            in_air += 1;
            return;
        }
        // a quarter of a second off the floor is a jump or a drop, not a bump
        if in_air > 15 {
            world.play("land", m.feet, 0.9);
            walked = 0.0;
        }
        in_air = 0;
        walked += m.speed * DT;
        let stride = if m.speed > 3.0 { 1.3 } else { 0.75 };
        if walked >= stride {
            walked -= stride;
            let surface = underfoot(world, m.feet);
            world.play(surface, m.feet, 0.6);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use wayfire_engine::{Terrain, run_script};

    #[test]
    fn low_ground_is_sand_a_box_is_wood_and_the_river_is_near() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/valley/assets");
        // at z = 0 the river runs along x = 0, and this ground is low enough to be drawn as sand
        for (on_a_box, heard) in [(false, "step_sand"), (true, "step_wood")] {
            let mut world = World::new();
            world.set_terrain(Terrain::from_fn(32, 2.0, |_, _| 0.5));
            if on_a_box {
                world.add_box("deck", Vec3::new(0.0, 0.75, 2.0), Vec3::new(2.0, 0.25, 6.0), [1.0; 3], false);
            }
            world.add_player(Vec3::new(0.0, if on_a_box { 1.0 } else { 0.5 }, 0.0), 0.0);
            add(&mut world, &assets);
            let script = format!("wait 30\nforward 120\nexpect heard.{heard} >= 3\nexpect loop.water > 0.3\nlisten");
            assert_eq!(run_script(world, &script), 0, "{heard}");
        }
    }

    #[test]
    fn every_clip_is_there_and_reads() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/valley/assets");
        for file in CLIPS.iter().flat_map(|&(_, clip, count)| takes(&assets, clip, count)) {
            let opened = std::fs::File::open(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
            assert!(rodio::Decoder::try_from(opened).is_ok(), "{} does not read", file.display());
        }
    }
}
