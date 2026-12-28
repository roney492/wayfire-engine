---
name: measure
description: Measure Wayfire Engine's memory and frame cost. Use after a change that could cost memory or speed, and before writing any performance number.
---

# Measure

Measure release builds, and report only what you measured, with the machine and the scene.

Build first (`cargo build --release --example valley`). From the repo root, on Windows:

```sh
powershell -File bench/measure.ps1 -Exe target/release/examples/valley.exe -Dir . -Arguments "--run examples/valley/walk.txt"
```

It prints `peak RAM ... MB, peak commit ... MB, ran ... s` and the run's `done` line. It stops the program
after 90 s, and writes `bench/out.txt` and `bench/err.txt`, so run one measurement at a time.

## Memory

Count **commit**, not RAM. Compare like with like:

- **Physics only:** a script with no `look`, `shot` or `stats`. Those load the graphics card, and memory is then
  several times higher. `look` in one script with `shot` or `stats` loads it twice: on the valley 990 MB peak
  against 590 MB for `look` alone. A run of under a second can read far too low, because the script only samples every
  40 ms: use thousands of frames (`wait 60001`) and run it three times.
- **By kind:** the script word `memory` says what is held with a picture drawn, on the card and in the program, and
  `expect memory.textures < 300` keeps it so. Pictures are packed for the card the first time they are drawn and
  kept in `LOCALAPPDATA/wayfire-engine` (`WAYFIRE_CACHE` names another folder, or none if it is empty), so time a
  first start and a second one apart.
- **Game in a window:** this opens a window on screen. `WAYFIRE_FRAMES` closes it after that many frames.

```powershell
$env:WAYFIRE_FRAMES = 600
powershell -File bench/measure.ps1 -Exe target/release/examples/valley.exe -Dir .
Remove-Item Env:WAYFIRE_FRAMES
```

## Frame cost

- **While the world moves:** `cargo run --release --example valley -- --bench`, or `wayfire bench` in a game's
  folder. One table: step ms, frame ms, 95th and 99th percentile, worst and fps, at three sizes and with MSAA,
  shadows, render scale and graphics changed one at a time. A `bench.txt` says what is timed
  (`bench forward 600`) and may `expect frame_ms < 16.7`; it is never part of `wayfire test`. Give the card the
  table names with any figure. Close what else is drawing, and run it twice before trusting a small difference.
- **A slow frame:** `worst_ms` is by the clock on the wall, which a build beside it slows threefold. For a check that
  must hold on any day use `own_worst_ms` after `bench`, or `step.worst` after ordinary play: the time this thread
  ran, by the system's count of it, and the card's own marks round each pass.
- **Drawing:** put `stats` in a script where the view matters. It draws 30 frames with no window, as the window
  draws them (`world.quality`), and prints `ms`, `triangles` and `shadow_triangles`. `stats 1600x900` times
  another size: the window is 1280x720 times the screen's scaling, so 1600x900 at 125%.
  `expect triangles < 3000000` keeps a scene within budget. Where the card can time them, the parts follow:
  `cpu_ms` (this side's work), `shadow_ms`, `far_shadow_ms`, `scene_ms`, `corners_ms`, `smooth_ms`,
  `bounce_ms` (the rays of the light that comes off things), `grade_ms` (0 without a grade). A window waits
  for the screen, so on a 60 Hz one a frame a little over 16.7 ms can show as 30 a second: go by `stats`.
- **The window's loop with no window:** `--smoke 600` prints `fps` with no screen to wait for, so it is not held
  at the screen's rate.
- **Physics:** time a script of `wait 1` and one of `wait 60001`; the difference in `ran`, divided by 60,000,
  is the time per frame. Run each three times. Resting things sleep, so standing still is the cheapest case:
  to cost movement, script movement.
- **Window:** the `fps` in `window frames=... fps=...` is capped by vsync. It shows whether the game keeps up
  with the screen, not what a frame costs. With the screen asleep it reports a few frames a second whatever the
  game costs: use `stats` or `--smoke` then.
