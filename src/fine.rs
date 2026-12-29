//! What is too small for a thing's own pictures: grain, the weave of cloth and the pores of skin, drawn over
//! them where the eye is near (`finely` in `shader.wgsl`), so that a surface looked at closely is not a blur.
//! One small picture of each, made here and held once for a whole world.

use image::{Rgba, RgbaImage};
use rapier3d::glamx::Vec2;

use crate::pack::{Kind, Packed};

/// Texels each way. A picture of them is a few centimetres across where it is drawn.
const SIDE: usize = 256;

/// The three, one over another: `GRAIN`, `WEAVE` and `PORES` of the shader. Red and green are how it leans,
/// as a relief's are, and blue how light it is, a half being as light as what it is drawn over.
pub(crate) fn pictures() -> Vec<Packed> {
    [grain(), weave(), pores()].into_iter().map(|high| Packed::new(drawn(&high), Kind::Shine, false)).collect()
}

/// Whole numbers in, 0 to 1 out.
fn chance(x: usize, y: usize, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77) ^ seed.wrapping_mul(0xc2b2_ae3d);
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    ((h ^ (h >> 15)) >> 8) as f32 / 16_777_216.0
}

/// Noise that goes on into itself, `cells` to the picture's side.
fn noise(at: Vec2, cells: usize, seed: u32) -> f32 {
    let at = at * cells as f32 / SIDE as f32;
    let (cell, f) = (at.floor(), at - at.floor());
    let f = f * f * (Vec2::splat(3.0) - 2.0 * f);
    let corner = |x: usize, y: usize| chance((cell.x as usize + x) % cells, (cell.y as usize + y) % cells, seed);
    let row = |y| corner(0, y) + (corner(1, y) - corner(0, y)) * f.x;
    row(0) + (row(1) - row(0)) * f.y
}

fn made(high: impl Fn(Vec2) -> f32) -> Vec<f32> {
    (0..SIDE * SIDE).map(|k| high(Vec2::new((k % SIDE) as f32, (k / SIDE) as f32))).collect()
}

/// Uneven at every small size down to a texel, with pits. (Larger ones would show where it goes on into itself.)
fn grain() -> Vec<f32> {
    made(|at| {
        let rough: f32 = [(19, 0.3), (37, 0.6), (83, 0.7), (128, 0.5)].iter().enumerate().map(|(k, &(cells, much))| (noise(at, cells, k as u32) - 0.5) * much).sum();
        let pit = (noise(at, 29, 11) * noise(at, 53, 12) - 0.62).max(0.0) * 5.0;
        rough - pit
    })
}

/// Twill: each thread over two and under two, a step aside of the last.
fn weave() -> Vec<f32> {
    const THREADS: usize = 32;
    let wide = (SIDE / THREADS) as f32;
    made(|at| {
        let (i, j) = ((at.x / wide) as usize, (at.y / wide) as usize);
        let across = |v: f32| (((v / wide).fract() - 0.5) * 2.0).powi(2);
        let up = (i + j) % 4 < 2;
        // the one on top is round, and dips to its ends
        let (over, along, own) = if up { (across(at.x), across(at.y), chance(i, 0, 21)) } else { (across(at.y), across(at.x), chance(0, j, 22)) };
        1.0 - over * 1.1 - along * 0.25 + (own - 0.5) * 0.35 + (noise(at, 128, 23) - 0.5) * 0.5 + (noise(at, 11, 24) - 0.5) * 0.2
    })
}

/// Skin: small plates with fine lines between them, and pores where they meet.
fn pores() -> Vec<f32> {
    const CELLS: usize = 42;
    let wide = SIDE as f32 / CELLS as f32;
    made(|at| {
        let own = (at / wide).floor();
        let mut near = [f32::MAX; 2];
        for k in 0..9 {
            let cell = own + Vec2::new((k % 3) as f32 - 1.0, (k / 3) as f32 - 1.0);
            let [x, y] = [cell.x, cell.y].map(|v| (v as i32).rem_euclid(CELLS as i32) as usize);
            let far = (cell + Vec2::new(chance(x, y, 31), chance(x, y, 32)) - at / wide).length();
            if far < near[0] {
                near = [far, near[0]];
            } else {
                near[1] = near[1].min(far);
            }
        }
        let line = (1.0 - (near[1] - near[0]) / 0.28).max(0.0);
        -line * line * 0.8 + (noise(at, 97, 34) - 0.5) * 0.4
    })
}

fn drawn(high: &[f32]) -> RgbaImage {
    let mean = high.iter().sum::<f32>() / high.len() as f32;
    let level = |x: usize, y: usize| high[y % SIDE * SIDE + x % SIDE];
    let most = high.iter().map(|h| (h - mean).abs()).fold(0.01, f32::max);
    RgbaImage::from_fn(SIDE as u32, SIDE as u32, |x, y| {
        let (x, y) = (x as usize + SIDE, y as usize + SIDE);
        // rows go down, and the green of a relief goes up
        let lean = Vec2::new(level(x - 1, y) - level(x + 1, y), level(x, y + 1) - level(x, y - 1)) * 0.5;
        let lean = lean / (1.0 + lean.length_squared()).sqrt();
        let light = (level(x, y) - mean) / most;
        let [r, g, b] = [lean.x, lean.y, light].map(|v| ((v.clamp(-1.0, 1.0) * 0.5 + 0.5) * 255.0).round() as u8);
        Rgba([r, g, b, 255])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_goes_on_into_itself_and_is_neither_lighter_nor_leans_on_the_whole() {
        for (n, high) in [grain(), weave(), pores()].iter().enumerate() {
            let picture = drawn(high);
            let mean = |c: usize| picture.pixels().map(|p| p.0[c] as f32).sum::<f32>() / (SIDE * SIDE) as f32;
            assert!((0..3).all(|c| (mean(c) - 127.5).abs() < 2.0), "{n}: {} {} {}", mean(0), mean(1), mean(2));
            // no step where one ends and the next begins greater than there is within it
            let step = |a: usize, b: usize| (0..SIDE).map(|y| (high[y * SIDE + a] - high[y * SIDE + b]).abs()).sum::<f32>() / SIDE as f32;
            let within = (1..SIDE).map(|x| step(x - 1, x)).fold(0.0, f32::max);
            assert!(step(SIDE - 1, 0) <= within * 1.05, "{n}: {} {within}", step(SIDE - 1, 0));
        }
    }
}
