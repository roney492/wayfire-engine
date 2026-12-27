//! Somebody sent over the ground against their will: staggering a few steps, or off their feet, when
//! they are a loose body that falls, slides and comes to rest against whatever is in the way.
//! The game poses them by `World::tumbling` and stands them up again at `World::stands_near`.

use super::*;

/// Half the length of a body off its feet without the ends, its radius, and how far each of the two
/// capsules it is made of is off the middle: as wide as shoulders, so that it lies and does not roll.
const LONG: f32 = 0.68;
const THICK: f32 = 0.15;
const ASIDE: f32 = 0.12;
pub(super) const WEIGHT: f32 = 70.0;
/// Slower than this, metres and radians a second, is at rest.
const RESTS: [f32; 2] = [0.25, 0.6];
/// Nobody falls faster, or is off their feet for more seconds than this.
const FASTEST: f32 = 45.0;
const LONGEST: f32 = 12.0;
/// Ground whose normal stands up less than this is too steep to stand up on.
const LEVEL: f32 = 0.78;

/// A thing the game moves by hand, as an animal is, that has been taken off its feet: loose until the
/// game moves it again.
pub(super) struct Flung {
    pub(super) body: RigidBodyHandle,
    name: String,
    pub(super) now: Tumble,
}

/// Somebody off their feet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tumble {
    /// The middle of the body, and how it is turned: at rest +Y is towards the head, +Z the front.
    /// Of a thing, where the thing is.
    pub at: Pose,
    /// Metres a second.
    pub velocity: Vec3,
    /// Seconds since they went, since they last touched anything, and at rest.
    pub t: f32,
    pub airborne: f32,
    pub still: f32,
    /// How hard they met something this step, in metres a second lost, and the hardest so far.
    pub struck: f32,
    pub hardest: f32,
    /// In water too deep to stand in: move them there and they swim.
    pub afloat: bool,
}

/// What somebody sent over the ground comes to first, in metres from where they are.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sent {
    /// Something solid as high as a body, people aside.
    pub wall: Option<f32>,
    /// Something solid knee high, the ground aside: what one falls over.
    pub low: Option<f32>,
    /// An edge they would go over, or a slope down too steep to stand on.
    pub drop: Option<f32>,
    /// Water too deep to stand in.
    pub deep: Option<f32>,
}

impl World {
    /// Carry a walker `way` metres over the ground in `seconds`, fast at first and slowing, sliding
    /// along what they meet, whatever they are steered to do: a shove. One held in a pose stays.
    pub fn stagger(&mut self, name: &str, way: Vec3, seconds: f32) {
        if let Some(w) = self.walker_mut(name).filter(|w| !w.held) {
            w.stagger = (0.0, seconds.max(DT), Vec3::new(way.x, 0.0, way.z));
            w.reels = true;
        }
    }

    /// Metres a second a stagger carries walker `i` this step.
    pub(super) fn staggers(&mut self, i: usize) -> Vec3 {
        let (t, seconds, way) = &mut self.walkers[i].stagger;
        if *t >= *seconds {
            return Vec3::ZERO;
        }
        // up to speed in the first fifth, and slowing for the rest
        let gone = (*t + 0.5 * DT) / *seconds;
        let fast = way.normalize_or_zero() * 2.0 * way.length() / *seconds * (gone / 0.2).min((1.0 - gone) / 0.8).max(0.0);
        *t += DT;
        fast
    }

    /// Knock a walker off their feet, going `velocity`, their head first the way they go: from now on
    /// they fall and slide as a loose body does, and shove what is loose. It ends with `move_thing`,
    /// `hold_walker` or `release_walker`. A thing that is pinned (`World::pin`), as an animal the game
    /// walks about, goes the same way in its own shape, and is pinned again by `move_thing`.
    ///
    /// One with a skeleton (`Skin`) falls limb by limb: each folds over what it meets as a body does,
    /// and the engine draws it, bones and all, until it is moved, held or let go of, or gets up by
    /// `get_up`. One who lies so already is sent on from there.
    pub fn tumble(&mut self, name: &str, velocity: Vec3) {
        self.falls(name, velocity, true, None);
    }

    /// The same for one struck at a point: what was struck goes first, and the rest is pulled after it.
    pub fn tumble_struck(&mut self, name: &str, velocity: Vec3, at: Vec3) {
        self.falls(name, velocity, true, Some(at));
    }

    fn falls(&mut self, name: &str, velocity: Vec3, tips: bool, hit: Option<Vec3>) {
        self.end_vault(name);
        if self.limp(name).is_some() {
            return self.shove_limp(name, velocity, hit);
        }
        if self.tumbling(name).is_some() || self.go_limp(name, velocity, tips, hit) {
            return;
        }
        if self.walker(name).is_none() {
            return self.fling(name, velocity);
        }
        let Some(m) = self.walker_motion(name) else { return };
        // out of the water, out of whatever pose, with nothing in the hands
        self.hold_walker(name, m.feet, m.facing, &[]);
        let id = self.name_id(name) as u128;
        let Some(w) = self.walkers.iter_mut().find(|w| w.name == name) else { return };
        let body = &mut self.physics.bodies[w.body];
        let at = Pose::from_parts(m.feet + Vec3::Y * MIDDLE, Quat::from_rotation_y(m.facing));
        // drawn as they were until they are next placed: a walker's body does not turn, and this one does
        for thing in self.things.iter_mut().filter(|t| t.body == w.body) {
            thing.local = Mat4::from_quat(at.rotation.inverse()) * thing.local;
        }
        body.set_body_type(RigidBodyType::Dynamic, true);
        body.set_position(at, true);
        body.set_linvel(velocity.clamp_length_max(FASTEST), true);
        let over = Vec3::Y.cross(Vec3::new(velocity.x, 0.0, velocity.z).normalize_or(-Vec3::Z));
        body.set_angvel(over * (1.2 * velocity.length()).clamp(1.5, 5.0), true);
        body.enable_ccd(true);
        body.set_linear_damping(0.05);
        for side in [-ASIDE, ASIDE] {
            let line = Vec3::X * side;
            let shape = SharedShape::capsule(line - Vec3::Y * LONG, line + Vec3::Y * LONG, THICK);
            let half = ColliderBuilder::new(shape)
                .mass(WEIGHT / 2.0)
                .friction(1.0)
                .restitution(0.0)
                .contact_skin(0.02)
                .collision_groups(car::keep::living_groups())
                .user_data(id);
            w.limbs.push(self.physics.insert_collider(half, Some(w.body)));
        }
        w.tumble = Some(Tumble { at, velocity, ..Tumble::default() });
    }

    /// The same for a walker who was not on their feet: from where `at` has the middle of them and how
    /// it is turned, as `Tumble::at`, not going over but sliding and rolling from there.
    /// One with a skeleton goes from how it is drawn, whatever `at` says.
    pub fn tumble_from(&mut self, name: &str, at: Pose, velocity: Vec3) {
        self.falls(name, velocity, false, None);
        if self.limp(name).is_some() {
            return;
        }
        let Some(w) = self.walkers.iter_mut().find(|w| w.name == name) else { return };
        let Some(now) = &mut w.tumble else { return };
        now.at = at;
        let body = &mut self.physics.bodies[w.body];
        body.set_position(at, true);
        let along = at.rotation * Vec3::Y;
        body.set_angvel(along * Vec3::Y.cross(velocity).dot(along).clamp(-3.0, 3.0), true);
    }

    fn fling(&mut self, name: &str, velocity: Vec3) {
        let Some(handle) = self.things.iter().find(|t| t.name == name).map(|t| t.body) else { return self.unknown("tumble", name) };
        if !self.pin(name, false) {
            return;
        }
        let body = &mut self.physics.bodies[handle];
        let at = *body.position();
        body.set_linvel(velocity.clamp_length_max(FASTEST), true);
        // a heavy one goes over slower
        let over = Vec3::Y.cross(Vec3::new(velocity.x, 0.0, velocity.z).normalize_or(Vec3::Z));
        let quick = (WEIGHT / body.mass().max(1.0)).sqrt().clamp(0.45, 1.6);
        // and a long one rolls rather than going end over end
        let half = body.colliders().first().map_or(Vec3::ONE, |&c| self.physics.colliders[c].shape().compute_local_aabb().half_extents());
        let hard = half.length_squared() - half * half;
        let spin = at.rotation.inverse() * over * (0.9 * velocity.length()).clamp(1.5, 6.0) * quick;
        let body = &mut self.physics.bodies[handle];
        body.set_angvel(at.rotation * (spin * hard.min_element() / hard), true);
        body.enable_ccd(true);
        for &c in self.physics.bodies[handle].colliders() {
            self.physics.colliders[c].set_collision_groups(car::keep::living_groups());
        }
        self.flung.push(Flung { body: handle, name: name.into(), now: Tumble { at, velocity, ..Tumble::default() } });
    }

    /// How somebody off their feet is getting on; none for one who is not.
    pub fn tumbling(&self, name: &str) -> Option<Tumble> {
        if let Some(now) = self.limp(name) {
            return Some(now);
        }
        let flung = || self.flung.iter().find(|f| f.name == name).map(|f| f.now);
        self.walkers.iter().find(|w| w.name == name).map_or_else(flung, |w| w.tumble)
    }

    /// Whether this body is off its feet.
    pub(super) fn tumbles_as(&self, body: RigidBodyHandle) -> bool {
        self.physics.bodies.get(body).is_some_and(|b| b.user_data & ragdoll::LIMP != 0) || self.flung.iter().any(|f| f.body == body) || self.walkers.iter().any(|w| w.body == body && w.tumble.is_some())
    }

    /// Off the physics' hands: upright where they are, solid nowhere until held or released.
    pub(super) fn end_tumble(&mut self, name: &str) {
        self.end_doll(name);
        if let Some(k) = self.flung.iter().position(|f| f.name == name) {
            let body = &mut self.physics.bodies[self.flung.remove(k).body];
            body.enable_ccd(false);
            body.set_angular_damping(0.0);
            body.set_linear_damping(0.0);
            self.pin(name, true);
            return;
        }
        let Some(w) = self.walkers.iter_mut().find(|w| w.name == name && w.tumble.is_some()) else { return };
        w.tumble = None;
        w.velocity = Vec3::ZERO;
        let body = &mut self.physics.bodies[w.body];
        body.set_linvel(Vec3::ZERO, false);
        body.set_angvel(Vec3::ZERO, false);
        body.set_body_type(RigidBodyType::KinematicPositionBased, true);
        for thing in self.things.iter_mut().filter(|t| t.body == w.body) {
            thing.local = Mat4::from_quat(*body.rotation()) * thing.local;
        }
        body.set_position(Pose::from_translation(body.translation()), true);
        body.enable_ccd(false);
        for limb in w.limbs.drain(..) {
            self.physics.remove_collider(limb);
        }
    }

    /// After the physics has stepped: how each of them is getting on.
    pub(super) fn tumbles(&mut self) {
        // (one taken out of the world is over it)
        let gone = |f: &Flung| self.things.iter().any(|t| t.name == f.name && t.body == f.body);
        let mut flung = std::mem::take(&mut self.flung);
        flung.retain(gone);
        for f in &mut flung {
            let colliders = self.physics.bodies[f.body].colliders();
            let touches = colliders.iter().any(|&c| self.physics.contact_pairs_with(c).any(|p| p.has_any_active_contact()));
            self.goes(f.body, &mut f.now, touches);
            // flesh, and no barrel: it does not roll on down the hill
            let body = &mut self.physics.bodies[f.body];
            body.set_linear_damping(if touches { 1.2 } else { 0.05 });
            if touches {
                body.set_angular_damping(7.0);
            }
        }
        self.flung = flung;
        for i in 0..self.walkers.len() {
            let Some(mut now) = self.walkers[i].tumble else { continue };
            // (told by `limbs_go`)
            if self.limp(&self.walkers[i].name).is_some() {
                continue;
            }
            let handle = self.walkers[i].body;
            let limbs = &self.walkers[i].limbs;
            let touches = limbs.iter().any(|&c| self.physics.contact_pairs_with(c).any(|p| p.has_any_active_contact()));
            self.goes(handle, &mut now, touches);
            let w = &mut self.walkers[i];
            (w.velocity, w.speed) = (now.velocity, 0.0);
            w.tumble = Some(now);
        }
    }

    /// One step of a loose body on its way.
    fn goes(&mut self, handle: RigidBodyHandle, now: &mut Tumble, touches: bool) {
        let (at, velocity, spin, p) = {
            let body = &self.physics.bodies[handle];
            (*body.position(), body.linvel(), body.angvel(), body.center_of_mass())
        };
        now.t += DT;
        now.struck = if touches { (now.velocity - velocity).length() } else { 0.0 };
        now.hardest = now.hardest.max(now.struck);
        now.airborne = if touches { 0.0 } else { now.airborne + DT };
        let rests = velocity.length() < RESTS[0] && spin.length() < RESTS[1] && touches;
        now.still = if rests || now.t > LONGEST { now.still + DT } else { 0.0 };
        (now.at, now.velocity) = (at, velocity);
        let feet = Vec3::new(p.x, self.height_at(p.x, p.z).unwrap_or(p.y), p.z);
        now.afloat = self.water_depth(feet) > swim::ENTER && self.water_level().is_some_and(|level| p.y < level + 0.1);
        let body = &mut self.physics.bodies[handle];
        // a body on the ground stops turning over, and one in the air goes on
        body.set_angular_damping(if touches { 3.0 } else { 0.4 });
        if velocity.length() > FASTEST {
            body.set_linvel(velocity.clamp_length_max(FASTEST), true);
        }
        // whatever happens, not through the ground
        if p.y < feet.y {
            now.at.translation += Vec3::Y * (feet.y + THICK - p.y);
            body.set_translation(now.at.translation, true);
            body.set_linvel(Vec3::new(velocity.x, velocity.y.max(0.0), velocity.z), true);
        }
    }

    /// Where somebody lying with their middle at `at` can stand up: as near as there is room and
    /// footing with nothing in between. Too steep a place is taken if there is no better.
    pub fn stands_near(&self, at: Vec3) -> Option<Vec3> {
        let mut steep = None;
        let rings = (0..=10).flat_map(|k| {
            let round = if k == 0 { 1 } else { 12 };
            (0..round).map(move |n| Quat::from_rotation_y(n as f32 * std::f32::consts::TAU / round as f32) * Vec3::Z * (k as f32 * 0.2))
        });
        let from = at + Vec3::Y * 0.25;
        for off in rings {
            let far = off.length();
            if far > 0.0 && self.first_hit(from, off, far + 0.2).is_some() {
                continue;
            }
            let Some((c, y)) = self.solid_below(from + off) else { continue };
            let feet = Vec3::new(at.x + off.x, y, at.z + off.z);
            if at.y - y > 1.2 || !self.room_at(feet, 0.3) {
                continue;
            }
            let ground = Some(self.physics.colliders[c].user_data as usize) == self.ground;
            if !ground || self.level_at(feet.x, feet.z) > LEVEL {
                return Some(feet);
            }
            steep = steep.or(Some(feet));
        }
        steep
    }

    /// What somebody at `feet` sent `way` comes to within `far` metres.
    pub fn sent(&self, feet: Vec3, way: Vec3, far: f32) -> Sent {
        const STEP: f32 = 0.1;
        let way = Vec3::new(way.x, 0.0, way.z).normalize_or_zero();
        let mut sent = Sent::default();
        if way == Vec3::ZERO {
            return sent;
        }
        let hit = |high: f32| self.first_hit(feet + Vec3::Y * high, way, far + 0.3).map(|h| (h.1 - 0.3).max(0.0));
        sent.wall = [0.6, 1.0, 1.4].into_iter().filter_map(hit).reduce(f32::min);
        let knees = self.first_hit(feet + Vec3::Y * 0.3, way, far + 0.3);
        sent.low = knees.filter(|&(name, _)| Some(name) != self.ground.map(|g| self.names[g].as_str())).map(|k| (k.1 - 0.3).max(0.0));
        let mut was = feet.y;
        for k in 1..=(far / STEP) as usize {
            let gone = k as f32 * STEP;
            if sent.wall.is_some_and(|wall| gone > wall) {
                break;
            }
            let p = feet + way * gone;
            let Some((c, y)) = self.solid_below(Vec3::new(p.x, was + 0.5, p.z)) else { break };
            let on = Vec3::new(p.x, y, p.z);
            if sent.deep.is_none() && self.water_depth(on) > swim::ENTER {
                sent.deep = Some(gone);
            }
            let ground = Some(self.physics.colliders[c].user_data as usize) == self.ground;
            let steep = ground && self.level_at(p.x, p.z) < LEVEL && self.normal_at(p.x, p.z).dot(way) > 0.3;
            if sent.drop.is_none() && (was - y > 0.45 || steep) {
                sent.drop = Some(gone);
            }
            was = y;
        }
        sent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(h: impl Fn(f32, f32) -> f32) -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(128, 0.5, h));
        world.add_walker("anna", Vec3::new(0.0, 0.0, 0.0), 0.0);
        for _ in 0..20 {
            world.step(&Input::default());
        }
        world
    }

    /// Knocked over at `velocity` until at rest: how that went, and where they can stand.
    fn over(world: &mut World, velocity: Vec3) -> (Tumble, Vec3) {
        world.tumble("anna", velocity);
        for _ in 0..1200 {
            world.step(&Input::default());
            let t = world.tumbling("anna").expect("off her feet");
            let p = t.at.translation;
            assert!(p.y > world.height_at(p.x, p.z).unwrap() - 0.01, "under the ground at {p}");
            if t.still > 0.3 || t.afloat {
                let spot = world.stands_near(p).expect("somewhere to stand");
                world.move_thing("anna", Pose::from_translation(spot));
                for _ in 0..30 {
                    world.step(&Input::default());
                }
                return (t, spot);
            }
        }
        panic!("she never came to rest");
    }

    #[test]
    fn a_stagger_carries_as_far_as_it_says_and_no_wall_is_gone_through() {
        let mut world = flat(|_, _| 0.0);
        world.stagger("anna", Vec3::new(0.0, 0.0, 0.9), 0.6);
        for _ in 0..60 {
            world.step(&Input::default());
        }
        let z = world.walker_motion("anna").unwrap().feet.z;
        assert!((z - 0.9).abs() < 0.05, "{z}");
        world.add_box("wall", Vec3::new(0.0, 1.0, 2.0), Vec3::new(3.0, 1.0, 0.1), [0.5; 3], false);
        world.step(&Input::default());
        assert!(world.sent(Vec3::new(0.0, 0.0, z), Vec3::Z, 2.0).wall.is_some_and(|w| (w - 0.7).abs() < 0.1));
        world.stagger("anna", Vec3::new(0.0, 0.0, 3.0), 0.5);
        for _ in 0..60 {
            world.step(&Input::default());
        }
        assert!(world.walker_motion("anna").unwrap().feet.z < 1.62);
    }

    #[test]
    fn who_is_knocked_over_lies_flat_and_stands_up_again() {
        let mut world = flat(|_, _| 0.0);
        let (t, spot) = over(&mut world, Vec3::new(0.0, 0.8, 3.0));
        assert!((t.at.rotation * Vec3::Y).y.abs() < 0.2, "{t:?}");
        assert!(spot.z > 0.3 && spot.y.abs() < 0.05, "{spot}");
        let m = world.walker_motion("anna").unwrap();
        assert!(m.grounded && world.clips.is_empty());
    }

    #[test]
    fn who_is_knocked_over_is_not_drawn_turned_about_as_they_go() {
        let mut world = flat(|_, _| 0.0);
        world.move_thing("anna", Pose::from_parts(Vec3::ZERO, Quat::from_rotation_y(2.0)));
        let drawn = |world: &World| model_of(world, world.things.iter().position(|t| t.name == "anna").unwrap());
        world.place_thing("anna", Mat4::from_rotation_y(2.0));
        world.tumble("anna", Vec3::new(0.0, 0.8, 3.0));
        assert!((drawn(&world).x_axis - Mat4::from_rotation_y(2.0).x_axis).length() < 1e-3, "{}", drawn(&world));
        // nor turned upright as they are let go of, before they are next placed
        for _ in 0..20 {
            world.step(&Default::default());
        }
        let lay = drawn(&world);
        world.release_walker("anna");
        assert!(lay.y_axis.y < 0.9 && drawn(&world).abs_diff_eq(lay, 1e-3), "{} was {lay}", drawn(&world));
    }

    #[test]
    fn a_wall_and_a_trunk_stop_a_falling_body() {
        for trunk in [false, true] {
            let mut world = flat(|_, _| 0.0);
            if trunk {
                let post = (SharedShape::cylinder(2.0, 0.2), Pose::from_translation(Vec3::new(0.0, 2.0, 1.0)));
                let mesh = world.add_mesh(crate::Mesh::new(Vec::new(), Vec::new(), None));
                world.add_static("trunk", mesh, Mat4::from_translation(Vec3::new(0.0, 2.0, 1.0)), Some(post));
            } else {
                world.add_box("wall", Vec3::new(0.0, 1.0, 1.0), Vec3::new(3.0, 1.0, 0.1), [0.5; 3], false);
            }
            let (t, spot) = over(&mut world, Vec3::new(0.0, 0.8, 6.0));
            assert!(t.at.translation.z < if trunk { 1.6 } else { 0.9 }, "trunk {trunk}: {t:?}");
            assert!(spot.z < 0.61 || trunk && spot.x.abs() > 0.4, "trunk {trunk}: {spot}");
        }
    }

    #[test]
    fn a_crate_gives_way_to_who_falls_on_it() {
        let mut world = flat(|_, _| 0.0);
        world.add_box("crate", Vec3::new(0.0, 0.25, 0.9), Vec3::splat(0.25), [0.5; 3], true);
        over(&mut world, Vec3::new(0.0, 0.8, 5.0));
        assert!(world.value("crate.z").unwrap() > 1.0);
    }

    #[test]
    fn off_a_ledge_and_down_a_slope() {
        // level to z 1, then down at 45 degrees to 12 m under
        let mut world = flat(|_, z| -(z - 1.0).clamp(0.0, 12.0));
        let sent = world.sent(Vec3::ZERO, Vec3::Z, 3.0);
        assert!(sent.drop.is_some_and(|d| d > 0.3 && d < 1.8) && sent.wall.is_none(), "{sent:?}");
        assert_eq!(world.sent(Vec3::ZERO, -Vec3::Z, 3.0), Sent::default());
        let (_, spot) = over(&mut world, Vec3::new(0.0, 1.0, 4.0));
        assert!(spot.z > 1.5, "{spot}");
    }

    #[test]
    fn into_the_water_they_swim() {
        let mut world = flat(|_, z| -(z - 0.8).clamp(0.0, 0.5) * 6.0);
        world.add_water(-0.3, 30.0);
        assert!(world.sent(Vec3::ZERO, Vec3::Z, 3.0).deep.is_some());
        world.tumble("anna", Vec3::new(0.0, 1.0, 3.5));
        let mut wet = false;
        for _ in 0..600 {
            world.step(&Input::default());
            if let Some(t) = world.tumbling("anna").filter(|t| t.afloat) {
                wet = true;
                let p = t.at.translation;
                world.move_thing("anna", Pose::from_translation(Vec3::new(p.x, -1.65, p.z)));
            }
        }
        assert!(wet && world.swimming("anna").is_some());
    }
}
