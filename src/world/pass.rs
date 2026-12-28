//! People getting by one another. A walker with somewhere to go (`Steer::to`) turns aside for whoever is
//! in their way from a few steps off. Where two cannot pass, as in a doorway, one stands aside until the
//! other is by; one who stands in the way of somebody makes room; and nobody stops in a doorway. A game
//! does nothing for any of it, and reads in [`World::passing`] who does it for whom, for a word or a nod.

use super::*;

/// Middles this near are touching, and nobody plans to come nearer than the second.
const TOUCH: f32 = 0.6;
const CLEAR_BY: f32 = 0.74;
/// Metres off at which others are seen to, and seconds ahead.
const SEES: f32 = 4.0;
const AHEAD: f32 = 2.5;
/// The ways tried instead of the straight one, in radians to a side, and the paces.
const TURNS: [f32; 6] = [0.0, 0.3, 0.55, 0.8, 1.1, 1.4];
const PACES: [f32; 3] = [1.0, 0.6, 0.3];
/// Seconds one is leant on, or met by one who cannot get by, before making room.
const LEANT: f32 = 0.35;
/// Seconds one may stand in a doorway.
const STOOD: f32 = 1.0;
/// Seconds one waits aside for somebody who does not come, and at the most.
const IDLE: f32 = 1.5;
const LONGEST: f32 = 10.0;
/// Seconds a meeting is still told of once it is over.
const LINGERS: f32 = 0.5;
/// The widest gap that is a doorway, how far to either side of it is still in it, and how far off
/// somebody may stand without being in the way of who comes out.
const WIDEST: f32 = 1.35;
const IN_IT: f32 = 0.35;
const MOUTH: f32 = 0.85;

/// How a walker is getting by somebody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manner {
    /// Going round them, without stopping.
    Round,
    /// Standing aside for them, or waiting for them to come through first.
    GivesWay,
    /// Held up: they stand in the way, and there is no way round.
    Blocked,
}

/// One walker getting by another, from [`World::passing`].
#[derive(Clone, Debug)]
pub struct Passing {
    pub whom: String,
    pub how: Manner,
    /// Seconds of it so far.
    pub seconds: f32,
}

/// A gap in a wall that one person at a time goes through, from [`World::doorway_at`].
#[derive(Clone, Copy, Debug)]
pub struct Doorway {
    /// Its middle, as high as the feet asked about.
    pub middle: Vec3,
    /// The way through it: a unit of length, over the ground, either way about.
    pub through: Vec3,
    pub wide: f32,
}

impl Doorway {
    /// How far a point is from its middle, along the way through and across it.
    fn off(&self, p: Vec2) -> (f32, f32) {
        let (off, through) = (p - flat(self.middle), flat(self.through));
        (off.dot(through), off.perp_dot(through).abs())
    }

    /// Whether whoever stands there is in the way of who comes through.
    fn blocked_from(&self, p: Vec2) -> bool {
        let (along, across) = self.off(p);
        along.abs() < MOUTH && across < self.wide * 0.5 + 0.3
    }

    /// Whether nobody fits through beside whoever stands there.
    fn filled_from(&self, p: Vec2) -> bool {
        let ((along, across), room) = (self.off(p), (self.wide * 0.5 - 0.3).max(0.0));
        along.hypot(across + room) < TOUCH + 0.04
    }
}

/// Out of the way for a while.
#[derive(Clone, Copy)]
struct Aside {
    spot: Vec2,
    /// Where they left their way, to go back to it; none for one who was only standing about.
    from: Option<Vec2>,
    /// Where they were and where they were going, and which way the other goes.
    was: Vec2,
    to: Option<Vec3>,
    way: Vec2,
    /// Where the other was.
    at: Vec2,
    seconds: f32,
    idle: f32,
    back: bool,
}

#[derive(Default)]
pub(super) struct Pass {
    /// Whom they are getting by, how and for how long, and seconds until that is over.
    met: Option<(RigidBodyHandle, Manner, f32)>,
    left: f32,
    /// The side they go round on: 1 is their right.
    side: f32,
    aside: Option<Aside>,
    leant: f32,
    stood: f32,
    /// Seconds before a place to stand aside is looked for again.
    retry: f32,
    /// The doorway they stand in, where they were when it was looked for, and when; and the one they come to.
    door: Option<(Vec2, u64, Option<Doorway>)>,
    ahead: Option<(u64, Option<Doorway>)>,
    /// Whether the one in the way fills a doorway, who that is, and when it was looked at.
    fills: Option<(u64, RigidBodyHandle, bool)>,
}

/// Somebody else, as one getting by them sees them.
struct Other {
    j: usize,
    body: RigidBodyHandle,
    at: Vec2,
    going: Vec2,
    /// The way they want to go, a unit long or nothing.
    wish: Vec2,
    to: Option<Vec2>,
    player: bool,
    held: bool,
    facing: Vec2,
}

fn flat(v: Vec3) -> Vec2 {
    Vec2::new(v.x, v.z)
}

fn yaw(v: Vec2) -> f32 {
    v.x.atan2(v.y)
}

/// How near a point is to the line between two others.
fn beside(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let along = ((p - a).dot(b - a) / a.distance_squared(b).max(1e-6)).clamp(0.0, 1.0);
    p.distance(a.lerp(b, along))
}

impl Pass {
    fn tell(&mut self, whom: RigidBodyHandle, how: Manner) {
        let seconds = self.met.filter(|m| m.0 == whom && m.1 == how).map_or(0.0, |m| m.2);
        (self.met, self.left) = (Some((whom, how, seconds + DT)), LINGERS);
    }

    fn how(&self, whom: RigidBodyHandle) -> Option<Manner> {
        self.met.filter(|m| m.0 == whom).map(|m| m.1)
    }
}

impl World {
    /// How a walker is getting by somebody just now, if they are: whom, and whether they go round them,
    /// give way to them or are held up by them. The engine does the walking; the game may have them say
    /// "after you", look round or nod. Never of the player, who goes where the controls say. A script
    /// reads `anna.passing`: 0 for nobody, then 1 to 3 as in [`Manner`].
    ///
    /// It is so for whoever is steered with a [`Steer::to`], and for whoever stands about, unless
    /// [`Steer::stays`]; not for one held in a pose or walking light. `allow("doorway", name)` is for one
    /// who is meant to stand in a doorway, as a guard.
    pub fn passing(&self, name: &str) -> Option<Passing> {
        let (whom, how, seconds) = self.walker(name)?.pass.met?;
        let whom = self.walkers.iter().find(|w| w.body == whom)?.name.clone();
        Some(Passing { whom, how, seconds })
    }

    /// The doorway that somebody with their feet here stands in: walls close by on both sides at the
    /// height of a chest, room before and behind, and something overhead. A game asks it before it
    /// sends anybody to stand somewhere.
    pub fn doorway_at(&self, feet: Vec3) -> Option<Doorway> {
        let chest = feet + Vec3::Y * 1.2;
        let mut best: Option<Doorway> = None;
        for k in 0..8 {
            let (s, c) = (k as f32 * std::f32::consts::FRAC_PI_8).sin_cos();
            let (across, through) = (Vec3::new(c, 0.0, s), Vec3::new(-s, 0.0, c));
            for off in [0.0, 0.5, -0.5, 1.0, -1.0].map(|o| o * IN_IT) {
                let from = chest + through * off;
                let Some((_, one)) = self.cast(from, across, WIDEST) else { continue };
                let Some((_, two)) = self.cast(from, -across, WIDEST - one) else { continue };
                let wide = one + two;
                if wide > TOUCH && best.is_none_or(|b| wide < b.wide - 1e-3) {
                    best = Some(Doorway { middle: from + across * (one - two) * 0.5 - Vec3::Y * 1.2, through, wide });
                }
            }
        }
        let door = best?;
        let middle = door.middle + Vec3::Y * 1.2;
        let side = Vec3::new(door.through.z, 0.0, -door.through.x);
        // a passage is as narrow a step on; a shut door or a niche goes nowhere
        let opens = |way: Vec3| {
            let on = middle + way * 0.8;
            let reach = door.wide + 0.4;
            self.cast(middle, way, 0.8).is_none()
                && [side, -side].map(|s| self.cast(on, s, reach).map_or(reach, |hit| hit.1)).iter().sum::<f32>() >= reach
        };
        (opens(door.through) && opens(-door.through) && self.cast(middle, Vec3::Y, 2.5).is_some()).then_some(door)
    }

    /// Whether this one gets by others by themselves: on their feet and not at anything else.
    fn gets_by(&self, i: usize, order: &Steer) -> bool {
        let w = &self.walkers[i];
        w.name != "player" && !order.stays && !order.jump && !w.light && w.grounded && self.afoot(i) && !self.stopped(&w.name)
    }

    fn afoot(&self, i: usize) -> bool {
        let w = &self.walkers[i];
        w.climbing.is_none() && w.vault.is_none() && w.tumble.is_none() && w.low.is_none() && self.swimming(&w.name).is_none() && self.on_ladder(&w.name).is_none()
    }

    /// What a walker does this step: as told, but for whoever is in the way.
    pub(super) fn pass_by(&mut self, i: usize, order: Steer) -> Steer {
        let mut pass = std::mem::take(&mut self.walkers[i].pass);
        if !self.gets_by(i, &order) {
            // (off the floor for a step, or in a blow, they are still at it)
            if self.afoot(i) && !order.stays {
                self.walkers[i].pass = pass;
            }
            return order;
        }
        pass.left -= DT;
        pass.retry -= DT;
        if pass.left <= 0.0 && pass.aside.is_none() {
            pass.met = None;
        }
        let order = self.get_by(i, order, &mut pass);
        self.walkers[i].pass = pass;
        order
    }

    fn get_by(&self, i: usize, order: Steer, pass: &mut Pass) -> Steer {
        let w = &self.walkers[i];
        let feet = self.feet_of(w);
        let here = flat(feet);
        let others = self.others_near(i, feet);
        if let Some(aside) = pass.aside.take() {
            if let Some(order) = self.stand_aside(here, order, pass, aside, &others) {
                return order;
            }
        }
        let go = Vec2::new(order.go.x, order.go.z);
        if go.length() < 0.01 {
            self.stand_about(i, feet, order, pass, &others);
        } else if let Some(to) = order.to {
            (pass.leant, pass.stood) = (0.0, 0.0);
            if !others.is_empty() {
                return self.go_by(i, feet, order, to, pass, &others);
            }
        }
        order
    }

    fn others_near(&self, i: usize, feet: Vec3) -> Vec<Other> {
        let me = flat(feet);
        let near = self.walkers.iter().enumerate().filter(|&(j, _)| j != i).filter_map(|(j, w)| {
            let p = self.physics.bodies[w.body].translation();
            let (at, up) = (flat(p), p.y - 0.9 - feet.y);
            if at.distance(me) > SEES || up.abs() > 1.2 || !self.afoot(j) {
                return None;
            }
            let player = w.name == "player";
            let to = w.steer.to.map(flat);
            let wish = match (player, w.held) {
                (true, false) => flat(self.wish),
                (_, true) => to.map_or(Vec2::ZERO, |to| to - at),
                _ if w.pass.aside.is_some() => Vec2::ZERO,
                _ => flat(w.steer.go),
            };
            let facing = Vec2::new(w.facing.sin(), w.facing.cos());
            Some(Other { j, body: w.body, at, going: flat(w.velocity), wish: wish.normalize_or_zero(), to, player, held: w.held, facing })
        });
        near.collect()
    }

    /// Whether nothing is between two people at the height of a chest.
    fn in_sight(&self, a: Vec2, b: Vec2, y: f32) -> bool {
        let (a, b) = (Vec3::new(a.x, y + 1.2, a.y), Vec3::new(b.x, y + 1.2, b.y));
        self.cast(a, (b - a).normalize_or_zero(), a.distance(b)).is_none()
    }

    /// The doorway one is in, looked for again only once they have moved, or a door has had time to.
    fn door_here(&self, feet: Vec3, pass: &mut Pass) -> Option<Doorway> {
        let here = flat(feet);
        match pass.door {
            Some((at, when, door)) if at.distance(here) < 0.05 && self.frame < when + 60 => door,
            _ => {
                let door = self.doorway_at(feet);
                pass.door = Some((here, self.frame, door));
                door
            }
        }
    }

    /// The doorway one going `way` comes to within so many metres.
    fn door_ahead(&self, feet: Vec3, way: Vec2, far: f32, pass: &mut Pass) -> Option<Doorway> {
        if let Some((when, door)) = pass.ahead && self.frame < when + 12 {
            return door;
        }
        let door = self.door_along(feet, way, far);
        pass.ahead = Some((self.frame, door));
        door
    }

    fn door_along(&self, feet: Vec3, way: Vec2, far: f32) -> Option<Doorway> {
        let steps = (far / 0.35).floor() as usize;
        (0..=steps).find_map(|k| self.doorway_at(feet + Vec3::new(way.x, 0.0, way.y) * k as f32 * 0.35))
    }

    /// Whether somebody stands so that nobody gets through the doorway behind them.
    fn fills_door(&self, o: &Other, y: f32, way: Vec2, pass: &mut Pass) -> bool {
        if o.going.length() > 0.2 {
            return false;
        }
        match pass.fills {
            Some((when, body, fills)) if body == o.body && self.frame < when + 12 => fills,
            _ => {
                let fills = self.door_along(Vec3::new(o.at.x, y, o.at.y), way, 0.7).is_some_and(|door| door.filled_from(o.at) && way.dot(flat(door.through)).abs() > 0.4);
                pass.fills = Some((self.frame, o.body, fills));
                fills
            }
        }
    }

    /// One who stands about: out of a doorway, and out of the way of whoever cannot get by.
    fn stand_about(&self, i: usize, feet: Vec3, order: Steer, pass: &mut Pass, others: &[Other]) {
        let (me, here) = (&self.walkers[i], flat(feet));
        let mine = Vec2::new(me.facing.sin(), me.facing.cos());
        // two at something together, as talking close by, are left at it by all but each other, though not in a doorway
        let with = others.iter().find(|o| {
            let off = o.at - here;
            off.length() < 0.95 && off.dot(mine) > 0.5 * off.length() && -off.dot(o.facing) > 0.5 * off.length()
        });
        let wants_by = |o: &&Other| {
            let off = here - o.at;
            let at_me = off.length() < TOUCH + 0.2 && o.wish.dot(off.normalize_or_zero()) > 0.7;
            match () {
                _ if o.player => at_me && o.going.length() < 0.3,
                _ if o.held => o.wish != Vec2::ZERO && off.length() < TOUCH + 0.3,
                _ => self.walkers[o.j].pass.how(me.body) == Some(Manner::Blocked),
            }
        };
        let leans = others.iter().find(wants_by).filter(|o| with.is_none_or(|w| w.j == o.j));
        pass.leant = if leans.is_some() { pass.leant + DT } else { 0.0 };
        let door = if me.speed < 0.1 && !self.allowed("doorway", &me.name) { self.door_here(feet, pass) } else { None };
        pass.stood = if door.is_some() { pass.stood + DT } else { 0.0 };
        let comes = door.and_then(|d| others.iter().find(|o| heads_through(o, &d, 1.8)));
        let whom = leans.filter(|_| pass.leant > LEANT).or(comes);
        if pass.retry <= 0.0 && (whom.is_some() || pass.stood > STOOD) {
            self.set_aside(i, feet, order, pass, whom, door, others, Manner::GivesWay);
        }
    }

    /// Find somewhere out of the way and set off there. Whether there was anywhere.
    fn set_aside(&self, i: usize, feet: Vec3, order: Steer, pass: &mut Pass, whom: Option<&Other>, door: Option<Doorway>, others: &[Other], how: Manner) -> bool {
        let Some(spot) = self.aside_spot(i, feet, whom, door, others) else {
            pass.retry = 0.5;
            return false;
        };
        let (here, way) = (flat(feet), whom.map_or(Vec2::ZERO, |o| o.wish));
        let going = order.go.with_y(0.0) != Vec3::ZERO;
        let at = whom.map_or(here, |o| o.at);
        pass.aside = Some(Aside { spot, from: going.then_some(here), was: here, to: order.to, way, at, seconds: 0.0, idle: 0.0, back: false });
        (pass.leant, pass.stood) = (0.0, 0.0);
        if let Some(o) = whom {
            pass.tell(o.body, how);
        }
        true
    }

    /// On the way to a place out of the way, waiting there, or on the way back; none once it is over.
    fn stand_aside(&self, here: Vec2, order: Steer, pass: &mut Pass, mut a: Aside, others: &[Other]) -> Option<Steer> {
        // sent somewhere else meanwhile
        let same = match (a.to, order.to) {
            (Some(was), Some(now)) => was.distance(now) < 0.7,
            (None, Some(_)) => false,
            _ => true,
        };
        if !same {
            return None;
        }
        a.seconds += DT;
        let met = pass.met;
        let whom = met.and_then(|m| others.iter().find(|o| o.body == m.0));
        let there = a.spot.distance(here) < 0.08 || a.seconds > 2.5;
        if !a.back {
            let over = match (whom, met) {
                // (nobody in particular: only out of the doorway)
                (None, _) => there,
                (Some(o), Some((_, Manner::Blocked, _))) => o.at.distance(a.at) > 0.6 || a.seconds > 4.0,
                (Some(o), _) => {
                    a.idle = if o.wish == Vec2::ZERO && o.going.length() < 0.1 { a.idle + DT } else { 0.0 };
                    let gone = o.wish.dot(o.at - here) > 0.0 && o.at.distance(here) > 1.1;
                    gone || (o.at - a.was).dot(a.way) > 0.45 || a.idle > IDLE || a.seconds > LONGEST
                }
            };
            if over && (there || whom.is_some()) {
                (a.spot, a.back, a.seconds) = (a.from?, true, 0.0);
            }
        } else if there {
            return None;
        }
        if let (Some((body, how, _)), false) = (met, a.back) {
            pass.tell(body, how);
        }
        let off = a.spot - here;
        let far = off.length();
        let go = if far > 0.08 { off / far * (far * 2.5 + 0.2).min(1.0) } else { Vec2::ZERO };
        let face = whom.filter(|_| !a.back).map(|o| yaw(o.at - here)).or(order.face);
        pass.aside = Some(a);
        Some(Steer { go: Vec3::new(go.x, 0.0, go.y), run: false, face, jump: false, ..order })
    }

    /// The nearest place to stand that is in nobody's way: not in the doorway, nor on the way of `whom`.
    fn aside_spot(&self, i: usize, feet: Vec3, whom: Option<&Other>, door: Option<Doorway>, others: &[Other]) -> Option<Vec2> {
        let here = flat(feet);
        // where the other will be going: up to the doorway, out of it, and on
        let mut way: Vec<Vec2> = Vec::new();
        if let Some(o) = whom {
            way.push(o.at);
            let mut last = o.at;
            if let Some(d) = door.filter(|d| heads_through(o, d, 3.0)) {
                let on = flat(d.through) * (flat(d.middle) - o.at).dot(flat(d.through)).signum();
                last = flat(d.middle) + on * 0.9;
                way.extend([flat(d.middle), last]);
            }
            // (their next steps may not be straight for where they are going)
            if way.len() == 1 {
                last += o.wish * 0.9;
                way.push(last);
            }
            let on = o.to.map(|to| to - last).filter(|to| to.length() > 0.3).map_or(o.wish, |to| to.normalize());
            way.push(last + on * 1.2);
        }
        let wet = self.water_depth(feet).max(0.2);
        let y = feet.y;
        let at = |p: Vec2| Vec3::new(p.x, y, p.y);
        let good = |p: Vec2| {
            let off = p - here;
            let samples = (off.length() / 0.25).ceil() as usize;
            !door.is_some_and(|d| d.blocked_from(p))
                && way.windows(2).all(|leg| beside(p, leg[0], leg[1]) > CLEAR_BY - 0.04)
                && others.iter().all(|o| o.at.distance(p) > TOUCH + 0.08 && (off.length() < 0.1 || beside(o.at, here, p) > TOUCH.min(o.at.distance(here)) - 0.02))
                && (1..=samples).all(|k| self.room_at(at(here + off * (k as f32 / samples as f32)), if k == samples { 0.3 } else { 0.24 }))
                && self.in_sight(here, p, y)
                && self.floor_below(at(p) + Vec3::Y * 0.6).is_some_and(|floor| (floor - y).abs() < 0.3 && self.water_depth(at(p).with_y(floor)) <= wet)
        };
        // stood where they are, if that is out of the way already, which it is not for one held up by them
        let holds = whom.is_some_and(|o| self.walkers[o.j].pass.how(self.walkers[i].body) == Some(Manner::Blocked));
        if way.len() > 1 && !holds && good(here) {
            return Some(here);
        }
        // (as they face first, so that the same place is found whichever way the world lies)
        let first = self.walkers[i].facing;
        [0.45f32, 0.65, 0.85, 1.05, 1.3, 1.6, 2.0, 2.5].into_iter().find_map(|r| {
            let round = (0..16).map(|k| if k % 2 == 0 { k / 2 } else { -(k + 1) / 2 }).map(|k| first + k as f32 * std::f32::consts::FRAC_PI_8);
            round.map(|a| here + Vec2::new(a.sin(), a.cos()) * r).find(|&p| good(p))
        })
    }

    /// One on their way: round whoever is in it, and after whoever comes through a doorway first.
    fn go_by(&self, i: usize, feet: Vec3, order: Steer, to: Vec3, pass: &mut Pass, others: &[Other]) -> Steer {
        let (me, here, to) = (&self.walkers[i], flat(feet), flat(to));
        let go = Vec2::new(order.go.x, order.go.z).clamp_length_max(1.0);
        let (way, full) = (go.normalize(), if order.run { me.speeds[1] } else { me.speeds[0] });
        let speed = go.length() * full;
        let left = to.distance(here);
        // somebody coming the other way, with a doorway between: one of the two goes first
        let coming = others.iter().filter(|o| !o.held && o.wish.dot(way) < 0.5 && (o.at - here).dot(way) > 0.0 && (o.wish != Vec2::ZERO));
        if coming.clone().next().is_some()
            && pass.retry <= 0.0
            && let Some(door) = self.door_ahead(feet, way, left.min(1.9), pass)
        {
            let off = door.off(here).0;
            let mine = here.distance(flat(door.middle));
            let first = |o: &Other| {
                let theirs = o.at.distance(flat(door.middle));
                let opposite = door.off(o.at).0 * off < 0.0 || door.off(o.at).0.abs() < IN_IT;
                let yields = self.walkers[o.j].pass.how(me.body) == Some(Manner::GivesWay);
                opposite && !yields && heads_through(o, &door, 1.9) && (o.player || theirs < mine - 0.15 || theirs < mine + 0.15 && o.j < i)
            };
            if off.abs() > IN_IT
                && let Some(o) = coming.clone().find(|o| first(o))
                && self.set_aside(i, feet, order, pass, Some(o), Some(door), others, Manner::GivesWay)
            {
                let aside = pass.aside.take().expect("just set");
                return self.stand_aside(here, order, pass, aside, others).unwrap_or(order);
            }
        }
        // whether they would come too near going at `v`
        let ends = (left / speed.max(0.1)).min(AHEAD);
        let meets = |o: &Other, v: Vec2, clear: f32| {
            let (off, closing) = (o.at - here, v - o.going);
            let t = (off.dot(closing) / closing.length_squared().max(1e-6)).clamp(0.0, ends);
            let near = (off - closing * t).length();
            // (one in a seat is as near as the seat lets others by; and nobody is kept further off than they
            // are to end up from them)
            let clear = if o.held { clear - 0.14 } else { clear };
            near < clear.min(o.at.distance(to) - 0.03).min(off.length() - 0.005)
        };
        let Some(o) = others.iter().filter(|o| meets(o, way * speed, CLEAR_BY)).min_by(|a, b| a.at.distance(here).total_cmp(&b.at.distance(here))) else {
            return order;
        };
        if !self.in_sight(here, o.at, feet.y) {
            return order;
        }
        if pass.how(o.body).is_none() || pass.side == 0.0 {
            // away from the side they are on; straight ahead, each to their own left
            let on = way.perp_dot((o.at - here).normalize_or_zero());
            pass.side = if on < -0.12 { 1.0 } else { -1.0 };
        }
        // round one who fills the doorway is only up against the wall beside it
        let fills = self.fills_door(o, feet.y, way, pass);
        let mut best = (f32::MAX, 0.0, 1.0);
        let turns = TURNS.into_iter().flat_map(|t| [t * pass.side, -t * pass.side]);
        for turn in turns.filter(|_| !fills) {
            let aim = Vec2::from_angle(turn).rotate(way);
            let mut squeeze = 0.0;
            if turn != 0.0 {
                let fits = |r: f32| [0.35, 0.7].iter().all(|&d| self.room_at(Vec3::new(here.x + aim.x * d, feet.y, here.y + aim.y * d), r));
                let room = fits(0.26);
                // (hard by a wall they would catch on whatever stands out from it)
                squeeze = if room && !fits(0.36) { 0.6 } else { 0.0 };
                let on = Vec3::new(here.x + aim.x * 0.5, feet.y + 0.6, here.y + aim.y * 0.5);
                if !room || self.floor_below(on).is_none_or(|floor| (floor - feet.y).abs() > 0.35) {
                    continue;
                }
            }
            for pace in PACES {
                let clears = |clear: f32| !others.iter().any(|o| meets(o, aim * speed * pace, clear));
                // (squeezing by if there is no other way)
                let tight = !clears(CLEAR_BY);
                if tight && !clears(TOUCH + 0.04) {
                    continue;
                }
                let cost = turn.abs() + (1.0 - pace) * 1.2 + if turn * pass.side < 0.0 { 0.35 } else { 0.0 } + if tight { 3.0 } else { 0.0 } + squeeze;
                if cost < best.0 {
                    best = (cost, turn, pace);
                }
            }
        }
        if best.0 < f32::MAX {
            if best.1 != 0.0 {
                pass.tell(o.body, Manner::Round);
            }
            let aim = Vec2::from_angle(best.1).rotate(go) * best.2;
            return Steer { go: Vec3::new(aim.x, 0.0, aim.y), ..order };
        }
        // no way by: up to them and no further
        let off = o.at.distance(here);
        let follows = o.going.dot(way) > 0.3;
        if off < 1.3 && !follows {
            pass.tell(o.body, Manner::Blocked);
            let seconds = pass.met.map_or(0.0, |m| m.2);
            // one of two face to face goes back for the other, and nobody waits in a doorway
            let meets_me = o.wish.dot(here - o.at) > 0.5 * off;
            let first = o.player || o.j < i;
            let door = if me.speed < 0.1 { self.door_here(feet, pass) } else { None };
            let backs = meets_me && first && seconds > LEANT;
            if (backs || door.is_some() && seconds > STOOD) && pass.retry <= 0.0 {
                let how = if backs { Manner::GivesWay } else { Manner::Blocked };
                self.set_aside(i, feet, order, pass, Some(o), door, others, how);
            }
        }
        let pace = ((off - CLEAR_BY - 0.06) / 0.6).clamp(0.0, 1.0);
        Steer { go: order.go * pace, ..order }
    }
}

/// Whether somebody means to go through a doorway they are in, or within so far of.
fn heads_through(o: &Other, door: &Doorway, within: f32) -> bool {
    let off = flat(door.middle) - o.at;
    let through = o.wish.dot(flat(door.through)).abs();
    let (along, across) = door.off(o.at);
    o.wish != Vec2::ZERO && off.length() < within && if along.abs() < IN_IT && across < door.wide * 0.5 { through > 0.4 } else { o.wish.dot(off.normalize_or_zero()) > 0.75 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Level ground, and a wall across it at z = 0 with a gap 90 cm wide at x = 0 and a lintel over it.
    fn walled() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(16, 2.0, |_, _| 0.0));
        for (name, x) in [("left", -2.45), ("right", 2.45)] {
            world.add_box(name, Vec3::new(x, 1.3, 0.0), Vec3::new(2.0, 1.3, 0.08), [1.0; 3], false);
        }
        world.add_box("lintel", Vec3::new(0.0, 2.35, 0.0), Vec3::new(0.45, 0.25, 0.08), [1.0; 3], false);
        world.add_player(Vec3::new(9.0, 0.0, 9.0), 0.0);
        world
    }

    fn at(world: &World, name: &str) -> Vec2 {
        flat(world.walker_motion(name).expect("a walker").feet)
    }

    /// Straight for the goal, by way of the gap if the wall is between: all that a game says.
    fn send(world: &mut World, name: &str, to: Vec2) {
        let here = at(world, name);
        let next = if here.y * to.y < 0.0 && here.y.abs() > 0.2 { Vec2::new(0.0, -0.3 * here.y.signum()) } else { to };
        let off = next - here;
        let go = off.normalize_or_zero() * if to.distance(here) < 0.15 { 0.0 } else { 1.0 };
        world.steer(name, Steer { go: Vec3::new(go.x, 0.0, go.y), to: Some(Vec3::new(to.x, 0.0, to.y)), ..Default::default() });
    }

    /// Steps until both are there, or none: with the nearest they came, the longest either stood in the
    /// gap, and all that was told of either.
    fn cross(world: &mut World, people: [(&str, Vec2); 2], steps: usize) -> (Option<usize>, f32, usize, Vec<Manner>) {
        let (mut near, mut longest, mut stood, mut told) = (f32::MAX, 0, [0; 2], Vec::new());
        for step in 0..steps {
            people.iter().for_each(|&(name, to)| send(world, name, to));
            world.step(&Input::default());
            near = near.min(at(world, people[0].0).distance(at(world, people[1].0)));
            for (k, (name, _)) in people.iter().enumerate() {
                let motion = world.walker_motion(name).expect("a walker");
                let waits = motion.speed < 0.1 && world.doorway_at(motion.feet).is_some();
                stood[k] = if waits { stood[k] + 1 } else { 0 };
                longest = longest.max(stood[k]);
                told.extend(world.passing(name).map(|p| p.how).filter(|how| !told.contains(how)).into_iter().collect::<Vec<_>>());
            }
            if people.iter().all(|&(name, to)| at(world, name).distance(to) < 0.2) {
                return (Some(step), near, longest, told);
            }
        }
        (None, near, longest, told)
    }

    #[test]
    fn a_gap_in_a_wall_is_a_doorway_and_open_floor_is_not() {
        let mut world = walled();
        world.step(&Input::default());
        let door = world.doorway_at(Vec3::new(0.2, 0.0, 0.1)).expect("a doorway");
        assert!((door.wide - 0.9).abs() < 0.03 && door.middle.x.abs() < 0.03 && door.through.z.abs() > 0.99, "{door:?}");
        assert!(world.doorway_at(Vec3::new(0.0, 0.0, 1.0)).is_none());
        assert!(world.doorway_at(Vec3::new(1.5, 0.0, 0.4)).is_none());
        assert!(world.doorway_at(Vec3::new(5.0, 0.0, 5.0)).is_none());
    }

    #[test]
    fn two_who_meet_go_round_each_other_and_neither_stops() {
        for aside in [0.0, 0.2, -0.3] {
            let mut world = walled();
            world.add_walker("anna", Vec3::new(0.0, 0.0, 1.5), 0.0);
            world.add_walker("ben", Vec3::new(aside, 0.0, 9.0), 180.0);
            let (done, near, _, told) = cross(&mut world, [("anna", Vec2::new(0.0, 9.0)), ("ben", Vec2::new(aside, 1.5))], 600);
            // 7.5 m at 1.8 m/s is 250 steps
            assert!(done.is_some_and(|n| n < 300) && near > 0.68 && told == [Manner::Round], "{aside}: {done:?} {near} {told:?}");
        }
    }

    #[test]
    fn one_who_stands_is_gone_round_without_a_stop() {
        let mut world = walled();
        world.move_thing("player", Pose::from_translation(Vec3::new(0.1, 0.0, 5.0)));
        world.add_walker("anna", Vec3::new(0.0, 0.0, 1.5), 0.0);
        let mut slowest = f32::MAX;
        for step in 0..300 {
            send(&mut world, "anna", Vec2::new(0.0, 9.0));
            world.step(&Input::default());
            if (30..220).contains(&step) {
                slowest = slowest.min(world.walker_motion("anna").expect("anna").speed);
            }
        }
        assert!(at(&world, "anna").distance(Vec2::new(0.0, 9.0)) < 0.2 && slowest > 1.0, "{slowest}");
    }

    #[test]
    fn at_a_doorway_one_goes_first_and_nobody_stands_in_it() {
        for (one, two) in [(3.0, -3.0), (2.0, -3.0), (3.0, -2.2), (1.0, -1.2)] {
            let mut world = walled();
            world.add_walker("anna", Vec3::new(0.0, 0.0, one), 180.0);
            world.add_walker("ben", Vec3::new(0.0, 0.0, two), 0.0);
            let (done, near, stood, told) = cross(&mut world, [("anna", Vec2::new(0.0, -4.0)), ("ben", Vec2::new(0.0, 4.0))], 900);
            assert!(done.is_some_and(|n| n < 600) && near > 0.6 && stood < 60, "{one} {two}: {done:?} {near} {stood} {told:?}");
            assert!(told.contains(&Manner::GivesWay), "{one} {two}: {told:?}");
        }
    }

    #[test]
    fn whoever_stands_in_a_doorway_moves_out_of_it_and_a_guard_does_not() {
        let script = "wait 300\nexpect warnings.doorway";
        let stood = |guard: bool| {
            let mut world = walled();
            world.add_walker("anna", Vec3::new(0.1, 0.0, 0.0), 0.0);
            if guard {
                world.allow("doorway", "anna");
            }
            for _ in 0..200 {
                world.step(&Input::default());
            }
            let feet = world.walker_motion("anna").expect("anna").feet;
            (world.doorway_at(feet).is_some(), flat(feet))
        };
        assert!(!stood(false).0 && stood(true).0, "{:?}", stood(false));
        // told to stay there she is told of, unless the game means it
        for (allowed, warned) in [(false, 1), (true, 0)] {
            let mut world = walled();
            world.add_walker("anna", Vec3::new(0.1, 0.0, 0.0), 0.0);
            world.steer("anna", Steer { stays: true, ..Default::default() });
            if allowed {
                world.allow("doorway", "anna");
            }
            assert_eq!(crate::run_script(world, &format!("{script} {warned}")), 0);
        }
    }

    #[test]
    fn two_talking_in_a_doorway_take_it_out_of_there() {
        let mut world = walled();
        world.move_thing("player", Pose::from_translation(Vec3::new(0.0, 0.0, 0.85)));
        world.add_walker("anna", Vec3::new(0.0, 0.0, 0.0), 0.0);
        world.steer("player", Steer { face: Some(std::f32::consts::PI), ..Default::default() });
        for _ in 0..240 {
            world.steer("anna", Steer { face: Some(0.0), ..Default::default() });
            world.step(&Input::default());
        }
        assert!(world.doorway_at(world.walker_motion("anna").expect("anna").feet).is_none(), "{:?}", at(&world, "anna"));
    }

    #[test]
    fn one_held_in_a_pose_is_gone_round_too() {
        let mut world = walled();
        world.add_walker("ben", Vec3::new(0.1, 0.0, 5.0), 0.0);
        world.add_walker("anna", Vec3::new(0.0, 0.0, 1.5), 0.0);
        let mut near = f32::MAX;
        for _ in 0..300 {
            world.hold_walker("ben", Vec3::new(0.1, 0.0, 5.0), 0.0, &[]);
            send(&mut world, "anna", Vec2::new(0.0, 9.0));
            world.step(&Input::default());
            near = near.min(at(&world, "anna").distance(at(&world, "ben")));
        }
        assert!(at(&world, "anna").distance(Vec2::new(0.0, 9.0)) < 0.2 && near > 0.55, "{near}");
    }

    #[test]
    fn one_who_fills_a_doorway_is_waited_for_and_not_gone_round_into_the_wall() {
        let mut world = walled();
        world.move_thing("player", Pose::from_translation(Vec3::new(0.0, 0.0, 0.4)));
        world.add_walker("anna", Vec3::new(-0.6, 0.0, 3.0), 180.0);
        let mut told = Vec::new();
        for _ in 0..240 {
            send(&mut world, "anna", Vec2::new(0.0, -3.0));
            world.step(&Input::default());
            told.extend(world.passing("anna").map(|p| p.how));
        }
        let off = at(&world, "anna").distance(at(&world, "player"));
        assert!(told.last() == Some(&Manner::Blocked) && !told.contains(&Manner::Round) && (0.62..1.2).contains(&off), "{off} {:?}", told.last());
        world.move_thing("player", Pose::from_translation(Vec3::new(9.0, 0.0, 9.0)));
        for _ in 0..300 {
            send(&mut world, "anna", Vec2::new(0.0, -3.0));
            world.step(&Input::default());
        }
        assert!(at(&world, "anna").distance(Vec2::new(0.0, -3.0)) < 0.2, "{}", at(&world, "anna"));
    }

    #[test]
    fn a_goal_right_by_somebody_is_come_to_without_walking_through_them() {
        let mut world = walled();
        world.add_walker("ben", Vec3::new(0.1, 0.0, 5.0), 0.0);
        world.add_walker("anna", Vec3::new(0.0, 0.0, 1.5), 0.0);
        let (mut near, goal) = (f32::MAX, Vec2::new(0.0, 5.6));
        for _ in 0..300 {
            world.hold_walker("ben", Vec3::new(0.1, 0.0, 5.0), 0.0, &[]);
            send(&mut world, "anna", goal);
            world.step(&Input::default());
            near = near.min(at(&world, "anna").distance(at(&world, "ben")));
        }
        assert!(at(&world, "anna").distance(goal) < 0.2 && near > 0.5, "{:?} {near}", at(&world, "anna"));
    }

    #[test]
    fn who_stands_in_the_way_makes_room_for_the_player_unless_told_to_stay() {
        for stays in [false, true] {
            let mut world = walled();
            world.move_thing("player", Pose::from_translation(Vec3::new(0.0, 0.0, -2.5)));
            world.camera.yaw = 0.0;
            world.add_walker("anna", Vec3::new(0.0, 0.0, 0.9), 180.0);
            world.steer("anna", Steer { stays, ..Default::default() });
            let mut gave = false;
            for _ in 0..240 {
                world.step(&Input { forward: 1.0, ..Default::default() });
                gave |= world.passing("anna").is_some_and(|p| p.how == Manner::GivesWay && p.whom == "player");
            }
            assert!(gave != stays && (at(&world, "player").y > 2.0) != stays, "{stays}: {} {:?}", at(&world, "player"), at(&world, "anna"));
        }
    }
}
