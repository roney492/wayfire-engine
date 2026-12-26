//! Two sides of soldiers on a field, seen from above: a small scene to time a crowd in.
//! The right button sends the blue side to where it is clicked, W A S D move the camera and the
//! wheel brings it nearer. The red side waits behind a rise and comes when they are near. It is seen
//! as blue sees it, and F lifts the fog.
//!
//! `cargo run --release --example rts -- --run examples/rts/rts.txt` plays it by script, and
//! `-- --bench examples/rts/bench.txt` times it; `-- --each 200` after either sets the size of a side.

mod soldier;

use std::path::PathBuf;

use wayfire_engine::math::{Mat4, Vec2, Vec3};
use wayfire_engine::{Batch, DT, Look, Mesh, Motion, SharedShape, Skin, Steer, Terrain, World, load_model, run, simplified};

const CELLS: usize = 128;
const CELL: f32 = 2.0;
const SIDES: [(&str, [f32; 3], f32); 2] = [("blue", [0.03, 0.09, 0.3], -26.0), ("red", [0.33, 0.03, 0.02], 34.0)];
/// Metres between two of a side, and to an enemy they stop short of.
const APART: f32 = 1.5;
const REACH: f32 = 3.0;
/// And in a fight they keep so far from their own.
const ROOM: f32 = 1.25;
/// An enemy this near is gone for.
const NOTICE: f32 = 20.0;
/// How far a soldier sees.
const SIGHT: f32 = 34.0;

struct Soldier {
    name: String,
    side: usize,
    /// Where he is sent, and where he is.
    to: Vec2,
    at: Vec2,
    /// His pace as his legs show it, how many rounds of a walk he has gone, and how far his spear is
    /// levelled.
    pace: Vec3,
    round: f32,
    level: f32,
}

fn height(x: f32, z: f32) -> f32 {
    let rolls = (x * 0.05 + 1.0).sin() * (z * 0.043).cos() * 0.9 + (x * 0.13).sin() * (z * 0.11).sin() * 0.25;
    let rise = 4.6 * (-((z - 14.0 - x * 0.12) / 10.0).powi(2)).exp() * (1.0 - (-((x - 22.0) / 14.0).powi(2)).exp());
    let rim = ((x.hypot(z) - 75.0) / 45.0).clamp(0.0, 1.0);
    4.0 + rolls + rise + rim * rim * 16.0 * (1.0 + 0.3 * (x * 0.06).sin() * (z * 0.07).cos())
}

/// A number from 0 to 1 for each whole one.
fn chance(n: u32) -> f32 {
    let mut h = n.wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
    h = (h ^ (h >> 15)).wrapping_mul(0x85eb_ca6b);
    (h ^ (h >> 13)) as f32 / u32::MAX as f32
}

/// Firs and boulders round the field, where nobody is sent.
fn scenery(world: &mut World, assets: &std::path::Path) {
    let green = [0.018, 0.04, 0.014];
    let fir = Mesh::lathe(&[(0.18, -0.4), (0.14, 1.5)], [0.09, 0.055, 0.035]);
    let fir = [(1.2, 2.1, 3.6), (2.6, 1.7, 3.2), (4.0, 1.25, 2.9), (5.4, 0.8, 2.2)].iter().fold(fir, |fir, &(y, wide, tall)| {
        fir.with(Mesh::lathe(&[(0.1, y + 0.3), (wide, y), (0.0, y + tall)], green), wayfire_engine::Pose::IDENTITY)
    });
    let fir = world.add_mesh(fir);
    let rock = load_model(world, &assets.join("models/boulder_01/boulder_01.gltf")).ok().and_then(|found| found.first().copied());
    let (mut firs, mut rocks) = (Vec::new(), Vec::new());
    for i in 0..900 {
        let at = Vec2::new(chance(i * 4), chance(i * 4 + 1)) * 230.0 - 115.0;
        let (size, turn) = (0.7 + chance(i * 4 + 2) * 0.7, chance(i * 4 + 3) * 6.3);
        let place = Vec3::new(at.x, height(at.x, at.y), at.y);
        let stands = Mat4::from_translation(place) * Mat4::from_rotation_y(turn);
        if at.length() > 62.0 {
            firs.push(stands * Mat4::from_scale(Vec3::splat(size)));
        } else if i % 6 == 0 && at.x.abs() > 34.0 {
            world.add_solid("boulder", SharedShape::ball(size), wayfire_engine::Pose::from_translation(place));
            rocks.push(stands * Mat4::from_scale(Vec3::splat(size)));
        }
    }
    let batch = |name: &str, levels, instances| Batch { name: name.into(), levels, instances, look: Look::Plain, shadows: true };
    world.add_batch(batch("fir", vec![(fir, 400.0)], firs));
    if let Some(rock) = rock {
        let light = [0.2, 0.04].map(|share| simplified(world.mesh(rock), share)).map(|mesh| world.add_mesh(mesh));
        world.add_batch(batch("boulder", vec![(light[0], 40.0), (light[1], 400.0)], rocks));
    }
}

/// Where the ground is under the pointer: the camera sees 60 degrees from top to bottom.
fn pointed(world: &World, (eye, target): (Vec3, Vec3)) -> Option<Vec2> {
    let off = world.mouse()? - world.screen() * 0.5;
    let ahead = (target - eye).normalize();
    let right = ahead.cross(Vec3::Y).normalize();
    let up = right.cross(ahead);
    let toward = ahead + (right * off.x - up * off.y) * (30f32.to_radians().tan() / (world.screen().y * 0.5));
    let along = (1..800).map(|i| eye + toward * i as f32 * 0.25);
    along.into_iter().find(|p| world.height_at(p.x, p.z).is_some_and(|y| p.y < y)).map(|p| Vec2::new(p.x, p.z))
}

fn build() -> World {
    let mut args = std::env::args().skip_while(|a| a != "--each");
    let each: usize = args.nth(1).and_then(|n| n.parse().ok()).unwrap_or(84);

    let mut world = World::new();
    world.set_terrain(Terrain::from_fn(CELLS, CELL, height));
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/valley");
    let ground = |kind: &str| ["moss", "rock", "sand", "snow"].map(|n| here.join(format!("textures/{n}_{kind}.jpg")));
    world.textures = Some(ground("color"));
    world.normals = Some(ground("normal"));
    world.sky = Some(here.join("assets/sky.hdr"));
    world.free_mouse = true;
    scenery(&mut world, &here.join("assets"));

    let skins: Vec<Skin> = SIDES.iter().map(|&(_, cloth, _)| soldier::make(&mut world, cloth)).collect();
    // drawn a side at once, and the lighter the smaller they are
    skins.iter().for_each(|skin| world.thin_far_off(skin.mesh));
    let mut soldiers = Vec::new();
    let wide = (each as f32 * 2.4).sqrt().ceil() as usize;
    for (side, &(name, _, z)) in SIDES.iter().enumerate() {
        let ahead = if side == 0 { 1.0 } else { -1.0 };
        for i in 0..each {
            let name = format!("{name}{i}");
            let off = Vec2::new((i % wide) as f32 - (wide - 1) as f32 * 0.5, (i / wide) as f32 * -ahead);
            let at = Vec2::new(0.0, z) + off * APART;
            let yaw = if side == 0 { 0.0 } else { std::f32::consts::PI };
            world.add_walker(&name, Vec3::new(at.x, height(at.x, at.y), at.y), yaw);
            world.set_walker_model(&name, skins[side].mesh);
            world.set_speeds(&name, 2.2, 4.0, 4.5);
            world.set_sight(&name, side as u32, SIGHT);
            soldiers.push(Soldier { name, side, to: at, at, pace: Vec3::ZERO, round: chance(i as u32), level: 0.0 });
        }
    }

    // what the camera looks at, how far off it is, and where it is going
    let (mut focus, mut far) = (Vec2::new(0.0, -14.0), 30.0);
    world.camera.fixed = Some(seen_from(focus, far));
    let mut fog = true;
    world.view_as(Some(0));
    world.on_step(move |world| {
        let key = |name: &str| world.held(name) as i32 as f32;
        // (it looks along +Z, so its right is -X)
        focus += Vec2::new(key("KeyA") - key("KeyD"), key("KeyW") - key("KeyS")) * far * 0.012;
        far = (far * (1.0 - world.wheel() * 0.1)).clamp(8.0, 90.0);
        if let Some(view) = world.told("view").and_then(|said| numbers(&said)) {
            (focus, far) = (Vec2::new(view[0], view[1]), view[2]);
        }
        let view = seen_from(focus, far);
        world.camera.fixed = Some(view);
        fog = world.told("fog").map_or(fog ^ world.pressed("KeyF"), |said| said != "off");
        world.view_as(fog.then_some(0));
        let clicked = world.pressed("MouseRight").then(|| pointed(world, view)).flatten();
        let sent = world.told("blue").and_then(|said| numbers(&said)).map(|to| Vec2::new(to[0], to[1])).or(clicked);
        if let Some(sent) = sent {
            let blue = || soldiers.iter().filter(|s| s.side == 0);
            let middle = blue().map(|s| s.at).sum::<Vec2>() / blue().count().max(1) as f32;
            soldiers.iter_mut().filter(|s| s.side == 0).for_each(|s| s.to = sent + s.at - middle);
        }
        let places: Vec<(usize, Vec2)> = soldiers.iter().map(|s| (s.side, s.at)).collect();
        let mut nearest = f32::MAX;
        for s in &mut soldiers {
            let Some(motion) = world.walker_motion(&s.name) else { continue };
            s.at = Vec2::new(motion.feet.x, motion.feet.z);
            let foes = places.iter().filter(|p| p.0 != s.side).map(|p| (p.1.distance(s.at), p.1));
            let foe = foes.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((f32::MAX, s.at));
            nearest = nearest.min(foe.0);
            let near = foe.0 < NOTICE;
            let (off, stop) = if near { (foe.1 - s.at, REACH) } else { (s.to - s.at, 0.2) };
            // he keeps off whoever of his own is on that side of him
            let way = off.normalize_or_zero();
            let own = places.iter().filter(|p| p.0 == s.side).map(|p| p.1 - s.at).filter(|to| to.dot(way) > 0.05 && to.length() < 2.0);
            let (mut room, mut front) = (1.0f32, near);
            for to in own {
                room = room.min((to.length() - ROOM) * 3.0);
                // and levels no spear at the back of one in front
                front &= to.dot(way) < 0.7 * to.length();
            }
            let go = way * ((off.length() - stop) * 2.0).min(if near { room } else { 1.0 }).clamp(0.0, 1.0);
            let face = near.then(|| off.x.atan2(off.y));
            world.steer(&s.name, Steer { go: Vec3::new(go.x, 0.0, go.y), run: foe.0 > REACH + 4.0 && near, face, ..Default::default() });
            s.level += (front as u8 as f32 - s.level) * 0.06;
            // nobody starts or stops at once
            s.pace += (motion.velocity - s.pace) * 0.12;
            let motion = Motion { velocity: s.pace, speed: s.pace.length(), ..motion };
            s.round += soldier::rounds(motion.speed) * DT;
            soldier::pose(world, &skins[s.side], &s.name, &motion, s.round, s.level);
        }
        world.report("between", nearest);
        let found = soldiers.iter().filter(|s| s.side == 1 && world.sees_thing(0, &s.name)).count();
        world.report("found", found as f32);
    });
    world
}

fn seen_from(focus: Vec2, far: f32) -> (Vec3, Vec3) {
    let at = Vec3::new(focus.x, height(focus.x, focus.y) + 1.0, focus.y);
    (at + Vec3::new(0.12, 0.66, -0.74) * far, at)
}

/// "3,-4,20" as three numbers; what is left out is 0.
fn numbers(said: &str) -> Option<[f32; 3]> {
    let mut all = [0.0; 3];
    for (to, word) in all.iter_mut().zip(said.split(',')) {
        *to = word.parse().ok()?;
    }
    Some(all)
}

fn main() {
    run(build());
}
