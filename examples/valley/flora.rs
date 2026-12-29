//! Rocks, trees, bushes, ferns and grass, scattered by the rules of farpost/world.gd and forest.gd.

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::path::Path;

use wayfire_engine::math::{Mat4, Quat, Vec2, Vec3};
use wayfire_engine::{Batch, Grass, Look, Mesh, Pose, SharedShape, Sways, Vertex, World, load_model, simplified};

/// Half the side of the square that is planted.
const HALF: f32 = 435.0;

/// A seeded generator (splitmix64), so the valley is the same every time.
struct Rng(u64);

impl Rng {
    /// From 0 up to 1.
    fn f(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
        ((x ^ (x >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }

    fn range(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.f()
    }

    fn below(&mut self, n: usize) -> usize {
        (self.f() * n as f32) as usize % n
    }

    /// A point inside the ball of radius one.
    fn ball(&mut self) -> Vec3 {
        loop {
            let v = Vec3::new(self.range(-1.0, 1.0), self.range(-1.0, 1.0), self.range(-1.0, 1.0));
            if v.length_squared() <= 1.0 {
                return v;
            }
        }
    }

    /// A level direction.
    fn heading(&mut self) -> Vec3 {
        let a = self.f() * TAU;
        Vec3::new(a.cos(), 0.0, a.sin())
    }
}

/// Circles on the ground, filed by 8 m square, so that nothing grows through rocks and trunks.
#[derive(Default)]
struct Taken(HashMap<(i32, i32), Vec<Circle>>);

/// Where it is on the ground, and how wide.
type Circle = (f32, f32, f32);

fn square(v: f32) -> i32 {
    (v / 8.0).floor() as i32
}

impl Taken {
    /// `blocked` may ask with a margin of up to 2 m.
    fn add(&mut self, x: f32, z: f32, radius: f32) {
        let reach = radius + 2.0;
        for i in square(x - reach)..=square(x + reach) {
            for j in square(z - reach)..=square(z + reach) {
                self.0.entry((i, j)).or_default().push((x, z, radius));
            }
        }
    }

    fn blocked(&self, x: f32, z: f32, margin: f32) -> bool {
        let near = self.0.get(&(square(x), square(z)));
        near.is_some_and(|all| all.iter().any(|&(a, b, r)| (x - a).hypot(z - b) < r + margin))
    }
}

fn near(sites: &[Vec3], x: f32, z: f32, distance: f32) -> bool {
    sites.iter().any(|s| (x - s.x).hypot(z - s.z) < distance)
}

/// Spots in a ring round each home, where farpost's scatter leaves too little to see, without the
/// ones that would stand between the camera and the door at the start.
fn around(sites: &[Vec3], rng: &mut Rng, count: usize, from: f32, to: f32) -> Vec<(f32, f32)> {
    let mut spots = Vec::new();
    for (i, site) in sites.iter().enumerate() {
        for _ in 0..count {
            let p = *site + rng.heading() * rng.range(from, to);
            if i != 0 || (p.x - site.x).abs() > 5.0 || p.z > site.z - 9.0 {
                spots.push((p.x, p.z));
            }
        }
    }
    spots
}

/// Turns "up" to square with the ground at this spot, after a turn about it.
fn tilted(world: &World, x: f32, z: f32, turn: f32) -> Quat {
    let h = |x, z| world.height_at(x, z).unwrap_or(0.0);
    let normal = Vec3::new(h(x - 0.3, z) - h(x + 0.3, z), 0.6, h(x, z - 0.3) - h(x, z + 0.3)).normalize();
    Quat::from_rotation_arc(Vec3::Y, normal) * Quat::from_rotation_y(turn)
}

fn batch(world: &mut World, name: &str, levels: Vec<(usize, f32)>, instances: Vec<Mat4>, shadows: bool) {
    if !instances.is_empty() {
        let look = if matches!(name, "leaves" | "bush") { Look::Foliage } else { Look::Plain };
        world.add_batch(Batch { name: name.into(), levels, instances, look, shadows });
    }
}

// ---- scanned models ----

/// Each mesh of a model with its size, moved so that the origin is where it meets the ground:
/// under its middle, with `sink` of its height below.
fn variants(world: &mut World, assets: &Path, name: &str, sink: f32) -> Vec<(usize, Vec3)> {
    let path = assets.join(format!("models/{name}/{name}.gltf"));
    let meshes = load_model(world, &path).unwrap_or_else(|e| {
        eprintln!("cannot load {}: {e}", path.display());
        Vec::new()
    });
    meshes
        .into_iter()
        .map(|mesh| {
            let mut vertices = world.mesh(mesh).vertices.clone();
            let at = |v: &Vertex| Vec3::from_array(v.pos);
            let low = vertices.iter().map(at).fold(Vec3::MAX, Vec3::min);
            let high = vertices.iter().map(at).fold(Vec3::MIN, Vec3::max);
            let size = high - low;
            let foot = Vec3::new((low.x + high.x) * 0.5, low.y + size.y * sink, (low.z + high.z) * 0.5);
            for v in &mut vertices {
                v.pos = (at(v) - foot).to_array();
            }
            world.set_vertices(mesh, vertices);
            (mesh, size)
        })
        .collect()
}

/// The mesh with about so many triangles up to each distance.
fn levels(world: &mut World, mesh: usize, steps: &[(usize, f32)]) -> Vec<(usize, f32)> {
    steps
        .iter()
        .map(|&(triangles, reach)| {
            let ratio = triangles as f32 * 3.0 / world.mesh(mesh).indices.len() as f32;
            if ratio >= 1.0 {
                return (mesh, reach);
            }
            let light = simplified(world.mesh(mesh), ratio);
            (world.add_mesh(light), reach)
        })
        .collect()
}

/// Rocks of these models, solid: a hull for each variant and size, shared by all that have it.
struct Rocks {
    found: Vec<(Vec3, Vec<(usize, f32)>)>,
    placed: Vec<Vec<Mat4>>,
    hulls: HashMap<(usize, u32), SharedShape>,
    /// Sizes are rounded to this, so that hulls can be shared.
    step: f32,
}

impl Rocks {
    /// Each model is named with a tint, to bring the scans towards the grey of the cliffs.
    fn new(
        world: &mut World,
        assets: &Path,
        names: &[(&str, [f32; 3])],
        sink: f32,
        steps: &[(usize, f32)],
        step: f32,
    ) -> Rocks {
        let mut meshes = Vec::new();
        for &(name, tint) in names {
            for (mesh, size) in variants(world, assets, name, sink) {
                let mut vertices = world.mesh(mesh).vertices.clone();
                vertices.iter_mut().for_each(|v| v.color = tint);
                world.set_vertices(mesh, vertices);
                meshes.push((mesh, size));
            }
        }
        let found: Vec<_> = meshes.into_iter().map(|(mesh, size)| (size, levels(world, mesh, steps))).collect();
        let placed = found.iter().map(|_| Vec::new()).collect();
        Rocks { found, placed, hulls: HashMap::new(), step }
    }

    fn put(&mut self, world: &mut World, taken: &mut Taken, rng: &mut Rng, x: f32, z: f32, width: f32) {
        if self.found.is_empty() {
            return;
        }
        let i = rng.below(self.found.len());
        let (size, levels) = &self.found[i];
        let sized = (width / self.step).round().max(1.0);
        let scale = sized * self.step / size.x.max(size.z);
        let width = sized * self.step;
        let turn = Quat::from_rotation_y(rng.f() * TAU);
        // on a slope, down to the lower side, so that no edge hangs in the air
        let r = width * 0.3;
        let y = [(0.0, 0.0), (r, 0.0), (-r, 0.0), (0.0, r), (0.0, -r)]
            .iter()
            .filter_map(|(dx, dz)| world.height_at(x + dx, z + dz))
            .fold(f32::MAX, f32::min);
        let at = Vec3::new(x, y, z);
        let hull = self.hulls.entry((i, sized as u32)).or_insert_with(|| {
            let coarse = world.mesh(levels[1].0);
            let points: Vec<Vec3> = coarse.vertices.iter().map(|v| Vec3::from_array(v.pos) * scale).collect();
            SharedShape::convex_hull(&points).unwrap_or_else(|| SharedShape::ball(width * 0.3))
        });
        world.add_solid("rock", hull.clone(), Pose::from_parts(at, turn));
        taken.add(x, z, width * 0.45);
        self.placed[i].push(Mat4::from_scale_rotation_translation(Vec3::splat(scale), turn, at));
    }

    fn finish(self, world: &mut World, name: &str) {
        for ((_, levels), placed) in self.found.into_iter().zip(self.placed) {
            batch(world, name, levels, placed, true);
        }
    }
}

fn rocks(world: &mut World, assets: &Path, sites: &[Vec3], taken: &mut Taken) {
    let mut rng = Rng(1);
    let big = [("boulder_01", [0.8, 0.9, 1.05]), ("rock_07", [0.75, 0.86, 1.05]), ("rock_09", [1.0, 1.2, 1.6])];
    let mossy = [("rock_moss_set_01", [0.85, 1.0, 1.0]), ("rock_moss_set_02", [0.85, 1.0, 1.0])];
    let mut boulders = Rocks::new(world, assets, &big, 0.25, &[(5000, 30.0), (900, 100.0), (120, 320.0)], 0.25);
    let mut stones = Rocks::new(world, assets, &mossy, 0.2, &[(2000, 25.0), (500, 60.0), (100, 110.0)], 0.1);
    // the run from the start to the cabin door stays clear
    let home = sites[0];
    let in_the_way = |x: f32, z: f32, width: f32| {
        let along = z.clamp(home.z - 20.0, home.z);
        (x - home.x).hypot(z - along) < width * 0.75 + 1.5
    };
    let mut scatter = |world: &mut World, set: &mut Rocks, x: f32, z: f32, widths: (f32, f32), heights: (f32, f32)| {
        let width = widths.0 + (widths.1 - widths.0) * rng.f().powf(2.5); // mostly small, a few large
        let h = world.height_at(x, z).unwrap_or(0.0);
        let steep = world.level_at(x, z) < 0.7;
        if h < heights.0 || h > heights.1 || steep || near(sites, x, z, 10.5) || in_the_way(x, z, width) {
            return;
        }
        set.put(world, taken, &mut rng, x, z, width);
    };
    let mut spots = Rng(2);
    for _ in 0..900 {
        let (x, z) = (spots.range(-HALF, HALF), spots.range(-HALF, HALF));
        scatter(world, &mut boulders, x, z, (1.0, 4.5), (-0.8, 80.0));
    }
    for _ in 0..4000 {
        let (x, z) = (spots.range(-HALF, HALF), spots.range(-HALF, HALF));
        scatter(world, &mut stones, x, z, (0.3, 1.2), (-0.6, 70.0));
    }
    // more along both banks of the river
    for k in 0..1400 {
        let z = spots.range(-HALF, HALF);
        let side = if k % 2 == 0 { 1.0 } else { -1.0 };
        let x = crate::Valley::river(z as f64) as f32 + side * spots.range(6.0, 17.0);
        scatter(world, &mut stones, x, z, (0.3, 1.8), (-0.9, 4.0));
    }
    for (x, z) in around(sites, &mut spots, 14, 10.5, 19.0) {
        scatter(world, &mut stones, x, z, (0.4, 1.4), (-0.6, 70.0));
    }
    boulders.finish(world, "boulder");
    stones.finish(world, "mossy_rock");
}

// ---- meshes built here ----

#[derive(Default)]
struct Build {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

/// A square of leaves: its middle, its half sides, the way it is lit and its tint.
struct Card {
    at: Vec3,
    right: Vec3,
    up: Vec3,
    normal: Vec3,
    color: Vec3,
}

impl Build {
    fn point(&mut self, pos: Vec3, normal: Vec3, color: Vec3, uv: [f32; 2]) -> u32 {
        self.vertices.push(Vertex { pos: pos.to_array(), normal: normal.to_array(), color: color.to_array(), uv });
        self.vertices.len() as u32 - 1
    }

    /// The card's stem is at the middle of the edge that `up` points away from.
    fn card(&mut self, c: &Card, grow: f32) {
        // the engine turns the normal round on a back face, so the front must be the lit side
        let right = if c.right.cross(c.up).dot(c.normal) < 0.0 { -c.right } else { c.right } * grow;
        let up = c.up * grow;
        let a = self.point(c.at - right - up, c.normal, c.color, [0.0, 1.0]);
        self.point(c.at + right - up, c.normal, c.color, [1.0, 1.0]);
        self.point(c.at + right + up, c.normal, c.color, [1.0, 0.0]);
        self.point(c.at - right + up, c.normal, c.color, [0.0, 0.0]);
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| a + i));
    }

    /// A tube along `points`, wrapped in bark.
    fn tube(&mut self, points: &[Vec3], radii: &[f32], sides: u32, color: Vec3) {
        let start = self.vertices.len() as u32;
        let around = (TAU * radii[0] / 0.9).round().max(1.0);
        let mut run = 0.0;
        for (i, &p) in points.iter().enumerate() {
            let tangent = (points[(i + 1).min(points.len() - 1)] - points[i.saturating_sub(1)]).normalize();
            let side = if tangent.x.abs() < 0.9 { Vec3::X } else { Vec3::Z };
            let u = (side - tangent * side.dot(tangent)).normalize();
            let v = u.cross(tangent);
            if i > 0 {
                run += p.distance(points[i - 1]);
            }
            for j in 0..=sides {
                let a = TAU * j as f32 / sides as f32;
                let normal = u * a.cos() + v * a.sin();
                self.point(p + normal * radii[i], normal, color, [around * j as f32 / sides as f32, run / 1.1]);
            }
        }
        for i in 0..points.len() as u32 - 1 {
            for j in 0..sides {
                let a = start + i * (sides + 1) + j;
                let c = a + sides + 1;
                self.indices.extend([a, c, a + 1, a + 1, c, c + 1]);
            }
        }
    }

    fn add(self, world: &mut World, material: Option<usize>) -> usize {
        world.add_mesh(Mesh::new(self.vertices, self.indices, material))
    }
}

// ---- trees ----

#[derive(Clone, Copy, PartialEq)]
enum Species {
    Oak,
    Birch,
    Spruce,
    Pine,
}

/// One tree as lists: a trunk, limbs and leaf cards.
struct Shape {
    trunk: Vec<(Vec3, f32)>,
    limbs: Vec<(Vec<Vec3>, Vec<f32>)>,
    cards: Vec<Card>,
}

/// A loose bunch of cards round `at`, lit as part of the crown round `crown`.
fn clump(
    cards: &mut Vec<Card>,
    rng: &mut Rng,
    at: Vec3,
    spread: Vec3,
    (count, size): (usize, f32),
    (middle, radii): (Vec3, Vec3),
    tint: Vec3,
) {
    let shade = rng.range(0.85, 1.15);
    for _ in 0..count {
        let off = rng.ball() * spread;
        let place = at + off;
        let up = (Vec3::Y * 0.4 + off.normalize_or_zero() + rng.ball() * 0.7).normalize_or(Vec3::Y);
        let right = up.cross(rng.ball()).normalize_or(up.any_orthonormal_vector());
        let from_crown = (place - middle) / radii;
        let out = off.normalize_or_zero() * 0.7 + from_crown.normalize_or_zero() * 0.6;
        let normal = (out + Vec3::Y * 0.35).normalize();
        let depth = from_crown.length().min(1.0);
        let half = size * 0.5 * rng.range(0.75, 1.25);
        // the odd spray runs yellow
        let mood = Vec3::ONE.lerp(Vec3::new(1.5, 1.15, 0.7), rng.f().powi(4));
        let color = tint * mood * shade * (0.6 + 0.6 * depth * depth) * rng.range(0.85, 1.15);
        cards.push(Card { at: place, right: right * half, up: up * half, normal, color });
    }
}

fn shape(species: Species, rng: &mut Rng) -> Shape {
    let (height, radius) = match species {
        Species::Oak => (rng.range(7.6, 9.2), rng.range(0.24, 0.32)),
        Species::Birch => (rng.range(8.0, 10.5), rng.range(0.12, 0.16)),
        Species::Spruce => (rng.range(9.0, 13.0), rng.range(0.19, 0.27)),
        Species::Pine => (rng.range(9.5, 12.0), rng.range(0.2, 0.28)),
    };
    let top = match species {
        Species::Oak => 4.6,
        Species::Spruce => height - 0.3,
        _ => height - 1.6,
    };
    let lean = rng.heading() * rng.range(0.1, 0.6) * if species == Species::Spruce { 0.2 } else { 1.0 };
    // straight up to above head height
    let spine = |y: f32| lean * ((y - 2.2) / (top - 2.2)).clamp(0.0, 1.0).powi(2) + Vec3::Y * y;
    let trunk = [-0.5, 0.0, 0.15, 0.45, 1.0, 2.0, 3.2, 3.2 + (top - 3.2) * 0.5, top]
        .iter()
        .map(|&y| {
            let flare = 1.0 + 0.5 * (-f32::max(y, 0.0) * 6.0).exp();
            let taper = 1.0 - 0.66 * ((y - 1.0) / (top - 1.0)).clamp(0.0, 1.0);
            (spine(y), radius * flare * taper)
        })
        .collect();
    let mut tree = Shape { trunk, limbs: Vec::new(), cards: Vec::new() };
    let limb = |tree: &mut Shape, from: Vec3, to: Vec3, thick: f32| {
        let bend = from.lerp(to, 0.5) + Vec3::Y * from.distance(to) * 0.12;
        tree.limbs.push((vec![from, bend, to], vec![thick, thick * 0.65, 0.02]));
    };
    match species {
        Species::Oak | Species::Birch => {
            let oak = species == Species::Oak;
            let crown = if oak {
                (Vec3::new(0.0, height * 0.68, 0.0) + lean, Vec3::new(3.0, height * 0.32, 3.0))
            } else {
                (Vec3::new(0.0, height * 0.66, 0.0) + lean, Vec3::new(1.8, height * 0.34, 1.8))
            };
            let tint = if oak { Vec3::new(0.8, 0.92, 0.6) } else { Vec3::new(1.1, 1.18, 0.6) };
            let clumps = if oak { 24 } else { 20 };
            for i in 0..clumps {
                // most of them out at the edge of the crown, a few inside
                let way = rng.ball().normalize_or(Vec3::Y);
                let at = crown.0 + way * crown.1 * if i % 5 == 0 { rng.range(0.1, 0.4) } else { rng.range(0.6, 0.95) };
                let from = spine((at.y - 1.6).clamp(3.0, top));
                limb(&mut tree, from, at, radius * if oak { 0.3 } else { 0.22 });
                let (spread, count, size) = if oak { (0.85, 16, 1.15) } else { (0.6, 11, 0.95) };
                clump(&mut tree.cards, rng, at, Vec3::new(spread, spread * 0.75, spread), (count, size), crown, tint);
            }
        }
        Species::Pine => {
            let crown = (Vec3::new(0.0, height * 0.8, 0.0) + lean, Vec3::new(2.4, height * 0.24, 2.4));
            for i in 0..13 {
                let t = i as f32 / 12.0;
                let y = height * (0.6 + 0.4 * t);
                let out = rng.heading() * (2.1 * (1.0 - t * t) + 0.15);
                let at = spine(y.min(top)) + Vec3::Y * (y - top).max(0.0) + out;
                limb(&mut tree, spine((y - 0.6).min(top)), at, radius * 0.25);
                let tint = Vec3::new(1.0, 1.15, 0.75);
                clump(&mut tree.cards, rng, at, Vec3::new(0.8, 0.35, 0.8), (14, 1.1), crown, tint);
            }
        }
        Species::Spruce => {
            let mut y = 2.3;
            while y < height - 0.9 {
                let t = (y - 2.3) / (height - 3.2);
                let first = rng.f() * TAU;
                for i in 0..6 {
                    let a = first + i as f32 * TAU / 6.0 + rng.range(-0.25, 0.25);
                    let out = Vec3::new(a.cos(), 0.0, a.sin());
                    let reach = (2.3 + (0.55 - 2.3) * t) * rng.range(0.75, 1.2);
                    let axis = (out + Vec3::Y * rng.range(-0.38, -0.08)).normalize();
                    let side = out.cross(Vec3::Y);
                    let at = spine(y + rng.range(-0.15, 0.15)) + axis * reach * 0.5;
                    let color = Vec3::new(0.75, 1.0, 0.8) * rng.range(0.75, 1.15) * (1.0 + 0.25 * t);
                    let normal = (out * 0.65 + Vec3::Y * 0.75).normalize();
                    let roll = Quat::from_axis_angle(axis, rng.range(-0.45, 0.45));
                    let up = axis * reach * 0.6;
                    tree.cards.push(Card { at, right: roll * side * reach * 0.45, up, normal, color });
                    // and one on edge, so that the bough has depth seen from the side
                    let edge = Quat::from_axis_angle(axis, rng.range(1.1, 1.9)) * side * reach * 0.25;
                    tree.cards.push(Card { at: at - Vec3::Y * 0.1, right: edge, up, normal: out, color: color * 0.7 });
                }
                y += rng.range(0.42, 0.55);
            }
            for i in 0..3 {
                let right = Quat::from_rotation_y(i as f32 * TAU / 6.0) * Vec3::X * 0.55;
                let at = spine(top) + Vec3::Y * 0.1;
                let color = Vec3::new(0.85, 1.1, 0.85);
                tree.cards.push(Card { at, right, up: Vec3::Y * 1.0, normal: right.cross(Vec3::Y).normalize(), color });
            }
        }
    }
    tree
}

/// Bark and leaves of one tree, simpler the farther away it is drawn.
fn tree_meshes(
    world: &mut World,
    shape: &Shape,
    bark: Option<usize>,
    leaf: Option<usize>,
    tint: Vec3,
) -> [Vec<(usize, f32)>; 2] {
    let mut levels = [Vec::new(), Vec::new()];
    // (distance, sides of the trunk, every how many cards are kept, how much bigger they are)
    for (reach, sides, step, grow) in [(40.0, 10, 1, 1.0), (110.0, 6, 3, 1.6), (600.0, 4, 10, 2.6)] {
        let mut wood = Build::default();
        // every other ring is enough away from the camera
        let skip = if sides > 6 { 1 } else { 2 };
        let (points, radii): (Vec<Vec3>, Vec<f32>) = shape.trunk.iter().step_by(skip).copied().unzip();
        wood.tube(&points, &radii, sides, tint);
        if sides > 6 {
            for (points, radii) in &shape.limbs {
                wood.tube(points, radii, 4, tint);
            }
        }
        let mut crown = Build::default();
        for card in shape.cards.iter().step_by(step) {
            crown.card(card, grow);
        }
        levels[0].push((wood.add(world, bark), reach));
        levels[1].push((crown.add(world, leaf), reach));
    }
    levels
}

/// Plants the woods, and returns where the trees stand.
fn trees(world: &mut World, assets: &Path, sites: &[Vec3], taken: &mut Taken, leaf: Option<usize>) -> Vec<Vec3> {
    let mut picture = |name| Some(world.add_material_file(assets.join(name)));
    let (oak_bark, birch_bark, pine_bark) =
        (picture("bark/bark_brown_02_color.jpg"), picture("bark/birch_color.jpg"), picture("bark/pine_bark_color.jpg"));
    let (birch_leaf, needles) = (picture("veg/birch.png"), picture("veg/needles.png"));
    const SHAPES: usize = 2;
    let species = [
        (Species::Oak, oak_bark, leaf, Vec3::new(0.65, 0.61, 0.55)),
        (Species::Birch, birch_bark, birch_leaf, Vec3::new(0.85, 0.85, 0.8)),
        (Species::Spruce, pine_bark, needles, Vec3::new(0.4, 0.34, 0.3)),
        (Species::Pine, pine_bark, needles, Vec3::new(1.0, 0.65, 0.4)),
    ];
    let mut rng = Rng(12);
    let mut kinds = Vec::new(); // (levels of bark and leaves, radius of the trunk)
    for (species, bark, leaf, tint) in species {
        for _ in 0..SHAPES {
            let shape = shape(species, &mut rng);
            kinds.push((tree_meshes(world, &shape, bark, leaf, tint), shape.trunk[4].1));
        }
    }

    let (woods, mixed) = (crate::noise(11, 0.011), crate::noise(17, 0.012));
    let mut placed = vec![Vec::new(); kinds.len()];
    let mut solids: HashMap<(usize, u32), SharedShape> = HashMap::new();
    let mut apart = Taken::default();
    let mut feet = Vec::new();
    for _ in 0..55000 {
        let (x, z) = (rng.range(-HALF, HALF), rng.range(-HALF, HALF));
        let (chance, pick, turn) = (rng.f(), rng.f(), rng.f() * TAU);
        let sized = 6 + (rng.f().powf(1.3) * 7.0).round() as u32; // tenths, 0.6 to 1.3
        let size = sized as f32 * 0.1;
        let h = world.height_at(x, z).unwrap_or(0.0);
        if !(1.5..=42.0).contains(&h) || world.level_at(x, z) < 0.86 || near(sites, x, z, 19.0) {
            continue;
        }
        let wood = woods.get_noise_2d(x, z);
        let mut thick = if wood > -0.02 { 0.12 + wood * 2.5 } else { 0.035 };
        // the cottage stands in a clearing with a grove round it
        if near(&sites[..1], x, z, 55.0) {
            thick = f32::max(thick, 0.55);
        }
        if chance > thick {
            continue;
        }
        let uplands = h > 17.0 || mixed.get_noise_2d(x, z) > 0.05;
        let by_river = (x as f64 - crate::Valley::river(z as f64)).abs() < 40.0;
        let species = if uplands && !by_river {
            if pick < 0.65 { Species::Spruce } else { Species::Pine }
        } else if pick < if by_river { 0.4 } else { 0.7 } {
            Species::Oak
        } else {
            Species::Birch
        };
        if apart.blocked(x, z, 0.0) || taken.blocked(x, z, 0.8) {
            continue;
        }
        let kind = species as usize * SHAPES + rng.below(SHAPES);
        let at = Vec3::new(x, h - 0.05, z);
        let turn = Quat::from_rotation_y(turn);
        placed[kind].push(Mat4::from_scale_rotation_translation(Vec3::splat(size), turn, at));
        let radius = kinds[kind].1 * size * 1.15;
        let solid = solids.entry((kind, sized)).or_insert_with(|| SharedShape::cylinder(2.0, radius));
        world.add_solid("tree", solid.clone(), Pose::from_translation(at + Vec3::Y * 1.7));
        apart.add(x, z, 3.2);
        feet.push(at);
    }
    for &at in &feet {
        taken.add(at.x, at.z, 0.4);
    }
    for (([bark, leaves], _), placed) in kinds.into_iter().zip(placed) {
        batch(world, "trunk", bark, placed.clone(), true);
        batch(world, "leaves", leaves, placed, true);
    }
    feet
}

// ---- what grows under them ----

/// Shrubs of leaf sprays, thick under the trees and along their edges.
fn bushes(world: &mut World, sites: &[Vec3], taken: &Taken, feet: &[Vec3], leaf: Option<usize>) {
    let mut rng = Rng(17);
    let mut cards = Vec::new();
    for i in 0..7 {
        let at = rng.heading() * if i == 0 { 0.0 } else { 0.38 } + Vec3::Y * rng.range(0.25, 0.55);
        let crown = (Vec3::Y * 0.2, Vec3::new(0.7, 0.6, 0.7));
        clump(&mut cards, &mut rng, at, Vec3::new(0.3, 0.25, 0.3), (5, 0.55), crown, Vec3::new(0.75, 0.9, 0.6));
    }
    let levels: Vec<_> = [(30.0, 1, 1.0), (90.0, 4, 1.8)]
        .iter()
        .map(|&(reach, step, grow)| {
            let mut mesh = Build::default();
            for card in cards.iter().step_by(step) {
                mesh.card(card, grow);
            }
            (mesh.add(world, leaf), reach)
        })
        .collect();

    let woods = crate::noise(17, 0.018);
    let mut spots = Vec::new();
    for _ in 0..16000 {
        let (x, z) = (rng.range(-HALF, HALF), rng.range(-HALF, HALF));
        if woods.get_noise_2d(x, z) >= 0.18 || rng.f() < 0.03 {
            spots.push((x, z));
        }
    }
    for at in feet {
        if rng.f() < 0.45 {
            let p = *at + rng.heading() * rng.range(1.2, 3.0);
            spots.push((p.x, p.z));
        }
    }
    spots.extend(around(sites, &mut rng, 22, 13.0, 21.0));
    let mut placed = Vec::new();
    for (x, z) in spots {
        let size = rng.range(0.6, 1.35);
        let h = world.height_at(x, z).unwrap_or(0.0);
        let bare = near(sites, x, z, 13.0) || taken.blocked(x, z, 0.3);
        if !(1.2..=34.0).contains(&h) || world.level_at(x, z) < 0.86 || bare {
            continue;
        }
        let turn = tilted(world, x, z, rng.f() * TAU);
        placed.push(Mat4::from_scale_rotation_translation(Vec3::splat(size), turn, Vec3::new(x, h - 0.05, z)));
    }
    batch(world, "bush", levels, placed, true);
}

/// Ferns and sorrel, lying on the slope.
fn plants(world: &mut World, assets: &Path, sites: &[Vec3], taken: &Taken, feet: &[Vec3]) {
    let ferns = variants(world, assets, "fern_02", 0.05);
    // the sorrel file is a little patch of loose leaves and stems: drawn as one, it is a clump
    let parts = variants(world, assets, "shrub_sorrel_01", 0.0);
    let mut rng = Rng(23);
    let mut patch = Build::default();
    let mut picture = None;
    for &(part, _) in &parts {
        let mesh = world.mesh(part);
        picture = mesh.material;
        let offset = rng.heading() * rng.range(0.0, 0.11);
        let turn = Quat::from_rotation_y(rng.f() * TAU);
        let start = patch.vertices.len() as u32;
        patch.indices.extend(mesh.indices.iter().map(|i| i + start));
        patch.vertices.extend(mesh.vertices.iter().map(|v| Vertex {
            pos: (turn * Vec3::from_array(v.pos) + offset).to_array(),
            normal: (turn * Vec3::from_array(v.normal)).to_array(),
            ..*v
        }));
    }
    let sorrel = patch.add(world, picture);

    // farpost's scatter, and more gathered round the trees
    let mut fern_spots: Vec<(f32, f32)> = (0..6000).map(|_| (rng.range(-HALF, HALF), rng.range(-HALF, HALF))).collect();
    let mut sorrel_spots: Vec<(f32, f32)> =
        (0..16000).map(|_| (rng.range(-HALF, HALF), rng.range(-HALF, HALF))).collect();
    for at in feet {
        for (spots, chances) in [(&mut fern_spots, 3), (&mut sorrel_spots, 2)] {
            for _ in 0..chances {
                if rng.f() < 0.6 {
                    let p = *at + rng.heading() * rng.range(0.8, 3.5);
                    spots.push((p.x, p.z));
                }
            }
        }
    }
    fern_spots.extend(around(sites, &mut rng, 70, 10.5, 20.0));
    sorrel_spots.extend(around(sites, &mut rng, 90, 10.5, 18.0));
    let mut place = |world: &World, spots: Vec<(f32, f32)>, widths: (f32, f32), kinds: usize| {
        let mut placed = vec![Vec::new(); kinds];
        for (x, z) in spots {
            let (i, width) = (rng.below(kinds), rng.range(widths.0, widths.1));
            let h = world.height_at(x, z).unwrap_or(0.0);
            let bare = near(sites, x, z, 10.5) || taken.blocked(x, z, 0.1);
            if !(1.0..=34.0).contains(&h) || world.level_at(x, z) < 0.7 || bare {
                continue;
            }
            let turn = tilted(world, x, z, rng.f() * TAU);
            placed[i].push((width, turn, Vec3::new(x, h, z)));
        }
        placed
    };
    let fern_places = place(world, fern_spots, (0.6, 1.4), ferns.len().max(1));
    let sorrel_places = place(world, sorrel_spots, (0.3, 0.7), 1);
    let instance = |wide: f32, &(width, turn, at): &(f32, Quat, Vec3)| {
        Mat4::from_scale_rotation_translation(Vec3::splat(width / wide), turn, at)
    };
    for (&(mesh, size), placed) in ferns.iter().zip(fern_places) {
        let wide = size.max_element();
        let levels = levels(world, mesh, &[(2400, 22.0), (500, 60.0)]);
        batch(world, "fern", levels, placed.iter().map(|p| instance(wide, p)).collect(), false);
    }
    let placed = sorrel_places[0].iter().map(|p| instance(0.4, p)).collect();
    let levels = levels(world, sorrel, &[(3400, 12.0), (600, 28.0)]);
    batch(world, "sorrel", levels, placed, false);
}

// ---- grass ----

/// A handful of tapered, leaning blades and short splayed ones round the foot; `uv.y` runs from
/// root to tip. The colour is that of the ground it grows from.
fn tuft(rng: &mut Rng) -> Build {
    let mut mesh = Build::default();
    let green = Vec3::new(0.068, 0.09, 0.01);
    let straw = Vec3::new(0.14, 0.115, 0.025);
    for blade in 0..20 {
        let tall = blade < 11;
        let out = rng.heading();
        let side = Vec3::new(-out.z, 0.0, out.x) * if tall { 0.016 } else { 0.014 };
        let color = green.lerp(straw, rng.f().powi(3)) * rng.range(0.85, 1.2);
        let start = mesh.vertices.len() as u32;
        let mut point = |p: Vec3, up: f32| mesh.point(p, Vec3::Y, color, [0.0, up]);
        if tall {
            let root = out * rng.f() * 0.16;
            let lean = out * rng.range(0.04, 0.2);
            let height = rng.range(0.14, 0.38);
            let mid = root + lean * 0.4 + Vec3::Y * height * 0.62;
            point(root - side, 0.0);
            point(root + side, 0.0);
            point(mid + side * 0.6, 0.62);
            point(mid - side * 0.6, 0.62);
            point(root + lean + Vec3::Y * height, 1.0);
            mesh.indices.extend([0, 1, 2, 0, 2, 3, 3, 2, 4].map(|i| start + i));
        } else {
            let root = rng.heading() * rng.f().sqrt() * 0.2;
            point(root - side, 0.0);
            point(root + side, 0.0);
            point(root + out * rng.range(0.05, 0.12) + Vec3::Y * rng.range(0.02, 0.07), 0.6);
            mesh.indices.extend([start, start + 1, start + 2]);
        }
    }
    mesh
}

fn grass(world: &mut World, sites: &[Vec3], taken: Taken) {
    const CELL: f32 = 12.0;
    let mesh = tuft(&mut Rng(3)).add(world, None);
    let clumps = crate::noise(3, 0.09);
    let sites = sites.to_vec();
    world.grass = Some(Grass::new(mesh, CELL, 4, move |world, cx, cz| {
        let mut rng = Rng((cx as u64) << 32 | cz as u32 as u64);
        let mut tufts = Vec::new();
        for _ in 0..1100 {
            let (x, z) = ((cx as f32 + rng.f()) * CELL, (cz as f32 + rng.f()) * CELL);
            let (turn, size) = (rng.f() * TAU, rng.range(0.6, 1.3));
            if clumps.get_noise_2d(x, z) < -0.05 {
                continue;
            }
            let h = world.height_at(x, z).unwrap_or(0.0);
            let bare = near(&sites, x, z, 7.3) || taken.blocked(x, z, 0.1);
            if !(1.4..=44.0).contains(&h) || world.level_at(x, z) < 0.86 || bare {
                continue;
            }
            let at = Vec3::new(x, h - 0.02, z);
            // thinner towards the sand of the river
            let size = size * (0.4 + 0.6 * (h - 1.4)).min(1.0);
            tufts.push(Mat4::from_scale_rotation_translation(Vec3::splat(size), tilted(world, x, z, turn), at));
        }
        tufts
    }));
}

/// Returns where the trees stand.
pub fn add(world: &mut World, sites: &[Vec3], assets: &Path) -> Vec<Vec3> {
    let mut taken = Taken::default();
    rocks(world, assets, sites, &mut taken);
    let leaf = Some(world.add_material_file(assets.join("veg/broadleaf.png")));
    let feet = trees(world, assets, sites, &mut taken, leaf);
    bushes(world, sites, &taken, &feet, leaf);
    plants(world, assets, sites, &taken, &feet);
    // a light wind, for all that grows
    world.weather.wind = Vec2::new(0.5, 0.2);
    for (name, how) in [("trunk", Sways::TREE.wood()), ("leaves", Sways::TREE), ("bush", Sways::BUSH), ("fern", Sways::HERB), ("sorrel", Sways::HERB)] {
        world.sways(name, how);
    }
    grass(world, sites, taken);
    feet
}
