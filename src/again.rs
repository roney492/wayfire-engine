//! Another world in place of this one, for a game with more than one map: the old one is dropped and
//! the new one made behind the splash, as at the start.

use crate::World;

/// What makes a world.
pub(crate) type Make = Box<dyn FnOnce() -> World>;

impl World {
    /// Leave this world for the one that `make` gives, once this step is over. Nothing of the old one
    /// is kept but what is the window's: its size, the clock and the keys that are down.
    pub fn begin_again(&mut self, make: impl FnOnce() -> World + 'static) {
        self.next = Some(Box::new(make));
    }

    /// The new world with what goes on from the old.
    pub(crate) fn followed_by(&self, make: Make) -> World {
        let mut world = make();
        world.made = self.made + 1;
        // steps are counted on, for whoever watches them
        world.frame = self.frame;
        world.clock = self.clock;
        world.keys_down = self.keys_down.clone();
        // what was only there is gone, for a script that asks
        world.gone.extend(self.gone.iter().cloned().chain(self.things.iter().map(|t| t.name.clone())));
        world.resized(self.window.0, self.window.1);
        world.cutout = self.cutout;
        world
    }
}

#[cfg(test)]
mod tests {
    use crate::{Mesh, World, run_script};
    use rapier3d::glamx::{Mat4, Vec3};

    fn place(name: &'static str, next: Option<&'static str>) -> World {
        let mut world = World::new();
        let mesh = world.add_mesh(Mesh::cuboid(Vec3::ONE, if next.is_some() { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
        world.add_static(name, mesh, Mat4::from_translation(Vec3::Z * 5.0), None);
        world.camera.fixed = Some((Vec3::ZERO, Vec3::Z * 5.0));
        world.report("second", f32::from(u8::from(next.is_none())));
        if let Some(next) = next {
            world.on_step(move |w| {
                if w.pressed("Enter") {
                    w.begin_again(move || place(next, None));
                }
            });
        }
        world
    }

    #[test]
    fn a_world_gives_way_to_another() {
        let script = "wait 10\nexpect second 0\nexpect first.there 1\nEnter 1\nwait 2\nexpect second 1\nexpect other.there 1\nwait 10";
        assert_eq!(run_script(place("first", Some("other")), script), 0);
        let after = place("first", Some("other")).followed_by(Box::new(|| place("other", None)));
        assert!(after.thing_pose("first").is_none() && after.thing_pose("other").is_some());
    }

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn the_card_forgets_the_world_before() {
        assert_eq!(run_script(place("first", Some("other")), "wait 2\nstats 64x64\nEnter 1\nwait 2\nstats 64x64\nlook"), 0);
        let mut world = place("first", Some("other"));
        let mut renderer = crate::Renderer::offscreen();
        let middle = |r: &mut crate::Renderer, w: &World| r.capture(w, 64, 64).rgba[4 * (32 * 64 + 32)..][..2].to_vec();
        let red = middle(&mut renderer, &world);
        world = world.followed_by(Box::new(|| place("other", None)));
        let green = middle(&mut crate::Renderer::offscreen(), &world);
        assert!(red[0] > red[1] && green[1] > green[0], "{red:?} {green:?}");
        // the one that drew the first world lets its pictures go, and draws the second
        // (as the window's own does: one that tells what each pixel is stays as it is)
        renderer.ids = false;
        let had = renderer.there.borrow().len();
        assert!(had > 0 && renderer.fit(&world) && renderer.there.borrow().is_empty(), "{had} pictures");
    }
}
