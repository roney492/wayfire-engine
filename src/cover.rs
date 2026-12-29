//! What grows over a place's own ground: turf over its earth, where it is worn bare, the tufts that stand on it, and
//! the ground's ragged edge over what is laid on it. How it looks is in `cover.wgsl`, which has the sums of `grown`
//! and `left` too: change both.

use image::RgbaImage;
use rapier3d::glamx::{Mat4, Vec2, Vec3};

use crate::pack::{Key, Kind, Packed, packed};
use crate::shore::noise;
use crate::world::Look;
use crate::{Batch, Mesh, Vertex, World};

/// Turf over the earth of a place whose ground has pictures of its own (`Shore::across`).
///
/// ```ignore
/// world.cover = Some(Cover { much: 0.8, ..Cover::default() });
/// world.wear([Vec2::splat(-9.0), Vec2::splat(9.0)], |p| 1.0 - p.length() / 9.0); // trodden before a door
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cover {
    /// How much of the ground it is over, 0 to 1: what is left is bare in patches.
    pub much: f32,
    /// Its colour (linear) where it is lush, and where it is dry. Tufts of grass (`World::grass`) are of that colour
    /// times their own.
    pub lush: [f32; 3],
    pub dry: [f32; 3],
    /// Metres that its picture covers. The picture is made by the engine, of blades and small leaves.
    pub across: f32,
}

impl Default for Cover {
    fn default() -> Cover {
        Cover { much: 0.75, lush: [0.05, 0.1, 0.018], dry: [0.17, 0.15, 0.05], across: 2.4 }
    }
}

/// The share of the tufts that stand so far from the eye, where the last are `reach` off.
pub(crate) fn left(far: f32, reach: f32) -> f32 {
    let step = |from: f32, to: f32| {
        let t = ((far / reach - from) / (to - from)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    (1.0 - 0.65 * step(0.2, 0.75)) * (1.0 - step(0.75, 1.0))
}

impl World {
    /// Wear the ground bare inside of two corners (x, z), so far as `much` says of each place, 0 to 1: a yard, a path,
    /// the foot of a wall. What was worn more stays so. Before the ground is first drawn, and after `set_terrain`.
    pub fn wear(&mut self, corners: [Vec2; 2], much: impl Fn(Vec2) -> f32) {
        let Some(terrain) = &mut self.terrain else { return };
        let side = terrain.map_side();
        terrain.worn.resize(side * side, 0);
        let half = side as f32 * 0.5;
        let low = (corners[0].min(corners[1]) + half).floor().max(Vec2::ZERO);
        let high = (corners[0].max(corners[1]) + half).ceil().min(Vec2::splat(side as f32));
        for z in low.y as usize..high.y as usize {
            for x in low.x as usize..high.x as usize {
                let much = much(Vec2::new(x as f32 + 0.5, z as f32 + 0.5) - half).clamp(0.0, 1.0);
                let worn = &mut terrain.worn[z * side + x];
                *worn = (*worn).max((much * 255.0).round() as u8);
            }
        }
    }

    /// How much of the ground there is grown over, 0 to 1, as it is drawn: for what is planted to stand where turf is
    /// thick. 1 where the world has no cover.
    pub fn grown_at(&self, x: f32, z: f32) -> f32 {
        let (Some(cover), Some(terrain)) = (&self.cover, &self.terrain) else { return 1.0 };
        let p = Vec2::new(x, z);
        let lie = noise(p * 0.037 + 40.0) * 0.5 + noise(p * 0.16) * 0.3 + noise(p * 0.9) * 0.2;
        let trod = {
            let t = ((noise(p * 0.21 + 57.0) * 0.65 + noise(p * 0.73 + 8.0) * 0.35 - 0.2) / 0.6).clamp(0.0, 1.0);
            terrain.worn_at(x, z) * (0.45 + 1.25 * t * t * (3.0 - 2.0 * t))
        };
        ((lie - 0.5) * 2.6 + cover.much * 2.0 - 0.5 - trod * 1.5).clamp(0.0, 1.0)
    }

    /// The ground's own edge over what is laid on it, as earth and grass creep over paving and rain throws soil up the
    /// foot of a wall: strips along three lines of as many points. From the first, in the ground, up to the second, over
    /// the edge, it is whole; from there it is ragged, and gone at the third. On a slope it is bare earth. They are
    /// drawn up to `reach` metres off, and are nothing to walk into.
    pub fn add_verge(&mut self, strips: &[[Vec<Vec3>; 3]], reach: f32) {
        // by squares of ground, so that those out of sight are left out, and not so many that asking costs more
        const SIDE: f32 = 160.0;
        let mut tiles = std::collections::BTreeMap::<(i32, i32), Mesh>::new();
        for strip in strips {
            let (mut from, mut last) = (0, None);
            while from + 1 < strip[0].len() {
                // as far on as the points between lie on a straight line: most streets need few. (To the side what is
                // ragged may be further off it than up or down, and the foot is in the ground.)
                let lies = |to: usize, i: usize| {
                    strip.iter().zip([0.1, 0.035, 0.035]).all(|(line, high)| {
                        let (off, along) = (line[i] - line[from], line[to] - line[from]);
                        let share = off.with_y(0.0).dot(along) / along.with_y(0.0).length_squared().max(1e-6);
                        let off = off - along * share;
                        off.y.abs() < high && off.with_y(0.0).length() < 0.12
                    })
                };
                let to = (from + 2..strip[0].len().min(from + 25)).take_while(|&to| (from + 1..to).all(|i| lies(to, i))).last().unwrap_or(from + 1);
                let key = [strip[0][from].x, strip[0][from].z].map(|v| (v / SIDE).floor() as i32);
                let mesh = tiles.entry((key[0], key[1])).or_insert_with(|| Mesh::new(Vec::new(), Vec::new(), None));
                let corner = Vec3::new((key[0] as f32 + 0.5) * SIDE, 0.0, (key[1] as f32 + 0.5) * SIDE);
                let along = strip[1][to] - strip[1][from];
                let mut row = |i: usize| {
                    let [foot, edge, gone] = strip.each_ref().map(|line| line[i]);
                    // up, and on the bank against a wall out of it
                    let up = along.cross(gone - edge).normalize_or(Vec3::Y);
                    let up = if up.y < 0.0 { -up } else { up };
                    for (p, normal, uv) in [(foot, Vec3::Y, [0.0, 0.0]), (edge, up, [0.0, 1.0]), (gone, up, [1.0, 1.0])] {
                        mesh.vertices.push(Vertex { pos: (p - corner).to_array(), normal: normal.to_array(), color: [1.0; 3], uv });
                    }
                    mesh.vertices.len() as u32 - 3
                };
                let a = match last {
                    Some((of, a)) if of == key => a,
                    _ => row(from),
                };
                let b = row(to);
                mesh.indices.extend([a, b, b + 1, a, b + 1, a + 1, a + 1, b + 1, b + 2, a + 1, b + 2, a + 2]);
                (from, last) = (to, Some((key, b)));
            }
        }
        for (key, mesh) in tiles {
            let mesh = self.add_mesh(mesh);
            let at = Vec3::new((key.0 as f32 + 0.5) * SIDE, 0.0, (key.1 as f32 + 0.5) * SIDE);
            self.add_batch(Batch { name: "verge".into(), levels: vec![(mesh, reach + SIDE * 0.71)], instances: vec![Mat4::from_translation(at)], look: Look::Verge, shadows: false });
        }
    }

    /// What the shader is told: how much is covered and its colours, how far across its picture is, and how far off
    /// the last tufts stand.
    pub(crate) fn cover_told(&self) -> [[f32; 4]; 3] {
        let with = |[a, b, c]: [f32; 3], w: f32| [a, b, c, w];
        let cover = self.cover.unwrap_or(Cover { much: 0.0, ..Cover::default() });
        [with(cover.lush, cover.much), with(cover.dry, cover.across), [self.grass.as_ref().map_or(0.0, |g| g.reach()), 0.0, 0.0, 0.0]]
    }
}

/// Changes whenever what `turf` draws does: it is kept by it.
const TURF: &[u8] = b"turf 1";

/// Both pictures of it as the card is to have them; of one texel each where the rest of the ground's are.
pub(crate) fn turf_packed(whole: bool, blocks: bool) -> [Packed; 2] {
    if !whole {
        return [([64, 64, 64, 255], Kind::Colour), ([128, 128, 255, 255], Kind::Relief)].map(|(texel, kind)| Packed::new(RgbaImage::from_pixel(1, 1, image::Rgba(texel)), kind, blocks));
    }
    let made = std::cell::OnceCell::new();
    [Kind::Colour, Kind::Relief].map(|kind| {
        let picture = || made.get_or_init(|| turf(1024))[usize::from(kind == Kind::Relief)].clone();
        match blocks {
            true => packed(Key::of(TURF), kind, || Some(picture())).expect("a picture"),
            false => Packed::new(picture(), kind, false),
        }
    })
}

struct Dice(u32);

impl Dice {
    fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / 16_777_216.0
    }

    fn range(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.f()
    }
}

/// Turf seen from above, its colours and its relief, in pictures that go on into themselves: thatch, blades that lie
/// every which way over each other, and small leaves among them. A quarter bright on the whole, for `Cover`'s colours to be
/// multiplied by.
fn turf(side: u32) -> [RgbaImage; 2] {
    let n = side as usize;
    let mut dice = Dice(0x9e37_79b9);
    let (mut high, mut color) = (vec![0.0f32; n * n], vec![Vec3::ZERO; n * n]);
    let scale = side as f32 / 1024.0;
    for k in 0..n * n {
        let v = dice.f();
        (high[k], color[k]) = (v * 0.08, Vec3::new(0.34, 0.27, 0.15) * (0.25 + 0.35 * v));
    }
    let mut spot = |at: Vec2, h: f32, c: Vec3| {
        let [x, y] = [at.x, at.y].map(|v| (v.floor() as i32).rem_euclid(side as i32) as usize);
        let k = y * n + x;
        if h > high[k] {
            (high[k], color[k]) = (h, c);
        }
    };
    const BLADES: usize = 30_000;
    for i in 0..BLADES {
        let base = i as f32 / BLADES as f32 * 0.5;
        let mut at = Vec2::new(dice.f(), dice.f()) * side as f32;
        let mut way = dice.range(0.0, std::f32::consts::TAU);
        let (long, wide, bend) = (dice.range(28.0, 92.0) * scale, dice.range(1.3, 2.7) * scale, dice.range(-0.016, 0.016) / scale);
        let straw = dice.f() < 0.13;
        let green = Vec3::new(0.62, 1.0, 0.24).lerp(Vec3::new(1.0, 1.12, 0.36), dice.f());
        let own = if straw { Vec3::new(1.3, 1.05, 0.52) } else { green } * dice.range(0.7, 1.15);
        let steps = long.ceil() as usize;
        for s in 0..steps {
            let t = s as f32 / steps as f32;
            way += bend;
            let along = Vec2::from_angle(way);
            at += along;
            // up to its middle and over again
            let h = base + 0.12 + 0.4 * (t * 2.4).sin().max(0.0);
            let half = wide * (1.0 - t * t).max(0.15);
            for w in 0..=(half * 2.0) as i32 {
                let off = w as f32 - half;
                // lit from one side, with a rib down it
                let shade = (0.42 + 0.75 * t.min(0.8)) * (1.0 + 0.22 * off / half.max(1.0));
                spot(at + along.perp() * off, h - off.abs() * 0.01, own * shade);
            }
        }
    }
    for _ in 0..620 {
        // three to five leaves about a stalk
        let (middle, count, turn) = (Vec2::new(dice.f(), dice.f()) * side as f32, 3 + (dice.f() * 3.0) as usize, dice.f() * 6.0);
        let (long, h) = (dice.range(7.0, 17.0) * scale, dice.range(0.45, 0.85));
        let own = Vec3::new(0.5, 1.0, 0.26) * dice.range(0.55, 1.0);
        for leaf in 0..count {
            let along = Vec2::from_angle(turn + leaf as f32 * std::f32::consts::TAU / count as f32);
            let r = long.ceil() as i32;
            for (x, y) in (0..=2 * r).flat_map(|x| (-r..=r).map(move |y| (x as f32 * 0.5, y as f32 * 0.5))) {
                let (u, v) = (x / long, y / (long * 0.42));
                if (u * 2.0 - 1.0).powi(2) + v * v > 1.0 {
                    continue;
                }
                let rib = if v.abs() < 0.12 { 1.2 } else { 0.8 + 0.3 * u - 0.12 * v };
                spot(middle + along * x + along.perp() * y, h + 0.1 * u - 0.08 * v.abs(), own * rib);
            }
        }
    }
    // darker the deeper it lies
    for (c, h) in color.iter_mut().zip(&high) {
        *c *= 0.3 + 0.95 * h.min(0.9);
    }
    let mean = color.iter().sum::<Vec3>() / (n * n) as f32;
    let level = |x: usize, y: usize| high[(y % n) * n + x % n];
    let texel = |[r, g, b]: [f32; 3]| image::Rgba([r, g, b, 1.0].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
    let colours = RgbaImage::from_fn(side, side, |x, y| texel((color[y as usize * n + x as usize] / mean * 0.25).to_array().map(|v| v.max(0.0).powf(1.0 / 2.2))));
    let relief = RgbaImage::from_fn(side, side, |x, y| {
        let (x, y) = (x as usize + n, y as usize + n);
        let slope = Vec2::new(level(x - 1, y) - level(x + 1, y), level(x, y + 1) - level(x, y - 1)) * 1.6;
        texel((slope.extend(1.0).normalize() * 0.5 + 0.5).to_array())
    });
    [colours, relief]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Terrain;

    #[test]
    fn turf_goes_on_into_itself_and_is_a_quarter_bright() {
        let [colours, relief] = turf(256);
        let light = |p: &image::Rgba<u8>| p.0[..3].iter().map(|&v| (v as f32 / 255.0).powf(2.2)).sum::<f32>() / 3.0;
        let mean = colours.pixels().map(light).sum::<f32>() / (256.0 * 256.0);
        assert!((0.2..0.27).contains(&mean), "{mean}");
        // across the join it changes no more than it does elsewhere
        let step = |a: u32, b: u32| (0..256).map(|y| (light(colours.get_pixel(a, y)) - light(colours.get_pixel(b, y))).abs()).sum::<f32>();
        assert!(step(255, 0) < step(100, 101) * 1.6 && step(255, 0) > 0.0);
        assert!(relief.pixels().all(|p| p.0[2] > 127), "it faces up");
    }

    #[test]
    fn ground_that_is_worn_is_bare_and_the_rest_is_grown() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(40, 2.0, |_, _| 0.0));
        assert_eq!(world.grown_at(0.0, 0.0), 1.0, "with no cover nothing is asked of it");
        world.cover = Some(Cover { much: 0.9, ..Cover::default() });
        let before = world.grown_at(20.0, 5.0);
        world.wear([Vec2::splat(-6.0), Vec2::splat(6.0)], |p| 2.0 - p.length() / 3.0);
        let trodden = (-2..=2).map(|x| world.grown_at(x as f32, 0.0)).sum::<f32>() / 5.0;
        assert!(trodden < 0.45 && world.grown_at(20.0, 5.0) == before && before > 0.5);
        // off its end nobody falls over it
        world.wear([Vec2::splat(-600.0), Vec2::splat(-50.0)], |_| 1.0);
        world.grown_at(500.0, 500.0);
    }

    #[test]
    fn tufts_thin_out_and_end() {
        assert!(left(5.0, 44.0) == 1.0 && left(44.0, 44.0) == 0.0);
        let far: Vec<f32> = (0..45).map(|d| left(d as f32, 44.0)).collect();
        assert!(far.windows(2).all(|w| w[1] <= w[0]));
    }
}
