//! Things, terrain, scenery, the player, and the check that nothing goes through anything.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use image::RgbaImage;
use rapier3d::control::{CharacterAutostep, CharacterLength, KinematicCharacterController};
use rapier3d::glamx::{Mat4, Vec3};
use rapier3d::prelude::*;

use crate::sound::Sounds;

pub const DT: f32 = 1.0 / 60.0;
/// Side of a square piece of ground that is drawn or left out as one, in cells.
const TILE: usize = 64;
/// The character controller keeps the capsule this far off the floor: 1% of its height.
const HOVER: f32 = 0.018;
/// Overlap a player would see, in metres.
const CLIP_DEPTH: f32 = 0.03;
/// A hard landing may overlap for a frame or two; only what lasts is reported.
const CLIP_FRAMES: u32 = 3;
/// A loose thing whose contact pushes this much harder than a frame ago, over its mass, was struck.
/// Things put down a few centimetres up, as a stack is, settle at about 1.1.
const HIT_SPEED: f32 = 1.3;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    /// Multiplies the material's picture.
    pub color: [f32; 3],
    pub uv: [f32; 2],
}

pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// A picture from `World::add_material`; none is plain colour.
    pub material: Option<usize>,
    pub(crate) revision: u32,
    /// Pieces of a large mesh that can be left out on their own; none means all or nothing.
    pub(crate) chunks: Vec<Chunk>,
}

/// A run of a mesh's indices, and the ball round what it draws.
pub(crate) struct Chunk {
    pub(crate) indices: std::ops::Range<u32>,
    pub(crate) center: Vec3,
    pub(crate) radius: f32,
}

impl Mesh {
    pub fn new(vertices: Vec<Vertex>, indices: Vec<u32>, material: Option<usize>) -> Mesh {
        Mesh { vertices, indices, material, revision: 0, chunks: Vec::new() }
    }

    /// A box; its picture repeats every two metres.
    pub fn cuboid(half: Vec3, color: [f32; 3]) -> Mesh {
        let (x, y, z) = (Vec3::X, Vec3::Y, Vec3::Z);
        // (normal, u, v) with u × v = normal, so faces wind counter-clockwise from outside
        let faces = [(x, -z, y), (-x, z, y), (y, x, -z), (-y, x, z), (z, x, y), (-z, -x, y)];
        let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
        for (n, u, v) in faces {
            let at = mesh.vertices.len() as u32;
            for p in [n - u - v, n + u - v, n + u + v, n - u + v] {
                let pos = p * half;
                let uv = [pos.dot(u) * 0.5, -pos.dot(v) * 0.5];
                mesh.vertices.push(Vertex { pos: pos.to_array(), normal: n.to_array(), color, uv });
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|i| at + i));
        }
        mesh
    }

    /// An upright capsule; with `half` zero it is a ball.
    pub fn capsule(half: f32, radius: f32, color: [f32; 3]) -> Mesh {
        const SEGMENTS: u32 = 20;
        const STEPS: u32 = 8;
        let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
        for (from, offset) in [(-std::f32::consts::FRAC_PI_2, -half), (0.0, half)] {
            for step in 0..=STEPS {
                let lat = from + std::f32::consts::FRAC_PI_2 * step as f32 / STEPS as f32;
                for s in 0..SEGMENTS {
                    let lon = std::f32::consts::TAU * s as f32 / SEGMENTS as f32;
                    let n = Vec3::new(lat.cos() * lon.cos(), lat.sin(), lat.cos() * lon.sin());
                    let pos = n * radius + Vec3::Y * offset;
                    mesh.vertices.push(Vertex { pos: pos.to_array(), normal: n.to_array(), color, uv: [0.0; 2] });
                }
            }
        }
        let rings = mesh.vertices.len() as u32 / SEGMENTS;
        for ring in 0..rings - 1 {
            for s in 0..SEGMENTS {
                let a = ring * SEGMENTS + s;
                let b = ring * SEGMENTS + (s + 1) % SEGMENTS;
                mesh.indices.extend([a, a + SEGMENTS, b + SEGMENTS, a, b + SEGMENTS, b]);
            }
        }
        mesh
    }
}

/// How the shader treats a surface.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The mesh's picture times its colour; see-through parts of the picture are cut out.
    Plain,
    Ground,
    Water,
    /// Lit like the ground under it and moved by the wind; `uv.y` is 0 at the root and 1 at the tip.
    Grass,
    /// Leaf cards whose normals round off the whole crown: lit the same from either side.
    Foliage,
}

/// Many copies of one thing that never moves: drawn together, left out when out of sight.
pub struct Batch {
    pub name: String,
    /// Meshes from nearest to farthest, each used up to its distance from the camera in metres.
    pub levels: Vec<(usize, f32)>,
    pub instances: Vec<Mat4>,
    pub look: Look,
    pub shadows: bool,
}

/// Grass that exists only round the player.
pub struct Grass {
    pub mesh: usize,
    /// Side of a square patch in metres, and how many patches out from the player are kept.
    pub cell: f32,
    pub radius: i32,
    /// Where the tufts of one patch stand. Must give the same answer every time.
    pub place: Box<dyn Fn(&World, i32, i32) -> Vec<Mat4>>,
    pub(crate) patches: BTreeMap<(i32, i32), Vec<Mat4>>,
}

impl Grass {
    pub fn new(mesh: usize, cell: f32, radius: i32, place: impl Fn(&World, i32, i32) -> Vec<Mat4> + 'static) -> Grass {
        Grass { mesh, cell, radius, place: Box::new(place), patches: BTreeMap::new() }
    }
}

/// A square height field centred on the origin.
pub struct Terrain {
    pub cells: usize,
    pub cell: f32,
    heights: Vec<f32>,
}

impl Terrain {
    pub fn from_fn(cells: usize, cell: f32, height: impl Fn(f32, f32) -> f32) -> Terrain {
        let half = cells as f32 * cell * 0.5;
        let mut heights = Vec::with_capacity((cells + 1) * (cells + 1));
        for j in 0..=cells {
            for i in 0..=cells {
                heights.push(height(i as f32 * cell - half, j as f32 * cell - half));
            }
        }
        Terrain { cells, cell, heights }
    }

    fn half(&self) -> f32 {
        self.cells as f32 * self.cell * 0.5
    }

    fn grid(&self, i: isize, j: isize) -> f32 {
        let n = self.cells as isize;
        self.heights[(j.clamp(0, n) * (n + 1) + i.clamp(0, n)) as usize]
    }

    /// The height of the same two triangles per cell that are drawn and collided with.
    pub fn height_at(&self, x: f32, z: f32) -> f32 {
        let top = self.cells as f32 - 0.001;
        let fx = ((x + self.half()) / self.cell).clamp(0.0, top);
        let fz = ((z + self.half()) / self.cell).clamp(0.0, top);
        let (i, j) = (fx as isize, fz as isize);
        let (u, v) = (fx - i as f32, fz - j as f32);
        if u + v <= 1.0 {
            let near = self.grid(i, j);
            near + (self.grid(i + 1, j) - near) * u + (self.grid(i, j + 1) - near) * v
        } else {
            let far = self.grid(i + 1, j + 1);
            far + (self.grid(i, j + 1) - far) * (1.0 - u) + (self.grid(i + 1, j) - far) * (1.0 - v)
        }
    }

    fn mesh(&self) -> Mesh {
        let side = self.cells + 1;
        let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
        for j in 0..side as isize {
            for i in 0..side as isize {
                let normal = Vec3::new(
                    self.grid(i - 1, j) - self.grid(i + 1, j),
                    2.0 * self.cell,
                    self.grid(i, j - 1) - self.grid(i, j + 1),
                )
                .normalize();
                let x = i as f32 * self.cell - self.half();
                let z = j as f32 * self.cell - self.half();
                mesh.vertices.push(Vertex {
                    pos: [x, self.grid(i, j), z],
                    normal: normal.to_array(),
                    color: [1.0; 3],
                    uv: [0.0; 2],
                });
            }
        }
        // the cells tile by tile, so that each tile is one run of indices
        let tiles = self.cells.div_ceil(TILE);
        for tile in 0..tiles * tiles {
            let (left, top) = (tile % tiles * TILE, tile / tiles * TILE);
            let (right, bottom) = ((left + TILE).min(self.cells), (top + TILE).min(self.cells));
            let from = mesh.indices.len() as u32;
            let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
            for j in top..bottom {
                for i in left..right {
                    let a = (j * side + i) as u32;
                    let w = side as u32;
                    let cell = [a, a + w, a + 1, a + 1, a + w, a + w + 1];
                    for corner in cell {
                        let at = Vec3::from_array(mesh.vertices[corner as usize].pos);
                        low = low.min(at);
                        high = high.max(at);
                    }
                    mesh.indices.extend(cell);
                }
            }
            let indices = from..mesh.indices.len() as u32;
            mesh.chunks.push(Chunk { indices, center: (low + high) * 0.5, radius: (high - low).length() * 0.5 });
        }
        mesh
    }
}

pub(crate) struct Thing {
    pub name: String,
    pub mesh: usize,
    pub look: Look,
    pub body: RigidBodyHandle,
    /// Where the mesh sits in the body.
    pub local: Mat4,
}

pub(crate) struct Player {
    pub thing: usize,
    collider: ColliderHandle,
    controller: KinematicCharacterController,
    fall: f32,
    pub grounded: bool,
    pub yaw: f32,
    pub pitch: f32,
    facing: f32,
    speed: f32,
}

/// A loose thing struck hard this frame.
#[derive(Clone)]
pub struct Hit {
    pub name: String,
    pub at: Vec3,
    /// How hard: the jump in the contact's push over the thing's mass, in metres a second.
    pub speed: f32,
}

/// What an animation needs to know about the player this frame.
#[derive(Clone, Copy)]
pub struct Motion {
    /// The way the person faces, as a yaw: zero is +Z.
    pub facing: f32,
    /// Metres a second over the ground.
    pub speed: f32,
    pub grounded: bool,
    /// Where the soles are.
    pub feet: Vec3,
}

#[derive(Clone, Copy, Default)]
pub struct Input {
    pub forward: f32,
    pub right: f32,
    pub run: bool,
    pub jump: bool,
    /// Radians this frame, positive to the right.
    pub turn: f32,
    /// Radians this frame, positive up.
    pub look: f32,
}

type Animator = Box<dyn FnMut(&mut World)>;

/// How to get a picture's pixels: asked when it is first drawn, and the pixels are not kept, so a
/// run that draws nothing decodes nothing.
pub(crate) type Picture = Box<dyn Fn() -> Option<RgbaImage>>;

pub(crate) struct Material {
    pub(crate) color: Picture,
    pub(crate) normal: Option<Picture>,
}

fn from_file(file: PathBuf) -> Picture {
    Box::new(move || match image::open(&file) {
        Ok(picture) => Some(picture.to_rgba8()),
        Err(e) => {
            eprintln!("using a plain colour: {}: {e}", file.display());
            None
        }
    })
}

#[derive(Default)]
pub struct World {
    pub(crate) physics: PhysicsWorld,
    pub(crate) meshes: Vec<Mesh>,
    pub(crate) materials: Vec<Material>,
    pub(crate) things: Vec<Thing>,
    pub(crate) batches: Vec<Batch>,
    pub(crate) terrain: Option<Terrain>,
    pub(crate) player: Option<Player>,
    pub grass: Option<Grass>,
    animators: Vec<Animator>,
    /// Moss, rock, sand and snow colour pictures for the ground, and their normal maps.
    pub textures: Option<[PathBuf; 4]>,
    pub normals: Option<[PathBuf; 4]>,
    /// An equirectangular .hdr photograph. The sun in it lights the world.
    pub sky: Option<PathBuf>,
    pub(crate) frame: u64,
    /// Names of everything solid, so a clip can say what went into what.
    names: Vec<String>,
    ground: Option<usize>,
    overlapping: BTreeMap<(usize, usize), u32>,
    /// Each pair of names that went into each other, with the deepest overlap seen.
    pub(crate) clips: BTreeMap<(usize, usize), f32>,
    pub(crate) sounds: Sounds,
    hits: Vec<Hit>,
    /// What each touching pair pushed with in the last frame.
    pressed: HashMap<(ColliderHandle, ColliderHandle), f32>,
}

impl World {
    pub fn new() -> World {
        let mut world = World::default();
        world.physics.integration_parameters.dt = DT;
        world
    }

    pub fn add_material(&mut self, picture: RgbaImage) -> usize {
        self.add_material_later(Box::new(move || Some(picture.clone())))
    }

    /// A material whose picture is read from `file` when it is first drawn.
    pub fn add_material_file(&mut self, file: impl Into<PathBuf>) -> usize {
        self.add_material_later(from_file(file.into()))
    }

    /// Give a material surface relief: a tangent-space normal map in the glTF (OpenGL) convention.
    pub fn set_normal_map(&mut self, material: usize, file: impl Into<PathBuf>) {
        self.materials[material].normal = Some(from_file(file.into()));
    }

    pub(crate) fn add_material_later(&mut self, color: Picture) -> usize {
        self.materials.push(Material { color, normal: None });
        self.materials.len() - 1
    }

    pub fn add_mesh(&mut self, mesh: Mesh) -> usize {
        self.meshes.push(mesh);
        self.meshes.len() - 1
    }

    pub fn mesh(&self, id: usize) -> &Mesh {
        &self.meshes[id]
    }

    /// Change a mesh's shape, as a moving character does.
    pub fn set_vertices(&mut self, id: usize, vertices: Vec<Vertex>) {
        self.meshes[id].vertices = vertices;
        self.meshes[id].revision += 1;
    }

    fn name_id(&mut self, name: &str) -> usize {
        match self.names.iter().position(|n| n == name) {
            Some(id) => id,
            None => {
                self.names.push(name.into());
                self.names.len() - 1
            }
        }
    }

    pub(crate) fn name(&self, id: usize) -> &str {
        &self.names[id]
    }

    /// Something solid that never moves and is not drawn by itself, such as the trunk of a tree.
    pub fn add_solid(&mut self, name: &str, shape: SharedShape, at: Pose) {
        let id = self.name_id(name);
        let collider = ColliderBuilder::new(shape).position(at).user_data(id as u128);
        self.physics.insert_collider(collider, None);
    }

    /// Something that stays put, drawn at `at`, solid if it has a shape.
    pub fn add_static(&mut self, name: &str, mesh: usize, at: Mat4, shape: Option<(SharedShape, Pose)>) {
        let body = self.physics.insert_body(RigidBodyBuilder::fixed());
        if let Some((shape, pose)) = shape {
            let id = self.name_id(name);
            let collider = ColliderBuilder::new(shape).position(pose).user_data(id as u128);
            self.physics.insert_collider(collider, Some(body));
        }
        self.things.push(Thing { name: name.into(), mesh, look: Look::Plain, body, local: at });
    }

    /// Something that can be pushed about, its mesh centred on `at`.
    pub fn add_prop(&mut self, name: &str, mesh: usize, at: Vec3, shape: ColliderBuilder) {
        let id = self.name_id(name);
        let body = self.physics.insert_body(RigidBodyBuilder::dynamic().translation(at).ccd_enabled(true));
        self.physics.insert_collider(shape.user_data(id as u128), Some(body));
        self.things.push(Thing { name: name.into(), mesh, look: Look::Plain, body, local: Mat4::IDENTITY });
    }

    pub fn add_batch(&mut self, batch: Batch) {
        self.batches.push(batch);
    }

    pub fn set_terrain(&mut self, terrain: Terrain) {
        let mesh = terrain.mesh();
        // A height field collider keeps one number per grid point, far less than a triangle mesh.
        // It splits each cell along the same diagonal as `mesh`; a test holds the two together.
        let side = terrain.cells + 1;
        // rows run along z and columns along x, stored column by column
        let heights = (0..side * side).map(|k| terrain.grid((k / side) as isize, (k % side) as isize)).collect();
        let size = terrain.cells as f32 * terrain.cell;
        let shape = SharedShape::heightfield_with_flags(
            Array2::new(side, side, heights),
            Vec3::new(size, 1.0, size),
            HeightFieldFlags::FIX_INTERNAL_EDGES,
        );
        let mesh = self.add_mesh(mesh);
        self.add_static("ground", mesh, Mat4::IDENTITY, Some((shape, Pose::IDENTITY)));
        self.things.last_mut().expect("just added").look = Look::Ground;
        self.ground = self.names.iter().position(|n| n == "ground");
        self.terrain = Some(terrain);
    }

    pub fn height_at(&self, x: f32, z: f32) -> Option<f32> {
        self.terrain.as_ref().map(|t| t.height_at(x, z))
    }

    /// The height of whatever solid is under a point, the player aside: ground, a step, a crate.
    pub fn floor_below(&self, from: Vec3) -> Option<f32> {
        self.solid_below(from).map(|(_, y)| y)
    }

    /// The name of that solid: what is underfoot.
    pub fn name_below(&self, from: Vec3) -> Option<&str> {
        self.solid_below(from).map(|(collider, _)| self.name(self.physics.colliders[collider].user_data as usize))
    }

    fn solid_below(&self, from: Vec3) -> Option<(ColliderHandle, f32)> {
        let mut filter = QueryFilter::default();
        if let Some(player) = &self.player {
            filter = filter.exclude_collider(player.collider);
        }
        let (collider, down) = self.physics.cast_ray(&Ray::new(from, -Vec3::Y), 100.0, true, filter)?;
        Some((collider, from.y - down))
    }

    /// Upward part of the ground's direction here: 1 is level, 0 a cliff.
    pub fn level_at(&self, x: f32, z: f32) -> f32 {
        let h = |x, z| self.height_at(x, z).unwrap_or(0.0);
        Vec3::new(h(x - 1.0, z) - h(x + 1.0, z), 2.0, h(x, z - 1.0) - h(x, z + 1.0)).normalize().y
    }

    /// A still water surface: drawn, but nothing bumps into it.
    pub fn add_water(&mut self, level: f32, half: f32) {
        let mut mesh = Mesh::cuboid(Vec3::new(half, 0.05, half), [0.02, 0.07, 0.08]);
        mesh.material = None;
        let mesh = self.add_mesh(mesh);
        self.add_static("water", mesh, Mat4::from_translation(Vec3::new(0.0, level - 0.05, 0.0)), None);
        self.things.last_mut().expect("just added").look = Look::Water;
    }

    pub fn add_box(&mut self, name: &str, at: Vec3, half: Vec3, color: [f32; 3], loose: bool) {
        let mesh = self.add_mesh(Mesh::cuboid(half, color));
        if loose {
            self.add_prop(name, mesh, at, ColliderBuilder::cuboid(half.x, half.y, half.z).density(120.0));
        } else {
            let shape = SharedShape::cuboid(half.x, half.y, half.z);
            self.add_static(name, mesh, Mat4::from_translation(at), Some((shape, Pose::from_translation(at))));
        }
    }

    pub fn add_ball(&mut self, name: &str, at: Vec3, radius: f32, color: [f32; 3]) {
        let mesh = self.add_mesh(Mesh::capsule(0.0, radius, color));
        self.add_prop(name, mesh, at, ColliderBuilder::ball(radius).density(60.0).restitution(0.4));
    }

    /// A 1.8 m person at `feet`, looking along +Z when `yaw` is zero.
    pub fn add_player(&mut self, feet: Vec3, yaw: f32) {
        let (half, radius) = (0.6, 0.3);
        let id = self.name_id("player");
        let mesh = self.add_mesh(Mesh::capsule(half, radius, [0.55, 0.12, 0.08]));
        let body = RigidBodyBuilder::kinematic_position_based().translation(feet + Vec3::Y * (half + radius + 0.02));
        let body = self.physics.insert_body(body);
        let shape = ColliderBuilder::capsule_y(half, radius)
            .active_collision_types(ActiveCollisionTypes::all())
            .user_data(id as u128);
        let collider = self.physics.insert_collider(shape, Some(body));
        self.things.push(Thing { name: "player".into(), mesh, look: Look::Plain, body, local: Mat4::IDENTITY });
        let controller = KinematicCharacterController {
            autostep: Some(CharacterAutostep {
                max_height: CharacterLength::Absolute(0.35),
                min_width: CharacterLength::Absolute(0.2),
                include_dynamic_bodies: false,
            }),
            snap_to_ground: Some(CharacterLength::Absolute(0.3)),
            ..Default::default()
        };
        self.player = Some(Player {
            thing: self.things.len() - 1,
            collider,
            controller,
            fall: 0.0,
            grounded: false,
            yaw,
            pitch: -0.22,
            facing: yaw,
            speed: 0.0,
        });
    }

    /// Draw the player as this mesh instead of a capsule. Its place is set with `place_player_model`.
    pub fn set_player_model(&mut self, mesh: usize) {
        if let Some(p) = &self.player {
            self.things[p.thing].mesh = mesh;
        }
    }

    /// `at` is where the model is drawn in the world.
    pub fn place_player_model(&mut self, at: Mat4) {
        if let Some(p) = &self.player {
            let thing = &mut self.things[p.thing];
            let body = self.physics.bodies[thing.body].translation();
            thing.local = Mat4::from_translation(-body) * at;
        }
    }

    pub fn player_motion(&self) -> Option<Motion> {
        let p = self.player.as_ref()?;
        let at = self.physics.bodies[self.things[p.thing].body].translation();
        Some(Motion { facing: p.facing, speed: p.speed, grounded: p.grounded, feet: at - Vec3::Y * (0.9 + HOVER) })
    }

    /// Run `animate` after every frame.
    pub fn on_step(&mut self, animate: impl FnMut(&mut World) + 'static) {
        self.animators.push(Box::new(animate));
    }

    /// One frame of 1/60 s. The same inputs always give the same result.
    pub fn step(&mut self, input: &Input) {
        self.frame += 1;
        self.walk(input);
        self.physics.step();
        self.check_clips();
        self.find_hits();
        self.grow_grass();
        let mut animators = std::mem::take(&mut self.animators);
        for animate in &mut animators {
            animate(self);
        }
        animators.append(&mut self.animators);
        self.animators = animators;
    }

    /// The loose things struck in the last frame.
    pub fn hits(&self) -> &[Hit] {
        &self.hits
    }

    fn find_hits(&mut self) {
        self.hits.clear();
        let mut pressed = HashMap::new();
        for pair in self.physics.contact_pairs() {
            let push = pair.total_impulse_magnitude();
            if push <= 0.0 {
                continue;
            }
            let key = (pair.collider1, pair.collider2);
            let jump = push - self.pressed.get(&key).copied().unwrap_or(0.0);
            pressed.insert(key, push);
            let loose = [pair.collider1, pair.collider2].into_iter().find_map(|c| {
                let collider = &self.physics.colliders[c];
                let body = &self.physics.bodies[collider.parent()?];
                body.is_dynamic().then_some((collider, body))
            });
            let Some((collider, body)) = loose else { continue };
            let (at, speed) = (body.translation(), jump / body.mass());
            if speed <= HIT_SPEED {
                continue;
            }
            // one blow for a thing, however many it touches at once
            match self.hits.iter_mut().find(|h| h.at == at) {
                Some(hit) => hit.speed = hit.speed.max(speed),
                None => self.hits.push(Hit { name: self.names[collider.user_data as usize].clone(), at, speed }),
            }
        }
        self.pressed = pressed;
    }

    fn grow_grass(&mut self) {
        let Some(at) = self.player_motion().map(|m| m.feet) else { return };
        let Some(mut grass) = self.grass.take() else { return };
        let (cx, cz) = ((at.x / grass.cell).floor() as i32, (at.z / grass.cell).floor() as i32);
        let r = grass.radius;
        grass.patches.retain(|&(x, z), _| (x - cx).abs() <= r && (z - cz).abs() <= r);
        for z in cz - r..=cz + r {
            for x in cx - r..=cx + r {
                if !grass.patches.contains_key(&(x, z)) {
                    let tufts = (grass.place)(self, x, z);
                    grass.patches.insert((x, z), tufts);
                }
            }
        }
        self.grass = Some(grass);
    }

    fn walk(&mut self, input: &Input) {
        let Some(p) = &mut self.player else { return };
        p.yaw -= input.turn;
        p.pitch = (p.pitch + input.look).clamp(-1.2, 0.6);
        let forward = Vec3::new(p.yaw.sin(), 0.0, p.yaw.cos());
        let right = Vec3::new(-forward.z, 0.0, forward.x);
        let wish = (forward * input.forward + right * input.right).clamp_length_max(1.0);
        if p.grounded && input.jump {
            p.fall = 4.5;
        }
        p.fall -= 9.81 * DT;
        let desired = wish * if input.run { 4.8 } else { 1.8 } * DT + Vec3::Y * p.fall * DT;

        let body = self.things[p.thing].body;
        let shape = self.physics.colliders[p.collider].shared_shape().clone();
        let pose = *self.physics.colliders[p.collider].position();
        let filter = QueryFilter::default().exclude_rigid_body(body);
        let mut hits = Vec::new();
        let queries = self.physics.query_pipeline_with_filter(filter);
        let moved = p.controller.move_shape(DT, &queries, shape.as_ref(), &pose, desired, |hit| hits.push(hit));
        let mut queries = self.physics.broad_phase.as_query_pipeline_mut(
            self.physics.narrow_phase.query_dispatcher(),
            &mut self.physics.bodies,
            &mut self.physics.colliders,
            filter,
        );
        p.controller.solve_character_collision_impulses(DT, &mut queries, shape.as_ref(), 70.0, &hits);

        p.grounded = moved.grounded;
        if p.grounded && p.fall < 0.0 {
            p.fall = 0.0;
        }
        p.speed = Vec3::new(moved.translation.x, 0.0, moved.translation.z).length() / DT;
        if wish.length_squared() > 0.01 {
            // turn towards where one is going, the short way round
            let to = wish.x.atan2(wish.z);
            let turn = (to - p.facing + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
            p.facing += turn * (12.0 * DT).min(1.0);
        }
        let body = &mut self.physics.bodies[body];
        body.set_next_kinematic_translation(body.translation() + moved.translation);
    }

    fn check_clips(&mut self) {
        let mut now: BTreeMap<(usize, usize), f32> = BTreeMap::new();
        let mut note = |a: usize, b: usize, depth: f32| {
            let worst = now.entry((a.min(b), a.max(b))).or_insert(0.0);
            *worst = worst.max(depth);
        };
        for pair in self.physics.contact_pairs() {
            let depth = pair.manifolds().iter().flat_map(|m| m.points.iter()).map(|p| -p.dist).fold(0.0, f32::max);
            if depth > CLIP_DEPTH {
                let a = self.physics.colliders[pair.collider1].user_data as usize;
                let b = self.physics.colliders[pair.collider2].user_data as usize;
                note(a, b, depth);
            }
        }
        // The ground is a skin with no inside, so what is wholly under it touches nothing.
        if let Some(ground) = self.ground {
            for (_, collider) in self.physics.colliders.iter() {
                let Some(body) = collider.parent() else { continue };
                if self.physics.bodies[body].is_fixed() {
                    continue;
                }
                let p = self.physics.bodies[body].translation();
                let under = self.height_at(p.x, p.z).unwrap_or(f32::MIN) - p.y;
                if under > CLIP_DEPTH {
                    note(ground, collider.user_data as usize, under);
                }
            }
        }
        self.overlapping.retain(|pair, _| now.contains_key(pair));
        for (pair, depth) in now {
            let frames = self.overlapping.entry(pair).or_insert(0);
            *frames += 1;
            if *frames >= CLIP_FRAMES {
                let worst = self.clips.entry(pair).or_insert(0.0);
                *worst = worst.max(depth);
            }
        }
    }

    /// Where the camera is and what it looks at.
    pub(crate) fn camera(&self) -> (Vec3, Vec3) {
        let Some(p) = &self.player else {
            return (Vec3::new(0.0, 4.0, -8.0), Vec3::ZERO);
        };
        let target = self.physics.bodies[self.things[p.thing].body].translation() + Vec3::Y * 0.6;
        let look = Vec3::new(p.yaw.sin() * p.pitch.cos(), p.pitch.sin(), p.yaw.cos() * p.pitch.cos());
        // walls and hills stop the camera; loose things do not, or it would jump about
        let ray = Ray::new(target, -look);
        let reach = self
            .physics
            .cast_ray(&ray, 4.2, true, QueryFilter::only_fixed())
            .map_or(4.2, |(_, hit)| (hit - 0.25).max(0.5));
        let mut eye = target - look * reach;
        if let Some(ground) = self.height_at(eye.x, eye.z) {
            eye.y = eye.y.max(ground + 0.3);
        }
        (eye, target)
    }

    /// A value a script can print or expect: `x`, `grounded`, `clips`, `barrel0.z`,
    /// `heard.knock` (times played), `loop.wind` (volume now) ...
    pub(crate) fn value(&self, name: &str) -> Option<f32> {
        if let Some(sound) = name.strip_prefix("heard.") {
            return self.sounds.known.get(sound).map(|s| s.played as f32);
        }
        if let Some(sound) = name.strip_prefix("loop.") {
            self.sounds.known.get(sound)?;
            return Some(self.sounds.loops.get(sound).map_or(0.0, |&(at, volume)| self.hearing(at, volume).1));
        }
        match name {
            "frame" => return Some(self.frame as f32),
            "clips" => return Some(self.clips.len() as f32),
            "grounded" => return self.player.as_ref().map(|p| p.grounded as u8 as f32),
            _ => {}
        }
        let (thing, axis) = name.split_once('.').unwrap_or(("player", name));
        let thing = self.things.iter().find(|t| t.name == thing)?;
        let body = &self.physics.bodies[thing.body];
        // a fixed thing's body stays at the origin: it is where it is drawn
        let p = if body.is_fixed() { thing.local.w_axis.truncate() } else { body.translation() };
        match axis {
            "x" => Some(p.x),
            "y" => Some(p.y),
            "z" => Some(p.z),
            _ => None,
        }
    }

    /// A fingerprint of where everything is: two runs that agree here did the same thing.
    pub(crate) fn fingerprint(&self) -> u64 {
        let mut hash = 0xcbf29ce484222325u64;
        for thing in &self.things {
            let pose = self.physics.bodies[thing.body].position();
            let (t, r) = (pose.translation, pose.rotation);
            for v in [t.x, t.y, t.z, r.x, r.y, r.z, r.w] {
                hash = (hash ^ v.to_bits() as u64).wrapping_mul(0x100000001b3);
            }
        }
        hash
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(16, 2.0, |_, _| 0.0));
        world
    }

    #[test]
    fn what_is_drawn_is_what_is_collided_with() {
        let mut world = World::new();
        // twisted cells, so that splitting them the other way would show
        world.set_terrain(Terrain::from_fn(8, 2.0, |x, z| (x * 0.7).sin() * 2.0 + (z * 1.1).cos() + x * z * 0.05));
        world.step(&Input::default());
        // the tiles it is drawn in hold every cell once
        let ground = Terrain::from_fn(100, 2.0, |_, _| 0.0).mesh();
        assert_eq!(ground.chunks.iter().map(|c| c.indices.len()).sum::<usize>(), 100 * 100 * 6);
        assert_eq!(ground.indices.len(), 100 * 100 * 6);
        for i in 0..200 {
            let (x, z) = ((i as f32 * 0.37) % 15.0 - 7.5, (i as f32 * 0.71) % 15.0 - 7.5);
            let ray = Ray::new(Vec3::new(x, 50.0, z), -Vec3::Y);
            let (_, toi) = world.physics.cast_ray(&ray, 100.0, true, QueryFilter::default()).expect("ground everywhere");
            let drawn = world.height_at(x, z).unwrap();
            assert!((50.0 - toi - drawn).abs() < 0.001, "at {x},{z}: hit {}, drawn {drawn}", 50.0 - toi);
        }
    }

    #[test]
    fn a_resting_box_and_a_walking_player_do_not_clip() {
        let mut world = flat();
        world.add_box("crate", Vec3::new(0.0, 0.52, 3.0), Vec3::splat(0.5), [1.0; 3], true);
        world.add_player(Vec3::ZERO, 0.0);
        for _ in 0..300 {
            world.step(&Input { forward: 1.0, ..Default::default() });
        }
        assert!(world.clips.is_empty(), "{:?}", world.clips);
        assert!(world.value("crate.z").unwrap() > 3.5, "the player pushes the crate along");
        world.add_box("post", Vec3::new(5.0, 1.0, 4.0), Vec3::ONE, [1.0; 3], false);
        assert_eq!(world.value("post.z"), Some(4.0), "a fixed thing is where it was put");
        assert!(world.value("grounded") == Some(1.0));
        let floor = world.player_motion().expect("a player").feet.y;
        assert!(floor.abs() < 0.005, "the feet are on the floor, not {floor} above it");
        let crate_top = world.floor_below(Vec3::new(0.0, 5.0, world.value("crate.z").unwrap())).unwrap();
        assert!((crate_top - 1.0).abs() < 0.02, "the crate is what is under a point above it: {crate_top}");
    }

    #[test]
    fn going_into_something_is_reported() {
        let mut world = flat();
        world.add_box("wall", Vec3::new(0.0, 1.0, 0.0), Vec3::splat(1.0), [1.0; 3], false);
        world.add_player(Vec3::new(0.0, 0.0, 0.0), 0.0); // starts inside the wall
        for _ in 0..10 {
            world.step(&Input::default());
        }
        assert!(!world.clips.is_empty());
    }
}
