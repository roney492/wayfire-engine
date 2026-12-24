<h1 align="center">Wayfire Engine</h1>

<p align="center"><b>A small 3D game engine in Rust, made to be built with a coding agent and tested without watching it.</b></p>

<p align="center">
  <img alt="Rust 2024" src="https://img.shields.io/badge/Rust-2024-b7410e?logo=rust&logoColor=white">
  <img alt="Graphics: wgpu" src="https://img.shields.io/badge/graphics-wgpu-2f6f9f">
  <img alt="Physics: Rapier" src="https://img.shields.io/badge/physics-Rapier-6b4fa0">
  <img alt="Tested on Windows" src="https://img.shields.io/badge/tested%20on-Windows-0078d4">
  <img alt="Status: early" src="https://img.shields.io/badge/status-early-orange">
  <a href="LICENSE"><img alt="License: Apache 2.0" src="https://img.shields.io/badge/license-Apache%202.0-blue"></a>
</p>

<p align="center">
  <img src="docs/walk.webp" width="800" alt="A hiker runs through a stack of crates to a cabin door, then turns round to look at the woods">
</p>

<p align="center"><sub>Every frame here was made by a text script, with no window open.</sub></p>

## What it does today

| | |
|---|---|
| 🏔️ **Terrain** | A 1 km valley from noise seeds, four ground textures with surface relief, drawn in tiles |
| 🌲 **Scenery** | Thousands of trees and rocks in one batch each, three levels of detail, grass that grows round the player |
| 🧍 **Characters** | The player and more walkers the game steers, as rigged glTF models with recorded walking and running |
| 📦 **Models** | glTF with their colour and normal maps, loaded only when first drawn |
| 🧱 **Physics** | Walking, jumping, small steps, crates and barrels you can push, and things moved or removed while running |
| 🔊 **Sound** | Sounds by name, placed left or right of the camera, and loops such as wind and water |
| 🎮 **Controls** | Keyboard, mouse and gamepad; a game can read every key and button, and set the camera and walking speeds |
| ☀️ **Light** | Sun and sky read from a photograph, soft shadows out to 220 m, ambient occlusion, haze, water that mirrors the sky, anti-aliasing |
| 📜 **Scripted runs** | Drive the game from a text file and read back what happened |
| 👂 **Hearing in words** | `listen` says what was played, how far off and how loud, with no audio device |
| 👁️ **Sight in words** | `look` says what is on screen, and why something is not; `stats` says what a frame costs |
| 🚨 **Clip detection** | Reports the player or a loose thing staying more than 3 cm inside something |
| 🔁 **Repeatable** | The same script gives the same result, shown by a fingerprint |

## AI-native

Wayfire works best with an AI coding agent. A game runs from a text script with no window and answers in
text: what is on screen and why something is not, what goes into what, whether expected values hold, and a
fingerprint of the final state. So an agent can build and test a game without watching it.

Open the repo in [Claude Code](https://claude.com/claude-code) and it picks up `CLAUDE.md` and three skills:

| Skill | For |
|---|---|
| `/playtest` | script a run, read it, turn a bug into a failing script |
| `/build-a-game` | make a world with the `World` API |
| `/measure` | memory and frame cost against the scoreboard |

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
see frame=30 name=crate0 screen=502,253 size=38x42 share=0.3% distance=9.4
see frame=30 name=wall screen=383,163 size=194x81 share=1.6% distance=15.1
see frame=30 name=leaves share=15.0%
see frame=30 name=grass share=8.6%
state frame=490 x=-200.602 y=15.406 z=149.482 grounded=1.000 clips=0.000
done frames=490 expects=6 failed=0 warnings=0 state=f82e9e443dec82f8
```

This is made for coding agents and CI: no screenshots to read, and a failed `expect` gives a failing exit code.

## The valley

<p align="center">
  <img src="docs/valley.webp" width="800" alt="The camera turns a full circle: a log cabin, pine woods and rocky hills">
</p>

<p align="center">
  <img src="docs/lake.webp" width="800" alt="A hiker at a lake shore, with woods on the far bank">
</p>

The first game on the engine is the valley from *Farpost*, the game it is being built for. The ground is
checked against heights printed by Godot at 90 points. Its boots follow slopes and steps, and steps sound of
what is underfoot. The textures, models and sound recordings are CC0; the wind and rain are generated.

The hiker and the recorded walk belong to *Farpost* and are not in this repo: without them the player is a
capsule, and everything else is the same.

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

On a gamepad: left stick walks, right stick looks, the bottom face button jumps, and the right trigger or a
click of the left stick runs.

## How it fits together

```mermaid
flowchart LR
    G["Game<br/>examples/valley"] --> W["World<br/>physics, ground, player, clips"]
    S["Script file"] --> R["script.rs"]
    K["Keys, mouse, gamepad"] --> N["window.rs"]
    N --> A["sound.rs<br/>what is heard"]
    R --> A
    R --> W
    N --> W
    W --> D["render.rs + shader.wgsl<br/>colour and thing id per pixel"]
    D --> R
    D --> N
    M["assets.rs, skin.rs<br/>models and characters"] --> W
```

A game builds a `World`, then calls `run`:

```rust
let mut world = World::new();
world.set_terrain(Terrain::from_fn(512, 2.0, |x, z| (x * 0.05).sin() + (z * 0.05).cos()));
world.add_box("crate", Vec3::new(0.0, 3.0, 4.0), Vec3::splat(0.35), [0.3, 0.16, 0.06], true);
world.add_player(Vec3::new(0.0, 2.0, 0.0), 0.0);
wayfire_engine::run(world);
```

## What a game can do

Before `run`, or each frame inside `world.on_step(|world| ...)`:

| On `World` | Does |
|---|---|
| `held("KeyE")`, `pressed("PadSouth")` | is it down; did it go down this frame |
| `add_walker("anna", feet, yaw)` | another person, who collides and is checked for clips as the player is |
| `steer("anna", Steer { go, run, face, jump })` | where to walk until told otherwise, a yaw to turn to, and one jump |
| `walker_motion("anna")` | facing, speed, grounded and where the feet are |
| `set_walker_model("anna", mesh)`, `place_walker_model("anna", transform)` | draw a model, such as a `Skin`, in place of the capsule |
| `move_thing("door", pose)`, `remove_thing("door")` | move or remove a thing or a walker |
| `set_speeds("player", walk, run, jump)` | metres a second; 1.8, 4.8 and 4.5 to start with |
| `camera.yaw`, `.pitch`, `.distance`, `.height` | turn the camera behind the player, and set how far back and high it is |
| `camera.fixed = Some((eye, target))` | take the camera over; `None` follows the player again |

Keys are named as winit's `KeyCode` (`KeyA`, `Digit1`, `F5`, `Space`, `ShiftLeft`, `ArrowUp`, `Escape`), mouse
buttons `MouseLeft`, `MouseRight` and `MouseMiddle`, and gamepad buttons `Pad` and gilrs's `Button`
(`PadSouth`, `PadStart`, `PadDPadUp`, `PadRightTrigger2`). The engine's own controls below always act as well.
`Escape` closes the window unless the game sets `world.keeps_escape = true`.

A fixed thing that has been moved casts shadows only near by (45 m), as loose things do. The ground cannot be
moved or removed.

## Script words

| Line | Meaning |
|---|---|
| `forward 60`, `forward+run+jump 30`, `wait 10` | hold keys for that many frames of 1/60 s (also `back`, `left`, `right`) |
| `KeyE 1`, `forward+PadEast 30`, `MouseLeft 5` | hold keys and buttons by name; one named on two lines running stays down |
| `turn 90` | turn right, in degrees |
| `print` | position, grounded, clip count |
| `look` | each thing on screen, or why it is not seen; one line for each kind of scenery |
| `stats` | draw calls, instances, triangles and milliseconds per frame |
| `shot file.png`, `shot wide.png 1280x720` | save a picture, 960x540 unless a size is given |
| `listen` | each sound played since the last `listen`, and each loop that can be heard |
| `expect z > 149`, `expect grounded true` | fail the run if not so (`crate0.z` reads another thing, `anna.facing`, `anna.grounded`, `door.there`, `triangles` after `stats`, `heard.knock`, `loop.wind`) |

## Where it stands

The goal is to match and then beat Godot and Unreal, one measured row at a time. It is still a young engine:
behind both on lighting, animation, menus, editor and platforms.

The valley above, on a GTX 1650:

| | |
|---|---|
| Game in a window, 1280x720 | 60 frames a second (the screen's limit), about 900 MB committed |
| Drawn at the start | about 1.2 million triangles, 7 ms a frame |
| Physics test, nothing drawn | 94 MB committed |

Against Godot 4.6.3 on the engine's first, plain scene (ground, six crates, one sun), before the scenery:

| Committed memory | Wayfire | Godot |
|---|---|---|
| Physics test, no window | 28 MB | 343 MB |
| Game in a window | 424 MB | 883 MB or more |

Godot has not been measured on the full valley, so the first table is not a comparison. The whole list,
losses included, is in [SCOREBOARD.md](SCOREBOARD.md).

## Next

- [x] glTF models, with normal maps and levels of detail
- [x] Rigged characters with walking and running
- [x] Trees, rocks and grass
- [x] Shadows out to 220 m and ambient occlusion
- [x] Feet that follow slopes, and jumping
- [x] Sound and gamepad
- [x] Games can read any key, drive more walking characters, and move and remove things
- [ ] Text and menus on screen, and saving
- [ ] Doors and other moving parts, and day and night

## License

[Apache 2.0](LICENSE), copyright 2026 Roney Dsilva. The textures, models and sound recordings in the example are CC0.
