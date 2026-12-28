//! A reef seen from the side, as in a picture book: a camera with no perspective, a light of the
//! game's own with fog by depth and light that dances, a painted backdrop, a shoal that swims by a
//! wave the card bends it with, a jellyfish that pulses and glows, rays of light, and a tap that is
//! answered. `reef.txt` checks it and says what each of these costs to draw.
//!
//! After a `--`: `--fish N` (40), `--detail N` (vertices along and round a fish, 24), `--thin` to
//! draw the larger fish with fewer triangles the smaller they are, and `--font FILE...` to write a line in
//! fonts of your own. `cost.txt` times it with one thing less each time.

#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

use std::f32::consts::{PI, TAU};
use std::path::Path;

use wayfire_engine::math::{Mat4, Quat, Vec2, Vec3};
use wayfire_engine::{Batch, DT, Light, Look, Mesh, RgbaImage, Shadows, Vertex, World, linear, run};

/// A fish swimming along +X: a rounded body that thins to a tail.
fn fish(detail: u32, color: [f32; 3]) -> Mesh {
    let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
    for i in 0..=detail {
        let along = i as f32 / detail as f32;
        let thick = (along * PI).sin().powf(0.6) * (1.0 - 0.55 * along) + 0.25 * (along - 0.8).max(0.0) * 5.0;
        for j in 0..=detail {
            let (sin, cos) = (j as f32 / detail as f32 * TAU).sin_cos();
            let normal = Vec3::new(0.0, cos, sin * 0.45).normalize();
            let pos = [0.5 - along, cos * thick * 0.22, sin * thick * 0.08];
            // a paler belly
            let shade = 0.75 + 0.25 * cos;
            mesh.vertices.push(Vertex { pos, normal: normal.to_array(), color: color.map(|c| c * shade), uv: [along, 0.0] });
        }
    }
    let row = detail + 1;
    for i in 0..detail {
        for j in 0..detail {
            let a = i * row + j;
            mesh.indices.extend([a, a + row, a + row + 1, a, a + row + 1, a + 1]);
        }
    }
    // the nose leads and the tail swings, from side to side and a little up and down
    mesh.waving(-Vec3::X, Vec3::new(0.0, 0.35, 1.0))
}

/// A picture that fades from `top` to `bottom`, or with `round` from its middle out.
fn fade(top: [u8; 4], bottom: [u8; 4], round: bool) -> RgbaImage {
    RgbaImage::from_fn(64, 64, |x, y| {
        let (u, v) = (x as f32 / 63.0 - 0.5, y as f32 / 63.0);
        let far = if round { (u.hypot(v - 0.5) * 2.0).min(1.0) } else { v };
        // nothing at the sides, where the picture would else begin again
        let edge = if round { 1.0 } else { (1.0 - (u * 2.0).abs().powi(4)).max(0.0) };
        let mix = |a: u8, b: u8| a as f32 + (b as f32 - a as f32) * far;
        image::Rgba([mix(top[0], bottom[0]) as u8, mix(top[1], bottom[1]) as u8, mix(top[2], bottom[2]) as u8, (mix(top[3], bottom[3]) * edge) as u8])
    })
}

fn build() -> World {
    let args: Vec<String> = std::env::args().skip_while(|a| a != "--").collect();
    let number = |flag: &str, or: u32| args.iter().position(|a| a == flag).and_then(|at| args.get(at + 1)?.parse().ok()).unwrap_or(or);
    let (count, detail) = (number("--fish", 40) as usize, number("--detail", 24));
    let fonts: Vec<&String> = args.iter().skip_while(|a| *a != "--font").skip(1).take_while(|a| !a.starts_with("--")).collect();
    let own_font = !fonts.is_empty();

    let mut world = World::new();
    // a unit is a pixel of a screen 720 high, as in a game drawn flat; the eye is 100 in front
    world.camera.fixed = Some((Vec3::new(0.0, 0.0, 100.0), Vec3::ZERO));
    world.camera.ortho = Some(720.0);
    world.controls.on = false;
    world.free_mouse = true;
    world.quality.shadows = Shadows::Off;
    let day = Light {
        sun: Vec3::new(0.25, 1.0, 0.45),
        sun_color: [1.05, 1.0, 0.9],
        soft: 0.5,
        fill: Vec3::new(0.0, -0.5, 1.0),
        fill_color: [0.1, 0.22, 0.3],
        ambient: [0.2, 0.32, 0.42],
        rim: [0.35, 0.5, 0.55],
        fog: linear([0.1, 0.42, 0.62]),
        fog_density: 0.004,
        fog_start: 130.0,
        background: linear([0.05, 0.2, 0.4]),
        caustics: 0.6,
        caustics_size: 90.0,
        caustics_below: 250.0,
        ..Light::default()
    };
    world.light = Some(day);

    // the water behind everything, lighter toward the top, and the sand at the bottom
    let water = world.add_mesh(Mesh::bands(
        900.0,
        &[(-400.0, linear([0.03, 0.16, 0.36])), (0.0, linear([0.1, 0.42, 0.62])), (250.0, linear([0.35, 0.75, 0.85])), (400.0, linear([0.6, 0.85, 0.95]))],
    ));
    world.add_static("water", water, Mat4::from_translation(Vec3::new(0.0, 0.0, -290.0)), None);
    world.set_look("water", Look::Unlit);
    let sand = world.add_mesh(Mesh::cuboid(Vec3::new(900.0, 40.0, 150.0), linear([0.85, 0.74, 0.5])));
    world.add_static("sand", sand, Mat4::from_translation(Vec3::new(0.0, -360.0, -100.0)) * Mat4::from_rotation_x(0.5), None);

    // rays of light from the surface, which are added to what is behind them
    let ray = world.add_material(fade([255, 245, 200, 110], [255, 245, 200, 0], false));
    let ray = world.add_mesh(Mesh::card(Vec2::new(70.0, 300.0), [1.0; 3], Some(ray)));
    for i in 0..4 {
        world.add_static(&format!("ray{i}"), ray, Mat4::IDENTITY, None);
        world.set_look(&format!("ray{i}"), Look::Shine);
    }

    // half the fish are things of one mesh, half a shoal that is one batch: all are drawn at once
    let mesh = world.add_mesh(fish(detail, linear([1.0, 0.45, 0.1])));
    // each drawn with as few triangles as its size on the screen wants: look at what that leaves of a mesh
    if args.iter().any(|a| a == "--thin") {
        world.thin_far_off(mesh);
    }
    for i in 0..count / 2 {
        world.add_static(&format!("fish{i}"), mesh, Mat4::IDENTITY, None);
    }
    let small = world.add_mesh(fish(detail, linear([0.2, 0.65, 0.95])));
    world.add_batch(Batch { name: "shoal".into(), levels: vec![(small, f32::MAX)], instances: Vec::new(), look: Look::Plain, shadows: false });

    // a jellyfish: half seen through, lit from within, its bell opening and closing
    let bell = world.add_mesh(Mesh::capsule(0.0, 1.0, linear([0.95, 0.6, 0.9])).pulsing(-Vec3::Y));
    world.add_static("jelly", bell, Mat4::IDENTITY, None);
    world.set_tint("jelly", [1.0, 1.0, 1.0, 0.6]);
    let halo = world.add_material(fade([255, 170, 240, 120], [255, 170, 240, 0], true));
    let halo = world.add_mesh(Mesh::card(Vec2::splat(120.0), [1.0; 3], Some(halo)));
    world.add_static("halo", halo, Mat4::IDENTITY, None);
    world.set_look("halo", Look::Shine);
    // and a soft shadow under it on the sand
    let blob = world.add_material(fade([0, 10, 30, 110], [0, 10, 30, 0], true));
    let blob = world.add_mesh(Mesh::card(Vec2::new(90.0, 18.0), [1.0; 3], Some(blob)));
    world.add_static("shadow", blob, Mat4::IDENTITY, None);
    world.set_look("shadow", Look::Sheer);

    if own_font {
        world.add_font("own", &fonts.iter().map(|f| Path::new(f.as_str())).collect::<Vec<_>>());
    }
    world.add_image_pixels("sparkle", 64, 64, fade([255, 255, 255, 255], [255, 255, 255, 0], true).into_raw());

    let (mut time, mut taps, mut sparkle) = (0.0f32, 0.0f32, None::<(Vec2, f32)>);
    let (mut places, mut tints, mut waves) = (Vec::new(), Vec::new(), Vec::new());
    world.on_step(move |world| {
        time += DT;
        // what a script turns off to see what it costs
        for (name, apply) in [
            ("caustics", (|l: &mut Light, on| l.caustics = if on { 0.6 } else { 0.0 }) as fn(&mut Light, bool)),
            ("rim", |l, on| (l.rim, l.soft) = if on { ([0.35, 0.5, 0.55], 0.5) } else { ([0.0; 3], 0.0) }),
            ("fog", |l, on| l.fog_density = if on { 0.004 } else { 0.0 }),
        ] {
            if let (Some(said), Some(light)) = (world.told(name), &mut world.light) {
                apply(light, said == "on");
            }
        }
        if let Some(said) = world.told("rays") {
            (0..4).for_each(|i| world.set_hidden(&format!("ray{i}"), said != "on"));
        }
        if let Some(said) = world.told("msaa") {
            world.quality.msaa = if said == "on" { 4 } else { 1 };
        }

        // each fish goes round its own loop, nose first, and beats its tail as fast as it goes
        let swim = |i: usize, shoal: bool| {
            let own = i as f32 * 2.399;
            let (wide, high) = if shoal { (260.0, 60.0) } else { (520.0, 190.0) };
            let turn = time * (0.25 + 0.05 * (own % 3.0)) + own;
            let at = Vec3::new(turn.cos() * wide + own.sin() * 60.0, (turn * 2.0).sin() * high * 0.3 + own.cos() * high - 40.0, -40.0 + 60.0 * (own * 1.7).sin());
            let heading = if turn.sin() > 0.0 { PI } else { 0.0 };
            let size = if shoal { 60.0 } else { 150.0 };
            let model = Mat4::from_scale_rotation_translation(Vec3::splat(size), Quat::from_rotation_y(heading), at);
            (model, [time * 9.0 + own, 0.16, 4.2, 0.0])
        };
        for i in 0..count / 2 {
            let (model, [phase, reach, turns, _]) = swim(i, false);
            let name = format!("fish{i}");
            world.place_thing(&name, model);
            world.set_wave(&name, phase, reach, turns);
        }
        places.clear();
        tints.clear();
        waves.clear();
        for i in 0..count - count / 2 {
            let (model, wave) = swim(i + 1000, true);
            places.push(model);
            waves.push(wave);
            tints.push([0.7 + 0.3 * (i as f32).sin(), 1.0, 1.0, 1.0]);
        }
        world.move_batch("shoal", places.clone());
        world.tint_batch("shoal", tints.clone());
        world.wave_batch("shoal", waves.clone());

        let jelly = Vec3::new(-330.0 + (time * 0.2).sin() * 40.0, -60.0 + (time * 0.8).sin() * 25.0, 0.0);
        world.place_thing("jelly", Mat4::from_scale_rotation_translation(Vec3::new(55.0, 70.0, 55.0), Quat::IDENTITY, jelly));
        world.set_wave("jelly", time * 2.5, 0.12, 2.0);
        let glow = 0.5 + 0.3 * (time * 1.3).sin();
        world.set_glow("jelly", glow);
        world.place_thing("halo", Mat4::from_translation(jelly - Vec3::Z * 5.0));
        world.set_tint("halo", [1.0, 1.0, 1.0, glow]);
        world.place_thing("shadow", Mat4::from_translation(Vec3::new(jelly.x, -305.0, -20.0)));
        for i in 0..4 {
            let x = -500.0 + i as f32 * 330.0 + (time * 0.05 + i as f32).sin() * 120.0;
            world.place_thing(&format!("ray{i}"), Mat4::from_translation(Vec3::new(x, 90.0, -120.0)) * Mat4::from_rotation_z(0.25));
            world.set_tint(&format!("ray{i}"), [1.0, 1.0, 1.0, 0.6 + 0.4 * (time * 0.6 + i as f32 * 1.7).sin()]);
        }

        // a tap is answered where the finger is: in the water, and on the screen
        if world.pressed("MouseLeft")
            && let Some(at) = world.mouse()
        {
            let (from, way) = world.screen_ray(at);
            let there = from + way * (from.z / -way.z);
            taps += 1.0;
            world.report("tap.x", there.x);
            world.report("tap.y", there.y);
            world.buzz(15);
            sparkle = Some((at, 0.0));
        }
        world.report("taps", taps);
        world.report("lifted", f32::from(u8::from(world.released("MouseLeft"))));
        world.report("jelly.on_screen", world.to_screen(jelly).map_or(-1.0, |p| p.x));
        if let Some((at, age)) = &mut sparkle {
            *age += DT * 2.5;
            let size = Vec2::splat(40.0 + 160.0 * *age);
            world.draw_image_turned("sparkle", *at, size, *age * 3.0, [1.0, 1.0, 0.8, 1.0 - *age]);
            if *age >= 1.0 {
                sparkle = None;
            }
        }

        // a panel with its shadow, a shaded button, and a title with an edge
        world.set_font(if own_font { "own" } else { "" });
        let (at, size) = (Vec2::new(24.0, 24.0), Vec2::new(300.0, 84.0));
        world.draw_shadow(at + Vec2::new(0.0, 6.0), size, 28.0, 14.0, [0.04, 0.12, 0.22, 0.55]);
        world.draw_gradient(at, size, 28.0, [0.25, 0.82, 0.85, 1.0], [0.12, 0.62, 0.7, 1.0], false);
        world.draw_border(at, size, 28.0, 2.0, [1.0, 1.0, 1.0, 0.45]);
        let said = if !own_font { "Reef ★".to_string() } else { "Reef ★ \u{92e}\u{91b}\u{932}\u{940} 3".to_string() };
        let taken = world.text_size(&said, 40.0);
        world.draw_text_outlined(&said, at + (size - taken) * 0.5, 40.0, [1.0; 4], 3.0, [0.05, 0.25, 0.35, 1.0]);
        let long = world.wrap_text("Tap the water and it answers with a sparkle", 22.0, 260.0);
        world.draw_text(&long, Vec2::new(30.0, 130.0), 22.0, [1.0, 1.0, 1.0, 0.9]);
        world.set_font("");
    });
    world
}

fn main() {
    run(build());
}
