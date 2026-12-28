//! Which vertices of a character are hair, found once from the model's own picture and shape. `loose`
//! swings them.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::f32::consts::TAU;

use rapier3d::glamx::Vec3;

use crate::loose::{Stands, Swing, over, round, strongest};
use crate::{Skin, World};

/// The spring of a character's hair, the same for all that is drawn with its mesh: three of them round
/// the head, behind and before it on either side, so that each part of it lags in its own way.
pub(crate) fn hair(head: usize, spots: [Vec3; 3], axes: [Vec3; 3], loose: f32, tall: f32) -> Swing {
    let loose = loose.clamp(0.03, 0.3);
    // long hair swings slower and farther than short
    let beat = (0.28 / loose).clamp(1.2, 3.5) * TAU;
    let reach = (0.55 * loose).clamp(0.055, 0.15);
    Swing {
        bone: head,
        over: over(spots),
        spots,
        axes,
        tall,
        share: [1.0, 0.55, 0.55],
        reach,
        // hardly into the face and neck, nor down into the shoulders
        within: [[1.0, 0.1], [0.4, 0.6], [0.8, 0.8]],
        stiff: beat * beat,
        damp: 0.4 * beat,
        // at a run of 5 m/s it trails by half its reach
        drag: 0.5 * reach * beat * beat / 5.0,
        lag: 1.3,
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
        self.find_hair(world, &stands, &self.seen(world))
    }

    pub(crate) fn find_hair(&self, world: &mut World, stands: &Stands, colours: &[Vec3]) -> usize {
        let on_head: Vec<bool> = self.pulls.iter().map(|pull| self.hangs_on(strongest(pull), stands.head)).collect();
        let points = stands.points(self);
        let joint = stands.at(self.bones[stands.head].rest);
        let mesh = &world.meshes[self.mesh];
        let (weights, loose) = find(&points, colours, &on_head, &mesh.indices, joint, Vec3::Z);
        let hung: Vec<(Vec3, f32)> = points.iter().copied().zip(weights.iter().copied()).filter(|p| p.1 > 0.0).collect();
        let total: f32 = hung.iter().map(|p| p.1).sum();
        if total <= 0.0 {
            return 0;
        }
        let middle = hung.iter().map(|&(p, w)| p * w).sum::<Vec3>() / total;
        let spots = round(&hung.iter().map(|p| p.0).collect::<Vec<_>>(), middle.y);
        let mesh = &mut world.meshes[self.mesh];
        mesh.hair = Some(hair(stands.head, spots.map(|p| stands.back(self, p)), stands.axes(self), loose, stands.tall(self)));
        for (pull, &w) in mesh.pulled.iter_mut().zip(&weights) {
            pull.hair = if w > 0.0 { w } else { pull.hair.min(0.0) };
        }
        hung.len()
    }
}

/// How much each vertex swings, 0 to 1, and how many metres the hair stands or hangs off the skull.
/// The model stands with +Y up and faces `forward`; `head` is the head's joint, at the foot of the
/// skull, `colours` are the vertices as seen, and `on_head` says which the head pulls most.
fn find(points: &[Vec3], colours: &[Vec3], on_head: &[bool], faces: &[u32], head: Vec3, forward: Vec3) -> (Vec<f32>, f32) {
    let none = (vec![0.0; points.len()], 0.0);
    let top = points.iter().zip(on_head).filter(|&(_, &on)| on).map(|(p, _)| p.y).fold(head.y, f32::max);
    // the measure of everything here: from the joint to the top of the head
    let tall = top - head.y;
    if tall <= 0.0 {
        return none;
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
        return none;
    }
    let (hair, skin, cloth) = (thirds(crown), middle(&face), thirds(cloth));
    // how far a colour is from the nearest of these, lit between so much less and so much more
    let off = |c: Vec3, from: &[Vec3], low: f32, high: f32| {
        let each = from.iter().map(|&q| c.distance(q * (c.dot(q) / q.length_squared().max(1e-6)).clamp(low, high)));
        each.fold(f32::MAX, f32::min)
    };
    let like_skin = |c: Vec3| off(c, &[skin], 0.85, 1.15);
    // a bare crown
    if like_skin(hair[hair.len() / 2]) < 0.12 {
        return none;
    }
    let may: Vec<bool> = colours
        .iter()
        .zip(&place)
        .map(|(&c, &[ahead, up, _, out])| {
            let face_or_neck = (ahead > 0.15 && up < 0.55) || (up < 0.0 && ahead > -0.1) || (up < 0.1 && out < 0.35);
            let to_hair = off(c, &hair, 0.3, 1.35);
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

    // metres along the hair from where it ends, in micrometres: the roots
    let step = |a: usize, b: usize| (spot[a].distance(spot[b]) * 1e6) as u64;
    let mut far = vec![u64::MAX; count];
    let mut queue = BinaryHeap::new();
    for v in (0..count).filter(|&v| hair[v]) {
        if let Some(edge) = next[v].iter().filter(|&&n| !hair[n]).map(|&n| step(v, n)).min() {
            far[v] = edge;
            queue.push(Reverse((edge, v)));
        }
    }
    while let Some(Reverse((d, v))) = queue.pop() {
        for &n in &next[v] {
            let through = d + step(v, n);
            if d <= far[v] && hair[n] && through < far[n] {
                far[n] = through;
                queue.push(Reverse((through, n)));
            }
        }
    }

    let smooth = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    // how far off the skull, in the skull's own measure
    let skull = head + Vec3::Y * 0.45 * tall;
    let out: Vec<f32> = spot
        .iter()
        .map(|&p| {
            let d = (p - skull) / tall;
            Vec3::new(d.dot(right) / 0.4, d.y / 0.5, d.dot(forward) / 0.45).length() - 1.0
        })
        .collect();
    // still at the roots and on the skull, free at the ends
    let mut weights: Vec<f32> = (0..count)
        .map(|v| {
            let root = smooth(far[v] as f32 / 1e6 / (0.25 * tall));
            if hair[v] { root * (0.25 + 0.75 * smooth(out[v] / 1.6)) } else { 0.0 }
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
    let loose = (0..count).filter(|&v| hair[v]).map(|v| out[v]).fold(0.0, f32::max) * 0.45 * tall;
    (weld.iter().map(|&v| weights[v]).collect(), loose)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let (weights, _) = find(&points, &colours, &on_head, &faces, Vec3::ZERO, Vec3::Z);
        for ((&w, &c), p) in weights.iter().zip(&colours).zip(&points) {
            assert!(c == dark || w == 0.0, "only hair moves: {p} {w}");
        }
        assert!(weights.iter().filter(|&&w| w > 0.05).count() > 100, "and it does");
        // a bald one has none
        let bare: Vec<Vec3> = colours.iter().map(|&c| if c == dark { skin } else { c }).collect();
        assert!(find(&points, &bare, &on_head, &faces, Vec3::ZERO, Vec3::Z).0.iter().all(|&w| w == 0.0));
    }
}
