# Wayfire Engine

A small 3D game engine in Rust (wgpu, Rapier) made to be worked on by a coding agent: a game runs from a
text script with no window and answers in text.

## Layout

- `src/lib.rs` the public API, `src/world.rs` things, physics, ground, player and the clip check
- `src/scenery.rs` one copy of a batch taken out or moved, a mesh made anew, loose things that tip and settle
- `src/world/crag.rs` steep ground broken into rock, drawn, solid and in heights; `src/world/climb.rs` going up it hand over hand, `climb/leg.rs` how a climber's leg is bent; `src/world/clear.rs` bodies out of it
- `src/cover.rs`, `src/cover.wgsl` what grows over a place's own ground: turf, worn earth, its ragged edge over paving, tufts that thin out
- `src/wind.rs`, `src/wind.wgsl` grass, trees and bushes in the wind: gusts that travel, how hard it blows, what gives to it
- `src/world/spare.rs` the drawn ground let go of once it is on the card
- `src/world/stowed.rs` the vertices and indices of meshes that no thing is drawn with, packed small until asked for
- `src/world/swim.rs` walkers out of their depth, and divers
- `src/world/boat.rs` boats: floated at eight points of the hull, rowed or driven, and who sits in them
- `src/under.rs`, `src/under.wgsl` the view under water, bubbles, motes and dulled sound
- `src/world/tumble.rs` staggering, and falling and sliding off one's feet
- `src/world/pass.rs` people getting by one another: round, giving way, out of doorways
- `src/world/impact.rs` a blow between two bodies: both stop for a moment and the camera is nudged
- `src/world/stand.rs` soles put on what is under them, in any pose
- `src/world/cable.rs` posts that a car, a falling tree or fire brings down, and the cables that sag between them; `examples/cables` and its `cables.txt`
- `src/world/hold.rs` picking up, carrying, setting down, throwing
- `src/script.rs` script words and their output; `src/live.rs` `--live`, lines played as they are sent
- `cli/` `wayfire new`, and `wayfire mcp`, the MCP server that builds, runs and replays a game (`.mcp.json` starts it on the valley)
- `src/report.rs` the F8 bug report: what a player did, written down as a script
- `src/render/bounce.rs`, `src/render/bounce.wgsl` light that comes off what it falls on: scenery as blocks, and probes that send rays through them
- `src/render.rs`, `src/shader.wgsl`, `src/ao.wgsl` drawing; `src/window.rs` the playable window and gamepad
- `src/pack.rs`, `src/pack/blocks.rs` pictures in blocks for the card (BC7, BC5), and the folder they are kept in; `src/cost.rs` memory by kind and time of the program's own
- `src/fine.rs` the grain, weave and pores that surfaces have close by, worked out at the start
- `src/relief.rs` relief worked out from a picture's colours, made steeper, or laid on a mesh that has only colours
- `src/grade.rs`, `src/grade.wgsl` the finished scene coloured as `world.grade` says, under the game's text
- `src/hud.rs`, `src/hud.wgsl` the game's text, rectangles and pictures; `src/font/` the font and its licence
- `src/garment.rs` clothes over a character, cut from its own mesh; `src/pieces.rs` the pieces of a picture that such a mesh shows
- `src/hair.rs` a character's hair, found by its colour, and the eyes in a face; `src/tail.rs` a tail of it that swings; `src/strands.rs`, `src/strands.wgsl` the hairs drawn over it
- `src/complexion.rs` where on their head a point of somebody is, for the shader to light a face as one: oil, pores, ears the sun comes through, no weave on a beard
- `src/soft.rs` skin and clothes that give where something presses on them
- `src/weather.rs` rain, snow, cloud, wet ground and wet clothes; `src/water.rs` water, its rings and spray
- `src/day.rs` sun, moon and sky by the hour; `src/ways.rs` path finding
- `src/sound.rs` sounds by name: written down for scripts, played by the window
- `src/sound/` what plays by itself: `steps.rs`, `around.rs` (beds, voices, music), `cues.rs`, `mix.rs` (volumes, weather)
- `src/assets.rs` glTF models and lighter copies
- `src/facade.rs` what buildings are put together from: walls with openings that go in, arches, mouldings, columns, shades, awnings, tiled roofs with eaves
- `src/shape.rs`, `src/shape/` models written as text (`docs/SHAPES.md`; examples in `examples/shapes`)
- `src/skin.rs` rigged characters, bent on the graphics card
- `src/blend.rs` clips and poses that cross-fade, poses taken apart and mixed, a clip of another file made a model's own
- `src/struggle.rs` somebody held who fights it, in bursts; `src/touch.rs` one body laid on another, a limb bent round one; `src/handover.rs` a body given from one way of posing it to another without a jump
- `src/lay.rs` a hand laid on a drawn skin, an arm bent and a head turned out of one, by the skins as they come out last; `src/skins.rs` how deep one drawn skin is in another, for scripts (`print anna.in.ben`)
- `src/crowd.rs` things of one mesh drawn at once, lighter the smaller they are on screen
- `src/fog.rs` fog of war: what each side sees now and has ever seen, and whose view is drawn
- `src/refine.rs` a finer mesh where a character has to bend closely, as at the lips
- `examples/planted` a small scene with twelve bugs to try `wayfire soak` on
- `examples/valley` the game, `examples/valley/walk.txt` and `sounds.txt` its scripts
- `examples/rts` two sides of soldiers seen from above, to time a crowd in; `rts.txt` and `bench.txt` its scripts
- `examples/reef` a reef seen from the side: a camera with no perspective, a light of the game's own, looks that take no light or are seen through, meshes that wave; `reef.txt` checks it and `cost.txt` times it
- `examples/first` the small game and test that `wayfire new` (`cli/src/new.rs`) starts a game with
- `bench/` memory measurement and the Godot comparison scene

## Commands

```sh
cargo run --release --example valley -- --run examples/valley/walk.txt  # scripted test
cargo test --release --workspace --all-targets -- --include-ignored  # includes the graphics, sound and server tests
cargo run --release --example valley                                    # play (opens a window)
```

## Rules

- Every visual or physics change gets a script check: `expect` for behaviour, `look` or `shot` for looks.
- No clips: scripts say `expect clips 0`, and runs end with `warnings=0`.
- Release builds only.
- Report measured numbers only, including the ones where this engine loses.

Skills: `playtest`, `build-a-game`, `make-a-model`, `fix-a-report`, `measure`, `first-game`, `hunt-bugs`,
`port-a-godot-game` (in `.claude/skills/`). `wayfire new` gives a game the first four; the plugin has those,
`first-game` and `port-a-godot-game`.
