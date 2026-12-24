<h1 align="center">Wayfire Engine</h1>

<p align="center"><b>A small 3D game engine in Rust that can be tested without watching it.</b></p>

<p align="center">
  <img alt="Rust 2024" src="https://img.shields.io/badge/Rust-2024-b7410e?logo=rust&logoColor=white">
  <img alt="Graphics: wgpu" src="https://img.shields.io/badge/graphics-wgpu-2f6f9f">
  <img alt="Physics: Rapier" src="https://img.shields.io/badge/physics-Rapier-6b4fa0">
  <img alt="Tested on Windows" src="https://img.shields.io/badge/tested%20on-Windows-0078d4">
  <img alt="Status: early" src="https://img.shields.io/badge/status-early-orange">
</p>

<p align="center">
  <img src="docs/walk.webp" width="800" alt="A character runs through a stack of crates into a wall, then turns round to look at them">
</p>

<p align="center"><sub>Every frame here was made by a text script, with no window open.</sub></p>

## What it does today

| | |
|---|---|
| 🏔️ **Terrain** | A 1 km valley from noise seeds, with four ground textures blended by height and slope |
| 🧱 **Physics** | Walking, jumping, climbing small steps, and crates and balls you can push |
| ☀️ **Light** | One sun, soft-edged shadows, distance haze |
| 🎮 **Play** | A third-person camera that stops at walls and hills |
| 📜 **Scripted runs** | Drive the game from a text file and read back what happened |
| 👁️ **Sight in words** | `look` says what is on screen, and why something is not |
| 🚨 **Clip detection** | Reports two things that stay more than 3 cm inside each other |
| 🔁 **Repeatable** | The same script gives the same result, shown by a fingerprint |

## Tests that answer in text

```text
# walk.txt
wait 30
look
forward+run 400
wait 60
print
expect grounded true
expect clips 0
expect z < 149.6     # stopped by the wall, not through it
```

What comes back (shortened):

```text
see frame=30 name=crate0 screen=500,251 size=35x40 share=0.2% distance=10.2
see frame=30 name=crate1 share=0% why=covered
see frame=30 name=wall screen=388,162 size=184x76 share=2.2% distance=15.9
state frame=490 x=-200.742 y=15.406 z=149.482 grounded=1.000 clips=0.000
done frames=490 expects=6 failed=0 warnings=0 state=8282650ba242274e
```

This is made for coding agents and CI: no screenshots to read, and a failed `expect` gives a failing exit code.

## The valley

<p align="center">
  <img src="docs/valley.webp" width="800" alt="The camera turns a full circle: mountains, a lake, crates and a wall">
</p>

The first game on the engine is the valley from *Farpost*, the game it is being built for. The ground is
checked against heights printed by Godot at 90 points.

## Try it

You need [Rust](https://rustup.rs) 1.96 or newer and a graphics card with Vulkan or DirectX 12. Only Windows
has been tested.

```sh
git clone https://github.com/roney492/wayfire-engine
cd wayfire-engine
cargo run --release --example valley                                    # play
cargo run --release --example valley -- --run examples/valley/walk.txt  # scripted test
cargo test --release --all-targets
```

| Key | Does |
|---|---|
| `W` `A` `S` `D` | walk |
| `Shift` | run |
| `Space` | jump |
| mouse | look round |
| `Esc` | leave |

## How it fits together

```mermaid
flowchart LR
    G["Game<br/>examples/valley"] --> W["World<br/>physics, ground, player, clips"]
    S["Script file"] --> R["script.rs"]
    K["Keys and mouse"] --> N["window.rs"]
    R --> W
    N --> W
    W --> D["render.rs + shader.wgsl<br/>colour and thing id per pixel"]
    D --> R
    D --> N
```

A game builds a `World`, then calls `run`:

```rust
let mut world = World::new();
world.set_terrain(Terrain::from_fn(512, 2.0, |x, z| (x * 0.05).sin() + (z * 0.05).cos()));
world.add_box("crate", Vec3::new(0.0, 3.0, 4.0), Vec3::splat(0.35), [0.3, 0.16, 0.06], true);
world.add_player(Vec3::new(0.0, 2.0, 0.0), 0.0);
wayfire_engine::run(world);
```

## Script words

| Line | Meaning |
|---|---|
| `forward 60`, `forward+run+jump 30`, `wait 10` | hold keys for that many frames of 1/60 s (also `back`, `left`, `right`) |
| `turn 90` | turn right, in degrees |
| `print` | position, grounded, clip count |
| `look` | each thing on screen, or why it is not seen |
| `shot file.png` | save a picture |
| `expect z > 149`, `expect grounded true` | fail the run if not so (`crate0.z` reads another thing) |

## Where it stands

The goal is to match and then beat Godot and Unreal, one measured row at a time. Today it is a small, early
engine: far behind both on lighting, characters, model loading, sound, editor and platforms.

Where it is ahead of Godot on the same small test scene:

| Committed memory | Wayfire | Godot 4.6.3 |
|---|---|---|
| Physics test, no window | 28 MB | 343 MB |
| Game in a window | 424 MB | 883 MB or more |

It does much less than Godot, so these numbers will rise as features arrive. The full table, losses included,
is in [SCOREBOARD.md](SCOREBOARD.md).

## Next

- [ ] Load glTF models
- [ ] Skinned characters and walking animation
- [ ] Longer shadows, ambient occlusion, grass
- [ ] Sound and gamepad
