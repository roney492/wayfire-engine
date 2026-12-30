//! Characters whose skin follows a skeleton, bent on the graphics card.

use std::cell::OnceCell;
use std::error::Error;
use std::path::Path;

use gltf::animation::Interpolation;
use gltf::animation::util::ReadOutputs;
use rapier3d::glamx::{Mat4, Quat, Vec3};

use crate::assets::{material_of, open, tinted};
use crate::world::{Pulled, fit};
use crate::hand_pose::Grips;
use crate::hands::HandBones;
use crate::lay::Dots;
use crate::wrists::Arm;
use crate::{Mesh, Vertex, World};

/// (under this module, so that it reads the tracks and nodes below)
#[path = "blend.rs"]
pub(crate) mod blend;

pub struct Bone {
    pub name: String,
    /// Always an earlier bone.
    pub parent: Option<usize>,
    /// Where the joint is when the model stands as it was made.
    pub rest: Vec3,
}

/// One of the model's animations, which `Skin::moves` plays.
pub struct Clip {
    pub name: String,
    /// Where its last key is.
    pub seconds: f32,
    tracks: Vec<Track>,
}

/// The keys of where one node is, how it is turned or how big it is.
struct Track {
    node: usize,
    times: Vec<f32>,
    keys: Keys,
    /// Each key holds until the next.
    step: bool,
}

enum Keys {
    Place(Vec<Vec3>),
    Turn(Vec<Quat>),
    Size(Vec<Vec3>),
}

/// A node of the model's tree, bone or not, as clips move it. Its parent comes before it.
struct Node {
    parent: Option<usize>,
    at: Vec3,
    turn: Quat,
    size: Vec3,
    /// The bone it is, and what takes that bone back from its rest to nothing.
    bone: Option<(usize, Mat4)>,
}

/// The four bones that pull a vertex, and how hard each does.
pub(crate) type Pull = ([usize; 4], [f32; 4]);

pub struct Skin {
    /// The mesh in the world that `pose` bends.
    pub mesh: usize,
    pub bones: Vec<Bone>,
    /// The model's animations, in the file's order.
    pub clips: Vec<Clip>,
    nodes: Vec<Node>,
    pub(crate) rest: Vec<Vertex>,
    pub(crate) pulls: Vec<Pull>,
    /// All that `transform` has done, which the mesh on the card has not.
    pub(crate) by: Mat4,
    /// The arms that have twist bones, left and right.
    pub(crate) wrists: [Option<Arm>; 2],
    /// Those of a skin that has none.
    pub(crate) arms: [OnceCell<Option<Arm>>; 2],
    pub(crate) grips: Grips,
    /// The bones of its hands, found by their names once.
    pub(crate) known: [OnceCell<Option<HandBones>>; 2],
    pub(crate) felt: Dots,
    /// The rest of it, for its arms to be kept out of.
    pub(crate) own: crate::own::Kept,
}

impl Skin {
    /// A skin put together by hand, for tests.
    #[cfg(test)]
    pub(crate) fn of(mesh: usize, bones: Vec<Bone>, rest: Vec<Vertex>, pulls: Vec<Pull>) -> Skin {
        Skin { mesh, bones, clips: Vec::new(), nodes: Vec::new(), rest, pulls, by: Mat4::IDENTITY, wrists: [None; 2], arms: Default::default(), known: Default::default(), grips: Grips::default(), felt: Dots::default(), own: Default::default() }
    }

    /// A character made in code and not read from a file: its bones, each after its parent, its mesh
    /// as it stands at rest, and for each vertex the four bones that pull it and how hard, which add
    /// up to 1. The mesh is added to the world; `bend` poses it.
    pub fn new(world: &mut World, bones: Vec<Bone>, mut mesh: Mesh, pulls: Vec<([usize; 4], [f32; 4])>) -> Skin {
        let fits = pulls.len() == mesh.vertices.len() && pulls.iter().flat_map(|p| p.0).all(|b| b < bones.len());
        let pulls = if fits {
            pulls
        } else {
            let (told, vertices, bones) = (pulls.len(), mesh.vertices.len(), bones.len());
            world.mistake(format!("Skin::new: {told} pulls for {vertices} vertices, by {bones} bones: it hangs on the first bone"));
            vec![([0; 4], [1.0, 0.0, 0.0, 0.0]); vertices]
        };
        let rest = mesh.vertices.clone();
        mesh.parts = crate::body::fit(&bones, &rest, &pulls).into();
        mesh.skeleton = bones.iter().map(|b| (b.parent, b.rest)).collect();
        mesh.pulled = pulls.iter().map(|&(b, weights)| Pulled { bones: b.map(|b| b as u16), weights, hair: 0.0 }).collect();
        let mesh = world.add_mesh(mesh);
        let skin = Skin { mesh, bones, clips: Vec::new(), nodes: Vec::new(), rest, pulls, by: Mat4::IDENTITY, wrists: [None; 2], arms: Default::default(), known: Default::default(), grips: Grips::default(), felt: Dots::default(), own: Default::default() };
        skin.loosen(world);
        skin.place_head(world);
        skin
    }

    /// The first skinned mesh of a model, added to the world as it stands at rest.
    pub fn load(world: &mut World, path: &Path) -> Result<Skin, Box<dyn Error>> {
        Skin::read(Some(world), path, u32::MAX)
    }

    /// The same with no side of its pictures longer than `most`: for one who is only ever one of a crowd, and
    /// whose pictures at their full size would be memory spent on what is not seen.
    pub fn load_at_most(world: &mut World, path: &Path, most: u32) -> Result<Skin, Box<dyn Error>> {
        Skin::read(Some(world), path, most)
    }

    /// The bones and clips alone of a further file of a model already loaded, as when each move is in
    /// a file of its own: no second copy of its mesh and pictures comes into the world. For `moves`;
    /// it has nothing to bend.
    pub fn load_clips(path: &Path) -> Result<Skin, Box<dyn Error>> {
        Skin::read(None, path, u32::MAX)
    }

    fn read(world: Option<&mut World>, path: &Path, most: u32) -> Result<Skin, Box<dyn Error>> {
        let (file, buffers) = open(path)?;
        let data = |b: gltf::Buffer| buffers.get(b.index()).map(Vec::as_slice);
        let skin = file.skins().next().ok_or("no skin")?;
        let joints: Vec<usize> = skin.joints().map(|j| j.index()).collect();
        let binds = skin.reader(data).read_inverse_bind_matrices().ok_or("no bind matrices")?;
        let binds: Vec<Mat4> = binds.map(|m| Mat4::from_cols_array_2d(&m)).collect();

        // walk the tree, so that every bone comes after its parent
        let scene = file.default_scene().or_else(|| file.scenes().next()).ok_or("no scene")?;
        let mut waiting: Vec<_> = scene.nodes().map(|n| (n, Mat4::IDENTITY, None, None)).collect();
        let mut bones = Vec::new();
        let mut nodes = Vec::new();
        let mut found = vec![None; file.nodes().len()]; // node of the file -> node of `nodes`
        let mut order = vec![0; joints.len()]; // joint of the file -> bone
        let mut carry = vec![Mat4::IDENTITY; joints.len()]; // joint of the file -> bind pose to rest
        let mut body = None;
        while let Some((node, above, mut parent, under)) = waiting.pop() {
            let place = above * Mat4::from_cols_array_2d(&node.transform().matrix());
            let mut bone = None;
            if let Some(j) = joints.iter().position(|&i| i == node.index()) {
                order[j] = bones.len();
                carry[j] = place * *binds.get(j).ok_or("too few bind matrices")?;
                let name = node.name().unwrap_or("").to_string();
                bones.push(Bone { name, parent, rest: place.w_axis.truncate() });
                parent = Some(bones.len() - 1);
                bone = Some((bones.len() - 1, place.inverse()));
            }
            if node.skin().is_some() {
                body = node.mesh();
            }
            let (at, turn, size) = node.transform().decomposed();
            let here = nodes.len();
            found[node.index()] = Some(here);
            nodes.push(Node { parent: under, at: at.into(), turn: Quat::from_array(turn), size: size.into(), bone });
            waiting.extend(node.children().map(|child| (child, place, parent, Some(here))));
        }

        let clips = file.animations().map(|clip| {
            let tracks: Vec<Track> = clip
                .channels()
                .filter_map(|channel| {
                    let node = found[channel.target().node().index()]?;
                    let reader = channel.reader(data);
                    let times: Vec<f32> = reader.read_inputs()?.collect();
                    let how = channel.sampler().interpolation();
                    // a cubic spline has a slope either side of each key
                    // ponytail: and its keys are joined straight; read the slopes if a model needs the curve
                    let (first, each) = if how == Interpolation::CubicSpline { (1, 3) } else { (0, 1) };
                    let keys = match reader.read_outputs()? {
                        ReadOutputs::Translations(v) => {
                            Keys::Place(v.skip(first).step_by(each).map(Vec3::from_array).collect())
                        }
                        ReadOutputs::Rotations(v) => {
                            Keys::Turn(v.into_f32().skip(first).step_by(each).map(Quat::from_array).collect())
                        }
                        ReadOutputs::Scales(v) => Keys::Size(v.skip(first).step_by(each).map(Vec3::from_array).collect()),
                        ReadOutputs::MorphTargetWeights(_) => return None,
                    };
                    let count = match &keys {
                        Keys::Place(k) | Keys::Size(k) => k.len(),
                        Keys::Turn(k) => k.len(),
                    };
                    let step = how == Interpolation::Step;
                    (count > 0 && count == times.len()).then_some(Track { node, times, keys, step })
                })
                .collect();
            let seconds = tracks.iter().filter_map(|t| t.times.last()).fold(0.0, |a: f32, &b| a.max(b));
            Clip { name: clip.name().unwrap_or("").to_string(), seconds, tracks }
        });
        let clips = clips.collect();
        let Some(world) = world else {
            let nothing = (usize::MAX, Vec::new(), Vec::new());
            return Ok(Skin { mesh: nothing.0, bones, clips, nodes, rest: nothing.1, pulls: nothing.2, by: Mat4::IDENTITY, wrists: [None; 2], arms: Default::default(), known: Default::default(), grips: Grips::default(), felt: Dots::default(), own: Default::default() });
        };

        // ponytail: one part with one picture; loop over the parts when a model has more
        let part = body.and_then(|m| m.primitives().next()).ok_or("no skinned mesh")?;
        let reader = part.reader(data);
        let positions = reader.read_positions().ok_or("no positions")?;
        let normals = reader.read_normals().ok_or("no normals")?;
        let mut uvs = reader.read_tex_coords(0).map(|t| t.into_f32()).into_iter().flatten();
        let held = reader.read_joints(0).ok_or("no joints")?.into_u16();
        let weights = reader.read_weights(0).ok_or("no weights")?.into_f32();
        let mut colors = tinted(&part.material(), reader.read_colors(0));
        let (mut rest, mut pulls, mut as_bound) = (Vec::new(), Vec::new(), Vec::new());
        for (((p, n), j), w) in positions.zip(normals).zip(held).zip(weights) {
            let total: f32 = w.iter().sum();
            let j = j.map(|j| (j as usize).min(joints.len() - 1));
            as_bound.push((j, w.map(|w| w / total)));
            pulls.push((j.map(|j| order[j]), w.map(|w| w / total)));
            let color = colors.next().unwrap_or([1.0; 3]);
            rest.push(Vertex { pos: p, normal: n, color, uv: uvs.next().unwrap_or([0.0; 2]) });
        }
        let rest = skinned(&rest, &as_bound, &carry);
        let indices = reader.read_indices().ok_or("no indices")?.into_u32().collect();
        let material = material_of(world, path, &buffers, &part.material(), true, most);
        let skin = Skin::new(world, bones, Mesh::new(rest, indices, material), pulls);
        Ok(Skin { clips, nodes, ..skin })
    }

    /// The moves that `pose` and `bend` take to show clip `clip` at `t` seconds, going round again
    /// past its end. With no such clip, those of the model at rest.
    pub fn moves(&self, clip: usize, t: f32) -> Vec<Mat4> {
        let mut moves = vec![Mat4::IDENTITY; self.bones.len()];
        let Some(clip) = self.clips.get(clip) else { return moves };
        let t = if clip.seconds > 0.0 { t.rem_euclid(clip.seconds) } else { 0.0 };
        let mut now: Vec<_> = self.nodes.iter().map(|n| (n.size, n.turn, n.at)).collect();
        for track in &clip.tracks {
            // the keys either side of `t`, and how far it is from the one to the other
            let next = track.times.partition_point(|&k| k <= t);
            let (a, mut b) = (next.saturating_sub(1), next.min(track.times.len() - 1));
            if track.step {
                b = a;
            }
            let share = if a == b { 0.0 } else { (t - track.times[a]) / (track.times[b] - track.times[a]) };
            let (size, turn, at) = &mut now[track.node];
            match &track.keys {
                Keys::Place(k) => *at = k[a].lerp(k[b], share),
                Keys::Turn(k) => *turn = k[a].slerp(k[b], share).normalize(),
                Keys::Size(k) => *size = k[a].lerp(k[b], share),
            }
        }
        let back = self.by.inverse();
        let mut places: Vec<Mat4> = Vec::with_capacity(self.nodes.len());
        for (node, (size, turn, at)) in self.nodes.iter().zip(now) {
            let above = node.parent.map_or(Mat4::IDENTITY, |p| places[p]);
            let place = above * Mat4::from_scale_rotation_translation(size, turn, at);
            places.push(place);
            if let Some((bone, unrest)) = node.bone {
                moves[bone] = self.by * place * unrest * back;
            }
        }
        // a bone added since the model was read has no keys of its own
        for i in self.nodes.iter().filter(|n| n.bone.is_some()).count()..self.bones.len() {
            moves[i] = self.bones[i].parent.map_or(Mat4::IDENTITY, |p| moves[p]);
        }
        moves
    }

    /// A new bone hung on `under`, its joint at `joint` on the model as it stands, that takes
    /// `share` of the pull on each vertex, 0 to 1 by where it is at rest: a jaw for a model that came
    /// without one. It goes with `under` until it is moved of its own. Call it as the model is loaded,
    /// after `transform` and before anything is cut from the mesh (`Mesh::garment`). Returns its place
    /// in `bones`.
    pub fn add_bone(&mut self, world: &mut World, name: &str, under: usize, joint: Vec3, share: impl Fn(Vec3) -> f32) -> usize {
        let new = self.bones.len();
        self.bones.push(Bone { name: name.into(), parent: Some(under), rest: joint });
        let mesh = &mut world.meshes[self.mesh];
        mesh.skeleton.push((Some(under), self.by.inverse().transform_point3(joint)));
        for ((v, pull), held) in self.rest.iter().zip(&mut self.pulls).zip(&mut mesh.pulled) {
            let share = share(Vec3::from_array(v.pos)).clamp(0.0, 1.0);
            if share > 0.0 {
                // the weakest of its four bones gives up its place
                let weakest = (1..4).fold(0, |a, b| if pull.1[b] < pull.1[a] { b } else { a });
                pull.1[weakest] = 0.0;
                let rest: f32 = pull.1.iter().sum();
                pull.1 = pull.1.map(|w| w * (1.0 - share) / rest);
                (pull.0[weakest], pull.1[weakest]) = (new, share);
                (held.bones, held.weights) = (pull.0.map(|b| b as u16), pull.1);
            }
        }
        // (what was cut and made finer before had room to grow)
        fit(&mut self.rest);
        fit(&mut self.pulls);
        (self.felt, self.own, self.arms, self.known) = Default::default();
        new
    }

    /// Turn, size or move the whole model at rest, bones and skin. The mesh shows it from the next `pose`.
    pub fn transform(&mut self, by: Mat4) {
        for bone in &mut self.bones {
            bone.rest = by.transform_point3(bone.rest);
        }
        self.rest = skinned(&self.rest, &self.pulls, &vec![by; self.bones.len()]);
        self.by = by * self.by;
        (self.grips, self.felt, self.own, self.arms, self.known) = Default::default();
    }

    /// Bend the mesh. `moves[i]` takes what hangs on bone `i` from where it is at rest to where it is now.
    pub fn pose(&self, world: &mut World, moves: &[Mat4]) {
        world.set_vertices(self.mesh, skinned(&self.rest, &self.pulls, moves));
    }

    /// The same for one thing drawn with this mesh, bent by the graphics card as it is drawn: many
    /// can share a mesh, each in its own pose, for the price of a few matrices each. Use this or
    /// `pose` for a mesh, not both. No joint of a person, their wrists too, is bent further than such a
    /// joint goes unless `World::limit_poses` says otherwise: `NAME.asked` tells a script by how much the
    /// pose asked. (Over 45 m from both the camera and the player nobody could see it, and it is let be.) That is done once a frame: not again to what a game has made of `jointed` or `gives`.
    pub fn bend(&self, world: &mut World, name: &str, moves: &[Mat4]) {
        let mut moves: Vec<Mat4> = moves.iter().map(|&m| m * self.by).collect();
        if world.flinches(name)
            && let Some(i) = world.things.iter().position(|t| t.name == name)
        {
            let at = crate::render::model_of(world, i);
            let back = at.inverse();
            let drawn: Vec<Mat4> = moves.iter().map(|&m| at * m).collect();
            if let Some(seen) = world.given_way(name, &drawn, false) {
                moves = seen.into_iter().map(|m| back * m).collect();
            }
        }
        if !world.held_already(name) {
            let at = world.thing_at(name).map(|i| crate::render::model_of(world, i));
            self.hold_joints(world, name, at, &mut moves, false);
        }
        world.set_bones(name, moves);
    }

    /// No joint past what it does, no head or trunk in a wall they are stood by, and no arm in the rest of
    /// them, of moves as the card has them of one who is drawn `at` a place.
    pub(crate) fn hold_joints(&self, world: &mut World, name: &str, at: Option<Mat4>, moves: &mut [Mat4], before: bool) {
        if at.is_some_and(|at| world.far_off(at.w_axis.truncate())) {
            return;
        }
        let asked = moves.to_vec();
        let arms = self.has_arms();
        let Some(mut past) = world.jointed(name, moves, !arms) else { return };
        if arms {
            let off = self.by.inverse();
            let mut asked: Vec<Mat4> = asked.iter().map(|&m| m * off).collect();
            let mut on: Vec<Mat4> = moves.iter().map(|&m| m * off).collect();
            // (a hand stays on the wall as far as its arm goes: only what leans on it is kept off)
            if let Some(at) = at {
                world.keep_trunk_out(name, self, at, &mut on);
            }
            // out of the rest of them first, and the hands are asked to be where that has them: no joint
            // goes too far to get there
            let posed = on.clone();
            world.keep_off_itself(name, self, &mut on);
            for ((asked, was), now) in asked.iter_mut().zip(&posed).zip(&on).filter(|((_, was), now)| was != now) {
                *asked = *now * was.inverse() * *asked;
            }
            let mut swung = world.elbows_swung(name);
            past = past.max(self.ease_arms(&asked, &mut on, &mut swung, world.has_in_hand(name)));
            world.elbows_have_swung(name, swung.unwrap_or_default());
            moves.iter_mut().zip(on).for_each(|(m, on)| *m = on * self.by);
        }
        world.held_to_limits(name, past, before);
    }

    /// The moves with no joint past what it does, for a game that smooths them over time before `bend`:
    /// smoothed first and limited after, a limit taking hold would still show as a snap.
    pub fn jointed(&self, world: &mut World, name: &str, moves: Vec<Mat4>) -> Vec<Mat4> {
        let off = self.by.inverse();
        let mut moves: Vec<Mat4> = moves.into_iter().map(|m| m * self.by).collect();
        let at = world.things.iter().position(|t| t.name == name).map(|i| crate::render::model_of(world, i));
        self.hold_joints(world, name, at, &mut moves, true);
        moves.into_iter().map(|m| m * off).collect()
    }

    /// The moves of a pose as they are to be seen on the thing of this name, stood `at` a place: one
    /// who has been struck (`World::flinch`) gives to it, and nobody's joints go past what they do. `bend`
    /// sees to it by itself; a game asks for whatever else goes by the pose, such as what is worn.
    pub fn gives(&self, world: &mut World, name: &str, at: Mat4, moves: Vec<Mat4>) -> Vec<Mat4> {
        let off = self.by.inverse();
        let mut moves: Vec<Mat4> = moves.into_iter().map(|m| m * self.by).collect();
        if world.flinches(name) {
            let drawn: Vec<Mat4> = moves.iter().map(|&m| at * m).collect();
            let on = at.inverse();
            if let Some(seen) = world.given_way(name, &drawn, true) {
                moves = seen.into_iter().map(|m| on * m).collect();
            }
        }
        self.hold_joints(world, name, Some(at), &mut moves, true);
        moves.into_iter().map(|m| m * off).collect()
    }

    /// How the engine has the thing of this name while it is off its feet or getting up: where it is
    /// placed, and the moves it is bent by, as `bend` takes them. A game goes by these for what is worn.
    pub fn limp(&self, world: &World, name: &str) -> Option<(Mat4, Vec<Mat4>)> {
        let back = self.by.inverse();
        let (at, moves) = world.limbs_of(name)?;
        let mut moves: Vec<Mat4> = moves.into_iter().map(|m| m * back).collect();
        if world.rising(name).is_some() {
            self.settle_wrists(&mut moves, true);
            self.keep_hands_out(world, name, at, &mut moves);
        }
        Some((at, moves))
    }

    /// The hands of one who is getting up out of what they get up from, by their skin as it is drawn: lifted by as much
    /// as they are in it, their arms with them. A palm is put flat on the ground, but a wrist does not bend that far
    /// under a steep forearm, and then it is the fingers that go in. `limp` gives them so already; a game that lays
    /// something over that asks for it again, last.
    pub fn keep_hands_out(&self, world: &World, name: &str, at: Mat4, moves: &mut [Mat4]) {
        let Some((share, middle)) = world.stirs_to_rise(name) else { return };
        let back = at.inverse();
        // (in a wall there is no telling: as high as it is just out of that, on their side of it)
        let beside = |p: Vec3, by: f32| p + (middle - p).with_y(0.0).clamp_length_max(by);
        let deep = |p: Vec3| [0.0, 0.05, 0.1, 0.2, 0.3].into_iter().find_map(|by| world.ground_at(beside(p, by))).map_or(0.0, |high| high - p.y);
        for side in 0..2 {
            let Some(HandBones { upper, fore, hand, .. }) = self.hand_bones(side) else { continue };
            // the skin of it, by the bone that has the most of each point
            let most = |(by, w): &Pull| by[(1..4).fold(0, |a, k| if w[k] > w[a] { k } else { a })];
            let skin: Vec<(usize, Vec3, &Pull)> = self.rest.iter().zip(&self.pulls).map(|(v, pull)| (most(pull), Vec3::from_array(v.pos), pull)).filter(|p| self.hangs(p.0, hand)).collect();
            // (they may have lain with it a little in: out of that no sooner than they stir, or the arm would leap)
            let mut left = None;
            // (again, for a shoulder that does not turn as far as that asks)
            for _ in 0..3 {
                // the lowest of each part of it: the ground need not be level under a hand
                let mut lows: Vec<Option<Vec3>> = vec![None; self.bones.len()];
                for &(bone, p, (by, w)) in &skin {
                    let p = at.transform_point3((0..4).map(|k| moves[by[k]].transform_point3(p) * w[k]).sum());
                    let low = &mut lows[bone];
                    *low = low.filter(|l| l.y < p.y).or(Some(p));
                }
                // (what is further in is by the edge of something, and not on it)
                let deep = lows.into_iter().flatten().map(deep).filter(|&deep| deep < 0.2).fold(0.0, f32::max);
                let deep = deep - *left.get_or_insert(deep * (1.0 - share));
                if deep < 0.001 {
                    break;
                }
                // an arm that lies along the ground all but straight is swung up as it is, or its elbow would leap,
                // and any other bends, its hand straight up; the hand stays turned as it is, or its fingers would go in
                // as its wrist comes out
                let [from, elbow, wrist] = [upper, fore, hand].map(|i| self.joint(moves, i));
                let along = at.transform_vector3(wrist - from);
                let (out, straight) = (along.with_y(0.0).length(), from.distance(wrist) / (from.distance(elbow) + elbow.distance(wrist)));
                let lies = ((out / along.length().max(0.01) - 0.3) / 0.4).clamp(0.0, 1.0) * ((straight - 0.9) / 0.08).clamp(0.0, 1.0);
                if lies > 0.0 {
                    let about = back.transform_vector3(along.cross(Vec3::Y)).normalize_or(Vec3::X);
                    let held = Quat::from_mat4(&moves[hand]);
                    self.swing(moves, upper, Quat::from_axis_angle(about, lies * deep / out));
                    let turned = Quat::from_mat4(&moves[hand]);
                    self.swing(moves, hand, held * turned.inverse());
                }
                let [from, elbow, wrist] = [upper, fore, hand].map(|i| self.joint(moves, i));
                let up = back.transform_vector3(Vec3::Y * deep * (1.0 - lies));
                // (an elbow that is all but straight does not tell which way it bends: up, and not into the ground; and
                // by no more than the hand goes, or the arm would leap as this sets in)
                self.bend_arm(side, moves, wrist + up, elbow - from.lerp(wrist, 0.5) + up);
            }
        }
    }
}

/// Every vertex carried by the weighted mix of its bones' moves.
fn skinned(rest: &[Vertex], pulls: &[Pull], moves: &[Mat4]) -> Vec<Vertex> {
    rest.iter()
        .zip(pulls)
        .map(|(v, (bones, weights))| {
            let mut mix = moves[bones[0]] * weights[0];
            for k in 1..4 {
                mix += moves[bones[k]] * weights[k];
            }
            Vertex {
                pos: mix.transform_point3(Vec3::from_array(v.pos)).to_array(),
                normal: mix.transform_vector3(Vec3::from_array(v.normal)).normalize_or_zero().to_array(),
                ..*v
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skin_follows_its_bones() {
        let vertex = |x| Vertex { pos: [x, 0.0, 0.0], normal: [0.0, 1.0, 0.0], color: [1.0; 3], uv: [0.0; 2] };
        let rest = [vertex(0.5), vertex(2.0), vertex(2.0)];
        let pulls = [([0; 4], [1.0, 0.0, 0.0, 0.0]), ([1, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]), ([0, 1, 0, 0], [0.5, 0.5, 0.0, 0.0])];
        let still = skinned(&rest, &pulls, &[Mat4::IDENTITY; 2]);
        for (a, b) in still.iter().zip(&rest) {
            assert_eq!((a.pos, a.normal), (b.pos, b.normal), "at rest the model keeps its own shape");
        }
        // the second bone turns a quarter about its joint at x = 1
        let joint = Vec3::X;
        let turn = Mat4::from_translation(joint) * Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2) * Mat4::from_translation(-joint);
        let bent = skinned(&rest, &pulls, &[Mat4::IDENTITY, turn]);
        for (got, want) in bent.iter().zip([[0.5, 0.0, 0.0], [1.0, 1.0, 0.0], [1.5, 0.5, 0.0]]) {
            assert!(Vec3::from_array(got.pos).distance(Vec3::from_array(want)) < 1e-6, "{:?} not {want:?}", got.pos);
        }
        assert!(Vec3::from_array(bent[1].normal).distance(-Vec3::X) < 1e-6, "normals turn with the skin");
    }

    #[test]
    fn a_bone_added_takes_its_share_of_the_skin() {
        let mut world = World::new();
        let vertex = |x| Vertex { pos: [x, 0.0, 0.0], normal: [0.0, 1.0, 0.0], color: [1.0; 3], uv: [0.0; 2] };
        let rest = vec![vertex(0.5), vertex(2.0)];
        let mut mesh = Mesh::new(rest.clone(), Vec::new(), None);
        mesh.pulled = vec![Pulled { bones: [0; 4], weights: [1.0, 0.0, 0.0, 0.0], hair: 0.0 }; 2].into();
        let bones = vec![Bone { name: "head".into(), parent: None, rest: Vec3::ZERO }];
        let pulls = vec![([0; 4], [1.0, 0.0, 0.0, 0.0]); 2];
        let mut skin = Skin::of(world.add_mesh(mesh), bones, rest, pulls);
        let jaw = skin.add_bone(&mut world, "jaw", 0, Vec3::X, |p| if p.x > 1.0 { 0.5 } else { 0.0 });
        assert_eq!((jaw, skin.bones[jaw].parent), (1, Some(0)));
        // the card is told as much as the arithmetic here
        assert_eq!(world.meshes.head(skin.mesh).pulled[1].weights.iter().sum::<f32>(), 1.0);
        let turn = Mat4::from_translation(Vec3::X) * Mat4::from_rotation_z(std::f32::consts::PI) * Mat4::from_translation(-Vec3::X);
        let bent = skinned(&skin.rest, &skin.pulls, &[Mat4::IDENTITY, turn]);
        assert_eq!(bent[0].pos, [0.5, 0.0, 0.0], "what it does not take stays");
        assert!((bent[1].pos[0] - 1.0).abs() < 1e-5, "half way to where the new bone alone would take it: {:?}", bent[1].pos);
    }

    /// Two bones, one above the other, under a node that is not a bone, and a clip of one second
    /// that turns the upper one a quarter while the lower one's keys are held, not slid between.
    #[test]
    fn a_clip_moves_the_skin() {
        const H: f32 = std::f32::consts::FRAC_1_SQRT_2;
        let bind = |y: f32| Mat4::from_translation(Vec3::new(0.0, -y, -1.0)).to_cols_array();
        let binds = [bind(0.0), bind(1.0)];
        let parts: [&[u8]; 9] = [
            bytemuck::cast_slice(&[[0.0f32, 0.0, 1.0], [0.0, 2.0, 1.0], [1.0, 1.0, 1.0]]),
            bytemuck::cast_slice(&[[0.0f32, 0.0, 1.0]; 3]),
            &[0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0],
            bytemuck::cast_slice(&[[1.0f32, 0.0, 0.0, 0.0]; 3]),
            bytemuck::cast_slice(&[0u16, 1, 2]),
            bytemuck::cast_slice(&binds),
            bytemuck::cast_slice(&[0.0f32, 1.0]),
            bytemuck::cast_slice(&[[0.0f32, 0.0, 0.0, 1.0], [0.0, 0.0, H, H]]),
            bytemuck::cast_slice(&[[0.0f32, 0.0, 0.0], [4.0, 0.0, 0.0]]),
        ];
        let (mut bin, mut views) = (Vec::new(), Vec::new());
        for part in parts {
            views.push(format!(r#"{{"buffer":0,"byteOffset":{},"byteLength":{}}}"#, bin.len(), part.len()));
            bin.extend_from_slice(part);
            bin.resize(bin.len().next_multiple_of(4), 0);
        }
        let name = format!("wayfire-clip-{}", std::process::id());
        let shapes = [(5126, 3, "VEC3"), (5126, 3, "VEC3"), (5121, 3, "VEC4"), (5126, 3, "VEC4"), (5123, 3, "SCALAR"),
            (5126, 2, "MAT4"), (5126, 2, "SCALAR"), (5126, 2, "VEC4"), (5126, 2, "VEC3")];
        let accessors: Vec<String> = shapes
            .iter()
            .enumerate()
            .map(|(i, (part, count, kind))| {
                let bounds = if i == 0 { r#","min":[0,0,1],"max":[1,2,1]"# } else { "" };
                format!(r#"{{"bufferView":{i},"componentType":{part},"count":{count},"type":"{kind}"{bounds}}}"#)
            })
            .collect();
        let json = format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0,1]}}],
"nodes":[{{"mesh":0,"skin":0}},{{"translation":[0,0,1],"children":[2]}},{{"name":"low","children":[3]}},
{{"name":"high","translation":[0,1,0]}}],
"skins":[{{"joints":[2,3],"inverseBindMatrices":5}}],
"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"NORMAL":1,"JOINTS_0":2,"WEIGHTS_0":3}},"indices":4}}]}}],
"animations":[{{"name":"nod","channels":[{{"sampler":0,"target":{{"node":3,"path":"rotation"}}}},
{{"sampler":1,"target":{{"node":2,"path":"translation"}}}}],
"samplers":[{{"input":6,"output":7}},{{"input":6,"output":8,"interpolation":"STEP"}}]}}],
"buffers":[{{"byteLength":{},"uri":"{name}.bin"}}],"bufferViews":[{}],"accessors":[{}]}}"#,
            bin.len(),
            views.join(","),
            accessors.join(",")
        );
        let folder = std::env::temp_dir();
        let (file, data) = (folder.join(format!("{name}.gltf")), folder.join(format!("{name}.bin")));
        std::fs::write(&file, json).expect("written");
        std::fs::write(&data, bin).expect("written");
        let mut world = World::new();
        let skin = Skin::load(&mut world, &file);
        std::fs::remove_file(&file).expect("removed");
        std::fs::remove_file(&data).expect("removed");
        let mut skin = skin.expect("a skin");
        assert_eq!((skin.clips.len(), skin.clips[0].name.as_str(), skin.clips[0].seconds), (1, "nod", 1.0));
        skin.transform(Mat4::from_scale(Vec3::splat(2.0)));

        // half way round, twice the size
        let want = [Vec3::new(0.0, 0.0, 2.0), Vec3::new(-H, 1.0 + H, 1.0) * 2.0, Vec3::new(H, 1.0 + H, 1.0) * 2.0];
        let near = |got: &[Vec3]| got.iter().zip(want).all(|(g, w)| g.distance(w) < 1e-5);
        for t in [0.5, 1.5, -0.5] {
            let moves = skin.moves(0, t);
            world.add_static("one", skin.mesh, Mat4::IDENTITY, None);
            skin.bend(&mut world, "one", &moves);
            // as the card does it: each of these vertices hangs on one bone
            let card = world.mesh(skin.mesh).vertices.iter().zip([0, 1, 1]);
            let card: Vec<Vec3> =
                card.map(|(v, bone)| world.things[0].bones[bone].transform_point3(Vec3::from_array(v.pos))).collect();
            assert!(near(&card), "drawn at {t}: {card:?} not {want:?}");
        }
        assert_eq!(skin.moves(1, 0.5), [Mat4::IDENTITY; 2], "no such clip is the rest");
        skin.pose(&mut world, &skin.moves(0, 0.5));
        let posed: Vec<Vec3> = world.mesh(skin.mesh).vertices.iter().map(|v| Vec3::from_array(v.pos)).collect();
        assert!(near(&posed), "posed: {posed:?} not {want:?}");
    }
}
