//! What a scripted run watches for besides clips: something drawn through somebody, somebody on
//! their way somewhere who gets no nearer, and somebody upright on a face too steep for that: not
//! on hands and feet, or said to be and drawn standing; a player who cannot get out of a spot; and what
//! has gone through the ground. Only `--run` pays for it.

use std::collections::{BTreeSet, HashMap};

use rapier3d::glamx::{Mat4, Vec3};
use rapier3d::parry::query::intersection_test;
use rapier3d::parry::shape::{Capsule, TriMesh};
use rapier3d::prelude::Pose;

use crate::render::model_of;
use crate::{Look, World};

/// The body as `through` measures it: this far round the middle, from this far over the feet to the
/// top of the head.
const CORE: f32 = 0.18;
const FROM: f32 = 0.6;
const TO: f32 = 1.75;
/// The share of a limb's radius that counts for one held in a pose: a hand may rest on a table.
const HELD: f32 = 0.6;
/// Frames between looks for what is through somebody.
const EVERY: u64 = 3;
/// A walker with somewhere to go has so many seconds to get so much nearer to it, unless they are
/// on their way round something, going so far from where they were; but not for longer than `LOST`.
const PATIENCE: f32 = 8.0;
const NEARER: f32 = 0.25;
const ROAM: f32 = 2.0;
const LOST: f32 = 45.0;
/// Ground steeper than this, in degrees, is not stood upright on: whoever is, for this many
/// seconds, is told.
const STEEP: f32 = 42.0;
const UPRIGHT: f32 = 0.5;
/// A player who has tried this many frames each way of the four and is still this near is trapped.
const TRIED: u32 = 60;
const SPOT: f32 = 0.6;
/// Metres under the ground at which a thing has fallen through it.
const UNDER: f32 = 1.0;
/// Scenery is filed by squares of ground of this side.
const CELL: f32 = 4.0;

/// A mesh as it is measured: its box, and its triangles once something is near it.
struct Shape {
    revision: u32,
    low: Vec3,
    high: Vec3,
    triangles: Option<Option<TriMesh>>,
}

/// How one walker is getting on towards `to`: the nearest they have come and when, and where they
/// were when last seen to be going anywhere.
struct Going {
    to: Vec3,
    best: f32,
    nearer: u64,
    from: Vec3,
    moved: u64,
}

#[derive(Default)]
pub(crate) struct Watch {
    shapes: HashMap<usize, Shape>,
    /// Which (batch, instance) reach into each square, and how many batches and changes there were.
    scenery: HashMap<(i32, i32), Vec<(usize, usize)>>,
    filed: (usize, u64),
    going: HashMap<String, Going>,
    /// Since which frame each walker has been upright on a steep face.
    upright: HashMap<String, u64>,
    /// Where the player was when they last got anywhere, and the frames they have tried since, by way.
    spot: Vec3,
    tried: [u32; 4],
    told: BTreeSet<(&'static str, String, String)>,
}

/// A warning to tell: its kind and the rest of its line.
pub(crate) type Warning = (&'static str, String);

impl Watch {
    pub(crate) fn step(&mut self, world: &World) -> Vec<Warning> {
        let mut out = Vec::new();
        if world.paused {
            self.going.clear();
            self.upright.clear();
            self.tried = [0; 4];
            return out;
        }
        if world.crowded && self.told.insert(("posed", String::new(), String::new())) {
            let posed: usize = world.things.iter().map(|t| t.bones.len()).sum();
            out.push(("posed", format!("bones={posed} limit={}", crate::render::POSABLE)));
        }
        self.stuck(world, &mut out);
        self.upright(world, &mut out);
        self.trapped(world, &mut out);
        self.fell(world, &mut out);
        if world.frame % EVERY == 0 {
            self.through(world, &mut out);
        }
        out
    }

    fn stuck(&mut self, world: &World, out: &mut Vec<Warning>) {
        let people = world.people();
        for person in &people {
            let Some(to) = person.to else {
                self.going.remove(person.name);
                continue;
            };
            let far = Vec3::new(to.x - person.feet.x, 0.0, to.z - person.feet.z).length();
            let new = || Going { to, best: far, nearer: world.frame, from: person.feet, moved: world.frame };
            let held = self.going.entry(person.name.into()).or_insert_with(new);
            if held.to.distance(to) > 0.5 || far < 0.3 || far <= held.best - NEARER {
                *held = new();
            } else if person.feet.distance(held.from) > ROAM {
                (held.from, held.moved) = (person.feet, world.frame);
            }
            let ago = |frame: u64| (world.frame - frame) as f32 * crate::DT;
            if ago(held.moved) > PATIENCE || ago(held.nearer) > LOST {
                let seconds = if ago(held.moved) > PATIENCE { PATIENCE } else { LOST };
                (held.nearer, held.moved) = (world.frame, world.frame);
                let goal = format!("{:.0},{:.0}", to.x, to.z);
                if !self.told.insert(("stuck", person.name.into(), goal)) {
                    continue;
                }
                let others = people.iter().filter(|o| o.name != person.name && o.feet.distance(person.feet) < 1.5);
                let loose = world.loose_near(person.feet, 1.2);
                let near: Vec<&str> = others.map(|o| o.name).chain(loose).collect();
                let at = person.feet;
                out.push(("stuck", format!(
                    "a={} at={:.1},{:.1},{:.1} to={:.1},{:.1} near={} seconds={seconds:.0}",
                    person.name, at.x, at.y, at.z, to.x, to.z,
                    if near.is_empty() { "nothing".into() } else { near.join(",") },
                )));
            }
        }
    }

    fn upright(&mut self, world: &World, out: &mut Vec<Warning>) {
        for person in world.people() {
            let feet = person.feet;
            let normal = world.normal_at(feet.x, feet.z);
            let level = normal.y;
            let slope = level.acos().to_degrees();
            // a round body rests this far over the middle of a slope
            let rests = 0.3 * (1.0 / level.max(0.2) - 1.0) + 0.2;
            let stands = world.height_at(feet.x, feet.z).is_some_and(|ground| feet.y - ground < rests);
            // one on hands and feet has some of the body they were posed as on the face above them,
            // further up it than a toe or a knee gets
            let up = (Vec3::Y - normal * normal.y).normalize_or_zero();
            let touches = person.limbs.iter().flat_map(|&(a, b, r)| [(a, r), (b, r)]).any(|(p, r)| {
                let off = |ground: f32| (p.y - ground) * level - r;
                (p - feet).dot(up) > 0.35 && world.height_at(p.x, p.z).is_some_and(|ground| off(ground) < 0.08)
            });
            let on_all_fours = person.climbing && (person.limbs.is_empty() || touches);
            if person.held || person.swimming || on_all_fours || !stands || slope <= STEEP {
                self.upright.remove(person.name);
                continue;
            }
            let since = *self.upright.entry(person.name.into()).or_insert(world.frame);
            // once for a walker and a stretch of hillside
            let place = format!("{:.0},{:.0}", feet.x / 8.0, feet.z / 8.0);
            if ((world.frame - since) as f32) * crate::DT < UPRIGHT
                || world.allowed("upright", person.name)
                || !self.told.insert(("upright", person.name.into(), place))
            {
                continue;
            }
            out.push(("upright", format!("a={} at={:.1},{:.1},{:.1} slope={slope:.0}", person.name, feet.x, feet.y, feet.z)));
        }
    }

    fn trapped(&mut self, world: &World, out: &mut Vec<Warning>) {
        let Some(player) = world.people().into_iter().find(|p| p.name == "player") else { return };
        let feet = player.feet;
        // on hands and feet one goes slowly, and in somebody's arms not at all
        if player.held || player.climbing || feet.distance(self.spot) > SPOT {
            (self.spot, self.tried) = (feet, [0; 4]);
            return;
        }
        if world.wish.length() < 0.5 {
            return;
        }
        let quarter = (world.wish.x.atan2(world.wish.z) / std::f32::consts::FRAC_PI_2).round().rem_euclid(4.0);
        self.tried[quarter as usize] += 1;
        if self.tried.iter().all(|&frames| frames >= TRIED) {
            self.tried = [0; 4];
            let place = format!("{:.0},{:.0}", feet.x, feet.z);
            if self.told.insert(("trapped", String::new(), place)) {
                out.push(("trapped", format!("a=player at={:.1},{:.1},{:.1}", feet.x, feet.y, feet.z)));
            }
        }
    }

    fn fell(&mut self, world: &World, out: &mut Vec<Warning>) {
        for thing in &world.things {
            let body = &world.physics.bodies[thing.body];
            if body.is_fixed() {
                continue;
            }
            let at = body.translation();
            let ground = world.height_at(at.x, at.z);
            let under = !at.is_finite() || ground.is_some_and(|ground| at.y < ground - UNDER) || (ground.is_none() && at.y < -50.0);
            if under && !world.allowed("fell", &thing.name) && self.told.insert(("fell", thing.name.clone(), String::new())) {
                out.push(("fell", format!("a={} at={:.1},{:.1},{:.1}", thing.name, at.x, at.y, at.z)));
            }
        }
    }

    fn shape(&mut self, world: &World, mesh: usize) -> &mut Shape {
        let source = &world.meshes[mesh];
        let fresh = || {
            let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
            for v in &source.vertices {
                low = low.min(Vec3::from_array(v.pos));
                high = high.max(Vec3::from_array(v.pos));
            }
            Shape { revision: source.revision, low, high, triangles: None }
        };
        let shape = self.shapes.entry(mesh).or_insert_with(fresh);
        if shape.revision != source.revision {
            *shape = fresh();
        }
        shape
    }

    /// Whether any triangle of the mesh, drawn at `model`, passes into one of the capsules.
    fn meets(&mut self, world: &World, mesh: usize, model: Mat4, body: &[(Vec3, Vec3, f32)]) -> bool {
        let scale = [model.x_axis, model.y_axis, model.z_axis].map(|a| a.truncate().length());
        let widest = scale[0].max(scale[1]).max(scale[2]);
        // put away
        if scale[0].min(scale[1]).min(scale[2]) < 1e-4 {
            return false;
        }
        let into = model.inverse();
        let shape = self.shape(world, mesh);
        for &(a, b, radius) in body {
            let (a, b, radius) = (into.transform_point3(a), into.transform_point3(b), radius / widest);
            if (a.min(b) - radius).cmpgt(shape.high).any() || (a.max(b) + radius).cmplt(shape.low).any() {
                continue;
            }
            let triangles = shape.triangles.get_or_insert_with(|| {
                let source = &world.meshes[mesh];
                let points = source.vertices.iter().map(|v| Vec3::from_array(v.pos)).collect();
                let faces = source.indices.chunks_exact(3).map(|f| [f[0], f[1], f[2]]).collect();
                TriMesh::new(points, faces).ok()
            });
            let Some(triangles) = triangles else { return false };
            let limb = Capsule::new(a, b, radius);
            if intersection_test(&Pose::IDENTITY, triangles, &Pose::IDENTITY, &limb).is_ok_and(|hit| hit.intersecting) {
                return true;
            }
        }
        false
    }

    /// The box a drawn mesh takes up in the world.
    fn takes_up(&mut self, world: &World, mesh: usize, model: Mat4) -> (Vec3, Vec3) {
        let shape = self.shape(world, mesh);
        let (middle, half) = ((shape.low + shape.high) * 0.5, (shape.high - shape.low) * 0.5);
        let at = model.transform_point3(middle);
        let reach = model.x_axis.truncate().abs() * half.x
            + model.y_axis.truncate().abs() * half.y
            + model.z_axis.truncate().abs() * half.z;
        (at - reach, at + reach)
    }

    fn through(&mut self, world: &World, out: &mut Vec<Warning>) {
        let now = (world.batches.len(), world.scenery.version);
        if self.filed != now {
            self.filed = now;
            self.scenery.clear();
            for (b, batch) in world.batches.iter().enumerate() {
                if world.gives_way(&batch.name, batch.look) || batch.look == Look::Glass {
                    continue;
                }
                let Some(&(mesh, _)) = batch.levels.first() else { continue };
                for (i, &model) in batch.instances.iter().enumerate() {
                    let (low, high) = self.takes_up(world, mesh, model);
                    let square = |v: f32| (v / CELL).floor() as i32;
                    for x in square(low.x)..=square(high.x) {
                        for z in square(low.z)..=square(high.z) {
                            self.scenery.entry((x, z)).or_default().push((b, i));
                        }
                    }
                }
            }
        }
        for person in world.people() {
            let body: Vec<_> = if person.held || !person.limbs.is_empty() {
                person.limbs.iter().map(|&(a, b, r)| (a, b, r * HELD)).collect()
            } else {
                vec![(person.feet + Vec3::Y * (FROM + CORE), person.feet + Vec3::Y * (TO - CORE), CORE)]
            };
            let low = body.iter().map(|&(a, b, r)| a.min(b) - r).fold(Vec3::MAX, Vec3::min);
            let high = body.iter().map(|&(a, b, r)| a.max(b) + r).fold(Vec3::MIN, Vec3::max);
            let apart = |(from, to): (Vec3, Vec3)| low.cmpgt(to).any() || high.cmplt(from).any();
            let mut found = Vec::new();
            for (i, thing) in world.things.iter().enumerate() {
                if matches!(thing.look, Look::Ground | Look::Water | Look::Glass)
                    || world.gives_way(&thing.name, thing.look)
                    || world.is_person(thing.body)
                {
                    continue;
                }
                let model = model_of(world, i);
                if !apart(self.takes_up(world, thing.mesh, model)) && self.meets(world, thing.mesh, model, &body) {
                    found.push(thing.name.as_str());
                }
            }
            let square = |v: f32| (v / CELL).floor() as i32;
            let mut near = BTreeSet::new();
            for x in square(low.x)..=square(high.x) {
                for z in square(low.z)..=square(high.z) {
                    near.extend(self.scenery.get(&(x, z)).into_iter().flatten().copied());
                }
            }
            for (b, i) in near {
                let batch = &world.batches[b];
                let (mesh, model) = (batch.levels[0].0, batch.instances[i]);
                if !apart(self.takes_up(world, mesh, model)) && self.meets(world, mesh, model, &body) {
                    found.push(batch.name.as_str());
                }
            }
            for name in found {
                if world.allowed("through", name) || !self.told.insert(("through", person.name.into(), name.into())) {
                    continue;
                }
                let at = person.feet;
                out.push(("through", format!("a={} b={name} at={:.1},{:.1},{:.1}", person.name, at.x, at.y, at.z)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Batch, ColliderBuilder, Mesh, SharedShape, Steer, Terrain, run_script};

    fn flat() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(16, 2.0, |_, _| 0.0));
        world
    }

    /// A shelf of leaves or wood at head height, drawn and not solid, three metres ahead.
    fn shelf(look: Look) -> World {
        let mut world = flat();
        let mesh = world.add_mesh(Mesh::cuboid(Vec3::new(1.0, 0.02, 0.3), [1.0; 3]));
        let at = Mat4::from_translation(Vec3::new(0.0, 1.55, 3.0));
        world.add_batch(Batch { name: "bough".into(), levels: vec![(mesh, 100.0)], instances: vec![at], look, shadows: false });
        world.add_player(Vec3::ZERO, 0.0);
        world
    }

    #[test]
    fn a_thing_through_somebody_is_told_unless_it_gives_way() {
        let script = "wait 10\nexpect warnings.through 0\nforward 120\nexpect warnings.through 1\nexpect clips 0";
        assert_eq!(run_script(shelf(Look::Plain), script), 0);
        // leaves bend, and so may anything the game says does, or is meant to be walked through
        let script = "wait 10\nforward 120\nexpect warnings 0";
        assert_eq!(run_script(shelf(Look::Foliage), script), 0);
        let mut world = shelf(Look::Plain);
        world.bends("bough");
        assert_eq!(run_script(world, script), 0);
        let mut world = shelf(Look::Plain);
        world.allow("through", "bough");
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn a_thing_with_no_shape_counts_and_one_put_away_does_not() {
        let mut world = flat();
        let mesh = world.add_mesh(Mesh::cuboid(Vec3::splat(0.1), [1.0; 3]));
        world.add_static("rag", mesh, Mat4::from_translation(Vec3::new(0.0, 1.2, 0.0)), None);
        world.add_static("away", mesh, Mat4::from_scale(Vec3::ZERO), None);
        world.add_player(Vec3::ZERO, 0.0);
        assert_eq!(run_script(world, "wait 10\nexpect warnings 1\nexpect warnings.through 1"), 0);
    }

    #[test]
    fn one_upright_on_a_steep_face_is_told() {
        // a face of 55 degrees, and someone put on it who is drawn standing: said to be on hands
        // and feet, but no part of them touches the face above their feet
        let face = || {
            let mut world = World::new();
            world.set_terrain(Terrain::from_fn(32, 1.0, |_, z| (z * 1.43).clamp(-20.0, 20.0)));
            world.add_player(Vec3::new(0.0, 0.5, 0.0), 0.0);
            world
        };
        let posed = |reach: Vec3| {
            let mut world = face();
            world.on_step(move |w| {
                let at = w.walker_motion("player").expect("the player").feet;
                w.set_limbs("player", &[(at + Vec3::Y, at + reach, 0.06)]);
            });
            world
        };
        assert_eq!(run_script(face(), "wait 90\nexpect climbing 1\nexpect warnings 0"), 0);
        assert_eq!(run_script(posed(Vec3::new(0.0, 0.93, 0.6)), "wait 90\nexpect warnings 0"), 0);
        assert_eq!(run_script(posed(Vec3::Y * 1.7), "wait 90\nexpect warnings.upright 1"), 0);
        // past what can be held, one is left standing, and told
        let mut wall = World::new();
        wall.set_terrain(Terrain::from_fn(32, 0.25, |_, z| (z * 8.0).clamp(-20.0, 20.0)));
        wall.add_player(Vec3::new(0.0, 1.5, 0.0), 0.0);
        assert_eq!(run_script(wall, "wait 40\nexpect climbing 0"), 0);
    }

    #[test]
    fn a_walker_who_gets_no_nearer_is_told() {
        let mut world = flat();
        world.add_box("wall", Vec3::new(0.0, 1.0, 2.0), Vec3::new(3.0, 1.0, 0.2), [1.0; 3], false);
        world.add_walker("anna", Vec3::ZERO, 0.0);
        world.add_walker("bo", Vec3::new(5.0, 0.0, 0.0), 0.0);
        // anna walks into the wall on her way to what is past it; bo only stands; cy goes the long way
        // round, getting no nearer for a long while but getting along
        world.add_walker("cy", Vec3::new(-6.0, 0.0, -6.0), 0.0);
        let to = |z| Some(Vec3::new(0.0, 0.0, z));
        world.on_step(move |w| {
            w.steer("anna", Steer { go: Vec3::Z, to: to(4.0), ..Default::default() });
            w.steer("cy", Steer { go: Vec3::X * 0.3, to: Some(Vec3::new(-6.0, 0.0, 9.0)), ..Default::default() });
        });
        let script = "wait 400\nexpect warnings.stuck 0\nwait 200\nexpect warnings.stuck 1\nwait 600\nexpect warnings 1";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn a_player_who_cannot_get_out_is_told_and_one_in_a_corner_is_not() {
        let walls = |sides: usize| {
            let mut world = flat();
            for (i, (x, z)) in [(0.0, 0.75), (0.75, 0.0), (0.0, -0.75), (-0.75, 0.0)].into_iter().take(sides).enumerate() {
                let half = if x == 0.0 { Vec3::new(1.0, 1.5, 0.2) } else { Vec3::new(0.2, 1.5, 0.5) };
                world.add_box(&format!("wall{i}"), Vec3::new(x, 1.5, z), half, [1.0; 3], false);
            }
            world.add_player(Vec3::ZERO, 0.0);
            world
        };
        let every_way = "wait 10\nforward 70\nright 70\nback 70\nleft 70\nforward 70\n";
        assert_eq!(run_script(walls(4), &format!("{every_way}expect warnings.trapped 1\nexpect warnings 1")), 0);
        assert_eq!(run_script(walls(3), &format!("{every_way}expect warnings 0")), 0);
        // standing still is not being shut in
        assert_eq!(run_script(walls(4), "wait 600\nforward 200\nexpect warnings 0"), 0);
    }

    #[test]
    fn what_is_under_the_ground_is_told() {
        let mut world = flat();
        world.add_box("crate", Vec3::new(0.0, -3.0, 0.0), Vec3::splat(0.3), [1.0; 3], true);
        world.add_box("buried", Vec3::new(4.0, -3.0, 0.0), Vec3::splat(0.3), [1.0; 3], false);
        world.add_box("anchor", Vec3::new(-4.0, -3.0, 0.0), Vec3::splat(0.3), [1.0; 3], true);
        world.allow("fell", "anchor");
        assert_eq!(run_script(world, "wait 30\nexpect warnings.fell 1"), 0);
    }

    #[test]
    fn a_solid_that_only_walkers_meet() {
        let mut world = flat();
        world.add_thicket("bush", SharedShape::cylinder(1.0, 0.4), Pose::from_translation(Vec3::new(0.0, 1.0, -2.0)));
        world.add_player(Vec3::ZERO, 0.0);
        // a loose thing dropped on it goes in, down to the ground
        world.add_loose("log", Pose::from_translation(Vec3::new(0.0, 3.0, -2.0)), ColliderBuilder::ball(0.2), [0.0, 0.0]);
        for _ in 0..90 {
            world.step(&crate::Input::default());
        }
        assert!(world.thing_pose("log").unwrap().translation.y < 0.3);
        let (eye, target) = world.camera();
        assert!(eye.distance(target) > 4.0, "the camera sees through it: {eye} {target}");
        // walking backwards into it stops against it
        assert_eq!(run_script(world, "back 200\nexpect z > -1.4\nexpect z < -1.2\nexpect clips 0"), 0);
    }
}
