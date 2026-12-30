//! The shapes of scenery stowed small: the vertices and indices of a mesh that no thing is drawn with, packed
//! by meshopt's codecs, places to a quarter of a millimetre, and unpacked for whoever asks. A town is mostly such meshes, drawn by
//! batches, and many are seldom near enough to be drawn at all. The bodies of people and animals are stowed too,
//! to the last bit, with what bends them left as it is: the card bends them, and only a touch, a fall or a check reads their skin.

use std::cell::{Cell, OnceCell};
use std::ops::{Deref, DerefMut, Index, IndexMut};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use rapier3d::glamx::Vec3;

use super::{Mesh, Vertex, World};

/// A mesh of fewer bytes than this stays as it is.
const SMALL: usize = 4 * 1024;
/// Steps after which what was unpacked for somebody who asked is let go again, and how often that is done for one
/// mesh: one that is asked for time after time stays whole.
const LINGERS: u64 = 120;
const OFTEN: u8 = 3;

pub(crate) struct Stowed {
    vertices: Box<[u8]>,
    indices: Box<[u8]>,
    vertex_count: usize,
    pub(crate) index_count: usize,
    /// The box round its vertices, and how far the farthest of them is from its origin.
    pub(crate) low: Vec3,
    pub(crate) high: Vec3,
    pub(crate) reach: f32,
    /// Unpacked, once somebody has asked for the mesh.
    whole: OnceCell<Box<Mesh>>,
    /// The step by which it is let go again, once one has gone by since it was unpacked; and how often it was.
    until: Cell<Option<u64>>,
    times: Cell<u8>,
}

impl Stowed {
    /// A body is packed `exact`: how two of them hold each other goes by what their skins are to the last bit.
    fn new(vertices: &[Vertex], indices: &[u32], exact: bool) -> Option<Stowed> {
        // (the last bits of a number are noise to the codec, and finer than anybody sees)
        let to = |v: f32, fine: f32| (v * fine).round() / fine;
        let small: Vec<Vertex> = (vertices.iter().filter(|_| !exact))
            .map(|v| Vertex { pos: v.pos.map(|p| to(p, 4096.0)), normal: v.normal.map(|n| to(n, 1024.0)), color: v.color.map(|c| to(c, 1024.0)), uv: v.uv.map(|t| to(t, 8192.0)) })
            .collect();
        let vertices = if exact { vertices } else { &small[..] };
        let (mut low, mut high, mut reach) = (Vec3::MAX, Vec3::MIN, 0.0f32);
        for v in vertices {
            let at = Vec3::from_array(v.pos);
            (low, high, reach) = (low.min(at), high.max(at), reach.max(at.length_squared()));
        }
        // (not `encode_index_buffer`, which turns the corners of a triangle round)
        let packed = meshopt::encode_vertex_buffer(vertices).ok()?.into_boxed_slice();
        let order = meshopt::encode_index_sequence(indices, vertices.len()).ok()?.into_boxed_slice();
        let (vertex_count, index_count) = (vertices.len(), indices.len());
        Some(Stowed { vertices: packed, indices: order, vertex_count, index_count, low, high, reach: reach.sqrt(), whole: OnceCell::new(), until: Cell::new(None), times: Cell::new(0) })
    }

    /// The mesh whole again, with what `head` still tells of it.
    fn unpack(&self, head: &Mesh) -> Mesh {
        let vertices = meshopt::decode_vertex_buffer(&self.vertices, self.vertex_count).expect("packed here");
        let indices = meshopt::decode_index_sequence(&self.indices, self.index_count).expect("packed here");
        let mut mesh = Mesh::new(vertices, indices, head.material);
        (mesh.revision, mesh.made, mesh.wave) = (head.revision, head.made, head.wave);
        if !head.pulled.is_empty() {
            (mesh.pulled, mesh.parts, mesh.skeleton) = (head.pulled.clone(), head.parts.clone(), head.skeleton.clone());
            (mesh.hair, mesh.tail, mesh.strands, mesh.cloth) = (head.hair, head.tail.clone(), head.strands.clone(), head.cloth);
            mesh.lighter.clone_from(&head.lighter);
        }
        mesh
    }

    /// The bytes it holds.
    pub(crate) fn held(&self) -> usize {
        let whole = self.whole.get().map_or(0, |m| size_of_val(&*m.vertices) + size_of_val(&*m.indices));
        self.vertices.len() + self.indices.len() + whole
    }
}

/// The world's meshes by id. Indexing one gives it whole, unpacking it the first time; `head` gives it as it
/// lies, for what is told of it besides its vertices and indices.
#[derive(Default)]
pub(crate) struct Meshes(Vec<Mesh>);

impl Meshes {
    pub(crate) fn head(&self, id: usize) -> &Mesh {
        &self.0[id]
    }

    /// A copy unpacked to be used once and let go; none for a mesh that is there whole.
    pub(crate) fn passing(&self, id: usize) -> Option<Mesh> {
        let mesh = &self.0[id];
        mesh.stowed.as_ref().filter(|s| s.whole.get().is_none()).map(|s| s.unpack(mesh))
    }
}

impl Deref for Meshes {
    type Target = Vec<Mesh>;

    fn deref(&self) -> &Vec<Mesh> {
        &self.0
    }
}

impl DerefMut for Meshes {
    fn deref_mut(&mut self) -> &mut Vec<Mesh> {
        &mut self.0
    }
}

impl Index<usize> for Meshes {
    type Output = Mesh;

    fn index(&self, id: usize) -> &Mesh {
        let mesh = &self.0[id];
        mesh.stowed.as_ref().map_or(mesh, |s| s.whole.get_or_init(|| Box::new(s.unpack(mesh))))
    }
}

impl IndexMut<usize> for Meshes {
    /// To be changed, it is unpacked for good.
    fn index_mut(&mut self, id: usize) -> &mut Mesh {
        let mesh = &mut self.0[id];
        if let Some(mut stowed) = mesh.stowed.take() {
            let whole = stowed.whole.take().map_or_else(|| stowed.unpack(mesh), |w| *w);
            (mesh.vertices, mesh.indices) = (whole.vertices, whole.indices);
        }
        mesh
    }
}

impl World {
    /// Let go of what was unpacked for a while, and keep whole what is asked for again and again.
    pub(crate) fn restow(&mut self) {
        // (now and then will do)
        if !self.frame.is_multiple_of(30) {
            return;
        }
        for id in 0..self.meshes.len() {
            let Some(stowed) = self.meshes.0[id].stowed.as_mut().filter(|s| s.whole.get().is_some()) else { continue };
            match stowed.until.get() {
                None => stowed.until.set(Some(self.frame + LINGERS)),
                Some(until) if self.frame < until => {}
                Some(_) if stowed.times.get() + 1 < OFTEN => {
                    stowed.whole.take();
                    stowed.until.set(None);
                    stowed.times.set(stowed.times.get() + 1);
                }
                Some(_) => {
                    // (as for a change, but none is made)
                    let _ = &mut self.meshes[id];
                }
            }
        }
    }

    /// Stow those of the meshes from `from` on that are not read all the time.
    pub(crate) fn stow_meshes(&mut self, from: usize) {
        if from >= self.meshes.len() {
            return;
        }
        // what a thing or the grass is drawn with is read all the time, but for a body with bones. (Those only as a
        // world begins: what somebody puts on later is not worth a slow step.)
        let bodies = from == 0;
        let mut wanted = vec![true; self.meshes.len()];
        for mesh in self.things.iter().map(|t| t.mesh).chain(self.grass.iter().map(|g| g.mesh)) {
            if let Some(w) = wanted.get_mut(mesh).filter(|_| !bodies || self.meshes.0[mesh].pulled.is_empty()) {
                *w = false;
            }
        }
        let plain = |m: &Mesh| {
            let bends = bodies && !m.pulled.is_empty();
            m.stowed.is_none() && m.chunks.is_empty() && (bends || m.pulled.is_empty() && m.parts.is_empty() && m.skeleton.is_empty() && m.lighter.is_empty()
                && m.hair.is_none() && m.tail.is_none() && m.strands.is_none() && m.cloth.iter().all(Option::is_none))
        };
        let large = |m: &Mesh| size_of_val(&*m.vertices) + size_of_val(&*m.indices) >= SMALL;
        // (the slices alone go to the other threads, as not all of a mesh may)
        let todo: Vec<(usize, &[Vertex], &[u32], bool)> = (from..self.meshes.len())
            .filter(|&id| wanted[id] && plain(self.meshes.head(id)) && large(self.meshes.head(id)))
            .map(|id| (id, &self.meshes.head(id).vertices[..], &self.meshes.head(id).indices[..], !self.meshes.head(id).pulled.is_empty()))
            .collect();
        let (next, done) = (AtomicUsize::new(0), Mutex::new(Vec::with_capacity(todo.len())));
        let hands = std::thread::available_parallelism().map_or(1, usize::from).min(todo.len());
        std::thread::scope(|s| {
            for _ in 0..hands {
                s.spawn(|| {
                    while let Some(&(id, vertices, indices, exact)) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let Some(s) = Stowed::new(vertices, indices, exact) else { continue };
                        let parts = (id, s.vertices, s.indices, s.vertex_count, s.index_count, s.low, s.high, s.reach);
                        done.lock().expect("no hand panics").push(parts);
                    }
                });
            }
        });
        for (id, vertices, indices, vertex_count, index_count, low, high, reach) in done.into_inner().expect("no hand panics") {
            let mesh = &mut self.meshes.0[id];
            (mesh.vertices, mesh.indices) = Default::default();
            mesh.stowed = Some(Box::new(Stowed { vertices, indices, vertex_count, index_count, low, high, reach, whole: OnceCell::new(), until: Cell::new(None), times: Cell::new(0) }));
        }
    }
}

#[cfg(test)]
mod tests {
    use rapier3d::glamx::{Mat4, Vec3};

    use crate::{Batch, Input, Look, Mesh, Pose, World};

    #[test]
    fn a_mesh_that_no_thing_is_drawn_with_is_stowed_and_comes_back_as_it_was() {
        let mut world = World::new();
        let mut shape = Mesh::cuboid(Vec3::ONE, [0.3, 0.5, 0.7]);
        for k in 1..40 {
            shape = shape.with(Mesh::cuboid(Vec3::splat(k as f32 * 0.1), [0.3, 0.5, 0.7]), Pose::IDENTITY);
        }
        let (vertices, indices) = (bytemuck::cast_slice::<_, u8>(&shape.vertices).to_vec(), shape.indices.clone());
        let stowed = world.add_mesh(shape);
        let drawn = world.add_mesh(Mesh::cuboid(Vec3::ONE, [1.0; 3]));
        world.add_batch(Batch { name: "far".into(), levels: vec![(stowed, 500.0), (drawn, 900.0)], instances: vec![Mat4::IDENTITY], look: Look::Plain, shadows: false });
        world.step(&Input::default());
        let head = world.meshes.head(stowed);
        assert!(head.vertices.is_empty() && head.stowed.as_ref().is_some_and(|s| s.held() < vertices.len() / 2 && s.index_count == indices.len()));
        assert!(world.meshes.head(drawn).stowed.is_none(), "too small to be worth it");
        let back = world.meshes.passing(stowed).expect("stowed");
        assert_eq!(back.indices, indices);
        let was: &[[f32; size_of::<crate::Vertex>() / 4]] = bytemuck::cast_slice(&vertices);
        let now: &[[f32; size_of::<crate::Vertex>() / 4]] = bytemuck::cast_slice(&back.vertices);
        assert_eq!(was.len(), now.len());
        assert!(was.as_flattened().iter().zip(now.as_flattened()).all(|(a, b)| (a - b).abs() < 6e-4), "no more than half a millimetre off");
        assert_eq!(world.mesh(stowed).indices, indices);
        world.set_vertices(stowed, back.vertices);
        assert!(world.mistakes.is_empty() && world.meshes.head(stowed).stowed.is_none() && world.meshes.head(stowed).indices == indices);
    }

    #[test]
    fn a_body_is_stowed_with_its_bones_at_hand_and_let_go_again_after_it_was_asked_for() {
        let mut world = World::new();
        let mut shape = Mesh::cuboid(Vec3::ONE, [0.3, 0.5, 0.7]);
        for k in 1..40 {
            shape = shape.with(Mesh::cuboid(Vec3::splat(k as f32 * 0.1), [0.3, 0.5, 0.7]), Pose::IDENTITY);
        }
        shape.pulled = vec![crate::world::Pulled { bones: [0; 4], weights: [1.0, 0.0, 0.0, 0.0], hair: 0.0 }; shape.vertices.len()].into();
        shape.skeleton = vec![(None, Vec3::Y)];
        let (count, indices) = (shape.vertices.len(), shape.indices.clone());
        let body = world.add_mesh(shape);
        world.add_static("anna", body, Mat4::IDENTITY, None);
        let whole = |world: &World| world.meshes.head(body).stowed.as_ref().map(|s| s.whole.get().is_some());
        world.step(&Input::default());
        assert_eq!(whole(&world), Some(false), "drawn by a thing, and stowed");
        assert_eq!((world.meshes.head(body).pulled.len(), world.meshes.head(body).skeleton.len()), (count, 1));
        for time in 1..=super::OFTEN {
            let mesh = world.mesh(body);
            assert_eq!((mesh.vertices.len(), mesh.pulled.len(), mesh.skeleton.len()), (count, count, 1));
            assert_eq!(mesh.indices, indices);
            assert_eq!(whole(&world), Some(true));
            (0..super::LINGERS + 60).for_each(|_| world.step(&Input::default()));
            assert_eq!(whole(&world), (time < super::OFTEN).then_some(false), "asked for {time} times");
        }
        assert_eq!((world.meshes.head(body).vertices.len(), world.meshes.head(body).revision), (count, 0));
    }

    #[test]
    #[ignore = "says how long it takes: cargo test --release how_long_stowing_takes -- --ignored --nocapture"]
    fn how_long_stowing_takes() {
        // a town's worth: 300 MB of boxes, each mesh with its own places and colours
        let mut world = World::new();
        for n in 0..1700 {
            let made = |k: usize| Mesh::cuboid(Vec3::splat((n * 31 + k) as f32 % 97.0 * 0.07 + 0.1), [(n % 7) as f32 * 0.1, (k % 5) as f32 * 0.2, 0.5]);
            let shape = (1..170).fold(made(0), |shape, k| shape.with(made(k), Pose::from_translation(Vec3::new((k % 13) as f32 * 1.7, (k % 3) as f32, k as f32 * 0.31))));
            let mesh = world.add_mesh(shape);
            world.add_batch(Batch { name: "town".into(), levels: vec![(mesh, 500.0)], instances: Vec::new(), look: Look::Plain, shadows: false });
        }
        let bytes = |world: &World| world.meshes.iter().map(|m| size_of_val(&*m.vertices) + size_of_val(&*m.indices) + m.stowed.as_ref().map_or(0, |s| s.held())).sum::<usize>() >> 20;
        let before = bytes(&world);
        let began = std::time::Instant::now();
        world.stow_meshes(0);
        println!("stowed {before} MB into {} MB in {:.0} ms", bytes(&world), began.elapsed().as_secs_f32() * 1000.0);
        let began = std::time::Instant::now();
        let triangles: usize = (0..world.meshes.len()).map(|id| world.meshes.passing(id).map_or(0, |m| m.indices.len() / 3)).sum();
        println!("unpacked {triangles} triangles in {:.0} ms, {:.2} ms a mesh", began.elapsed().as_secs_f32() * 1000.0, began.elapsed().as_secs_f32() * 1000.0 / 1700.0);
    }
}
