//! Farpost's valley on Wayfire Engine: the same ground, from the same seeds as farpost/world.gd.

mod flora;
mod hiker;
mod rogue;
mod sounds;

use std::path::{Path, PathBuf};

use fastnoise_lite::{FastNoiseLite, FractalType, NoiseType};
use wayfire_engine::math::{Mat4, Quat, Vec2, Vec3};
use wayfire_engine::{ColliderBuilder, DT, Front, Mesh, Pose, SharedShape, Terrain, Vertex, World, load_model};

const CELLS: usize = 512;
const CELL: f32 = 2.0;
const SITES: [[f32; 2]; 5] = [[-200.0, 150.0], [-70.0, -310.0], [300.0, -130.0], [220.0, 300.0], [-350.0, -160.0]];
const POOLS: [f64; 3] = [-150.0, 80.0, 250.0];

/// Godot's FastNoiseLite defaults.
fn noise(seed: i32, frequency: f32) -> FastNoiseLite {
    let mut n = FastNoiseLite::with_seed(seed);
    n.set_noise_type(Some(NoiseType::OpenSimplex2S));
    n.set_fractal_type(Some(FractalType::FBm));
    n.set_fractal_octaves(Some(5));
    n.set_frequency(Some(frequency));
    n
}

fn smoothstep(from: f64, to: f64, x: f64) -> f64 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

struct Valley {
    hills: FastNoiseLite,
    ridges: FastNoiseLite,
    sites: Vec<Vec3>,
}

impl Valley {
    fn new() -> Valley {
        let mut valley = Valley { hills: noise(7, 0.0055), ridges: noise(21, 0.003), sites: Vec::new() };
        valley.sites = SITES
            .iter()
            .map(|&[x, z]| Vec3::new(x, valley.raw(x, z).max(1.5) as f32, z))
            .collect();
        valley
    }

    fn river(z: f64) -> f64 {
        (z * 0.008).sin() * 90.0 + (z * 0.023).sin() * 22.0
    }

    fn raw(&self, x: f32, z: f32) -> f64 {
        let mut h = 8.0 + self.hills.get_noise_2d(x, z) as f64 * 26.0;
        h += (self.ridges.get_noise_2d(x, z) as f64).max(0.0).powf(1.5) * 110.0;
        let (x, z) = (x as f64, z as f64);
        h = lerp(-1.1, h, smoothstep(7.0, 60.0, (x - Self::river(z)).abs()));
        h + smoothstep(0.82, 1.0, x.abs().max(z.abs()) / (CELLS as f64 * CELL as f64 * 0.5)) * 90.0
    }

    fn height(&self, x: f32, z: f32) -> f32 {
        let mut h = self.raw(x, z);
        let river = Self::river(z as f64);
        if h <= -0.95 {
            let pool = POOLS.iter().fold(0.0f64, |p, at| p.max(smoothstep(50.0, 25.0, (z as f64 - at).abs())));
            h -= 1.7 * pool * smoothstep(-0.95, -1.1, h) * smoothstep(16.0, 7.0, (x as f64 - river).abs());
        }
        for site in &self.sites {
            let d = Vec2::new(x - site.x, z - site.z).length();
            if d < 22.0 {
                h = lerp(site.y as f64, h, smoothstep(7.0, 22.0, d as f64));
            }
        }
        h as f32
    }
}

fn textured_box(world: &mut World, half: Vec3, tint: [f32; 3], picture: Option<usize>) -> usize {
    let mut mesh = Mesh::cuboid(half, tint);
    mesh.material = picture;
    world.add_mesh(mesh)
}

/// Birch Cottage: its door wall is where `at` says, and it runs away along +Z.
fn cabin(world: &mut World, assets: &Path, at: Vec3) {
    let mut material = |name: &str| Some(world.add_material_file(assets.join(format!("house/{name}_color.jpg"))));
    let (wood, roof, stone) = (material("wall_wood"), material("roof"), material("stone"));
    let white = [1.0; 3];

    let solid = |world: &mut World, name: &str, offset: Vec3, half: Vec3, turn: Quat, picture| {
        let mesh = textured_box(world, half, white, picture);
        let place = at + offset;
        let shape = SharedShape::cuboid(half.x, half.y, half.z);
        let model = Mat4::from_rotation_translation(turn, place);
        world.add_static(name, mesh, model, Some((shape, Pose::from_parts(place, turn))));
    };
    let level = Quat::IDENTITY;
    solid(world, "wall", Vec3::new(0.0, 1.3, 0.0), Vec3::new(3.0, 1.3, 0.2), level, wood);
    solid(world, "back_wall", Vec3::new(0.0, 1.3, 4.6), Vec3::new(3.0, 1.3, 0.2), level, wood);
    solid(world, "left_wall", Vec3::new(-2.8, 1.3, 2.3), Vec3::new(0.2, 1.3, 2.1), level, wood);
    solid(world, "right_wall", Vec3::new(2.8, 1.3, 2.3), Vec3::new(0.2, 1.3, 2.1), level, wood);
    solid(world, "chimney", Vec3::new(3.35, 2.3, 2.3), Vec3::new(0.35, 2.3, 0.5), level, stone);
    // two slopes from the eaves to the ridge
    let (run, rise) = (2.9f32, 1.75f32);
    let slope = (rise / run).atan();
    for (name, z, angle) in [("roof_front", 0.85, -slope), ("roof_back", 3.75, slope)] {
        let half = Vec3::new(3.3, 0.07, run.hypot(rise) * 0.5);
        solid(world, name, Vec3::new(0.0, 3.45, z), half, Quat::from_rotation_x(angle), roof);
    }

    // the triangles under the roof at both ends
    for (name, x) in [("left_gable", -3.0f32), ("right_gable", 3.0)] {
        let corner = |y: f32, z: f32| Vertex {
            pos: [x, y, z],
            normal: [x.signum(), 0.0, 0.0],
            color: white,
            uv: [z * 0.5, -y * 0.5],
        };
        let corners = vec![corner(2.6, -0.2), corner(2.6, 4.8), corner(4.2, 2.3)];
        let mesh = world.add_mesh(Mesh::new(corners, vec![0, 1, 2], wood));
        world.add_static(name, mesh, Mat4::from_translation(at), None);
    }

    // door and window sit on the wall's face, thinner than a clip that could be seen
    let flat = |world: &mut World, name: &str, offset: Vec3, half: Vec3, tint, picture| {
        let mesh = textured_box(world, half, tint, picture);
        world.add_static(name, mesh, Mat4::from_translation(at + offset), None);
    };
    flat(world, "door", Vec3::new(1.6, 1.0, -0.2), Vec3::new(0.5, 1.0, 0.025), [0.3, 0.2, 0.14], wood);
    flat(world, "window_frame", Vec3::new(-1.5, 1.45, -0.2), Vec3::new(0.62, 0.52, 0.015), [1.8, 1.7, 1.5], wood);
    flat(world, "window", Vec3::new(-1.5, 1.45, -0.205), Vec3::new(0.52, 0.42, 0.018), [0.03, 0.05, 0.07], None);
}

/// A model with one mesh, moved so that its middle is at the origin, ready to be a prop.
fn prop_model(world: &mut World, assets: &Path, name: &str) -> Option<(usize, Vec3)> {
    let path = assets.join(format!("models/{name}/{name}.gltf"));
    let mesh = match load_model(world, &path) {
        Ok(meshes) => *meshes.first()?,
        Err(e) => {
            eprintln!("cannot load {}: {e}", path.display());
            return None;
        }
    };
    let mut vertices = world.mesh(mesh).vertices.clone();
    let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
    for v in &vertices {
        low = low.min(Vec3::from_array(v.pos));
        high = high.max(Vec3::from_array(v.pos));
    }
    let middle = (low + high) * 0.5;
    for v in &mut vertices {
        v.pos = (Vec3::from_array(v.pos) - middle).to_array();
    }
    world.set_vertices(mesh, vertices);
    Some((mesh, (high - low) * 0.5))
}

/// Things to run into on the way to the door.
fn props(world: &mut World, assets: &Path, home: Vec3) {
    let ground = |world: &World, x: f32, z: f32| world.height_at(x, z).unwrap_or(0.0);
    let wood = Some(world.add_material_file(assets.join("house/wall_wood_color.jpg")));
    for (i, (dx, level)) in [(-0.8, 0), (0.0, 0), (0.8, 0), (-0.4, 1), (0.4, 1), (0.0, 2)].into_iter().enumerate() {
        let (x, z) = (home.x + dx, home.z - 6.0);
        let y = ground(world, x, z) + 0.37 + level as f32 * 0.72;
        let mesh = textured_box(world, Vec3::splat(0.35), [1.0; 3], wood);
        let shape = ColliderBuilder::cuboid(0.35, 0.35, 0.35).density(120.0);
        world.add_prop(&format!("crate{i}"), mesh, Vec3::new(x, y, z), shape);
    }
    if let Some((mesh, half)) = prop_model(world, assets, "Barrel_01") {
        for (i, (dx, dz)) in [(2.0, -6.0), (-2.1, -4.6), (-2.6, -1.0)].into_iter().enumerate() {
            let (x, z) = (home.x + dx, home.z + dz);
            let at = Vec3::new(x, ground(world, x, z) + half.y + 0.02, z);
            let shape = ColliderBuilder::cylinder(half.y, half.x).density(90.0);
            world.add_prop(&format!("barrel{i}"), mesh, at, shape);
        }
    }
    if let Some((mesh, half)) = prop_model(world, assets, "wooden_stool_01") {
        let (x, z) = (home.x - 1.5, home.z - 0.75);
        let at = Vec3::new(x, ground(world, x, z) + half.y + 0.02, z);
        world.add_prop("stool", mesh, at, ColliderBuilder::cuboid(half.x, half.y, half.z).density(200.0));
    }
}

const CREDIT: &str = "Made with \u{2665} by Roney Dsilva";

/// The folder that holds `assets` and `textures`, and whether it is a download's: beside the program
/// if they are there, else this one in the source.
fn files() -> (PathBuf, bool) {
    let beside = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.to_path_buf()));
    match beside.filter(|at| at.join("assets/sky.hdr").is_file()) {
        Some(at) => (at, true),
        None => (Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/valley"), false),
    }
}

/// This demo's author, at the foot of the screen while its first ten seconds go by.
fn credit(world: &mut World) {
    world.on_step(|world| {
        let left = 10.0 - world.frame() as f32 * DT;
        if left <= 0.0 {
            return;
        }
        let wide = world.text_size(CREDIT, 22.0).x;
        let at = Vec2::new((world.screen().x - wide) * 0.5, world.screen().y - 46.0);
        world.draw_text(CREDIT, at + Vec2::splat(1.5), 22.0, [0.0, 0.0, 0.0, 0.7 * left.min(1.0)]);
        world.draw_text(CREDIT, at, 22.0, [1.0, 1.0, 1.0, left.min(1.0)]);
    });
}

fn main() {
    // made behind the splash, which moves while it is
    wayfire_engine::run_with(Front { note: CREDIT.into(), ..Front::default() }, build);
}

fn build() -> World {
    let valley = Valley::new();
    let mut world = World::new();
    world.set_terrain(Terrain::from_fn(CELLS, CELL, |x, z| valley.height(x, z)));
    world.add_water(0.0, CELLS as f32 * CELL * 0.5);

    // Pictures and models from polyhaven.com (CC0).
    let (here, download) = files();
    let (textures, assets) = (here.join("textures"), here.join("assets"));
    let ground_set = |kind: &str| ["moss", "rock", "sand", "snow"].map(|n| textures.join(format!("{n}_{kind}.jpg")));
    world.textures = Some(ground_set("color"));
    world.normals = Some(ground_set("normal"));
    world.sky = Some(assets.join("sky.hdr"));

    // Birch Cottage is at the first site; you start 11 m short of it, facing it.
    let home = valley.sites[0];
    cabin(&mut world, &assets, home);
    props(&mut world, &assets, home);
    let trees = flora::add(&mut world, &valley.sites, &assets);
    let start = home + Vec3::new(0.0, 0.0, -11.0);
    let feet = world.height_at(start.x, start.z).unwrap_or(0.0);
    world.add_player(Vec3::new(start.x, feet, start.z), 0.0);
    hiker::add(&mut world, &assets, download);
    sounds::add(&mut world, &assets, &trees, home + Vec3::new(1.6, 1.0, -0.2));
    credit(&mut world);
    world
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reference is printed by Farpost's own world.gd running in Godot 4.6.3.
    #[test]
    fn ground_matches_farpost() {
        let valley = Valley::new();
        let mut checked = 0;
        for line in include_str!("godot_heights.txt").lines().filter(|l| l.starts_with("H ")) {
            let v: Vec<f32> = line[2..].split_whitespace().map(|w| w.parse().unwrap()).collect();
            let got = valley.height(v[0], v[1]);
            assert!((got - v[2]).abs() < 0.002, "at {},{}: {got}, Godot {}", v[0], v[1], v[2]);
            checked += 1;
        }
        assert_eq!(checked, 90);
    }
}
