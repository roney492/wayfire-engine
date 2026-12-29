//! Steep ground broken into rock: buttresses, ledges and knobs, the same in what is drawn, in what is
//! solid and in what `height_at` says. Ground that can be walked at ease, roads and what is right
//! beside them stay as they were made, and so does `level_at`, which tells of the hillside and not of
//! its stones.

use rapier3d::parry::shape::{HeightField, HeightFieldCellStatus};
use rapier3d::parry::utils::Array2;

use super::*;

/// The side of the pieces a steep cell is cut into, in metres: a ledge is one or two of them.
const PIECE: f32 = 0.25;
/// Side of a square of steep ground that is solid as one, in cells.
const BLOCK: usize = 4;

impl Terrain {
    /// Into how many a steep cell is cut each way.
    pub(crate) fn cuts(&self) -> usize {
        (self.cell / PIECE).round().max(1.0) as usize
    }

    /// How much of a crag the ground is at each grid point: none if one can stand on any of the six
    /// triangles that meet there, nor at a road's edge, nor on ground in a game's own colours. To be told anew when heights have changed.
    pub(super) fn weigh(&mut self) {
        let n = self.cells as isize;
        let road = |i: isize, j: isize| {
            let by = |k: isize| (i + k % 3 - 1, j + k / 3 - 1);
            !self.roads.level.is_empty()
                && (0..9).map(by).any(|(i, j)| (0..=n).contains(&i) && (0..=n).contains(&j) && self.roads.level[(j * (n + 1) + i) as usize])
        };
        let points = (0..=n).flat_map(|j| (0..=n).map(move |i| (i, j)));
        let painted = self.is_painted();
        self.steep = points
            .map(|(i, j)| {
                let at = |x: isize, z: isize| self.grid(i + x, j + z);
                let (mid, east, west, south, north) = (at(0, 0), at(1, 0), at(-1, 0), at(0, 1), at(0, -1));
                let (beside, across) = (at(-1, 1), at(1, -1));
                let rises = [
                    (east - mid, south - mid),
                    (mid - west, beside - west),
                    (south - beside, south - mid),
                    (across - north, mid - north),
                    (east - mid, east - across),
                    (mid - west, mid - north),
                ];
                let least = rises.iter().map(|(x, z)| x * x + z * z).fold(f32::MAX, f32::min);
                let up = self.cell / (self.cell * self.cell + least).sqrt();
                // from 40 degrees, where hands are needed, to 47
                let t = ((HANDS.to_radians().cos() - up) / 0.084).clamp(0.0, 1.0);
                if t == 0.0 || painted || road(i, j) { 0 } else { (t * t * (3.0 - 2.0 * t) * 255.0).ceil() as u8 }
            })
            .collect();
    }

    fn weight(&self, i: usize, j: usize) -> f32 {
        self.steep[j * (self.cells + 1) + i] as f32 / 255.0
    }

    /// Whether a cell is broken into pieces.
    pub(crate) fn broken(&self, i: usize, j: usize) -> bool {
        let k = j * (self.cells + 1) + i;
        let w = self.cells + 1;
        (self.steep[k] | self.steep[k + 1] | self.steep[k + w] | self.steep[k + w + 1]) != 0
    }

    pub(super) fn broken_at(&self, x: f32, z: f32) -> bool {
        let (i, j, ..) = self.cell_at(x, z);
        self.broken(i, j)
    }

    /// The height of a point of the grid that is `cuts` times as fine, and how light it is there:
    /// hollows are dim and what stands out catches the light.
    pub(super) fn rock(&self, i: usize, j: usize) -> (f32, f32) {
        let cuts = self.cuts();
        let (ci, cj) = ((i / cuts).min(self.cells - 1), (j / cuts).min(self.cells - 1));
        let (a, b) = ((i - ci * cuts) as f32 / cuts as f32, (j - cj * cuts) as f32 / cuts as f32);
        let level = self.in_cell(ci as isize, cj as isize, a, b);
        let mix = |p: f32, q: f32, t: f32| p + (q - p) * t;
        let much = mix(
            mix(self.weight(ci, cj), self.weight(ci + 1, cj), a),
            mix(self.weight(ci, cj + 1), self.weight(ci + 1, cj + 1), a),
            b,
        );
        if much == 0.0 {
            return (level, 1.0);
        }
        let faces = self.leans(ci, cj, a, b);
        let step = self.cell / cuts as f32;
        let at = Vec3::new(i as f32 * step - self.half(), level, j as f32 * step - self.half());
        // buttresses a few strides across, and on them ledges that run along the face, broken by knobs
        let lumps = lumpy(at / 7.0) * 0.55 + lumpy(at / 2.7) * 0.3 + lumpy(at / 1.3) * 0.15;
        let big = (lumps * 1.3 - 0.15).clamp(-0.6, 0.2) * (self.cell * 0.5).min(1.0);
        let shelf = lumpy(at / Vec3::new(1.0, 0.45, 1.0) + 31.0);
        // (drawn out to its ends, so that it steps from one shelf to the next)
        let ledge = shelf * (1.7 - 0.7 * shelf * shelf) * 0.2 + lumpy(at / 0.27 + 57.0) * 0.06;
        let shade = 1.0 + ((lumps * 1.1).clamp(-0.45, 0.25) + (ledge * 1.5).clamp(-0.3, 0.15)) * much;
        // out along the way the face faces, as far as a height can say that
        (level + (big + ledge) * much / faces.y.max(0.3), shade)
    }

    /// The way the hillside faces so far across a cell.
    fn leans(&self, i: usize, j: usize, a: f32, b: f32) -> Vec3 {
        let normal = |i: usize, j: usize| self.normal(i as isize, j as isize);
        let (near, far) = (normal(i, j).lerp(normal(i + 1, j), a), normal(i, j + 1).lerp(normal(i + 1, j + 1), a));
        near.lerp(far, b).normalize()
    }

    /// The height on the two triangles of a cell as it was made, `u` and `v` of the way across it.
    fn in_cell(&self, i: isize, j: isize, u: f32, v: f32) -> f32 {
        on_two([self.grid(i, j), self.grid(i + 1, j), self.grid(i, j + 1), self.grid(i + 1, j + 1)], u, v)
    }

    fn cell_at(&self, x: f32, z: f32) -> (usize, usize, f32, f32) {
        let top = self.cells as f32 - 0.001;
        let fx = ((x + self.half()) / self.cell).clamp(0.0, top);
        let fz = ((z + self.half()) / self.cell).clamp(0.0, top);
        let (i, j) = (fx as usize, fz as usize);
        (i, j, fx - i as f32, fz - j as f32)
    }

    /// The height of the ground, on the same triangles that are drawn and collided with: two to a
    /// cell, or on steep ground two to each of its pieces.
    pub fn height_at(&self, x: f32, z: f32) -> f32 {
        let (i, j, u, v) = self.cell_at(x, z);
        if !self.broken(i, j) {
            return self.in_cell(i as isize, j as isize, u, v);
        }
        let cuts = self.cuts();
        let (u, v) = (u * cuts as f32, v * cuts as f32);
        let (a, b) = ((u as usize).min(cuts - 1), (v as usize).min(cuts - 1));
        let (i, j) = (i * cuts + a, j * cuts + b);
        let corners = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(x, z)| self.rock(i + x, j + z).0);
        on_two(corners, u - a as f32, v - b as f32)
    }

    /// The height of the hillside as it was made, without the rock steep ground is broken into.
    pub(crate) fn lie_at(&self, x: f32, z: f32) -> f32 {
        let (i, j, u, v) = self.cell_at(x, z);
        self.in_cell(i as isize, j as isize, u, v)
    }

    /// What is solid of the ground: one height for each grid point, far less than a triangle mesh,
    /// and where it is broken, finer ones by the block in place of its cells.
    pub(super) fn solid(&self) -> Vec<(SharedShape, Pose)> {
        // rows run along z and columns along x, stored column by column. It splits each cell along
        // the same diagonal as what is drawn; a test holds the two together
        let field = |side: usize, size: f32, height: &dyn Fn(usize, usize) -> f32, gone: &dyn Fn(usize, usize) -> bool| {
            let heights = (0..side * side).map(|k| height(k / side, k % side)).collect();
            let mut field = HeightField::with_flags(Array2::new(side, side, heights), Vec3::new(size, 1.0, size), HeightFieldFlags::FIX_INTERNAL_EDGES);
            for (i, j) in (0..side - 1).flat_map(|j| (0..side - 1).map(move |i| (i, j))).filter(|&(i, j)| gone(i, j)) {
                field.set_cell_status(j, i, HeightFieldCellStatus::CELL_REMOVED);
            }
            SharedShape::new(field)
        };
        let whole = field(self.cells + 1, 2.0 * self.half(), &|i, j| self.grid(i as isize, j as isize), &|i, j| self.broken(i, j));
        let cuts = self.cuts();
        let there = |i: usize, j: usize| i < self.cells && j < self.cells && self.broken(i, j);
        let blocks: Vec<(usize, usize)> = (0..self.cells)
            .step_by(BLOCK)
            .flat_map(|j| (0..self.cells).step_by(BLOCK).map(move |i| (i, j)))
            .filter(|&(left, top)| (0..BLOCK * BLOCK).any(|k| there(left + k % BLOCK, top + k / BLOCK)))
            .collect();
        let last = self.cells * cuts;
        let size = BLOCK as f32 * self.cell;
        let make = |&(left, top): &(usize, usize)| {
            let height = |i: usize, j: usize| self.rock((left * cuts + i).min(last), (top * cuts + j).min(last)).0;
            let gone = |i: usize, j: usize| !there(left + i / cuts, top + j / cuts);
            let corner = Vec3::new(left as f32, 0.0, top as f32) * self.cell - Vec3::new(self.half(), 0.0, self.half());
            (field(BLOCK * cuts + 1, size, &height, &gone), Pose::from_translation(corner + Vec3::new(size, 0.0, size) * 0.5))
        };
        // a mountainous land has thousands of them: every core makes its share
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let mut all = vec![(whole, Pose::IDENTITY)];
        std::thread::scope(|scope| {
            let share = blocks.len().div_ceil(cores).max(1);
            let made: Vec<_> = blocks.chunks(share).map(|some| scope.spawn(|| some.iter().map(&make).collect::<Vec<_>>())).collect();
            all.extend(made.into_iter().flat_map(|part| part.join().expect("the ground is made")));
        });
        all
    }

    /// The cells of a tile: from and to, along x and along z.
    fn tile(&self, tile: usize) -> [usize; 4] {
        let tiles = self.cells.div_ceil(TILE);
        let (left, top) = (tile % tiles * TILE, tile / tiles * TILE);
        [left, (left + TILE).min(self.cells), top, (top + TILE).min(self.cells)]
    }

    /// The ground as it is seen from far off: two triangles a cell.
    pub(crate) fn mesh(&self) -> Mesh {
        let (side, cuts) = (self.cells + 1, self.cuts());
        let mut mesh = Mesh::new(Vec::with_capacity(side * side), Vec::with_capacity(self.cells * self.cells * 6), None);
        for (i, j) in (0..side).flat_map(|j| (0..side).map(move |i| (i, j))) {
            let (y, shade) = self.rock(i * cuts, j * cuts);
            let pos = [i as f32 * self.cell - self.half(), y, j as f32 * self.cell - self.half()];
            let normal = self.normal(i as isize, j as isize).to_array();
            let color = self.paint.get(j * side + i).copied().unwrap_or([shade; 3]);
            mesh.vertices.push(Vertex { pos, normal, color, uv: [0.0; 2] });
        }
        // the cells tile by tile, so that each tile is one run of indices
        for tile in 0..self.cells.div_ceil(TILE).pow(2) {
            let [left, right, top, bottom] = self.tile(tile);
            let from = mesh.indices.len() as u32;
            let (mut low, mut high, mut broken) = (Vec3::MAX, Vec3::MIN, false);
            for (i, j) in (top..bottom).flat_map(|j| (left..right).map(move |i| (i, j))) {
                let (a, w) = ((j * side + i) as u32, side as u32);
                for corner in [a, a + 1, a + w, a + w + 1] {
                    let at = Vec3::from_array(mesh.vertices[corner as usize].pos);
                    (low, high) = (low.min(at), high.max(at));
                }
                mesh.indices.extend([a, a + w, a + 1, a + 1, a + w, a + w + 1]);
                broken |= self.broken(i, j);
            }
            // (what stands out between the grid points is in the ball too)
            let radius = (high - low).length() * 0.5 + if broken { 0.7 } else { 0.0 };
            mesh.chunks.push(Chunk { indices: from..mesh.indices.len() as u32, broken, center: (low + high) * 0.5, radius });
        }
        mesh
    }

    /// One tile as it is seen from near by: its broken cells in all their pieces.
    pub(crate) fn near_mesh(&self, tile: usize) -> Mesh {
        let [left, right, top, bottom] = self.tile(tile);
        let cuts = self.cuts();
        let last = self.cells * cuts;
        let step = self.cell / cuts as f32;
        // the pieces' corners, one wider all round, each worked out once
        let wide = (right - left) * cuts + 3;
        let mut known: Vec<Option<(f32, f32)>> = vec![None; wide * ((bottom - top) * cuts + 3)];
        let mut made: Vec<u32> = vec![u32::MAX; known.len()];
        let mut rock = |i: usize, j: usize| {
            let k = (j + 1 - top * cuts) * wide + i + 1 - left * cuts;
            *known[k].get_or_insert_with(|| self.rock(i, j))
        };
        let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
        let mut point = |mesh: &mut Mesh, i: usize, j: usize| {
            let k = (j - top * cuts) * wide + i - left * cuts;
            if made[k] == u32::MAX {
                made[k] = mesh.vertices.len() as u32;
                let (y, shade) = rock(i, j);
                let (ci, cj) = ((i / cuts).min(self.cells - 1), (j / cuts).min(self.cells - 1));
                let smooth = self.leans(ci, cj, (i - ci * cuts) as f32 / cuts as f32, (j - cj * cuts) as f32 / cuts as f32);
                let normal = if shade == 1.0 {
                    smooth
                } else {
                    let (w, e) = (i.saturating_sub(1), (i + 1).min(last));
                    let (n, s) = (j.saturating_sub(1), (j + 1).min(last));
                    Vec3::new(rock(w, j).0 - rock(e, j).0, 2.0 * step, rock(i, n).0 - rock(i, s).0).normalize()
                };
                let pos = [i as f32 * step - self.half(), y, j as f32 * step - self.half()];
                mesh.vertices.push(Vertex { pos, normal: normal.to_array(), color: [shade; 3], uv: [0.0; 2] });
            }
            made[k]
        };
        for (i, j) in (top..bottom).flat_map(|j| (left..right).map(move |i| (i, j))) {
            let (n, by) = if self.broken(i, j) { (cuts, 1) } else { (1, cuts) };
            for (a, b) in (0..n).flat_map(|b| (0..n).map(move |a| (a, b))) {
                let (x, z) = (i * cuts + a * by, j * cuts + b * by);
                let corners = [(0, 0), (0, by), (by, 0), (by, by)].map(|(dx, dz)| point(&mut mesh, x + dx, z + dz));
                let [p, q, r, s] = corners;
                mesh.indices.extend([p, q, r, r, q, s]);
                // the next tile may be drawn as from far off: a hem hangs down behind the edge, so
                // that nothing shows through between the two
                let edges = [(i == left && a == 0, p, q), (i + 1 == right && a + 1 == n, r, s), (j == top && b == 0, p, r), (j + 1 == bottom && b + 1 == n, q, s)];
                for (_, from, to) in edges.into_iter().filter(|e| e.0 && n > 1) {
                    let hung = [from, to].map(|k| {
                        let mut v = mesh.vertices[k as usize];
                        v.pos[1] -= 0.8;
                        mesh.vertices.push(v);
                        mesh.vertices.len() as u32 - 1
                    });
                    mesh.indices.extend([from, to, hung[0], hung[0], to, hung[1], from, hung[0], to, to, hung[0], hung[1]]);
                }
            }
        }
        // one piece, that is not looked into for what hangs together
        let all = 0..mesh.indices.len() as u32;
        mesh.chunks.push(Chunk { indices: all, broken: true, center: Vec3::ZERO, radius: 0.0 });
        mesh
    }
}

/// The height `u`, `v` of the way across a square of two triangles, from its corners: this one, the
/// next along x, the next along z, and the far one.
fn on_two([near, x, z, far]: [f32; 4], u: f32, v: f32) -> f32 {
    if u + v <= 1.0 { near + (x - near) * u + (z - near) * v } else { far + (z - far) * (1.0 - u) + (x - far) * (1.0 - v) }
}

/// Noise in three dimensions, -1 to 1: a number at each whole point, blended between them.
fn lumpy(p: Vec3) -> f32 {
    let at = |c: [i32; 3]| {
        let mut h = (c[0] as u32).wrapping_mul(0x8da6_b343) ^ (c[1] as u32).wrapping_mul(0xd816_3841) ^ (c[2] as u32).wrapping_mul(0xcb1a_b31f);
        h = (h ^ (h >> 13)).wrapping_mul(0x5bd1_e995);
        (h ^ (h >> 15)) as f32 / u32::MAX as f32 * 2.0 - 1.0
    };
    let low = p.floor();
    let t = p - low;
    let t = t * t * (Vec3::splat(3.0) - 2.0 * t);
    let [x, y, z] = [low.x as i32, low.y as i32, low.z as i32];
    let line = |dy, dz| {
        let (a, b) = (at([x, y + dy, z + dz]), at([x + 1, y + dy, z + dz]));
        a + (b - a) * t.x
    };
    let face = |dz| line(0, dz) + (line(1, dz) - line(0, dz)) * t.y;
    face(0) + (face(1) - face(0)) * t.z
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A slope of so many degrees west of the middle, level east of it.
    fn bank(cells: usize, cell: f32, degrees: f32) -> Terrain {
        let rise = degrees.to_radians().tan();
        Terrain::from_fn(cells, cell, move |x, _| (-x * rise).clamp(0.0, 40.0))
    }

    #[test]
    fn steep_ground_is_broken_and_level_ground_and_easy_slopes_are_not() {
        for degrees in [50.0f32, 65.0] {
            let ground = bank(64, 2.0, degrees);
            let (mut off, mut worst) = (Vec::new(), 0.0f32);
            for k in 0..4000 {
                let (x, z) = ((k as f32 * 0.37) % 62.0 - 14.0, (k as f32 * 0.73) % 100.0 - 50.0);
                let by = ground.height_at(x, z) - ground.lie_at(x, z);
                if x < -3.0 && ground.lie_at(x, z) < 38.0 {
                    off.push(by * degrees.to_radians().cos());
                } else if x > 2.0 {
                    worst = worst.max(by.abs());
                }
            }
            let mean = off.iter().sum::<f32>() / off.len() as f32;
            let rough = (off.iter().map(|o| (o - mean).powi(2)).sum::<f32>() / off.len() as f32).sqrt();
            assert!(rough > 0.08 && off.iter().all(|o| o.abs() < 1.0), "{degrees}: {rough} m rough about {mean}, {:?}", off.iter().fold([0.0f32; 2], |[a, b], &o| [a.min(o), b.max(o)]));
            assert!(worst == 0.0, "{degrees}: level ground moved by {worst}");
        }
        let easy = bank(64, 2.0, 34.0);
        assert!((0..64 * 64).all(|k| !easy.broken(k % 64, k / 64)), "a slope that is walked is broken");
    }

    #[test]
    fn a_face_has_ledges_to_stand_a_boot_on() {
        let ground = bank(64, 2.0, 60.0);
        // how level each piece of the face is
        let step = 0.25;
        let level = |k: usize| {
            let (x, z) = (-4.0 - (k % 60) as f32 * step + 0.05, (k / 60) as f32 * step + 0.05);
            let h = |x: f32, z: f32| ground.height_at(x, z);
            Vec3::new(h(x, z) - h(x + 0.1, z), 0.1, h(x, z) - h(x, z + 0.1)).normalize().y.acos().to_degrees()
        };
        let pieces: Vec<f32> = (0..3600).map(level).collect();
        let share = |of: &dyn Fn(f32) -> bool| pieces.iter().filter(|&&d| of(d)).count() as f32 / 3600.0;
        assert!(share(&|d| d < 45.0) > 0.1 && share(&|d| d > 68.0) > 0.1, "{} level, {} sheer", share(&|d| d < 45.0), share(&|d| d > 68.0));
    }

    #[test]
    fn what_is_drawn_solid_and_told_of_steep_ground_agree() {
        for (cells, cell) in [(24, 2.0), (40, 0.5)] {
            let shape = |x: f32, z: f32| ((x * 0.35).sin() * 2.0 + z) * 1.5;
            let ground = Terrain::from_fn(cells, cell, shape);
            let far = ground.mesh();
            let near: Vec<Mesh> = (0..far.chunks.len()).map(|t| ground.near_mesh(t)).collect();
            assert!(far.chunks.iter().any(|c| c.broken));
            // every corner drawn is where the height is told, but for the hems that hang from the edges
            for mesh in near.iter().chain([&far]) {
                let off = mesh.vertices.iter().map(|v| ground.height_at(v.pos[0], v.pos[2]) - v.pos[1]);
                // (on the last line of the ground the height is told a hair further in)
                let wrong: Vec<f32> = off.filter(|o| o.abs() > 0.01 && (o - 0.8).abs() > 0.01).collect();
                assert!(wrong.is_empty(), "{} of them off: {:?}", wrong.len(), &wrong[..wrong.len().min(5)]);
            }
            let mut world = World::new();
            world.set_terrain(ground);
            world.step(&Input::default());
            let half = cells as f32 * cell * 0.5;
            for k in 0..2000 {
                let (x, z) = ((k as f32 * 0.377) % (2.0 * half - 1.0) - half + 0.5, (k as f32 * 0.713) % (2.0 * half - 1.0) - half + 0.5);
                let ray = Ray::new(Vec3::new(x, 90.0, z), -Vec3::Y);
                let (_, far) = world.physics.cast_ray(&ray, 200.0, true, QueryFilter::default()).expect("no hole in the ground");
                let told = world.height_at(x, z).unwrap();
                assert!((90.0 - far - told).abs() < 0.004, "at {x},{z}: hit {}, told {told}", 90.0 - far);
            }
        }
    }

    #[test]
    fn a_road_on_a_hillside_and_its_edges_stay_smooth() {
        let slope = |x: f32, _: f32| x * 1.1;
        let mut ground = Terrain::from_fn(64, 2.0, slope);
        let line = ground.lay_road(&Road::dirt(vec![Vec2::new(0.0, -50.0), Vec2::new(0.0, 50.0)]), -100.0);
        assert!(ground.steep.iter().any(|&s| s > 0), "the hillside is not steep");
        for p in line {
            for x in [-2.5, -1.0, 0.0, 1.0, 2.5] {
                assert_eq!(ground.height_at(p.x + x, p.y), ground.lie_at(p.x + x, p.y), "rock on the road at {x},{}", p.y);
            }
        }
    }

    #[test]
    fn what_one_can_stand_on_is_not_moved() {
        // to half a metre from a face, which bulges
        let ground = Terrain::from_fn(64, 2.0, |x, z| (x * 0.21).sin() * 3.0 + (z * 0.17 + x * 0.1).cos() * 5.0 + (x * 0.8).max(0.0));
        let (mut stood, mut rough) = (0, 0);
        for k in 0..4000 {
            let (x, z) = ((k as f32 * 0.377) % 120.0 - 60.0, (k as f32 * 0.719) % 120.0 - 60.0);
            let slope = |x: f32, z: f32| {
                let h = |x: f32, z: f32| ground.lie_at(x, z);
                let rise = Vec2::new(h(x + 0.01, z) - h(x - 0.01, z), h(x, z + 0.01) - h(x, z - 0.01));
                (rise.length() / 0.02).atan().to_degrees()
            };
            let off = (ground.height_at(x, z) - ground.lie_at(x, z)).abs();
            let round = (0..9).map(|k| ((k % 3) as f32 * 0.5 - 0.5, (k / 3) as f32 * 0.5 - 0.5));
            if round.into_iter().all(|(a, b)| slope(x + a, z + b) < HANDS - 1.0) {
                stood += 1;
                assert!(off < 0.01, "at {x} {z} what is stood on is {off} off");
            } else if off > 0.1 {
                rough += 1;
            }
        }
        assert!(stood > 1000 && rough > 100, "{stood} {rough}");
    }
}
