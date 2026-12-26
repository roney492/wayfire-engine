//! Hands with fingers of their own, for a character whose model's came joined into a mitten: the
//! hand of MPFB2's base mesh (CC0, see hand/CC0.txt), fitted to the model's finger bones.

use image::RgbaImage;
use rapier3d::glamx::{Mat3, Mat4, Vec2, Vec3};

use crate::world::Pulled;
use crate::{Skin, Vertex, World};

const FINGERS: [&str; 5] = ["Thumb", "Index", "Middle", "Ring", "Pinky"];

type Pull = ([usize; 4], [f32; 4]);

/// The left hand with a little forearm, as hand/make.py writes it.
const HAND: &[u8] = include_bytes!("hand/hand.glb");

/// Its joints: the elbow's, the wrist's, then each finger's four from its root to its tip, thumb
/// first.
const ELBOW: usize = 0;
const WRIST: usize = 1;
const JOINTS: usize = 22;

const fn digit(finger: usize, joint: usize) -> usize {
    2 + 4 * finger + joint
}

/// Unit: from the wrist to the knuckles, from the index finger to the little one, and out of the
/// palm. `knuckles` are the four fingers', index first; `side` 0 is the left hand and 1 the right.
fn axes(wrist: Vec3, knuckles: [Vec3; 4], side: usize) -> Option<(Vec3, Vec3, Vec3)> {
    let along = (knuckles.iter().sum::<Vec3>() / 4.0 - wrist).try_normalize()?;
    let across = knuckles[3] - knuckles[0];
    let across = (across - along * across.dot(along)).try_normalize()?;
    let palm = -along.cross(across) * if side == 0 { 1.0 } else { -1.0 };
    Some((along, across, palm))
}

/// The move that takes what lies about the bone `from.0` to `from.1` to lie about the bone `to.0`
/// to `to.1`: as much longer as that one is, `wide` times as thick, and turned so that the side of
/// it towards `from.2` comes to be towards `to.2`.
fn moved(from: (Vec3, Vec3, Vec3), to: (Vec3, Vec3, Vec3), wide: f32) -> Mat4 {
    let frame = |(a, b, up): (Vec3, Vec3, Vec3)| {
        let x = (b - a).normalize_or(Vec3::X);
        let y = (up - x * up.dot(x)).normalize_or(x.any_orthonormal_vector());
        Mat3::from_cols(x, y, x.cross(y))
    };
    let size = Vec3::new(to.0.distance(to.1) / from.0.distance(from.1).max(1e-6), wide, wide);
    let turn = frame(to) * Mat3::from_diagonal(size) * frame(from).transpose();
    Mat4::from_translation(to.0) * Mat4::from_mat3(turn) * Mat4::from_translation(-from.0)
}

/// 0 up to `low`, 1 from `high` on, and smoothly between.
fn eased(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The middle of some points seen end on, and half their breadth and depth.
fn outline(points: impl Iterator<Item = Vec3>) -> Option<(Vec2, Vec2)> {
    let (low, high) = points.fold((Vec2::MAX, Vec2::MIN), |(low, high), p| (low.min(p.truncate()), high.max(p.truncate())));
    (low.x <= high.x).then(|| ((low + high) * 0.5, (high - low) * 0.5))
}

/// The way each of `points` faces, as the triangles round it do.
fn faced(points: &[Vec3], indices: &[u32]) -> Vec<Vec3> {
    let mut normals = vec![Vec3::ZERO; points.len()];
    for t in indices.chunks_exact(3) {
        let [a, b, c] = [0, 1, 2].map(|i| points[t[i] as usize]);
        for &i in t {
            normals[i as usize] += (b - a).cross(c - a);
        }
    }
    normals.into_iter().map(Vec3::normalize_or_zero).collect()
}

/// The hand as the file has it.
struct Source {
    rest: Vec<Vec3>,
    /// What each vertex's colour is multiplied by: 1 on average.
    tint: Vec<Vec3>,
    /// By joint, the hardest first.
    pulls: Vec<Pull>,
    indices: Vec<u32>,
    joints: [Vec3; JOINTS],
}

impl Source {
    /// Mirrored into a right hand when `side` is 1.
    fn read(side: usize) -> Option<Source> {
        let file = gltf::Gltf::from_slice(HAND).ok()?;
        let part = file.meshes().next()?.primitives().next()?;
        let reader = part.reader(|_| file.blob.as_deref());
        let mirror = Vec3::new(if side == 0 { 1.0 } else { -1.0 }, 1.0, 1.0);
        let rest = reader.read_positions()?.map(|p| Vec3::from_array(p) * mirror).collect();
        let tint = reader.read_colors(0)?.into_rgb_f32().map(Vec3::from_array).collect();
        let by = reader.read_joints(0)?.into_u16().map(|j| j.map(usize::from));
        let pulls = by.zip(reader.read_weights(0)?.into_f32()).collect();
        let mut indices: Vec<u32> = reader.read_indices()?.into_u32().collect();
        if side == 1 {
            // a mirrored face goes round the other way
            indices.chunks_exact_mut(3).for_each(|t| t.swap(1, 2));
        }
        let mut joints = [Vec3::ZERO; JOINTS];
        for (joint, node) in joints.iter_mut().zip(file.skins().next()?.joints()) {
            *joint = Vec3::from_array(node.transform().decomposed().0) * mirror;
        }
        Some(Source { rest, tint, pulls, indices, joints })
    }

    /// Where each vertex goes for a hand whose joints are at `to`: each bone's part of it turned
    /// onto that bone, as long as it is, and all of it as thick as the knuckles are far apart.
    fn fitted(&self, to: &[Vec3; JOINTS], side: usize) -> Option<Vec<Vec3>> {
        let knuckles = |j: &[Vec3; JOINTS]| [1, 2, 3, 4].map(|f| j[digit(f, 0)]);
        let from = &self.joints;
        let (from_knuckles, to_knuckles) = (knuckles(from), knuckles(to));
        let (_, across, palm) = axes(from[WRIST], from_knuckles, side)?;
        let (_, to_across, to_palm) = axes(to[WRIST], to_knuckles, side)?;
        let wide = to_knuckles[0].distance(to_knuckles[3]) / from_knuckles[0].distance(from_knuckles[3]);
        let bone = |a: usize, b: usize, up: Vec3, to_up: Vec3| moved((from[a], from[b], up), (to[a], to[b], to_up), wide);
        let mut moves = [Mat4::IDENTITY; JOINTS];
        moves[ELBOW] = bone(ELBOW, WRIST, -palm, -to_palm);
        for f in 0..5 {
            // a finger's back is to the back of the hand, the thumb's nail turned out from its side
            let (up, to_up) = if f == 0 { (-palm - across, -to_palm - to_across) } else { (-palm, -to_palm) };
            for k in 0..3 {
                moves[digit(f, k)] = bone(digit(f, k), digit(f, k + 1), up, to_up);
            }
        }
        // the palm goes by the bones inside it, one to each knuckle, and what lies between two by both
        let inside = [1, 2, 3, 4].map(|f| bone(WRIST, digit(f, 0), -palm, -to_palm));
        let place = from_knuckles.map(|k| k.dot(across));
        let in_palm = |p: Vec3| {
            let at = p.dot(across);
            let f = (0..2).find(|&f| at < place[f + 1]).unwrap_or(2);
            let share = ((at - place[f]) / (place[f + 1] - place[f]).max(1e-6)).clamp(0.0, 1.0);
            inside[f].transform_point3(p).lerp(inside[f + 1].transform_point3(p), share)
        };
        let carried = |p: Vec3, by: usize| if by == WRIST { in_palm(p) } else { moves[by].transform_point3(p) };
        Some(self.rest.iter().zip(&self.pulls).map(|(&p, (by, w))| (0..4).map(|k| carried(p, by[k]) * w[k]).sum()).collect())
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
    /// Take off each hand the model came with and put the engine's own on its finger bones: five
    /// fingers with nails and knuckles, none webbed to the next however they curl. For bones named
    /// as Mixamo names them (`LeftHand`, `LeftHandIndex1` to `4`). The new skin takes the usual
    /// colour of the model's skin where `bare` says it is bare, a cheek say (a place as the model
    /// stands), and of the old hand if it says nowhere. Call it as `add_bone`. Returns how many
    /// hands it made.
    pub fn remake_hands(&mut self, world: &mut World, bare: impl Fn(Vec3) -> bool) -> usize {
        let material = world.meshes[self.mesh].material;
        let picture = material.and_then(|m| (world.materials[m].color)());
        let bare: Vec<bool> = self.rest.iter().map(|v| bare(Vec3::from_array(v.pos))).collect();
        let tone = self.tone(&world.meshes[self.mesh].indices, &bare, picture.as_ref());
        self.grips = Default::default();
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

        let (along, across, palm) = axes(joint(hand), [1, 2, 3, 4].map(|f| joint(fingers[f][0])), side)?;
        let upper = self.bones[fore].parent.unwrap_or(fore);
        Some(HandBones { upper, fore, hand, fingers, along, across, palm })
    }

    fn remake_hand(&mut self, world: &mut World, side: usize, picture: Option<&RgbaImage>, tone: Option<Vertex>) -> Option<()> {
        let HandBones { fore, hand, fingers: chains, along, across, palm, .. } = self.hand_bones(side)?;
        let source = Source::read(side)?;
        let joint = |b: usize| self.bones[b].rest;
        // the hand's own frame: along it, across it from index to little finger, out of its back
        let (root, dorsal) = (joint(hand), -palm);
        // a point as (across, out of the back, along)
        let local = |p: Vec3| Vec3::new((p - root).dot(across), (p - root).dot(dorsal), (p - root).dot(along));
        let placed = |p: Vec3| root + across * p.x + dorsal * p.y + along * p.z;

        // what is the old hand: the vertices its bones pull more than half, and those past the
        // wrist that they and the forearm's do between them
        let mut ours = vec![false; self.bones.len()];
        for b in 0..self.bones.len() {
            ours[b] = b == hand || self.bones[b].parent.is_some_and(|p| ours[p]);
        }
        let share = |(by, w): &Pull, of: &dyn Fn(usize) -> bool| (0..4).filter(|&k| of(by[k])).map(|k| w[k]).sum::<f32>();
        let armed: Vec<bool> = self.pulls.iter().map(|p| share(p, &|b| ours[b] || b == fore) > 0.5).collect();
        let beyond = |i: usize| armed[i] && local(Vec3::from_array(self.rest[i].pos)).z > 0.0;
        let held: Vec<bool> = self.pulls.iter().enumerate().map(|(i, p)| share(p, &|b| ours[b]) > 0.5 || beyond(i)).collect();
        let mesh = &world.meshes[self.mesh];
        let gone: Vec<bool> = mesh.indices.chunks_exact(3).map(|t| t.iter().all(|&i| held[i as usize])).collect();
        let mut old = vec![false; self.rest.len()];
        for (t, _) in mesh.indices.chunks_exact(3).zip(&gone).filter(|(_, g)| **g) {
            for &i in t {
                old[i as usize] = true;
            }
        }
        let skin: Vec<Vec3> = (0..self.rest.len()).filter(|&i| old[i]).map(|i| local(Vec3::from_array(self.rest[i].pos))).collect();
        let wrist = skin.iter().map(|v| v.z).fold(f32::MAX, f32::min);
        let knuckle = (chains[1..].iter().map(|c| local(joint(c[0])).z).sum::<f32>()) / 4.0;
        let span = knuckle - wrist;
        if skin.is_empty() || span <= 0.0 {
            return None;
        }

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

        // the engine's hand, fitted to these bones
        let mut joints = [root; JOINTS];
        joints[ELBOW] = joint(fore);
        for (f, chain) in chains.iter().enumerate() {
            for (k, &b) in chain.iter().enumerate() {
                joints[digit(f, k)] = joint(b);
            }
        }
        let mut at: Vec<Vec3> = source.fitted(&joints, side)?.into_iter().map(local).collect();
        let pulled = |of: &[usize]| -> Vec<f32> { source.pulls.iter().map(|p| share(p, &|j| of.contains(&j))).collect() };
        let (thumbed, palmed) = (pulled(&[digit(0, 0)]), pulled(&[ELBOW, WRIST, digit(0, 0)]));

        // its wrist into the sleeve, at 0.82 of the old one's outline there; never so much narrower
        // or so much thicker than a wrist that it is pinched or a tube
        let band = wrist..=wrist + span * 0.2;
        let was = outline(skin.iter().copied().filter(|p| band.contains(&p.z)));
        let is = outline(at.iter().zip(&thumbed).filter(|(p, t)| band.contains(&p.z) && **t < 0.5).map(|(p, _)| *p));
        if let (Some((was, broad)), Some((is, now))) = (was, is) {
            let size = (broad / now.max(Vec2::splat(1e-6)) * 0.82).clamp(Vec2::splat(0.9), Vec2::splat(1.3));
            for (p, thumb) in at.iter_mut().zip(&thumbed) {
                let tucked = (1.0 - eased(wrist - span * 0.1, wrist + span * 0.3, p.z)) * (1.0 - thumb);
                *p = p.truncate().lerp(was + (p.truncate() - is) * size, tucked).extend(p.z);
            }
        }

        // the middle of the palm as deep as the old hand was there, thumb's ball and all: what is
        // held or rested against it was placed by that. No deeper than three quarters of its breadth,
        // for a model whose old thumb hung far below its palm
        let [first, last] = [1, 4].map(|f| local(joint(chains[f][0])).x);
        let (centre, breadth) = ((first + last) * 0.5, (last - first).abs());
        let middle = |p: Vec3| (wrist + span * 0.35..=wrist + span * 0.65).contains(&p.z) && (p.x - centre).abs() < breadth * 0.75;
        let deepest = skin.iter().filter(|&&p| middle(p)).map(|p| p.y).fold(f32::MAX, f32::min);
        let within = at.iter().zip(&palmed).filter(|(p, palmed)| middle(**p) && **palmed > 0.5);
        let low = within.map(|(p, _)| p.y).fold(f32::MAX, f32::min);
        if deepest < f32::MAX && low < f32::MAX {
            let depth = deepest.max(-0.75 * breadth);
            // all that faces out of the palm moves together, so that its shape stays; and down its
            // middle it is nowhere more than 6 mm short of that depth, so that what lies across the
            // palm lies on it
            let facing = faced(&at.iter().map(|&p| placed(p)).collect::<Vec<_>>(), &source.indices);
            for ((p, palmed), n) in at.iter_mut().zip(&palmed).zip(facing) {
                let near = eased(wrist + span * 0.05, wrist + span * 0.35, p.z) * (1.0 - eased(wrist + span * 0.65, knuckle, p.z));
                let share = near * eased(-0.3, 0.5, n.dot(palm)) * (palmed * 2.0).min(1.0);
                let central = 1.0 - eased(breadth * 0.2, breadth * 0.55, (p.x - centre).abs());
                let shifted = p.y + (depth - low) * share;
                let filled = shifted + (shifted.min(depth + 0.006) - shifted) * central * share;
                p.y = filled.max(depth.min(p.y));
            }
        }

        let shaped: Vec<Vec3> = at.into_iter().map(placed).collect();
        let made: Vec<Vertex> = shaped
            .iter()
            .zip(faced(&shaped, &source.indices))
            .zip(&source.tint)
            .map(|((p, n), &tint)| Vertex { pos: p.to_array(), normal: n.to_array(), color: (Vec3::from_array(like.color) * tint).to_array(), ..like })
            .collect();
        let mut bones = [hand; JOINTS];
        bones[ELBOW] = fore;
        for (f, chain) in chains.iter().enumerate() {
            for (k, &b) in chain.iter().enumerate() {
                bones[digit(f, k)] = b;
            }
        }
        let pulls: Vec<Pull> = source.pulls.iter().map(|&(by, w)| (by.map(|j| bones[j]), w)).collect();

        // the old hand's triangles off the model, and its vertices with them, so that nothing that
        // measures the skin finds a hand that is not drawn
        let by = self.by.inverse();
        let mesh = &mut world.meshes[self.mesh];
        mesh.indices = mesh.indices.chunks_exact(3).zip(&gone).filter(|(_, g)| !**g).flat_map(|(t, _)| t.to_vec()).collect();
        let mut kept: Vec<bool> = old.iter().map(|o| !o).collect();
        mesh.indices.iter().for_each(|&i| kept[i as usize] = true);
        // what is left of the forearm ends at the wrist, so that none of it stands out of the new skin
        for i in (0..kept.len()).filter(|&i| kept[i] && armed[i]) {
            let p = Vec3::from_array(self.rest[i].pos);
            let past = local(p).z;
            if past > 0.0 {
                let back = p - along * past;
                self.rest[i].pos = back.to_array();
                mesh.vertices[i].pos = by.transform_point3(back).to_array();
            }
        }
        let mut moved = Vec::with_capacity(kept.len());
        let mut base = 0;
        for &keep in &kept {
            moved.push(keep.then_some(base));
            base += u32::from(keep);
        }
        for i in &mut mesh.indices {
            *i = moved[*i as usize].unwrap_or(0);
        }
        mesh.indices.extend(source.indices.iter().map(|i| base + i));
        for part in &mut mesh.parts {
            part.vertices = part.vertices.iter().filter_map(|&v| moved[v as usize]).collect();
        }
        keep(&mut mesh.vertices, &kept);
        keep(&mut mesh.pulled, &kept);
        keep(&mut self.rest, &kept);
        keep(&mut self.pulls, &kept);
        for (i, (v, pull)) in made.iter().zip(&pulls).enumerate() {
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
        self.rest.extend(made);
        self.pulls.extend(pulls);
        Some(())
    }
}

/// The built-in hand on bones of its own, `side` 0 the left and 1 the right, for tests.
#[cfg(test)]
pub(crate) fn built_in(side: usize) -> (World, Skin) {
    let source = Source::read(side).expect("the hand");
    let name = ["Left", "Right"][side];
    let bone = |j: usize| {
        let (part, parent) = match j {
            ELBOW => ("ForeArm".into(), None),
            WRIST => ("Hand".into(), Some(ELBOW)),
            _ => {
                let (f, k) = ((j - 2) / 4, (j - 2) % 4);
                (format!("Hand{}{}", FINGERS[f], k + 1), Some(if k == 0 { WRIST } else { j - 1 }))
            }
        };
        crate::Bone { name: format!("{name}{part}"), parent, rest: source.joints[j] }
    };
    let bones = (0..JOINTS).map(bone).collect();
    let vertices: Vec<Vertex> =
        source.rest.iter().map(|p| Vertex { pos: p.to_array(), normal: [0.0, 1.0, 0.0], color: [1.0; 3], uv: [0.0; 2] }).collect();
    let mut world = World::new();
    let mut mesh = crate::Mesh::new(vertices.clone(), source.indices.clone(), None);
    mesh.pulled = source.pulls.iter().map(|&(by, weights)| Pulled { bones: by.map(|b| b as u16), weights, hair: 0.0 }).collect();
    let mesh = world.add_mesh(mesh);
    (world, Skin::of(mesh, bones, vertices, source.pulls.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bone, Mesh};

    /// A sleeve's end and a hand as crude as can be on Mixamo's bones, with a web between two
    /// fingers: the world, its skin, its triangles and each finger's first bone.
    fn mitten(side: usize) -> (World, Skin, Vec<u32>, Vec<usize>) {
        let name = ["Left", "Right"][side];
        let mirror = Vec3::new(if side == 0 { 1.0 } else { -1.0 }, 1.0, 1.0);
        let mut bones = vec![
            Bone { name: format!("rig:{name}ForeArm"), parent: None, rest: Vec3::new(0.0, 0.0, -0.25) },
            Bone { name: format!("rig:{name}Hand"), parent: Some(0), rest: Vec3::ZERO },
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
            indices.extend(corners.map(|(x, y)| put(Vec3::new(x, y, z) * mirror, 1)));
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
                bones.push(Bone { name: format!("rig:{name}Hand{finger}{k}"), parent: Some(parent), rest: at * mirror });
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
        let skin = Skin::of(mesh, bones, vertices, pulls);
        (world, skin, indices, first_of)
    }

    #[test]
    fn a_mitten_comes_off_and_five_separate_fingers_go_on() {
        for side in 0..2 {
            let (mut world, mut skin, indices, first_of) = mitten(side);
            assert_eq!(skin.remake_hands(&mut world, |_| false), 1, "there is one hand and not the other");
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
            let place = |i: u32| Vec3::from_array(skin.rest[i as usize].pos);
            let mut volume = 0.0;
            for t in mesh.indices[3..].chunks_exact(3) {
                let mut of: Vec<usize> = t.iter().filter_map(|&i| finger(i)).collect();
                of.dedup();
                assert!(of.len() < 2, "a triangle joins fingers {of:?}");
                let [a, b, c] = [0, 1, 2].map(|k| place(t[k]));
                volume += a.dot(b.cross(c)) / 6.0;
            }
            assert!(volume > 2e-5, "closed surfaces facing outwards hold {volume}");
            for (_, w) in &skin.pulls {
                assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-5);
            }
            // each finger's skin ends where the model's tip joint is
            for &first in &first_of {
                let (from, tip) = (skin.bones[first + 2].rest, skin.bones[first + 3].rest);
                let way = (tip - from).normalize();
                let last = (0..skin.rest.len()).filter(|&i| (0..4).any(|k| skin.pulls[i].0[k] == first + 2 && skin.pulls[i].1[k] > 0.5));
                let end = last.map(|i| place(i as u32)).max_by(|a, b| a.dot(way).total_cmp(&b.dot(way))).expect("skin on the last joint");
                assert!(end.distance(tip) < 0.003, "{end} is not at {tip}");
            }
            // the middle of the palm as deep as the old one was: what is held was placed by that
            let palm = (3..skin.rest.len() as u32).filter(|&i| !matches!(finger(i), Some(1..))).map(place);
            let low = palm.filter(|p| (0.033..0.06).contains(&p.z) && p.x.abs() < 0.036).map(|p| p.y).fold(f32::MAX, f32::min);
            assert!((low + 0.015).abs() < 0.003, "the palm comes to {low}, not -0.015");
        }
    }
}
