//! Shots: what one hits, and what that does of itself.
//!
//! `shoot` follows a line and says what it met first: a solid thing, the skin of a posed character
//! and which part of it, or water. `shot_lands` does what that surface does when struck: a mark or a
//! hole (damage.rs), chips, dust, sparks or leaves, a sound, a push. A game says what things are made
//! of with `set_matter`, and does its own part for those who are hit.

use rapier3d::parry::query::details::closest_points_segment_segment;
use rapier3d::parry::query::{ClosestPoints, RayCast};
use rapier3d::parry::shape::{Segment, Triangle};

use super::*;
use crate::Spray;

/// Metres under water that a round still goes before it stops.
const UNDERWATER: f32 = 1.5;
/// The most that a shot speeds up a loose thing, metres a second.
const SENDS: f32 = 3.0;
/// Kilograms under which a shot throws a thing about, not just nudges it.
const LIGHT: f32 = 12.0;

/// What a thing is made of, as a shot finds it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Matter {
    #[default]
    Wood,
    Stone,
    Earth,
    Metal,
    Glass,
    Crockery,
    Cloth,
    Leaves,
    Flesh,
    Water,
}

impl Matter {
    const ALL: [Matter; 10] = [
        Matter::Wood,
        Matter::Stone,
        Matter::Earth,
        Matter::Metal,
        Matter::Glass,
        Matter::Crockery,
        Matter::Cloth,
        Matter::Leaves,
        Matter::Flesh,
        Matter::Water,
    ];

    pub fn name(self) -> &'static str {
        ["wood", "stone", "earth", "metal", "glass", "crockery", "cloth", "leaves", "flesh", "water"][self as usize]
    }

    pub(super) fn named(name: &str) -> Option<Matter> {
        Matter::ALL.into_iter().find(|m| m.name() == name)
    }
}

/// What a shot met.
#[derive(Clone, Debug)]
pub struct Struck {
    /// The name of the thing, solid or person.
    pub name: String,
    /// For a posed body, the bone whose part was met.
    pub part: String,
    pub at: Vec3,
    pub normal: Vec3,
    /// The way the shot was going, a unit long.
    pub way: Vec3,
    pub far: f32,
    pub matter: Matter,
    /// For water, where the round comes to rest under it.
    pub sunk: Option<Vec3>,
    /// Where it went through bushes and the like on the way.
    pub brushed: Vec<Vec3>,
}

impl World {
    /// What `name` is made of. Without this a posed body is flesh, the ground is earth or stone
    /// where steep, a car is metal, what is drawn as a pane is glass, and all else is wood.
    pub fn set_matter(&mut self, name: &str, matter: Matter) {
        self.harm.matter.insert(name.into(), matter);
    }

    /// The first thing a shot from `from` going `way` meets within `reach` metres. `by` is who fires:
    /// neither they nor what is in anyone's hands is met. It goes through holes shot before, and
    /// through bushes, which `brushed` tells of. It changes nothing: see `shot_lands`.
    pub fn shoot(&self, by: &str, from: Vec3, way: Vec3, reach: f32) -> Option<Struck> {
        let way = way.normalize_or_zero();
        if way == Vec3::ZERO {
            return None;
        }
        let ray = Ray::new(from, way);
        // who has a skin is met by it, not by the capsule or box they walk in
        let skinned: Vec<usize> = (0..self.things.len())
            .filter(|&i| {
                let mesh = &self.meshes[self.things[i].mesh];
                !mesh.parts.is_empty() && !mesh.pulled.is_empty()
            })
            .collect();
        let mut theirs: Vec<RigidBodyHandle> = skinned.iter().map(|&i| self.things[i].body).collect();
        let mut capsules = Vec::new();
        for walker in &self.walkers {
            if walker.name == by || skinned.iter().any(|&i| self.things[i].name == walker.name) {
                theirs.push(walker.body);
                capsules.extend(walker.limbs.iter().copied().chain([walker.collider]));
            }
        }
        let holes = self.holes_in_the_world();
        let mut passed = Vec::new();
        let solid = loop {
            let met = |c: ColliderHandle, co: &Collider| {
                !passed.contains(&c)
                    && !capsules.contains(&c)
                    && co.parent().is_none_or(|b| !theirs.contains(&b))
                    && co.collision_groups().memberships != FIXED | UNSEEN
                    && !car::keep::is_skirt(co)
                    && !self.in_hands(co)
            };
            let filter = QueryFilter::default().exclude_sensors().predicate(&met);
            let queries = self.physics.query_pipeline_with_filter(filter);
            let Some((collider, hit)) = queries.cast_ray_and_get_normal(&ray, reach, true) else { break None };
            let at = from + way * hit.time_of_impact;
            // the hole is in what is drawn, which may lie off the face of what is solid: what
            // counts is how near the shot's line passes its middle
            let through = |&(centre, r): &(Vec3, f32)| centre.distance(at) < r + 0.2 && (centre - at).cross(way).length() < r;
            if holes.iter().any(through) {
                passed.push(collider);
                continue;
            }
            break Some((collider, hit.time_of_impact, hit.normal));
        };
        let mut far = reach;
        let mut found = None;
        if let Some((c, t, normal)) = solid {
            far = t;
            let collider = &self.physics.colliders[c];
            let name = self.names[collider.user_data as usize].clone();
            let at = from + way * t;
            let matter = self.harm.matter.get(&name).copied().unwrap_or_else(|| {
                let pane = |t: &Thing| t.name == name && t.look == Look::Glass;
                if name == "ground" {
                    if normal.y < 0.6 { Matter::Stone } else { Matter::Earth }
                } else if collider.parent().is_some_and(|b| self.is_car(b)) {
                    Matter::Metal
                } else if self.things.iter().any(pane) {
                    Matter::Glass
                } else {
                    Matter::Wood
                }
            });
            let walker = self.walkers.iter().find(|w| w.collider == c || w.limbs.contains(&c));
            let (name, matter) = walker.map_or((name, matter), |w| (w.name.clone(), Matter::Flesh));
            found = Some(Struck { name, part: String::new(), at, normal, way, far: t, matter, sunk: None, brushed: Vec::new() });
        }
        // a car stands on rays, so its wheels are no solid things; and its glass lies inside the box
        // that is solid of it
        if let Some((name, t, normal)) = self.meets_wheel(&ray, far) {
            far = t;
            found = Some(Struck { name, part: "tyre".into(), at: from + way * t, normal, way, far: t, matter: Matter::Cloth, sunk: None, brushed: Vec::new() });
        }
        if let Some(pane) = found.as_ref().and_then(|hit| self.car_glass(hit)) {
            far = (pane.at - from).length();
            found = Some(Struck { far, ..pane });
        }
        // the posed skins
        for i in skinned {
            let thing = &self.things[i];
            if thing.name == by {
                continue;
            }
            if let Some((t, normal, part)) = self.meets_skin(i, from, way, far) {
                far = t;
                let name = thing.name.clone();
                let matter = self.harm.matter.get(&name).copied().unwrap_or(Matter::Flesh);
                found = Some(Struck { name, part, at: from + way * t, normal, way, far: t, matter, sunk: None, brushed: Vec::new() });
            }
        }
        // the water, where it lies over the ground
        if let Some(level) = self.water_level().filter(|&level| from.y > level && way.y < -1e-4) {
            let t = (from.y - level) / -way.y;
            let at = from + way * t;
            if t < far && self.height_at(at.x, at.z).is_some_and(|ground| ground < level - 0.02) {
                far = t;
                let slowed = (way + Vec3::NEG_Y * 0.6).normalize();
                let goes = self.cast(at, slowed, UNDERWATER).map_or(UNDERWATER, |(_, far)| far);
                let sunk = Some(at + slowed * goes);
                found = Some(Struck { name: "water".into(), part: String::new(), at, normal: Vec3::Y, way, far: t, matter: Matter::Water, sunk, brushed: Vec::new() });
            }
        }
        // bushes on the way there
        let mut brushed = Vec::new();
        let mut through = Vec::new();
        while brushed.len() < 4 {
            let thicket = |c: ColliderHandle, co: &Collider| !through.contains(&c) && co.collision_groups().memberships == FIXED | UNSEEN;
            let filter = QueryFilter::default().exclude_sensors().predicate(&thicket);
            let Some((c, t)) = self.physics.cast_ray(&ray, far, true, filter) else { break };
            through.push(c);
            brushed.push(from + way * t);
        }
        match &mut found {
            Some(found) => found.brushed = brushed,
            // leaves alone, and nothing behind them
            None => {
                if let Some(&at) = brushed.first() {
                    let far = at.distance(from);
                    found = Some(Struck { name: "leaves".into(), part: String::new(), at, normal: -way, way, far, matter: Matter::Leaves, sunk: None, brushed });
                }
            }
        }
        found
    }

    /// Where the line first meets the skin of the skinned thing `i`, as it is posed: how far, the way
    /// the skin faces there and the part of the body.
    fn meets_skin(&self, i: usize, from: Vec3, way: Vec3, reach: f32) -> Option<(f32, Vec3, String)> {
        let thing = &self.things[i];
        let mesh = &self.meshes[thing.mesh];
        let model = crate::render::model_of(self, i);
        let bone = |b: usize| thing.bones.get(b).copied().unwrap_or(Mat4::IDENTITY);
        // the capsules say whether it is worth posing the skin
        let line = Segment::new(from, from + way * reach);
        let near = mesh.parts.iter().any(|part| {
            let by = model * bone(part.bone);
            let size = by.x_axis.truncate().length().max(by.y_axis.truncate().length()).max(by.z_axis.truncate().length());
            if size < 1e-4 {
                return false;
            }
            let capsule = Segment::new(by.transform_point3(part.a), by.transform_point3(part.b));
            let there = Pose::IDENTITY;
            matches!(
                closest_points_segment_segment(&there, &line, &capsule, part.radius * size * 2.0 + 0.1),
                ClosestPoints::Intersecting | ClosestPoints::WithinMargin(..)
            )
        });
        if !near {
            return None;
        }
        let posed: Vec<Vec3> = (mesh.vertices.iter().zip(&mesh.pulled))
            .map(|(v, pulled)| {
                let at = Vec3::from_array(v.pos);
                let mut sum = Vec3::ZERO;
                for k in 0..4 {
                    if pulled.weights[k] > 0.0 {
                        sum += bone(usize::from(pulled.bones[k])).transform_point3(at) * pulled.weights[k];
                    }
                }
                model.transform_point3(sum)
            })
            .collect();
        let ray = Ray::new(from, way);
        let mut best = None;
        let mut near = reach;
        for f in mesh.indices.chunks_exact(3) {
            let [a, b, c] = [f[0], f[1], f[2]].map(|i| posed[i as usize]);
            if let Some(t) = Triangle::new(a, b, c).cast_local_ray(&ray, near, false) {
                near = t;
                let normal = (b - a).cross(c - a).normalize_or(-way);
                best = Some((t, if normal.dot(way) > 0.0 { -normal } else { normal }, f[0]));
            }
        }
        let (t, normal, vertex) = best?;
        let part = mesh.parts.iter().find(|p| p.vertices.contains(&vertex)).map_or_else(String::new, |p| p.name.clone());
        Some((t, normal, part))
    }

    /// Do what being struck does to what a shot met: `power` 1 for a pistol, 2 or so for a rifle.
    /// Flesh takes no mark and bleeds nothing here; what a hit does to someone is the game's.
    pub fn shot_lands(&mut self, hit: &Struck, power: f32) {
        self.harm.shots += 1;
        let out = hit.normal.normalize_or(Vec3::Y);
        let at = hit.at;
        for &leaf in &hit.brushed {
            self.scatter("leaves", leaf, hit.way);
        }
        let mut sound = hit.matter.name();
        match hit.matter {
            Matter::Water => {
                self.splash(at, (power * 0.8).min(2.0));
                self.scatter("drops", at, Vec3::Y * (1.5 + power) + hit.way * 0.3);
                if let Some(sunk) = hit.sunk {
                    for k in 1..=4 {
                        self.bubbles(at.lerp(sunk, k as f32 / 4.0), 6, 0.06);
                    }
                }
            }
            Matter::Flesh => self.scatter("fluff", at, out * 0.4),
            Matter::Leaves => {
                self.scatter("leaves", at, hit.way);
                self.scatter("twigs", at, hit.way * 0.5);
            }
            Matter::Wood => {
                if !self.tear_at(hit, power) {
                    self.mark_at(hit, power);
                }
                self.scatter("chips", at, out * 1.6);
                self.scatter("dust", at, out * 0.4);
            }
            Matter::Stone => {
                self.mark_at(hit, power);
                self.scatter("grit", at, out * 1.6 + hit.way.reflect(out) * 0.6);
                self.scatter("dust", at, out * 0.7);
                // one that comes in flat goes off again, singing
                if -hit.way.dot(out) < 0.5 {
                    self.scatter("sparks", at, hit.way.reflect(out) * 6.0);
                    sound = "ricochet";
                }
            }
            Matter::Earth => {
                self.mark_at(hit, power);
                self.scatter("soil", at, out * 1.8);
                self.scatter("dust", at, out * 0.7);
            }
            Matter::Metal => {
                self.mark_at(hit, power);
                self.scatter("sparks", at, out * 2.0 + hit.way.reflect(out) * 2.0);
            }
            Matter::Glass => {
                self.scatter("shards", at, hit.way * 0.8);
                sound = if self.pane_at(hit, power) { "glass_break" } else { "glass" };
            }
            Matter::Crockery => {
                self.scatter("crock", at, hit.way);
                self.scatter("dust", at, out * 0.3);
                self.break_thing(&hit.name, hit.matter, at);
            }
            Matter::Cloth => {
                self.mark_at(hit, power);
                self.scatter("fluff", at, out * 0.6);
            }
        }
        let sound = format!("hit_{sound}");
        if self.sounds.known.contains_key(&sound) {
            self.play(&sound, at, 1.0);
        }
        // what is loose is shoved, and what is light (a chair, a cup) is sent over; a door only stirs
        let body = self.things.iter().find(|t| t.name == hit.name).map(|t| t.body);
        if let Some(body) = body.and_then(|b| self.physics.bodies.get_mut(b)).filter(|b| b.is_dynamic()) {
            let light = if body.mass() < LIGHT { body.mass() } else { 1.0 };
            let push = (power * 0.9 * light).min(SENDS * body.mass());
            body.apply_impulse_at_point(hit.way * push, at, true);
        }
        if hit.matter != Matter::Flesh {
            *self.hands.struck.entry(hit.name.clone()).or_default() += 1;
        }
    }

    /// The flash, smoke and light of a gun going off at `at`, pointing `way`.
    pub fn muzzle_flash(&mut self, at: Vec3, way: Vec3) {
        let way = way.normalize_or_zero();
        self.scatter("flash", at, way * 4.0);
        self.scatter("smoke", at, way * 0.7);
        if let Some((_, was)) = self.harm.flash.replace((self.frame, at)) {
            self.lamps.retain(|l| l.at != was);
        }
        let round = Vec3::splat(5.0);
        self.lamps.push(Lamp { at, color: [7.0, 4.2, 1.6], reach: 5.0, room: [at - round, at + round], sky: 1.0 });
    }

    /// Let go one of the kinds of bits a shot throws up: `chips`, `grit`, `soil`, `dust`, `sparks`,
    /// `shards`, `crock`, `drops`, `leaves`, `twigs`, `fluff`, `smoke`, `flash` or `birds`, from `from`
    /// and thrown `way` metres a second.
    pub fn scatter(&mut self, kind: &str, from: Vec3, way: Vec3) {
        let name = format!("shot_{kind}");
        if !self.sprays.iter().any(|s| s.name == name) {
            // (colour, how much longer than wide, how flat, how many, half width, spread, fall, seconds)
            let bit = |color, long: f32, flat: f32, count, size: f32, spread: f32, fall, life| {
                let mesh = Mesh::cuboid(Vec3::new(1.0, long, flat), color);
                let spray = Spray { from: Vec3::ZERO, mouth: 0.02, way: Vec3::ZERO, spread: Vec3::splat(spread), fall, life, count, size: [size; 2], thick: 0.0 };
                (mesh, Look::Plain, spray)
            };
            let puff = |color, count, size: [f32; 2], spread: f32, fall, life, thick| {
                let spray = Spray { from: Vec3::ZERO, mouth: 0.02, way: Vec3::ZERO, spread: Vec3::splat(spread), fall, life, count, size, thick };
                (Mesh::sheet(color), Look::Smoke, spray)
            };
            let (mesh, look, spray) = match kind {
                "chips" => {
                    let (mut mesh, look, spray) = bit([0.62, 0.45, 0.24], 5.0, 0.35, 16, 0.006, 1.4, 9.8, 1.6);
                    // split wood comes to a point, askew
                    taper(&mut mesh, |p| p.y > 0.0, |p| Vec3::new(p.x * 0.1 + 0.6, p.y, p.z));
                    (mesh, look, spray)
                }
                "grit" => bit([0.34, 0.33, 0.31], 1.4, 0.8, 14, 0.007, 1.5, 9.8, 1.3),
                "soil" => bit([0.2, 0.13, 0.07], 1.2, 1.0, 16, 0.012, 1.1, 9.8, 1.2),
                "dust" => puff([0.55, 0.5, 0.42], 5, [0.02, 0.12], 0.3, -0.12, 1.1, 0.45),
                "sparks" => bit([9.0, 5.0, 1.0], 7.0, 1.0, 14, 0.0025, 2.6, 6.0, 0.5),
                "shards" => bit([0.75, 0.9, 0.95], 2.2, 0.15, 26, 0.011, 1.3, 9.8, 1.8),
                "crock" => bit([0.86, 0.84, 0.78], 1.3, 0.25, 18, 0.015, 1.5, 9.8, 1.6),
                "drops" => bit([0.8, 0.9, 1.0], 4.0, 1.0, 50, 0.008, 0.8, 9.8, 1.1),
                "leaves" => bit([0.17, 0.33, 0.08], 1.6, 0.12, 26, 0.026, 0.9, 1.1, 3.5),
                "twigs" => bit([0.26, 0.17, 0.09], 11.0, 1.0, 8, 0.006, 0.6, 5.0, 2.2),
                "fluff" => puff([0.7, 0.66, 0.6], 4, [0.015, 0.08], 0.25, 0.3, 0.6, 0.6),
                "smoke" => puff([0.74, 0.74, 0.76], 8, [0.015, 0.16], 0.12, -0.3, 1.6, 0.35),
                "flash" => {
                    let (mut mesh, look, spray) = bit([10.0, 4.5, 0.8], 5.0, 1.0, 9, 0.011, 1.2, 0.0, 0.08);
                    // tongues of flame, not sticks
                    taper(&mut mesh, |p| p.y > 0.0, |p| Vec3::new(p.x * 0.05, p.y, p.z * 0.05));
                    (mesh, look, spray)
                }
                "birds" => {
                    let (mut mesh, look, spray) = bit([0.04, 0.04, 0.05], 2.2, 0.5, 14, 0.035, 2.2, -0.5, 4.0);
                    // a body to a point at both ends, and two wings to a point, swept back from it
                    taper(&mut mesh, |_| true, |p| Vec3::new(p.x * if p.y > 0.0 { 0.15 } else { 0.4 }, p.y, p.z));
                    for side in [-1.0, 1.0] {
                        let mut wing = Mesh::cuboid(Vec3::new(2.4, 0.9, 0.1), [0.05, 0.05, 0.06]);
                        taper(&mut wing, |p| p.x * side > 0.0, |p| Vec3::new(p.x, p.y * 0.08 - 0.5, p.z));
                        let turned = Pose::from_parts(Vec3::new(side * 2.6, -0.7, 0.0), Quat::from_rotation_z(side * -0.45));
                        mesh = mesh.with(wing, turned);
                    }
                    (mesh, look, spray)
                }
                _ => return self.mistake(format!("scatter: there is no kind {kind}")),
            };
            let mesh = self.add_mesh(mesh);
            self.add_burst(&name, mesh, look, spray);
        }
        self.burst(&name, from, way);
    }
}

/// Move the corners of a plain solid for which `which` holds to where `to` puts them.
fn taper(mesh: &mut Mesh, which: impl Fn(Vec3) -> bool, to: impl Fn(Vec3) -> Vec3) {
    for v in &mut mesh.vertices {
        let p = Vec3::from_array(v.pos);
        if which(p) {
            v.pos = to(p).to_array();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_script;

    /// A post, a china jug on a box and a pool, with a shooter at the middle.
    fn range() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(32, 2.0, |x, _| if x < -6.0 { -3.0 } else { 0.0 }));
        world.add_water(-1.0, 32.0);
        world.add_box("post", Vec3::new(0.0, 1.0, 4.0), Vec3::new(0.2, 1.0, 0.2), [0.4; 3], false);
        world.add_box("jug", Vec3::new(2.0, 1.0, 4.0), Vec3::splat(0.15), [0.8; 3], false);
        world.set_matter("jug", Matter::Crockery);
        world.add_thicket("bush", SharedShape::ball(0.5), Pose::from_translation(Vec3::new(0.0, 1.5, 2.0)));
        world.add_walker("bob", Vec3::new(-2.0, 0.0, 4.0), 0.0);
        world.add_player(Vec3::ZERO, 0.0);
        world
    }

    #[test]
    fn a_posed_body_is_met_on_its_skin_and_the_part_is_named() {
        let mut world = range();
        let (bones, skin) = crate::body::tests::rig();
        let mut mesh = Mesh::new(skin.rest.clone(), skin.faces.clone(), None);
        mesh.parts = crate::body::fit(&bones, &skin.rest, &skin.pulls);
        mesh.pulled = skin.pulls.iter().map(|&(b, weights)| Pulled { bones: b.map(|b| b as u16), weights, hair: 0.0 }).collect();
        let mesh = world.add_mesh(mesh);
        world.add_static("anna", mesh, Mat4::from_translation(Vec3::new(5.0, 0.0, 4.0)), None);
        // the arm let down by the side from the shoulder
        let at = Mat4::from_translation(bones[1].rest);
        let down = at * Mat4::from_rotation_z((-90f32).to_radians()) * at.inverse();
        world.set_bones("anna", vec![Mat4::IDENTITY, down, down, down, down]);
        world.on_step(|w| {
            let from = Vec3::new(5.0, 1.2, 0.0);
            let part = |w: &World, x: f32, y: f32| {
                let hit = w.shoot("player", from, Vec3::new(x, y, 4.0) - from, 50.0);
                hit.filter(|h| h.name == "anna" && h.matter == Matter::Flesh).map(|h| h.part)
            };
            let chest = part(w, 5.0, 1.2).is_some_and(|p| p.ends_with("Spine"));
            w.report("chest", f32::from(u8::from(chest)));
            let arm = part(w, 5.16, 1.0).is_some_and(|p| p.ends_with("ForeArm"));
            w.report("arm", f32::from(u8::from(arm)));
            // where the arm was as the model was made there is now nothing
            w.report("air", f32::from(u8::from(part(w, 5.6, 1.4).is_none())));
        });
        assert_eq!(run_script(world, "wait 5\nexpect chest 1\nexpect arm 1\nexpect air 1"), 0);
    }

    #[test]
    fn a_script_aims_over_the_shoulder_and_what_is_in_the_middle_is_shot() {
        let mut world = range();
        // your back to a wall: the camera over the shoulder does not rise off your line
        world.add_solid("behind", SharedShape::cuboid(2.0, 3.0, 0.1), Pose::from_translation(Vec3::new(0.0, 1.5, -0.6)));
        world.on_step(|w| {
            w.camera.aside = 0.5;
            if w.pressed("MouseLeft") {
                let (eye, way) = w.aim();
                let jug = w.shoot("player", eye, way, 50.0).is_some_and(|hit| hit.name == "jug");
                w.report("jug", f32::from(u8::from(jug)));
                w.muzzle_flash(Vec3::new(0.3, 1.4, 0.3), way);
                w.report("lamps", w.lamps.len() as f32);
            }
            if w.frame == 50 {
                w.report("out", w.lamps.len() as f32);
            }
        });
        let script = "wait 10\naim 2.0 1.0 3.85\nwait 30\nMouseLeft 1\nwait 1\nexpect jug 1\nexpect lamps 1\n\
                      expect shot_flash.drops > 1\nwait 45\nexpect out 0";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn a_shot_says_what_it_met_and_each_matter_answers() {
        let mut world = range();
        world.on_step(|w| {
            if w.frame != 40 {
                return;
            }
            let from = Vec3::new(0.0, 1.5, 0.0);
            let shot = |w: &World, at: Vec3| w.shoot("player", from, at - from, 80.0);
            let post = shot(w, Vec3::new(0.0, 1.5, 4.0)).expect("the post");
            w.report("post", f32::from(u8::from(post.name == "post" && post.matter == Matter::Wood && (post.at.z - 3.8).abs() < 0.01)));
            w.report("brushed", post.brushed.len() as f32);
            w.shot_lands(&post, 1.0);
            let bob = shot(w, Vec3::new(-2.0, 1.0, 4.0)).expect("bob");
            w.report("bob", f32::from(u8::from(bob.name == "bob" && bob.matter == Matter::Flesh)));
            let pool = shot(w, Vec3::new(-11.0, -1.0, 3.0)).expect("the pool");
            w.report("pool", f32::from(u8::from(pool.matter == Matter::Water && pool.sunk.is_some_and(|s| s.y < -1.3))));
            w.shot_lands(&pool, 1.0);
            let jug = shot(w, Vec3::new(2.0, 1.05, 4.0)).expect("the jug");
            w.shot_lands(&jug, 1.0);
            let stool = shot(w, Vec3::new(4.0, 0.3, 4.0)).expect("the stool");
            w.shot_lands(&stool, 2.0);
        });
        world.add_box("stool", Vec3::new(4.0, 0.2, 4.0), Vec3::splat(0.2), [0.5; 3], true);
        let script = "wait 90\nexpect stool.z > 4.15\nexpect post 1\nexpect brushed 1\nexpect bob 1\nexpect pool 1\nexpect marks 2\n\
                      expect post.struck 1\nexpect broken 1\nexpect shot_crock.drops > 5\nexpect shot_drops.drops > 20\nexpect shot_chips.drops > 5";
        assert_eq!(run_script(world, script), 0);
    }
}
