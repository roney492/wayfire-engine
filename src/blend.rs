//! Moves that cross-fade: a clip gives way to another clip or to a pose over a moment, instead of jumping
//! there. What is mixed is each node's own place, turn and size on the one above it, before the walk down
//! the tree: finished matrices mixed with each other shrink every limb that is turned between them.
//!
//! `Fade` keeps one body's moves; `Stance` is a pose taken apart, for a game that weighs its own mixes.
//! For a body that something else poses afresh in each step there is `Handover`, which needs no clip.

use rapier3d::glamx::{Mat4, Quat, Vec3};

use super::{Clip, Keys, Skin, Track};
use crate::handover::part;
use crate::{DT, World};

/// Fades that are on at once at the most: of any before them the pose is kept, but no longer moves.
const DEEP: usize = 4;
/// How far a limb of another file's clip may differ in length and still be taken for the same, as a share.
const ALIKE: f32 = 0.02;

/// Its size, its turn and its place on what it hangs from.
type Part = (Vec3, Quat, Vec3);

/// A pose taken apart: for each node of a model how it is on the one above it.
#[derive(Clone)]
pub struct Stance(Vec<Part>);

/// How far each part of a body goes by the second of two stances (`Skin::mask`).
#[derive(Clone)]
pub struct Mask(Vec<f32>);

impl Stance {
    /// `share` of the way from this to `other`, each turn the short way round.
    pub fn mix(&self, other: &Stance, share: f32) -> Stance {
        Stance(self.0.iter().zip(&other.0).map(|(a, b)| between(a, b, share)).collect())
    }

    /// The same for the parts in `mask` alone: the arms of one clip on the legs of another.
    pub fn mix_by(&self, other: &Stance, share: f32, mask: &Mask) -> Stance {
        Stance(self.0.iter().zip(&other.0).zip(&mask.0).map(|((a, b), m)| between(a, b, share * m)).collect())
    }
}

fn between(a: &Part, b: &Part, share: f32) -> Part {
    match share {
        0.0 => *a,
        1.0 => *b,
        _ => (a.0.lerp(b.0, share), a.1.slerp(b.1, share).normalize(), a.2.lerp(b.2, share)),
    }
}

/// Where in its keys a track is at `t`: as `Skin::moves` has it, which a test holds it to.
fn sample(track: &Track, t: f32, (size, turn, at): &mut Part) {
    let next = track.times.partition_point(|&k| k <= t);
    let (a, mut b) = (next.saturating_sub(1), next.min(track.times.len() - 1));
    if track.step {
        b = a;
    }
    let share = if a == b { 0.0 } else { (t - track.times[a]) / (track.times[b] - track.times[a]) };
    match &track.keys {
        Keys::Place(k) => *at = k[a].lerp(k[b], share),
        Keys::Turn(k) => *turn = k[a].slerp(k[b], share).normalize(),
        Keys::Size(k) => *size = k[a].lerp(k[b], share),
    }
}

fn mat((size, turn, at): Part) -> Mat4 {
    Mat4::from_scale_rotation_translation(size, turn, at)
}

impl Skin {
    /// Clip `clip` at `t` seconds, taken apart; with no such clip, the model at rest.
    pub fn stance(&self, clip: usize, t: f32) -> Stance {
        let mut parts: Vec<Part> = self.nodes.iter().map(|n| (n.size, n.turn, n.at)).collect();
        if let Some(clip) = self.clips.get(clip) {
            let t = if clip.seconds > 0.0 { t.rem_euclid(clip.seconds) } else { 0.0 };
            clip.tracks.iter().for_each(|track| sample(track, t, &mut parts[track.node]));
        }
        // a bone that is no node of the file's, added since or made in code, by where its joint is
        parts.extend(self.bones[self.read_bones()..].iter().map(|b| (Vec3::ONE, Quat::IDENTITY, b.rest)));
        Stance(parts)
    }

    /// Any pose taken apart: `moves` as `bend` takes them.
    pub fn stance_of(&self, moves: &[Mat4]) -> Stance {
        let back = self.by.inverse();
        let mut places: Vec<Mat4> = Vec::with_capacity(self.nodes.len());
        let mut parts: Vec<Part> = Vec::with_capacity(self.nodes.len() + 4);
        for node in &self.nodes {
            let above = node.parent.map_or(Mat4::IDENTITY, |p| places[p]);
            let part = match node.bone.and_then(|(bone, unrest)| Some(back * *moves.get(bone)? * self.by * unrest.inverse())) {
                Some(place) => (above.inverse() * place).to_scale_rotation_translation(),
                None => (node.size, node.turn, node.at),
            };
            places.push(above * mat(part));
            parts.push(part);
        }
        for (i, bone) in self.bones.iter().enumerate().skip(self.read_bones()) {
            let above = bone.parent.and_then(|p| moves.get(p)).copied().unwrap_or(Mat4::IDENTITY);
            let on = above.inverse() * moves.get(i).copied().unwrap_or(above) * Mat4::from_translation(bone.rest);
            parts.push(on.to_scale_rotation_translation());
        }
        Stance(parts)
    }

    /// The moves that `pose` and `bend` take to show a stance.
    pub fn show(&self, stance: &Stance) -> Vec<Mat4> {
        let mut moves = vec![Mat4::IDENTITY; self.bones.len()];
        let back = self.by.inverse();
        let mut places: Vec<Mat4> = Vec::with_capacity(self.nodes.len());
        for (node, &part) in self.nodes.iter().zip(&stance.0) {
            let above = node.parent.map_or(Mat4::IDENTITY, |p| places[p]);
            let place = above * mat(part);
            places.push(place);
            if let Some((bone, unrest)) = node.bone {
                moves[bone] = self.by * place * unrest * back;
            }
        }
        for (i, &part) in (self.read_bones()..self.bones.len()).zip(stance.0.iter().skip(self.nodes.len())) {
            let above = self.bones[i].parent.map_or(Mat4::IDENTITY, |p| moves[p]);
            moves[i] = above * mat(part) * Mat4::from_translation(-self.bones[i].rest);
        }
        moves
    }

    /// The bones named and all that hangs from them, for `Stance::mix_by`: `["spine"]` is the upper body.
    pub fn mask(&self, names: &[&str]) -> Result<Mask, String> {
        if let Some(name) = names.iter().find(|&&n| !self.bones.iter().any(|b| b.name == n)) {
            return Err(format!("no bone {name} to mask by"));
        }
        let mut bones = Vec::with_capacity(self.bones.len());
        for bone in &self.bones {
            bones.push(names.contains(&bone.name.as_str()) || bone.parent.is_some_and(|p| bones[p]));
        }
        let mut parts: Vec<bool> = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            parts.push(node.bone.map_or(node.parent.is_some_and(|p| parts[p]), |(b, _)| bones[b]));
        }
        parts.extend(&bones[self.read_bones()..]);
        Ok(Mask(parts.into_iter().map(f32::from).collect()))
    }

    /// Clip `clip` of another file (`load_clips`) made one of this model's own, its bones found by their
    /// names. Gives its place in `clips`, or says why it cannot be: a clip names the nodes of its own file, and
    /// on a body that is built or stood otherwise it would stretch the limbs or wring them.
    pub fn take_clip(&mut self, from: &Skin, clip: usize) -> Result<usize, String> {
        let theirs = from.clips.get(clip).ok_or(format!("there is no clip {clip}: that file has {}", from.clips.len()))?;
        let refuse = |why: String| Err(format!("clip {} is not for this model: {why}", theirs.name));
        let mut tracks = Vec::new();
        let mut keyed = vec![[false; 3]; from.nodes.len()];
        for track in &theirs.tracks {
            keyed[track.node][match track.keys { Keys::Place(_) => 0, Keys::Turn(_) => 1, Keys::Size(_) => 2 }] = true;
        }
        // (what holds no bone, such as a light or a mesh, is nothing to a skeleton)
        let mut holds = vec![false; from.nodes.len()];
        for (i, node) in from.nodes.iter().enumerate().rev() {
            holds[i] |= node.bone.is_some();
            if let (true, Some(p)) = (holds[i], node.parent) {
                holds[p] = true;
            }
        }
        let mut found = vec![None; from.nodes.len()];
        for (i, node) in from.nodes.iter().enumerate().filter(|(i, _)| holds[*i]) {
            let Some((bone, _)) = node.bone else {
                if keyed[i].contains(&true) {
                    return refuse("it moves a node above the bones that is no bone".into());
                }
                continue;
            };
            let name = &from.bones[bone].name;
            let mut named = self.nodes.iter().enumerate().filter(|(_, n)| n.bone.is_some_and(|(b, _)| self.bones[b].name == *name));
            let (here, mine) = match (named.next(), named.next()) {
                (Some(one), None) => one,
                (Some(_), Some(_)) => return refuse(format!("two of its bones are named {name}")),
                // one that is not moved is not missed
                (None, _) if !keyed[i].contains(&true) => continue,
                (None, _) => return refuse(format!("it has no bone {name}")),
            };
            let ((over, above), (their_over, their_above)) = (self.over(here), from.over(i));
            let named = |skin: &Skin, bone: Option<usize>| bone.map(|b| skin.bones[b].name.clone());
            if named(self, over) != named(from, their_over) {
                return refuse(format!("{name} hangs from another bone in it"));
            }
            if !above.abs_diff_eq(their_above, ALIKE * above.to_cols_array().iter().fold(1.0, |m: f32, v| m.max(v.abs()))) {
                return refuse(format!("what {name} hangs from is stood or sized otherwise"));
            }
            let long = mine.at.length();
            let near = |at: Vec3| (at.length() - long).abs() <= ALIKE * long.max(1e-4);
            for track in theirs.tracks.iter().filter(|t| t.node == i) {
                if let Keys::Place(keys) = &track.keys
                    && over.is_some()
                    && let Some(at) = keys.iter().find(|&&at| !near(at))
                {
                    return refuse(format!("{name} is {:.3} from the bone above it there and {long:.3} here", at.length()));
                }
            }
            // what the clip leaves alone is as this model has it
            if !keyed[i][0] && mine.at.distance(node.at) > ALIKE * long.max(1e-4)
                || !keyed[i][1] && mine.turn.dot(node.turn).abs() < 0.9998
                || !keyed[i][2] && mine.size.distance(node.size) > ALIKE * mine.size.length()
            {
                return refuse(format!("{name} is made otherwise, and the clip does not say how it is to be"));
            }
            found[i] = Some(here);
        }
        for track in &theirs.tracks {
            if let Some(node) = found[track.node] {
                let keys = match &track.keys {
                    Keys::Place(k) => Keys::Place(k.clone()),
                    Keys::Turn(k) => Keys::Turn(k.clone()),
                    Keys::Size(k) => Keys::Size(k.clone()),
                };
                tracks.push(Track { node, times: track.times.clone(), keys, step: track.step });
            }
        }
        if tracks.is_empty() {
            return refuse("it moves none of its bones".into());
        }
        self.clips.push(Clip { name: theirs.name.clone(), seconds: theirs.seconds, tracks });
        Ok(self.clips.len() - 1)
    }

    /// The bone a node hangs from, and what is between the two.
    fn over(&self, node: usize) -> (Option<usize>, Mat4) {
        let (mut up, mut between) = (self.nodes[node].parent, Mat4::IDENTITY);
        while let Some(node) = up.map(|p| &self.nodes[p]) {
            if let Some((bone, _)) = node.bone {
                return (Some(bone), between);
            }
            between = mat((node.size, node.turn, node.at)) * between;
            up = node.parent;
        }
        (None, between)
    }

    /// How many of the bones are nodes of the file. They come first.
    fn read_bones(&self) -> usize {
        self.nodes.iter().filter(|n| n.bone.is_some()).count()
    }
}

/// A clip as a `Fade` plays it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Play {
    pub clip: usize,
    /// How fast, 1 as it was recorded; less than 0 goes backwards.
    pub speed: f32,
    /// How far through it, 0 to 1, the left foot lands, for one that walks or runs: two that tell it are kept in
    /// step while the one gives way to the other, so that the feet do not cross.
    pub stride: Option<f32>,
    /// It is played through and stays at its end, not round and round.
    pub once: bool,
}

impl Play {
    /// Round and round as recorded.
    pub fn of(clip: usize) -> Play {
        Play { clip, speed: 1.0, stride: None, once: false }
    }
}

enum Shows {
    Clip(Play),
    Pose(Vec<Mat4>),
}

/// One of the moves that are on.
struct Layer {
    shows: Shows,
    /// Seconds into its clip.
    t: f32,
    /// Seconds since it began to come on, and how many it takes.
    since: f32,
    takes: f32,
    /// How each part was last turned from how those under it have it. It goes on the way round it began, also
    /// where the two turn so far apart meanwhile that the other way has become the shorter.
    ways: Vec<Quat>,
}

impl Layer {
    /// How much of it shows over those under it, 0 to 1, eased at both ends.
    fn share(&self) -> f32 {
        let s = if self.takes > 0.0 { (self.since / self.takes).clamp(0.0, 1.0) } else { 1.0 };
        s * s * (3.0 - 2.0 * s)
    }

    fn moves(&self, skin: &Skin) -> Vec<Mat4> {
        match &self.shows {
            Shows::Clip(play) => skin.moves(play.clip, self.t),
            Shows::Pose(moves) => moves.clone(),
        }
    }

    fn stance(&self, skin: &Skin) -> Stance {
        match &self.shows {
            Shows::Clip(play) => skin.stance(play.clip, self.t),
            Shows::Pose(moves) => skin.stance_of(moves),
        }
    }
}

/// What one body shows, and what it is still on its way from. Tell it in each step what is to be seen
/// (`play`, or `pose` and `follow`) and show what `bend` or `step` gives. One fade broken off by
/// another goes on under it, so the body goes on from where it is. With none on, the moves are to the
/// bit those of `Skin::moves` or of the pose given, and cost no more.
#[derive(Default)]
pub struct Fade {
    /// Nothing fades: each change shows at once.
    pub off: bool,
    /// The newest last.
    layers: Vec<Layer>,
}

impl Fade {
    /// This clip from now on, come to over `seconds`. Said again of the clip that is on already, it only
    /// takes the new speed. One that is still going out comes on again from where it is.
    pub fn play(&mut self, skin: &Skin, play: Play, seconds: f32) {
        if let Some(Layer { shows: Shows::Clip(on), .. }) = self.layers.last_mut()
            && on.clip == play.clip
        {
            *on = play;
            return;
        }
        let long = |clip: usize| skin.clips.get(clip).map_or(0.0, |c| c.seconds);
        let again = self.layers.iter().rev().find(|l| matches!(l.shows, Shows::Clip(p) if p.clip == play.clip)).map(|l| l.t);
        let in_step = self.layers.last().and_then(|l| match l.shows {
            Shows::Clip(on) if long(on.clip) > 0.0 => Some((l.t / long(on.clip) - on.stride? + play.stride?).rem_euclid(1.0) * long(play.clip)),
            _ => None,
        });
        let start = if play.once { 0.0 } else { in_step.or(again).unwrap_or(0.0) };
        self.begin(Shows::Clip(play), start, seconds);
    }

    /// This pose from now on, come to over `seconds`: moves as `Skin::bend` takes them. Where the game makes it anew
    /// in each step, it tells the later ones with `follow`.
    pub fn pose(&mut self, moves: Vec<Mat4>, seconds: f32) {
        self.begin(Shows::Pose(moves), 0.0, seconds);
    }

    /// The pose that is on, as it is by now. Nothing while a clip is on.
    pub fn follow(&mut self, moves: Vec<Mat4>) {
        if let Some(Layer { shows: Shows::Pose(on), .. }) = self.layers.last_mut() {
            *on = moves;
        }
    }

    fn begin(&mut self, shows: Shows, t: f32, seconds: f32) {
        if self.off || seconds <= 0.0 || self.layers.is_empty() {
            self.layers.clear();
        }
        let takes = if self.layers.is_empty() { 0.0 } else { seconds };
        self.layers.push(Layer { shows, t, since: 0.0, takes, ways: Vec::new() });
    }

    /// Whether it has been told anything to show.
    pub fn shows(&self) -> bool {
        !self.layers.is_empty()
    }

    /// How much of the newest move shows, 0 to 1; 1 with no fade on.
    pub fn share(&self) -> f32 {
        self.layers.last().map_or(1.0, Layer::share)
    }

    /// The clip that is on or coming on, and the seconds into it. None for a pose.
    pub fn playing(&self) -> Option<(usize, f32)> {
        self.layers.last().and_then(|l| if let Shows::Clip(play) = l.shows { Some((play.clip, l.t)) } else { None })
    }

    /// `seconds` on, and the moves that show it.
    pub fn step(&mut self, skin: &Skin, seconds: f32) -> Vec<Mat4> {
        self.advance(skin, seconds);
        match &self.layers[..] {
            [] => vec![Mat4::IDENTITY; skin.bones.len()],
            [only] => only.moves(skin),
            _ => skin.show(&self.stance(skin)),
        }
    }

    /// A step of the world on, shown on the thing of this name. Tells scripts `NAME.fading`, how much of the newest move
    /// shows, and `NAME.clip`, which one that is, or -1 for a pose.
    pub fn bend(&mut self, skin: &Skin, world: &mut World, name: &str) -> Vec<Mat4> {
        let moves = self.step(skin, DT);
        skin.bend(world, name, &moves);
        world.report(&format!("{name}.fading"), self.share());
        world.report(&format!("{name}.clip"), self.playing().map_or(-1.0, |(clip, _)| clip as f32));
        moves
    }

    /// What is seen now, taken apart, as to lay the arms of one `Fade` on the legs of another (`Stance::mix_by`).
    pub fn stance(&mut self, skin: &Skin) -> Stance {
        let mut layers = self.layers.iter_mut();
        let Some(first) = layers.next() else { return skin.stance(usize::MAX, 0.0) };
        let mut seen = first.stance(skin);
        for layer in layers {
            let (share, to) = (layer.share(), layer.stance(skin));
            let fresh = layer.ways.len() != to.0.len();
            layer.ways.resize(to.0.len(), Quat::IDENTITY);
            for ((a, b), way) in seen.0.iter_mut().zip(&to.0).zip(&mut layer.ways) {
                let turn = (b.1 * a.1.inverse()).normalize();
                *way = if (if fresh { turn.w } else { turn.dot(*way) }) < 0.0 { -turn } else { turn };
                *a = (a.0.lerp(b.0, share), (part(*way, share) * a.1).normalize(), a.2.lerp(b.2, share));
            }
        }
        seen
    }

    fn advance(&mut self, skin: &Skin, seconds: f32) {
        self.layers.iter_mut().for_each(|l| l.since += seconds);
        // whatever is under one that has come on is not seen
        if let Some(on) = self.layers.iter().rposition(|l| l.since >= l.takes) {
            self.layers.drain(..on);
        }
        if self.layers.len() > DEEP {
            let deep = self.layers.len() - DEEP;
            let above = self.layers.split_off(deep + 1);
            let moves = skin.show(&self.stance(skin));
            self.layers = vec![Layer { shows: Shows::Pose(moves), t: 0.0, since: 0.0, takes: 0.0, ways: Vec::new() }];
            self.layers.extend(above);
        }
        // those that walk go through their strides together, at the pace of what is seen of each
        let long = |clip: usize| skin.clips.get(clip).map_or(0.0, |c| c.seconds);
        let mut pace: Option<f32> = None;
        for layer in &self.layers {
            if let Shows::Clip(Play { clip, speed, stride: Some(_), .. }) = layer.shows
                && long(clip) > 0.0
            {
                let own = speed / long(clip);
                pace = Some(pace.map_or(own, |pace| pace + (own - pace) * layer.share()));
            }
        }
        let alone = self.layers.len() == 1;
        for layer in &mut self.layers {
            let Shows::Clip(play) = layer.shows else { continue };
            let end = long(play.clip);
            layer.t += match (play.stride, pace) {
                (Some(_), Some(pace)) if !alone => pace * end * seconds,
                _ => play.speed * seconds,
            };
            if play.once {
                // (at its very end a clip has come round to its beginning)
                layer.t = layer.t.clamp(0.0, end.next_down().max(0.0));
            } else if end > 0.0 {
                layer.t = layer.t.rem_euclid(end);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Bone, Node};
    use super::*;

    const NAMES: [&str; 7] = ["hips", "spine", "arm", "hand", "thigh", "shin", "jaw"];
    /// Which each hangs from, and where on it.
    const BUILD: [(Option<usize>, [f32; 3]); 6] = [
        (None, [0.0, 1.0, 0.0]),
        (Some(0), [0.0, 0.5, 0.0]),
        (Some(1), [0.3, 0.0, 0.0]),
        (Some(2), [0.3, 0.0, 0.0]),
        (Some(0), [0.1, -0.1, 0.0]),
        (Some(4), [0.0, -0.45, 0.0]),
    ];

    /// A body under a node that is no bone, half as big again as made, with a jaw it was given later.
    /// `first` is where its nodes begin, so that two files do not number them alike.
    fn body(first: usize) -> Skin {
        let root = Mat4::from_rotation_y(0.4);
        let mut nodes = vec![];
        for i in 0..first {
            nodes.push(Node { parent: i.checked_sub(1), at: Vec3::ZERO, turn: if i == 0 { Quat::from_rotation_y(0.4) } else { Quat::IDENTITY }, size: Vec3::ONE, bone: None });
        }
        let (mut bones, mut places) = (Vec::new(), Vec::<Mat4>::new());
        for (i, (parent, at)) in BUILD.iter().enumerate() {
            let at = Vec3::from_array(*at);
            let place = parent.map_or(root, |p| places[p]) * Mat4::from_translation(at);
            places.push(place);
            nodes.push(Node { parent: Some(parent.map_or(first - 1, |p| p + first)), at, turn: Quat::IDENTITY, size: Vec3::ONE, bone: Some((i, place.inverse())) });
            bones.push(Bone { name: NAMES[i].into(), parent: *parent, rest: place.w_axis.truncate() });
        }
        bones.push(Bone { name: NAMES[6].into(), parent: Some(1), rest: places[1].w_axis.truncate() + Vec3::Z * 0.1 });
        let mut skin = Skin::of(0, bones, Vec::new(), Vec::new());
        skin.nodes = nodes;
        skin.clips = vec![
            clip("walk", first, 1.0, |x| [0.0, 0.1 * x.sin(), 0.5 * x.sin(), 0.3, 0.6 * x.sin(), 0.4 - 0.4 * x.cos()]),
            clip("run", first, 0.6, |x| [0.1, 0.3, 1.0 * x.sin(), 1.4, 1.0 * x.sin(), 0.9 - 0.7 * x.cos()]),
            clip("wave", first, 1.5, |x| [0.0, -0.2, 2.6, 0.5 * x.sin(), 0.0, 0.0]),
        ];
        skin.transform(Mat4::from_scale(Vec3::splat(1.5)));
        skin
    }

    /// Every bone turned by these about its own X or Z, and the hips bobbing.
    fn clip(name: &str, first: usize, seconds: f32, turns: impl Fn(f32) -> [f32; 6]) -> Clip {
        let count = 33;
        let times: Vec<f32> = (0..count).map(|k| seconds * k as f32 / (count - 1) as f32).collect();
        let at = |k: usize| std::f32::consts::TAU * k as f32 / (count - 1) as f32;
        let turned = |i: usize, by: f32| if i == 2 { Quat::from_rotation_z(by) } else { Quat::from_rotation_x(by) };
        let mut tracks: Vec<Track> = (0..6)
            .map(|i| Track { node: first + i, times: times.clone(), keys: Keys::Turn((0..count).map(|k| turned(i, turns(at(k))[i])).collect()), step: false })
            .collect();
        let bob = (0..count).map(|k| Vec3::new(0.0, 1.0 + 0.03 * at(k).sin(), 0.0)).collect();
        tracks.push(Track { node: first, times, keys: Keys::Place(bob), step: false });
        Clip { name: name.into(), seconds, tracks }
    }

    fn joints(skin: &Skin, moves: &[Mat4]) -> Vec<Vec3> {
        skin.bones.iter().zip(moves).map(|(b, m)| m.transform_point3(b.rest)).collect()
    }

    /// The furthest any joint went between two poses, in metres.
    fn went(skin: &Skin, a: &[Mat4], b: &[Mat4]) -> f32 {
        joints(skin, a).iter().zip(joints(skin, b)).map(|(a, b)| a.distance(b)).fold(0.0, f32::max)
    }

    fn keeps_its_limbs(skin: &Skin, moves: &[Mat4]) {
        let now = joints(skin, moves);
        for (i, bone) in skin.bones.iter().enumerate() {
            if let Some(p) = bone.parent {
                let (long, made) = (now[i].distance(now[p]), bone.rest.distance(skin.bones[p].rest));
                assert!((long - made).abs() < 1e-4, "{} is {long} long, made {made}", bone.name);
            }
            let sizes = [moves[i].x_axis, moves[i].y_axis, moves[i].z_axis].map(|a| a.truncate().length());
            assert!(sizes.iter().all(|s| (s - 1.0).abs() < 1e-3), "{} is shrunk to {sizes:?}", bone.name);
        }
    }

    /// The most any clip of these moves a joint in a step by itself.
    fn quickest(skin: &Skin, clips: &[usize]) -> f32 {
        let step = |c: usize, i: usize| went(skin, &skin.moves(c, i as f32 * DT), &skin.moves(c, (i + 1) as f32 * DT));
        clips.iter().flat_map(|&c| (0..90).map(move |i| step(c, i))).fold(0.0, f32::max)
    }

    #[test]
    fn a_clip_taken_apart_and_shown_is_to_the_bit_what_it_was() {
        let skin = body(2);
        for clip in 0..3 {
            for i in 0..50 {
                let t = 0.037 * i as f32;
                let (was, now) = (skin.moves(clip, t), skin.show(&skin.stance(clip, t)));
                assert_eq!(was[..6], now[..6]);
                assert!(was[6].abs_diff_eq(now[6], 1e-5), "nor does the added bone move");
                // and a finished pose taken apart is that pose again
                let again = skin.show(&skin.stance_of(&was));
                assert!(was.iter().zip(&again).all(|(a, b)| a.abs_diff_eq(*b, 2e-5)), "clip {clip} at {t}");
            }
        }
        let rest = skin.show(&skin.stance(9, 0.0));
        assert!(rest.iter().all(|m| m.abs_diff_eq(Mat4::IDENTITY, 1e-5)), "no such clip is the rest");
    }

    #[test]
    fn a_fade_keeps_the_limbs_begins_and_ends_as_the_clips_and_nothing_leaps() {
        let skin = body(2);
        let mut fade = Fade::default();
        let (mut t, mut was) = (0.0f32, Vec::new());
        fade.play(&skin, Play::of(0), 0.3);
        for _ in 0..40 {
            was = fade.step(&skin, DT);
            t = (t + DT).rem_euclid(1.0);
            assert_eq!(was, skin.moves(0, t), "with no fade on it is the clip and nothing else");
        }
        // to a clip with the arm over the head, 0.9 m off at the hand
        let most = quickest(&skin, &[0, 2]);
        let far = went(&skin, &was, &skin.moves(2, 0.0));
        let steps = (0.3 / DT).round();
        let mut on = 0.0f32;
        for step in 0..30 {
            fade.play(&skin, Play::of(2), 0.3);
            let now = fade.step(&skin, DT);
            on += DT;
            keeps_its_limbs(&skin, &now);
            // an eased fade is at its quickest half as quick again as an even one, and the hand goes
            // round by an arc, half a circle at the most
            let bound = most + 1.5 * std::f32::consts::FRAC_PI_2 * far / steps;
            let moved = went(&skin, &was, &now);
            assert!(moved < bound, "{moved} m in step {step}, not {bound}");
            if step as f32 > steps {
                assert_eq!((now.clone(), fade.share()), (skin.moves(2, on), 1.0), "it ends as the second clip");
            }
            was = now;
        }
        assert!(far > 0.6, "the two are far enough apart to tell: {far}");
    }

    #[test]
    fn a_fade_broken_off_goes_on_from_where_the_body_is() {
        let skin = body(2);
        let bound = quickest(&skin, &[0, 1, 2]) + 1.5 * std::f32::consts::FRAC_PI_2 * 1.4 / (0.3 / DT);
        let pose = skin.moves(2, 0.4);
        let mut fade = Fade::default();
        fade.play(&skin, Play::of(0), 0.3);
        let mut was = fade.step(&skin, DT);
        let mut before = 0.0;
        for step in 0..240 {
            // something else long before the last has come on, and then nothing new
            match (step % 7, step / 7 % 4) {
                (0, k) if step < 196 && k < 3 => fade.play(&skin, Play::of(k), 0.3),
                (0, _) if step < 196 => fade.pose(pose.clone(), 0.3),
                _ => {}
            }
            let now = fade.step(&skin, DT);
            let moved = went(&skin, &was, &now);
            assert!(moved < bound, "{moved} m in step {step}, not {bound}");
            assert!((moved - before).abs() < 0.05, "{before} m and then {moved} in step {step}");
            keeps_its_limbs(&skin, &now);
            assert!(fade.layers.len() <= DEEP + 1);
            (was, before) = (now, moved);
        }
        assert_eq!((fade.layers.len(), was), (1, pose), "it comes to the last it was told");
        // one that was going out comes on again from where it is
        fade.play(&skin, Play::of(0), 0.3);
        (0..5).for_each(|_| drop(fade.step(&skin, DT)));
        fade.play(&skin, Play::of(1), 0.3);
        fade.step(&skin, DT);
        let at = fade.layers[1].t;
        fade.play(&skin, Play::of(0), 0.3);
        assert_eq!(fade.playing(), Some((0, at)));
    }

    #[test]
    fn turns_go_the_short_way_and_keep_to_it() {
        let skin = body(2);
        let turned = |by: f32| {
            let mut stance = skin.stance(9, 0.0);
            stance.0[4].1 = Quat::from_rotation_z(by);
            stance
        };
        let angle = |s: &Stance| 2.0 * s.0[4].1.z.atan2(s.0[4].1.w);
        let half = turned(3.0).mix(&turned(-3.0), 0.5);
        assert!((angle(&half).abs() - std::f32::consts::PI).abs() < 1e-3, "over the back, 16 degrees, and not round by the front");
        // two that turn past half a circle apart while one gives way to the other
        let mut fade = Fade::default();
        fade.pose(skin.show(&turned(0.0)), 0.0);
        fade.step(&skin, DT);
        fade.pose(skin.show(&turned(2.9)), 0.4);
        let mut was = fade.step(&skin, DT);
        for step in 0..24 {
            fade.follow(skin.show(&turned(2.9 + 0.03 * step as f32)));
            let now = fade.step(&skin, DT);
            let most = Quat::from_mat4(&was[2]).angle_between(Quat::from_mat4(&now[2]));
            assert!(most < 0.3, "{most} radians in step {step}");
            was = now;
        }
    }

    #[test]
    fn two_that_walk_are_kept_in_step() {
        let skin = body(2);
        let mut fade = Fade::default();
        let walk = Play { stride: Some(0.25), ..Play::of(0) };
        let run = Play { stride: Some(0.5), ..Play::of(1) };
        fade.play(&skin, walk, 0.4);
        (0..23).for_each(|_| drop(fade.step(&skin, DT)));
        let mut last = fade.layers[0].t;
        for step in 0..40 {
            fade.play(&skin, run, 0.4);
            fade.step(&skin, DT);
            if let [a, b] = &fade.layers[..] {
                let off = (a.t / 1.0 - 0.25 - (b.t / 0.6 - 0.5)).rem_euclid(1.0);
                assert!(off < 1e-3 || off > 0.999, "{off} of a stride apart in step {step}");
                let pace = (a.t - last).rem_euclid(1.0) / DT;
                assert!((0.99..1.68).contains(&pace), "between the two paces: {pace}");
                last = a.t;
            }
        }
        assert_eq!(fade.layers.len(), 1);
    }

    #[test]
    fn a_mask_lays_the_arms_of_one_on_the_legs_of_another() {
        let skin = body(2);
        let (legs, arms) = (skin.stance(1, 0.2), skin.stance(2, 0.2));
        let both = skin.show(&legs.mix_by(&arms, 1.0, &skin.mask(&["spine"]).expect("a mask")));
        let turn = |moves: &[Mat4], on: usize, i: usize| Quat::from_mat4(&moves[on]).inverse() * Quat::from_mat4(&moves[i]);
        let (run, wave) = (skin.moves(1, 0.2), skin.moves(2, 0.2));
        assert!([0, 4, 5].iter().all(|&i| both[i] == run[i]), "hips and legs are the one's");
        assert!([1, 2, 3].iter().all(|&i| turn(&both, i - 1, i).angle_between(turn(&wave, i - 1, i)) < 1e-3), "the rest is the other's");
        keeps_its_limbs(&skin, &both);
        assert!(skin.mask(&["tail"]).is_err());
    }

    #[test]
    fn a_clip_of_another_file_is_matched_by_its_bones_names_or_refused() {
        let (mut skin, mut other) = (body(2), body(1));
        // the same body, its nodes numbered otherwise
        let taken = skin.take_clip(&other, 2).expect("it fits");
        assert_eq!((taken, skin.clips[taken].name.as_str()), (3, "wave"));
        for t in [0.0, 0.4, 1.1] {
            assert_eq!(skin.moves(taken, t), skin.moves(2, t));
        }
        assert!(skin.take_clip(&other, 7).is_err_and(|e| e.contains("no clip 7")));
        other.nodes[4].at.x = 0.4;
        let why = skin.take_clip(&other, 2).expect_err("a longer arm");
        assert!(why.contains("hand") && why.contains("wave"), "{why}");
        other.nodes[4].at.x = 0.3;
        other.bones[5].name = "calf".into();
        assert!(skin.take_clip(&other, 2).is_err_and(|e| e.contains("no bone calf")));
        assert_eq!(skin.clips.len(), 4, "and nothing is left of one that is refused");
    }

    #[test]
    fn switched_off_each_change_shows_at_once() {
        let skin = body(2);
        let mut fade = Fade { off: true, ..Fade::default() };
        fade.play(&skin, Play::of(0), 0.3);
        fade.step(&skin, 0.5);
        fade.play(&skin, Play::of(1), 0.3);
        assert_eq!(fade.step(&skin, DT), skin.moves(1, DT));
        // and one that is played once stays at its end
        fade.play(&skin, Play { once: true, ..Play::of(2) }, 0.3);
        let end = fade.step(&skin, 9.0);
        assert!(end.iter().zip(skin.moves(2, 1.4999)).all(|(a, b)| a.abs_diff_eq(b, 1e-3)));
    }

    /// Not a check: what a step costs with a fade on and without, on a body of 67 bones.
    #[test]
    #[ignore = "it times"]
    fn what_a_fade_costs() {
        let mut skin = body(2);
        while skin.nodes.len() < 69 {
            let (at, turn, size) = (Vec3::X * 0.02, Quat::IDENTITY, Vec3::ONE);
            let (parent, i) = (skin.nodes.len() - 1, skin.bones.len() - 1);
            skin.nodes.push(Node { parent: Some(parent), at, turn, size, bone: Some((i, Mat4::IDENTITY)) });
            skin.bones.insert(i, Bone { name: format!("b{i}"), parent: Some(i - 1), rest: Vec3::ZERO });
            for clip in &mut skin.clips {
                let times = clip.tracks[0].times.clone();
                let keys = Keys::Turn(times.iter().map(|t| Quat::from_rotation_x(t * 0.1)).collect());
                clip.tracks.push(Track { node: parent + 1, times, keys, step: false });
            }
        }
        let time = |of: &mut dyn FnMut()| {
            let mut took: Vec<f64> = (0..15).map(|_| { let from = std::time::Instant::now(); (0..2000).for_each(|_| of()); from.elapsed().as_secs_f64() * 500.0 }).collect();
            took.sort_by(f64::total_cmp);
            took[7]
        };
        let mut fade = Fade::default();
        let plain = time(&mut || drop(std::hint::black_box(skin.moves(0, 0.3))));
        fade.play(&skin, Play::of(0), 0.3);
        let alone = time(&mut || drop(std::hint::black_box(fade.step(&skin, DT))));
        fade.play(&skin, Play::of(1), 1e9);
        let clips = time(&mut || drop(std::hint::black_box(fade.step(&skin, DT))));
        let mut posed = Fade::default();
        posed.pose(skin.moves(0, 0.1), 0.0);
        posed.pose(skin.moves(2, 0.1), 1e9);
        let poses = time(&mut || drop(std::hint::black_box(posed.step(&skin, DT))));
        println!("{} bones, microseconds: moves {plain:.2}, no fade on {alone:.2}, clip to clip {clips:.2}, pose to pose {poses:.2}", skin.bones.len());
    }
}
