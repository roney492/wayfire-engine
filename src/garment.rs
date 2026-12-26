//! Clothes over a character: a mesh cut from the character's own, which the same bones pull.

use std::collections::BTreeMap;

use rapier3d::glamx::Vec3;

use crate::world::Pulled;
use crate::{Mesh, Vertex};

impl Mesh {
    /// Something to wear over this mesh, as a coat over a body: add it as a thing of its own and bend
    /// it with the moves of the body (`Skin::bend`). Each of `layers` is given every vertex, as the
    /// mesh was made and with the one normal that all vertices at its place share, and the bone that
    /// pulls it most; it says where that vertex is in the garment, or `None` where the garment is not.
    /// Triangles are kept that have all three. To end in a clean edge rather than along the body's
    /// triangles, let the garment sink into the body there.
    pub fn garment(&self, layers: &[&dyn Fn(Vertex, usize) -> Option<Vertex>]) -> Mesh {
        // where the picture has a seam there are two vertices with a normal each, and moved out along
        // those they would come apart
        let place = |v: &Vertex| v.pos.map(|x| (x + 0.0).to_bits());
        let mut normals: BTreeMap<[u32; 3], Vec3> = BTreeMap::new();
        for v in &self.vertices {
            *normals.entry(place(v)).or_default() += Vec3::from_array(v.normal);
        }
        let mut made = Mesh::new(Vec::new(), Vec::new(), None);
        for layer in layers {
            let mut at = vec![None; self.vertices.len()];
            for ((v, pulled), at) in self.vertices.iter().zip(&self.pulled).zip(&mut at) {
                let most = (0..4).max_by(|&a, &b| pulled.weights[a].total_cmp(&pulled.weights[b])).unwrap_or(0);
                let normal = normals[&place(v)].normalize_or(Vec3::from_array(v.normal)).to_array();
                // every vertex is asked after, but none is cut from loose hair, and clothes do not swing
                if let Some(worn) = layer(Vertex { normal, ..*v }, pulled.bones[most] as usize)
                    && pulled.hair <= 0.25
                {
                    *at = Some(made.vertices.len() as u32);
                    made.vertices.push(worn);
                    made.pulled.push(Pulled { hair: 0.0, ..*pulled });
                }
            }
            for three in self.indices.chunks_exact(3) {
                if let [Some(a), Some(b), Some(c)] = [three[0], three[1], three[2]].map(|i| at[i as usize]) {
                    made.indices.extend([a, b, c]);
                }
            }
        }
        made
    }

    /// The triangles of a character whose three corners `keep` says yes to, loose hair and all, with
    /// the bones that pull them: a head on its own, or a pair of hands. `keep` is given each vertex
    /// as the mesh was made and the bone that pulls it most.
    pub fn part(&self, keep: impl Fn(&Vertex, usize) -> bool) -> Mesh {
        let mut made = Mesh::new(Vec::new(), Vec::new(), self.material);
        let at: Vec<Option<u32>> = (self.vertices.iter().zip(&self.pulled))
            .map(|(v, pulled)| {
                let most = (0..4).max_by(|&a, &b| pulled.weights[a].total_cmp(&pulled.weights[b])).unwrap_or(0);
                keep(v, pulled.bones[most] as usize).then(|| {
                    made.vertices.push(*v);
                    made.pulled.push(*pulled);
                    made.vertices.len() as u32 - 1
                })
            })
            .collect();
        for three in self.indices.chunks_exact(3) {
            if let [Some(a), Some(b), Some(c)] = [three[0], three[1], three[2]].map(|i| at[i as usize]) {
                made.indices.extend([a, b, c]);
            }
        }
        made
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_garment_goes_round_the_body_without_coming_apart() {
        let mut body = Mesh::cuboid(Vec3::ONE, [0.5; 3]);
        let bone = |v: &Vertex| Pulled { bones: [0, (v.pos[1] > 0.0) as u16 + 1, 0, 0], weights: [0.2, 0.8, 0.0, 0.0], hair: 0.0 };
        body.pulled = body.vertices.iter().map(bone).collect();
        let grown = |v: Vertex| Vertex { pos: (Vec3::from_array(v.pos) + Vec3::from_array(v.normal) * 0.1).to_array(), ..v };
        let coat = body.garment(&[&|v, _| Some(grown(v))]);
        assert_eq!((coat.vertices.len(), coat.indices.len(), coat.pulled.len()), (24, 36, 24));
        // the three faces that meet in a corner still do, a little farther out
        for v in &coat.vertices {
            let p = Vec3::from_array(v.pos).abs();
            assert!((p.x - p.y).abs() < 1e-5 && (p.y - p.z).abs() < 1e-5 && p.x > 1.05, "{p}");
        }
        // two layers, one of them only what the upper bone pulls: the top, and no side whole
        let two = body.garment(&[&|v, _| Some(grown(v)), &|v, bone| (bone == 2).then_some(v)]);
        assert_eq!((two.vertices.len(), two.indices.len()), (24 + 12, 36 + 6));
        assert!(two.indices[36..].iter().all(|&i| two.pulled[i as usize].bones[1] == 2));
        // a part is cut out with its hair and its pulls as they are: here what the upper bone holds
        body.pulled.iter_mut().for_each(|p| p.hair = 0.5);
        body.material = Some(3);
        let top = body.part(|_, bone| bone == 2);
        assert_eq!((top.vertices.len(), top.indices.len(), top.material), (12, 6, Some(3)));
        assert!(top.pulled.iter().all(|p| p.hair == 0.5 && p.bones[1] == 2) && top.vertices.iter().all(|v| v.pos[1] > 0.0));
    }
}
