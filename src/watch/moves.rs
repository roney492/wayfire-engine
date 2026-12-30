//! How somebody moves, measured on the skin as it is drawn: what a script asks for with `motion NAME`. Each
//! joint's jolt, how far feet that are down slide, how each hand and the head go (how fast, how suddenly, and
//! whether a movement speeds up and slows down as a person's does), and, if a file is named, where every joint
//! is at every step, fingers too, for whoever wants to draw it.

use std::collections::VecDeque;
use std::f32::consts::PI;
use std::fmt::Write;

use rapier3d::glamx::{Mat4, Quat, Vec3};
use rapier3d::parry::query::PointQuery;
use rapier3d::parry::shape::Triangle;

use super::posed;
use crate::World;
use crate::body::{Kind, bent};
use crate::hands::axes;
use crate::render::model_of;
use crate::world::DT;

/// A foot slides for all it goes over the ground when it is down, and for none of it this high and more.
const DOWN: f32 = 0.025;
/// The steps that a speed is taken over: a tenth of a second, in which the steps of a recording even out.
const SPAN: usize = 6;
/// Under these a hand rests, in metres a second, and a head, in degrees a second.
const HAND_STILL: f32 = 0.15;
const HEAD_STILL: f32 = 10.0;
/// The most points of a hand's skin that its way to a thing is measured from, and how near one is for them to touch.
const SKIN: usize = 200;
const TOUCH: f32 = 0.02;

/// How something goes, from where it has been at each step.
#[derive(Default)]
struct Pace {
    /// Under this speed it rests, and a rise or a fall of less is none.
    still: f32,
    been: VecDeque<Vec3>,
    fastest: f32,
    /// The most that its velocity has changed, in a second.
    accel: f32,
    /// Of the movement under way: its fastest, its speeds added up and how many, the times it has sped up, whether
    /// it is speeding up now, and the speed that the next turn is told by.
    top: f32,
    sum: f32,
    steps: u32,
    ups: u32,
    rising: bool,
    mark: f32,
    /// Of all movements: the most times one sped up, and the least that the fastest of one was over its mean.
    bumps: u32,
    surge: Option<f32>,
}

impl Pace {
    fn new(still: f32) -> Pace {
        Pace { still, ..Default::default() }
    }

    /// Where it is after a step. Gives its velocity.
    fn step(&mut self, at: Vec3) -> Vec3 {
        self.been.push_back(at);
        if self.been.len() > 2 * SPAN + 1 {
            self.been.pop_front();
        }
        let Some(back) = self.been.len().checked_sub(SPAN + 1) else { return Vec3::ZERO };
        let over = SPAN as f32 * DT;
        let velocity = (at - self.been[back]) / over;
        if back == SPAN {
            self.accel = self.accel.max((velocity - (self.been[SPAN] - self.been[0]) / over).length() / over);
        }
        self.weigh(velocity.length());
        velocity
    }

    fn weigh(&mut self, speed: f32) {
        self.fastest = self.fastest.max(speed);
        if speed < self.still {
            return self.rest();
        }
        if self.steps == 0 {
            (self.ups, self.rising, self.mark) = (1, true, speed);
        } else if self.rising {
            self.mark = self.mark.max(speed);
            if speed < self.mark - self.still {
                (self.rising, self.mark) = (false, speed);
            }
        } else {
            self.mark = self.mark.min(speed);
            if speed > self.mark + self.still {
                (self.ups, self.rising, self.mark) = (self.ups + 1, true, speed);
            }
        }
        (self.top, self.sum, self.steps) = (self.top.max(speed), self.sum + speed, self.steps + 1);
        self.bumps = self.bumps.max(self.ups);
    }

    /// The movement under way is over. Of a twitch, which went less than `still` metres or degrees, nothing is made.
    fn rest(&mut self) {
        if self.sum * DT > self.still {
            let surge = self.top * self.steps as f32 / self.sum;
            self.surge = Some(self.surge.map_or(surge, |least| least.min(surge)));
        }
        (self.top, self.sum, self.steps) = (0.0, 0.0, 0);
    }

    /// It was put somewhere else: what it did is kept, and nothing is made of the leap.
    fn cut(&mut self) {
        self.rest();
        self.been.clear();
    }

    fn told(&self, of: &str) -> [(String, f32); 4] {
        let told = [("speed", self.fastest), ("accel", self.accel), ("bumps", self.bumps as f32), ("surge", self.surge.unwrap_or(0.0))];
        told.map(|(what, much)| (format!("{of}.{what}"), much))
    }
}

/// The joints of each finger below a hand, from its root out: the thumb first, which is the one that begins
/// nearest the wrist, and then the others, the nearer to the thumb the sooner.
fn fingers(skeleton: &[(Option<usize>, Vec3)], hand: usize) -> Vec<Vec<usize>> {
    let below = |b: usize| (0..skeleton.len()).filter(move |&c| skeleton[c].0 == Some(b));
    let mut fingers: Vec<Vec<usize>> = below(hand).map(|root| std::iter::successors(Some(root), |&b| below(b).next()).collect()).collect();
    // (a bone alone is no finger: a place to hold things by, say)
    fingers.retain(|f| f.len() > 1);
    let from = |f: &[usize], p: Vec3| skeleton[f[0]].1.distance_squared(p);
    fingers.sort_by(|a, b| from(a, skeleton[hand].1).total_cmp(&from(b, skeleton[hand].1)));
    if let Some(thumb) = fingers.first().map(|f| skeleton[f[0]].1) {
        fingers.sort_by(|a, b| from(a, thumb).total_cmp(&from(b, thumb)));
    }
    fingers
}

/// How far the nearest of `points` is from a thing as it is drawn now, if that is nearer than `within`, else `within`.
fn off(world: &World, thing: usize, points: &[Vec3], within: f32) -> f32 {
    let (target, model) = (&world.things[thing], model_of(world, thing));
    let mesh = &world.meshes[target.mesh];
    let at: Vec<Vec3> = if mesh.pulled.len() == mesh.vertices.len() && !target.bones.is_empty() {
        bent(mesh, 0..mesh.vertices.len() as u32, model, &target.bones)
    } else {
        mesh.vertices.iter().map(|v| model.transform_point3(Vec3::from_array(v.pos))).collect()
    };
    let mut best = within;
    for face in mesh.indices.chunks_exact(3) {
        let [a, b, c] = [face[0], face[1], face[2]].map(|v| at[v as usize]);
        let (low, high) = (a.min(b).min(c), a.max(b).max(c));
        for &p in points {
            if p.distance(p.clamp(low, high)) < best {
                best = best.min(p.distance(Triangle::new(a, b, c).project_local_point(p, false).point));
            }
        }
    }
    best
}

pub(crate) struct Moves {
    name: String,
    file: Option<String>,
    rows: String,
    /// Where the joints were at the last step and the one before, and the feet's lowest ends.
    was: [Vec<Vec3>; 2],
    feet: Vec<[Vec3; 2]>,
    /// The most that any joint's way in a step has differed from its last, and all that feet have slid.
    jolt: f32,
    /// The same of what is jolted all along: a mean over a second, and the most of it.
    rough: [f32; 2],
    slid: f32,
    /// The least and the most that the hips were to either side of the body's place, and before and behind it.
    sways: Option<(Vec3, Vec3)>,
    /// The left hand, the right and the head, and which of them have been seen: of what is not there, nothing is told.
    paces: [Pace; 3],
    has: [bool; 3],
    /// The furthest the head has been turned to a side from the chest, in degrees.
    turn: f32,
    /// What the hands' way to is measured, and a spot of it if not the whole of it; how far each hand is from that
    /// now and the nearest it has come; and the steps it was measured at and those of them it touched.
    to: Option<(String, Option<Vec3>)>,
    off: [f32; 2],
    nearest: [f32; 2],
    asked: [u32; 2],
    touched: [u32; 2],
}

impl Moves {
    pub(crate) fn of(name: &str, file: Option<&str>, to: Option<(String, Option<Vec3>)>) -> Moves {
        Moves {
            name: name.into(),
            file: file.map(Into::into),
            rows: String::new(),
            was: Default::default(),
            feet: Vec::new(),
            jolt: 0.0,
            rough: [0.0; 2],
            slid: 0.0,
            sways: None,
            paces: [Pace::new(HAND_STILL), Pace::new(HAND_STILL), Pace::new(HEAD_STILL)],
            has: [false; 3],
            turn: 0.0,
            to,
            off: [f32::INFINITY; 2],
            nearest: [f32::INFINITY; 2],
            asked: [0; 2],
            touched: [0; 2],
        }
    }

    pub(crate) fn is(&self, name: &str) -> bool {
        self.name == name
    }

    /// After a step: `NAME.jolt` in metres, the most that a joint went otherwise in a step than in the one
    /// before; `NAME.rough`, the most of a mean of that over all joints and a second; `NAME.slid`, the
    /// metres that feet went over the ground they were on; and `NAME.sways`, how far the hips have been from one
    /// side to the other of where the body is, which is nothing in a statue.
    ///
    /// Of `NAME.lefthand`, `NAME.righthand` and `NAME.head`: `.speed`, the fastest it has gone (a hand in metres a
    /// second about the hips, so that walking is not counted; a head in degrees a second about the chest); `.accel`,
    /// the most its velocity changed in a second; `.bumps`, the most times that one movement, from rest to rest, sped
    /// up (a person's reach does once); and `.surge`, the least that the fastest of a movement was over its mean (1 is
    /// one speed all the way, as a machine goes; a person's reach is about 1.5; 0 until a movement has ended). Of a
    /// hand, with `to`: `.off`, the metres its skin is from the thing or the spot now; `.nearest`, the least that has
    /// been; and `.held`, the share of the steps that it was within 2 cm. Of the head `.turn`, the degrees it has been
    /// furthest to a side.
    pub(crate) fn step(&mut self, world: &World) -> Vec<(String, f32)> {
        if let Some(body) = posed(world).into_iter().find(|b| b.name == self.name) {
            let thing = &world.things[body.thing];
            let model = model_of(world, body.thing);
            let skeleton = &world.meshes.head(thing.mesh).skeleton;
            // (every part begins at a joint of its own)
            let now: Vec<Vec3> = body.parts.iter().map(|p| (model * thing.bones[p.bone]).transform_point3(skeleton[p.bone].1)).collect();
            let [was, before] = &self.was;
            if was.len() == now.len() && before.len() == now.len() {
                let jolts = || (0..now.len()).map(|i| (now[i] - 2.0 * was[i] + before[i]).length());
                let most = jolts().fold(0.0, f32::max);
                // put somewhere else by the script or the game, it has not moved
                if most < 0.5 {
                    self.jolt = self.jolt.max(most);
                    let mean = jolts().sum::<f32>() / now.len() as f32;
                    self.rough[0] += (mean - self.rough[0]) / 60.0;
                    self.rough[1] = self.rough[1].max(self.rough[0]);
                } else {
                    self.paces.iter_mut().for_each(Pace::cut);
                }
            }
            let origin = model.w_axis.truncate();
            if let Some(hips) = now.first().map(|h| (*h - origin).with_y(0.0)) {
                let (low, high) = self.sways.get_or_insert((hips, hips));
                (*low, *high) = (low.min(hips), high.max(hips));
            }
            let feet: Vec<[Vec3; 2]> = (0..body.parts.len())
                .filter(|&i| body.parts[i].name.to_ascii_lowercase().ends_with("foot"))
                .filter_map(|i| body.at[i].map(|(a, b, _)| [a, b]))
                .collect();
            let made: Vec<[f32; 2]> = body.parts.iter()
                .filter(|p| p.name.to_ascii_lowercase().ends_with("foot"))
                .map(|p| [p.a, p.b].map(|p| model.transform_point3(p).y - origin.y))
                .collect();
            for ((now, was), made) in feet.iter().zip(&self.feet).zip(&made) {
                // the end of it that is nearer the ground, heel or ball
                let high = |k: usize| now[k].y - world.floor_below(now[k] + Vec3::Y * 0.25).unwrap_or(origin.y) - made[k];
                let k = usize::from(high(1) < high(0));
                let went = (now[k] - was[k]).with_y(0.0).length();
                let down = (2.0 - 2f32.powf(high(k).max(0.0) / DOWN)).max(0.0);
                if went < 0.5 {
                    self.slid += went * down;
                }
            }
            // what stands in the file after the joints of the parts, and under what name
            let mut more: Vec<(String, String)> = Vec::new();
            let vector = |v: Vec3| format!("{:.4} {:.4} {:.4}", v.x, v.y, v.z);
            let bone = |b: usize| model * thing.bones.get(b).copied().unwrap_or(Mat4::IDENTITY);
            let joint = |b: usize| bone(b).transform_point3(skeleton[b].1);
            if let Some(hips) = body.parts.first() {
                // as the hips are turned and from where they are: what walking carries along is not a hand's own going
                let (_, turned, _) = bone(hips.bone).to_scale_rotation_translation();
                let from = joint(hips.bone);
                for (k, side) in ["left", "right"].into_iter().enumerate() {
                    let Some(hand) = body.parts.iter().find(|p| p.kind == Kind::Hand && p.name.to_ascii_lowercase().contains(side)) else { continue };
                    self.has[k] = true;
                    let wrist = joint(hand.bone);
                    let velocity = turned * self.paces[k].step(turned.inverse() * (wrist - from));
                    let fingers = fingers(skeleton, hand.bone);
                    if let Some((to, spot)) = &self.to
                        && let Some(there) = world.thing_at(to)
                    {
                        // (by its skin, so much of it that no part goes by unasked)
                        let skin = hand.vertices.iter().copied().step_by(hand.vertices.len().div_ceil(SKIN).max(1));
                        let points = bent(&world.meshes[thing.mesh], skin, model, &thing.bones);
                        let now = match (spot, world.thing_pose(to)) {
                            // (a spot goes where the thing goes and turns as it turns)
                            (Some(spot), Some(pose)) => {
                                let at = pose.translation + pose.rotation * *spot;
                                points.iter().map(|p| p.distance(at)).fold(f32::INFINITY, f32::min)
                            }
                            _ => off(world, there, &points, f32::INFINITY),
                        };
                        (self.off[k], self.nearest[k]) = (now, self.nearest[k].min(now));
                        self.asked[k] += 1;
                        self.touched[k] += u32::from(now < TOUCH);
                    }
                    if self.file.is_none() {
                        continue;
                    }
                    more.push((format!("{}.v", hand.name), vector(velocity)));
                    if fingers.len() == 5
                        && let Some((.., palm)) = axes(skeleton[hand.bone].1, [1, 2, 3, 4].map(|f| skeleton[fingers[f][0]].1), k)
                    {
                        more.push((format!("{}.palm", hand.name), vector(bone(hand.bone).transform_vector3(palm).normalize_or_zero())));
                    }
                    for (f, finger) in fingers.iter().enumerate() {
                        let called = if fingers.len() == 5 { ["thumb", "index", "middle", "ring", "little"][f].into() } else { format!("finger{f}") };
                        for (j, &b) in finger.iter().enumerate() {
                            more.push((format!("{}.{called}{}", hand.name, j + 1), vector(joint(b))));
                        }
                    }
                }
            }
            if let Some(head) = body.parts.iter().find(|p| p.kind == Kind::Head) {
                // the chest: the first part that the head hangs from that is no neck
                let mut above = std::iter::successors(head.joined, |&i| body.parts[i].joined).map(|i| &body.parts[i]);
                if let Some(chest) = above.find(|p| !p.name.to_ascii_lowercase().contains("neck")) {
                    self.has[2] = true;
                    let turned = |b: usize| thing.bones.get(b).map_or(Quat::IDENTITY, |m| m.to_scale_rotation_translation().1);
                    let mut by = (turned(chest.bone).inverse() * turned(head.bone)).normalize();
                    if by.w < 0.0 {
                        by = Quat::from_xyzw(-by.x, -by.y, -by.z, -by.w);
                    }
                    // (up as the model stands, from its chest to its head)
                    let up = (skeleton[head.bone].1 - skeleton[chest.bone].1).normalize_or(Vec3::Y);
                    let turn = (2.0 * Vec3::new(by.x, by.y, by.z).dot(up).atan2(by.w)).to_degrees();
                    self.turn = self.turn.max(turn.abs());
                    self.paces[2].step(by.to_scaled_axis() * (180.0 / PI));
                    more.push(("Head.turn".into(), format!("{turn:.2}")));
                }
            }
            if self.file.is_some() {
                if self.rows.is_empty() {
                    let names: Vec<&str> = body.parts.iter().map(|p| p.name.as_str()).chain(more.iter().map(|m| m.0.as_str())).collect();
                    let _ = writeln!(self.rows, "frame,x,y,z,{}", names.join(","));
                }
                let _ = write!(self.rows, "{},{:.4},{:.4},{:.4}", world.frame, origin.x, origin.y, origin.z);
                for p in &now {
                    let _ = write!(self.rows, ",{}", vector(*p));
                }
                for (_, cell) in &more {
                    let _ = write!(self.rows, ",{cell}");
                }
                self.rows.push('\n');
            }
            self.feet = feet;
            self.was = [now, std::mem::take(&mut self.was[0])];
        }
        let sways = self.sways.map_or(0.0, |(low, high)| low.distance(high));
        let mut told: Vec<(String, f32)> = [("jolt", self.jolt), ("rough", self.rough[1]), ("slid", self.slid), ("sways", sways)].map(|(what, much)| (format!("{}.{what}", self.name), much)).into();
        for (k, of) in ["lefthand", "righthand", "head"].into_iter().enumerate().filter(|p| self.has[p.0]) {
            let of = format!("{}.{of}", self.name);
            told.extend(self.paces[k].told(&of));
            if k == 2 {
                told.push((format!("{of}.turn"), self.turn));
            } else if self.asked[k] > 0 {
                let held = self.touched[k] as f32 / self.asked[k] as f32;
                told.extend([("off", self.off[k]), ("nearest", self.nearest[k]), ("held", held)].map(|(what, much)| (format!("{of}.{what}"), much)));
            }
        }
        told
    }
}

impl Drop for Moves {
    fn drop(&mut self) {
        if let Some(file) = &self.file
            && let Err(e) = std::fs::write(file, &self.rows)
        {
            eprintln!("motion {}: {file}: {e}", self.name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The speeds of a hand that goes `far` metres in `steps`, `share` telling how much of the way it has gone.
    fn gone(pace: &mut Pace, far: f32, steps: u32, share: fn(f32) -> f32) {
        for n in 0..=steps + 2 * SPAN as u32 {
            pace.step(Vec3::X * far * share((n as f32 / steps as f32).min(1.0)));
        }
    }

    /// As a person reaches: the way of least jerk.
    fn eased(t: f32) -> f32 {
        t * t * t * (10.0 - 15.0 * t + 6.0 * t * t)
    }

    #[test]
    fn a_reach_of_a_persons_and_one_at_one_speed_and_one_in_two_goes_are_told_apart() {
        let weighed = |share: fn(f32) -> f32| {
            let mut pace = Pace::new(HAND_STILL);
            gone(&mut pace, 0.5, 48, share);
            (pace.bumps, pace.surge.expect("a movement"), pace.fastest, pace.accel)
        };
        let (bumps, surge, fastest, accel) = weighed(eased);
        assert_eq!(bumps, 1);
        assert!(surge > 1.35 && surge < 1.7, "{surge}");
        // half a metre in 0.8 s: at most 15/8 of 0.625 m/s, and 5.77 * 0.5 / 0.64 m/s2
        assert!((fastest - 1.16).abs() < 0.05 && (accel - 4.4).abs() < 0.5, "{fastest} {accel}");
        let (bumps, surge, fastest, accel) = weighed(|t| t);
        assert!(bumps == 1 && surge < 1.2, "{bumps} {surge}");
        assert!((fastest - 0.625).abs() < 0.01 && accel > 5.0, "{fastest} {accel}");
        // fast, slow, fast, without coming to rest between
        let (bumps, ..) = weighed(|t| t - 0.06 * (t * 4.0 * PI).sin());
        assert_eq!(bumps, 2);
    }

    #[test]
    fn the_thumb_is_the_finger_that_begins_by_the_wrist_and_the_others_go_from_it() {
        // a hand along +x at bone 0, its five fingers given little first
        let mut skeleton = vec![(None, Vec3::ZERO)];
        for (x, z) in [(0.09, -0.03), (0.095, -0.01), (0.1, 0.01), (0.095, 0.03), (0.03, 0.035)] {
            skeleton.push((Some(0), Vec3::new(x, 0.0, z)));
            skeleton.push((Some(skeleton.len() - 1), Vec3::new(x + 0.03, 0.0, z)));
        }
        // and a place to hold by, which is no finger
        skeleton.push((Some(0), Vec3::new(0.05, -0.02, 0.0)));
        let roots: Vec<usize> = fingers(&skeleton, 0).iter().map(|f| f[0]).collect();
        assert_eq!(roots, [9, 7, 5, 3, 1]);
    }
}
