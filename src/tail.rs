//! A tail of hair, that hangs off the back of a head and swings as its wearer goes: links, each on a soft
//! spring from the last, with their own weight, that the air holds back and that come to lie on the back and
//! the shoulders. `hair` finds it; the card is told how far each link's end is from where the head has it.

use rapier3d::glamx::{Mat4, Vec3};

use crate::DT;
use crate::body::{Kind, Part};

pub(crate) const LINKS: usize = 3;
/// How often each link swings to and fro in a second, with a link this long.
const BEATS: [f32; LINKS] = [2.0, 1.4, 1.1];
const LINK: f32 = 0.08;
/// How soon it comes to rest, as a share of coming there without a swing.
const DAMP: f32 = 0.12;
/// How hard the air takes it, and as hard as it ever does, in metres a second each second.
const DRAG: f32 = 1.3;
const MOST: f32 = 9.0;
const WEIGHT: f32 = 9.81;
/// As fast as it goes by its root, metres a second: with one who was off at once, or came to a stop.
const FASTEST: f32 = 2.8;
/// How far round a link swings from the way it was made to hang, as a cosine: it does not fold back on
/// itself, nor fly up over the head.
const BEND: f32 = 0.45;
/// Farther than this in one step, and it was put somewhere rather than moved there.
const LEAP: f32 = 0.5;
/// So many times as long as it is thick to each side, and it is a tail; less, and it is a bun, which is held.
const SLIM: f32 = 5.0;

pub(crate) struct Tail {
    bone: usize,
    /// How many times as quick as a tail it swings, and so how much less far.
    held: f32,
    /// Places down the middle of it from where it is tied, in the mesh's own space, and which way is up there.
    at: [Vec3; LINKS + 1],
    up: Vec3,
    /// The parts of the body it may come against: the bone, the ends of its capsule, and how near its middle
    /// line the end of each link comes.
    against: Vec<(usize, [Vec3; 2], [f32; LINKS])>,
}

/// How one hangs.
#[derive(Clone, Copy, Default)]
pub(crate) struct Hung {
    /// Where its root was a step ago, and how fast that goes.
    held: Option<Vec3>,
    going: Vec3,
    /// Where the ends of its links are, and how fast they go.
    at: [Vec3; LINKS],
    speed: [Vec3; LINKS],
    /// How far each is from where the head has it, in the thing's own space, a column to each.
    pub shift: Mat4,
    /// And the last of them, in metres.
    pub off: f32,
}

/// The nearest point to `p` between two others.
fn nearest(p: Vec3, [a, b]: [Vec3; 2]) -> Vec3 {
    let along = b - a;
    a + along * ((p - a).dot(along) / along.length_squared().max(1e-12)).clamp(0.0, 1.0)
}

impl Tail {
    /// `thick` is from its middle to its outside, and `tall` how tall the whole model is.
    pub fn new(bone: usize, at: [Vec3; LINKS + 1], up: Vec3, thick: f32, tall: f32, parts: &[Part]) -> Tail {
        let against = parts
            .iter()
            .filter(|p| !matches!(p.kind, Kind::Hand | Kind::Forearm))
            .filter_map(|p| {
                let far = [1, 2, 3].map(|k| at[k].distance(nearest(at[k], [p.a, p.b])));
                // (as near as it is made, it may stay)
                let keep = far.map(|far| far.min(p.radius + 0.6 * thick));
                (far[LINKS - 1] - p.radius < 0.2 * tall).then_some((p.bone, [p.a, p.b], keep))
            })
            .collect();
        let long: f32 = (0..LINKS).map(|k| at[k].distance(at[k + 1])).sum();
        Tail { bone, held: (SLIM * thick / long.max(1e-6)).clamp(1.0, 2.2), at, up, against }
    }

    /// One step, as `loose` swings the rest.
    pub fn swing(&self, hung: &mut Hung, model: Mat4, bones: &[Mat4], air: Vec3, wet: f32, much: f32) {
        let held = bones.get(self.bone).map_or(Mat4::ZERO, |&b| model * b);
        let size = held.determinant().abs().cbrt();
        // hidden, by a size of nothing
        if size < 1e-3 {
            *hung = Hung { shift: Mat4::ZERO, ..Hung::default() };
            return;
        }
        let rest = self.at.map(|p| held.transform_point3(p));
        let up = held.transform_vector3(self.up).normalize_or(Vec3::Y);
        let was = hung.held.filter(|was| was.distance(rest[0]) < LEAP).unwrap_or_else(|| {
            *hung = Hung { at: [rest[1], rest[2], rest[3]], ..Hung::default() };
            rest[0]
        });
        hung.held = Some(rest[0]);
        hung.going = (rest[0] - was) / DT;
        let before = hung.at;
        for k in 0..LINKS {
            let (above, going) = if k == 0 { (rest[0], hung.going) } else { (hung.at[k - 1], hung.speed[k - 1]) };
            let made = rest[k + 1] - rest[k];
            // the longer, the slower
            let beat = self.held * BEATS[k] * std::f32::consts::TAU * (LINK / made.length().max(0.02)).sqrt().min(1.5);
            // (from where it will be, as what it hangs from has moved this step already.) Where it hangs by itself
            // it has its weight in it already: more of it pulls as the head tips
            let pull = (above + made - hung.at[k] - hung.speed[k] * DT) * beat * beat + (up - Vec3::Y) * WEIGHT;
            let blown = ((air - hung.speed[k]) * DRAG * (1.0 - 0.7 * wet)).clamp_length_max(MOST);
            hung.speed[k] += (pull + blown) * DT;
            let by = 2.0 * DAMP * (1.0 + wet) * beat * DT;
            hung.speed[k] = hung.speed[k].lerp(going, by / (1.0 + by));
            hung.speed[k] = hung.going + (hung.speed[k] - hung.going).clamp_length_max(FASTEST);
            hung.at[k] += hung.speed[k] * DT;
        }
        // as long as it was, and out of the body
        for _ in 0..3 {
            for &(bone, ends, keep) in &self.against {
                let Some(&bone) = bones.get(bone) else { continue };
                let by = model * bone;
                let ends = ends.map(|p| by.transform_point3(p));
                for (at, keep) in hung.at.iter_mut().zip(keep) {
                    let on = nearest(*at, ends);
                    let out = *at - on;
                    if out.length_squared() < (keep * size) * (keep * size) {
                        *at = on + out.normalize_or(up) * keep * size;
                    }
                }
            }
            let mut above = rest[0];
            for k in 0..LINKS {
                let (hangs, long) = (rest[k + 1] - rest[k]).normalize_and_length();
                let mut way = (hung.at[k] - above).normalize_or(hangs);
                if way.dot(hangs) < BEND {
                    way = hangs * BEND + way.reject_from_normalized(hangs).normalize_or_zero() * (1.0 - BEND * BEND).sqrt();
                }
                hung.at[k] = above + way * long;
                above = hung.at[k];
            }
        }
        let back = model.inverse();
        let mut still = air == Vec3::ZERO;
        for k in 0..LINKS {
            hung.speed[k] = (hung.at[k] - before[k]) / DT;
            still &= hung.at[k].distance_squared(rest[k + 1]) < 1e-8 && hung.speed[k].length_squared() < 1e-6;
        }
        // at rest, quite still
        if still {
            (hung.at, hung.speed) = ([rest[1], rest[2], rest[3]], [Vec3::ZERO; LINKS]);
        }
        let off = [0, 1, 2].map(|k| (hung.at[k] - rest[k + 1]) * much);
        hung.off = off[LINKS - 1].length();
        let [a, b, c] = off.map(|d| back.transform_vector3(d).extend(0.0));
        hung.shift = Mat4::from_cols(a, b, c, rapier3d::glamx::Vec4::ZERO);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tail_trails_swings_on_and_comes_to_rest_out_of_the_neck() {
        let neck = Part { bone: 0, name: "Neck".into(), kind: Kind::Other, joined: None, a: Vec3::new(0.0, 1.2, 0.0), b: Vec3::new(0.0, 1.6, 0.0), radius: 0.07, vertices: Vec::new() };
        let at = [0.0, 0.08, 0.16, 0.24].map(|down| Vec3::new(0.0, 1.6 - down, -0.12));
        let tail = Tail::new(0, at, Vec3::Y, 0.03, 1.75, &[neck]);
        let mut hung = Hung::default();
        let mut z = 0.0;
        let mut step = |hung: &mut Hung, pace: f32, air: Vec3| {
            z += pace * DT;
            tail.swing(hung, Mat4::from_translation(Vec3::new(0.0, 0.0, z)), &[Mat4::IDENTITY], air, 0.0, 1.0);
            // no nearer the neck than its own thickness, and never folded up
            let mut above = at[0];
            for k in 0..LINKS {
                let p = at[k + 1] + hung.shift.col(k).truncate();
                assert!(p.y < above.y, "{p} hangs from {above}");
                above = p;
                assert!(p.x.hypot(p.z) > 0.085 || p.y > 1.68, "{p}");
            }
            hung.shift.col(2).z
        };
        for _ in 0..60 {
            assert_eq!(step(&mut hung, 0.0, Vec3::ZERO), 0.0, "it hangs as it was made");
        }
        let trails = (0..120).map(|_| step(&mut hung, 3.0, Vec3::ZERO)).last().unwrap();
        assert!((-0.13..-0.05).contains(&trails), "it trails: {trails}");
        let on = (0..40).map(|_| step(&mut hung, 0.0, Vec3::ZERO)).fold(f32::MIN, f32::max);
        assert!(on > 0.01, "it swings on: {on}");
        (0..600).for_each(|_| _ = step(&mut hung, 0.0, Vec3::ZERO));
        assert_eq!(hung.off, 0.0, "and rests");
        let blown = (0..60).map(|_| step(&mut hung, 0.0, Vec3::X * 6.0)).count();
        assert!(blown == 60 && hung.shift.col(2).x > 0.02, "the wind has it");
    }
}
