<p align="center">
  <img src="docs/logo.png" width="160" alt="Wayfire Engine's logo: an orange flame with a terminal prompt in it, in a ringed black disc">
</p>

<h1 align="center">Wayfire Engine</h1>

<p align="center"><b>A small 3D game engine in Rust, made to be built with a coding agent and tested without watching it.</b></p>

<p align="center">Made by Roney Dsilva</p>

<p align="center">
  <a href="https://github.com/roney492/wayfire-engine/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/roney492/wayfire-engine/actions/workflows/ci.yml/badge.svg"></a>
  <img alt="Rust 2024" src="https://img.shields.io/badge/Rust-2024-b7410e?logo=rust&logoColor=white">
  <img alt="Graphics: wgpu" src="https://img.shields.io/badge/graphics-wgpu-2f6f9f">
  <img alt="Physics: Rapier" src="https://img.shields.io/badge/physics-Rapier-6b4fa0">
  <img alt="Tested on Windows" src="https://img.shields.io/badge/tested%20on-Windows-0078d4">
  <img alt="Status: early" src="https://img.shields.io/badge/status-early-orange">
  <a href="LICENSE"><img alt="License: Apache 2.0" src="https://img.shields.io/badge/license-Apache%202.0-blue"></a>
</p>

<p align="center">
  <img src="docs/games.webp" width="800" alt="Three games side by side, divided by slanted lines: two villagers talking by a cabin, an army marching past trees, and sharks, dolphins and turtles in a sea with a boat on it">
</p>

<p align="center"><sub>An RPG, a real-time strategy game and a side-on 2D game (drawn with 3D models), all made with Wayfire Engine.</sub></p>

<p align="center"><sub>Every frame here was made by a text script, with no window open.</sub></p>

## Download

To try the valley with nothing to install, get the Windows zip from the
[latest release](https://github.com/roney492/wayfire-engine/releases/latest), unzip it and run `valley.exe`.
If Windows SmartScreen stops it, choose "More info", then "Run anyway". The zip also
has the `wayfire` tool; making a game of your own needs [Rust](https://rustup.rs).

## What it does today

| | |
|---|---|
| 🏔️ **Terrain** | A 1 km valley from noise seeds, four ground textures with surface relief, drawn in tiles; ground too steep to walk on is broken rock with ledges and knobs, in what is drawn, what is solid and `height_at` alike |
| 🌲 **Scenery** | Thousands of trees and rocks in one batch each, three levels of detail, grass that grows round the player |
| 🧍 **Characters** | The player and more walkers the game steers, as rigged glTF models the game poses each step, whose hair, hems and sleeves swing as they walk and in the wind by themselves, and whose clothes give where a hand, a chest or a seat presses on them |
| 📦 **Models** | glTF with their base and vertex colours, colour and normal maps, roughness, metalness and glow, in files of their own or inside the model; pictures are loaded only when first drawn; quantized tangents are accepted |
| 🪑 **Models as text** | A chair, an axe or a house written in a small text language (boxes, outlines, lathe, loft, cuts, bevels, mirrors, parts that turn), loaded as it is and made anew when the file is saved; `wayfire shape` checks it, draws it from four sides and writes a GLB ([docs/SHAPES.md](docs/SHAPES.md)) |
| 🧱 **Physics** | Walking, jumping, small steps, crates and barrels you can push, doors that swing on hinges and stop against what is in the way, and things moved or removed while running |
| 🔊 **Sound** | Sounds by name, placed left or right of the camera; steps by surface as each foot comes down, wind, birds and music that play by themselves, and a volume for each group |
| 🎮 **Controls** | Keyboard, mouse and gamepad; a game can read every key, button, stick, the pointer and the wheel, remap or turn off the built-in controls, and set the camera and walking speeds |
| 🔤 **Text and menus** | Smooth text, pictures, see-through rectangles with round corners and borders, sharp at any window size; buttons, picture cards, toggles and sliders for mouse and gamepad; a paused world behind a menu; a script reads what is on screen |
| 🪟 **Title, icon, splash** | The window opens with a splash that keeps moving while the game loads and fades into it; a game gives its own title, icon and words |
| ☀️ **Light** | Sun and sky read from a photograph, soft shadows out to 220 m, day and night with a moon and stars, lamps that light their own room, light that comes off what it falls on (into a room by its door and windows, off its floor and walls, up under a porch), glass, ambient occlusion, haze, anti-aliasing |
| 🌧️ **Weather** | Rain and snow that stay out from under roofs, overcast light, lightning, wet ground with puddles, lying snow, and clothes that show what they have been through |
| 🌊 **Water** | Ripples over a bed that shows through and darkens with depth, the banks and sky mirrored, shores that curve, with foam and damp sand where the waves run up, rings and spray round whoever wades or whatever falls in, and wading slows them |
| 📜 **Scripted runs** | Drive the game from a text file and read back what happened |
| 👂 **Hearing in words** | `listen` says what was played, how far off and how loud, with no audio device |
| 👁️ **Sight in words** | `look` says what is on screen, and why something is not; `stats` says what a frame costs |
| 🚨 **Clip detection** | Reports the player or a loose thing staying more than 3 cm inside something |
| 🧐 **A second pair of eyes** | Scripted runs warn of what a player would see: hands and heads through bodies and things, things held or worn that go into anything, things that pop in or out, jump or float, people stuck or standing in bushes, with no code in the game |
| 🔁 **Repeatable** | The same script gives the same result, shown by a fingerprint of what a player would see and hear, and of what the game reports |

## AI-native

Wayfire works best with an AI coding agent. A game runs from a text script with no window and answers in
text: what is on screen and why something is not, what goes into what, whether expected values hold, and a
fingerprint of the final state. So an agent can build and test a game without watching it.

Open the repo in [Claude Code](https://claude.com/claude-code) and it picks up `CLAUDE.md` and these skills:

| Skill | For |
|---|---|
| `/first-game` | go from nothing to a running game |
| `/playtest` | script a run, read it, turn a bug into a failing script |
| `/build-a-game` | make a world with the `World` API |
| `/make-a-model` | make a prop as a text file, check it and look at it |
| `/fix-a-report` | bring back a bug a player saved with F8, and fix it |
| `/port-a-godot-game` | bring a Godot game over to Wayfire |
| `/measure` | memory and frame cost of a release build |
| `/hunt-bugs` | look for bugs nobody has reported, by random play that a watcher follows |

## As a Claude Code plugin

No clone needed. The `wayfire` program comes ready-built, for Windows and Linux, in the
[latest release](https://github.com/roney492/wayfire-engine/releases/latest): put the unzipped folder on your PATH.
A game is Rust code, so building one still needs [Rust](https://rustup.rs) 1.96 or newer, and on Linux the
packages named under [Try it](#try-it). To build the program
yourself instead, or on another system, take it from [crates.io](https://crates.io/crates/wayfire):

```sh
cargo install wayfire
```

Then start `claude` in an empty folder named for your game, and in it:

```text
/plugin marketplace add roney492/wayfire-engine
/plugin install wayfire@wayfire-engine
```

Run `/reload-plugins` if asked to, and ask for your game. The plugin brings the MCP server below, which plays the
game of the folder Claude Code was started in, and these skills:

- `/wayfire:first-game`: from nothing to a running game
- `/wayfire:build-a-game`: make a world with the `World` API
- `/wayfire:playtest`: script a run and read what happened
- `/wayfire:make-a-model`: make a prop as a text file
- `/wayfire:fix-a-report`: fix a bug a player saved with F8
- `/wayfire:port-a-godot-game`: bring a Godot game over to Wayfire

## A world that stays live, over MCP

[`cli/`](cli) is an MCP server, with `serde_json` as its one dependency, through which an agent plays the
game it is working on:

| Tool | Does |
|---|---|
| `play` | runs script lines in a world that stays loaded between calls; a `shot` comes back as a picture |
| `build` | compiles the edited game, plays the same lines in it, and names the first line whose result differs |
| `rewind` | goes back to a frame |
| `shape` | a model written as text: what is wrong with it, and a picture from four sides |
| `soak` | random play that looks for bugs, and a short script for each one found |
| `open_report` | brings back a bug report saved with F8: its picture, and the world played again to that moment |
| `status`, `stop` | where the world is, memory, whether the source is newer than the build; ends the game |

A panic, or code that does not compile, leaves the server running. A scripted or live run gets an empty save
folder, so it does not touch a player's saves (of a game that finds its folder with
`wayfire_engine::data_dir`, `APPDATA` or `HOME`).

This repo's `.mcp.json` starts it on the valley: run `cargo build --release -p wayfire` once, open the repo in
Claude Code and approve the server. A game of your own gets its `.mcp.json` from `wayfire new` (below).

Measured on the valley on one Windows PC: `walk.txt` (490 frames) as a fresh `--run` takes 3.6 s; in a live
world one more line takes 0.03 s, and `build` after touching the game, playing all 491 frames again, 11.5 to
11.9 s.

## Your first game

The `wayfire` program makes a game and tests it. Get it with `cargo install wayfire`, or ready-built from the
[latest release](https://github.com/roney492/wayfire-engine/releases/latest). Then:

```sh
wayfire new my-game
cd my-game
cargo run --release -- --run test.txt   # its test, with no window
cargo run --release                     # play it
claude                                  # or ask a coding agent for your game
```

A clone is for working on the engine too, or for building a game against a copy of it you can change. Run the
program from the clone then:

```sh
git clone https://github.com/roney492/wayfire-engine
cd wayfire-engine
cargo run --release -p wayfire -- new ../my-game
```

`wayfire new` writes a small game that runs ([`examples/first`](examples/first/main.rs): find three gems), its
test, `.mcp.json`, `CLAUDE.md`, `AGENTS.md` and the four of the engine's skills that are about making a game (`build-a-game`,
`playtest`, `make-a-model`, `fix-a-report`). It writes over nothing: it refuses a folder
that already has one of those files. With `--plugin` it leaves out `.mcp.json` and the skills, which the Claude
Code plugin brings. An installed `wayfire` makes a game that fetches the engine from this repository: its first
build needs the network, takes a few minutes and fills its own `target` folder. Run from a clone, the game
builds into the engine's `target` folder with the engine's lock file, so what is built already is not built
again, and it builds with no network once the engine has.

## Android

```sh
wayfire apk --run              # build, sign with the debug key, install over adb and start
wayfire apk --keystore game.keystore --alias game --password-file key.txt   # to give out
```

It needs the Android SDK with an NDK, a JDK, and `rustup target add aarch64-linux-android`. The game's
library says where it starts, `wayfire_engine::android_main!(build);`, and `Cargo.toml` what is
packed; see the top of `cli/src/apk.rs`. A finger is the mouse, `touches()` gives all of them, and the
back button is `Escape`. `--emulator` makes one for an x86_64 emulator instead. It makes an APK, not
the bundle (`.aab`) that Google Play asks of a new app. A store also takes only libraries made for 16 KB
memory pages: with `--keystore` the build fails on one that is not. NDK r28 and newer have them so;
`WAYFIRE_LIBCXX` names a `libc++_shared.so` to pack in place of an older NDK's.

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
done frames=490 expects=6 failed=0 warnings=0 state=18a8c73ef96e185d
```

This is made for coding agents and CI: no screenshots to read, and a failed `expect` gives a failing exit code.

`wayfire test`, in a game's folder, builds once and runs `test.txt` and every `scripts/*.txt`, several at once and with
no pictures. A script is **broken** if an `expect` failed, it crashed or stopped before its `done` line, or the game
made a mistake. What each said is left in the game folder's `target/wayfire-test/`, also when cargo builds
elsewhere (`CARGO_TARGET_DIR`, or a clone's `target`).
One that is not broken may still have **new warnings**, ones not listed in the `.warnings` file beside
it; an `expect warnings`, which counts them all, is judged with these. Each warning is told once, with the scripts that
met it, and the exit code says how the run went:

| Exit code | |
|---|---|
| 0 | every script passed |
| 1 | at least one script is broken |
| 3 | none is broken, some have new warnings |
| 2 | none ran: there are none, the game did not build, or `--changed` found nothing to run |

Each script that is not broken is remembered, with what the game and the engine then held, and `--changed` skips it
until it, or something it covers, changes. A script names the source files under `src` that it covers on a line among its
first, `# covers: farm chop`. A change to the engine, or to a file that no script covers, runs them all again.

`state=` is the fingerprint: where everything is and how it is drawn, the game's camera, the hour, which way
walkers face, text and rectangles on screen, lamps, `set_loop`s, every sound of `play` so far and what the game reports.
Not in it: what the game was made with (colours, pictures, meshes it has not changed) and a camera a script has
placed. It is for comparing runs made by one version of the engine.

## Frame time and fps

One command times any game built on the engine while its world moves, and prints one table:

```sh
wayfire bench                                            # in the game's folder
cargo run --release --example valley -- --bench          # the same, here
wayfire bench --sizes 1280x720,1920x1080 --shadows off,low,high --msaa 1,4
```

Each row has the milliseconds of a simulation step (physics, `on_step`, posing, with no script watchers) and of
a whole frame, its 95th and 99th percentile and worst, and fps; vsync caps none of it. With no settings asked
for, the game is timed at 1920x1080, 1280x720 and 2560x1440, and at the first size with one thing changed: MSAA 4,
shadows low, shadows off, render scale 0.5, bounced light off, low graphics. `--sizes`, `--msaa`, `--shadows`,
`--scale`, `--bounce` and `--graphics` take lists, and every combination is timed.

With no `bench.txt` the world runs for a second and is then timed for 600 frames while the camera goes once
round. A `bench.txt` in the game's folder says what to time instead, and what it must keep to:

```text
# bench.txt
wait 120
bench forward 600           # or `bench around 600`, `bench wait 600`
expect step_ms < 4
expect frame_ms < 16.7      # judged at the first size
```

Each row is a fresh game playing the whole script, so all rows time the same frames. These numbers depend on
the machine: keep `bench.txt` out of `scripts/` and `test.txt`, which `wayfire test` runs.

A game sets how it is drawn with `world.quality` (`msaa` 1 or 4, `edges`, `shadows`, `scale`, `bounce`, `hair`, `leaf_glow`, `grade`; the default is
1, true, `Shadows::High`, 1.0, true, true, 0.7, false), and `WAYFIRE_QUALITY="msaa=4 shadows=off scale=0.5 bounce=off"` sets it for one run.
With one sample a pixel, `edges` smooths them in the finished picture; `shot a.png raw` shows it as the window has it.
A game may change it as it plays, to keep up on a slow machine: `scale` takes effect in the next picture, and for
another `msaa` a window goes on drawing with the one it has while the pipelines for the other are built on a thread,
so no picture waits. Other `shadows` build the renderer anew, which a player sees as a pause.
`leaf_glow` is how much of a sun behind them `Look::Foliage` and `Look::Grass` let through to the eye, warmer and deeper
in colour; in shade they let none through, and 0 is without it. In a script `quality leaf_glow=0 bounce=off` sets any of
these, and `expect quality.leaf_glow > 0` reads them.

`world.grade` colours the finished scene, and not the text and pictures a game draws over it: `Grade { exposure, contrast,
saturation, warmth, shadows, highlights }`. It needs `world.quality.grade = true`, and the one it starts
with changes nothing and costs no pass; any other takes about a third of a millisecond at 1920x1080 on an RX 550. To fade by the hour
or the weather, set `world.grade = clear.toward(storm, 0.3)` each step. `quality grade=on` switches it in a script, and scripts
read `grade.warmth`, `grade.shadows.b` and the rest.

## The valley

<p align="center">
  <img src="docs/walk.webp" width="800" alt="A hiker runs through a stack of crates in front of a cabin, then the camera goes round him to the woods">
</p>

<p align="center">
  <img src="docs/valley.webp" width="800" alt="The camera turns a full circle: a wooden cabin, pine woods, rocky hills and a lake">
</p>

<p align="center">
  <img src="docs/lake.webp" width="800" alt="A hiker walks over the sand and into a lake that mirrors the woods on the far bank, ringing the water as he wades">
</p>

The first game on the engine is the valley from *Farpost*, the game it is being built for. The ground is
checked against heights printed by Godot at 90 points. Its boots follow slopes and steps, and steps sound of
what is underfoot. The textures, models and sound recordings are CC0; the wind and rain are generated. Where the
newer sounds are from is in [SOURCES.md](examples/valley/assets/sounds/SOURCES.md).

The hiker and the recorded walk belong to *Farpost* and are not in this repo: without them the player is
KayKit's hooded rogue ([CC0](examples/valley/assets/rogue/CC0.txt)), and everything else is the same.

## Try it

You need [Rust](https://rustup.rs) 1.96 or newer and a graphics card with Vulkan or DirectX 12. It is played and tested on
Windows. On Linux it builds, passes its tests and opens a window on a machine with no card, and nobody
has played it there. A build on Linux also needs the ALSA and udev headers, on Debian and Ubuntu
`sudo apt install libasound2-dev libudev-dev`, and that goes for a game of your own too, scripted runs with no
window included; on Android it has been tried on one phone. Scripts also run with no card: pictures are then drawn in software, far more slowly.

```sh
git clone https://github.com/roney492/wayfire-engine
cd wayfire-engine
cargo run --release --example valley                                    # play
cargo run --release --example first                                     # the small game `wayfire new` starts with
cargo run --release --example valley -- --run examples/valley/walk.txt  # scripted test
cargo run --release --example valley -- --smoke 600                      # the window's loop, no window
cargo test --release --workspace --all-targets -- --include-ignored  # needs a graphics card and a sound device
```

| Key | Does |
|---|---|
| `W` `A` `S` `D` | walk |
| `Shift` | run |
| `Space` | jump, and rise when under water |
| `C` or left `Ctrl` | dive, when swimming |
| mouse | look round |
| `Esc` | leave |
| `E` | knock at the cabin's door (in the valley) |
| `F8` | save a bug report in `reports/`: a picture, and all that was pressed, as a script that plays it again |

On a gamepad: left stick walks, right stick looks, the bottom face button jumps, the right one dives, and the right trigger or a
click of the left stick runs.

A game can remap these keys and buttons or turn them off (`world.controls`).

## How it fits together

```mermaid
flowchart LR
    G["Game<br/>examples/valley"] --> W["World<br/>physics, ground, player, clips"]
    S["Script file"] --> R["script.rs"]
    W --> H["hud.rs<br/>text and rectangles"]
    H --> R
    H --> N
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

A game that takes a while to make its world calls `run_with` instead: the window opens with its
title, icon and splash, and the world is made behind the splash, which keeps moving meanwhile on a
thread of its own and then fades into the game.

```rust
use wayfire_engine::{Front, run_with};

// `icon(n)` gives n x n RGBA pixels; `wayfire_engine::logo` is the engine's own, and the default
// `note` is the small line at the foot: "made with Wayfire Engine" unless you say otherwise, or empty for none
let front = Front { title: "My game".into(), icon: my_icon, name: "MY GAME".into(), note: "a game by me".into(), ..Front::default() };
run_with(front, || build_the_world());
```

A game with its own lettering gives `wordmark: Some(include_bytes!("name.png"))`, a picture that is clear
where nothing is drawn: the splash then shows it, still and alone, in place of the icon and the big words.

A game that wants a loading screen all its own gives `loading: Some(paint)`, a
`fn paint(page: &mut World, at: Loading)` that draws the whole screen for each picture of it with `draw_rect`,
`draw_image`, `draw_text` and the rest. `at.seconds` is how long it has been up and `at.done` how far loading has
got, 0 to 1; when `at.first` is true the page is new, and takes its pictures and fonts (`add_image`, `add_font`).
Nothing of the engine's splash is then drawn, and it fades into the game as the splash does.

So that no console window opens with the game on Windows, put
`#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]` at the top of `main.rs`. What the game
prints still reaches a terminal or a pipe; call `use_terminal()` first if it prints before `run`. The icon of
the `.exe` file in Explorer is a Windows resource, which a game's own `build.rs` adds.

A game with flags of its own takes them after a `--`, which the engine leaves alone, and reads them with
`std::env::args`: `mygame -- --level 3`, or `mygame --run walk.txt -- --level 3`. Anything else the engine does not
know is refused.

## What a game can do

Before `run`, or each frame inside `world.on_step(|world| ...)`:

| On `World` | Does |
|---|---|
| `held("KeyE")`, `pressed("PadSouth")` | is it down; did it go down this frame |
| `add_walker("anna", feet, yaw)` | another person, who collides and is checked for clips as the player is |
| `steer("anna", Steer { go, run, face, jump, dive })` | where to walk until told otherwise, a yaw to turn to, and one jump |
| `passing("anna")` | whom she goes round, gives way to or is held up by just now, for a word or a nod: with a `Steer::to` she does it by herself |
| `doorway_at(feet)` | the doorway somebody there would be standing in |
| `walker_motion("anna")` | facing, speed, grounded and where the feet are |
| `climbing("anna")` | on ground of 40° to 79° a walker goes on hands and feet, and this is the way the face looks: the game poses them, and jump lets go |
| `vault("anna")` | a jump at something they can get over or on to, a fence, a wall, a log, a roof, is made over it when there is room beyond: a `Step`, `Vault`, `Climb` or `Mantle` by how high it is over their feet and how thick, a `Catch` in the air, a `Perch` when they come down on a rail. The engine takes the body the way; this says how far along they are, where the edge is and where each hand is on the top, for the game to pose. Not with more than 6 kg in the hands |
| `limbs_in("anna")` | how many metres of what `set_limbs` was told is inside anything firm, the hands they hold on by left out |
| `in_walls("anna")`, `clear_of_walls("anna")` | how many metres of what `set_limbs` was told is in a wall, and the step that puts it clear. One who walks is put clear without asking; a game adds the step to where it holds one who does not (`hold_walker`) |
| `climb("anna")` | how they hold it: `limbs`, two hands and two feet, each at a ledge or a knob that stays where it is while the body is hauled past, one on its way at a time |
| `keep_out_of_ground("anna", &flesh, at, &mut moves)` | whatever the pose, no head, hand, shin or foot of theirs is in a steep slope: the back and the head bend from it, elbows and knees swing clear, hands turn about what they hold. Done to a pose after `put_feet_down`, with one `Flesh::of(&skin, [hips, neck], &[arms and legs])` for each model |
| `swimming("anna")` | in 1.35 m of water and more a walker swims, slowly or with run fast, and climbs out at a bank; this is whether they stroke along or tread water, and whether they are under it: the game poses them |
| `bubbles(at, count, spread)` | let bubbles go at a point under water: they wobble up to the surface |
| `move_batch("minnows", transforms)` | put the copies of a batch without shadows somewhere else, every step if need be |
| `set_walker_model("anna", mesh)`, `place_walker_model("anna", transform)` | draw a model, such as a `Skin`, in place of the capsule |
| `move_thing("door", pose)`, `remove_thing("door")` | move or remove a thing or a walker |
| `add_hinged("door", mesh, hung, shape, kg, [from, to])` | a door or lid on an upright hinge at `hung`, shut as `hung` is turned, swinging between two signed angles in radians |
| `swing("door", speed)`, `swung("door")` | set it swinging, radians a second; how far it stands from shut and how fast it turns, both signed turns about +Y |
| `can_pick_up("crate")`, `within_reach("player")`, `pick_up("player", "crate")` | say what may be picked up, find the nearest, take it in the hands; held, it keeps out of walls and people |
| `held_by("rod", Some("anna"))`, `worn_by("pack", Some("anna"))`, `keep_clear(&["rod"], at, "anna", grip, None)` | say what a game puts in somebody's hands or on their back, and where it can be without being in anything: bodies and hair, walls, furniture, trees, cars, the ground. The engine's own hand tools are looked after, and a scripted run warns `held` when something is in something |
| `skin_mesh.lies_on(strap, at, &keep)` | a strap or a belt of your own made to bend as the body under it does |
| `Mesh::rounded_box(size, radius, steps, color)` | a box with every edge rounded, for furniture and whatever is seen from close by |
| `Mesh::slab(&outline, high, edge, steps, color)` | anything of one height with its outline seen from above and its edges rounded: a worktop, a plinth, a canopy. `rounded_rect(size, radius, steps)` and `bowed(size, bow, steps)` give outlines with rounded corners and with a bowed front |
| `Mesh::lettering(text, high, deep, color)` | words as solid letters, for signs |
| `Mesh::lathe(outline, color)`, `mesh.with(other, at)` | a turned shape (pot, plate, cup) and one mesh fixed to another: household things without a model file |
| `facade::pierced`, `arch`, `moulding`, `column`, `balustrade`, `hood`, `awning`, `roof`, ... | what fronts and roofs of buildings are put together from, to any size: walls whose openings go in, cornices, shades over windows, roofs of tiles with eaves. Many of one are a batch |
| `Mesh::turned(&rings, square, color)`, `Mesh::sculpted(&clay, blend, cell, color)`, `mesh.part(keep)` | a tub or basin, oval to nearly rectangular; a soft body round a skeleton with its pulls for `Skin::new`; a skinned character's head or hands on their own |
| `add_spray("shower", mesh, look, spray)`, `set_spray("shower", true)` | drops or puffs let go from one place over and over: a shower, a tap, a kettle's steam |
| `lock("door", true)` | a shut door that is neither pushed nor swung until it is unlocked |
| `add_drawer("desk", mesh, at)`, `add_cupboard("larder", mesh, hinge, depth)`, `add_furniture("cabinet", &parts, at)` | a drawer that slides out, a door with room behind it, or a model whose parts are named `drawer` and `door` made into them (`load_parts`) |
| `set_open(name, true)`, `opened(name)`, `container_ahead("player")`, `put_in("player", name)`, `take_out("player", name)`, `stow(name, "hammer")`, `contents(name)` | open and shut it, put what is held inside and take it out again; what is inside rides with the drawer |
| `containers_state()`, `set_containers_state(&state)` | how far each stands open and what is in it, as one string for a save |
| `one_handed("hammer", hold, head, face)`, `strike("player")`, `hand_grip("player")` | a tool held in one hand and swung: it knocks walkers, sends loose things and dents the rest |
| `carry_at("torch", hand, up)` | how a one-handed thing is carried otherwise than a hammer: a torch held up, a can hung from its handle; said again each step, it moves in the hand |
| `add_ladder("ladder", at, long)`, `on_ladder("player")`, `rungs("player")` | a ladder: carried on edge, put down leaning on a wall or lying, climbed up and down and stepped off onto a roof |
| `put_down("player")`, `throw_held("player")`, `let_go("player")` | set it down upright where there is room (on the table or shelf the player looks down at), throw it (the heavier the less far: `throw_energy`), or drop it |
| `holding("player")`, `grips("player")`, `put_place("player")` | what is held, where the two hands go on it, and where it would be set down: save it as being there |
| `hits()` | what was struck this frame: `name`, `into`, `speed`, `way`, `mass`, and `by` whoever threw it |
| `knock("anna", way)` | knock a walker off their stride; a thrown thing does this by itself |
| `hit_stop(&["player", "anna"], seconds)`, `stopped("anna")`, `nudge_camera(way)` | a blow lands: both stop where they met for a few frames, a knock waits until then, and the camera gives with it |
| `first_hit(from, toward, reach)` | the name of the first solid thing that way, walkers left out, and how far |
| `aim()`, `camera.aside = 0.6`, `camera.zoom = 4.0` | where the camera is and looks; stand it over a shoulder, or look through a sight. A script line `aim anna.Head` turns it onto something |
| `shoot("player", from, way, reach)`, `shot_lands(&hit, power)` | what a shot meets first (name, body part, point, material, water), then what that does: marks and holes by material, chips, sparks, splashes, sounds, a push |
| `muzzle_flash(at, way)`, `scatter("sparks", from, way)` | a gun's flash and smoke, or one lot of chips, dust or leaves |
| `car_crashes()`, `breaks(solid, round, speed, kilos)` | what a car ran into that does not move, and which of it gives way at speed; a crash is heard as what was struck |
| `set_matter(name, Matter::Metal)`, `set_tearable("door", Vec3::Y)` | what a thing is made of, and which may have ragged holes shot through them along the grain |
| `damage_near(at, within)`, `mend(at, within)`, `damage_text()`, `restore_damage(&text)`, `clear_damage()` | the damage that lasts: find it, patch it, save it and load it |
| `lamps.push(Lamp { at, color, reach, room, sky })` | a light that shines inside the box `room`, and out of it by its open doors off what it lights; the 8 nearest are lit; no shadows of its own. `sky` is the share of the sky's light in the room on low graphics, and wherever the light that comes in is not worked out |
| `set_speeds("player", walk, run, jump)` | metres a second; 1.8, 4.8 and 4.5 to start with |
| `thing_pose("crate0")` | where a thing or a walker is, as `move_thing` takes it back: for saving a game |
| `paused = true` | walkers, physics and clip checks stop; keys are read, `on_step` runs and the picture still moves |
| `camera.yaw`, `.pitch`, `.distance`, `.height` | turn the camera behind the player, and set how far back and high it is |
| `camera.fixed = Some((eye, target))` | take the camera over; `None` follows the player again |
| `hour = Some(9.0)`, `day_seconds = 600.0` | the sun, moon, sky and lamps follow the hour; a day passes in that many seconds |
| `darkness = 0.8` | nights darker than one can well see in, but for the moon: 0, as at the start, to 1 |
| `set_fire("camp", Fire::at(at, size, heat))`, `set_firelight("camp", Some(lamp))` | flames, smoke and a light that wavers, from a candle to a burning shed; the light may be your own `Lamp`, which goes out with the fire |
| `add_post("p0", foot, Post::default())`, `add_cable("wire", "p0", "p1", Cable::default())` | a post, and a cable that sags between the tops of two: a car fast enough breaks a post off, a tree that falls on it or a fire set on it (`set_burning`) brings it down, and `fell_post("p0", way)` does it for you. The cable comes down with it, lets go of a post that falls too far, and drapes over people and cars; `post_down("p0")`, `cable_points("wire")`, `burning("p0")` say how things are (`examples/cables`) |
| `set_thing_mesh("crate", mesh)`, `thing_mesh("crate")` | draw a thing as another mesh of its size, such as a `Mesh::dyed` of it, scorched |
| `skip_to(7.0)`, `skipping()` | sleep or wait: the screen goes dark, the clock is turned while it is, and it lifts |
| `ways(low, high, cell, radius, floor)` | a grid of where someone fits; `route(from, to)` gives the turning points |
| `skin.bend(world, "anna", &moves)` | pose one of many sharing a mesh, on the graphics card, 16128 bones in all |
| `skin.clips`, `skin.moves(clip, seconds)` | the model's animations, and the `moves` that show one at a time, round and round |
| `fade.play(&skin, Play::of(clip), 0.3)`, `fade.pose(moves, 0.3)`, `fade.bend(&skin, world, "anna")` | with one `Fade` for each body, a clip or a pose gives way to the next over 0.3 s; one broken off half way goes on from where the body is. `Play { stride, .. }` keeps two walks in step, `once` stops at the end, `fade.off` shows each change at once |
| `skin.stance(clip, t)`, `skin.stance_of(&moves)`, `a.mix(&b, 0.4)`, `a.mix_by(&b, 1.0, &skin.mask(&["spine"])?)`, `skin.show(&stance)` | poses taken apart and mixed by weights of your own, limbs as long as they are; by a mask, the arms of one on the legs of another |
| `skin.take_clip(&other, clip)` | a clip of another file (`Skin::load_clips`) as one of this model's own, its bones matched by name, or why it does not fit |
| `add_car("car", Car::default(), feet, yaw)` | a car to drive, with its own model (`src/world/car/car.glb`, remade by `gen.mjs` beside it) and your paint: four wheels on springs, gears, offroad, a camera that follows it; E gets in and out by its door, W A S D drive, Space is the handbrake, H the horn, L the lights, a pad does the same. Its motor, tyres, skids, crashes, doors and horn are made by the engine, and it dents, smokes and in the end stops |
| `add_bike("bike", Bike::default(), feet, yaw)` | the same on two wheels, by the same keys and calls: it leans into its bends, stands on its stand when nobody is on it, throws its rider in a hard crash (`thrown()`, for the game to `tumble` them) and lies there until `set_upright`. `astride("player")` is where a rider's seat, hands and feet go, for the game to pose them. Its model is text, `src/world/car/bike.shape`, and all bikes are drawn from the same meshes |
| `drive("car", Drive { throttle, steer, .. })`, `car("car")`, `car_hits()` | drive it from the game, ask its speed, revs and gear, and who and what it has struck; `tumble(&hit.what, hit.throw)` throws one it met at speed (`tumble_from` one who was lying); nobody is ever left inside a moving car |
| `tumble("anna", velocity)`, `tumble_struck("anna", velocity, at)`, `tumbling("anna")` | off their feet, thrown at that speed or struck at a point: whoever has a skeleton falls limb by limb, bent no further than people's and animals' joints bend, against the ground, walls, trees, cars and each other. How the limbs lie is `skin.limp(&world, "anna")` for the game to draw. Nothing to set up: the bones' names tell what each part is |
| `limit_poses(false)` | draw every pose as it is given. From the start nobody with the bones of a person is drawn with a joint bent further than it goes, wrists too: a hand stays where the pose has it by the middle of its palm, and the elbow swings before the hand turns. `anna.asked` is how many degrees past that a pose was. A game that smooths poses over time calls `skin.jointed(&mut world, "anna", moves)` before it does; animals and things are left alone |
| `keep_apart([Posed { name: "anna", skin: &skin, at, moves: &mut hers, lies: [0.0; 2] }, Posed { name: "ben", .. }], &[("Head", "Head", 0.004)])` | two bodies out of each other, all of each by the skin that is drawn, until they touch and no further: arms and hands first, then necks and backs, no joint past what it does and nothing in a jump. Once a frame for a pair that is near, last before their moves are smoothed or drawn. What it gives back is how far each has still to stand aside, for the game to walk them: no foot is moved. Parts whose names are given may be so far in each other (`f32::INFINITY` leaves them alone), and a hand that `lies` 1.0 is laid on the other, palm and fingers. One who is limp stays as they lie and the other gives way. `skins_in("anna", "ben")` is how deep any part of one is in the other, `anna.in.ben` in a script |
| `get_up("anna", to, seconds)`, `rising("anna")` | up again from however they lie, with no jump, into the pose the game gives next |
| `skin.get_up(&mut world, "anna", seconds, &moments)` | the same as somebody was recorded doing it: `moments` as `skin.bend` takes them, from lying on the front to standing. They turn over on to their front first, on the side there is room, and each hand and foot that is on the ground in the recording stays where it is put down, a hand flat; where there is no room for it, or on four legs, as by `get_up` |
| `flinch("anna", velocity, at)`, `faint("anna")` | one on their feet gives to a blow and comes back; one off their feet stops bracing |
| `hold_limp("anna", &holds)` | hands on one who is limp: those places go where the hands go and all the rest hangs; called each step until they are let go |
| `ragdolls = 24` | the most bodies the physics moves limb by limb at once, nearest the camera first; the rest play a fall and lie |
| `car_near("player")`, `get_in("car", "player")`, `get_out("player")`, `seat("player")` | a way in of the game's own, and where to draw the driver |
| `ride("car", "anna")`, `riders("car")` | put others in the free seats; `seat("anna")` says where each sits |
| `open_door("car", "fl", true)`, `door_near("player")` | hold a door (`fl`, `fr`, `rl`, `rr`, `back`) open or let it shut, and which one somebody stands by |
| `at_their_door("player")`, `haul_out("player", "anna")`, `unhand("player")` | one stood outside hauls somebody out of their seat through the open door, out over the sill and onto their feet; `seat(..).hauled` says how far along, and driving off early breaks the hold |
| `load_boot("car", "crate")`, `stowed("car")`, `take_from_boot("car", "player")`, `unload_boot("car")` | a loose thing into the boot and out again, never a walker; `boot_spot("crate")` is where to save it |
| `headlights("car", Some(true))`, `honk("car")` | lamps (head, tail, brake, reverse) by themselves or as asked, and the horn |
| `damage_car("car", at, speed)`, `repair_car("car")` | dent it where it is struck, and mend it |
| `terrain.lay_road(&Road::dirt(points), water)`, `Road::gravel(points)` | before `set_terrain`: a road levelled into the ground so a car runs smoothly, painted as ruts or gravel, bridged over water, free of grass; a car grips it better |
| `terrain.lay_roads(&streets, water)` | the same for the streets of a town, all at once: where they meet, cross or run side by side the ground they share is at one height, and each comes to it bit by bit |
| `world.cover = Some(Cover { much: 0.8, ..Cover::default() })`, `world.wear(corners, how_much)`, `world.grown_at(x, z)` | turf over a place's own earth (`Shore::across`), blended by which of the two is higher, its colour changing over metres and over fields; worn bare in yards and on paths as a function says, and asked of when something is planted. `Surface::soiled` has the same ground lie on paving. Tufts of `world.grass` and `world.undergrowth` take its colour and thin out with distance |
| `world.add_verge(&strips, reach)` | the ground's own ragged edge over paving and against the foot of walls |
| `terrain.route(from, to, water, blocked)`, `road_near(x, z, margin)` | a way for a road round houses and water over gentle ground; keep trees, rocks and fences off it |
| `hold_walker("anna", feet, facing, limbs)`, `release_walker("anna")` | hold a sitting or lying pose, solid along the limbs |
| `pin`, `set_solid`, `place_thing`, `set_hidden`, `room_at` | hold a loose thing, let things through one, move only what is drawn, stop drawing one that keeps its pose, ask if someone fits |
| `report("name", value)` | a value of the game's own for scripts to `print` and `expect`. Not under a name the engine has a value of, such as `frame`, `clips` or `broken`: scripts read the engine's |
| `draw_rect(at, size, [r, g, b, a])`, `draw_text("Health", at, size, color)` | a flat rectangle or a line of text over the picture, for this step |
| `draw_round_rect(at, size, radius, color)`, `draw_border(at, size, radius, width, color)` | a rectangle with round corners, or just its edge |
| `add_image("coin", path)`, `add_image_pixels(..)`, `draw_image("coin", at, size, color)`, `image_size("coin")` | a picture over the game, for this step: an icon, a crosshair, a map; `color` multiplies it |
| `set_surface(material, Surface { rough, metal, glow })`, `add_surface(..)` | how a material shines, or a light of its own; a glTF model brings this with it |
| `repainted(material, colour, relief, shine)` | a copy of a material with its pictures painted over, for the same mesh in another state |
| `repaint(&mut patch, colour, relief, shine)` | the same for a patch cut from a mesh (`garment`), with only the pieces of the pictures that it shows, so it takes little memory: a face with its eyes shut |
| `screen()`, `text_size("Health", size)` | the size of the screen drawn on, and of a line of text |
| `card("coast", "The coast", at, size)`; `draw_card(.., &CardLook)` | a picture with its name under it, chosen as a button is; and only its look, for a menu of your own |
| `button("Resume", at, size)`, `toggle("Music", &mut on, at, size)`, `slider("Volume", &mut value, at, size)` | menu widgets, drawn for this step: true when chosen or changed |
| `controls.on`, `controls.jump = vec![...]` | turn off all of the built-in controls, or remap `forward`, `back`, `left`, `right`, `run`, `jump`, `dive`, and for cars `enter`, `gas`, `brake`, `horn`, `lights` |
| `controls.look_speed = 2.0`, `controls.invert_stick_y = true` | how fast the mouse and right stick turn the camera, and which way the stick looks |
| `fullscreen = true` | fill the screen with the window |
| `closing()` | true for one last step when the player closes the window: save then |
| `left_stick()`, `right_stick()` | a pad's sticks past their dead zone, right and up positive |
| `mouse()`, `wheel()` | where the pointer is on the screen, and the wheel's notches this step |
| `free_mouse = true` | show the pointer and let it go; it no longer turns the camera |
| `quit()` | close the window, or end the script's play |
| `focused()` | whether the window has the focus. Minimised, the world stands still and is silent, after one step that sees the focus gone |

Keys are named as winit's `KeyCode` (`KeyA`, `Digit1`, `F5`, `Space`, `ShiftLeft`, `ArrowUp`, `Escape`), mouse
buttons `MouseLeft`, `MouseRight` and `MouseMiddle`, and gamepad buttons `Pad` and gilrs's `Button`
(`PadSouth`, `PadStart`, `PadDPadUp`, `PadRightTrigger2`). The engine's own controls above act as well, unless the game remaps or turns them off.
`Escape` closes the window unless the game sets `world.keeps_escape = true`.

A material says how it shines as glTF's metallic-roughness materials do: `rough` from 0, a mirror, to 1,
`metal` from 0, paint or wood, to 1, bare metal, and `glow`, light of its own. Those that say something get
glints from the sun and the lamps and mirror the sky above and the ground below; the rest, the ground, grass
and plain colours stay matte. A glow lights nothing round it: put a `Lamp` there for that.

Light comes off what it falls on, with nothing for a game to do and nothing worked out before it runs: rooms are
lit by what comes in at their doors and windows and off their own walls, and it follows the hour, the weather, a
door that opens and a wall that goes. The ground and `Look::Plain` throw it back (what moves, within 16 m of the
camera); leaves, glass, people and what is smaller than 60 cm across do not, and a `glow` throws none. Past some
40 m from the camera, and on low graphics, shade is lit evenly. An eye opens up in a dim room, so what little
comes in there is drawn brighter than it is.

A fixed thing that has been moved casts shadows only near by (45 m), as loose things do. The ground cannot be
moved or removed. Its edge is a wall to walkers; one put past it falls.

### Text, a health bar, a menu

Draw again in every step: what is not drawn is gone. Places and sizes are on a screen **720 units high**, from
its left top corner, and as wide as the window's shape makes it (`screen()`, 1280 in a script), so a layout
holds at any window size. Colours are red, green, blue and how solid, 0 to 1. Later calls draw on top. A text's
`size` is its em, as on the web; `\n` starts a new line, and nothing wraps on its own.

There are four widgets: a button, a picture card, a toggle and a slider (from 0 to 1). Call them in each step, as you draw, and say
where each goes: there is no layout. A click or a tap works them. While `free_mouse` is true a gamepad does too: the
d-pad or left stick moves the pick in the order they are drawn, `PadSouth` chooses, and left and right move a slider
(the arrow keys and `Enter` do the same). The press that chose one is not held afterwards, so closing a menu with
`PadSouth` does not jump. There are no text fields or scrolling lists.

```rust
world.keeps_escape = true;
let (mut open, mut music, mut volume, health) = (false, true, 1.0, 73.0);
world.on_step(move |world| {
    if world.pressed("Escape") || world.pressed("PadStart") {
        open = !open;
        (world.free_mouse, world.paused) = (open, open);
    }
    world.draw_rect(Vec2::new(24.0, 24.0), Vec2::new(300.0, 14.0), [0.0, 0.0, 0.0, 0.5]);
    world.draw_rect(Vec2::new(24.0, 24.0), Vec2::new(3.0 * health, 14.0), [0.9, 0.3, 0.25, 1.0]);
    if open {
        let size = Vec2::new(360.0, 48.0);
        let at = (world.screen() - size) * 0.5;
        let below = |n: f32| at + Vec2::new(0.0, 60.0 * n);
        if world.button("Resume", below(0.0), size) {
            open = false;
            (world.free_mouse, world.paused) = (false, false);
        }
        if world.toggle("Music", &mut music, below(1.0), size) {
            world.audio.volumes.music = if music { 1.0 } else { 0.0 };
        }
        if world.slider("Volume", &mut volume, below(2.0), size) {
            world.audio.volumes.all = volume;
        }
        if world.button("Quit", below(3.0), size) {
            world.quit();
        }
    }
});
```

`paused` stops the world behind a menu; `controls.on = false` alone only stops the player and the camera while
the world runs on. A sound with no place, such as a menu's click, is `play("click", None, 1.0)`. A game saves by
writing its own files, with `thing_pose` to say where things are and `closing` to save on the way out.

### Sound

`add_sound("knock", files)` names one, `play("knock", at, volume)` plays it and `set_loop` keeps one going. The rest the
engine plays by itself, from what is in `world.audio`:

```rust
let audio = &mut world.audio;
// each step as the foot comes down; the game says what is where
audio.footsteps = Some(Footsteps {
    snow: "snow".into(), wet: "squelch".into(), wade: "wade".into(), stroke: "stroke".into(), land: "land".into(),
    ..Footsteps::new(|world, at| match world.name_below(at + Vec3::Y * 0.3) {
        Some("floor") => Underfoot::indoors("boards"),
        _ => Underfoot::outdoors("grass"),
    })
});
audio.beds = vec![Bed::new("wind", When::Wind, 0.6), Bed::new("rain", When::Rain, 0.7), Bed::new("crickets", When::Night, 0.2)];
audio.voices.push(Voices { sound: "robin".into(), places: treetops, when: When::Day, every: 8.0, volume: 1.0 });
audio.music = Some(Music::new("tunes", 0.4)); // first after a minute, then with 3 to 7 minutes of quiet between
```

| In a step | Does |
|---|---|
| `audio.outside.rain = 0.8` (`wind`, `snow`, `wet`, `snowed`, `indoors`) | the weather and whether one is inside, 0 to 1: beds fade over, steps get wet or snowy, birds keep quiet, walls muffle what is outside |
| `audio.volumes.music = 0.5` (`all`, `effects`, `ambience`) | the volume of a group, for a menu's slider and a saved setting; `set_group("river", Group::Ambience)` says where a sound belongs |
| `place_feet("anna", [left, right])` or `stride("anna", phase)` | where the pose has the feet, or how far through a stride it is, so that steps fit it; with neither they go by the distance walked |
| `cues.reach(world, t, at, volume)` | `Cues::new([(0.4, "chop")])` plays its sounds as an animation comes to their moments |
| `play_varied("chop", at, volume)` | never the same file twice running, and a little different in pitch and loudness each time |

None of that is in a script's `state=`, and nothing in the world can depend on it. Clips are WAV, Ogg Vorbis or MP3 files.

The font is Fira Sans Medium: Latin, Greek, Cyrillic and arrows, and a ♥ drawn for it. A character it
lacks shows as a box.

A picture is named once, before or during play, and drawn in each step like the rest:
`world.add_image("coin", "coin.png")`, then `world.draw_image("coin", at, Vec2::splat(48.0), [1.0; 4])`.
A script's `read` lists the pictures on screen with their names, and `expect image "coin"` holds them there.

## Script words

| Line | Meaning |
|---|---|
| `forward 60`, `forward+run+jump 30`, `wait 10` | hold keys for that many frames of 1/60 s (also `back`, `left`, `right`, `dive`) |
| `KeyE 1`, `forward+PadEast 30`, `MouseLeft 5` | hold keys and buttons by name; one named on two lines running stays down |
| `turn 90` | turn right, in degrees |
| `mouse 640 360` | move the pointer there, in the units of the screen; `MouseLeft 1` clicks |
| `wheel -1` | turn the wheel a notch towards you; takes a frame |
| `touch 1 400 300`, `touch 1 off` | finger 1 on a touch screen there, or lifted; the first finger is also the mouse |
| `stick left 0 -1`, `stick right 1 0` | push a stick, right and up positive, until told otherwise |
| `read` | each line of text and each picture on screen: where, how big and what it says or is named |
| `close` | what the window's close button does: one last step, then no more |
| `focus off`, `focus on` | the window loses the focus, letting go of what is held, or gets it back; takes no frame |
| `expect text "New game"`, `expect no text "Paused"` | fail the run unless some line of text on screen holds that, or unless none does |
| `expect image "coin"`, `expect no image "coin"` | the same for a picture of that name |
| `print`, `print anna.x` | position, grounded, clip count, and what the game reports; with a name, that one value |
| `wait until z > 5 600` | play with nothing held until the value compares so, 3600 frames at most or the number given; giving up fails the run as an `expect` does |
| `look` | each thing on screen, or why it is not seen; one line for each kind of scenery |
| `stats`, `stats 1920x1080` | draw calls, instances, triangles and milliseconds per frame, drawn as the window draws, and what each part of the frame took |
| `memory`, `memory 1280x720` | the MB held with a picture of 1920x1080, or the size given, drawn: on the card `textures`, `meshes`, `targets`, `probes` (of the bounced light), `other` and `card`, which is all it has set aside; in the program `held_meshes`, `held_hair` (the hairs over people's hair, as they are kept) and `sounds`; and `program`, all it has asked the system for, with the card's where the driver counts that. Then `expect memory.program < 2000` fails a run that is over |
| `bench forward 600`, `bench around 600` | play those frames live, a step and a picture each, and time them; `around` turns the camera once round. Then `expect` knows `step_ms`, `step_p99_ms`, `frame_ms`, `p95_ms`, `p99_ms`, `worst_ms`, `fps`, and `own_ms`, `own_p99_ms` and `own_worst_ms`, which leave out what other programs were at (see [Frame time and fps](#frame-time-and-fps)) |
| `shot file.png`, `shot wide.png 1280x720` | save a picture, 960x540 unless a size is given; `shot "my file.png"` for a name with spaces |
| `listen` | each sound played since the last `listen`, and each loop, bed and music that can be heard |
| `hour 21.5` | set the time of day |
| `post p0 12 30`, `cable wire p0 p1`, `burn p0 1` | stand a post on the ground at x and z, hang a cable between two posts (a fourth word is its slack), set a thing burning; `expect` then knows `p0.down`, `p0.burnt`, `wire.sag`, `wire.low`, `wire.held`, `wire.in` and `wire.on.car` |
| `put player 1 0 4 90` | put a walker's feet, or a thing, at x y z, turned so many degrees; for getting somewhere without walking there |
| `put player by anna 90 0.8` | stand somebody so many degrees round from the way another faces, or from where the head is of one who lies, so many metres off and facing them |
| `expect z > 149`, `expect grounded true` | fail the run if not so (`crate0.z` reads another thing, `anna.facing`, `anna.grounded`, `door.there`, `door.swung` in degrees from shut, signed as its range is, `door.locked`, `triangles` after `stats`, `step.worst` the milliseconds of work in the slowest step since that was last read, however busy the PC, `heard.knock`, `anna.fading` how much of the move a `Fade` is coming to shows and `anna.clip` which that is, `loop.wind`, `splashes`, `anna.depth`, `anna.holding`, `crate.held`, `crate.tilt`, `anna.struck`, `desk.open` 0 to 1, `desk.kept`, `spoon.stowed`, `anna.climbing`, `anna.vaulting` (0 not, 1 a step, 2 a vault, 3 a climb, 4 up on to it, 5 caught in the air, 6 on a rail), `anna.ragdoll` 1 while limp, `anna.bears` the hands that bear them as they get up by a recording, `anna.lain` seconds at rest, `anna.apart` metres the joints are off, `anna.in.ben` metres one drawn skin is deep in another, `anna.Hand.in.ben` the same of a part and `anna.Hand.off.ben` how far it is from it, `dents`, `free_mouse`, `quit`, `paused`, `focused`, `fullscreen`, `camera.yaw`, `camera.pitch`) |

The [playtest skill](.claude/skills/playtest/SKILL.md) has these and more: `tap`, `drag`, `window`, `clock`,
`camera`, `tell`, `expect state`.

## Where it stands

It is a young engine. The valley above, on a GTX 1650:

| | |
|---|---|
| Game in a window, 1280x720 | 60 frames a second (the screen's limit), about 900 MB committed |
| Drawn at the start | about 1.2 million triangles, 13-17 ms a frame at 1280x720 (`stats`, 4 samples a pixel) |
| Physics test, nothing drawn | 140 MB committed (27 December) |

## Next

- [x] glTF models, with normal maps and levels of detail
- [x] Rigged characters with walking and running
- [x] Trees, rocks and grass
- [x] Shadows out to 220 m and ambient occlusion
- [x] Feet that follow slopes, and jumping
- [x] Sound and gamepad
- [x] Games can read any key, drive more walking characters, and move and remove things
- [x] Text and rectangles on screen for menus and a health bar
- [x] Doors on hinges, lamps indoors and glass
- [x] Day and night, routes round walls, and many posed characters on the graphics card
- [x] Light that comes off what it falls on
- [x] Buttons, toggles and sliders, by mouse and gamepad
- [x] Ragdolls
- [ ] Other joints for a game to make, such as a rope or a chain

## License

[Apache 2.0](LICENSE), copyright 2026 Roney Dsilva. The textures, models and sound recordings in the example are CC0,
and so is the hand built into the engine, from MPFB2's base mesh ([where from](src/hand/CC0.txt)).

The font built into the engine, Fira Sans Medium, is under the [SIL Open Font License](src/font/OFL.txt), not
Apache. If you give a game to others, give them that file with it.

<p align="center">Made by Roney Dsilva</p>
