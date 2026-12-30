//! Clothes over a character: a mesh cut from the character's own, which the same bones pull.


use rapier3d::glamx::{Mat4, Vec3};
use rapier3d::parry::utils::hashmap::HashMap;

use crate::world::Pulled;
use crate::{Mesh, Nearest, Vertex};

impl Mesh {
    /// `what`, something of your own lying on this skin (a strap, a belt, a badge), made to bend as
    /// it does: `at` takes its vertices to where they lie in this mesh, and each is then moved as the
    /// nearest vertex of this one is, of those pulled most by a bone `of` lets through. Draw it with
    /// this mesh's bones.
    pub fn lies_on(&self, mut what: Mesh, at: Mat4, of: &dyn Fn(usize) -> bool) -> Mesh {
        let most = |p: &Pulled| (0..4).max_by(|&a, &b| p.weights[a].total_cmp(&p.weights[b])).unwrap_or(0);
        let skin: Vec<(Vec3, Pulled)> = (self.vertices.iter().zip(&self.pulled))
            .filter(|(_, p)| p.hair <= 0.25 && of(p.bones[most(p)] as usize))
            .map(|(v, p)| (Vec3::from_array(v.pos), *p))
            .collect();
        let nearest = Nearest::new(skin.iter().map(|s| s.0), 0.02);
        let mut pulled = Vec::with_capacity(what.vertices.len());
        for vertex in &mut what.vertices {
            let on = at.transform_point3(Vec3::from_array(vertex.pos));
            vertex.pos = on.to_array();
            vertex.normal = at.transform_vector3(Vec3::from_array(vertex.normal)).normalize_or_zero().to_array();
            pulled.extend(nearest.to(on).map(|n| skin[n]).map(|n| Pulled { hair: n.1.hair.min(0.0), ..n.1 }));
        }
        // with no skin to lie on it stays as it is
        if pulled.len() == what.vertices.len() {
            what.pulled = pulled.into();
            what.cloth = self.cloth;
        }
        what
    }

    /// Where each vertex lies with the bones moved by `bones`, each by its share of those that pull
    /// it: what is fitted to a skin must fit it as it is drawn, which by its strongest bone alone it
    /// is not. What no bones pull lies where it is.
    pub fn bent(&self, bones: &[Mat4]) -> Vec<Vec3> {
        let by = |b: u16| bones.get(b as usize).copied().unwrap_or(Mat4::IDENTITY);
        (self.vertices.iter().enumerate())
            .map(|(i, v)| {
                let at = Vec3::from_array(v.pos);
                match self.pulled.get(i) {
                    Some(p) => (0..4).map(|k| by(p.bones[k]).transform_point3(at) * p.weights[k]).sum(),
                    None => at,
                }
            })
            .collect()
    }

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
        let mut normals: HashMap<[u32; 3], Vec3> = HashMap::default();
        normals.reserve(self.vertices.len());
        for v in &self.vertices {
            *normals.entry(place(v)).or_default() += Vec3::from_array(v.normal);
        }
        // looked up once, and not again for every layer
        let normals: Vec<[f32; 3]> =
            self.vertices.iter().map(|v| normals[&place(v)].normalize_or(Vec3::from_array(v.normal)).to_array()).collect();
        let mut made = Mesh::new(Vec::new(), Vec::new(), None);
        made.cloth = self.cloth;
        for layer in layers {
            let mut at = vec![None; self.vertices.len()];
            for (((v, &normal), pulled), at) in self.vertices.iter().zip(&normals).zip(&self.pulled).zip(&mut at) {
                let most = (0..4).max_by(|&a, &b| pulled.weights[a].total_cmp(&pulled.weights[b])).unwrap_or(0);
                // every vertex is asked after, but none is cut from loose hair; clothes swing where those under them do
                if let Some(worn) = layer(Vertex { normal, ..*v }, pulled.bones[most] as usize)
                    && pulled.hair <= 0.25
                {
                    *at = Some(made.vertices.len() as u32);
                    made.vertices.push(worn);
                    made.pulled.push(Pulled { hair: pulled.hair.min(0.0), ..*pulled });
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

    /// This skin with another that the same bones pull, as one mesh to be drawn at once: a body with the
    /// clothes and the badges on it that `garment` and `lies_on` made of it. All is drawn with this one's
    /// picture: put the `uv` of what is in plain colours on a spot of it that is white.
    pub fn wearing(mut self, worn: &Mesh) -> Mesh {
        let from = self.vertices.len() as u32;
        self.vertices.extend_from_slice(&worn.vertices);
        self.pulled.extend_from_slice(&worn.pulled);
        self.indices.extend(worn.indices.iter().map(|i| from + i));
        self
    }

    /// The triangles of a character whose three corners `keep` says yes to, loose hair and all, with
    /// the bones that pull them: a head on its own, or a pair of hands. `keep` is given each vertex
    /// as the mesh was made and the bone that pulls it most.
    pub fn part(&self, keep: impl Fn(&Vertex, usize) -> bool) -> Mesh {
        let mut made = Mesh::new(Vec::new(), Vec::new(), self.material);
        (made.hair, made.tail, made.cloth) = (self.hair, self.tail.clone(), self.cloth);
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
        made.strands = self.strands.as_ref().map(|s| s.of(|i| at.get(i).copied().flatten().map(|_| [1.0; 3])));
        made
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_lies_on_a_skin_is_pulled_as_what_is_under_it() {
        // the top of the block hangs on bone 2, the bottom on bone 1
        let mut body = Mesh::cuboid(Vec3::ONE, [0.5; 3]);
        let bone = |v: &Vertex| Pulled { bones: [(v.pos[1] > 0.0) as u16 + 1, 0, 0, 0], weights: [1.0, 0.0, 0.0, 0.0], hair: 0.0 };
        body.pulled = body.vertices.iter().map(bone).collect();
        let badge = || Mesh::cuboid(Vec3::splat(0.05), [1.0; 3]);
        let on = body.lies_on(badge(), Mat4::from_translation(Vec3::new(1.0, 1.0, 1.0)), &|_| true);
        assert!(on.pulled.len() == on.vertices.len() && on.pulled.iter().all(|p| p.bones[0] == 2));
        assert!(on.vertices.iter().all(|v| Vec3::from_array(v.pos).distance(Vec3::ONE) < 0.1));
        // and only as the bones that are let through pull
        let on = body.lies_on(badge(), Mat4::from_translation(Vec3::ONE), &|b| b == 1);
        assert!(on.pulled.iter().all(|p| p.bones[0] == 1));
    }

    #[test]
    fn what_is_worn_is_one_with_the_body_and_bends_with_it() {
        let mut body = Mesh::cuboid(Vec3::ONE, [0.5; 3]);
        body.pulled = body.vertices.iter().map(|v| Pulled { bones: [(v.pos[1] > 0.0) as u16, 0, 0, 0], weights: [1.0, 0.0, 0.0, 0.0], hair: 0.0 }).collect();
        let hat = body.lies_on(Mesh::cuboid(Vec3::splat(0.2), [1.0; 3]), Mat4::from_translation(Vec3::Y * 1.2), &|b| b == 1);
        let (skin, more) = (body.vertices.len(), hat.vertices.len());
        let whole = body.part(|_, _| true).wearing(&hat);
        assert_eq!((whole.vertices.len(), whole.pulled.len()), (skin + more, skin + more));
        assert!(whole.indices[whole.indices.len() - hat.indices.len()..].iter().all(|&i| i as usize >= skin));
        let moved = whole.bent(&[Mat4::IDENTITY, Mat4::from_translation(Vec3::X)]);
        assert!(moved[skin..].iter().zip(&hat.vertices).all(|(at, v)| at.distance(Vec3::from_array(v.pos) + Vec3::X) < 1e-5));
    }

    #[test]
    fn a_bent_vertex_goes_with_every_bone_that_pulls_it() {
        let mut body = Mesh::cuboid(Vec3::ONE, [0.5; 3]);
        let still = body.bent(&[]);
        assert!(body.vertices.iter().zip(&still).all(|(v, at)| at.to_array() == v.pos));
        body.pulled = body.vertices.iter().map(|_| Pulled { bones: [0, 1, 0, 0], weights: [0.25, 0.75, 0.0, 0.0], hair: 0.0 }).collect();
        let moved = body.bent(&[Mat4::IDENTITY, Mat4::from_translation(Vec3::X)]);
        assert!(still.iter().zip(&moved).all(|(a, b)| b.distance(*a + Vec3::X * 0.75) < 1e-5));
    }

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
