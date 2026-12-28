//! A map of the ground: a picture of it from straight above, shaded by its hills, with its water,
//! roads, bridges, woods and lines of equal height; and a view of that picture to move and zoom.
//! What is on the map besides, people and houses and whatever a game has, it draws itself at
//! `MapView::on` of where they are.
//!
//! ```ignore
//! world.add_map("map", 2048, &woods); // once the ground, the roads and the water are there
//! let mut view = MapView { middle: Vec2::ZERO, high: 400.0, at: Vec2::ZERO, size: world.screen() };
//! view.keep(world.ground_half().unwrap(), 80.0);
//! world.draw_map("map", &view, 0.0, [1.0; 4]);
//! let you = view.on(Vec2::new(feet.x, feet.z)); // on the screen
//! ```

use super::*;

/// Metres of height between two lines, and every which of them is a heavy one.
const LINES: f32 = 10.0;
const HEAVY: f32 = 5.0;
/// Where the light is that shades the hills, as on printed maps: from the top left.
const LIGHT: Vec3 = Vec3::new(-0.55, 0.62, -0.55);

/// What of a map is shown in a box on the screen. The top of the map is -Z and its right +X.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapView {
    /// The ground (x, z) in the middle of the box.
    pub middle: Vec2,
    /// Metres of ground from the box's top to its bottom.
    pub high: f32,
    /// The box's left top corner and size, in the units of `World::screen`.
    pub at: Vec2,
    pub size: Vec2,
}

impl MapView {
    /// Units of the screen to a metre.
    pub fn scale(&self) -> f32 {
        self.size.y / self.high.max(0.001)
    }

    /// Where on the screen a place on the ground (x, z) is, also when that is outside the box.
    pub fn on(&self, ground: Vec2) -> Vec2 {
        self.at + self.size * 0.5 + (ground - self.middle) * self.scale()
    }

    /// The ground (x, z) under a point of the screen.
    pub fn under(&self, screen: Vec2) -> Vec2 {
        self.middle + (screen - self.at - self.size * 0.5) / self.scale()
    }

    /// Whether a point of the screen is in the box, `within` units or more from its edges.
    pub fn holds(&self, screen: Vec2, within: f32) -> bool {
        let off = (screen - self.at - self.size * 0.5).abs();
        off.cmple(self.size * 0.5 - within).all()
    }

    /// That point, or the one in the box nearest to it on the way to the middle: where to show, at
    /// the edge, what is further off than the map goes.
    pub fn held(&self, screen: Vec2, within: f32) -> Vec2 {
        let middle = self.at + self.size * 0.5;
        let (off, room) = (screen - middle, (self.size * 0.5 - within).max(Vec2::ZERO));
        middle + off * (room / off.abs().max(Vec2::splat(1e-6))).min_element().min(1.0)
    }

    /// Move the map by so many units of the screen, as when it is dragged.
    pub fn slide(&mut self, by: Vec2) {
        self.middle -= by / self.scale();
    }

    /// Show `by` times as much detail, with the ground under a point of the screen staying there.
    pub fn zoom(&mut self, by: f32, about: Vec2) {
        let there = self.under(about);
        self.high /= by.max(0.001);
        self.middle += there - self.under(about);
    }

    /// Keep to ground that goes `half` metres each way from the origin: at the least `closest`
    /// metres from top to bottom and at the most all of it, and no further over its edge than it
    /// takes to have the whole of it in the middle.
    pub fn keep(&mut self, half: f32, closest: f32) {
        self.high = self.high.clamp(closest.min(half * 2.0), half * 2.0);
        let room = (half - self.size / self.scale() * 0.5).max(Vec2::ZERO);
        self.middle = self.middle.clamp(-room, room);
    }
}

fn blend(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    a.lerp(b, t.clamp(0.0, 1.0))
}

/// The colour of ground this high over the water, without light on it.
fn tint(high: f32) -> Vec3 {
    const BANDS: [(f32, Vec3); 6] = [
        (0.0, Vec3::new(0.80, 0.75, 0.57)),
        (1.5, Vec3::new(0.63, 0.71, 0.47)),
        (14.0, Vec3::new(0.58, 0.68, 0.45)),
        (35.0, Vec3::new(0.76, 0.73, 0.53)),
        (65.0, Vec3::new(0.70, 0.60, 0.48)),
        (120.0, Vec3::new(0.90, 0.88, 0.86)),
    ];
    let after = BANDS.iter().position(|b| b.0 > high).unwrap_or(BANDS.len() - 1).max(1);
    let (a, b) = (BANDS[after - 1], BANDS[after]);
    blend(a.1, b.1, (high - a.0) / (b.0 - a.0))
}

impl Terrain {
    /// The slope of the ground at a point, smooth from one cell to the next.
    fn lie(&self, x: f32, z: f32) -> Vec3 {
        let n = self.cells as f32 - 0.001;
        let (u, v) = (((x + self.half()) / self.cell).clamp(0.0, n), ((z + self.half()) / self.cell).clamp(0.0, n));
        let (i, j) = (u as isize, v as isize);
        let (a, b) = (u.fract(), v.fract());
        let row = |j| self.normal(i, j).lerp(self.normal(i + 1, j), a);
        row(j).lerp(row(j + 1), b).normalize_or(Vec3::Y)
    }

    /// The colour of the map at a point, `metre` metres to a pixel, `water` high and with so much
    /// wood on it.
    fn mapped(&self, x: f32, z: f32, metre: f32, water: Option<f32>, wood: f32) -> Vec3 {
        let high = self.height_at(x, z);
        if let Some(level) = water.filter(|&level| high < level) {
            let deep = level - high;
            let shore = blend(Vec3::new(0.55, 0.74, 0.80), Vec3::new(0.24, 0.45, 0.58), deep / 3.0);
            // a thin line along the shore, as wide on a flat one as on a steep one
            let lie = self.lie(x, z);
            let fall = Vec2::new(lie.x, lie.z).length() / lie.y.max(0.05);
            return blend(Vec3::new(0.27, 0.46, 0.55), shore, deep / (fall * metre * 1.5).max(0.001));
        }
        let over = high - water.unwrap_or(0.0);
        let own = self.is_painted().then(|| {
            let side = self.cells + 1;
            let at = |v: f32| (((v + self.half()) / self.cell).round().max(0.0) as usize).min(self.cells);
            // painted in linear light, and shown on a screen
            Vec3::from_array(self.paint[at(z) * side + at(x)]).max(Vec3::ZERO).powf(1.0 / 2.2)
        });
        let mut colour = own.unwrap_or_else(|| match self.sand_at(x, z) {
            Some(much) => blend(tint(over.max(1.5)), tint(0.0), much),
            None => tint(over),
        });
        colour = blend(colour, Vec3::new(0.30, 0.45, 0.27), wood * 0.75);
        let lie = self.lie(x, z);
        // level ground as it is, and the slopes lighter and darker by how they face the light
        let lit = lie.dot(LIGHT.normalize()) - LIGHT.normalize().y;
        colour *= (1.0 + lit * 0.95).clamp(0.45, 1.25);
        let fall = Vec2::new(lie.x, lie.z).length() / lie.y.max(0.05);
        let near = (over / LINES).round();
        if near > 0.0 && fall > 0.02 {
            let pixels = (over - near * LINES).abs() / (fall * metre);
            let heavy = near % HEAVY == 0.0;
            let line = (if heavy { 1.1 } else { 0.8 } - pixels).clamp(0.0, 1.0) * if heavy { 0.42 } else { 0.2 };
            colour = blend(colour, Vec3::new(0.33, 0.24, 0.15), line);
        }
        if let Some((off, gravel)) = self.road_off(x, z) {
            // an edge to it, and the road a little wider than it is, or it is lost from far off
            colour = blend(colour, Vec3::new(0.38, 0.29, 0.19), (1.7 - off) / 0.6 * 0.8);
            let way = if gravel { Vec3::new(0.86, 0.85, 0.83) } else { Vec3::new(0.93, 0.83, 0.63) };
            colour = blend(colour, way, (0.9 - off) / 0.6);
        }
        colour
    }
}

impl World {
    /// Make a picture of the ground as a map, `side` pixels a side, for `draw_map`: from the ground,
    /// its roads and the water as they are now, and `woods`, where each tree is (x, z) and how far
    /// its crown goes. Made again, it is drawn anew.
    pub fn add_map(&mut self, name: &str, side: u32, woods: &[(Vec2, f32)]) {
        let Some(terrain) = &self.terrain else {
            return self.mistake(format!("add_map {name}: there is no ground to map"));
        };
        let water = self.water_level();
        let (half, count) = (terrain.half(), side as usize);
        let metre = half * 2.0 / side.max(1) as f32;
        // how much of each pixel is under trees
        let mut wood = vec![0u8; count * count];
        for &(at, wide) in woods {
            let middle = (at + half) / metre;
            let reach = (wide / metre).max(0.7);
            let from = (middle - reach - 1.0).max(Vec2::ZERO);
            for j in from.y as usize..((middle.y + reach + 2.0).max(0.0) as usize).min(count) {
                for i in from.x as usize..((middle.x + reach + 2.0).max(0.0) as usize).min(count) {
                    let off = Vec2::new(i as f32 + 0.5, j as f32 + 0.5).distance(middle);
                    let covered = ((reach + 0.5 - off).clamp(0.0, 1.0) * 255.0) as u8;
                    let pixel = &mut wood[j * count + i];
                    *pixel = covered.max(*pixel);
                }
            }
        }
        let mut rgba = vec![255u8; count * count * 4];
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
        let rows = count.div_ceil(threads).max(1);
        std::thread::scope(|scope| {
            for (part, out) in rgba.chunks_mut(rows * count.max(1) * 4).enumerate() {
                let wood = &wood;
                scope.spawn(move || {
                    for (k, pixel) in out.chunks_exact_mut(4).enumerate() {
                        let k = k + part * rows * count;
                        let at = |n: usize| (n as f32 + 0.5) * metre - half;
                        let colour = terrain.mapped(at(k % count), at(k / count), metre, water, wood[k] as f32 / 255.0);
                        for (byte, share) in pixel.iter_mut().zip(colour.to_array()) {
                            *byte = (share.clamp(0.0, 1.0) * 255.0).round() as u8;
                        }
                    }
                });
            }
        });
        let bridges = terrain.roads.bridges.clone();
        for (a, b, wide) in bridges {
            let flat = |p: Vec3| (Vec2::new(p.x, p.z) + half) / metre;
            let (a, b) = (flat(a), flat(b));
            let reach = (wide * 0.5 / metre).max(1.0);
            let (low, high) = ((a.min(b) - reach).max(Vec2::ZERO), a.max(b) + reach + 1.0);
            for j in low.y as usize..(high.y as usize).min(count) {
                for i in low.x as usize..(high.x as usize).min(count) {
                    let p = Vec2::new(i as f32 + 0.5, j as f32 + 0.5);
                    let along = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
                    if p.distance(a.lerp(b, along)) < reach {
                        rgba[(j * count + i) * 4..][..3].copy_from_slice(&[122, 84, 52]);
                    }
                }
            }
        }
        self.add_image_pixels(name, side, side, rgba);
    }

    /// Draw the map of that name in the view's box, its corners rounded by `radius`. Where the view
    /// goes past the edge of the ground nothing is drawn.
    pub fn draw_map(&mut self, name: &str, view: &MapView, radius: f32, color: [f32; 4]) {
        let half = self.ground_half().unwrap_or(0.0);
        let (low, high) = (view.on(Vec2::splat(-half)).max(view.at), view.on(Vec2::splat(half)).min(view.at + view.size));
        if half <= 0.0 || !high.cmpgt(low).all() {
            return;
        }
        let share = |screen: Vec2| (view.under(screen) + half) / (half * 2.0);
        self.draw_image_part(name, (share(low), share(high) - share(low)), low, high - low, radius, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> MapView {
        MapView { middle: Vec2::new(30.0, -40.0), high: 200.0, at: Vec2::new(100.0, 50.0), size: Vec2::new(800.0, 400.0) }
    }

    #[test]
    fn a_place_on_the_ground_is_found_on_the_map_and_back() {
        let v = view();
        assert_eq!(v.on(v.middle), Vec2::new(500.0, 250.0));
        // a metre is two units, right is +X and down +Z
        assert_eq!(v.on(v.middle + Vec2::new(10.0, 5.0)), Vec2::new(520.0, 260.0));
        for p in [Vec2::ZERO, Vec2::new(-310.0, 77.0)] {
            assert!(v.under(v.on(p)).distance(p) < 0.001);
        }
        assert!(v.holds(Vec2::new(110.0, 60.0), 5.0) && !v.holds(Vec2::new(103.0, 60.0), 5.0));
        // what is far off is shown at the edge, the way it is in
        let far = v.held(v.on(v.middle + Vec2::new(1000.0, 0.0)), 10.0);
        assert!(far.distance(Vec2::new(890.0, 250.0)) < 0.01, "{far}");
        assert_eq!(v.held(Vec2::new(300.0, 200.0), 10.0), Vec2::new(300.0, 200.0));
    }

    #[test]
    fn a_map_zooms_about_the_pointer_and_stays_on_the_ground() {
        let mut v = view();
        let pointer = Vec2::new(210.0, 390.0);
        let there = v.under(pointer);
        v.zoom(2.0, pointer);
        assert!(v.under(pointer).distance(there) < 0.001 && (v.high - 100.0).abs() < 0.001);
        let before = v.under(pointer);
        v.slide(Vec2::new(40.0, -8.0));
        assert!(v.under(pointer + Vec2::new(40.0, -8.0)).distance(before) < 0.001, "what is dragged goes along");
        // as close as it may
        v.zoom(100.0, pointer);
        v.keep(256.0, 80.0);
        assert_eq!(v.high, 80.0);
        // pushed off the side it stops at the edge
        v.middle = Vec2::new(9999.0, -9999.0);
        v.keep(256.0, 80.0);
        assert!(v.under(v.at + Vec2::new(v.size.x, 0.0)).distance(Vec2::new(256.0, -256.0)) < 0.01);
        // and all of it is in the middle, though the box is wider than it
        v.zoom(0.001, pointer);
        v.keep(256.0, 80.0);
        assert_eq!((v.high, v.middle), (512.0, Vec2::ZERO));
    }

    #[test]
    fn hills_water_roads_and_woods_are_on_the_map() {
        let mut world = World::new();
        // a ridge along z at x = 60, falling to a lake at the left
        let mut ground = Terrain::from_fn(128, 2.0, |x, _| 30.0 - (x - 60.0).abs() * 0.4);
        ground.lay_road(&Road::dirt(vec![Vec2::new(20.0, -100.0), Vec2::new(20.0, 100.0)]), 0.0);
        world.set_terrain(ground);
        world.add_water(0.0, 128.0);
        world.add_map("map", 512, &[(Vec2::new(100.0, 40.0), 5.0)]);
        assert_eq!(world.image_size("map"), Some(Vec2::splat(512.0)));
        let terrain = world.terrain.as_ref().unwrap();
        let of = |x: f32, z: f32, wood: f32| terrain.mapped(x, z, 0.5, Some(0.0), wood);
        let (lake, west, east, road) = (of(-100.0, 0.0, 0.0), of(43.0, 0.0, 0.0), of(77.0, 0.0, 0.0), of(20.0, 0.0, 0.0));
        assert!(lake.z > lake.x + 0.2, "water is blue: {lake}");
        assert!(west.x > west.z && east.x > east.z, "and land is not: {west} {east}");
        assert!(west.element_sum() > east.element_sum() + 0.3, "lit from the left: {west} against {east}");
        assert!(road.element_sum() > of(12.0, 0.0, 0.0).element_sum() + 0.2, "the road stands out: {road}");
        let trees = of(100.0, 40.0, 1.0);
        assert!(trees.y > trees.x && trees.element_sum() < of(100.0, 40.0, 0.0).element_sum(), "{trees}");
        assert!(world.mistakes.is_empty());
        World::new().add_map("none", 64, &[]);
    }

    /// A key held as a screen opens does nothing on it, nor after it, until it is pressed again.
    #[test]
    fn keys_that_are_let_go_count_when_next_pressed() {
        let mut world = World::new();
        world.hold("KeyW");
        world.step(&Input::default());
        assert!(world.held("KeyW"));
        world.release_keys();
        // the system goes on repeating a key that is down
        world.hold("KeyW");
        world.step(&Input::default());
        assert!(!world.held("KeyW") && !world.pressed("KeyW"));
        world.release("KeyW");
        world.hold("KeyW");
        world.step(&Input::default());
        assert!(world.held("KeyW") && world.pressed("KeyW"));
    }
}
