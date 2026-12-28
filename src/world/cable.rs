//! Posts that come down and the cables that sag between them.
//!
//! A post is a thing that stands fast until a car breaks it off (`World::breaks`), something loose
//! and heavy falls on it, as a tree let go with `add_loose`, or a fire set on it with `set_burning`
//! has burnt it through; from then on it is loose and falls. A cable is a chain of short loose
//! links, hung by its ends from the tops of two posts and drawn as a batch of its own name: it sags
//! by its own weight, comes down with a post, lets go of one that falls too far for it, and lies on
//! and round whatever is under it as any loose thing does.

use super::shot::Matter;
use super::*;

/// What a cable's links are of, and a post that is down, so that they do not meet one another: a
/// cable that lies across itself is pressed into itself by its own joints, and a post that lies on
/// its cable goes through so thin a thing to the ground.
// ponytail: so a cable goes through a fallen post and two fallen posts through each other; give
// them groups of their own and thicker links if that is ever seen
const CABLE: Group = Group::GROUP_9;
/// The wood of a post, kilograms a cubic metre.
const WOOD: f32 = 500.0;
/// Radians a second a post goes over at when it gives way.
const TOPPLE: f32 = 0.6;
/// A cable lets go of a post when its ends are this share further apart than it is long.
const TAUT: f32 = 1.02;

/// A post, for `World::add_post`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Post {
    /// Metres from its foot to its top.
    pub height: f32,
    pub radius: f32,
    pub color: [f32; 3],
    /// Metres a second from which a car breaks it off and goes on; a slower one is stopped by it.
    pub car_speed: f32,
    /// The blow, in newton seconds within one step, from something loose that brings it down: a
    /// tree that falls on it does, somebody thrown against it does not.
    pub blow: f32,
    /// Seconds well ablaze until it is burnt through; a fire of less heat takes as much longer.
    pub burns: f32,
}

impl Default for Post {
    fn default() -> Post {
        Post { height: 6.0, radius: 0.12, color: [0.2, 0.12, 0.06], car_speed: 4.0, blow: 300.0, burns: 8.0 }
    }
}

/// A cable, for `World::add_cable`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Cable {
    /// How much longer it is than the straight line between its ends, as a share: 0.05 hangs a
    /// seventh of its span down.
    pub slack: f32,
    /// Its radius in metres, as it is drawn and as it is solid.
    pub thick: f32,
    /// The straight pieces it is made of.
    pub links: usize,
    pub color: [f32; 3],
}

impl Default for Cable {
    fn default() -> Cable {
        Cable { slack: 0.05, thick: 0.03, links: 24, color: [0.03, 0.03, 0.03] }
    }
}

struct Stood {
    name: String,
    body: RigidBodyHandle,
    post: Post,
    /// Seconds of full heat it has had.
    burnt: f32,
    down: bool,
}

struct Hung {
    name: String,
    id: usize,
    thick: f32,
    /// Each link's body and half its length, from the first end to the second.
    links: Vec<(RigidBodyHandle, f32)>,
    /// What each end still hangs from: the post's body, where on it, and the joint.
    ends: [Option<(RigidBodyHandle, Vec3, ImpulseJointHandle)>; 2],
    length: f32,
}

#[derive(Default)]
pub(crate) struct Cables {
    posts: Vec<Stood>,
    hung: Vec<Hung>,
}

impl World {
    /// Stand a post with its foot at `foot`. It is a thing of this name like any other, and what it
    /// is can be asked by it: a script reads `NAME.down` and `NAME.burnt` (0 to 1).
    pub fn add_post(&mut self, name: &str, foot: Vec3, post: Post) {
        let (id, half, r) = (self.name_id(name) as u128, post.height * 0.5, post.radius);
        let mesh = self.add_mesh(Mesh::lathe(&[(0.0, -half), (r, -half), (r, half), (0.0, half)], post.color));
        let body = self.physics.insert_body(RigidBodyBuilder::fixed().translation(foot + Vec3::Y * half).ccd_enabled(true));
        // (round at its ends: a capsule lies on the ground more surely than a cylinder)
        let whole = ColliderBuilder::capsule_y(half - r, r).density(WOOD).user_data(id).collision_groups(fixed_groups());
        self.physics.insert_collider(whole, Some(body));
        // its foot again, where a car meets it: `breaks` looks no higher than a car is
        let butt = ColliderBuilder::cylinder(0.5, r).density(0.0).position(Pose::from_translation(Vec3::Y * (0.5 - half)));
        let butt = self.physics.insert_collider(butt.user_data(id).collision_groups(fixed_groups()), Some(body));
        let kilos = WOOD * std::f32::consts::PI * r * r * post.height;
        self.breaks(Solid(butt), r, post.car_speed, kilos);
        self.set_matter(name, Matter::Wood);
        // (`moved`: it may fall, so it casts no far shadow)
        self.things.push(Thing { name: name.into(), mesh, look: Look::Plain, body, local: Mat4::IDENTITY, moved: true, bones: Vec::new(), worn: Default::default(), sway: Default::default(), hidden: false, tint: [1.0; 4], wave: [0.0; 4] });
        self.cables.posts.push(Stood { name: name.into(), body, post, burnt: 0.0, down: false });
    }

    /// Bring a standing post down, over the way `way` points along the ground; with no way, the way
    /// its cables pull. A car, a falling tree and fire do this by themselves. False if no post of
    /// this name stands.
    pub fn fell_post(&mut self, name: &str, way: Vec3) -> bool {
        self.topple(name, way, Vec3::ZERO)
    }

    /// `fell_post` for one that is also carried off at `going`, as before a car.
    fn topple(&mut self, name: &str, way: Vec3, going: Vec3) -> bool {
        let Some(i) = self.cables.posts.iter().position(|p| p.name == name && !p.down) else { return false };
        self.cables.posts[i].down = true;
        let (handle, half) = (self.cables.posts[i].body, self.cables.posts[i].post.height * 0.5);
        let pull: Vec3 = (self.cables.hung.iter())
            .filter_map(|c| {
                let k = c.ends.iter().position(|e| e.is_some_and(|e| e.0 == handle))?;
                Some(self.cable_end(c, 1 - k)? - self.cable_end(c, k)?)
            })
            .sum();
        let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z);
        let way = flat(way).normalize_or(flat(pull).normalize_or(Vec3::X));
        let body = &mut self.physics.bodies[handle];
        body.set_body_type(RigidBodyType::Dynamic, true);
        // as `add_loose` has it: something long and heavy meets the ground before it is in it
        body.set_soft_ccd_prediction(0.3);
        // about its foot
        body.set_angvel(Vec3::Y.cross(way) * TOPPLE, true);
        body.set_linvel(way * TOPPLE * half + going, true);
        for &c in self.physics.bodies[handle].colliders() {
            self.physics.colliders[c].set_collision_groups(InteractionGroups::new(CABLE, Group::ALL ^ CABLE, InteractionTestMode::And));
        }
        true
    }

    /// Whether the post of this name has come down.
    pub fn post_down(&self, name: &str) -> bool {
        self.cables.posts.iter().any(|p| p.name == name && p.down)
    }

    /// Hang a cable from the top of one post to the top of another. It is drawn as a batch of its
    /// name; a script reads `NAME.sag`, `NAME.low`, `NAME.held`, `NAME.in` and `NAME.on.car` (see
    /// `cable_value`). False if either is no post, or they are one.
    pub fn add_cable(&mut self, name: &str, from: &str, to: &str, cable: Cable) -> bool {
        let top = |post: &str| {
            let p = self.cables.posts.iter().find(|p| p.name == post)?;
            // on its top, not in it
            let on = Vec3::Y * (p.post.height * 0.5 + cable.thick);
            Some((p.body, on, *self.physics.bodies[p.body].position() * on))
        };
        let (Some((post_a, on_a, a)), Some((post_b, on_b, b))) = (top(from), top(to)) else { return false };
        let (span, n) = (a.distance(b), cable.links.max(2));
        if span < 0.1 {
            return false;
        }
        // a parabola as much longer than its span as asked: near enough to how it will hang
        let deep = span * (0.375 * cable.slack.max(0.0)).sqrt();
        let node = |i: usize| {
            let t = i as f32 / n as f32;
            a.lerp(b, t) - Vec3::Y * deep * 4.0 * t * (1.0 - t)
        };
        let id = self.name_id(name);
        let groups = InteractionGroups::new(CABLE, Group::ALL ^ CABLE, InteractionTestMode::And);
        let mut links: Vec<(RigidBodyHandle, f32)> = Vec::new();
        let mut ends = [None; 2];
        for i in 0..n {
            let (p, q) = (node(i), node(i + 1));
            let half = p.distance(q) * 0.5;
            let at = Pose::from_parts((p + q) * 0.5, Quat::from_rotation_arc(Vec3::Y, (q - p).normalize()));
            let body = RigidBodyBuilder::dynamic().pose(at).ccd_enabled(true).linear_damping(0.3).angular_damping(2.0);
            let body = self.physics.insert_body(body);
            let shape = ColliderBuilder::capsule_y(half, cable.thick).density(1000.0).friction(0.8);
            self.physics.insert_collider(shape.user_data(id as u128).collision_groups(groups), Some(body));
            let (before, anchor) = links.last().map_or((post_a, on_a), |&(b, half)| (b, Vec3::Y * half));
            let joint = SphericalJointBuilder::new().local_anchor1(anchor).local_anchor2(Vec3::NEG_Y * half).contacts_enabled(false);
            let joint = self.physics.insert_impulse_joint(before, body, joint);
            if i == 0 {
                ends[0] = Some((post_a, on_a, joint));
            }
            links.push((body, half));
        }
        let (last, half) = links[n - 1];
        let joint = SphericalJointBuilder::new().local_anchor1(Vec3::Y * half).local_anchor2(on_b).contacts_enabled(false);
        ends[1] = Some((post_b, on_b, self.physics.insert_impulse_joint(last, post_b, joint)));
        let mesh = self.add_mesh(Mesh::lathe(&[(1.0, -0.5), (1.0, 0.5)], cable.color));
        self.add_batch(Batch { name: name.into(), levels: vec![(mesh, 150.0)], instances: Vec::new(), look: Look::Plain, shadows: false });
        let length = links.iter().map(|l| l.1 * 2.0).sum();
        self.cables.hung.push(Hung { name: name.into(), id, thick: cable.thick, links, ends, length });
        self.draw_cable(self.cables.hung.len() - 1);
        true
    }

    /// Where a cable is: the ends of its links, from its first end to its second. None of that name: empty.
    pub fn cable_points(&self, name: &str) -> Vec<Vec3> {
        let Some(c) = self.cables.hung.iter().find(|c| c.name == name) else { return Vec::new() };
        let end = |&(body, half): &(RigidBodyHandle, f32), up: f32| *self.physics.bodies[body].position() * (Vec3::Y * half * up);
        c.links.iter().map(|l| end(l, -1.0)).chain(c.links.last().map(|l| end(l, 1.0))).collect()
    }

    /// Where the post holds end `k` of a cable, if one still does.
    fn cable_end(&self, c: &Hung, k: usize) -> Option<Vec3> {
        let (post, on, _) = c.ends[k]?;
        Some(*self.physics.bodies.get(post)?.position() * on)
    }

    fn draw_cable(&mut self, k: usize) {
        let c = &self.cables.hung[k];
        let instances = (c.links.iter())
            .map(|&(body, half)| {
                let at = self.physics.bodies[body].position();
                // (a little over its length, to close the bends)
                Mat4::from_scale_rotation_translation(Vec3::new(c.thick, half * 2.0 + c.thick, c.thick), at.rotation, at.translation)
            })
            .collect();
        let name = c.name.clone();
        self.move_batch(&name, instances);
    }

    /// After the physics step: the posts that give way now, the cables that let go, and where each
    /// cable is drawn.
    pub(super) fn hang_cables(&mut self) {
        if self.cables.posts.is_empty() {
            return;
        }
        let bodies = &self.physics.bodies;
        self.cables.posts.retain(|p| bodies.contains(p.body));
        let mut fall: Vec<(String, Vec3, Vec3)> = Vec::new();
        let mut alight = Vec::new();
        for i in 0..self.cables.posts.len() {
            let p = &self.cables.posts[i];
            let heat = self.burning(&p.name);
            if p.down {
                // the fire lies where the post does
                if heat > 0.0 {
                    alight.push((p.name.clone(), heat));
                }
                continue;
            }
            if let Some(crash) = self.car_crashes().iter().find(|c| c.broke && c.what == p.name) {
                // it goes before the car, which has paid for that already, and not under it
                fall.push((p.name.clone(), crash.way, Vec3::new(crash.way.x, 0.0, crash.way.z)));
            }
            // what is loose and neither a car, which `breaks` judges, nor a cable
            let struck = self.physics.bodies[p.body].colliders().iter().find_map(|&mine| {
                self.physics.contact_pairs_with(mine).find_map(|pair| {
                    let other = &self.physics.colliders[if pair.collider1 == mine { pair.collider2 } else { pair.collider1 }];
                    let by = other.parent().filter(|&b| self.physics.bodies[b].is_dynamic() && !self.is_car(b))?;
                    let cable = self.cables.hung.iter().any(|c| c.id == other.user_data as usize);
                    (!cable && pair.total_impulse_magnitude() > p.post.blow).then(|| self.physics.bodies[by].linvel())
                })
            });
            if let Some(way) = struck {
                fall.push((p.name.clone(), way, Vec3::ZERO));
            }
            if heat >= 0.25 {
                let burnt = p.burnt + heat.min(1.0) * DT;
                if burnt >= p.post.burns {
                    fall.push((p.name.clone(), Vec3::ZERO, Vec3::ZERO));
                }
                self.cables.posts[i].burnt = burnt;
            }
        }
        for (name, way, going) in fall {
            self.topple(&name, way, going);
        }
        for (name, heat) in alight {
            self.set_burning(&name, heat);
        }
        for k in 0..self.cables.hung.len() {
            for end in 0..2 {
                if self.cables.hung[k].ends[end].is_some() && self.cable_end(&self.cables.hung[k], end).is_none() {
                    // its post was taken out of the world, and the joint with it
                    self.cables.hung[k].ends[end] = None;
                }
            }
            let c = &self.cables.hung[k];
            if let (Some(a), Some(b)) = (self.cable_end(c, 0), self.cable_end(c, 1))
                && a.distance(b) > c.length * TAUT
            {
                // off the post that fell; of two, off the second
                let loose = |end: usize| c.ends[end].is_some_and(|e| !self.physics.bodies[e.0].is_fixed());
                let end = if loose(0) && !loose(1) { 0 } else { 1 };
                if let Some((_, _, joint)) = self.cables.hung[k].ends[end].take() {
                    self.physics.remove_impulse_joint(joint);
                }
            }
            self.draw_cable(k);
        }
    }

    /// What a script reads of a post, `p.down` (1 once it has fallen) and `p.burnt` (0 to 1, burnt
    /// through), and of a cable: `c.sag`, metres its lowest point hangs under the straight line
    /// between its ends; `c.low`, metres its lowest point is over the ground; `c.held`, how many
    /// of its ends a post still holds; `c.in`, metres its deepest link is in a walker, a car or
    /// anything else that moves; `c.on.car`, how many of its links touch what has that name.
    pub(super) fn cable_value(&self, name: &str, what: &str) -> Option<f32> {
        if let Some(p) = self.cables.posts.iter().find(|p| p.name == name) {
            return match what {
                "down" => Some(p.down as u8 as f32),
                "burnt" => Some((p.burnt / p.post.burns.max(DT)).min(1.0)),
                _ => None,
            };
        }
        let c = self.cables.hung.iter().find(|c| c.name == name)?;
        let points = self.cable_points(name);
        let (first, last, n) = (points[0], points[points.len() - 1], (points.len() - 1) as f32);
        // each link's contacts: the other's name, whether it moves, and how deep
        let touches = || {
            c.links.iter().flat_map(|&(body, _)| self.physics.bodies[body].colliders()).flat_map(|&mine| {
                self.physics.contact_pairs_with(mine).filter(|pair| pair.has_any_active_contact()).map(move |pair| {
                    let other = &self.physics.colliders[if pair.collider1 == mine { pair.collider2 } else { pair.collider1 }];
                    let moves = other.parent().is_some_and(|b| !self.physics.bodies[b].is_fixed());
                    (self.name(other.user_data as usize), moves, depth_of(pair))
                })
            })
        };
        match what {
            "sag" => Some(points.iter().enumerate().map(|(i, p)| first.lerp(last, i as f32 / n).y - p.y).fold(0.0, f32::max)),
            "low" => Some(points.iter().map(|p| p.y - c.thick - self.height_at(p.x, p.z).unwrap_or(0.0)).fold(f32::MAX, f32::min)),
            "held" => Some(c.ends.iter().flatten().count() as f32),
            "in" => Some(touches().filter(|t| t.1).map(|t| t.2).fold(0.0, f32::max)),
            _ => {
                let on = what.strip_prefix("on.")?;
                Some(touches().filter(|t| t.0 == on).count() as f32)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Terrain, run_script};

    #[test]
    fn a_cable_sags_between_two_posts_and_comes_down_with_one_that_burns_or_is_struck() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(64, 2.0, |_, _| 0.0));
        world.add_player(Vec3::new(0.0, 0.0, -8.0), 0.0);
        world.on_step(|w| {
            // a quarter of a tonne thrown against the third post
            if w.frame == 400 {
                w.add_loose("log", Pose::from_translation(Vec3::new(20.0, 3.0, -3.0)), ColliderBuilder::ball(0.4).density(1000.0), [0.0, 0.0]);
                w.set_thing_motion("log", Vec3::Z * 8.0, Vec3::ZERO);
            }
        });
        let script = "post a 0 0\npost b 10 0\npost c 20 0\ncable ab a b\ncable bc b c 0.1\nwait 120\n\
                      expect ab.sag > 1\nexpect ab.sag < 2\nexpect bc.sag > 1.8\nexpect ab.low > 3.5\nexpect ab.held 2\n\
                      burn a 1\nwait 240\nexpect a.burnt > 0.4\nexpect a.down 0\n\
                      wait until c.down == 1 200\nwait until a.down == 1 300\nexpect a.burnt 1\nwait 300\n\
                      expect a.tilt > 60\nexpect c.tilt > 60\nexpect b.down 0\nexpect ab.low < 0.2\nexpect bc.low < 0.2\nexpect clips 0";
        assert_eq!(run_script(world, script), 0);
        // and a script is told of posts that are not there
        assert_eq!(run_script(World::new(), "post a 0 0\ncable ab a b"), 2);
    }
}
