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

A game runs from a text script with no window and answers in text: what is on screen and why something is
not, what goes into what, and whether expected values hold. So a coding agent can build and test a game
without watching it.

## Get it

To try the valley with nothing to install, get the Windows zip from the
[latest release](https://github.com/roney492/wayfire-engine/releases/latest), unzip it and run `valley.exe`.
If Windows SmartScreen stops it, choose "More info", then "Run anyway". The release, for Windows and Linux, also
has the `wayfire` tool, or `cargo install wayfire`. Making a game needs [Rust](https://rustup.rs) 1.96 or newer.

```sh
wayfire new my-game
cd my-game
cargo run --release -- --run test.txt   # its test, with no window
cargo run --release                     # play it
claude                                  # or ask a coding agent for your game
```

In [Claude Code](https://claude.com/claude-code) it also comes as a plugin:

```text
/plugin marketplace add roney492/wayfire-engine
/plugin install wayfire@wayfire-engine
```

## What it does

- **World:** terrain, forests and grass, day and night, rain and snow, water you can wade and swim
- **Characters and physics:** rigged glTF people, walking, climbing, ragdolls, doors on hinges, things to push
- **Look and sound:** soft shadows and bounced light, sound by place and surface, menus and text
- **For agents:** scripted runs with no window, `look` and `listen` in words, clip and bug warnings, a repeatable fingerprint, an MCP server that keeps a world live

## A test that answers in text

```text
wait 30
forward+run 400
expect grounded true
expect clips 0
```

```text
done frames=490 expects=6 failed=0 warnings=0 state=18a8c73ef96e185d
```

## Status

Early. It is played and tested on Windows. It builds on Linux, where nobody has played it, and on Android it has
been tried on one phone.

## Read more

- [The guide](docs/GUIDE.md): everything the engine does, how to build from source, the controls, [Android](docs/GUIDE.md#android), [frame time](docs/GUIDE.md#frame-time-and-fps), [what a game can do](docs/GUIDE.md#what-a-game-can-do) and [script words](docs/GUIDE.md#script-words)
- [Models as text](docs/SHAPES.md)

## License

[Apache 2.0](LICENSE), copyright 2026 Roney Dsilva. The textures, models and sound recordings in the example are CC0,
and so is the hand built into the engine, from MPFB2's base mesh ([where from](src/hand/CC0.txt)).

The font built into the engine, Fira Sans Medium, is under the [SIL Open Font License](src/font/OFL.txt), not
Apache. If you give a game to others, give them that file with it.

<p align="center">Made by Roney Dsilva</p>
