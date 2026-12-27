//! Bodies that go on four legs, off their feet: how one lies in a fall that is played, and gets up.

use super::*;

impl Doll {
    /// How an animal lies on its side, its feet the way it went over from.
    pub(super) fn beast_lies(&self, way: Vec3) -> (Quat, Vec<Quat>) {
        let ahead = flat(self.lies().rotation * Vec3::Z).normalize_or(Vec3::Z);
        let roll = if ahead.cross(Vec3::Y).dot(way) > 0.0 { 1.0 } else { -1.0 };
        let upright = Quat::from_rotation_y(ahead.x.atan2(ahead.z));
        let hips = upright * Quat::from_rotation_z(-roll * 1.5) * self.build.front.inverse();
        (hips, vec![Quat::IDENTITY; self.poses.len()])
    }

    /// An animal gets its legs under it and stands as it was made.
    pub(super) fn beast_rises(&self) -> Vec<(f32, Quat, Vec<Quat>)> {
        let ahead = flat(self.lies().rotation * Vec3::Z).normalize_or(Vec3::Z);
        let upright = Quat::from_rotation_y(ahead.x.atan2(ahead.z)) * self.build.front.inverse();
        let turned = self.turned();
        // its legs drawn up under it, each part bent as far as it goes the way it was made bent
        let folded = |i: usize| {
            let link = &self.build.links[i];
            let bend = if link.role == Role::Leg {
                let first = self.build.links[link.above].role != Role::Leg;
                if first { 0.6 } else { -0.7 }
            } else {
                0.0
            };
            link.lies * Quat::from_rotation_z(bend) * link.lies.inverse()
        };
        let folded: Vec<Quat> = (0..turned.len()).map(folded).collect();
        vec![(0.0, self.poses[0].rotation, turned), (0.45, upright, folded), (1.0, upright, vec![Quat::IDENTITY; self.poses.len()])]
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{drawn, falls, level};
    use super::*;
    use crate::body::tests::{Rigged, tube};
    use crate::{Bone, Skin};

    /// A cow 1.3 m to its back that faces +Z, stood at the origin and moved by hand.
    fn cow(world: &mut World) -> Skin {
        let mut bones: Vec<Bone> = Vec::new();
        let mut skin = Rigged::default();
        let mut add = |name: &str, parent: Option<usize>, at: [f32; 3], to: [f32; 3], r: f32| {
            bones.push(Bone { name: name.into(), parent, rest: Vec3::from(at) });
            tube(&mut skin, bones.len() - 1, Vec3::from(at), Vec3::from(to), r);
            bones.len() - 1
        };
        let hips = add("hips", None, [0.0, 1.0, -0.7], [0.0, 1.0, -0.2], 0.27);
        let chest = add("chest", Some(hips), [0.0, 1.0, -0.05], [0.0, 1.02, 0.55], 0.29);
        let neck = add("neck1", Some(chest), [0.0, 1.1, 0.7], [0.0, 1.28, 0.95], 0.12);
        add("head", Some(neck), [0.0, 1.32, 1.05], [0.0, 1.12, 1.4], 0.1);
        for (side, s) in [("l", 1.0), ("r", -1.0)] {
            let x = 0.17 * s;
            for (end, of, down) in [
                ("h", hips, [[0.86, -0.6], [0.6, -0.48], [0.36, -0.68], [0.05, -0.62]]),
                ("f", chest, [[0.84, 0.5], [0.6, 0.4], [0.34, 0.46], [0.05, 0.47]]),
            ] {
                let mut on = of;
                for (k, part) in ["a", "b", "c"].into_iter().enumerate() {
                    let at = |[y, z]: [f32; 2]| [x, y, z];
                    on = add(&format!("leg_{end}{side}_{part}"), Some(on), at(down[k]), at(down[k + 1]), [0.09, 0.06, 0.045][k]);
                }
            }
        }
        let skin = Skin::new(world, bones, Mesh::new(skin.rest, skin.faces, None), skin.pulls);
        world.add_prop("cow", skin.mesh, Vec3::ZERO, ColliderBuilder::cuboid(0.3, 0.45, 1.0).translation(Vec3::Y * 0.7).mass(450.0));
        world.pin("cow", true);
        skin.bend(world, "cow", &vec![Mat4::IDENTITY; skin.bones.len()]);
        skin
    }

    #[test]
    fn a_cow_thrown_by_a_car_goes_over_comes_to_rest_and_stands_up_again() {
        let wall = (Vec3::new(0.0, 1.5, 4.0), Vec3::new(6.0, 1.5, 0.1));
        for (way, up) in [(Vec3::X, 1.0), (Vec3::Z, 1.0), (Vec3::new(-0.7, 0.0, 0.7), 3.0)] {
            for speed in [3.0, 8.0, 16.0] {
                let mut world = level();
                let skin = cow(&mut world);
                world.add_box("wall", wall.0, wall.1, [0.5; 3], false);
                world.step(&Input::default());
                let legs = world.read_doll("cow").expect("a body").build.links.iter().filter(|l| l.role == Role::Leg).count();
                assert_eq!(legs, 12);
                world.tumble("cow", way * speed + Vec3::Y * up);
                let fell = falls(&mut world, "cow", &[wall]);
                assert!(fell.apart < 0.2 && fell.strained < 25.0, "{way} at {speed}: strained {} apart {}", fell.strained, fell.apart);
                let hips = world.part_middle("cow", "hips").unwrap().y;
                assert!(hips < 0.6, "{way} at {speed}: its hips are {hips} up");
                assert!(world.get_up("cow", None, 2.0));
                let mut was = drawn(&world, "cow");
                for step in 0..200 {
                    world.step(&Input::default());
                    let now = drawn(&world, "cow");
                    for (b, bone) in skin.bones.iter().enumerate() {
                        let [a, z] = [&was, &now].map(|d| (d.0 * d.1[b]).transform_point3(bone.rest));
                        assert!(a.distance(z) < 0.12, "{way} at {speed}, step {step}: {} leapt {}", bone.name, a.distance(z));
                    }
                    was = now;
                }
                let at = world.thing_pose("cow").unwrap();
                assert!(world.tumbling("cow").is_none() && (at.rotation * Vec3::Y).y > 0.99 && at.translation.y.abs() < 0.05, "{at:?}");
            }
        }
    }
}
