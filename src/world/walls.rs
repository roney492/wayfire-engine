//! Nobody's head goes through a wall. What stops a walker is the capsule they walk as, and a pose reaches
//! out of that: a trunk bent over after a blow, an arm flung out. So what of the body was told to
//! `set_limbs` keeps out of what stands firm as well, and one who reels from a blow gives way by as much as
//! it reaches. One who walks, or stands as they please, does not: doors are gone through elbows and all.

use super::*;

/// What is lower than this over their feet is stepped over, and what ends lower than the other is no wall:
/// one bends over a table and lays hands on a block.
// ponytail: a hand goes into the side of a low thing as well; it would take the way it came in by to tell
const STEPPED: f32 = 0.35;
const WALL: f32 = 1.3;
/// How far off a wall a limb is minded, and the most that one gives way in a step.
const NEAR: f32 = 0.06;
const GIVES: f32 = 0.1;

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
