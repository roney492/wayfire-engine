---
name: hunt-bugs
description: Look for bugs nobody has reported, by random play that a watcher follows (`soak`). Use when asked to find bugs, to test a game broadly, before a release, or after a change to walking, physics or people.
---

# Hunt for bugs

A soak plays short random episodes: into each kind of scenery and each loose thing, in the way of people who
are going somewhere, up steep ground, into water, through doors, and with the game's own keys. The watcher of
every `--run` follows it, and each new warning becomes a script in `found/` that shows it again.

1. Use the tool `soak`, or `wayfire soak 300 --keys KeyE+KeyF --example NAME`. Give it:
   - `keys`: every key the game itself answers to, or it will never use them. Leave out keys that save or quit.
   - `before`: the lines that get past a menu, such as `Enter 1` and `wait 30`.
   - `seed`: another number plays otherwise. Three seeds of 300 s are a good first look; new seeds find more
     than a longer run.
2. Read `cover`: how often each kind of thing was met. What is missing or near zero was not tested.
3. For each `found` line, `play` its script and look: `shot` a few frames before the warning. Every script was
   tried again in a fresh game, so it repeats, unless the line says that it did not.
4. Decide whether it is a bug. Meant to be so: `allow(kind, name)` in the game. Only possible because the soak
   put something where the game never would: say so, and do not bend the game to it.
5. Shorten the script, fix the cause, and see the script pass. Keep it if it guards something. Then the
   same soak again, and one with a new seed.

A crash leaves `found/crash-SEED.txt`. `found/` is ignored by git.

In a script, `soak SECONDS SEED [KEYS]` does the same with one seed in the same world.

It sees what the watcher sees: things in each other, people stuck, the player shut in, what falls through the
ground, poses, and crashes. It does not see what merely looks or sounds wrong, or a rule of the game that is
broken. `examples/planted` has twelve bugs to try it on: `PLANTED=4` in the environment puts in the fourth.
