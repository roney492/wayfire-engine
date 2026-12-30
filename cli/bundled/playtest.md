---
name: playtest
description: Run a Wayfire Engine game from a text script with no window, or play it live over MCP, and read what happened. Use to check any change to the game or engine, to reproduce or fix a bug, or to find out what is on screen.
---

# Playtest

Do not judge a change by eye in the window. Write a script, run it, read the text.

```sh
cargo run --release -- --run test.txt                                    # a game in its own folder
cargo run --release --example valley -- --run examples/valley/walk.txt  # in the engine's folder
```

Without `--run` a window opens. A scripted or live run gets an empty save folder, never the player's.

What only the window runs (the splash while the world is made, then the loop with its sound and drawing) is
checked with no window by `--smoke 600` in place of `--run FILE`: 600 frames at 1280x720, then the close button's
step, and a `smoke frames=... splash_frames=... fps=...` line. Exit code as below. Nothing is pressed.

No window needs no screen awake. `look`, `shot`, `stats` and `--smoke` use the graphics card, or with none the
system's software adapter, and say so in a `note:` line; `WAYFIRE_SOFTWARE=1` forces that. Software is very slow:
the valley takes 2 s a frame at 640x360.

Exit code: 0 every `expect` held, 1 one did not or the game made a mistake, 2 the script or a `shot` could not
be used, as with `look`, `shot` or `stats` and no graphics adapter at all.
A mistake is something the engine names and goes round: an `error:` line on stderr and `errors=N` on the
`done` line, for a material or mesh id that does not exist or `set_vertices` with another number of vertices.
**A warning fails a run of a script file** unless the script has an `expect warnings` of its own, or the warning is listed in the file beside it ending `.warnings`. `expect warnings.KIND` judges that kind only, and the list the rest. A line there may end with a measure (`slide a=anna 0.74`, the worst `per_metre`, `degrees` or `depth` of the run), and more than 1.2 times it fails as well. `--run walk.txt --accept` only shrinks the list: it drops what is gone and lowers measures. `--accept-new` writes all the run warns of; read what it accepts. `wayfire test` runs `test.txt` and every `scripts/*.txt`.

`wayfire test [--jobs N] [--changed] [--pictures] [cargo build arguments]` builds once and runs the scripts
several at a time (6 on six cores or more, about 450 MB each), longest first, with `look` and `shot` skipped, so no
graphics card is used; `--run FILE --no-pictures` does the same to one script, with the same `state=`. It prints a
line for each script and why a failed one failed; all that was said is in the game folder's `target/wayfire-test/`,
also when cargo builds elsewhere (`CARGO_TARGET_DIR`, or a `target-dir` in its config). `--pictures` takes
the pictures too, one such script at a time: run it before merging, since skipped pictures are pictures nobody saw.
It ends with 0 if all passed, 1 if a script is broken (a failed `expect`, a crash, no end), 3 if there are only new
warnings, and 2 if nothing ran; each warning is printed once with the scripts that met it. `--changed` skips every
script that was not broken when it last ran and has nothing it covers changed since. A script says what it covers
among its first lines, `# covers: farm chop`, naming source files under `src` without `.rs`; a changed file that no
script covers, or a change to the engine, runs them all. Leave core files out of every `covers` line.

## A live world

With the `wayfire` MCP server (from the game's `.mcp.json` or the Wayfire plugin) the world stays loaded between
calls, so try things a few lines at a time instead of running a whole script again.

- `play`: script lines, the words below. A `shot` comes back as a picture; `640x360` is enough.
- `build`: after an edit. Compiles, plays the same lines in a fresh world and names the first line whose
  result differs: expected where you changed behaviour, a bug anywhere else. The old world stays while the
  code does not compile. `resume: false` starts afresh.
- `rewind`: to a frame, by playing the lines again up to it.
- `soak`: random play that looks for bugs: see the skill `hunt-bugs`, which is in the engine's `.claude/skills/` and not among those `wayfire new` writes.
- `open_report`: a bug a player saved with F8, played again: see the skill `fix-a-report`.
- `status`, `stop`.

The lines played are a script: `status` says where `played.txt` is. Copy it next to the game and add `expect`s
to keep it as a test. A panic ends the world and not the server: the next `play` starts a fresh one, and
`rewind` brings back a frame from before. A line the world refuses, such as a `put` of a name it does not
have, keeps what was done before it. Replay leaves out `shot` lines.

## Script words

One per line; `#` starts a comment. The parser is the engine's `src/script.rs`.

| Line | Does |
|---|---|
| `forward 60` | holds keys for 60 frames of 1/60 s |
| `forward+run+jump 30` | keys: `forward` `back` `left` `right` `run` `jump` `dive`, joined with `+`; `wait` holds none |
| `KeyE 1`, `forward+PadEast 30` | keys and buttons by name, as the game's `held` and `pressed` read them: `KeyA` `Digit1` `F5` `Space` `ShiftLeft` `ArrowUp` `Escape`, `MouseLeft` `MouseRight` `MouseMiddle`, `PadSouth` `PadStart` `PadDPadUp`. `KeyW` `Space` `PadSouth` and the rest of the engine's controls act as in the window, as the game has mapped them |
| `turn 90` | turns right 90 degrees, and takes one frame |
| `put player 1 0 4 90` | puts a walker's feet, or a thing, at x y z, turned so many degrees, or by a quaternion x y z w; a name with spaces goes in quotes; takes no frame. To get somewhere without walking there; follow it with `wait` |
| `put player by anna 90 0.8` | stands somebody so many degrees round from the way another faces, or from where the head is of one who lies, so many metres off and facing them |
| `touch 1 400 300`, `touch 1 off` | finger 1 on a touch screen there, or lifted; the first finger is also the mouse |
| `bench forward 600`, `bench around 600` | plays those frames live, a step and a picture each, and times them (`around` turns the camera once round); then `expect` reads `step_ms`, `step_p99_ms`, `frame_ms`, `p95_ms`, `p99_ms`, `worst_ms` and `fps` |
| `aim anna.Head`, `aim 1 1.5 4` | turns the game's camera to have a thing, a walker, a part of one or a point in the middle of the screen; takes no frame |
| `mouse 640 360` | puts the pointer there, on a screen 1280x720; takes no frame |
| `wheel -1` | turns the wheel a notch towards you (`wheel 1` away), and takes one frame |
| `drag 40 -12` | moves the mouse so far, in its own counts, which turns the camera as in the window; takes no frame |
| `tap KeyE` | the key goes down anew though it was down already; name it on the next line to hold it; takes no frame |
| `roll 0.5`, `mouse off` | the wheel, for the next line's first frame; the pointer leaves the window |
| `window 1920x1080` | the window's size, for `screen()` and what is laid out by it |
| `insets 80 0 0 0` | pixels a phone's cutout takes at the left, top, right and bottom, for `insets()` |
| `clock 1766000000` | the seconds since 1970 that the game's `clock()` tells, which start at 0 |
| `expect state 18a8c73ef96e185d` | the `state=` fingerprint is this |
| `stick left 0 -1` | holds the `left` or `right` stick there, right and up positive, until the next `stick`; takes no frame |
| `read` | a `text` line for each line of text on screen and an `image` line for each picture; needs no graphics card |
| `close` | what the window's close button does: the game gets one step with `closing()` true, then no more are played |
| `focus off`, `focus on` | the window loses the focus (the game's `focused()`), letting go of what is held, or gets it back; takes no frame |
| `expect text "New game"` | some line of text on screen holds these words; `expect no text "Paused"` that none does |
| `expect image "coin"` | the game's picture of this name is on screen; `expect no image "coin"` that it is not |
| `print` | one `state` line: `x` `y` `z` `grounded` `clips`, then what the game reports by `report` |
| `print anna.x` | one `value` line: anything `expect` can read, so nobody writes a failing `expect` to learn a number |
| `wait until z > 5 600` | plays with nothing held until the value compares so, 3600 frames at most or the number given; giving up fails as an `expect` does |
| `look` | a `see` line for each thing, and one for each kind of scenery that shows |
| `stats`, `stats 1920x1080` | one line: draw calls, instances, triangles (view and shadow) and ms per frame at 1280x720 or the size given, drawn as the window draws (`world.quality`), then `cpu_ms` and, if the card can time them, `shadow_ms`, `far_shadow_ms`, `scene_ms`, `corners_ms`, `smooth_ms`, `bounce_ms` and `grade_ms` |
| `memory`, `memory 1280x720` | one line of MB with a picture of 1920x1080 or that size drawn: `textures`, `meshes`, `targets`, `probes`, `other`, `card`, `held_meshes`, `sounds`, `program`, `resident`. `expect memory.program < 2000` then holds it to a budget |
| `print step.worst` | the milliseconds of work in the slowest step since that was last read; `expect step.worst < 30` fails and says which step. Other programs do not slow it |
| `shot before.png` | saves a 960x540 picture, or `shot before.png 1280x720`; `"my file.png"` in quotes; the folder must exist |
| `motion anna`, `motion anna joints.csv`, `motion anna to latch`, `motion anna to cow 0 0.5 -0.6` | from here on how `anna` moves is measured, off the skin as drawn: `anna.jolt` (metres: the most any joint went otherwise in a step than in the step before), `anna.rough` (the most of a mean of that over all joints and a second), `anna.slid` (metres that feet went over the ground they were on), `anna.sways` (how far the hips have been from one side to the other of where the body is: nothing in a statue). Of `anna.lefthand`, `anna.righthand` and `anna.head`: `.speed` (the fastest: a hand in metres a second about the hips, a head in degrees a second about the chest), `.accel` (the most the velocity changed in a second), `.bumps` (the most times one movement, rest to rest, sped up: a person's reach does once) and `.surge` (the least that a movement's fastest was over its mean: 1 is one speed all the way, a machine; a person's reach is about 1.5; 0 until a movement has ended). `anna.head.turn` is the furthest to a side, in degrees; with `to` a thing, or a spot of it given as x y z metres from its place and turned as it is (an udder, a handle), `anna.righthand.off` is how far the hand's skin is from that now, `.nearest` the least it has been and `.held` the share of the steps it was within 2 cm. With a file, where every joint was at every step, each finger's and each hand's velocity and palm too |
| `listen` | a `hear` line for each sound played since the last `listen`, a `loop` line for each loop and bed audible now and a `music` line for a piece that is on |
| `tell weather rain` | a name and a word for the game to read with `told` at its next step; takes no frame. What it takes is the game's own; a name it does not ask for is a mistake |
| `post p0 12 30`, `cable wire p0 p1`, `burn p0 1` | stands a post on the ground at x and z, hangs a cable between two posts (`cable wire p0 p1 0.1` with that much slack), sets a thing burning so hard; none takes a frame. Then `expect p0.down 1`, `p0.burnt` (0 to 1), `wire.sag` and `wire.low` in metres, `wire.held` (ends still on a post), `wire.in` (metres into anything that moves) and `wire.on.car` (links touching it) |
| `quality bounce=off scale=0.5` | settings of `world.quality`, as `WAYFIRE_QUALITY` takes them; takes no frame. One the game sets at each step goes back. `expect quality.scale 0.5` reads one, on and off being 1 and 0 |
| `hour 21.5` | sets the time of day; `expect hour > 21` reads it |
| `camera at anna 90 -20 3` | the camera by a walker or thing: yaw and pitch in degrees (negative looks down), then metres off. `camera X Y Z TX TY TZ` puts it at a point looking at another; `camera follow` gives it back. Takes no frame |
| `shot a.png raw` | the picture as the window draws it, 4x smoothed, in place of the bigger one scaled down |
| `expect z > 149` | `==` `!=` `<` `<=` `>` `>=`; `==` may be left out: `expect grounded true` |

`expect` reads `x` `y` `z` (the player), `grounded`, `clips`, `frame`, `crate0.z` and the like for any
thing, `anna.grounded` and `anna.facing` (degrees: 0 is +Z, 90 is +X) for a walker, `anna.passing` (how she gets by somebody now: 1 goes round, 2 gives way, 3 is held up, 0 nobody), `door.there` (1, or 0
once removed), `door.swung` (degrees from shut, signed as its range is), `door.locked`, `shower.drops` (in the air from a spray), `heard.knock` (times a sound has played) and `loop.wind` (the volume now of a loop, a bed or the music of that name), `splashes` (times water has been
broken), `anna.depth` or `player.depth` (metres of water over their feet), `rain`, `snow`, `overcast`, `wet`,
`snowed` (lying) and `flash` (the weather as drawn, 0 to 1), `player.soak`, `player.line`, `player.top` and `player.legs`
(how wet their clothes are and up to where, and the snow on them), `anna.hair` and `anna.trail` (metres
their hair has swung from where it lies, and how much of that is behind them), `free_mouse`,
`paused`, `focused`, `fullscreen` and `quit` (what the game has asked of the window and the world), `camera.yaw` and
`camera.pitch` (degrees), `warnings` (and `warnings.clip`, `warnings.through`, `warnings.stuck`, `warnings.doorway`, `warnings.posed`,
`warnings.upright`, `warnings.body`, `warnings.pop`, `warnings.float`, `warnings.waded`, `warnings.run_through`, `warnings.trapped`, `warnings.fell`, `warnings.slide`: a planted foot goes over half as far as its body; `warnings.snap`: a bone turns over 30 degrees in a frame, or its joint goes over 25 cm from where the bone above holds it; `warnings.wall`: something of one on their feet is over 3 cm in a wall; `warnings.sunk`: a sole of one on their feet is over 2 cm under the ground, floor or step as drawn), `climbing` (and `anna.climbing`: 1 while on hands and feet), `swimming` (and `anna.swimming`: 1 while out of their depth), `under` (1 with the mouth under water), `depth` (metres of water over the feet), `camera.depth`, `bubbles` (bursts let go), and, after a `stats`, `triangles` and `draws`. A mistyped
name is an error, not zero.

## Testing a menu

No picture is needed. Text is what the game drew in the last frame played, so put `wait 1` after `mouse` or
`stick`, which take none, and after a key if the game draws before it acts on it.

```text
Escape 1
expect free_mouse true
expect text "Paused"
mouse 640 316
wait 1
MouseLeft 1
expect no text "Paused"
```

Once the game calls `quit`, a `quit frame=N` line is printed and no more frames are played; the rest of the script
still reads and expects on the last one. Text under a later rectangle still counts as on screen.

A key is down only for the frames of its line. Named on the next line too, it stays down and is not
`pressed` again; to press it twice, put `wait 1` between.

Walking is 1.8 m/s and running 4.8 m/s. At yaw 0, `forward` is +Z and `right` is -X. The player's `y` is
the middle of the body, about 0.9 m above the feet. Start with `wait 30` so things settle.

Write scripts with your file tool: PowerShell 5.1's `>` writes UTF-16, which the reader refuses.

## Reading the answer

```text
see frame=30 name=wall screen=383,163 size=194x81 share=1.6% distance=15.1
see frame=30 name=back_wall share=0% why=covered
text frame=40 at=605,297 size=32 "Quit"
state frame=490 x=-200.602 y=15.406 z=149.482 grounded=1.000 clips=0.000
fail frame=30 line=2 expect="z < 100" got=139.000
done frames=490 expects=6 failed=0 warnings=0 state=18a8c73ef96e185d
```

- `see`: `screen` is the left,top corner, `share` the part of the picture, `distance` from the camera to the
  thing's origin (no use for the ground). `why` is `covered`, `off_screen` or `behind_camera`.
- `warn frame=N clip a=X b=Y depth=D`: X and Y stayed more than 3 cm inside each other for 3 frames; each
  pair is told once. It covers the player and loose things. **Fixed against fixed is never checked**, and
  what has no shape is not solid.
- `warn frame=N kind=through a=anna b=bough at=x,y,z`: something drawn passes through a person's middle or
  head, solid or not. Leaves (`Look::Foliage`) and what the game says `bends` give way, so are not told; the
  game says `allow("through", name)` for what is meant, as a tool in a hand.
- `warn frame=N kind=body a=anna.LeftHand b=anna.LeftUpLeg depth=0.05 at=x,y,z`: a hand, forearm or head of a
  skinned character is more than 5.5 cm under the skin of its own body or another's, or 4 cm into a thing that is
  drawn (of a hand only the palm: fingers go round what they hold). A capsule is fitted to each bone as the model
  is loaded and posed as `Skin::bend` poses it, to say where to look; the posed skin itself then says whether.
  The game does nothing; hands and heads are known by the bones' names. It says `allow("hand", name)` for what a
  hand holds or lies on (what it allows `through` counts too), and `allow("head", name)` for what is worn.
  Looked at ten times a second, so a touch shorter than that may go by. On a day with two dozen characters
  it took about a third of a scripted run's time; nothing when the game is played.
- `warn frame=N kind=pop a=crate how=jumped at=x,y,z`: within 15 m and in view, a thing moved more than 0.4 m in
  one frame (`jumped`), or `appeared` or `vanished` further than 1.2 m from everybody (nearer is taken up or put
  down). Nothing is said for a second after a `put`, a change of hour or a leap of the player's, nor of what comes
  and goes as scenery changes. Walls in the way are not looked at. `allow("pop", name)` for what is meant to.
- `warn frame=N kind=float a=rod at=x,y,z`: a thing the game has moved or placed has neither moved nor turned for
  2 s, or a skinned character has stayed put for 1 s, with nothing within 5 cm under it (ground, water, something
  solid or drawn), nothing over its top to hang from, and no hand or body at it. Loose things are not asked: they
  lie on something. `allow("float", name)` for what stays in the air.
- `warn frame=N kind=run_through a=anna b=car depth=0.12`: a limb of somebody, or of an animal, is that far inside the body
  of a car on the move. The engine puts them out of it, so this is a pose the game made since.
- `warn frame=N kind=waded a=anna b=bush at=x,y,z`: somebody's legs are in the middle of a bush: scenery drawn as
  `Look::Foliage`, 0.7 to 2.5 m high. `add_thicket` keeps people out; `allow("waded", name)` for what is meant.
- `warn frame=N kind=stuck a=anna at=x,y,z to=x,z near=bo,crate0 seconds=8`: a walker whose `Steer.to` says
  where they mean to be has got no nearer in 8 s and gone no more than 2 m, or no nearer at all in 45 s.
- `warn frame=N kind=doorway a=anna at=x,y,z seconds=4`: somebody other than the player has stood in a doorway for 4 s.
  The engine moves whoever stands there out of it, so it is one who is told to stay (`Steer::stays`) or for whom there
  is no room anywhere. `allow("doorway", name)` for a guard, whom the engine then leaves there.
- `warn frame=N kind=posed bones=4000 limit=3840`: more bones are posed (`Skin::bend`) than the card takes, and
  the characters past that are drawn at rest. Told once.
- `warn frame=N kind=trapped a=player at=x,y,z`: the player has tried all four ways for a second each and is
  still within 0.6 m of the spot. Not while held or climbing.
- `warn frame=N kind=fell a=crate0 at=x,y,z`: something that moves is a metre under the ground, or nowhere at
  all. `allow("fell", name)` for what the game keeps down there.
- `warn frame=N kind=upright a=anna at=x,y,z slope=NN`: a walker stands on its feet on ground steeper than 42 degrees
  for half a second. A walker with `set_limbs` is on all fours only if one of them reaches up the face to the ground;
  the game says `allow("upright", name)` for one that is meant to.
- `text`: `at` is the line's left top corner on the 1280x720 screen, `size` its em.
- `state=`: a fingerprint of what a player would see and hear at the end, of every sound of `play`, and of what
  the game reports: where things are and how they are drawn, the game's camera, the hour, facing, text and
  rectangles, lamps, loops. The same script on the same build gives the same one, so a change that should not
  alter behaviour must leave it alone. It does not hold colours, pictures or meshes the game never changes
  (use `shot` for those), and a `camera` line of a script does not change it. A state written down before the
  engine itself was updated may differ with nothing wrong in the game: compare runs of one engine.

## Looking at it

Add `shot a.png`, run, and open the picture with the Read tool. Pictures are for how it looks; `expect` is
for what it does. `look`, `shot` and `stats` load the graphics card. PNG files in the repo root are ignored by git.

## Fixing a bug

1. Write the shortest script that reaches it, with an `expect` that the bug breaks.
2. Run it and get exit code 1. If it passes, it does not reach the bug yet: add `print` and `look`.
3. Fix, run again: exit code 0 and `warnings=0`.
4. Run the game's other scripts as well (`test.txt`; in the engine, `examples/valley/walk.txt`), and keep the new
   script next to the game.
