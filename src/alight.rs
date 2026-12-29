//! Getting out of a seat, of anything that has one: round in the seat, over the sill, a foot on what
//! is half way down, both on the ground and a few steps clear. Run backwards it is getting in. It
//! says where the body and the feet are at each moment and the game poses whoever it is by that, as
//! it does by `Seat` for a car.

use crate::math::Vec3;

/// Seconds from sat to standing on the ground, after which one walks clear.
pub const OUT_OF_SEAT: f32 = 1.9;
/// Metres a second walking clear.
const WALKS: f32 = 1.2;

/// The places of one way out, in the world. Feet are left then right, and a place for a foot is what
/// is under its ankle.
#[derive(Clone, Copy, Debug)]
pub struct WayOut {
    /// The floor under the seat, and where the feet are as one sits.
    pub seat: Vec3,
    pub rest: [Vec3; 2],
    /// The floor at the edge that is gone over.
    pub sill: Vec3,
    /// What the first foot is put on half way down: a skid, a step, a running board.
    pub step: Vec3,
    /// Where the feet come to the ground.
    pub ground: [Vec3; 2],
    /// Where one has walked to, once clear.
    pub clear: Vec3,
    /// The foot nearer the way out, which goes first: 0 the left, 1 the right.
    pub first: usize,
}

/// One moment of it.
#[derive(Clone, Copy, Debug)]
pub struct Alighting {
    /// The floor under them.
    pub floor: Vec3,
    pub feet: [Vec3; 2],
    /// 0 sat to 1 on their feet, as `Seat::hauled` has it.
    pub out: f32,
    /// 0 facing as they sat to 1 facing the way out.
    pub turned: f32,
    /// Metres walked from where they came down towards `clear`.
    pub walked: f32,
}

/// 0 at `from` and before, 1 at `to` and after, eased between.
fn eased(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where something is that goes from place to place, each at its time, lifted on the way.
fn along(stops: &[(f32, Vec3)], t: f32, lift: f32) -> Vec3 {
    let next = stops.iter().position(|s| s.0 > t).unwrap_or(stops.len());
    if next == 0 || next == stops.len() {
        return stops[next.min(stops.len() - 1)].1;
    }
    let ((from, a), (to, b)) = (stops[next - 1], stops[next]);
    let s = eased(from, to, t);
    let lift = if a.distance_squared(b) > 0.01 { lift * (s * std::f32::consts::PI).sin() } else { 0.0 };
    a.lerp(b, s) + Vec3::Y * lift
}

impl WayOut {
    /// Where one stands on coming down, between the feet.
    pub fn down(&self) -> Vec3 {
        (self.ground[0] + self.ground[1]) * 0.5
    }

    /// Seconds the whole of it takes.
    pub fn seconds(&self) -> f32 {
        OUT_OF_SEAT + self.down().distance(self.clear) / WALKS
    }

    /// The moment `t` seconds after getting up to go. `seconds() - t` gives getting in.
    pub fn at(&self, t: f32) -> Alighting {
        let down = self.down();
        let walk = down.distance(self.clear);
        let walked = ((t - OUT_OF_SEAT) * WALKS).clamp(0.0, walk);
        let to = down.lerp(self.clear, if walk > 0.0 { walked / walk } else { 1.0 });
        let floor = if t >= OUT_OF_SEAT {
            to
        } else {
            let over = self.sill.lerp(down, 0.5).with_y(self.step.y);
            along(&[(0.45, self.seat), (1.0, self.sill), (1.4, over), (OUT_OF_SEAT, down)], t, 0.0)
        };
        let feet = std::array::from_fn(|i| {
            if t >= OUT_OF_SEAT {
                // (the game swings them as it walks, about where they stand)
                return self.ground[i] - down + to;
            }
            let (rest, ground) = (self.rest[i], self.ground[i]);
            // (the feet cross the edge as far apart as they will stand)
            let sill = self.sill + (ground - down).with_y(0.0);
            if i == self.first {
                along(&[(0.1, rest), (0.6, sill), (0.75, sill), (1.1, self.step), (1.35, self.step), (1.7, ground)], t, 0.14)
            } else {
                // it goes past the step, from the sill to the ground
                along(&[(0.3, rest), (0.85, sill), (1.45, sill), (OUT_OF_SEAT, ground)], t, 0.16)
            }
        });
        Alighting { floor, feet, out: eased(0.2, OUT_OF_SEAT, t), turned: eased(0.0, 0.55, t), walked }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Out of the left of something whose floor is half a metre and more up, with a step under it.
    #[test]
    fn out_of_a_seat_by_the_step_to_the_ground_and_clear() {
        let way = WayOut {
            seat: Vec3::new(0.36, 0.62, 0.3),
            rest: [Vec3::new(0.49, 0.62, 0.85), Vec3::new(0.23, 0.62, 0.85)],
            sill: Vec3::new(0.66, 0.65, 0.36),
            step: Vec3::new(0.9, 0.39, 0.66),
            ground: [Vec3::new(1.35, 0.0, 0.32), Vec3::new(1.35, 0.0, 0.58)],
            clear: Vec3::new(2.6, 0.0, 0.45),
            first: 0,
        };
        let (sat, stood, gone) = (way.at(0.0), way.at(OUT_OF_SEAT), way.at(way.seconds()));
        assert!(sat.floor == way.seat && sat.feet == way.rest && sat.out == 0.0 && sat.turned == 0.0);
        assert!(stood.feet == way.ground && stood.floor == way.down() && stood.out == 1.0 && stood.walked == 0.0);
        assert!(gone.floor.distance(way.clear) < 1e-4 && gone.walked > 1.0, "{gone:?}");
        // the first foot is on the step while the other is still up on the floor
        let on = way.at(1.2);
        assert!(on.feet[0].distance(way.step) < 1e-4 && on.feet[1].y > way.step.y, "{on:?}");
        // and nothing of it jumps from one frame to the next
        let mut was = sat;
        for frame in 1..=(way.seconds() * 60.0) as usize + 1 {
            let now = way.at(frame as f32 / 60.0);
            let most = (0..2).map(|i| now.feet[i].distance(was.feet[i])).fold(now.floor.distance(was.floor), f32::max);
            assert!(most < 0.07, "frame {frame}: {most} m in one, {was:?} {now:?}");
            was = now;
        }
    }
}
