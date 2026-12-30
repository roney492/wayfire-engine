//! A way into a character: skin cut open along a line, as lips part, and lined on the inside.

use std::collections::{BTreeMap, BTreeSet};

use rapier3d::glamx::{Vec2, Vec3};

use crate::refine::{Place, Pull, place};
use crate::world::Pulled;
use crate::{Mesh, Skin, Vertex, World};

/// The two edges of a cut, vertex by vertex from one end to the other. They share the first and the last.
#[derive(Clone, Debug, Default)]
pub struct Slit {
    pub upper: Vec<u32>,
    pub lower: Vec<u32>,
    /// Which way it was cut: +1 where a triangle over the cut goes round with it, -1 against it.
    way: f32,
}

/// The edge between two vertices, whichever way it is gone along.
fn key(rest: &[Vertex], a: u32, b: u32) -> (Place, Place) {
    let (a, b) = (place(&rest[a as usize]), place(&rest[b as usize]));
    if a < b { (a, b) } else { (b, a) }
}

/// A part of the way from one pull to another, its four strongest bones.
fn between(a: Pull, b: Pull, t: f32) -> Pull {
    let mut all: Vec<(usize, f32)> = Vec::with_capacity(8);
    for (pull, share) in [(a, 1.0 - t), (b, t)] {
        for (bone, w) in pull.0.into_iter().zip(pull.1) {
            match all.iter_mut().find(|p| p.0 == bone) {
                Some(p) => p.1 += w * share,
                None => all.push((bone, w * share)),
            }
        }
    }
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    all.resize(4, (all[0].0, 0.0));
    let total: f32 = all.iter().map(|p| p.1).sum();
    (std::array::from_fn(|i| all[i].0), std::array::from_fn(|i| all[i].1 / total))
}

impl Skin {
    /// Where a vertex is at rest.
    pub fn vertex(&self, i: u32) -> Vec3 {
        Vec3::from_array(self.rest[i as usize].pos)
    }

    /// One more vertex, on the skin as it has been moved and on the mesh as it was loaded.
    fn put(&mut self, mesh: &mut Mesh, new: Vertex, pull: Pull, hair: f32) -> u32 {
        let number = self.rest.len() as u32;
        let back = self.by.inverse();
        self.rest.push(new);
        self.pulls.push(pull);
        let pos = back.transform_point3(Vec3::from_array(new.pos)).to_array();
        let normal = back.transform_vector3(Vec3::from_array(new.normal)).normalize_or_zero().to_array();
        mesh.vertices.push(Vertex { pos, normal, ..new });
        mesh.pulled.push(Pulled { bones: pull.0.map(|b| b as u16), weights: pull.1, hair });
        number
    }

    /// Cut the skin open where `over` changes sign, in the triangles whose middle is `near`: `over`
    /// gives how far over the line a place is, below 0 under it. Each edge is drawn back `gap` metres
    /// along `up`, so that a bone added afterwards can take what is over the line and not what is
    /// under. Call it as the model is loaded, after `transform` and `refine` and before `add_bone`.
    /// None, and the skin left whole, where the line does not cross the triangles from end to end.
    pub fn slit(&mut self, world: &mut World, up: Vec3, gap: f32, near: impl Fn(Vec3) -> bool, over: impl Fn(Vec3) -> f32) -> Option<Slit> {
        let mesh = &mut world.meshes[self.mesh];
        let side: Vec<bool> = self.rest.iter().map(|v| over(Vec3::from_array(v.pos)) >= 0.0).collect();
        let is_near = |t: &[u32]| near(t.iter().map(|&i| Vec3::from_array(self.rest[i as usize].pos)).sum::<Vec3>() / 3.0);
        let crossed = |t: &[u32], k: usize| side[t[k] as usize] != side[t[(k + 1) % 3] as usize];
        // the edges cut, each with the one the cut goes on to
        type Edge = (Place, Place);
        let mut next: BTreeMap<Edge, BTreeSet<Edge>> = BTreeMap::new();
        for t in mesh.indices.chunks_exact(3).filter(|t| is_near(t)) {
            let cut: Vec<Edge> = (0..3).filter(|&k| crossed(t, k)).map(|k| key(&self.rest, t[k], t[(k + 1) % 3])).collect();
            if let [a, b] = cut[..] {
                next.entry(a).or_default().insert(b);
                next.entry(b).or_default().insert(a);
            }
        }
        // from an end to the other: where the line crosses a fold or a scrap of the skin as well, the longest way
        let mut chain = Vec::new();
        for &end in next.iter().filter(|(_, to)| to.len() == 1).map(|(e, _)| e) {
            let (mut way, mut at, mut from) = (Vec::new(), end, None);
            loop {
                way.push(at);
                let Some(&on) = next[&at].iter().find(|&&e| Some(e) != from) else { break };
                (from, at) = (Some(at), on);
                if way.len() > next.len() || next[&at].len() > 2 {
                    way.clear();
                    break;
                }
            }
            if way.len() > chain.len() {
                chain = way;
            }
        }
        if chain.len() < 3 || chain.len() * 3 < next.len() {
            return None;
        }
        let place_of: BTreeMap<Edge, usize> = chain.iter().enumerate().map(|(i, &e)| (e, i)).collect();
        let last = chain.len() - 1;

        let mut part_of: BTreeMap<u32, usize> = BTreeMap::new();
        for (i, part) in mesh.parts.iter().enumerate() {
            part_of.extend(part.vertices.iter().map(|&v| (v, i)));
        }
        // each point of the cut, for the triangles over it and for those under
        let mut made: BTreeMap<(u32, u32, bool), u32> = BTreeMap::new();
        let mut slit = Slit { upper: vec![0; last + 1], lower: vec![0; last + 1], way: 1.0 };
        let old = std::mem::take(&mut mesh.indices);
        let mut indices = Vec::with_capacity(old.len() + chain.len() * 12);
        for t in old.chunks_exact(3) {
            let cut: [Option<usize>; 3] = std::array::from_fn(|k| place_of.get(&key(&self.rest, t[k], t[(k + 1) % 3])).copied());
            if cut.iter().all(Option::is_none) {
                indices.extend(t);
                continue;
            }
            let mut point = |skin: &mut Skin, k: usize, above: bool| {
                let on = cut[k].expect("a cut edge");
                // the two sides are one at the ends
                let end = on == 0 || on == last;
                let (a, b) = (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]));
                if let Some(&i) = made.get(&(a, b, above || end)) {
                    return i;
                }
                // from the same end for both sides of a seam in the picture
                let (low, high) = if place(&skin.rest[a as usize]) < place(&skin.rest[b as usize]) { (a, b) } else { (b, a) };
                let [va, vb] = [low, high].map(|i| skin.rest[i as usize]);
                let [pa, pb] = [va, vb].map(|v| Vec3::from_array(v.pos));
                let (sa, sb) = (over(pa), over(pb));
                let share = (sa / (sa - sb)).clamp(0.02, 0.98);
                let mix = |x: [f32; 3], y: [f32; 3]| Vec3::from_array(x).lerp(Vec3::from_array(y), share);
                let aside = if end { Vec3::ZERO } else { up * if above { gap } else { -gap } };
                let new = Vertex {
                    pos: (pa.lerp(pb, share) + aside).to_array(),
                    normal: mix(va.normal, vb.normal).normalize_or(Vec3::from_array(va.normal)).to_array(),
                    color: mix(va.color, vb.color).to_array(),
                    uv: Vec2::from_array(va.uv).lerp(Vec2::from_array(vb.uv), share).to_array(),
                };
                let pull = between(skin.pulls[low as usize], skin.pulls[high as usize], share);
                let hair = crate::hair::mixed(mesh.pulled[low as usize].hair, mesh.pulled[high as usize].hair, share);
                let number = skin.put(mesh, new, pull, hair);
                if let Some(&part) = part_of.get(&a).or(part_of.get(&b)) {
                    mesh.parts[part].vertices.push(number);
                }
                made.insert((a, b, above || end), number);
                if above || end {
                    slit.upper[on] = number;
                }
                if !above || end {
                    slit.lower[on] = number;
                }
                number
            };
            // turned so that the first corner is alone on its side, or is over from the one cut edge
            match cut.iter().flatten().count() {
                1 => {
                    let k = (0..3).find(|&k| cut[k].is_some()).unwrap();
                    let x = point(self, k, true);
                    let [a, b, c] = [0, 1, 2].map(|i| t[(k + i) % 3]);
                    indices.extend([a, x, c, x, b, c]);
                }
                _ => {
                    let k = (0..3).find(|&k| cut[k].is_some() && cut[(k + 2) % 3].is_some()).unwrap();
                    let [a, b, c] = [0, 1, 2].map(|i| t[(k + i) % 3]);
                    let above = side[a as usize];
                    let (x, y) = (point(self, k, above), point(self, (k + 2) % 3, above));
                    indices.extend([a, x, y]);
                    let (x, y) = (point(self, k, !above), point(self, (k + 2) % 3, !above));
                    indices.extend([x, b, c, x, c, y]);
                    // a over the line, then x and y along it
                    let on = cut[(k + 2) % 3] > cut[k];
                    slit.way = if on == above { 1.0 } else { -1.0 };
                }
            }
        }
        mesh.indices = indices;
        (mesh.revision, mesh.made) = (mesh.revision + 1, mesh.made + 1);
        Some(slit)
    }

    /// Line a slit: `rows` rows of new skin going in from each of its edges. `at` says where a row
    /// (from 1) has the point that belongs to one of the edge, `over` the slit or under it, and what
    /// colour is laid over the picture's there. The pocket is closed where the last rows of both sides
    /// are at one place, and all the rows of both sides at either end. The new skin goes with the edge it hangs from until a bone takes it.
    pub fn pocket(&mut self, world: &mut World, slit: &Slit, rows: usize, at: impl Fn(usize, bool, Vec3) -> (Vec3, [f32; 3])) {
        let mesh = &mut world.meshes[self.mesh];
        for (edge, over) in [(&slit.upper, true), (&slit.lower, false)] {
            let mut before = edge.clone();
            for row in 1..=rows {
                let now: Vec<u32> = (0..edge.len())
                    .map(|i| {
                        let from = edge[i];
                        let (pos, color) = at(row, over, self.vertex(from));
                        let new = Vertex { pos: pos.to_array(), normal: [0.0; 3], color, ..self.rest[from as usize] };
                        self.put(mesh, new, self.pulls[from as usize], 0.0)
                    })
                    .collect();
                for i in 1..edge.len() {
                    let (a, b, c, d) = (before[i - 1], before[i], now[i], now[i - 1]);
                    let round = if (slit.way > 0.0) == over { [b, a, d, b, d, c] } else { [a, b, c, a, c, d] };
                    for t in round.chunks_exact(3) {
                        mesh.indices.extend(t);
                        let [p, q, r] = [t[0], t[1], t[2]].map(|i| self.vertex(i));
                        let n = (q - p).cross(r - p);
                        // the edge itself keeps the skin's, so that a lip is round
                        for &v in t.iter().filter(|v| !edge.contains(v)) {
                            let all = Vec3::from_array(self.rest[v as usize].normal) + n;
                            self.rest[v as usize].normal = all.to_array();
                        }
                    }
                }
                before = now;
            }
        }
        let back = self.by.inverse();
        for (v, own) in self.rest.iter_mut().zip(&mut mesh.vertices) {
            let n = Vec3::from_array(v.normal);
            // only the new ones are not yet of length 1
            if (n.length_squared() - 1.0).abs() > 0.01 {
                v.normal = n.normalize_or(Vec3::Y).to_array();
                own.normal = back.transform_vector3(n).normalize_or(Vec3::Y).to_array();
            }
        }
        (mesh.revision, mesh.made) = (mesh.revision + 1, mesh.made + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Bone;

    /// A wall of small triangles, 20 cm each way, facing -Z.
    fn wall(world: &mut World) -> Skin {
        let n = 11u32;
        let at = |i: u32, j: u32| [i as f32 * 0.02 - 0.1, j as f32 * 0.02 - 0.1 + 0.003, 0.0];
        let vertices: Vec<Vertex> = (0..n * n).map(|k| Vertex { pos: at(k % n, k / n), normal: [0.0, 0.0, -1.0], color: [1.0; 3], uv: [0.0; 2] }).collect();
        let mut indices = Vec::new();
        for (i, j) in (0..n - 1).flat_map(|j| (0..n - 1).map(move |i| (i, j))) {
            let a = j * n + i;
            indices.extend([a, a + n, a + 1, a + 1, a + n, a + n + 1]);
        }
        let mut mesh = Mesh::new(vertices.clone(), indices, None);
        let pulls: Vec<Pull> = vec![([0; 4], [1.0, 0.0, 0.0, 0.0]); vertices.len()];
        mesh.pulled = vec![Pulled { bones: [0; 4], weights: [1.0, 0.0, 0.0, 0.0], hair: 0.0 }; vertices.len()].into();
        let bones = vec![Bone { name: "head".into(), parent: None, rest: Vec3::ZERO }];
        let mesh = world.add_mesh(mesh);
        Skin::of(mesh, bones, vertices, pulls)
    }

    /// The edges that have a triangle on one side only.
    fn open_edges(world: &World, skin: &Skin) -> usize {
        let mut edges: BTreeMap<(Place, Place), i32> = BTreeMap::new();
        for t in world.mesh(skin.mesh).indices.chunks_exact(3) {
            let p = [t[0], t[1], t[2]].map(|i| place(&skin.rest[i as usize]));
            for k in 0..3 {
                *edges.entry((p[k], p[(k + 1) % 3])).or_default() += 1;
            }
        }
        assert!(edges.values().all(|&n| n == 1), "two triangles go one way along an edge");
        edges.keys().filter(|&&(a, b)| !edges.contains_key(&(b, a))).count()
    }

    #[test]
    fn a_slit_opens_and_its_pocket_closes_it_again() {
        let mut world = World::new();
        let mut skin = wall(&mut world);
        assert_eq!(open_edges(&world, &skin), 40);
        let slit = skin.slit(&mut world, Vec3::Y, 0.0005, |p| p.x.abs() < 0.05, |p| p.y - p.x * 0.1).expect("a slit");
        assert_eq!((slit.upper[0], slit.upper.last()), (slit.lower[0], slit.lower.last()), "the ends are shared");
        let long = slit.upper.len();
        assert_eq!(open_edges(&world, &skin), 40 + 2 * (long - 1));
        for (&a, &b) in slit.upper.iter().zip(&slit.lower).skip(1).take(long - 2) {
            let (a, b) = (skin.vertex(a), skin.vertex(b));
            assert!((a.y - b.y - 0.001).abs() < 1e-5 && (a.y - 0.0005 - a.x * 0.1).abs() < 1e-5, "{a} {b}");
        }
        // lined, with the rows of both sides together at the ends, it is whole
        let ends = [slit.upper[0], slit.upper[long - 1]].map(|i| skin.vertex(i).x);
        let inside = |row: usize, over: bool, p: Vec3| {
            let up = if row == 3 || ends.contains(&p.x) { 0.0 } else if over { 0.01 } else { -0.01 };
            (Vec3::new(p.x, p.x * 0.1 + up, row as f32 * 0.01), [0.3, 0.0, 0.0])
        };
        skin.pocket(&mut world, &slit, 3, inside);
        assert_eq!(open_edges(&world, &skin), 40);
        // and what is seen of it is seen from the slit (at the ends it lies flat)
        for t in world.mesh(skin.mesh).indices.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| skin.vertex(i));
            let (middle, n) = ((a + b + c) / 3.0, (b - a).cross(c - a));
            if middle.z > 0.0 {
                assert!(n.dot(Vec3::new(middle.x, middle.x * 0.1, 0.015) - middle) > -1e-9, "{middle} faces {n}");
            }
        }
        let mesh = world.mesh(skin.mesh);
        assert_eq!((mesh.vertices.len(), mesh.pulled.len()), (skin.rest.len(), skin.pulls.len()));
        // a bone can take what is under it alone
        let jaw = skin.add_bone(&mut world, "jaw", 0, Vec3::ZERO, |p| (p.y < p.x * 0.1) as u8 as f32);
        let share = |i: u32| skin.pulls[i as usize].0.iter().zip(skin.pulls[i as usize].1).filter(|p| *p.0 == jaw).map(|p| p.1).sum::<f32>();
        assert!(slit.upper[1..long - 1].iter().all(|&i| share(i) == 0.0) && slit.lower[1..long - 1].iter().all(|&i| share(i) == 1.0));
    }

    #[test]
    fn a_line_that_misses_leaves_the_skin_whole() {
        let mut world = World::new();
        let mut skin = wall(&mut world);
        assert!(skin.slit(&mut world, Vec3::Y, 0.0005, |p| p.x.abs() < 0.05, |p| p.y - 1.0).is_none());
        assert_eq!(open_edges(&world, &skin), 40);
    }
}
