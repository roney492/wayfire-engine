//! Hands with fingers of their own, for a character whose model's came joined into a mitten.

use std::f32::consts::{PI, TAU};

use image::RgbaImage;
use rapier3d::glamx::{Vec2, Vec3};

use crate::world::Pulled;
use crate::{Skin, Vertex, World};

const FINGERS: [&str; 5] = ["Thumb", "Index", "Middle", "Ring", "Pinky"];
/// Corners round a finger, and round the palm.
const ROUND: usize = 10;
const PALM_ROUND: usize = 14;

type Pull = ([usize; 4], [f32; 4]);

/// `share` of `a`'s pull and the rest of `b`'s.
fn between(a: usize, b: usize, share: f32) -> Pull {
    ([a, b, 0, 0], [share, 1.0 - share, 0.0, 0.0])
}

/// One cross-section of a finger or a palm: where its middle is, half as wide and half as deep as
/// it is there, the bones that hold it, and what its back is shaded.
#[derive(Clone, Copy)]
struct Ring {
    at: Vec3,
    wide: f32,
    deep: f32,
    pull: Pull,
    back: Vec3,
}

const PLAIN: Vec3 = Vec3::ONE;
const KNUCKLE: Vec3 = Vec3::new(0.93, 0.86, 0.85);
const NAIL: Vec3 = Vec3::new(1.12, 0.99, 0.99);

/// The surfaces as they are made: a skin of their own, to go onto the model's.
struct Made {
    rest: Vec<Vertex>,
    pulls: Vec<Pull>,
    indices: Vec<u32>,
    /// A vertex of the old hand, whose colour and place in the picture the new skin takes.
    like: Vertex,
}

impl Made {
    fn push(&mut self, at: Vec3, pull: Pull, tint: Vec3) -> u32 {
        let color = (Vec3::from_array(self.like.color) * tint).to_array();
        self.rest.push(Vertex { pos: at.to_array(), color, ..self.like });
        self.pulls.push(pull);
        self.rest.len() as u32 - 1
    }

    /// A closed surface through `rings`, from a point at `ends[0]` to one at `ends[1]`, each
    /// section wide along `across` and its back towards `dorsal`. `square` is 2 for a round section
    /// and more for one flatter sided.
    fn tube(&mut self, rings: &[Ring], ends: [Vec3; 2], across: Vec3, dorsal: Vec3, square: f32, round: usize) {
        let first = self.rest.len() as u32;
        for (i, ring) in rings.iter().enumerate() {
            let before = if i == 0 { ends[0] } else { rings[i - 1].at };
            let after = rings.get(i + 1).map_or(ends[1], |r| r.at);
            let along = (after - before).normalize_or_zero();
            let one = (across - along * across.dot(along)).normalize_or_zero();
            let two = along.cross(one);
            for k in 0..round {
                let (sin, cos) = (k as f32 / round as f32 * TAU).sin_cos();
                let bent = |x: f32| x.abs().powf(2.0 / square).copysign(x);
                let out = one * (bent(cos) * ring.wide) + two * (bent(sin) * ring.deep);
                let tint = if out.normalize_or_zero().dot(dorsal) > 0.7 { ring.back } else { PLAIN };
                self.push(ring.at + out, ring.pull, tint);
            }
        }
        let Some(last) = rings.last() else { return };
        let start = self.push(ends[0], rings[0].pull, PLAIN);
        let end = self.push(ends[1], last.pull, PLAIN);
        let n = round as u32;
        let top = first + (rings.len() as u32 - 1) * n;
        for k in 0..n {
            let j = (k + 1) % n;
            self.indices.extend([start, first + j, first + k]);
            self.indices.extend([end, top + k, top + j]);
            for i in 0..rings.len() as u32 - 1 {
                let (a, b) = (first + i * n + k, first + i * n + j);
                self.indices.extend([a, b, a + n, b, b + n, a + n]);
            }
        }
    }

    /// A finger or thumb through `joints`, the first of them inside the palm, `radius` thick at
    /// each. `bones[i]` holds what lies between joint `i` and the next; at a joint both sides do.
    fn finger(&mut self, joints: [Vec3; 5], radius: [f32; 5], bones: [usize; 4], across: Vec3, dorsal: Vec3) {
        let along = (joints[4] - joints[3]).normalize_or(Vec3::Z);
        let tip = radius[4];
        // the skin, not the last joint's middle, ends where the model's did
        let mut joints = joints;
        joints[4] -= along * (tip * 0.8);
        let mut rings = Vec::new();
        for i in 0..4 {
            let (from, to) = (joints[i], joints[i + 1]);
            let length = from.distance(to);
            const STEPS: usize = 3;
            for step in 0..STEPS + usize::from(i == 3) {
                let u = step as f32 / STEPS as f32;
                // a little thinner between the joints than at them
                let r = (radius[i] + (radius[i + 1] - radius[i]) * u) * (1.0 - 0.08 * (PI * u).sin());
                let (before, after) = (u * length, (1.0 - u) * length);
                let pull = if i > 0 && before < r {
                    between(bones[i], bones[i - 1], 0.5 + 0.5 * before / r)
                } else if i < 3 && after < r {
                    between(bones[i], bones[i + 1], 0.5 + 0.5 * after / r)
                } else {
                    between(bones[i], bones[i], 1.0)
                };
                let back = if i == 3 && (0.3..0.95).contains(&u) {
                    NAIL
                } else if i > 1 && u < 0.2 || (i == 1 || i == 2) && u > 0.8 {
                    KNUCKLE
                } else {
                    PLAIN
                };
                rings.push(Ring { at: from.lerp(to, u), wide: r, deep: r * 0.9, pull, back });
            }
        }
        for angle in [0.6f32, 1.15] {
            let (sin, cos) = angle.sin_cos();
            let at = joints[4] + along * (tip * sin);
            rings.push(Ring { at, wide: tip * cos, deep: tip * cos * 0.9, pull: between(bones[3], bones[3], 1.0), back: PLAIN });
        }
        self.tube(&rings, [joints[0] - along * (radius[0] * 0.5), joints[4] + along * tip], across, dorsal, 2.0, ROUND);
    }

    /// Each vertex faces the way the triangles round it do.
    fn smooth(&mut self) {
        let mut normals = vec![Vec3::ZERO; self.rest.len()];
        for t in self.indices.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|i| Vec3::from_array(self.rest[t[i] as usize].pos));
            for &i in t {
                normals[i as usize] += (b - a).cross(c - a);
            }
        }
        for (v, n) in self.rest.iter_mut().zip(normals) {
            v.normal = n.normalize_or_zero().to_array();
        }
    }
}

/// The corner of `faces` that is seen nearest their usual colour, coloured to be just that: the
/// middle value of the colour at the middle of each face.
fn like_most(rest: &[Vertex], faces: &[[usize; 3]], picture: Option<&RgbaImage>) -> Option<Vertex> {
    let seen = |uv: [f32; 2], color: [f32; 3]| {
        let own = Vec3::from_array(color).powf(1.0 / 2.2);
        let Some(picture) = picture else { return own };
        let at = |u: f32, side: u32| ((u.rem_euclid(1.0) * side as f32) as u32).min(side - 1);
        let p = picture.get_pixel(at(uv[0], picture.width()), at(uv[1], picture.height()));
        own * Vec3::new(f32::from(p[0]), f32::from(p[1]), f32::from(p[2])) / 255.0
    };
    let mut channels: [Vec<f32>; 3] = Default::default();
    for t in faces {
        let mean = |of: fn(&Vertex, usize) -> f32, k: usize| t.iter().map(|&i| of(&rest[i], k)).sum::<f32>() / 3.0;
        let uv = [0, 1].map(|k| mean(|v, k| v.uv[k], k));
        let color = [0, 1, 2].map(|k| mean(|v, k| v.color[k], k));
        let c = seen(uv, color);
        channels.iter_mut().zip(c.to_array()).for_each(|(list, c)| list.push(c));
    }
    let usual = Vec3::from_array(channels.map(|mut list| {
        list.sort_by(f32::total_cmp);
        list.get(list.len() / 2).copied().unwrap_or(1.0)
    }));
    let nearest = faces.iter().flatten().copied().min_by(|&a, &b| {
        let off = |i: usize| seen(rest[i].uv, rest[i].color).distance_squared(usual);
        off(a).total_cmp(&off(b))
    })?;
    let like = rest[nearest];
    let short = (usual / seen(like.uv, like.color).max(Vec3::splat(0.05))).powf(2.2);
    Some(Vertex { color: (Vec3::from_array(like.color) * short).to_array(), ..like })
}

/// The bones of one hand, and the way it lies as the model stands.
#[allow(dead_code)] // `upper` is for the wrists' own module
pub(crate) struct HandBones {
    pub upper: usize,
    pub fore: usize,
    pub hand: usize,
    /// Thumb first, each from its root to its tip.
    pub fingers: [[usize; 4]; 5],
    /// Unit: from the wrist to the knuckles, from the index finger to the little one, and out of
    /// the palm.
    pub along: Vec3,
    pub across: Vec3,
    pub palm: Vec3,
}

/// `list` without what `kept` is false for.
fn keep<T>(list: &mut Vec<T>, kept: &[bool]) {
    let mut next = kept.iter();
    list.retain(|_| next.next() == Some(&true));
}

impl Skin {
    /// Take off each hand the model came with and build one on its finger bones: a palm of the
    /// same outline, and a thumb and four fingers each a surface of its own, so that none is webbed
    /// to the next however they curl. For bones named as Mixamo names them (`LeftHand`,
    /// `LeftHandIndex1` to `4`). The new skin takes the usual colour of the model's skin where
    /// `bare` says it is bare, a cheek say (a place as the model stands), and of the old hand if it
    /// says nowhere. Call it as `add_bone`. Returns how many hands it made.
    pub fn remake_hands(&mut self, world: &mut World, bare: impl Fn(Vec3) -> bool) -> usize {
        let material = world.meshes[self.mesh].material;
        let picture = material.and_then(|m| (world.materials[m].color)());
        let bare: Vec<bool> = self.rest.iter().map(|v| bare(Vec3::from_array(v.pos))).collect();
        let tone = self.tone(&world.meshes[self.mesh].indices, &bare, picture.as_ref());
        (0..2).filter(|&side| self.remake_hand(world, side, picture.as_ref(), tone).is_some()).count()
    }

    /// The usual colour of the faces whose corners are all `bare`, and a vertex of theirs that comes
    /// nearest it, made just that colour: what new skin is made like.
    fn tone(&self, indices: &[u32], bare: &[bool], picture: Option<&RgbaImage>) -> Option<Vertex> {
        let faces: Vec<[usize; 3]> = indices
            .chunks_exact(3)
            .map(|t| [t[0], t[1], t[2]].map(|i| i as usize))
            .filter(|t| t.iter().all(|&i| bare[i]))
            .collect();
        like_most(&self.rest, &faces, picture)
    }

    /// `side` 0 is the left hand and 1 the right; none unless its bones are named as Mixamo names
    /// them.
    pub(crate) fn hand_bones(&self, side: usize) -> Option<HandBones> {
        let name = ["Left", "Right"][side];
        let find = |end: String| self.bones.iter().position(|b| b.name.ends_with(&end));
        let hand = find(format!("{name}Hand"))?;
        let fore = self.bones[hand].parent?;
        let mut fingers = [[0; 4]; 5];
        for (chain, finger) in fingers.iter_mut().zip(FINGERS) {
            for (k, bone) in chain.iter_mut().enumerate() {
                *bone = find(format!("{name}Hand{finger}{}", k + 1))?;
            }
        }
        let joint = |b: usize| self.bones[b].rest;

        let root = joint(hand);
        let knuckles = fingers[1..].iter().map(|c| joint(c[0])).sum::<Vec3>() / 4.0;
        let along = (knuckles - root).try_normalize()?;
        let across = joint(fingers[4][0]) - joint(fingers[1][0]);
        let across = (across - along * across.dot(along)).try_normalize()?;
        let palm = -along.cross(across) * if side == 0 { 1.0 } else { -1.0 };
        let upper = self.bones[fore].parent.unwrap_or(fore);
        Some(HandBones { upper, fore, hand, fingers, along, across, palm })
    }

    fn remake_hand(&mut self, world: &mut World, side: usize, picture: Option<&RgbaImage>, tone: Option<Vertex>) -> Option<()> {
        let HandBones { fore, hand, fingers: chains, along, across, palm, .. } = self.hand_bones(side)?;
        let joint = |b: usize| self.bones[b].rest;
        // the hand's own frame: along it, across it from index to little finger, out of its back
        let (root, dorsal) = (joint(hand), -palm);
        // a point as (across, out of the back, along)
        let local = |p: Vec3| Vec3::new((p - root).dot(across), (p - root).dot(dorsal), (p - root).dot(along));
        let placed = |x: f32, y: f32, z: f32| root + across * x + dorsal * y + along * z;

        // what is the old hand: the vertices its bones pull more than half
        let mut ours = vec![false; self.bones.len()];
        for b in 0..self.bones.len() {
            ours[b] = b == hand || self.bones[b].parent.is_some_and(|p| ours[p]);
        }
        let held: Vec<bool> = self
            .pulls
            .iter()
            .map(|(by, w)| (0..4).filter(|&k| ours[by[k]]).map(|k| w[k]).sum::<f32>() > 0.5)
            .collect();
        let mesh = &world.meshes[self.mesh];
        let gone: Vec<bool> = mesh.indices.chunks_exact(3).map(|t| t.iter().all(|&i| held[i as usize])).collect();
        let mut old = vec![false; self.rest.len()];
        for (t, _) in mesh.indices.chunks_exact(3).zip(&gone).filter(|(_, g)| **g) {
            for &i in t {
                old[i as usize] = true;
            }
        }
        // each of those with the bone that pulls it hardest
        let skin: Vec<(Vec3, usize, usize)> = (0..self.rest.len())
            .filter(|&i| old[i])
            .map(|i| {
                let (by, w) = self.pulls[i];
                let most = (1..4).fold(0, |a, b| if w[b] > w[a] { b } else { a });
                (local(Vec3::from_array(self.rest[i].pos)), by[most], i)
            })
            .collect();
        let wrist = skin.iter().map(|v| v.0.z).fold(f32::MAX, f32::min);
        let knuckle = (chains[1..].iter().map(|c| local(joint(c[0])).z).sum::<f32>()) / 4.0;
        let span = knuckle - wrist;
        if skin.is_empty() || span <= 0.0 {
            return None;
        }

        // as thick as the old fingers, but no thicker than leaves them apart at the knuckles
        let apart = (1..4).map(|f| joint(chains[f][0]).distance(joint(chains[f + 1][0]))).sum::<f32>() / 3.0;
        let thick = |chain: &[usize; 4], most: [f32; 3]| {
            [0, 1, 2].map(|k| {
                let (a, b) = (joint(chain[k]), joint(chain[k + 1]));
                let way = (b - a).normalize_or_zero();
                let off: Vec<f32> = skin
                    .iter()
                    .filter(|v| v.1 == chain[k])
                    .map(|v| (Vec3::from_array(self.rest[v.2].pos) - a).reject_from_normalized(way).length())
                    .collect();
                let mean = off.iter().sum::<f32>() / off.len().max(1) as f32;
                if off.is_empty() { apart * most[k] } else { mean.clamp(apart * most[k] * 0.75, apart * most[k]) }
            })
        };

        let like = tone.or_else(|| {
            let faces: Vec<[usize; 3]> = mesh
                .indices
                .chunks_exact(3)
                .zip(&gone)
                .filter(|(_, g)| **g)
                .map(|(t, _)| [t[0], t[1], t[2]].map(|i| i as usize))
                .collect();
            like_most(&self.rest, &faces, picture)
        })?;
        let mut made = Made { rest: Vec::new(), pulls: Vec::new(), indices: Vec::new(), like };

        for chain in &chains[1..] {
            let r = thick(chain, [0.56, 0.5, 0.45]);
            let [a, b, c, d] = chain.map(joint);
            let base = a - (a - root) * 0.25;
            made.finger([base, a, b, c, d], [r[0], r[0], r[1], r[2], r[2] * 0.85], [hand, chain[0], chain[1], chain[2]], across, dorsal);
        }
        // the thumb, its ball reaching back to the wrist and its nail turned out from the hand
        let thumb = &chains[0];
        let r = thick(thumb, [0.7, 0.58, 0.48]);
        let [a, b, c, d] = thumb.map(joint);
        let nail = (dorsal - across).normalize();
        let base = root.lerp(a, 0.35);
        let aside = nail.cross(b - a).normalize_or(across);
        made.finger([base, a, b, c, d], [r[0] * 1.3, r[0], r[1], r[2], r[2] * 0.85], [hand, thumb[0], thumb[1], thumb[2]], aside, nail);

        // the palm, of the old one's outline at the wrist and its middle, ending under the knuckles
        let outline = |from: f32, to: f32, all: bool| {
            let (mut low, mut high) = (Vec2::MAX, Vec2::MIN);
            for v in skin.iter().filter(|v| (all || v.1 == hand) && (from..=to).contains(&v.0.z)) {
                (low, high) = (low.min(v.0.truncate()), high.max(v.0.truncate()));
            }
            (low.x <= high.x).then(|| ((low + high) * 0.5, (high - low) * 0.5))
        };
        let finger = thick(&chains[2], [0.56, 0.5, 0.45])[0];
        let [first, last] = [1, 4].map(|f| local(joint(chains[f][0])).x);
        let end = (
            Vec2::new((first + last) * 0.5, chains[1..].iter().map(|c| local(joint(c[0])).y).sum::<f32>() / 4.0),
            Vec2::new((last - first).abs() * 0.5 + finger, finger * 1.15),
        );
        let start = outline(wrist, wrist + span * 0.2, true).unwrap_or(end);
        let start = (start.0, start.1 * 0.82);
        let mid = outline(wrist + span * 0.4, wrist + span * 0.6, false)
            .map_or((start.0.lerp(end.0, 0.5), start.1.lerp(end.1, 0.5)), |(at, half)| {
                // trimmed from the back: the palm stays where it was, for what is held against it
                let trim = half.min(end.1 * Vec2::new(1.1, 1.4));
                (at - Vec2::new(0.0, half.y - trim.y), trim)
            });
        // the middle of the palm as deep as the old hand was there, thumb's ball and all: what is
        // held or rested against it was placed by that
        let low = skin
            .iter()
            .filter(|v| (wrist + span * 0.35..=wrist + span * 0.65).contains(&v.0.z) && (v.0.x - mid.0.x).abs() < mid.1.x * 0.9)
            .fold(mid.0.y - mid.1.y, |low, v| low.min(v.0.y));
        let top = mid.0.y + mid.1.y;
        let deep = ((top - low) * 0.5).min(end.1.y * 1.8);
        let mid = (Vec2::new(mid.0.x, low + deep), Vec2::new(mid.1.x, deep));
        let stations = [
            (wrist - span * 0.25, start.0, start.1 * 0.7),
            (wrist, start.0, start.1),
            (wrist + span * 0.5, mid.0, mid.1),
            (knuckle, end.0, end.1),
            (knuckle + finger * 0.6, end.0, end.1 * Vec2::new(0.9, 0.65)),
        ];
        let mut rings = Vec::new();
        for (i, pair) in stations.windows(2).enumerate() {
            let [(z0, c0, h0), (z1, c1, h1)] = [pair[0], pair[1]];
            for step in 0..3 + usize::from(i == stations.len() - 2) {
                let u = step as f32 / 3.0;
                let (z, centre, half) = (z0 + (z1 - z0) * u, c0.lerp(c1, u), h0.lerp(h1, u));
                let pull = between(fore, hand, (0.5 - (z - wrist) / (0.4 * span)).clamp(0.0, 1.0));
                let back = if (z - knuckle).abs() < span * 0.06 { KNUCKLE } else { PLAIN };
                rings.push(Ring { at: placed(centre.x, centre.y, z), wide: half.x, deep: half.y, pull, back });
            }
        }
        let cap = |s: (f32, Vec2, Vec2), by: f32| placed(s.1.x, s.1.y, s.0 + by);
        made.tube(&rings, [cap(stations[0], -span * 0.05), cap(stations[4], finger * 0.4)], across, dorsal, 2.6, PALM_ROUND);
        made.smooth();

        // the old hand's triangles off the model, and its vertices with them, so that nothing that
        // measures the skin finds a hand that is not drawn
        let by = self.by.inverse();
        let mesh = &mut world.meshes[self.mesh];
        mesh.indices = mesh.indices.chunks_exact(3).zip(&gone).filter(|(_, g)| !**g).flat_map(|(t, _)| t.to_vec()).collect();
        let mut kept: Vec<bool> = old.iter().map(|o| !o).collect();
        mesh.indices.iter().for_each(|&i| kept[i as usize] = true);
        let mut moved = Vec::with_capacity(kept.len());
        let mut base = 0;
        for &keep in &kept {
            moved.push(keep.then_some(base));
            base += u32::from(keep);
        }
        for i in &mut mesh.indices {
            *i = moved[*i as usize].unwrap_or(0);
        }
        mesh.indices.extend(made.indices.iter().map(|i| base + i));
        for part in &mut mesh.parts {
            part.vertices = part.vertices.iter().filter_map(|&v| moved[v as usize]).collect();
        }
        keep(&mut mesh.vertices, &kept);
        keep(&mut mesh.pulled, &kept);
        keep(&mut self.rest, &kept);
        keep(&mut self.pulls, &kept);
        for (i, (v, pull)) in made.rest.iter().zip(&made.pulls).enumerate() {
            // the mesh holds the model as it was loaded, the skin as it has been moved since
            let pos = by.transform_point3(Vec3::from_array(v.pos)).to_array();
            let normal = by.transform_vector3(Vec3::from_array(v.normal)).normalize_or_zero().to_array();
            mesh.vertices.push(Vertex { pos, normal, ..*v });
            mesh.pulled.push(Pulled { bones: pull.0.map(|b| b as u16), weights: pull.1, hair: 0.0 });
            // and it goes with the capsule of the nearest bone above that has one
            let mut bone = Some(pull.0[0]);
            while let Some(b) = bone {
                if let Some(part) = mesh.parts.iter_mut().find(|p| p.bone == b) {
                    part.vertices.push(base + i as u32);
                    break;
                }
                bone = self.bones[b].parent;
            }
        }
        (mesh.revision, mesh.made) = (mesh.revision + 1, mesh.made + 1);
        self.rest.extend(made.rest);
        self.pulls.extend(made.pulls);
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bone, Mesh};

    #[test]
    fn a_mitten_comes_off_and_five_separate_fingers_go_on() {
        let mut bones = vec![
            Bone { name: "rig:LeftForeArm".into(), parent: None, rest: Vec3::new(0.0, 0.0, -0.25) },
            Bone { name: "rig:LeftHand".into(), parent: Some(0), rest: Vec3::ZERO },
        ];
        let mut vertices = Vec::new();
        let mut pulls = Vec::new();
        let mut put = |at: Vec3, bone: usize| {
            vertices.push(Vertex { pos: at.to_array(), normal: [0.0, 1.0, 0.0], color: [1.0; 3], uv: [0.5; 2] });
            pulls.push(([bone, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]));
            vertices.len() as u32 - 1
        };
        // a sleeve that stays, and a palm
        let mut indices = vec![put(Vec3::new(0.0, 0.02, -0.2), 0), put(Vec3::new(0.02, 0.0, -0.2), 0), put(Vec3::new(0.0, -0.02, -0.2), 0)];
        for z in [0.0, 0.045, 0.08] {
            let corners = [(-0.035, -0.015), (0.035, -0.015), (0.0, 0.015)];
            indices.extend(corners.map(|(x, y)| put(Vec3::new(x, y, z), 1)));
        }
        let mut first_of = Vec::new();
        for (f, finger) in FINGERS.into_iter().enumerate() {
            let x = -0.03 + 0.02 * (f as f32 - 1.0);
            let mut parent = 1;
            for k in 1..=4 {
                let at = if f == 0 {
                    Vec3::new(-0.025 - 0.012 * k as f32, 0.0, 0.012 + 0.02 * k as f32)
                } else {
                    Vec3::new(x, 0.0, 0.065 + 0.028 * k as f32)
                };
                bones.push(Bone { name: format!("rig:LeftHand{finger}{k}"), parent: Some(parent), rest: at });
                parent = bones.len() - 1;
            }
            first_of.push(bones.len() - 4);
        }
        // the web between two fingers
        indices.extend([first_of[1], first_of[2], first_of[2] + 1].map(|b| put(bones[b].rest, b)));
        let mut world = World::new();
        let mut mesh = Mesh::new(vertices.clone(), indices.clone(), None);
        mesh.pulled = vec![Pulled { bones: [0; 4], weights: [1.0, 0.0, 0.0, 0.0], hair: 0.0 }; vertices.len()];
        let mesh = world.add_mesh(mesh);
        let mut skin = Skin::of(mesh, bones, vertices, pulls);

        assert_eq!(skin.remake_hands(&mut world, |_| false), 1, "there is a left hand and no right one");
        let mesh = world.mesh(skin.mesh);
        assert_eq!((mesh.vertices.len(), mesh.pulled.len()), (skin.rest.len(), skin.rest.len()));
        assert_eq!(&mesh.indices[..3], &indices[..3], "the sleeve stays");
        assert!(mesh.indices[3..].iter().all(|&i| i >= 3), "the new hand has vertices of its own");
        assert!((0..mesh.vertices.len() as u32).all(|v| mesh.indices.contains(&v)), "none of the old hand is left");
        // which finger a vertex goes with, if it goes wholly with one
        let finger = |i: u32| {
            let (by, w) = skin.pulls[i as usize];
            first_of.iter().position(|&f| (0..4).any(|k| (f..f + 4).contains(&by[k]) && w[k] > 0.5))
        };
        let mut volume = 0.0;
        for t in mesh.indices[3..].chunks_exact(3) {
            let mut of: Vec<usize> = t.iter().filter_map(|&i| finger(i)).collect();
            of.dedup();
            assert!(of.len() < 2, "a triangle joins fingers {of:?}");
            let [a, b, c] = [0, 1, 2].map(|k| Vec3::from_array(skin.rest[t[k] as usize].pos));
            volume += a.dot(b.cross(c)) / 6.0;
        }
        assert!(volume > 2e-5, "closed surfaces facing outwards hold {volume}");
        for (_, w) in &skin.pulls {
            assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        }
    }
}
