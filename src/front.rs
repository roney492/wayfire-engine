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

/// How far a point is from the line from `a` to `b`.
fn stroke(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
    p.distance(a + (b - a) * t)
}

/// Wayfire's mark, an orange hexagon with a prompt, `>_`, on it: `n` by `n` pixels of RGBA.
pub fn logo(n: u32) -> Vec<u8> {
    let half = n as f32 * 0.5;
    let (top, foot, ink) = ([251.0, 191.0, 36.0], [234.0, 88.0, 12.0], [10.0, 14.0, 23.0]);
    let tip = Vec2::new(-0.05, 0.02);
    (0..n * n)
        .flat_map(|i| {
            // -1 to 1 across the picture, y down
            let p = Vec2::new((i % n) as f32 + 0.5, (i / n) as f32 + 0.5) / half - Vec2::ONE;
            let q = p.abs();
            let hexagon = q.x.max(q.x * 0.5 + q.y * 0.866) - 0.866 * 0.99;
            let mark = stroke(p, Vec2::new(-0.43, -0.34), tip)
                .min(stroke(p, tip, Vec2::new(-0.43, 0.38)))
                .min(stroke(p, Vec2::new(0.1, 0.39), Vec2::new(0.47, 0.39)));
            let cut = inside((mark - 0.085) * half);
            let down = p.y * 0.5 + 0.5;
            let [r, g, b] = std::array::from_fn(|k| {
                let orange: f32 = top[k] + (foot[k] - top[k]) * down;
                (orange + (ink[k] - orange) * cut) as u8
            });
            [r, g, b, (inside(hexagon * half) * 255.0) as u8]
        })
        .collect()
}

/// Write the splash on the screen of an empty world, for a picture `height` pixels high.
pub(crate) fn splash(world: &mut World, front: &Front, height: u32) {
    let screen = world.screen();
    let mark = |world: &mut World, icon: fn(u32) -> Vec<u8>, at: Vec2, side: f32| {
        // drawn at the number of pixels it is shown at
        let n = (side * height as f32 / screen.y).round().clamp(8.0, 1024.0) as u32;
        let picture = RgbaImage::from_raw(n, n, icon(n)).expect("an icon of n by n pixels");
        world.draw_picture(Arc::new(picture), at, Vec2::splat(side));
    };
    let middle = screen.x * 0.5;
    world.draw_rect(Vec2::ZERO, screen, [0.039, 0.055, 0.09, 1.0]);
    mark(world, front.icon, Vec2::new(middle - 100.0, 160.0), 200.0);
    let taken = world.text_size(&front.name, 72.0);
    world.draw_text(&front.name, Vec2::new(middle - taken.x * 0.5, 400.0), 72.0, [1.0; 4]);
    if !front.note.is_empty() {
        let taken = world.text_size(&front.note, 22.0);
        let left = middle - (taken.x + 36.0) * 0.5;
        mark(world, logo, Vec2::new(left, 646.0), 26.0);
        let at = Vec2::new(left + 36.0, 646.0 + (26.0 - taken.y) * 0.5);
        world.draw_text(&front.note, at, 22.0, [0.66, 0.71, 0.8, 1.0]);
    }
}

impl Front {
    /// The splash as a picture of this size, to look at with no window.
    pub fn splash_picture(&self, width: u32, height: u32) -> RgbaImage {
        let mut world = World::new();
        world.hud.screen = screen_of(width, height);
        splash(&mut world, self, height);
        let mut picture = RgbaImage::new(width, height);
        Renderer::offscreen().overlay_picture(&world, &mut picture);
        picture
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

    /// Painted by the same pass as in the window.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn the_splash_shows_the_mark_the_name_and_the_note() {
        let front = Front { note: "made with Wayfire Engine".into(), ..Front::default() };
        let picture = &front.splash_picture(640, 360);
        let ground = picture.get_pixel(3, 3).0;
        assert_eq!(ground, [10, 14, 23, 255]);
        // the screen is 720 units high, so two to a pixel here
        let drawn = |rows: std::ops::Range<u32>| {
            rows.flat_map(|y| (170..470).map(move |x| picture.get_pixel(x, y).0)).filter(|&p| p != ground).count()
        };
        let (mark, name, note) = (drawn(80..180), drawn(200..245), drawn(322..336));
        assert!(mark > 5000 && name > 800 && note > 200, "{mark} {name} {note}");
        assert_eq!(drawn(250..315), 0, "and nothing between");
        let orange = picture.get_pixel(320, 95).0;
        assert!(orange[0] > 220 && orange[1] > 130 && orange[2] < 90, "{orange:?}");
        if let Some(file) = std::env::var_os("SPLASH") {
            picture.save(file).expect("the splash");
        }
    }

    #[test]
    fn the_mark_is_a_hexagon_with_a_prompt() {
        let picture = RgbaImage::from_raw(100, 100, logo(100)).expect("a square");
        let at = |x: u32, y: u32| picture.get_pixel(x, y).0;
        assert_eq!(at(2, 2)[3], 0, "the corners are clear");
        assert_eq!(at(50, 8)[3], 255, "and the top point is not");
        // orange above, deeper orange below, and the prompt dark: its tip and its underscore
        assert!(at(50, 12)[1] > at(50, 88)[1] + 50);
        assert!(at(47, 51)[0] < 30 && at(64, 69)[0] < 30, "{:?} {:?}", at(47, 51), at(64, 69));
    }
}
