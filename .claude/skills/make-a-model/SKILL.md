---
name: make-a-model
description: Make a 3D model (furniture, a tool, a gun, a house, a car, any prop) for a Wayfire Engine game as a .shape text file, check it and look at it from four sides. Use when a game needs a model and none is at hand, or a .shape file is to be changed.
---

# Make a model

A model is a text file, `models/<name>.shape` in the game's folder. The whole language is in the engine's
`docs/SHAPES.md`: read it first, and one of `examples/shapes` that is like what you make.

1. **Say its sizes** as `let` lines at the top, in metres, from what such a thing measures: a seat is 0.45 high, a
   table 0.74, a door 2.0 by 0.8, a hand's grip 0.03 to 0.04 thick. The front looks to +Z and it stands on y = 0; what is
   held has its grip where the game takes hold of it.
2. **Rough it out** in five to ten shapes: a part for each thing that is of one stuff, or that opens or turns.
3. **Check and look**: the MCP tool `shape`, or `wayfire shape models/<name>.shape --picture <name>.png` (it builds
   the game first, so the game has to compile) and read the picture. Put right all it calls `wrong`. In the picture ask of each view: is it the right thing at a glance, are the
   thicknesses true, does anything stand off or poke through?
4. **Then the parts that make it look made**, not computed: a small `bevel` on every edge a hand could touch (2 to 6 mm;
   `steps 3` where it is worn round), legs that taper or lean, rails let into posts, boards with gaps, a paint of its own for
   metal. Look again.
5. **What opens**: give the part `pivot` and `turns`, and look at it with `open` 1.

Notes:

- Joined things go a little into one another. Two that only meet face to face are joined too, but parts of two paints
  with faces in one place flicker: let one stand out by 1 mm.
- A cutter goes right through and past the far side, or it leaves a skin.
- Mirrored things: make the +X one where it belongs, then `mirror x`.
- Round things cost: 24 sides for what is looked at closely, `sides 8` to `12` for bars and pegs. A chair of 3 000
  triangles is plenty.
- The game shows a file saved again at once, where it stands; a mistake in it is told, and the old one stays.
