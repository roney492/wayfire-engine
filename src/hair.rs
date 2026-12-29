//! Which vertices of a character are hair, found once from the model's own picture and shape. `loose`
//! swings them, but for a tail, which `tail` does, and `strands` grows hairs over them all.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::f32::consts::TAU;

use image::RgbaImage;
use rapier3d::glamx::{Vec2, Vec3};

use crate::loose::{SPOTS, Stands, Swing, TALL, over, round, strongest};
use crate::strands::{Scalp, grow};
use crate::tail::{LINKS, Tail};
use crate::{Skin, Vertex, World};

/// The springs of a character's hair, the same for all that is drawn with its mesh: four of them round
/// the head, behind, before it on either side and on top, so that each part of it lags in its own way.
/// `skull` is the middle of what it grows on.
pub(crate) fn hair(head: usize, spots: [Vec3; SPOTS], skull: Vec3, axes: [Vec3; 3], loose: f32, tall: f32) -> Swing {
    let loose = loose.clamp(0.025, 0.3);
    // long hair swings slower and farther than short, and none farther than it is long
    let beat = (0.52 / loose.sqrt()).clamp(1.2, 2.6) * TAU;
    let reach = (0.6 * loose).min(0.15);
    Swing {
        bone: head,
        over: over(spots),
        spots,
        skull: Some(skull),
        axes,
        tall,
        share: [1.0, 0.8, 0.8, 0.9],
        reach,
        // little into the face and neck, nor down into the shoulders
        within: [[1.0, 0.4], [0.5, 0.7], [1.0, 1.0]],
        stiff: beat * beat,
        damp: 0.25 * beat,
        // at a run of 5 m/s it trails by half its reach
        drag: 0.5 * reach * beat * beat / 5.0,
        lag: 1.8,
        stops: true,
    }
}

impl Skin {
    /// Find this character's hair once more: `Skin::load` and `Skin::new` have done it already, as they
    /// do for all that walks upright and has arms, so a game has no call for this unless it has changed the model's
    /// colours or shape since. It trails as they go, swings as the head turns or stops, bounces with
    /// their steps and stirs in `World::weather`'s wind; skin and eyes are not moved. Returns how many
    /// vertices are hair; with none, as for a bald head or a rig with no bone named "head", the model
    /// is as before. `World::loose` says how much all of it swings.
    ///
    /// Hair is what has the colour of the top of the head and hangs together with it, so this is not
    /// for a model in a hat.
    pub fn grow_hair(&self, world: &mut World) -> usize {
        let Some(stands) = Stands::of(self) else { return 0 };
        let picture = self.picture(world);
        let colours = self.seen(world, picture.as_ref());
        self.find_hair(world, &stands, &colours, picture.as_ref())
    }

    /// Say where this character's eyes are, and they are wet: light glints in them. For each eye the middle
    /// of it, in the space of its mesh as that was made (`World::mesh`), and from there, `right` is as far as its corner
    /// on the character's right and `up` as far as its upper lid. Before the first picture is drawn, as a
    /// material goes to the card once. False if there is no face there with a picture on it.
    pub fn set_eyes(&self, world: &mut World, middles: [Vec3; 2], right: Vec3, up: Vec3) -> bool {
        let mesh = &world.meshes[self.mesh];
        let ahead = up.cross(right).normalize_or_zero();
        let eyes = middles.map(|middle| eye(&mesh.vertices, &mesh.indices, middle, right, up, ahead));
        let ([Some(a), Some(b)], Some(material)) = (eyes, mesh.material) else { return false };
        world.materials[material].eyes = Some([a.0, b.0, [a.1.x, a.1.y, b.1.x, b.1.y]]);
        true
    }

    /// Say that what this character has on its head is a hat, not hair: it lies still, and no hairs grow on it.
    pub fn wears_a_hat(&self, world: &mut World) {
        let mesh = &mut world.meshes[self.mesh];
        (mesh.hair, mesh.tail, mesh.strands) = (None, None, None);
        mesh.pulled.iter_mut().for_each(|pull| pull.hair = pull.hair.min(0.0));
    }

    pub(crate) fn find_hair(&self, world: &mut World, stands: &Stands, colours: &[Vec3], picture: Option<&RgbaImage>) -> usize {
        let on_head: Vec<bool> = self.pulls.iter().map(|pull| self.hangs_on(strongest(pull), stands.head)).collect();
        let points = stands.points(self);
        let joint = stands.at(self.bones[stands.head].rest);
        let mesh = &world.meshes[self.mesh];
        let found = find(&points, colours, &on_head, &mesh.indices, joint, Vec3::Z);
        if let Some(material) = mesh.material.filter(|_| found.tints.is_some()) {
            world.materials[material].tints = found.tints;
        }
        let Found { weights, loose, .. } = &found;
        let hung: Vec<(Vec3, f32)> = points.iter().copied().zip(weights.iter().copied()).filter(|p| p.1 > 0.0 && p.1 <= 1.0).collect();
        let total: f32 = hung.iter().map(|p| p.1).sum();
        if total <= 0.0 {
            return 0;
        }
        let middle = hung.iter().map(|&(p, w)| p * w).sum::<Vec3>() / total;
        let hung_at: Vec<Vec3> = hung.iter().map(|p| p.0).collect();
        let spots = round(&hung_at, middle.y, hung_at.iter().map(|p| p.y).fold(middle.y, f32::max));
        let skull = stands.back(self, joint + Vec3::Y * SKULL * found.tall);
        let mesh = &mut world.meshes[self.mesh];
        mesh.hair = Some(hair(stands.head, spots.map(|p| stands.back(self, p)), skull, stands.axes(self), *loose, stands.tall(self)));
        mesh.tail = found.tail.map(|(at, thick)| {
            let thick = thick * stands.tall(self) / TALL;
            Tail::new(stands.head, at.map(|p| stands.back(self, p)), stands.axes(self)[1], thick, stands.tall(self), &mesh.parts).into()
        });
        for (pull, &w) in mesh.pulled.iter_mut().zip(weights) {
            pull.hair = if w > 0.0 { w } else { pull.hair.min(0.0) };
        }
        let scalp = Scalp {
            points: &points,
            normals: &self.rest.iter().map(|v| stands.at(Vec3::from_array(v.normal)).normalize_or(Vec3::Y)).collect::<Vec<_>>(),
            colours,
            vertices: &mesh.vertices,
            pulled: &mesh.pulled,
            faces: &mesh.indices,
            hair: &found.hair,
            tint: found.tints.map_or(Vec3::ONE, |t| t[1]),
            picture,
            head: joint,
            tall: found.tall,
            loose: *loose,
            tail: found.tail.map(|t| t.0),
        };
        mesh.strands = grow(&scalp, &|p| stands.back(self, p));
        hung.len()
    }
}

/// An eye on a picture: what takes a way on it to how far across the eye and up it that goes, where half of
/// the eye is 1, and where the middle is.
fn eye(vertices: &[Vertex], faces: &[u32], middle: Vec3, right: Vec3, up: Vec3, ahead: Vec3) -> Option<([f32; 4], Vec2)> {
    let place = |v: &Vertex| {
        let off = Vec3::from_array(v.pos) - middle;
        (Vec2::new(off.dot(right) / right.length_squared(), off.dot(up) / up.length_squared()), off.dot(ahead))
    };
    // the foremost triangle over the middle
    let mut found: Option<(f32, [f32; 4], Vec2)> = None;
    for face in faces.chunks_exact(3) {
        let three = [0, 1, 2].map(|k| &vertices[face[k] as usize]);
        let [(a, x), (b, y), (c, z)] = three.map(place);
        let whole = (b - a).perp_dot(c - a);
        let [s, t] = [(-a).perp_dot(c - a) / whole, (b - a).perp_dot(-a) / whole];
        let deep = x + (y - x) * s + (z - x) * t;
        if whole.abs() < 1e-6 || s < 0.0 || t < 0.0 || s + t > 1.0 || found.is_some_and(|f| f.0 >= deep) {
            continue;
        }
        let [u, v, w] = three.map(|v| Vec2::from_array(v.uv));
        let turned = (v - u).perp_dot(w - u);
        if turned.abs() < 1e-12 {
            continue;
        }
        // a way on the picture as so much of the triangle's two sides, and those as ways in the eye
        let of = |way: Vec2| ((b - a) * way.perp_dot(w - u) + (c - a) * (v - u).perp_dot(way)) / turned;
        let [x, y] = [of(Vec2::X), of(Vec2::Y)];
        found = Some((deep, [x.x, y.x, x.y, y.y], u + (v - u) * s + (w - u) * t));
    }
    found.map(|(_, by, at)| (by, at))
}

/// How much of the swing a vertex takes that is made between two others, `share` of the way from one to the other:
/// between hair that hangs in a tail and hair that does not there is no middle, and neither moves there.
pub(crate) fn mixed(a: f32, b: f32, share: f32) -> f32 {
    if (a >= 2.0) == (b >= 2.0) { a + (b - a) * share } else { a.max(b) }
}

/// How far up from the joint of the head to its top the middle of the skull is.
const SKULL: f32 = 0.45;

/// What there is to a head of hair, vertex by vertex.
struct Found {
    /// How much each swings, 0 to 1; those of a tail by how far down it they are, 2 at its root and
    /// 2 + `LINKS` at its end.
    weights: Vec<f32>,
    /// How many metres the hair stands or hangs off the skull.
    loose: f32,
    hair: Vec<bool>,
    /// From the joint of the head to its top.
    tall: f32,
    /// Places down the middle of a tail, and how thick it is.
    tail: Option<([Vec3; LINKS + 1], f32)>,
    /// The colours of the face and of the hair, as seen.
    tints: Option<[Vec3; 2]>,
}

/// Metres to each vertex from those of `from`, which are so far already, going by those that are `within`; in
/// micrometres, and the most there is where there is no way.
fn away(spot: &[Vec3], next: &[Vec<usize>], within: impl Fn(usize) -> bool, from: impl Iterator<Item = (u64, usize)>) -> Vec<u64> {
    let mut far = vec![u64::MAX; spot.len()];
    let mut queue = BinaryHeap::new();
    for (d, v) in from {
        far[v] = d;
        queue.push(Reverse((d, v)));
    }
    while let Some(Reverse((d, v))) = queue.pop() {
        for &n in &next[v] {
            let through = d + step(spot, v, n);
            if d <= far[v] && within(n) && through < far[n] {
                far[n] = through;
                queue.push(Reverse((through, n)));
            }
        }
    }
    far
}

fn step(spot: &[Vec3], a: usize, b: usize) -> u64 {
    (spot[a].distance(spot[b]) * 1e6) as u64
}

/// The model stands with +Y up and faces `forward`; `head` is the head's joint, at the foot of the
/// skull, `colours` are the vertices as seen, and `on_head` says which the head pulls most.
fn find(points: &[Vec3], colours: &[Vec3], on_head: &[bool], faces: &[u32], head: Vec3, forward: Vec3) -> Found {
    let none = || Found { weights: vec![0.0; points.len()], loose: 0.0, hair: vec![false; points.len()], tall: 0.0, tail: None, tints: None };
    let top = points.iter().zip(on_head).filter(|&(_, &on)| on).map(|(p, _)| p.y).fold(head.y, f32::max);
    // the measure of everything here: from the joint to the top of the head
    let tall = top - head.y;
    if tall <= 0.0 {
        return none();
    }
    let right = forward.cross(Vec3::Y);
    // of each point, from the joint: ahead, up, to the side, and out from the line of the neck
    let place: Vec<[f32; 4]> = points
        .iter()
        .map(|&p| {
            let d = (p - head) / tall;
            [d.dot(forward), d.y, d.dot(right).abs(), Vec3::new(d.x, 0.0, d.z).length()]
        })
        .collect();
    let of = |here: &dyn Fn(usize, [f32; 4]) -> bool| -> Vec<Vec3> {
        place.iter().enumerate().filter(|&(i, &p)| here(i, p)).map(|(i, _)| colours[i]).collect()
    };
    let crown = of(&|_, [_, up, _, out]| up > 0.9 && out < 1.5);
    let face = of(&|_, [ahead, up, side, _]| (0.15..0.45).contains(&up) && side < 0.25 && ahead > 0.25);
    let cloth = of(&|i, [_, up, _, out]| !on_head[i] && (-1.5..-0.3).contains(&up) && out < 1.5);
    // the middle colour of the darker, the middling and the lighter third, so that shading is covered
    let thirds = |mut of: Vec<Vec3>| -> Vec<Vec3> {
        of.sort_by(|a, b| a.element_sum().total_cmp(&b.element_sum()));
        let third = of.len() / 3;
        if third == 0 {
            return of;
        }
        [0, 1, 2]
            .map(|k| {
                let part = &of[k * third..(k + 1) * third];
                part[part.len() / 2]
            })
            .to_vec()
    };
    let middle = |of: &[Vec3]| {
        let each = [0, 1, 2].map(|k| {
            let mut values: Vec<f32> = of.iter().map(|c| c[k]).collect();
            values.sort_by(f32::total_cmp);
            values[values.len() / 2]
        });
        Vec3::from_array(each)
    };
    if crown.is_empty() || face.is_empty() {
        return none();
    }
    let (shades, skin, cloth) = (thirds(crown), middle(&face), thirds(cloth));
    // how far a colour is from the nearest of these, lit between so much less and so much more
    let off = |c: Vec3, from: &[Vec3], low: f32, high: f32| {
        let each = from.iter().map(|&q| c.distance(q * (c.dot(q) / q.length_squared().max(1e-6)).clamp(low, high)));
        each.fold(f32::MAX, f32::min)
    };
    let like_skin = |c: Vec3| off(c, &[skin], 0.85, 1.15);
    // a bare crown
    if like_skin(shades[shades.len() / 2]) < 0.12 {
        return Found { tints: Some([skin, skin]), ..none() };
    }
    let may: Vec<bool> = colours
        .iter()
        .zip(&place)
        .map(|(&c, &[ahead, up, _, out])| {
            let face_or_neck = (ahead > 0.15 && up < 0.55) || (up < 0.0 && ahead > -0.1) || (up < 0.1 && out < 0.35);
            let to_hair = off(c, &shades, 0.3, 1.35);
            up > -2.5 && out < 1.5 && !face_or_neck && to_hair < 0.3 && to_hair < like_skin(c) && to_hair < 0.7 * off(c, &cloth, 0.6, 1.25)
        })
        .collect();

    // weld the vertices that a seam of the picture has parted
    let mut at_place = BTreeMap::new();
    let weld: Vec<usize> = points
        .iter()
        .map(|p| {
            let next = at_place.len();
            *at_place.entry(p.to_array().map(|x| (x + 0.0).to_bits())).or_insert(next)
        })
        .collect();
    let count = at_place.len();
    let (mut spot, mut votes, mut seed) = (vec![Vec3::ZERO; count], vec![0i32; count], vec![false; count]);
    for (i, &v) in weld.iter().enumerate() {
        spot[v] = points[i];
        votes[v] += if may[i] { 1 } else { -1 };
        seed[v] |= place[i][1] > 0.9 && place[i][3] < 1.5;
    }
    let mut next = vec![Vec::new(); count];
    for face in faces.chunks_exact(3) {
        let [a, b, c] = [face[0], face[1], face[2]].map(|i| weld[i as usize]);
        next[a].extend([b, c]);
        next[b].extend([c, a]);
        next[c].extend([a, b]);
    }
    for near in &mut next {
        near.sort_unstable();
        near.dedup();
    }

    // what hangs together with the top of the head
    let mut hair: Vec<bool> = (0..count).map(|v| seed[v] && votes[v] > 0).collect();
    let mut waiting: Vec<usize> = (0..count).filter(|&v| hair[v]).collect();
    while let Some(v) = waiting.pop() {
        for &n in &next[v] {
            if !hair[n] && votes[n] > 0 {
                hair[n] = true;
                waiting.push(n);
            }
        }
    }
    // Then what is too dark or too pale to be told by its colour alone, joined to that: all of the back and top
    // of the head, and what is round it as far as it is nearer to hair than to skin. The ears and the neck
    // beside them are neither.
    let bare = |i: usize| {
        let [ahead, up, side, out] = place[i];
        (ahead.abs() < 0.22 && (0.1..0.5).contains(&up) && side > 0.3 && like_skin(colours[i]) < 0.15) || (up < 0.2 && side > 0.2 && ahead > -0.12 && out < 0.5)
    };
    let more = |i: usize| {
        let ([ahead, up, side, out], c) = (place[i], colours[i]);
        let skull = on_head[i] && ((up > 0.5 && ahead < 0.15) || (up > 0.4 && ahead < -0.15) || ahead < -0.6);
        let round = up > 0.02 && ((up > 0.5 && ahead < 0.6) || (side > 0.24 && ahead < 0.3) || ahead < -0.1);
        let beard = up < 0.3 && ahead > 0.1;
        out < 1.5 && (skull || (round && !beard && off(c, &shades, 0.05, 1.35) < 0.6 * off(c, &[skin], 0.45, 1.3)))
    };
    votes.fill(0);
    for (i, &v) in weld.iter().enumerate() {
        votes[v] += if !bare(i) && (hair[v] || more(i)) { 1 } else { -1 };
    }
    (0..count).for_each(|v| hair[v] &= votes[v] > 0);
    // (so many steps from it and no more, and into what most of its neighbours are)
    for ring in 0..15 {
        hair = (0..count)
            .map(|v| {
                let of = next[v].iter().filter(|&&n| hair[n]).count();
                hair[v] || if ring < 12 { of > 0 && votes[v] > 0 } else { of * 10 > next[v].len() * 7 }
            })
            .collect();
    }
    // and the small holes in it, where a highlight looks like something else
    let mut seen = hair.clone();
    let mut islands = Vec::new();
    for start in 0..count {
        if seen[start] {
            continue;
        }
        seen[start] = true;
        let (mut island, mut reached) = (vec![start], 0);
        while let Some(&v) = island.get(reached) {
            reached += 1;
            for &n in &next[v] {
                if !seen[n] {
                    seen[n] = true;
                    island.push(n);
                }
            }
        }
        islands.push(island);
    }
    // the largest of them is the body itself
    islands.sort_by_key(|i| Reverse(i.len()));
    let small = (count / 200).max(40);
    for island in islands.iter().skip(1).filter(|i| i.len() < small) {
        if island.iter().any(|&v| next[v].iter().any(|&n| hair[n])) {
            island.iter().for_each(|&v| hair[v] = true);
        }
    }

    // how far along the hair from where it ends: the roots
    let edge = |of: &dyn Fn(usize) -> bool, v: usize| next[v].iter().filter(|&&n| of(n)).map(|&n| step(&spot, v, n)).min().map(|d| (d, v));
    let far = away(&spot, &next, |v| hair[v], (0..count).filter(|&v| hair[v]).filter_map(|v| edge(&|n| !hair[n], v)));

    let smooth = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    // how far off the skull, in the skull's own measure
    let skull = head + Vec3::Y * SKULL * tall;
    let out: Vec<f32> = spot
        .iter()
        .map(|&p| {
            let d = (p - skull) / tall;
            Vec3::new(d.dot(right) / 0.4, d.y / 0.5, d.dot(forward) / 0.45).length() - 1.0
        })
        .collect();
    // Still at the roots and on the skull, free at the ends: by how far off it is of what this head's own hair
    // is, or only hair down the back would ever be free. (How far it swings is by how long it is: `hair`.)
    let mut outs: Vec<f32> = (0..count).filter(|&v| hair[v]).map(|v| out[v]).collect();
    outs.sort_by(f32::total_cmp);
    let freest = outs.get(outs.len() * 4 / 5).copied().unwrap_or(0.0).max(0.1);
    let mut weights: Vec<f32> = (0..count)
        .map(|v| {
            let root = smooth(far[v] as f32 / 1e6 / (0.25 * tall));
            if hair[v] { root * (0.42 + 0.58 * smooth(out[v] / freest)) } else { 0.0 }
        })
        .collect();
    // evened out, or neighbours would part
    for _ in 0..4 {
        weights = (0..count)
            .map(|v| {
                let around = next[v].iter().map(|&n| weights[n]).sum::<f32>() / next[v].len().max(1) as f32;
                if hair[v] { (weights[v] + around) * 0.5 } else { 0.0 }
            })
            .collect();
    }
    // a tail: what hangs off the back of it, by how far down
    let hangs: Vec<bool> = (0..count)
        .map(|v| {
            let d = (spot[v] - head) / tall;
            hair[v] && out[v] > 0.3 && d.dot(forward) < 0.05 && d.y < 0.9
        })
        .collect();
    let down = away(&spot, &next, |v| hangs[v], (0..count).filter(|&v| hangs[v]).filter_map(|v| edge(&|n| hair[n] && !hangs[n], v)));
    let down: Vec<f32> = down.into_iter().map(|d| if d == u64::MAX { 0.0 } else { d as f32 / 1e6 }).collect();
    let long = down.iter().copied().fold(0.0, f32::max);
    let tail = (long > 0.45 * tall).then(|| {
        let hung = || (0..count).filter(|&v| hangs[v]);
        let link = long / LINKS as f32;
        let at = std::array::from_fn(|k| {
            let (sum, n) = hung().filter(|&v| (down[v] - k as f32 * link).abs() < 0.35 * link).fold((Vec3::ZERO, 0.0), |(s, n), v| (s + spot[v], n + 1.0));
            sum / f32::max(n, 1.0)
        });
        let middle = |t: f32| {
            let k = (t as usize).min(LINKS - 1);
            Vec3::lerp(at[k], at[k + 1], t - k as f32)
        };
        let thick = hung().map(|v| spot[v].distance(middle(down[v] / link))).sum::<f32>() / hung().count().max(1) as f32;
        // it is still at its root, and so is the hair that it hangs from
        let near = away(&spot, &next, |v| hair[v] && !hangs[v], (0..count).filter(|&v| hair[v] && !hangs[v]).filter_map(|v| edge(&|n| hangs[n], v)));
        for v in 0..count {
            weights[v] = if hangs[v] { 2.0 + down[v] / link } else { weights[v] * smooth(near[v] as f32 / 1e6 / (0.3 * tall)) };
        }
        (at, thick)
    });
    let loose = (0..count).filter(|&v| hair[v] && (tail.is_none() || !hangs[v])).map(|v| out[v]).fold(0.0, f32::max) * 0.45 * tall;
    let (weights, hair): (_, Vec<bool>) = weld.iter().map(|&v| (weights[v], hair[v])).unzip();
    let haired: Vec<Vec3> = colours.iter().zip(&hair).filter(|c| *c.1).map(|c| *c.0).collect();
    let tints = (!haired.is_empty()).then(|| [skin, middle(&haired)]);
    Found { weights, loose, hair, tall, tail, tints }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_eye_is_found_on_the_foremost_of_the_face() {
        // a sheet ahead of another, its picture turned a quarter and twice as large
        let corner = |x: f32, y: f32, z: f32| Vertex { pos: [x, y, z], normal: [0.0, 0.0, 1.0], color: [1.0; 3], uv: [y * 2.0 + z, x * 2.0] };
        let sheet = |z: f32| [corner(-1.0, -1.0, z), corner(1.0, -1.0, z), corner(1.0, 1.0, z), corner(-1.0, 1.0, z)];
        let all = [sheet(0.0), sheet(1.0)].concat();
        let faces = [0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7];
        // who faces +Z has -X on the right
        let (right, up) = (Vec3::new(-0.1, 0.0, 0.0), Vec3::new(0.0, 0.05, 0.0));
        let (by, at) = eye(&all, &faces, Vec3::new(0.3, 0.2, 0.0), right, up, up.cross(right).normalize()).expect("an eye");
        assert!(at.distance(Vec2::new(1.4, 0.6)) < 1e-5, "{at}");
        // to its right corner, x less by 0.1, and up to its lid
        let of = |way: Vec2| Vec2::new(by[0] * way.x + by[1] * way.y, by[2] * way.x + by[3] * way.y);
        assert!(of(Vec2::new(0.0, -0.2)).distance(Vec2::X) < 1e-4 && of(Vec2::new(0.1, 0.0)).distance(Vec2::Y) < 1e-4);
        assert!(eye(&all, &faces, Vec3::X * 5.0, right, up, Vec3::Z).is_none());
    }

    #[test]
    fn hair_is_found_by_its_colour_and_not_the_face_or_the_clothes() {
        // a ball of a head with its joint at its foot, dark but for the face, on a red post of a body
        const ROUND: u32 = 24;
        const RINGS: u32 = 24;
        let (skin, dark, red) = (Vec3::new(0.8, 0.55, 0.4), Vec3::new(0.15, 0.1, 0.08), Vec3::new(0.6, 0.05, 0.05));
        let (mut points, mut colours, mut on_head, mut faces) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for ring in 0..=RINGS + 8 {
            for k in 0..ROUND {
                let turn = k as f32 * TAU / ROUND as f32;
                let down = (ring.min(RINGS) as f32 / RINGS as f32) * 0.9 * std::f32::consts::PI;
                let below = ring.saturating_sub(RINGS) as f32 * 0.05;
                let p = Vec3::new(down.sin() * turn.sin() * 0.1, 0.1 + down.cos() * 0.1 - below, down.sin() * turn.cos() * 0.1);
                let face = p.z > 0.03 && p.y < 0.16;
                points.push(p);
                on_head.push(ring <= RINGS);
                colours.push(if ring > RINGS { red } else if face || p.y < 0.02 { skin } else { dark });
                if ring < RINGS + 8 {
                    let at = |ring: u32, k: u32| ring * ROUND + k % ROUND;
                    faces.extend([at(ring, k), at(ring + 1, k), at(ring, k + 1)]);
                    faces.extend([at(ring, k + 1), at(ring + 1, k), at(ring + 1, k + 1)]);
                }
            }
        }
        let Found { weights, tail, .. } = find(&points, &colours, &on_head, &faces, Vec3::ZERO, Vec3::Z);
        assert!(tail.is_none(), "no more than a cap of it");
        for ((&w, &c), p) in weights.iter().zip(&colours).zip(&points) {
            assert!(c == dark || w == 0.0, "only hair moves: {p} {w}");
        }
        assert!(weights.iter().filter(|&&w| w > 0.05).count() > 100, "and it does");
        // short as it is, its freest is free: all the springs do shows in it
        assert!(weights.iter().copied().fold(0.0, f32::max) > 0.6, "{:?}", weights.iter().copied().fold(0.0, f32::max));
        // a bald one has none
        let bare: Vec<Vec3> = colours.iter().map(|&c| if c == dark { skin } else { c }).collect();
        assert!(find(&points, &bare, &on_head, &faces, Vec3::ZERO, Vec3::Z).weights.iter().all(|&w| w == 0.0));
    }
}
