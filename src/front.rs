//! What a game's window shows of itself: its title, its icon and the splash shown while the world
//! loads. Also the terminal that a program with no console window of its own has to ask for.

use std::sync::Arc;

use image::RgbaImage;
use rapier3d::glamx::Vec2;

use crate::hud::screen_of;
use crate::{Renderer, World};

/// A game's title, icon and splash. `Front::default()` is the engine's own.
#[derive(Clone)]
pub struct Front {
    /// On the window and in the taskbar.
    pub title: String,
    /// The icon at `n` by `n` pixels, as RGBA bytes: for the window, the taskbar and the splash.
    pub icon: fn(u32) -> Vec<u8>,
    /// The big words under the icon on the splash.
    pub name: String,
    /// A picture of the game's name, as the bytes of a PNG that is clear where nothing is drawn
    /// (`Some(include_bytes!("name.png"))`): the splash shows it, still and alone, in place of the icon,
    /// the big words and the stars, glow and ring that go with them.
    pub wordmark: Option<&'static [u8]>,
    /// The small words at its foot, beside the engine's mark; empty for neither.
    pub note: String,
    /// A loading screen of the game's own, in place of all of the engine's splash: called for each
    /// picture of it, many a second and on a thread of its own while the world is made, to draw the
    /// whole screen on `page` with the words a game draws its text and pictures with (`draw_rect`,
    /// `draw_image`, `draw_text`, `screen`: 720 units high). The page is not the game's world: give it
    /// its pictures and fonts (`add_image`, `add_image_pixels`, `add_font`) when [`Loading::first`]
    /// says so, and it keeps them. As the game's first pictures come it fades over them, as the
    /// engine's does.
    pub loading: Option<fn(page: &mut World, at: Loading)>,
}

/// A moment of loading, as a game's own loading screen ([`Front::loading`]) is drawn for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Loading {
    /// Seconds since the screen went up.
    pub seconds: f32,
    /// How far loading has got, 0 to 1: it creeps on while the world is made and is 1 only as the
    /// game takes over.
    pub done: f32,
    /// Nothing has been drawn on this page yet: the time to give it its pictures and fonts. There
    /// are up to three pages in a start (the first picture, the thread that keeps it moving, the
    /// fade into the game), so keep what is slow to make, as a decoded picture, in a `static`.
    pub first: bool,
}

impl Default for Front {
    fn default() -> Front {
        Front {
            title: "Wayfire Engine".into(),
            icon: logo,
            name: "Wayfire Engine".into(),
            wordmark: None,
            note: "Made with Wayfire Engine".into(),
            loading: None,
        }
    }
}

/// How much of a pixel lies inside a shape whose edge is `by` pixels away, less than 0 inside.
fn inside(by: f32) -> f32 {
    (0.5 - by).clamp(0.0, 1.0)
}

// The mark's shapes, in a square from -100 to 100 with y down. The flame starts at its tip; each
// curve on from there is two control points and an end.
const TIP: [f32; 2] = [8.0, -74.0];
const FLAME: [[[f32; 2]; 3]; 6] = [
    [[10.0, -48.0], [48.0, -30.0], [48.0, 14.0]],
    [[48.0, 46.0], [26.0, 68.0], [0.0, 68.0]],
    [[-28.0, 68.0], [-48.0, 46.0], [-48.0, 18.0]],
    [[-48.0, -2.0], [-38.0, -16.0], [-27.0, -27.0]],
    [[-27.0, -12.0], [-19.0, -4.0], [-10.0, -2.0]],
    [[-22.0, -32.0], [-12.0, -58.0], TIP],
];
/// The `>` and the `_` of the prompt.
const ARROW: [[f32; 2]; 6] = [[-28.0, 8.0], [-18.0, -2.0], [6.0, 22.0], [-18.0, 46.0], [-28.0, 36.0], [-14.0, 22.0]];
const CURSOR: [[f32; 2]; 4] = [[6.0, 36.0], [30.0, 36.0], [30.0, 48.0], [6.0, 48.0]];

fn flame() -> Vec<[f32; 2]> {
    let mut at = Vec2::from(TIP);
    let mut outline = Vec::new();
    for [a, b, end] in FLAME {
        let (a, b, end) = (Vec2::from(a), Vec2::from(b), Vec2::from(end));
        outline.extend((1..=32).map(|i| {
            let t = i as f32 / 32.0;
            let u = 1.0 - t;
            (at * (u * u * u) + a * (3.0 * u * u * t) + b * (3.0 * u * t * t) + end * (t * t * t)).to_array()
        }));
        at = end;
    }
    outline
}

/// How much of each pixel of an `n` by `n` picture lies inside an outline given in pixels: found on
/// four lines through each row, and exactly along each.
fn cover(n: u32, outline: &[Vec2]) -> Vec<f32> {
    let mut covered = vec![0.0; (n * n) as usize];
    let mut crossed = Vec::new();
    for line in 0..n * 4 {
        let y = (line as f32 + 0.5) / 4.0;
        crossed.clear();
        for (i, a) in outline.iter().enumerate() {
            let b = outline[(i + 1) % outline.len()];
            if (a.y <= y) != (b.y <= y) {
                crossed.push(a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x));
            }
        }
        crossed.sort_by(f32::total_cmp);
        for &[from, to] in crossed.as_chunks().0 {
            for x in (from.max(0.0) as u32)..(to.ceil().max(0.0) as u32).min(n) {
                let along = (to.min(x as f32 + 1.0) - from.max(x as f32)).max(0.0);
                covered[(line / 4 * n + x) as usize] += along * 0.25;
            }
        }
    }
    covered
}

/// The mark, with or without the prompt's cursor.
fn mark(n: u32, cursor: bool) -> Vec<u8> {
    let (dark, white) = ([10.0, 12.0, 16.0], [245.0, 245.0, 245.0]);
    let (top, foot) = ([255.0, 205.0, 60.0], [232.0, 70.0, 14.0]);
    let half = n as f32 * 0.5;
    // A small one has no ring, which would only blur, and its flame is made to fill the disc.
    let (grow, drop) = if n <= 48 { (1.3, 3.0) } else { (1.0, 0.0) };
    let shape = |outline: &[[f32; 2]], snap: bool| {
        let pixels = |&p: &[f32; 2]| ((Vec2::from(p) + Vec2::new(0.0, drop)) * grow / 100.0 + Vec2::ONE) * half;
        let pixels = outline.iter().map(pixels).map(|p| if snap { p.round() } else { p });
        cover(n, &pixels.collect::<Vec<_>>())
    };
    // the smallest have a larger prompt, or it is lost, and a cursor on whole pixels, or it is grey
    let large = if n <= 24 { 1.2 } else { 1.0 };
    let prompt = |outline: &[[f32; 2]], snap: bool| {
        let grown: Vec<_> = outline.iter().map(|&[x, y]| [1.0 + (x - 1.0) * large, 24.0 + (y - 24.0) * large]).collect();
        shape(&grown, snap && n <= 24)
    };
    let (flame, arrow) = (shape(&flame(), false), prompt(&ARROW, false));
    let under = if cursor { prompt(&CURSOR, true) } else { vec![0.0; arrow.len()] };
    let mix = |a: [f32; 3], b: [f32; 3], share: f32| [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * share);
    (0..n * n)
        .flat_map(|i| {
            // -1 to 1 across the picture, y down
            let p = Vec2::new((i % n) as f32 + 0.5, (i / n) as f32 + 0.5) / half - Vec2::ONE;
            let out = p.length();
            let ring = if n <= 48 { 0.0 } else { inside(((out - 0.8725).abs() - 0.0275) * half) };
            // lighter at the flame's top than at its foot
            let down = ((p.y * 100.0 / grow - drop + 64.0) / 128.0).clamp(0.0, 1.0);
            let i = i as usize;
            let colour = mix(mix(dark, white, ring), mix(top, foot, down), flame[i].min(1.0));
            let [r, g, b] = mix(colour, dark, (arrow[i] + under[i]).min(1.0)).map(|c| c.round() as u8);
            [r, g, b, (inside((out - 0.99) * half) * 255.0) as u8]
        })
        .collect()
}

/// Wayfire's mark, a flame with a prompt, `>_`, in it, in a ringed black disc (no ring at 48
/// pixels and below): `n` by `n` pixels of RGBA.
pub fn logo(n: u32) -> Vec<u8> {
    mark(n, true)
}

/// A game's icon from a picture file's bytes, at `n` by `n` pixels: for `Front::icon`, as
/// `|n| icon_from(include_bytes!("icon.png"), n)`. A picture that cannot be read is the engine's mark.
pub fn icon_from(file: &[u8], n: u32) -> Vec<u8> {
    let picture = image::load_from_memory(file).inspect_err(|e| eprintln!("icon: {e}"));
    picture.map_or_else(|_| logo(n), |p| p.resize_exact(n, n, image::imageops::FilterType::Lanczos3).into_rgba8().into_raw())
}

/// The splash's colour behind everything.
const GROUND: [f32; 4] = [0.039, 0.055, 0.09, 1.0];
/// Sides of the icon and of the engine's mark at the foot, in units of a screen 720 high.
const ICON: f32 = 200.0;
const MARK: f32 = 26.0;
/// What a game's own picture of its name is fitted into.
const WORDMARK: Vec2 = Vec2::new(640.0, 320.0);

/// What the splash says is being done, and how far along the bar that work can bring it.
pub(crate) const STAGES: [(&str, f32); 2] = [("Building the world", 0.7), ("Getting the picture ready", 0.97)];

/// The bar `seconds` after it stood at `from`: at a stage, where the game says it has got to `told`, 0 to 1, of making
/// its world. It soon goes there and creeps on, and is never at the stage's end, so that it is always moving and
/// never claims to be done.
pub(crate) fn progress(stage: usize, told: f32, from: f32, seconds: f32) -> f32 {
    let end = STAGES[stage].1;
    let creep = |slow: f32| from + (end - from) * seconds / (seconds + slow);
    if stage > 0 || told <= 0.0 {
        return creep(6.0);
    }
    let there = STAGES[0].1 * told.min(0.98);
    creep(90.0).max(from + (there - from) * (1.0 - (-seconds / 0.8).exp()))
}

/// A moment of the splash.
#[derive(Clone, Copy)]
pub(crate) struct Moment {
    /// Seconds since it went up.
    pub(crate) t: f32,
    /// How far loading has got, 0 to 1, and what is being done.
    pub(crate) done: f32,
    pub(crate) doing: &'static str,
    /// Less than 1 as it fades into the game.
    pub(crate) solid: f32,
}

/// The splash's pictures, made once for a window `height` pixels high and then only moved.
pub(crate) struct Art {
    icon: Arc<RgbaImage>,
    wordmark: Option<Arc<RgbaImage>>,
    /// The engine's own icon with its cursor out, so that the cursor can blink.
    unlit: Option<Arc<RgbaImage>>,
    mark: Option<Arc<RgbaImage>>,
    /// The icon's own colour, for the glow, the ring and the bar.
    accent: [f32; 3],
    /// The icon's outline, in units: how wide it is within its picture and how round its corners
    /// are (a disc's are half its width), so that what is drawn round it has its shape.
    side: f32,
    corner: f32,
}

/// How wide the picture's outline is and how round its corners, in pixels: from where it is first
/// solid going in from the left, and going in along the diagonal.
fn outline(picture: &RgbaImage) -> (f32, f32) {
    let n = picture.width();
    let first = |at: fn(u32, u32) -> (u32, u32)| {
        (0..n / 2).find(|&k| { let (x, y) = at(k, n / 2); picture.get_pixel(x, y).0[3] > 127 }).unwrap_or(0) as f32
    };
    let inset = first(|k, mid| (k, mid));
    let side = n as f32 - 2.0 * inset;
    // a corner of radius r is crossed r(1 - 1/√2) in from where its sides would have met
    let cut = first(|k, _| (k, k)) - inset;
    (side, (cut / (1.0 - std::f32::consts::FRAC_1_SQRT_2)).clamp(0.0, side * 0.5))
}

impl Art {
    pub(crate) fn new(front: &Front, height: u32) -> Art {
        // drawn at the number of pixels it is shown at
        let pixels = |side: f32| (side * height as f32 / 720.0).round().clamp(8.0, 1024.0) as u32;
        let drawn = |n: u32, rgba: Vec<u8>| Arc::new(RgbaImage::from_raw(n, n, rgba).expect("an icon of n by n pixels"));
        let (n, small) = (pixels(ICON), pixels(MARK));
        let icon = drawn(n, (front.icon)(n));
        // a game's icon is not ours to change: only the engine's own has a cursor to blink
        let own = (front.icon)(64) == logo(64);
        let (side, corner) = outline(&icon);
        let units = ICON / n as f32;
        // one that cannot be read leaves the icon and the words
        let wordmark = front.wordmark.and_then(|file| {
            let picture = image::load_from_memory(file).inspect_err(|e| eprintln!("wordmark: {e}"));
            picture.ok().map(|p| Arc::new(p.into_rgba8()))
        });
        Art {
            wordmark,
            accent: accent(&icon),
            side: side * units,
            corner: corner * units,
            unlit: own.then(|| drawn(n, mark(n, false))),
            mark: (!front.note.is_empty()).then(|| drawn(small, logo(small))),
            icon,
        }
    }
}

/// The colour of a picture: its pixels', the more coloured and the brighter the more they count, so
/// that a lantern outweighs a night sky; grey-blue if none is coloured.
fn accent(picture: &RgbaImage) -> [f32; 3] {
    let (mut sum, mut all) = ([0.0f32; 3], 0.0);
    for p in picture.pixels() {
        let [r, g, b, a] = p.0;
        let bright = f32::from(r.max(g).max(b)) / 255.0;
        let weight = f32::from(r.max(g).max(b) - r.min(g).min(b)) * f32::from(a) * bright.powi(4);
        sum = [0, 1, 2].map(|k| sum[k] + f32::from(p.0[k]) * weight);
        all += weight;
    }
    if all == 0.0 {
        return [0.66, 0.71, 0.8];
    }
    // as bright as that colour goes, so that it shows on the dark ground
    let top = sum[0].max(sum[1]).max(sum[2]);
    sum.map(|c| c / top * 0.97)
}

/// How wide words are with their letters `gap` apart.
fn width_of(world: &mut World, text: &str, size: f32, gap: f32) -> f32 {
    let wide: f32 = text.chars().map(|c| world.text_size(c.encode_utf8(&mut [0; 4]), size).x + gap).sum();
    (wide - gap).max(0.0)
}

/// Words with their letters `gap` apart.
fn spaced(world: &mut World, text: &str, mut from: Vec2, size: f32, gap: f32, color: [f32; 4]) {
    for c in text.chars() {
        let mut bytes = [0; 4];
        let letter = c.encode_utf8(&mut bytes);
        world.draw_text(letter, from, size, color);
        from.x += world.text_size(letter, size).x + gap;
    }
}

/// A four-pointed star: two crossed lines, thicker the nearer its middle, and a white heart.
fn star(world: &mut World, at: Vec2, arm: f32, [r, g, b]: [f32; 3], shine: f32) {
    for (long, thick, share) in [(1.0, 1.0, 0.35), (0.6, 1.5, 0.6), (0.3, 2.5, 1.0)] {
        let (long, color) = (arm * long, [r, g, b, shine * share]);
        world.draw_round_rect(at - Vec2::new(long, thick * 0.5), Vec2::new(2.0 * long, thick), thick * 0.5, color);
        world.draw_round_rect(at - Vec2::new(thick * 0.5, long), Vec2::new(thick, 2.0 * long), thick * 0.5, color);
    }
    world.draw_round_rect(at - Vec2::splat(1.5), Vec2::splat(3.0), 1.5, [1.0, 0.97, 0.9, shine]);
}

/// Write a moment of the splash on the screen of an empty world, in place of what was there.
pub(crate) fn splash(world: &mut World, front: &Front, art: &Art, at: Moment) {
    let first = world.hud.draws.is_empty();
    world.hud.draws.clear();
    if let Some(paint) = front.loading {
        paint(world, Loading { seconds: at.t, done: at.done, first });
        return world.hud.fade(at.solid);
    }
    let screen = world.screen();
    let middle = screen.x * 0.5;
    let [r, g, b] = art.accent;
    world.draw_rect(Vec2::ZERO, screen, GROUND);
    // dusk rising from the foot of the screen
    for i in 0..22 {
        let share = (i + 1) as f32 / 22.0;
        world.draw_rect(Vec2::new(0.0, 500.0 + 10.0 * i as f32), Vec2::new(screen.x, 10.0), [r, g, b, 0.11 * share * share]);
    }

    match &art.wordmark {
        Some(picture) => {
            let own = Vec2::new(picture.width() as f32, picture.height() as f32);
            let size = own * (WORDMARK.x / own.x).min(WORDMARK.y / own.y);
            world.draw_picture(picture.clone(), Vec2::new(middle, 310.0) - size * 0.5, size);
        }
        None => emblem(world, front, art, at),
    }
    progress_and_note(world, front, art, at);
    world.hud.fade(at.solid);
}

/// The splash of a game with no picture of its name: its icon among stars, and the name in letters.
fn emblem(world: &mut World, front: &Front, art: &Art, at: Moment) {
    let screen = world.screen();
    let middle = screen.x * 0.5;
    let [r, g, b] = art.accent;
    // the icon settles into place, and then rides gently
    let come = 1.0 - (1.0 - (at.t / 0.45).clamp(0.0, 1.0)).powi(3);
    let centre = Vec2::new(middle, 250.0 + 3.0 * (at.t * 1.6).sin());
    let scale = 0.9 + 0.1 * come;
    // the icon's own shape, `out` units larger all round
    let shaped = |out: f32| {
        let side = art.side * scale + 2.0 * out;
        (centre - Vec2::splat(side * 0.5), Vec2::splat(side), art.corner * scale + out)
    };
    // faint stars over the upper sky, each twinkling in its own time, a place from its number alone
    for i in 1..60 {
        let of = |k: f32| (i as f32 * k).fract();
        let spot = Vec2::new(of(0.7548) * screen.x, 12.0 + of(0.5698) * 370.0);
        let twinkle = 0.5 + 0.5 * (at.t * (1.0 + 2.0 * of(0.4142)) + 40.0 * of(0.618)).sin();
        let size = 1.5 + 1.5 * of(0.2887);
        world.draw_round_rect(spot, Vec2::splat(size), size * 0.5, [0.8, 0.85, 1.0, 0.08 + 0.3 * twinkle]);
    }
    // a glow that wavers as firelight does
    let waver = 1.0 + 0.15 * (at.t * 7.0).sin() + 0.09 * (at.t * 17.3).sin();
    // fainter and rounder the further out, so that it has no edge
    for i in 1..=22 {
        let out = 4.0 * i as f32;
        let (from, side, radius) = shaped(out);
        let radius = (radius + 0.8 * out).min(side.x * 0.5);
        world.draw_round_rect(from, side, radius, [r, g, b, 0.0012 * (23 - i) as f32 * waver * come]);
    }
    // bright stars that flare and fade round it
    for i in 1..=14 {
        let of = |k: f32| (i as f32 * k).fract();
        // spread round the icon: a turn, and how far out
        let turn = std::f32::consts::TAU * of(0.618);
        let out = art.side * 0.5 + 34.0 + 110.0 * of(0.7548);
        let spot = centre + Vec2::new(turn.cos() * out * 1.35, turn.sin() * out * 0.55);
        let beat = (at.t * (1.2 + 1.8 * of(0.4142)) + 6.3 * of(0.3819)).sin().max(0.0);
        if beat > 0.15 {
            star(world, spot, (5.0 + 12.0 * of(0.2887)) * beat, art.accent, beat * beat * come);
        }
    }
    // a ring of its shape that goes out from it
    let out = (at.t / 2.2).fract();
    let (from, side, radius) = shaped(8.0 + 46.0 * out);
    world.draw_border(from, side, radius, 1.5, [r, g, b, 0.6 * (1.0 - out) * (1.0 - out) * come]);
    // its shadow, then a fine frame, then itself; the cursor blinks as a terminal's does
    for i in 1..=3 {
        let (from, side, radius) = shaped(3.0 * i as f32);
        world.draw_round_rect(from + Vec2::new(0.0, 10.0), side, radius, [0.0, 0.0, 0.0, 0.13]);
    }
    let (from, side, radius) = shaped(5.0);
    world.draw_border(from, side, radius, 1.5, [1.0, 1.0, 1.0, 0.16 * come]);
    let icon = art.unlit.as_ref().filter(|_| (at.t / 1.06).fract() >= 0.5).unwrap_or(&art.icon);
    world.draw_picture(icon.clone(), centre - Vec2::splat(ICON * scale * 0.5), Vec2::splat(ICON * scale));

    // the name over its own shadow
    let from = middle - width_of(world, &front.name, 70.0, 9.0) * 0.5;
    spaced(world, &front.name, Vec2::new(from, 404.0), 70.0, 9.0, [0.0, 0.0, 0.0, 0.5]);
    spaced(world, &front.name, Vec2::new(from, 400.0), 70.0, 9.0, [1.0; 4]);
    world.draw_round_rect(Vec2::new(middle - 26.0, 496.0), Vec2::new(52.0, 3.0), 1.5, [r, g, b, 0.9]);
}

/// The foot of the splash: the bar, what is being done, and the note beside the engine's mark.
fn progress_and_note(world: &mut World, front: &Front, art: &Art, at: Moment) {
    let middle = world.screen().x * 0.5;
    let [r, g, b] = art.accent;
    // the bar: a soft glint runs along what is filled, and its head shines
    let (left, long, high) = (middle - 180.0, 360.0, 6.0);
    let filled = (long * at.done.clamp(0.0, 1.0)).max(high);
    world.draw_round_rect(Vec2::new(left, 530.0), Vec2::new(long, high), 3.0, [1.0, 1.0, 1.0, 0.09]);
    world.draw_round_rect(Vec2::new(left, 530.0), Vec2::new(filled, high), 3.0, [r, g, b, 1.0]);
    let glint = (at.t * 260.0) % (filled + 80.0) - 40.0;
    for i in 1..=4 {
        let half = 9.0 * i as f32;
        let (start, end) = ((glint - half).max(0.0), (glint + half).min(filled));
        if end > start {
            world.draw_round_rect(Vec2::new(left + start, 530.0), Vec2::new(end - start, high), 3.0, [1.0, 1.0, 1.0, 0.11]);
        }
    }
    for (size, color) in [(18.0, [r, g, b, 0.22]), (10.0, [r, g, b, 0.45]), (6.0, [1.0, 0.96, 0.9, 1.0])] {
        let head = Vec2::new(left + filled - 3.0, 533.0);
        world.draw_round_rect(head - Vec2::splat(size * 0.5), Vec2::splat(size), size * 0.5, color);
    }

    // what is being done, in small capitals set wide, and three dots that take turns
    if !at.doing.is_empty() {
        let doing = at.doing.to_uppercase();
        let (wide, high) = (width_of(world, &doing, 16.0, 3.0), world.text_size(&doing, 16.0).y);
        let from = middle - (wide + 30.0) * 0.5;
        spaced(world, &doing, Vec2::new(from, 553.0), 16.0, 3.0, [0.78, 0.81, 0.9, 0.95]);
        for i in 0..3 {
            let beat = (at.t * 5.0 - i as f32 * 0.9).sin().max(0.0);
            let dot = Vec2::new(from + wide + 8.0 + 8.0 * i as f32, 553.0 + high * 0.6 - 3.0 * beat);
            world.draw_round_rect(dot, Vec2::splat(4.0), 2.0, [r, g, b, 0.35 + 0.65 * beat]);
        }
    }

    if let Some(mark) = &art.mark {
        let taken = world.text_size(&front.note, 22.0);
        let left = middle - (taken.x + MARK + 10.0) * 0.5;
        world.draw_picture(mark.clone(), Vec2::new(left, 646.0), Vec2::splat(MARK));
        let from = Vec2::new(left + MARK + 10.0, 646.0 + (MARK - taken.y) * 0.5);
        world.draw_text(&front.note, from, 22.0, [0.7, 0.74, 0.84, 1.0]);
    }
}

impl Front {
    /// The splash as a picture of this size, to look at with no window: a moment in mid-load.
    pub fn splash_picture(&self, width: u32, height: u32) -> RgbaImage {
        let mut picture = RgbaImage::new(width, height);
        let at = Moment { t: 0.5, done: 0.5, doing: STAGES[0].0, solid: 1.0 };
        self.splash_over(&mut Renderer::offscreen(), &mut picture, at);
        picture
    }

    fn splash_over(&self, renderer: &mut Renderer, picture: &mut RgbaImage, at: Moment) {
        let (width, height) = picture.dimensions();
        let mut world = World::new();
        world.hud.screen = screen_of(width, height);
        splash(&mut world, self, &Art::new(self, height), at);
        renderer.overlay_picture(&world, picture);
    }
}

/// A windowed program on Windows (`#![windows_subsystem = "windows"]`, so that no console window
/// opens with it) has no console of its own. This gives it the one it was typed into, so that what
/// it prints is seen; pipes and files are left as they are. `run` calls it: a game that prints
/// before that calls it first.
pub fn use_terminal() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetStdHandle(which: u32) -> isize;
            fn AttachConsole(process: u32) -> i32;
        }
        const OUTPUT: u32 = -11i32 as u32;
        const PARENT: u32 = -1i32 as u32;
        // SAFETY: two calls of the system that take and give plain numbers
        unsafe {
            if matches!(GetStdHandle(OUTPUT), 0 | -1) {
                AttachConsole(PARENT);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Painted by the same pass as in the window. `SPLASH=folder` keeps the pictures.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn the_splash_shows_the_mark_the_name_and_the_note_and_moves() {
        let front = Front::default();
        let mut renderer = Renderer::offscreen();
        let moments = [(0.0, 0.05, 0), (0.7, 0.3, 0), (1.1, 0.55, 0), (2.0, 0.8, 1)];
        let pictures = moments.map(|(t, done, stage)| {
            let mut picture = RgbaImage::new(640, 360);
            front.splash_over(&mut renderer, &mut picture, Moment { t, done, doing: STAGES[stage].0, solid: 1.0 });
            picture
        });
        // late enough that the icon has settled
        let picture = &pictures[1];
        let ground = picture.get_pixel(3, 3).0;
        assert_eq!(ground, [10, 14, 23, 255]);
        // the screen is 720 units high, so two to a pixel here
        let drawn = |rows: std::ops::Range<u32>| {
            rows.flat_map(|y| (170..470).map(move |x| (x, y))).filter(|&(x, y)| picture.get_pixel(x, y) != picture.get_pixel(3, y)).count()
        };
        let (mark, name, bar, note) = (drawn(80..180), drawn(200..245), drawn(265..268), drawn(322..336));
        assert!(mark > 5000 && name > 800 && bar == 540 && note > 200, "{mark} {name} {bar} {note}");
        assert_eq!(drawn(290..315), 0, "and nothing between");
        for (a, b) in pictures.iter().zip(&pictures[1..]) {
            assert!(a != b, "each moment is its own");
        }
        // faded right out it leaves a picture as it was, and half way it shows both
        let green = RgbaImage::from_pixel(640, 360, image::Rgba([40, 200, 60, 255]));
        let [gone, half] = [0.0, 0.5].map(|solid| {
            let mut picture = green.clone();
            front.splash_over(&mut renderer, &mut picture, Moment { t: 2.0, done: 1.0, doing: "", solid });
            picture
        });
        assert!(gone == green);
        let seen = half.get_pixel(3, 3).0;
        assert!((23..28).contains(&seen[0]) && (100..115).contains(&seen[1]), "{seen:?}");
        if let Some(folder) = std::env::var_os("SPLASH") {
            let folder = std::path::PathBuf::from(folder);
            for (picture, (t, ..)) in pictures.iter().zip(moments) {
                picture.save(folder.join(format!("splash-{t}.png"))).expect("the splash");
            }
            half.save(folder.join("splash-fade.png")).expect("the splash");
        }
    }

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_games_own_picture_of_its_name_stands_still_and_alone() {
        // a white oblong for a name: 3 by 1, so fitted to 640 wide
        let mut file = std::io::Cursor::new(Vec::new());
        RgbaImage::from_pixel(300, 100, image::Rgba([255; 4])).write_to(&mut file, image::ImageFormat::Png).expect("a PNG");
        let front = Front { wordmark: Some(file.into_inner().leak()), ..Front::default() };
        let mut renderer = Renderer::offscreen();
        // a screen 720 high, so that a unit is a pixel
        let [first, later] = [0.5, 2.0].map(|t| {
            let mut picture = RgbaImage::new(1280, 720);
            front.splash_over(&mut renderer, &mut picture, Moment { t, done: 0.5, doing: STAGES[0].0, solid: 1.0 });
            picture
        });
        // round (640, 310), down to the bar
        let (across, down) = (320..960, 204..416);
        for y in 0..520 {
            for x in 0..1280 {
                let pixel = first.get_pixel(x, y);
                assert_eq!(pixel, later.get_pixel(x, y), "it stands still at {x} {y}");
                if across.contains(&x) && down.contains(&y) {
                    assert_eq!(pixel.0, [255; 4], "the name at {x} {y}");
                } else if !(319..961).contains(&x) || !(203..417).contains(&y) {
                    assert_eq!(pixel, first.get_pixel(3, y), "nothing round it at {x} {y}");
                }
            }
        }
    }

    #[test]
    fn the_bar_always_moves_and_never_claims_to_be_done() {
        for (stage, (_, end)) in STAGES.iter().enumerate() {
            let mut last = 0.05;
            for tenth in 1..1200 {
                let now = progress(stage, 0.0, 0.05, tenth as f32 * 0.1);
                assert!(now > last && now < *end, "stage {stage} at {tenth}: {now}");
                last = now;
            }
        }
        // told how far it is, it is soon there, and goes on from there; told of less than it shows, it does not go back
        let near = progress(0, 0.5, 0.05, 4.0);
        assert!((near - 0.5 * STAGES[0].1).abs() < 0.01, "{near}");
        for (told, from) in [(0.5, 0.05), (0.2, 0.4), (1.0, 0.69)] {
            let mut last = from;
            for second in 1..120 {
                let now = progress(0, told, from, second as f32);
                assert!(now >= last && now < STAGES[0].1, "told {told} after {second} s: {now}");
                last = now;
            }
            assert!(last > from + 0.001);
        }
        // the glow takes the icon's colour, and a grey one gives a cool grey
        let orange = accent(&Art::new(&Front::default(), 720).icon);
        assert!(orange[0] > 0.8 && orange[1] > 0.35 && orange[2] < 0.35, "{orange:?}");
        assert_eq!(accent(&RgbaImage::from_pixel(4, 4, image::Rgba([90, 90, 90, 255]))), [0.66, 0.71, 0.8]);
    }

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_game_draws_a_loading_screen_of_its_own_in_place_of_the_splash() {
        // green all over, a white bar as wide as loading has got, and a picture given to the page once
        fn paint(page: &mut World, at: Loading) {
            if at.first {
                page.add_image_pixels("dot", 1, 1, vec![255, 0, 0, 255]);
            }
            let screen = page.screen();
            page.draw_rect(Vec2::ZERO, screen, [0.0, 1.0, 0.0, 1.0]);
            page.draw_rect(Vec2::new(0.0, 700.0), Vec2::new(screen.x * at.done, 20.0), [1.0; 4]);
            page.draw_image("dot", Vec2::new(100.0 * at.seconds, 0.0), Vec2::splat(100.0), [1.0; 4]);
        }
        let front = Front { loading: Some(paint), ..Front::default() };
        let mut renderer = Renderer::offscreen();
        let mut page = World::new();
        page.hud.screen = screen_of(640, 360);
        let art = Art::new(&front, 360);
        let mut drawn = |page: &mut World, t: f32, done: f32, solid: f32| {
            splash(page, &front, &art, Moment { t, done, doing: "", solid });
            let mut picture = RgbaImage::from_pixel(640, 360, image::Rgba([0, 0, 255, 255]));
            renderer.overlay_picture(page, &mut picture);
            picture
        };
        // two units to a pixel: the bar is in the last ten rows, the picture moves a second on
        let half = drawn(&mut page, 1.0, 0.5, 1.0);
        let pixels = |x: u32, y: u32| half.get_pixel(x, y).0;
        assert_eq!([pixels(10, 10), pixels(75, 25), pixels(300, 355), pixels(340, 355)], [[0, 255, 0, 255], [255, 0, 0, 255], [255; 4], [0, 255, 0, 255]]);
        assert_eq!(page.image_size("dot"), Some(Vec2::ONE), "kept on the page, and not asked for again");
        // nothing of the engine's is on it, and it fades into the game as the engine's does
        assert_eq!(pixels(320, 125), [0, 255, 0, 255], "where the engine's mark is");
        let fading = drawn(&mut page, 2.0, 1.0, 0.5).get_pixel(10, 100).0;
        assert!(fading[0] == 0 && fading[1] > 100 && fading[2] > 100 && fading[1] < 255, "{fading:?}");
        assert!(Front::default().loading.is_none());
    }

    /// `LOGO=file` saves it at 512 pixels, as the README shows it.
    #[test]
    fn the_mark_is_a_flame_with_a_prompt_in_a_ringed_disc() {
        let picture = |n: u32, rgba| RgbaImage::from_raw(n, n, rgba).expect("a square");
        // at 200 pixels a pixel is one unit of the drawing
        let big = picture(200, logo(200));
        let at = |x: u32, y: u32| big.get_pixel(x, y).0;
        let (dark, white) = ([10, 12, 16, 255], [245, 245, 245, 255]);
        assert_eq!(at(3, 3)[3], 0, "the corners are clear");
        assert_eq!((at(100, 3), at(100, 13)), (dark, white), "the disc and its ring");
        // orange, lighter above than below
        assert!(at(110, 60)[0] > 220 && at(110, 60)[1] > at(100, 160)[1] + 50 && at(100, 160)[2] < 40);
        // the notch beside the tongue, and the prompt: its point and its cursor
        assert_eq!((at(78, 80), at(96, 122), at(118, 142)), (dark, dark, dark));
        assert!(picture(200, mark(200, false)).get_pixel(118, 142).0[0] > 220, "a cursor that can blink");
        // no ring at 48 pixels and below, and the flame nearly fills the disc
        let small = picture(32, logo(32));
        assert_eq!(small.get_pixel(2, 16).0, dark);
        assert!(picture(64, logo(64)).get_pixel(4, 32).0[0] > 200, "the ring is back above 48");
        assert!(small.get_pixel(17, 2).0[0] > 150, "{:?}", small.get_pixel(17, 2));
        if let Some(file) = std::env::var_os("LOGO") {
            picture(512, logo(512)).save(file).expect("the logo");
        }
    }
}
