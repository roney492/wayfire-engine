---
name: build-a-game
description: Make or change a game on Wayfire Engine with the World API (terrain, boxes, props, the player, glTF models, scenery, grass, animation). Use when adding anything to a world or starting a new game.
---

# Build a game

A game is an example, `examples/<name>.rs` or `examples/<name>/main.rs`, with no `Cargo.toml` edit.
Follow `examples/valley/main.rs`. Signatures are in `src/world.rs`, `src/assets.rs` and `src/lib.rs`.

```rust
use wayfire_engine::math::Vec3;
use wayfire_engine::{Terrain, World};

fn main() {
    let mut world = World::new();
    world.set_terrain(Terrain::from_fn(64, 2.0, |x, z| (x * 0.05).sin() + (z * 0.05).cos()));
    let ground = world.height_at(0.0, 4.0).unwrap_or(0.0);
    world.add_box("crate", Vec3::new(0.0, ground + 0.37, 4.0), Vec3::splat(0.35), [0.3, 0.16, 0.06], true);
    let feet = world.height_at(0.0, 0.0).unwrap_or(0.0);
    world.add_player(Vec3::new(0.0, feet, 0.0), 0.0);
    wayfire_engine::run(world);
}
```

## Things

| Call on `World` | Adds |
|---|---|
| `set_terrain(Terrain::from_fn(cells, cell, height))` | square ground round the origin, `cells * cell` metres a side |
| `add_water(level, half)` | still water, not solid |
| `add_box(name, centre, half, color, loose)` | a box; `loose` means it can be pushed |
| `add_ball(name, centre, radius, color)` | a loose ball |
| `add_prop(name, mesh, centre, collider)` | a loose thing; `collider` is a `ColliderBuilder` |
| `add_static(name, mesh, transform, shape)` | a fixed thing; `shape` is `Option<(SharedShape, Pose)>`, `None` is not solid |
| `add_solid(name, shape, pose)` | something solid and unseen, such as a tree trunk |
| `add_player(feet, yaw)` | a 1.8 m person with a camera behind; yaw 0 looks along +Z |

## Meshes and models

- `Mesh::cuboid(half, color)`, `Mesh::capsule(half, radius, color)` or `Mesh::new(vertices, indices, material)`,
  then `world.add_mesh(mesh)`.
- Pictures: `mesh.material = Some(world.add_material_file(path))`; `set_normal_map(material, path)` adds relief.
- `load_model(&mut world, path)` reads glTF and returns one mesh id for each part. It puts nothing in the
  scene: add each with `add_static`, `add_prop` or `add_batch`.
- A prop's mesh must be centred on its origin: see `prop_model` in the valley.
- `simplified(mesh, ratio)` gives a lighter mesh for far away.

## Scenery, grass, animation

- `add_batch(Batch { name, levels, instances, look: Look::Plain, shadows })`: many fixed copies drawn
  together. `levels` is `Vec<(mesh, metres)>`, nearest first; beyond the last distance nothing is drawn.
  A batch is not solid: give it `add_solid` where the player must be stopped.
- `world.grass = Some(Grass::new(mesh, cell, radius, |world, x, z| tufts))`: transforms for patch `x, z`,
  the same answer every time. Kept round the player, from the first frame stepped. The mesh's `uv.y` is 0
  at the root and 1 at the tip.
- `on_step(|world| ...)` runs after every frame. `player_motion()` gives `facing`, `speed`, `grounded`, `feet`.
  Move a mesh with `set_vertices` (same number of vertices). Replace the player's capsule with
  `set_player_model(mesh)` and `place_player_model(transform)`.
- A rigged glTF character: `Skin::load(&mut world, path)`, then `skin.pose(&mut world, moves)` each frame.
  `examples/valley/hiker.rs` shows the whole of it.

## Rules

- Give each thing a script reads its own name. `grass` is taken.
- Start things just clear of what they rest on (`height_at` + half height + 0.02): starting inside is a clip.
- No clocks and no unseeded random numbers: the same script must give the same `state`.
- Then check it with the `playtest` skill: `look` for what shows, `expect clips 0`.
