//! What hangs loose on a character and swings as they go: hair (`hair` finds it), the hem of a jacket,
//! a jersey, a skirt or a dress, and the ends of sleeves. All of it is found as a model is loaded, from
//! its bones, its shape and its picture, and carried by a few damped springs a head: no strands, no
//! cloth. The card is told of each as one matrix, by which a vertex goes as far as the springs near it.

use rapier3d::glamx::{Mat4, Vec3, Vec4};

use crate::render::model_of;
use crate::skin::Pull;
use crate::{DT, Skin, World};

/// Farther than this in one step, and it was put somewhere rather than moved there.
const LEAP: f32 = 0.5;
/// How much of a change in pace shows in a step: a walker sets off and stops at once, and what hangs
/// on them, given all of that at once, would snap. The bob of their steps comes in a gentler way.
const FOLLOW: f32 = 0.12;
const FOLLOW_UP: f32 = 0.4;
/// As much of a gain in speed as throws it back, in metres a second each second: more than a step of a walk
/// or a run gives, and less than somebody who is off at once.
const THROW: f32 = 6.0;
/// Metres from the camera past which nothing swings: it could not be seen to.
pub(crate) const FAR: f32 = 45.0;
/// Steps between two looks for a roof over somebody, which keeps the wind off.
const ROOF: u64 = 20;
/// How tall a person is that the springs are made for: on others they swing by so much more or less.
pub(crate) const TALL: f32 = 1.75;
/// How many pieces of clothing swing on one mesh: the hem, the left sleeve and the right.
pub(crate) const CLOTHS: usize = 3;

/// Springs to a bone, and how far each part of what hangs there goes with them.
#[derive(Clone, Copy)]
pub(crate) struct Swing {
    pub bone: usize,
    /// Where the three springs hold it, in the mesh's own space, and what gives a place's share of each:
    /// the place times the first three and one times the last.
    pub spots: [Vec3; 3],
    pub over: [Vec4; 3],
    /// The bone's forward, up and right, in the mesh's own space.
    pub axes: [Vec3; 3],
    /// How tall the whole model is there.
    pub tall: f32,
    /// How far each spring lets go, of `reach`.
    pub share: [f32; 3],
    /// Metres it may swing back from where it lies, and of that so much back and ahead, down and up, and
    /// to either side.
    pub reach: f32,
    pub within: [[f32; 2]; 3],
    pub stiff: f32,
    pub damp: f32,
    /// How hard the air takes it.
    pub drag: f32,
    /// The share of its bone's gaining and losing speed that it does not go along with.
    pub lag: f32,
    /// Whether it comes against a neck and shoulders.
    pub stops: bool,
}

/// How one spring has swung.
#[derive(Clone, Copy, Default)]
struct Spring {
    /// Where the bone had it a step ago, and how fast that has been going.
    held: Option<Vec3>,
    going: Vec3,
    /// How far it has swung from where the bone holds it, and how fast that changes.
    from: Vec3,
    speed: Vec3,
}

/// How something of one thing has swung.
#[derive(Clone, Copy, Default)]
struct Swung {
    springs: [Spring; 3],
    /// Metres the farthest of it is drawn from where it lies: ahead, up and to the right.
    off: Vec3,
    /// What takes a place in the mesh to how far it is drawn, in the thing's own space.
    shift: Mat4,
}

/// How all that hangs on one thing has swung.
#[derive(Clone, Copy, Default)]
pub(crate) struct Sway {
    hair: Swung,
    tail: crate::tail::Hung,
    cloth: [Swung; CLOTHS],
    /// Whether anything of it is off its place, and a step ago was out of the wind.
    pub on: bool,
    roofed: bool,
}

impl Sway {
    pub fn hair(&self) -> Vec3 {
        self.hair.off
    }

    /// How far the end of a tail is off its place.
    pub fn tail(&self) -> f32 {
        self.tail.off
    }

    /// How far the farthest of the clothes is off its place.
    pub fn cloth(&self) -> f32 {
        self.cloth.iter().map(|c| c.off.length()).fold(0.0, f32::max)
    }

    /// As the card takes them: a tail of hair, the clothes, then the rest of the hair.
    pub fn told(&self) -> [[[f32; 4]; 4]; CLOTHS + 2] {
        let [hem, left, right] = self.cloth.map(|c| c.shift);
        [self.tail.shift, hem, left, right, self.hair.shift].map(|m| m.to_cols_array_2d())
    }

    pub fn numbers(&self) -> impl Iterator<Item = [f32; 16]> {
        [self.hair.shift, self.tail.shift].into_iter().chain(self.cloth.map(|c| c.shift)).map(|m| m.to_cols_array())
    }
}

/// What gives a place's share of each of three spots: all of one at the spot itself, and between them so
/// much of each as it is near.
pub(crate) fn over(spots: [Vec3; 3]) -> [Vec4; 3] {
    let across = (spots[1] - spots[0]).cross(spots[2] - spots[0]);
    let area = across.length();
    if area <= f32::MIN_POSITIVE {
        return [Vec4::W, Vec4::ZERO, Vec4::ZERO];
    }
    [0, 1, 2].map(|i| {
        let [next, last] = [spots[(i + 1) % 3], spots[(i + 2) % 3]];
        let way = across.cross(last - next) / (area * area);
        way.extend(-way.dot(next))
    })
}

/// Three spots round points of a model that faces +Z, at the height `up`: behind, and before to the left
/// and the right.
pub(crate) fn round(points: &[Vec3], up: f32) -> [Vec3; 3] {
    let (low, high) = points.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), &p| (l.min(p), h.max(p)));
    let (middle, half) = ((low + high) * 0.5, ((high - low) * 0.5).max(Vec3::splat(0.01)));
    [
        Vec3::new(middle.x, up, middle.z - half.z),
        Vec3::new(middle.x + 1.3 * half.x, up, middle.z + half.z),
        Vec3::new(middle.x - 1.3 * half.x, up, middle.z + half.z),
    ]
}

impl Swing {
    /// One step: the bone now has the whole at `held`, which makes things `size` as large as in the mesh,
    /// and the air goes `air`, all in the world. `wet`, 0 to 1, is how much water weighs it down.
    fn swing(&self, swung: &mut Swung, held: Mat4, size: f32, air: Vec3, wet: f32, much: f32) -> [Vec3; 3] {
        let axes = self.axes.map(|a| held.transform_vector3(a).normalize_or_zero());
        let like = size * self.tall / TALL;
        let mut most = Vec3::ZERO;
        let mut drawn = [Vec3::ZERO; 3];
        for i in 0..3 {
            let reach = self.reach * self.share[i] * like;
            // what is held closer is quicker
            let stiff = self.stiff / self.share[i];
            let at = held.transform_point3(self.spots[i]);
            let off = self.pull(&mut swung.springs[i], at, axes, air, wet, reach, stiff) * much;
            drawn[i] = axes[0] * off.x + axes[1] * off.y + axes[2] * off.z;
            if off.length_squared() > most.length_squared() {
                most = off;
            }
        }
        swung.off = most;
        drawn
    }

    #[allow(clippy::too_many_arguments)]
    fn pull(&self, spring: &mut Spring, at: Vec3, axes: [Vec3; 3], air: Vec3, wet: f32, reach: f32, stiff: f32) -> Vec3 {
        let was = match spring.held {
            Some(was) if was.distance(at) < LEAP => was,
            _ => {
                *spring = Spring::default();
                at
            }
        };
        spring.held = Some(at);
        let now = (at - was) / DT;
        let follow = Vec3::new(FOLLOW, FOLLOW_UP, FOLLOW);
        let gained = (now - spring.going) * follow;
        spring.going += gained;
        // the spring home, what is left behind as the bone gains speed, and the air going past, which
        // wet hair hardly minds: it hangs
        let drag = self.drag * (1.0 - 0.8 * wet);
        let hung = axes[1] * (-0.5 * wet * reach * stiff);
        spring.speed += (hung - spring.from * stiff - (gained / DT).clamp_length_max(THROW) * self.lag + (air - spring.going - spring.speed) * drag) * DT;
        // taken from what the speed comes to, which holds however stiff the spring
        spring.speed /= 1.0 + self.damp * (1.0 + wet) * DT;
        let [ahead, up, right] = axes;
        if self.stops {
            for into in [ahead, -up] {
                let closing = spring.speed.dot(into);
                if closing > 0.0 && spring.from.dot(into) > 0.0 {
                    spring.speed -= into * closing * 0.2;
                }
            }
        }
        // a blow or a hard stop stores nothing up
        spring.from = (spring.from + spring.speed * DT).clamp_length_max(2.0 * reach);
        // at rest, quite still
        let slight = |v: Vec3, under: f32| v.length_squared() < under * under;
        if air == Vec3::ZERO && wet == 0.0 && slight(spring.from, 1e-4) && slight(spring.speed, 1e-3) && slight(spring.going, 1e-3) {
            (spring.from, spring.speed, spring.going) = (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
        }
        // soft, so that it comes against a limit without a knock
        let within = |x: f32, [low, high]: [f32; 2]| {
            let most = reach * if x < 0.0 { low } else { high };
            if most > 0.0 { most * (x / most).tanh() } else { 0.0 }
        };
        let [a, u, r] = [ahead, up, right].map(|way| spring.from.dot(way));
        Vec3::new(within(a, self.within[0]), within(u, self.within[1]), within(r, self.within[2]))
    }
}

/// The wind as what hangs loose has it, `t` seconds in: in gusts, with a flutter across them.
fn gust(wind: Vec3, t: f32) -> Vec3 {
    let along = wind * (1.0 + 0.8 * (2.1 * t).sin() * (0.7 * t + 1.0).sin());
    let across = wind.cross(Vec3::Y) * 0.4 * (7.3 * t).sin();
    // a loose lock takes more of the air than of its own going through it
    2.0 * (along + across)
}

impl World {
    /// Swing what hangs loose on everybody near enough to be seen.
    pub(crate) fn swing_loose(&mut self) {
        let began = std::time::Instant::now();
        let wind = Vec3::new(self.weather.wind.x, 0.0, self.weather.wind.y);
        let time = self.frame as f32 * DT;
        let eye = self.camera().0;
        for i in 0..self.things.len() {
            let (hair, cloth) = {
                let mesh = &self.meshes[self.things[i].mesh];
                (mesh.hair, mesh.cloth)
            };
            if hair.is_none() && cloth.iter().all(Option::is_none) || self.things[i].bones.is_empty() {
                continue;
            }
            let model = model_of(self, i);
            let first = hair.or(cloth.into_iter().flatten().next()).map_or(0, |s| s.bone);
            let Some(&bone) = self.things[i].bones.get(first) else { continue };
            let at = (model * bone).transform_point3(hair.or(cloth.into_iter().flatten().next()).map_or(Vec3::ZERO, |s| s.spots[0]));
            if self.loose <= 0.0 || self.things[i].hidden || at.distance_squared(eye) > FAR * FAR {
                self.things[i].sway = Sway::default();
                continue;
            }
            let mut sway = self.things[i].sway;
            // no wind under a roof
            if !sway.on || (self.frame + i as u64).is_multiple_of(ROOF) {
                sway.roofed = self.solid_near(at, Vec3::Y, 8.0, None);
            }
            // (by where they are and not by their number: what is worn over the skin goes with it)
            let air = if wind == Vec3::ZERO || sway.roofed { Vec3::ZERO } else { gust(wind, time + (at.x + at.z) * 0.6) };
            let worn = self.things[i].worn;
            let back = model.inverse();
            let much = self.loose;
            let swings = std::iter::once((hair, worn.soak)).chain(cloth.into_iter().map(|c| (c, worn.soak.max(worn.top))));
            let into = std::iter::once(&mut sway.hair).chain(&mut sway.cloth);
            for ((swing, wet), swung) in swings.zip(into) {
                let Some(swing) = swing else { continue };
                let held = self.things[i].bones.get(swing.bone).map_or(Mat4::ZERO, |&b| model * b);
                let size = held.determinant().abs().cbrt();
                // hidden, by a size of nothing
                if size < 1e-3 {
                    *swung = Swung::default();
                    continue;
                }
                let drawn = swing.swing(swung, held, size, air, wet.clamp(0.0, 1.0), much).map(|d| back.transform_vector3(d));
                let of = |k: usize| (0..3).map(|i| drawn[i] * swing.over[i][k]).sum::<Vec3>().extend(0.0);
                swung.shift = Mat4::from_cols(of(0), of(1), of(2), of(3));
            }
            if let Some(tail) = &self.meshes[self.things[i].mesh].tail {
                tail.swing(&mut sway.tail, model, &self.things[i].bones, air, worn.soak.clamp(0.0, 1.0), much);
            }
            sway.on = true;
            self.things[i].sway = sway;
        }
        // over a second or so, so that one step that was held up says nothing
        self.loose_took += (began.elapsed().as_secs_f32() * 1e3 - self.loose_took) / 60.0;
    }
}

/// The bone that pulls most.
pub(crate) fn strongest((by, weights): &Pull) -> usize {
    by[(1..4).fold(0, |best, k| if weights[k] > weights[best] { k } else { best })]
}

/// How a model that walks upright stands, whichever way it was drawn and however large.
pub(crate) struct Stands {
    pub head: usize,
    /// Its forward, up and right, and what makes it `TALL`.
    axes: [Vec3; 3],
    size: f32,
    names: Vec<String>,
}

impl Stands {
    /// None for what has no head or no arms, or does not carry its head over its hips: a dog, a horse.
    pub fn of(skin: &Skin) -> Option<Stands> {
        let names: Vec<String> = skin.bones.iter().map(|b| b.name.to_lowercase()).collect();
        let head = names.iter().position(|n| n.ends_with("head"))?;
        names.iter().find(|n| n.contains("arm") || n.contains("hand"))?;
        let root = std::iter::successors(Some(head), |&b| skin.bones[b].parent).last()?;
        let hips = names.iter().position(|n| n.contains("hips") || n.contains("pelvis")).unwrap_or(root);
        let rise = skin.bones[head].rest - skin.bones[hips].rest;
        let nearest = |v: Vec3| [Vec3::X, Vec3::Y, Vec3::Z].into_iter().max_by(|a, b| v.dot(*a).abs().total_cmp(&v.dot(*b).abs())).map(|a| a * v.dot(a).signum());
        let up = nearest(rise)?;
        if rise.dot(up) < 0.8 * rise.length() || rise == Vec3::ZERO {
            return None;
        }
        // the way the toes point from the ankles, to the nearest of four; +Z for a rig without toes
        let toes: Vec3 = (0..names.len())
            .filter(|&i| names[i].contains("toe"))
            .filter_map(|i| skin.bones[i].parent.filter(|&p| !names[p].contains("toe")).map(|p| skin.bones[i].rest - skin.bones[p].rest))
            .sum();
        let toes = toes - up * toes.dot(up);
        let forward = if toes.length_squared() > 0.0 {
            nearest(toes)?
        } else if up.z.abs() > 0.5 {
            Vec3::NEG_Y
        } else {
            Vec3::Z
        };
        let ends = skin.rest.iter().map(|v| Vec3::from_array(v.pos).dot(up)).fold([f32::MAX, f32::MIN], |[l, h], y| [l.min(y), h.max(y)]);
        let tall = ends[1] - ends[0];
        (tall > 0.0 && tall.is_finite()).then(|| Stands { head, axes: [forward, up, forward.cross(up)], size: TALL / tall, names })
    }

    /// A place on the model with +Y up, facing +Z and `TALL`.
    pub fn at(&self, p: Vec3) -> Vec3 {
        let [forward, up, right] = self.axes;
        Vec3::new(-p.dot(right), p.dot(up), p.dot(forward)) * self.size
    }

    pub fn points(&self, skin: &Skin) -> Vec<Vec3> {
        skin.rest.iter().map(|v| self.at(Vec3::from_array(v.pos))).collect()
    }

    /// And from there into the mesh, which the bones of a thing carry.
    pub fn back(&self, skin: &Skin, p: Vec3) -> Vec3 {
        let [forward, up, right] = self.axes;
        skin.by.inverse().transform_point3((right * -p.x + up * p.y + forward * p.z) / self.size)
    }

    pub fn axes(&self, skin: &Skin) -> [Vec3; 3] {
        let back = skin.by.inverse();
        self.axes.map(|a| back.transform_vector3(a).normalize_or_zero())
    }

    /// How tall the model is in the mesh.
    pub fn tall(&self, skin: &Skin) -> f32 {
        TALL / self.size / skin.by.determinant().abs().cbrt().max(f32::MIN_POSITIVE)
    }

    fn bone(&self, named: &[&str]) -> Option<usize> {
        self.names.iter().position(|n| named.iter().any(|end| n.contains(end)))
    }
}

/// The colour in the middle of these, each channel by itself.
fn middle(mut of: Vec<Vec3>) -> Option<Vec3> {
    of.sort_by(|a, b| a.element_sum().total_cmp(&b.element_sum()));
    of.get(of.len() / 2).copied()
}

/// How far two colours are apart, whatever the light on them.
fn unlike(a: Vec3, b: Vec3) -> f32 {
    let most = |c: Vec3| c.max_element().max(0.02);
    // (how they are tinted counts for more than how bright they are)
    (a / most(a)).distance(b / most(b)) + 0.5 * (a.element_sum() - b.element_sum()).abs() / 3.0
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Clothing on a model that stands `TALL` with +Y up and faces +Z.
struct Body<'a> {
    points: &'a [Vec3],
    colours: &'a [Vec3],
    faces: &'a [u32],
    /// What part of the body pulls each vertex most.
    part: &'a [Part],
    hip: f32,
    knee: f32,
    neck: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Trunk,
    Legs,
    /// The left forearm or the right, and how far along it, from the elbow at 0 to the wrist at 1.
    Sleeve(usize, f32),
    Other,
}

/// How much of a hem each vertex is, and where it begins to swing and ends, in metres up.
fn hem(body: &Body) -> Option<(Vec<f32>, [f32; 2])> {
    /// How much of the swing of its hem all of a jersey has.
    const ALL: f32 = 0.3;
    let Body { points, colours, part, hip, knee, neck, .. } = *body;
    let of = |low: f32, high: f32, on: Part| -> Vec<Vec3> {
        (0..points.len()).filter(|&i| part[i] == on && (low..high).contains(&points[i].y)).map(|i| colours[i]).collect()
    };
    let chest = middle(of(hip + 0.35 * (neck - hip), hip + 0.75 * (neck - hip), Part::Trunk))?;
    let legs = middle(of(knee, knee + 0.6 * (hip - knee), Part::Legs))?;
    // a skirt goes straight across from leg to leg, all the way down, where trousers go in between them
    let below = hip - 0.3 * (hip - knee);
    let middle_z = points.iter().map(|p| p.z).sum::<f32>() / points.len().max(1) as f32;
    let deep = (below - knee) / 3.0;
    let skirt = (0..3).all(|band| {
        let from = knee + deep * band as f32;
        let ends = |wide: f32| {
            let here = points.iter().filter(|p| p.x.abs() < wide && (from..from + deep).contains(&p.y));
            here.fold([0.0f32; 2], |[back, front], p| [back.max(middle_z - p.z), front.max(p.z - middle_z)])
        };
        let (between, all) = (ends(0.015), ends(0.25));
        (0..2).all(|k| between[k] > 0.8 * all[k] && all[k] > 0.0)
    });
    let hangs = (0..points.len()).filter(|&i| points[i].x.abs() < 0.02 && (knee..below).contains(&points[i].y));
    let skirt = middle(hangs.map(|i| colours[i]).collect()).filter(|_| skirt);
    let (cloth, other) = if let Some(cloth) = skirt { (cloth, None) } else { (chest, Some(legs)) };
    if other.is_some_and(|other| unlike(cloth, other) < 0.12) {
        return None; // all of a piece, or not to be told apart
    }
    let skirt = skirt.is_some();
    let top = if skirt { hip + 0.05 } else { hip + 0.35 * (neck - hip) };
    let made = |i: usize| {
        matches!(part[i], Part::Trunk | Part::Legs)
            && other.map_or(unlike(colours[i], cloth) < 0.35, |other| unlike(colours[i], cloth) < unlike(colours[i], other))
    };
    let is = |i: usize| points[i].y < top && made(i);
    // how low it goes on each side, by most of what is there: a pocket or a shadow is no hem
    const SIDES: usize = 12;
    let side = |p: Vec3| (((p.z - middle_z).atan2(p.x) / std::f32::consts::TAU + 0.5) * SIDES as f32) as usize % SIDES;
    let mut low = [f32::MAX; SIDES];
    let least = if skirt { 0.0 } else { hip - 0.35 * (hip - knee) };
    for (k, low) in low.iter_mut().enumerate() {
        let mut here: Vec<f32> = (0..points.len()).filter(|&i| is(i) && points[i].y > least && side(points[i]) == k).map(|i| points[i].y).collect();
        here.sort_by(f32::total_cmp);
        if let Some(&y) = here.get(here.len() / 25) {
            *low = y;
        }
    }
    let mut lows: Vec<f32> = low.into_iter().filter(|&y| y < f32::MAX).collect();
    lows.sort_by(f32::total_cmp);
    if lows.len() < SIDES * 2 / 3 {
        return None;
    }
    let end = lows[lows.len() / 2];
    // from there up it is held more and more
    let hung = if skirt { top - end } else { 0.2 };
    if end > top - 0.05 || hung < 0.05 {
        return None;
    }
    // and what is not a skirt lies loose on who wears it, and goes a little with its hem up to the shoulders
    let loose = hip + 0.8 * (neck - hip);
    let weights = (0..points.len())
        .map(|i| {
            let low = low[side(points[i])].clamp(end - 0.05, end + 0.05);
            if points[i].y <= low - 0.03 || !made(i) {
                return 0.0;
            }
            let all = if skirt || part[i] != Part::Trunk { 0.0 } else { ALL * smooth((loose - points[i].y) / (loose - end)) };
            all.max(smooth((low + hung - points[i].y) / hung))
        })
        .collect();
    Some((evened(body, weights), [end, end + hung]))
}

/// How much of the end of sleeve `k` each vertex is.
fn sleeve(body: &Body, k: usize, skin: Vec3) -> Option<Vec<f32>> {
    let Body { points, colours, part, hip, neck, .. } = *body;
    let chest = (0..points.len()).filter(|&i| part[i] == Part::Trunk && (hip + 0.35 * (neck - hip)..hip + 0.75 * (neck - hip)).contains(&points[i].y));
    let cloth = middle(chest.map(|i| colours[i]).collect())?;
    if unlike(cloth, skin) < 0.15 {
        return None; // a bare chest
    }
    let along = |i: usize| match part[i] {
        Part::Sleeve(arm, t) if arm == k && unlike(colours[i], cloth) < unlike(colours[i], skin) => Some(t),
        _ => None,
    };
    let mut far: Vec<f32> = (0..points.len()).filter_map(along).filter(|t| *t > 0.3).collect();
    far.sort_by(f32::total_cmp);
    if far.len() < 12 {
        return None; // bare arms
    }
    let end = far[far.len() * 24 / 25].min(1.05);
    if end < 0.6 {
        return None;
    }
    let weights = (0..points.len()).map(|i| along(i).filter(|t| *t <= end + 0.05).map_or(0.0, |t| smooth(1.0 - (end - t) / 0.45))).collect();
    Some(evened(body, weights))
}

/// Evened out over the triangles, or neighbours would part.
fn evened(body: &Body, mut weights: Vec<f32>) -> Vec<f32> {
    // the vertices that a seam of the picture has parted are one
    let mut place = std::collections::BTreeMap::new();
    let weld: Vec<usize> = (body.points.iter())
        .map(|p| {
            let next = place.len();
            *place.entry(p.to_array().map(|x| (x * 1e5).round() as i32)).or_insert(next)
        })
        .collect();
    for _ in 0..3 {
        let (mut sum, mut count) = (vec![0.0; place.len()], vec![0.0; place.len()]);
        for (i, &v) in weld.iter().enumerate() {
            sum[v] += 2.0 * weights[i];
            count[v] += 2.0;
        }
        for face in body.faces.chunks_exact(3) {
            let [a, b, c] = [face[0], face[1], face[2]].map(|i| i as usize);
            for (to, from) in [(a, [b, c]), (b, [c, a]), (c, [a, b])] {
                sum[weld[to]] += from.iter().map(|&f| weights[f]).sum::<f32>();
                count[weld[to]] += 2.0;
            }
        }
        weights.iter_mut().zip(&weld).for_each(|(w, &v)| *w = sum[v] / count[v]);
    }
    weights
}

impl Skin {
    /// Whether bone `b` is `under` or hangs on it.
    pub(crate) fn hangs_on(&self, b: usize, under: usize) -> bool {
        std::iter::successors(Some(b), |&b| self.bones[b].parent).any(|b| b == under)
    }

    /// The picture that it is painted with.
    pub(crate) fn picture(&self, world: &World) -> Option<image::RgbaImage> {
        world.meshes[self.mesh].material.and_then(|m| (world.materials[m].color)())
    }

    /// Each vertex as it is seen.
    pub(crate) fn seen(&self, world: &World, picture: Option<&image::RgbaImage>) -> Vec<Vec3> {
        let mesh = &world.meshes[self.mesh];
        let one = |v: &crate::Vertex| {
            let own = Vec3::from_array(v.color).powf(1.0 / 2.2);
            let Some(picture) = picture else { return own };
            let at = |u: f32, side: u32| ((u.rem_euclid(1.0) * side as f32) as u32).min(side - 1);
            let p = picture.get_pixel(at(v.uv[0], picture.width()), at(v.uv[1], picture.height()));
            own * Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32) / 255.0
        };
        mesh.vertices.iter().map(one).collect()
    }

    /// Find what hangs loose on this character, and let it swing from now on.
    pub(crate) fn loosen(&self, world: &mut World) {
        let Some(stands) = Stands::of(self) else { return };
        let picture = self.picture(world);
        let colours = self.seen(world, picture.as_ref());
        self.find_hair(world, &stands, &colours, picture.as_ref());
        self.find_cloth(world, &stands, &colours);
    }

    fn find_cloth(&self, world: &mut World, stands: &Stands, colours: &[Vec3]) {
        let points = stands.points(self);
        let at = |b: usize| stands.at(self.bones[b].rest);
        let Some(thigh) = stands.bone(&["upleg", "thigh", "upperleg", "leg_upper"]) else { return };
        let Some(knee) = (0..self.bones.len()).find(|&b| self.bones[b].parent == Some(thigh) && at(b).y < at(thigh).y - 0.1) else { return };
        let Some(hips) = self.bones[thigh].parent else { return };
        // the elbows and the wrists, on the model's left and right
        let mut arms: Vec<[usize; 2]> = (0..self.bones.len())
            .filter(|&b| ["forearm", "lowerarm", "lower_arm"].iter().any(|n| stands.names[b].contains(n)))
            .filter_map(|b| (0..self.bones.len()).find(|&h| self.bones[h].parent == Some(b) && stands.names[h].contains("hand")).map(|h| [b, h]))
            .collect();
        arms.sort_by(|a, b| at(b[0]).x.total_cmp(&at(a[0]).x));
        arms.truncate(2);
        let legs: Vec<usize> = (0..self.bones.len()).filter(|&b| self.bones[b].parent == Some(hips) && at(b).y < at(hips).y + 0.02 && at(b).x.abs() > 0.02).collect();
        let part: Vec<Part> = (self.pulls.iter().zip(&points))
            .map(|(pull, &p)| {
                let bone = strongest(pull);
                if let Some(k) = arms.iter().position(|arm| self.hangs_on(bone, arm[0])) {
                    let [elbow, wrist] = arms[k].map(at);
                    let way = wrist - elbow;
                    return Part::Sleeve(k, (p - elbow).dot(way) / way.length_squared().max(1e-6));
                }
                if legs.iter().any(|&leg| self.hangs_on(bone, leg)) {
                    Part::Legs
                } else if p.y < at(stands.head).y - 0.05 && self.hangs_on(bone, hips) {
                    Part::Trunk
                } else {
                    Part::Other
                }
            })
            .collect();
        let face: Vec<Vec3> = (0..points.len())
            .filter(|&i| part[i] == Part::Other && points[i].z > at(stands.head).z + 0.06 && (0.02..0.1).contains(&(points[i].y - at(stands.head).y)))
            .map(|i| colours[i])
            .collect();
        let mesh = &world.meshes[self.mesh];
        let body = Body { points: &points, colours, faces: &mesh.indices, part: &part, hip: at(thigh).y, knee: at(knee).y, neck: at(stands.head).y };
        let (axes, tall) = (stands.axes(self), stands.tall(self));
        let mut found: [Option<(Vec<f32>, Swing)>; CLOTHS] = [None, None, None];
        if let Some((weights, [end, start])) = hem(&body) {
            let ring: Vec<Vec3> = points.iter().zip(&weights).filter(|p| *p.1 > 0.5).map(|p| *p.0).collect();
            if !ring.is_empty() {
                // a long skirt goes slower and farther than the hem of a jacket
                let hung = (start - end).clamp(0.1, 0.8);
                let beat = (1.0 / hung.sqrt()).clamp(1.2, 2.6) * std::f32::consts::TAU;
                let reach = 0.23 * hung.max(0.2);
                let spots = round(&ring, end).map(|p| stands.back(self, p));
                found[0] = Some((weights, cloth(hips, spots, axes, tall, reach, beat)));
            }
        }
        if let Some(skin) = middle(face) {
            for (k, &[elbow, wrist]) in arms.iter().enumerate() {
                let Some(weights) = sleeve(&body, k, skin) else { continue };
                // one place says all of a sleeve's end
                let end = stands.back(self, at(wrist));
                found[1 + k] = Some((weights, Swing { over: [Vec4::W, Vec4::ZERO, Vec4::ZERO], ..cloth(elbow, [end; 3], axes, tall, 0.02, 2.6 * std::f32::consts::TAU) }));
            }
        }
        let mesh = &mut world.meshes[self.mesh];
        for (k, found) in found.into_iter().enumerate() {
            let Some((weights, swing)) = found else { continue };
            mesh.cloth[k] = Some(swing);
            for (pull, &w) in mesh.pulled.iter_mut().zip(&weights) {
                // (below nothing by which piece it is of, and by how much it swings: `shader.wgsl`)
                if w > 0.005 && pull.hair <= 0.0 {
                    pull.hair = -(k as f32 + w.min(0.99));
                }
            }
        }
    }
}

fn cloth(bone: usize, spots: [Vec3; 3], axes: [Vec3; 3], tall: f32, reach: f32, beat: f32) -> Swing {
    Swing {
        bone,
        spots,
        over: over(spots),
        axes,
        tall,
        share: [1.0; 3],
        reach,
        within: [[1.0, 1.0], [0.5, 0.7], [1.0, 1.0]],
        stiff: beat * beat,
        damp: 0.45 * beat,
        drag: 0.6 * reach * beat * beat / 5.0,
        lag: 1.4,
        stops: false,
    }
}

#[cfg(test)]
mod tests {
    use rapier3d::glamx::Vec2;

    use super::*;
    use crate::Mesh;
    use crate::world::Pulled;

    #[test]
    fn hair_swings_as_the_head_moves_and_comes_to_rest() {
        let mut world = World::new();
        let mut mesh = Mesh::cuboid(Vec3::splat(0.1), [1.0; 3]);
        mesh.pulled = vec![Pulled { bones: [0; 4], weights: [1.0, 0.0, 0.0, 0.0], hair: 1.0 }; mesh.vertices.len()];
        // long hair behind a head that faces +Z
        let spots = [Vec3::new(0.0, 0.0, -0.1), Vec3::new(0.1, 0.0, 0.1), Vec3::new(-0.1, 0.0, 0.1)];
        mesh.hair = Some(crate::hair::hair(0, spots, [Vec3::Z, Vec3::Y, Vec3::NEG_X], 0.2, TALL));
        let mesh = world.add_mesh(mesh);
        world.add_static("one", mesh, Mat4::IDENTITY, None);
        let reach = world.meshes[mesh].hair.expect("set").reach;
        let step = |world: &mut World, at: Vec3| {
            world.set_bones("one", vec![Mat4::from_translation(at)]);
            world.step(&Default::default());
            (world.value("one.hair").expect("has hair"), world.value("one.trail").expect("has hair"))
        };
        for _ in 0..30 {
            assert_eq!(step(&mut world, Vec3::ZERO), (0.0, 0.0), "still while the head is");
        }
        // two seconds at 3 m/s
        let mut at = Vec3::ZERO;
        let mut last = (0.0, 0.0);
        for _ in 0..120 {
            at.z += 3.0 * DT;
            let now = step(&mut world, at);
            assert!((now.0 - last.0).abs() < 0.015, "no jump from step to step: {last:?} to {now:?}");
            last = now;
        }
        assert!(last.1 > 0.02 && last.0 < reach, "trails behind: {last:?}");
        // and stands: it swings back past the middle only a little, and is still in three seconds
        let mut forward = 0.0f32;
        for _ in 0..180 {
            let now = step(&mut world, at);
            assert!((now.0 - last.0).abs() < 0.015, "no jump from step to step: {last:?} to {now:?}");
            forward = forward.max(-now.1);
            last = now;
        }
        assert!(forward > 0.0 && forward <= 0.12 * reach, "into the neck: {forward}");
        assert!(last.0 < 5e-4, "not at rest: {last:?}");
        // put a long way off, it goes along; then a turn of the head swings it sideways
        assert_eq!(step(&mut world, Vec3::new(500.0, 0.0, 0.0)), (0.0, 0.0));
        for i in 0..600 {
            // at 26 m/s, to and fro, and now and then somewhere else altogether
            let at = Vec3::splat(if i % 7 == 0 { 40.0 * (i % 3) as f32 } else { (i % 20) as f32 * 0.25 });
            assert!(step(&mut world, at).0 <= 1.3 * reach, "bounded whatever the head does");
        }
        let turned = |world: &mut World, by: f32| {
            world.set_bones("one", vec![Mat4::from_rotation_y(by)]);
            world.step(&Default::default());
            world.things[0].sway.hair().length()
        };
        for _ in 0..200 {
            turned(&mut world, 0.0);
        }
        assert!((0..10).map(|i| turned(&mut world, 0.15 * i as f32)).any(|off| off > 0.01), "swings on a turn");
        // and stirs in a wind
        for _ in 0..200 {
            turned(&mut world, 0.0);
        }
        world.weather.wind = Vec2::new(0.0, -0.5);
        let stirred = (0..60).map(|_| (turned(&mut world, 0.0), world.value("one.hair").expect("has hair")).1);
        let most = stirred.fold(0.0, f32::max);
        assert!(most > 0.002 && most < reach, "stirs: {most}");
    }

    #[test]
    fn a_place_takes_what_the_springs_near_it_take() {
        let spots = [Vec3::new(0.0, 1.0, -0.2), Vec3::new(0.2, 1.0, 0.2), Vec3::new(-0.2, 1.0, 0.2)];
        let over = over(spots);
        let share = |p: Vec3| over.map(|o| o.dot(p.extend(1.0)));
        for (i, &spot) in spots.iter().enumerate() {
            for (k, s) in share(spot).into_iter().enumerate() {
                assert!((s - f32::from(k == i)).abs() < 1e-5, "{i} {k} {s}");
            }
        }
        let below = share(Vec3::new(0.05, 0.3, 0.0));
        assert!((below.iter().sum::<f32>() - 1.0).abs() < 1e-5 && below[1] > below[2], "{below:?}");
    }

    /// A post round `middle`, `wide` in radius, from `low` to `high`, all of one colour and part.
    fn post(to: &mut (Vec<Vec3>, Vec<Vec3>, Vec<Part>), middle: f32, wide: f32, [low, high]: [f32; 2], colour: Vec3, part: Part) {
        for ring in 0..=20 {
            for k in 0..24 {
                let turn = k as f32 * std::f32::consts::TAU / 24.0;
                to.0.push(Vec3::new(middle + turn.sin() * wide, low + (high - low) * ring as f32 / 20.0, turn.cos() * wide));
                to.1.push(colour);
                to.2.push(part);
            }
        }
    }

    #[test]
    fn a_jersey_a_skirt_and_nothing_loose_are_told_apart() {
        let (red, blue) = (Vec3::new(0.6, 0.1, 0.1), Vec3::new(0.1, 0.15, 0.5));
        let found = |legs: Vec3, skirt: Option<Vec3>| {
            let mut all = Default::default();
            post(&mut all, 0.0, 0.16, [0.9, 1.45], red, Part::Trunk);
            for side in [-0.1, 0.1] {
                post(&mut all, side, 0.08, [0.1, 0.9], legs, Part::Legs);
            }
            if let Some(colour) = skirt {
                post(&mut all, 0.0, 0.22, [0.45, 0.95], colour, Part::Legs);
            }
            let (points, colours, part) = all;
            hem(&Body { points: &points, colours: &colours, faces: &[], part: &part, hip: 0.95, knee: 0.5, neck: 1.5 }).map(|(weights, ends)| {
                // the lowest and the highest place that swings, and how much the end does
                let loose = points.iter().zip(&weights).filter(|p| *p.1 > 0.3).map(|p| p.0.y).fold([f32::MAX, 0.0f32], |[l, h], y| [l.min(y), h.max(y)]);
                (loose, ends, weights.iter().copied().fold(0.0, f32::max))
            })
        };
        let (loose, ends, most) = found(blue, None).expect("a jersey over trousers has a hem");
        assert!((ends[0] - 0.9).abs() < 0.04 && loose[0] > 0.85 && loose[1] < 1.12 && most > 0.8, "{loose:?} {ends:?} {most}");
        let bare = Vec3::new(0.8, 0.6, 0.5);
        let (loose, ends, most) = found(bare, Some(blue)).expect("a skirt has one too");
        assert!((ends[0] - 0.47).abs() < 0.05 && loose[1] > 0.7 && loose[1] < 1.0 && most > 0.8, "{loose:?} {ends:?} {most}");
        assert!(found(red, None).is_none(), "all of one colour and with legs: nothing is loose");
    }
}
