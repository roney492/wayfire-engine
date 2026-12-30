//! The drawn ground let go of once it is on the card: nothing else reads it, and it is made from the terrain
//! once more if another renderer asks for it.

use super::*;

impl Mesh {
    /// Ground that has been let go: its pieces are known, and what is in them is the terrain's to tell.
    pub(crate) fn is_let_go(&self) -> bool {
        self.vertices.is_empty() && !self.chunks.is_empty()
    }
}

impl World {
    /// Once the ground has gone to the card, let go of it: nothing reads it any more.
    pub(crate) fn spare(&mut self) {
        if !self.ground_sent.take() {
            return;
        }
        let ground = self.things.iter().find(|t| t.look == Look::Ground).map(|t| t.mesh);
        // (a game may have put ground of its own there, which nothing else could make again)
        if let Some(mesh) = ground.map(|id| &mut self.meshes[id]).filter(|m| self.terrain.is_some() && (m.revision, m.made) == (0, 0)) {
            (mesh.vertices, mesh.indices) = Default::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Renderer;

    fn hills() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(64, 2.0, |x, z| (x * 0.1).sin() * 3.0 + (z * 0.13).cos() * 2.0));
        let block = world.add_mesh(Mesh::cuboid(Vec3::new(1.0, 4.0, 1.0), [0.8, 0.2, 0.1]));
        world.add_static("block", block, Mat4::from_translation(Vec3::new(3.0, 4.0, 8.0)), None);
        world.camera.fixed = Some((Vec3::new(0.0, 9.0, -20.0), Vec3::new(0.0, 0.0, 10.0)));
        world
    }

    #[test]
    fn only_what_was_drawn_is_let_go() {
        let mut world = hills();
        world.step(&Input::default());
        assert!(!world.meshes[0].vertices.is_empty(), "nothing has drawn it yet");
        let before = world.fingerprint();
        world.ground_sent.set(true);
        world.spare();
        assert!(world.meshes[0].is_let_go() && world.meshes[0].indices.is_empty() && !world.meshes[1].vertices.is_empty());
        assert_eq!(world.fingerprint(), before);
        // what has been let go is not made again to be kept
        world.draw_ground();
        assert!(world.meshes[0].is_let_go());
        // other ground in its place leaves none of the old to be drawn from it
        world.set_terrain(Terrain::from_fn(8, 2.0, |_, _| 0.0));
        assert!(world.meshes.head(0).chunks.is_empty() && !world.meshes[2].vertices.is_empty());
    }

    #[test]
    fn ground_that_the_game_made_stays() {
        let mut world = hills();
        world.set_mesh(0, Mesh::cuboid(Vec3::ONE, [1.0; 3]));
        world.ground_sent.set(true);
        world.spare();
        assert_eq!(world.meshes[0].vertices.len(), 24);
    }

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn ground_let_go_is_drawn_the_same_and_by_a_renderer_made_anew() {
        let window = || {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
            Renderer::new(&instance, None, 4).expect("a graphics card")
        };
        // one world lets go of its ground after each picture, the other never does
        let (mut world, mut whole) = (hills(), hills());
        let (mut renderer, mut other) = (window(), window());
        let mut last = Vec::new();
        for change in ["none", "shadows", "samples", "ground", "another card"] {
            for w in [&mut world, &mut whole] {
                match change {
                    "shadows" => w.quality.shadows = crate::Shadows::Low,
                    "samples" => w.quality.msaa = 1,
                    "ground" => w.set_terrain(Terrain::from_fn(32, 4.0, |x, _| x * 0.05)),
                    _ => {}
                }
            }
            if change == "another card" {
                (renderer, other) = (window(), window());
            }
            let [a, b] = [(&mut renderer, &world), (&mut other, &whole)].map(|(r, w)| r.capture_as_window(w, 160, 90).into_raw());
            assert!(a == b, "{change}: not the same picture");
            assert!(change != "ground" || a != last, "other ground shows");
            last = a;
            // (another number of samples leaves on the card what is there)
            assert!(world.ground_sent.get() == (change != "samples"), "{change}: whether the ground went to the card");
            world.spare();
            let ground = world.things.iter().find(|t| t.look == Look::Ground).expect("there").mesh;
            assert!(world.meshes[ground].is_let_go() && !whole.meshes[ground].is_let_go());
        }
        whole.things.retain(|t| t.look != Look::Ground);
        assert!(other.capture_as_window(&whole, 160, 90).into_raw() != last, "the ground is in the picture");
    }
}
