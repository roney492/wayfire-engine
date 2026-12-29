//! Scenery that changes: one copy of a batch taken out, moved or put back at every level of detail,
//! what was solid of it taken away with it, a mesh made anew, and a loose thing to stand in its place,
//! which may tip about a line before it is let go and is scenery again once it lies still.

use std::collections::{BTreeMap, BTreeSet};

use rapier3d::glamx::{Mat4, Vec3};
use rapier3d::prelude::*;

use crate::world::{Batch, FIXED, Grass, LOOSE, Look, Mesh, Print, Thing, UNSEEN, World, loose_groups};

/// Something solid from `add_solid` or `add_thicket`, to take away or put back.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Solid(pub(crate) ColliderHandle);

/// What has been done to the scenery.
#[derive(Default)]
pub(crate) struct Scenery {
    /// The copies that are not as they were made, by batch and number, and how they were.
    changed: BTreeMap<(usize, usize), Mat4>,
    /// Patches of grass that were grown again.
    regrown: BTreeSet<(i32, i32)>,
    /// Those only swayed since they were last put anywhere.
    swayed: BTreeSet<(usize, usize)>,
    /// Counts the changes to where copies are, for whoever files them by place.
    pub(crate) version: u64,
    /// What is solid and has been taken away for now, and how many more of them there are for good than
    /// when play began.
    off: BTreeSet<(u32, u32)>,
    pub(crate) solids: i64,
    /// Loose things held to a line, and the unmoving body that holds them.
    tethers: Vec<(RigidBodyHandle, RigidBodyHandle)>,
}

impl Scenery {
    /// Only what differs from how it was made: scenery put back as it was prints as if never touched.
    pub(crate) fn print(&self, batches: &[Batch], grass: Option<&Grass>, print: &mut Print) {
        for &(batch, index) in self.changed.keys() {
            print.add(batch as u64);
            print.add(index as u64);
            print.floats(&batches[batch].instances[index].to_cols_array());
        }
        for patch in &self.regrown {
            print.add(patch.0 as u64);
            print.add(patch.1 as u64);
            let tufts = grass.and_then(|g| g.patches.get(patch));
            tufts.into_iter().flatten().for_each(|tuft| print.floats(&tuft.to_cols_array()));
        }
        self.off.iter().for_each(|&(a, _)| print.add(a as u64));
        if self.solids != 0 {
            print.add(self.solids as u64);
        }
    }
}

impl World {
    /// Where a copy in a batch stands; `Mat4::ZERO` for one that has been taken out.
    pub fn instance(&self, batch: usize, index: usize) -> Option<Mat4> {
        self.batches.get(batch)?.instances.get(index).copied()
    }

    /// One more copy in a batch, for good; gives its number. One not wanted for now can be `Mat4::ZERO`.
    pub fn add_instance(&mut self, batch: usize, at: Mat4) -> usize {
        let Some(held) = self.batches.get_mut(batch) else {
            self.mistake(format!("add_instance: there is no batch {batch}"));
            return 0;
        };
        held.instances.push(Mat4::ZERO);
        let index = held.instances.len() - 1;
        self.set_instance(batch, index, at);
        index
    }

    /// Where the tufts of a patch of grass stand; none, if it is too far from the player to be there.
    pub fn tufts(&self, patch: (i32, i32)) -> &[Mat4] {
        self.grass.as_ref().and_then(|g| g.patches.get(&patch)).map_or(&[], Vec::as_slice)
    }

    /// Ask `Grass::place` for a patch again, now that its answer is another: grass that has been cut.
    pub fn regrow(&mut self, patch: (i32, i32)) {
        self.scenery.regrown.insert(patch);
        let Some(mut grass) = self.grass.take() else { return };
        if grass.patches.contains_key(&patch) {
            let tufts = (grass.place)(self, patch.0, patch.1);
            grass.patches.insert(patch, tufts);
        }
        self.grass = Some(grass);
    }

    /// Put one copy of a batch (the number `add_batch` gave) somewhere else, at every level of
    /// detail; `Mat4::ZERO` takes it out, and its number stays its own. What is solid of it is the
    /// game's to move: see `add_solid`.
    pub fn set_instance(&mut self, batch: usize, index: usize, at: Mat4) {
        if self.instance(batch, index) == Some(at) && !self.scenery.swayed.contains(&(batch, index)) {
            return;
        }
        self.sway_instance(batch, index, at);
        self.scenery.swayed.remove(&(batch, index));
        self.scenery.version += 1;
        if self.batches.get(batch).is_some_and(|b| b.shadows) {
            self.still += 1;
        }
    }

    /// The same for one that shakes where it stands or is on its way, each step of it: much cheaper,
    /// as its far shadow is not drawn again and nobody is warned of walking through it. Say where it
    /// ends up with `set_instance`.
    pub fn sway_instance(&mut self, batch: usize, index: usize, at: Mat4) {
        let Some(held) = self.batches.get_mut(batch).and_then(|b| b.instances.get_mut(index)) else {
            return self.mistake(format!("set_instance: there is no copy {index} in batch {batch}"));
        };
        let was = std::mem::replace(held, at);
        self.scenery.swayed.insert((batch, index));
        let made = *self.scenery.changed.entry((batch, index)).or_insert(was);
        if made == at {
            self.scenery.changed.remove(&(batch, index));
        }
    }

    /// Make a mesh anew, with any number of vertices, wherever it is drawn. `set_vertices` is
    /// cheaper for one that keeps its number.
    pub fn set_mesh(&mut self, id: usize, mesh: Mesh) {
        let count = self.materials.len();
        if mesh.material.is_some_and(|m| m >= count) || id >= self.meshes.len() {
            return self.mistake(format!("set_mesh: mesh {id} or its material does not exist"));
        }
        let old = self.meshes.head(id);
        let (revision, made) = (old.revision + 1, old.made + 1);
        // ground in pieces is in the far maps however it moves; a thing only while it stays put
        let cut_up = !old.chunks.is_empty() || !mesh.chunks.is_empty();
        self.meshes[id] = Mesh { revision, made, ..mesh };
        let stays = |t: &Thing| t.mesh == id && (cut_up || !t.moved && self.physics.bodies[t.body].is_fixed());
        if self.things.iter().any(stays) || self.batches.iter().any(|b| b.levels.iter().any(|&(mesh, _)| mesh == id)) {
            self.still += 1;
        }
    }

    /// The same for a batch's mesh at one level of detail, the nearest being 0.
    pub fn set_level(&mut self, batch: usize, level: usize, mesh: Mesh) {
        match self.batches.get(batch).and_then(|b| b.levels.get(level)) {
            Some(&(id, _)) => self.set_mesh(id, mesh),
            None => self.mistake(format!("set_level: batch {batch} has no level {level}")),
        }
    }

    /// Whether what `add_solid` gave stands in the way; it can be put back.
    pub fn enable_solid(&mut self, solid: Solid, on: bool) {
        self.wake_against(solid.0);
        if let Some(collider) = self.physics.colliders.get_mut(solid.0) {
            collider.set_enabled(on);
            let key = solid.0.into_raw_parts();
            if on { self.scenery.off.remove(&key) } else { self.scenery.off.insert(key) };
        }
    }

    /// Take out for good the batch `add_batch` gave this number and every one added after it, as a
    /// game does with a whole map's to lay another. Their numbers are given again. What was solid of
    /// them is the game's to take, with `remove_solid`; the meshes stay, to be drawn again.
    pub fn drop_batches_from(&mut self, first: usize) {
        if first >= self.batches.len() {
            return;
        }
        self.batches.truncate(first);
        // the fires' batches come at the first burn: if they went too, the next burn makes them anew
        self.fires.drawn &= self.batches.iter().any(|b| b.name == crate::fire::BATCHES[0]);
        self.scenery.changed.retain(|&(batch, _), _| batch < first);
        self.scenery.swayed.retain(|&(batch, _)| batch < first);
        // as many batches may come again: who files them by place is to do it anew
        self.scenery.version += 1;
        self.still += 1;
    }

    /// Take away for good what `add_solid` gave.
    pub fn remove_solid(&mut self, solid: Solid) {
        self.wake_against(solid.0);
        if self.physics.colliders.get(solid.0).is_some() {
            self.physics.remove_collider(solid.0);
            self.scenery.off.remove(&solid.0.into_raw_parts());
            self.scenery.solids -= 1;
        }
    }

    /// What leans on it is not to hang in the air asleep.
    fn wake_against(&mut self, solid: ColliderHandle) {
        let others: Vec<_> = self
            .physics
            .contact_pairs_with(solid)
            // what has been removed since the last step may still be in a pair
            .filter_map(|p| self.physics.colliders.get(if p.collider1 == solid { p.collider2 } else { p.collider1 })?.parent())
            .collect();
        others.into_iter().for_each(|body| self.physics.wake_up(body, true));
    }

    /// Let `clear_at`, `first_hit` and the like find what has been added so far. A step does this by itself, and
    /// before the first of them nothing is found: for a game that puts things where there is room for them.
    pub fn find_solids(&mut self) {
        let physics = &mut self.physics;
        for (solid, collider) in physics.colliders.iter() {
            physics.broad_phase.set_aabb(&physics.integration_parameters, solid, collider.compute_aabb());
        }
    }

    /// Whether a shape would be clear of all that never moves, the ground too. Nothing is found before the
    /// first step or `find_solids`.
    pub fn clear_at(&self, shape: &SharedShape, at: Pose) -> bool {
        crate::loading::breathe();
        let fixed = |_: ColliderHandle, c: &Collider| c.parent().is_none_or(|b| self.physics.bodies[b].is_fixed());
        let filter = QueryFilter::default().predicate(&fixed);
        self.physics.query_pipeline_with_filter(filter).intersect_shape(at, shape.as_ref()).next().is_none()
    }

    /// What stands about a point and never moves: every solid within `reach` of it, by name, but the
    /// ground (`height_at` has that) and the bushes loose things go through. What falls and draws
    /// soft parts of its own, boughs or cloth, lays them against these.
    pub fn solids_near(&self, center: Vec3, reach: f32) -> Vec<(&str, SharedShape, Pose)> {
        let stands = |_: ColliderHandle, c: &Collider| {
            let fixed = c.parent().is_none_or(|b| self.physics.bodies[b].is_fixed());
            fixed && c.is_enabled() && Some(c.user_data as usize) != self.ground && c.collision_groups().filter.contains(LOOSE)
        };
        let filter = QueryFilter::default().predicate(&stands);
        let ball = SharedShape::ball(reach);
        let pipeline = self.physics.query_pipeline_with_filter(filter);
        let found = pipeline.intersect_shape(Pose::from_translation(center), ball.as_ref());
        found.map(|(_, c)| (self.name(c.user_data as usize), c.shared_shape().clone(), *c.position())).collect()
    }

    /// A loose thing that is solid and moves like any other but is not drawn: the game draws it, as
    /// by keeping a copy of a batch where `thing_pose` says it is. `damping` is how fast it loses its
    /// speed and its spin of itself, a share a second.
    pub fn add_loose(&mut self, name: &str, at: Pose, shape: ColliderBuilder, damping: [f32; 2]) {
        let id = self.name_id(name);
        let body = RigidBodyBuilder::dynamic()
            .pose(at)
            .ccd_enabled(true)
            // so that something long and heavy meets the ground before it is in it
            .soft_ccd_prediction(0.3)
            .linear_damping(damping[0])
            .angular_damping(damping[1]);
        let body = self.physics.insert_body(body);
        self.physics.insert_collider(shape.user_data(id as u128).collision_groups(loose_groups()), Some(body));
        let mesh = self.add_mesh(Mesh::new(Vec::new(), Vec::new(), None));
        let (name, look, local) = (name.into(), Look::Plain, Mat4::IDENTITY);
        self.things.push(Thing { name, mesh, look, body, local, moved: false, bones: Vec::new(), worn: Default::default(), sway: Default::default(), hidden: false, tint: [1.0; 4], wave: [0.0; 4] });
    }

    fn loose_body(&self, name: &str) -> Option<RigidBodyHandle> {
        let body = self.things.iter().find(|t| t.name == name)?.body;
        self.physics.bodies[body].is_dynamic().then_some(body)
    }

    /// Hold a loose thing to a line through `at` along `axis`, about which alone it can turn, until
    /// `untether`: what tips over an edge. False if nothing loose has this name.
    pub fn tether(&mut self, name: &str, at: Vec3, axis: Vec3) -> bool {
        let Some(body) = self.loose_body(name) else { return false };
        self.untether(name);
        let post = self.physics.insert_body(RigidBodyBuilder::fixed().translation(at));
        let pose = *self.physics.bodies[body].position();
        let axis = axis.normalize_or(Vec3::X);
        let mut joint = RevoluteJointBuilder::new(axis)
            .local_anchor1(Vec3::ZERO)
            .local_anchor2(pose.inverse_transform_point(at))
            .build();
        // the line is the world's, however the thing is turned as it is tied
        joint.data.set_local_axis1(axis);
        joint.data.set_local_axis2(pose.rotation.inverse() * axis);
        self.physics.insert_impulse_joint(post, body, joint);
        self.scenery.tethers.push((body, post));
        true
    }

    /// Let go of what `tether` holds.
    pub fn untether(&mut self, name: &str) {
        let body = self.things.iter().find(|t| t.name == name).map(|t| t.body);
        let gone = |b: RigidBodyHandle| !self.physics.bodies.contains(b);
        let (loose, held) = std::mem::take(&mut self.scenery.tethers)
            .into_iter()
            .partition(|&(b, _)| Some(b) == body || gone(b));
        self.scenery.tethers = held;
        let loose: Vec<(RigidBodyHandle, RigidBodyHandle)> = loose;
        for (_, post) in loose {
            self.physics.remove_body(post);
        }
    }

    /// See that a loose thing turns about `axis` at least so fast, in radians a second: a tethered one
    /// about its line. One that turns that way faster is left alone.
    pub fn turn_at_least(&mut self, name: &str, axis: Vec3, speed: f32) -> bool {
        let Some(handle) = self.loose_body(name) else { return false };
        let post = self.scenery.tethers.iter().find(|t| t.0 == handle).map(|t| self.physics.bodies[t.1].translation());
        let body = &mut self.physics.bodies[handle];
        let axis = axis.normalize_or(Vec3::Y);
        if body.angvel().dot(axis) < speed {
            body.set_angvel(axis * speed, true);
            if let Some(post) = post {
                let arm = body.center_of_mass() - post;
                body.set_linvel(axis.cross(arm) * speed, true);
            }
        }
        true
    }

    /// How fast a loose thing loses its speed and its spin of itself, as `add_loose` was given them.
    pub fn set_damping(&mut self, name: &str, damping: [f32; 2]) {
        if let Some(body) = self.loose_body(name) {
            let body = &mut self.physics.bodies[body];
            body.set_linear_damping(damping[0]);
            body.set_angular_damping(damping[1]);
        }
    }

    /// Whether a loose thing touches anything that could go from under it: a person, or another loose
    /// thing. One that does is not to be made scenery.
    pub fn on_loose(&self, name: &str) -> bool {
        let Some(handle) = self.loose_body(name) else { return false };
        let moves = |c: ColliderHandle| {
            let parent = self.physics.colliders.get(c).and_then(|c| c.parent());
            parent.is_some_and(|b| b != handle && !self.physics.bodies[b].is_fixed())
        };
        self.physics.bodies[handle].colliders().iter().any(|&c| {
            let touching = |p: &ContactPair| p.has_any_active_contact() && (moves(p.collider1) || moves(p.collider2));
            self.physics.contact_pairs_with(c).any(touching)
        })
    }

    /// A loose thing is scenery from now on: it stays as it lies, is stood on and walked into, and
    /// nothing pushes it. The camera sees past it.
    pub fn settle(&mut self, name: &str) -> bool {
        let Some(body) = self.loose_body(name) else { return false };
        self.untether(name);
        self.physics.bodies[body].set_body_type(RigidBodyType::Fixed, true);
        let groups = InteractionGroups::new(FIXED | UNSEEN, Group::ALL, InteractionTestMode::And);
        for &c in self.physics.bodies[body].colliders() {
            self.physics.colliders[c].set_collision_groups(groups);
        }
        self.still += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Frame, Renderer};
    use crate::{Input, Terrain, run_script};

    fn flat() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(256, 2.0, |_, _| 0.0));
        world
    }

    /// Two posts, the first three metres ahead, near and far, and what is solid of them.
    fn posts(world: &mut World) -> (usize, [Solid; 2]) {
        let levels = [30.0, 400.0].map(|reach| (world.add_mesh(Mesh::cuboid(Vec3::new(0.3, 2.0, 0.3), [1.0; 3])), reach)).to_vec();
        let at = [3.0, 9.0].map(|z| Vec3::new(0.0, 2.0, z));
        let instances = at.map(Mat4::from_translation).to_vec();
        let batch = world.add_batch(Batch { name: "post".into(), levels, instances, look: Look::Plain, shadows: true });
        (batch, at.map(|at| world.add_solid("post", SharedShape::cuboid(0.3, 2.0, 0.3), Pose::from_translation(at))))
    }

    /// A pole two metres long standing at the origin.
    fn pole(world: &mut World, at: Vec3) {
        let shape = ColliderBuilder::compound(vec![(Pose::IDENTITY, SharedShape::capsule(-Vec3::Y * 0.9, Vec3::Y * 0.9, 0.1))]);
        world.add_loose("pole", Pose::from_translation(at), shape.density(600.0), [0.0, 0.2]);
    }

    fn steps(world: &mut World, count: usize) {
        (0..count).for_each(|_| world.step(&Input::default()));
    }

    #[test]
    fn what_has_just_been_added_can_be_found() {
        let mut world = flat();
        world.add_solid("post", SharedShape::cylinder(1.0, 0.2), Pose::from_translation(Vec3::new(3.0, 1.0, 0.0)));
        let free = |world: &World| world.clear_at(&SharedShape::ball(0.5), Pose::from_translation(Vec3::new(3.0, 1.0, 0.0)));
        assert!(free(&world), "not before");
        world.find_solids();
        assert!(!free(&world));
        assert_eq!(world.first_hit(Vec3::Y, Vec3::X, 9.0).map(|h| h.0), Some("post"));
        world.step(&Input::default());
        assert!(!free(&world), "nor lost by a step");
    }

    #[test]
    fn a_maps_batches_and_ground_make_way_for_anothers() {
        let mut world = flat();
        let (first, _) = posts(&mut world);
        let (batch, solids) = posts(&mut world);
        world.set_instance(batch, 0, Mat4::ZERO);
        // a fire's batches come after the map's, and go with them
        let burn = |world: &mut World| world.set_fire("camp", crate::Fire::at(Vec3::ZERO, 1.0, 1.0));
        burn(&mut world);
        let (grounds, colliders) = (world.things.len(), world.physics.colliders.len());
        world.drop_batches_from(batch);
        burn(&mut world);
        assert!(world.batches.iter().any(|b| b.name == crate::fire::BATCHES[0]), "it burns again");
        world.drop_batches_from(batch);
        solids.into_iter().for_each(|solid| world.remove_solid(solid));
        world.set_terrain(Terrain::from_fn(256, 2.0, |_, _| 3.0));
        assert!(world.instance(batch, 0).is_none() && world.instance(first, 0).is_some());
        assert!(world.scenery.changed.is_empty());
        assert_eq!((world.things.len(), world.physics.colliders.len()), (grounds, colliders - 2));
        assert_eq!(world.height_at(0.0, 0.0), Some(3.0));
        // the numbers are given again
        assert_eq!(posts(&mut world).0, batch);
        steps(&mut world, 2);
    }

    #[test]
    fn a_copy_is_taken_out_and_put_back() {
        let mut world = flat();
        let (batch, solids) = posts(&mut world);
        world.add_player(Vec3::ZERO, 0.0);
        let (print, still) = (world.fingerprint(), world.still);
        let was = world.instance(batch, 0).unwrap();
        world.set_instance(batch, 0, Mat4::ZERO);
        world.enable_solid(solids[0], false);
        assert_eq!(world.instance(batch, 0), Some(Mat4::ZERO));
        assert_eq!(world.still, still + 1, "the far shadow is drawn again");
        assert_ne!(world.fingerprint(), print);
        world.sway_instance(batch, 1, Mat4::from_translation(Vec3::Y));
        assert_eq!(world.still, still + 1, "but not for a tremble");
        world.set_instance(batch, 1, Mat4::from_translation(Vec3::Y));
        assert_eq!(world.still, still + 2, "until it has come to rest there");
        // a copy that does not exist is a mistake that is told, and no more
        world.set_instance(batch, 7, was);
        world.set_level(batch, 2, Mesh::cuboid(Vec3::ONE, [1.0; 3]));
        assert_eq!(world.mistakes.len(), 2);
        world.set_instance(batch, 0, was);
        world.sway_instance(batch, 1, Mat4::from_translation(Vec3::new(0.0, 2.0, 9.0)));
        world.enable_solid(solids[0], true);
        assert_eq!(world.fingerprint(), print, "put back as it was, nothing has changed");
    }

    #[test]
    fn what_is_taken_out_stops_nobody_and_is_not_walked_through() {
        let script = "wait 5\nforward 200\nexpect warnings 0\nexpect clips 0\nexpect z ";
        let mut world = flat();
        posts(&mut world);
        world.add_player(Vec3::ZERO, 0.0);
        assert_eq!(run_script(world, &format!("{script}< 3")), 0);
        let mut world = flat();
        let (batch, solids) = posts(&mut world);
        world.add_player(Vec3::ZERO, 0.0);
        world.set_instance(batch, 0, Mat4::ZERO);
        world.remove_solid(solids[0]);
        world.remove_solid(solids[0]);
        assert_eq!(run_script(world, &format!("{script}> 4")), 0);
    }

    #[test]
    fn a_tethered_thing_tips_over_its_edge_and_lies_down_for_good() {
        let mut world = flat();
        pole(&mut world, Vec3::new(0.0, 2.05, 0.0));
        // about the foot, towards +Z
        let foot = Vec3::new(0.0, 1.05, 0.0);
        assert!(world.tether("pole", foot, Vec3::X) && !world.tether("nobody", foot, Vec3::X));
        world.turn_at_least("pole", Vec3::X, 0.6);
        for _ in 0..40 {
            world.step(&Input::default());
            let pose = world.thing_pose("pole").unwrap();
            assert!((pose.transform_point(-Vec3::Y)).distance(foot) < 0.03, "the foot stays on the edge");
        }
        let up = world.thing_pose("pole").unwrap().rotation * Vec3::Y;
        assert!(up.z > 0.3 && up.x.abs() < 0.01, "{up}");
        world.untether("pole");
        world.set_damping("pole", [0.5, 2.0]);
        steps(&mut world, 400);
        let at = world.thing_pose("pole").unwrap();
        assert!((0.08..0.13).contains(&at.translation.y), "it lies on the ground: {at:?}");
        // now it is scenery: the ground for whoever stands on it, and nothing moves it
        assert!(world.settle("pole") && !world.settle("pole"));
        assert!(!world.turn_at_least("pole", Vec3::X, 5.0));
        let shape = SharedShape::ball(0.05);
        assert!(!world.clear_at(&shape, at) && world.clear_at(&shape, Pose::from_translation(Vec3::Y * 9.0)));
        steps(&mut world, 30);
        // and it is one of the solids about, as a bush and the ground are not
        world.add_thicket("bush", SharedShape::ball(0.5), at);
        steps(&mut world, 1);
        let about: Vec<&str> = world.solids_near(at.translation, 2.0).iter().map(|s| s.0).collect();
        assert_eq!(about, ["pole"]);
        assert_eq!(world.thing_pose("pole"), Some(at));
        // taken away with what it leans on in one step
        let post = world.add_solid("post", SharedShape::ball(0.3), at);
        pole(&mut world, Vec3::new(3.0, 1.12, 0.0));
        let under = world.add_solid("post", SharedShape::cuboid(0.5, 0.2, 0.5), Pose::from_translation(Vec3::new(3.0, -0.1, 0.0)));
        steps(&mut world, 30);
        world.remove_thing("pole");
        world.remove_thing("pole");
        for solid in [post, under] {
            world.enable_solid(solid, false);
        }
        steps(&mut world, 2);
        assert!(world.clips.is_empty() && world.mistakes.is_empty());
    }

    #[test]
    fn a_batch_grows_and_grass_is_grown_again_when_it_has_been_cut() {
        use std::{cell::Cell, rc::Rc};
        let mut world = flat();
        let (batch, _) = posts(&mut world);
        let at = Mat4::from_translation(Vec3::X * 5.0);
        let print = world.fingerprint();
        let index = world.add_instance(batch, at);
        assert_eq!((index, world.instance(batch, index)), (2, Some(at)));
        assert_ne!(world.fingerprint(), print);

        let tall = Rc::new(Cell::new(1.0));
        let (mesh, now) = (world.add_mesh(Mesh::cuboid(Vec3::ONE, [1.0; 3])), tall.clone());
        world.grass = Some(Grass::new(mesh, 4.0, 1, move |_, x, z| {
            vec![Mat4::from_translation(Vec3::new(x as f32, 0.0, z as f32)) * Mat4::from_scale(Vec3::splat(now.get()))]
        }));
        world.add_player(Vec3::ZERO, 0.0);
        steps(&mut world, 1);
        let (whole, print) = (world.tufts((0, 0)).to_vec(), world.fingerprint());
        assert!(whole.len() == 1 && world.tufts((9, 9)).is_empty());
        tall.set(0.5);
        assert_eq!(world.tufts((0, 0)), whole);
        world.regrow((0, 0));
        world.regrow((9, 9));
        assert_eq!(world.tufts((0, 0))[0].y_axis.y, 0.5);
        assert!(world.tufts((1, 0))[0].y_axis.y == 1.0 && world.tufts((9, 9)).is_empty());
        let cut = world.fingerprint();
        assert_ne!(cut, print);
        tall.set(0.4);
        world.regrow((0, 0));
        assert_ne!(world.fingerprint(), cut, "how far it is cut counts");
    }

    #[test]
    fn what_lies_on_a_loose_thing_is_known() {
        let mut world = flat();
        world.add_box("crate", Vec3::new(0.0, 0.52, 0.0), Vec3::new(1.5, 0.5, 1.5), [1.0; 3], true);
        let shape = ColliderBuilder::cuboid(0.8, 0.1, 0.8).density(300.0);
        world.add_loose("slab", Pose::from_translation(Vec3::new(0.0, 1.15, 0.0)), shape, [0.0; 2]);
        steps(&mut world, 200);
        assert!(world.on_loose("slab"));
        world.remove_thing("crate");
        steps(&mut world, 200);
        assert!(!world.on_loose("slab") && world.thing_pose("slab").unwrap().translation.y < 0.15);
    }

    fn light(frame: &Frame, i: usize) -> i32 {
        frame.rgba[4 * i..4 * i + 3].iter().map(|&v| v as i32).sum()
    }

    /// At each level of detail, and with its shadow, near and far.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn what_is_taken_out_is_not_drawn_nor_its_shadow() {
        for distance in [12.0, 150.0] {
            let mut world = flat();
            let slab = |world: &mut World| world.add_mesh(Mesh::cuboid(Vec3::new(8.0, 1.0, 8.0), [1.0; 3]));
            let levels = vec![(slab(&mut world), 60.0), (slab(&mut world), 600.0)];
            let at = Mat4::from_translation(Vec3::new(0.0, 25.0, distance));
            let batch = Batch { name: "roof".into(), levels, instances: vec![at], look: Look::Plain, shadows: true };
            let batch = world.add_batch(batch);
            world.camera.fixed = Some((Vec3::new(0.0, 60.0, 0.0), Vec3::new(0.0, 5.0, distance)));
            let mut renderer = Renderer::offscreen();
            let before = renderer.capture(&world, 640, 360);
            world.set_instance(batch, 0, Mat4::ZERO);
            let after = renderer.capture(&world, 640, 360);
            let drawn = |f: &Frame| f.ids.iter().filter(|&&id| id == 2).count();
            assert!(drawn(&before) > 100 && drawn(&after) == 0, "{} {}", drawn(&before), drawn(&after));
            let ground = |i: &usize| before.ids[*i] == 1 && after.ids[*i] == 1;
            let lit = (0..before.ids.len()).filter(ground).filter(|&i| light(&after, i) > light(&before, i) + 40).count();
            assert!(lit > 100, "the shadow stayed at {distance} m: {lit}");
            world.set_instance(batch, 0, at);
            let again = renderer.capture(&world, 640, 360);
            assert!(again.ids == before.ids, "put back, it is drawn as it was");
        }
    }

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_mesh_made_anew_redraws_the_far_maps_only_if_something_that_stays_put_wears_it() {
        let mut world = World::new();
        let cube = || Mesh::cuboid(Vec3::ONE, [1.0; 3]);
        let [spare, worn, fixed, copied] = [(); 4].map(|_| world.add_mesh(cube()));
        world.add_static("coat", worn, Mat4::IDENTITY, None);
        world.add_static("wall", fixed, Mat4::IDENTITY, None);
        world.add_batch(Batch { name: "posts".into(), levels: vec![(copied, 100.0)], instances: vec![Mat4::IDENTITY], look: Look::Plain, shadows: true });
        world.place_thing("coat", Mat4::from_translation(Vec3::X));
        for (mesh, redrawn) in [(spare, 0), (worn, 0), (fixed, 1), (copied, 1)] {
            let still = world.still;
            world.set_mesh(mesh, cube());
            assert_eq!(world.still - still, redrawn, "mesh {mesh}");
        }
    }

    #[test]
    fn a_mesh_made_anew_may_have_more_corners_or_none() {
        let mut world = World::new();
        let mesh = world.add_mesh(Mesh::new(Vec::new(), Vec::new(), None));
        world.add_static("lump", mesh, Mat4::from_translation(Vec3::Z * 5.0), None);
        world.camera.fixed = Some((Vec3::ZERO, Vec3::Z));
        let mut renderer = Renderer::offscreen();
        let mut seen = |world: &World| renderer.capture(world, 320, 180).ids.iter().filter(|&&id| id == 1).count();
        assert_eq!(seen(&world), 0);
        world.set_mesh(mesh, Mesh::cuboid(Vec3::splat(0.5), [1.0; 3]));
        let small = seen(&world);
        world.set_mesh(mesh, Mesh::capsule(0.8, 0.8, [1.0; 3]));
        assert!(small > 100 && seen(&world) > small);
        world.set_hidden("lump", true);
        assert_eq!(seen(&world), 0, "a hidden thing is not drawn");
        world.set_hidden("lump", false);
        assert!(seen(&world) > small);
        world.set_mesh(mesh, Mesh::new(Vec::new(), Vec::new(), None));
        assert_eq!(seen(&world), 0);
    }
}
