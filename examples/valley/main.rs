//! Farpost's valley on Wayfire Engine: the same ground, from the same seeds as farpost/world.gd.

use std::path::PathBuf;

use fastnoise_lite::{FastNoiseLite, FractalType, NoiseType};
use wayfire_engine::math::{Vec2, Vec3};
use wayfire_engine::{Terrain, World};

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

fn main() {
    let valley = Valley::new();
    let mut world = World::new();
    world.set_terrain(Terrain::from_fn(CELLS, CELL, |x, z| valley.height(x, z)));
    let half = CELLS as f32 * CELL * 0.5;
    world.add_decor("water", Vec3::new(0.0, -0.05, 0.0), Vec3::new(half, 0.05, half), [0.03, 0.12, 0.18]);

    // Birch Cottage is at the first site; you start 11 m short of it, facing it.
    let home = valley.sites[0];
    let ground = |world: &World, x: f32, z: f32| world.height_at(x, z).unwrap_or(0.0);
    let wood = [0.30, 0.16, 0.06];
    for (i, (dx, level)) in [(-0.8, 0), (0.0, 0), (0.8, 0), (-0.4, 1), (0.4, 1), (0.0, 2)].into_iter().enumerate() {
        let (x, z) = (home.x + dx, home.z - 6.0);
        let y = ground(&world, x, z) + 0.37 + level as f32 * 0.72;
        world.add_box(&format!("crate{i}"), Vec3::new(x, y, z), Vec3::splat(0.35), wood, true);
    }
    let (x, z) = (home.x + 2.0, home.z - 6.0);
    world.add_ball("ball", Vec3::new(x, ground(&world, x, z) + 0.5, z), 0.4, [0.05, 0.2, 0.5]);
    let (x, z) = (home.x, home.z);
    world.add_box("wall", Vec3::new(x, ground(&world, x, z) + 1.2, z), Vec3::new(3.0, 1.3, 0.2), [0.35, 0.33, 0.3], false);
    let start = home + Vec3::new(0.0, 0.0, -11.0);
    world.add_player(Vec3::new(start.x, ground(&world, start.x, start.z), start.z), 0.0);

    // Ground textures from polyhaven.com (CC0).
    let pictures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/valley/textures");
    world.textures = Some(["moss", "rock", "sand", "snow"].map(|n| pictures.join(format!("{n}_color.jpg"))));
    wayfire_engine::run(world);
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
