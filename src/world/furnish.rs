//! Drawers and cupboards: things that open, and keep what is put in them.
//!
//! `add_furniture` makes a piece from a model whose parts are named: those called `drawer` slide
//! out, those called `door` swing, the rest stays put. `add_drawer` and `add_cupboard` make one of
//! either from a mesh. What somebody holds is put in with `put_in` and taken out with `take_out`;
//! it rides with its drawer, and `containers_state` is all of it for a saved game.

use super::*;
use crate::assets::Part;

/// How much of its depth a drawer slides out, and the seconds that takes.
const OUT: f32 = 0.75;
const SLIDE: f32 = 0.45;
/// How wide a cupboard door swings, radians, and what it weighs.
const WIDE: f32 = 1.9;
const DOOR_MASS: f32 = 3.0;

pub(super) struct Store {
    name: String,
    /// Where the drawer, or the hinge of the door, is when shut: +Z is the front.
    shut: Pose,
    /// A drawer's body; none for a cupboard, whose door is the thing of its name.
    drawer: Option<RigidBodyHandle>,
    /// How far a drawer slides, how much of that it is out, and whether it is to be.
    travel: f32,
    out: f32,
    open: bool,
    /// Whether it is on its way to being so.
    moving: bool,
    /// The room inside, from `shut`: the middle of its floor, and half its width and depth with its
    /// whole height.
    floor: Vec3,
    half: Vec3,
    /// What is in it, and where from where it is now.
    pub(super) kept: Vec<(String, Pose)>,
}

/// The lowest and highest corners of a mesh.
fn corners(mesh: &Mesh) -> (Vec3, Vec3) {
    let points = mesh.vertices.iter().map(|v| Vec3::from_array(v.pos));
    points.fold((Vec3::MAX, Vec3::MIN), |(low, high), p| (low.min(p), high.max(p)))
}

/// The floor inside a drawer: the height below its middle that most of it lies level at, and how far
/// that floor reaches.
fn floor_of(mesh: &Mesh) -> (Vec3, Vec3) {
    let (low, high) = corners(mesh);
    let mut levels: BTreeMap<i32, (f32, Vec3, Vec3)> = BTreeMap::new();
    for face in mesh.indices.chunks_exact(3) {
        let [a, b, c] = [face[0], face[1], face[2]].map(|i| Vec3::from_array(mesh.vertices[i as usize].pos));
        let across = (b - a).cross(c - a);
        let height = (a.y + b.y + c.y) / 3.0;
        if across.y > 0.95 * across.length() && height < (low.y + high.y) * 0.5 {
            let level = levels.entry((height * 100.0).round() as i32).or_insert((0.0, Vec3::MAX, Vec3::MIN));
            *level = (level.0 + across.length(), level.1.min(a).min(b).min(c), level.2.max(a).max(b).max(c));
        }
    }
    let found = levels.into_values().max_by(|a, b| a.0.total_cmp(&b.0));
    found.map_or((low + Vec3::splat(0.015), high - Vec3::splat(0.015)), |(_, from, to)| (from, to))
}

impl World {
    /// A drawer: `mesh` (its front towards +Z) shut at `at`, sliding out most of its depth. It holds
    /// what fits over the floor its mesh has.
    pub fn add_drawer(&mut self, name: &str, mesh: usize, at: Pose) {
        let (low, high) = corners(&self.meshes[mesh]);
        let (from, to) = floor_of(&self.meshes[mesh]);
        let half = Vec3::new((to.x - from.x) * 0.5, high.y - from.y, (to.z - from.z) * 0.5);
        let floor = Vec3::new((from.x + to.x) * 0.5, from.y, (from.z + to.z) * 0.5);
        let id = self.name_id(name);
        let body = self.physics.insert_body(RigidBodyBuilder::kinematic_position_based().pose(at));
        let (middle, size) = ((low + high) * 0.5, (high - low) * 0.5);
        let shape = ColliderBuilder::cuboid(size.x, size.y, size.z).translation(middle);
        self.physics.insert_collider(shape.user_data(id as u128).collision_groups(fixed_groups()), Some(body));
        self.things.push(Thing { name: name.into(), mesh, look: Look::Plain, body, local: Mat4::IDENTITY, moved: false, bones: Vec::new(), worn: Default::default(), sway: Default::default(), hidden: false, tint: [1.0; 4], wave: [0.0; 4] });
        let travel = OUT * (to.z - from.z);
        self.stores.push(Store { name: name.into(), shut: at, drawer: Some(body), travel, out: 0.0, open: false, moving: false, floor, half, kept: Vec::new() });
    }

    /// A cupboard: the door `mesh`, its hinge at the origin and it to one side along X, hung at
    /// `hinge` with +Z the front, and behind it room `depth` deep.
    pub fn add_cupboard(&mut self, name: &str, mesh: usize, hinge: Pose, depth: f32) {
        let (low, high) = corners(&self.meshes[mesh]);
        let (middle, size) = ((low + high) * 0.5, (high - low) * 0.5);
        let range = if middle.x > 0.0 { [-WIDE, 0.0] } else { [0.0, WIDE] };
        let shape = ColliderBuilder::cuboid(size.x, size.y, size.z.max(0.008)).translation(middle);
        self.add_hinged(name, mesh, hinge, shape, DOOR_MASS, range);
        let floor = Vec3::new(middle.x, low.y + 0.02, low.z - 0.01 - depth * 0.5);
        let half = Vec3::new(size.x - 0.02, high.y - low.y - 0.04, depth * 0.5);
        self.stores.push(Store { name: name.into(), shut: hinge, drawer: None, travel: 0.0, out: 0.0, open: false, moving: false, floor, half, kept: Vec::new() });
    }

    /// A piece of furniture from the parts of a model (`load_parts`), standing with its foot at `at`
    /// and +Z its front. Parts named `drawer` and `door` are made drawers and cupboards, called
    /// `{name}_drawer1`, `{name}_door1` and so on in the order of their names; gives those. A drawer
    /// left part way out in the model is shut as far in as the others of its row, and a door left
    /// ajar is shut.
    pub fn add_furniture(&mut self, name: &str, parts: &[Part], at: Pose) -> Vec<String> {
        let kind = |part: &Part| {
            let word = part.name.rsplit('_').find(|w| !w.chars().all(|c| c.is_ascii_digit())).unwrap_or("").to_lowercase();
            ["drawer", "door"].into_iter().find(|k| word.starts_with(k))
        };
        // the whole of it, for where its foot is, and how far back the rest goes
        let (mut low, mut high, mut back) = (Vec3::MAX, Vec3::MIN, f32::MAX);
        let ends: Vec<(Vec3, Vec3)> = parts
            .iter()
            .map(|part| {
                let (a, b) = corners(&self.meshes[part.mesh]);
                let turned = Pose::from_parts(part.at.translation, part.at.rotation);
                let points = (0..8).map(|i| turned * Vec3::new(if i & 1 == 0 { a.x } else { b.x }, if i & 2 == 0 { a.y } else { b.y }, if i & 4 == 0 { a.z } else { b.z }));
                points.fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(p), h.max(p)))
            })
            .collect();
        for (part, &(a, b)) in parts.iter().zip(&ends) {
            (low, high) = (low.min(a), high.max(b));
            if kind(part).is_none() {
                back = back.min(a.z);
            }
        }
        let foot = Vec3::new((low.x + high.x) * 0.5, low.y, (low.z + high.z) * 0.5);
        let mut order: Vec<usize> = (0..parts.len()).collect();
        order.sort_by(|&a, &b| parts[a].name.cmp(&parts[b].name));
        let (mut made, mut drawers, mut doors) = (Vec::new(), 0, 0);
        for i in order {
            let part = &parts[i];
            let mut off = part.at.translation - foot;
            match kind(part) {
                Some("drawer") => {
                    let row = (ends[i].0.y + ends[i].1.y) * 0.5;
                    let level = |j: &usize| kind(&parts[*j]) == Some("drawer") && ((ends[*j].0.y + ends[*j].1.y) * 0.5 - row).abs() < 0.03;
                    off.z = (0..parts.len()).filter(level).map(|j| parts[j].at.translation.z - foot.z).fold(off.z, f32::min);
                    drawers += 1;
                    let full = format!("{name}_drawer{drawers}");
                    self.add_drawer(&full, part.mesh, at * Pose::from_translation(off));
                    made.push(full);
                }
                Some(_) => {
                    doors += 1;
                    let full = format!("{name}_door{doors}");
                    let depth = off.z - 0.01 - (back - foot.z) - 0.03;
                    self.add_cupboard(&full, part.mesh, at * Pose::from_translation(off), depth.max(0.1));
                    made.push(full);
                }
                None => {
                    let mesh = &self.meshes[part.mesh];
                    let points = mesh.vertices.iter().map(|v| Vec3::from_array(v.pos)).collect();
                    let faces = mesh.indices.chunks_exact(3).map(|f| [f[0], f[1], f[2]]).collect();
                    let stands = at * Pose::from_parts(off, part.at.rotation);
                    let shape = SharedShape::trimesh(points, faces).ok().map(|s| (s, stands));
                    self.add_static(name, part.mesh, Mat4::from_rotation_translation(stands.rotation, stands.translation), shape);
                }
            }
        }
        made
    }

    pub(super) fn store(&self, name: &str) -> Option<usize> {
        self.stores.iter().position(|s| s.name == name)
    }

    /// Where a drawer is now; a cupboard stays where it is.
    pub(super) fn base(&self, i: usize) -> Pose {
        let s = &self.stores[i];
        s.drawer.map_or(s.shut, |body| *self.physics.bodies[body].position())
    }

    /// Have the drawer or cupboard of this name open, or shut. False if there is none.
    pub fn set_open(&mut self, name: &str, open: bool) -> bool {
        let Some(i) = self.store(name) else { return false };
        (self.stores[i].open, self.stores[i].moving) = (open, true);
        true
    }

    /// How far the drawer or cupboard of this name is open, 0 to 1.
    pub fn opened(&self, name: &str) -> Option<f32> {
        let s = &self.stores[self.store(name)?];
        if s.drawer.is_some() {
            return Some(s.out);
        }
        let range = self.hinge(name)?.range;
        Some((self.swung(name)?.0 / (range[0] + range[1])).clamp(0.0, 1.0))
    }

    /// What is in the drawer or cupboard of this name, the last put in last.
    pub fn contents(&self, name: &str) -> Vec<&str> {
        self.store(name).map_or_else(Vec::new, |i| self.stores[i].kept.iter().map(|k| k.0.as_str()).collect())
    }

    /// The drawer or cupboard a thing is in.
    pub fn kept_in(&self, thing: &str) -> Option<&str> {
        self.stores.iter().find(|s| s.kept.iter().any(|k| k.0 == thing)).map(|s| s.name.as_str())
    }

    /// The drawer or cupboard `who` is before and looking at: the player by how the camera is tipped.
    pub fn container_ahead(&self, who: &str) -> Option<&str> {
        let w = self.walker(who)?;
        let eye = self.feet_of(w) + Vec3::Y * 1.5;
        let pitch = if who == "player" { self.camera.pitch } else { -0.5 };
        let ahead = Vec3::new(w.facing.sin(), 0.0, w.facing.cos());
        let look = ahead * pitch.cos() + Vec3::Y * pitch.sin();
        let seen = |i: usize| {
            let s = &self.stores[i];
            let base = self.base(i);
            // the middle of its front
            let face = base * (s.floor + Vec3::new(0.0, s.half.y * 0.5, s.half.z));
            let to = face - eye;
            let flat = Vec3::new(to.x, 0.0, to.z);
            if flat.length() > 1.3 || ahead.dot(flat.normalize_or_zero()) < 0.5 || (base.rotation * Vec3::Z).dot(to) > -0.05 {
                return None;
            }
            // not through a wall
            let walled = self.first_hit(eye, to, to.length()).is_some_and(|(_, far)| far < to.length() - 0.45);
            // what stands open is what one is busy with, though the next one down is nearer the look
            let busy = if s.open { 0.3 } else { 0.0 };
            (!walled).then_some((look.angle_between(to) - busy, i))
        };
        let (_, i) = (0..self.stores.len()).filter_map(seen).filter(|s| s.0 < 0.8).min_by(|a, b| a.0.total_cmp(&b.0))?;
        Some(&self.stores[i].name)
    }

    /// Where something of this box can stand in the drawer or cupboard `i`, clear of what is there:
    /// toward the front first, upright, turned along the width if it must be.
    fn spot(&self, i: usize, middle: Vec3, half: Vec3, held: Quat) -> Option<Pose> {
        let s = &self.stores[i];
        let base = self.base(i);
        let taken: Vec<(Vec3, Vec3)> = s
            .kept
            .iter()
            .filter_map(|(name, at)| {
                let thing = self.things.iter().find(|t| t.name == *name)?;
                let (middle, half) = self.box_of(thing);
                let size = (at.rotation * Vec3::X).abs() * half.x + (at.rotation * Vec3::Y).abs() * half.y + (at.rotation * Vec3::Z).abs() * half.z;
                Some((*at * middle, size))
            })
            .collect();
        // turned as little as may be from how it is held, so that hands on it need not go round it
        let mut quarters = [0.0, 1.0, 2.0, 3.0].map(|n: f32| n * std::f32::consts::FRAC_PI_2);
        let off = |quarter: f32| Quat::from_rotation_y(quarter).angle_between(held);
        quarters.sort_by(|&a, &b| off(a).total_cmp(&off(b)));
        // a drawer's things go at the front of it, which comes out of the furniture
        for quarter in quarters {
            let across = (quarter / std::f32::consts::FRAC_PI_2) as u32 % 2 == 1;
            let (ix, iz) = if across { (half.z, half.x) } else { (half.x, half.z) };
            let (spare_x, spare_z) = (s.half.x - ix, s.half.z - iz);
            if spare_x < -0.005 || spare_z < -0.005 || half.y * 2.0 > s.half.y {
                continue;
            }
            let turned = Quat::from_rotation_y(quarter);
            for row in 0..=((spare_z.max(0.0) * 2.0 / 0.03) as u32) {
                for column in 0..=((spare_x.max(0.0) * 2.0 / 0.03) as u32) {
                    let z = spare_z.max(0.0) - row as f32 * 0.03;
                    let x = -spare_x.max(0.0) + column as f32 * 0.03;
                    let centre = s.floor + Vec3::new(x, half.y + 0.003, z);
                    let clear = taken.iter().all(|(c, size)| (c.x - centre.x).abs() > size.x + ix || (c.z - centre.z).abs() > size.z + iz);
                    if clear {
                        return Some(base * Pose::from_parts(centre - turned * middle, turned));
                    }
                }
            }
        }
        None
    }

    /// Put a loose thing away in the drawer or cupboard of this name, there and then: for a game as it
    /// is made. False if it will not go.
    pub fn stow(&mut self, store: &str, thing: &str) -> bool {
        let Some(i) = self.store(store) else { return false };
        let Some(found) = self.things.iter().find(|t| t.name == thing) else { return false };
        let (middle, half) = self.box_of(found);
        let Some(at) = self.spot(i, middle, half, Quat::IDENTITY) else { return false };
        self.take_from_hands(thing);
        self.keep(i, thing, at);
        true
    }

    /// The thing is in store `i` from now, at `at`: held still and touching nothing.
    pub(super) fn keep(&mut self, i: usize, name: &str, at: Pose) {
        let Some(body) = self.things.iter().find(|t| t.name == name).map(|t| t.body) else { return };
        let from = self.base(i).inverse() * at;
        self.stores[i].kept.push((name.into(), from));
        let body = &mut self.physics.bodies[body];
        body.set_body_type(RigidBodyType::KinematicPositionBased, true);
        body.set_position(at, true);
        for &c in body.colliders() {
            self.physics.colliders[c].set_enabled(false);
            self.physics.colliders[c].set_active_collision_types(ActiveCollisionTypes::default());
        }
    }

    /// If the thing is in a drawer or cupboard, it is loose again and no longer in it.
    pub(super) fn unstow(&mut self, name: &str) {
        for s in &mut self.stores {
            let Some(at) = s.kept.iter().position(|k| k.0 == name) else { continue };
            s.kept.remove(at);
            let Some(body) = self.things.iter().find(|t| t.name == name).map(|t| t.body) else { return };
            let body = &mut self.physics.bodies[body];
            body.set_body_type(RigidBodyType::Dynamic, true);
            for &c in body.colliders() {
                self.physics.colliders[c].set_enabled(true);
            }
        }
    }

    /// `who` puts what they hold into the open drawer or cupboard of this name. An error says why
    /// not, in words for the player.
    pub fn put_in(&mut self, who: &str, name: &str) -> Result<(), &'static str> {
        let i = self.store(name).ok_or("There's nowhere to put it.")?;
        if self.opened(name).unwrap_or(0.0) < 0.6 {
            return Err("Open it first.");
        }
        let (middle, half) = self.held_box(who).ok_or("Your hands are empty.")?;
        let turned = self.holding(who).and_then(|held| self.thing_pose(held)).map(|p| p.rotation);
        let held = self.base(i).rotation.inverse() * turned.unwrap_or_default();
        let at = self.spot(i, middle, half, held).ok_or("That won't go in there.")?;
        let s = &self.stores[i];
        // in from above to a drawer, from the front to a cupboard
        let way = match s.drawer {
            Some(_) => Vec3::Y * (s.half.y - half.y + 0.08),
            None => self.base(i).rotation * Vec3::Z * (s.half.z * 2.0 + 0.1),
        };
        let via = Pose::from_parts(at.translation + way, at.rotation);
        let base = self.base(i).inverse();
        self.hand_into(who, i, base * via, base * at);
        Ok(())
    }

    /// `who`, with nothing in their hands, takes the last thing put into the open drawer or cupboard
    /// of this name. Gives its name.
    pub fn take_out(&mut self, who: &str, name: &str) -> Option<String> {
        let i = self.store(name)?;
        if self.opened(name)? < 0.6 || self.holding(who).is_some() {
            return None;
        }
        let thing = self.stores[i].kept.last()?.0.clone();
        let at = *self.physics.bodies[self.things.iter().find(|t| t.name == thing)?.body].position();
        let s = &self.stores[i];
        let way = match s.drawer {
            Some(_) => Vec3::Y * s.half.y,
            None => self.base(i).rotation * Vec3::Z * (s.half.z * 2.0 + 0.1),
        };
        let via = self.base(i).inverse() * Pose::from_parts(at.translation + way, at.rotation);
        if !self.hand_out(who, &thing, i, via) {
            return None;
        }
        self.stores[i].kept.pop();
        Some(thing)
    }

    /// Those standing where drawer or door `i` comes out give ground, if there is any behind them.
    fn make_room(&mut self, i: usize) {
        let s = &self.stores[i];
        let reach = if s.drawer.is_some() { s.travel } else { s.half.x * 2.0 };
        let front = s.floor.z + s.half.z;
        let (from, way) = (s.shut.inverse(), s.shut.rotation * Vec3::Z);
        let down = Vec3::Y * (0.9 + HOVER);
        let gives = |w: &Walker| {
            let next = self.physics.bodies[w.body].next_position().translation;
            let at = from * (next - down);
            let there = (at.x - s.floor.x).abs() < s.half.x + 0.3 && at.y < s.floor.y + s.half.y && at.y + 1.8 > s.floor.y;
            let back = next + way * 0.02;
            let near = !w.held && there && at.z > front && at.z < front + reach + 0.35;
            (near && self.room_at(back - down, 0.25)).then_some((w.body, back))
        };
        let moves: Vec<(RigidBodyHandle, Vec3)> = self.walkers.iter().filter_map(gives).collect();
        for (body, to) in moves {
            self.physics.bodies[body].set_next_kinematic_translation(to);
        }
    }

    /// Before the physics steps: drawers slide and cupboard doors swing to where they are wanted, and
    /// what is in a drawer goes with it.
    pub(super) fn work_stores(&mut self) {
        for i in 0..self.stores.len() {
            if !self.stores[i].moving {
                continue;
            }
            if self.stores[i].open {
                self.make_room(i);
            }
            let s = &self.stores[i];
            let Some(body) = s.drawer else {
                let name = s.name.clone();
                let Some(((angle, speed), hinge)) = self.swung(&name).zip(self.hinge(&name)) else { continue };
                let off = if self.stores[i].open { hinge.range[0] + hinge.range[1] } else { 0.0 } - angle;
                if off.abs() < 0.04 && speed.abs() < 0.6 {
                    self.stores[i].moving = false;
                } else {
                    // as fast as takes it there, with a push to the end
                    self.swing(&name, off.signum() * (SWING_DAMPING * off.abs() + 0.5));
                }
                continue;
            };
            let to = if s.open { 1.0 } else { 0.0 };
            let next = if to > s.out { (s.out + DT / SLIDE).min(1.0) } else { (s.out - DT / SLIDE).max(0.0) };
            let at = s.shut * Pose::from_translation(Vec3::Z * s.travel * next * next * (3.0 - 2.0 * next));
            // somebody with their back to a wall stops it, or who is walking into it: they are where they
            // will be by the end of this step
            let mut people: Vec<(Pose, &Collider)> = Vec::new();
            for w in &self.walkers {
                let b = &self.physics.bodies[w.body];
                for c in b.colliders().iter().map(|&c| &self.physics.colliders[c]).filter(|c| c.is_enabled() && !c.is_sensor()) {
                    people.extend([*b.position(), *b.next_position()].map(|at| (at * c.position_wrt_parent().copied().unwrap_or(Pose::IDENTITY), c)));
                }
            }
            let met = self.physics.bodies[body].colliders().iter().any(|&c| {
                let collider = &self.physics.colliders[c];
                let pose = at * collider.position_wrt_parent().copied().unwrap_or(Pose::IDENTITY);
                people.iter().any(|(at, c)| rapier3d::parry::query::intersection_test(&pose, collider.shape(), at, c.shape()).is_ok_and(|met| met.intersecting))
            });
            if met {
                continue;
            }
            self.physics.bodies[body].set_next_kinematic_position(at);
            (self.stores[i].out, self.stores[i].moving) = (next, next != to);
            for (name, from) in &self.stores[i].kept {
                if let Some(thing) = self.things.iter().find(|t| t.name == *name) {
                    self.physics.bodies[thing.body].set_next_kinematic_position(at * *from);
                }
            }
        }
    }

    /// Every drawer and cupboard, how open it is and what is in it: keep this with a saved game, and
    /// give it to `set_containers_state` after putting the loose things back.
    pub fn containers_state(&self) -> String {
        let line = |s: &Store| {
            let open = if s.drawer.is_some() { f32::from(u8::from(s.open)) } else { self.swung(&s.name).map_or(0.0, |a| a.0) };
            let kept: String = s.kept.iter().map(|k| format!(" {}", k.0)).collect();
            format!("{} {open:.3}{kept}\n", s.name)
        };
        self.stores.iter().map(line).collect()
    }

    /// Put drawers and cupboards as `containers_state` had them: all shut and empty, then each as its
    /// line says, with the things it names taken from where they now are.
    pub fn set_containers_state(&mut self, state: &str) {
        for i in 0..self.stores.len() {
            let names: Vec<String> = self.stores[i].kept.iter().map(|k| k.0.clone()).collect();
            names.iter().for_each(|name| self.unstow(name));
        }
        for i in 0..self.stores.len() {
            let name = self.stores[i].name.clone();
            let mut words = state.lines().map(|l| l.split_whitespace()).find(|w| w.clone().next() == Some(&name)).into_iter().flatten().skip(1);
            let open = words.next().and_then(|w| w.parse::<f32>().ok()).filter(|o| o.is_finite()).unwrap_or(0.0);
            let was: Vec<(&str, Pose)> = words
                .filter_map(|thing| Some((thing, *self.physics.bodies[self.things.iter().find(|t| t.name == thing)?.body].position())))
                .collect();
            let s = &mut self.stores[i];
            s.moving = false;
            if let Some(body) = s.drawer {
                (s.open, s.out) = (open > 0.5, f32::from(u8::from(open > 0.5)));
                let at = s.shut * Pose::from_translation(Vec3::Z * s.travel * s.out);
                self.physics.bodies[body].set_position(at, true);
            } else {
                s.open = open.abs() > 0.5;
                let turned = s.shut.rotation * Quat::from_rotation_y(open.clamp(-WIDE, WIDE));
                let at = Pose::from_parts(s.shut.translation, turned);
                self.move_thing(&name, at);
            }
            for (thing, at) in was {
                if self.kept_in(thing).is_none() {
                    self.take_from_hands(thing);
                    self.keep(i, thing, at);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_script;

    /// A drawer at chest height facing the player, a ball to put in it, and keys to do it with.
    fn kitchen() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(32, 2.0, |_, _| 0.0));
        // a tray: a floor and nothing else is enough of a drawer
        let tray = world.add_mesh(Mesh::cuboid(Vec3::new(0.25, 0.01, 0.2), [0.5; 3]).with(
            Mesh::cuboid(Vec3::new(0.25, 0.08, 0.01), [0.4; 3]),
            Pose::from_translation(Vec3::new(0.0, 0.08, 0.2)),
        ));
        world.add_drawer("drawer", tray, Pose::from_parts(Vec3::new(0.0, 0.8, 1.2), Quat::from_rotation_y(std::f32::consts::PI)));
        world.add_box("crate", Vec3::new(0.5, 0.09, 0.5), Vec3::splat(0.07), [0.6, 0.4, 0.2], true);
        world.add_box("trunk", Vec3::new(-2.0, 0.5, 0.0), Vec3::splat(0.4), [0.6, 0.4, 0.2], true);
        world.add_player(Vec3::ZERO, 0.0);
        world.can_pick_up("crate");
        world.on_step(|w| {
            if w.pressed("KeyO") {
                let open = w.opened("drawer").unwrap_or(0.0) < 0.5;
                w.set_open("drawer", open);
            }
            if w.pressed("KeyF") {
                w.pick_up("player", "crate");
            }
            if w.pressed("KeyP") {
                assert_eq!(w.put_in("player", "drawer"), Ok(()));
            }
            if w.pressed("KeyT") {
                assert_eq!(w.take_out("player", "drawer").as_deref(), Some("crate"));
            }
        });
        world
    }

    #[test]
    fn a_thing_put_in_a_drawer_stays_in_it_and_comes_out_again() {
        let script = "wait 30\nKeyF 1\nwait 45\nKeyO 1\nwait 40\nexpect drawer.open 1\nKeyP 1\nwait 60\n\
                      expect holding 0\nexpect drawer.kept 1\nexpect crate.stowed 1\nexpect crate.y > 0.8\n\
                      expect crate.z < 1\nKeyO 1\nwait 40\nexpect drawer.open 0\nexpect crate.z > 1.05\n\
                      expect crate.y > 0.8\nKeyO 1\nwait 40\nKeyT 1\nwait 60\nexpect holding 1\nexpect drawer.kept 0\n\
                      expect clips 0";
        assert_eq!(run_script(kitchen(), script), 0);
    }

    #[test]
    fn what_is_kept_is_there_again_from_the_saved_state() {
        let mut world = kitchen();
        world.step(&Input::default());
        assert!(world.stow("drawer", "crate"));
        assert!(!world.stow("drawer", "trunk"), "too big for it");
        world.set_open("drawer", true);
        (0..40).for_each(|_| world.step(&Input::default()));
        let state = world.containers_state();
        world.set_containers_state("");
        assert!(world.contents("drawer").is_empty() && world.opened("drawer") == Some(0.0));
        world.set_containers_state(&state);
        assert_eq!(world.contents("drawer"), ["crate"]);
        assert_eq!(world.opened("drawer"), Some(1.0));
    }
}
