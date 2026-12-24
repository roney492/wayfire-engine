//! Things, terrain, the player, and the check that nothing goes through anything.

use std::collections::BTreeMap;
use std::path::PathBuf;

use rapier3d::control::{CharacterAutostep, CharacterLength, KinematicCharacterController};
use rapier3d::glamx::Vec3;
use rapier3d::prelude::*;

pub const DT: f32 = 1.0 / 60.0;
/// Overlap a player would see, in metres.
const CLIP_DEPTH: f32 = 0.03;
/// A hard landing may overlap for a frame or two; only what lasts is reported.
const CLIP_FRAMES: u32 = 3;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub color: [f32; 3],
}

pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn cuboid(half: Vec3, color: [f32; 3]) -> Mesh {
        let (x, y, z) = (Vec3::X, Vec3::Y, Vec3::Z);
        // (normal, u, v) with u × v = normal, so faces wind counter-clockwise from outside
        let faces = [(x, -z, y), (-x, z, y), (y, x, -z), (-y, x, z), (z, x, y), (-z, -x, y)];
        let mut mesh = Mesh { vertices: Vec::new(), indices: Vec::new() };
        for (n, u, v) in faces {
            let at = mesh.vertices.len() as u32;
            for p in [n - u - v, n + u - v, n + u + v, n - u + v] {
                mesh.vertices.push(Vertex { pos: (p * half).to_array(), normal: n.to_array(), color });
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|i| at + i));
        }
        mesh
    }

    /// An upright capsule; with `half` zero it is a ball.
    pub fn capsule(half: f32, radius: f32, color: [f32; 3]) -> Mesh {
        const SEGMENTS: u32 = 20;
        const STEPS: u32 = 8;
        let mut mesh = Mesh { vertices: Vec::new(), indices: Vec::new() };
        for (from, offset) in [(-std::f32::consts::FRAC_PI_2, -half), (0.0, half)] {
            for step in 0..=STEPS {
                let lat = from + std::f32::consts::FRAC_PI_2 * step as f32 / STEPS as f32;
                for s in 0..SEGMENTS {
                    let lon = std::f32::consts::TAU * s as f32 / SEGMENTS as f32;
                    let n = Vec3::new(lat.cos() * lon.cos(), lat.sin(), lat.cos() * lon.sin());
                    let pos = n * radius + Vec3::Y * offset;
                    mesh.vertices.push(Vertex { pos: pos.to_array(), normal: n.to_array(), color });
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
        let mut mesh = Mesh { vertices: Vec::new(), indices: Vec::new() };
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
                });
            }
        }
        for j in 0..self.cells {
            for i in 0..self.cells {
                let a = (j * side + i) as u32;
                let w = side as u32;
                mesh.indices.extend([a, a + w, a + 1, a + 1, a + w, a + w + 1]);
            }
        }
        mesh
    }
}

pub(crate) struct Thing {
    pub name: String,
    pub mesh: usize,
    pub ground: bool,
    pub body: RigidBodyHandle,
}

pub(crate) struct Player {
    pub thing: usize,
    collider: ColliderHandle,
    controller: KinematicCharacterController,
    fall: f32,
    pub grounded: bool,
    pub yaw: f32,
    pub pitch: f32,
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

#[derive(Default)]
pub struct World {
    pub(crate) physics: PhysicsWorld,
    pub(crate) meshes: Vec<Mesh>,
    pub(crate) things: Vec<Thing>,
    pub(crate) terrain: Option<Terrain>,
    pub(crate) player: Option<Player>,
    /// Moss, rock, sand and snow colour pictures for the ground.
    pub textures: Option<[PathBuf; 4]>,
    pub(crate) frame: u64,
    overlapping: BTreeMap<(usize, usize), u32>,
    /// Each pair of things that went into each other, with the deepest overlap seen.
    pub(crate) clips: BTreeMap<(usize, usize), f32>,
}

impl World {
    pub fn new() -> World {
        let mut world = World::default();
        world.physics.integration_parameters.dt = DT;
        world
    }

    fn add(
        &mut self,
        name: &str,
        mesh: Mesh,
        body: RigidBodyBuilder,
        collider: Option<ColliderBuilder>,
    ) -> (usize, Option<ColliderHandle>) {
        let index = self.things.len();
        let body = self.physics.insert_body(body);
        let collider = collider.map(|c| self.physics.insert_collider(c.user_data(index as u128), Some(body)));
        self.meshes.push(mesh);
        self.things.push(Thing { name: name.into(), mesh: self.meshes.len() - 1, ground: false, body });
        (index, collider)
    }

    pub fn set_terrain(&mut self, terrain: Terrain) {
        let mesh = terrain.mesh();
        // A height field collider keeps one number per grid point, far less than a triangle mesh.
        // It splits each cell along the same diagonal as `mesh`; a test holds the two together.
        let side = terrain.cells + 1;
        // rows run along z and columns along x, stored column by column
        let heights = (0..side * side).map(|k| terrain.grid((k / side) as isize, (k % side) as isize)).collect();
        let size = terrain.cells as f32 * terrain.cell;
        let shape = ColliderBuilder::heightfield_with_flags(
            Array2::new(side, side, heights),
            Vec3::new(size, 1.0, size),
            HeightFieldFlags::FIX_INTERNAL_EDGES,
        );
        let (index, _) = self.add("ground", mesh, RigidBodyBuilder::fixed(), Some(shape));
        self.things[index].ground = true;
        self.terrain = Some(terrain);
    }

    pub fn height_at(&self, x: f32, z: f32) -> Option<f32> {
        self.terrain.as_ref().map(|t| t.height_at(x, z))
    }

    /// Drawn, but nothing bumps into it.
    pub fn add_decor(&mut self, name: &str, at: Vec3, half: Vec3, color: [f32; 3]) {
        self.add(name, Mesh::cuboid(half, color), RigidBodyBuilder::fixed().translation(at), None);
    }

    pub fn add_box(&mut self, name: &str, at: Vec3, half: Vec3, color: [f32; 3], loose: bool) {
        let body = if loose { RigidBodyBuilder::dynamic() } else { RigidBodyBuilder::fixed() };
        let shape = ColliderBuilder::cuboid(half.x, half.y, half.z).density(120.0);
        self.add(name, Mesh::cuboid(half, color), body.translation(at).ccd_enabled(loose), Some(shape));
    }

    pub fn add_ball(&mut self, name: &str, at: Vec3, radius: f32, color: [f32; 3]) {
        let body = RigidBodyBuilder::dynamic().translation(at).ccd_enabled(true);
        let shape = ColliderBuilder::ball(radius).density(60.0).restitution(0.4);
        self.add(name, Mesh::capsule(0.0, radius, color), body, Some(shape));
    }

    /// A 1.8 m person at `feet`, looking along +Z when `yaw` is zero.
    pub fn add_player(&mut self, feet: Vec3, yaw: f32) {
        let (half, radius) = (0.6, 0.3);
        let body = RigidBodyBuilder::kinematic_position_based().translation(feet + Vec3::Y * (half + radius + 0.02));
        let shape = ColliderBuilder::capsule_y(half, radius).active_collision_types(ActiveCollisionTypes::all());
        let (thing, collider) = self.add("player", Mesh::capsule(half, radius, [0.55, 0.12, 0.08]), body, Some(shape));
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
            thing,
            collider: collider.expect("the player has a shape"),
            controller,
            fall: 0.0,
            grounded: false,
            yaw,
            pitch: -0.25,
        });
    }

    /// One frame of 1/60 s. The same inputs always give the same result.
    pub fn step(&mut self, input: &Input) {
        self.frame += 1;
        self.walk(input);
        self.physics.step();
        self.check_clips();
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
        let desired = wish * if input.run { 5.5 } else { 2.2 } * DT + Vec3::Y * p.fall * DT;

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
        if let Some(ground) = self.things.iter().position(|t| t.ground) {
            for (i, thing) in self.things.iter().enumerate() {
                let body = &self.physics.bodies[thing.body];
                let p = body.translation();
                let under = self.height_at(p.x, p.z).unwrap_or(f32::MIN) - p.y;
                if !body.is_fixed() && under > CLIP_DEPTH {
                    note(ground, i, under);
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
        let target = self.physics.bodies[self.things[p.thing].body].translation() + Vec3::Y * 0.7;
        let look = Vec3::new(p.yaw.sin() * p.pitch.cos(), p.pitch.sin(), p.yaw.cos() * p.pitch.cos());
        // walls and hills stop the camera; loose things do not, or it would jump about
        let ray = Ray::new(target, -look);
        let reach = self.physics.cast_ray(&ray, 5.0, true, QueryFilter::only_fixed()).map_or(5.0, |(_, hit)| (hit - 0.25).max(0.5));
        let mut eye = target - look * reach;
        if let Some(ground) = self.height_at(eye.x, eye.z) {
            eye.y = eye.y.max(ground + 0.3);
        }
        (eye, target)
    }

    /// A value a script can print or expect: `x`, `grounded`, `clips`, `crate0.z` ...
    pub(crate) fn value(&self, name: &str) -> Option<f32> {
        match name {
            "frame" => return Some(self.frame as f32),
            "clips" => return Some(self.clips.len() as f32),
            "grounded" => return self.player.as_ref().map(|p| p.grounded as u8 as f32),
            _ => {}
        }
        let (thing, axis) = name.split_once('.').unwrap_or(("player", name));
        let body = self.things.iter().find(|t| t.name == thing)?.body;
        let p = self.physics.bodies[body].translation();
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
        for _ in 0..240 {
            world.step(&Input { forward: 1.0, ..Default::default() });
        }
        assert!(world.clips.is_empty(), "{:?}", world.clips);
        assert!(world.value("crate.z").unwrap() > 3.5, "the player pushes the crate along");
        assert!(world.value("grounded") == Some(1.0));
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
