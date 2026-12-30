//! Where on their head a point of somebody is, told to the shader with their material, so that a face is lit as a
//! face: smoother where it is oily, no cloth's weave on a beard or in the shade of a nose, pores but not on lips
//! (`on_head` in `shader.wgsl`).

use rapier3d::glamx::Vec3;

use crate::loose::{Stands, strongest};
use crate::{Skin, World};

/// For what has no head: all of it is far below one.
pub(crate) const NO_HEAD: [[f32; 4]; 3] = [[0.0; 4], [0.0, 0.0, 0.0, -9.0], [0.0; 4]];

impl Skin {
    /// Say in its material where this character's head is, if it walks upright and has one.
    pub(crate) fn place_head(&self, world: &mut World) {
        let (Some(stands), Some(material)) = (Stands::of(self), world.meshes[self.mesh].material) else { return };
        let on_head = (0..self.pulls.len()).filter(|&i| self.hangs_on(strongest(&self.pulls[i]), stands.head));
        world.materials[material].head = placed(&stands, stands.at(self.bones[stands.head].rest), on_head.map(|i| Vec3::from_array(self.rest[i].pos)));
    }
}

/// What takes a place on the model to its place on the head, as rows: to its left, up from the joint, and ahead, the
/// height from there to the top being 1.
fn placed(stands: &Stands, joint: Vec3, on_head: impl Iterator<Item = Vec3>) -> Option<[[f32; 4]; 3]> {
    let tall = on_head.map(|p| stands.at(p).y).fold(joint.y, f32::max) - joint.y;
    if tall <= 0.0 {
        return None;
    }
    let ways = [Vec3::X, Vec3::Y, Vec3::Z].map(|way| stands.at(way) / tall);
    let from = joint / tall;
    Some(std::array::from_fn(|k| [ways[0][k], ways[1][k], ways[2][k], -from[k]]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bone, Mesh, Vertex};
    use rapier3d::glamx::{Mat4, Quat};

    /// Somebody of nothing but points, painted, `turn`ed and as large as `size` says.
    fn drawn(turn: Quat, size: f32, bones: &[&str]) -> (World, Skin) {
        let at = |x: f32, y: f32, z: f32| turn * Vec3::new(x, y, z) * size;
        let places = [at(0.0, 1.0, 0.0), at(0.2, 1.4, 0.0), at(0.0, 1.5, 0.0), at(0.0, 0.1, 0.0), at(0.0, 0.05, 0.15)];
        let bones = bones.iter().zip(places).enumerate().map(|(i, (name, rest))| Bone { name: (*name).into(), parent: i.checked_sub(1).map(|_| if i == 4 { 3 } else { 0 }), rest });
        // the soles, the top of the head, and its nose
        let points = [(at(0.0, 0.0, 0.0), 0), (at(0.0, 1.8, 0.0), 2), (at(0.0, 1.6, 0.12), 2)];
        let vertices = points.iter().map(|p| Vertex { pos: p.0.to_array(), normal: [0.0, 1.0, 0.0], color: [1.0; 3], uv: [0.0; 2] }).collect();
        let mut world = World::new();
        let material = world.add_material_later(crate::world::Picture::new(|| None));
        let pulls = points.iter().map(|p| ([p.1, 0, 0, 0], [1.0, 0.0, 0.0, 0.0])).collect();
        let skin = Skin::new(&mut world, bones.collect(), Mesh::new(vertices, vec![0, 1, 2], Some(material)), pulls);
        (world, skin)
    }

    #[test]
    fn a_head_is_found_whichever_way_its_model_was_drawn_and_only_on_what_has_one() {
        let person = ["Hips", "Arm", "Head", "Foot", "Toe"];
        for (turn, size) in [(Quat::IDENTITY, 1.0), (Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), 100.0), (Quat::from_rotation_y(std::f32::consts::FRAC_PI_2), 0.5)] {
            let (world, _) = drawn(turn, size, &person);
            let rows = world.materials[0].head.expect("a head");
            let on = |x: f32, y: f32, z: f32| Vec3::from_array(rows.map(|r| Vec3::new(r[0], r[1], r[2]).dot(turn * Vec3::new(x, y, z) * size) + r[3]));
            // 0.3 from the joint to the top
            for (at, told) in [((0.0, 1.5, 0.0), Vec3::ZERO), ((0.0, 1.8, 0.0), Vec3::Y), ((0.0, 1.5, 0.15), Vec3::Z * 0.5), ((0.15, 1.5, 0.0), Vec3::X * 0.5)] {
                assert!(on(at.0, at.1, at.2).distance(told) < 1e-3, "{at:?} is at {}", on(at.0, at.1, at.2));
            }
        }
        let (world, _) = drawn(Quat::IDENTITY, 1.0, &["Hips", "Arm", "Neck", "Foot", "Toe"]);
        assert!(world.materials[0].head.is_none());
        assert!(NO_HEAD[1][3] < -1.0, "and what has none is no part of one");
    }

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn cloth_has_a_weave_and_a_beard_none_and_a_thin_ear_lets_the_sun_through() {
        let (mut world, skin) = drawn(Quat::IDENTITY, 1.0, &["Hips", "Arm", "Head", "Foot", "Toe"]);
        // one grey sheet before the chest and one before the face, of somebody who is not grey
        let sheet = |middle: Vec3, bone: usize, deep: f32| {
            let corners = [(-0.1, -0.1), (0.1, -0.1), (0.1, 0.1), (-0.1, 0.1)];
            let of = move |z: f32, face: f32| corners.map(|(x, y)| Vertex { pos: (middle + Vec3::new(x, y, z)).to_array(), normal: [0.0, 0.0, face], color: [1.0; 3], uv: [x * 5.0, y * 5.0] });
            ([of(0.0, 1.0), of(-deep, -1.0)].concat(), vec![0u32, 1, 2, 0, 2, 3, 4, 6, 5, 4, 7, 6], bone)
        };
        let paint = |world: &mut World, tone: [u8; 3]| {
            let id = world.add_material_later(crate::world::Picture::new(move || Some(image::RgbaImage::from_pixel(1, 1, image::Rgba([tone[0], tone[1], tone[2], 255])))));
            world.materials[id].tints = Some([Vec3::new(0.7, 0.5, 0.4), Vec3::splat(0.2)]);
            world.materials[id].head = world.materials[0].head;
            id
        };
        let mut stand = |name: &str, tone: [u8; 3], (vertices, faces, bone): (Vec<Vertex>, Vec<u32>, usize)| {
            let material = paint(&mut world, tone);
            let pulls = vec![([bone, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]); vertices.len()];
            let bones = skin.bones.iter().map(|b| Bone { name: b.name.clone(), parent: b.parent, rest: b.rest }).collect();
            let one = Skin::new(&mut world, bones, Mesh::new(vertices, faces, Some(material)), pulls);
            (world.materials[material].tints, world.materials[material].head) = (Some([Vec3::new(0.7, 0.5, 0.4), Vec3::splat(0.2)]), world.materials[0].head);
            world.add_static(name, one.mesh, Mat4::from_translation(Vec3::Y * 20.0), None);
            one.bend(&mut world, name, &vec![Mat4::IDENTITY; one.bones.len()]);
        };
        stand("shirt", [150, 150, 150], sheet(Vec3::new(0.0, 1.0, 0.1), 0, 0.05));
        stand("beard", [150, 150, 150], sheet(Vec3::new(0.0, 1.65, 0.1), 2, 0.05));
        stand("ear", [178, 128, 102], sheet(Vec3::new(0.21, 1.6, 0.0), 2, 0.004));
        stand("thick", [178, 128, 102], sheet(Vec3::new(-0.21, 1.6, 0.0), 2, 0.1));
        let mut renderer = crate::render::Renderer::offscreen();
        let mut seen = |world: &mut World, id: u32, at: Vec3, from: f32| {
            world.camera.fixed = Some((at + Vec3::new(0.0, 20.0, from), at + Vec3::Y * 20.0));
            let frame = renderer.capture(world, 320, 180);
            let of: Vec<[f32; 3]> = (60..120usize).flat_map(|y| (130..190usize).map(move |x| y * 320 + x)).filter(|&i| frame.ids[i] == id).map(|i| [0, 1, 2].map(|c| f32::from(frame.rgba[4 * i + c]))).collect();
            assert!(of.len() > 3000, "{id} is before the camera: {}", of.len());
            let mean = [0, 1, 2].map(|c| of.iter().map(|p| p[c]).sum::<f32>() / of.len() as f32);
            (mean, (of.iter().map(|p| (p[1] - mean[1]).powi(2)).sum::<f32>() / of.len() as f32).sqrt())
        };
        let shirt = seen(&mut world, 1, Vec3::new(0.0, 1.0, 0.1), 0.35).1;
        let beard = seen(&mut world, 2, Vec3::new(0.0, 1.65, 0.1), 0.35).1;
        assert!(shirt > 2.0 && beard < shirt * 0.3, "uneven by {shirt} on the shirt and {beard} on the beard");
        // the sun is on the far side of them, toward -Z as it is all day
        world.hour = Some(9.0);
        let red = |mean: [f32; 3]| mean[0] - mean[2];
        let (ear, thick) = (seen(&mut world, 3, Vec3::new(0.21, 1.6, 0.0), 0.35).0, seen(&mut world, 4, Vec3::new(-0.21, 1.6, 0.0), 0.35).0);
        assert!(red(ear) > red(thick) + 8.0, "the sun through an ear: {ear:?}, and not through what is thick: {thick:?}");
    }
}
