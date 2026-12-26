//! Ladders: a long thing carried level at one's side, leaned against a wall or the edge of a roof,
//! and climbed.
//!
//! `add_ladder` makes one. It is picked up and set down as anything else is (`pick_up`, `put_down`):
//! set down before something to lean on it is leaned there, and elsewhere laid flat. One walks into
//! the foot of a leaning ladder to climb it, forward and back go up and down, at the top one steps
//! off onto what it rests on, and walking out over the top of it from there goes down it again. A
//! game poses a climber by `on_ladder`.

use rapier3d::glamx::Mat3;
use rapier3d::parry::shape::Cuboid;

use super::*;

/// Half the width of a ladder, and from one rung to the next.
const WIDE: f32 = 0.22;
const RUNG: f32 = 0.3;
/// Metres a second up or down, and seconds to get on or off.
const CLIMBS: f32 = 0.8;
const MOVE: f32 = 0.6;
/// How far out from the ladder a climber's feet are.
const OUT: f32 = 0.28;
/// How far from upright it may lean, radians, and how it leans for choice.
const LEANS: [f32; 2] = [0.08, 0.66];
const BEST: f32 = 0.27;

#[derive(Default)]
pub(crate) struct Ladders {
    /// How long each is, by name.
    pub(super) long: BTreeMap<String, f32>,
    /// Who is on which.
    on: BTreeMap<String, Climb>,
}

struct Climb {
    ladder: String,
    /// How far up it their feet are.
    s: f32,
    /// Getting on or off: seconds into it, by where, and whether it is off.
    moving: Option<(f32, [Vec3; 3], bool)>,
}

/// Where the hands and feet of one on a ladder are, left and right.
pub struct Rungs {
    pub hands: [Vec3; 2],
    pub feet: [Vec3; 2],
}

/// A leaning ladder: its foot, the way up it, the way over the ground to what it rests on, and how
/// far up it rests.
#[derive(Clone, Copy)]
struct Stood {
    body: RigidBodyHandle,
    foot: Vec3,
    up: Vec3,
    wall: Vec3,
    rests: f32,
}

fn flat(v: Vec3) -> Vec3 {
    Vec3::new(v.x, 0.0, v.z)
}

/// Where a ladder `long` is when carried by one at `feet` facing `face`: on its edge at their right
/// side, its front end a little raised.
pub(super) fn carried(long: f32, feet: Vec3, face: f32) -> Pose {
    let turn = Quat::from_rotation_y(face);
    let (along, up) = (turn * Vec3::new(0.0, 0.14, 0.99).normalize(), turn * Vec3::new(0.0, 0.99, -0.14).normalize());
    let turned = Quat::from_mat3(&Mat3::from_cols(up, along, up.cross(along)));
    let middle = feet + turn * Vec3::new(-0.36, 0.95, 0.2);
    Pose::from_parts(middle - turned * (Vec3::Y * long * 0.5), turned)
}

/// The way from carried to where it is left, or back, `s` of the way: swung upright at the side of
/// whoever carries it, walked ahead of them there, brought across and tipped. It never passes
/// through them, nor sweeps through what it comes to lean on.
pub(super) fn raised(carried: Pose, long: f32, left: Pose, s: f32) -> Pose {
    let ahead = flat(carried.rotation * Vec3::Y).normalize_or(Vec3::Z);
    let nose = flat(left.rotation * Vec3::Y);
    let face = if nose.length() > 0.02 { nose.normalize() } else { ahead };
    let upright = |at: Vec3, way: Vec3| Pose::from_parts(at, Quat::from_rotation_y(way.x.atan2(way.z)));
    // edge on at the side, as it is carried: its width would be across their legs otherwise
    let edgeways = |at: Vec3| upright(at, Vec3::new(ahead.z, 0.0, -ahead.x));
    // (the carried one's middle is 0.2 ahead of them, at their side)
    let middle = carried * (Vec3::Y * long * 0.5);
    let beside = Vec3::new(middle.x, left.translation.y, middle.z) - ahead * 0.2;
    // well ahead of them: from a foot off to one side the way across would else be through them
    let along = beside + ahead * (left.translation - beside).dot(ahead).max(0.9);
    let way = [carried, edgeways(beside), edgeways(along), upright(left.translation, face), left];
    // the swing up from level is the most of it
    let ends = [0.0, 0.45, 0.6, 0.8, 1.0];
    let s = s.clamp(0.0, 1.0);
    let i = (0..3).find(|&i| s < ends[i + 1]).unwrap_or(3);
    let (from, to, k) = (way[i], way[i + 1], (s - ends[i]) / (ends[i + 1] - ends[i]));
    let k = k * k * (3.0 - 2.0 * k);
    Pose::from_parts(from.translation.lerp(to.translation, k), from.rotation.slerp(to.rotation, k))
}

impl World {
    /// A ladder `long` metres long, its foot at `at` and its length up `at`'s +Y: upright or leaning
    /// it stays as it is, and lying it is loose.
    pub fn add_ladder(&mut self, name: &str, at: Pose, long: f32) {
        let wood = [0.3, 0.17, 0.075];
        let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
        for side in [-WIDE, WIDE] {
            let rail = Mesh::cuboid(Vec3::new(0.022, long * 0.5, 0.035), wood);
            mesh = mesh.with(rail, Pose::from_translation(Vec3::new(side, long * 0.5, 0.0)));
        }
        for k in 1..=((long - 0.1) / RUNG) as u32 {
            let rung = Mesh::cuboid(Vec3::new(WIDE, 0.018, 0.022), [0.4, 0.25, 0.12]);
            mesh = mesh.with(rung, Pose::from_translation(Vec3::Y * RUNG * k as f32));
        }
        let mesh = self.add_mesh(mesh);
        let shape = ColliderBuilder::cuboid(WIDE + 0.022, long * 0.5, 0.035).translation(Vec3::Y * long * 0.5).mass(9.0);
        self.add_prop(name, mesh, at.translation, shape);
        self.ladders.long.insert(name.into(), long);
        self.can_pick_up(name);
        self.move_thing(name, at);
    }

    /// The ladder `who` is on.
    pub fn on_ladder(&self, who: &str) -> Option<&str> {
        self.ladders.on.get(who).map(|c| c.ladder.as_str())
    }

    /// The rungs under the hands and feet of one on a ladder, for posing them.
    pub fn rungs(&self, who: &str) -> Option<Rungs> {
        // not while getting on or off, when the rungs are not where their limbs can be
        let c = self.ladders.on.get(who).filter(|c| c.moving.is_none())?;
        let stood = self.stood(&c.ladder)?;
        let across = stood.wall.cross(Vec3::Y);
        let top = ((self.ladders.long[&c.ladder] - 0.1) / RUNG).floor();
        let at = |(rung, off): (f32, f32), side: f32, most: f32| {
            let on = stood.foot + stood.up * rung.clamp(1.0, most) * RUNG;
            on - across * side * 0.13 - stood.wall * off * 0.07
        };
        // toes go past a rung, and there is no room for them where the ladder rests
        let under = ((stood.rests - 0.15) / RUNG).floor();
        let phase = c.s / RUNG;
        // one side's limbs go up two rungs while the other's hold: the rung, and how far off it
        let step = |q: f32, odd: f32| {
            let m = (q.fract() * 2.0).min(1.0);
            (2.0 * (q.floor() - 1.0 + m * m * (3.0 - 2.0 * m)) + odd, (m * std::f32::consts::PI).sin())
        };
        let (left, right) = (step((phase + 1.0) / 2.0, 0.0), step(phase / 2.0, 1.0));
        let above = |(rung, off): (f32, f32)| (rung + 4.0, off);
        Some(Rungs { hands: [at(above(right), -1.0, top), at(above(left), 1.0, top)], feet: [at(left, -1.0, under), at(right, 1.0, under)] })
    }

    /// Set upright or leaning, a ladder stays as it is put; lying, it is loose.
    pub(super) fn stand_ladder(&mut self, name: &str) {
        if !self.ladders.long.contains_key(name) {
            return;
        }
        let Some(body) = self.things.iter().find(|t| t.name == name).map(|t| t.body) else { return };
        let body = &mut self.physics.bodies[body];
        let up = (*body.rotation() * Vec3::Y).y > 0.7;
        body.set_body_type(if up { RigidBodyType::KinematicPositionBased } else { RigidBodyType::Dynamic }, true);
    }

    /// How far up a ladder at `at` it touches something that does not move.
    fn rests_at(&self, long: f32, at: Pose) -> Option<f32> {
        let still = |c: ColliderHandle, co: &Collider| {
            !self.is_walker(c) && co.parent().is_none_or(|b| self.physics.bodies[b].is_fixed())
        };
        let queries = self.physics.query_pipeline_with_filter(QueryFilter::default().predicate(&still));
        let piece = Cuboid::new(Vec3::new(WIDE, 0.05, 0.09));
        (1..(long / 0.1) as u32)
            .rev()
            .map(|k| k as f32 * 0.1)
            // above the foot, which is on the ground
            .filter(|&s| s > 0.6)
            .find(|&s| queries.intersect_shape(at * Pose::from_translation(Vec3::Y * s), &piece).next().is_some())
    }

    fn stood(&self, name: &str) -> Option<Stood> {
        let long = *self.ladders.long.get(name)?;
        let body = self.things.iter().find(|t| t.name == name)?.body;
        if self.hands.holds_body(body) || self.physics.bodies[body].is_dynamic() {
            return None;
        }
        let at = *self.physics.bodies[body].position();
        let up = at.rotation * Vec3::Y;
        let wall = flat(up);
        if wall.length() < 0.04 {
            return None;
        }
        Some(Stood { body, foot: at.translation, up, wall: wall.normalize(), rests: self.rests_at(long, at)? })
    }

    /// Somewhere to stand just past the top of a leaning ladder.
    fn landing(&self, stood: &Stood) -> Option<Vec3> {
        let top = stood.foot + stood.up * stood.rests;
        // past the end of the ladder, which stands up past what it rests on
        let over = top + stood.wall * 0.62;
        let y = self.floor_below(over + Vec3::Y * 1.2)?;
        let spot = Vec3::new(over.x, y, over.z);
        // (the ladder's own end stands up past what it rests on, and is not in the way)
        ((y - top.y).abs() < 0.8 && self.room_but(spot + Vec3::Y * 0.02, 0.22, Some(stood.body))).then_some(spot)
    }

    /// Whether one at `feet`, going `go`, is getting on a ladder.
    fn step_onto(&self, feet: Vec3, go: Vec3) -> Option<Climb> {
        if go.length() < 0.5 {
            return None;
        }
        self.ladders.long.keys().find_map(|name| {
            let stood = self.stood(name)?;
            let at = |s: f32| stood.foot + stood.up * s - stood.wall * OUT;
            let near = |p: Vec3| flat(feet - p).length() < 0.45 && (feet.y - p.y).abs() < 0.45;
            let climb = |s: f32, by: Vec3| Climb { ladder: name.clone(), s, moving: Some((0.0, [feet, by, at(s)], false)) };
            // at its foot, walking into it
            if go.normalize().dot(stood.wall) > 0.7 && near(at(0.0)) {
                return Some(climb(0.05, at(0.0)));
            }
            // at its top, walking out over it
            if go.normalize().dot(-stood.wall) > 0.7 && self.landing(&stood).is_some_and(near) {
                let s = stood.rests - 0.35;
                return Some(climb(s, Vec3::new(at(s).x, feet.y, at(s).z)));
            }
            None
        })
    }

    /// If walker `i` is on a ladder, or gets on one, move them on it: true if so, and they do not walk.
    pub(super) fn climb_ladder(&mut self, i: usize, order: &Steer) -> bool {
        if self.ladders.long.is_empty() {
            return false;
        }
        let (name, body) = (self.walkers[i].name.clone(), self.walkers[i].body);
        let down = Vec3::Y * (0.9 + HOVER);
        let feet = self.physics.bodies[body].translation() - down;
        let go = flat(order.go).clamp_length_max(1.0);
        let Some(mut c) = self.ladders.on.remove(&name).or_else(|| {
            let free = !self.walkers[i].held && self.load(&name).is_none() && self.walkers[i].grounded;
            free.then(|| self.step_onto(feet, go))?
        }) else {
            return false;
        };
        // taken away from under them: they fall
        let Some(stood) = self.stood(&c.ladder) else { return false };
        let out = -stood.wall;
        let at = |s: f32| stood.foot + stood.up * s + out * OUT;
        let (to, stays) = match c.moving {
            Some((t, path, off)) => {
                let t = t + DT;
                c.moving = (t < MOVE).then_some((t, path, off));
                let k = (t / MOVE).min(1.0) * 2.0;
                let to = if k < 1.0 { path[0].lerp(path[1], k) } else { path[1].lerp(path[2], k - 1.0) };
                (to, !(off && t >= MOVE))
            }
            None if order.jump => {
                (self.walkers[i].loose, self.walkers[i].fall) = ((0.4, out * 2.0), 1.0);
                (feet + out * 0.05, false)
            }
            None => {
                let (up, top) = (go.dot(stood.wall), stood.rests - 0.3);
                c.s = (c.s + up * CLIMBS * DT).clamp(0.0, top.max(0.0));
                let from = at(c.s);
                if c.s <= 0.0 && up < -0.5 {
                    // back onto the ground
                    let ground = stood.foot + out * (OUT + 0.15);
                    c.moving = Some((0.0, [from, from, ground], true));
                } else if c.s >= top && up > 0.5 {
                    if let Some(land) = self.landing(&stood) {
                        c.moving = Some((0.0, [from, Vec3::new(from.x, land.y + 0.04, from.z), land], true));
                    }
                }
                (from, true)
            }
        };
        let w = &mut self.walkers[i];
        if !order.jump {
            // round to face the wall as one comes round walking, not all at once from above
            let turn = (stood.wall.x.atan2(stood.wall.z) - w.facing + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU);
            w.facing += (turn - std::f32::consts::PI) * (8.0 * DT).min(1.0);
            (w.fall, w.grounded) = (0.0, true);
        }
        (w.velocity, w.speed, w.climbing) = (Vec3::ZERO, 0.0, None);
        self.physics.bodies[body].set_next_kinematic_translation(to + down);
        if stays {
            self.ladders.on.insert(name, c);
        }
        true
    }

    /// Whether these two are a climber and the ladder they are on.
    pub(super) fn climbs(&self, a: ColliderHandle, b: ColliderHandle) -> bool {
        let of = |c: ColliderHandle| self.physics.colliders[c].parent();
        self.ladders.on.iter().any(|(who, c)| {
            let climber = self.walker(who).map(|w| w.body);
            let ladder = self.things.iter().find(|t| t.name == c.ladder).map(|t| t.body);
            (of(a) == ladder && of(b) == climber) || (of(b) == ladder && of(a) == climber)
        })
    }

    /// Where a ladder carried by one at `feet` facing `facing` can be leaned: its foot ahead of
    /// them, tipped on from upright until it meets something by its upper part.
    pub(super) fn lean_place(&self, long: f32, body: RigidBodyHandle, holder: RigidBodyHandle, feet: Vec3, facing: f32) -> Option<Pose> {
        let ahead = Vec3::new(facing.sin(), 0.0, facing.cos());
        // (nor through a drum or a crate that stands there)
        let clear = |at: Pose| !self.load_blocked(body, holder, at, true);
        let knee = feet + Vec3::Y * 0.5;
        (0..=10)
            .filter_map(|step| {
                let reach = 0.5 + step as f32 * 0.2;
                let spot = feet + ahead * reach;
                let floor = self.floor_below(spot + Vec3::Y * 0.8)?;
                // not through a wall to get its foot there
                if (floor - feet.y).abs() > 0.6 || self.first_hit(knee, ahead, reach).is_some() {
                    return None;
                }
                let foot = Vec3::new(spot.x, floor + 0.05, spot.z);
                let tipped = |lean: f32| Pose::from_parts(foot, Quat::from_rotation_y(facing) * Quat::from_rotation_x(lean));
                if !clear(tipped(0.0)) {
                    return None;
                }
                let met = (1..=34).map(|k| k as f32 * 0.02).find(|&lean| !clear(tipped(lean)))?;
                let lean = met - 0.02;
                let high = self.rests_at(long, tipped(lean)).is_some_and(|rests| rests > long * 0.55);
                (high && (LEANS[0]..=LEANS[1]).contains(&lean)).then(|| ((lean - BEST).abs(), tipped(lean)))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|best| best.1)
    }

    /// Where a ladder that cannot be leaned is laid: flat on the ground before them, or beside.
    pub(super) fn lay_place(&self, body: RigidBodyHandle, holder: RigidBodyHandle, feet: Vec3, facing: f32) -> Option<Pose> {
        [0.0, 0.6, -0.6, 1.57, -1.57, 2.5, -2.5].into_iter().find_map(|aside| {
            let face = facing + aside;
            let turned = Quat::from_rotation_y(face) * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
            let foot = feet + Vec3::new(face.sin(), 0.0, face.cos()) * 0.55;
            let floor = self.floor_below(foot + Vec3::Y * 0.8)?;
            let at = Pose::from_parts(Vec3::new(foot.x, floor + 0.06, foot.z), turned);
            ((floor - feet.y).abs() < 0.8 && !self.load_blocked(body, holder, at, true)).then_some(at)
        })
    }

    /// How far off a ladder is for one to take hold of: the nearest of its length, as it stands or
    /// lies.
    pub(super) fn reach_ladder(&self, feet: Vec3, facing: f32, name: &str, long: f32) -> Option<f32> {
        let body = self.things.iter().find(|t| t.name == name)?.body;
        if self.hands.holds_body(body) || self.ladders.on.values().any(|c| c.ladder == name) {
            return None;
        }
        let at = *self.physics.bodies[body].position();
        let chest = feet + Vec3::Y * 1.0;
        let (a, up) = (at.translation, at.rotation * Vec3::Y);
        let nearest = a + up * (chest - a).dot(up).clamp(0.0, long);
        let to = flat(nearest - feet);
        let ahead = Vec3::new(facing.sin(), 0.0, facing.cos());
        let height = nearest.y - feet.y;
        // (beside is near enough: it is long)
        let behind = to.length() > 0.5 && ahead.dot(to.normalize_or_zero()) < -0.2;
        (to.length() < 1.1 && !behind && (-0.5..1.7).contains(&height)).then_some(to.length())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_script;

    /// A hut with a flat roof ahead of the player, and a ladder lying by them.
    fn yard() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(32, 2.0, |_, _| 0.0));
        world.add_box("hut", Vec3::new(0.0, 1.25, 7.0), Vec3::new(2.0, 1.25, 2.0), [0.4; 3], false);
        world.add_player(Vec3::ZERO, 0.0);
        let lying = Pose::from_parts(Vec3::new(-0.5, 0.06, -0.5), Quat::from_rotation_x(std::f32::consts::FRAC_PI_2));
        world.add_ladder("ladder", lying, 3.4);
        world.on_step(|w| {
            if w.pressed("KeyF") {
                if w.holding("player").is_some() {
                    w.put_down("player");
                } else if let Some(name) = w.within_reach("player").map(String::from) {
                    w.pick_up("player", &name);
                }
            }
        });
        world
    }

    #[test]
    fn a_ladder_is_carried_to_a_hut_leaned_on_it_and_climbed_and_come_down() {
        // up to the hut, whose front is at z = 5: the ladder's end meets it and stops them
        let script = "wait 30\nKeyF 1\nwait 100\nexpect holding 1\nforward 200\nexpect ladder.z < 4\n\
                      expect z < 3.4\nKeyF 1\nwait 100\nexpect holding 0\nexpect ladder.tilt > 4\n\
                      expect ladder.tilt < 40\nforward 90\nexpect climbing 1\nforward 180\nwait 60\n\
                      expect climbing 0\nforward 40\nexpect y > 3.3\nexpect z > 5.5\n\
                      turn 180\nback 40\nforward 90\nexpect climbing 1\nforward 300\nwait 60\n\
                      expect climbing 0\nexpect y < 1\nexpect z > 1\nexpect z < 4.5\nexpect clips 0\nexpect warnings.through 0\nexpect warnings.pop 0";
        assert_eq!(run_script(yard(), script), 0);
    }
}
