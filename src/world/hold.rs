//! Hands: a walker picks a loose thing up, carries it, sets it down or throws it, and a thrown
//! thing says what it strikes. A game says what may be picked up (`can_pick_up`), poses the arms by
//! `grips` and makes what it will of `hits`; what is held keeps out of walls and people by itself.
//!
//! What is held is moved by the holder and is solid to everything except them.

use rapier3d::parry::query::{RayCast, distance};
use rapier3d::parry::shape::TriMesh;

use super::*;

/// How far from the middle of a walker to the side of a thing it can be picked up from.
const ARM: f32 = 1.0;
/// From the middle of a walker to the near side of what they carry, and of what they let fly, which
/// has to be clear of their own capsule.
const NEAR: f32 = 0.25;
const AWAY: f32 = 0.37;
/// And of what they push on its wheels, at the length of their arms.
const PUSHED: f32 = 0.4;
/// Seconds to lift a thing, to set it down, and to swing back and let fly.
const LIFT: f32 = 0.45;
const LOWER: f32 = 0.45;
/// To put a thing away in a drawer or cupboard, or take it out.
const PUT: f32 = 0.6;
const WIND: f32 = 0.25;
/// The most that is picked up, in kilograms, and the longest half of its box, in metres.
pub(super) const HEAVIEST: f32 = 60.0;
pub(super) const BIGGEST: f32 = 0.8;
/// From this weight one walks with it, and neither runs nor jumps.
const LUMBER: f32 = 15.0;
/// The slowest and fastest a throw leaves the hands, metres a second.
const THROWN: [f32; 2] = [2.0, 11.0];
/// Metres round a thing in flight within which what it comes to is already met.
const SKIN: f32 = 0.05;
/// Slower than this a thrown thing strikes nothing.
const STRIKES: f32 = 1.5;

#[derive(Default)]
pub(crate) struct Hands {
    /// The names of what may be picked up.
    takes: BTreeSet<String>,
    pub(super) held: Vec<Held>,
    flying: Vec<Flying>,
    /// How many times each has been struck by something thrown.
    pub(super) struck: BTreeMap<String, u32>,
    /// The one-handed tools, by name, and the dents they have left.
    pub(super) tools: BTreeMap<String, wield::Grip>,
    pub(super) dents: Vec<(Option<RigidBodyHandle>, Pose)>,
    /// What stands on wheels, and where two hands go on it.
    wheeled: BTreeMap<String, [(Vec3, Vec3); 2]>,
}

impl Hands {
    /// The one-handed tools in somebody's hand, and whose: not one in a swing, which is meant to
    /// reach what it is swung at and is stopped where it lands.
    pub(super) fn tools_in_hand(&self) -> Vec<(String, String)> {
        let still = |h: &&Held| matches!(h.kind, Kind::Hand(_)) && !matches!(h.doing, Doing::Swing(..));
        self.held.iter().filter(still).map(|h| (h.name.clone(), h.who.clone())).collect()
    }

    pub(super) fn in_hand(&self, name: &str) -> bool {
        self.held.iter().any(|h| matches!(h.kind, Kind::Hand(_)) && h.name == name)
    }
}

/// How a thing is carried.
#[derive(Clone, Copy)]
enum Kind {
    /// In both hands before one.
    Both,
    /// A tool, in one.
    Hand(wield::Grip),
    /// So long a ladder, at one's side.
    Ladder(f32),
}

#[derive(Clone, Copy)]
enum Doing {
    Lift(f32),
    Carry,
    /// Seconds into setting it down, and where.
    Lower(f32, Pose),
    /// Seconds into a throw, and the velocity it will leave with.
    Wind(f32, Vec3),
    /// Seconds into putting it away in this drawer or cupboard: by one place to another, both as
    /// seen from it.
    Into(f32, usize, Pose, Pose),
    /// Seconds into taking it out of one, by this place as seen from it.
    OutOf(f32, usize, Pose),
    /// Seconds into a swing of a tool, how far up or down it is aimed, where its head was, and when
    /// it met something.
    Swing(f32, f32, Option<Vec3>, Option<f32>),
}

pub(super) struct Held {
    who: String,
    name: String,
    body: RigidBodyHandle,
    doing: Doing,
    kind: Kind,
    /// Where it was as the lifting or the setting down began.
    from: Pose,
    /// The box its mesh takes up, in its own frame: the middle and half the size.
    middle: Vec3,
    half: Vec3,
    /// How it is turned from the way the holder faces: a number of quarter turns, upright.
    turn: f32,
    grips: [(Vec3, Vec3); 2],
    mass: f32,
    /// It is pushed along the ground.
    rolls: bool,
    /// The way the holder faced when the load was last clear.
    face: f32,
}

pub(super) struct Flying {
    body: RigidBodyHandle,
    by: String,
    t: f32,
    /// Its velocity as the last frame ended: what a blow is measured by.
    way: Vec3,
    /// Names, by number, of what it has struck: once each.
    met: BTreeSet<usize>,
}

impl Hands {
    pub(super) fn holds_body(&self, body: RigidBodyHandle) -> bool {
        self.held.iter().any(|h| h.body == body)
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn ahead(face: f32) -> Vec3 {
    Vec3::new(face.sin(), 0.0, face.cos())
}

impl Held {
    /// If it is the tool of this name, it is carried so from now on.
    pub(super) fn carry_at(&mut self, name: &str, rest: wield::Key) {
        if let Kind::Hand(grip) = &mut self.kind
            && self.name == name
        {
            grip.carry_at(rest);
        }
    }

    /// Half its depth and half its width as it is held.
    fn deep(&self) -> f32 {
        let (s, c) = self.turn.sin_cos();
        (self.half.x * s).abs() + (self.half.z * c).abs()
    }

    /// How high over the holder's feet its middle is carried: at the waist, under the chin.
    fn high(&self) -> f32 {
        if self.rolls {
            return self.half.y + 0.012;
        }
        1.05f32.min(1.5 - self.half.y).max(0.5 + self.half.y)
    }

    /// Where it is carried by one at `feet` facing `face`.
    fn carried(&self, feet: Vec3, face: f32) -> Pose {
        match self.kind {
            Kind::Both => self.at(feet, face, if self.rolls { PUSHED } else { NEAR }, self.high()),
            Kind::Hand(grip) => grip.at_rest(feet, face),
            Kind::Ladder(long) => ladder::carried(long, feet, face),
        }
    }

    /// Where it is, its near side `near` ahead of the middle of one at `feet` facing `face`, and its
    /// middle `high` over their feet.
    fn at(&self, feet: Vec3, face: f32, near: f32, high: f32) -> Pose {
        let turned = Quat::from_rotation_y(face + self.turn);
        let centre = feet + ahead(face) * (near + self.deep()) + Vec3::Y * high;
        Pose::from_parts(centre - turned * self.middle, turned)
    }
}

/// `s` of the way from one pose to another: what goes up rises and then goes over, what goes down
/// goes over first, and either way it is lifted clear of what it stood on: off a counter or onto it.
fn part(from: Pose, to: Pose, s: f32) -> Pose {
    let (lead, lag) = (smooth(s * 1.6), smooth((s - 0.375) * 1.6));
    let (along, up) = if to.translation.y > from.translation.y { (lag, lead) } else { (lead, lag) };
    let mut at = from.translation.lerp(to.translation, along);
    at.y = from.translation.y + (to.translation.y - from.translation.y) * up;
    at.y += (s.clamp(0.0, 1.0) * std::f32::consts::PI).sin().max(0.0) * 0.07;
    Pose::from_parts(at, from.rotation.slerp(to.rotation, along))
}

fn between(from: Pose, to: Pose, s: f32) -> Pose {
    let s = smooth(s);
    Pose::from_parts(from.translation.lerp(to.translation, s), from.rotation.slerp(to.rotation, s))
}

/// Where two hands go on a mesh held `turn` from the way they face: on its two sides, or on the near
/// face of one too wide to reach round. Each is a point and the way out of the thing there, in its
/// own frame; the left hand first.
fn grips_on(mesh: &Mesh, local: Mat4, middle: Vec3, half: Vec3, turn: f32) -> [(Vec3, Vec3); 2] {
    let points = mesh.vertices.iter().map(|v| local.transform_point3(Vec3::from_array(v.pos))).collect();
    let faces = mesh.indices.chunks_exact(3).map(|f| [f[0], f[1], f[2]]).collect();
    let shape = TriMesh::new(points, faces).ok();
    // the holder's frame has +x to their left and +z away from them
    let into = Quat::from_rotation_y(-turn);
    let (s, c) = turn.sin_cos();
    let (wide, deep) = ((half.x * c).abs() + (half.z * s).abs(), (half.x * s).abs() + (half.z * c).abs());
    let sides = wide <= 0.42;
    [1.0f32, -1.0].map(|hand| {
        let out = if sides { Vec3::X * hand } else { Vec3::NEG_Z };
        let way = into * -out;
        for up in [0.0, 0.25, -0.25, 0.5, -0.5] {
            for along in [-0.3, 0.0, 0.3, -0.7, 0.7] {
                let across = if sides {
                    Vec3::new(0.0, up * half.y, along * deep)
                } else {
                    Vec3::new(hand * (wide * 0.6).min(0.3) + along * 0.1, up * half.y, 0.0)
                };
                let from = middle + into * (across + out * 3.0);
                let ray = Ray::new(from, way);
                if let Some(far) = shape.as_ref().and_then(|s| s.cast_ray(&Pose::IDENTITY, &ray, 6.0, false)) {
                    return (from + way * far, into * out);
                }
            }
        }
        (middle + into * out * if sides { wide } else { deep }, into * out)
    })
}

impl World {
    /// Let the thing of this name be picked up: it has to be loose, weigh no more than 60 kg and be no
    /// more than 1.6 m across.
    pub fn can_pick_up(&mut self, name: &str) {
        self.hands.takes.insert(name.into());
    }

    /// Let the thing of this name be pushed along: picked up it stays on the ground, as a trolley or a pram does,
    /// ahead of whoever has it. In its own frame it goes to +Z, and `handle` is where the left and the right hand go
    /// on it, each a point and the way out of it there. It is not thrown.
    pub fn can_push(&mut self, name: &str, handle: [(Vec3, Vec3); 2]) {
        self.hands.wheeled.insert(name.into(), handle);
        self.can_pick_up(name);
    }

    /// The name of what `who` holds, from the moment they take hold of it until they let go.
    pub fn holding(&self, who: &str) -> Option<&str> {
        self.hands.held.iter().find(|h| h.who == who).map(|h| h.name.as_str())
    }

    /// The nearest thing `who` could pick up from where they stand: in front of them, within reach and
    /// with nothing between.
    pub fn within_reach(&self, who: &str) -> Option<&str> {
        self.hands
            .takes
            .iter()
            .filter_map(|name| Some((self.reach_to(who, name)?, name)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, name)| name.as_str())
    }

    /// The box the mesh of a thing takes up, in the frame of its body: the middle and half the size.
    pub(super) fn box_of(&self, thing: &Thing) -> (Vec3, Vec3) {
        let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
        for v in &self.meshes[thing.mesh].vertices {
            let p = thing.local.transform_point3(Vec3::from_array(v.pos));
            (low, high) = (low.min(p), high.max(p));
        }
        ((low + high) * 0.5, (high - low) * 0.5)
    }

    /// How far off `name` is, if `who` can pick it up.
    fn reach_to(&self, who: &str, name: &str) -> Option<f32> {
        if !self.hands.takes.contains(name) || self.holding(who).is_some() {
            return None;
        }
        let w = self.walker(who)?;
        if w.held || w.climbing.is_some() || self.on_ladder(who).is_some() || self.swimming(who).is_some() {
            return None;
        }
        let feet = self.feet_of(w);
        if let Some(&long) = self.ladders.long.get(name) {
            return self.reach_ladder(feet, w.facing, name, long);
        }
        let thing = &self.things[self.thing_at(name)?];
        let body = &self.physics.bodies[thing.body];
        // what is pinned, or in other hands, is not loose; and what is well off is not looked at
        // closer, for its box takes every corner of its mesh
        if !body.is_dynamic() || body.mass() > HEAVIEST || body.translation().distance(feet) > 4.0 {
            return None;
        }
        let (middle, half) = self.box_of(thing);
        if half.max_element() > BIGGEST {
            return None;
        }
        let centre = *body.position() * middle;
        let turned = *body.rotation();
        let size = (turned * Vec3::X).abs() * half.x + (turned * Vec3::Y).abs() * half.y + (turned * Vec3::Z).abs() * half.z;
        let to = centre - feet;
        let flat = Vec3::new(to.x, 0.0, to.z);
        let far = flat.length() - size.x.min(size.z);
        let behind = flat.length() > 0.5 && ahead(w.facing).dot(flat.normalize_or_zero()) < 0.3;
        if far > ARM || behind || to.y < -0.5 || to.y > 1.7 {
            return None;
        }
        // not through a wall: nothing else between the chest and it
        let chest = feet + Vec3::Y * 1.2;
        let line = centre - chest;
        let blocked = self.first_hit(chest, line, line.length()).is_some_and(|(hit, d)| hit != name && d < line.length() - size.max_element());
        // of two as near, such as plates in a pile, the upper one
        (!blocked).then_some(far.max(0.0) - to.y * 0.25)
    }

    /// `who` takes `name` in their hands. False if they cannot from where they are.
    pub fn pick_up(&mut self, who: &str, name: &str) -> bool {
        self.reach_to(who, name).is_some() && self.take_up(who, name)
    }

    /// The lift itself: `pick_up` asks first whether it is within reach.
    pub(super) fn take_up(&mut self, who: &str, name: &str) -> bool {
        self.take(who, name, Doing::Lift(0.0))
    }

    /// The box of what `who` carries, as its mesh has it: the middle and half the size.
    pub(super) fn held_box(&self, who: &str) -> Option<(Vec3, Vec3)> {
        self.hands.held.iter().find(|h| h.who == who && matches!(h.doing, Doing::Carry)).map(|h| (h.middle, h.half))
    }

    /// What `who` carries goes by `via` to `at`, both as seen from store `store`, and stays there.
    pub(super) fn hand_into(&mut self, who: &str, store: usize, via: Pose, at: Pose) {
        let Some(h) = self.hands.held.iter_mut().find(|h| h.who == who) else { return };
        (h.from, h.doing) = (*self.physics.bodies[h.body].position(), Doing::Into(0.0, store, via, at));
        // it goes in through the sides of what it goes into
        for &c in self.physics.bodies[h.body].colliders() {
            self.physics.colliders[c].set_enabled(false);
        }
    }

    /// `who` takes what is kept in store `store` out by `via`, as seen from it. False if their hands
    /// are not free.
    pub(super) fn hand_out(&mut self, who: &str, name: &str, store: usize, via: Pose) -> bool {
        let busy = self.walker(who).is_none_or(|w| w.held || w.climbing.is_some()) || self.swimming(who).is_some();
        !busy && self.holding(who).is_none() && self.take(who, name, Doing::OutOf(0.0, store, via))
    }

    fn take(&mut self, who: &str, name: &str, doing: Doing) -> bool {
        let Some(thing) = self.things.iter().find(|t| t.name == name) else { return false };
        let (body, mesh, local) = (thing.body, thing.mesh, thing.local);
        let (middle, half) = self.box_of(thing);
        let from = *self.physics.bodies[body].position();
        let Some(w) = self.walkers.iter_mut().find(|w| w.name == who) else { return false };
        let to = from * middle - self.physics.bodies[w.body].translation();
        if Vec2::new(to.x, to.z).length() > 0.05 {
            w.facing = to.x.atan2(to.z);
        }
        let face = w.facing;
        // upright, and turned to the nearest side: however it lies now
        let nose = from.rotation * Vec3::Z;
        let nose = if nose.y.abs() < 0.9 { nose } else { from.rotation * Vec3::X };
        let quarter = std::f32::consts::FRAC_PI_2;
        let wheeled = self.hands.wheeled.get(name).copied();
        // (what has a handle is held by that)
        let turn = if wheeled.is_some() { 0.0 } else { ((nose.x.atan2(nose.z) - face) / quarter).round() * quarter };
        let grips = wheeled.unwrap_or_else(|| grips_on(&self.meshes[mesh], local, middle, half, turn));
        let mass = self.physics.bodies[body].mass();
        let kind = match (self.ladders.long.get(name), self.hands.tools.get(name)) {
            (Some(&long), _) => Kind::Ladder(long),
            (_, Some(&grip)) => Kind::Hand(grip),
            _ => Kind::Both,
        };
        self.physics.bodies[body].set_body_type(RigidBodyType::KinematicPositionBased, true);
        for &c in self.physics.bodies[body].colliders() {
            // so that the clip check sees it meet a wall, which it should not
            self.physics.colliders[c].set_active_collision_types(ActiveCollisionTypes::all());
        }
        self.hands.flying.retain(|f| f.body != body);
        // a tool is small enough to pass what its holder passes, and a ladder is not met while it is
        // being raised or laid down
        if !matches!(kind, Kind::Both) {
            for &c in self.physics.bodies[body].colliders() {
                self.physics.colliders[c].set_enabled(false);
            }
        }
        // a ladder wants room: they turn until it has some
        if let Kind::Ladder(long) = kind
            && let Some(i) = self.walkers.iter().position(|w| w.name == who)
        {
            let (holder, facing, feet) = (self.walkers[i].body, self.walkers[i].facing, self.feet_of(&self.walkers[i]));
            let quarter = std::f32::consts::FRAC_PI_2;
            let room = |turn: &f32| !self.load_blocked(body, holder, ladder::carried(long, feet, facing + turn), false);
            let turn = [0.0, quarter, -quarter, 2.0 * quarter].into_iter().find(room).unwrap_or(0.0);
            self.walkers[i].facing = facing + turn;
        }
        let face = self.walker(who).map_or(face, |w| w.facing);
        let held = Held { who: who.into(), name: name.into(), body, doing, kind, from, middle, half, turn, grips, mass, rolls: wheeled.is_some(), face };
        self.hands.held.push(held);
        true
    }

    /// Where the hands go on what `who` holds, left then right: a point in the world and the way out of
    /// the thing there.
    pub fn grips(&self, who: &str) -> Option<[(Vec3, Vec3); 2]> {
        if !self.hands.held.iter().any(|h| h.who == who && matches!(h.kind, Kind::Both)) {
            return None;
        }
        let h = self.hands.held.iter().find(|h| h.who == who)?;
        let at = *self.physics.bodies[h.body].position();
        Some(h.grips.map(|(point, out)| (at * point, at.rotation * out)))
    }

    /// Where the right hand of one who carries a tool or a ladder is closed on it, and the way the
    /// haft or the rail there goes.
    pub fn hand_grip(&self, who: &str) -> Option<(Vec3, Vec3)> {
        let h = self.hands.held.iter().find(|h| h.who == who)?;
        let at = *self.physics.bodies[h.body].position();
        match h.kind {
            Kind::Both => None,
            Kind::Hand(grip) => {
                let (hand, head) = grip.ends(at);
                Some((hand, (head - hand).normalize_or_zero()))
            }
            // its upper rail, by the hip
            Kind::Ladder(long) => Some((at * Vec3::new(0.22, long * 0.5 - 0.1, 0.0), at.rotation * Vec3::Y)),
        }
    }

    /// Swing the tool `who` holds: the player where the camera looks, others the way they face.
    /// False if they hold none, or are busy with it.
    pub fn strike(&mut self, who: &str) -> bool {
        let (yaw, pitch) = (self.camera.yaw, self.camera.pitch);
        let ready = |h: &&mut Held| h.who == who && matches!((h.doing, h.kind), (Doing::Carry, Kind::Hand(_)));
        let Some(h) = self.hands.held.iter_mut().find(ready) else { return false };
        let Some(w) = self.walkers.iter_mut().find(|w| w.name == who) else { return false };
        let mine = who == "player";
        if mine {
            w.facing = yaw;
        }
        h.doing = Doing::Swing(0.0, if mine { (pitch + 0.2).clamp(-0.9, 0.6) } else { 0.0 }, None, None);
        true
    }

    /// Where the player is looking down at a table or a shelf, if what they hold can go just there.
    fn place_seen(&self, h: &Held, holder: RigidBodyHandle, feet: Vec3, facing: f32) -> Option<Pose> {
        let pitch = self.camera.pitch;
        if h.who != "player" || pitch > -0.35 {
            return None;
        }
        let way = ahead(facing) * pitch.cos() + Vec3::Y * pitch.sin();
        let others = |c: ColliderHandle, co: &Collider| !self.is_walker(c) && !self.in_hands(co);
        let queries = self.physics.query_pipeline_with_filter(QueryFilter::default().predicate(&others));
        let eye = feet + Vec3::Y * 1.55;
        let (_, hit) = queries.cast_ray_and_get_normal(&Ray::new(eye, way), 2.2, true)?;
        let point = eye + way * hit.time_of_impact;
        // a surface to stand on, within an arm's length: not the floor, which is what the rest is for
        if hit.normal.y < 0.8 || point.y - feet.y < 0.2 || Vec2::new(point.x - feet.x, point.z - feet.z).length() > 1.3 {
            return None;
        }
        let mut at = h.at(feet, facing, NEAR, 0.0);
        let off = point - at * h.middle;
        at.translation += Vec3::new(off.x, 0.0, off.z);
        [0.004, 0.012, 0.05].into_iter().find_map(|over| {
            at.translation.y = point.y + h.half.y + over - (at.rotation * h.middle).y;
            (!self.load_blocked(h.body, holder, at, true)).then_some(at)
        })
    }

    /// Where what `who` holds would be if they set it down now: upright, in front of them, clear of
    /// everything; on what a player looks down at, if it can go there. None if there is no room, or
    /// they hold nothing. Save a held thing as being here.
    pub fn put_place(&self, who: &str) -> Option<Pose> {
        let h = self.hands.held.iter().find(|h| h.who == who)?;
        let w = self.walker(who)?;
        let feet = self.feet_of(w);
        if let Kind::Ladder(long) = h.kind {
            return self.lean_place(long, h.body, w.body, feet, w.facing).or_else(|| self.lay_place(h.body, w.body, feet, w.facing));
        }
        if let Some(at) = self.place_seen(h, w.body, feet, w.facing) {
            return Some(at);
        }
        let chest = feet + Vec3::Y * 1.2;
        for further in [0.1, 0.35, 0.6] {
            for aside in [0.0, 0.6, -0.6, 1.2, -1.2] {
                let mut at = h.at(feet, w.facing + aside, NEAR + further, 0.0);
                let centre = at * h.middle;
                let Some(floor) = self.floor_below(Vec3::new(centre.x, feet.y + 1.4, centre.z)) else { continue };
                let line = Vec3::new(centre.x, floor + h.half.y, centre.z) - chest;
                if (floor - feet.y).abs() > 1.2 || self.cast(chest, line.normalize_or_zero(), line.length() - 0.05).is_some() {
                    continue;
                }
                // a little higher each time, for ground that is not level
                for over in [0.012, 0.05, 0.11] {
                    at.translation.y = floor + h.half.y + over - (at.rotation * h.middle).y;
                    if !self.load_blocked(h.body, w.body, at, true) {
                        return Some(at);
                    }
                }
            }
        }
        None
    }

    /// Set down what `who` holds, upright in front of them. False if there is no room, and they keep it.
    pub fn put_down(&mut self, who: &str) -> bool {
        let Some(to) = self.put_place(who) else { return false };
        let Some(h) = self.hands.held.iter_mut().find(|h| h.who == who && matches!(h.doing, Doing::Carry)) else {
            return false;
        };
        (h.from, h.doing) = (*self.physics.bodies[h.body].position(), Doing::Lower(0.0, to));
        if matches!(h.kind, Kind::Ladder(_)) {
            for &c in self.physics.bodies[h.body].colliders() {
                self.physics.colliders[c].set_enabled(false);
            }
        }
        true
    }

    /// `who` lets what they hold fall where it is.
    pub fn let_go(&mut self, who: &str) {
        if let Some(i) = self.hands.held.iter().position(|h| h.who == who) {
            let h = self.hands.held.remove(i);
            self.free(h.body, Vec3::ZERO);
        }
    }

    /// Throw what `who` holds: the player the way the camera looks, others the way they face. The
    /// heavier it is the slower it leaves, and so the less far it goes (`throw_energy`). False if their
    /// hands are not ready.
    pub fn throw_held(&mut self, who: &str) -> bool {
        let (yaw, pitch, energy) = (self.camera.yaw, self.camera.pitch, self.throw_energy);
        let ready = |h: &&mut Held| h.who == who && matches!(h.doing, Doing::Carry) && !matches!(h.kind, Kind::Ladder(_)) && !h.rolls;
        let Some(h) = self.hands.held.iter_mut().find(ready) else {
            return false;
        };
        let Some(w) = self.walkers.iter_mut().find(|w| w.name == who) else { return false };
        let mine = who == "player";
        let face = if mine { yaw } else { w.facing };
        let up = if mine { (pitch + 0.45).clamp(-0.3, 0.9) } else { 0.3 };
        (w.facing, h.face) = (face, face);
        let speed = (2.0 * energy / h.mass).sqrt().clamp(THROWN[0], THROWN[1]);
        h.doing = Doing::Wind(0.0, (ahead(face) * up.cos() + Vec3::Y * up.sin()) * speed);
        true
    }

    /// Knock a walker off their stride: they are carried `way` metres a second over the ground for a
    /// third of a second, sliding along what they meet. One held in a pose is not moved.
    pub fn knock(&mut self, name: &str, way: Vec3) {
        if let Some(w) = self.walker_mut(name).filter(|w| !w.held) {
            w.loose = (0.33, Vec3::new(way.x, 0.0, way.z).clamp_length_max(4.0));
            w.reels = true;
        }
    }

    /// Send a loose thing off at `way` metres a second, as a kick or a blast does. False if it is
    /// fixed, in somebody's hands or not a thing.
    pub fn boot(&mut self, name: &str, way: Vec3) -> bool {
        if self.hands.held.iter().any(|h| h.name == name) {
            return false;
        }
        let Some(thing) = self.things.iter().find(|t| t.name == name) else { return false };
        let body = &mut self.physics.bodies[thing.body];
        if !body.is_dynamic() {
            return false;
        }
        body.set_linvel(way, true);
        true
    }

    /// The thing of this name is being moved or taken away: whoever holds it lets go, and it is no
    /// longer on its way from a throw.
    pub(super) fn take_from_hands(&mut self, name: &str) {
        self.unstow(name);
        if let Some(who) = self.hands.held.iter().find(|h| h.name == name).map(|h| h.who.clone()) {
            self.let_go(&who);
        }
        if let Some(body) = self.things.iter().find(|t| t.name == name).map(|t| t.body) {
            self.hands.flying.retain(|f| f.body != body);
        }
    }

    /// Whether this collider is part of something in somebody's hands.
    pub(crate) fn in_hands(&self, c: &Collider) -> bool {
        car::keep::is_giving(c) || c.parent().is_some_and(|b| self.hands.held.iter().any(|h| h.body == b))
    }

    /// Whether a thrown thing is still on its way.
    pub(crate) fn flies(&self, body: RigidBodyHandle) -> bool {
        self.hands.flying.iter().any(|f| f.body == body)
    }

    /// Whether these two are a holder and what they hold.
    pub(super) fn holds(&self, a: ColliderHandle, b: ColliderHandle) -> bool {
        let of = |c: ColliderHandle| self.physics.colliders[c].parent();
        self.hands.held.iter().any(|h| {
            let holder = self.walker(&h.who).map(|w| w.body);
            (of(a) == Some(h.body) && of(b) == holder) || (of(b) == Some(h.body) && of(a) == holder)
        })
    }

    /// The body and weight of what `who` holds.
    pub(super) fn load(&self, who: &str) -> Option<(RigidBodyHandle, f32)> {
        self.hands.held.iter().find(|h| h.who == who).map(|h| (h.body, h.mass))
    }

    /// Walking pace, running pace and jump with `mass` kilograms in the hands.
    pub(super) fn laden(speeds: [f32; 3], mass: Option<f32>) -> [f32; 3] {
        let [walk, run, jump] = speeds;
        let Some(mass) = mass else { return speeds };
        let walk = walk * (1.0 - mass / 120.0).clamp(0.55, 1.0);
        if mass > LUMBER { [walk, walk, 0.0] } else { [walk, run * 0.75, jump] }
    }

    /// Whether what is held would be, at `at`, in something that does not give way: what never moves,
    /// or somebody; and with `loose` anything loose too.
    pub(super) fn load_blocked(&self, body: RigidBodyHandle, holder: RigidBodyHandle, at: Pose, loose: bool) -> bool {
        let stops = |_: ColliderHandle, c: &Collider| {
            let parent = c.parent();
            c.collision_groups().test(loose_groups())
                && parent != Some(body)
                && parent != Some(holder)
                && (loose || parent.is_none_or(|b| !self.physics.bodies[b].is_dynamic()))
        };
        let queries = self.physics.query_pipeline_with_filter(QueryFilter::default().predicate(&stops));
        self.physics.bodies[body].colliders().iter().any(|&c| {
            let collider = &self.physics.colliders[c];
            let pose = at * collider.position_wrt_parent().copied().unwrap_or(Pose::IDENTITY);
            queries.intersect_shape(pose, collider.shape()).next().is_some()
        })
    }

    /// The thing is loose again, going `way` metres a second and tumbling with it.
    fn free(&mut self, body: RigidBodyHandle, way: Vec3) {
        let Some(b) = self.physics.bodies.get_mut(body) else { return };
        b.set_body_type(RigidBodyType::Dynamic, true);
        b.set_linvel(way, true);
        b.set_angvel(Vec3::new(way.z, 0.0, -way.x) * 0.3, true);
        for &c in b.colliders() {
            self.physics.colliders[c].set_enabled(true);
            self.physics.colliders[c].set_active_collision_types(ActiveCollisionTypes::default());
            // A thing that tumbles closes on the ground faster at its rim than its speed says, and
            // would be well in before the two were seen to touch: until it settles, meet it early.
            self.physics.colliders[c].set_contact_skin(SKIN);
        }
    }

    /// Before the physics steps: what is held goes where its holder is going.
    pub(super) fn carry(&mut self) {
        let mut held = std::mem::take(&mut self.hands.held);
        held.retain_mut(|h| self.carry_one(h));
        self.hands.held = held;
    }

    fn carry_one(&mut self, h: &mut Held) -> bool {
        let swimming = self.swimming(&h.who).is_some();
        let Some(i) = self.walkers.iter().position(|w| w.name == h.who) else {
            self.free(h.body, Vec3::ZERO);
            return false;
        };
        let w = &self.walkers[i];
        if w.held || w.climbing.is_some() || swimming {
            self.free(h.body, Vec3::ZERO);
            return false;
        }
        let holder = w.body;
        let down = Vec3::Y * (0.9 + HOVER);
        let now = self.physics.bodies[holder].translation();
        let mut next = self.physics.bodies[holder].next_position().translation;
        let high = h.high();
        if matches!(h.doing, Doing::Lift(_) | Doing::Carry) && !matches!(h.kind, Kind::Hand(_)) {
            let mut face = self.walkers[i].facing;
            // a pot shoves what is loose out of its way; a ladder is long, and stops at a drum or a crate
            let loose = matches!(h.kind, Kind::Ladder(_));
            let blocked = |me: &World, to: Vec3, face: f32| me.load_blocked(h.body, holder, h.carried(to - down, face), loose);
            if blocked(self, next, face) {
                if !blocked(self, now, h.face) {
                    // the load stops them short of walls and people: they slide along if they can, or
                    // turn it aside, as little as will do, to get it by a post or a door frame
                    let slides = [(Vec3::new(next.x, next.y, now.z), face), (Vec3::new(now.x, next.y, next.z), face), (next, h.face)];
                    // (a ladder is not: walked into a wall end on, it stays end on, to be leaned there)
                    let turns: &[f32] = if matches!(h.kind, Kind::Ladder(_)) { &[] } else { &[0.25, -0.25, 0.6, -0.6, 1.1, -1.1, 1.7, -1.7] };
                    let aside = turns.iter().map(|turn| (next, h.face + turn));
                    let mut ways = slides.into_iter().chain(aside).chain([(now, face)]);
                    (next, face) = ways.find(|&(to, f)| !blocked(self, to, f)).unwrap_or((now, h.face));
                } else {
                    // it came up into something: they give ground
                    let back = now - ahead(face) * 0.04;
                    if self.room_at(back - down, 0.25) {
                        next = back;
                    }
                }
                let w = &mut self.walkers[i];
                w.facing = face;
                w.velocity = Vec3::new(next.x - now.x, 0.0, next.z - now.z) / DT;
                w.speed = w.velocity.length();
                self.physics.bodies[holder].set_next_kinematic_translation(next);
            }
            h.face = face;
        }
        let (feet, face) = (next - down, self.walkers[i].facing);
        // a ladder is slower to raise and to lay down than a pot
        let slow = if matches!(h.kind, Kind::Ladder(_)) { 3.2 } else { 1.0 };
        let pose = match h.doing {
            Doing::Lift(t) => {
                let t = t + DT / slow;
                h.doing = if t < LIFT { Doing::Lift(t) } else { Doing::Carry };
                if let Kind::Ladder(long) = h.kind {
                    if t >= LIFT {
                        for &c in self.physics.bodies[h.body].colliders() {
                            self.physics.colliders[c].set_enabled(true);
                        }
                    }
                    ladder::raised(h.carried(feet, face), long, h.from, 1.0 - t / LIFT)
                } else {
                    part(h.from, h.carried(feet, face), t / LIFT)
                }
            }
            Doing::Carry => match h.kind {
                // a tool carried at the side is turned out of the way of whatever it would go into
                Kind::Hand(grip) => {
                    let pose = grip.at_rest(feet, face);
                    let at = Mat4::from_rotation_translation(pose.rotation, pose.translation);
                    let away = self.keep_clear(&[&h.name], at, &h.who, grip.ends(pose).0, None);
                    away.map_or(pose, |by| {
                        let (_, turn, place) = (by * at).to_scale_rotation_translation();
                        Pose::from_parts(place, turn)
                    })
                }
                _ => h.carried(feet, face),
            },
            Doing::Lower(t, to) => {
                let t = t + DT / slow;
                if t >= LOWER {
                    self.physics.bodies[h.body].set_position(to, true);
                    self.free(h.body, Vec3::ZERO);
                    self.stand_ladder(&h.name);
                    return false;
                }
                h.doing = Doing::Lower(t, to);
                match h.kind {
                    Kind::Ladder(long) => ladder::raised(h.from, long, to, t / LOWER),
                    _ => part(h.from, to, t / LOWER),
                }
            }
            Doing::Swing(t, aim, last, mut met) => {
                let Kind::Hand(grip) = h.kind else { unreachable!("only a tool is swung") };
                let t = t + DT;
                if t >= wield::SWING_TIME {
                    h.doing = Doing::Carry;
                    grip.at_rest(feet, face)
                } else {
                    let back = |hit: f32| grip.recoil(feet, face, hit, aim, (t - hit) / (wield::SWING_TIME - hit));
                    let mut pose = met.map_or_else(|| grip.swinging(feet, face, t, aim), back);
                    let (hand, head) = grip.ends(pose);
                    if met.is_none() && wield::Grip::striking(t) {
                        // what the head has come through, or what the haft lies across
                        let from = last.unwrap_or(head);
                        let blow = self.met(holder, h.body, from, head).or_else(|| self.met(holder, h.body, hand, head));
                        if let Some(blow) = blow {
                            self.land(&h.who, &h.name, h.mass, (head - from) / DT, blow);
                            met = Some(t);
                            pose = grip.swinging(feet, face, t, aim);
                        }
                    }
                    h.doing = Doing::Swing(t, aim, Some(head), met);
                    pose
                }
            }
            Doing::Wind(t, way) => {
                let t = t + DT;
                let k = t / WIND;
                let near = NEAR + (AWAY - NEAR) * smooth((k - 0.6) / 0.4);
                let pose = match h.kind {
                    Kind::Hand(grip) => grip.throwing(feet, face, k.min(1.0)),
                    _ => h.at(feet, face, near, high + 0.2 * smooth(k / 0.6)),
                };
                if t >= WIND {
                    let release = h.at(feet, face, AWAY, high + 0.2);
                    // a tool leaves from the hand
                    if !matches!(h.kind, Kind::Hand(_)) && !self.load_blocked(h.body, holder, release, false) {
                        self.physics.bodies[h.body].set_position(release, true);
                    }
                    self.free(h.body, way);
                    self.hands.flying.push(Flying { body: h.body, by: h.who.clone(), t: 0.0, way, met: BTreeSet::new() });
                    return false;
                }
                h.doing = Doing::Wind(t, way);
                pose
            }
            Doing::Into(t, store, via, at) => {
                let (t, base) = (t + DT, self.base(store));
                if t >= PUT {
                    self.keep(store, &h.name, base * at);
                    return false;
                }
                h.doing = Doing::Into(t, store, via, at);
                let over = PUT * 0.65;
                if t < over { part(h.from, base * via, t / over) } else { between(base * via, base * at, (t - over) / (PUT - over)) }
            }
            Doing::OutOf(t, store, via) => {
                let (t, via_now) = (t + DT, self.base(store) * via);
                let clear = PUT * 0.35;
                let to = h.carried(feet, face);
                if t >= PUT {
                    h.doing = Doing::Carry;
                    for &c in self.physics.bodies[h.body].colliders() {
                        self.physics.colliders[c].set_enabled(!matches!(h.kind, Kind::Hand(_)));
                    }
                    to
                } else {
                    h.doing = Doing::OutOf(t, store, via);
                    if t < clear { between(h.from, via_now, t / clear) } else { between(via_now, to, (t - clear) / (PUT - clear)) }
                }
            }
        };
        self.physics.bodies[h.body].set_next_kinematic_position(pose);
        true
    }

    /// After the physics has stepped: what thrown things have struck is told as hits, and a walker
    /// struck is knocked.
    pub(super) fn blows(&mut self) {
        let mut flying = std::mem::take(&mut self.hands.flying);
        flying.retain_mut(|f| {
            f.t += DT;
            let Some(body) = self.physics.bodies.get(f.body) else { return false };
            let (at, mass, now) = (body.translation(), body.mass(), body.linvel());
            // a fast thing is stopped just short of what it meets, by the check for such or by a
            // walker's own stride, with no contact to show for it: at a jolt, what is close by is
            // struck as well
            let jolted = (now - f.way).length() > 1.0;
            let queries = self.physics.query_pipeline_with_filter(QueryFilter::default());
            let mut met = Vec::new();
            for &c in body.colliders() {
                let mine = &self.physics.colliders[c];
                let name = mine.user_data as usize;
                for pair in self.physics.contact_pairs_with(c).filter(|p| p.has_any_active_contact()) {
                    met.push((name, if pair.collider1 == c { pair.collider2 } else { pair.collider1 }));
                }
                if jolted {
                    let around = mine.compute_aabb().add_half_extents(Vec3::splat(0.25));
                    for (other, theirs) in queries.intersect_aabb_conservative(around) {
                        let gap = distance(mine.position(), mine.shape(), theirs.position(), theirs.shape());
                        if theirs.parent() != Some(f.body) && gap.is_ok_and(|d| d.distance < 0.2) {
                            met.push((name, other));
                        }
                    }
                }
            }
            let speed = f.way.length();
            for (name, other) in met {
                let walker = self.walkers.iter().find(|w| w.collider == other || w.limbs.contains(&other)).map(|w| w.name.clone());
                // nobody is struck by what is just leaving their own hands
                if speed < STRIKES || (walker.as_deref() == Some(f.by.as_str()) && f.t < 0.6) {
                    continue;
                }
                let into = self.physics.colliders[other].user_data as usize;
                if !f.met.insert(into) {
                    continue;
                }
                let into = self.names[into].clone();
                *self.hands.struck.entry(into.clone()).or_default() += 1;
                if let Some(walker) = &walker {
                    self.knock(walker, f.way * (mass / 40.0).min(1.0));
                }
                let by = Some(f.by.clone());
                self.hits.push(Hit { name: self.names[name].clone(), into, at, speed, way: f.way, mass, by });
            }
            // what it was going as this frame ended, to strike with and to tell the next jolt by
            f.way = now;
            let still_going = f.t < 4.0 && !(now.length() < 0.4 && f.t > 0.3);
            if !still_going {
                let parts = self.physics.bodies.get(f.body).map_or_else(Vec::new, |b| b.colliders().to_vec());
                for c in parts {
                    self.physics.colliders[c].set_contact_skin(0.0);
                }
                if let Some(body) = self.physics.bodies.get_mut(f.body) {
                    body.wake_up(true);
                }
            }
            still_going
        });
        self.hands.flying.append(&mut flying);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_script;

    /// The player facing a crate of 15 kg, with what a game has to do to let them handle it.
    fn yard() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(32, 2.0, |_, _| 0.0));
        world.add_box("crate", Vec3::new(0.0, 0.26, 1.0), Vec3::splat(0.25), [0.6, 0.4, 0.2], true);
        world.add_player(Vec3::ZERO, 0.0);
        world.can_pick_up("crate");
        world.on_step(|w| {
            if w.pressed("KeyF") {
                if w.holding("player").is_some() {
                    w.put_down("player");
                } else if let Some(name) = w.within_reach("player").map(String::from) {
                    w.pick_up("player", &name);
                }
            }
            if w.pressed("MouseLeft") {
                w.throw_held("player");
            }
        });
        world
    }

    #[test]
    fn a_thing_is_picked_up_carried_and_set_down_where_one_likes() {
        let script = "wait 60\nKeyF 1\nwait 45\nexpect holding 1\nexpect crate.held 1\nexpect crate.y > 0.9\n\
            forward 120\nexpect z > 1.5\nexpect crate.z > 2\nturn 90\nforward 60\nwait 5\nKeyF 1\nwait 90\n\
            expect holding 0\nexpect crate.y < 0.3\nexpect crate.tilt < 3\nexpect crate.x < -1.2\nexpect warnings 0";
        assert_eq!(run_script(yard(), script), 0);
    }

    #[test]
    fn a_thing_on_wheels_is_pushed_along_the_ground_and_stops_at_a_wall() {
        let mut world = yard();
        world.remove_thing("crate");
        let mesh = world.add_mesh(crate::Mesh::cuboid(Vec3::new(0.3, 0.5, 0.5), [0.5; 3]));
        world.add_prop("trolley", mesh, Vec3::new(0.0, 0.5, 1.0), ColliderBuilder::cuboid(0.3, 0.5, 0.5).mass(18.0));
        let hand = |x: f32| (Vec3::new(x, 0.45, -0.5), Vec3::NEG_Z);
        world.can_push("trolley", [hand(0.2), hand(-0.2)]);
        world.add_solid("wall", SharedShape::cuboid(4.0, 1.5, 0.1), Pose::from_translation(Vec3::new(0.0, 1.5, 6.0)));
        let script = "wait 60\nKeyF 1\nwait 45\nexpect holding 1\nexpect trolley.y < 0.53\nexpect trolley.y > 0.49\n\
            forward 90\nexpect trolley.z > 2\nexpect trolley.y < 0.53\nexpect trolley.tilt < 1\nMouseLeft 1\nwait 40\nexpect holding 1\n\
            forward 400\nexpect trolley.z < 5.45\nexpect trolley.z > 5\nexpect clips 0\nKeyF 1\nwait 90\nexpect holding 0\nexpect trolley.y < 0.56";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn a_loose_thing_booted_goes_off_and_a_fixed_one_does_not() {
        let mut world = yard();
        world.add_box("post", Vec3::new(3.0, 0.5, 1.0), Vec3::splat(0.25), [0.3; 3], false);
        world.on_step(|w| {
            if w.pressed("KeyK") {
                assert!(w.boot("crate", Vec3::new(0.0, 2.0, 4.0)));
                assert!(!w.boot("post", Vec3::Z) && !w.boot("nothing", Vec3::Z));
            }
        });
        assert_eq!(run_script(world, "wait 60\nKeyK 1\nwait 90\nexpect crate.z > 1.5\nexpect clips 0"), 0);
    }

    #[test]
    fn what_is_thrown_strikes_somebody_and_knocks_them_back() {
        let mut world = yard();
        world.add_walker("anna", Vec3::new(0.0, 0.0, 3.0), std::f32::consts::PI);
        let script = "wait 60\nKeyF 1\nwait 45\nMouseLeft 1\nwait 90\nexpect holding 0\nexpect anna.struck 1\n\
            expect anna.z > 3.15\nexpect crate.z > 1.5\nexpect clips 0";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn a_drum_thrown_tumbling_does_not_dig_into_the_ground() {
        // spins and heights enough that some landing comes down on its rim
        for k in 0..24 {
            let mut world = World::new();
            world.set_terrain(Terrain::from_fn(32, 2.0, |_, _| 0.0));
            let drum = ColliderBuilder::cylinder(0.45, 0.3).density(160.0);
            let mesh = world.add_mesh(crate::Mesh::new(Vec::new(), Vec::new(), None));
            world.add_prop("drum", mesh, Vec3::new(0.0, 1.0 + 0.11 * (k % 8) as f32, 0.0), drum);
            let body = world.things.last().expect("just added").body;
            world.free(body, Vec3::new(1.0, -3.0, 0.0));
            world.physics.bodies[body].set_angvel(Vec3::new(9.0 + 2.5 * (k / 8) as f32, 0.0, 3.0), true);
            assert_eq!(run_script(world, "wait 90\nexpect clips 0"), 0, "throw {k}");
        }
    }

    #[test]
    fn the_heavier_the_thing_the_less_far_it_goes() {
        let far = |half: f32| {
            let mut world = World::new();
            world.set_terrain(Terrain::from_fn(64, 2.0, |_, _| 0.0));
            world.add_box("load", Vec3::new(0.0, half + 0.01, 0.8), Vec3::splat(half), [0.5; 3], true);
            world.add_player(Vec3::ZERO, 0.0);
            world.can_pick_up("load");
            for frame in 0..400 {
                world.step(&Input::default());
                if frame == 40 {
                    assert!(world.pick_up("player", "load"), "{half}");
                }
                if frame == 90 {
                    assert!(world.throw_held("player"), "{half}");
                }
            }
            world.thing_pose("load").unwrap().translation.z
        };
        let (light, heavy) = (far(0.15), far(0.38));
        assert!(light > heavy + 1.0, "light {light}, heavy {heavy}");
    }

    #[test]
    fn a_load_stops_at_a_wall_and_is_solid_to_others() {
        let mut world = yard();
        world.add_box("wall", Vec3::new(0.0, 1.0, 4.0), Vec3::new(3.0, 1.0, 0.1), [1.0; 3], false);
        let script = "wait 60\nKeyF 1\nwait 45\nforward 240\nexpect z < 3.2\nexpect crate.z < 3.7\nexpect warnings 0";
        assert_eq!(run_script(world, script), 0);
        let mut world = yard();
        world.add_walker("anna", Vec3::new(0.0, 0.0, 4.0), std::f32::consts::PI);
        world.on_step(|w| w.steer("anna", Steer { go: -Vec3::Z, ..Default::default() }));
        let script = "wait 60\nKeyF 1\nwait 200\nexpect anna.z > 0.9\nexpect clips 0";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn a_load_caught_on_a_post_is_turned_aside_to_get_by() {
        let mut world = yard();
        world.add_box("post", Vec3::new(-0.5, 1.0, -0.5), Vec3::new(0.08, 1.0, 0.08), [1.0; 3], false);
        let script = "wait 60\nKeyF 1\nwait 45\nturn 180\nforward 120\nexpect z < -1.5\nexpect warnings 0";
        assert_eq!(run_script(world, script), 0);
    }
}
