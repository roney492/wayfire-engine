//! Nobody's head goes through a wall. What stops a walker is the capsule they walk as, and a pose reaches
//! out of that: a trunk bent over after a blow, an arm flung out. So what of the body was told to
//! `set_limbs` keeps out of what stands firm as well, and one who reels from a blow gives way by as much as
//! it reaches. One who walks, or stands as they please, does not: doors are gone through elbows and all.
//!
//! And whoever is held in a pose or reels is drawn with their head and trunk out of it, whatever the pose
//! has and with nothing to ask for: one who punches at a door leans back from it, with their fist on it.

use super::apart::Joints;
use super::*;
use crate::Skin;
use crate::lay::Dot;

/// What is lower than this over their feet is stepped over, and what ends lower than the other is no wall:
/// one bends over a table and lays hands on a block.
// ponytail: a hand goes into the side of a low thing as well; it would take the way it came in by to tell
const STEPPED: f32 = 0.35;
const WALL: f32 = 1.3;
/// How far off a wall a limb is minded, and the most that one gives way in a step.
const NEAR: f32 = 0.06;
const GIVES: f32 = 0.1;
/// How far off it a head and a trunk are kept, the most a back leans for that, in radians, and what is left
/// of a lean at the next step, for it to come back of itself.
const CLEAR: f32 = 0.01;
const LEANS: f32 = 0.35;
const KEPT: f32 = 0.85;

/// Which way along the ground a wall is, and how far a walker may still go that way: less than nothing is
/// how far something of them is in it.
pub(in crate::world) type Wall = (Vec3, f32);

impl World {
    /// The walls that a walker's limbs are in, or all but, `ahead` steps from now if they go on as they
    /// went. Each is looked for from the middle of them outwards, so that a limb right through a thin one
    /// is on the wrong side of it, and not beyond it.
    pub(in crate::world) fn walls(&self, w: &Walker, ahead: f32) -> Vec<Wall> {
        let middle = self.physics.bodies[w.body].translation();
        // (an arm is in at a car's door on purpose: src/world/car/keep.rs)
        let in_car = |co: &Collider| co.parent().is_some_and(|b| self.is_car(b));
        let high = |co: &Collider| co.compute_aabb().maxs.y > middle.y - 0.9 + WALL;
        let firm = |c: ColliderHandle, co: &Collider| self.stands_firm(c, co) && high(co) && !in_car(co);
        let queries = self.physics.query_pipeline_with_filter(QueryFilter::default().predicate(&firm));
        let mut walls = Vec::new();
        // (most stand in the open: one look at all that is near them, and no more)
        let (wide, tall) = w.soft.iter().flat_map(|&(a, b, r)| [(a, r), (b, r)]).fold((0.0f32, 0.0f32), |most, (at, r)| {
            (most.0.max(at.with_y(0.0).length() + GIVES + 2.0 * (r + NEAR)), most.1.max(at.y.abs() + GIVES))
        });
        let reach = Aabb::from_half_extents(middle, Vec3::new(wide, tall, wide));
        if wide == 0.0 || queries.intersect_aabb_conservative(reach).next().is_none() {
            return walls;
        }
        // (they are told as thick as leaves give way to)
        let still = (Vec3::ZERO, Vec3::ZERO);
        let swung = w.swung.iter().chain(std::iter::repeat(&still));
        let ends = w.soft.iter().zip(swung).flat_map(|(&(a, b, r), went)| [(a, went.0, r * 0.6), (b, went.1, r * 0.6)]);
        for (at, went, r) in ends {
            let at = at + went.clamp_length_max(GIVES) * ahead;
            let out = Vec3::new(at.x, 0.0, at.z);
            let far = out.length();
            if at.y + 0.9 < STEPPED || far + r + NEAR < 0.3 {
                continue;
            }
            let way = out / far;
            let ray = Ray::new(middle + Vec3::Y * at.y, way);
            let Some((_, hit)) = queries.cast_ray_and_get_normal(&ray, far + 2.0 * (r + NEAR), true) else { continue };
            // (one who is in something altogether, as a bed, is not to be put out of it by this)
            if hit.time_of_impact <= 0.0 || hit.normal.y.abs() > 0.5 {
                continue;
            }
            let face = Vec3::new(hit.normal.x, 0.0, hit.normal.z).normalize();
            let face = if face.dot(way) > 0.0 { -face } else { face };
            let room = (out - way * hit.time_of_impact).dot(face) - r;
            if room < NEAR {
                walls.push((-face, room));
            }
        }
        walls
    }

    /// Whether this is a wall to somebody with their feet so high: a door is, also one that swings.
    fn a_wall(&self, feet: f32, c: ColliderHandle, co: &Collider) -> bool {
        let hinged = || co.is_enabled() && !co.is_sensor() && self.hinges.iter().any(|h| Some(h.body) == co.parent());
        // (an arm is in at a car's door on purpose: src/world/car/keep.rs)
        (self.stands_firm(c, co) || hinged()) && co.compute_aabb().maxs.y > feet + WALL && !co.parent().is_some_and(|b| self.is_car(b))
    }

    /// The face of a wall that a place of somebody stood at `feet` is behind, or no more than `near` before:
    /// which way it faces along the ground, and how far along that it is. It is looked for from over their
    /// feet outwards, so that one right through a thin wall is behind this side of it, and not before that.
    fn face_by(&self, queries: &QueryPipeline, feet: Vec3, p: Vec3, near: f32) -> Option<(Vec3, f32)> {
        let from = feet.with_y(p.y);
        let (way, far) = ((p - from).normalize_or_zero(), p.distance(from));
        let (normal, met) = match queries.cast_ray_and_get_normal(&Ray::new(from, way), far, true) {
            // (one who is in something altogether, as a bed, is not to be put out of it by this)
            Some((_, hit)) if hit.time_of_impact <= 0.0 => return None,
            Some((_, hit)) => (hit.normal * -hit.normal.dot(way).signum(), from + way * hit.time_of_impact),
            None => {
                let (_, on) = queries.project_point(p, near, true)?;
                if on.is_inside {
                    return None;
                }
                ((p - on.point).normalize_or_zero(), on.point)
            }
        };
        let face = normal.with_y(0.0).normalize_or_zero();
        (normal.y.abs() < 0.5 && face != Vec3::ZERO).then(|| (face, face.dot(met)))
    }

    /// The head and the trunk of one who is held in a pose, or reels, out of the walls they are stood by,
    /// drawn `at` a place as `moves` have them: they lean back, and where that is not enough all of them is
    /// drawn further off.
    // ponytail: each bone of them is kept off the face it is nearest to as if that had no edges
    pub(crate) fn keep_trunk_out(&mut self, name: &str, skin: &Skin, at: Mat4, moves: &mut [Mat4]) {
        let was = self.limits.leant.remove(name).and_then(|(frame, now, before)| if frame == self.frame { before } else { (frame + 1 == self.frame).then_some(now) });
        let held = self.walker(name).is_some_and(|w| w.held || w.reels) && !self.is_carried(name);
        if !held && was.is_none() {
            return;
        }
        let joints = Joints::of(skin);
        let feet = at.w_axis.truncate();
        let mut faces: HashMap<usize, Vec<(Vec3, f32)>> = HashMap::new();
        let mut on_it = [0.0f32; 2];
        if held {
            let firm = |c: ColliderHandle, co: &Collider| self.a_wall(feet.y, c, co);
            let queries = self.physics.query_pipeline_with_filter(QueryFilter::default().predicate(&firm));
            // (most are nowhere near one)
            let about = Aabb::from_half_extents(feet + Vec3::Y, Vec3::new(1.2, 1.2, 1.2));
            if queries.intersect_aabb_conservative(about).next().is_some() {
                let limbs: Vec<_> = skin.limbs(self, moves, at).filter(|l| joints.of[l.0] < 2 || l.0 == 0).collect();
                // (one who lies down, or bends right over, has a wall before their head and not beside them)
                let high = limbs.iter().map(|l| l.1.0.y.max(l.1.1.y)).fold(f32::MIN, f32::max) - feet.y;
                for (bone, (a, b, thick)) in limbs.into_iter().filter(|_| high > 0.9) {
                    faces.entry(bone).or_default().extend([a, b].into_iter().filter_map(|p| self.face_by(&queries, feet, p, thick + NEAR)));
                }
                faces.retain(|_, of| !of.is_empty());
                // (a hand that is at the wall stays there; one that is in it goes with the rest of them)
                for (side, on_it) in on_it.iter_mut().enumerate() {
                    let Some(bones) = skin.hand_bones(side) else { continue };
                    let p = at.transform_point3(skin.joint(moves, bones.hand));
                    let off = self.face_by(&queries, feet, p, 0.3).map_or(1.0, |(face, on)| face.dot(p) - on);
                    let smooth = |a: f32, b: f32| ((off - a) / (b - a)).clamp(0.0, 1.0);
                    *on_it = smooth(-0.05, 0.0) * smooth(0.3, 0.2);
                }
            }
        }
        let (turn, off) = was.unwrap_or((Quat::IDENTITY, Vec3::ZERO));
        let (from, mut off) = (Quat::IDENTITY.slerp(turn, KEPT), off * KEPT);
        if faces.is_empty() && from.w.abs() > 0.999_999 && off.length() < 1e-3 {
            return;
        }
        let deep = |bone: usize, p: Vec3| faces.get(&bone)?.iter().map(|&(face, on)| (on + CLEAR - face.dot(p), face)).filter(|f| f.0 > 0.0).max_by(|a, b| a.0.total_cmp(&b.0));
        let dots: Vec<&Dot> = skin.dots_of(|b| faces.contains_key(&b)).collect();
        let posed = moves.to_vec();
        let turn = skin.turn_out(&joints.turn[0], &dots, at, moves, &deep, 0.0, LEANS, from);
        for _ in 0..3 {
            let far = dots.iter().filter_map(|d| deep(d.bone, at.transform_point3(d.shown(moves)) + off)).max_by(|a, b| a.0.total_cmp(&b.0));
            let Some((far, way)) = far else { break };
            off += way * far;
        }
        let shift = Mat4::from_translation(at.inverse().transform_vector3(off));
        moves.iter_mut().for_each(|m| *m = shift * *m);
        on_it.into_iter().enumerate().filter(|h| h.1 > 0.0).for_each(|(side, share)| skin.hold_on(side, &posed, moves, share));
        self.limits.leant.insert(name.into(), (self.frame, (turn, off), was));
    }

    /// Metres that the head or the trunk of somebody is in a wall as they are drawn now. For checking: it goes by
    /// all of their skin.
    pub fn trunk_in_walls(&self, name: &str) -> Option<f32> {
        let i = self.things.iter().position(|t| t.name == name)?;
        let (thing, feet) = (&self.things[i], self.walker_motion(name)?.feet);
        let mesh = &self.meshes[thing.mesh];
        let limb = |name: &str| ["Arm", "Hand", "Leg", "Foot", "Toe"].iter().any(|part| name.contains(part));
        let skin = mesh.parts.iter().filter(|p| !limb(&p.name)).flat_map(|p| p.vertices.iter().copied());
        let firm = |c: ColliderHandle, co: &Collider| self.a_wall(feet.y, c, co);
        let queries = self.physics.query_pipeline_with_filter(QueryFilter::default().predicate(&firm));
        let deep = |p: Vec3| self.face_by(&queries, feet, p, 0.0).map(|(face, on)| on - face.dot(p));
        Some(crate::body::bent(mesh, skin, model_of(self, i), &thing.bones).into_iter().filter_map(deep).fold(0.0, f32::max))
    }

    /// The step that puts one who is held in a pose clear of the walls that something of them is in, for a
    /// game to add to where it holds them (`hold_walker`): one who reels is put clear without asking.
    pub fn clear_of_walls(&self, name: &str) -> Vec3 {
        self.walker(name).map_or(Vec3::ZERO, |w| keep_clear(&self.walls(w, 1.0), Vec3::ZERO))
    }

    /// Metres that anything of a walker is in a wall, as `set_limbs` was last told it.
    pub fn in_walls(&self, name: &str) -> f32 {
        self.walker(name).map_or(0.0, |w| self.walls(w, 0.0).iter().map(|wall| -wall.1).fold(0.0, f32::max))
    }
}

/// What is left of a step along the ground beside these walls, with what it takes to come out of them.
pub(in crate::world) fn keep_clear(walls: &[Wall], step: Vec3) -> Vec3 {
    let mut left = step;
    for &(way, room) in walls {
        // between two that are too near one another, the middle
        let across = walls.iter().filter(|(other, _)| other.dot(way) < -0.7).map(|(_, room)| *room).fold(f32::MAX, f32::min);
        let room = if room + across < 0.0 { (room - across) * 0.5 } else { room };
        left -= way * (left.dot(way) - room.max(-GIVES)).max(0.0);
    }
    left
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Somebody at the middle of a floor who bends over `ahead` metres to the north, further each step.
    fn bends(world: &mut World, ahead: f32, steps: usize) -> f32 {
        let mut worst = 0.0f32;
        world.knock("anna", Vec3::ZERO);
        for k in 0..steps {
            let feet = world.walker_motion("anna").expect("anna").feet;
            let out = Vec3::Z * ahead * (k as f32 / 20.0).min(1.0);
            world.set_limbs("anna", &[(feet + Vec3::Y, feet + Vec3::Y * 1.3 + out, 0.19), (feet + Vec3::Y * 1.3 + out, feet + Vec3::Y * 1.4 + out * 1.3, 0.13)]);
            worst = worst.max(world.in_walls("anna"));
            world.step(&Input::default());
        }
        worst
    }

    fn room(walls: &[(f32, f32)]) -> World {
        let mut world = World::new();
        world.add_box("floor", Vec3::new(0.0, -0.5, 0.0), Vec3::new(9.0, 0.5, 9.0), [1.0; 3], false);
        for (i, &(z, thick)) in walls.iter().enumerate() {
            world.add_box(&format!("wall{i}"), Vec3::new(0.0, 1.5, z), Vec3::new(4.0, 1.5, thick * 0.5), [1.0; 3], false);
        }
        world.add_walker("anna", Vec3::ZERO, 0.0);
        world
    }

    #[test]
    fn one_who_bends_over_by_a_wall_gives_way_and_does_not_go_into_it() {
        // a thin wall is no easier to go through than a thick one
        for thick in [0.04, 1.0] {
            let mut world = room(&[(0.35 + thick * 0.5, thick)]);
            let worst = bends(&mut world, 0.5, 60);
            let z = world.walker_motion("anna").expect("anna").feet.z;
            assert!(worst < 0.03 && world.in_walls("anna") < 0.005, "{worst} m into it, {thick} thick");
            assert!((-0.5..-0.3).contains(&z), "she is at {z}");
        }
    }

    /// Where somebody just struck who walks north for two seconds with both elbows out has got to.
    fn walks(world: &mut World) -> f32 {
        world.knock("anna", Vec3::ZERO);
        for _ in 0..120 {
            let feet = world.walker_motion("anna").expect("anna").feet;
            let elbow = |side: f32| (feet + Vec3::new(side * 0.2, 1.35, 0.0), feet + Vec3::new(side * 0.56, 1.1, 0.18), 0.08);
            world.set_limbs("anna", &[elbow(-1.0), elbow(1.0)]);
            world.steer("anna", Steer { go: Vec3::Z, ..Default::default() });
            world.step(&Input::default());
        }
        world.walker_motion("anna").expect("anna").feet.z
    }

    #[test]
    fn an_elbow_does_not_keep_anybody_from_walking_past_a_door_or_through_one() {
        let free = walks(&mut room(&[]));
        // a leaf that stands open across the way of one elbow; then a doorway narrower than both
        for (name, edges) in [("leaf", &[0.42][..]), ("doorway", &[-0.45, 0.45])] {
            let mut world = room(&[]);
            for (i, &edge) in edges.iter().enumerate() {
                let half = Vec3::new(0.5, 1.1, 0.03);
                world.add_box(&format!("leaf{i}"), Vec3::new(edge + half.x * f32::signum(edge), half.y, 1.0), half, [1.0; 3], false);
            }
            let z = walks(&mut world);
            assert!(z > free - 0.3, "she is at {z} past the {name}, and at {free} with none");
        }
        // and a wall is still a wall
        let mut world = room(&[(1.0, 0.1)]);
        let z = walks(&mut world);
        assert!(z < 0.95, "she went through the wall to {z}");
        // which she can stand at with her hands on it, until she is struck
        world.set_limbs("anna", &[(Vec3::new(0.0, 1.2, z), Vec3::new(0.0, 1.2, 1.1), 0.08)]);
        world.steer("anna", Steer::default());
        for _ in 0..30 {
            world.step(&Input::default());
        }
        let stands = world.walker_motion("anna").expect("anna").feet.z;
        assert!((stands - z).abs() < 0.02, "she is put back from {z} to {stands}");
        world.flinch("anna", Vec3::NEG_Z, Vec3::Y);
        for _ in 0..30 {
            world.step(&Input::default());
        }
        let struck = world.walker_motion("anna").expect("anna").feet.z;
        assert!(struck < stands - 0.1, "struck at the wall she stays at {struck}");
    }

    #[test]
    fn one_who_punches_at_a_wall_or_a_door_does_not_put_their_head_into_it() {
        use super::super::ragdoll::tests::{level, person_with_hands, stood, with};
        for (what, by) in [("wall", 0.3), ("wall", 0.4), ("wall", 0.48), ("door", 0.3), ("door", 0.4), ("door", 0.48), ("nothing", 9.0)] {
            let mut world = level();
            let skin = person_with_hands(&mut world);
            with(&mut world, &skin, "anna", Vec3::ZERO, 0.0);
            let half = Vec3::new(0.6, 1.1, 0.02);
            if what == "door" {
                let mesh = world.add_mesh(Mesh::cuboid(half, [1.0; 3]));
                let shape = ColliderBuilder::cuboid(half.x, half.y, half.z).translation(Vec3::new(half.x, half.y, 0.0));
                world.add_hinged("door", mesh, Pose::from_translation(Vec3::new(-half.x, 0.02, by + half.z)), shape, 25.0, [0.0, 1.7]);
            } else {
                world.add_box("wall", Vec3::new(0.0, half.y, by + half.z), half, [1.0; 3], false);
            }
            let bone = |name: &str| skin.bones.iter().position(|b| b.name.ends_with(name)).expect("a bone");
            let stands = stood(&skin);
            // into it with all of her back, and out again
            let pose = |t: f32| {
                let mut pose = stands.clone();
                skin.turn_by(&[bone("Spine"), bone("Spine1")], &mut pose, Quat::from_rotation_x(1.0 * (t * std::f32::consts::PI).sin()));
                skin.bend_arm(0, &mut pose, Vec3::new(0.05, 1.4, by - 0.1), Vec3::new(1.0, -1.0, 0.0));
                pose
            };
            let head = |moves: &[Mat4]| skin.joint(moves, bone("Head"));
            let (mut worst, mut posed, mut jump, mut moved, mut off) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
            let mut last: Option<Vec3> = None;
            for k in 0..=60 {
                let asked = pose(k as f32 / 60.0);
                world.hold_walker("anna", Vec3::ZERO, 0.0, &[]);
                world.step(&Input::default());
                world.place_thing("anna", Mat4::IDENTITY);
                let drawn = skin.gives(&mut world, "anna", Mat4::IDENTITY, asked.clone());
                skin.bend(&mut world, "anna", &drawn);
                worst = worst.max(world.trunk_in_walls("anna").expect("she is there"));
                moved = moved.max(head(&drawn).distance(head(&asked)));
                // (by this alone: so bent, her chest comes to where the hand is, and it is kept out of that as well)
                let mut alone = asked.clone();
                world.keep_trunk_out("anna", &skin, Mat4::IDENTITY, &mut alone);
                off = off.max(skin.joint(&alone, bone("LeftHand")).distance(skin.joint(&asked, bone("LeftHand"))));
                jump = jump.max(last.replace(head(&drawn)).map_or(0.0, |was| was.distance(head(&drawn))));
                // and as it is with nothing done to it
                let i = world.things.iter().position(|t| t.name == "anna").expect("she is there");
                let kept = std::mem::replace(&mut world.things[i].bones, asked.iter().map(|&m| m * skin.by).collect());
                posed = posed.max(world.trunk_in_walls("anna").expect("she is there"));
                world.things[i].bones = kept;
            }
            println!("{what} {by} off: {worst:.3} in it, {posed:.3} as posed; the head kept off {moved:.3}, {jump:.3} in a step, the hand {off:.3}");
            assert!(worst < 0.005, "{worst} into the {what} {by} off");
            assert!(jump < 0.06, "her head goes {jump} in a step");
            match what {
                "nothing" => assert!(moved < 1e-3 && posed == 0.0, "she leans back from nothing by {moved}"),
                _ => assert!(posed > 0.05 && off < 0.02, "this pose is {posed} in it, and the hand {off} off where it was"),
            }
        }
    }

    #[test]
    fn a_table_is_bent_over_and_a_wardrobe_is_not() {
        for (high, walls) in [(0.8, 0), (1.9, 1)] {
            let mut world = room(&[]);
            world.add_box("thing", Vec3::new(0.0, high * 0.5, 0.75), Vec3::new(1.0, high * 0.5, 0.3), [1.0; 3], false);
            world.step(&Input::default());
            world.set_limbs("anna", &[(Vec3::Y * 1.2, Vec3::new(0.0, 0.7, 0.7), 0.08)]);
            assert_eq!(world.walls(world.walker("anna").expect("anna"), 0.0).len(), walls, "{high} m high");
        }
    }

    #[test]
    fn one_between_two_walls_stands_still_in_the_middle() {
        let mut world = room(&[(0.45, 0.2), (-0.45, 0.2)]);
        world.set_limbs("anna", &[(Vec3::new(0.0, 1.2, -0.45), Vec3::new(0.0, 1.2, 0.35), 0.1)]);
        world.knock("anna", Vec3::ZERO);
        let mut last = 0.0;
        for k in 0..60 {
            let feet = world.walker_motion("anna").expect("anna").feet;
            world.set_limbs("anna", &[(feet + Vec3::new(0.0, 1.2, -0.45), feet + Vec3::new(0.0, 1.2, 0.35), 0.1)]);
            world.step(&Input::default());
            assert!(k < 30 || (feet.z - last).abs() < 0.001, "she goes to and fro: {last}, {}", feet.z);
            last = feet.z;
        }
    }
}
