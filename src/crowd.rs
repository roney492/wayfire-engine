//! Crowds: things of one mesh drawn together, each as light as its size on screen lets it be.

use std::collections::HashMap;

use rapier3d::glamx::Vec3;

use crate::render::Instance;
use crate::{World, simplified};

/// About so many triangles each of the lighter copies has.
const TRIANGLES: [usize; 5] = [8000, 3000, 1200, 450, 150];
/// Triangles for each pixel of the square that a thing's size on screen makes. A person fills about a
/// third of that, and half of their triangles face away: three pixels or so to one that is seen.
const FOR_A_PIXEL: f32 = 0.2;

impl World {
    /// Draw whatever has this mesh with fewer triangles the smaller it is on screen, as a crowd seen
    /// from above: lighter copies are made here, each thing is drawn as the one its size in pixels
    /// asks for, and casts its shadow as one that the shadow map can show. A character is bent by the
    /// same bones in every copy. Call it when the mesh is as it will stay: `set_mesh`, `set_vertices`
    /// and `Skin::pose` drop the copies.
    pub fn thin_far_off(&mut self, mesh: usize) {
        let count = self.meshes.len();
        if mesh >= count {
            return self.mistake(format!("thin_far_off: there is no mesh {mesh}, of {count}"));
        }
        let whole = &self.meshes[mesh];
        if !whole.chunks.is_empty() || !whole.lighter.is_empty() {
            return;
        }
        let has = whole.indices.len() / 3;
        // how big it is for its reach from its origin: about 1 for a person, whose origin is at their
        // feet, and 2 for what has it in the middle
        let points = || whole.vertices.iter().map(|v| Vec3::from_array(v.pos));
        let (low, high) = points().fold((Vec3::MAX, Vec3::MIN), |(low, high), p| (low.min(p), high.max(p)));
        let reach = points().map(Vec3::length).fold(0.001, f32::max);
        let size = ((high - low).max_element() / reach).max(0.1);
        let mut lighter = Vec::new();
        for wanted in TRIANGLES.into_iter().filter(|wanted| wanted * 4 < has * 3) {
            let copy = simplified(&self.meshes[mesh], wanted as f32 / has as f32);
            // for as many pixels as the triangles that are left are enough for
            let below = (copy.indices.len() as f32 / 3.0 / FOR_A_PIXEL).sqrt() / size;
            lighter.push((self.add_mesh(copy), below));
        }
        self.meshes[mesh].lighter = lighter;
    }

    /// The copy of a mesh to draw where it reaches so many pixels from its origin.
    pub(crate) fn as_light_as(&self, mesh: usize, pixels: f32) -> usize {
        self.meshes.head(mesh).lighter.iter().rfind(|(_, below)| pixels < *below).map_or(mesh, |found| found.0)
    }
}

/// What makes things one run: the list they are for, the mesh, and whether they give way to people. What
/// has to be drawn in its own turn, as a pane or water, is `apart` by its number.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Kind {
    pub list: usize,
    pub mesh: usize,
    pub bends: bool,
    pub apart: Option<usize>,
}

/// Things sorted into runs, in the order in which the first of each was found.
#[derive(Default)]
pub(crate) struct Sorted {
    pub runs: Vec<(Kind, Vec<Instance>)>,
    at: HashMap<Kind, usize>,
}

impl Sorted {
    pub(crate) fn add(&mut self, kind: Kind, one: Instance) {
        let at = *self.at.entry(kind).or_insert_with(|| {
            self.runs.push((kind, Vec::new()));
            self.runs.len() - 1
        });
        self.runs[at].1.push(one);
    }
}

#[cfg(test)]
mod tests {
    use rapier3d::glamx::{Mat4, Vec3};

    use crate::{Mesh, Renderer, World};

    /// So many balls in a row away from the camera, all of one mesh.
    fn balls(count: usize) -> (World, usize) {
        let mut world = World::new();
        let ball = world.add_mesh(Mesh::capsule(0.0, 0.5, [0.8, 0.1, 0.1]));
        for i in 0..count {
            let at = Vec3::new(i as f32 * 1.2 - 3.0, 0.0, 4.0 + i as f32 * 12.0);
            world.add_static(&format!("ball{i}"), ball, Mat4::from_translation(at), None);
        }
        world.camera.fixed = Some((Vec3::ZERO, Vec3::Z));
        (world, ball)
    }

    #[test]
    fn a_mesh_is_lighter_the_smaller_it_is_and_whole_again_once_it_has_changed() {
        let (mut world, ball) = balls(1);
        world.thin_far_off(ball);
        let triangles = |world: &World, pixels: f32| world.mesh(world.as_light_as(ball, pixels)).indices.len() / 3;
        let whole = triangles(&world, 1e6);
        let found: Vec<usize> = [400.0, 20.0, 2.0].map(|pixels| triangles(&world, pixels)).to_vec();
        assert_eq!(found[0], whole);
        assert!(found[1] < whole && found[2] < found[1], "{whole}: {found:?}");
        // asked again it makes no more copies
        let count = world.meshes.len();
        world.thin_far_off(ball);
        assert_eq!(world.meshes.len(), count);
        world.set_vertices(ball, world.mesh(ball).vertices.clone());
        assert_eq!(triangles(&world, 2.0), whole);
        world.thin_far_off(999);
        assert_eq!(world.mistakes.len(), 1);
    }

    /// Things of one mesh are one draw, look the same as they did, and each is still told by its name.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn things_of_one_mesh_are_drawn_at_once_and_told_apart() {
        let (mut world, ball) = balls(6);
        let mut renderer = Renderer::offscreen();
        let whole = renderer.capture(&world, 640, 360);
        for i in 1..=6 {
            assert!(whole.ids.contains(&i), "ball {i} is on screen");
        }
        let (counts, _) = renderer.measure(&world, 640, 360, 1);
        // the sky is a draw too
        assert_eq!((counts.draws, counts.instances), (2, 6));
        world.thin_far_off(ball);
        let light = renderer.capture(&world, 640, 360);
        let (thinned, _) = renderer.measure(&world, 640, 360, 1);
        assert!(thinned.triangles * 2 < counts.triangles, "{} of {}", thinned.triangles, counts.triangles);
        // hardly a pixel is of something else than it was
        let moved = whole.ids.iter().zip(&light.ids).filter(|(a, b)| a != b).count();
        assert!(moved < 60, "{moved} pixels changed hands");
    }
}
