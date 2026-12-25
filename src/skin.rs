//! Characters whose skin follows a skeleton, bent on the graphics card.

use std::error::Error;
use std::path::Path;

use rapier3d::glamx::{Mat4, Vec3};

use crate::assets::{material_of, open, tinted};
use crate::world::Pulled;
use crate::{Mesh, Vertex, World};

pub struct Bone {
    pub name: String,
    /// Always an earlier bone.
    pub parent: Option<usize>,
    /// Where the joint is when the model stands as it was made.
    pub rest: Vec3,
}

/// The four bones that pull a vertex, and how hard each does.
type Pull = ([usize; 4], [f32; 4]);

pub struct Skin {
    /// The mesh in the world that `pose` bends.
    pub mesh: usize,
    pub bones: Vec<Bone>,
    rest: Vec<Vertex>,
    pulls: Vec<Pull>,
    /// All that `transform` has done, which the mesh on the card has not.
    by: Mat4,
}

impl Skin {
    /// The first skinned mesh of a model, added to the world as it stands at rest.
    pub fn load(world: &mut World, path: &Path) -> Result<Skin, Box<dyn Error>> {
        let (file, buffers) = open(path)?;
        let data = |b: gltf::Buffer| buffers.get(b.index()).map(Vec::as_slice);
        let skin = file.skins().next().ok_or("no skin")?;
        let joints: Vec<usize> = skin.joints().map(|j| j.index()).collect();
        let binds = skin.reader(data).read_inverse_bind_matrices().ok_or("no bind matrices")?;
        let binds: Vec<Mat4> = binds.map(|m| Mat4::from_cols_array_2d(&m)).collect();

        // walk the tree, so that every bone comes after its parent
        let scene = file.default_scene().or_else(|| file.scenes().next()).ok_or("no scene")?;
        let mut waiting: Vec<_> = scene.nodes().map(|n| (n, Mat4::IDENTITY, None)).collect();
        let mut bones = Vec::new();
        let mut order = vec![0; joints.len()]; // joint of the file -> bone
        let mut carry = vec![Mat4::IDENTITY; joints.len()]; // joint of the file -> bind pose to rest
        let mut body = None;
        while let Some((node, above, mut parent)) = waiting.pop() {
            let place = above * Mat4::from_cols_array_2d(&node.transform().matrix());
            if let Some(j) = joints.iter().position(|&i| i == node.index()) {
                order[j] = bones.len();
                carry[j] = place * *binds.get(j).ok_or("too few bind matrices")?;
                let name = node.name().unwrap_or("").to_string();
                bones.push(Bone { name, parent, rest: place.w_axis.truncate() });
                parent = Some(bones.len() - 1);
            }
            if node.skin().is_some() {
                body = node.mesh();
            }
            waiting.extend(node.children().map(|child| (child, place, parent)));
        }

        // ponytail: one part with one picture; loop over the parts when a model has more
        let part = body.and_then(|m| m.primitives().next()).ok_or("no skinned mesh")?;
        let reader = part.reader(data);
        let positions = reader.read_positions().ok_or("no positions")?;
        let normals = reader.read_normals().ok_or("no normals")?;
        let mut uvs = reader.read_tex_coords(0).map(|t| t.into_f32()).into_iter().flatten();
        let held = reader.read_joints(0).ok_or("no joints")?.into_u16();
        let weights = reader.read_weights(0).ok_or("no weights")?.into_f32();
        let mut colors = tinted(&part.material(), reader.read_colors(0));
        let (mut rest, mut pulls, mut as_bound) = (Vec::new(), Vec::new(), Vec::new());
        for (((p, n), j), w) in positions.zip(normals).zip(held).zip(weights) {
            let total: f32 = w.iter().sum();
            let j = j.map(|j| (j as usize).min(joints.len() - 1));
            as_bound.push((j, w.map(|w| w / total)));
            pulls.push((j.map(|j| order[j]), w.map(|w| w / total)));
            let color = colors.next().unwrap_or([1.0; 3]);
            rest.push(Vertex { pos: p, normal: n, color, uv: uvs.next().unwrap_or([0.0; 2]) });
        }
        let rest = skinned(&rest, &as_bound, &carry);
        let indices = reader.read_indices().ok_or("no indices")?.into_u32().collect();
        let material = material_of(world, path, &buffers, &part.material());
        let mut mesh = Mesh::new(rest.clone(), indices, material);
        mesh.parts = crate::body::fit(&bones, &rest, &pulls);
        mesh.pulled = pulls.iter().map(|&(b, weights)| Pulled { bones: b.map(|b| b as u16), weights }).collect();
        let mesh = world.add_mesh(mesh);
        Ok(Skin { mesh, bones, rest, pulls, by: Mat4::IDENTITY })
    }

    /// Turn, size or move the whole model at rest, bones and skin. The mesh shows it from the next `pose`.
    pub fn transform(&mut self, by: Mat4) {
        for bone in &mut self.bones {
            bone.rest = by.transform_point3(bone.rest);
        }
        self.rest = skinned(&self.rest, &self.pulls, &vec![by; self.bones.len()]);
        self.by = by * self.by;
    }

    /// Bend the mesh. `moves[i]` takes what hangs on bone `i` from where it is at rest to where it is now.
    pub fn pose(&self, world: &mut World, moves: &[Mat4]) {
        world.set_vertices(self.mesh, skinned(&self.rest, &self.pulls, moves));
    }

    /// The same for one thing drawn with this mesh, bent by the graphics card as it is drawn: many
    /// can share a mesh, each in its own pose, for the price of a few matrices each. Use this or
    /// `pose` for a mesh, not both.
    pub fn bend(&self, world: &mut World, name: &str, moves: &[Mat4]) {
        world.set_bones(name, moves.iter().map(|&m| m * self.by).collect());
    }
}

/// Every vertex carried by the weighted mix of its bones' moves.
fn skinned(rest: &[Vertex], pulls: &[Pull], moves: &[Mat4]) -> Vec<Vertex> {
    rest.iter()
        .zip(pulls)
        .map(|(v, (bones, weights))| {
            let mut mix = moves[bones[0]] * weights[0];
            for k in 1..4 {
                mix += moves[bones[k]] * weights[k];
            }
            Vertex {
                pos: mix.transform_point3(Vec3::from_array(v.pos)).to_array(),
                normal: mix.transform_vector3(Vec3::from_array(v.normal)).normalize_or_zero().to_array(),
                ..*v
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skin_follows_its_bones() {
        let vertex = |x| Vertex { pos: [x, 0.0, 0.0], normal: [0.0, 1.0, 0.0], color: [1.0; 3], uv: [0.0; 2] };
        let rest = [vertex(0.5), vertex(2.0), vertex(2.0)];
        let pulls = [([0; 4], [1.0, 0.0, 0.0, 0.0]), ([1, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]), ([0, 1, 0, 0], [0.5, 0.5, 0.0, 0.0])];
        let still = skinned(&rest, &pulls, &[Mat4::IDENTITY; 2]);
        for (a, b) in still.iter().zip(&rest) {
            assert_eq!((a.pos, a.normal), (b.pos, b.normal), "at rest the model keeps its own shape");
        }
        // the second bone turns a quarter about its joint at x = 1
        let joint = Vec3::X;
        let turn = Mat4::from_translation(joint) * Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2) * Mat4::from_translation(-joint);
        let bent = skinned(&rest, &pulls, &[Mat4::IDENTITY, turn]);
        for (got, want) in bent.iter().zip([[0.5, 0.0, 0.0], [1.0, 1.0, 0.0], [1.5, 0.5, 0.0]]) {
            assert!(Vec3::from_array(got.pos).distance(Vec3::from_array(want)) < 1e-6, "{:?} not {want:?}", got.pos);
        }
        assert!(Vec3::from_array(bent[1].normal).distance(-Vec3::X) < 1e-6, "normals turn with the skin");
    }
}
