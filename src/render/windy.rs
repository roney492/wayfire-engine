//! Checks of what the wind does to grass and trees (`wind.wgsl`): the shader's own functions, asked by a small
//! program on the card for the places they give, and a picture. So they need a graphics card.

use rapier3d::glamx::{Mat4, Vec2, Vec3};

use super::{Renderer, Uniforms, buffer, scene_code};
use crate::{Batch, Look, Mesh, Sways, World};

/// A corner to be moved: where it is, where its plant stands, and how that gives; for a blade the first of those is
/// how far up it the corner is, and the last is below 0.
#[derive(Clone, Copy)]
struct Asked {
    at: Vec3,
    root: Vec3,
    gives: Vec3,
}

fn blade(at: Vec3, root: Vec3, up: f32) -> Asked {
    Asked { at, root, gives: Vec3::new(up, 0.0, -1.0) }
}

fn tree(at: Vec3, root: Vec3, how: Sways) -> Asked {
    Asked { at, root, gives: Vec3::new(how.bend / how.tall, how.boughs, how.leaves) }
}

/// Where the wind takes each, so many seconds in, as the shader has it.
fn moved(r: &Renderer, world: &World, seconds: f32, asked: &[Asked]) -> Vec<Vec3> {
    let code = scene_code(1)
        + "
@group(0) @binding(40) var<storage, read_write> corners_asked: array<array<vec4f, 3>>;
@compute @workgroup_size(1)
fn ask(@builtin(global_invocation_id) id: vec3u) {
    let q = corners_asked[id.x];
    if q[2].z < 0.0 {
        corners_asked[id.x][0] = vec4f(blade_blown(q[0].xyz, q[1].xyz, q[2].x, vec3f(0.0)), 1.0);
    } else {
        corners_asked[id.x][0] = vec4f(plant_blown(q[0].xyz, q[1].xyz, q[0].xyz - q[1].xyz, vec3f(0.3, 2.0, 0.1), q[2].xyz), 1.0);
    }
}";
    let module = r.device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(code.into()) });
    let pipeline = r.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: None,
        layout: None,
        module: &module,
        entry_point: Some("ask"),
        compilation_options: Default::default(),
        cache: None,
    });
    let mut told: Uniforms = bytemuck::Zeroable::zeroed();
    told.wind = world.wind_told();
    told.sun[3] = seconds;
    let frame = buffer(&r.device, size_of::<Uniforms>() as u64, wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
    r.queue.write_buffer(&frame, 0, bytemuck::bytes_of(&told));
    let of: Vec<[f32; 12]> = asked
        .iter()
        .map(|a| {
            let [p, q, g] = [a.at, a.root, a.gives].map(|v| v.extend(0.0).to_array());
            std::array::from_fn(|i| [p, q, g][i / 4][i % 4])
        })
        .collect();
    let bytes: &[u8] = bytemuck::cast_slice(&of);
    let usage = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC;
    let there = buffer(&r.device, bytes.len() as u64, usage);
    r.queue.write_buffer(&there, 0, bytes);
    let back = buffer(&r.device, bytes.len() as u64, wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
    let group = r.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[(0, &frame), (40, &there)].map(|(binding, of)| wgpu::BindGroupEntry { binding, resource: of.as_entire_binding() }),
    });
    let mut encoder = r.device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(of.len() as u32, 1, 1);
    }
    encoder.copy_buffer_to_buffer(&there, 0, &back, 0, bytes.len() as u64);
    r.queue.submit([encoder.finish()]);
    back.slice(..).map_async(wgpu::MapMode::Read, |_| ());
    r.device.poll(wgpu::PollType::wait_indefinitely()).expect("the graphics device stopped");
    let read = back.slice(..).get_mapped_range().expect("read back");
    let out: &[[f32; 12]] = bytemuck::cast_slice(&read);
    out.iter().map(|v| Vec3::new(v[0], v[1], v[2])).collect()
}

fn windy(wind: Vec2) -> World {
    let mut world = World::new();
    world.weather.wind = wind;
    world
}

/// Roots a few metres apart, about the middle of the world and far from it.
fn roots() -> impl Iterator<Item = Vec3> {
    (0..40).map(|i| Vec3::new(i as f32 * 3.7 - 400.0, 2.0, i as f32 * 5.1))
}

#[test]
#[ignore = "needs a graphics card: cargo test --release -- --ignored"]
fn grass_bends_from_its_root_along_a_curve_and_keeps_its_length() {
    let r = Renderer::offscreen();
    let ups = [0.0, 0.25, 0.5, 0.75, 1.0];
    let asked: Vec<Asked> = roots().flat_map(|root| ups.map(|up| blade(root + Vec3::Y * 0.4 * up, root, up))).collect();
    let still = moved(&r, &windy(Vec2::ZERO), 3.0, &asked);
    assert!(still.iter().zip(&asked).all(|(p, a)| *p == a.at), "it moves in still air");
    let mut furthest = 0.0f32;
    for (wind, seconds) in [(Vec2::new(0.4, 0.2), 1.0), (Vec2::new(-9.0, 4.0), 7.3)] {
        let there = moved(&r, &windy(wind), seconds, &asked);
        for (blade, was) in there.chunks(5).zip(asked.chunks(5)) {
            assert_eq!(blade[0], was[0].at, "the root moved");
            // (straight lines from point to point are a little shorter than the curve)
            let long: f32 = blade.windows(2).map(|w| w[0].distance(w[1])).sum();
            assert!((long / 0.4 - 1.0).abs() < 0.04, "{long} m long, and 0.4 without wind");
            // over the wind's way, each part leaning further than the one under it
            let along: Vec<f32> = blade.windows(2).map(|w| (w[1] - w[0]).with_y(0.0).dot(Vec3::new(wind.x, 0.0, wind.y).normalize())).collect();
            assert!(along.windows(2).all(|w| w[1] > w[0] * 1.2) && along[0] > 0.0, "no curve: {along:?}");
            furthest = furthest.max((blade[4] - was[4].at).with_y(0.0).length());
        }
    }
    assert!(furthest > 0.15 && furthest < 0.36, "a gale takes a tip {furthest} m");
}

#[test]
#[ignore = "needs a graphics card: cargo test --release -- --ignored"]
fn a_crown_sways_and_its_trunk_hardly_does_and_calm_air_moves_neither() {
    let r = Renderer::offscreen();
    let asked: Vec<Asked> = roots()
        .flat_map(|root| [0.0, 1.5, 5.0, 10.0].map(|high| tree(root + Vec3::Y * high, root, Sways::TREE.wood())))
        .collect();
    let gone = |wind: Vec2, seconds: f32| -> [f32; 4] {
        let there = moved(&r, &windy(wind), seconds, &asked);
        std::array::from_fn(|k| (0..40).map(|i| there[i * 4 + k].distance(asked[i * 4 + k].at)).fold(0.0, f32::max))
    };
    assert_eq!(gone(Vec2::ZERO, 5.0), [0.0; 4]);
    let (breeze, gale) = (gone(Vec2::X * 0.5, 5.0), gone(Vec2::X * 9.0, 5.0));
    assert!(gale[0] == 0.0 && gale[1] < 0.04 && gale[2] < gale[3] * 0.35 && (0.5..1.4).contains(&gale[3]), "{gale:?}");
    assert!(breeze[3] > 0.05 && breeze[3] < gale[3] * 0.6, "{breeze:?} and {gale:?}");
    // a leaf flutters about the wood it is on, and does not leave it
    let root = Vec3::new(5.0, 0.0, 9.0);
    let bough = root + Vec3::new(2.5, 6.0, 1.0);
    let mut off: Vec<Vec3> = Vec::new();
    for k in 0..30 {
        let there = moved(&r, &windy(Vec2::X * 3.0), k as f32 * 0.1, &[tree(bough, root, Sways::TREE), tree(bough, root, Sways::TREE.wood())]);
        off.push(there[0] - there[1]);
    }
    let furthest = off.iter().map(|v| v.length()).fold(0.0, f32::max);
    assert!(furthest > 0.01 && furthest < 0.12, "{furthest}");
    let turns = off.windows(2).filter(|w| w[0].y * w[1].y < 0.0).count();
    assert!((4..=9).contains(&turns), "{turns} times over in 3 seconds");
}

#[test]
#[ignore = "needs a graphics card: cargo test --release -- --ignored"]
fn a_gust_travels_down_the_wind() {
    let r = Renderer::offscreen();
    // tips of grass every metre along the wind; the middle of many rows, for each tuft has its own time besides
    let way = Vec3::new(0.8, 0.0, 0.6);
    let asked: Vec<Asked> = (0..160)
        .flat_map(|i| (0..6).map(move |j| (i, j)))
        .map(|(i, j)| {
            let root = way * i as f32 + way.cross(Vec3::Y) * j as f32 * 0.37;
            blade(root + Vec3::Y * 0.4, root, 1.0)
        })
        .collect();
    let mut world = windy(Vec2::new(0.8, 0.6) * 3.0);
    let mut lean = |seconds: f32| -> Vec<f32> {
        let there = moved(&r, &world, seconds, &asked);
        (0..60 * seconds as usize).for_each(|_| world.carry_gusts());
        there.chunks(6).zip(asked.chunks(6)).map(|(p, a)| p.iter().zip(a).map(|(p, a)| (*p - a.at).dot(way)).sum::<f32>() / 6.0).collect()
    };
    // (the time that each tuft goes by is let stand still)
    let (_, before, after) = (lean(1.0), lean(1.0), lean(1.0));
    let alike = |by: usize| -> f32 { (0..100).map(|i| (before[i] - after[i + by]).abs()).sum() };
    let by = (0..50).min_by(|&a, &b| alike(a).total_cmp(&alike(b))).unwrap();
    // 4 metres a second and twice the wind's 3
    assert!((9..=11).contains(&by), "{by} metres in a second");
    let (low, high) = after.iter().fold((f32::MAX, 0.0f32), |(l, h), &v| (l.min(v), h.max(v)));
    assert!(high > low * 2.0, "bands: {low} to {high}");
}

/// The batch that was asked sways, in the picture and in the sun's, and one beside it of another name does not.
#[test]
#[ignore = "needs a graphics card: cargo test --release -- --ignored"]
fn only_what_is_asked_to_sways_and_its_shadow_goes_with_it() {
    let mut world = World::new();
    world.hour = Some(12.0);
    world.add_box("floor", Vec3::new(0.0, -0.5, 0.0), Vec3::new(20.0, 0.5, 20.0), [0.6; 3], false);
    let mesh = world.add_mesh(Mesh::cuboid(Vec3::new(0.15, 3.0, 0.15), [0.1, 0.3, 0.1]));
    for (name, x) in [("tree", -2.5), ("post", 2.5)] {
        let instances = vec![Mat4::from_translation(Vec3::new(x, 0.0, 0.0))];
        world.add_batch(Batch { name: name.into(), levels: vec![(mesh, 100.0)], instances, look: Look::Plain, shadows: true });
    }
    world.sways("tree", Sways { tall: 3.0, bend: 0.7, boughs: 0.0, leaves: 0.0 });
    world.camera.fixed = Some((Vec3::new(0.0, 9.0, -9.0), Vec3::new(0.0, 0.5, 0.0)));
    let mut r = Renderer::offscreen();
    let calm = r.capture(&world, 480, 270);
    world.weather.wind = Vec2::X * 8.0;
    // (as hard as it blows there in some seconds of gusts)
    let windy = (0..10)
        .map(|_| {
            (0..20).for_each(|_| world.carry_gusts());
            r.capture(&world, 480, 270)
        })
        .max_by_key(|f| f.ids.iter().zip(&calm.ids).filter(|(a, b)| a != b).count())
        .unwrap();
    // pixels of the two halves that changed: of the floor, by the shadows, and of the things (ids 2 and 3)
    let mut changed = [[0; 2]; 2];
    for i in 0..calm.ids.len() {
        let light = |f: &super::Frame| f.rgba[4 * i..4 * i + 3].iter().map(|&v| i32::from(v)).sum::<i32>();
        let half = usize::from(i % 480 >= 240);
        if calm.ids[i] == 1 && windy.ids[i] == 1 {
            changed[half][0] += usize::from((light(&calm) - light(&windy)).abs() > 60);
        } else {
            changed[half][1] += usize::from(calm.ids[i] != windy.ids[i]);
        }
    }
    let [sways, stands] = if changed[0][1] > changed[1][1] { changed } else { [changed[1], changed[0]] };
    assert!(sways[0] > 60 && sways[1] > 200, "{changed:?}");
    assert!(stands[0] < 10 && stands[1] == 0, "{changed:?}");
}
