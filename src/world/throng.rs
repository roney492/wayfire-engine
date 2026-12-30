//! A throng: the people of a place who are only passers-by. They walk along the ways they are given, or
//! stay where they are and do one thing, and are seen, gone round and stopped for, and no more: whoever is
//! to be talked with, struck or remembered is a walker (`World::add_walker`).
//!
//! One may also be free to choose among the pastimes that are offered (`Throng::offer`): it goes there, does
//! that a while and chooses again. The game may have any of them react (`act`, `push`), go somewhere (`send`)
//! and come back (`recall`), and hears of the player coming up to one or walking into one (`met`).
//!
//! What they do is worked out once, before the game starts, as rounds of poses, so that a step costs each
//! of them a place on a line and a look into a table. The further from the camera, the more seldom even
//! that; out of its sight more seldom again; and only those about the player are solid. Their meshes are
//! drawn lighter the smaller they are on screen (`World::thin_far_off`). On low graphics there are fewer.

use rapier3d::glamx::{Mat4, Quat, Vec2, Vec3};
use rapier3d::prelude::*;

use super::car::keep;
use super::stand::Leg;
use crate::pack::Key;
use crate::{DT, Graphics, Skin, World};

/// Metres from the player within which one of them is solid, and past which they no longer are.
const SOLID: [f32; 2] = [9.0, 12.0];
/// Out to so many metres from the camera, one is moved and posed every so many steps.
const PACES: [(f32, u64); 4] = [(16.0, 1), (32.0, 2), (70.0, 4), (f32::MAX, 8)];
/// Metres from the camera within which their soles are put on what is under them.
const FEET: f32 = PACES[0].0;
/// Metres from the camera within which they breathe, shift their weight and look about.
const LIVES: f32 = 45.0;
/// And out of the camera's sight, further than the first of those.
const UNSEEN: u64 = 16;
/// Metres they look ahead for somebody in their way, and keep to the side of the line they walk.
const AHEAD: f32 = 1.5;
const SIDE: f32 = 0.55;
/// Seconds to go from one round to another.
const EASE: f32 = 0.45;
/// Metres at which the player has come up to one, and past which they have gone from it again.
const CAME: [f32; 2] = [2.6, 5.0];
/// Metres, middle to middle, at which one is walked into, and seconds before it is told again.
const BUMPED: f32 = 0.72;
const AGAIN: f32 = 3.0;
/// Metres a second from which one who has a running round runs.
const RUNS: f32 = 2.2;

/// One way of moving, or of being still, that goes round and round.
pub struct Cycle {
    /// The bones as `World::set_bones` takes them, evenly spread over the time it takes.
    frames: Frames,
    pub(super) seconds: f32,
    /// Metres it takes them over the ground each time round, 0 for one who stays.
    pub(super) far: f32,
}

/// Poses held small, for a crowd of many bodies has thousands: the three ways of every bone in shares of the longest
/// of them, a tenth of a millimetre fine on a person, and where it is as it was. Half of what the matrices take.
#[derive(Default)]
struct Frames {
    /// Bones to a pose.
    bones: usize,
    most: f32,
    held: Vec<([[i16; 3]; 3], [f32; 3])>,
}

impl Frames {
    fn of(poses: &[Vec<Mat4>]) -> Frames {
        let ways = |m: &Mat4| [m.x_axis, m.y_axis, m.z_axis].map(|c| c.truncate());
        let most = poses.iter().flatten().flat_map(ways).map(|c| c.abs().max_element()).fold(1e-9, f32::max);
        let small = |c: Vec3| (c / most * i16::MAX as f32).round().to_array().map(|v| v as i16);
        let held = poses.iter().flatten().map(|m| (ways(m).map(small), m.w_axis.truncate().to_array())).collect();
        Frames { bones: poses.first().map_or(0, Vec::len), most, held }
    }

    /// To be kept on the disk, and from there.
    fn bytes(&self) -> Vec<u8> {
        let mut all = Vec::with_capacity(8 + self.held.len() * 30);
        all.extend((self.bones as u32).to_le_bytes());
        all.extend(self.most.to_le_bytes());
        for (ways, at) in &self.held {
            all.extend(ways.as_flattened().iter().flat_map(|v| v.to_le_bytes()));
            all.extend(at.iter().flat_map(|v| v.to_le_bytes()));
        }
        all
    }

    fn from_bytes(bytes: &[u8]) -> Option<Frames> {
        let (head, rest) = bytes.split_at_checked(8)?;
        let float = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let held = rest.chunks_exact(30).map(|b| {
            let way = |k: usize| i16::from_le_bytes([b[2 * k], b[2 * k + 1]]);
            ([0, 1, 2].map(|c| [0, 1, 2].map(|r| way(3 * c + r))), [18, 22, 26].map(|k| float(&b[k..])))
        });
        Some(Frames { bones: u32::from_le_bytes(head[..4].try_into().ok()?) as usize, most: float(&head[4..]), held: held.collect() })
    }

    fn len(&self) -> usize {
        self.held.len() / self.bones.max(1)
    }

    fn pose(&self, k: usize) -> impl Iterator<Item = Mat4> {
        let share = self.most / i16::MAX as f32;
        self.held[k * self.bones..(k + 1) * self.bones].iter().map(move |(ways, at)| {
            let [x, y, z] = ways.map(|w| (Vec3::from_array(w.map(f32::from)) * share).extend(0.0));
            Mat4::from_cols(x, y, z, Vec3::from_array(*at).extend(1.0))
        })
    }
}

/// A body that many of them share, with all that it can do.
pub struct Passer {
    pub mesh: usize,
    /// From the way the mesh faces to facing +Z.
    pub turn: Quat,
    pub rounds: Vec<Cycle>,
    /// Its legs, for the soles of those near the camera to be put on what is under them.
    pub legs: Vec<Leg>,
    /// The rounds one walks and stands by when its errand gives none and it is sent somewhere.
    pub gait: (usize, usize),
    /// Radians its back is bowed over and above its own manner, as with age.
    pub stoop: f32,
    /// The round it runs by, for one sent somewhere in a hurry.
    pub run: Option<usize>,
    /// The rounds it swims and treads water by, and how deep the water may be before it does: its origin is
    /// then held that far under the top of the water.
    pub swim: Option<(usize, usize, f32)>,
    /// From the skin as its bones have it to the skin as it was loaded (`Skin::transform`).
    off: Mat4,
    /// Its parts, if it is a person, for those near the camera to have a life of their own.
    rig: Option<crate::life::Rig>,
}

impl Passer {
    pub fn new(mesh: usize, turn: Quat) -> Passer {
        Passer { mesh, turn, rounds: Vec::new(), legs: Vec::new(), gait: (0, 0), run: None, swim: None, stoop: 0.0, off: Mat4::IDENTITY, rig: None }
    }

    /// Work out a round of moves, as `Skin::bend` takes them, and give its number: it takes `seconds`, and
    /// goes `far` metres over the ground in that time. The limits a person's joints have hold for it too, and
    /// their arms are kept out of the rest of them: here, once, for these are not looked at again as they are
    /// drawn, wherever the camera is while they are made.
    pub fn round(&mut self, world: &mut World, skin: &Skin, moves: &[Vec<Mat4>], seconds: f32, far: f32) -> usize {
        // (a second or more to a body, and the same at every start)
        let floats = |m: &Mat4| m.to_cols_array();
        let shape = skin.rest.iter().flat_map(|v| v.pos).chain(skin.pulls.iter().flat_map(|p| p.1)).chain(floats(&skin.by));
        let rests = skin.bones.iter().flat_map(|b| [b.rest.x, b.rest.y, b.rest.z, b.parent.map_or(-1.0, |p| p as f32)]);
        let asked: Vec<f32> = moves.iter().flatten().flat_map(floats).chain(shape).chain(rests).collect();
        let pulled: Vec<u32> = skin.pulls.iter().flat_map(|p| p.0.map(|b| b as u32)).chain([moves.len() as u32]).collect();
        let names: String = skin.bones.iter().map(|b| b.name.as_str()).collect();
        let key = Key::of(names.as_bytes()).and(Key::of(bytemuck::cast_slice(&asked))).and(Key::of(bytemuck::cast_slice(&pulled))).and(Key::of(b"round"));
        let whole = 8 + 30 * moves.iter().map(Vec::len).sum::<usize>();
        let kept = crate::pack::worked_out(key, |b| b.len() == whole, || self.settled(world, skin, moves).bytes());
        let frames = Frames::from_bytes(&kept).unwrap_or_default();
        self.off = skin.by.inverse();
        if self.rig.is_none() {
            self.rig = crate::life::Rig::of(&skin.bones, self.off);
        }
        self.rounds.push(Cycle { frames, seconds: seconds.max(0.01), far });
        self.rounds.len() - 1
    }

    fn settled(&self, world: &mut World, skin: &Skin, moves: &[Vec<Mat4>]) -> Frames {
        const MODEL: &str = "throng model";
        if world.things.iter().all(|t| t.name != MODEL) {
            world.add_static(MODEL, self.mesh, Mat4::from_scale(Vec3::ZERO), None);
        }
        let mut moves = moves.to_vec();
        skin.keep_round_off_itself(&mut moves);
        let frames: Vec<Vec<Mat4>> = moves
            .into_iter()
            .map(|moves| {
                let mut moves: Vec<Mat4> = moves.into_iter().map(|m| m * skin.by).collect();
                skin.hold_joints(world, MODEL, None, &mut moves, false);
                world.set_bones(MODEL, moves);
                world.things.iter().find(|t| t.name == MODEL).map(|t| t.bones.clone()).unwrap_or_default()
            })
            .collect();
        world.remove_thing(MODEL);
        Frames::of(&frames)
    }

    /// So far through a round, 0 to 1, which begins again at its end.
    pub(super) fn posed(&self, round: usize, phase: f32) -> Vec<Mat4> {
        let Some(frames) = self.rounds.get(round).map(|r| &r.frames).filter(|f| f.len() > 0) else { return Vec::new() };
        let x = phase.rem_euclid(1.0) * frames.len() as f32;
        frames.pose(x as usize % frames.len()).zip(frames.pose((x as usize + 1) % frames.len())).map(|(a, b)| a + (b - a) * x.fract()).collect()
    }

    /// The same for one gone through once, from its first pose to its last.
    pub(super) fn through(&self, round: usize, part: f32) -> Vec<Mat4> {
        let count = self.rounds.get(round).map_or(1, |r| r.frames.len().max(1)) as f32;
        self.posed(round, part.clamp(0.0, 0.999) * (count - 1.0) / count)
    }

    /// The first pose of a round, for one that stays in it.
    pub(super) fn still(&self, round: usize) -> Vec<Mat4> {
        self.rounds.get(round).filter(|r| r.frames.len() > 0).map_or_else(Vec::new, |r| r.frames.pose(0).collect())
    }
}

/// What one of them is there for.
pub enum Errand {
    /// To stay at a place, facing `yaw`, going round `doing`. `at` is where the mesh's origin is and `tip` how
    /// it is laid down from standing; `solid` is what of it is in the way, from there.
    Stay { at: Vec3, yaw: f32, tip: Quat, doing: usize, solid: Option<(SharedShape, Pose)> },
    /// To go along a line on the ground, from its start again if it is a ring and otherwise back.
    Go { way: Vec<Vec2>, ring: bool, along: f32, speed: f32, walk: usize, stand: usize },
    /// From `at`, to go to one pastime after another of those offered, by its own choice.
    Free { at: Vec3, speed: f32, walk: usize, stand: usize },
}

/// Something to be done at a place, by one at a time of those who are free to choose.
pub struct Pastime {
    /// Where the mesh's origin is as it is done, which way they face and how they are laid down from standing.
    pub at: Vec3,
    pub yaw: f32,
    pub tip: Quat,
    /// The round gone through there, of every build that is free, and for how many seconds at least and most.
    pub doing: usize,
    pub seconds: [f32; 2],
    /// How much it is chosen over the others.
    pub liking: f32,
    /// Which builds may choose it, a bit for each by its number (`!0`: any).
    pub who: u64,
}

/// What the player did to one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Met {
    /// Came up to it.
    Came,
    /// Walked into it.
    Bumped,
}

/// Somewhere one is going that is not what it is there for.
#[derive(Clone, Copy)]
struct Trip {
    to: Vec3,
    speed: f32,
    then: Then,
}

#[derive(Clone, Copy, PartialEq)]
enum Then {
    /// Stay there until called back, or be gone from sight.
    Wait,
    Leave,
    /// Back to what it is there for.
    Resume,
}

struct One {
    name: String,
    /// Where it was last among the things.
    thing: usize,
    build: usize,
    errand: Errand,
    /// The metres of the line at each of its points.
    miles: Vec<f32>,
    at: Vec3,
    yaw: f32,
    speed: f32,
    /// Metres along the line, and which way they go along it.
    along: f32,
    back: bool,
    /// Metres to the left of the line, and seconds that somebody has been in the way.
    aside: f32,
    waited: f32,
    /// The round they are at, how far through it, and how far come to it from `was`.
    doing: usize,
    phase: f32,
    come: f32,
    was: Vec<Mat4>,
    /// Its bones as last posed, before its feet and its own life were seen to.
    last: Vec<Mat4>,
    /// Whether it is posed at only some of the steps.
    seldom: bool,
    body: Option<ColliderHandle>,
    /// How it is laid from standing just now.
    tip: Quat,
    /// The pastime it goes to or is at, and the seconds left of it once there (0: not there yet).
    chosen: Option<usize>,
    left: f32,
    trip: Option<Trip>,
    gone: bool,
    /// A round it is made to go through, for so many seconds more, facing this.
    acting: Option<(usize, f32, Option<Vec2>)>,
    /// Metres it is still to be moved by a push.
    pushed: Vec2,
    /// Whether the player has come up to it and not left, and seconds before being walked into is told again.
    near: bool,
    bumped: f32,
    /// Whether it is afloat.
    swims: bool,
    /// It has been called back from being sent: a standing one is put as it was.
    back_home: bool,
    /// The game has taken it out of the crowd for now.
    lent: bool,
    /// To be posed at the next step, whenever its turn is.
    stale: bool,
    life: crate::life::Life,
}

/// All of them. The game keeps it, and steps it once a step.
pub struct Throng {
    builds: Vec<Passer>,
    ones: Vec<One>,
    /// How many of them there are on high graphics, and what share of those on low.
    pub most: usize,
    pub low: f32,
    /// Past so many metres from the camera none of them is there at all: for those who are only seen indoors.
    pub within: f32,
    name: String,
    told: Told,
    pastimes: Vec<Pastime>,
    /// Which of those is somebody's.
    taken: Vec<bool>,
    met: Vec<(usize, Met)>,
    seed: u64,
}

/// What the last step took, for scripts to check.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Told {
    pub shown: usize,
    pub solid: usize,
    pub posed: usize,
}

/// Somebody or something that is not to be walked into: where, and how wide.
type Bar = (Vec2, f32);

/// So far from one pose to another.
pub(super) fn between(a: &[Mat4], b: &[Mat4], t: f32) -> Vec<Mat4> {
    a.iter().zip(b).map(|(a, b)| *a + (*b - *a) * t).collect()
}

fn flat(p: Vec3) -> Vec2 {
    Vec2::new(p.x, p.z)
}

/// The way that is ahead for a yaw, and the way to its left.
fn way_of(yaw: f32) -> (Vec2, Vec2) {
    (Vec2::new(yaw.sin(), yaw.cos()), Vec2::new(yaw.cos(), -yaw.sin()))
}

impl World {
    /// Where the feet are of everybody who walks and is in no car: the player, and those the game steers.
    pub fn walkers_afoot(&self) -> Vec<Vec3> {
        self.walkers.iter().filter(|w| self.riding(&w.name).is_none()).map(|w| self.feet_of(w)).collect()
    }
}

impl Throng {
    /// Lighter copies are made here of every mesh that is given.
    pub fn new(world: &mut World, builds: Vec<Passer>, most: usize) -> Throng {
        builds.iter().for_each(|b| world.thin_far_off(b.mesh));
        Throng { builds, ones: Vec::new(), most, low: 0.4, within: f32::MAX, name: "passer".into(), told: Told::default(), pastimes: Vec::new(), taken: Vec::new(), met: Vec::new(), seed: 1 }
    }

    /// What they are called, with a number after it, where a world has more than one throng. Say it before the first.
    pub fn called(mut self, name: &str) -> Throng {
        self.name = name.into();
        self
    }

    /// One who stays turns to `yaw` and does `doing` from now on: to somebody who speaks to them, and back.
    pub fn attend(&mut self, who: usize, yaw: f32, doing: usize) {
        let Some(one) = self.ones.get_mut(who).filter(|o| matches!(o.errand, Errand::Stay { .. })) else { return };
        one.yaw = yaw;
        if one.doing != doing && self.builds[one.build].rounds.len() > doing {
            (one.doing, one.come) = (doing, 0.0);
        }
    }

    /// One more of them. Those added first are the ones there are when there are few.
    pub fn add(&mut self, world: &mut World, build: usize, errand: Errand) {
        let name = format!("{}{}", self.name, self.ones.len());
        let (mut miles, mut along) = (Vec::new(), 0.0);
        let doing;
        let (mut at, mut yaw) = (Vec3::ZERO, 0.0);
        match &errand {
            Errand::Stay { at: there, yaw: facing, doing: what, .. } => (at, yaw, doing) = (*there, *facing, *what),
            Errand::Go { way, ring, along: from, stand, .. } => {
                let mut far = 0.0;
                miles.push(0.0);
                for i in 1..way.len() + usize::from(*ring) {
                    far += way[i - 1].distance(way[i % way.len()]);
                    miles.push(far);
                }
                if way.len() < 2 || far < 1.0 {
                    return world.mistake(format!("Throng::add: a way of {} points and {far} m is none", way.len()));
                }
                (along, doing) = (from.rem_euclid(far), *stand);
            }
            Errand::Free { at: there, stand, .. } => (at, doing) = (*there, *stand),
        }
        let tip = if let Errand::Stay { tip, .. } = &errand { *tip } else { Quat::IDENTITY };
        if self.builds.get(build).is_none_or(|b| doing >= b.rounds.len()) {
            return world.mistake(format!("Throng::add: there is no build {build} with a round {doing}"));
        }
        world.add_static(&name, self.builds[build].mesh, Mat4::from_scale(Vec3::ZERO), None);
        let phase = (self.ones.len() as f32 * 0.618).fract();
        let thing = world.things.len() - 1;
        let mut one = One { name, thing, build, errand, miles, at, yaw, speed: 0.0, along, back: false, aside: SIDE, waited: 0.0, doing, phase, come: 1.0, was: Vec::new(), last: Vec::new(), seldom: false, body: None, tip, chosen: None, left: 0.0, trip: None, gone: false, acting: None, pushed: Vec2::ZERO, near: false, bumped: 0.0, swims: false, back_home: false, lent: false, stale: false, life: crate::life::Life::new(self.ones.len() as u32) };
        one.life.stoop += self.builds[build].stoop;
        self.ones.push(one);
    }

    pub fn told(&self) -> Told {
        self.told
    }

    /// One more thing that those who are free may choose to do.
    pub fn offer(&mut self, pastime: Pastime) {
        self.pastimes.push(pastime);
        self.taken.push(false);
    }

    /// Those who are there and in sight: their number, where they are and which way they face.
    pub fn there(&self) -> impl Iterator<Item = (usize, Vec3, f32)> + '_ {
        self.ones[..self.told.shown].iter().enumerate().filter(|(_, o)| !o.gone && !o.lent).map(|(i, o)| (i, o.at, o.yaw))
    }

    /// Take one out of the crowd, as for the game to make somebody more of them for a while, a walker with a
    /// mind of its own: it is hidden, lets everything by and stays as it is until `give_back`. Where its feet
    /// are, which way it faces, and its mesh. None for one who is not there, or is taken already.
    pub fn lend(&mut self, world: &mut World, i: usize) -> Option<(Vec3, f32, usize)> {
        let one = self.ones.get_mut(i).filter(|o| !o.gone && !o.lent)?;
        one.release(&mut self.taken);
        one.leave(world);
        // (and its body is nowhere to be met: whoever it has become stands there)
        if let Some(t) = one.find(world) {
            world.things[t].bones.clear();
        }
        one.lent = true;
        Some((one.at, one.yaw, self.builds[one.build].mesh))
    }

    /// Where whoever has been lent has got to, so that the traffic still stops for them.
    pub fn follow(&mut self, i: usize, at: Vec3, yaw: f32) {
        if let Some(one) = self.ones.get_mut(i).filter(|o| o.lent) {
            (one.at, one.yaw) = (at, yaw);
        }
    }

    /// Where one is, which way it faces, and whether the game has it just now; for one that is there or lent.
    pub fn whereabouts(&self, i: usize) -> Option<(Vec3, f32, bool)> {
        self.ones[..self.told.shown].get(i).filter(|o| !o.gone).map(|o| (o.at, o.yaw, o.lent))
    }

    /// Back into the crowd where the game has left them: from there they walk back to what they were there
    /// for. One that is never given back is gone for good.
    pub fn give_back(&mut self, i: usize, at: Vec3, yaw: f32) {
        let Some(one) = self.ones.get_mut(i).filter(|o| o.lent) else { return };
        (one.lent, one.at, one.yaw, one.tip) = (false, at, yaw, Quat::IDENTITY);
        // (it has just been with the player: that is no coming up to it)
        (one.near, one.back_home, one.acting, one.pushed) = (true, true, None, Vec2::ZERO);
        // posed at the next step, as it stands, not from as it was
        (one.was, one.come, one.stale) = (Vec::new(), 1.0, true);
        if let Errand::Go { way, .. } = &one.errand
            && let Some(on) = one.on_line(way).filter(|on| on.distance(flat(at)) > 0.5)
        {
            one.trip = Some(Trip { to: Vec3::new(on.x, at.y, on.y), speed: 1.1, then: Then::Resume });
        }
    }

    /// The thing that one is, for where its parts are.
    pub fn name(&self, i: usize) -> Option<&str> {
        self.ones.get(i).map(|o| o.name.as_str())
    }

    pub fn build_of(&self, i: usize) -> Option<usize> {
        self.ones.get(i).map(|o| o.build)
    }

    /// The nearest to a point of those in sight, no further than `reach` over the ground.
    pub fn nearest(&self, point: Vec3, reach: f32) -> Option<usize> {
        let far = |at: Vec3| flat(at).distance(flat(point));
        self.there().filter(|&(_, at, _)| far(at) <= reach && (at.y - point.y).abs() < 1.8).min_by(|a, b| far(a.1).total_cmp(&far(b.1))).map(|o| o.0)
    }

    /// What the player has done to them since this was last asked.
    pub fn met(&mut self) -> Vec<(usize, Met)> {
        std::mem::take(&mut self.met)
    }

    /// Stop, go through this round for so long, facing `face`, and then carry on.
    pub fn act(&mut self, i: usize, round: usize, seconds: f32, face: Option<Vec3>) {
        if let Some(one) = self.ones.get_mut(i)
            && self.builds[one.build].rounds.get(round).is_some()
        {
            one.acting = Some((round, seconds, face.map(flat)));
        }
    }

    /// The rounds one who goes about walks and stands with.
    pub fn gait(&self, i: usize) -> Option<(usize, usize)> {
        match self.ones.get(i)?.errand {
            Errand::Go { walk, stand, .. } | Errand::Free { walk, stand, .. } => Some((walk, stand)),
            Errand::Stay { .. } => None,
        }
    }

    /// Walk and stand with these from now on, as one who has taken something up, or put it down.
    pub fn set_gait(&mut self, i: usize, walking: usize, standing: usize) {
        if let Some(one) = self.ones.get_mut(i)
            && [walking, standing].into_iter().all(|r| r < self.builds[one.build].rounds.len())
            && let Errand::Go { walk, stand, .. } | Errand::Free { walk, stand, .. } = &mut one.errand
        {
            (*walk, *stand) = (walking, standing);
        }
    }

    /// The round it is going through.
    pub fn doing(&self, i: usize) -> Option<usize> {
        self.ones.get(i).map(|o| o.doing)
    }

    /// The same, and how far through it, 0 to 1: for a game that takes it out of the crowd to go on with it.
    pub fn moment(&self, i: usize) -> Option<(usize, f32)> {
        self.ones.get(i).map(|o| (o.doing, o.phase))
    }

    /// Whether it is laid down from standing.
    pub fn lying(&self, i: usize) -> bool {
        self.ones.get(i).is_some_and(|o| o.tip != Quat::IDENTITY)
    }

    /// Whether it is still at what `act` gave it.
    pub fn acting(&self, i: usize) -> bool {
        self.ones.get(i).is_some_and(|o| o.acting.is_some())
    }

    /// Knocked back so many metres from a point.
    /// One lying down stays where it is.
    pub fn push(&mut self, i: usize, from: Vec3, metres: f32) {
        if let Some(one) = self.ones.get_mut(i)
            && one.tip == Quat::IDENTITY
        {
            one.pushed = (flat(one.at) - flat(from)).normalize_or(Vec2::X) * metres;
        }
    }

    /// Go there at so many metres a second, and then wait, or with `leave` be gone from sight.
    pub fn send(&mut self, i: usize, to: Vec3, speed: f32, leave: bool) {
        if let Some(one) = self.ones.get_mut(i) {
            one.release(&mut self.taken);
            one.trip = Some(Trip { to, speed, then: if leave { Then::Leave } else { Then::Wait } });
            one.tip = Quat::IDENTITY;
        }
    }

    /// Back to what it was there for, from wherever it was sent.
    pub fn recall(&mut self, i: usize) {
        let Some(one) = self.ones.get_mut(i) else { return };
        let speed = 1.2;
        let back = match &one.errand {
            Errand::Stay { at, .. } => Some(*at),
            Errand::Go { way, .. } => one.on_line(way).map(|p| Vec3::new(p.x, one.at.y, p.y)),
            Errand::Free { .. } => None,
        };
        one.gone = false;
        one.trip = back.map(|to| Trip { to, speed, then: Then::Resume });
    }

    /// How many there are to be with the graphics as they are.
    pub fn wanted(&self, world: &World) -> usize {
        let most = self.most.min(self.ones.len());
        if world.graphics == Graphics::Low { (most as f32 * self.low).round() as usize } else { most }
    }

    /// Where those who are there stand, for whoever is to stop for them.
    pub fn places(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.ones[..self.told.shown].iter().map(|o| o.at)
    }

    /// Move them on, out of the way of cars and of `traffic`: where each is, which way it faces and how fast
    /// it goes. Call it once each step, not while the game is paused.
    pub fn step(&mut self, world: &mut World, traffic: &[(Vec2, f32, f32)]) {
        let wanted = self.wanted(world);
        self.told.posed = 0;
        let (eye, look) = world.games_camera();
        let look = (look - eye).normalize_or(Vec3::Z);
        let player = world.player_motion().map(|m| m.feet);
        // the player, the walkers and the cars, with how fast these go, and one another
        let mut bars: Vec<Bar> = world.walkers.iter().map(|w| (flat(world.physics.bodies[w.body].translation()), 0.35)).collect();
        let mut cars = world.car_places();
        cars.extend(traffic);
        for &(at, facing, _) in &cars {
            let (ahead, _) = way_of(facing);
            bars.extend([-1.3, 0.0, 1.3].map(|k| (at + ahead * k, 1.1)));
        }
        let others = bars.len();
        bars.extend(self.ones.iter().take(wanted).map(|o| (flat(o.at), 0.3)));
        // what there is to look at: each other, the walkers, the player among them, and what drives by
        let mut heads: Vec<(usize, Vec3)> = self.ones.iter().take(wanted).enumerate().map(|(i, o)| (i, o.at + Vec3::Y * 1.55)).collect();
        heads.extend(world.heads("").into_iter().map(|p| (usize::MAX, p)));
        heads.extend(cars.iter().map(|&(at, _, _)| (usize::MAX, Vec3::new(at.x, player.map_or(0.0, |p| p.y) + 1.0, at.y))));
        let frame = world.frame();
        for (i, one) in self.ones.iter_mut().enumerate() {
            let build = &self.builds[one.build];
            if i >= wanted {
                if i < self.told.shown || frame <= 1 {
                    one.leave(world);
                }
                continue;
            }
            if one.lent {
                continue;
            }
            if one.gone {
                if one.find(world).is_some_and(|t| !world.things[t].hidden) {
                    one.leave(world);
                }
                continue;
            }
            // what the player does is noticed at every step
            if let Some(m) = world.player_motion() {
                let off = flat(one.at) - flat(m.feet);
                let apart = off.length();
                let level = (one.at.y - m.feet.y).abs() < 1.2;
                if !one.near && apart < CAME[0] && level {
                    one.near = true;
                    self.met.push((i, Met::Came));
                } else if apart > CAME[1] {
                    one.near = false;
                }
                one.bumped = (one.bumped - DT).max(0.0);
                if one.bumped == 0.0 && apart < BUMPED && level && flat(m.velocity).dot(off.normalize_or_zero()) > 0.3 {
                    one.bumped = AGAIN;
                    self.met.push((i, Met::Bumped));
                }
            }
            let off = one.at - eye;
            let far = off.length();
            if far > self.within {
                one.leave(world);
                continue;
            }
            // (their shadows may be seen when they are not)
            let seen = far < PACES[0].0 || off.dot(look) > far * 0.3;
            let every = if seen { PACES.iter().find(|p| far < p.0).map_or(1, |p| p.1) } else { UNSEEN };
            if (every > 1) != one.seldom {
                one.seldom = every > 1;
                if one.seldom { world.allow("gait", &one.name) } else { world.disallow("gait", &one.name) }
            }
            let fresh = i >= self.told.shown;
            if fresh || std::mem::take(&mut one.stale) || (frame + i as u64).is_multiple_of(every) {
                let dt = DT * every as f32;
                if !one.react(world, dt) && !one.travel(world, build, dt, &bars, others + i) {
                    match one.errand {
                        Errand::Go { .. } => one.go(world, build, dt, &bars, others + i, &cars, fresh, far),
                        Errand::Free { .. } => one.choose(world, build, dt, &bars, others + i, &self.pastimes, &mut self.taken, &mut self.seed),
                        Errand::Stay { at, yaw, tip, doing, .. } => {
                            // one who was moved walks back, and is then as it was
                            if one.back_home {
                                if flat(one.at).distance(flat(at)) > 0.3 {
                                    (one.trip, one.back_home) = (Some(Trip { to: at, speed: 1.1, then: Then::Resume }), false);
                                } else {
                                    (one.at, one.tip) = (at, tip);
                                    one.turn_to(yaw, dt);
                                    if Vec2::from_angle(yaw - one.yaw).x > 0.999 {
                                        (one.yaw, one.back_home) = (yaw, false);
                                        one.give_way(world);
                                    }
                                }
                            }
                            if one.trip.is_none() {
                                one.into(doing);
                            }
                        }
                    }
                }
                let around: Vec<Vec3> = if far < LIVES { heads.iter().filter(|&&(j, p)| j != i && p.distance_squared(one.at) < 200.0).map(|h| h.1).collect() } else { Vec::new() };
                one.pose(world, build, DT * every as f32, far, &around);
                self.told.posed += 1;
            }
            let near = player.map_or(f32::MAX, |p| p.distance(one.at));
            if one.body.is_none() && near < SOLID[0] {
                one.stand_in_the_way(world);
            } else if one.body.is_some() && near > SOLID[1] {
                one.give_way(world);
            }
        }
        self.told.shown = wanted;
        self.told.solid = self.ones.iter().filter(|o| o.body.is_some()).count();
        for (what, much) in [("shown", self.told.shown), ("solid", self.told.solid), ("posed", self.told.posed)] {
            let of = if self.name == "passer" { "throng" } else { &self.name };
            world.report(&format!("{of}.{what}"), much as f32);
        }
    }
}

impl One {
    /// Its number among the things, which changes when others are taken out.
    fn find(&mut self, world: &World) -> Option<usize> {
        if world.things.get(self.thing).is_none_or(|t| t.name != self.name) {
            self.thing = world.things.iter().position(|t| t.name == self.name)?;
        }
        Some(self.thing)
    }

    /// Take up a round, coming to it from the one before.
    fn into(&mut self, doing: usize) {
        if doing != self.doing {
            self.doing = doing;
            self.come = 0.0;
        }
    }

    /// Give up the pastime that was chosen.
    fn release(&mut self, taken: &mut [bool]) {
        if let Some(k) = self.chosen.take() {
            taken[k] = false;
        }
        self.left = 0.0;
    }

    /// Where along its line it is.
    fn on_line(&self, way: &[Vec2]) -> Option<Vec2> {
        let i = self.miles.partition_point(|&m| m <= self.along).clamp(1, self.miles.len().checked_sub(1)?);
        let t = (self.along - self.miles[i - 1]) / (self.miles[i] - self.miles[i - 1]).max(1e-4);
        Some(way[i - 1].lerp(way[i % way.len()], t.clamp(0.0, 1.0)))
    }

    /// The height of its origin there: on the ground, or afloat where the water is over its depth.
    fn stands(&mut self, world: &World, build: &Passer, p: Vec2) -> f32 {
        let ground = world.footing_at(p.x, p.y).unwrap_or(self.at.y);
        let afloat = build.swim.and_then(|(_, _, deep)| world.water_at(p.x, p.y).map(|top| top - deep)).filter(|&y| y > ground);
        self.swims = afloat.is_some();
        afloat.unwrap_or(ground)
    }

    /// The round to go by at this speed, and to be still in.
    fn gait(&self, build: &Passer, walk: usize, stand: usize) -> usize {
        match build.swim {
            Some((swim, tread, _)) if self.swims => if self.speed > 0.25 { swim } else { tread },
            _ if self.speed <= 0.25 => stand,
            _ => build.run.filter(|_| self.speed > RUNS).unwrap_or(walk),
        }
    }

    fn turn_to(&mut self, yaw: f32, dt: f32) {
        let turn = (yaw - self.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        self.yaw += turn * (6.0 * dt).min(1.0);
    }

    /// Pushed, or made to act: whether it is, and so goes nowhere of its own just now.
    fn react(&mut self, world: &World, dt: f32) -> bool {
        let pushed = self.pushed.length() > 0.02;
        if pushed {
            let step = self.pushed * (6.0 * dt).min(1.0);
            self.pushed -= step;
            let now = flat(self.at) + step;
            self.at = Vec3::new(now.x, world.footing_at(now.x, now.y).map_or(self.at.y, |h| if self.swims { self.at.y } else { h }), now.y);
            (self.tip, self.back_home) = (Quat::IDENTITY, true);
        }
        let Some((round, left, face)) = self.acting else { return pushed };
        // (one lying down does not spin where it lies)
        if let Some(face) = face.filter(|_| self.tip == Quat::IDENTITY) {
            let to = face - flat(self.at);
            if to.length() > 0.1 {
                self.turn_to(to.x.atan2(to.y), dt);
                self.back_home = true;
            }
        }
        self.speed = 0.0;
        self.into(round);
        self.acting = (left > dt).then_some((round, left - dt, face));
        true
    }

    /// Walk a step straight for `to`, round whoever is just ahead; whether it has come there.
    fn stride(&mut self, world: &World, build: &Passer, to: Vec3, speed: f32, dt: f32, bars: &[Bar], me: usize) -> bool {
        let here = flat(self.at);
        let off = flat(to) - here;
        let far = off.length();
        if far < 0.15 {
            self.speed = 0.0;
            return true;
        }
        let mut way = off / far;
        let blocked = bars.iter().enumerate().any(|(k, &(at, wide))| {
            let gap = at - here;
            let (on, across) = (gap.dot(way), gap.perp_dot(way).abs());
            k != me && on > 0.0 && on < (AHEAD * 0.5 + wide).min(far) && across < wide + 0.3
        });
        if blocked {
            way = Vec2::from_angle(1.0).rotate(way);
        }
        self.speed += (speed - self.speed).clamp(-5.0 * dt, 3.0 * dt);
        let now = here + way * (self.speed * dt).min(far);
        self.turn_to(way.x.atan2(way.y), dt);
        let y = self.stands(world, build, now);
        self.at = Vec3::new(now.x, y, now.y);
        false
    }

    /// On the way to where it was sent: whether it is.
    fn travel(&mut self, world: &World, build: &Passer, dt: f32, bars: &[Bar], me: usize) -> bool {
        let Some(trip) = self.trip else { return false };
        let (walk, stand) = match self.errand {
            Errand::Go { walk, stand, .. } | Errand::Free { walk, stand, .. } => (walk, stand),
            Errand::Stay { .. } => build.gait,
        };
        if self.stride(world, build, trip.to, trip.speed, dt, bars, me) {
            match trip.then {
                Then::Wait => {}
                Then::Leave => (self.gone, self.trip) = (true, None),
                Then::Resume => (self.trip, self.back_home) = (None, true),
            }
        }
        let doing = self.gait(build, walk, stand);
        self.into(doing);
        true
    }

    /// One who is free: off to what it has chosen, at it, or choosing.
    #[allow(clippy::too_many_arguments)]
    fn choose(&mut self, world: &World, build: &Passer, dt: f32, bars: &[Bar], me: usize, pastimes: &[Pastime], taken: &mut [bool], seed: &mut u64) {
        let Errand::Free { speed, walk, stand, .. } = self.errand else { return };
        let mut chance = move || {
            *seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (*seed >> 40) as f32 / (1u64 << 24) as f32
        };
        let Some(k) = self.chosen else {
            // the near before the far, and none that somebody stands on already
            let who = 1u64 << self.build.min(63);
            let held = |k: usize| bars.iter().enumerate().any(|(j, &(at, _))| j != me && at.distance(flat(pastimes[k].at)) < 0.7);
            let weight = |k: usize| if taken[k] || pastimes[k].who & who == 0 || held(k) { 0.0 } else { pastimes[k].liking / (1.0 + (pastimes[k].at.distance(self.at) / 25.0).powi(2)) };
            let all: f32 = (0..pastimes.len()).map(weight).sum();
            let mut pick = chance() * all;
            self.chosen = (all > 0.0).then(|| (0..pastimes.len()).find(|&k| { pick -= weight(k); pick <= 0.0 && weight(k) > 0.0 })).flatten();
            if let Some(k) = self.chosen {
                taken[k] = true;
            }
            self.into(stand);
            return;
        };
        let p = &pastimes[k];
        if self.left <= 0.0 {
            if self.stride(world, build, p.at, speed, dt, bars, me) {
                (self.at, self.tip) = (p.at, p.tip);
                self.left = p.seconds[0] + (p.seconds[1] - p.seconds[0]) * chance();
            }
            let doing = self.gait(build, walk, stand);
            self.into(doing);
            return;
        }
        self.turn_to(p.yaw, dt);
        self.into(p.doing);
        self.left -= dt;
        if self.left <= 0.0 {
            self.release(taken);
            self.tip = Quat::IDENTITY;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn go(&mut self, world: &World, build: &Passer, dt: f32, bars: &[Bar], me: usize, cars: &[(Vec2, f32, f32)], fresh: bool, far: f32) {
        let Errand::Go { way, ring, speed, walk, stand, .. } = &self.errand else { return };
        let (walk, stand) = (*walk, *stand);
        let long = *self.miles.last().expect("a way has points");
        // where the line is, and which way it goes
        let i = self.miles.partition_point(|&m| m <= self.along).clamp(1, self.miles.len() - 1);
        let (a, b) = (way[i - 1], way[i % way.len()]);
        let t = (self.along - self.miles[i - 1]) / (self.miles[i] - self.miles[i - 1]).max(1e-4);
        let on = (b - a).normalize_or(Vec2::Y) * if self.back { -1.0 } else { 1.0 };
        let left = Vec2::new(on.y, -on.x);
        // out of the way of a car that comes, to the side it is not on
        let here = flat(self.at);
        let mut aside = SIDE;
        for &(at, facing, fast) in cars {
            let (ahead, beside) = way_of(facing);
            let (ahead, off) = (ahead * fast.signum(), here - at);
            let (to, across) = (off.dot(ahead), off.dot(beside));
            if fast.abs() > 0.4 && (-2.5..6.0 + fast.abs() * 2.5).contains(&to) && across.abs() < 2.6 {
                aside = if beside.dot(left) * across >= 0.0 { 2.3 } else { -2.3 };
            }
        }
        // round one who will not go away, further out the longer it takes
        if self.waited > 1.2 {
            aside += 0.7 * (self.waited - 1.2).min(1.5);
        }
        let shift = (aside - self.aside).clamp(-1.4 * dt, 1.4 * dt);
        // somebody just ahead
        let step_to = on + left * (shift / dt).clamp(-0.6, 0.6);
        let ahead = step_to.normalize_or(on);
        let blocked = bars.iter().enumerate().any(|(k, &(at, wide))| {
            let off = at - here;
            let (to, across) = (off.dot(ahead), off.perp_dot(ahead).abs());
            k != me && to > 0.0 && to < AHEAD * 0.5 + wide && across < wide + 0.3
        });
        self.waited = if blocked { self.waited + dt } else { (self.waited - dt * 0.7).max(0.0) };
        let want = if blocked { 0.0 } else { *speed };
        self.speed += (want - self.speed).clamp(-5.0 * dt, 2.0 * dt);
        // one who is held up may still step aside, slowly
        self.aside += if blocked { shift * 0.35 } else { shift };
        self.along += self.speed * dt * if self.back { -1.0 } else { 1.0 };
        if *ring {
            self.along = self.along.rem_euclid(long);
        } else if self.along >= long || self.along <= 0.0 {
            self.along = self.along.clamp(0.0, long);
            self.back = self.along >= long;
        }
        let to = a.lerp(b, t.clamp(0.0, 1.0)) + left * self.aside;
        // a corner of the line, or turning back, is walked round
        let step = to - here;
        let most = (self.speed * 1.6 + 0.5) * dt;
        let now = if fresh || step.length() > 4.0 { to } else { here + step.clamp_length_max(most) };
        let facing = on.x.atan2(on.y);
        if fresh {
            self.yaw = facing;
        }
        let turn = (facing - self.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        self.yaw += turn * (6.0 * dt).min(1.0);
        // where the feet are put down it is as high as the ground; further off, as no foot is in a slope
        let high = |p: Vec2| world.footing_at(p.x, p.y).unwrap_or(self.at.y);
        let middle = high(now);
        let feet = [on * 0.4 + left * 0.1, on * 0.4 - left * 0.1, left * 0.1 - on * 0.4, on * -0.4 - left * 0.1];
        let most = feet.iter().map(|&f| high(now + f)).fold(middle, f32::max);
        let lifted = ((far - FEET * 0.6) / (FEET * 0.4)).clamp(0.0, 1.0);
        let y = middle + (most - middle) * lifted;
        let afloat = self.stands(world, build, now);
        self.at = Vec3::new(now.x, if self.swims { afloat } else { y }, now.y);
        let doing = self.gait(build, walk, stand);
        self.into(doing);
    }

    fn pose(&mut self, world: &mut World, build: &Passer, dt: f32, far: f32, around: &[Vec3]) {
        let Some(i) = self.find(world) else { return };
        let Some(round) = build.rounds.get(self.doing) else { return };
        // it begins where that is most like how they are, as a walk does with one foot by the other
        if self.come == 0.0 {
            let apart = |k: usize| -> f32 { round.frames.pose(k).zip(&self.last).map(|(a, b)| (a.y_axis - b.y_axis).length_squared() + (a.w_axis - b.w_axis).length_squared()).sum() };
            if let Some(k) = (0..round.frames.len()).min_by(|&a, &b| apart(a).total_cmp(&apart(b))).filter(|_| !self.last.is_empty()) {
                self.phase = k as f32 / round.frames.len() as f32;
            }
            self.was.clone_from(&self.last);
        }
        // as far through a stride as the ground they have gone over
        self.phase = (self.phase + if round.far > 0.0 { self.speed * dt / round.far } else { dt / round.seconds }).fract();
        // (what is between two frames is not seen from further off)
        let mut bones = if far < PACES[1].0 { build.posed(self.doing, self.phase) } else { round.frames.pose((self.phase * round.frames.len() as f32) as usize % round.frames.len().max(1)).collect() };
        if self.come < 1.0 && self.was.len() == bones.len() {
            self.come = (self.come + dt / EASE).min(1.0);
            // (nor does it begin or end with a jerk)
            let x = self.come;
            bones = between(&self.was, &bones, x * x * x * (10.0 - 15.0 * x + 6.0 * x * x));
        }
        self.last.clone_from(&bones);
        let stands = Pose::from_parts(self.at, Quat::from_rotation_y(self.yaw) * self.tip);
        if far < FEET && !build.legs.is_empty() && !self.swims && self.tip == Quat::IDENTITY {
            let drawn = stands.to_mat4() * Mat4::from_quat(build.turn);
            let by = build.off.inverse();
            bones.iter_mut().for_each(|m| *m *= build.off);
            world.hold_feet(&self.name, &build.legs, drawn, &mut bones);
            world.put_feet_down(&self.name, &build.legs, drawn, &mut bones);
            bones.iter_mut().for_each(|m| *m *= by);
        }
        // (further off than this it is not seen)
        if far < LIVES
            && let Some(rig) = &build.rig
        {
            self.life.lay(rig, &mut bones, stands.to_mat4() * Mat4::from_quat(build.turn), world.frame(), around, 1.0);
        }
        let thing = &mut world.things[i];
        (thing.bones, thing.hidden, thing.moved) = (bones, false, true);
        let body = &mut world.physics.bodies[thing.body];
        thing.local = Mat4::from_quat(build.turn);
        if self.body.is_some() {
            body.set_next_kinematic_position(stands);
        } else {
            body.set_position(stands, false);
        }
    }

    /// Solid from now on, to the player and what is thrown.
    fn stand_in_the_way(&mut self, world: &mut World) {
        let Some(i) = self.find(world) else { return };
        let (shape, at) = match &self.errand {
            Errand::Stay { solid: Some((shape, at)), .. } if self.trip.is_none() => (shape.clone(), *at),
            Errand::Stay { solid: None, .. } if self.trip.is_none() => return,
            // (none while it lies, or swims)
            _ if self.tip != Quat::IDENTITY || self.swims => return,
            _ => (SharedShape::capsule_y(0.6, 0.25), Pose::from_translation(Vec3::Y * 0.87)),
        };
        let (id, body) = (world.name_id(&self.name), world.things[i].body);
        world.physics.bodies[body].set_body_type(RigidBodyType::KinematicPositionBased, false);
        let collider = ColliderBuilder::new(shape).position(at).user_data(id as u128).collision_groups(keep::walking_groups()).solver_groups(keep::stepping_groups());
        self.body = Some(world.physics.insert_collider(collider, Some(body)));
    }

    fn give_way(&mut self, world: &mut World) {
        let Some(solid) = self.body.take() else { return };
        world.physics.remove_collider(solid);
        if let Some(i) = self.find(world) {
            let body = world.things[i].body;
            world.physics.bodies[body].set_body_type(RigidBodyType::Fixed, false);
        }
    }

    /// Not there any more, for now.
    fn leave(&mut self, world: &mut World) {
        self.give_way(world);
        if let Some(i) = self.find(world).filter(|&i| !world.things[i].hidden) {
            (world.things[i].hidden, world.things[i].moved) = (true, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bone, Input, Mesh, Terrain};

    /// Flat ground, the player at the middle, and passers-by to and fro on lines `z` metres off.
    fn street(lines: &[f32], most: usize) -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(200, 2.0, |_, _| 0.0));
        world.add_player(Vec3::ZERO, 0.0);
        let bones = vec![Bone { name: "all".into(), parent: None, rest: Vec3::ZERO }];
        let body = Mesh::capsule(0.6, 0.25, [0.5; 3]);
        let pulls = vec![([0; 4], [1.0, 0.0, 0.0, 0.0]); body.vertices.len()];
        let skin = Skin::new(&mut world, bones, body, pulls);
        let mut build = Passer::new(skin.mesh, Quat::IDENTITY);
        let up = |y: f32| vec![Mat4::from_translation(Vec3::Y * (0.87 + y))];
        let stand = build.round(&mut world, &skin, &[up(0.0)], 1.0, 0.0);
        let walk = build.round(&mut world, &skin, &[up(0.0), up(0.03)], 1.0, 1.4);
        let mut throng = Throng::new(&mut world, vec![build], most);
        for &z in lines {
            let way = vec![Vec2::new(-20.0, z), Vec2::new(20.0, z)];
            throng.add(&mut world, 0, Errand::Go { way, ring: false, along: 2.0, speed: 1.3, walk, stand });
        }
        world.on_step(move |w| {
            if !w.paused {
                throng.step(w, &[]);
            }
        });
        world
    }

    fn value(world: &World, name: &str) -> f32 {
        world.reports.get(name).copied().unwrap_or(0.0)
    }

    fn at(world: &World, name: &str) -> Vec3 {
        world.thing_pose(name).unwrap().translation
    }

    /// One free to choose, with two things offered 4 m to either side.
    fn idlers() -> (World, std::rc::Rc<std::cell::RefCell<Throng>>) {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(200, 2.0, |_, _| 0.0));
        world.add_player(Vec3::new(0.0, 0.0, -30.0), 0.0);
        let bones = vec![Bone { name: "all".into(), parent: None, rest: Vec3::ZERO }];
        let body = Mesh::capsule(0.6, 0.25, [0.5; 3]);
        let pulls = vec![([0; 4], [1.0, 0.0, 0.0, 0.0]); body.vertices.len()];
        let skin = Skin::new(&mut world, bones, body, pulls);
        let mut build = Passer::new(skin.mesh, Quat::IDENTITY);
        for y in [0.0, 0.03, 0.1, 0.2] {
            build.round(&mut world, &skin, &[vec![Mat4::from_translation(Vec3::Y * y)]], 1.0, if y == 0.03 { 1.4 } else { 0.0 });
        }
        let mut throng = Throng::new(&mut world, vec![build], 4);
        throng.add(&mut world, 0, Errand::Free { at: Vec3::ZERO, speed: 1.3, walk: 1, stand: 0 });
        for x in [-4.0, 4.0] {
            throng.offer(Pastime { at: Vec3::new(x, 0.0, 0.0), yaw: 1.0, tip: Quat::IDENTITY, doing: 2, seconds: [1.0, 1.0], liking: 1.0, who: !0 });
        }
        let throng = std::rc::Rc::new(std::cell::RefCell::new(throng));
        let step = throng.clone();
        world.on_step(move |w| step.borrow_mut().step(w, &[]));
        (world, throng)
    }

    #[test]
    fn one_who_is_free_goes_to_one_thing_and_then_another() {
        let (mut world, throng) = idlers();
        let (mut at_left, mut at_right) = (false, false);
        for _ in 0..60 * 60 {
            world.step(&Input::default());
            let x = at(&world, "passer0").x;
            (at_left, at_right) = (at_left || x < -3.9, at_right || x > 3.9);
        }
        assert!(at_left && at_right, "{at_left} {at_right}");
        assert!(throng.borrow().taken.iter().filter(|&&t| t).count() <= 1, "no more taken than there are takers");
    }

    #[test]
    fn one_is_lent_to_the_game_and_taken_back_where_it_was_left() {
        let (mut world, throng) = idlers();
        world.step(&Input::default());
        let mesh = throng.borrow().builds[0].mesh;
        let (feet, _, lent) = throng.borrow_mut().lend(&mut world, 0).unwrap();
        assert_eq!(lent, mesh);
        assert!(throng.borrow_mut().lend(&mut world, 0).is_none(), "not twice");
        for _ in 0..30 {
            world.step(&Input::default());
        }
        assert!(world.things.iter().any(|t| t.name == "passer0" && t.hidden));
        assert_eq!(throng.borrow().there().count(), 0);
        throng.borrow_mut().follow(0, feet + Vec3::Z, 1.0);
        assert_eq!(throng.borrow().whereabouts(0), Some((feet + Vec3::Z, 1.0, true)));
        throng.borrow_mut().give_back(0, feet + Vec3::X, 0.0);
        world.step(&Input::default());
        assert!(world.things.iter().any(|t| t.name == "passer0" && !t.hidden));
        assert_eq!(throng.borrow().there().count(), 1);
    }

    #[test]
    fn one_acts_as_told_is_pushed_sent_off_and_called_back() {
        let (mut world, throng) = idlers();
        world.step(&Input::default());
        let run = |world: &mut World, frames: usize| (0..frames).for_each(|_| world.step(&Input::default()));
        throng.borrow_mut().act(0, 3, 1.0, None);
        run(&mut world, 5);
        assert!(throng.borrow().acting(0) && throng.borrow().ones[0].doing == 3);
        let was = at(&world, "passer0");
        throng.borrow_mut().push(0, was - Vec3::X, 1.0);
        run(&mut world, 120);
        assert!(!throng.borrow().acting(0));
        throng.borrow_mut().send(0, Vec3::new(0.0, 0.0, 3.0), 3.0, true);
        run(&mut world, 60 * 6);
        assert_eq!(throng.borrow().there().count(), 0, "gone from sight");
        throng.borrow_mut().recall(0);
        run(&mut world, 5);
        assert_eq!(throng.borrow().there().count(), 1);
    }

    #[test]
    fn the_player_coming_up_is_told_once() {
        let (mut world, throng) = idlers();
        world.step(&Input::default());
        let here = at(&world, "passer0");
        assert!(world.move_thing("player", Pose::from_translation(here + Vec3::new(0.0, 0.0, -1.5))));
        (0..5).for_each(|_| world.step(&Input::default()));
        assert_eq!(throng.borrow_mut().met(), [(0, Met::Came)]);
        assert!(throng.borrow().nearest(here, 2.0) == Some(0));
    }

    #[test]
    fn nobody_among_them_has_a_hand_in_their_own_thigh_wherever_they_were_made() {
        use crate::world::ragdoll::tests::{person_with_hands, stood};
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(400, 2.0, |_, _| 0.0));
        // (they are made at the middle of the map, further from the player than is looked at)
        world.add_player(Vec3::new(300.0, 0.0, 0.0), 0.0);
        let skin = person_with_hands(&mut world);
        let bone = |name: &str| skin.bones.iter().position(|b| b.name.ends_with(name)).expect("a bone");
        let stands = stood(&skin);
        let thigh = skin.joint(&stands, bone("LeftUpLeg")).lerp(skin.joint(&stands, bone("LeftLeg")), 0.4);
        let mut pose = |out: f32| {
            let mut pose = stands.clone();
            skin.bend_arm(0, &mut pose, thigh + Vec3::new(out, 0.0, 0.04), Vec3::new(1.0, 0.0, -0.5));
            pose
        };
        // in it all the while, and in and out of it by turns
        let swings: Vec<Vec<Mat4>> = (0..24).map(|k| pose(0.15 + 0.12 * (k as f32 / 24.0 * std::f32::consts::TAU).cos())).collect();
        let mut build = Passer::new(skin.mesh, Quat::IDENTITY);
        build.round(&mut world, &skin, &[pose(0.03)], 1.0, 0.0);
        build.round(&mut world, &skin, &swings, 1.0, 1.4);
        world.add_static("anna", skin.mesh, Mat4::from_translation(Vec3::new(300.0, 0.0, 3.0)), None);
        let mut deep = |bones: Vec<Mat4>| {
            world.set_bones("anna", bones);
            world.skins_in("anna", "anna").first().map_or(0.0, |s| s.depth)
        };
        assert!(deep(pose(0.03)) > 0.03, "this pose is in it");
        for frame in build.rounds.iter().flat_map(|r| (0..r.frames.len()).map(|k| r.frames.pose(k).collect())) {
            let deep = deep(frame);
            assert!(deep < 0.015, "{deep}");
        }
        // and what goes round has no jump in it, its end to its beginning neither
        let round = &build.rounds[1].frames;
        let hand = |k: usize| skin.joint(&round.pose(k % 24).collect::<Vec<_>>(), bone("LeftHand"));
        let quickest = (0..24).map(|k| hand(k).distance(hand(k + 1))).fold(0.0, f32::max);
        assert!(quickest < 0.08, "{quickest} m from one frame to the next");
    }

    #[test]
    fn poses_held_small_are_the_poses_they_were() {
        let bone = |k: usize, j: usize| Mat4::from_scale_rotation_translation(Vec3::splat(0.97), Quat::from_euler(rapier3d::glamx::EulerRot::XYZ, k as f32 * 0.3, j as f32 * 0.2, 1.0), Vec3::new(j as f32 * 0.1, k as f32, -0.4));
        let poses: Vec<Vec<Mat4>> = (0..5).map(|k| (0..65).map(|j| bone(k, j)).collect()).collect();
        let held = Frames::of(&poses);
        assert_eq!((held.len(), held.pose(4).count()), (5, 65));
        let far = Vec3::new(0.6, 1.8, 0.3);
        let off = (0..5).flat_map(|k| held.pose(k).zip(&poses[k]).map(|(a, b)| a.transform_point3(far).distance(b.transform_point3(far))).collect::<Vec<_>>()).fold(0.0, f32::max);
        assert!(off < 1e-4, "{off} m");
        assert!(size_of_val(&held.held[0]) <= size_of::<Mat4>() / 2);
        assert_eq!(Frames::of(&[]).len(), 0);
        let read = Frames::from_bytes(&held.bytes()).expect("whole");
        assert_eq!((read.bones, read.most, &read.held), (held.bones, held.most, &held.held), "as it was from the disk");
    }

    #[test]
    fn those_far_off_cost_no_physics_and_are_seldom_posed() {
        let mut world = street(&[4.0, 60.0, 61.0, 62.0, 63.0, 64.0, 65.0, 66.0, 67.0], 100);
        let before = world.physics.colliders.len();
        let (mut posed, mut solid) = (0.0, 0.0f32);
        for _ in 0..1200 {
            world.step(&Input::default());
            posed += value(&world, "throng.posed");
            solid = solid.max(value(&world, "throng.solid"));
            assert!(world.physics.colliders.len() <= before + 1);
        }
        assert_eq!(solid, 1.0, "only the one who passes by the player");
        // the one near at every step, and the eight far ones at a quarter of them or fewer
        assert!((1200.0..1200.0 + 8.0 * 320.0).contains(&posed), "{posed}");
        assert!(at(&world, "passer3").x > -5.0, "yet they get on: {}", at(&world, "passer3"));
    }

    #[test]
    fn there_are_as_many_as_the_graphics_allow() {
        let mut world = street(&[10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 22.0, 24.0, 26.0, 28.0], 8);
        let shown = |world: &World| world.things.iter().filter(|t| t.name.starts_with("passer") && !t.hidden && t.local != Mat4::from_scale(Vec3::ZERO)).count();
        for (graphics, count) in [(Graphics::High, 8), (Graphics::Low, 3), (Graphics::High, 8)] {
            world.graphics = graphics;
            (0..3).for_each(|_| world.step(&Input::default()));
            assert_eq!((value(&world, "throng.shown"), shown(&world)), (count as f32, count));
        }
    }

    #[test]
    fn one_goes_round_who_stands_in_the_way() {
        let mut world = street(&[-0.3], 1);
        let mut least = f32::MAX;
        for _ in 0..1800 {
            world.step(&Input::default());
            least = least.min(flat(at(&world, "passer0")).length());
        }
        assert!(world.clips.is_empty(), "nobody walks into the player");
        assert!((0.55..1.6).contains(&least), "{least}");
        assert!(at(&world, "passer0").x > 3.0, "and gets past: {}", at(&world, "passer0"));
    }
}
