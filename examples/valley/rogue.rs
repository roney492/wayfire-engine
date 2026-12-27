//! The person you play without Farpost: KayKit's hooded rogue (CC0, see `assets/rogue/CC0.txt`),
//! its own clips played by how fast the player goes.

use std::error::Error;
use std::path::Path;

use wayfire_engine::math::{Mat4, Quat, Vec3};
use wayfire_engine::{DT, Skin, World};

/// From the soles to the top of the hood.
const HEIGHT: f32 = 1.65;
/// Metres one round of the walk and of the run covers.
const WALK: f32 = 1.15;
const RUN: f32 = 2.8;

/// How far through `clip` the left foot lands: where it is furthest ahead.
fn lands(skin: &Skin, clip: usize, foot: usize) -> f32 {
    let ahead = |i: u8| {
        let moves = skin.moves(clip, f32::from(i) / 32.0 * skin.clips[clip].seconds);
        moves[foot].transform_point3(skin.bones[foot].rest).z
    };
    f32::from((0..32).max_by(|&a, &b| ahead(a).total_cmp(&ahead(b))).unwrap_or(0)) / 32.0
}

/// `t` of the way from one pose to another. Bones are mixed as the skin mixes them, near enough for
/// the moment that one move gives way to the next.
fn mix(from: Vec<Mat4>, to: Vec<Mat4>, t: f32) -> Vec<Mat4> {
    from.into_iter().zip(to).map(|(a, b)| a * (1.0 - t) + b * t).collect()
}

pub fn add(world: &mut World, assets: &Path) -> Result<(), Box<dyn Error>> {
    let mut skin = Skin::load(world, &assets.join("rogue/rogue.glb"))?;
    let heights = world.mesh(skin.mesh).vertices.iter().map(|v| v.pos[1]);
    let (low, high) = heights.fold((f32::MAX, f32::MIN), |(low, high), y| (low.min(y), high.max(y)));
    let scale = HEIGHT / (high - low);
    skin.transform(Mat4::from_scale_rotation_translation(Vec3::splat(scale), Quat::IDENTITY, Vec3::Y * (-low * scale)));
    let clip = |name: &str| skin.clips.iter().position(|c| c.name == name).ok_or(format!("the rogue has no clip {name}"));
    let (idle, walk, run, jump) = (clip("Idle")?, clip("Walking_A")?, clip("Running_B")?, clip("Jump_Idle")?);
    let foot = skin.bones.iter().position(|b| b.name == "foot.l").ok_or("the rogue has no bone foot.l")?;
    let lands_at = lands(&skin, walk, foot);
    // the two clips do not start on the same foot: the run is played in step with the walk
    let ahead = lands(&skin, run, foot) - lands_at;
    world.set_player_model(skin.mesh);
    // shorter legs than the engine's own walker: a little slower than its 1.8 m/s, and as fast at a run
    world.set_speeds("player", 1.6, 4.8, 4.5);

    // seconds, how far through a stride, how much of moving, of running and of the air shows, how long
    // off the ground, and how far the body is turned from the facing
    let (mut time, mut phase, mut going, mut running, mut air, mut airtime, mut turned) = (0.0, 0.0f32, 0.0, 0.0, 0.0, 0.0, 0.0);
    let mut animate = move |world: &mut World| {
        let Some(mut m) = world.player_motion() else { return };
        // there is no swimming clip here, but who swims is not falling
        m.grounded |= world.swimming("player").is_some();
        let toward = |now: f32, to: f32| now + (to.clamp(0.0, 1.0) - now).clamp(-6.0 * DT, 6.0 * DT);
        going = toward(going, m.speed / 1.2);
        // from the walking speed up, so that who is slowed by what they push does not walk at a run's pace
        let pace = (m.speed - 1.6) / 2.4;
        running = toward(running, pace);
        // coming off a bump is not a jump
        airtime = if m.grounded { 0.0 } else { airtime + DT };
        air = toward(air, if airtime > 0.15 { 1.0 } else { 0.0 });
        time += DT;
        let (turn, back) = m.legs();
        turned += (turn - turned) * (10.0 * DT);
        // the feet cover the ground they are on. The stride is that of the speed, not of how much of
        // the run shows yet, or the walk is played at a run's pace for a moment and the knees snap
        if m.grounded {
            let on = DT * m.speed / (WALK + (RUN - WALK) * pace.clamp(0.0, 1.0));
            phase = (phase + if back { -on } else { on }).rem_euclid(1.0);
        }
        let at = |clip: usize, phase: f32| skin.moves(clip, phase * skin.clips[clip].seconds);
        let moving = mix(at(walk, phase), at(run, (phase + ahead).rem_euclid(1.0)), running);
        let pose = mix(mix(skin.moves(idle, time), moving, going), skin.moves(jump, time), air);
        skin.bend(world, "player", &pose);
        // the run leans well ahead of the capsule that stops it at a wall
        let turn = Quat::from_rotation_y(m.facing + turned);
        world.place_player_model(Mat4::from_rotation_translation(turn, m.feet - turn * Vec3::Z * (0.12 * running)));
        world.stride("player", (phase - lands_at).rem_euclid(1.0));
    };
    animate(world);
    world.on_step(animate);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Its file has all that is asked of it, and it takes the capsule's place.
    #[test]
    fn the_rogue_reads() {
        let mut world = World::new();
        world.add_player(Vec3::ZERO, 0.0);
        add(&mut world, &Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/valley/assets")).expect("the rogue");
    }
}
