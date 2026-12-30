//! A finer mesh where a character has to bend more closely than it was made to: lips, eyelids, a
//! knuckle.

use std::collections::{BTreeMap, BTreeSet};

use rapier3d::glamx::{Vec2, Vec3};

use crate::world::Pulled;
use crate::{Skin, Vertex, World};

pub(crate) type Pull = ([usize; 4], [f32; 4]);
/// Where a vertex is, to the bit: a seam of the picture has two at one place.
pub(crate) type Place = [u32; 3];

pub(crate) fn place(v: &Vertex) -> Place {
    v.pos.map(|x| (x + 0.0).to_bits())
}

/// Half of each pull, its four strongest bones.
fn halfway(a: Pull, b: Pull) -> Pull {
    let mut all: Vec<(usize, f32)> = Vec::with_capacity(8);
    for (bones, weights) in [a, b] {
        for (bone, w) in bones.into_iter().zip(weights) {
            match all.iter_mut().find(|p| p.0 == bone) {
                Some(p) => p.1 += w,
                None => all.push((bone, w)),
            }
        }
    }
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    all.resize(4, (all[0].0, 0.0));
    let total: f32 = all.iter().map(|p| p.1).sum();
    (std::array::from_fn(|i| all[i].0), std::array::from_fn(|i| all[i].1 / total))
}

impl Skin {
    /// Cut every triangle whose middle is `near` into four, `times` over, so that a bone added there
    /// moves the skin smoothly: a model is often made with a few triangles to a whole mouth. New
    /// points are set out a little by the normals, which rounds what was flat-sided; the picture lies
    /// as it did and nothing comes apart. Call it as the model is loaded, after `transform` and before
    /// `add_bone` and `Mesh::garment`. Gives how many vertices were added.
    pub fn refine(&mut self, world: &mut World, times: usize, near: impl Fn(Vec3) -> bool) -> usize {
        let before = self.rest.len();
        for _ in 0..times {
            self.refine_once(world, &near);
        }
        self.rest.len() - before
    }

    fn refine_once(&mut self, world: &mut World, near: &impl Fn(Vec3) -> bool) {
        let mesh = &mut world.meshes[self.mesh];
        let at = |i: u32, rest: &[Vertex]| Vec3::from_array(rest[i as usize].pos);
        let key = |a: u32, b: u32, rest: &[Vertex]| {
            let (a, b) = (place(&rest[a as usize]), place(&rest[b as usize]));
            if a < b { (a, b) } else { (b, a) }
        };
        // the edges to halve, by where they are, so that a triangle over a seam or just outside halves
        // the same ones
        let mut halved: BTreeSet<(Place, Place)> = BTreeSet::new();
        for t in mesh.indices.chunks_exact(3) {
            let middle = t.iter().map(|&i| at(i, &self.rest)).sum::<Vec3>() / 3.0;
            if near(middle) {
                for k in 0..3 {
                    halved.insert(key(t[k], t[(k + 1) % 3], &self.rest));
                }
            }
        }
        if halved.is_empty() {
            return;
        }
        let mut normals: BTreeMap<Place, Vec3> = BTreeMap::new();
        for v in &self.rest {
            *normals.entry(place(v)).or_default() += Vec3::from_array(v.normal);
        }
        let mut part_of: BTreeMap<u32, usize> = BTreeMap::new();
        for (i, part) in mesh.parts.iter().enumerate() {
            part_of.extend(part.vertices.iter().map(|&v| (v, i)));
        }
        let back = self.by.inverse();
        let mut made: BTreeMap<(u32, u32), u32> = BTreeMap::new();
        let mut indices = Vec::with_capacity(mesh.indices.len() * 2);
        let old = std::mem::take(&mut mesh.indices);
        for t in old.chunks_exact(3) {
            let mid: [Option<u32>; 3] = std::array::from_fn(|k| {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let (low, high) = key(a, b, &self.rest);
                halved.contains(&(low, high)).then_some(())?;
                let pair = (a.min(b), a.max(b));
                if let Some(&i) = made.get(&pair) {
                    return Some(i);
                }
                let [va, vb] = [a, b].map(|i| self.rest[i as usize]);
                let lerp = |x: [f32; 3], y: [f32; 3]| (Vec3::from_array(x) + Vec3::from_array(y)) * 0.5;
                // onto the planes the surface has at either end, most of the way (Phong tessellation);
                // from the same end each time, or the two sides of a seam would differ by a hair
                let [pa, pb] = [low, high].map(|p| Vec3::from_array(p.map(f32::from_bits)));
                let half = (pa + pb) * 0.5;
                let onto = |p: Place, end: Vec3| {
                    let n = normals[&p].normalize_or_zero();
                    half - n * (half - end).dot(n)
                };
                let pos = half.lerp((onto(low, pa) + onto(high, pb)) * 0.5, 0.75);
                let uv = (Vec2::from_array(va.uv) + Vec2::from_array(vb.uv)) * 0.5;
                let normal = lerp(va.normal, vb.normal).normalize_or(Vec3::from_array(va.normal));
                let new = Vertex { pos: pos.to_array(), normal: normal.to_array(), color: lerp(va.color, vb.color).to_array(), uv: uv.to_array() };
                let pull = halfway(self.pulls[a as usize], self.pulls[b as usize]);
                let hair = crate::hair::mixed(mesh.pulled[a as usize].hair, mesh.pulled[b as usize].hair, 0.5);
                let number = self.rest.len() as u32;
                self.rest.push(new);
                self.pulls.push(pull);
                // the mesh holds the model as it was loaded, the skin as it has been moved since
                let pos = back.transform_point3(pos).to_array();
                let normal = back.transform_vector3(normal).normalize_or_zero().to_array();
                mesh.vertices.push(Vertex { pos, normal, ..new });
                mesh.pulled.push(Pulled { bones: pull.0.map(|b| b as u16), weights: pull.1, hair });
                if let Some(&part) = part_of.get(&a).or(part_of.get(&b)) {
                    mesh.parts[part].vertices.push(number);
                }
                made.insert(pair, number);
                Some(number)
            });
            let [a, b, c] = [t[0], t[1], t[2]];
            match mid {
                [None, None, None] => indices.extend([a, b, c]),
                [Some(x), Some(y), Some(z)] => indices.extend([a, x, z, x, b, y, z, y, c, x, y, z]),
                // one or two sides halved: turned so that the first side is
                _ => {
                    let first = (0..3).find(|&k| mid[k].is_some() && mid[(k + 2) % 3].is_none()).unwrap_or(0);
                    let [a, b, c] = [0, 1, 2].map(|k| t[(first + k) % 3]);
                    let (x, y) = (mid[first].unwrap_or(a), mid[(first + 1) % 3]);
                    match y {
                        Some(y) => indices.extend([x, b, y, a, x, y, a, y, c]),
                        None => indices.extend([a, x, c, x, b, c]),
                    }
                }
            }
        }
        mesh.indices = indices;
        (mesh.revision, mesh.made) = (mesh.revision + 1, mesh.made + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bone, Mesh};

    #[test]
    fn a_mesh_is_finer_where_asked_and_still_closed() {
        let mut world = World::new();
        // six faces of their own: every edge of a cube is a seam
        let mut cube = Mesh::cuboid(Vec3::splat(0.1), [1.0; 3]);
        cube.pulled = vec![Pulled { bones: [0; 4], weights: [1.0, 0.0, 0.0, 0.0], hair: 0.0 }; cube.vertices.len()].into();
        let rest = cube.vertices.clone();
        let pulls: Vec<Pull> = rest.iter().map(|v| ([(v.pos[1] > 0.0) as usize, 0, 0, 0], [1.0, 0.0, 0.0, 0.0])).collect();
        let bones = (0..2).map(|i| Bone { name: format!("b{i}"), parent: None, rest: Vec3::ZERO }).collect();
        let (triangles, mesh) = (cube.indices.len() / 3, world.add_mesh(cube));
        let mut skin = Skin::of(mesh, bones, rest, pulls);
        let added = skin.refine(&mut world, 2, |p| p.x > 0.0);
        let mesh = world.mesh(skin.mesh);
        assert!(added > 20 && mesh.indices.len() / 3 > triangles + 60, "{added} added, {} triangles", mesh.indices.len() / 3);
        assert_eq!((mesh.vertices.len(), mesh.pulled.len(), skin.pulls.len()), (skin.rest.len(), skin.rest.len(), skin.rest.len()));
        // every edge has a triangle on each side of it, the other way round
        let mut edges: BTreeMap<(Place, Place), i32> = BTreeMap::new();
        for t in mesh.indices.chunks_exact(3) {
            let p = [t[0], t[1], t[2]].map(|i| place(&skin.rest[i as usize]));
            for k in 0..3 {
                *edges.entry((p[k], p[(k + 1) % 3])).or_default() += 1;
            }
        }
        assert!(edges.iter().all(|(&(a, b), &n)| n == 1 && edges.get(&(b, a)) == Some(&1)), "it came apart");
        // half way from one bone to the other the two share it
        let shared = skin.pulls.iter().filter(|(_, w)| (w[0] - 0.5).abs() < 1e-6 && (w[1] - 0.5).abs() < 1e-6).count();
        assert!(shared > 0 && skin.pulls.iter().all(|(_, w)| (w.iter().sum::<f32>() - 1.0).abs() < 1e-5));
        // and the far side is as it was
        let far = mesh.indices.chunks_exact(3).filter(|t| t.iter().all(|&i| skin.rest[i as usize].pos[0] < -0.09)).count();
        assert_eq!(far, 2);
    }
}
