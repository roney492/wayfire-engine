//! Hand tools: held in one hand, swung, and they mark what they hit.
//!
//! `one_handed` says where a thing is gripped and which way its head and the striking side of it
//! point; `pick_up` then carries it in one hand at the right side, `strike` swings it, and what the
//! head meets is told as a `Hit`, pushed, knocked off its stride and dented. A game poses the arm by
//! `hand_grip`.

use rapier3d::glamx::Mat3;
use rapier3d::parry::query::RayCast;
use rapier3d::parry::shape::Triangle;

use super::*;

/// Seconds a swing takes; it is drawn back for the first part of it, struck through, and brought
/// back to rest.
pub(super) const SWING_TIME: f32 = 0.75;
const BACK: f32 = 0.4;
const THROUGH: f32 = 0.6;
/// The most that a blow speeds up a loose thing, metres a second.
const SENDS: f32 = 3.5;
/// The most dents that are kept: the oldest go first.
const DENTS: usize = 64;

/// How a thing is held in one hand, in its own frame.
#[derive(Clone, Copy)]
pub(super) struct Grip {
    /// Where the hand closes, and what strikes.
    hold: Vec3,
    head: Vec3,
    /// The way the striking side of the head faces.
    face: Vec3,
    /// How it is carried when nothing is done with it.
    rest: Key,
}

/// Where the hand is for one standing at the origin facing +Z (+X to their left), and how far the
/// haft is turned up from pointing ahead.
pub(super) type Key = (Vec3, f32);
const REST: Key = (Vec3::new(-0.27, 0.95, 0.2), 1.2);
const DRAWN: Key = (Vec3::new(-0.3, 1.5, -0.02), 2.3);
const STRUCK: Key = (Vec3::new(-0.18, 1.15, 0.5), -0.15);

fn blend(a: Key, b: Key, s: f32) -> Key {
    let s = s.clamp(0.0, 1.0);
    (a.0.lerp(b.0, s), a.1 + (b.1 - a.1) * s)
}

/// The hand and haft `t` seconds into a swing aimed `aim` up or down, of a thing carried at `rest`.
fn swung_to(t: f32, aim: f32, rest: Key) -> Key {
    let s = t / SWING_TIME;
    let struck = (STRUCK.0 + Vec3::Y * aim * 0.6, STRUCK.1 + aim);
    let ease = |x: f32| x * x * (3.0 - 2.0 * x);
    if s < BACK {
        blend(rest, DRAWN, ease(s / BACK))
    } else if s < THROUGH {
        // faster as it goes
        blend(DRAWN, struck, ((s - BACK) / (THROUGH - BACK)).powi(2))
    } else {
        blend(struck, rest, ease(((s - THROUGH) / (1.0 - THROUGH)).clamp(0.0, 1.0)))
    }
}

impl Grip {
    pub(super) fn carry_at(&mut self, rest: Key) {
        self.rest = rest;
    }

    /// Where the thing is in the hand of one at `feet` facing `face`, the hand and haft at `key`.
    fn pose(&self, feet: Vec3, face: f32, key: Key) -> Pose {
        let turn = Quat::from_rotation_y(face);
        let (sin, cos) = key.1.sin_cos();
        let basis = |a: Vec3, f: Vec3| {
            let a = a.normalize_or(Vec3::X);
            let f = (f - a * f.dot(a)).normalize_or(Vec3::Y);
            Mat3::from_cols(a, f, a.cross(f))
        };
        let world = basis(turn * Vec3::new(0.0, sin, cos), turn * Vec3::new(0.0, -cos, sin));
        let turned = Quat::from_mat3(&(world * basis(self.head - self.hold, self.face).transpose()));
        Pose::from_parts(feet + turn * key.0 - turned * self.hold, turned)
    }

    pub(super) fn at_rest(&self, feet: Vec3, face: f32) -> Pose {
        self.pose(feet, face, self.rest)
    }

    /// `k` of the way through letting fly: drawn back and brought forward, as a swing is.
    pub(super) fn throwing(&self, feet: Vec3, face: f32, k: f32) -> Pose {
        self.swinging(feet, face, k * THROUGH * SWING_TIME, 0.0)
    }

    /// Whether `t` seconds into a swing is while it can strike.
    pub(super) fn striking(t: f32) -> bool {
        (BACK..THROUGH + 0.08).contains(&(t / SWING_TIME))
    }

    pub(super) fn swinging(&self, feet: Vec3, face: f32, t: f32, aim: f32) -> Pose {
        self.pose(feet, face, swung_to(t, aim, self.rest))
    }

    /// From where a blow landed, `hit` seconds into the swing, back to rest.
    pub(super) fn recoil(&self, feet: Vec3, face: f32, hit: f32, aim: f32, s: f32) -> Pose {
        self.pose(feet, face, blend(swung_to(hit, aim, self.rest), self.rest, s))
    }

    pub(super) fn ends(&self, at: Pose) -> (Vec3, Vec3) {
        (at * self.hold, at * self.head)
    }
}

/// A blow that has landed: on what, where, and which way the surface faces there.
pub(super) struct Blow {
    pub collider: ColliderHandle,
    pub at: Vec3,
    pub normal: Vec3,
}

impl World {
    /// Make a loose thing a tool for one hand: in its own frame the hand closes at `hold`, it strikes
    /// with `head`, and the striking side of the head faces `face`.
    pub fn one_handed(&mut self, name: &str, hold: Vec3, head: Vec3, face: Vec3) {
        self.hands.tools.insert(name.into(), Grip { hold, head, face, rest: REST });
        self.can_pick_up(name);
    }

    /// Carry a one-handed thing otherwise than a hammer: the hand at `hand`, told from the feet of one facing
    /// +Z (+X to their left), and the head `up` radians over straight ahead of it. A torch is held up and out, a
    /// can hangs from its handle and is tipped to pour. Said again each step, it moves in the hand.
    pub fn carry_at(&mut self, name: &str, hand: Vec3, up: f32) {
        let rest = (hand, up);
        match self.hands.tools.get_mut(name) {
            Some(grip) => grip.carry_at(rest),
            None => return self.unknown("carry_at", name),
        }
        self.hands.held.iter_mut().for_each(|h| h.carry_at(name, rest));
    }

    /// The first thing met going from `from` to `to`, not counting `who` and what they hold.
    pub(super) fn met(&self, who: RigidBodyHandle, tool: RigidBodyHandle, from: Vec3, to: Vec3) -> Option<Blow> {
        let way = to - from;
        let others = |_: ColliderHandle, c: &Collider| c.is_enabled() && c.parent() != Some(who) && c.parent() != Some(tool);
        let filter = QueryFilter::default().exclude_sensors().predicate(&others);
        let queries = self.physics.query_pipeline_with_filter(filter);
        let (collider, hit) = queries.cast_ray_and_get_normal(&Ray::new(from, way.normalize_or_zero()), way.length(), true)?;
        Some(Blow { collider, at: from + way.normalize_or_zero() * hit.time_of_impact, normal: hit.normal })
    }

    /// The head of a tool of `mass` kilograms in `by`'s hand has landed, going `way`.
    pub(super) fn land(&mut self, by: &str, tool: &str, mass: f32, way: Vec3, blow: Blow) {
        let into = self.physics.colliders[blow.collider].user_data as usize;
        let into = self.names[into].clone();
        let c = blow.collider;
        let walker = self.walkers.iter().find(|w| w.collider == c || w.limbs.contains(&c)).map(|w| w.name.clone());
        let body = self.physics.colliders[c].parent();
        if let Some(walker) = &walker {
            self.knock(walker, way.normalize_or_zero() * (mass * 1.5).min(1.5));
        } else {
            if let Some(body) = body.and_then(|b| self.physics.bodies.get_mut(b)).filter(|b| b.is_dynamic()) {
                let push = (mass * way.length() * 1.5).min(SENDS * body.mass());
                body.apply_impulse_at_point(way.normalize_or_zero() * push, blow.at, true);
            }
            self.dent(body, blow.at, blow.normal);
        }
        *self.hands.struck.entry(into.clone()).or_default() += 1;
        let by = Some(by.into());
        self.hits.push(Hit { name: tool.into(), into, at: blow.at, speed: way.length(), way, mass, by });
    }

    /// Leave a dent at `at` on a surface facing `normal`, which goes where `body` goes.
    fn dent(&mut self, body: Option<RigidBodyHandle>, at: Vec3, normal: Vec3) {
        if !self.batches.iter().any(|b| b.name == "dents") {
            let dent = self.add_mesh(Mesh::lathe(&[(0.0, 0.004), (0.016, 0.003), (0.03, 0.0)], [0.012, 0.009, 0.007]));
            let batch = Batch { name: "dents".into(), levels: vec![(dent, 40.0)], instances: Vec::new(), look: Look::Plain, shadows: false };
            self.add_batch(batch);
        }
        let normal = normal.normalize_or(Vec3::Y);
        let held = body.and_then(|b| self.physics.bodies.get(b));
        let at = if held.is_none_or(|b| b.is_fixed()) { self.seen_at(at, normal).0 } else { at };
        let on = Pose::from_parts(at + normal * 0.001, Quat::from_rotation_arc(Vec3::Y, normal));
        self.hands.dents.push((body.filter(|_| held.is_some()), held.map_or(on, |b| b.position().inverse() * on)));
        if self.hands.dents.len() > DENTS {
            self.hands.dents.remove(0);
        }
    }

    /// Where a blow at `at`, on something that does not move, shows: what is drawn may stand proud
    /// of what is solid, as the logs of a wall do, and a mark under it is not seen. Looks back along
    /// `out` from just off `at`; gives the point, and the way the face found there lies.
    pub(super) fn seen_at(&self, at: Vec3, out: Vec3) -> (Vec3, Option<Vec3>) {
        const PROUD: f32 = 0.2;
        let from = at + out * PROUD;
        let fixed = |t: &Thing| self.physics.bodies.get(t.body).is_some_and(|b| b.is_fixed());
        let still = self.things.iter().enumerate().filter(|(_, t)| fixed(t)).map(|(i, t)| (t.mesh, crate::render::model_of(self, i)));
        let copies = self
            .batches
            .iter()
            .filter(|b| b.name != "dents")
            .filter_map(|b| Some((b.levels.first()?.0, &b.instances)))
            .flat_map(|(mesh, instances)| instances.iter().map(move |&m| (mesh, m)));
        let mut boxes = BTreeMap::new();
        let mut near = PROUD;
        let mut face = None;
        for (mesh, model) in still.chain(copies) {
            // one taken out is drawn at nothing, and has no way into it
            if model.determinant().abs() < 1e-12 {
                continue;
            }
            let into = model.inverse();
            // (as far along it as in the world: the way is not made a unit again)
            let ray = Ray::new(into.transform_point3(from), into.transform_vector3(-out));
            let vertices = &self.meshes[mesh].vertices;
            let around = boxes.entry(mesh).or_insert_with(|| {
                vertices.iter().fold(Aabb::new_invalid(), |mut b, v| {
                    b.take_point(Vec3::from_array(v.pos));
                    b
                })
            });
            if around.cast_local_ray(&ray, near, true).is_none() {
                continue;
            }
            for f in self.meshes[mesh].indices.chunks_exact(3) {
                let [a, b, c] = [f[0], f[1], f[2]].map(|i| Vec3::from_array(vertices[i as usize].pos));
                if let Some(t) = Triangle::new(a, b, c).cast_local_ray(&ray, near, false) {
                    near = t;
                    face = Some(model.transform_vector3((b - a).cross(c - a)).normalize_or(out));
                }
            }
        }
        (from - out * near, face)
    }

    /// Dents go where what they are in goes.
    pub(super) fn move_dents(&mut self) {
        if self.hands.dents.is_empty() {
            return;
        }
        let bodies = &self.physics.bodies;
        self.hands.dents.retain(|(body, _)| body.is_none_or(|b| bodies.get(b).is_some()));
        let placed: Vec<Mat4> = self
            .hands
            .dents
            .iter()
            .map(|(body, on)| {
                let at = body.map_or(*on, |b| *bodies[b].position() * *on);
                Mat4::from_rotation_translation(at.rotation, at.translation)
            })
            .collect();
        if self.batches.iter().any(|b| b.name == "dents" && b.instances != placed) {
            self.move_batch("dents", placed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_script;

    /// A hammer lying by the player, a post before them and a ball further off.
    fn yard() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(32, 2.0, |_, _| 0.0));
        let head = Mesh::cuboid(Vec3::new(0.03, 0.03, 0.06), [0.3; 3]);
        let haft = Mesh::cuboid(Vec3::new(0.16, 0.012, 0.012), [0.5, 0.3, 0.1]);
        let mesh = world.add_mesh(haft.with(head, Pose::from_translation(Vec3::X * 0.16)));
        world.add_prop("hammer", mesh, Vec3::new(-0.4, 0.05, 0.4), ColliderBuilder::cuboid(0.18, 0.03, 0.05).mass(0.8));
        world.add_box("post", Vec3::new(-0.2, 1.0, 1.2), Vec3::new(0.15, 1.0, 0.15), [0.3; 3], false);
        world.add_player(Vec3::ZERO, 0.0);
        world.one_handed("hammer", Vec3::X * -0.12, Vec3::X * 0.16, Vec3::Z);
        let mut told = 0;
        world.on_step(move |w| {
            told += w.hits().iter().filter(|h| h.by.is_some()).count();
            w.report("blows", told as f32);
            if w.pressed("KeyF") {
                w.pick_up("player", "hammer");
            }
            if w.pressed("MouseLeft") {
                w.strike("player");
            }
        });
        world
    }

    #[test]
    fn a_tool_is_held_in_one_hand_and_dents_what_it_is_swung_at() {
        let script = "wait 30\nKeyF 1\nwait 60\nexpect holding 1\nexpect hammer.y > 0.9\nforward 30\nwait 20\n\
                      expect dents 0\nMouseLeft 1\nwait 60\nexpect post.struck 1\nexpect blows 1\nexpect dents 1\n\
                      expect holding 1\nexpect clips 0";
        assert_eq!(run_script(yard(), script), 0);
    }

    #[test]
    fn a_thing_is_carried_as_it_is_told_to_be() {
        let mut world = yard();
        world.on_step(|w| match w.frame {
            2 => w.carry_at("hammer", Vec3::new(-0.3, 1.2, 0.4), 1.5),
            120 => w.carry_at("hammer", Vec3::new(-0.3, 0.8, 0.1), 0.0),
            _ => {}
        });
        // held up high, then level at the side: its middle is 12 cm on from the hand
        let script = "wait 30\nKeyF 1\nwait 60\nexpect holding 1\nexpect hammer.y > 1.3\nwait 60\n\
                      expect hammer.y < 0.85\nexpect hammer.y > 0.75\nexpect clips 0";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn a_mark_goes_on_what_is_drawn_where_that_stands_proud() {
        let mut world = World::new();
        let log = world.add_mesh(Mesh::cuboid(Vec3::splat(0.2), [0.5; 3]));
        let solid = (SharedShape::cuboid(0.15, 0.15, 0.15), Pose::from_translation(Vec3::Z));
        world.add_static("wall", log, Mat4::from_translation(Vec3::Z), Some(solid));
        let (at, _) = world.seen_at(Vec3::new(0.0, 0.0, 0.85), Vec3::NEG_Z);
        assert!((at.z - 0.8).abs() < 0.001, "{at}");
    }
}
