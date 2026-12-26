//! The car's shape: a four-wheel drive with its doors, glass, wheels, lamps and steering wheel as
//! parts of their own, read from car.glb beside this file. gen.mjs writes car.sculta, which the glb
//! is exported from: see there to make it again.
//!
//! Lengths are in metres from the ground under the middle of the car: +Z is forward and +X is its
//! left side.

use rapier3d::glamx::{Mat3, Mat4, Vec3};

use crate::world::{Mesh, Vertex};

/// How high the middle of the car's body rests above the ground.
pub(crate) const RIDE: f32 = 0.9;
pub(crate) const WHEEL: f32 = 0.42;
/// Half the track and half the wheelbase.
pub(crate) const TRACK: f32 = 0.86;
pub(crate) const BASE: f32 = 1.35;
/// Half the width of the body.
pub(crate) const HALF: f32 = 0.9;
/// Where the driver sits: on the left, the feet on the floor.
pub(crate) const SEAT: Vec3 = Vec3::new(0.42, 0.62, -0.05);
/// The middle of the steering wheel, and its radius.
pub(crate) const HELM: Vec3 = Vec3::new(0.42, 1.28, 0.45);
pub(crate) const HELM_RADIUS: f32 = 0.19;
/// How far the steering wheel leans back.
pub(crate) const HELM_LEAN: f32 = -0.42;
/// The side and the front and back ends of each door, front left, front right, rear left, rear right.
pub(crate) const DOORS: [(f32, f32, f32); 4] = [(1.0, 0.8, -0.3), (-1.0, 0.8, -0.3), (1.0, -0.3, -1.2), (-1.0, -0.3, -1.2)];
/// The shelf at the back that things are set on.
pub(crate) const SHELF: f32 = 0.935;

/// The line a door turns about: the one at the back, the fifth, on its right.
pub(crate) fn hinge(door: usize) -> Vec3 {
    DOORS.get(door).map_or(Vec3::new(-0.755, 0.0, -2.1), |&(side, front, _)| Vec3::new(side * HALF, 0.0, front))
}

/// One mesh of the car: all of one material in one part that moves as one.
pub(crate) struct Piece {
    /// `body`, `boot`, `door_fl` to `door_rr`, `wheel_fl` to `wheel_rr` or `helm`.
    pub group: String,
    pub material: String,
    /// Linear, and how rough and how much of a metal.
    pub color: [f32; 3],
    pub rough: f32,
    pub metal: f32,
    /// From the part's pivot: the ground under the middle for the body, a door's hinge (on the
    /// ground), a wheel's or the steering wheel's middle.
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

/// The car's meshes.
pub(crate) fn pieces() -> Vec<Piece> {
    let file = gltf::Gltf::from_slice(include_bytes!("car.glb")).expect("the car's model is sound");
    let blob = file.blob.as_deref().expect("the car's model holds its own data");
    let mut pieces: Vec<Piece> = Vec::new();
    // each root is a part; the transforms of its meshes put them about its pivot
    for root in file.default_scene().expect("the model has a scene").nodes() {
        let group = root.name().unwrap_or_default();
        for node in root.children() {
            let at = Mat4::from_cols_array_2d(&node.transform().matrix());
            let turned = Mat3::from_mat4(at).inverse().transpose();
            for part in node.mesh().into_iter().flat_map(|m| m.primitives()) {
                let material = part.material();
                let name = material.name().unwrap_or_default();
                let piece = match pieces.iter().position(|p| p.group == group && p.material == name) {
                    Some(k) => &mut pieces[k],
                    None => {
                        let pbr = material.pbr_metallic_roughness();
                        let [r, g, b, _] = pbr.base_color_factor();
                        let (rough, metal) = (pbr.roughness_factor(), pbr.metallic_factor());
                        let (vertices, indices) = (Vec::new(), Vec::new());
                        pieces.push(Piece { group: group.into(), material: name.into(), color: [r, g, b], rough, metal, vertices, indices });
                        pieces.last_mut().expect("just put there")
                    }
                };
                let reader = part.reader(|_| Some(blob));
                let (Some(positions), Some(normals), Some(indices)) = (reader.read_positions(), reader.read_normals(), reader.read_indices()) else {
                    continue;
                };
                let first = piece.vertices.len() as u32;
                piece.indices.extend(indices.into_u32().map(|i| first + i));
                piece.vertices.extend(positions.zip(normals).map(|(p, n)| Vertex {
                    pos: at.transform_point3(Vec3::from_array(p)).to_array(),
                    normal: (turned * Vec3::from_array(n)).normalize_or_zero().to_array(),
                    color: piece.color,
                    uv: [0.0; 2],
                }));
            }
        }
    }
    pieces
}

/// A mesh put together from boxes, as the decks of bridges are.
#[derive(Default)]
pub(crate) struct Build {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

impl Build {
    pub(crate) fn mesh(self, material: Option<usize>) -> Mesh {
        Mesh::new(self.vertices, self.indices, material)
    }

    pub(crate) fn boxed(&mut self, at: Mat4, half: Vec3, color: [f32; 3]) {
        let first = self.vertices.len() as u32;
        let cube = Mesh::cuboid(half, color);
        self.vertices.extend(cube.vertices.into_iter().map(|mut v| {
            v.pos = at.transform_point3(Vec3::from_array(v.pos)).to_array();
            v.normal = at.transform_vector3(Vec3::from_array(v.normal)).normalize_or_zero().to_array();
            v
        }));
        self.indices.extend(cube.indices.into_iter().map(|i| first + i));
    }
}
