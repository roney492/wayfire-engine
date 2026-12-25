//! What a scripted run watches for besides clips: something drawn through somebody, and somebody
//! on their way somewhere who gets no nearer. Only `--run` pays for it.

use std::collections::{BTreeSet, HashMap};

use rapier3d::glamx::{Mat4, Vec3};
use rapier3d::parry::query::intersection_test;
use rapier3d::parry::shape::{Capsule, TriMesh};
use rapier3d::prelude::Pose;

use crate::render::model_of;
use crate::{Look, World};

/// The body as `through` measures it: this far round the middle, from this far over the feet to the
/// top of the head.
const CORE: f32 = 0.18;
const FROM: f32 = 0.6;
const TO: f32 = 1.75;
/// The share of a limb's radius that counts for one held in a pose: a hand may rest on a table.
const HELD: f32 = 0.6;
/// Frames between looks for what is through somebody.
const EVERY: u64 = 3;
/// A walker with somewhere to go has so many seconds to get so much nearer to it, unless they are
/// on their way round something, going so far from where they were; but not for longer than `LOST`.
const PATIENCE: f32 = 8.0;
const NEARER: f32 = 0.25;
const ROAM: f32 = 2.0;
const LOST: f32 = 45.0;
/// Scenery is filed by squares of ground of this side.
const CELL: f32 = 4.0;

/// A mesh as it is measured: its box, and its triangles once something is near it.
struct Shape {
    revision: u32,
    low: Vec3,
    high: Vec3,
    triangles: Option<Option<TriMesh>>,
}

/// How one walker is getting on towards `to`: the nearest they have come and when, and where they
/// were when last seen to be going anywhere.
struct Going {
    to: Vec3,
    best: f32,
    nearer: u64,
    from: Vec3,
    moved: u64,
}

#[derive(Default)]
pub(crate) struct Watch {
    shapes: HashMap<usize, Shape>,
    /// Which (batch, instance) reach into each square, and how many batches there were.
    scenery: HashMap<(i32, i32), Vec<(usize, usize)>>,
    batches: usize,
    going: HashMap<String, Going>,
    told: BTreeSet<(&'static str, String, String)>,
}

/// A warning to tell: its kind and the rest of its line.
pub(crate) type Warning = (&'static str, String);

impl Watch {
    pub(crate) fn step(&mut self, world: &World) -> Vec<Warning> {
        let mut out = Vec::new();
        if world.paused {
            self.going.clear();
            return out;
        }
        if world.crowded && self.told.insert(("posed", String::new(), String::new())) {
            let posed: usize = world.things.iter().map(|t| t.bones.len()).sum();
            out.push(("posed", format!("bones={posed} limit={}", crate::render::POSABLE)));
        }
        self.stuck(world, &mut out);
        if world.frame % EVERY == 0 {
            self.through(world, &mut out);
        }
        out
    }

    fn stuck(&mut self, world: &World, out: &mut Vec<Warning>) {
        let people = world.people();
        for person in &people {
            let Some(to) = person.to else {
                self.going.remove(person.name);
                continue;
            };
            let far = Vec3::new(to.x - person.feet.x, 0.0, to.z - person.feet.z).length();
            let new = || Going { to, best: far, nearer: world.frame, from: person.feet, moved: world.frame };
            let held = self.going.entry(person.name.into()).or_insert_with(new);
            if held.to.distance(to) > 0.5 || far < 0.3 || far <= held.best - NEARER {
                *held = new();
            } else if person.feet.distance(held.from) > ROAM {
                (held.from, held.moved) = (person.feet, world.frame);
            }
            let ago = |frame: u64| (world.frame - frame) as f32 * crate::DT;
            if ago(held.moved) > PATIENCE || ago(held.nearer) > LOST {
                let seconds = if ago(held.moved) > PATIENCE { PATIENCE } else { LOST };
                (held.nearer, held.moved) = (world.frame, world.frame);
                let goal = format!("{:.0},{:.0}", to.x, to.z);
                if !self.told.insert(("stuck", person.name.into(), goal)) {
                    continue;
                }
                let others = people.iter().filter(|o| o.name != person.name && o.feet.distance(person.feet) < 1.5);
                let loose = world.loose_near(person.feet, 1.2);
                let near: Vec<&str> = others.map(|o| o.name).chain(loose).collect();
                let at = person.feet;
                out.push(("stuck", format!(
                    "a={} at={:.1},{:.1},{:.1} to={:.1},{:.1} near={} seconds={seconds:.0}",
                    person.name, at.x, at.y, at.z, to.x, to.z,
                    if near.is_empty() { "nothing".into() } else { near.join(",") },
                )));
            }
        }
    }

    fn shape(&mut self, world: &World, mesh: usize) -> &mut Shape {
        let source = &world.meshes[mesh];
        let fresh = || {
            let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
            for v in &source.vertices {
                low = low.min(Vec3::from_array(v.pos));
                high = high.max(Vec3::from_array(v.pos));
            }
            Shape { revision: source.revision, low, high, triangles: None }
        };
        let shape = self.shapes.entry(mesh).or_insert_with(fresh);
        if shape.revision != source.revision {
            *shape = fresh();
        }
        shape
    }

    /// Whether any triangle of the mesh, drawn at `model`, passes into one of the capsules.
    fn meets(&mut self, world: &World, mesh: usize, model: Mat4, body: &[(Vec3, Vec3, f32)]) -> bool {
        let scale = [model.x_axis, model.y_axis, model.z_axis].map(|a| a.truncate().length());
        let widest = scale[0].max(scale[1]).max(scale[2]);
        // put away
        if scale[0].min(scale[1]).min(scale[2]) < 1e-4 {
            return false;
        }
        let into = model.inverse();
        let shape = self.shape(world, mesh);
        for &(a, b, radius) in body {
            let (a, b, radius) = (into.transform_point3(a), into.transform_point3(b), radius / widest);
            if (a.min(b) - radius).cmpgt(shape.high).any() || (a.max(b) + radius).cmplt(shape.low).any() {
                continue;
            }
            let triangles = shape.triangles.get_or_insert_with(|| {
                let source = &world.meshes[mesh];
                let points = source.vertices.iter().map(|v| Vec3::from_array(v.pos)).collect();
                let faces = source.indices.chunks_exact(3).map(|f| [f[0], f[1], f[2]]).collect();
                TriMesh::new(points, faces).ok()
            });
            let Some(triangles) = triangles else { return false };
            let limb = Capsule::new(a, b, radius);
            if intersection_test(&Pose::IDENTITY, triangles, &Pose::IDENTITY, &limb).is_ok_and(|hit| hit.intersecting) {
                return true;
            }
        }
        false
    }

    /// The box a drawn mesh takes up in the world.
    fn takes_up(&mut self, world: &World, mesh: usize, model: Mat4) -> (Vec3, Vec3) {
        let shape = self.shape(world, mesh);
        let (middle, half) = ((shape.low + shape.high) * 0.5, (shape.high - shape.low) * 0.5);
        let at = model.transform_point3(middle);
        let reach = model.x_axis.truncate().abs() * half.x
            + model.y_axis.truncate().abs() * half.y
            + model.z_axis.truncate().abs() * half.z;
        (at - reach, at + reach)
    }

    fn through(&mut self, world: &World, out: &mut Vec<Warning>) {
        if self.batches != world.batches.len() {
            self.batches = world.batches.len();
            self.scenery.clear();
            for (b, batch) in world.batches.iter().enumerate() {
                if world.gives_way(&batch.name, batch.look) || batch.look == Look::Glass {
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
        for person in world.people() {
            let body: Vec<_> = if person.held {
                person.limbs.iter().map(|&(a, b, r)| (a, b, r * HELD)).collect()
            } else {
                vec![(person.feet + Vec3::Y * (FROM + CORE), person.feet + Vec3::Y * (TO - CORE), CORE)]
            };
            let low = body.iter().map(|&(a, b, r)| a.min(b) - r).fold(Vec3::MAX, Vec3::min);
            let high = body.iter().map(|&(a, b, r)| a.max(b) + r).fold(Vec3::MIN, Vec3::max);
            let apart = |(from, to): (Vec3, Vec3)| low.cmpgt(to).any() || high.cmplt(from).any();
            let mut found = Vec::new();
            for (i, thing) in world.things.iter().enumerate() {
                if matches!(thing.look, Look::Ground | Look::Water | Look::Glass)
                    || world.gives_way(&thing.name, thing.look)
                    || world.is_person(thing.body)
                {
                    continue;
                }
                let model = model_of(world, i);
                if !apart(self.takes_up(world, thing.mesh, model)) && self.meets(world, thing.mesh, model, &body) {
                    found.push(thing.name.as_str());
                }
            }
            let square = |v: f32| (v / CELL).floor() as i32;
            let mut near = BTreeSet::new();
            for x in square(low.x)..=square(high.x) {
                for z in square(low.z)..=square(high.z) {
                    near.extend(self.scenery.get(&(x, z)).into_iter().flatten().copied());
                }
            }
            for (b, i) in near {
                let batch = &world.batches[b];
                let (mesh, model) = (batch.levels[0].0, batch.instances[i]);
                if !apart(self.takes_up(world, mesh, model)) && self.meets(world, mesh, model, &body) {
                    found.push(batch.name.as_str());
                }
            }
            for name in found {
                if world.allowed("through", name) || !self.told.insert(("through", person.name.into(), name.into())) {
                    continue;
                }
                let at = person.feet;
                out.push(("through", format!("a={} b={name} at={:.1},{:.1},{:.1}", person.name, at.x, at.y, at.z)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Batch, Mesh, SharedShape, Steer, Terrain, run_script};

    fn flat() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(16, 2.0, |_, _| 0.0));
        world
    }

    /// A shelf of leaves or wood at head height, drawn and not solid, three metres ahead.
    fn shelf(look: Look) -> World {
        let mut world = flat();
        let mesh = world.add_mesh(Mesh::cuboid(Vec3::new(1.0, 0.02, 0.3), [1.0; 3]));
        let at = Mat4::from_translation(Vec3::new(0.0, 1.55, 3.0));
        world.add_batch(Batch { name: "bough".into(), levels: vec![(mesh, 100.0)], instances: vec![at], look, shadows: false });
        world.add_player(Vec3::ZERO, 0.0);
        world
    }

    #[test]
    fn a_thing_through_somebody_is_told_unless_it_gives_way() {
        let script = "wait 10\nexpect warnings.through 0\nforward 120\nexpect warnings.through 1\nexpect clips 0";
        assert_eq!(run_script(shelf(Look::Plain), script), 0);
        // leaves bend, and so may anything the game says does, or is meant to be walked through
        let script = "wait 10\nforward 120\nexpect warnings 0";
        assert_eq!(run_script(shelf(Look::Foliage), script), 0);
        let mut world = shelf(Look::Plain);
        world.bends("bough");
        assert_eq!(run_script(world, script), 0);
        let mut world = shelf(Look::Plain);
        world.allow("through", "bough");
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn a_thing_with_no_shape_counts_and_one_put_away_does_not() {
        let mut world = flat();
        let mesh = world.add_mesh(Mesh::cuboid(Vec3::splat(0.1), [1.0; 3]));
        world.add_static("rag", mesh, Mat4::from_translation(Vec3::new(0.0, 1.2, 0.0)), None);
        world.add_static("away", mesh, Mat4::from_scale(Vec3::ZERO), None);
        world.add_player(Vec3::ZERO, 0.0);
        assert_eq!(run_script(world, "wait 10\nexpect warnings 1\nexpect warnings.through 1"), 0);
    }

    #[test]
    fn a_walker_who_gets_no_nearer_is_told() {
        let mut world = flat();
        world.add_box("wall", Vec3::new(0.0, 1.0, 2.0), Vec3::new(3.0, 1.0, 0.2), [1.0; 3], false);
        world.add_walker("anna", Vec3::ZERO, 0.0);
        world.add_walker("bo", Vec3::new(5.0, 0.0, 0.0), 0.0);
        // anna walks into the wall on her way to what is past it; bo only stands; cy goes the long way
        // round, getting no nearer for a long while but getting along
        world.add_walker("cy", Vec3::new(-6.0, 0.0, -6.0), 0.0);
        let to = |z| Some(Vec3::new(0.0, 0.0, z));
        world.on_step(move |w| {
            w.steer("anna", Steer { go: Vec3::Z, to: to(4.0), ..Default::default() });
            w.steer("cy", Steer { go: Vec3::X * 0.3, to: Some(Vec3::new(-6.0, 0.0, 9.0)), ..Default::default() });
        });
        let script = "wait 400\nexpect warnings.stuck 0\nwait 200\nexpect warnings.stuck 1\nwait 600\nexpect warnings 1";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn a_solid_that_only_walkers_meet() {
        let mut world = flat();
        world.add_thicket("bush", SharedShape::cylinder(1.0, 0.4), Pose::from_translation(Vec3::new(0.0, 1.0, -2.0)));
        world.add_player(Vec3::ZERO, 0.0);
        for _ in 0..60 {
            world.step(&crate::Input::default());
        }
        let (eye, target) = world.camera();
        assert!(eye.distance(target) > 4.0, "the camera sees through it: {eye} {target}");
        // walking backwards into it stops against it
        assert_eq!(run_script(world, "back 200\nexpect z > -1.4\nexpect z < -1.2\nexpect clips 0"), 0);
    }
}
