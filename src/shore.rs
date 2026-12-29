//! The shore of a sea: waves that come in over the shallows, break and run up the sand; sand laid where
//! a game says; and the colours of such a place. How it looks is in `shore.wgsl`, which has the sums of
//! `surf` too: change both.

use rapier3d::glamx::{Mat4, Vec2};

use crate::world::Look;
use crate::{DT, Mesh, Terrain, Vertex, World};

/// Metres between the points at which the way to dry ground is kept, and as far as it is.
const STEP: f32 = 2.0;
const FAR: f32 = 400.0;

/// A sea's waves, its colour and that of the ground round it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shore {
    /// How high the biggest waves get before they break, the seconds between two, and how far up the
    /// sand they run, in metres over the level.
    pub wave: f32,
    pub period: f32,
    pub run_up: f32,
    /// The colour of deep water, and how thick it is: 1 is a lake's, less is clearer.
    pub deep: [f32; 3],
    pub thick: f32,
    /// What the pictures of moss, rock and sand are multiplied by.
    pub moss: [f32; 3],
    pub rock: [f32; 3],
    pub sand: [f32; 3],
    /// Whether snow lies on the heights.
    pub snow: bool,
    /// Metres that each of the ground's pictures covers, where `World::textures` and `normals` are of the place's
    /// own ground: earth, rock, dry sand, and in place of the snow the sand that the waves wet. None has them
    /// be of moss, rock, sand and snow, as far across as the engine's own ground needs them.
    pub across: Option<[f32; 4]>,
}

impl Default for Shore {
    /// Still water, as `World::add_water` has it.
    fn default() -> Shore {
        let plain = [1.0; 3];
        Shore { wave: 0.0, period: 7.0, run_up: 0.0, deep: [0.018, 0.075, 0.07], thick: 1.0, moss: plain, rock: plain, sand: plain, snow: true, across: None }
    }
}

/// Waves on their way in, over the metres to dry ground at every corner of a grid.
pub(crate) struct Surf {
    pub(crate) shore: Shore,
    off: Vec<f32>,
    side: usize,
    half: f32,
}

fn smoothstep(from: f32, to: f32, v: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// `shader.wgsl`'s, number for number.
fn hash(x: f32, y: f32) -> f32 {
    let (x, y) = ((x.round() as i32 as u32).wrapping_mul(1_597_334_673), (y.round() as i32 as u32).wrapping_mul(3_812_015_801));
    (x ^ y).wrapping_mul(1_597_334_673) as f32 / 4_294_967_295.0
}

pub(crate) fn noise(p: Vec2) -> f32 {
    let i = p.floor();
    let f = p - i;
    let f = f * f * (3.0 - 2.0 * f);
    let row = |y: f32| mix(hash(i.x, i.y + y), hash(i.x + 1.0, i.y + y), f.x);
    mix(row(0.0), row(1.0), f.y)
}

/// How far the water stands over its level at `p`, `off` metres from dry ground.
fn surf(shore: &Shore, p: Vec2, off: f32, seconds: f32) -> f32 {
    let strength = |n: f32| 0.62 + 0.38 * hash(n, 5.0);
    let lag = noise(p * 0.013) * 0.85 + noise(p * 0.047 + 9.0) * 0.22;
    let u = (seconds + 3.4 * ((off.max(0.0) + 1.0).sqrt() - 1.0)) / shore.period + lag;
    let (n, s) = (u.floor(), u - u.floor());
    let rise = smoothstep(0.84, 1.0, s) * strength(n + 1.0);
    let fall = (-s * 5.5).exp() * strength(n);
    let grown = (1.0 - smoothstep(24.0, 78.0, off)) * mix(0.3, 1.0, smoothstep(2.0, 20.0, off));
    let wave = shore.wave * grown * (rise.max(fall) - 0.2);
    let turn = std::f32::consts::PI;
    let up = if s > 0.28 { 0.5 + 0.5 * ((s - 0.28) / 0.72 * turn).cos() } else { (s / 0.28 * turn * 0.5).sin() };
    mix(shore.run_up * strength(n) * up, wave, smoothstep(1.0, 14.0, off))
}

/// Squares of the way to the nearest point that has none, along one line of them.
fn nearest(line: &[f32]) -> Vec<f32> {
    // the lowest of the parabolas that stand on each point (Felzenszwalb and Huttenlocher)
    let meet = |a: usize, b: usize| ((line[b] + (b * b) as f32) - (line[a] + (a * a) as f32)) / (2.0 * (b as f32 - a as f32));
    let mut low: Vec<(usize, f32)> = vec![(0, f32::MIN)];
    for q in 1..line.len() {
        let mut from = meet(low[low.len() - 1].0, q);
        while low.len() > 1 && from <= low[low.len() - 1].1 {
            low.pop();
            from = meet(low[low.len() - 1].0, q);
        }
        low.push((q, from));
    }
    let mut k = 0;
    (0..line.len())
        .map(|q| {
            while k + 1 < low.len() && low[k + 1].1 < q as f32 {
                k += 1;
            }
            (q as f32 - low[k].0 as f32).powi(2) + line[low[k].0]
        })
        .collect()
}

impl Surf {
    fn new(shore: Shore, level: f32, half: f32, ground: impl Fn(f32, f32) -> f32) -> Surf {
        let side = (2.0 * half / STEP).ceil() as usize + 1;
        let at = |k: usize| k as f32 * STEP - half;
        let most = (FAR / STEP).powi(2);
        let mut off: Vec<f32> = (0..side * side).map(|k| if ground(at(k % side), at(k / side)) > level { 0.0 } else { most }).collect();
        for _ in 0..2 {
            // along each row, and turned over, so that the second time it is along each column
            let rows: Vec<f32> = off.chunks(side).flat_map(nearest).collect();
            off = (0..side * side).map(|k| rows[(k % side) * side + k / side]).collect();
        }
        // a dry corner's square is wet for half of it
        off.iter_mut().for_each(|d| *d = (d.sqrt() * STEP - STEP * 0.5).clamp(0.0, FAR));
        for _ in 0..3 {
            let was = off.clone();
            for j in 1..side - 1 {
                for i in 1..side - 1 {
                    let k = j * side + i;
                    off[k] = was[k] * 0.5 + (was[k - 1] + was[k + 1] + was[k - side] + was[k + side]) * 0.125;
                }
            }
        }
        Surf { shore, off, side, half }
    }

    /// Metres to dry ground.
    pub(crate) fn off(&self, x: f32, z: f32) -> f32 {
        if x.abs().max(z.abs()) > self.half {
            return FAR;
        }
        let [u, v] = [x, z].map(|v| ((v + self.half) / STEP).clamp(0.0, self.side as f32 - 1.001));
        let (i, j, a, b) = (u as usize, v as usize, u.fract(), v.fract());
        let row = |j: usize| mix(self.off[j * self.side + i], self.off[j * self.side + i + 1], a);
        mix(row(j), row(j + 1), b)
    }

    /// Over the level, by so much, at a time.
    pub(crate) fn high(&self, x: f32, z: f32, seconds: f32) -> f32 {
        surf(&self.shore, Vec2::new(x, z), self.off(x, z), seconds)
    }
}

impl Terrain {
    /// Lay sand: `much`, from 0 to 1, says how much of the ground at (x, z) is. With any laid, that is
    /// all there is: none lies by the water of itself.
    pub fn lay_sand(&mut self, much: impl Fn(f32, f32) -> f32) {
        let side = self.map_side();
        let at = |k: usize| k as f32 + 0.5 - side as f32 * 0.5;
        self.sand = (0..side * side).map(|k| (much(at(k % side), at(k / side)).clamp(0.0, 1.0) * 255.0).round() as u8).collect();
    }

    /// How much of the ground there is sand that was laid; none where a game laid none.
    pub fn sand_at(&self, x: f32, z: f32) -> Option<f32> {
        let side = self.map_side();
        let [i, j] = [x, z].map(|v| (v + side as f32 * 0.5).clamp(0.0, side as f32 - 1.0) as usize);
        self.sand.get(j * side + i).map(|&much| much as f32 / 255.0)
    }
}

impl World {
    /// A sea at `level` in place of `add_water`, its waves coming in on whatever is dry; call it after
    /// `set_terrain`, as that. The water goes on `far` metres from the middle, past the ground's end.
    pub fn add_sea(&mut self, level: f32, far: f32, shore: Shore) {
        let half = self.ground_half().unwrap_or(far.min(64.0));
        let surf = Surf::new(shore, level, half, |x, z| self.height_at(x, z).unwrap_or(f32::MIN));
        let mesh = crate::water::surface_with(level, half, shore.run_up, |x, z| self.height_at(x, z), |x, z| surf.off(x, z));
        self.lay_water(mesh, level);
        self.water.as_mut().expect("just laid").surf = Some(surf);
        if far <= half {
            return;
        }
        // out there nothing is near, and the bed is only there to be dark
        let ring = |y: f32, color: [f32; 3]| {
            let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
            let cuts = [-far, -half, half, far];
            for (i, j) in (0..9).map(|k| (k % 3, k / 3)).filter(|&at| at != (1, 1)) {
                let first = mesh.vertices.len() as u32;
                for (x, z) in [(i, j), (i, j + 1), (i + 1, j), (i + 1, j + 1)] {
                    mesh.vertices.push(Vertex { pos: [cuts[x], y, cuts[z]], normal: [0.0, 1.0, 0.0], color, uv: [0.0; 2] });
                }
                mesh.indices.extend([0, 1, 2, 2, 1, 3].map(|k| first + k));
            }
            mesh
        };
        let bed = self.add_mesh(ring(level - 14.0, [0.05, 0.07, 0.06]));
        self.add_static("sea_bed", bed, Mat4::IDENTITY, None);
        let top = self.add_mesh(ring(level, [14.0, 0.0, FAR]));
        self.add_static("sea", top, Mat4::IDENTITY, None);
        self.things.last_mut().expect("just added").look = Look::Water;
    }

    /// The height of the water at (x, z) now, waves and all, if there is any.
    pub fn water_at(&self, x: f32, z: f32) -> Option<f32> {
        let water = self.water.as_ref()?;
        Some(water.level + water.surf.as_ref().map_or(0.0, |s| s.high(x, z, self.frame as f32 * DT)))
    }

    /// How much of the ground at (x, z) is sand that was laid; none where a game laid none.
    pub fn sand_at(&self, x: f32, z: f32) -> Option<f32> {
        self.terrain.as_ref()?.sand_at(x, z)
    }

    /// Metres from (x, z) to the nearest dry ground, where a sea was laid.
    pub fn off_shore(&self, x: f32, z: f32) -> Option<f32> {
        Some(self.water.as_ref()?.surf.as_ref()?.off(x, z))
    }

    /// What the shader is told: the waves, the water's colour, and that of moss, with 1 if no
    /// snow lies, of rock, and of sand, with 1 if it is laid; and how far the place's own pictures reach.
    pub(crate) fn shore_told(&self) -> [[f32; 4]; 6] {
        let surf = self.water.as_ref().and_then(|w| w.surf.as_ref());
        let shore = surf.map_or_else(Shore::default, |s| s.shore);
        let with = |[a, b, c]: [f32; 3], w: f32| [a, b, c, w];
        let laid = self.terrain.as_ref().is_some_and(|t| !t.sand.is_empty());
        let on = surf.is_some() && shore.run_up > 0.0;
        [
            [shore.wave, shore.period, shore.run_up, f32::from(u8::from(on))],
            with(shore.deep, shore.thick),
            with(shore.moss, f32::from(u8::from(!shore.snow))),
            with(shore.rock, 0.0),
            with(shore.sand, f32::from(u8::from(laid))),
            shore.across.unwrap_or_default(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_script;
    use rapier3d::glamx::Vec3;

    const WAVES: Shore = Shore { wave: 0.55, period: 7.0, run_up: 0.4, deep: [0.01, 0.1, 0.12], thick: 0.5, moss: [1.0; 3], rock: [1.0; 3], sand: [1.0; 3], snow: false, across: None };

    /// Sand going down at one in twenty towards +Z, from 2 m to 4 under.
    fn beach() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(128, 2.0, |_, z| (-z * 0.05).clamp(-4.0, 2.0)));
        world.add_sea(0.0, 600.0, WAVES);
        world
    }

    #[test]
    fn the_way_to_dry_ground_is_measured() {
        let world = beach();
        for z in [6.0, 20.0, 47.0] {
            let off = world.off_shore(10.0, z).unwrap();
            assert!((off - z).abs() < 1.6, "{off} at {z}");
        }
        assert_eq!(world.off_shore(0.0, -20.0), Some(0.0));
    }

    /// Waves come in, crest after crest, run up no farther than they are to, and are never a jump.
    #[test]
    fn waves_come_in_and_go_out() {
        let surf = Surf::new(WAVES, 0.0, 128.0, |_, z| -z * 0.05);
        for (z, least, most) in [(-2.0, 0.25, 0.4), (22.0, 0.3, 0.6), (120.0, 0.0, 0.001)] {
            let at: Vec<f32> = (0..3600).map(|k| surf.high(3.0, z, k as f32 / 60.0)).collect();
            let (low, high) = at.iter().fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
            assert!((least..=most + 0.001).contains(&(high - low)), "{low} to {high} at {z}");
            assert!(at.windows(2).all(|w| (w[1] - w[0]).abs() < 0.03), "it jumps at {z}");
        }
        // the crest is farther in a second later
        let crest = |t: f32| (100..500).map(|k| k as f32 * 0.1).max_by(|a, b| surf.high(3.0, *a, t).total_cmp(&surf.high(3.0, *b, t))).unwrap();
        let (now, then) = (crest(10.0), crest(10.5));
        assert!((then - now).abs() > 0.3, "{now} {then}");
    }

    /// In from the sand, out of one's depth, and back, with nothing said against it.
    #[test]
    fn one_wades_in_swims_and_comes_out() {
        let mut world = beach();
        world.add_player(Vec3::new(0.0, 0.5, -10.0), 0.0);
        let script = "wait 30\nforward 2600\nexpect swimming 1\nexpect grounded false\nwait 120\nexpect swimming 1\n\
                      back 3600\nexpect swimming 0\nexpect grounded true\nexpect y > 0.3\nexpect clips 0\nexpect warnings 0";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn sand_lies_where_it_was_laid() {
        let mut ground = Terrain::from_fn(16, 2.0, |_, _| 0.0);
        assert_eq!(ground.sand_at(0.0, 0.0), None);
        ground.lay_sand(|x, _| f32::from(u8::from(x > 0.0)));
        assert_eq!((ground.sand_at(5.0, 0.0), ground.sand_at(-5.0, 0.0)), (Some(1.0), Some(0.0)));
    }
}
