//! Copies of a mesh in other colours, as people of one shape in clothes of their own.

use crate::{Mesh, Vertex};

impl Mesh {
    /// This mesh again with other colours, which multiply its picture: `dye` is given every vertex, as
    /// the mesh was made, and the bone that pulls it most (0 where none does). It bends with the moves of
    /// the same skin: give it to a thing in place of the mesh it is a copy of.
    pub fn dyed(&self, dye: impl Fn(&Vertex, usize) -> [f32; 3]) -> Mesh {
        let most = |i: usize| {
            self.pulled.get(i).map_or(0, |p| {
                let k = (0..4).max_by(|&a, &b| p.weights[a].total_cmp(&p.weights[b])).unwrap_or(0);
                p.bones[k] as usize
            })
        };
        let vertices = self.vertices.iter().enumerate().map(|(i, v)| Vertex { color: dye(v, most(i)), ..*v }).collect();
        let mut made = Mesh::new(vertices, self.indices.clone(), self.material);
        made.pulled.clone_from(&self.pulled);
        made.parts.clone_from(&self.parts);
        made.skeleton.clone_from(&self.skeleton);
        (made.hair, made.tail, made.cloth) = (self.hair, self.tail.clone(), self.cloth);
        let hairs = self.strands.as_ref().map(|s| {
            s.of(|i| self.vertices.get(i).map(|was| [0, 1, 2].map(|k| if was.color[k] > 0.0 { made.vertices[i].color[k] / was.color[k] } else { 1.0 })))
        });
        made.strands = hairs.map(Into::into);
        made
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Pulled;
    use bytemuck::Zeroable;
    use rapier3d::glamx::Vec3;

    #[test]
    fn a_dyed_copy_keeps_its_shape_and_its_bones() {
        let mut cloth = Mesh::cuboid(Vec3::ONE, [1.0; 3]);
        let pull = |bone| Pulled { bones: [0, bone, 0, 0], weights: [0.25, 0.75, 0.0, 0.0], ..Pulled::zeroed() };
        cloth.pulled = (0..cloth.vertices.len()).map(|i| pull(u16::from(i % 2 == 0) + 1)).collect();
        cloth.skeleton = vec![(None, Vec3::ZERO), (Some(0), Vec3::Y)];
        let red = cloth.dyed(|v, bone| if bone == 2 { [1.0, 0.0, 0.0] } else { v.color });
        assert_eq!(red.indices, cloth.indices);
        assert_eq!(red.pulled.len(), cloth.pulled.len());
        assert_eq!(red.skeleton, cloth.skeleton, "and falls as limply");
        for (i, (now, was)) in red.vertices.iter().zip(&cloth.vertices).enumerate() {
            assert_eq!((now.pos, now.normal, now.uv), (was.pos, was.normal, was.uv));
            assert_eq!(now.color, if i % 2 == 0 { [1.0, 0.0, 0.0] } else { [1.0; 3] });
        }
    }
}
