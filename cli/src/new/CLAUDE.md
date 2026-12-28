# {name}

A 3D game on Wayfire Engine (Rust). The engine's source is at `{engine}`: read it for signatures
(`src/world.rs`, `src/lib.rs`), never guess them.

## Layout

- `src/main.rs` the game: `build` makes the world, `on_step` is the game's logic
- `test.txt` the game's test, a script of what a player does and what must then hold
- `scripts/*.txt` more tests, one thing each, as the game grows

## Commands

```sh
cargo run --release -- --run test.txt   # play the test with no window; exits 0 only if it holds
cargo run --release                     # play (opens a window)
wayfire test                            # test.txt and every scripts/*.txt at once (cargo install wayfire)
```

## Rules

- Do not judge a change in the window. Write a script, run it, read what it says. `look` says what is on
  screen, `shot a.png` saves a picture to open and look at. See the `playtest` skill.
- Every change to what happens gets an `expect` in a script; every script ends with `expect clips 0`.
- No clocks and no unseeded chance: the same script must give the same result.
- Release builds only.
- A character's hair, hems and sleeves swing by themselves once `Skin::load` has it: `world.loose` tunes it, 0 is off.

With the `wayfire` MCP server (`.mcp.json`) the world stays live between calls: `play` some lines, edit,
`build`, and see from which line the result differs.

Skills: `build-a-game`, `playtest`, `make-a-model`, `fix-a-report`.
