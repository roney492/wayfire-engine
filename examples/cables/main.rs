//! Posts and the cables between them: one span a car drives into, one a tree falls on, with a van
//! and two people under it, and a wagon parked where a script stands a third span and sets it alight.
//!
//! `cargo run --release --example cables -- --run examples/cables/cables.txt` plays it by script.

use wayfire_engine::math::{Mat4, Vec3};
use wayfire_engine::{Batch, Cable, Car, ColliderBuilder, Drive, Look, Mesh, Pose, Post, SharedShape, Terrain, World, run};

/// Half the height of the tree, and where its foot is.
const TREE: f32 = 4.5;
const FOOT: Vec3 = Vec3::new(26.0, 0.0, 0.0);

fn build() -> World {
    let mut world = World::new();
    world.set_terrain(Terrain::from_fn(128, 2.0, |_, _| 0.0));
    world.hour = Some(15.0);
    world.add_player(Vec3::new(-4.0, 0.0, -4.0), 0.0);

    // the span the car meets: it is told to drive at the first post
    world.add_car("car", Car::default(), Vec3::ZERO, 0.0);
    world.add_post("c0", Vec3::new(0.0, 0.0, 24.0), Post::default());
    world.add_post("c1", Vec3::new(12.0, 0.0, 24.0), Post::default());
    world.add_cable("wire_car", "c0", "c1", Cable::default());

    // the span the tree falls along, with a van and somebody under the far half of it
    world.add_post("t0", Vec3::new(30.0, 0.0, 0.0), Post::default());
    world.add_post("t1", Vec3::new(42.0, 0.0, 0.0), Post::default());
    world.add_cable("wire_tree", "t0", "t1", Cable::default());
    world.add_car("van", Car { color: [0.5, 0.5, 0.52], ..Car::default() }, Vec3::new(40.0, 0.0, 0.0), 0.0);
    world.add_walker("anna", Vec3::new(37.6, 0.0, 0.0), 0.0);
    // and somebody lying across under it, solid along the body and drawn as that
    let (feet, chest, radius) = (Vec3::new(38.5, 0.0, -0.9), Vec3::new(38.5, 0.17, 0.0), 0.17);
    world.add_walker("ben", feet, 0.0);
    world.hold_walker("ben", feet, 0.0, &[(chest - Vec3::Z * 0.75, chest + Vec3::Z * 0.75, radius)]);
    let lying = world.add_mesh(Mesh::capsule(0.75, radius, [0.1, 0.2, 0.45]));
    world.set_walker_model("ben", lying);
    world.place_walker_model("ben", Mat4::from_translation(chest) * Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2));

    // a wagon parked where a script may stand a span over it (`post f0 60 0`, `post f1 72 0`)
    world.add_car("wagon", Car { color: [0.3, 0.05, 0.04], ..Car::default() }, Vec3::new(68.0, 0.0, 0.0), 0.0);

    // a tree as scenery: one copy of a batch, and its trunk solid
    let crown = Mesh::lathe(&[(1.6, 0.0), (0.0, 3.5)], [0.08, 0.25, 0.07]);
    let tree = Mesh::lathe(&[(0.2, -TREE), (0.15, TREE - 3.5)], [0.2, 0.13, 0.07]).with(crown, Pose::from_translation(Vec3::Y * (TREE - 3.5)));
    let tree = world.add_mesh(tree);
    let stands = Pose::from_translation(FOOT + Vec3::Y * TREE);
    let instances = vec![Mat4::from_translation(stands.translation)];
    let batch = world.add_batch(Batch { name: "tree".into(), levels: vec![(tree, 200.0)], instances, look: Look::Plain, shadows: false });
    let trunk = world.add_solid("tree", SharedShape::cylinder(TREE, 0.2), stands);

    let (mut driving, mut away) = (false, false);
    world.on_step(move |world| {
        // a script's `tell drive go` sends the car straight ahead, and `tell drive stop` brakes it
        if let Some(what) = world.told("drive") {
            driving = what == "go";
            world.drive("car", Drive { handbrake: !driving, ..Drive::default() });
        }
        if driving {
            world.drive("car", Drive { throttle: 1.0, ..Drive::default() });
        }
        // `tell van go` drives the van off from under what has come down on it
        if world.told("van").is_some() {
            away = true;
        }
        if away {
            world.drive("van", Drive { throttle: 0.5, ..Drive::default() });
        }
        // `tell fell tree` cuts it: a loose thing in its place, that tips on its stump towards the post
        if world.told("fell").is_some() && world.thing_pose("tree").is_none() {
            world.enable_solid(trunk, false);
            world.add_loose("tree", stands, ColliderBuilder::cylinder(TREE, 0.2).density(400.0), [0.0, 0.3]);
            // (hinged at the edge of its stump on that side, as one cut from the other)
            world.tether("tree", FOOT + Vec3::X * 0.2, Vec3::Z);
            world.turn_at_least("tree", Vec3::NEG_Z, 0.5);
        }
        if let Some(at) = world.thing_pose("tree") {
            world.sway_instance(batch, 0, Mat4::from_rotation_translation(at.rotation, at.translation));
        }
    });
    world
}

fn main() {
    run(build());
}
