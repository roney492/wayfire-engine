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
    /// The small words at its foot, beside the engine's mark; empty for neither.
    pub note: String,
}

impl Default for Front {
    fn default() -> Front {
        Front { title: "Wayfire Engine".into(), icon: logo, name: "Wayfire Engine".into(), note: String::new() }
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

/// The splash's colour behind everything.
const GROUND: [f32; 4] = [0.039, 0.055, 0.09, 1.0];
/// Sides of the icon and of the engine's mark at the foot, in units of a screen 720 high.
const ICON: f32 = 200.0;
const MARK: f32 = 26.0;

/// What the splash says is being done, and how far along the bar that work can bring it.
pub(crate) const STAGES: [(&str, f32); 2] = [("building the world", 0.7), ("getting the picture ready", 0.97)];

/// The bar `seconds` into a stage that it reached at `from`: quick at first, then slower and never
/// at the stage's end, so that it is always moving and never claims to be done.
// ponytail: how long a world takes is not known; keep the last run's times if the bar should be true
pub(crate) fn progress(stage: usize, from: f32, seconds: f32) -> f32 {
    from + (STAGES[stage].1 - from) * (1.0 - (-seconds / 1.5).exp())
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
    /// The engine's own icon with its cursor out, so that the cursor can blink.
    unlit: Option<Arc<RgbaImage>>,
    mark: Option<Arc<RgbaImage>>,
    /// The icon's own colour, for the glow, the ring and the bar.
    accent: [f32; 3],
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
        Art {
            accent: accent(&icon),
            unlit: own.then(|| drawn(n, mark(n, false))),
            mark: (!front.note.is_empty()).then(|| drawn(small, logo(small))),
            icon,
        }
    }
}

/// The colour of a picture: its pixels', the more coloured the more they count; grey-blue if none is.
fn accent(picture: &RgbaImage) -> [f32; 3] {
    let (mut sum, mut all) = ([0.0f32; 3], 0.0);
    for p in picture.pixels() {
        let [r, g, b, a] = p.0;
        let weight = f32::from(r.max(g).max(b) - r.min(g).min(b)) * f32::from(a);
        sum = [0, 1, 2].map(|k| sum[k] + f32::from(p.0[k]) * weight);
        all += weight;
    }
    if all > 0.0 { sum.map(|c| c / all / 255.0) } else { [0.66, 0.71, 0.8] }
}

/// Write a moment of the splash on the screen of an empty world, in place of what was there.
pub(crate) fn splash(world: &mut World, front: &Front, art: &Art, at: Moment) {
    world.hud.draws.clear();
    let screen = world.screen();
    let middle = screen.x * 0.5;
    let [r, g, b] = art.accent;
    let centre = Vec2::new(middle, 260.0);
    let around = |side: f32| (centre - Vec2::splat(side * 0.5), Vec2::splat(side), side * 0.5);
    world.draw_rect(Vec2::ZERO, screen, GROUND);
    // a glow behind the icon that wavers as firelight does
    let waver = 1.0 + 0.2 * (at.t * 7.0).sin() + 0.12 * (at.t * 17.3).sin();
    for i in 1..=14 {
        let (from, side, radius) = around(ICON + 11.0 * i as f32);
        world.draw_round_rect(from, side, radius, [r, g, b, 0.012 * waver]);
    }
    // and a ring that goes out from it
    let out = (at.t / 1.6).fract();
    let (from, side, radius) = around(ICON + 150.0 * out);
    world.draw_border(from, side, radius, 2.0, [r, g, b, 0.55 * (1.0 - out) * (1.0 - out)]);
    // the cursor blinks as a terminal's does
    let icon = art.unlit.as_ref().filter(|_| (at.t / 1.06).fract() >= 0.5).unwrap_or(&art.icon);
    world.draw_picture(icon.clone(), centre - Vec2::splat(ICON * 0.5), Vec2::splat(ICON));

    let centred = |world: &mut World, text: &str, y: f32, size: f32, color| {
        let taken = world.text_size(text, size);
        world.draw_text(text, Vec2::new(middle - taken.x * 0.5, y), size, color);
    };
    centred(world, &front.name, 400.0, 72.0, [1.0; 4]);
    // the bar, with a glint that runs along what is filled
    let (left, long, high) = (middle - 180.0, 360.0, 6.0);
    let filled = (long * at.done.clamp(0.0, 1.0)).max(high);
    world.draw_round_rect(Vec2::new(left, 530.0), Vec2::new(long, high), 3.0, [1.0, 1.0, 1.0, 0.1]);
    world.draw_round_rect(Vec2::new(left, 530.0), Vec2::new(filled, high), 3.0, [r, g, b, 1.0]);
    let glint = (at.t * 260.0) % (filled + 60.0) - 60.0;
    let (start, end) = (glint.max(0.0), (glint + 60.0).min(filled));
    if end > start {
        world.draw_round_rect(Vec2::new(left + start, 530.0), Vec2::new(end - start, high), 3.0, [1.0, 1.0, 1.0, 0.45]);
    }
    centred(world, at.doing, 548.0, 18.0, [0.45, 0.5, 0.6, 1.0]);

    if let Some(mark) = &art.mark {
        let taken = world.text_size(&front.note, 22.0);
        let left = middle - (taken.x + MARK + 10.0) * 0.5;
        world.draw_picture(mark.clone(), Vec2::new(left, 646.0), Vec2::splat(MARK));
        let from = Vec2::new(left + MARK + 10.0, 646.0 + (MARK - taken.y) * 0.5);
        world.draw_text(&front.note, from, 22.0, [0.66, 0.71, 0.8, 1.0]);
    }
    world.hud.fade(at.solid);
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
        let front = Front { note: "made with Wayfire Engine".into(), ..Front::default() };
        let mut renderer = Renderer::offscreen();
        let moments = [(0.0, 0.05, 0), (0.7, 0.3, 0), (1.1, 0.55, 0), (2.0, 0.8, 1)];
        let pictures = moments.map(|(t, done, stage)| {
            let mut picture = RgbaImage::new(640, 360);
            front.splash_over(&mut renderer, &mut picture, Moment { t, done, doing: STAGES[stage].0, solid: 1.0 });
            picture
        });
        let picture = &pictures[1];
        let ground = picture.get_pixel(3, 3).0;
        assert_eq!(ground, [10, 14, 23, 255]);
        // the screen is 720 units high, so two to a pixel here
        let drawn = |rows: std::ops::Range<u32>| {
            rows.flat_map(|y| (170..470).map(move |x| picture.get_pixel(x, y).0)).filter(|&p| p != ground).count()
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
    fn the_bar_always_moves_and_never_claims_to_be_done() {
        for (stage, (_, end)) in STAGES.iter().enumerate() {
            let mut last = 0.05;
            for tenth in 1..100 {
                let now = progress(stage, 0.05, tenth as f32 * 0.1);
                assert!(now > last && now < *end, "stage {stage} at {tenth}: {now}");
                last = now;
            }
        }
        // the glow takes the icon's colour, and a grey one gives a cool grey
        let orange = accent(&Art::new(&Front::default(), 720).icon);
        assert!(orange[0] > 0.8 && orange[1] > 0.35 && orange[2] < 0.35, "{orange:?}");
        assert_eq!(accent(&RgbaImage::from_pixel(4, 4, image::Rgba([90, 90, 90, 255]))), [0.66, 0.71, 0.8]);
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
