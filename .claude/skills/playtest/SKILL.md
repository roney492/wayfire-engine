---
name: playtest
description: Run a Wayfire Engine game from a text script with no window and read what happened. Use to check any change to the game or engine, to reproduce or fix a bug, or to find out what is on screen.
---

# Playtest

Do not judge a change by eye in the window. Write a script, run it, read the text.

```sh
cargo run --release --example valley -- --run examples/valley/walk.txt
```

Without `--run` a window opens.

Exit code: 0 every `expect` held, 1 one did not, 2 the script or a `shot` could not be used.
**A `warn` line alone still exits 0**, so put `expect clips 0` in every script.

## Script words

One per line; `#` starts a comment. The parser is `src/script.rs`.

| Line | Does |
|---|---|
| `forward 60` | holds keys for 60 frames of 1/60 s |
| `forward+run+jump 30` | keys: `forward` `back` `left` `right` `run` `jump`, joined with `+`; `wait` holds none |
| `KeyE 1`, `forward+PadEast 30` | keys and buttons by name, as the game's `held` and `pressed` read them: `KeyA` `Digit1` `F5` `Space` `ShiftLeft` `ArrowUp` `Escape`, `MouseLeft` `MouseRight` `MouseMiddle`, `PadSouth` `PadStart` `PadDPadUp`. `KeyW` `Space` `PadSouth` and the rest of the engine's controls act as in the window |
| `turn 90` | turns right 90 degrees, and takes one frame |
| `print` | one `state` line |
| `look` | a `see` line for each thing, and one for each kind of scenery that shows |
| `stats` | one line: draw calls, instances, triangles (view and shadow) and ms per frame at 1280x720 |
| `shot before.png` | saves a 960x540 picture, or `shot before.png 1280x720`; the folder must exist |
| `listen` | a `hear` line for each sound played since the last `listen`, and a `loop` line for each loop audible now |
| `expect z > 149` | `==` `!=` `<` `<=` `>` `>=`; `==` may be left out: `expect grounded true` |

`expect` reads `x` `y` `z` (the player), `grounded`, `clips`, `frame`, `crate0.z` and the like for any
thing, `anna.grounded` and `anna.facing` (degrees: 0 is +Z, 90 is +X) for a walker, `door.there` (1, or 0
once removed), `heard.knock` (times a sound has played) and `loop.wind` (a loop's volume now), and, after a
`stats`, `triangles` and `draws`. A mistyped name is an error, not zero.

A key is down only for the frames of its line. Named on the next line too, it stays down and is not
`pressed` again; to press it twice, put `wait 1` between.

Walking is 1.8 m/s and running 4.8 m/s. At yaw 0, `forward` is +Z and `right` is -X. The player's `y` is
the middle of the body, about 0.9 m above the feet. Start with `wait 30` so things settle.

Write scripts with your file tool: PowerShell 5.1's `>` writes UTF-16, which the reader refuses.

## Reading the answer

```text
see frame=30 name=wall screen=383,163 size=194x81 share=1.6% distance=15.1
see frame=30 name=back_wall share=0% why=covered
state frame=490 x=-200.602 y=15.406 z=149.482 grounded=1.000 clips=0.000
fail frame=30 line=2 expect="z < 100" got=139.000
done frames=490 expects=6 failed=0 warnings=0 state=f82e9e443dec82f8
```

- `see`: `screen` is the left,top corner, `share` the part of the picture, `distance` from the camera to the
  thing's origin (no use for the ground). `why` is `covered`, `off_screen` or `behind_camera`.
- `warn frame=N clip a=X b=Y depth=D`: X and Y stayed more than 3 cm inside each other for 3 frames; each
  pair is told once. It covers the player and loose things. **Fixed against fixed is never checked**, and
  what has no shape is not solid.
- `state=`: a fingerprint of where every thing is. The same script on the same build gives the same one, so
  a change that should not alter behaviour must leave it alone.

## Looking at it

Add `shot a.png`, run, and open the picture with the Read tool. Pictures are for how it looks; `expect` is
for what it does. `look`, `shot` and `stats` need a graphics card. PNG files in the repo root are ignored by git.

## Fixing a bug

1. Write the shortest script that reaches it, with an `expect` that the bug breaks.
2. Run it and get exit code 1. If it passes, it does not reach the bug yet: add `print` and `look`.
3. Fix, run again: exit code 0 and `warnings=0`.
4. Run `examples/valley/walk.txt` as well, and keep the new script next to the game.
