//! What a scripted run watches for besides clips: something drawn through somebody, somebody on
//! What a scripted run watches for besides clips: something drawn through somebody, somebody on
//! their way somewhere who gets no nearer, somebody upright on a face too steep for that (not on
//! hands and feet, or said to be and drawn standing), posed hands and heads that go into bodies and
//! things, a player who cannot get out of a spot, what has gone through the ground, and in `notice`
//! what a player would see go wrong. Only `--run` pays for it.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use rapier3d::glamx::{Mat4, Vec3};

use crate::body::{Kind, Part, bent, deep, limb, overlap};
use crate::render::model_of;
use crate::solids::Solids;
use crate::world::Thing;
use crate::{Look, World};

mod gait;
pub(crate) mod moves;
mod notice;
mod soles;

/// The body as `through` measures it: this far round the middle, from this far over the feet to the
/// top of the head.
const CORE: f32 = 0.18;
const FROM: f32 = 0.6;
const TO: f32 = 1.75;
/// The share of a limb's radius that counts for one held in a pose: a hand may rest on a table.
const HELD: f32 = 0.6;
/// How far a hand, a forearm or a head goes into a thing before it is told.
const DEEP: f32 = 0.04;
/// And how far any limb of somebody, or of an animal, goes into a car on the move.
const IN_CAR: f32 = 0.05;
/// How far any of somebody on their feet goes into a wall.
const IN_WALL: f32 = 0.03;
/// The skin of one of them this far under another skin is told. A hand that rests in a lap or an
/// elbow against a side is some 5 cm in, skins not giving way; less than this is not told.
const SUNK: f32 = 0.055;
/// Two parts whose capsules meet, and are found not to be in each other, are looked at again when
/// the capsules are this much further in, or after so many frames.
const FURTHER: f32 = 0.01;
const AGAIN: u64 = 60;
/// Frames between looks for what is through somebody.
const EVERY: u64 = 3;
/// And between looks at posed hands and heads, which cost more: ten a second.
const POSED_EVERY: u64 = 6;
/// A walker with somewhere to go has so many seconds to get so much nearer to it, unless they are
/// on their way round something, going so far from where they were; but not for longer than `LOST`.
const PATIENCE: f32 = 8.0;
const NEARER: f32 = 0.25;
const ROAM: f32 = 2.0;
const LOST: f32 = 45.0;
/// Nobody stands in a doorway for this many seconds, going no further than so many metres.
const IN_DOORWAY: u64 = 240;
const STANDS: f32 = 0.25;
/// Ground steeper than this, in degrees, is not stood upright on: whoever is, for this many
/// seconds, is told.
const STEEP: f32 = 42.0;
const UPRIGHT: f32 = 0.5;
/// A player who has tried this many frames each way of the four and is still this near is trapped.
const TRIED: u32 = 60;
const SPOT: f32 = 0.6;
/// Metres under the ground at which a thing has fallen through it.
const UNDER: f32 = 1.0;
/// Boxes this far apart, in metres, are of what does not meet, whatever is lost in rounding.
const CLEAR: f32 = 0.001;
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
    solids: Solids,
    going: HashMap<String, Going>,
    /// Where each walker has stood, and since which frame.
    stood: HashMap<String, (Vec3, u64)>,
    /// Since which frame each walker has been upright on a steep face.
    upright: HashMap<String, u64>,
    /// Where the player was when they last got anywhere, and the frames they have tried since, by way.
    spot: Vec3,
    tried: [u32; 4],
    /// It was paused when last looked at.
    paused: bool,
    told: BTreeSet<(&'static str, String, String)>,
    /// Pairs of parts looked at and found apart: how far in their capsules were, and when.
    apart: HashMap<(String, String), (f32, u64)>,
    notice: notice::Notice,
    gaits: HashMap<String, gait::Gait>,
    /// Whom the script has asked to have measured.
    pub(crate) moves: Vec<moves::Moves>,
    /// How far each was in a wall the frame before.
    walled: HashMap<String, f32>,
    /// The worst so far of each `slide`, `snap`, `sunk` and `wall`, by kind and name: they are told only once.
    pub(crate) worst: BTreeMap<(&'static str, String), f32>,
}

/// A warning to tell: its kind and the rest of its line.
pub(crate) type Warning = (&'static str, String);

impl Watch {
    pub(crate) fn step(&mut self, world: &World) -> Vec<Warning> {
        let mut out = Vec::new();
        if world.paused {
            self.going.clear();
            self.stood.clear();
            self.upright.clear();
            self.tried = [0; 4];
            // what a menu loads or resets is not seen to happen
            self.notice.hush(world.frame);
            self.paused = true;
            return out;
        }
        if world.crowded && self.told.insert(("posed", String::new(), String::new())) {
            let posed: usize = world.things.iter().map(|t| t.bones.len()).sum();
            out.push(("posed", format!("bones={posed} limit={}", crate::render::POSABLE)));
        }
        self.stuck(world, &mut out);
        self.doorway(world, &mut out);
        self.upright(world, &mut out);
        self.trapped(world, &mut out);
        self.fell(world, &mut out);
        self.run_through(world, &mut out);
        self.in_wall(world, &mut out);
        if world.frame % EVERY == 0 {
            self.through(world, &mut out);
        }
        // after `through`, which files the scenery
        if world.frame % POSED_EVERY == 0 {
            self.body(world, &mut out);
        }
        // whom a load out of a menu moved is only posed there the step after
        if !std::mem::take(&mut self.paused) {
            self.soles(world, &mut out);
        }
        self.notice(world, &mut out);
        // after `notice`, which knows when the script has just moved things
        self.gait(world, self.notice.quiet(world.frame), &mut out);
        out
    }

    /// What somebody holds or wears that is inside something: told once of each pair. Looked for
    /// apart from `step`, since it files what it needs in the world.
    pub(crate) fn held(&mut self, world: &mut World) -> Vec<Warning> {
        let mut out = Vec::new();
        if world.paused || world.frame % EVERY != 0 {
            return out;
        }
        for (thing, what, depth, at) in world.held_in() {
            if !world.allowed("held", &what) && self.told.insert(("held", thing.clone(), what.clone())) {
                out.push(("held", format!("a={thing} b={what} depth={depth:.3} at={:.1},{:.1},{:.1}", at.x, at.y, at.z)));
            }
        }
        out
    }

    /// The script has moved something itself: that it jumped is no news.
    pub(crate) fn jumped(&mut self) {
        self.notice.jumped = true;
    }

    /// Who is in the body of a car on the move, at their deepest.
    fn run_through(&mut self, world: &World, out: &mut Vec<Warning>) {
        for (who, car, depth) in world.in_cars().into_iter().filter(|met| met.2 > IN_CAR) {
            // again for each 10 cm deeper
            if self.told.insert(("run_through", who.clone(), format!("{:.0}", depth * 10.0))) {
                out.push(("run_through", format!("a={who} b={car} depth={depth:.2}")));
            }
        }
    }

    /// Who has something of them in a wall, stood or going on their own feet, for more than the one frame
    /// in which a blow throws a head back before they can give way.
    fn in_wall(&mut self, world: &World, out: &mut Vec<Warning>) {
        for person in world.people() {
            if person.held || person.climbing || person.swimming || world.vault(person.name).is_some() || world.far_off(person.feet) {
                continue;
            }
            let now = world.in_walls(person.name);
            let deep = now.min(self.walled.insert(person.name.into(), now).unwrap_or(0.0));
            if deep <= IN_WALL {
                continue;
            }
            let worst = self.worst.entry(("wall", person.name.into())).or_default();
            *worst = worst.max(deep);
            if !world.allowed("wall", person.name) && self.told.insert(("wall", person.name.into(), String::new())) {
                let at = person.feet;
                out.push(("wall", format!("a={} depth={deep:.2} at={:.1},{:.1},{:.1}", person.name, at.x, at.y, at.z)));
            }
        }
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

    /// Whoever stands in a doorway, where nobody gets past them. The player stands where they like.
    fn doorway(&mut self, world: &World, out: &mut Vec<Warning>) {
        for person in world.people() {
            let (at, since) = *self.stood.entry(person.name.into()).or_insert((person.feet, world.frame));
            let up = !person.held && !person.climbing && !person.swimming && world.tumbling(person.name).is_none();
            if !up || person.name == "player" || person.feet.distance(at) > STANDS {
                self.stood.insert(person.name.into(), (person.feet, world.frame));
            } else if world.frame == since + IN_DOORWAY
                && !world.allowed("doorway", person.name)
                && world.doorway_at(person.feet).is_some()
                && self.told.insert(("doorway", person.name.into(), format!("{:.0},{:.0}", at.x, at.z)))
            {
                out.push(("doorway", format!("a={} at={:.1},{:.1},{:.1} seconds={}", person.name, at.x, at.y, at.z, IN_DOORWAY / 60)));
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

    fn through(&mut self, world: &World, out: &mut Vec<Warning>) {
        self.solids.file(world);
        // every thing somebody may be in, with the box it takes up, found once for all of them
        let mut things = Vec::new();
        for (i, thing) in world.things.iter().enumerate() {
            if thing.look.clear() || matches!(thing.look, Look::Ground | Look::Water)
                || world.gives_way(&thing.name, thing.look)
                || world.is_person(thing.body)
                || elsewhere(world, thing)
                // one that has been thrown at somebody is meant to meet them
                || world.flies(thing.body)
            {
                continue;
            }
            let model = model_of(world, i);
            things.push((thing, model, self.solids.takes_up(world, thing.mesh, model)));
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
            // whoever is on a ladder goes between its rails to step off its top
            let ladder = world.on_ladder(person.name);
            for &(thing, model, takes_up) in &things {
                if ladder != Some(thing.name.as_str()) && !apart(takes_up) && self.solids.meets(world, thing.mesh, model, &body) {
                    found.push(thing.name.as_str());
                }
            }
            for (b, i) in self.solids.near(world, low, high) {
                let batch = &world.batches[b];
                let (mesh, model) = (batch.levels[0].0, batch.instances[i]);
                if !batch.look.clear() && !apart(self.solids.takes_up(world, mesh, model)) && self.solids.meets(world, mesh, model, &body) {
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

/// Whether a thing is not to be met where its mesh lies: not drawn, or a skin bent away from how it
/// was made, as clothes on somebody are. A posed body is measured by its limbs.
fn elsewhere(world: &World, thing: &Thing) -> bool {
    thing.hidden || (!thing.bones.is_empty() && !world.meshes.head(thing.mesh).pulled.is_empty())
}

/// A skinned character as posed: each part's capsule in the world, none for a part put away.
pub(crate) struct Body<'a> {
    pub(crate) name: &'a str,
    pub(crate) thing: usize,
    pub(crate) parts: &'a [Part],
    pub(crate) at: Vec<Option<(Vec3, Vec3, f32)>>,
}

/// A thing as it is drawn now.
struct Drawn<'a> {
    name: &'a str,
    mesh: usize,
    model: Mat4,
    takes_up: (Vec3, Vec3),
    /// It stays where it is, whoever walks into it.
    stays: bool,
}

/// How deep the skin of part `i` of `me` is in the skin of another body, near a capsule of theirs,
/// or in its own body's but for that limb.
fn sunk(world: &World, me: &Body, i: usize, (other, skin, there): (&Body, &OnceCell<Vec<Vec3>>, (Vec3, Vec3, f32)), own: Option<&Part>) -> f32 {
    let thing = &world.things[me.thing];
    let mesh = &world.meshes[thing.mesh];
    let theirs = &world.things[other.thing];
    let their_mesh = &world.meshes[theirs.mesh];
    let at = skin.get_or_init(|| {
        let all = 0..their_mesh.vertices.len() as u32;
        bent(their_mesh, all, model_of(world, other.thing), &theirs.bones)
    });
    let Some(met) = own else {
        let points = bent(mesh, me.parts[i].vertices.iter().copied(), model_of(world, me.thing), &thing.bones);
        return deep(&points, there, at, &their_mesh.indices, &[], SUNK);
    };
    let points: Vec<Vec3> = me.parts[i].vertices.iter().map(|&v| at[v as usize]).collect();
    let left_out = limb(me.parts, i, mesh.vertices.len());
    let depth = deep(&points, there, at, &mesh.indices, &left_out, SUNK);
    if depth <= SUNK {
        return depth;
    }
    // what is into itself as the model was made is how it is made
    let made = |v: u32| Vec3::from_array(mesh.vertices[v as usize].pos);
    let all: Vec<Vec3> = (0..mesh.vertices.len() as u32).map(made).collect();
    let mine: Vec<Vec3> = me.parts[i].vertices.iter().map(|&v| made(v)).collect();
    let as_made = deep(&mine, (met.a, met.b, met.radius), &all, &mesh.indices, &left_out, 0.0);
    if as_made > 0.0 { 0.0 } else { depth }
}

/// Every skinned thing that has been posed by `set_bones`.
pub(crate) fn posed(world: &World) -> Vec<Body<'_>> {
    let mut bodies = Vec::new();
    for (i, thing) in world.things.iter().enumerate() {
        let parts = &world.meshes.head(thing.mesh).parts;
        if parts.is_empty() || thing.bones.is_empty() {
            continue;
        }
        let model = model_of(world, i);
        let place = |part: &Part| {
            let by = model * *thing.bones.get(part.bone)?;
            let size = [by.x_axis, by.y_axis, by.z_axis].map(|a| a.truncate().length());
            // as a head that would be in the eyes of its own player
            (size[0].min(size[1]).min(size[2]) > 1e-4).then(|| {
                let radius = part.radius * size[0].max(size[1]).max(size[2]);
                (by.transform_point3(part.a), by.transform_point3(part.b), radius)
            })
        };
        bodies.push(Body { name: &thing.name, thing: i, parts, at: parts.iter().map(place).collect() });
    }
    bodies
}

impl Watch {
    /// Hands, forearms and heads of skinned characters that go into their own body, another's, or
    /// a thing that is drawn.
    fn body(&mut self, world: &World, out: &mut Vec<Warning>) {
        let bodies = posed(world);
        if bodies.is_empty() {
            return;
        }
        let things = self.drawn_things(world);
        // where each body's vertices are, worked out once if asked at all
        let skins: Vec<OnceCell<Vec<Vec3>>> = bodies.iter().map(|_| OnceCell::new()).collect();
        // the box each capsule is in, and that of each whole body
        let box_of = |&(a, b, r): &(Vec3, Vec3, f32)| (a.min(b) - r, a.max(b) + r);
        let parts: Vec<Vec<Option<(Vec3, Vec3)>>> =
            bodies.iter().map(|body| body.at.iter().map(|at| at.as_ref().map(box_of)).collect()).collect();
        let whole: Vec<(Vec3, Vec3)> = parts
            .iter()
            .map(|boxes| boxes.iter().flatten().fold((Vec3::MAX, Vec3::MIN), |(l, h), &(low, high)| (l.min(low), h.max(high))))
            .collect();
        let clear = |(low, high): (Vec3, Vec3), (from, to): (Vec3, Vec3)| (low - to).max(from - high).max_element() > CLEAR;
        for (mine, me) in bodies.iter().enumerate() {
            // (a pose far off is let be)
            if world.far_off(model_of(world, me.thing).w_axis.truncate()) {
                continue;
            }
            // what is anywhere near this character, found once for all their parts
            let (low, high) = whole[mine];
            let nearby: Vec<&Drawn> =
                things.iter().filter(|t| low.cmple(t.takes_up.1).all() && high.cmpge(t.takes_up.0).all()).collect();
            for (i, part) in me.parts.iter().enumerate() {
                let (Some((a, b, radius)), Some(here)) = (me.at[i], parts[mine][i]) else { continue };
                if part.kind == Kind::Other {
                    continue;
                }
                let name = format!("{}.{}", me.name, part.name);
                for (theirs, other) in bodies.iter().enumerate().filter(|&(theirs, _)| !clear(here, whole[theirs])) {
                    for (j, met) in other.parts.iter().enumerate() {
                        if parts[theirs][j].is_none_or(|theirs| clear(here, theirs)) {
                            continue;
                        }
                        let Some(there) = other.at[j] else { continue };
                        // hands are clasped, folded and held
                        if part.kind == Kind::Hand && met.kind == Kind::Hand {
                            continue;
                        }
                        let own = mine == theirs;
                        if own && (i == j || part.joined == Some(j) || met.joined == Some(i)) {
                            continue;
                        }
                        let close = overlap((a, b, radius), there);
                        if close <= 0.0 {
                            continue;
                        }
                        let with = format!("{}.{}", other.name, met.name);
                        // two that are each warned of are one pair, whichever is looked at first
                        if self.told.contains(&("body", name.clone(), with.clone()))
                            || met.kind != Kind::Other && self.told.contains(&("body", with.clone(), name.clone()))
                        {
                            continue;
                        }
                        let pair = (name.clone(), with);
                        let lately = |&(was, when): &(f32, u64)| close < was + FURTHER && world.frame < when + AGAIN;
                        if self.apart.get(&pair).is_some_and(lately) {
                            continue;
                        }
                        // the capsules only say where to look: the skins say whether
                        let depth = sunk(world, me, i, (other, &skins[theirs], there), own.then_some(met));
                        if depth > SUNK {
                            self.tell_body(out, &pair.0, &pair.1, depth, (a + b) * 0.5);
                        } else {
                            self.apart.insert(pair, (close, world.frame));
                        }
                    }
                }
                // a hand's fingers go round what they hold: of a hand only the palm counts
                let end = if part.kind == Kind::Hand { a.lerp(b, 0.5) } else { b };
                self.into_things(world, out, &nearby, &name, part.kind, (a, end, radius));
            }
        }
    }

    /// Every thing a hand may go into, with the box it takes up, found once for all of them.
    fn drawn_things<'a>(&mut self, world: &'a World) -> Vec<Drawn<'a>> {
        let mut drawn = Vec::new();
        for (i, thing) in world.things.iter().enumerate() {
            if thing.look.clear() || matches!(thing.look, Look::Ground | Look::Water)
                || world.gives_way(&thing.name, thing.look)
                || world.is_person(thing.body)
                || !world.meshes.head(thing.mesh).parts.is_empty()
                || elsewhere(world, thing)
            {
                continue;
            }
            let model = model_of(world, i);
            let takes_up = self.solids.takes_up(world, thing.mesh, model);
            let stays = world.physics.bodies[thing.body].is_fixed();
            drawn.push(Drawn { name: &thing.name, mesh: thing.mesh, model, takes_up, stays });
        }
        drawn
    }

    fn into_things(&mut self, world: &World, out: &mut Vec<Warning>, things: &[&Drawn], name: &str, kind: Kind, (a, b, radius): (Vec3, Vec3, f32)) {
        let allowed = |what: &str| match kind {
            Kind::Head => world.allowed("head", what),
            _ => world.allowed("hand", what) || world.allowed("through", what),
        };
        // a hand is thinner than `DEEP`: it is in a thing once the thing is at its middle
        let may = DEEP.min(radius * 0.9);
        let (low, high) = (a.min(b) - radius, a.max(b) + radius);
        let apart = |(from, to): (Vec3, Vec3)| low.cmpgt(to).any() || high.cmplt(from).any();
        let mut near: Vec<_> = things.iter().filter(|t| !apart(t.takes_up)).map(|t| (t.name, t.mesh, t.model)).collect();
        for (batch, i) in self.solids.near(world, low, high) {
            let batch = &world.batches[batch];
            let (mesh, model) = (batch.levels[0].0, batch.instances[i]);
            if !batch.look.clear() {
                near.push((batch.name.as_str(), mesh, model));
            }
        }
        for (what, mesh, model) in near {
            let told = self.told.contains(&("body", name.into(), what.into()));
            if told || allowed(what) || !self.solids.meets(world, mesh, model, &[(a, b, radius - may)]) {
                continue;
            }
            // how much thinner it must be to miss
            let (mut deep, mut clear) = (may, radius);
            for _ in 0..4 {
                let half = (deep + clear) * 0.5;
                if self.solids.meets(world, mesh, model, &[(a, b, radius - half)]) {
                    deep = half;
                } else {
                    clear = half;
                }
            }
            self.tell_body(out, name, what, deep, (a + b) * 0.5);
        }
    }

    fn tell_body(&mut self, out: &mut Vec<Warning>, a: &str, b: &str, depth: f32, at: Vec3) {
        if self.told.insert(("body", a.into(), b.into())) {
            out.push(("body", format!("a={a} b={b} depth={depth:.2} at={:.1},{:.1},{:.1}", at.x, at.y, at.z)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Pulled;
    use crate::{Batch, ColliderBuilder, Mesh, SharedShape, Steer, Terrain, run_script};
    use rapier3d::prelude::Pose;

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
    fn a_batch_that_has_lost_copies_since_it_was_looked_over_is_no_trouble() {
        // the player walks to where the only copy was
        let mut world = shelf(Look::Plain);
        world.on_step(|w| {
            if w.frame == 30 {
                w.move_batch("bough", Vec::new());
            }
        });
        assert_eq!(run_script(world, "wait 10\nforward 120\nexpect warnings 0"), 0);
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

    /// The rig of `body`'s tests as characters standing still, each at its own x, with a shoulder and
    /// an elbow turned by so many degrees about z.
    fn rigs(people: &[(&str, f32, f32, f32)]) -> World {
        let mut world = flat();
        let (bones, skin) = crate::body::tests::rig();
        let mut mesh = Mesh::new(skin.rest.clone(), skin.faces.clone(), None);
        mesh.parts = crate::body::fit(&bones, &skin.rest, &skin.pulls).into();
        mesh.skeleton = bones.iter().map(|b| (b.parent, b.rest)).collect();
        mesh.pulled = skin.pulls.iter().map(|&(b, weights)| Pulled { bones: b.map(|b| b as u16), weights, hair: 0.0 }).collect();
        let mesh = world.add_mesh(mesh);
        for &(name, x, shoulder, elbow) in people {
            world.add_static(name, mesh, Mat4::from_translation(Vec3::new(x, 0.0, 0.0)), None);
            let turn = |bone: usize, degrees: f32| {
                let at = Mat4::from_translation(bones[bone].rest);
                at * Mat4::from_rotation_z(degrees.to_radians()) * at.inverse()
            };
            let upper = turn(1, shoulder);
            let lower = upper * turn(2, elbow);
            world.set_bones(name, vec![Mat4::IDENTITY, upper, lower, lower, lower]);
        }
        world.add_player(Vec3::new(8.0, 0.0, 8.0), 0.0);
        world
    }

    #[test]
    fn a_hand_or_forearm_that_goes_into_a_body_is_told() {
        let quiet = "wait 10\nexpect warnings 0";
        let told = "wait 10\nexpect warnings.body 1\nexpect warnings 1";
        // as made, and with the arm hanging by the side
        assert_eq!(run_script(rigs(&[("anna", 0.0, 0.0, 0.0)]), quiet), 0);
        assert_eq!(run_script(rigs(&[("anna", 0.0, -90.0, 0.0)]), quiet), 0);
        // the elbow turned so that the forearm lies through the chest
        assert_eq!(run_script(rigs(&[("anna", 0.0, -90.0, -90.0)]), told), 0);
        // the arm hanging into someone standing close, and not into one an arm's width off
        assert_eq!(run_script(rigs(&[("anna", 0.0, -90.0, 0.0), ("bo", 0.24, 90.0, 0.0)]), told), 0);
        assert_eq!(run_script(rigs(&[("anna", 0.0, -90.0, 0.0), ("bo", 0.6, 90.0, 0.0)]), quiet), 0);
    }

    #[test]
    fn a_hidden_body_is_still_measured_and_clothes_are_not_met_where_their_mesh_lies() {
        let told = "wait 10\nexpect warnings.body 1\nexpect warnings 1";
        let mut world = rigs(&[("anna", 0.0, -90.0, -90.0)]);
        world.set_hidden("anna", true);
        assert_eq!(run_script(world, told), 0, "her forearm still lies through her chest");
        // a skin with no limbs of its own, bent: as a sleeve worn over somebody's arm
        let mut world = rigs(&[("anna", 0.0, -90.0, 0.0)]);
        let body = world.things.iter().find(|t| t.name == "anna").expect("anna").mesh;
        let sleeve = world.mesh(body).part(|_, _| true);
        let sleeve = world.add_mesh(sleeve);
        world.add_static("sleeve", sleeve, Mat4::IDENTITY, None);
        world.set_bones("sleeve", vec![Mat4::IDENTITY; 5]);
        assert_eq!(run_script(world, "wait 10\nexpect warnings 0"), 0);
    }

    #[test]
    fn a_body_that_glides_on_still_legs_and_a_bone_that_snaps_are_told() {
        let run = |mut world: World, moves: fn(&mut World, u32)| {
            let frame = std::cell::Cell::new(0);
            world.on_step(move |w| {
                frame.set(frame.get() + 1);
                moves(w, frame.get());
            });
            run_script(world, "wait 200\nexpect warnings.slide 1\nexpect warnings.snap 0")
        };
        // carried along with its limbs as they were: the lowest of them slides as fast as it goes
        assert_eq!(
            run(rigs(&[("anna", 0.0, -90.0, 0.0)]), |w, n| {
                w.move_thing("anna", rapier3d::prelude::Pose::from_translation(Vec3::X * n as f32 * 0.02));
            }),
            0
        );
        // the arm up in one frame
        let mut snapped = rigs(&[("anna", 0.0, -90.0, 0.0)]);
        snapped.on_step(|w| {
            if w.frame > 100 {
                w.set_bones("anna", vec![Mat4::IDENTITY; 5]);
            }
        });
        assert_eq!(run_script(snapped, "wait 200\nexpect warnings.snap > 0\nexpect warnings.slide 0"), 0);
        // carried the same but all of it up in the air, as between the steps of a run: nothing is planted
        let mut aloft = rigs(&[("anna", 0.0, 0.0, 0.0)]);
        aloft.on_step(|w| {
            w.move_thing("anna", rapier3d::prelude::Pose::from_translation(Vec3::X * w.frame as f32 * 0.02));
            w.set_bones("anna", vec![Mat4::from_translation(Vec3::Y * 0.3); 5]);
        });
        assert_eq!(run_script(aloft, "wait 200\nexpect warnings.slide 0"), 0);
    }

    #[test]
    fn how_a_hand_goes_and_how_near_it_comes_is_there_for_a_script_to_expect() {
        // the arm brought from hanging to straight out in 48 steps, by `share` of the way, past a block at the end of it
        let run = |share: fn(f32) -> f32, told: &str| {
            let mut world = rigs(&[("anna", 0.0, -90.0, 0.0)]);
            let block = world.add_mesh(Mesh::cuboid(Vec3::splat(0.05), [1.0; 3]));
            world.add_static("block", block, Mat4::from_translation(Vec3::new(1.02, 1.4, 0.0)), None);
            let shoulder = Mat4::from_translation(crate::body::tests::rig().0[1].rest);
            let step = std::cell::Cell::new(0);
            world.on_step(move |w| {
                step.set(step.get() + 1);
                let t = share(((step.get() as f32 - 20.0) / 48.0).clamp(0.0, 1.0));
                let arm = shoulder * Mat4::from_rotation_z((90.0 * t - 90.0).to_radians()) * shoulder.inverse();
                w.set_bones("anna", vec![Mat4::IDENTITY, arm, arm, arm, arm]);
            });
            run_script(world, &format!("motion anna to block\nwait 120\n{told}"))
        };
        // as a person moves it: up to speed and down again, once; the finger's end stops 5 cm short of the block
        let eased = |t: f32| t * t * t * (10.0 - 15.0 * t + 6.0 * t * t);
        let told = "expect anna.lefthand.bumps == 1\nexpect anna.lefthand.surge > 1.35\nexpect anna.lefthand.speed > 1.8\nexpect anna.lefthand.speed < 2.3\nexpect anna.lefthand.nearest < 0.06\nexpect anna.lefthand.nearest > 0.04";
        assert_eq!(run(eased, told), 0);
        // it is there still, and never touched; to a spot of the block, its near face, the same
        let told = "expect anna.lefthand.off < 0.06\nexpect anna.lefthand.off > 0.04\nexpect anna.lefthand.held == 0\nmotion anna to block -0.05 0 0\nwait 2\nexpect anna.lefthand.off < 0.06\nexpect anna.lefthand.off > 0.04\nmotion anna to block 0.3 0 0\nwait 2\nexpect anna.lefthand.off > 0.35";
        assert_eq!(run(eased, told), 0);
        // and at one speed, as a machine does
        assert_eq!(run(|t| t, "expect anna.lefthand.surge < 1.25\nexpect anna.lefthand.speed < 1.2"), 0);
        // nothing is told of a hand or a head that is not there
        assert_eq!(run(eased, "expect anna.righthand.speed == 0"), 2);
        assert_eq!(run(eased, "expect anna.head.turn == 0"), 2);
    }

    #[test]
    fn how_far_and_how_fast_a_head_turns_is_told() {
        let mut world = rigs(&[("anna", 0.0, 0.0, 0.0)]);
        // the same skin with a head of its own above the chest
        let mesh = world.things.iter().find(|t| t.name == "anna").expect("anna").mesh;
        let mut head = world.mesh(mesh).part(|_, _| true);
        let mut parts = world.meshes[mesh].parts.to_vec();
        parts.truncate(1);
        parts.push(crate::body::Part { bone: 1, name: "Head".into(), kind: crate::body::Kind::Head, joined: Some(0), ..parts[0].clone() });
        head.parts = parts.into();
        head.skeleton = vec![(None, Vec3::new(0.0, 0.9, 0.0)), (Some(0), Vec3::new(0.0, 1.5, 0.0))];
        head.pulled = world.meshes[mesh].pulled.clone();
        let head = world.add_mesh(head);
        world.add_static("bo", head, Mat4::from_translation(Vec3::X * 2.0), None);
        let step = std::cell::Cell::new(0);
        world.on_step(move |w| {
            step.set(step.get() + 1);
            // to the left by 60 degrees at 90 a second, and held
            let turn = ((step.get() as f32 - 20.0) * 1.5).clamp(0.0, 60.0);
            let neck = Mat4::from_translation(Vec3::new(0.0, 1.5, 0.0));
            w.set_bones("bo", vec![Mat4::IDENTITY, neck * Mat4::from_rotation_y(turn.to_radians()) * neck.inverse()]);
        });
        let told = "motion bo\nwait 90\nexpect bo.head.turn > 59\nexpect bo.head.turn < 61\nexpect bo.head.speed > 85\nexpect bo.head.speed < 95\nexpect bo.head.bumps == 1\nexpect bo.head.surge < 1.25";
        assert_eq!(run_script(world, told), 0);
    }

    #[test]
    fn a_finger_that_snaps_and_a_bone_that_leaps_without_turning_are_told() {
        // from the arm hanging by the side to `to`, in one frame
        let run = |to: fn(&mut [Mat4]), told: &str| {
            let mut world = rigs(&[("anna", 0.0, -90.0, 0.0)]);
            let mut now = world.things.iter().find(|t| t.name == "anna").expect("anna").bones.clone();
            to(&mut now);
            world.on_step(move |w| {
                if w.frame > 100 {
                    w.set_bones("anna", now.clone());
                }
            });
            run_script(world, &format!("wait 200\nexpect warnings.snap {told}"))
        };
        // the finger, which has no part of its own, bent right back at the knuckle
        let finger = |now: &mut [Mat4]| {
            let knuckle = Mat4::from_translation(crate::body::tests::rig().0[4].rest);
            now[4] = now[4] * knuckle * Mat4::from_rotation_z(90f32.to_radians()) * knuckle.inverse();
        };
        assert_eq!(run(finger, "1"), 0, "a finger");
        // the forearm and what hangs from it half a metre off the elbow, turned as they were
        assert_eq!(run(|now| now[2..].iter_mut().for_each(|b| *b = Mat4::from_translation(Vec3::X * 0.5) * *b), "1"), 0, "a forearm");
        // and all of her half a metre up, where she stands
        assert_eq!(run(|now| now.iter_mut().for_each(|b| *b = Mat4::from_translation(Vec3::Y * 0.5) * *b), "1"), 0, "all of her");
        // a breath is neither
        assert_eq!(run(|now| now.iter_mut().for_each(|b| *b = Mat4::from_translation(Vec3::Y * 0.02) * *b), "0"), 0);
    }

    #[test]
    fn a_worse_slide_than_was_accepted_fails_and_an_equal_one_does_not() {
        use crate::script::{Accept, run_file};
        let folder = std::env::temp_dir().join(format!("wayfire-worse-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (script, list) = (folder.join("glide.txt"), folder.join("glide.warnings"));
        std::fs::write(&script, "wait 200\n").unwrap();
        // carried over the ground, its limbs going back by this share of the way
        let glide = |back: f32| {
            let mut world = rigs(&[("anna", 0.0, 0.0, 0.0)]);
            let mut gone = 0.0;
            world.on_step(move |w| {
                gone += 0.02;
                w.move_thing("anna", rapier3d::prelude::Pose::from_translation(Vec3::X * gone));
                w.set_bones("anna", vec![Mat4::from_translation(Vec3::X * -gone * back); 5]);
            });
            world
        };
        let run = |back: f32, accept: Accept| {
            (run_file(glide(back), &script, accept, true), std::fs::read_to_string(&list).unwrap_or_default())
        };
        let as_was = "slide a=anna 0.7\n".to_string();
        assert_eq!(run(0.3, Accept::New), (0, as_was.clone()));
        assert_eq!(run(0.3, Accept::No).0, 0, "the same");
        assert_eq!(run(0.2, Accept::No).0, 0, "0.8 is within a fifth of it");
        assert_eq!(run(0.0, Accept::No).0, 1, "1.0 is not");
        // --accept raises nothing, and lowers what has got better
        assert_eq!(run(0.0, Accept::Less), (1, as_was.clone()));
        assert_eq!(run(0.2, Accept::Less), (0, as_was));
        assert_eq!(run(0.4, Accept::Less), (0, "slide a=anna 0.6\n".into()));
        // a line from before there were measures accepts any, and is given one
        std::fs::write(&list, "slide a=anna\n").unwrap();
        assert_eq!(run(0.0, Accept::No).0, 0);
        assert_eq!(run(0.3, Accept::Less), (0, "slide a=anna 0.7\n".into()));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_hand_in_a_thing_is_told_unless_it_holds_it() {
        // a table, its top at so high, under the hand of an arm that hangs down to 0.64
        let table = |top: f32| {
            let mut world = rigs(&[("anna", 0.0, -90.0, 0.0)]);
            let mesh = world.add_mesh(Mesh::cuboid(Vec3::new(0.1, 0.1, 0.2), [1.0; 3]));
            world.add_static("table", mesh, Mat4::from_translation(Vec3::new(0.2, top - 0.1, 0.0)), None);
            world
        };
        assert_eq!(run_script(table(0.645), "wait 10\nexpect warnings 0"), 0);
        // fingers may be round or in what they hold; the palm may not
        assert_eq!(run_script(table(0.71), "wait 10\nexpect warnings 0"), 0);
        assert_eq!(run_script(table(0.76), "wait 10\nexpect warnings.body 1\nexpect warnings 1"), 0);
        for kind in ["hand", "through"] {
            let mut world = table(0.76);
            world.allow(kind, "table");
            assert_eq!(run_script(world, "wait 10\nexpect warnings 0"), 0);
        }
    }

    #[test]
    fn what_jumps_comes_or_goes_in_view_is_told_unless_the_script_did_it() {
        let world = |what: fn(&mut World)| {
            let mut world = flat();
            let mesh = world.add_mesh(Mesh::cuboid(Vec3::splat(0.2), [1.0; 3]));
            world.add_static("crate", mesh, Mat4::from_translation(Vec3::new(1.5, 0.2, 4.0)), None);
            world.add_player(Vec3::ZERO, 0.0);
            let mut frame = 0;
            world.on_step(move |w| {
                frame += 1;
                if frame == 100 {
                    what(w);
                }
            });
            world
        };
        let quiet = "wait 130\nexpect warnings 0";
        let told = "wait 130\nexpect warnings.pop 1\nexpect warnings 1";
        assert_eq!(run_script(world(|_| {}), quiet), 0);
        let leap: fn(&mut World) = |w| {
            w.move_thing("crate", Pose::from_translation(Vec3::new(-1.5, 0.2, 4.0)));
        };
        assert_eq!(run_script(world(leap), told), 0);
        let go: fn(&mut World) = |w| {
            w.remove_thing("crate");
        };
        assert_eq!(run_script(world(go), told), 0);
        assert_eq!(run_script(world(|_| {}), "wait 100\nput crate -1.5 0.2 4\nwait 30\nexpect warnings 0"), 0);
        let mut allowed = world(go);
        allowed.allow("pop", "crate");
        assert_eq!(run_script(allowed, quiet), 0);
    }

    #[test]
    fn what_is_left_in_the_air_is_told() {
        // a box of 0.4 a side put down with its middle at so high
        let world = |y: f32| {
            let mut world = flat();
            let mesh = world.add_mesh(Mesh::cuboid(Vec3::splat(0.2), [1.0; 3]));
            world.add_static("crate", mesh, Mat4::IDENTITY, None);
            world.add_player(Vec3::new(8.0, 0.0, 8.0), 0.0);
            world.move_thing("crate", Pose::from_translation(Vec3::new(0.0, y, 0.0)));
            world
        };
        let quiet = "wait 200\nexpect warnings 0";
        let told = "wait 200\nexpect warnings.float 1\nexpect warnings 1";
        assert_eq!(run_script(world(0.2), quiet), 0);
        assert_eq!(run_script(world(0.5), told), 0);
        // on a table, drawn and not solid
        let mut on_table = world(0.7);
        let top = on_table.add_mesh(Mesh::cuboid(Vec3::new(0.5, 0.25, 0.5), [1.0; 3]));
        on_table.add_static("table", top, Mat4::from_translation(Vec3::new(0.0, 0.25, 0.0)), None);
        assert_eq!(run_script(on_table, quiet), 0);
        // on two bearers near its middle: a plank has corners only at its ends
        let mut borne = world(0.5);
        let plank = borne.add_mesh(Mesh::cuboid(Vec3::new(1.0, 0.05, 0.1), [1.0; 3]));
        let bearer = borne.add_mesh(Mesh::cuboid(Vec3::new(0.05, 0.2, 0.2), [1.0; 3]));
        for (name, x) in [("bearer", -0.3), ("other", 0.3)] {
            borne.add_static(name, bearer, Mat4::from_translation(Vec3::new(3.0 + x, 0.2, 0.0)), None);
        }
        borne.add_static("plank", plank, Mat4::IDENTITY, None);
        borne.move_thing("plank", Pose::from_translation(Vec3::new(3.0, 0.45, 0.0)));
        assert_eq!(run_script(borne, told), 0, "the crate alone");
        // two that are one thing, drawn as two, do not hold each other up
        let mut doubled = world(0.5);
        let again = doubled.add_mesh(Mesh::cuboid(Vec3::splat(0.2), [0.5; 3]));
        doubled.add_static("skin", again, Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0)), None);
        assert_eq!(run_script(doubled, told), 0);
        // what is hung by its top stays
        let mut hung = world(0.5);
        let cord = hung.add_mesh(Mesh::cuboid(Vec3::new(0.01, 0.5, 0.01), [1.0; 3]));
        hung.add_static("cord", cord, Mat4::from_translation(Vec3::new(0.0, 1.2, 0.0)), None);
        assert_eq!(run_script(hung, quiet), 0);
        // one that turns where it hangs is meant to hang there
        let mut spinning = world(0.5);
        let mut turned = 0.0;
        spinning.on_step(move |w| {
            turned += 0.05;
            let at = Pose::from_parts(Vec3::new(0.0, 0.5, 0.0), crate::math::Quat::from_rotation_y(turned));
            w.move_thing("crate", at);
        });
        assert_eq!(run_script(spinning, quiet), 0);
        // a posed body whose lowest part is 0.9 up, and the same let down to the ground
        assert_eq!(run_script(rigs(&[("anna", 0.0, 0.0, 0.0)]), told), 0);
        let mut down = rigs(&[("anna", 0.0, 0.0, 0.0)]);
        down.move_thing("anna", Pose::from_translation(Vec3::new(0.0, -0.9, 0.0)));
        assert_eq!(run_script(down, quiet), 0);
    }

    #[test]
    fn somebody_in_the_middle_of_a_bush_is_told() {
        let world = |x: f32| {
            let mut world = flat();
            let mesh = world.add_mesh(Mesh::cuboid(Vec3::new(0.6, 0.6, 0.6), [0.2, 0.5, 0.2]));
            let at = vec![Mat4::from_translation(Vec3::new(x, 0.6, 0.0))];
            let levels = vec![(mesh, 100.0)];
            world.add_batch(Batch { name: "bush".into(), levels, instances: at, look: Look::Foliage, shadows: false });
            world.add_player(Vec3::ZERO, 0.0);
            world
        };
        assert_eq!(run_script(world(0.2), "wait 30\nexpect warnings.waded 1\nexpect warnings 1"), 0);
        // its edge only
        assert_eq!(run_script(world(0.8), "wait 30\nexpect warnings 0"), 0);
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
