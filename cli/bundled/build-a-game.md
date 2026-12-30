---
name: build-a-game
description: Make or change a game on Wayfire Engine with the World API (terrain, boxes, props, the player, glTF models, scenery, grass, animation). Use when adding anything to a world or starting a new game.
---

# Build a game

A new game of its own: `wayfire new <folder>` writes one that runs, with its test; its code is `src/main.rs`.
(In the engine's folder: `cargo run --release -p wayfire -- new ../<name>`.) Inside the engine a game is an
example, `examples/<name>.rs` or `examples/<name>/main.rs`, with no `Cargo.toml` edit. Start from
`examples/first/main.rs` (small) or `examples/valley/main.rs` (large). Signatures are in `src/world.rs`,
`src/assets.rs` and `src/lib.rs`.

Such paths are the engine's. From a game's folder with no clone of it, cargo has a copy: they are beside the
`manifest_path` that `cargo metadata --format-version 1` gives for the package `wayfire-engine`. Read signatures
there, never guess them.

What a game names is at the root of the crate: `use wayfire_engine::{World, Terrain, run, ColliderBuilder, Pose,
SharedShape, Steer, Lamp, Mesh, load_model, load_parts};`, and vectors are `wayfire_engine::math::{Vec2, Vec3, Mat4,
Quat}`. A `report` under a name the engine has a value of (`frame`, `clips`, `broken`, any name `print` already
knows) is not read: scripts get the engine's value, so give the game's values names of their own.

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

A game to be played rather than tried: `run_with(Front { title, icon, name, note, ..Front::default() }, build)` shows its splash,
moving, while `build` makes the world, and `#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]` keeps
a console window from opening with it (`use_terminal()` first if it prints before `run`). Never open a window
to look at the splash: save `front.splash_picture(1280, 720)` and read the picture.

## Things

| Call on `World` | Adds |
|---|---|
| `set_terrain(Terrain::from_fn(cells, cell, height))` | square ground round the origin, `cells * cell` metres a side; its edge is a wall to walkers |
| `add_water(level, half)` | water with waves, not solid; call it after `set_terrain` so that it fits the shores |
| `add_box(name, centre, half, color, loose)` | a box; `loose` means it can be pushed |
| `add_ball(name, centre, radius, color)` | a loose ball |
| `add_prop(name, mesh, centre, collider)` | a loose thing; `collider` is a `ColliderBuilder` |
| `add_static(name, mesh, transform, shape)` | a fixed thing; `shape` is `Option<(SharedShape, Pose)>`, `None` is not solid |
| `add_solid(name, shape, pose)` | something solid and unseen, such as a tree trunk |
| `add_hinged(name, mesh, hung, shape, kg, range)` | a door or lid on an upright hinge (below) |
| `hour`, `day_seconds` | time of day: sun, moon, sky and lamps follow it |
| `ways(low, high, cell, radius, floor)` | a grid to find the way on: `route`, `route_round`, `block`, `clear` |
| `Skin::bend`, `hold_walker`, `release_walker` | many posed characters sharing a mesh; held poses are solid along the limbs |
| `pin`, `set_solid`, `place_thing`, `room_at`, `report` | see `src/world.rs` for each |
| `add_player(feet, yaw)` | a 1.8 m person with a camera behind; yaw 0 looks along +Z |
| `add_walker(name, feet, yaw)` | another such person, steered by the game |

## Water

Walkers in water are slowed and ring and splash it by themselves, and a loose thing falling in splashes.
`splashes()` gives this step's (`at`, `strength` 0.2 to 2) for sounds, as `hits()` does for knocks;
`water_level()` and `water_depth(point)` say where it is, and `splash(at, strength)` and `ripple(at, strength)`
stir it. It does not float things.

Walkers swim by themselves: from 1.35 m of water they float with the soles 1.35 m under, go at 1.15 m/s and 2.2 with
`run`, and stand again in 1.15 m. At a steep bank, a rock or a jetty up to 1.2 m over the water they climb out if there
is room. `swimming("anna")` is `Some(Swim { going, fast, out, under, low, rise })` meanwhile: pose them by it, with `feet` where the
soles of one floating upright are and `grounded` false. The capsule lies along the way they face.

Ground of 40° to 79° is climbed on hands and feet, 0.4 m/s and less the steeper. `climb("anna")` is `Some(Climb { at, out,
limbs })` meanwhile: put palms and soles on `limbs` (left hand, right hand, left foot, right foot) and the hips over `at`; what holds
stays where it is, and the body goes only while one of them is `moving`. `ways()` gives up the face and to the right.

They dive with `controls.dive` (`Steer::dive`) held, rise with jump and drift up at 0.15 m/s left alone; the camera goes
under with the player. `under` says the mouth is under water: there is no limit to how long, so air is the game's to
count. A diver lies up to 0.6 m (`low`) lower over `feet` than on the surface, and `rise` is metres a second upwards.
Under water the picture is blue-green and closes in at about 12 m, light plays on the bed, motes drift, and sounds are
quiet and dull; all of that is by itself. `bubbles(at, count, spread)` is not: call it for breath and plunges.
`Look::Weed` sways slowly by `uv.y` (0 root, 1 tip); `Look::Fish` wags by `uv.y` (0 nose, 1 tail) and swims along +Z.
`move_batch(name, transforms)` moves a school every step.
## Picking up and throwing

The game says what may be picked up and what people make of being hit; the engine finds what is within
reach, carries it, keeps it out of walls, sets it down upright and throws it with an arc.

```rust
world.can_pick_up("crate");                       // loose, at most 60 kg and 1.6 m across
world.on_step(|w| {
    if w.pressed("KeyF") {
        if w.holding("player").is_some() {
            w.put_down("player");                 // on the table or shelf looked down at; false if no room
        } else if let Some(name) = w.within_reach("player").map(String::from) {
            w.pick_up("player", &name);
        }
    }
    if w.pressed("MouseLeft") {
        w.throw_held("player");                   // the way the camera looks
    }
    for hit in w.hits().to_vec().into_iter().filter(|h| h.by.is_some()) {
        // hit.into is who or what it struck; hit.mass * hit.speed is how hard
    }
});
```

- A character model puts its hands on `grips("player")`: two points and the way out of the thing there, left
  hand first. A low point means they are still bending to lift it.
- Save a held thing at `put_place("player")`, not at `thing_pose`, which is in mid air.
- `move_thing`, `pin` (refused), `hold_walker`, swimming and climbing all end a hold.
- Scripts: `expect player.holding 1`, `expect crate.tilt < 5` (degrees from upright), `expect anna.struck 1`.

## Drawers, hand tools, ladders

```rust
let parts = load_parts(&mut world, path)?;                 // nodes named ..._drawer, ..._door
let made = world.add_furniture("cabinet", &parts, pose);   // ["cabinet_door1", "cabinet_drawer1", ..]
world.one_handed("hammer", -Vec3::X * 0.11, Vec3::X * 0.16, Vec3::Z); // hand, head, striking face
world.add_ladder("ladder", pose, 3.4);                     // foot at pose, length up its +Y
world.on_step(|w| {
    if w.pressed("KeyE") {
        if let Some(store) = w.container_ahead("player").map(String::from) {
            let open = w.opened(&store).unwrap_or(0.0) > 0.5;
            if !open { w.set_open(&store, true); }
            else if w.holding("player").is_some() { let _ = w.put_in("player", &store); }
            else if w.take_out("player", &store).is_none() { w.set_open(&store, false); }
        }
    }
    if w.pressed("MouseLeft") && !w.strike("player") {     // a tool is swung, anything else thrown
        w.throw_held("player");
    }
});
```

- Picking up, carrying and `put_down` are the same for tools and ladders. A ladder put down before a wall
  leans on it; walking into its foot climbs it, walking out over its top comes down it, jump lets go.
- `hand_grip("player")` and `rungs("player")` say where a character model's hands and feet belong.
- Save `containers_state()` and set it again after the loose things are where they were.
- Sleep or a long wait: `world.skip_to(7.0)` darkens the screen, turns the clock while it is dark and lifts;
  `skipping()` says when it is over.

## Clothes over a character

`world.mesh(skin.mesh).garment(&[&|vertex, bone| ...])` cuts a mesh from a character's own: say where each vertex
is in the garment (moved out along its normal, coloured), or `None`. Add it with `add_static`, and each step `skin.bend(world,
"anna_coat", &moves)` and `place_thing` it as the body is. A scale of zero takes it off.
To draw somebody as something else for a while (out of their coat), `set_hidden` their own thing rather than
scaling it to nothing: its pose is kept, so the checks on their hands and rays at them still find them.

## Hair and clothes

Nothing to call. As a model that walks upright is loaded, the engine finds its hair, the hem of its jacket, jersey or skirt and
the ends of its sleeves, by the colours of its picture and by its bones (`head`, `hips`, `upleg` or `thigh`, `forearm` or
`lowerarm`, `hand`), and swings them on everyone drawn with that mesh, and on garments cut from it: they bob with each
step, trail on a run, swing on a turn or a stop, blow in `world.weather.wind` out of doors, and hang when wet.
`world.loose` says how much: 1 as it comes, 0 not at all. A model in a hat has the hat taken for hair; a top and trousers
of one colour have no hem. Scripts: `expect anna.hair < 0.01`, `expect anna.trail > 0.01`, `expect anna.cloth > 0.01`, and
`expect loose_ms < 0.5` for what all of it costs in a step.

They also give where they are pressed, and the flesh under them: a hand on a back, an arm round a waist, two chests, or
a seat, a bed or a wall makes a dent in the skin as it is drawn, up to 3.5 cm deep with a soft edge, which comes back when
it is let go. Hands, forearms, heads and feet stay as they are. It shows on everyone with bones within 8 m of the camera, and
only for what is in the skin: laid just on it, there is nothing to press. `world.give` says how much: 1 as it comes, 0 not at
all. Scripts: `expect anna.pressed > 0.005`, how deep in metres the deepest dent in her is; `expect ben.through.anna < 0.01`,
what is left of `ben.in.anna` with the dents, as it is drawn, so also what is in deeper than they go (`ben.Hand.through.anna`
for a part); and `expect soft_ms < 0.5`.

## Weather

`world.weather = Weather { overcast, gloom, haze, rain, snow, wind, wet, snowed, flash, flash_from }`, set again
whenever it changes: the engine draws it and decides nothing, so what follows what, how fast, and the sounds are the game's.
Rain and snow fall round the camera on whatever is topmost and fixed there: not under a roof, nor on the ground below one.
Leaves let them through, and none is seen under water. It costs nothing while it is all 0. `wet` darkens ground and what faces up, with puddles
where it is level; `snowed` is how much snow lies; let both change slowly. `flash` is lightning, from
`flash_from`. `set_worn(name, Worn { line, soak, top, legs })` shows a `Skin` character wet up to a height or all
over, and snowy on top and on the legs. Whether somebody is under a roof is the game's to say.
Grass bends in `weather.wind` by itself, in gusts that travel with it, and stands still where that is zero. Trees and bushes
do when their batch is told to: `world.sways("leaves", Sways::TREE)`, and the trunks under them, in a batch of the same
origins, `Sways::TREE.wood()`. Do not name what stands indoors or is solid. It is only drawn, and costs the program nothing.

For tests, let the game take its weather from a script: `world.told("weather")` gives what `tell weather rain` said, once.

## Playing it

Game logic goes in `on_step(|world| ...)`.

F8 in the window saves a bug report that replays (skill `fix-a-report`), so a game does not get to read that key:
`world.bug_key` names another, or none if empty. For a replay to be exact, saves go in `data_dir(name)`, the time
comes from `world.clock()`, and nothing in a step reads the system's clock or unseeded chance.

```rust
world.add_walker("anna", Vec3::new(2.0, 0.0, 4.0), 0.0);
world.on_step(|world| {
    if world.pressed("KeyE") || world.pressed("PadEast") {
        world.remove_thing("door");
    }
    // walk to the player, stop short and look at them
    let (Some(anna), Some(player)) = (world.walker_motion("anna"), world.player_motion()) else { return };
    let to = player.feet - anna.feet;
    let go = if to.length() > 1.5 { to } else { Vec3::ZERO };
    world.steer("anna", Steer { go, face: Some(to.x.atan2(to.z)), ..Default::default() });
});
```

- `held(key)`, `pressed(key)`: names in the `playtest` skill. The engine's controls (WASD, Shift, Space, `PadSouth`,
  `PadRightTrigger2`, `PadLeftThumb`) act too, until remapped or turned off (below). `keeps_escape = true` gives
  the game `Escape`.
- `steer(name, Steer { go, run, face, jump, dive })` holds until the next call. A `go` of length 1 or more is full
  pace; `steer` alone does no path finding: walkers go straight and slide round what they meet (`world.ways` finds routes). `jump` is taken once, and
  only from the ground. Steering `"player"` adds to the controls.
- Say where a walker is going, `Steer { go, to: Some(goal), .. }`, and they get by people by themselves: round whoever
  is in the way from a few steps off, and one at a time through a doorway. Go on steering them for their goal meanwhile,
  and plan a path of theirs again while they go `Round` somebody: they are off it, and its next corner may be behind a wall.
  Whoever stands about makes room for one who cannot get by and moves out of a doorway, unless `stays: true`, which one
  who fights, works at something or is in somebody's arms wants. `passing(name)` says whom, and whether they go `Round`
  them, `GivesWay` or are `Blocked`: have them nod, say "after you" or ask to be let by. `doorway_at(feet)` tells
  whether a place to stand is in a doorway. A walker that is `set_light` does none of it.
- `move_thing(name, pose)` and `remove_thing(name)` act on the first thing of that name, walkers included,
  and say whether there was one. A walker's feet go to `pose` and it faces the way `pose` is turned.
  `thing_pose(name)` reads it back. The ground stays. A fixed thing that has
  moved casts no shadow beyond 45 m.
- `set_speeds(name, walk, run, jump)`: metres a second.
- `camera.yaw`, `.pitch` (kept within -1.2 to 0.6), `.distance`, `.height`; `camera.fixed = Some((eye,
  target))` takes it over. `forward` still means `camera.yaw`, so set that to match.

## Doors, lamps and glass

- `add_hinged`: the hinge is at `hung`, turned as it is when shut; mesh and `shape` (a `ColliderBuilder`) are
  given from the hinge. `range` is radians from shut, `[-1.75, 0.0]` opening one way only. Walking into it
  pushes it, and it pushes loose things and stops against a walker or a wall behind them. It passes through
  fixed things and other doors, so keep its swing clear. `swing(name, speed)` sets it going; it slows by
  itself and, arriving slowly at an end, stays. `swung(name)` is `(radians from shut, radians a second)`,
  `"name.swung"` in a script is degrees. `move_thing` puts it back where a save had it.
- Which way: `range`, `speed` and `swung` are signed turns about +Y. With `hung` not turned, a leaf along +X from
  the hinge goes toward +Z by a negative one and toward -Z by a positive one, so `[-1.75, 0.0]` opens to +Z and
  reads from 0 down to -100 degrees.

```rust
use wayfire_engine::math::Vec3;
use wayfire_engine::{ColliderBuilder, Mesh, Pose};

// a leaf 1.2 m wide and 2.1 high, along +X from its hinge. A cuboid is made about its middle, so
// the mesh and the solid are both moved out from the hinge
let half = Vec3::new(0.6, 1.05, 0.035);
let out = Vec3::new(0.6, 1.05, 0.0);
let mut leaf = Mesh::cuboid(half, [0.3, 0.16, 0.06]);
for v in &mut leaf.vertices {
    v.pos = (Vec3::from(v.pos) + out).to_array();
}
let mesh = world.add_mesh(leaf);
let shape = ColliderBuilder::cuboid(half.x, half.y, half.z).translation(out);
let ground = world.height_at(-0.6, 4.0).unwrap_or(0.0);
let hung = Pose::from_translation(Vec3::new(-0.6, ground + 0.02, 4.0));
world.add_hinged("door", mesh, hung, shape, 18.0, [-1.75, 0.0]);
world.on_step(|w| {
    if w.pressed("KeyO") {
        w.swing("door", -3.4); // open, toward +Z
    }
});
```

- A leaf written as a `.shape` is moved out in the file, `box 1.2 2.1 0.07 at 0.6 0 0` (a box already stands on
  y = 0), and its mesh is `load_model(&mut world, path)?[0]`.
- `lock(name, true)` on a shut door: it is neither pushed nor swung until `lock(name, false)`.
- A shower, a tap or steam: `add_spray(name, mesh, look, Spray { .. })`, then `set_spray(name, on)`.
- `first_hit(from, toward, reach)` says what is in front of someone, for an action list.
- `world.lamps.push(Lamp { at, color, reach, room, sky })`: `color` is linear light a metre off, `room` the box
  (low, high) outside which the lamp lights nothing, and `sky` the share of the sky's light left in that box.
  Lamps cast no shadow; give each room its own.
- `add_batch(.. look: Look::Glass ..)`: see-through, both sides drawn, casts no shadow. Not solid: add that.
- Smoke, dust, steam: a `Look::Smoke` batch of `Mesh::sheet(color)`, each instance a `Batch::puff(at, radius, thick, own)`;
  `move_batch` them each step.
- The camera comes in front of walls and doors behind the player, and looks down from above when there is no
  room behind.

## Things that break

- Walking into a thing, or a blow or throw, does not break it. The game does: in `on_step`, on what it watches
  (`hits()`, `car_hits()`), `remove_thing(name)` and add what is left of it (`add_static`, `add_box`, `add_prop`).
  Both work while the game runs, and a script's `name.there` is then 0 unless the name is used again.
- `breaks(solid, round, speed, kilos)` is for cars alone: one coming faster than `speed` goes through what
  `add_solid` gave, which is switched off and told in `car_crashes()` (`broke`), for the game to show falling.
  Posts come down by themselves (`add_post`).
- Shots (`shot_lands`) leave damage that lasts: marks, holes in what is `set_tearable`, cracks and holes in glass,
  and crockery taken out of the world (`set_matter` says what is what). `damage_near(at, within)` finds the nearest
  mark, hole or crack, to go and patch it; `mend(at, within)` patches them (broken crockery stays broken until
  `clear_damage`); `damage_text` and `restore_damage` save and load it all.
- The dents that `strike` leaves are only drawn and counted (`expect dents 1`): `damage_near`, `mend` and
  `damage_text` do not know them.

## Text, menus and controls

Draw in `on_step`, every step: what is not drawn again is gone.

- `draw_rect(at, size, [r, g, b, a])`, `draw_round_rect(at, size, radius, color)`,
  `draw_border(at, size, radius, width, color)`, `draw_text(text, at, size, color)`: over the picture, later on
  top. `at` is the left top corner on a screen 720 units high and `screen().x` wide (1280 in a script and in a
  16:9 window). Anchor to the right or middle from `screen()`, and centre text with `text_size(text, size)`.
  `\n` starts a new line; nothing wraps on its own. Menus: `button`, `toggle` and `slider` (0 to 1), called each step, worked by mouse or pad.
- The font is Fira Sans Medium, with arrows and a drawn `♥` but no `▶` or `≡`; what it lacks shows as a box, so look at a `shot`.
- Pictures: `add_image("coin", path)` or `add_image_pixels("dot", w, h, rgba)` once, then
  `draw_image("coin", at, size, [1.0; 4])` each step; `image_size` keeps its shape. A script checks with
  `expect image "coin"`.
- `controls.on = false` for a menu: the player and camera take nothing, the game still reads everything.
  `controls.forward`, `back`, `left`, `right`, `run`, `jump`, `dive` are lists of key and button names: assign to remap,
  empty to turn one off. The mouse and the sticks are only turned off by `on`.
- `left_stick()`, `right_stick()` (right and up positive), `mouse()` (screen units, `None` until over the
  window), `wheel()` (notches this step, away positive), clicks as `pressed("MouseLeft")`.
- `free_mouse = true` shows the pointer, lets it leave and stops it turning the camera; `false` grabs it again.
- `controls.look_speed` and `controls.invert_stick_y` are a settings screen's; `fullscreen = true` fills the screen.
- `quit()` closes the window. When the player closes it, `closing()` is true for one last step: save then.
- `focused()` is false while the window has not the focus: pause then. Minimised, the world stands still and is
  silent, after one step that sees it. Scripts: `focus off`, `focus on`.
- `paused = true` stops the world behind a menu: walkers, physics and clips stand still, `hits()` is empty, keys
  are read and `on_step` runs. **Your own `on_step` code must check `paused`** where it animates or makes sounds.
  Let the world run a second before pausing it, so that what was put just above the ground has landed.
- Saving is the game's: write a file. `thing_pose(name)` says where a thing or walker is, `move_thing` puts it
  back, and a thing that is gone has no pose. Under `--run`, use a folder of the run's own, not the player's.

## Sound

- `add_sound(name, files)` (WAV, Ogg Vorbis or MP3), `play(name, at, volume)`, `set_loop(name, at, volume)`; for what is heard over
  and over `play_varied`, which never takes the same file twice running and varies pitch and loudness.
- `world.audio` holds what the engine plays by itself; the part on sound in the engine's docs/GUIDE.md has the lines to start from, and
  `examples/valley/sounds.rs` a whole game's. `footsteps`: a closure from a point to `Underfoot::outdoors(sound)` or
  `indoors(sound)`, and the sounds for snow, wet, wading, strokes and landings. `beds` (`When::Wind` gusts, `Day`, `Night`, `Rain`,
  `Always`), `voices` (birds: `When::Day` has a dawn chorus; owls: `Night`) from `places`, and `music`.
- Say the weather in `audio.outside` whenever it changes, and `indoors` as 1 when the player is in a house.
- A walker you pose needs `place_feet(name, [left, right])` in every step, or `stride(name, phase)`; otherwise its
  steps go by distance and will not fit the feet.
- An animation with a sound in it: keep a `Cues` beside it and call `reach` with its time in every step.
- `audio.volumes` is for a menu's sliders. Save it with the settings.
- `play` and `set_loop` are in `state=`, the rest is not. Check with `listen`, `expect heard.NAME`, `expect loop.NAME`. Nobody
  hears a script: say so when a sound has only been checked by its numbers.

## Meshes and models

- `Mesh::cuboid(half, color)`, `Mesh::capsule(half, radius, color)` or `Mesh::new(vertices, indices, material)`,
  then `world.add_mesh(mesh)`.
- Pictures: `mesh.material = Some(world.add_material_file(path))`; `set_normal_map(material, path)` adds relief.
  Any over 1024 pixels on a side is shrunk to that.
- How it shines: `set_surface(material, Surface { rough: 0.3, metal: 0.0, glow: [0.0; 3] })`, or for a mesh with
  no picture `mesh.material = Some(world.add_surface(Surface { metal: 1.0, rough: 0.25, ..Default::default() }))`.
  Without one a material is matte. A model's own roughness, metalness and glow come with it. Set it before the
  first frame is drawn. A glow lights nothing: add a `Lamp` for that.
- No model at hand: write one as text, a `.shape` file (the skill `make-a-model`). `load_parts` and `load_model` take it.
- `load_model(&mut world, path)` reads glTF and returns one mesh id for each part. It puts nothing in the
  scene: add each with `add_static`, `add_prop` or `add_batch`. A part's base colour and vertex colours are
  in its vertices' `color` (overwrite that to tint it); buffers and pictures may be files or `data:` URIs.
  A part with no index list is left out.
- A prop's mesh must be centred on its origin: see `prop_model` in the valley.
- `simplified(mesh, ratio)` gives a lighter mesh for far away.

## Scenery, grass, animation

- `add_batch(Batch { name, levels, instances, look: Look::Plain, shadows })`: many fixed copies drawn
  together. `levels` is `Vec<(mesh, metres)>`, nearest first; beyond the last distance nothing is drawn.
  A batch is not solid: give it `add_solid` where the player must be stopped.
- Scenery that changes: `add_batch` gives the batch's number and `add_solid` a `Solid`.
  `set_instance(batch, index, transform)` moves one copy at every level of detail and `Mat4::ZERO` takes it
  out (`sway_instance` for each step of one on the move); `enable_solid(solid, false)` lets people through
  where it was. `add_instance` adds a copy. `set_mesh(id, mesh)` and `set_level(batch, level, mesh)` make a
  mesh anew, with any number of vertices.
- To stand a loose thing in its place: `add_loose(name, pose, shape, damping)` is solid and moves but is not
  drawn; keep a copy of a batch where `thing_pose(name)` says it is. `tether(name, at, axis)` lets it only tip
  about a line, as a tree on its stump, until `untether`. When it has stopped and is not
  `on_loose(name)`, `settle(name)` makes it scenery.
- `world.grass = Some(Grass::new(mesh, cell, radius, |world, x, z| tufts))`: transforms for patch `x, z`,
  the same answer every time. Kept round the player, from the first frame stepped. The mesh's `uv.y` is 0
  at the root and 1 at the tip. To cut some: keep what was done, have the closure apply it, and call
  `regrow(patch)`; `tufts(patch)` says where they stand.
- `on_step(|world| ...)` runs after every frame. `player_motion()` gives `facing`, `speed`, `grounded`, `feet`.
  Move a mesh with `set_vertices` (same number of vertices). Replace the player's capsule with
  `set_player_model(mesh)` and `place_player_model(transform)`.
- A rigged glTF character: `Skin::load(&mut world, path)`, then `skin.pose(&mut world, moves)` each frame.
  `examples/valley/hiker.rs` shows the whole of it. Each walker needs a `Skin` of its own:
  `set_walker_model(name, skin.mesh)` and `place_walker_model(name, transform)`.
- Clips and poses do not follow one another: they fade. Keep one `Fade` for each body, say in each step what is to be
  seen, `fade.play(&skin, Play::of(clip), 0.3)`, and end with `fade.bend(&skin, world, name)`. Never mix the matrices of
  `skin.moves`: limbs shrink. For weights of your own mix `skin.stance(clip, t)` and `skin.show` it
  (`examples/valley/rogue.rs`). A body posed afresh in each step by code goes from one pose maker to the next with
  `Handover`. A script reads `anna.fading` (1 when it is there) and `anna.clip`.

## Rules

- Give each thing a script reads its own name. `grass` is taken.
- Start things just clear of what they rest on (`height_at` + half height + 0.02): starting inside is a clip.
- No clocks and no unseeded random numbers: the same script must give the same `state`.
- Then check it with the `playtest` skill: `look` for what shows, `expect clips 0`.
