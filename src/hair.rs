//! Hair that swings as its head moves. Which vertices of a character are hair is found once, from the
//! model's own picture and shape, and one damped spring to a head carries them: no strands, no cloth.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::f32::consts::TAU;

use rapier3d::glamx::{Mat4, Vec3};

use crate::render::model_of;
use crate::{DT, Skin, World};

/// Farther than this in one step, and the head was put somewhere rather than moved there.
const LEAP: f32 = 0.5;
/// How much of a change in the head's pace shows in a step: a walker sets off and stops at once, and
/// hair given all of that at once would snap.
const FOLLOW: f32 = 0.12;
/// The share of the head's gaining and losing speed that the hair does not go along with.
const LAG: f32 = 0.45;

/// The spring of a character's hair, the same for all that is drawn with its mesh.
#[derive(Clone, Copy)]
pub(crate) struct Hair {
    /// The bone that carries it.
    pub head: usize,
    /// The middle of the hair, and the head's forward, up and right, in the mesh's own space.
    pub root: Vec3,
    pub axes: [Vec3; 3],
    /// Metres it may swing back from where it lies; less the other ways.
    reach: f32,
    stiff: f32,
    damp: f32,
    /// How hard the air takes it.
    drag: f32,
}

/// Where one thing's hair has swung to.
#[derive(Clone, Copy, Default)]
pub(crate) struct Sway {
    /// Where the head had the middle of the hair a step ago, and how fast it has been going.
    held: Option<Vec3>,
    going: Vec3,
    /// How far the hair has swung from where the head holds it, and how fast that changes.
    from: Vec3,
    speed: Vec3,
    /// Metres it is drawn from where it lies: ahead, up and to the right of the head.
    pub off: Vec3,
    /// The same in the thing's own space, as it is drawn.
    pub shift: Vec3,
}

impl Hair {
    /// The spring for hair that stands or hangs `loose` metres off its skull.
    pub fn new(head: usize, root: Vec3, axes: [Vec3; 3], loose: f32) -> Hair {
        let loose = loose.clamp(0.03, 0.3);
        // long hair swings slower and farther than short
        let beat = (0.8 / loose.sqrt()).clamp(1.6, 3.5) * TAU;
        let reach = (0.35 * loose).clamp(0.04, 0.07);
        // at a run of 5 m/s it trails by 0.7 of its reach
        // ponytail: one spring a head and no gravity, so hair keeps its shape lying down; a chain of
        // them if long hair must hang
        let drag = 0.7 * reach * beat * beat / 5.0;
        Hair { head, root, axes, reach, stiff: beat * beat, damp: 0.7 * beat, drag }
    }

    /// One step: the head now has the middle of the hair at `held` and faces along `axes`, and the air
    /// goes `air`, all in the world. Returns how far the hair is drawn from where it lies.
    fn swing(&self, sway: &mut Sway, held: Vec3, axes: [Vec3; 3], air: Vec3) -> Vec3 {
        let was = match sway.held {
            Some(was) if was.distance(held) < LEAP => was,
            _ => {
                *sway = Sway::default();
                held
            }
        };
        sway.held = Some(held);
        let going = sway.going.lerp((held - was) / DT, FOLLOW);
        let gaining = (going - sway.going) / DT;
        sway.going = going;
        // the spring home, what is left behind as the head gains speed, and the air going past
        sway.speed += (-sway.from * self.stiff - gaining * LAG + (air - going - sway.speed) * self.drag) * DT;
        // taken from what the speed comes to, which holds however stiff the spring
        sway.speed /= 1.0 + self.damp * DT;
        let [ahead, up, right] = axes;
        // against the neck and the shoulders it stops
        for into in [ahead, -up] {
            let closing = sway.speed.dot(into);
            if closing > 0.0 && sway.from.dot(into) > 0.0 {
                sway.speed -= into * closing * 0.2;
            }
        }
        // a blow or a hard stop stores nothing up
        sway.from = (sway.from + sway.speed * DT).clamp_length_max(2.0 * self.reach);
        // at rest, quite still
        let slight = |v: Vec3, under: f32| v.length_squared() < under * under;
        if air == Vec3::ZERO && slight(sway.from, 1e-4) && slight(sway.speed, 1e-3) && slight(going, 1e-3) {
            (sway.from, sway.speed, sway.going) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
        }
        // soft, so that it comes against a limit without a knock
        let within = |x: f32, low: f32, high: f32| {
            let most = self.reach * if x < 0.0 { low } else { high };
            most * (x / most).tanh()
        };
        // hardly into the face and neck, nor down into the shoulders
        let [a, u, r] = [ahead, up, right].map(|way| sway.from.dot(way));
        sway.off = Vec3::new(within(a, 1.0, 0.12), within(u, 0.15, 0.5), within(r, 0.5, 0.5));
        ahead * sway.off.x + up * sway.off.y + right * sway.off.z
    }
}

/// The wind as hair has it, `t` seconds in: in gusts, with a flutter across them.
fn gust(wind: Vec3, t: f32) -> Vec3 {
    let along = wind * (1.0 + 0.8 * (2.1 * t).sin() * (0.7 * t + 1.0).sin());
    let across = wind.cross(Vec3::Y) * 0.4 * (7.3 * t).sin();
    // a loose lock takes more of the air than of its own going through it
    2.0 * (along + across)
}

impl World {
    /// Swing the hair of everybody who has some.
    pub(crate) fn swing_hair(&mut self) {
        let wind = Vec3::new(self.weather.wind.x, 0.0, self.weather.wind.y);
        let time = self.frame as f32 * DT;
        for i in 0..self.things.len() {
            let Some(hair) = self.meshes[self.things[i].mesh].hair else { continue };
            let Some(&head) = self.things[i].bones.get(hair.head) else { continue };
            let model = model_of(self, i);
            let held: Mat4 = model * head;
            // hidden, by a size of nothing
            if held.determinant().abs() < 1e-9 {
                self.things[i].sway = Sway::default();
                continue;
            }
            let at = held.transform_point3(hair.root);
            let axes = hair.axes.map(|a| held.transform_vector3(a).normalize_or_zero());
            // no wind under a roof
            let out = wind != Vec3::ZERO && !self.solid_near(at, Vec3::Y, 8.0, None);
            let air = if out { gust(wind, time + i as f32 * 1.7) } else { Vec3::ZERO };
            let mut sway = self.things[i].sway;
            let off = hair.swing(&mut sway, at, axes, air);
            sway.shift = model.inverse().transform_vector3(off);
            self.things[i].sway = sway;
        }
    }
}

impl Skin {
    /// Find this character's hair and let it swing from now on, on everything that is bent with this
    /// mesh: it trails as they go, swings as the head turns or stops, and stirs in `World::weather`'s
    /// wind. Skin, clothes and eyes are not moved. Returns how many vertices are hair; with none, as
    /// for a bald head or a rig with no bone named "head", the model is as before.
    ///
    /// Hair is what has the colour of the top of the head and hangs together with it, so this is not
    /// for a model in a hat. Call it as the model is loaded: after `transform`, with the model in
    /// metres, +Y up and its toes ahead, and before clothes are cut from its mesh (`Mesh::garment`),
    /// so that none are cut from loose hair.
    pub fn grow_hair(&self, world: &mut World) -> usize {
        let names: Vec<String> = self.bones.iter().map(|b| b.name.to_lowercase()).collect();
        let Some(head) = names.iter().position(|n| n.ends_with("head")) else { return 0 };
        // the way the toes point from the ankles, to the nearest of four; +Z for a rig without toes
        let toes: Vec3 = (0..names.len())
            .filter(|&i| names[i].contains("toe"))
            .filter_map(|i| self.bones[i].parent.filter(|&p| !names[p].contains("toe")).map(|p| self.bones[i].rest - self.bones[p].rest))
            .sum();
        let forward = if toes.x.abs() > toes.z.abs() {
            Vec3::X * toes.x.signum()
        } else if toes.z < 0.0 {
            Vec3::NEG_Z
        } else {
            Vec3::Z
        };
        let on_head: Vec<bool> = self
            .pulls
            .iter()
            .map(|(by, weights)| {
                let most = (1..4).fold(0, |best, k| if weights[k] > weights[best] { k } else { best });
                std::iter::successors(Some(by[most]), |&b| self.bones[b].parent).any(|b| b == head)
            })
            .collect();
        let mesh = &world.meshes[self.mesh];
        let picture = mesh.material.and_then(|m| (world.materials[m].color)());
        // each vertex as it is seen
        let colours: Vec<Vec3> = mesh
            .vertices
            .iter()
            .map(|v| {
                let own = Vec3::from_array(v.color).powf(1.0 / 2.2);
                let Some(picture) = &picture else { return own };
                let at = |u: f32, side: u32| ((u.rem_euclid(1.0) * side as f32) as u32).min(side - 1);
                let p = picture.get_pixel(at(v.uv[0], picture.width()), at(v.uv[1], picture.height()));
                own * Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32) / 255.0
            })
            .collect();
        let points: Vec<Vec3> = self.rest.iter().map(|v| Vec3::from_array(v.pos)).collect();
        let joint = self.bones[head].rest;
        let (weights, loose) = find(&points, &colours, &on_head, &mesh.indices, joint, forward);
        let total: f32 = weights.iter().sum();
        if total <= 0.0 {
            return 0;
        }
        let middle = points.iter().zip(&weights).map(|(&p, &w)| p * w).sum::<Vec3>() / total;
        // from the model as it stands to the mesh, which the bones of a thing carry
        let back = self.by.inverse();
        let axes = [forward, Vec3::Y, forward.cross(Vec3::Y)].map(|a| back.transform_vector3(a).normalize());
        let mesh = &mut world.meshes[self.mesh];
        mesh.hair = Some(Hair::new(head, back.transform_point3(middle), axes, loose));
        for (pull, &w) in mesh.pulled.iter_mut().zip(&weights) {
            pull.hair = w;
        }
        weights.iter().filter(|&&w| w > 0.0).count()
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
    use rapier3d::glamx::Vec2;

    use super::*;
    use crate::Mesh;
    use crate::world::Pulled;

    #[test]
    fn hair_swings_as_the_head_moves_and_comes_to_rest() {
        let mut world = World::new();
        let mut mesh = Mesh::cuboid(Vec3::splat(0.1), [1.0; 3]);
        mesh.pulled = vec![Pulled { bones: [0; 4], weights: [1.0, 0.0, 0.0, 0.0], hair: 1.0 }; mesh.vertices.len()];
        // long hair behind a head that faces +Z
        mesh.hair = Some(Hair::new(0, Vec3::new(0.0, 0.0, -0.1), [Vec3::Z, Vec3::Y, Vec3::NEG_X], 0.2));
        let mesh = world.add_mesh(mesh);
        world.add_static("one", mesh, Mat4::IDENTITY, None);
        let reach = world.meshes[mesh].hair.expect("set").reach;
        let step = |world: &mut World, at: Vec3| {
            world.set_bones("one", vec![Mat4::from_translation(at)]);
            world.step(&Default::default());
            (world.value("one.hair").expect("has hair"), world.value("one.trail").expect("has hair"))
        };
        for _ in 0..30 {
            assert_eq!(step(&mut world, Vec3::ZERO), (0.0, 0.0), "still while the head is");
        }
        // two seconds at 3 m/s
        let mut at = Vec3::ZERO;
        let mut last = (0.0, 0.0);
        for _ in 0..120 {
            at.z += 3.0 * DT;
            let now = step(&mut world, at);
            assert!((now.0 - last.0).abs() < 0.015, "no jump from step to step: {last:?} to {now:?}");
            last = now;
        }
        assert!(last.1 > 0.02 && last.0 < reach, "trails behind: {last:?}");
        // and stands: it swings back past the middle only a little, and is still in three seconds
        let mut forward = 0.0f32;
        for _ in 0..180 {
            let now = step(&mut world, at);
            assert!((now.0 - last.0).abs() < 0.015, "no jump from step to step: {last:?} to {now:?}");
            forward = forward.max(-now.1);
            last = now;
        }
        assert!(forward > 0.0 && forward <= 0.12 * reach, "into the neck: {forward}");
        assert!(last.0 < 5e-4, "not at rest: {last:?}");
        // put a long way off, it goes along; then a turn of the head swings it sideways
        assert_eq!(step(&mut world, Vec3::new(500.0, 0.0, 0.0)), (0.0, 0.0));
        for i in 0..600 {
            // at 26 m/s, to and fro, and now and then somewhere else altogether
            let at = Vec3::splat(if i % 7 == 0 { 40.0 * (i % 3) as f32 } else { (i % 20) as f32 * 0.25 });
            assert!(step(&mut world, at).0 <= 1.3 * reach, "bounded whatever the head does");
        }
        let turned = |world: &mut World, by: f32| {
            world.set_bones("one", vec![Mat4::from_rotation_y(by)]);
            world.step(&Default::default());
            world.things[0].sway.off.z
        };
        for _ in 0..200 {
            turned(&mut world, 0.0);
        }
        assert!((0..10).map(|i| turned(&mut world, 0.15 * i as f32)).any(|side| side.abs() > 0.01), "swings on a turn");
        // and stirs in a wind
        for _ in 0..200 {
            turned(&mut world, 0.0);
        }
        world.weather.wind = Vec2::new(0.0, -0.5);
        let stirred = (0..60).map(|_| (turned(&mut world, 0.0), world.value("one.hair").expect("has hair")).1);
        let most = stirred.fold(0.0, f32::max);
        assert!(most > 0.002 && most < reach, "stirs: {most}");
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
