//! The pieces of a picture that a mesh shows, cut out and laid side by side on a small one. What is cut from
//! a character shows a few islands of a picture that has all of them from head to foot, and painted anew
//! (`World::repaint`) it need not have the rest again.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use image::RgbaImage;
use image::imageops::{FilterType, crop_imm, replace, resize};
use rapier3d::glamx::Vec2;

use crate::Mesh;

/// They are cut on a grid of so many squares a side, whatever the size of the picture: a material's differ.
const GRID: u32 = 64;

/// Of each piece where it is, how large, and where it goes, in squares; and how many the new picture has a side.
#[derive(Clone)]
pub(crate) struct Pieces {
    each: Rc<Vec<[[u32; 2]; 3]>>,
    side: u32,
}

impl Pieces {
    /// Those that `mesh` shows, whose places on the picture are moved to where they will be. None, and it is as
    /// it was, if they are most of the picture or go past its edge.
    pub fn of(mesh: &mut Mesh) -> Option<Pieces> {
        fn root(of: &mut [usize], mut i: usize) -> usize {
            while of[i] != i {
                of[i] = of[of[i]];
                i = of[i];
            }
            i
        }
        // what hangs together on the picture is one piece
        let mut joined: Vec<usize> = (0..mesh.vertices.len()).collect();
        for three in mesh.indices.chunks_exact(3) {
            for next in &three[1..] {
                let (a, b) = (root(&mut joined, three[0] as usize), root(&mut joined, *next as usize));
                joined[b] = a;
            }
        }
        let shown: BTreeSet<usize> = mesh.indices.iter().map(|&i| i as usize).collect();
        let mut ends: BTreeMap<usize, [Vec2; 2]> = BTreeMap::new();
        for &i in &shown {
            let at = Vec2::from_array(mesh.vertices[i].uv);
            if at.min_element() < 0.0 || at.max_element() > 1.0 {
                return None;
            }
            let [low, high] = ends.entry(root(&mut joined, i)).or_insert([at; 2]);
            (*low, *high) = (low.min(at), high.max(at));
        }
        // with half a square round each, so that far off, where a picture is small, none runs into the next
        let grid = GRID as f32;
        let mut boxes: Vec<(usize, [u32; 2], [u32; 2])> = (ends.into_iter())
            .map(|(piece, [low, high])| {
                let from = (low * grid - 0.5).floor().max(Vec2::ZERO).as_uvec2();
                let to = (high * grid + 0.5).ceil().min(Vec2::splat(grid)).as_uvec2();
                (piece, from.to_array(), (to - from).to_array())
            })
            .collect();
        // the tallest first, in rows, on the smallest square that holds them
        boxes.sort_by_key(|b| std::cmp::Reverse(b.2[1]));
        let laid = |side: u32| {
            let (mut x, mut y, mut tall) = (0, 0, 0);
            let mut to = Vec::new();
            for (_, _, [w, h]) in &boxes {
                if x + w > side {
                    (x, y, tall) = (0, y + tall, 0);
                }
                if x + w > side || y + h > side {
                    return None;
                }
                to.push([x, y]);
                (x, tall) = (x + w, tall.max(*h));
            }
            Some((side, to))
        };
        let (side, to) = [4, 8, 16, 32].into_iter().find_map(laid).filter(|_| !boxes.is_empty())?;
        let moved: BTreeMap<usize, Vec2> = (boxes.iter().zip(&to))
            .map(|((piece, from, _), to)| (*piece, Vec2::new(to[0] as f32 - from[0] as f32, to[1] as f32 - from[1] as f32)))
            .collect();
        for &i in &shown {
            let by = moved[&root(&mut joined, i)];
            let uv = &mut mesh.vertices[i].uv;
            *uv = ((Vec2::from_array(*uv) * grid + by) / side as f32).to_array();
        }
        Some(Pieces { each: Rc::new(boxes.iter().zip(to).map(|(b, to)| [b.1, b.2, to]).collect()), side })
    }

    /// The picture with only them on it.
    pub fn cut(&self, picture: &RgbaImage) -> RgbaImage {
        // (one that the grid does not divide is made a little larger)
        let [w, h] = [picture.width(), picture.height()].map(|n| n.div_ceil(GRID));
        let whole = (w * GRID, h * GRID);
        let picture = if picture.dimensions() == whole { Cow::Borrowed(picture) } else { Cow::Owned(resize(picture, whole.0, whole.1, FilterType::Triangle)) };
        let [from, size, _] = self.each[0];
        let between = *picture.get_pixel((from[0] * 2 + size[0]) * w / 2, (from[1] * 2 + size[1]) * h / 2);
        let mut made = RgbaImage::from_pixel(self.side * w, self.side * h, between);
        for [from, size, to] in self.each.iter() {
            let piece = crop_imm(&*picture, from[0] * w, from[1] * h, size[0] * w, size[1] * h).to_image();
            replace(&mut made, &piece, (to[0] * w) as i64, (to[1] * h) as i64);
        }
        made
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vertex;

    #[test]
    fn a_patch_shows_the_same_off_a_picture_with_only_its_pieces() {
        // two bits of a face that are far from each other on the picture, one of them at its edge
        let corner = |u: f32, v: f32| Vertex { pos: [u, v, 0.0], normal: [0.0, 0.0, 1.0], color: [1.0; 3], uv: [u, v] };
        let bit = |u: f32, v: f32| [corner(u, v), corner(u + 0.05, v), corner(u, v + 0.08)];
        let made = || Mesh::new([bit(0.0, 0.0), bit(0.9, 0.7)].concat(), (0..6).collect(), None);
        for (wide, high) in [(1024, 1024), (512, 2048), (300, 200)] {
            let picture = RgbaImage::from_fn(wide, high, |x, y| image::Rgba([(x * 255 / wide) as u8, (y * 255 / high) as u8, 9, 255]));
            let mut patch = made();
            let small = Pieces::of(&mut patch).expect("two small pieces").cut(&picture);
            assert!(small.width() * small.height() * 30 < 1024 * 1024 * 2, "{:?}", small.dimensions());
            for (was, now) in made().vertices.iter().zip(&patch.vertices) {
                let seen = |of: &RgbaImage, uv: [f32; 2]| of.get_pixel(((uv[0] * of.width() as f32) as u32).min(of.width() - 1), ((uv[1] * of.height() as f32) as u32).min(of.height() - 1)).0;
                let (a, b) = (seen(&picture, was.uv), seen(&small, now.uv));
                assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 3), "{a:?} {b:?} of {wide}x{high}");
            }
        }
        // one that shows most of it keeps it, and so does one that goes round and round it
        for (wide, by) in [(0.95, 0.0), (0.05, 2.0)] {
            let mut all = Mesh::new(vec![corner(by, by), corner(by + wide, by), corner(by, by + wide)], vec![0, 1, 2], None);
            let was = all.vertices.clone();
            assert!(Pieces::of(&mut all).is_none() && all.vertices.iter().zip(&was).all(|(a, b)| a.uv == b.uv));
        }
    }
}
