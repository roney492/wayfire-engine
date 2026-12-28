---
name: fix-a-report
description: Fix a bug a player reported with F8, or a crash, in a Wayfire Engine game, from its folder in reports/. Use when asked to fix "the bug I just reported", a report by number, or when a game left a report behind.
---

# Fix a report

F8 in a game's window writes `reports/001`, `002` and so on, in the folder the game was started from. A crash
while playing does the same. Each holds:

| File | Holds |
|---|---|
| `replay.txt` | every input since the game started, as script lines, with an `expect state` every 600 frames |
| `scene.txt` | `put` lines for everyone and everything that moves, the hour and the camera |
| `picture.png` | what the window showed; not after a crash |
| `says.txt` | the player, the text on screen, what is near, frame rate, window, graphics card, build |
| `data/` | what the game had saved when it started |

They stay on this machine: git ignores them, as they hold a player's saves. Do not copy them into the repo.

1. `open_report` (newest, or `name`). Look at the picture and read what it says: it leaves the world at the
   moment of the report. `warn` lines on the way may name the bug already.
2. If it is not plain what is wrong, `open_report` with `before: 5` and `play` on from there a few frames at a
   time with `look`, `print` and `shot`.
3. If the replay parts from the recording, the build or the machine is another one. `how: "scene"` puts
   everything where it was; what the game keeps for itself (a menu, health, who is angry) is not in it. For a
   game that starts in a menu, `play` the lines that get past it, then the lines of `scene.txt`.
4. Write the shortest script that shows the bug, with an `expect` that fails. Start from the last lines of
   `replay.txt` and `put`, not from all of it.
5. Fix the code, `build`, and see the same moment again: a changed result is expected from the fix on.
6. Run the short script and the game's other scripts. Keep the short script.

With no MCP server: `cargo run --release -- --data reports/001/data --run reports/001/replay.txt`.
