//! Relief for surfaces that have none: worked out from their colours, or taken from another picture,
//! and made steeper or gentler. What is made is a normal map like any other, so that it is packed and
//! kept as those are (`pack.rs`), and costs a frame no more than the flat one it stands in for.

use std::collections::HashMap;
use std::path::PathBuf;

use image::RgbaImage;
use rapier3d::glamx::{Vec2, Vec3};

use crate::pack::Key;
use crate::world::{Material, Picture, from_file};
use crate::{Look, Mesh, World};

/// Part of the key of what is made here: change it when that changes.
const VERSION: u32 = 1;
/// A texel darker than what is round it by more than this, as a logarithm, is as deep as it gets: a hole
/// painted black is no deeper than a crack.
const DEEPEST: f32 = 1.2;
/// How far something bright stands out, for how deep something as dark goes.
const RAISED: f32 = 0.25;

/// How relief is read from a picture's colours: what is darker than what is round it lies deeper.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Relief {
    /// How steep it is: at 1 the side of a dark crack leans some 20 degrees.
    pub strength: f32,
    /// Texels past which a change of colour is shading or a stain and not relief.
    pub wide: u32,
    /// Differences smaller than this are paint, as the grain of planed wood is: a share of the brightness.
    pub paint: f32,
    /// Keep it at half the picture's size, for a quarter of the memory.
    pub half: bool,
}

impl Default for Relief {
    fn default() -> Relief {
        Relief { strength: 1.0, wide: 16, paint: 0.1, half: false }
    }
}

impl Relief {
    fn key(&self) -> Key {
        Key::of(format!("relief {VERSION} {self:?}").as_bytes())
    }

    /// The normal map of a picture of colours, in the glTF (OpenGL) convention. The picture is taken to
    /// repeat, so that there is no seam where it does.
    fn of(&self, colours: &RgbaImage) -> RgbaImage {
        let (mut width, mut height) = colours.dimensions();
        let mut deep = self.depths(colours);
        let mut steep = self.strength;
        if self.half && width % 2 == 0 && height % 2 == 0 {
            let at = |x: u32, y: u32| deep[(y * width + x) as usize];
            let half = |x: u32, y: u32| (at(2 * x, 2 * y) + at(2 * x + 1, 2 * y) + at(2 * x, 2 * y + 1) + at(2 * x + 1, 2 * y + 1)) * 0.25;
            deep = (0..height / 2).flat_map(|y| (0..width / 2).map(move |x| (x, y))).map(|(x, y)| half(x, y)).collect();
            (width, height) = (width / 2, height / 2);
            // the next texel is twice as far off
            steep *= 0.5;
        }
        let at = |x: u32, y: u32| deep[(y % height * width + x % width) as usize];
        RgbaImage::from_fn(width, height, |x, y| {
            let across = (at(x + 1, y) - at(x + width - 1, y)) * 0.5 * steep;
            // rows go down, and the map's green goes up
            let up = (at(x, y + height - 1) - at(x, y + 1)) * 0.5 * steep;
            told(Vec3::new(-across, -up, 1.0).normalize())
        })
    }

    /// How high each texel lies: 0 is level with what is round it.
    fn depths(&self, colours: &RgbaImage) -> Vec<f32> {
        let size = colours.dimensions();
        let bright = |p: &image::Rgba<u8>| (p[0] as f32 * 0.3 + p[1] as f32 * 0.59 + p[2] as f32 * 0.11) / 255.0;
        // a hole is as bright as the rest, or its edge would be a cliff
        let whole = colours.pixels().filter(|p| p[3] > 127);
        let (sum, count) = whole.fold((0.0f64, 0u32), |(s, n), p| (s + bright(p) as f64, n + 1));
        let usual = (sum / count.max(1) as f64) as f32;
        let light: Vec<f32> = colours.pixels().map(|p| (if p[3] > 127 { bright(p) } else { usual } + 0.04).ln()).collect();
        let round = blurred(light.clone(), size, self.wide.max(1));
        let high = light.iter().zip(&round).map(|(own, round)| {
            let by = own - round;
            if by < 0.0 { (by + self.paint).clamp(-DEEPEST, 0.0) } else { (by - self.paint).clamp(0.0, DEEPEST) * RAISED }
        });
        // the picture's own noise is not relief, and a crack has sides
        blurred(high.collect(), size, 1)
    }
}

/// A way a surface leans, as a normal map tells it.
fn told(way: Vec3) -> image::Rgba<u8> {
    let [x, y, z] = way.to_array().map(|v| ((v + 1.0) * 127.5).round() as u8);
    image::Rgba([x, y, z, 255])
}

/// The mean of what is within `reach` of each texel, three times over, which is nearly a bell; past an edge
/// the picture starts again.
fn blurred(mut from: Vec<f32>, (width, height): (u32, u32), reach: u32) -> Vec<f32> {
    let (width, height) = (width as usize, height as usize);
    let mut to = vec![0.0; from.len()];
    let line = |from: &[f32], to: &mut [f32], start: usize, step: usize, count: usize| {
        let reach = (reach as usize).min((count - 1) / 2);
        let at = |i: usize| from[start + i % count * step] as f64;
        let mut sum: f64 = (0..=2 * reach).map(|i| at(i + count - reach)).sum();
        for i in 0..count {
            to[start + i * step] = (sum / (2 * reach + 1) as f64) as f32;
            sum += at(i + reach + 1) - at(i + count - reach);
        }
    };
    for _ in 0..3 {
        (0..height).for_each(|y| line(&from, &mut to, y * width, 1, width));
        (0..width).for_each(|x| line(&to, &mut from, x, width, height));
    }
    from
}

/// `picture` with something made of its pixels, kept under a name of its own.
fn remade(picture: &Picture, key: Key, make: impl Fn(RgbaImage) -> RgbaImage + 'static) -> Picture {
    let (from, read) = (picture.clone(), picture.clone());
    Picture::keyed(move || Some(from.key().or_else(|| Some(Key::of(&from()?)))?.and(key)), move || read().map(&make))
}

/// `picture`, a normal map, with every lean so many times as steep.
fn steeper(picture: &Picture, by: f32) -> Picture {
    remade(picture, Key::of(format!("steeper {VERSION} {by}").as_bytes()), move |mut map| {
        for p in map.pixels_mut() {
            let [x, y, z] = [p[0], p[1], p[2]].map(|v| v as f32 / 127.5 - 1.0);
            *p = told(Vec3::new(x * by, y * by, z.max(0.01)).normalize());
        }
        map
    })
}

impl World {
    /// Give a material relief worked out from its own picture: what is dark in it lies deep. For a surface
    /// that comes with no normal map; one it has is replaced. Not for what is only painted on: writing,
    /// stripes, faces.
    pub fn add_relief(&mut self, material: usize, relief: Relief) {
        self.relief_of("add_relief", material, |m| m.normal = Some(remade(&m.color, relief.key(), move |p| relief.of(&p))));
    }

    /// Make the relief a material has so many times as steep (under 1, gentler). One with none stays flat.
    pub fn deepen_relief(&mut self, material: usize, by: f32) {
        self.relief_of("deepen_relief", material, |m| m.normal = m.normal.as_ref().map(|n| steeper(n, by)));
    }

    fn relief_of(&mut self, asked: &str, material: usize, change: impl FnOnce(&mut Material)) {
        let count = self.materials.len();
        match self.materials.get_mut(material) {
            Some(found) => change(found),
            None => self.mistake(format!("{asked}: there is no material {material}, of {count}")),
        }
    }

    /// A material with no picture, only relief, from the normal map in `file`: for a mesh coloured by its
    /// vertices. `Mesh::grained` lays it on one whose corners say nothing of where a picture goes.
    pub fn add_relief_file(&mut self, file: impl Into<PathBuf>) -> usize {
        let id = self.add_material(RgbaImage::from_pixel(1, 1, image::Rgba([255; 4])));
        self.materials[id].normal = Some(from_file(file.into()));
        id
    }

    /// `walls.relief`: how far the relief on a thing, a batch or the ground leans over the whole of its
    /// picture, in degrees (root mean square). 0 where it is flat.
    pub(crate) fn relief_value(&self, name: &str) -> Option<f32> {
        let thing = self.things.iter().find(|t| t.name == name);
        let normal = if thing.is_some_and(|t| t.look == Look::Ground) {
            self.normals.as_ref().map(|n| from_file(n[0].clone()))
        } else {
            let batch = || self.batches.iter().find(|b| b.name == name)?.levels.first().map(|l| l.0);
            let mesh = thing.map(|t| t.mesh).or_else(batch)?;
            self.meshes.head(mesh).material.and_then(|m| self.materials.get(m)?.normal.clone())
        };
        let Some(map) = normal.and_then(|n| n()) else { return Some(0.0) };
        let lean = |p: &image::Rgba<u8>| [p[0], p[1]].map(|v| (v as f64 / 127.5 - 1.0).powi(2)).iter().sum::<f64>();
        let mean = map.pixels().map(lean).sum::<f64>() / (map.width() * map.height()) as f64;
        Some((mean.sqrt().min(1.0) as f32).asin().to_degrees())
    }
}

impl Mesh {
    /// This mesh with a picture laid on it anew, for one made of boards and beams that says nothing of
    /// where a picture goes: along each piece, its width to so many metres, the way the grain of wood runs.
    /// What touches at its corners is one piece, and each piece has a part of the picture of its own.
    pub fn grained(mut self, metres: f32) -> Mesh {
        // the pieces: corners that a triangle joins, or that are in one place
        let mut first: Vec<usize> = (0..self.vertices.len()).collect();
        fn root(first: &mut [usize], mut i: usize) -> usize {
            while first[i] != i {
                first[i] = first[first[i]];
                i = first[i];
            }
            i
        }
        let mut places = HashMap::new();
        let shared = self.vertices.iter().enumerate().map(|(i, v)| (i, *places.entry(v.pos.map(|p| (p + 0.0).to_bits())).or_insert(i))).collect::<Vec<_>>();
        let joined = self.indices.chunks_exact(3).flat_map(|t| [(t[0], t[1]), (t[1], t[2])]).map(|(a, b)| (a as usize, b as usize));
        for (a, b) in shared.into_iter().chain(joined) {
            let (a, b) = (root(&mut first, a), root(&mut first, b));
            first[a.max(b)] = a.min(b);
        }
        // the way each runs: the longest side of its triangles that is not a slant across a face
        let at = |i: u32| Vec3::from_array(self.vertices[i as usize].pos);
        let mut runs: HashMap<usize, (f32, Vec3, Vec3)> = HashMap::new();
        for t in self.indices.chunks_exact(3) {
            let mut sides = [at(t[1]) - at(t[0]), at(t[2]) - at(t[1]), at(t[0]) - at(t[2])];
            sides.sort_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
            let run = runs.entry(root(&mut first, t[0] as usize)).or_insert((0.0, Vec3::X, at(t[0])));
            // a hair longer is no longer: which of two equal sides it is should not hang on rounding
            if sides[1].length() > run.0 * 1.001 {
                (run.0, run.1) = (sides[1].length(), sides[1].normalize_or(Vec3::X));
            }
        }
        for i in 0..self.vertices.len() {
            let from = root(&mut first, i);
            let Some(&(_, along, start)) = runs.get(&from) else { continue };
            let v = &mut self.vertices[i];
            let normal = Vec3::from_array(v.normal);
            // the end of a board has no way along it
            let along = if normal.dot(along).abs() > 0.9 { normal.any_orthonormal_vector() } else { along };
            let place = Vec3::from_array(v.pos) - start;
            let part = Vec2::new(from as f32 * 0.618, from as f32 * 0.367);
            v.uv = (Vec2::new(place.dot(along), place.dot(normal.cross(along))) / metres + part.fract()).to_array();
        }
        self
    }

    /// This mesh with a picture laid on it anew by where things are, `metres` of it to the picture: upright on
    /// what stands, down the slope of what leans, and over what lies flat. For walls, roofs and floors of flat
    /// faces, so that a picture of plaster, tiles or paving with its relief goes on from one face to the next,
    /// however a wall is turned.
    pub fn tiled(mut self, metres: f32) -> Mesh {
        for v in &mut self.vertices {
            let (pos, normal) = (Vec3::from_array(v.pos), Vec3::from_array(v.normal));
            let across = Vec3::Y.cross(normal).normalize_or(Vec3::X);
            v.uv = [pos.dot(across) / metres, -pos.dot(normal.cross(across)) / metres];
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lean(map: &RgbaImage, x: u32, y: u32) -> [i32; 2] {
        let p = map.get_pixel(x, y);
        [p[0] as i32 - 128, p[1] as i32 - 128]
    }

    fn grey(side: u32, of: impl Fn(u32, u32) -> u8) -> RgbaImage {
        RgbaImage::from_fn(side, side, |x, y| {
            let v = of(x, y);
            image::Rgba([v, v, v, 255])
        })
    }

    #[test]
    fn a_flat_picture_and_a_slow_change_of_colour_give_flat_relief() {
        let flat = Relief::default().of(&grey(64, |_, _| 140));
        assert!(flat.pixels().all(|p| p.0 == [128, 128, 255, 255]), "{:?}", flat.get_pixel(0, 0));
        // shaded from side to side and back, and with a faint grain painted on
        let shaded = grey(256, |x, y| (120.0 + 50.0 * (x as f32 / 256.0 * std::f32::consts::TAU).sin() + (y % 4) as f32) as u8);
        let map = Relief::default().of(&shaded);
        assert!(map.pixels().all(|p| p[0].abs_diff(128) <= 3 && p[1].abs_diff(128) <= 3));
    }

    #[test]
    fn a_dark_line_is_a_groove_that_leans_in_from_both_sides() {
        for half in [false, true] {
            let relief = Relief { half, ..Relief::default() };
            let of = if half { 2 } else { 1 };
            // up and down the picture: its left side leans to the right (+x), its right side to the left
            let map = relief.of(&grey(64, |x, _| if x.abs_diff(32) < 2 { 40 } else { 160 }));
            let (left, right) = (lean(&map, 29 / of, 20 / of), lean(&map, 34 / of, 20 / of));
            assert!(left[0] > 10 && right[0] < -10, "{left:?} {right:?} half {half}");
            assert!(left[1].abs() <= 1 && right[1].abs() <= 1);
            // across it: what is over it leans down (-y), what is under it up
            let map = relief.of(&grey(64, |_, y| if y.abs_diff(32) < 2 { 40 } else { 160 }));
            let (over, under) = (lean(&map, 20 / of, 29 / of), lean(&map, 20 / of, 34 / of));
            assert!(over[1] < -10 && under[1] > 10, "{over:?} {under:?} half {half}");
            // far from it, level
            assert_eq!(lean(&map, 20 / of, 4 / of), [0, 0]);
        }
    }

    #[test]
    fn a_picture_that_repeats_has_no_seam_and_a_hole_no_cliff() {
        // a line on the edge itself is the same groove as one in the middle
        let line = |at: u32| Relief::default().of(&grey(64, move |x, _| if (x + 64 - at) % 64 < 2 { 40 } else { 160 }));
        let (edge, middle) = (line(63), line(31));
        for x in 0..64 {
            assert_eq!(edge.get_pixel((x + 32) % 64, 9), middle.get_pixel(x, 9), "{x}");
        }
        let mut holed = grey(64, |_, _| 160);
        holed.enumerate_pixels_mut().filter(|(x, ..)| *x < 20).for_each(|(.., p)| *p = image::Rgba([0; 4]));
        assert!(Relief::default().of(&holed).pixels().all(|p| p[0] == 128));
    }

    #[test]
    fn the_same_is_asked_for_by_the_same_name_and_another_by_another() {
        let mut world = World::new();
        let made = world.add_material(grey(64, |x, _| (x * 4) as u8));
        let key = |world: &World| world.materials[made].normal.as_ref().unwrap().key().unwrap();
        let mut keys = Vec::new();
        for relief in [Relief::default(), Relief { strength: 2.0, ..Relief::default() }, Relief { half: true, ..Relief::default() }] {
            world.add_relief(made, relief);
            let first = key(&world);
            world.add_relief(made, relief);
            assert_eq!(key(&world), first);
            keys.push(first);
        }
        world.deepen_relief(made, 2.0);
        keys.push(key(&world));
        for (i, a) in keys.iter().enumerate() {
            assert!(keys[..i].iter().all(|b| a != b), "{i}");
        }
    }

    #[test]
    fn what_is_kept_is_what_was_made() {
        use crate::pack::{Kind, packed};
        let mut world = World::new();
        // of this run alone, so that it is not there yet
        let run = std::process::id();
        let line = world.add_material(grey(128, move |x, y| if x % 32 < 2 { 40 } else { 160 + ((x + y + run) % 7) as u8 }));
        world.add_relief(line, Relief::default());
        let picture = world.materials[line].normal.clone().unwrap();
        let key = picture.key().unwrap();
        let made = packed(key, Kind::Relief, || picture()).unwrap();
        assert_eq!(made.size, (128, 128));
        assert_eq!(packed(key, Kind::Relief, || panic!("it is kept")), Some(made));
    }

    #[test]
    fn a_relief_is_made_steeper_and_says_how_steep_it_is() {
        let mut world = World::new();
        let line = world.add_material(grey(64, |x, _| if x % 16 < 2 { 40 } else { 160 }));
        let mut mesh = Mesh::cuboid(Vec3::ONE, [1.0; 3]);
        mesh.material = Some(line);
        let mesh = world.add_mesh(mesh);
        world.add_static("wall", mesh, rapier3d::glamx::Mat4::IDENTITY, None);
        assert_eq!(world.value("wall.relief"), Some(0.0));
        world.add_relief(line, Relief::default());
        let was = world.value("wall.relief").unwrap();
        world.deepen_relief(line, 2.0);
        let now = world.value("wall.relief").unwrap();
        assert!(was > 3.0 && now > was * 1.6 && now < was * 2.1, "{was} {now}");
        world.add_relief(99, Relief::default());
        assert_eq!(world.mistakes.len(), 1);
    }

    /// The side of a groove that faces the sun is the light one, however the picture is laid: straight, its
    /// mirror image, and turned on its side.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_groove_is_lit_on_the_side_that_faces_the_sun_in_a_mirrored_picture_too() {
        const LAID: [fn(f32, f32) -> [f32; 2]; 4] = [|u, v| [u, v], |u, v| [-u, v], |u, v| [v, u], |u, v| [-v, u]];
        for (k, laid) in LAID.into_iter().enumerate() {
            let mut world = World::new();
            let line = world.add_material(grey(32, |x, _| if x.abs_diff(16) < 3 { 30 } else { 160 }));
            world.add_relief(line, Relief { strength: 2.0, ..Relief::default() });
            // the groove alone, on white
            world.materials[line].color = Picture::new(|| Some(RgbaImage::from_pixel(1, 1, image::Rgba([255; 4]))));
            let corner = |x: f32, y: f32| crate::Vertex { pos: [x, y, 0.0], normal: [0.0, 0.0, -1.0], color: [0.2; 3], uv: laid(x * 0.5 + 0.5, y * 0.5 + 0.5) };
            let sheet = vec![corner(1.0, -1.0), corner(-1.0, -1.0), corner(-1.0, 1.0), corner(1.0, 1.0)];
            let mesh = world.add_mesh(Mesh::new(sheet, vec![0, 1, 2, 0, 2, 3], Some(line)));
            world.add_static("sheet", mesh, rapier3d::glamx::Mat4::from_translation(Vec3::Y * 10.0), None);
            world.camera.fixed = Some((Vec3::new(0.0, 10.0, -4.0), Vec3::Y * 10.0));
            let frame = crate::Renderer::offscreen().capture(&world, 320, 180);
            let light = |x: usize, y: usize| frame.rgba[4 * (y * 320 + x)..][..3].iter().map(|&v| v as i32).sum::<i32>();
            // across the groove: to the right on the screen (-x), or down it
            let across = |d: usize| (0..9).map(|i| if k < 2 { light(140 + d, 86 + i) } else { light(156 + i, 70 + d) }).sum::<i32>();
            let brightest = (0..40).max_by_key(|&d| across(d)).unwrap();
            let darkest = (0..40).min_by_key(|&d| across(d)).unwrap();
            // the sun is at +x and overhead: the far side faces it, to the right or below
            assert!(brightest > darkest + 3 && across(brightest) > across(darkest) + 100, "{k}: {brightest} {darkest}, {} {}", across(brightest), across(darkest));
        }
    }

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn no_groove_is_lit_in_a_face_turned_from_the_sun() {
        let mut world = World::new();
        let line = world.add_material(grey(32, |x, _| if x.abs_diff(16) < 3 { 30 } else { 160 }));
        world.add_relief(line, Relief { strength: 6.0, ..Relief::default() });
        world.materials[line].color = Picture::new(|| Some(RgbaImage::from_pixel(1, 1, image::Rgba([255; 4]))));
        // the sun is at -z, and this looks to +z
        let corner = |x: f32, y: f32| crate::Vertex { pos: [x, y, 0.0], normal: [0.0, 0.0, 1.0], color: [0.2; 3], uv: [x * 0.5 + 0.5, y * 0.5 + 0.5] };
        let sheet = vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
        let mesh = world.add_mesh(Mesh::new(sheet, vec![0, 1, 2, 0, 2, 3], Some(line)));
        world.add_static("sheet", mesh, rapier3d::glamx::Mat4::from_translation(Vec3::Y * 10.0), None);
        world.camera.fixed = Some((Vec3::new(0.0, 10.0, 4.0), Vec3::Y * 10.0));
        let frame = crate::Renderer::offscreen().capture(&world, 320, 180);
        let light = |x: usize| frame.rgba[4 * (90 * 320 + x)..][..3].iter().map(|&v| v as i32).sum::<i32>();
        let (flat, most) = (light(135), (140..180).map(light).max().unwrap());
        assert!(most < flat + 25, "{most} in the groove, {flat} beside it");
    }

    #[test]
    fn a_picture_runs_along_each_board() {
        use crate::Pose;
        let long = |mesh: &Mesh, from: usize| {
            // the most the picture runs along and across the broad faces of the box from `from`
            let faces = mesh.vertices[from..from + 24].chunks(4);
            faces.map(|f| [0, 1].map(|k| f.iter().map(|v| v.uv[k]).fold(f32::MIN, f32::max) - f.iter().map(|v| v.uv[k]).fold(f32::MAX, f32::min))).fold([0.0f32; 2], |a, b| [a[0].max(b[0]), a[1].max(b[1])])
        };
        let boards = Mesh::cuboid(Vec3::new(0.1, 0.02, 1.0), [1.0; 3]).with(Mesh::cuboid(Vec3::new(1.5, 0.02, 0.1), [1.0; 3]), Pose::from_translation(Vec3::Y));
        let boards = boards.grained(2.0);
        let [first, second] = [long(&boards, 0), long(&boards, 24)];
        assert!((first[0] - 1.0).abs() < 0.001 && first[1] < 0.11, "{first:?}");
        assert!((second[0] - 1.5).abs() < 0.001 && second[1] < 0.11, "{second:?}");
        assert_ne!(boards.vertices[0].uv, boards.vertices[24].uv);
    }

    #[test]
    fn a_tiled_picture_is_upright_on_a_turned_wall_and_goes_on_past_its_corners() {
        let turn = rapier3d::glamx::Quat::from_rotation_y(0.7);
        let part = |x: f32| Mesh::cuboid(Vec3::new(1.0, 1.5, 0.1), [1.0; 3]).with(Mesh::cuboid(Vec3::new(1.0, 1.5, 0.1), [1.0; 3]), rapier3d::prelude::Pose::from_translation(Vec3::X * x));
        let wall = Mesh::new(Vec::new(), Vec::new(), None).with(part(2.0), rapier3d::prelude::Pose::from_parts(Vec3::new(3.0, 0.0, -5.0), turn)).tiled(2.0);
        let front = turn * Vec3::Z;
        let face: Vec<&crate::Vertex> = wall.vertices.iter().filter(|v| Vec3::from_array(v.normal).dot(front) > 0.99).collect();
        assert_eq!(face.len(), 8);
        for (a, b) in face.iter().flat_map(|a| face.iter().map(move |b| (a, b))) {
            // the way across it and the way down, to the metre
            let by = Vec3::from_array(b.pos) - Vec3::from_array(a.pos);
            let told = [b.uv[0] - a.uv[0], b.uv[1] - a.uv[1]].map(|v| v * 2.0);
            assert!((told[0] - by.dot(turn * Vec3::X)).abs() < 0.001 && (told[1] + by.y).abs() < 0.001, "{by} {told:?}");
        }
    }
}
