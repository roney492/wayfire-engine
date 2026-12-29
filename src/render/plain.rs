//! Checks of a game's own light, of what no light falls on and what is seen through, of a camera
//! with no perspective and of what waves: all drawn, so they need a graphics card.

use rapier3d::glamx::{Mat4, Vec2, Vec3};

use super::{Frame, Renderer, drawn};
use crate::{Light, Look, Mesh, Shadows, World};

const SIZE: (u32, u32) = (320, 180);

/// A world seen from the side with no perspective, 16 units by 9, with a light that changes nothing.
fn seen_flat() -> World {
    let mut world = World::new();
    world.camera.fixed = Some((Vec3::Z * 10.0, Vec3::ZERO));
    world.camera.ortho = Some(9.0);
    world.quality.shadows = Shadows::Off;
    world.light = Some(Light { sun_color: [0.0; 3], ambient: [1.0; 3], background: [0.0, 0.0, 1.0], ..Light::default() });
    world
}

/// A flat square of one colour, facing the camera.
fn card(world: &mut World, name: &str, at: Vec3, half: f32, color: [f32; 3], look: Look) {
    let mesh = world.add_mesh(Mesh::card(Vec2::splat(half), color, None));
    world.add_static(name, mesh, Mat4::from_translation(at), None);
    world.set_look(name, look);
}

/// The pixel a place in the world is drawn at.
fn pixel(frame: &Frame, x: f32, y: f32) -> [u8; 3] {
    let (px, py) = ((160.0 + x * 20.0) as usize, (90.0 - y * 20.0) as usize);
    let at = 4 * (py * SIZE.0 as usize + px);
    [frame.rgba[at], frame.rgba[at + 1], frame.rgba[at + 2]]
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3)
}

fn capture(world: &World) -> Frame {
    Renderer::offscreen().capture(world, SIZE.0, SIZE.1)
}

#[test]
#[ignore = "needs a graphics card: cargo test --release -- --ignored"]
fn with_no_perspective_a_far_thing_is_as_big_and_fog_takes_it_by_its_depth() {
    let mut world = seen_flat();
    let light = Light { fog: [0.0, 1.0, 0.0], fog_density: 0.1, fog_start: 20.0, ..world.light.unwrap() };
    world.light = Some(light);
    card(&mut world, "near", Vec3::new(-4.0, 0.0, 0.0), 1.0, [0.5, 0.25, 1.0], Look::Unlit);
    card(&mut world, "far", Vec3::new(6.0, 0.0, -50.0), 1.0, [0.5, 0.25, 1.0], Look::Unlit);
    let frame = capture(&world);
    let count = |id: u32| frame.ids.iter().filter(|&&i| i == id).count() as i32;
    assert!((count(1) - 1600).abs() < 90 && (count(1) - count(2)).abs() < 20, "{} and {} pixels", count(1), count(2));
    assert!(near(pixel(&frame, 7.5, 4.0), [0, 0, 255]), "the background: {:?}", pixel(&frame, 7.5, 4.0));
    // what is nearer than the fog begins has its own colours, as they were given
    assert!(near(pixel(&frame, -4.0, 0.0), [188, 137, 255]), "{:?}", pixel(&frame, -4.0, 0.0));
    // 40 units into it at the picture's edge as in its middle
    let lost = pixel(&frame, 6.0, 0.0);
    assert!(lost[1] > 250 && lost[0] < 40 && lost[2] < 80, "{lost:?}");
    assert!(near(lost, pixel(&frame, 6.9, 0.9)), "the same all over it");
    // and where it is on the screen is where it is drawn
    let on = world.to_screen(Vec3::new(6.0, 0.0, -50.0)).unwrap();
    assert!((on - Vec2::new(1120.0, 360.0)).length() < 0.5, "{on}");
}

#[test]
#[ignore = "needs a graphics card: cargo test --release -- --ignored"]
fn a_games_own_light_is_what_falls_on_a_thing_and_a_glow_and_a_tint_are_its_own() {
    let mut world = seen_flat();
    let light = Light { sun: Vec3::Z, sun_color: [0.5, 0.0, 0.0], ambient: [0.0, 0.25, 0.0], fill: -Vec3::Z, fill_color: [1.0; 3], ..Light::default() };
    world.light = Some(light);
    card(&mut world, "wall", Vec3::ZERO, 2.0, [1.0; 3], Look::Plain);
    let lit = pixel(&capture(&world), 0.0, 0.0);
    assert!(near(lit, [188, 137, 0]), "the sun and the light from all round, none from behind: {lit:?}");
    world.set_glow("wall", 0.5);
    let glows = pixel(&capture(&world), 0.0, 0.0);
    assert!(near(glows, [255, 225, 188]), "{glows:?}");
    world.set_tint("wall", [1.0, 1.0, 0.0, 1.0]);
    let tinted = pixel(&capture(&world), 0.0, 0.0);
    assert!(near(tinted, [255, 225, 0]), "{tinted:?}");
    // light is rolled off where a game says how much of it is white
    world.light = Some(Light { white: 4.0, ..light });
    let rolled = pixel(&capture(&world), 0.0, 0.0);
    assert!(rolled[0] > 150 && rolled[0] < 250 && rolled[2] == 0, "{rolled:?}");
}

#[test]
#[ignore = "needs a graphics card: cargo test --release -- --ignored"]
fn what_is_seen_through_is_mixed_over_what_is_behind_the_farthest_first() {
    let mut world = seen_flat();
    card(&mut world, "back", Vec3::ZERO, 20.0, [1.0, 0.0, 0.0], Look::Unlit);
    // the nearer one is added first, and still drawn last
    card(&mut world, "green", Vec3::new(-4.0, 0.0, 2.0), 1.0, [0.0, 1.0, 0.0], Look::Sheer);
    card(&mut world, "blue", Vec3::new(-4.0, 0.0, 1.0), 1.0, [0.0, 0.0, 1.0], Look::Sheer);
    world.set_tint("green", [1.0, 1.0, 1.0, 0.5]);
    world.set_tint("blue", [1.0, 1.0, 1.0, 0.5]);
    card(&mut world, "ray", Vec3::new(4.0, 0.0, 1.0), 1.0, [0.0, 0.5, 0.0], Look::Shine);
    card(&mut world, "jelly", Vec3::new(0.0, 0.0, 1.0), 1.0, [1.0; 3], Look::Plain);
    world.set_tint("jelly", [0.0, 1.0, 0.0, 0.25]);
    let frame = capture(&world);
    assert!(near(pixel(&frame, 0.0, 3.0), [255, 0, 0]));
    assert!(near(pixel(&frame, -4.0, 0.0), [137, 188, 137]), "blue, then green over it: {:?}", pixel(&frame, -4.0, 0.0));
    assert!(near(pixel(&frame, 4.0, 0.0), [255, 188, 0]), "light is added: {:?}", pixel(&frame, 4.0, 0.0));
    assert!(near(pixel(&frame, 0.0, 0.0), [225, 137, 0]), "a lit thing a quarter solid: {:?}", pixel(&frame, 0.0, 0.0));
    // what is seen through is not what a pixel is said to be
    assert!(frame.ids.iter().all(|&id| id <= 1), "only the back is told");
}

#[test]
#[ignore = "needs a graphics card: cargo test --release -- --ignored"]
fn a_wave_swings_the_far_end_of_a_mesh_and_leaves_the_near_end() {
    let mut world = seen_flat();
    let mesh = world.add_mesh(Mesh::card(Vec2::new(2.0, 0.25), [1.0; 3], None).waving(Vec3::X, Vec3::Y));
    world.add_static("fish", mesh, Mat4::IDENTITY, None);
    world.add_static("other", mesh, Mat4::from_translation(Vec3::Y * -3.0), None);
    world.set_look("fish", Look::Unlit);
    world.set_look("other", Look::Unlit);
    let white = |frame: &Frame, x: f32, y: f32| pixel(frame, x, y)[0] > 200;
    let still = capture(&world);
    assert!(white(&still, -1.9, 0.0) && white(&still, 1.9, 0.0) && !white(&still, 1.9, 1.9));
    // half its length up at the far end, which is 2 units
    world.set_wave("fish", -std::f32::consts::FRAC_PI_2, 0.5, 0.0);
    let swung = capture(&world);
    assert!(white(&swung, -1.9, 0.0) && !white(&swung, 1.9, 0.0) && white(&swung, 1.9, 1.9), "the tail is up");
    assert!(white(&swung, 1.9, -3.0), "and another of the same mesh is as it was");
}

#[test]
#[ignore = "needs a graphics card: cargo test --release -- --ignored"]
fn what_has_bones_can_wave_as_well() {
    let mut world = seen_flat();
    let mesh = Mesh::card(Vec2::new(2.0, 0.25), [1.0; 3], None).waving(Vec3::X, Vec3::Y);
    let bones = vec![crate::Bone { name: "root".into(), parent: None, rest: Vec3::ZERO }];
    let skin = crate::Skin::new(&mut world, bones, mesh, vec![([0; 4], [1.0, 0.0, 0.0, 0.0]); 4]);
    world.add_static("fin", skin.mesh, Mat4::IDENTITY, None);
    // its one bone lifts all of it by a unit, and the wave its far end by two more
    skin.bend(&mut world, "fin", &[Mat4::from_translation(Vec3::Y)]);
    world.set_wave("fin", -std::f32::consts::FRAC_PI_2, 0.5, 0.0);
    let frame = capture(&world);
    let white = |x: f32, y: f32| pixel(&frame, x, y)[0] > 200;
    assert!(white(-1.9, 1.0) && white(1.9, 2.9) && !white(1.9, 1.0) && !white(-1.9, 0.0));
}

#[test]
fn a_see_through_pixel_takes_the_colour_beside_it_and_a_lighter_copy_waves_as_its_mesh_does() {
    let mut picture = image::RgbaImage::from_pixel(3, 1, image::Rgba([0, 0, 0, 0]));
    picture.put_pixel(0, 0, image::Rgba([200, 100, 0, 255]));
    super::bleed(&mut picture);
    assert_eq!([picture.get_pixel(1, 0).0, picture.get_pixel(2, 0).0], [[200, 100, 0, 0], [0, 0, 0, 0]]);
    let mesh = Mesh::capsule(1.0, 0.5, [1.0; 3]).waving(Vec3::Y, Vec3::X);
    let light = crate::simplified(&mesh, 0.25);
    let (whole, lighter) = (mesh.wave.unwrap(), light.wave.unwrap());
    assert!(light.indices.len() < mesh.indices.len() / 2 && (whole.low, whole.long) == (lighter.low, lighter.long));
    assert_eq!((whole.low, whole.long), (-1.5, 3.0));
}

#[test]
fn what_pulses_goes_straight_out_from_its_line_and_most_at_the_far_end() {
    let mesh = Mesh::capsule(1.0, 0.5, [1.0; 3]).pulsing(-Vec3::Y);
    for v in drawn(&mesh, &[]) {
        let (at, way) = (Vec3::from_array(v.vertex.pos), Vec3::from_array(v.piece));
        let share = (1.5 - at.y) / 3.0;
        assert!((way.length() - share).abs() < 1e-3 || at.x.hypot(at.z) < 1e-4, "{at} {way}");
        assert!(way.y.abs() < 1e-5 && way.dot(Vec3::new(at.x, 0.0, at.z)) >= 0.0, "{at} {way}");
    }
}

#[test]
#[ignore = "needs a graphics card: cargo test --release -- --ignored"]
fn light_dances_under_water_and_not_over_it() {
    let mut world = seen_flat();
    let light = Light { sun: Vec3::Z, sun_color: [0.5; 3], ambient: [0.1; 3], caustics: 1.0, caustics_size: 2.0, caustics_below: 0.0, ..Light::default() };
    world.light = Some(light);
    card(&mut world, "wall", Vec3::ZERO, 20.0, [1.0; 3], Look::Plain);
    let frame = capture(&world);
    let spread = |y: f32| {
        let row: Vec<u8> = (0..150).map(|i| pixel(&frame, -7.5 + i as f32 * 0.1, y)[0]).collect();
        row.iter().max().unwrap() - row.iter().min().unwrap()
    };
    assert!(spread(-2.0) > 60 && spread(2.0) <= 2, "{} under, {} over", spread(-2.0), spread(2.0));
}

#[test]
#[ignore = "needs a graphics card: cargo test --release -- --ignored"]
fn a_wide_view_with_no_perspective_has_its_shadows() {
    let mut world = World::new();
    world.camera.fixed = Some((Vec3::Z * 300.0, Vec3::ZERO));
    world.camera.ortho = Some(400.0);
    world.light = Some(Light { sun: Vec3::new(0.5, 0.5, 1.0), sun_color: [0.6; 3], ambient: [0.2; 3], ..Light::default() });
    let wall = world.add_mesh(Mesh::cuboid(Vec3::new(340.0, 190.0, 1.0), [1.0; 3]));
    world.add_static("wall", wall, Mat4::from_translation(Vec3::Z * -1.0), None);
    let block = world.add_mesh(Mesh::cuboid(Vec3::splat(20.0), [1.0; 3]));
    world.add_static("block", block, Mat4::from_translation(Vec3::new(150.0, 0.0, 40.0)), None);
    let frame = capture(&world);
    // 0.45 pixels a unit: the shadow falls down and to the left of the block, 300 units from the middle
    let at = |x: f32, y: f32| frame.rgba[4 * ((90.0 - y * 0.45) as usize * 320 + (160.0 + x * 0.45) as usize)];
    assert!(at(115.0, -35.0) + 40 < at(115.0, 60.0), "{} in its shadow, {} beside it", at(115.0, -35.0), at(115.0, 60.0));
    assert!(at(-300.0, 0.0).abs_diff(at(115.0, 60.0)) <= 2, "lit alike out to the edge");
}

#[test]
#[ignore = "needs a graphics card: cargo test --release -- --ignored"]
fn a_game_with_a_light_of_its_own_has_nothing_on_the_card_that_it_never_draws() {
    let mut world = seen_flat();
    card(&mut world, "wall", Vec3::ZERO, 2.0, [1.0; 3], Look::Plain);
    let mut renderer = Renderer::offscreen();
    renderer.capture(&world, SIZE.0, SIZE.1);
    let side = |view: &wgpu::TextureView| view.texture().width();
    let ground = |r: &Renderer| side(&r.bound.as_ref().expect("drawn once").views[0]);
    assert!(renderer.mirror.is_none() && renderer.shade.is_none(), "no water to mirror in, no corners shaded");
    assert_eq!((side(&renderer.open_map), ground(&renderer)), (1, 1), "no rain, and a ground of plain colours");
    // by the engine's own light the corners are shaded and what is roofed is looked for; water has its mirror
    world.light = None;
    world.add_water(-1.0, 50.0);
    world.camera.ortho = None;
    world.camera.fixed = Some((Vec3::new(0.0, 3.0, 10.0), Vec3::ZERO));
    renderer.capture(&world, SIZE.0, SIZE.1);
    assert!(renderer.mirror.is_some() && renderer.shade.is_some());
    assert_eq!((side(&renderer.open_map), ground(&renderer)), (super::OPEN_MAP, 1));
    // and given back when the game's light is on again
    world.light = seen_flat().light;
    renderer.capture(&world, SIZE.0, SIZE.1);
    assert!(renderer.shade.is_none());
}

#[test]
#[ignore = "needs a graphics card: cargo test --release -- --ignored"]
fn by_its_own_light_a_window_keeps_neither_the_many_samples_nor_the_depth() {
    let mut world = lean_scene(false);
    world.quality.msaa = 4;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut window = Renderer::new(&instance, None, 4).expect("a graphics card");
    let out = super::target(&window.device, SIZE, window.format, wgpu::TextureUsages::RENDER_ATTACHMENT);
    let out = out.create_view(&Default::default());
    let let_go = wgpu::TextureUsages::TRANSIENT_ATTACHMENT;
    // the card's own checks refuse a picture let go that is kept or read, so drawing is the test
    for own in [true, false, true] {
        world.light = seen_flat().light.filter(|_| own);
        assert!(window.fit(&world), "the targets are to be made anew");
        let (color, depth) = (window.color_view(SIZE.0, SIZE.1), window.depth_view(SIZE.0, SIZE.1));
        assert!(color.texture().usage().contains(let_go));
        assert_eq!(depth.texture().usage().contains(let_go), own, "corners are shaded from the depth by the engine's light");
        window.draw(&world, SIZE, &color, Some(&out), None, &depth);
        assert!(!window.fit(&world));
    }
    // with one sample nothing is drawn into the many, which are one pixel; and a change of samples
    // leaves on the card what of the world is there
    let on_card = |r: &Renderer| (r.meshes.iter().filter(|m| m.buffers.is_some()).count(), r.pictures.len(), r.bound.is_some());
    let before = on_card(&window);
    world.quality.msaa = 1;
    assert!(window.fit(&world) && window.samples == 1 && window.color_view(SIZE.0, SIZE.1).texture().width() == 1);
    assert!(on_card(&window) == before && before.0 >= 5 && before.1 == 3 && before.2, "{before:?}");
    let (color, depth) = (window.color_view(SIZE.0, SIZE.1), window.depth_view(SIZE.0, SIZE.1));
    window.draw(&world, SIZE, &color, Some(&out), None, &depth);
}

/// A scene by a game's own light: a picture with holes and one without, a surface that shines and
/// glows, a plain colour, a tint, leaves, and a fin with a bone that waves.
fn lean_scene(relief: bool) -> World {
    let mut world = seen_flat();
    world.light = Some(Light {
        sun: Vec3::new(0.4, 0.5, 1.0),
        sun_color: [0.7, 0.6, 0.5],
        ambient: [0.15, 0.2, 0.25],
        fill: Vec3::new(-1.0, 0.2, 0.5),
        fill_color: [0.1, 0.2, 0.3],
        rim: [0.3, 0.3, 0.2],
        fog: [0.2, 0.4, 0.6],
        fog_density: 0.02,
        caustics: 0.5,
        caustics_size: 2.0,
        ..Light::default()
    });
    let mut picture = image::RgbaImage::from_fn(8, 8, |x, y| image::Rgba([200, 30 * x as u8, 30 * y as u8, 255]));
    let mut materials = vec![world.add_material(picture.clone())];
    picture.put_pixel(3, 3, image::Rgba([0, 0, 0, 0]));
    materials.push(world.add_material(picture));
    materials.push(world.add_surface(crate::Surface { rough: 0.3, metal: 0.5, glow: [0.0, 0.1, 0.0], soiled: 0.0 }));
    if relief {
        // a relief that is flat, which the long way reads and the short one never has to
        for &m in &materials {
            world.materials[m].normal = Some(crate::world::Picture::new(|| Some(image::RgbaImage::from_pixel(1, 1, image::Rgba([128, 128, 255, 255])))));
        }
    }
    for (i, material) in materials.into_iter().map(Some).chain([None]).enumerate() {
        let mut ball = Mesh::capsule(0.5, 0.8, [0.9, 0.8, 0.7]);
        ball.material = material;
        let ball = world.add_mesh(ball);
        world.add_static(&format!("ball{i}"), ball, Mat4::from_translation(Vec3::new(-6.0 + 2.5 * i as f32, 1.5, 0.0)), None);
    }
    world.set_tint("ball0", [0.5, 1.0, 1.0, 1.0]);
    world.set_glow("ball3", 0.3);
    world.set_look("ball1", Look::Foliage);
    let mut fin = Mesh::card(Vec2::new(2.0, 1.0), [1.0, 0.9, 0.8], None).waving(Vec3::X, Vec3::Y);
    fin.material = Some(0);
    let bones = vec![crate::Bone { name: "root".into(), parent: None, rest: Vec3::ZERO }];
    let skin = crate::Skin::new(&mut world, bones, fin, vec![([0; 4], [1.0, 0.0, 0.0, 0.0]); 4]);
    world.add_static("fin", skin.mesh, Mat4::from_translation(Vec3::new(-4.0, -2.5, 0.0)), None);
    skin.bend(&mut world, "fin", &[Mat4::from_rotation_z(0.2)]);
    world.set_wave("fin", 1.0, 0.3, 2.0);
    world
}

#[test]
#[ignore = "needs a graphics card: cargo test --release -- --ignored"]
fn the_short_way_of_drawing_by_a_games_own_light_gives_what_the_long_way_does() {
    let (short, long) = (lean_scene(false), lean_scene(true));
    let mut renderer = Renderer::offscreen();
    let lean = renderer.capture(&short, SIZE.0, SIZE.1);
    assert!(renderer.own_pipelines.is_some() && renderer.pictures.iter().all(|p| p.2), "none has a relief");
    let mut renderer = Renderer::offscreen();
    let full = renderer.capture(&long, SIZE.0, SIZE.1);
    assert!(renderer.pictures.iter().all(|p| !p.2), "each has a relief too");
    assert_eq!(lean.ids, full.ids, "the same things in the same pixels");
    let drawn = lean.ids.iter().filter(|&&id| id != 0).count();
    assert!(drawn > 4000 && (1..=5).all(|id| lean.ids.contains(&id)), "{drawn} pixels of things");
    let worst = lean.rgba.iter().zip(&full.rgba).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(worst <= Some(2), "a colour is {worst:?} of 255 off");
}
