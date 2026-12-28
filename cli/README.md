# wayfire

The command-line tool of the [Wayfire Engine](https://github.com/roney492/wayfire-engine), a small 3D game
engine in Rust whose runs can be scripted and checked without watching. `wayfire` is the MCP server with
which a coding agent plays the game it is working on, and it starts and tests new games.

```sh
cargo install wayfire
wayfire new my-game
```

A game it makes builds the engine, which on Linux needs the ALSA and udev headers: on Debian and Ubuntu,
`sudo apt install libasound2-dev libudev-dev`.

Ready-built programs for Windows and Linux are under
[Releases](https://github.com/roney492/wayfire-engine/releases).

Made with ♥ by Roney Dsilva. Apache-2.0.
