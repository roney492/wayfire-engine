//! What the valley sounds like: steps by what is underfoot, landings, knocks, wind, the river, birds in
//! the trees by day, an owl and crickets by night, and a piano now and then. Where the clips are from is in
//! assets/sounds/SOURCES.md.

use std::path::{Path, PathBuf};

use wayfire_engine::math::Vec3;
use wayfire_engine::{Bed, Cues, DT, Footsteps, Group, Music, Underfoot, Voices, When, World};

use super::Valley;

/// Each sound, its clip in assets/sounds and how many takes there are: `x.wav`, `x_2.wav` ...
const CLIPS: [(&str, &str, usize); 14] = [
    ("step_grass", "step_grass", 4),
    ("step_sand", "step_dirt", 4),
    ("step_rock", "step_rock", 4),
    ("step_wood", "step_wood", 3),
    ("step_snow", "step_snow", 4),
    ("step_water", "step_water", 3),
    ("land", "land", 2),
    ("knock", "punch_wood", 3),
    ("wind", "wind", 1),
    ("bird", "bird", 6),
    ("owl", "owl", 2),
    ("crickets", "crickets", 1),
    ("piano", "piano", 1),
    // there is no recording of running water; rain, played quietly, stands in
    ("river", "rain", 1),
];
/// The ground is drawn as sand up to about this height and as snow from about this one (shader.wgsl);
/// the water is at zero.
const SAND: f32 = 1.2;
const SNOW: f32 = 53.0;

fn takes(assets: &Path, clip: &str, count: usize) -> impl Iterator<Item = PathBuf> {
    let file = move |n| if n == 1 { format!("{clip}.wav") } else { format!("{clip}_{n}.wav") };
    (1..=count).map(move |n| assets.join("sounds").join(file(n)))
}

fn underfoot(world: &World, at: Vec3) -> Underfoot {
    match world.name_below(at + Vec3::Y * 0.3) {
        // the water's edge is wet
        Some("ground") if at.y < 0.15 => Underfoot { wet: 0.6, ..Underfoot::outdoors("step_sand") },
        Some("ground") if at.y < SAND => Underfoot::outdoors("step_sand"),
        Some("ground") if at.y > SNOW => Underfoot::outdoors("step_snow"),
        Some("ground") | None => Underfoot::outdoors("step_grass"),
        Some("rock") => Underfoot::outdoors("step_rock"),
        // crates, barrels, the stool, the cabin
        Some(_) => Underfoot::outdoors("step_wood"),
    }
}

/// `trees` is where they stand, and `door` the middle of the cabin's.
pub fn add(world: &mut World, assets: &Path, trees: &[Vec3], door: Vec3) {
    for (name, clip, count) in CLIPS {
        world.add_sound(name, takes(assets, clip, count));
    }
    world.audio.footsteps = Some(Footsteps {
        snow: "step_snow".into(),
        wet: "step_water".into(),
        wade: "step_water".into(),
        stroke: "step_water".into(),
        land: "land".into(),
        ..Footsteps::new(underfoot)
    });
    world.audio.beds = vec![Bed::new("wind", When::Wind, 0.7), Bed::new("crickets", When::Night, 0.12)];
    let places: Vec<Vec3> = trees.iter().map(|&t| t + Vec3::Y * 5.0).collect();
    let voices = |sound: &str, when, every, volume| {
        Voices { sound: sound.into(), places: places.clone(), when, every, volume }
    };
    world.audio.voices = vec![voices("bird", When::Day, 7.0, 2.0), voices("owl", When::Night, 45.0, 1.5)];
    world.audio.music = Some(Music { first: 40.0, ..Music::new("piano", 0.35) });
    world.set_group("river", Group::Ambience);

    // three knocks at the cabin's door, as a hand would: the moments are seconds
    let raps = Cues::new([(0.0, "knock"), (0.22, "knock"), (0.47, "knock")]);
    let mut knocking: Option<(f32, Cues)> = None;
    world.on_step(move |world| {
        for hit in world.hits().to_vec() {
            world.play("knock", hit.at, (hit.speed / 4.0).min(1.0));
        }
        let Some(m) = world.player_motion() else { return };
        if world.pressed("KeyE") && knocking.is_none() && m.feet.distance(door) < 2.5 {
            knocking = Some((0.0, raps.clone()));
        }
        if let Some((t, cues)) = &mut knocking {
            cues.reach(world, *t, door, 0.5);
            *t += DT;
            if *t > 1.0 {
                knocking = None;
            }
        }
        // the river from the point of it level with the player, gone by 80 m
        let river = Vec3::new(Valley::river(m.feet.z as f64) as f32, 0.0, m.feet.z);
        let loud = (1.0 - (m.feet.x - river.x).abs() / 80.0).max(0.0);
        world.set_loop("river", Some(river), 0.8 * loud);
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
            add(&mut world, &assets, &[Vec3::new(20.0, 0.0, 10.0)], Vec3::new(0.0, 1.0, 1.5));
            let script = format!("wait 30\nforward 120\nexpect heard.{heard} >= 3\nexpect loop.river > 0.3\nlisten");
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
