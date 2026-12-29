---
name: port-a-godot-game
description: Bring a Godot 4 game over to Wayfire Engine - take stock of what will not carry over, map each Godot thing to its Wayfire call or say there is none, and port in checked steps. Use when asked to port, convert or migrate a Godot project to Wayfire, or whether it can be done.
---

# Port a Godot game

Nothing converts by itself. GDScript is rewritten in Rust, scenes become code, and part of what Godot does has no
equivalent here. Say so first, then port one checked step at a time. The Godot project is read, never edited: the
port goes in a new folder (skill `first-game`), and dump scripts run in a copy of the project.

Paths such as `src/world.rs` are the engine's. With no clone of it, cargo has a copy beside the `manifest_path` that
`cargo metadata --format-version 1` gives for `wayfire-engine`. Read signatures there, never guess them. Calls
below are on `World` unless said.

## 1. Take stock before writing code

Read `project.godot` (main scene, autoloads, input map, physics settings), the `.tscn` and `.gd` files, shaders and
assets. Search them for what is below, and tell the person what would be lost and where their game uses it. Go on
only when they say it is still their game without that.

| If the project has | Here |
|---|---|
| 2D: `Node2D`, tile maps, 2D physics | 3D only: stop |
| Multiplayer: `@rpc`, `MultiplayerAPI`, peers | no networking |
| Web, iOS, console or macOS builds | none. Android builds with `wayfire apk`, tried on one phone; played only on Windows, CI builds Linux too |
| People who build levels in the editor | no editor: placing is numbers in code, each change a rebuild |
| Ragdolls, `Joint3D`, `VehicleBody3D`, `SoftBody3D` | walkers with a skeleton fall limb by limb (`tumble`, `faint`) and `add_car` drives; no free joints (hinges and `tether` only) or soft bodies |
| `.gdshader`, `ShaderMaterial` | no custom shaders or screen effects. What they are mostly used for is there: unlit, see-through and added looks, a tint and a glow per thing, a wave that bends a mesh as it swims or sways (`Mesh::waving`, `set_wave`), light that dances under water (`Light::caustics`) |
| `AnimationTree`, blending, IK, root motion, blend shapes | none |
| Animals or people of other sizes that walk | walkers are 1.8 m people only: move others yourself (`move_thing`, `place_thing`) |
| `GPUParticles3D`, `Decal`, `Label3D`, `SubViewport`, `SpotLight3D` | none. Particles: move a `Batch` of `Mesh::card`s yourself (`move_batch`, `tint_batch`) |
| Adjustments, colour correction | `world.grade`: exposure, contrast, saturation, warmth and two tints |
| Glow, reflections | none. Light does come off what it falls on, and `world.quality` sets MSAA, shadows, scale and that bounced light; frame rate on integrated graphics is untested |

While Godot still runs, take references to check against:

- pictures from a few fixed cameras, with `Camera3D.fov` at 60 (fixed at 60 vertical here; Godot's default is 75)
- every placed thing's position and rotation, and ground heights at many points, printed by a script that
  `extends SceneTree` (`godot --headless --path . --script dump.gd`)
- what its tests assert; with none, measured walk and run speed, jump height, how far a pushed thing goes

## 2. What becomes what

### Scenes and code

| Godot | Wayfire |
|---|---|
| Node tree, `.tscn` | no scenes or tree: Rust that calls `add_*`. No parent and child: multiply `Mat4`s and `place_thing` each step. Things go by name, the first that matches |
| GDScript, C#, GDExtension | Rust |
| `_ready` | the code before `run` |
| `_process`, `_physics_process` | `on_step`, after each step of exactly 1/60 s (`DT`) |
| signals | none: ask each step (`pressed`, `hits()`, `splashes()`, `closing()`); your own events are a `Vec` you drain |
| `await`, `Timer`, `Tween` | count steps; interpolate by hand |
| autoloads, groups | fields and lists of names in what `on_step` owns; shared between closures, `Rc<RefCell<_>>` |
| `Resource` (`.tres`, `.res`) | Rust structs and constants; print the values of a binary `.res` from Godot |
| `randf`, `randi` | the engine gives a game no random numbers: write a seeded generator |
| `Time.get_ticks_msec` | count steps; `clock()` is whole seconds. Never the system's clock: replays break |

### Bodies and physics

| Godot | Wayfire |
|---|---|
| `CharacterBody3D`, a person | `add_player` or `add_walker`, `steer`, `set_speeds`, `walker_motion`. Full pace at once (no acceleration), gravity 9.81 whatever yours was (jump speed = sqrt(2 x 9.81 x height)); terrain of 40° and up is taken on hands and feet, and deep water is swum, by itself: both need poses |
| `StaticBody3D` | `add_static(name, mesh, transform, Some((shape, pose)))`; `add_solid` for unseen |
| `RigidBody3D` | `add_prop` with a `ColliderBuilder`, its mesh centred on the origin. No forces or impulses, no velocity to set or read: only `throw_held`, and `hits()` for hard knocks |
| `AnimatableBody3D` | a door: `add_hinged`, `swing`, `swung`. No lift or moving platform: `move_thing` jumps, and carrying a walker that way is untried |
| `Area3D` | none: test distances in `on_step` |
| `RayCast3D`, ray and shape queries | `first_hit(from, toward, reach)`: name and distance, no normal, and it never finds walkers (aim at people by your own maths); `floor_below`, `name_below`, `room_at` |
| collision layers and masks | none; `add_thicket` stops people only, `set_solid`, `add_static` with no shape |
| concave and convex shapes | `SharedShape::trimesh`, `SharedShape::convex_hull`, from `mesh(id)`'s vertices and indices |
| heightmap terrain | one square `Terrain::from_fn(cells, cell, height)` round the origin, textured by slope and height (`textures`), not painted; `add_water(level, half)`, one level |
| `GridMap` | a box or a batch copy, and a solid, for each cell |

Godot's physics and Rapier differ: tune weights, friction and pushes here rather than copying them.

### Characters and getting about

| Godot | Wayfire |
|---|---|
| skinned `AnimationPlayer` | `Skin::load`, `skin.clips`, `skin.moves(clip, seconds)`, `skin.bend` (a pose per thing) or `skin.pose`. `moves` goes round for ever: hold a one-shot just short of `clip.seconds` |
| `set_bone_pose_*`, procedural animation | no local poses: `moves[i]` takes bone `i` from rest to now, in the model's space. Work down `skin.bones`, parents first |
| other `AnimationPlayer` tracks | code in `on_step`; sounds on a timeline, `Cues` |
| sitting, lying | `hold_walker`, `release_walker` |
| `NavigationAgent3D`, navmesh | `ways(low, high, cell, radius, floor)`, a grid made after the first step, then `route(from, to)`. Turning points only: following, replanning and stepping aside are yours. Set `Steer.to` so a script warns of one who is stuck |

### Looks

| Godot | Wayfire |
|---|---|
| `Camera3D` | one camera: behind the player (`camera.yaw`, `pitch`, `distance`, `height`) or `camera.fixed`; `camera.ortho` for one with no perspective (Godot's `size`). `to_screen`, `screen_ray` |
| `DirectionalLight3D`, `WorldEnvironment` | `sky` (an `.hdr`), `hour`, `day_seconds`, `weather`. Or `world.light = Some(Light { .. })`: your own sun, second light, ambient, rim, fog, background and film curve (`white` is Godot's Filmic `tonemap_white`), in place of all of those |
| `OmniLight3D` | `lamps.push(Lamp { .. })`: lights only inside a box, no shadow, the 8 nearest at once |
| `StandardMaterial3D` | a picture, `set_normal_map`, `set_surface` (rough, metal, glow). `set_look`: `Look::Unlit` (unshaded), `Look::Sheer` (alpha blended), `Look::Shine` (added); `set_tint` with alpha blends any thing; `set_glow`. Colours are linear: `linear([r, g, b])` of a Godot `Color` |
| `MultiMeshInstance3D`, LOD | `add_batch` with `levels`; `simplified` makes a lighter mesh; `grass` for grass |

Set `world.light` and `world.quality` in `build`, before the first picture, and on every screen of the game. With a
light of its own a game has no rain map, corner shade or mirror on the card, its depth is not kept (a phone's card
may then leave it out of memory; not yet measured on one), and what has no normal map is drawn by a shorter shader
(a fifth less for a scene of 40 textured models, on a GTX 1650). A screen without it is drawn the long way, with
all of those.

### UI, input, sound, saving

| Godot | Wayfire |
|---|---|
| `Control`, themes, containers | draw every step: `draw_rect`, `draw_round_rect`, `draw_border`, `draw_text`, `draw_image` on a screen 720 units high. `draw_gradient`, `draw_shadow`, `draw_image_turned`, `clip_to` (a scrolling list). `button`, `toggle` and `slider` are the only widgets (mouse and pad). `add_font` and `set_font` for fonts of your own, shaped by their script; `wrap_text`, `draw_text_outlined`. No containers or text fields |
| `InputMap` | `controls.forward`, `jump` and the like for moving; your own list of key names with `pressed` and `held`; `mouse`, `wheel`, `left_stick`, `right_stick`, `released`; a finger is the mouse, and `touches` has them all; `buzz` shakes a phone. No analogue triggers or typed characters. `Escape` closes the window unless `keeps_escape`; `F8` is the bug key (`bug_key`) |
| `AudioStreamPlayer`, `3D` | `add_sound`, `play(name, at, volume)`, `play_varied`, `set_loop`. Volume is 0 to 1, not decibels (`db_to_linear`); a sound is placed by left, right and distance only. A one-shot cannot be stopped |
| audio buses | `audio.volumes`: all, effects, ambience, music. No effects or reverb. Music that never stops is a `set_loop` (`audio.music` leaves quiet between pieces) |
| `user://`, `ConfigFile`, `FileAccess` | your own files under `data_dir(name)` (create the folder); `thing_pose` and `move_thing`; save on `closing()`. To keep players' old saves, have Godot export them as text |
| export presets | none: copy the program and assets yourself, find assets beside `std::env::current_exe()`, and send the font's licence, `src/font/OFL.txt` |

## 3. Assets

| File | Here |
|---|---|
| `.glb`, `.gltf` | `load_model`: a mesh for each part, not yet placed; names, lights, cameras and animation are not read, nor parts without indices; quantized positions or normals are refused. `Skin::load`: one part of one skinned mesh, four bones a vertex |
| `.fbx`, `.blend`, `.obj`, `.dae` | convert to glTF |
| `.tscn` with meshes | not read: in Godot, Scene > Export As > glTF 2.0 Scene (`ShaderMaterial`s are lost). A scene built by code: port the code, or export the running tree with `GLTFDocument` |
| PNG, JPEG, `.hdr` | load; pictures on meshes are shrunk to 1024 pixels a side |
| WebP, EXR, TGA, SVG | convert |
| `.wav`, `.ogg` (Vorbis), `.mp3` | load |
| `.import`, `.godot/`, `.uid` | ignored: take source files, and redo scale, levels of detail and loop settings |

- A character in several meshes or materials shows only one part: join them into one mesh with one picture first.
- Godot's name suffixes (`-col`, `-colonly`) do nothing: a `-colonly` mesh is drawn. Leave them out and add the
  shapes in code.
- **Before committing any asset, find its licence and write it down.** Free to use in a game is not free to put in a
  repository: store packs and generator services may forbid it. No licence found: leave the file out of git and load
  it from a folder of its own. Never copy `.env` or key files.

## 4. Order of work

Do not start a step until the one before passes. Every script ends with `expect warnings 0`, since a warning alone
still exits 0. Skill `playtest` has the script words and the live MCP server.

| Step | Port | Checked by |
|---|---|---|
| 1 | an empty game (`wayfire new`) | `cargo run --release -- --run test.txt` |
| 2 | the ground | a Rust test: heights equal the ones Godot printed (`examples/valley/main.rs` has one) |
| 3 | buildings and their shapes | walk at each wall and `expect` a stop; `camera X Y Z TX TY TZ` and `shot` beside Godot's pictures |
| 4 | player and camera | `expect` on distance walked, jump, slopes, steps |
| 5 | loose things and doors | push them; `expect crate.x`, `expect door.swung` |
| 6 | rules and state | `report` values to `expect`; `tell` words that jump to a state instead of waiting for it |
| 7 | HUD, menus, input, saving | `read`, `expect text`, keys and pad; save, move and load within one run (each run's save folder starts empty) |
| 8 | characters, animation, paths | `look`, `shot`, on slopes and in doorways, not only on flat ground |
| 9 | sound | `listen`, `expect heard.NAME` |
| 10 | looks and speed | `stats`, then the person plays it in the window |

## 5. Traps

- **Turned round.** Godot code and cameras face -Z; yaw 0 here looks along +Z, and right is then -X. Copy positions
  as they are; a yaw taken from code that faces -Z needs 180° added. glTF models face +Z and need none.
- **The player's `y`.** `put` takes the feet; `expect y` reads the middle of the body, about 0.9 m higher.
- **Noise.** The crate `fastnoise-lite = "1"` is the library behind Godot's `FastNoiseLite`, with other defaults: set
  noise type (Godot's default is `OpenSimplex2S`), fractal (FBm), octaves (5), frequency and seed.
- **Numbers.** GDScript's `float` is 64-bit: do world maths in `f64`, narrow at the end. Rust's `clamp` panics when
  min exceeds max, and `%` keeps the sign (`posmod` is `rem_euclid`).
- **Looks are not solid.** Mesh and shape are given apart. A mesh without a shape is walked through, and nothing
  checks fixed against fixed.
- **`warnings=0` is not "looks right".** Posed hands, forearms and heads are checked, legs and trunks are not, and
  nothing warns of sliding feet. Look at pictures, measuring contacts on the drawn mesh, not on capsules.
- **Chance.** Seed each scattered thing from its own place, so that removing one does not move the rest and break
  tests. Keep wandering creatures out of tests that are not about them.
- **Waiting.** Give every "wait for the other one" (a door, a seat, passing) a time limit: two who wait for each
  other do so silently.
- **One huge `on_step`.** Give each feature its own file and closure from the start.
- **Comparing late.** Put the Godot picture beside yours at every step, or the person is the first to see the gap.
- **Two copies.** With the engine cloned, games from `wayfire new` share its `target`: copies with one package name
  can run each other's build.

After each step say what a script checked, what was only looked at, what nobody has seen or heard, and what was
left out.
