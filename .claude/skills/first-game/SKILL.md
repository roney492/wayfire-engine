---
name: first-game
description: Get from nothing to a running Wayfire Engine game - install the `wayfire` program, make a game with `wayfire new`, connect its MCP server. Use when asked to make a new game with Wayfire Engine, or when `wayfire` or a game to work on is not there yet.
---

# Your first game

1. `cargo --version` needs Rust 1.96 or newer (<https://rustup.rs>). A window needs a graphics card with Vulkan
   or DirectX 12; scripts run without one. On Linux a build stops in `alsa-sys` or `libudev-sys` until the
   headers are there: `sudo apt install libasound2-dev libudev-dev` on Debian and Ubuntu, which the user has to
   run. Windows is where it is played; on Ubuntu 22.04 it builds and passes `cargo test`.
2. `wayfire` with no arguments prints its usage when it is installed. If it is not:
   `cargo install --locked --git https://github.com/roney492/wayfire-engine wayfire`
3. In a folder named for the game: `wayfire new --plugin .`. Anywhere else: `wayfire new --plugin <name>`, then
   work in `<name>`. A name is letters, digits, `-` and `_`, a letter first, and not `wayfire`. `--plugin` leaves
   out the MCP server and skills this plugin already brings; without the plugin, leave the flag out. A `wayfire`
   that does not know it is old: install again with `--force`.
4. `cargo run --release -- --run test.txt` in the game's folder. The first build fetches and compiles the engine
   and takes a few minutes: give it a long timeout or run it in the background. Exit code 0: the game runs.
5. The MCP server plays the game of the folder Claude Code was started in. If that is the game's folder, `play`
   works now. If it is not, or `wayfire` was installed only just now, ask the person to start `claude` in the
   game's folder and to approve the `wayfire` server if asked (`/mcp` shows it). Until then scripts, as in step
   4, need no server.
6. Make what was asked for, with the `build-a-game` and `playtest` skills. `cargo run --release` opens the
   window for the person to play.
