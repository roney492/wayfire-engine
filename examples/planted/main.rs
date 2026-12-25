//! A small scene with twelve bugs planted in it, to see how many `wayfire soak` finds, and whether it
//! cries out over the scene with none. `PLANTED=4` puts in the fourth; with no number there is none.
//!
//! | | |
//! |---|---|
//! | 1 | a bush that is not solid |
//! | 2 | a bough at the height of a head |
//! | 3 | a wall that is drawn and not there |
//! | 4 | two people who will not give way in a narrow gap |
//! | 5 | somebody whose way goes through a wall |
//! | 6 | a lever that shuts the player in |
//! | 7 | a lever that drops a crate where the player stands |
//! | 8 | a crash when a lever is pulled |
//! | 9 | a crate that falls through the ground when it is pushed far |
//! | 10 | somebody who sinks into the ground at the end of their way |
//! | 11 | somebody drawn upright on a steep face |
//! | 12 | a crash on the third jump |

use wayfire_engine::math::{Mat4, Vec3};
use wayfire_engine::{Batch, ColliderBuilder, Look, Mesh, Pose, SharedShape, Steer, Terrain, World};

/// Flat, with a hill too steep to walk up and a pond.
fn height(x: f32, z: f32) -> f32 {
    let hill = (12.0 - (x - 30.0).hypot(z - 30.0)).clamp(0.0, 6.0) * 1.3;
    let pond = (10.0 - (x + 30.0).hypot(z - 30.0)).clamp(0.0, 4.0) * 0.3;
    hill - pond
}

fn wall(world: &mut World, name: &str, at: Vec3, half: Vec3, solid: bool) {
    let mesh = world.add_mesh(Mesh::cuboid(half, [0.6, 0.6, 0.55]));
    let shape = solid.then(|| (SharedShape::cuboid(half.x, half.y, half.z), Pose::from_translation(at)));
    world.add_static(name, mesh, Mat4::from_translation(at), shape);
}

/// Somebody who goes to and fro between two places, waiting for whoever is in the way unless `rude`.
struct Goer {
    name: &'static str,
    ends: [Vec3; 2],
    rude: bool,
    toward: usize,
}

impl Goer {
    fn go(&mut self, world: &mut World, others: &[&str]) {
        let Some(at) = world.walker_motion(self.name).map(|m| m.feet) else { return };
        let to = self.ends[self.toward];
        let left = Vec3::new(to.x - at.x, 0.0, to.z - at.z);
        if left.length() < 0.5 {
            self.toward = 1 - self.toward;
            return;
        }
        let ahead = left.normalize();
        // round whoever or whatever stands in the way, by its left
        let mut go = ahead;
        let near = |world: &World, name: &str| {
            let off = world.thing_pose(name)?.translation - at;
            let off = Vec3::new(off.x, 0.0, off.z);
            (off.length() < 1.6 && off.dot(ahead) > 0.0).then_some(off)
        };
        if !self.rude && others.iter().filter(|o| **o != self.name).any(|o| near(world, o).is_some()) {
            go = ahead * 0.35 + Vec3::new(ahead.z, 0.0, -ahead.x);
        }
        world.steer(self.name, Steer { go, to: Some(to), ..Default::default() });
    }
}

fn build() -> World {
    let bug: u32 = std::env::var("PLANTED").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    let mut world = World::new();
    world.set_terrain(Terrain::from_fn(100, 1.0, height));
    world.add_water(-0.1, 50.0);
    world.add_player(Vec3::new(0.0, 0.0, -6.0), 0.0);

    let bush = world.add_mesh(Mesh::cuboid(Vec3::new(0.5, 0.9, 0.5), [0.2, 0.4, 0.15]));
    let places = [(-12.0, 0.0), (-15.0, 6.0), (-9.0, 9.0), (-18.0, -4.0), (-12.0, -12.0)].map(|(x, z)| Vec3::new(x, 0.9, z));
    let instances = places.iter().map(|&at| Mat4::from_translation(at)).collect();
    world.add_batch(Batch { name: "bush".into(), levels: vec![(bush, 200.0)], instances, look: Look::Plain, shadows: true });
    for (i, &at) in places.iter().enumerate().filter(|(i, _)| bug != 1 || *i != 2) {
        world.add_solid(&format!("bush{i}"), SharedShape::cuboid(0.5, 0.9, 0.5), Pose::from_translation(at));
    }
    let post = world.add_mesh(Mesh::cuboid(Vec3::new(0.12, 1.5, 0.12), [0.4, 0.3, 0.2]));
    let posts = [(14.0, -14.0), (18.0, -14.0), (22.0, -14.0)].map(|(x, z)| Vec3::new(x, 1.5, z));
    let instances = posts.iter().map(|&at| Mat4::from_translation(at)).collect();
    world.add_batch(Batch { name: "post".into(), levels: vec![(post, 200.0)], instances, look: Look::Plain, shadows: true });
    for (i, &at) in posts.iter().enumerate() {
        world.add_solid(&format!("post{i}"), SharedShape::cuboid(0.12, 1.5, 0.12), Pose::from_translation(at));
    }
    if bug == 2 {
        let bough = world.add_mesh(Mesh::cuboid(Vec3::new(1.4, 0.05, 0.1), [0.4, 0.3, 0.2]));
        world.add_static("bough", bough, Mat4::from_translation(Vec3::new(18.0, 1.55, -13.0)), None);
    }

    // a room with a door, and a passage beside it
    wall(&mut world, "wall_back", Vec3::new(10.0, 1.25, 14.0), Vec3::new(3.0, 1.25, 0.15), bug != 3);
    wall(&mut world, "wall_left", Vec3::new(7.0, 1.25, 11.0), Vec3::new(0.15, 1.25, 3.0), true);
    wall(&mut world, "wall_right", Vec3::new(13.0, 1.25, 11.0), Vec3::new(0.15, 1.25, 3.0), true);
    wall(&mut world, "wall_front", Vec3::new(8.25, 1.25, 8.0), Vec3::new(1.25, 1.25, 0.15), true);
    wall(&mut world, "wall_front2", Vec3::new(11.8, 1.25, 8.0), Vec3::new(1.2, 1.25, 0.15), true);
    let mut leaf = Mesh::cuboid(Vec3::new(0.48, 1.1, 0.03), [0.5, 0.35, 0.2]);
    leaf.vertices.iter_mut().for_each(|v| v.pos = [v.pos[0] + 0.5, v.pos[1] + 1.1, v.pos[2]]);
    let leaf = world.add_mesh(leaf);
    let shape = ColliderBuilder::cuboid(0.48, 1.05, 0.03).translation(Vec3::new(0.5, 1.12, 0.0));
    world.add_hinged("door", leaf, Pose::from_translation(Vec3::new(9.55, 0.0, 8.0)), shape, 20.0, [-1.6, 1.6]);

    for (i, (x, z)) in [(-4.0, 4.0), (-3.0, 5.5), (3.0, -14.0)].into_iter().enumerate() {
        world.add_box(&format!("crate{i}"), Vec3::new(x, 0.41, z), Vec3::splat(0.4), [0.45, 0.3, 0.15], true);
    }
    wall(&mut world, "lever", Vec3::new(0.0, 0.5, 14.0), Vec3::new(0.1, 0.5, 0.1), true);

    // two who pass each other, in the open or in a gap for one
    let across = if bug == 5 { 11.0 } else { 20.0 };
    let mut goers = vec![
        Goer { name: "anna", ends: [Vec3::new(-14.0, 0.0, -20.0), Vec3::new(14.0, 0.0, -20.0)], rude: bug == 4, toward: 1 },
        Goer { name: "bo", ends: [Vec3::new(14.0, 0.0, -20.0), Vec3::new(-14.0, 0.0, -20.0)], rude: bug == 4, toward: 1 },
        Goer { name: "cy", ends: [Vec3::new(-2.0, 0.0, across), Vec3::new(18.0, 0.0, across)], rude: false, toward: 1 },
    ];
    if bug == 4 {
        wall(&mut world, "gap_a", Vec3::new(0.0, 1.25, -21.2), Vec3::new(3.0, 1.25, 0.6), true);
        wall(&mut world, "gap_b", Vec3::new(0.0, 1.25, -18.8), Vec3::new(3.0, 1.25, 0.6), true);
    }
    for goer in &goers {
        world.add_walker(goer.name, goer.ends[0], 0.0);
    }
    if bug == 11 {
        world.add_walker("dee", Vec3::new(30.0, height(30.0, 21.0), 21.0), 0.0);
    }

    let (mut jumps, mut air, mut last, mut caged) = (0, false, 0.0, false);
    world.on_step(move |world| {
        let names = ["anna", "bo", "cy", "player", "crate0", "crate1", "crate2"];
        for goer in &mut goers {
            goer.go(world, &names);
        }
        let Some(me) = world.player_motion() else { return };
        if world.pressed("KeyE") && me.feet.distance(Vec3::new(0.0, 0.0, 14.0)) < 2.0 {
            match bug {
                6 if !caged => {
                    caged = true;
                    for (i, (x, z)) in [(0.0, 0.5), (0.5, 0.0), (0.0, -0.5), (-0.5, 0.0)].into_iter().enumerate() {
                        let half = if x == 0.0 { Vec3::new(0.6, 1.2, 0.05) } else { Vec3::new(0.05, 1.2, 0.6) };
                        wall(world, &format!("cage{i}"), me.feet + Vec3::new(x, 1.2, z), half, true);
                    }
                }
                7 => world.add_box("dropped", me.feet + Vec3::Y * 0.8, Vec3::splat(0.5), [0.45, 0.3, 0.15], false),
                8 => panic!("the lever came off"),
                _ => {}
            }
        }
        if bug == 9 && world.thing_pose("crate0").is_some_and(|p| (p.translation.x + 4.0).hypot(p.translation.z - 4.0) > 1.0) {
            world.move_thing("crate0", Pose::from_translation(Vec3::new(-4.0, -3.0, 4.0)));
        }
        if bug == 10 && world.walker_motion("cy").is_some_and(|m| m.feet.x > 17.0) {
            world.hold_walker("cy", Vec3::new(17.5, -2.5, across), 0.0, &[(Vec3::new(17.5, -2.0, across), Vec3::new(17.5, -1.0, across), 0.2)]);
        }
        if bug == 11 && let Some(dee) = world.walker_motion("dee") {
            world.set_limbs("dee", &[(dee.feet + Vec3::Y * 0.3, dee.feet + Vec3::Y * 1.6, 0.15)]);
        }
        if !me.grounded && !air && me.feet.y > last + 0.02 {
            jumps += 1;
            assert!(bug != 12 || jumps < 3, "a third jump");
        }
        (air, last) = (!me.grounded, me.feet.y);
    });
    world
}

fn main() {
    wayfire_engine::run_with(Default::default(), build);
}
