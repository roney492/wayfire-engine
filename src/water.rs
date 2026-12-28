//! Water: a level surface drawn with waves, that rings and splashes where someone wades or
//! something falls in, and holds up whatever loose weighs less than it. How it looks is in
//! `shader.wgsl`.

use std::collections::{BTreeMap, VecDeque};

use rapier3d::glamx::{Vec2, Vec3};
use rapier3d::prelude::{Collider, ColliderSet, RigidBody, SharedShape};

use crate::world::Chunk;
use crate::{DT, Mesh, Vertex, World};

/// Seconds a ring stays on the water.
const LIFE: f32 = 3.0;
/// As many rings and splashes as are kept, and places where someone stands through the surface:
/// `shader.wgsl` reads this many of each.
pub(crate) const RINGS: usize = 48;
pub(crate) const CONTACTS: usize = 24;
/// Droplets drawn for a splash, at most: `shader.wgsl`'s `DROPS`.
pub(crate) const DROPS: u32 = 40;
/// Metres walked in the water from one ring to the next.
const STRIDE: f32 = 0.55;
/// Frames between the rings of one who stands still.
const STIR: u32 = 70;
/// Frames between the rings of one who swims along, and of one who treads water.
const WAKE: u32 = 9;
const TREAD: u32 = 33;
/// The soles this deep, a swimmer is under and leaves no wake.
const SUNK: f32 = 1.7;
/// What a cubic metre of water weighs, in kilograms: what weighs less floats.
const WEIGHS: f32 = 1000.0;
/// Deeper than this the legs are under, and a step throws no spray.
const ALL_UNDER: f32 = 0.85;
/// Side of a square of the surface in metres, and how many make a tile.
const CELL: f32 = 2.0;
const TILE: usize = 32;
/// Into how many each side of a square by the shore is cut, which are the squares with less than
/// `SHALLOW` metres of water, up to where the sand is `WETS` over it.
const CUT: usize = 4;
const SHALLOW: f32 = 0.5;
const WETS: f32 = 0.3;

/// Water broken this step: where, and how hard, from 0.2 (a wading step) to 2 (something heavy
/// dropped in).
#[derive(Clone, Copy)]
pub struct Splash {
    pub at: Vec3,
    pub strength: f32,
}

struct Ring {
    x: f32,
    z: f32,
    born: u64,
    strength: f32,
    spray: bool,
}

/// How someone was at the step before.
struct Wader {
    feet: Vec3,
    wet: bool,
    /// Metres since their last ring, and frames.
    walked: f32,
    since: u32,
    /// Which leg comes next, -1 or 1.
    side: f32,
}

#[derive(Default)]
pub(crate) struct Water {
    pub(crate) level: f32,
    rings: VecDeque<Ring>,
    waders: BTreeMap<String, Wader>,
    splashes: Vec<Splash>,
    pub(crate) splashed: u32,
    pub(crate) bubbles: crate::under::Bubbles,
    /// The waves of a sea.
    pub(crate) surf: Option<crate::shore::Surf>,
}

impl Water {
    /// Still water at this height.
    pub(crate) fn at(level: f32) -> Water {
        Water { level, ..Default::default() }
    }

    fn ring(&mut self, at: Vec3, born: u64, strength: f32, spray: bool) {
        if self.rings.len() == RINGS {
            self.rings.pop_front();
        }
        self.rings.push_back(Ring { x: at.x, z: at.z, born, strength: strength.clamp(0.05, 2.0), spray });
    }

    fn splash(&mut self, at: Vec3, born: u64, strength: f32, spray: bool) {
        let at = Vec3::new(at.x, self.level, at.z);
        self.ring(at, born, strength, spray);
        self.splashes.push(Splash { at, strength });
        self.splashed += 1;
    }
}

/// The solid parts of a body as they lie: each one's shape, where it is and what a cubic metre of
/// it weighs.
fn parts<'a>(colliders: &'a ColliderSet, body: &'a RigidBody) -> impl Iterator<Item = (SharedShape, rapier3d::prelude::Pose, f32)> + 'a {
    body.colliders().iter().filter_map(|&c| colliders.get(c)).filter(|c| !crate::world::is_skirt(c)).flat_map(|c: &Collider| {
        let (at, weighs) = (*c.position(), c.density());
        let shapes = match c.shape().as_compound() {
            Some(compound) => compound.shapes().iter().map(|(pose, shape)| (shape.clone(), at * *pose, weighs)).collect(),
            None => vec![(c.shared_shape().clone(), at, weighs)],
        };
        shapes
    })
}

impl World {
    /// Buoyancy and drag on whatever loose is in the water, before the physics steps: each part
    /// that is under is pushed up by the water it takes the place of, so what is lighter than water
    /// floats at its own height and bobs, and everything is slowed.
    pub(crate) fn float(&mut self) {
        let Some(level) = self.water_level() else { return };
        let up = -self.physics.gravity;
        for thing in &self.things {
            let Some(body) = self.physics.bodies.get(thing.body) else { continue };
            if !body.is_dynamic() || body.is_sleeping() || self.is_boat(thing.body) {
                continue;
            }
            let at = body.translation();
            let level = self.water_at(at.x, at.z).unwrap_or(level);
            let (mut lifts, mut under, mut all) = (Vec::new(), 0.0, 0.0);
            for (shape, pose, weighs) in parts(&self.physics.colliders, body) {
                let room = shape.compute_aabb(&pose);
                let size = shape.mass_properties(1.0).mass();
                let share = ((level - room.mins.y) / (room.maxs.y - room.mins.y).max(0.001)).clamp(0.0, 1.0);
                (under, all) = (under + size * share, all + size);
                if share > 0.0 && weighs > 0.0 {
                    // no more than twice its own weight, or a cork would leap out of the water
                    let lift = size * weighs * (WEIGHS / weighs * share).min(2.0);
                    lifts.push((room.center(), lift * body.gravity_scale()));
                }
            }
            if under <= 0.0 {
                continue;
            }
            let share = under / all;
            let body = &mut self.physics.bodies[thing.body];
            for (at, kilograms) in lifts {
                body.apply_impulse_at_point(up * kilograms * DT, at, false);
            }
            body.set_linvel(body.linvel() * (1.0 - (3.0 + 12.0 * share) * DT), false);
            body.set_angvel(body.angvel() * (1.0 - (1.0 + 4.0 * share) * DT), false);
        }
    }

    /// The height of the water, if there is any.
    pub fn water_level(&self) -> Option<f32> {
        self.water.as_ref().map(|w| w.level)
    }

    /// How far under the water a point is: 0 above it, and where there is none.
    pub fn water_depth(&self, at: Vec3) -> f32 {
        self.water_at(at.x, at.z).map_or(0.0, |level| (level - at.y).max(0.0))
    }

    /// Rings spreading from a point of the water: `strength` 0.1 (a stir) to 2.
    pub fn ripple(&mut self, at: Vec3, strength: f32) {
        let frame = self.frame;
        if let Some(water) = &mut self.water {
            water.ring(at, frame, strength, false);
        }
    }

    /// Water thrown up at a point: spray, foam and rings. It is one of `splashes`.
    pub fn splash(&mut self, at: Vec3, strength: f32) {
        let frame = self.frame;
        if let Some(water) = &mut self.water {
            water.splash(at, frame, strength, true);
        }
    }

    /// The water broken in this step, by waders, what fell in and `splash`: for a game's sounds.
    pub fn splashes(&self) -> &[Splash] {
        self.water.as_ref().map_or(&[], |w| &w.splashes)
    }

    pub(crate) fn hush_water(&mut self) {
        if let Some(water) = &mut self.water {
            water.splashes.clear();
        }
    }

    /// Ring the water round whoever is in it, and splash where one goes in.
    pub(crate) fn wade(&mut self) {
        let Some(mut water) = self.water.take() else { return };
        water.splashes.clear();
        let (now, level) = (self.frame, water.level);
        while water.rings.front().is_some_and(|r| (now - r.born) as f32 * DT >= LIFE) {
            water.rings.pop_front();
        }
        for person in self.people() {
            let feet = person.feet;
            let depth = level + water.surf.as_ref().map_or(0.0, |s| s.high(feet.x, feet.z, now as f32 * DT)) - feet.y;
            // one who sits or lies is on something, not in the water
            let wet = depth > 0.03 && !person.held;
            let Some(wader) = water.waders.get_mut(person.name) else {
                let wader = Wader { feet, wet, walked: 0.0, since: 0, side: 1.0 };
                water.waders.insert(person.name.into(), wader);
                continue;
            };
            let moved = feet - wader.feet;
            // put somewhere else is not walking or falling there
            let moved = if moved.length() > 1.0 { Vec3::ZERO } else { moved };
            let speed = Vec2::new(moved.x, moved.z).length() / DT;
            let (was_wet, mut splash, mut ring) = (wader.wet, None, None);
            (wader.feet, wader.wet) = (feet, wet);
            if wet && !was_wet {
                (wader.walked, wader.since) = (0.0, 0);
                let sinking = (-moved.y / DT).max(0.0);
                splash = Some((feet, (0.45 + sinking * 0.2 + speed * 0.08).min(2.0), true));
            } else if person.swimming && depth > SUNK {
                // nothing shows on the surface of one well under it
                wader.since = 0;
            } else if person.swimming {
                // a wake from the shoulders, and rings round one who treads water
                wader.since += 1;
                let going = speed > 0.25;
                if wader.since >= if going { WAKE } else { TREAD } {
                    wader.since = 0;
                    let ahead = Vec3::new(moved.x, 0.0, moved.z).normalize_or_zero() * 0.55;
                    ring = Some(if going { (feet + ahead, 0.22 + speed * 0.14) } else { (feet, 0.2) });
                }
            } else if wet {
                wader.walked += speed * DT;
                wader.since += 1;
                if wader.walked >= STRIDE {
                    (wader.walked, wader.since, wader.side) = (wader.walked - STRIDE, 0, -wader.side);
                    let beside = Vec3::new(-moved.z, 0.0, moved.x).normalize_or_zero() * 0.14 * wader.side;
                    let shallow = depth < ALL_UNDER;
                    let strength = if shallow { 0.3 + speed * 0.12 } else { 0.2 + speed * 0.05 };
                    splash = Some((feet + beside, strength, shallow));
                } else if wader.since >= STIR {
                    wader.since = 0;
                    ring = Some((feet, 0.18));
                }
            }
            if let Some((at, strength, spray)) = splash {
                water.splash(at, now, strength, spray);
            }
            if let Some((at, strength)) = ring {
                water.ring(at, now, strength, false);
            }
        }
        // what is loose and has just broken the surface coming down, each part of it where it did:
        // a long log splashes along its length
        for thing in &self.things {
            let body = &self.physics.bodies[thing.body];
            if !body.is_dynamic() || body.is_sleeping() {
                continue;
            }
            let from = water.splashes.len();
            for (shape, pose, weighs) in parts(&self.physics.colliders, body) {
                let room = shape.compute_aabb(&pose);
                let (at, low) = (room.center(), room.mins.y);
                let velocity = body.velocity_at_point(at);
                // apart enough to be seen and heard as more than one, and not too many at once
                let near = |s: &Splash| Vec2::new(s.at.x - at.x, s.at.z - at.z).length() < 1.2;
                let fresh = water.splashes.len() < from + 3 && !water.splashes[from..].iter().any(near);
                if velocity.y < -1.0 && low < level && low - velocity.y * DT >= level && fresh {
                    let weight = (shape.mass_properties(1.0).mass() * weighs).cbrt();
                    water.splash(at, now, (velocity.length() * weight * 0.09).clamp(0.2, 2.0), true);
                }
            }
        }
        self.water = Some(water);
    }

    /// What the shader is told: the level, 1 if there is water and how many of each list; the
    /// rings (x, z, seconds old, strength, below zero if it throws no spray); and where someone
    /// stands through the surface (x, z, how thick), the nearest the eye.
    #[allow(clippy::type_complexity)]
    pub(crate) fn water_told(&self, eye: Vec3) -> ([f32; 4], [[f32; 4]; RINGS], [[f32; 4]; CONTACTS]) {
        let (mut rings, mut contacts) = ([[0.0; 4]; RINGS], [[0.0; 4]; CONTACTS]);
        let Some(water) = &self.water else { return ([0.0; 4], rings, contacts) };
        for (to, r) in rings.iter_mut().zip(&water.rings) {
            let age = self.frame.saturating_sub(r.born) as f32 * DT;
            *to = [r.x, r.z, age, if r.spray { r.strength } else { -r.strength }];
        }
        let through = through(self.bodies().into_iter().flatten(), water.level, eye);
        for (to, &(at, radius)) in contacts.iter_mut().zip(&through) {
            *to = [at.x, at.z, radius, 0.0];
        }
        let count = [water.rings.len(), through.len().min(CONTACTS)];
        ([water.level, 1.0, count[0] as f32, count[1] as f32], rings, contacts)
    }
}

/// Where capsules come through the surface, and how thick each is, the nearest the eye first.
fn through(limbs: impl Iterator<Item = (Vec3, Vec3, f32)>, level: f32, eye: Vec3) -> Vec<(Vec3, f32)> {
    let mut found: Vec<(Vec3, f32)> = limbs
        .filter_map(|(a, b, radius)| {
            let (low, high) = (a.y.min(b.y), a.y.max(b.y));
            if low - radius > level || high + radius < level {
                return None;
            }
            let along = if high - low < 0.001 { 0.5 } else { ((level - a.y) / (b.y - a.y)).clamp(0.0, 1.0) };
            Some((a.lerp(b, along), radius))
        })
        .collect();
    found.sort_by(|a, b| a.0.distance_squared(eye).total_cmp(&b.0.distance_squared(eye)));
    found
}

/// A smooth curve through the middle two of four evenly spaced heights, `t` of the way between them.
fn curve(p: [f32; 4], t: f32) -> f32 {
    let [a, b, c, d] = p;
    b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
}

/// The surface of water at `level`, `half` metres each way from the middle: squares wherever
/// `ground` is under it or nearly, in tiles that are left out of a picture on their own. Each point
/// holds in `color[0]` how deep it is there, over a ground smoothed between the squares' corners, so
/// that a shore is a curve and not the straight edges where flat triangles come out of the water.
/// Near a gentle shore the squares are cut small and go on up the sand, for what the waves wet, and
/// `color[1]` is how much of that there is.
pub(crate) fn surface(level: f32, half: f32, ground: impl Fn(f32, f32) -> Option<f32>) -> Mesh {
    surface_with(level, half, 0.0, ground, |_, _| 0.0)
}

/// The same for a sea whose waves run `run_up` metres up the sand, told how far each point is `off`
/// dry ground, which goes into `color[2]`.
pub(crate) fn surface_with(level: f32, half: f32, run_up: f32, ground: impl Fn(f32, f32) -> Option<f32>, off: impl Fn(f32, f32) -> f32) -> Mesh {
    // waves need a finer surface as far out as they break, and as far up as they run
    let (wets, shallow, round) = if run_up > 0.0 { (run_up + 0.1, 1.5, 7) } else { (WETS, SHALLOW, 1) };
    let mut cells = (2.0 * half / CELL).ceil().max(1.0) as usize;
    if ground(0.0, 0.0).is_none() {
        // with no ground there are no shores to follow
        cells = cells.min(TILE * 2);
    }
    let side = 2.0 * half / cells as f32;
    let at = |u: f32| u * side - half;
    // the depths at the corners, and one more all round for the curves
    let wide = cells + 3;
    let depths: Vec<f32> = (0..wide * wide)
        .map(|k| ground(at((k % wide) as f32 - 1.0), at((k / wide) as f32 - 1.0)).map_or(10.0, |h| level - h))
        .collect();
    let depth = |i: usize, j: usize| depths[(j + 1) * wide + i + 1];
    let smooth = |u: f32, v: f32| {
        let (i, j) = ((u as usize).min(cells - 1), (v as usize).min(cells - 1));
        let row = |j: usize| curve(std::array::from_fn(|k| depths[j * wide + i + k]), u - i as f32);
        curve(std::array::from_fn(|k| row(j + k)), v - j as f32)
    };
    let range = |i: usize, j: usize| {
        let corners = [depth(i, j), depth(i, j + 1), depth(i + 1, j), depth(i + 1, j + 1)];
        corners.iter().fold((f32::MAX, f32::MIN), |(low, high), &d| (low.min(d), high.max(d)))
    };
    // steep ground is drawn broken, and the waves wet none of it
    let gentle = |i: usize, j: usize| {
        i >= cells || j >= cells || {
            let (low, high) = range(i, j);
            high - low < 0.9 * side
        }
    };
    // low ground far from any water is dry
    let by_water = |i: usize, j: usize| {
        let span = |at: usize| (at + 1).saturating_sub(round)..(at + 2 + round).min(wide);
        span(j).any(|j| span(i).any(|i| depths[j * wide + i] > 0.0))
    };
    // into how many each side of a square is cut: 0 where there is no water
    let cut = |i: usize, j: usize| {
        if i >= cells || j >= cells {
            return 0;
        }
        let (low, high) = range(i, j);
        let near = || (0..4).any(|k| by_water(i + k % 2, j + k / 2));
        let shore = high >= -wets && low < shallow && gentle(i, j) && near();
        if shore { CUT } else { usize::from(high >= -0.1) }
    };
    // how much of what the waves wet shows: none by a steep square, nor farther up
    let shows = |i: usize, j: usize| {
        let round = [(i, j), (i.wrapping_sub(1), j), (i, j.wrapping_sub(1)), (i.wrapping_sub(1), j.wrapping_sub(1))];
        f32::from(by_water(i, j) && round.iter().all(|&(i, j)| gentle(i, j)))
    };
    let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
    for tile_z in (0..cells).step_by(TILE) {
        for tile_x in (0..cells).step_by(TILE) {
            let (from, first) = (mesh.indices.len(), mesh.vertices.len());
            // by quarters of a square, so that squares share their corners
            let mut made = BTreeMap::new();
            let mut point = |mesh: &mut Mesh, i: usize, j: usize, (a, b): (usize, usize)| {
                let (u, v) = (i as f32 + a as f32 / CUT as f32, j as f32 + b as f32 / CUT as f32);
                *made.entry((i * CUT + a, j * CUT + b)).or_insert_with(|| {
                    let (x, z) = (at(u), at(v));
                    let y = if cut(i, j) == CUT { ground(x, z).map_or(level, |h| h.max(level)) } else { level };
                    let (s, t) = (a as f32 / CUT as f32, b as f32 / CUT as f32);
                    let across = |j: usize| shows(i, j) * (1.0 - s) + shows(i + 1, j) * s;
                    let color = [smooth(u, v), across(j) * (1.0 - t) + across(j + 1) * t, off(x, z)];
                    mesh.vertices.push(Vertex { pos: [x, y, z], normal: [0.0, 1.0, 0.0], color, uv: [0.0; 2] });
                    mesh.vertices.len() as u32 - 1
                })
            };
            for j in tile_z..(tile_z + TILE).min(cells) {
                for i in tile_x..(tile_x + TILE).min(cells) {
                    let pieces = cut(i, j);
                    if pieces == 0 {
                        continue;
                    }
                    // next to a cut square an edge has its points too, or the waves would open gaps
                    let beside = [
                        i.checked_sub(1).map_or(0, |i| cut(i, j)),
                        cut(i, j + 1),
                        cut(i + 1, j),
                        j.checked_sub(1).map_or(0, |j| cut(i, j)),
                    ];
                    if pieces == 1 && beside.contains(&CUT) {
                        let middle = point(&mut mesh, i, j, (CUT / 2, CUT / 2));
                        // round it from the corner by the way a triangle turns
                        let edges: [fn(usize) -> (usize, usize); 4] =
                            [|k| (0, k), |k| (k, CUT), |k| (CUT, CUT - k), |k| (CUT - k, 0)];
                        let mut rim = Vec::new();
                        for (edge, near) in edges.into_iter().zip(beside) {
                            let step = if near == CUT { 1 } else { CUT };
                            rim.extend((0..CUT).step_by(step).map(|k| point(&mut mesh, i, j, edge(k))));
                        }
                        for (k, &corner) in rim.iter().enumerate() {
                            mesh.indices.extend([middle, corner, rim[(k + 1) % rim.len()]]);
                        }
                        continue;
                    }
                    let step = CUT / pieces;
                    for q in (0..CUT).step_by(step) {
                        for p in (0..CUT).step_by(step) {
                            let [a, b, c, d] = [(p, q), (p, q + step), (p + step, q), (p + step, q + step)]
                                .map(|at| point(&mut mesh, i, j, at));
                            mesh.indices.extend([a, b, c, c, b, d]);
                        }
                    }
                }
            }
            if mesh.indices.len() == from {
                continue;
            }
            let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
            for v in &mesh.vertices[first..] {
                low = low.min(Vec3::from_array(v.pos));
                high = high.max(Vec3::from_array(v.pos));
            }
            let indices = from as u32..mesh.indices.len() as u32;
            mesh.chunks.push(Chunk { indices, broken: false, center: (low + high) * 0.5, radius: (high - low).length() * 0.5 });
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ColliderBuilder, Input, Pose, Steer, Terrain, run_script};
    use rapier3d::glamx::Quat;

    /// A pool a metre and a quarter deep at +Z, which is waded, dry ground to the south of it.
    fn pool() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(32, 2.0, |_, z| (1.0 - z * 0.25).clamp(-1.25, 0.5)));
        world.add_water(0.0, 32.0);
        world
    }

    #[test]
    fn a_wader_rings_and_splashes_the_water_and_is_slowed() {
        let mut world = pool();
        world.add_player(Vec3::new(0.0, 0.5, -4.0), 0.0);
        world.add_sound("wet", ["a.wav"]);
        world.on_step(|w| {
            let splashes: Vec<Vec3> = w.splashes().iter().map(|s| s.at).collect();
            for at in splashes {
                assert_eq!(at.y, 0.0, "on the surface");
                w.play("wet", at, 1.0);
            }
        });
        // dry, then in to the deep end; standing there still stirs it, without noise
        let script = "wait 60\nexpect splashes 0\nexpect player.depth 0\nforward 900\nexpect player.depth > 1.2\n\
                      expect splashes >= 8\nexpect heard.wet >= 8\nexpect heard.wet <= 40\nwait 30\nexpect clips 0";
        assert_eq!(run_script(world, script), 0);

        // as far in the same time on land, and much less far up to the chest
        let mut world = pool();
        world.add_walker("dry", Vec3::new(-4.0, 0.5, -20.0), 0.0);
        world.add_walker("wet", Vec3::new(4.0, -1.25, 14.0), 0.0);
        for name in ["dry", "wet"] {
            world.step(&Input::default());
            world.steer(name, Steer { go: Vec3::Z, ..Default::default() });
        }
        let start = [world.value("dry.z").unwrap(), world.value("wet.z").unwrap()];
        for _ in 0..60 {
            world.step(&Input::default());
        }
        let gone = [world.value("dry.z").unwrap() - start[0], world.value("wet.z").unwrap() - start[1]];
        assert!(gone[0] > 1.7 && gone[1] < gone[0] * 0.6 && gone[1] > 0.5, "{gone:?}");
        let (told, rings, contacts) = world.water_told(Vec3::ZERO);
        assert!(told[1] == 1.0 && told[2] >= 1.0 && told[3] == 1.0, "{told:?}");
        assert!(rings[0][2] > 0.0 && contacts[0][2] == 0.3 && (contacts[0][0] - 4.0).abs() < 0.1);
        // and the rings die away
        world.remove_thing("wet");
        for _ in 0..200 {
            world.step(&Input::default());
        }
        assert_eq!(world.water_told(Vec3::ZERO).0, [0.0, 1.0, 0.0, 0.0]);
    }

    /// The graphics card's own checks refuse a wrong pipeline; the picture shows the rest.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn what_is_under_water_is_seen_through_it_and_the_water_moves() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(32, 2.0, |_, _| -1.5));
        // a red post from the bed to a metre over the water
        world.add_box("post", Vec3::new(0.0, -0.25, 6.0), Vec3::new(0.5, 1.25, 0.5), [1.0, 0.05, 0.05], false);
        let (eye, target) = (Vec3::new(0.0, 2.0, 0.0), Vec3::new(0.0, 0.0, 6.0));
        world.camera.fixed = Some((eye, target));
        let mut renderer = crate::Renderer::offscreen();
        let view = crate::render::projection(eye, target, 320.0 / 180.0);
        let pixel = |p: Vec3| {
            let at = view.project_point3(p);
            ((at.y * -0.5 + 0.5) * 180.0) as usize * 320 + ((at.x * 0.5 + 0.5) * 320.0) as usize
        };
        let (above, under) = (pixel(Vec3::new(0.0, 0.6, 5.5)), pixel(Vec3::new(0.0, -0.8, 5.5)));
        let dry = renderer.capture(&world, 320, 180);
        world.add_water(0.0, 32.0);
        let wet = renderer.capture(&world, 320, 180);
        let red = |f: &crate::render::Frame, i: usize| i32::from(f.rgba[4 * i]) - i32::from(f.rgba[4 * i + 2]);
        assert!((red(&wet, above) - red(&dry, above)).abs() < 8, "over the water: {} {}", red(&wet, above), red(&dry, above));
        assert!(red(&wet, under) < red(&dry, under) - 30, "under it: {} {}", red(&wet, under), red(&dry, under));
        world.splash(Vec3::new(1.5, 0.0, 5.0), 1.5);
        for _ in 0..12 {
            world.step(&Input::default());
        }
        let later = renderer.capture(&world, 320, 180);
        let changed = |a: &crate::render::Frame, b: &crate::render::Frame| {
            a.rgba.chunks(4).zip(b.rgba.chunks(4)).filter(|(a, b)| a[0].abs_diff(b[0]) > 4).count()
        };
        assert!(changed(&wet, &later) > 2000, "the water stood still: {}", changed(&wet, &later));
    }

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn still_water_mirrors_what_stands_over_it_but_not_on_low() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(32, 2.0, |_, _| -1.5));
        world.add_water(0.0, 32.0);
        // wholly over the water, so that only its image can be red below the surface
        world.add_box("post", Vec3::new(0.0, 1.2, 8.0), Vec3::new(1.0, 0.8, 0.5), [1.0, 0.05, 0.05], false);
        let (eye, target) = (Vec3::new(0.0, 1.5, 0.0), Vec3::new(0.0, 0.0, 6.0));
        world.camera.fixed = Some((eye, target));
        let mut renderer = crate::Renderer::offscreen();
        let at = crate::render::projection(eye, target, 320.0 / 180.0).project_point3(Vec3::new(0.0, -1.2, 7.5));
        let image = ((at.y * -0.5 + 0.5) * 180.0) as usize * 320 + ((at.x * 0.5 + 0.5) * 320.0) as usize;
        let red = |f: crate::render::Frame| i32::from(f.rgba[4 * image]) - i32::from(f.rgba[4 * image + 2]);
        let high = red(renderer.capture(&world, 320, 180));
        world.graphics = crate::Graphics::Low;
        let low = red(renderer.capture(&world, 320, 180));
        assert!(high > low + 20, "no image of the post: {high} on high, {low} on low");
    }

    #[test]
    fn what_falls_in_splashes_once_and_floats_if_it_is_light() {
        // a crate comes up and rides high, one as heavy as stone goes to the bottom
        let mut world = pool();
        world.add_box("crate", Vec3::new(0.0, 3.0, 12.0), Vec3::splat(0.4), [1.0; 3], true);
        assert_eq!(run_script(world, "wait 300\nexpect splashes 1\nexpect crate.y > 0.1\nexpect crate.y < 0.5"), 0);
        let mut world = pool();
        let mesh = world.add_mesh(Mesh::new(Vec::new(), Vec::new(), None));
        world.add_prop("stone", mesh, Vec3::new(0.0, 3.0, 12.0), ColliderBuilder::cuboid(0.4, 0.4, 0.4).density(2500.0));
        assert_eq!(run_script(world, "wait 300\nexpect splashes 1\nexpect stone.y < -0.8"), 0);
        // a log lies along the surface, however it went in, and splashes along its length
        let mut world = pool();
        let shapes = (0..4).map(|i| (Pose::from_translation(Vec3::Y * i as f32), SharedShape::capsule_y(0.4, 0.2))).collect();
        let lean = Pose::from_parts(Vec3::new(0.0, 1.5, 10.0), Quat::from_rotation_x(1.2));
        world.add_loose("log", lean, ColliderBuilder::compound(shapes).density(700.0), [0.0, 0.0]);
        world.on_step(|w| {
            let most = w.splashes().len().max(w.value("most").unwrap_or(0.0) as usize);
            let all = w.splashes().len() as f32 + w.value("all").unwrap_or(0.0);
            w.report("most", most as f32);
            w.report("all", all);
        });
        for _ in 0..600 {
            world.step(&Input::default());
        }
        let (pose, all) = (world.thing_pose("log").unwrap(), world.value("all").unwrap());
        let ends = [-0.4, 3.4].map(|y| pose.transform_point(Vec3::Y * y));
        assert!(ends.iter().all(|e| (-0.35..0.15).contains(&e.y)), "it floats flat: {ends:?}");
        assert!(all >= 2.0, "{all} splashes along it");
    }

    #[test]
    fn the_surface_is_only_where_the_ground_is_under_it() {
        let world = pool();
        let mesh = surface(0.0, 32.0, |x, z| world.height_at(x, z));
        // the ground crosses the level at z = 4, and the pool is the 28 m from there to the edge
        assert!(mesh.vertices.iter().all(|v| v.pos[2] >= 2.0), "no water over dry ground");
        for v in &mesh.vertices {
            let ground = world.height_at(v.pos[0], v.pos[2]).unwrap();
            assert!((v.pos[1] - ground.max(0.0)).abs() < 1e-5, "level, or on the sand it wets: {:?}", v.pos);
            assert!((v.color[0] + ground).abs() < 0.1, "{:?} is {} deep over {ground}", v.pos, v.color[0]);
        }
        // two rows of squares cut small by the shore, then one that meets them, then whole ones
        assert_eq!(mesh.indices.len(), 32 * (2 * CUT * CUT * 6 + (CUT + 3) * 3 + 12 * 6));
        // and no gaps for the waves to open: an edge of only one triangle is on the outside
        let mut edges = BTreeMap::new();
        for t in mesh.indices.chunks(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *edges.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
        for ((a, b), times) in edges {
            let [a, b] = [a, b].map(|i| mesh.vertices[i as usize].pos);
            let outside = [-32.0, 32.0].iter().any(|&x| a[0] == x && b[0] == x) || [2.0, 32.0].iter().any(|&z| a[2] == z && b[2] == z);
            assert_eq!(times, if outside { 1 } else { 2 }, "{a:?} to {b:?}");
        }
        assert_eq!(mesh.chunks.iter().map(|c| c.indices.len()).sum::<usize>(), mesh.indices.len());
        let deep = mesh.vertices.iter().map(|v| v.color[0]).fold(0.0, f32::max);
        assert!((deep - 1.25).abs() < 0.001, "each point knows its depth: {deep}");
        // level ground a little over the water is not wet by it
        assert!(surface(-0.1, 32.0, |_, _| Some(0.0)).vertices.iter().all(|v| v.color[1] == 0.0 && v.pos[1] == -0.1));
        // with no ground, a few big squares
        assert_eq!(surface(0.0, 500.0, |_, _| None).indices.len(), 64 * 64 * 6);
    }
}
