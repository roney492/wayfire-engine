//! Hairs over a character's hair. A model's hair is one solid shape with hairs painted on it, and by itself
//! looks like clay: over it narrow ribbons are grown as it is loaded, each a few hairs side by side, that lie
//! the way the painted hairs run. They give it an edge that is not cut out with a knife, hair by hair glints
//! and a few hairs out of place, and they go with it as it swings.

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::rc::Rc;

use image::RgbaImage;
use rapier3d::glamx::{Mat3, Vec2, Vec3};

use crate::Vertex;
use crate::render::Drawn;
use crate::tail::LINKS;
use crate::world::Pulled;

/// Metres from one bend of a ribbon to the next, and across one hair as it is drawn: a lock of many real ones.
const STEP: f32 = 0.009;
const HAIR: f32 = 0.0008;
/// How many ribbons lie over each other, and the most there are on one head.
const LAYERS: f32 = 5.0;
const MOST: usize = 3000;
/// Metres past the last of the painted hair that some go on.
const PAST: f32 = 0.007;
/// Metres from the eye past which there are none of them (`GONE` in `strands.wgsl`).
pub(crate) const FAR: f32 = 14.0;
/// Heads whose hairs stay on the card, those near enough to be seen among them: some 5 MB each.
pub(crate) const KEPT: usize = 8;
/// So much of them is out of its place.
const STRAY: f32 = 0.05;

/// A head of hair, on a model with +Y up that faces +Z and is as tall as a person.
pub(crate) struct Scalp<'a> {
    pub points: &'a [Vec3],
    pub normals: &'a [Vec3],
    /// As they are seen.
    pub colours: &'a [Vec3],
    pub vertices: &'a [Vertex],
    pub pulled: &'a [Pulled],
    pub faces: &'a [u32],
    pub hair: &'a [bool],
    /// The colour of most of it.
    pub tint: Vec3,
    pub picture: Option<&'a RgbaImage>,
    /// The joint of the head, and how tall that is.
    pub head: Vec3,
    pub tall: f32,
    pub loose: f32,
    pub tail: Option<[Vec3; LINKS + 1]>,
}

/// A head of it, or the part that a mesh has of one: which ribbons, and what each one's colour is multiplied by.
/// The people of a crowd who are one model in other colours have one between them.
#[derive(Clone)]
pub(crate) struct Strands {
    grown: Rc<Grown>,
    shown: Vec<(u32, [f32; 3])>,
}

/// Ribbons as they are held, the undermost first, in a quarter of the room that they take as they are drawn.
#[derive(Default)]
struct Grown {
    bends: Vec<Bend>,
    ribbons: Vec<Ribbon>,
    /// As far as the longest `way` of a bend goes.
    wide: f32,
}

struct Ribbon {
    /// The vertex of the mesh that it grows by, and its first bend; the next one's is past its last.
    by: u32,
    first: u32,
    /// How many hairs there are, and past the point which ribbon it is.
    which: f32,
}

/// Where a ribbon bends: what both its sides have there.
#[derive(Clone, Copy)]
struct Bend {
    pos: [f32; 3],
    normal: [i16; 3],
    /// The way it goes, as long as half of it is wide, in parts of `wide`.
    way: [i16; 3],
    /// Up to `BRIGHT`.
    color: [u16; 3],
    bones: [u16; 4],
    weights: [u16; 4],
    hair: f32,
}

const BRIGHT: f32 = 4.0;

fn signed(x: f32) -> i16 {
    (x.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

fn part(x: f32) -> u16 {
    (x.clamp(0.0, 1.0) * 65535.0).round() as u16
}

/// Ribbons as the card draws them. Of a vertex the place of its picture says where on the ribbon it is: which
/// side, by its sign, how many hairs there are, and past the point which ribbon; and how far along. Its piece
/// is the way the ribbon goes there, as long as half of it is wide.
#[derive(Default)]
pub(crate) struct Ribbons {
    pub drawn: Vec<Drawn>,
    pub pulled: Vec<Pulled>,
    pub indices: Vec<u32>,
}

impl Strands {
    /// Those of them that grow by a vertex to which `keep` gives a colour, which theirs is multiplied by.
    pub fn of(&self, keep: impl Fn(usize) -> Option<[f32; 3]>) -> Strands {
        let shown = self.shown.iter().filter_map(|&(n, was)| {
            let tint = keep(self.grown.ribbons[n as usize].by as usize)?;
            Some((n, [0, 1, 2].map(|c| was[c] * tint[c])))
        });
        Strands { grown: self.grown.clone(), shown: shown.collect() }
    }

    /// What it holds by itself, and what it has between it and others: where that is, and how much.
    pub fn held(&self) -> (usize, (usize, usize)) {
        let Grown { bends, ribbons, .. } = &*self.grown;
        (size_of_val(&*self.shown), (Rc::as_ptr(&self.grown) as usize, size_of_val(&**bends) + size_of_val(&**ribbons)))
    }

    pub fn ribbons(&self) -> Ribbons {
        let Grown { bends, ribbons, wide } = &*self.grown;
        let mut made = Ribbons::default();
        for &(n, tint) in &self.shown {
            let Ribbon { first, which, .. } = ribbons[n as usize];
            let here = &bends[first as usize..ribbons.get(n as usize + 1).map_or(bends.len(), |next| next.first as usize)];
            for (k, bend) in here.iter().enumerate() {
                let at = made.drawn.len() as u32;
                if k > 0 {
                    made.indices.extend([at - 2, at - 1, at + 1, at - 2, at + 1, at]);
                }
                let y = k as f32 / (here.len() - 1) as f32;
                let color = [0, 1, 2].map(|c| bend.color[c] as f32 / 65535.0 * BRIGHT * tint[c]);
                let normal = Vec3::from_array(bend.normal.map(f32::from)).normalize_or_zero().to_array();
                let piece = bend.way.map(|x| x as f32 / 32767.0 * wide);
                made.drawn.extend([-1.0, 1.0].map(|side| Drawn { vertex: Vertex { pos: bend.pos, normal, color, uv: [side * which, y] }, piece }));
                made.pulled.extend([Pulled { bones: bend.bones, weights: bend.weights.map(|w| w as f32 / 65535.0), hair: bend.hair }; 2]);
            }
        }
        made
    }
}

/// Numbers that are as good as thrown, the same each time (PCG).
struct Dice(u32);

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
        let x = ((self.0 >> ((self.0 >> 28) + 4)) ^ self.0).wrapping_mul(277_803_737);
        ((x >> 22) ^ x) as f32 / u32::MAX as f32
    }
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// What the surface is about a place near it.
struct Spot {
    /// That place on it.
    at: Vec3,
    normal: Vec3,
    /// The way hair runs there.
    way: Vec3,
    /// How much of it is hair, 0 to 1.
    hair: f32,
    colour: Vec3,
    pulled: Pulled,
}

/// A surface that can be asked about anywhere near it.
struct Skull<'a> {
    of: &'a Scalp<'a>,
    /// The vertices in each cube of this side, which is as far as each is asked about.
    cells: HashMap<[i32; 3], Vec<u32>>,
    side: f32,
    /// The line of the hairs at each: they run along where this is long.
    runs: Vec<Mat3>,
}

impl Skull<'_> {
    fn cell(&self, p: Vec3) -> [i32; 3] {
        (p / self.side).floor().as_ivec3().to_array()
    }

    /// Each vertex near a place on the side that `normal` points to, and how near it is, 0 to 1.
    fn about(&self, p: Vec3, normal: Vec3, mut each: impl FnMut(usize, f32)) {
        let [x, y, z] = self.cell(p);
        for near in (0..27).map(|i| [x + i % 3 - 1, y + i / 3 % 3 - 1, z + i / 9 - 1]) {
            for &v in self.cells.get(&near).into_iter().flatten() {
                let v = v as usize;
                let far = self.of.points[v].distance_squared(p) / (self.side * self.side);
                if far < 1.0 && self.of.normals[v].dot(normal) > 0.2 {
                    each(v, (1.0 - far) * (1.0 - far));
                }
            }
        }
    }

    /// The way hair runs if nothing is painted there: from the crown down, or back to where a tail is tied and
    /// along it.
    fn guess(&self, p: Vec3, hangs: f32) -> Vec3 {
        let Scalp { head, tall, tail, .. } = *self.of;
        match tail {
            Some(at) if hangs >= 2.0 => {
                let k = (hangs as usize - 2).min(LINKS - 1);
                at[k + 1] - at[k]
            }
            Some(at) => at[0] - p,
            None => p - (head + Vec3::new(0.0, 1.05, -0.2) * tall) - Vec3::Y * 0.2 * tall,
        }
        .normalize_or(Vec3::NEG_Y)
    }

    /// What the surface is at a place, where hair has run `way` till here.
    fn at(&self, p: Vec3, normal: Vec3, way: Vec3) -> Option<Spot> {
        let (mut sum, mut hairy, mut out, mut leans) = (0.0, 0.0, 0.0, Vec3::ZERO);
        let (mut runs, mut colour) = (Mat3::ZERO, Vec3::ZERO);
        let (mut swings, mut hangs) = ([0.0f32; 2], [0.0f32; 2]);
        let mut bones: Vec<(u16, f32)> = Vec::new();
        self.about(p, normal, |v, w| {
            sum += w;
            leans += self.of.normals[v] * w;
            out += self.of.normals[v].dot(p - self.of.points[v]) * w;
            let pulled = &self.of.pulled[v];
            for (&b, &by) in pulled.bones.iter().zip(&pulled.weights).filter(|b| *b.1 > 0.0) {
                match bones.iter_mut().find(|known| known.0 == b) {
                    Some(known) => known.1 += by * w,
                    None => bones.push((b, by * w)),
                }
            }
            if self.of.hair[v] {
                hairy += w;
                runs += self.runs[v] * w;
                colour += self.of.colours[v] * w;
                let to = if pulled.hair >= 2.0 { &mut hangs } else { &mut swings };
                *to = [to[0] + pulled.hair.max(0.0) * w, to[1] + w];
            }
        });
        let normal = leans.try_normalize()?;
        let mut way = way;
        for _ in 0..4 {
            way = (runs * way + way * 1e-4).reject_from_normalized(normal).try_normalize()?;
        }
        // the four that pull most, as a vertex has
        bones.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        bones.resize(4, (0, 0.0));
        let all: f32 = bones.iter().map(|b| b.1).sum();
        // (between hair that hangs in a tail and hair that does not there is no middle)
        let [hair, of] = if hangs[1] > swings[1] { hangs } else { swings };
        let pulled = Pulled { bones: [0, 1, 2, 3].map(|i| bones[i].0), weights: [0, 1, 2, 3].map(|i| bones[i].1 / all), hair: hair / of.max(1e-6) };
        Some(Spot { at: p - normal * (out / sum), normal, way, hair: hairy / sum, colour: colour / f32::max(hairy, 1e-6), pulled })
    }
}

/// A tensor that is long the one way that a line goes.
fn along(way: Vec3) -> Mat3 {
    Mat3::from_cols(way * way.x, way * way.y, way * way.z)
}

/// The line in which what is painted on a triangle runs, long by how plain it is: across that the picture
/// changes most.
fn painted(picture: &RgbaImage, at: [Vec3; 3], uv: [Vec2; 3], normal: Vec3) -> Mat3 {
    let [a, b] = [at[1] - at[0], at[2] - at[0]];
    let [s, t] = [uv[1] - uv[0], uv[2] - uv[0]];
    let turned = s.perp_dot(t);
    if turned.abs() < 1e-12 {
        return Mat3::ZERO;
    }
    // how the picture's place changes along two ways square to each other on the triangle
    let x = a.normalize_or_zero();
    let y = normal.cross(x);
    let place = |way: Vec3| {
        // the triangle's sides that add up to it
        let [aa, ab, bb, wa, wb] = [a.dot(a), a.dot(b), b.dot(b), way.dot(a), way.dot(b)];
        let of = (aa * bb - ab * ab).max(1e-18);
        s * ((wa * bb - wb * ab) / of) + t * ((wb * aa - wa * ab) / of)
    };
    let [dx, dy] = [place(x), place(y)];
    let size = Vec2::new(picture.width() as f32, picture.height() as f32);
    let light = |at: Vec2| {
        let p = (at - at.floor()) * size;
        let p = picture.get_pixel((p.x as u32).min(picture.width() - 1), (p.y as u32).min(picture.height() - 1));
        p[0] as f32 + p[1] as f32 + p[2] as f32
    };
    // over a few millimetres, by half of one: a hair is about so wide in it
    const APART: f32 = 0.0006;
    const SIDE: usize = 9;
    let middle = (uv[0] + uv[1] + uv[2]) / 3.0;
    let seen: [[f32; SIDE]; SIDE] = std::array::from_fn(|j| std::array::from_fn(|i| light(middle + dx * ((i as f32 - 4.0) * APART) + dy * ((j as f32 - 4.0) * APART))));
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    for j in 1..SIDE - 1 {
        for i in 1..SIDE - 1 {
            let [gx, gy] = [seen[j][i + 1] - seen[j][i - 1], seen[j + 1][i] - seen[j - 1][i]];
            (xx, xy, yy) = (xx + gx * gx, xy + gx * gy, yy + gy * gy);
        }
    }
    let apart = ((xx - yy) * (xx - yy) + 4.0 * xy * xy).sqrt();
    if apart <= 0.0 {
        return Mat3::ZERO;
    }
    // the way it changes least
    let turn = 0.5 * (2.0 * xy).atan2(xx - yy);
    let way = y * turn.cos() - x * turn.sin();
    along(way) * (apart / (xx + yy + 500.0))
}

/// Hairs over that hair, as the mesh has them: `back` takes a place there.
pub(crate) fn grow(scalp: &Scalp, back: &dyn Fn(Vec3) -> Vec3) -> Option<Strands> {
    let Scalp { points, normals, vertices, faces, hair, .. } = *scalp;
    let mut skull = Skull { of: scalp, cells: HashMap::new(), side: 0.0, runs: vec![Mat3::ZERO; points.len()] };
    // the triangles of it, and how much there is by the end of each
    let mut whole = 0.0;
    let mut patches = Vec::new();
    for face in faces.chunks_exact(3) {
        let three = [face[0], face[1], face[2]].map(|i| i as usize);
        if three.iter().filter(|&&i| hair[i]).count() >= 2 {
            let [a, b, c] = three.map(|i| points[i]);
            whole += (b - a).cross(c - a).length() * 0.5;
            patches.push((three, whole));
        }
    }
    if patches.len() < 20 {
        return None;
    }
    // as far as two or three of its triangles go
    skull.side = (2.2 * (2.3 * whole / patches.len() as f32).sqrt()).clamp(0.008, 0.05);
    let (low, high) = (0..points.len()).filter(|&i| hair[i]).fold((Vec3::MAX, Vec3::MIN), |(l, h), i| (l.min(points[i]), h.max(points[i])));
    for (i, &p) in points.iter().enumerate() {
        if p.cmpge(low - 0.05).all() && p.cmple(high + 0.05).all() {
            let cell = skull.cell(p);
            skull.cells.entry(cell).or_default().push(i as u32);
        }
    }
    // the way that what is painted runs, evened out over what is near, with the guess where that says little
    if let Some(picture) = scalp.picture {
        for (three, _) in &patches {
            let normal = three.map(|i| normals[i]).iter().sum::<Vec3>().normalize_or(Vec3::Y);
            let runs = painted(picture, three.map(|i| points[i]), three.map(|i| Vec2::from_array(vertices[i].uv)), normal);
            three.iter().for_each(|&i| skull.runs[i] += runs);
        }
    }
    let haired: Vec<usize> = (0..points.len()).filter(|&i| hair[i]).collect();
    for _ in 0..2 {
        let mut evened = skull.runs.clone();
        for &i in &haired {
            let mut sum = (Mat3::ZERO, 0.0);
            skull.about(points[i], normals[i], |v, w| {
                if hair[v] {
                    sum = (sum.0 + skull.runs[v] * w, sum.1 + w);
                }
            });
            evened[i] = sum.0 * (1.0 / f32::max(sum.1, 1e-6));
        }
        skull.runs = evened;
    }
    for &i in &haired {
        let guess = skull.guess(points[i], scalp.pulled[i].hair).reject_from_normalized(normals[i]);
        let plain = skull.runs[i].x_axis.x + skull.runs[i].y_axis.y + skull.runs[i].z_axis.z;
        skull.runs[i] += along(guess) * (0.05 + 0.3 * plain);
    }

    let mut dice = Dice(0x5eed);
    let long = (0.04 + 0.45 * scalp.loose).clamp(0.045, if scalp.tail.is_some() { 0.11 } else { 0.13 });
    let count = ((LAYERS * whole / (7.0 * HAIR * 0.75 * long)) as usize).min(MOST);
    let mut made = Grown::default();
    // (each bend is held as a part of the widest, which is known at the end)
    let mut ways = Vec::new();
    for n in 0..count {
        // the undermost first, and those out of their place over them all
        let layer = n as f32 / count as f32;
        let stray = layer > 1.0 - STRAY;
        let spot = dice.roll() * whole;
        let (three, _) = patches[patches.partition_point(|p| p.1 < spot).min(patches.len() - 1)];
        let [mut s, mut t] = [dice.roll(), dice.roll()];
        if s + t > 1.0 {
            (s, t) = (1.0 - s, 1.0 - t);
        }
        let on = |of: &dyn Fn(usize) -> Vec3| of(three[0]) * (1.0 - s - t) + of(three[1]) * s + of(three[2]) * t;
        let (start, normal) = (on(&|i| points[i]), on(&|i| normals[i]).normalize_or(Vec3::Y));
        let hangs = scalp.pulled[three[0]].hair;
        let Some(first) = skull.at(start, normal, skull.guess(start, hangs).reject_from_normalized(normal)) else { continue };
        let own = Vec3::from_array(three.map(|i| scalp.colours[i].element_sum())).dot(Vec3::new(1.0 - s - t, s, t)) / first.colour.element_sum().max(0.01);
        // both ways from there, till it is as long as it is to be or there is no more to lie on
        let length = long * (0.5 + 0.7 * dice.roll()) * if stray { 1.2 } else { 1.0 };
        let share = 0.2 + 0.6 * dice.roll();
        let past = PAST * dice.roll();
        let mut lies = Vec::new();
        for (back, mut left) in [(true, length * share), (false, length * (1.0 - share))] {
            let sign = if back { -1.0 } else { 1.0 };
            let (mut at, mut normal, mut way, mut over) = (first.at, first.normal, first.way * sign, 0.0);
            while left > 0.3 * STEP {
                let step = left.min(STEP);
                let Some(next) = skull.at(at + way * step, normal, way) else { break };
                if next.normal.dot(normal) < 0.4 {
                    break;
                }
                if next.hair < 0.5 {
                    over += step;
                    if over > past.max(0.004) {
                        break;
                    }
                }
                (at, normal, way) = (next.at, next.normal, next.way);
                left -= step;
                lies.push(next);
            }
            if back {
                lies.reverse();
                lies.iter_mut().for_each(|l| l.way = -l.way);
                lies.push(Spot { ..first });
            }
        }
        if lies.len() < 3 {
            continue;
        }
        // its end hangs free, a little way on
        let mut ends = lies[lies.len() - 1].at;
        let free = lies[lies.len() - 1].way * (STEP * (0.4 + 0.8 * dice.roll())) + Vec3::NEG_Y * (0.25 * STEP);
        let last = lies.len();
        let stands = (0.6 + 2.5 * scalp.loose).min(1.2);
        let lift = if stray { 0.004 + 0.012 * dice.roll() * dice.roll() } else { 0.0008 + 0.0035 * layer * layer.sqrt() * stands };
        let wide = if stray { HAIR } else { 7.0 * HAIR * 0.5 * (0.7 + 0.6 * dice.roll()) };
        let hairs = if stray { 1.0 } else { (2.0 * wide / HAIR).round() };
        let [phase, turns, strays] = [dice.roll() * TAU, 3.0 + 4.0 * dice.roll(), if stray { 0.004 } else { 0.0012 } * (0.3 + dice.roll())];
        let which = hairs + 0.02 + 0.96 * dice.roll();
        let shade = if stray { 1.0 } else { 0.62 + 0.42 * layer } * (0.65 + 0.35 * own.clamp(0.5, 1.6)) * (0.9 + 0.2 * dice.roll());
        let at: Vec<(Vec3, f32)> = (0..=last)
            .map(|k| {
                let y = k as f32 / last as f32;
                let l = &lies[k.min(last - 1)];
                if k == last {
                    ends += free;
                } else {
                    ends = l.at;
                }
                let up = lift * if stray { y.powf(1.5) } else { smooth(y * 3.0) * (1.0 + 0.6 * y * y) } - 0.0004;
                let aside = l.normal.cross(l.way) * (strays * (phase + y * turns).sin() * smooth(y * 2.0));
                (ends + l.normal * up + aside, y)
            })
            .collect();
        made.ribbons.push(Ribbon { by: three[0] as u32, first: made.bends.len() as u32, which });
        for (k, &(p, y)) in at.iter().enumerate() {
            let l = &lies[k.min(last - 1)];
            let way = (at[(k + 1).min(last)].0 - at[k.saturating_sub(1)].0).normalize_or(l.way);
            let narrow = if stray { 1.0 } else { (0.6 + 0.4 * smooth(y * 4.0)) * (1.0 - 0.6 * smooth((y - 0.4) / 0.6)) };
            let pos = back(p);
            let turned = |d: Vec3| back(p + d) - pos;
            // (pale or dark by what is painted there, but in the colour of the rest)
            let own = scalp.tint * (l.colour.element_sum() / scalp.tint.element_sum()).clamp(0.5, 1.6);
            let color = l.colour.lerp(own, 0.7).powf(2.2) * (shade * (0.75 + 0.25 * smooth(y * 2.5)));
            // the ends of what lies on top are the freest
            let hair = l.pulled.hair;
            let hair = if hair >= 2.0 { (hair + 0.4 * y * y).min(2.0 + LINKS as f32) } else { hair + 0.2 * y * y * layer * hair.min(0.2) * 5.0 };
            ways.push(turned(way * (wide * narrow)));
            made.bends.push(Bend {
                pos: pos.to_array(),
                normal: turned(l.normal).normalize_or_zero().to_array().map(signed),
                way: [0; 3],
                color: color.to_array().map(|c| part(c / BRIGHT)),
                bones: l.pulled.bones,
                weights: l.pulled.weights.map(part),
                hair: hair.min(if hair >= 2.0 { hair } else { 1.0 }),
            });
        }
    }
    made.wide = ways.iter().map(|w| w.abs().max_element()).fold(f32::MIN_POSITIVE, f32::max);
    for (bend, way) in made.bends.iter_mut().zip(ways) {
        bend.way = (way / made.wide).to_array().map(signed);
    }
    made.bends.shrink_to_fit();
    let shown = (0..made.ribbons.len() as u32).map(|n| (n, [1.0; 3])).collect();
    (!made.ribbons.is_empty()).then(|| Strands { grown: Rc::new(made), shown })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytemuck::Zeroable;

    /// A ball with lines painted on it from its top to its foot: what grows on it lies on it and runs down.
    #[test]
    fn hairs_lie_on_the_head_the_way_the_painted_ones_run() {
        const ROUND: u32 = 48;
        const RINGS: u32 = 24;
        let picture = RgbaImage::from_fn(1024, 512, |x, _| image::Rgba([if x / 2 % 3 == 0 { 90 } else { 40 }, 30, 20, 255]));
        let (mut points, mut vertices, mut faces) = (Vec::new(), Vec::new(), Vec::new());
        for ring in 0..=RINGS {
            for k in 0..=ROUND {
                let (turn, down) = (k as f32 * TAU / ROUND as f32, (0.02 + 0.96 * ring as f32 / RINGS as f32) * TAU / 2.0);
                let p = Vec3::new(down.sin() * turn.cos(), down.cos(), down.sin() * turn.sin());
                points.push(p * 0.1);
                vertices.push(Vertex { pos: (p * 0.1).to_array(), normal: p.to_array(), color: [1.0; 3], uv: [k as f32 / ROUND as f32, ring as f32 / RINGS as f32] });
                if ring < RINGS && k < ROUND {
                    let a = ring * (ROUND + 1) + k;
                    faces.extend([a, a + 1, a + ROUND + 1, a + 1, a + ROUND + 2, a + ROUND + 1]);
                }
            }
        }
        let normals: Vec<Vec3> = points.iter().map(|p| p.normalize()).collect();
        let hair: Vec<bool> = points.iter().map(|p| p.y > -0.03).collect();
        let scalp = Scalp {
            points: &points,
            normals: &normals,
            colours: &vec![Vec3::splat(0.3); points.len()],
            vertices: &vertices,
            pulled: &vec![Pulled { weights: [1.0, 0.0, 0.0, 0.0], hair: 0.5, ..Pulled::zeroed() }; points.len()],
            faces: &faces,
            hair: &hair,
            tint: Vec3::splat(0.3),
            picture: Some(&picture),
            // (a guess that is wrong: every one runs across)
            head: Vec3::new(5.0, -0.1, 0.0),
            tall: 0.2,
            loose: 0.1,
            tail: None,
        };
        let grown = grow(&scalp, &|p| p).expect("hairs");
        let made = grown.ribbons();
        assert_eq!((made.drawn.len(), made.indices.len() % 3), (made.pulled.len(), 0));
        assert!(grown.shown.len() > 300, "{}", grown.shown.len());
        // each ribbon is as wide as it was made, a hair or more, and its two sides are of one place
        assert!(made.drawn.chunks(2).all(|d| d[0].vertex.pos == d[1].vertex.pos && d[0].vertex.uv[0] == -d[1].vertex.uv[0]));
        assert!(made.drawn.iter().all(|d| (0.3 * HAIR..7.0 * HAIR).contains(&Vec3::from_array(d.piece).length())));
        assert!(made.pulled.iter().all(|p| (p.weights.iter().sum::<f32>() - 1.0).abs() < 1e-3));
        let (mut down, mut all) = (0, 0);
        for d in &made.drawn {
            let p = Vec3::from_array(d.vertex.pos);
            assert!((0.09..0.13).contains(&p.length()) && p.y > -0.075, "{p}");
            if p.y.abs() < 0.05 {
                all += 1;
                down += usize::from(Vec3::from_array(d.piece).normalize().y.abs() > 0.8);
            }
        }
        assert!(down * 10 > all * 8, "{down} of {all}");
        // and a part of it takes those that grow there, in its own colour
        let part = grown.of(|v| (points[v].x > 0.0).then_some([2.0, 1.0, 1.0]));
        assert!(part.shown.len() < grown.shown.len() * 6 / 10);
        let ((own, shared), (_, whole)) = (part.held(), grown.held());
        assert!(shared == whole && own * 10 < whole.1 && whole.1 * 3 < size_of_val(&*made.drawn) + size_of_val(&*made.pulled), "one head of it is held once, and small: {own} {whole:?}");
        let half = part.ribbons();
        assert!(half.indices.iter().all(|&i| (i as usize) < half.drawn.len()));
        assert!(half.drawn.iter().all(|d| d.vertex.pos[0] > -0.09 && d.vertex.color[0] > 1.5 * d.vertex.color[1]));
    }
}
