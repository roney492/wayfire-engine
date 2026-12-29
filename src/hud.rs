//! What a game writes over the picture: text, flat rectangles and pictures, said again each step, and
//! the pass that draws them. Places and sizes are on a screen 720 units high, so a layout holds at any
//! window size, and letters are cut at the number of pixels they are shown at.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;

use ab_glyph::{Font, FontRef, Glyph, GlyphId, ScaleFont, point};
use image::RgbaImage;
use rapier3d::glamx::Vec2;

use crate::World;
use crate::world::Print;

/// Fira Sans Medium, under the SIL Open Font License in `font/OFL.txt`.
const FONT: &[u8] = include_bytes!("font/FiraSans-Medium.ttf");
/// The widest picture of a line that every graphics card takes.
const WIDEST: u32 = 8192;

pub(crate) struct Hud {
    /// The screen's size in units.
    pub(crate) screen: Vec2,
    /// What has been drawn since the last step, the first underneath.
    pub(crate) draws: Vec<Draw>,
    /// The game's pictures, by their names.
    images: BTreeMap<String, Arc<RgbaImage>>,
    /// The game's fonts, by their names: the files of each, the first that has a letter drawing it.
    fonts: Vec<(String, Vec<Face>)>,
    /// The one text is written in now, counted from one; 0 is the built-in one.
    font: usize,
    /// What is drawn shows only inside this box, while there is one.
    pub(crate) clip: Option<(Vec2, Vec2)>,
    /// The boxes that lines in the game's fonts take, which are asked for every step.
    sizes: RefCell<HashMap<(String, u32, usize), Vec2>>,
}

impl Hud {
    /// The files of a font of the game's, as a `Draw` counts them; none for the built-in one.
    fn faces(&self, font: usize) -> Option<&[Face]> {
        self.fonts.get(font.checked_sub(1)?).map(|f| f.1.as_slice())
    }

    pub(crate) fn print(&self, print: &mut Print) {
        for d in &self.draws {
            print.floats(&[d.at.x, d.at.y, d.size.x, d.size.y, d.radius, d.edge]);
            print.floats(&d.color);
            if let Some((text, size)) = &d.text {
                print.text(text);
                print.floats(&[*size]);
            }
            if let Some((name, _)) = &d.picture {
                print.text(name);
                print.floats(&d.part);
            }
        }
    }

    /// Make all that is drawn so much less solid: 1 leaves it as it is, 0 is unseen.
    pub(crate) fn fade(&mut self, solid: f32) {
        for draw in &mut self.draws {
            draw.color[3] *= solid;
            draw.to[3] *= solid;
        }
    }
}

impl Default for Hud {
    fn default() -> Hud {
        Hud { screen: screen_of(16, 9), draws: Vec::new(), images: BTreeMap::new(), fonts: Vec::new(), font: 0, clip: None, sizes: Default::default() }
    }
}

pub(crate) struct Draw {
    at: Vec2,
    size: Vec2,
    color: [f32; 4],
    /// How round the corners are, and how wide the edge; an edge of 0 fills the box.
    radius: f32,
    edge: f32,
    /// The words and their size; none is a flat rectangle.
    text: Option<(String, f32)>,
    /// Drawn over the box, its colours times the box's, with the name the game gave it (none for
    /// the splash's).
    picture: Option<(String, Arc<RgbaImage>)>,
    /// What of the picture is shown: from its left and top, and how much, as shares of it.
    part: [f32; 4],
    /// The font of its words, as `Hud::font` counts them, and how far their ink is spread, for an outline.
    font: usize,
    spread: f32,
    /// The colour it shades into, toward its bottom or with `across` its right; its own for none.
    to: [f32; 4],
    across: bool,
    /// Radians it is turned about its middle, clockwise.
    turn: f32,
    /// How far in from its edge it fades, as a shadow does; 0 is a sharp edge.
    soft: f32,
    clip: Option<(Vec2, Vec2)>,
}

impl Draw {
    /// A filled box of one colour, with sharp corners.
    fn flat(at: Vec2, size: Vec2, color: [f32; 4]) -> Draw {
        Draw { at, size, color, radius: 0.0, edge: 0.0, text: None, picture: None, part: WHOLE, font: 0, spread: 0.0, to: color, across: false, turn: 0.0, soft: 0.0, clip: None }
    }
}

const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// A font file, as what draws its letters and what sets them takes it.
struct Face {
    outline: FontRef<'static>,
    shaper: rustybuzz::Face<'static>,
}

impl Face {
    fn new(bytes: &'static [u8]) -> Option<Face> {
        Some(Face { outline: FontRef::try_from_slice(bytes).ok()?, shaper: rustybuzz::Face::from_slice(bytes, 0)? })
    }
}

/// A glyph where it is drawn, the file it is from, and the letter it stands for where that is one
/// the engine draws itself.
struct Set {
    face: usize,
    glyph: Glyph,
    own: Option<char>,
}

/// Letters no font here has, which `cut` draws.
const DRAWN: [char; 2] = ['♥', '★'];

/// A text set in a game's font: each run of it by the first file that has its letters, shaped as its
/// script wants (Devanagari's joined and reordered letters, kerning), a new line after each `\n`.
/// Gives the glyphs along their baselines and the box they take; `size` is the em.
// ponytail: left to right only; a right-to-left script wants its lines reordered (unicode-bidi)
fn set(faces: &[Face], text: &str, size: f32) -> (Vec<Set>, Vec2) {
    let has = |face: &Face, c: char| face.shaper.glyph_index(c).is_some();
    // the file each letter is set in: the one before it where that has it, so that a space or a
    // mark stays with its word
    let mut runs: Vec<(usize, usize, usize)> = Vec::new();
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        if c == '\n' || c == '\r' {
            runs.push((usize::MAX, at, end));
            continue;
        }
        let before = runs.last().map(|r| r.0).filter(|&f| f != usize::MAX);
        let face = match before {
            Some(f) if has(&faces[f], c) => f,
            _ => faces.iter().position(|f| has(f, c)).or(before).unwrap_or(0),
        };
        match runs.last_mut() {
            Some(run) if run.0 == face => run.2 = end,
            _ => runs.push((face, at, end)),
        }
    }
    let scaled = |f: usize| {
        let font = &faces[f].outline;
        font.as_scaled(size * font.height_unscaled() / font.units_per_em().unwrap_or(1000.0))
    };
    // a line is as tall as the tallest file in the text
    let used = || runs.iter().map(|r| r.0).filter(|&f| f != usize::MAX).chain([0]);
    let most = |of: fn(&ab_glyph::PxScaleFont<&FontRef<'static>>) -> f32| used().map(|f| of(&scaled(f))).fold(0.0, f32::max);
    let (ascent, height, gap) = (most(|s| s.ascent()), most(|s| s.height()), most(|s| s.line_gap()));
    let (mut x, mut y, mut wide) = (0.0f32, 0.0f32, 0.0f32);
    let mut glyphs = Vec::new();
    for (face, from, to) in runs {
        if face == usize::MAX {
            if text.as_bytes()[from] == b'\n' {
                (x, y) = (0.0, y + height + gap);
            }
            continue;
        }
        let run = &text[from..to];
        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(run);
        buffer.guess_segment_properties();
        let shaped = rustybuzz::shape(&faces[face].shaper, &[], buffer);
        let unit = size / faces[face].shaper.units_per_em() as f32;
        let scale = scaled(face).scale();
        for (info, by) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
            let at = point(x + by.x_offset as f32 * unit, y + ascent - by.y_offset as f32 * unit);
            let own = run[info.cluster as usize..].chars().next().filter(|c| DRAWN.contains(c));
            glyphs.push(Set { face, glyph: GlyphId(info.glyph_id as u16).with_scale_and_position(scale, at), own });
            x += by.x_advance as f32 * unit;
            wide = wide.max(x);
        }
    }
    (glyphs, Vec2::new(wide, y + height))
}

/// The screen of a window of this shape.
pub(crate) fn screen_of(width: u32, height: u32) -> Vec2 {
    Vec2::new(720.0 * width as f32 / height as f32, 720.0)
}

/// How the screen sits in a picture of this many pixels: pixels to a unit, and where its left top
/// corner goes. A picture of another shape has it whole, in the middle.
fn fit(screen: Vec2, (width, height): (u32, u32)) -> (f32, Vec2) {
    let pixels = Vec2::new(width as f32, height as f32);
    let scale = (pixels / screen).min_element();
    (scale, ((pixels - screen * scale) * 0.5).round())
}

/// The place on the screen under a pixel of the window.
pub(crate) fn on_screen(screen: Vec2, size: (u32, u32), pixel: Vec2) -> Vec2 {
    let (scale, corner) = fit(screen, size);
    (pixel - corner) / scale
}

pub(crate) fn font() -> FontRef<'static> {
    FontRef::try_from_slice(FONT).expect("the built-in font")
}

/// The letters of a text along their baselines, a new one after each `\n`, and the box they take.
/// `size` is the em, as on the web; ab_glyph sizes a font by its full height.
fn line(font: &FontRef, text: &str, size: f32) -> (Vec<Glyph>, Vec2) {
    let scaled = font.as_scaled(size * font.height_unscaled() / font.units_per_em().unwrap_or(1000.0));
    let (mut x, mut y, mut wide, mut last) = (0.0, 0.0, 0.0f32, None);
    let glyphs = text
        .chars()
        .filter_map(|c| {
            if c == '\n' {
                (x, y, last) = (0.0, y + scaled.height() + scaled.line_gap(), None);
            }
            if c == '\n' || c == '\r' {
                return None;
            }
            let id = scaled.glyph_id(c);
            x += last.map_or(0.0, |before| scaled.kern(before, id));
            let glyph = id.with_scale_and_position(scaled.scale(), point(x, y + scaled.ascent()));
            x += scaled.h_advance(id);
            wide = wide.max(x);
            last = Some(id);
            Some(glyph)
        })
        .collect();
    (glyphs, Vec2::new(wide, y + scaled.height()))
}

/// A heart, which the font lacks, standing on the baseline at `from` in the `room` its letter takes:
/// the curve (x² + y² - 1)³ = x²y³, filled, four by four points to a pixel.
fn heart(cover: &mut [u8], width: u32, from: (f32, f32), room: f32, px: f32) {
    // as wide as the room but for a little at each side; the curve is 2.28 wide and 2.24 high
    let unit = (room * 0.9).min(px * 0.75) / 2.28;
    let (middle, centre) = (from.0 + room * 0.5, from.1 - unit * 1.0);
    let height = cover.len() as u32 / width;
    for y in (centre - 1.3 * unit).max(0.0) as u32..((centre + 1.1 * unit).ceil() as u32).min(height) {
        for x in (middle - 1.2 * unit).max(0.0) as u32..((middle + 1.2 * unit).ceil() as u32).min(width) {
            let inside = (0..16).filter(|i| {
                let u = (x as f32 + (i % 4) as f32 * 0.25 + 0.125 - middle) / unit;
                let v = (centre - (y as f32 + (i / 4) as f32 * 0.25 + 0.125)) / unit;
                (u * u + v * v - 1.0).powi(3) <= u * u * v * v * v
            });
            let at = &mut cover[(y * width + x) as usize];
            *at = at.saturating_add((inside.count() * 255 / 16) as u8);
        }
    }
}

/// A five-pointed star, drawn as the heart is.
fn star(cover: &mut [u8], width: u32, from: (f32, f32), room: f32, px: f32) {
    let unit = (room * 0.5).min(px * 0.4);
    let (middle, centre) = (from.0 + room * 0.5, from.1 - px * 0.36);
    let height = cover.len() as u32 / width;
    // inside when it is nearer the middle than the star's edge is, the way it lies from there
    let inside = |u: f32, v: f32| {
        let turn = v.atan2(u) + std::f32::consts::FRAC_PI_2;
        let fifth = std::f32::consts::TAU / 5.0;
        let off = fifth * 0.5 - (turn.rem_euclid(fifth) - fifth * 0.5).abs();
        // the edge runs from a point at 1, straight up, to a notch at 0.382 a tenth of a turn on
        let edge = 0.382 * (fifth * 0.5).sin() / ((fifth * 0.5 - off).sin() * 0.382 + off.sin());
        u.hypot(v) <= edge
    };
    for y in (centre - unit).max(0.0) as u32..((centre + unit).ceil() as u32).min(height) {
        for x in (middle - unit).max(0.0) as u32..((middle + unit).ceil() as u32).min(width) {
            let within = (0..16).filter(|i| {
                let u = (x as f32 + (i % 4) as f32 * 0.25 + 0.125 - middle) / unit;
                let v = (y as f32 + (i / 4) as f32 * 0.25 + 0.125 - centre) / unit;
                inside(u, v)
            });
            let at = &mut cover[(y * width + x) as usize];
            *at = at.saturating_add((within.count() * 255 / 16) as u8);
        }
    }
}

/// `cut` for a text in a game's font, its ink spread `spread` pixels all round for an outline.
fn cut_set(faces: &[Face], text: &str, px: f32, spread: f32) -> (Vec<u8>, u32, u32, u32) {
    let (glyphs, size) = set(faces, text, px);
    let pad = (px / 8.0).ceil() as u32 + 1 + spread.ceil() as u32;
    let width = (size.x.ceil() as u32 + 2 * pad).min(WIDEST);
    let height = (size.y.ceil() as u32 + 2 * pad).min(WIDEST);
    let mut cover = vec![0u8; (width * height) as usize];
    for Set { face, mut glyph, own } in glyphs {
        glyph.position.x += pad as f32;
        glyph.position.y += pad as f32;
        let font = &faces[face].outline;
        if let Some(letter) = own {
            let room = font.as_scaled(glyph.scale).h_advance(glyph.id);
            let draw = if letter == '★' { star } else { heart };
            draw(&mut cover, width, (glyph.position.x, glyph.position.y), room, px);
            continue;
        }
        let Some(outline) = font.outline_glyph(glyph) else { continue };
        let from = outline.px_bounds().min;
        outline.draw(|x, y, share| {
            let (x, y) = (from.x as i32 + x as i32, from.y as i32 + y as i32);
            if (0..width as i32).contains(&x) && (0..height as i32).contains(&y) {
                let at = &mut cover[(y as u32 * width + x as u32) as usize];
                *at = at.saturating_add((share.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            }
        });
    }
    if spread > 0.0 {
        cover = spread_out(&cover, width, spread);
    }
    (cover, width, height, pad)
}

/// Ink that reaches `by` pixels further all round, with a soft edge: an outline's shape.
fn spread_out(cover: &[u8], width: u32, by: f32) -> Vec<u8> {
    let (width, height) = (width as i32, cover.len() as i32 / width as i32);
    let reach = by.ceil() as i32;
    let mut out = vec![0u8; cover.len()];
    for (at, &ink) in cover.iter().enumerate().filter(|(_, ink)| **ink > 0) {
        let (x, y) = (at as i32 % width, at as i32 / width);
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                let (to_x, to_y) = (x + dx, y + dy);
                let share = (by + 0.5 - ((dx * dx + dy * dy) as f32).sqrt()).clamp(0.0, 1.0);
                if share > 0.0 && (0..width).contains(&to_x) && (0..height).contains(&to_y) {
                    let to = &mut out[(to_y * width + to_x) as usize];
                    *to = (*to).max((ink as f32 * share) as u8);
                }
            }
        }
    }
    out
}

/// How much of each pixel the letters of a line cover, `px` pixels to the em, with `pad` pixels to
/// spare all round for letters that lean out of their box. Gives the pixels, width, height and pad.
fn cut(text: &str, px: f32) -> (Vec<u8>, u32, u32, u32) {
    let font = font();
    let (glyphs, size) = line(&font, text, px);
    let pad = (px / 8.0).ceil() as u32 + 1;
    let width = (size.x.ceil() as u32 + 2 * pad).min(WIDEST);
    let height = (size.y.ceil() as u32 + 2 * pad).min(WIDEST);
    let mut cover = vec![0u8; (width * height) as usize];
    let letters = text.chars().filter(|&c| c != '\n' && c != '\r');
    for (letter, mut glyph) in letters.zip(glyphs) {
        glyph.position.x += pad as f32;
        glyph.position.y += pad as f32;
        if DRAWN.contains(&letter) {
            let room = font.as_scaled(glyph.scale).h_advance(glyph.id);
            let draw = if letter == '★' { star } else { heart };
            draw(&mut cover, width, (glyph.position.x, glyph.position.y), room, px);
            continue;
        }
        let Some(outline) = font.outline_glyph(glyph) else { continue };
        let from = outline.px_bounds().min;
        outline.draw(|x, y, share| {
            let (x, y) = (from.x as i32 + x as i32, from.y as i32 + y as i32);
            if (0..width as i32).contains(&x) && (0..height as i32).contains(&y) {
                let at = &mut cover[(y as u32 * width + x as u32) as usize];
                *at = at.saturating_add((share.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
            }
        });
    }
    (cover, width, height, pad)
}

impl World {
    /// The size of the screen the game writes on: 720 high, and as wide as the window's shape makes
    /// it (1280 in a script).
    pub fn screen(&self) -> Vec2 {
        self.hud.screen
    }

    /// A flat rectangle over the picture, its left top corner at `at`, until the next step. `color`
    /// is red, green, blue and how solid it is, each 0 to 1. What is drawn later is on top.
    pub fn draw_rect(&mut self, at: Vec2, size: Vec2, color: [f32; 4]) {
        self.draw_round_rect(at, size, 0.0, color);
    }

    /// A rectangle with its corners rounded by `radius`; half its height or more makes a pill, and
    /// a square that round a disc.
    pub fn draw_round_rect(&mut self, at: Vec2, size: Vec2, radius: f32, color: [f32; 4]) {
        self.put(Draw { radius, ..Draw::flat(at, size, color) });
    }

    /// What is asked for, in the font and the box that hold now.
    fn put(&mut self, draw: Draw) {
        self.hud.draws.push(Draw { font: self.hud.font, clip: self.hud.clip, ..draw });
    }

    /// Such a rectangle that shades from one colour at its top to another at its bottom, or with
    /// `across` from its left to its right.
    pub fn draw_gradient(&mut self, at: Vec2, size: Vec2, radius: f32, from: [f32; 4], to: [f32; 4], across: bool) {
        self.put(Draw { radius, to, across, ..Draw::flat(at, size, from) });
    }

    /// The soft shadow of such a rectangle: `color` under all of it, fading out over `blur` units
    /// past its edge. Draw it first, a little lower than what casts it.
    pub fn draw_shadow(&mut self, at: Vec2, size: Vec2, radius: f32, blur: f32, color: [f32; 4]) {
        let blur = blur.max(0.0);
        self.put(Draw { radius: radius + blur, soft: 2.0 * blur, ..Draw::flat(at - blur, size + 2.0 * blur, color) });
    }

    /// From now until `None` is given, what is drawn shows only inside this box, its left top corner
    /// and its size: a list that scrolls is drawn so, whole, and cut off at its frame.
    pub fn clip_to(&mut self, clip: Option<(Vec2, Vec2)>) {
        self.hud.clip = clip;
    }

    /// Name a font of the game's own, from TrueType or OpenType files: a letter is drawn by the first
    /// of them that has it, and by the built-in font where none has, so a font of Latin letters and
    /// one of another script make one font. Its text is shaped as its script wants.
    pub fn add_font(&mut self, name: &str, files: &[&Path]) {
        let mut faces = Vec::new();
        for file in files {
            // ponytail: a font is kept for as long as the game runs
            let read = std::fs::read(file).map_err(|e| e.to_string()).and_then(|bytes| {
                Face::new(Box::leak(bytes.into_boxed_slice())).ok_or_else(|| "it is not a font this can read".to_string())
            });
            match read {
                Ok(face) => faces.push(face),
                Err(e) => self.mistake(format!("add_font {name}: {}: {e}", file.display())),
            }
        }
        faces.extend(Face::new(FONT));
        self.hud.sizes.borrow_mut().clear();
        match self.hud.fonts.iter_mut().find(|f| f.0 == name) {
            Some(font) => font.1 = faces,
            None => self.hud.fonts.push((name.into(), faces)),
        }
    }

    /// Write in a font `add_font` named, from now on: `draw_text`, `text_size` and the labels of
    /// buttons. An empty name is the built-in font, as at the start.
    pub fn set_font(&mut self, name: &str) {
        match self.hud.fonts.iter().position(|f| f.0 == name) {
            Some(at) => self.hud.font = at + 1,
            None if name.is_empty() => self.hud.font = 0,
            None => self.mistake(format!("set_font: no font named {name} (add_font names one)")),
        }
    }

    /// `text` with new lines put in at its spaces, so that at `size` no line is wider than `width`
    /// where a word alone is not. Lines it has already are kept.
    pub fn wrap_text(&self, text: &str, size: f32, width: f32) -> String {
        let mut out = String::new();
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                out.push('\n');
            }
            let mut from = out.len();
            for word in line.split(' ') {
                if out.len() > from {
                    let longer = format!("{} {word}", &out[from..]);
                    if self.text_size(&longer, size).x > width {
                        out.push('\n');
                        from = out.len();
                    } else {
                        out.push(' ');
                    }
                }
                out.push_str(word);
            }
        }
        out
    }

    /// `draw_text` with an edge of another colour, `width` units wide, round every letter.
    pub fn draw_text_outlined(&mut self, text: &str, at: Vec2, size: f32, color: [f32; 4], width: f32, outline: [f32; 4]) {
        let taken = self.text_size(text, size);
        // (the built-in font's letters are set by the same means as a game's own, for this)
        self.put(Draw { text: Some((text.into(), size)), spread: width.max(0.0), ..Draw::flat(at, taken, outline) });
        self.draw_text(text, at, size, color);
    }

    /// The named picture `size` big with its middle at `centre`, turned by `turn` radians clockwise
    /// about that: a spinner, a needle, something that wobbles or pops.
    pub fn draw_image_turned(&mut self, name: &str, centre: Vec2, size: Vec2, turn: f32, color: [f32; 4]) {
        let before = self.hud.draws.len();
        self.draw_image(name, centre - size * 0.5, size, color);
        if let Some(draw) = self.hud.draws.get_mut(before) {
            draw.turn = turn;
        }
    }

    /// Just the edge of such a rectangle, `width` wide and inside it.
    pub fn draw_border(&mut self, at: Vec2, size: Vec2, radius: f32, width: f32, color: [f32; 4]) {
        if width > 0.0 {
            self.put(Draw { radius, edge: width, ..Draw::flat(at, size, color) });
        }
    }

    /// A line of text, its left top corner at `at` and `size` units to the em, until the next step.
    pub fn draw_text(&mut self, text: &str, at: Vec2, size: f32, color: [f32; 4]) {
        let taken = self.text_size(text, size);
        self.put(Draw { text: Some((text.into(), size)), ..Draw::flat(at, taken, color) });
    }

    /// Name a picture from a PNG or JPEG file, to draw over the game with `draw_image`: an icon, a
    /// crosshair, a title, a map. The same name again changes it.
    pub fn add_image(&mut self, name: &str, file: impl AsRef<Path>) {
        match image::open(file.as_ref()) {
            Ok(picture) => self.keep_image(name, picture.to_rgba8()),
            Err(e) => self.mistake(format!("add_image {name}: {}: {e}", file.as_ref().display())),
        }
    }

    /// The same from pixels made in code: `width` by `height` of red, green, blue and how solid,
    /// a byte each, row by row from the top.
    pub fn add_image_pixels(&mut self, name: &str, width: u32, height: u32, rgba: Vec<u8>) {
        let bytes = rgba.len();
        match RgbaImage::from_raw(width, height, rgba).filter(|p| p.as_raw().len() == bytes) {
            Some(picture) => self.keep_image(name, picture),
            None => self.mistake(format!("add_image_pixels {name}: {width}x{height} takes 4 bytes a pixel, not {bytes} in all")),
        }
    }

    fn keep_image(&mut self, name: &str, mut picture: RgbaImage) {
        let (width, height) = picture.dimensions();
        if width == 0 || height == 0 || width.max(height) > WIDEST {
            return self.mistake(format!("add_image {name}: {width}x{height} is not between 1 and {WIDEST} a side"));
        }
        // drawn larger than it is, its edges fade in their own colour
        crate::render::bleed(&mut picture);
        self.hud.images.insert(name.into(), Arc::new(picture));
    }

    /// The pixels of a picture, to keep its shape when drawing it.
    pub fn image_size(&self, name: &str) -> Option<Vec2> {
        self.hud.images.get(name).map(|p| Vec2::new(p.width() as f32, p.height() as f32))
    }

    /// The named picture stretched over the box, until the next step. `color` multiplies it:
    /// `[1.0; 4]` is as it is, less alpha fades it, and a white picture takes any colour.
    pub fn draw_image(&mut self, name: &str, at: Vec2, size: Vec2, color: [f32; 4]) {
        match self.hud.images.get(name) {
            Some(picture) => {
                let picture = Some((name.to_string(), picture.clone()));
                self.put(Draw { picture, ..Draw::flat(at, size, color) });
            }
            None => self.mistake(format!("draw_image: no image named {name} (add_image names one)")),
        }
    }

    /// Only a part of the named picture over the box: from `from` on and `share` of it, both 0 to 1
    /// across and down, with the box's corners rounded by `radius`. A map is moved and zoomed so.
    pub fn draw_image_part(&mut self, name: &str, (from, share): (Vec2, Vec2), at: Vec2, size: Vec2, radius: f32, color: [f32; 4]) {
        let before = self.hud.draws.len();
        self.draw_image(name, at, size, color);
        if let Some(draw) = self.hud.draws.get_mut(before) {
            (draw.part, draw.radius) = ([from.x, from.y, share.x, share.y], radius);
        }
    }

    /// The splash's own pictures, which are not the game's.
    pub(crate) fn draw_picture(&mut self, picture: Arc<RgbaImage>, at: Vec2, size: Vec2) {
        self.hud.draws.push(Draw { picture: Some((String::new(), picture)), ..Draw::flat(at, size, [1.0; 4]) });
    }

    /// The game's pictures that can be seen: where, how big and their names.
    pub(crate) fn images(&self) -> impl Iterator<Item = (Vec2, Vec2, &str)> {
        let screen = self.hud.screen;
        self.hud.draws.iter().filter_map(move |d| {
            let (name, _) = d.picture.as_ref()?;
            let inside = d.at.cmplt(screen).all() && (d.at + d.size).cmpgt(Vec2::ZERO).all();
            (inside && d.color[3] > 0.0 && d.size.cmpgt(Vec2::ZERO).all() && !name.is_empty())
                .then_some((d.at, d.size, name.as_str()))
        })
    }

    /// The width and height a line of text takes, to centre it or to draw a box round it.
    pub fn text_size(&self, text: &str, size: f32) -> Vec2 {
        let Some(faces) = self.hud.faces(self.hud.font) else { return line(&font(), text, size).1 };
        let mut sizes = self.hud.sizes.borrow_mut();
        // ponytail: forgotten all at once when there are many, as a game with a counter has
        if sizes.len() > 4096 {
            sizes.clear();
        }
        *sizes.entry((text.into(), size.to_bits(), self.hud.font)).or_insert_with(|| set(faces, text, size).1)
    }

    /// The lines of text that can be seen: where, how big and what they say.
    pub(crate) fn texts(&self) -> impl Iterator<Item = (Vec2, f32, &str)> {
        let screen = self.hud.screen;
        self.hud.draws.iter().filter_map(move |d| {
            let (text, size) = d.text.as_ref()?;
            let inside = d.at.cmplt(screen).all() && (d.at + d.size).cmpgt(Vec2::ZERO).all();
            // (an outline is not the text a second time)
            (inside && d.spread == 0.0 && d.color[3] > 0.0 && !text.trim().is_empty()).then_some((d.at, *size, text.as_str()))
        })
    }
}

/// A line's picture on the card.
struct Line {
    cover: wgpu::BindGroup,
    size: Vec2,
    pad: f32,
}

pub(crate) struct Painter {
    /// A picture is painted on as this: without sRGB where that can be, so that see-through colours
    /// mix as they do in a paint program or on a web page.
    pub(crate) format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    /// One covered pixel, for rectangles.
    solid: wgpu::BindGroup,
    /// The lines of the last picture, by their words and pixels to the em.
    lines: HashMap<(String, u32, usize, u32), Line>,
    /// Its pictures, by where they are kept, which holding them keeps as theirs.
    pictures: HashMap<usize, (Arc<RgbaImage>, wgpu::BindGroup)>,
    smp: wgpu::Sampler,
}

/// Texels ready to draw with: one byte each of how much is covered, or a picture's colours, which
/// have ever smaller copies too, so that an icon drawn small does not sparkle.
fn sheet(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipeline: &wgpu::RenderPipeline,
    smp: &wgpu::Sampler,
    format: wgpu::TextureFormat,
    texels: &[u8],
    (width, height): (u32, u32),
) -> wgpu::BindGroup {
    let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
    let coloured = texels.len() == 4 * (width * height) as usize;
    let levels = if coloured { width.max(height).ilog2() + 1 } else { 1 };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(crate::cost::PICTURE),
        size,
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let row = texels.len() as u32 / height;
    let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None };
    queue.write_texture(texture.as_image_copy(), texels, layout, size);
    let mut smaller = coloured.then(|| RgbaImage::from_raw(width, height, texels.to_vec())).flatten();
    for level in 1..levels {
        let Some(picture) = &mut smaller else { break };
        *picture = crate::render::halved(picture);
        let (width, height) = picture.dimensions();
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * width), rows_per_image: None };
        let to = wgpu::TexelCopyTextureInfo { mip_level: level, ..texture.as_image_copy() };
        queue.write_texture(to, picture, layout, wgpu::Extent3d { width, height, depth_or_array_layers: 1 });
    }
    let view = texture.create_view(&Default::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(smp) },
        ],
    })
}

pub(crate) fn linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

impl Painter {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Painter {
        let shader = device.create_shader_module(wgpu::include_wgsl!("hud.wgsl"));
        let per_box = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<[f32; 24]>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &per_box,
                })],
            },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let smp = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let solid = sheet(device, queue, &pipeline, &smp, wgpu::TextureFormat::R8Unorm, &[255], (1, 1));
        Painter { format, pipeline, solid, lines: HashMap::new(), pictures: HashMap::new(), smp }
    }

    /// Draw what the game asked for over a finished picture, which must allow a view as `format`.
    pub(crate) fn paint(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, hud: &Hud, on: &wgpu::Texture) {
        let size = (on.width(), on.height());
        let (scale, corner) = fit(hud.screen, size);
        let pixels = Vec2::new(size.0 as f32, size.1 as f32);
        let mut before = std::mem::take(&mut self.lines);
        let mut shown = std::mem::take(&mut self.pictures);
        // painting without sRGB takes a picture's bytes as they are
        let colours = if self.format.remove_srgb_suffix() != self.format {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        let (mut boxes, mut covers) = (Vec::<[f32; 24]>::new(), Vec::new());
        // the pixels each is cut off at: left, top, width and height
        let whole = [0, 0, size.0, size.1];
        let mut clips = Vec::new();
        // the built-in font's files, for an outline of its letters
        let built_in: Vec<Face> = Face::new(FONT).into_iter().collect();
        for draw in &hud.draws {
            let at = corner + draw.at * scale;
            // whole pixels, so that edges are sharp and letters are not smeared over two
            let (from, extent, cover) = match &draw.text {
                None => {
                    if !draw.size.cmpgt(Vec2::ZERO).all() {
                        continue;
                    }
                    let extent = ((at + draw.size * scale).round() - at.round()).max(Vec2::ONE);
                    let bound = match &draw.picture {
                        None => self.solid.clone(),
                        Some((_, picture)) => {
                            let key = Arc::as_ptr(picture) as usize;
                            let held = self.pictures.entry(key).or_insert_with(|| {
                                shown.remove(&key).unwrap_or_else(|| {
                                    let size = picture.dimensions();
                                    let bound = sheet(device, queue, &self.pipeline, &self.smp, colours, picture, size);
                                    (picture.clone(), bound)
                                })
                            });
                            held.1.clone()
                        }
                    };
                    (at.round(), extent, bound)
                }
                Some((text, em)) => {
                    let px = (em * scale).min(512.0);
                    if text.is_empty() || !(px >= 1.0) {
                        continue;
                    }
                    let spread = (draw.spread * scale).min(64.0);
                    let key = (text.clone(), px.to_bits(), draw.font, spread.to_bits());
                    let line = self.lines.entry(key.clone()).or_insert_with(|| {
                        before.remove(&key).unwrap_or_else(|| {
                            let (cover, width, height, pad) = match hud.faces(draw.font) {
                                Some(faces) => cut_set(faces, text, px, spread),
                                None if spread > 0.0 => cut_set(&built_in, text, px, spread),
                                None => cut(text, px),
                            };
                            let r8 = wgpu::TextureFormat::R8Unorm;
                            let cover = sheet(device, queue, &self.pipeline, &self.smp, r8, &cover, (width, height));
                            Line { cover, size: Vec2::new(width as f32, height as f32), pad: pad as f32 }
                        })
                    });
                    (at.round() - line.pad, line.size, line.cover.clone())
                }
            };
            let shown = |[r, g, b, a]: [f32; 4]| {
                let [r, g, b] = if self.format.remove_srgb_suffix() != self.format { [r, g, b].map(linear) } else { [r, g, b] };
                [r, g, b, a]
            };
            let ([r, g, b, a], [r2, g2, b2, a2]) = (shown(draw.color), shown(draw.to));
            let low = from / pixels * 2.0 - 1.0;
            let span = extent / pixels * 2.0;
            // the corners and the edge in pixels, for the shader; letters have neither
            let radius = (draw.radius * scale).min(extent.min_element() * 0.5).max(0.0);
            // an edge below 0 tells the shader it is a picture
            let edge = match draw.edge {
                _ if draw.picture.is_some() => -1.0,
                e if e > 0.0 => (e * scale).max(1.0),
                _ => 0.0,
            };
            let [left, top, wide, high] = draw.part;
            let (soft, across) = (draw.soft * scale, f32::from(u8::from(draw.across)));
            boxes.push([
                low.x, -low.y, span.x, -span.y, r, g, b, a, extent.x, extent.y, radius, edge, left, top, wide, high, r2, g2, b2, a2,
                draw.turn, soft, across, 0.0,
            ]);
            covers.push(cover);
            clips.push(draw.clip.map_or(whole, |(at, size)| {
                let low = (corner + at * scale).round().clamp(Vec2::ZERO, pixels);
                let high = (corner + (at + size) * scale).round().clamp(low, pixels);
                [low.x as u32, low.y as u32, (high.x - low.x) as u32, (high.y - low.y) as u32]
            }));
        }
        if boxes.is_empty() {
            return;
        }
        let places = crate::render::filled(device, queue, bytemuck::cast_slice(&boxes), wgpu::BufferUsages::VERTEX);
        let view = on.create_view(&wgpu::TextureViewDescriptor { format: Some(self.format), ..Default::default() });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_vertex_buffer(0, places.slice(..));
            let mut cut_at = whole;
            for (i, (cover, clip)) in covers.iter().zip(clips).enumerate() {
                if clip[2] == 0 || clip[3] == 0 {
                    continue;
                }
                if clip != cut_at {
                    pass.set_scissor_rect(clip[0], clip[1], clip[2], clip[3]);
                    cut_at = clip;
                }
                pass.set_bind_group(0, cover, &[]);
                pass.draw(0..4, i as u32..i as u32 + 1);
            }
        }
        queue.submit([encoder.finish()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Input, run_script};

    const WHITE: [f32; 4] = [1.0; 4];

    #[test]
    fn letters_are_smooth_and_cut_at_their_size() {
        let (small, width, height, pad) = cut("Health 100", 24.0);
        assert_eq!(small.len(), (width * height) as usize);
        let soft = small.iter().filter(|&&v| v > 20 && v < 235).count();
        let full = small.iter().filter(|&&v| v == 255).count();
        assert!(full > 100 && soft > 100, "edges are shades, not steps: {full} solid, {soft} soft");
        // the box asked for holds the picture, but for the room to spare
        let taken = World::new().text_size("Health 100", 24.0);
        assert!((width - 2 * pad) as f32 - taken.x < 1.0 && taken.y > 24.0 && taken.y < 36.0, "{taken}");
        // twice the size is cut anew with four times the ink, not stretched
        let (big, ..) = cut("Health 100", 48.0);
        let ink = |c: &[u8]| c.iter().map(|&v| v as f32).sum::<f32>();
        assert!((ink(&big) / ink(&small) - 4.0).abs() < 0.2);
        let big_soft = big.iter().filter(|&&v| v > 20 && v < 235).count();
        assert!(big_soft < 3 * soft, "soft edges grow with the outline, not the area: {soft} to {big_soft}");
        // arrows are in the font, and a letter it lacks shows as a box rather than nothing
        for c in ['\u{2190}', '\u{2192}', '\u{00d7}'] {
            assert_ne!(font().glyph_id(c).0, 0, "{c}");
        }
        assert_eq!(font().glyph_id('\u{25b6}').0, 0);
        assert!(cut("\u{25b6}", 24.0).0.iter().any(|&v| v > 0));
        // the heart it lacks is drawn: two rounds with a dip between them, and a point below
        let (ink, width, height, _) = cut("♥", 100.0);
        let rows: Vec<&[u8]> = ink.chunks(width as usize).take(height as usize).filter(|r| r.iter().any(|&v| v > 127)).collect();
        let runs = |row: &[u8]| row.chunk_by(|a, b| (*a > 127) == (*b > 127)).filter(|run| run[0] > 127).count();
        let wide = |row: &[u8]| row.iter().filter(|&&v| v > 127).count();
        assert!(runs(rows[0]) == 2 && runs(rows[rows.len() / 2]) == 1, "not a heart's top");
        assert!(wide(rows[rows.len() - 1]) * 4 < wide(rows[rows.len() / 2]), "not a heart's point");
    }

    #[test]
    fn what_is_written_is_kept_for_one_step_and_read_if_it_shows() {
        let mut world = World::new();
        assert_eq!(world.screen(), Vec2::new(1280.0, 720.0));
        world.draw_rect(Vec2::ZERO, world.screen(), [0.0, 0.0, 0.0, 0.5]);
        world.draw_text("New game", Vec2::new(100.0, 200.0), 30.0, WHITE);
        world.draw_text("slid off", Vec2::new(1280.0, 20.0), 30.0, WHITE);
        world.draw_text("above", Vec2::new(10.0, -60.0), 30.0, WHITE);
        world.draw_text("faded out", Vec2::new(100.0, 300.0), 30.0, [1.0, 1.0, 1.0, 0.0]);
        world.draw_text("half in", Vec2::new(-20.0, 20.0), 30.0, WHITE);
        let read: Vec<_> = world.texts().map(|(_, _, text)| text).collect();
        assert_eq!(read, ["New game", "half in"]);
        world.step(&Input::default());
        assert!(world.hud.draws.is_empty());

        // the pointer finds the same place whatever the window's size and shape
        for size in [(1280, 720), (3840, 2160), (800, 800), (3000, 720)] {
            let (scale, corner) = fit(world.screen(), size);
            let at = Vec2::new(640.0, 100.0);
            assert!(on_screen(world.screen(), size, corner + at * scale).distance(at) < 0.01, "{size:?}");
            let whole = corner.cmpge(Vec2::ZERO).all() && (corner + world.screen() * scale).x <= size.0 as f32 + 0.5;
            assert!(whole, "{size:?}: {corner} {scale}");
        }
        assert_eq!(screen_of(2560, 1080), Vec2::new(1706.6666, 720.0));
    }

    #[test]
    fn a_new_line_in_text_starts_a_new_line() {
        let world = World::new();
        let one = world.text_size("New game", 40.0);
        let two = world.text_size("New game\r\nNew", 40.0);
        assert_eq!(two.x, one.x, "as wide as the widest line");
        assert!(two.y > 1.9 * one.y, "{two} against {one}");
    }

    #[test]
    fn a_games_font_is_set_by_its_script_measured_and_wrapped() {
        let mut world = World::new();
        let built_in = world.text_size("Health 100", 24.0);
        world.add_font("own", &[]);
        world.set_font("own");
        let own = world.text_size("Health 100", 24.0);
        assert!((own.x / built_in.x - 1.0).abs() < 0.03 && own.y == built_in.y, "{own} against {built_in}");
        let two = world.text_size("one two", 30.0).x;
        assert_eq!(world.wrap_text("one two three four\nfive", 30.0, two + 1.0), "one two\nthree\nfour\nfive");
        assert_eq!(world.wrap_text("unbreakable", 30.0, 5.0), "unbreakable");
        // a star and a heart are drawn where no font has them
        let (ink, ..) = cut_set(world.hud.faces(1).unwrap(), "★♥", 60.0, 0.0);
        assert!(ink.iter().filter(|&&v| v == 255).count() > 600, "both are filled in");
        world.set_font("");
        assert_eq!(world.text_size("Health 100", 24.0), built_in);
        world.set_font("none such");
        world.add_font("gone", &[Path::new("no/such.ttf")]);
        assert_eq!(world.mistakes.len(), 2);

        // Devanagari, by a font of the system's where there is one: joined letters are one glyph, and
        // Latin beside them is still the built-in font's
        let system = ["C:/Windows/Fonts/Nirmala.ttc", "C:/Windows/Fonts/Nirmala.ttf", "/usr/share/fonts/truetype/noto/NotoSansDevanagari-Regular.ttf"];
        let Some(file) = system.iter().map(Path::new).find(|f| f.exists()) else { return };
        world.add_font("hindi", &[file]);
        assert!(world.mistakes.len() == 2, "{:?}", world.mistakes);
        let faces = world.hud.faces(3).unwrap();
        let (joined, _) = set(faces, "\u{0915}\u{094d}\u{0937}", 40.0);
        assert_eq!(joined.len(), 1, "ka, virama and ssa are one letter");
        let (word, size) = set(faces, "\u{0915}\u{093f}", 40.0);
        assert!(word.len() == 2 && word[0].glyph.position.x < word[1].glyph.position.x && size.x > 10.0);
        let i = faces[0].shaper.glyph_index('\u{093f}').unwrap().0;
        assert!(word[0].glyph.id.0 == i || word[1].glyph.id.0 != i, "the vowel sign written before its letter comes first");
    }

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_shade_a_shadow_a_cut_off_box_a_turned_picture_and_an_outline_are_drawn() {
        let mut world = four();
        world.on_step(|w| {
            let at = |x, y| Vec2::new(x, y);
            w.draw_rect(Vec2::ZERO, w.screen(), [1.0, 1.0, 1.0, 1.0]);
            w.draw_gradient(at(0.0, 0.0), at(200.0, 200.0), 0.0, [0.0, 0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 1.0], false);
            w.clip_to(Some((at(400.0, 0.0), at(100.0, 100.0))));
            w.draw_rect(at(400.0, 0.0), at(200.0, 200.0), [0.0, 0.0, 1.0, 1.0]);
            w.clip_to(None);
            w.draw_shadow(at(700.0, 100.0), at(100.0, 100.0), 10.0, 20.0, [0.0, 0.0, 0.0, 1.0]);
            w.draw_rect(at(900.0, 100.0), at(200.0, 200.0), [0.0, 0.0, 0.0, 1.0]);
            w.draw_image_turned("four", at(1000.0, 200.0), at(200.0, 200.0), std::f32::consts::FRAC_PI_2, WHITE);
            w.draw_text_outlined("HHHH", at(20.0, 400.0), 100.0, WHITE, 6.0, [0.0, 0.0, 0.0, 1.0]);
        });
        let file = "hud_more_test.png";
        assert_eq!(run_script(world, &format!("wait 1\nread\nexpect text \"HHHH\"\nshot {file} 1280x720")), 0);
        let picture = image::open(file).expect("the shot").to_rgba8();
        std::fs::remove_file(file).expect("the shot");
        let pixel = |x: u32, y: u32| picture.get_pixel(x, y).0;
        let (top, middle, bottom) = (pixel(100, 4)[0], pixel(100, 100)[0], pixel(100, 196)[0]);
        assert!(top < 12 && bottom > 243 && (100..160).contains(&middle), "black to red: {top} {middle} {bottom}");
        assert_eq!([pixel(450, 50), pixel(550, 50), pixel(450, 150)], [[0, 0, 255, 255], [255; 4], [255; 4]], "cut off at its box");
        let (under, edge, out, past) = (pixel(750, 150)[0], pixel(700, 150)[0], pixel(690, 150)[0], pixel(675, 150)[0]);
        assert!(under == 0 && (100..155).contains(&edge) && edge < out && out < 250 && past == 255, "{under} {edge} {out} {past}");
        // a quarter turn clockwise: blue has come up to the left, red gone over to the right, green down
        let close = |p: [u8; 4], to: [u8; 3]| p.iter().zip(to).all(|(a, b)| a.abs_diff(b) < 6);
        let turned = [(pixel(950, 150), [0, 0, 255]), (pixel(1050, 150), [255, 0, 0]), (pixel(1050, 250), [0, 255, 0])];
        assert!(turned.iter().all(|&(p, to)| close(p, to)), "{turned:?}");
        assert!(close(pixel(950, 250), [0, 0, 0]), "and its hole shows what is under");
        // letters white on white are seen by their edges
        let dark = (20..360).flat_map(|x| (400..520).map(move |y| (x, y))).filter(|&(x, y)| pixel(x, y)[0] < 40).count();
        assert!(dark > 2000, "{dark} dark pixels round the letters");
    }

    #[test]
    fn a_key_or_a_finger_let_go_is_told_for_one_step() {
        let mut world = World::new();
        let step = |w: &mut World| w.step(&Input::default());
        world.touch(1, Some(Vec2::new(300.0, 200.0)));
        step(&mut world);
        assert!(world.pressed("MouseLeft") && !world.released("MouseLeft"));
        step(&mut world);
        world.touch(1, None);
        step(&mut world);
        assert!(world.released("MouseLeft") && !world.held("MouseLeft"));
        step(&mut world);
        assert!(!world.released("MouseLeft"));
        // a tap that is over between two steps is pressed at one and let go at the next
        world.touch(2, Some(Vec2::ZERO));
        world.touch(2, None);
        step(&mut world);
        assert!(world.pressed("MouseLeft") && !world.released("MouseLeft"));
        step(&mut world);
        assert!(world.released("MouseLeft"));
        world.buzz(20);
        assert_eq!(world.value("buzzes"), Some(1.0));
    }

    /// Two squares by two: red, green, blue and nothing.
    fn four() -> World {
        let mut world = World::new();
        let rgba = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 255, 0]].concat();
        world.add_image_pixels("four", 2, 2, rgba);
        world
    }

    #[test]
    fn a_named_picture_is_drawn_read_and_expected_and_a_name_not_given_fails_the_run() {
        let mut world = four();
        assert_eq!(world.image_size("four"), Some(Vec2::new(2.0, 2.0)));
        world.on_step(|w| w.draw_image("four", Vec2::new(10.0, 10.0), Vec2::splat(64.0), WHITE));
        let script = "wait 1\nread\nexpect image \"four\"\nexpect no image \"coin\"";
        assert_eq!(run_script(world, script), 0);
        assert_eq!(run_script(four(), "wait 1\nexpect image \"four\""), 1, "not drawn");
        let mut wrong = four();
        wrong.on_step(|w| w.draw_image("five", Vec2::ZERO, Vec2::splat(8.0), WHITE));
        assert_eq!(run_script(wrong, "wait 1"), 1);
        let mut short = four();
        short.add_image_pixels("short", 4, 4, vec![0; 12]);
        short.add_image("gone", "no/such.png");
        assert_eq!(short.mistakes.len(), 2);
    }

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_picture_shows_its_colours_times_the_one_given_and_its_holes() {
        let mut world = four();
        world.on_step(|w| {
            w.draw_rect(Vec2::ZERO, Vec2::splat(400.0), [0.0, 0.0, 0.0, 1.0]);
            w.draw_image("four", Vec2::ZERO, Vec2::splat(200.0), WHITE);
            w.draw_image("four", Vec2::new(200.0, 0.0), Vec2::splat(200.0), [0.0, 1.0, 1.0, 1.0]);
        });
        let file = "image_shot_test.png";
        assert_eq!(run_script(world, &format!("wait 1\nshot {file} 1280x720")), 0);
        let picture = image::open(file).expect("the shot").to_rgba8();
        std::fs::remove_file(file).expect("the shot");
        let pixel = |x: u32, y: u32| picture.get_pixel(x, y).0;
        // the middles of the four quarters, away from where one shades into the next
        assert_eq!([pixel(40, 40), pixel(160, 40), pixel(40, 160)], [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]]);
        assert_eq!(pixel(160, 160), [0, 0, 0, 255], "where it has nothing, what is under shows");
        assert_eq!([pixel(240, 40), pixel(360, 40)], [[0, 0, 0, 255], [0, 255, 0, 255]], "red is taken out");
    }

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_part_of_a_picture_fills_the_box_with_its_corners_round() {
        let mut world = four();
        world.on_step(|w| {
            w.draw_rect(Vec2::ZERO, Vec2::splat(400.0), [0.0, 0.0, 0.0, 1.0]);
            // the right quarter: green over nothing
            let part = (Vec2::new(0.75, 0.0), Vec2::new(0.25, 1.0));
            w.draw_image_part("four", part, Vec2::ZERO, Vec2::splat(200.0), 60.0, WHITE);
        });
        let file = "image_part_test.png";
        assert_eq!(run_script(world, &format!("wait 1\nshot {file} 1280x720")), 0);
        let picture = image::open(file).expect("the shot").to_rgba8();
        std::fs::remove_file(file).expect("the shot");
        let pixel = |x: u32, y: u32| picture.get_pixel(x, y).0;
        assert_eq!([pixel(100, 20), pixel(180, 45)], [[0, 255, 0, 255]; 2]);
        assert_eq!([pixel(3, 3), pixel(100, 180)], [[0, 0, 0, 255]; 2], "round, and nothing below");
    }

    /// Through a script's `shot`, so the whole way from the game's calls to the saved picture.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn text_and_rectangles_are_in_the_picture() {
        let mut world = World::new();
        world.on_step(|w| {
            let at = |x, y| Vec2::new(x, y);
            w.draw_rect(at(0.0, 0.0), at(400.0, 200.0), [1.0, 1.0, 1.0, 1.0]);
            w.draw_rect(at(200.0, 0.0), at(200.0, 200.0), [0.0, 0.0, 0.0, 0.5]);
            w.draw_rect(at(0.0, 200.0), at(400.0, 200.0), [0.0, 0.0, 0.0, 1.0]);
            w.draw_rect(at(400.0, 0.0), at(200.0, 200.0), [0.8, 0.4, 0.2, 1.0]);
            // a disc, and the edge of a rounded box
            w.draw_round_rect(at(600.0, 200.0), at(200.0, 200.0), 100.0, [0.0, 0.0, 0.0, 1.0]);
            w.draw_border(at(800.0, 200.0), at(200.0, 200.0), 40.0, 20.0, [0.0, 0.0, 0.0, 1.0]);
            w.draw_text("HHHH", at(20.0, 240.0), 100.0, WHITE);
        });
        let file = "hud_shot_test.png";
        assert_eq!(run_script(world, &format!("wait 1\nshot {file} 640x360")), 0);
        let picture = image::open(file).expect("the shot").to_rgba8();
        std::fs::remove_file(file).expect("the shot");
        // half the units are pixels at 640x360
        let pixel = |x: u32, y: u32| picture.get_pixel(x / 2, y / 2).0;
        assert_eq!(pixel(100, 100), [255, 255, 255, 255]);
        assert_eq!(pixel(500, 100), [204, 102, 51, 255], "a colour is shown as it was given");
        let shade = pixel(300, 100)[0];
        assert!((126..=129).contains(&shade), "half black over white is mid grey, not {shade}");
        assert_eq!(pixel(10, 390), [0, 0, 0, 255]);
        let sky = |p: [u8; 4]| p[2] > 100;
        assert_eq!(pixel(700, 300), [0, 0, 0, 255]);
        assert!(sky(pixel(610, 210)) && sky(pixel(790, 390)), "a disc has no corners");
        assert_eq!(pixel(900, 208), [0, 0, 0, 255], "the edge is drawn");
        assert!(sky(pixel(900, 300)) && sky(pixel(804, 204)), "and nothing within it or past its corner");
        let letters: Vec<u8> = (10..200).flat_map(|x| (120..180).map(move |y| (x, y)))
            .map(|(x, y)| picture.get_pixel(x, y).0[0])
            .collect();
        let white = letters.iter().filter(|&&v| v > 250).count();
        let soft = letters.iter().filter(|&&v| v > 20 && v < 235).count();
        assert!(white > 300 && soft > 20, "{white} white, {soft} in between");
        // and nothing outside what was drawn: the sky is still there
        assert!(pixel(900, 500)[2] > 150, "{:?}", pixel(900, 500));
    }
}
