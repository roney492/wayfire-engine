//! Drawn meshes as what can be run into: their triangles, made when first asked for, and which
//! copies of scenery are near a place.

use std::collections::{BTreeSet, HashMap};

use rapier3d::glamx::{Mat4, Vec3};
use rapier3d::parry::query::intersection_test;
use rapier3d::parry::shape::{Capsule, TriMesh};
use rapier3d::prelude::Pose;

use crate::{Look, World};

/// Scenery is filed by squares of ground of this side.
const CELL: f32 = 4.0;

/// A mesh as it is measured: its box, and its triangles once something is near it.
struct Shape {
    revision: u32,
    low: Vec3,
    high: Vec3,
    triangles: Option<Option<TriMesh>>,
}

#[derive(Default)]
pub(crate) struct Solids {
    /// By mesh, none for one not measured yet.
    shapes: Vec<Option<Shape>>,
    /// Which (batch, instance) reach into each square, and how many batches and changes there were.
    scenery: HashMap<(i32, i32), Vec<(usize, usize)>>,
    filed: (usize, u64),
}

impl Solids {
    /// File the scenery, if any has come, gone or moved: all but what gives way, shimmers or flies.
    pub(crate) fn file(&mut self, world: &World) {
        let now = (world.batches.len(), world.scenery.version);
        if self.filed == now {
            return;
        }
        self.filed = now;
        self.scenery.clear();
        for (b, batch) in world.batches.iter().enumerate() {
            if world.gives_way(&batch.name, batch.look) || matches!(batch.look, Look::Weed | Look::Fish | Look::Smoke | Look::Falls) {
                continue;
            }
            // what flies about, and what blows and shots leave, is not in anyone's way
            if batch.name == "dents" || batch.name.starts_with("shot_") || world.sprays.iter().any(|s| s.name == batch.name) {
                continue;
            }
            let Some(&(mesh, _)) = batch.levels.first() else { continue };
            for (i, &model) in batch.instances.iter().enumerate() {
                let (low, high) = self.takes_up(world, mesh, model);
                let square = |v: f32| (v / CELL).floor() as i32;
                for x in square(low.x)..=square(high.x) {
                    for z in square(low.z)..=square(high.z) {
                        self.scenery.entry((x, z)).or_default().push((b, i));
                    }
                }
            }
        }
    }

    fn shape(&mut self, world: &World, mesh: usize) -> &mut Shape {
        // (one that is stowed has no vertices here, and tells its box without them)
        let source = world.meshes.head(mesh);
        let fresh = || {
            let (mut low, mut high) = source.stowed.as_ref().map_or((Vec3::MAX, Vec3::MIN), |s| (s.low, s.high));
            for v in &source.vertices {
                low = low.min(Vec3::from_array(v.pos));
                high = high.max(Vec3::from_array(v.pos));
            }
            Shape { revision: source.revision, low, high, triangles: None }
        };
        if self.shapes.len() <= mesh {
            self.shapes.resize_with(world.meshes.len(), || None);
        }
        let shape = &mut self.shapes[mesh];
        if shape.as_ref().is_none_or(|s| s.revision != source.revision) {
            *shape = Some(fresh());
        }
        shape.as_mut().expect("just measured")
    }

    /// The triangles of a mesh, made the first time something is near it.
    pub(crate) fn triangles(&mut self, world: &World, mesh: usize) -> Option<&TriMesh> {
        let made = || {
            let passing = world.meshes.passing(mesh);
            let source = passing.as_ref().unwrap_or_else(|| &world.meshes[mesh]);
            let points = source.vertices.iter().map(|v| Vec3::from_array(v.pos)).collect();
            let faces = source.indices.chunks_exact(3).map(|f| [f[0], f[1], f[2]]).collect();
            TriMesh::new(points, faces).ok()
        };
        self.shape(world, mesh).triangles.get_or_insert_with(made).as_ref()
    }

    /// Whether any triangle of the mesh, drawn at `model`, passes into one of the capsules.
    pub(crate) fn meets(&mut self, world: &World, mesh: usize, model: Mat4, body: &[(Vec3, Vec3, f32)]) -> bool {
        let scale = [model.x_axis, model.y_axis, model.z_axis].map(|a| a.truncate().length());
        let widest = scale[0].max(scale[1]).max(scale[2]);
        // put away
        if scale[0].min(scale[1]).min(scale[2]) < 1e-4 {
            return false;
        }
        let into = model.inverse();
        let shape = self.shape(world, mesh);
        let (from, to) = (shape.low, shape.high);
        for &(a, b, radius) in body {
            let (a, b, radius) = (into.transform_point3(a), into.transform_point3(b), radius / widest);
            if (a.min(b) - radius).cmpgt(to).any() || (a.max(b) + radius).cmplt(from).any() {
                continue;
            }
            let Some(triangles) = self.triangles(world, mesh) else { return false };
            let limb = Capsule::new(a, b, radius);
            if intersection_test(&Pose::IDENTITY, triangles, &Pose::IDENTITY, &limb).is_ok_and(|hit| hit.intersecting) {
                return true;
            }
        }
        false
    }

    /// The box a drawn mesh takes up in the world.
    pub(crate) fn takes_up(&mut self, world: &World, mesh: usize, model: Mat4) -> (Vec3, Vec3) {
        let shape = self.shape(world, mesh);
        let (middle, half) = ((shape.low + shape.high) * 0.5, (shape.high - shape.low) * 0.5);
        let at = model.transform_point3(middle);
        let reach = model.x_axis.truncate().abs() * half.x
            + model.y_axis.truncate().abs() * half.y
            + model.z_axis.truncate().abs() * half.z;
        (at - reach, at + reach)
    }

    /// Which (batch, instance) may reach into the box.
    pub(crate) fn near(&self, world: &World, low: Vec3, high: Vec3) -> BTreeSet<(usize, usize)> {
        let square = |v: f32| (v / CELL).floor() as i32;
        let mut near = BTreeSet::new();
        for x in square(low.x)..=square(high.x) {
            for z in square(low.z)..=square(high.z) {
                near.extend(self.scenery.get(&(x, z)).into_iter().flatten().copied());
            }
        }
        // a batch moved since it was filed may have lost copies
        near.retain(|&(b, i)| i < world.batches[b].instances.len());
        near
    }
}
