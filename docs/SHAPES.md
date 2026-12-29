# Models written as text

A `.shape` file says what a thing is made of: a chair, an axe, a house. The engine reads it as it reads a glTF
file, with `load_parts` or `load_model`, and makes the mesh when the game starts; nothing is exported. Saved
again while the game runs, it is made anew where it stands. `examples/shapes` has a chair, an axe, a hay rack, a hut and a saddle.

```text
# A stool. Metres; +Y is up; the front looks to +Z.
paint oak #b98a56 rough 0.6
let tall 0.45

part legs oak
  cylinder 0.02 tall bevel 0.004 turn 0 0 -6 at 0.13 0 0.13 mirror x mirror z
part seat oak
  cylinder 0.19 0.03 bevel 0.008 steps 3 at 0 (tall-0.01) 0
  cut ball 0.3 0.02 0.3 at 0 (tall+0.03) 0
```

```sh
wayfire shape stool.shape --picture stool.png      # in a game's folder: check it and draw it
cargo run --release --example first -- --shape examples/shapes/chair.shape --picture chair.png   # here
```

The game's own program does the checking and drawing, so `wayfire shape` builds the game of the folder first:
it has to compile. What `wayfire shape` does not know goes to `cargo build`, to say which game: `--example NAME`.

One thing to a line: a word, and what goes with it, parted by blanks. What is set in (with blanks, not tabs)
belongs to the line over it. `#` begins a comment. A number may be a sum of numbers and names, `+ - * /` and
brackets, with no blanks in it unless it is in brackets: `(wide/2 - 0.03)`.

## At the edge of the page

| Line | Says |
|---|---|
| `let NAME SUM` | a name for a number; also inside a part, for what is under it |
| `paint NAME COLOUR ..` | a colour as it is on screen, `#rrggbb` or red, green and blue from 0 to 1. Then, if wanted: `rough 0..1` (0.8 if not said), `metal 0..1`, `glow COLOUR`, `picture "FILE"`, `relief "FILE"` (a normal map), `shine "FILE"` (from place to place, how much of the `rough` in its green and of the `metal` in its blue), `every METRES` (how large the picture is; 1), `across` (the picture lies on its side), `sheet` (the picture is in quarters: both sides above on the left, their front to the left, the front and back above on the right, the underside below on the left, the top below on the right; each `every` metres across with the model's origin in its middle) |
| `part NAME PAINT` | a part of the model, a mesh of its own, made of what is set in under it |
| `part NAME PAINT pivot X Y Z turns AXIS FROM TO` | one that opens: made shut, it turns about the point, about x, y or z, by so many degrees (0 is shut) |
| `define NAME` | a shape of your own, made of what is set in under it, and used by its name |
| `sides N` | how many sides round things have, 24 if not said; for what comes after it |
| `crease DEGREES` | edges bent by more than this look sharp, 35 if not said |

Files are looked for from the folder of the `.shape`.

## Shapes

They stand on y = 0, in the middle of x and z, but where the table says otherwise.

| Shape | Numbers |
|---|---|
| `box W H D` | how wide (x), tall (y) and deep (z). `bevel R` |
| `cylinder R H` | radius and height. `to R2` is its radius at the top: 0 for a cone. `bevel R` |
| `ball R` or `ball X Y Z` | a radius, or three, round the origin |
| `hoop R T` | a ring lying flat round the origin, of rod with radius T |
| `turned R Y, R Y, ..` | turned on a lathe about y: the outline from the bottom up, each point a radius and a height, and if wanted how round that corner is. Up the outside, over the rim and down the inside is a pot. Back to the first point is a ring. `smooth` |
| `outline T  X Y, X Y, ..` | a board T thick, cut to an outline in x and y, its middle at z = 0. A third number rounds a corner. `bevel R`. Laid flat with `turn 90 0 0`, its y goes to +z |
| `pipe R  X Y Z, X Y Z, ..` | a rod bent through the points, of 12 sides at most if it does not say. `to R2` thins it to its end. `smooth` |
| `loft Y W D, Y W D, ..` | sections one over another, each a height, a width and a depth, and if wanted how round its corners are, and how far its middle is moved along x and z: a boat, a stock, a car's body. `smooth` |
| `foil X C T A Y, X C T A Y, ..` | a blade, a wing or a vane: aerofoil sections out along x, each how far out, its chord, how thick as a share of it, and if wanted how many degrees its nose is up and how high it is. The quarter chord lies on z = 0 and the nose looks to -z: along +x and turned the positive way about +y it leads. `leading SHARE PAINT` paints that much of the chord from the front, `tipped X PAINT` what is further out. `smooth` |
| `clay BLEND CELL` | a soft form with no edges: a saddle, a cushion, a grip. Set in under it are lines of `strand X Y Z R, X Y Z R, ..`, a string through the points, each with how thick it is there. Strands nearer than BLEND run together; CELL is how fine the skin is, about a tenth of its size (half as large makes four times the triangles) |
| `group` | what is set in under it, as one |
| `repeat i N` | what is set in under it, N times over, with `i` from 0 |

How a shape is made is said first: `bevel R` takes off its edges and `steps N` makes them round, `sides N`,
`to R`, `smooth`.

## What is done with a shape

After that, on the same line, in the order written:

| Words | Do |
|---|---|
| `at X Y Z` | moves it |
| `turn X Y Z` | turns it about the origin, in degrees: about x, then y, then z |
| `scale S` or `scale X Y Z` | |
| `mirror x` | adds its mirror image on the other side of x = 0; so for y and z |
| `row N X Y Z` | N of them, each so far from the last |
| `around N` | N of them round the y axis; `around N x` round another |
| `paint NAME` | another paint than the part's |

The order matters: `at 1 0 0 turn 0 90 0` swings it round the origin, `turn 0 90 0 at 1 0 0` turns it where it
stands and then moves it.

A line joins its shape to those over it in the same block. `cut` before the shape cuts it from them, and `keep`
keeps only what is in both. The faces of a cut take the paint of what cut them, if it was given one.

## What the check says

A mistake stops it, by its line: `stool.shape:7: there is no shape "cylnder" (did you mean "cylinder"?)`. Else it
gives the size and place of each part, whether it is watertight, and what is `wrong`: a part or a piece of one that
floats (what turns may hang in a gap of 2 cm), one that is all inside another, faces of two parts in one place that would flicker, and a part that turns
through the rest. Parts that share room are noted, as a leg let into a seat does. It ends with `ok`, or with how
many things are wrong, and then the program ends with 1; it ends with 2 if the file cannot be read.

`--picture OUT.png` draws the front and its left side (+X) over the view from above and from a corner; `--open 1` with
what turns turned all its way. `--glb OUT.glb` writes it for other programs, how a part turns being in its node's
`extras`.

## In a game

```rust
for part in load_parts(&mut world, Path::new("models/stool.shape"))? {
    let at = stands * part.at; // where the stool stands, and in it the part's pivot
    world.add_static(&part.name, part.mesh, Mat4::from_rotation_translation(at.rotation, at.translation), None);
}
```

A path that is not absolute, such as this one, is looked for from the folder the program is started in (with
`cargo run`, the one you are in). `Path::new(env!("CARGO_MANIFEST_DIR")).join("models/stool.shape")` finds it
from any folder, on the machine the game was built on; a game given to others looks beside its program, as
`files` in `examples/valley/main.rs` does.

What is solid is the game's to say, as for any mesh, and stays as it was when the file is saved again. So does where
a pivot is: start the game again after moving one. A part whose paints need several materials (a picture, or another
roughness, metal or glow) comes as several of one name. Paints that differ in colour alone cost nothing.
