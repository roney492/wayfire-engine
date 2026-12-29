//! What a `.shape` file says, made into solids. A line is a word and what goes with it; lines set in
//! belong to the line over them. Every mistake names its line.

use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::path::Path;

use rapier3d::glamx::{DMat4, DVec2, DVec3, EulerRot};

use super::solid::{Face, Solid};
use super::{Model, NONE, Paint, Piece, make};
use crate::Mesh;
use crate::sculpt::Clay;

/// The most faces one model may have: past it something is repeated that was not meant to be.
const MOST: usize = 120_000;
const SHAPES: [&str; 10] = ["box", "cylinder", "ball", "hoop", "turned", "outline", "pipe", "loft", "foil", "clay"];
/// What may follow a shape's numbers: how it is made, and what is then done with it, in the order written.
const HOW: [&str; 7] = ["bevel", "steps", "sides", "to", "smooth", "leading", "tipped"];
const THEN: [&str; 7] = ["at", "turn", "scale", "mirror", "row", "around", "paint"];
const BLOCKS: [&str; 10] = ["part", "define", "group", "repeat", "let", "paint", "sides", "crease", "cut", "keep"];

/// A mistake and the line it is on.
type Wrong = (usize, String);

struct Line {
    number: usize,
    words: Vec<String>,
    under: Vec<Line>,
}

/// The words of a line: parted by blanks, but for what is in brackets; a comma is one of its own. A `#`
/// begins a comment, unless it is a colour as `#8a5a30`.
fn words(text: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    let (mut word, mut deep, mut quoted) = (String::new(), 0, false);
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let colour = || chars[i + 1..].iter().take_while(|c| c.is_ascii_hexdigit()).count() == 6 && chars.get(i + 7).is_none_or(|c| c.is_whitespace());
        match c {
            '"' => {
                quoted = !quoted;
                word.push(c);
            }
            _ if quoted => word.push(c),
            '#' if !(word.is_empty() && colour()) => break,
            '(' => {
                deep += 1;
                word.push(c);
            }
            ')' => {
                deep -= 1;
                word.push(c);
            }
            c if c.is_whitespace() && deep == 0 => out.extend((!word.is_empty()).then(|| std::mem::take(&mut word))),
            ',' if deep == 0 => {
                out.extend((!word.is_empty()).then(|| std::mem::take(&mut word)));
                out.push(",".into());
            }
            c => word.push(c),
        }
    }
    if quoted {
        return Err("a \" is not closed".into());
    }
    if deep != 0 {
        return Err("a bracket is not closed, or was not opened".into());
    }
    out.extend((!word.is_empty()).then_some(word));
    Ok(out)
}

/// The lines as a tree, by how far each is set in.
fn tree(text: &str) -> Result<Vec<Line>, Wrong> {
    let mut flat: Vec<(usize, Line)> = Vec::new();
    for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let number = i + 1;
        let words = words(line).map_err(|e| (number, e))?;
        if words.is_empty() {
            continue;
        }
        let blank = &line[..line.len() - line.trim_start().len()];
        if blank.contains('\t') {
            return Err((number, "it is set in with a tab: use blanks".into()));
        }
        flat.push((blank.len(), Line { number, words, under: Vec::new() }));
    }
    fn take(flat: &mut std::iter::Peekable<std::vec::IntoIter<(usize, Line)>>, deep: usize) -> Result<Vec<Line>, Wrong> {
        let mut out: Vec<Line> = Vec::new();
        while let Some((at, line)) = flat.peek() {
            let (at, number) = (*at, line.number);
            if at < deep {
                break;
            }
            if at > deep {
                let Some(over) = out.last_mut() else { return Err((number, "it is set in, with nothing over it".into())) };
                over.under = take(flat, at)?;
                if let Some((next, line)) = flat.peek().filter(|(next, _)| *next > deep) {
                    return Err((line.number, format!("it is set in by {next}, which matches no line over it")));
                }
                continue;
            }
            out.extend(flat.next().map(|l| l.1));
        }
        Ok(out)
    }
    take(&mut flat.into_iter().peekable(), 0)
}

/// The nearest of these words, if it is near.
fn meant<'a>(word: &str, known: impl Iterator<Item = &'a str>) -> String {
    let far = |a: &str, b: &str| {
        let b: Vec<char> = b.chars().collect();
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, c) in a.chars().enumerate() {
            let mut last = row[0];
            row[0] = i + 1;
            for j in 0..b.len() {
                let change = last + usize::from(b[j] != c);
                last = row[j + 1];
                row[j + 1] = change.min(row[j] + 1).min(last + 1);
            }
        }
        row[b.len()]
    };
    let near = known.map(|k| (far(word, k), k)).min().filter(|(d, k)| *d <= 2 && *d < k.len());
    near.map_or(String::new(), |(_, k)| format!(" (did you mean \"{k}\"?)"))
}

type Names = BTreeMap<String, f64>;

/// A sum: numbers, names, + - * / and brackets.
fn sum(text: &str, names: &Names) -> Result<f64, String> {
    struct At<'a> {
        rest: &'a str,
        names: &'a Names,
    }
    impl At<'_> {
        fn next(&mut self) -> Option<char> {
            self.rest = self.rest.trim_start();
            self.rest.chars().next()
        }
        fn eat(&mut self, c: char) -> bool {
            let is = self.next() == Some(c);
            if is {
                self.rest = &self.rest[c.len_utf8()..];
            }
            is
        }
        fn all(&mut self) -> Result<f64, String> {
            let mut value = self.product()?;
            loop {
                value = match () {
                    _ if self.eat('+') => value + self.product()?,
                    _ if self.eat('-') => value - self.product()?,
                    _ => return Ok(value),
                };
            }
        }
        fn product(&mut self) -> Result<f64, String> {
            let mut value = self.one()?;
            loop {
                value = match () {
                    _ if self.eat('*') => value * self.one()?,
                    _ if self.eat('/') => match self.one()? {
                        0.0 => return Err("it divides by nothing".into()),
                        by => value / by,
                    },
                    _ => return Ok(value),
                };
            }
        }
        fn one(&mut self) -> Result<f64, String> {
            if self.eat('-') {
                return Ok(-self.one()?);
            }
            if self.eat('(') {
                let value = self.all()?;
                return if self.eat(')') { Ok(value) } else { Err("a bracket is not closed".into()) };
            }
            let long = |f: fn(char) -> bool| self.rest.find(|c| !f(c)).unwrap_or(self.rest.len());
            let digits = long(|c| c.is_ascii_digit() || c == '.');
            if digits > 0 {
                let (number, rest) = self.rest.split_at(digits);
                self.rest = rest;
                return number.parse().map_err(|_| format!("\"{number}\" is not a number"));
            }
            let (name, rest) = self.rest.split_at(long(|c| c.is_alphanumeric() || c == '_'));
            self.rest = rest;
            match self.names.get(name) {
                Some(value) => Ok(*value),
                None if name.is_empty() => Err("a number is missing".into()),
                None => Err(format!("nothing is called \"{name}\"{}", meant(name, self.names.keys().map(String::as_str)))),
            }
        }
    }
    let mut at = At { rest: text, names };
    let value = at.all().map_err(|e| format!("\"{text}\": {e}"))?;
    match at.next() {
        _ if !value.is_finite() => Err(format!("\"{text}\" is no number that can be used")),
        Some(_) => Err(format!("\"{text}\": \"{}\" is not understood", at.rest)),
        None => Ok(value),
    }
}

/// The words of one line, taken one after another.
struct Words<'a> {
    of: &'a [String],
    names: &'a Names,
}

fn known(word: &str) -> bool {
    HOW.contains(&word) || THEN.contains(&word)
}

impl<'a> Words<'a> {
    fn word(&mut self) -> Option<&'a str> {
        let (first, rest) = self.of.split_first()?;
        self.of = rest;
        Some(first)
    }

    fn peek(&self) -> Option<&'a str> {
        self.of.first().map(String::as_str)
    }

    /// The numbers up to the next word that says something else, or a comma.
    fn numbers(&mut self) -> Result<Vec<f64>, String> {
        let mut out = Vec::new();
        while let Some(word) = self.peek().filter(|w| *w != "," && !known(w)) {
            out.push(sum(word, self.names)?);
            self.word();
        }
        Ok(out)
    }

    fn some<const N: usize>(&mut self, what: &str) -> Result<[f64; N], String> {
        let found = self.numbers()?;
        let count = found.len();
        found.try_into().map_err(|_| format!("{what}: {N} number{} wanted, and there {}", if N == 1 { "" } else { "s" }, if count == 1 { "is 1".into() } else { format!("are {count}") }))
    }

    /// Points parted by commas, of `least` to N numbers, what is left out being nothing.
    fn points<const N: usize>(&mut self, least: usize, count: usize, what: &str) -> Result<Vec<[f64; N]>, String> {
        let mut out = Vec::new();
        loop {
            let found = self.numbers()?;
            if !(least..=N).contains(&found.len()) {
                return Err(format!("point {} has {} numbers: {what}", out.len() + 1, found.len()));
            }
            out.push(std::array::from_fn(|i| found.get(i).copied().unwrap_or(0.0)));
            if self.peek() != Some(",") {
                break;
            }
            self.word();
        }
        if out.len() < count { Err(format!("{count} points or more are wanted: {what}")) } else { Ok(out) }
    }
}

fn above(value: f64, what: &str) -> Result<f64, String> {
    if value > 0.0 { Ok(value) } else { Err(format!("{what} is {value}, and must be more than nothing")) }
}

fn axis(word: Option<&str>) -> Result<DVec3, String> {
    match word {
        Some("x") => Ok(DVec3::X),
        Some("y") => Ok(DVec3::Y),
        Some("z") => Ok(DVec3::Z),
        other => Err(format!("x, y or z is wanted, not \"{}\"", other.unwrap_or("nothing"))),
    }
}

/// A colour as it is on screen, as the light it gives back.
fn light(v: f64) -> f32 {
    (if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }) as f32
}

struct Reader<'a> {
    folder: &'a Path,
    paints: Vec<Paint>,
    shapes: BTreeMap<String, &'a Line>,
    sides: usize,
    /// How deep in shapes that use shapes.
    deep: usize,
    faces: usize,
}

impl<'a> Reader<'a> {
    fn paint(&self, name: Option<&str>) -> Result<u16, String> {
        let name = name.ok_or("the name of a paint is missing")?;
        let found = self.paints.iter().position(|p| p.name == name);
        found.map(|i| i as u16).ok_or_else(|| format!("there is no paint \"{name}\"{}", meant(name, self.paints.iter().map(|p| p.name.as_str()))))
    }

    /// `paint NAME COLOUR [rough R] [metal M] [glow COLOUR] [picture "FILE" [every METRES]] [relief "FILE"] [across]`
    fn new_paint(&self, words: &mut Words) -> Result<Paint, String> {
        let name = words.word().ok_or("a paint wants a name")?.to_string();
        let colour = |words: &mut Words| -> Result<[f32; 3], String> {
            let hex = words.peek().and_then(|w| w.strip_prefix('#')).and_then(|h| u32::from_str_radix(h, 16).ok());
            if let Some(hex) = hex {
                words.word();
                return Ok([16, 8, 0].map(|by| light((hex >> by & 255) as f64 / 255.0)));
            }
            let mut out = [0.0; 3];
            for v in &mut out {
                let found = sum(words.word().ok_or("a colour is #rrggbb, or red, green and blue from 0 to 1")?, words.names)?;
                if !(0.0..=1.0).contains(&found) {
                    return Err(format!("a colour's red, green and blue go from 0 to 1, not {found}"));
                }
                *v = light(found);
            }
            Ok(out)
        };
        let mut paint = Paint { name, color: colour(words)?, rough: 0.8, metal: 0.0, glow: [0.0; 3], picture: None, every: 1.0, relief: None, shine: None, across: false, sheet: false };
        let file = |words: &mut Words| {
            let name = words.word().unwrap_or_default().trim_matches('"').to_string();
            let file = self.folder.join(&name);
            if file.is_file() { Ok(file) } else { Err(format!("there is no picture {}", file.display())) }
        };
        while let Some(word) = words.word() {
            let mut share = |what: &str| {
                let found = sum(words.word().unwrap_or_default(), words.names)?;
                if (0.0..=1.0).contains(&found) { Ok(found as f32) } else { Err(format!("{what} goes from 0 to 1, not {found}")) }
            };
            match word {
                "rough" => paint.rough = share("rough")?,
                "metal" => paint.metal = share("metal")?,
                "glow" => paint.glow = colour(words)?,
                "picture" => paint.picture = Some(file(words)?),
                "relief" => paint.relief = Some(file(words)?),
                "shine" => paint.shine = Some(file(words)?),
                "sheet" => paint.sheet = true,
                "every" => paint.every = above(sum(words.word().unwrap_or_default(), words.names)?, "every")?,
                "across" => paint.across = true,
                _ => return Err(format!("a paint has no \"{word}\"{}", meant(word, ["rough", "metal", "glow", "picture", "relief", "shine", "every", "across", "sheet"].into_iter()))),
            }
        }
        Ok(paint)
    }

    /// One shape as it is made, before anything is done with it.
    fn shape(&mut self, word: &str, words: &mut Words, line: &'a Line, names: &Names) -> Result<Solid, Wrong> {
        let at = |e: String| (line.number, e);
        if word == "group" {
            return self.block(&line.under, names, line.number);
        }
        if word == "clay" {
            return clay(words, line, names);
        }
        if let Some(of) = self.shapes.get(word).copied() {
            if self.deep > 20 {
                return Err(at(format!("\"{word}\" is made of itself")));
            }
            self.deep += 1;
            // what is wrong in it is told by its own lines
            let made = self.block(&of.under, names, of.number);
            self.deep -= 1;
            return made;
        }
        if !SHAPES.contains(&word) {
            let all = SHAPES.into_iter().chain(BLOCKS).chain(self.shapes.keys().map(String::as_str));
            return Err(at(format!("there is no shape \"{word}\"{}", meant(word, all))));
        }
        self.plain(word, words).map_err(|e| at(format!("{word}: {e}")))
    }

    fn plain(&mut self, word: &str, words: &mut Words) -> Result<Solid, String> {
        let mut flat: Vec<f64> = Vec::new();
        let (mut outline, mut path, mut sections) = (Vec::new(), Vec::<[f64; 3]>::new(), Vec::<[f64; 6]>::new());
        let (mut foils, mut nose, mut end) = (Vec::<[f64; 5]>::new(), None, None);
        let mut deep = 0.0;
        match word {
            "box" => flat = words.some::<3>("how wide, how tall and how deep")?.into(),
            "cylinder" => flat = words.some::<2>("its radius and how tall")?.into(),
            "hoop" => flat = words.some::<2>("its radius, and the radius of the rod it is bent from")?.into(),
            "ball" => {
                flat = words.numbers()?;
                if flat.len() != 1 && flat.len() != 3 {
                    return Err("its radius is wanted, or three: along x, y and z".into());
                }
            }
            "turned" => outline = words.points::<3>(2, 2, "each is a radius, a height, and how round that corner is, which may be left out")?,
            "outline" => {
                deep = above(sum(words.word().unwrap_or_default(), words.names)?, "how thick it is")?;
                outline = words.points::<3>(2, 3, "each is x, y, and how round that corner is, which may be left out")?;
            }
            "pipe" => {
                flat = vec![above(sum(words.word().unwrap_or_default(), words.names)?, "its radius")?];
                path = words.points::<3>(3, 2, "each is x, y and z")?;
            }
            "foil" => foils = words.points::<5>(3, 2, "each is how far out, its chord, how thick as a share of it, and if wanted how many degrees its nose is up and how high it is")?,
            _ => sections = words.points::<6>(3, 2, "each is a height, how wide, how deep, and if wanted how round, and how far its middle is moved along x and z")?,
        }
        if ["box", "cylinder", "hoop", "ball"].contains(&word) {
            flat.iter().try_for_each(|v| above(*v, "a size").map(drop))?;
        }
        let (mut bevel, mut steps, mut sides, mut to, mut smooth) = (0.0, 1, if word == "pipe" { self.sides.min(12) } else { self.sides }, None, false);
        while let Some(how) = words.peek().filter(|w| HOW.contains(w)) {
            words.word();
            let fits = match how {
                "bevel" => ["box", "cylinder", "outline"].contains(&word),
                "sides" => ["cylinder", "ball", "hoop", "turned", "pipe"].contains(&word),
                "to" => ["cylinder", "pipe"].contains(&word),
                "smooth" => ["turned", "pipe", "loft", "foil"].contains(&word),
                "leading" | "tipped" => word == "foil",
                _ => true,
            };
            if !fits {
                return Err(format!("it takes no \"{how}\""));
            }
            match how {
                "bevel" => bevel = above(words.some::<1>(how)?[0], how)?,
                "steps" => steps = whole(words.some::<1>(how)?[0], 1, 32, how)?,
                "sides" => sides = whole(words.some::<1>(how)?[0], 3, 256, how)?,
                "to" => to = Some(words.some::<1>("the radius it ends with")?[0]).filter(|v| *v >= 0.0),
                // (a paint's name is no number, so each is read by itself)
                "leading" | "tipped" => {
                    let from = sum(words.word().unwrap_or_default(), words.names)?;
                    let paint = self.paint(words.word())?;
                    *if how == "leading" { &mut nose } else { &mut end } = Some((from, paint));
                }
                _ => smooth = true,
            }
        }
        let fine = steps.max(4);
        let least = |of: &[f64]| of.iter().copied().fold(f64::MAX, f64::min) * 0.5;
        if bevel > 0.0 {
            let room = match word {
                "box" => least(&flat),
                "cylinder" => least(&[flat[0] * 2.0, flat[1], to.unwrap_or(flat[0]) * 2.0]),
                _ => deep * 0.5,
            };
            if bevel > room {
                return Err(format!("a bevel of {bevel} is more than half of its smallest side, {room}"));
            }
        }
        Ok(match word {
            "box" => make::cuboid(DVec3::new(flat[0], flat[1], flat[2]), bevel, steps),
            "cylinder" => make::cylinder(flat[0], to.unwrap_or(flat[0]), flat[1], sides, bevel, steps),
            "ball" => make::ball(DVec3::new(flat[0], flat[flat.len() / 2], flat[flat.len() - 1]), sides),
            "hoop" if flat[1] >= flat[0] => return Err("the rod is as thick as the hoop".into()),
            "hoop" => make::hoop(flat[0], flat[1], sides),
            "turned" => {
                let outline = make::rounded(&outline, true, fine)?;
                let outline = if smooth { make::smooth(&outline.iter().map(|p| p.to_array()).collect::<Vec<_>>(), 5).into_iter().map(DVec2::from).collect() } else { outline };
                make::turned(&outline.iter().map(|p| DVec2::new(if p.x < 0.0 && smooth { 0.0 } else { p.x }, p.y)).collect::<Vec<_>>(), sides)?
            }
            "outline" => make::extruded(&make::rounded(&outline, false, fine)?, deep, bevel, steps)?,
            "pipe" => {
                let path = if smooth { make::smooth(&path, 6) } else { path };
                make::pipe(&path.into_iter().map(DVec3::from).collect::<Vec<_>>(), flat[0], to.unwrap_or(flat[0]), sides)?
            }
            "foil" => {
                if let Some(k) = foils.windows(2).position(|w| w[1][0] <= w[0][0]) {
                    return Err(format!("section {} is not further out than section {}", k + 2, k + 1));
                }
                make::foil(&if smooth { make::smooth(&foils, 4) } else { foils }, nose, end)?
            }
            _ => {
                if let Some(k) = sections.windows(2).position(|w| w[1][0] <= w[0][0]) {
                    return Err(format!("section {} is not over section {}", k + 2, k + 1));
                }
                let sections = if smooth { make::smooth(&sections, 5) } else { sections };
                let sections: Vec<make::Section> = sections
                    .into_iter()
                    .map(|[y, w, d, round, x, z]| make::Section { y, size: DVec2::new(w.max(0.0), d.max(0.0)), round: round.clamp(0.0, w.min(d).max(0.0) * 0.5), off: DVec2::new(x, z) })
                    .collect();
                make::loft(&sections, fine)?
            }
        })
    }

    /// What is done with a shape, in the order written.
    fn then(&self, mut solid: Solid, words: &mut Words) -> Result<Solid, String> {
        // copies of what there is so far, joined to it
        let copies = |solid: Solid, ways: Vec<DMat4>| -> Result<Solid, String> {
            if solid.0.len() * (ways.len() + 1) > MOST {
                return Err(format!("{} copies of this are too many faces", ways.len() + 1));
            }
            let made: Vec<Solid> = ways.into_iter().map(|way| solid.moved(way)).collect();
            Ok(made.into_iter().fold(solid, Solid::join))
        };
        while let Some(word) = words.word() {
            solid = match word {
                "at" => solid.moved(DMat4::from_translation(words.some::<3>("at")?.into())),
                "turn" => {
                    let [x, y, z] = words.some::<3>("turn, in degrees about x, y and z")?.map(f64::to_radians);
                    solid.moved(DMat4::from_euler(EulerRot::ZYX, z, y, x))
                }
                "scale" => {
                    let by = words.numbers()?;
                    if ![1, 3].contains(&by.len()) || by.iter().any(|v| *v <= 0.0) {
                        return Err("scale: 1 number or 3 are wanted, more than nothing".into());
                    }
                    solid.moved(DMat4::from_scale(DVec3::new(by[0], by[by.len() / 2], by[by.len() - 1])))
                }
                "mirror" => {
                    let across = axis(words.word())?;
                    copies(solid, vec![DMat4::from_scale(DVec3::ONE - across * 2.0)])?
                }
                "row" => {
                    let [count, x, y, z] = words.some::<4>("row: how many, and from each to the next along x, y and z")?;
                    let count = whole(count, 1, 1000, "row")?;
                    copies(solid, (1..count).map(|k| DMat4::from_translation(DVec3::new(x, y, z) * k as f64)).collect())?
                }
                "around" => {
                    let count = whole(sum(words.word().unwrap_or_default(), words.names)?, 1, 1000, "around")?;
                    let about = match words.peek() {
                        Some("x" | "y" | "z") => axis(words.word())?,
                        _ => DVec3::Y,
                    };
                    copies(solid, (1..count).map(|k| DMat4::from_axis_angle(about, TAU * k as f64 / count as f64)).collect())?
                }
                "paint" => {
                    let paint = self.paint(words.word())?;
                    solid.0.iter_mut().for_each(|f| f.paint = paint);
                    solid
                }
                _ if HOW.contains(&word) => return Err(format!("\"{word}\" says how a shape is made: put it before what is done with the shape")),
                _ => {
                    let all = HOW.into_iter().chain(THEN);
                    return Err(format!("\"{word}\" is not understood{}", meant(word, all)));
                }
            };
        }
        Ok(solid)
    }

    /// The shapes of a block, each joined to those over it, or cut from them, or keeping only what is in both.
    fn block(&mut self, lines: &'a [Line], names: &Names, over: usize) -> Result<Solid, Wrong> {
        let (mut names, mut solid) = (names.clone(), Solid::default());
        if lines.is_empty() {
            return Err((over, "nothing is set in under it".into()));
        }
        for line in lines {
            let at = |e: String| (line.number, e);
            let mut first = line.words[0].as_str();
            if first == "let" {
                let_be(line, &mut names).map_err(at)?;
                continue;
            }
            let how = Some(first).filter(|w| ["cut", "keep"].contains(w));
            let scope = names.clone();
            let mut words = Words { of: &line.words[1..], names: &scope };
            if how.is_some() {
                first = words.word().ok_or_else(|| at(format!("{first} what?")))?;
            }
            let made = if first == "repeat" {
                let (name, count) = (words.word(), words.word());
                let name = name.filter(|n| can_name(n)).ok_or_else(|| at("repeat wants a name to count with, and how often: repeat i 5".into()))?;
                let count = whole(sum(count.unwrap_or_default(), &names).map_err(at)?, 1, 1000, "repeat").map_err(at)?;
                let mut all = Solid::default();
                for i in 0..count {
                    let mut inner = names.clone();
                    inner.insert(name.into(), i as f64);
                    all = all.join(self.block(&line.under, &inner, line.number)?);
                    self.enough(all.0.len()).map_err(at)?;
                }
                all
            } else {
                if !line.under.is_empty() && !["group", "clay"].contains(&first) {
                    return Err(if ["define", "part"].contains(&first) {
                        at(format!("a \"{first}\" cannot be in another: begin its line at the edge of the page"))
                    } else {
                        (line.under[0].number, format!("nothing can be set in under \"{first}\""))
                    });
                }
                self.shape(first, &mut words, line, &names)?
            };
            if words.peek() == Some(",") {
                return Err(at("there is a comma where none is wanted".into()));
            }
            let made = self.then(made, &mut words).map_err(at)?;
            self.enough(solid.0.len() + made.0.len()).map_err(at)?;
            solid = match how {
                Some(how) if solid.0.is_empty() => return Err(at(format!("there is nothing over it to {how} from"))),
                Some("cut") => {
                    let cut = solid.clone().cut(&made);
                    // a cutter that meets nothing is a mistake in its place or its size
                    if (cut.volume() - solid.volume()).abs() < 1.0e-12 {
                        return Err(at("it cuts nothing away: it does not reach what is over it".into()));
                    }
                    cut
                }
                Some(_) => solid.keep(&made),
                None => solid.join(made),
            };
            if solid.0.is_empty() {
                return Err(at("nothing is left".into()));
            }
        }
        Ok(solid)
    }

    fn enough(&mut self, faces: usize) -> Result<(), String> {
        self.faces = self.faces.max(faces);
        if faces > MOST { Err(format!("it comes to {faces} faces, more than {MOST}")) } else { Ok(()) }
    }
}

/// Strands of clay run together: `Mesh::sculpted`, as a solid.
fn clay(words: &mut Words, line: &Line, names: &Names) -> Result<Solid, Wrong> {
    let at = |e: String| (line.number, format!("clay: {e}"));
    let [blend, cell] = words.some::<2>("how near strands run together, and how fine its skin is").map_err(at)?;
    above(blend, "how near strands run together").and(above(cell, "how fine its skin is")).map_err(at)?;
    let mut pieces = Vec::new();
    let (mut low, mut high) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
    for one in &line.under {
        let at = |e: String| (one.number, format!("strand: {e}"));
        let mut words = Words { of: &one.words[1..], names };
        if one.words[0] != "strand" || !one.under.is_empty() {
            return Err((one.number, "under clay come lines of: strand X Y Z RADIUS, X Y Z RADIUS, ..".into()));
        }
        let points = words.points::<4>(4, 1, "each is x, y, z and how thick it is there, as a radius").map_err(at)?;
        if let Some(word) = words.peek() {
            return Err(at(format!("\"{word}\" is not wanted here: what is done with the clay stands on its own line")));
        }
        for [x, y, z, r] in &points {
            above(*r, "a radius").map_err(at)?;
            (low, high) = (low.min(DVec3::new(*x, *y, *z) - *r), high.max(DVec3::new(*x, *y, *z) + *r));
        }
        // a single point is a ball
        for k in 0..points.len().max(2) - 1 {
            let (a, b) = (points[k], points[(k + 1).min(points.len() - 1)]);
            let place = |p: [f64; 4]| DVec3::new(p[0], p[1], p[2]).as_vec3();
            pieces.push(Clay { bone: 0, from: place(a), to: place(b), radius: [a[3] as f32, b[3] as f32], deep: 1.0 });
        }
    }
    if pieces.is_empty() {
        return Err(at("nothing is set in under it: it wants lines of: strand X Y Z RADIUS, X Y Z RADIUS, ..".into()));
    }
    let cells = (high - low + blend * 2.0) / cell + 6.0;
    if cells.x * cells.y * cells.z > 4.0e6 {
        return Err(at(format!("a skin as fine as {cell} is too fine for {:.2} by {:.2} by {:.2} m", high.x - low.x, high.y - low.y, high.z - low.z)));
    }
    let (mesh, _) = Mesh::sculpted(&pieces, blend as f32, cell as f32, |_| [1.0; 3]);
    let corner = |i: u32| rapier3d::glamx::Vec3::from_array(mesh.vertices[i as usize].pos).as_dvec3();
    let solid = Solid(mesh.indices.chunks_exact(3).filter_map(|t| Face::new(vec![corner(t[0]), corner(t[1]), corner(t[2])], NONE)).collect());
    if solid.0.is_empty() { Err(at(format!("a skin of {cell} is too coarse for strands so thin"))) } else { Ok(solid) }
}

fn whole(value: f64, least: usize, most: usize, what: &str) -> Result<usize, String> {
    let near = value.round();
    if (near - value).abs() > 1.0e-6 || near < least as f64 || near > most as f64 {
        return Err(format!("{what}: a whole number from {least} to {most} is wanted, not {value}"));
    }
    Ok(near as usize)
}

fn can_name(name: &str) -> bool {
    let taken = known(name) || SHAPES.contains(&name) || BLOCKS.contains(&name) || ["x", "y", "z"].contains(&name);
    !taken && name.starts_with(|c: char| c.is_alphabetic()) && name.chars().all(|c| c.is_alphanumeric() || c == '_')
}

fn let_be(line: &Line, names: &mut Names) -> Result<(), String> {
    let [_, name, value] = &line.words[..] else { return Err("a name and a sum are wanted, the sum with no blanks or in brackets: let seat (0.4 + 0.05)".into()) };
    if !can_name(name) {
        return Err(format!("\"{name}\" cannot be a name: it means something else, or does not begin with a letter"));
    }
    names.insert(name.clone(), sum(value, names)?);
    Ok(())
}

/// The model that `text` says, with pictures looked for from `folder`.
pub fn read(text: &str, folder: &Path) -> Result<Model, Wrong> {
    let lines = tree(text)?;
    let mut reader = Reader { folder, paints: Vec::new(), shapes: BTreeMap::new(), sides: 24, deep: 0, faces: 0 };
    let (mut names, mut crease, mut pieces) = (Names::new(), 35.0, Vec::<Piece>::new());
    for line in &lines {
        let at = |e: String| (line.number, e);
        let scope = names.clone();
        let mut words = Words { of: &line.words[1..], names: &scope };
        let first = line.words[0].as_str();
        if !line.under.is_empty() && !["part", "define"].contains(&first) {
            return Err((line.under[0].number, format!("nothing can be set in under \"{first}\" here")));
        }
        match first {
            "let" => let_be(line, &mut names).map_err(at)?,
            "sides" => reader.sides = words.some::<1>("sides").and_then(|[v]| whole(v, 3, 256, "sides")).map_err(at)?,
            "crease" => crease = words.some::<1>("crease, in degrees").map_err(at)?[0],
            "paint" => {
                let paint = reader.new_paint(&mut words).map_err(at)?;
                if reader.paints.iter().any(|p| p.name == paint.name) {
                    return Err(at(format!("there is a paint \"{}\" already", paint.name)));
                }
                reader.paints.push(paint);
            }
            "define" => {
                let name = words.word().filter(|n| can_name(n)).ok_or_else(|| at("a name of its own is wanted".into()))?;
                if line.under.is_empty() {
                    return Err(at("nothing is set in under it".into()));
                }
                if reader.shapes.insert(name.into(), line).is_some() {
                    return Err(at(format!("there is a \"{name}\" already")));
                }
            }
            "part" => {
                let name = words.word().ok_or_else(|| at("a part wants a name and a paint".into()))?.to_string();
                if pieces.iter().any(|p| p.name == name) {
                    return Err(at(format!("there is a part \"{name}\" already")));
                }
                let paint = reader.paint(words.word()).map_err(at)?;
                let (mut pivot, mut turns) = (DVec3::ZERO, None);
                while let Some(word) = words.word() {
                    match word {
                        "pivot" => {
                            // up to `turns`, which is no number
                            let mut found = [0.0; 3];
                            for v in &mut found {
                                *v = sum(words.word().ok_or_else(|| at("pivot: 3 numbers are wanted".into()))?, &scope).map_err(at)?;
                            }
                            pivot = found.into();
                        }
                        "turns" => {
                            let about = axis(words.word()).map_err(at)?;
                            let [from, to] = words.some::<2>("turns: an axis, and from how many degrees to how many").map_err(at)?;
                            if !(from <= 0.0 && to >= 0.0 && from < to) {
                                return Err(at(format!("it is made shut, at 0 degrees, and {from} to {to} leaves that out")));
                            }
                            turns = Some((about, [from, to]));
                        }
                        _ => return Err(at(format!("a part has no \"{word}\"{}", meant(word, ["pivot", "turns"].into_iter())))),
                    }
                }
                let mut solid = reader.block(&line.under, &names, line.number)?;
                solid.0.iter_mut().filter(|f| f.paint == NONE).for_each(|f| f.paint = paint);
                pieces.push(Piece { name, line: line.number, pivot, turns, solid });
            }
            _ => {
                let inside = SHAPES.contains(&first) || ["cut", "keep", "group", "repeat"].contains(&first);
                let said = if inside { " belongs in a part: set it in under one".into() } else { format!(" is not understood{}", meant(first, ["let", "sides", "crease", "paint", "define", "part"].into_iter())) };
                return Err(at(format!("\"{first}\"{said}")));
            }
        }
    }
    if pieces.is_empty() {
        return Err((text.lines().count().max(1), "it has no part".into()));
    }
    Ok(Model { pieces, paints: reader.paints, crease })
}
