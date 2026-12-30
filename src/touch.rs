//! Bodies against each other: laying one on another so that no light shows between them, and bending a
//! limb round a body where the straight way there is through it.

use rapier3d::glamx::{Mat4, Vec3};
use rapier3d::parry::query::ClosestPoints;
use rapier3d::parry::query::details::closest_points_segment_segment;
use rapier3d::parry::shape::Segment;
use rapier3d::prelude::Pose;

use crate::{Skin, World};

/// A limb or a trunk as a capsule: its two ends and how thick it is, as `World::set_limbs` takes them.
pub type Limb = (Vec3, Vec3, f32);

/// The side of the squares two skins are compared by, in metres: wider than their vertices are apart.
const CELL: f32 = 0.03;
/// So many points of a skin have to touch before it rests on them: one stray vertex holds nobody up.
pub(crate) const BEARING: usize = 4;

/// How far the points of one body have to go along the unit `down` to lie on those of another; less
/// than nothing where they are already in them. None if they would pass each other by.
pub fn rest_on(above: &[Vec3], below: &[Vec3], down: Vec3) -> Option<f32> {
    Tops::of(below, down).rest(above)
}

/// The top of a body as it is met going along the unit `down`, kept to try one thing after another
/// against it: [`rest_on`] works it out again each time.
#[derive(Clone)]
pub struct Tops {
    down: Vec3,
    /// The low corner of the squares it is over, how many there are each way, and how far along `down`
    /// the first of it is in each: without end where there is none of it.
    low: [i32; 2],
    size: [usize; 2],
    top: Vec<f32>,
}

impl Tops {
    pub fn of(below: &[Vec3], down: Vec3) -> Tops {
        let mut tops = Tops { down, low: [i32::MAX; 2], size: [0; 2], top: Vec::new() };
        let cell = tops.cells();
        let below: Vec<_> = below.iter().filter(|p| p.is_finite()).map(|&p| (cell(p), p.dot(down))).collect();
        let mut high = [i32::MIN; 2];
        for (at, _) in &below {
            (tops.low, high) = ([0, 1].map(|k| tops.low[k].min(at[k])), [0, 1].map(|k| high[k].max(at[k])));
        }
        if !below.is_empty() {
            tops.size = [0, 1].map(|k| (high[k] - tops.low[k]) as usize + 1);
            tops.top = vec![f32::INFINITY; tops.size[0] * tops.size[1]];
        }
        for (at, far) in below {
            let i = tops.index(at).expect("it is over these");
            tops.top[i] = tops.top[i].min(far);
        }
        tops
    }

    fn index(&self, at: [i32; 2]) -> Option<usize> {
        let [u, v] = [0, 1].map(|k| usize::try_from(at[k].wrapping_sub(self.low[k])).ok().filter(|&x| x < self.size[k]));
        Some(u? * self.size[1] + v?)
    }

    fn cells(&self) -> impl Fn(Vec3) -> [i32; 2] + use<> {
        let (u, v) = self.down.any_orthonormal_pair();
        move |p| [u, v].map(|along| (p.dot(along) / CELL).floor() as i32)
    }

    /// How far the points of `above` have to go to lie on it, as [`rest_on`] says.
    pub fn rest(&self, above: &[Vec3]) -> Option<f32> {
        let cell = self.cells();
        let mut gaps: Vec<f32> = above.iter().filter_map(|&p| self.index(cell(p)).map(|i| self.top[i] - p.dot(self.down))).filter(|gap| gap.is_finite()).collect();
        if gaps.is_empty() {
            return None;
        }
        let bears = (BEARING - 1).min(gaps.len() - 1);
        Some(*gaps.select_nth_unstable_by(bears, f32::total_cmp).1)
    }
}

/// How far `one` has to be moved to be out of `other`, and how far along itself they are nearest
/// (0 at its first end, 1 at its second); nothing when they are apart.
pub(crate) fn out_of(one: Limb, other: Limb) -> Option<(Vec3, f32)> {
    let (axis, along) = (Segment::new(one.0, one.1), Segment::new(other.0, other.1));
    let ClosestPoints::WithinMargin(p, q) = closest_points_segment_segment(&Pose::IDENTITY, &axis, &along, f32::MAX) else {
        return None;
    };
    let deep = one.2 + other.2 - p.distance(q);
    let long = one.1 - one.0;
    let share = (p - one.0).dot(long) / long.length_squared().max(1e-9);
    (deep > 0.0).then(|| ((p - q).normalize_or(Vec3::Y) * deep, share.clamp(0.0, 1.0)))
}

/// An arm or a leg from the joint `from` to `to`, its two bones `long`, its elbow or knee towards
/// `pole`, bent round `bodies` and kept off them by how `thick` each half of it is: where the elbow and
/// the end of it come to be. The end gives way too, where there is no reaching it from outside. What is
/// against the joint itself, as a load on a shoulder is, is not gone round.
// ponytail: pushed out of the nearest side eight times over, which finds the way round one body or two
// side by side; an arm through a crowd would need a search
pub fn reach_round(from: Vec3, to: Vec3, long: [f32; 2], pole: Vec3, thick: [f32; 2], bodies: &[Limb]) -> (Vec3, Vec3) {
    let bend = |to: Vec3, pole: Vec3| {
        let along = (to - from).normalize_or(Vec3::NEG_Y);
        let far = from.distance(to).clamp((long[0] - long[1]).abs() + 0.01, long[0] + long[1] - 0.001);
        let near = (long[0] * long[0] - long[1] * long[1] + far * far) / (2.0 * far);
        let aside = (pole - along * pole.dot(along)).normalize_or(along.any_orthonormal_vector());
        (from + along * near + aside * (long[0] * long[0] - near * near).max(0.0).sqrt(), from + along * far)
    };
    let (mut elbow, mut end) = bend(to, pole);
    for _ in 0..8 {
        let (mut push, mut shove) = (Vec3::ZERO, Vec3::ZERO);
        for &body in bodies {
            if let Some((way, share)) = out_of((elbow, end, thick[1]), body) {
                push += way * (1.0 - share);
                shove += way * share;
            }
            // from a third of the way down it
            if let Some((way, share)) = out_of((from.lerp(elbow, 0.35), elbow, thick[0]), body) {
                push += way * (0.35 + 0.65 * share);
            }
        }
        if push + shove == Vec3::ZERO {
            break;
        }
        (elbow, end) = bend(end + shove, elbow + push - from);
    }
    (elbow, end)
}

impl Skin {
    /// The body as `moves` have it, stood at `at`: a capsule round what each bone pulls, as thick as
    /// the skin there, with the bone it goes with.
    pub fn limbs<'a>(&'a self, world: &'a World, moves: &'a [Mat4], at: Mat4) -> impl Iterator<Item = (usize, Limb)> + 'a {
        world.meshes.head(self.mesh).parts.iter().map(move |part| {
            let by = at * moves[part.bone] * self.by;
            let radius = part.radius * by.x_axis.truncate().length();
            (part.bone, (by.transform_point3(part.a), by.transform_point3(part.b), radius))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Points all over a ball.
    fn ball(at: Vec3, radius: f32) -> Vec<Vec3> {
        let turn = std::f32::consts::PI / 24.0;
        let point = |i: i32, j: i32| {
            let ((a, b), (c, d)) = ((i as f32 * turn).sin_cos(), (j as f32 * turn).sin_cos());
            at + Vec3::new(a * c, b, a * d) * radius
        };
        (0..=24).flat_map(|i| (0..48).map(move |j| point(i, j))).collect()
    }

    #[test]
    fn one_body_is_laid_on_another_from_above_and_from_inside() {
        let below = ball(Vec3::ZERO, 0.15);
        for high in [0.5, 0.2] {
            let falls = rest_on(&ball(Vec3::Y * high, 0.15), &below, Vec3::NEG_Y).expect("one over the other");
            assert!((falls - (high - 0.3)).abs() < 0.02, "from {high} it goes {falls}");
        }
        assert_eq!(rest_on(&ball(Vec3::new(1.0, 1.0, 0.0), 0.15), &below, Vec3::NEG_Y), None);
    }

    #[test]
    fn an_arm_goes_round_a_body_in_its_way() {
        let leg: Limb = (Vec3::new(0.0, 0.3, -0.2), Vec3::new(0.0, -0.6, -0.2), 0.09);
        let from = Vec3::new(0.1, 0.0, 0.0);
        // to the far side of it, the elbow first said to be straight through it
        let (long, thick) = ([0.28, 0.26], [0.05, 0.04]);
        let (elbow, end) = reach_round(from, Vec3::new(-0.05, -0.25, -0.33), long, Vec3::new(0.0, -1.0, 0.0), thick, &[leg]);
        for (a, b, radius) in [(from.lerp(elbow, 0.35), elbow, thick[0]), (elbow, end, thick[1])] {
            let deep = out_of((a, b, radius), leg).map_or(0.0, |o| o.0.length());
            assert!(deep < 0.01, "{deep} m in it: {elbow} {end}");
        }
        assert!((from.distance(elbow) - long[0]).abs() < 1e-4 && (elbow.distance(end) - long[1]).abs() < 1e-4);
        // with nothing in the way it goes where it is told, and a little nearer is a little different
        let to = Vec3::new(0.3, -0.3, 0.1);
        assert!(reach_round(from, to, long, Vec3::NEG_Y, thick, &[leg]).1.distance(to) < 1e-4);
        let mut last: Option<Vec3> = None;
        for i in 0..60 {
            let to = Vec3::new(0.35 - 0.005 * i as f32, -0.25, -0.33);
            let (elbow, _) = reach_round(from, to, long, Vec3::new(0.6, -1.0, 0.0), thick, &[leg]);
            assert!(last.is_none_or(|was| was.distance(elbow) < 0.05), "the elbow jumps at {i}");
            last = Some(elbow);
        }
    }
}
