//! Where the sun and the moon stand at an hour of the day, and the colour of their light and of
//! the sky. The sun rises in the +X at 6, stands toward -Z at noon and sets at 18; midsummer in
//! the north, but with days and nights of a length.

use std::f32::consts::TAU;

use rapier3d::glamx::Vec3;

use crate::Weather;

pub(crate) struct Day {
    /// Toward whatever lights the world, the sun or the moon, and never so low that shadows run
    /// past the shadow map.
    pub(crate) to_light: Vec3,
    /// Its colour times its strength.
    pub(crate) light: Vec3,
    /// What falls from above besides.
    pub(crate) sky_light: Vec3,
    pub(crate) zenith: Vec3,
    pub(crate) horizon: Vec3,
    /// The glow along the horizon toward a sun that is rising or setting.
    pub(crate) glow: Vec3,
    pub(crate) sun: Vec3,
    /// 0 by day, 1 at night.
    pub(crate) night: f32,
}

impl Day {
    /// The same hour, its night darker by this share: 0 is as it was, and at 1 little is left but the
    /// moon's own light, and under cloud next to nothing. The day is not changed.
    pub(crate) fn darker(mut self, by: f32) -> Day {
        let by = by.clamp(0.0, 1.0) * self.night;
        self.sky_light *= 1.0 - 0.85 * by;
        self.light *= 1.0 - 0.3 * by;
        self.zenith *= 1.0 - 0.6 * by;
        self.horizon *= 1.0 - 0.7 * by;
        self
    }

    /// The same hour under cloud: a grey sky, little left of the sun or the moon, and what light
    /// there is spread evenly.
    pub(crate) fn under(mut self, weather: &Weather) -> Day {
        let (over, gloom) = (weather.overcast.clamp(0.0, 1.0), weather.gloom.clamp(0.0, 1.0));
        let (up, by_day) = (self.sun.y, smooth(-0.1, 0.25, self.sun.y));
        let grey = Vec3::new(0.0014, 0.0018, 0.003).lerp(Vec3::new(0.32, 0.355, 0.41), by_day) * (1.0 - 0.72 * gloom);
        self.zenith = self.zenith.lerp(grey * 0.65, over);
        self.horizon = self.horizon.lerp(grey, over);
        self.glow *= (1.0 - over) * (1.0 - gloom);
        self.light *= if up < -0.03 { 1.0 - 0.75 * over } else { weather.sun_left() };
        // cloud hides the moon but spreads what light there is, so a dull night can still be walked in
        let spread = 1.4 + (0.1 - 0.3 * gloom) * by_day;
        let level = self.sky_light.dot(Vec3::new(0.21, 0.72, 0.07));
        self.sky_light = self.sky_light.lerp(level * spread * Vec3::new(0.94, 1.0, 1.1), over);
        let flash = weather.flash.clamp(0.0, 1.0);
        if flash > 0.0 {
            self.to_light = weather.flash_from.with_y(weather.flash_from.y.max(0.3)).normalize();
            self.light = self.light.lerp(Vec3::new(1.3, 1.75, 3.4), flash);
            self.sky_light += Vec3::new(0.12, 0.16, 0.28) * flash;
            self.zenith += Vec3::new(0.05, 0.07, 0.14) * flash;
            self.horizon += Vec3::new(0.09, 0.12, 0.21) * flash;
        }
        self
    }
}

/// Heights of the sun (the sine of its angle up) at which the sky's colours are given: night, first
/// light, sunrise, morning and noon. Colours as seen on a screen.
const HEIGHTS: [f32; 5] = [-0.3, -0.1, 0.02, 0.2, 0.5];
const ZENITH: [[f32; 3]; 5] =
    [[0.012, 0.02, 0.05], [0.08, 0.12, 0.26], [0.22, 0.33, 0.55], [0.27, 0.45, 0.72], [0.22, 0.42, 0.75]];
const HORIZON: [[f32; 3]; 5] =
    [[0.04, 0.055, 0.1], [0.2, 0.19, 0.31], [0.62, 0.5, 0.48], [0.72, 0.71, 0.7], [0.63, 0.74, 0.86]];
const SUNLIGHT: [[f32; 3]; 5] = [[1.0, 0.4, 0.15], [1.0, 0.4, 0.15], [1.0, 0.5, 0.22], [1.0, 0.77, 0.52], [1.0, 0.94, 0.86]];

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A screen's colour as an amount of light.
fn linear(c: [f32; 3]) -> Vec3 {
    Vec3::from_array(c.map(|c| c.powf(2.2)))
}

/// The colour in a table at this height of the sun.
fn at(table: &[[f32; 3]; 5], up: f32) -> Vec3 {
    let i = HEIGHTS.iter().position(|&h| up < h).unwrap_or(HEIGHTS.len());
    if i == 0 || i == HEIGHTS.len() {
        return linear(table[i.saturating_sub(1)]);
    }
    let t = (up - HEIGHTS[i - 1]) / (HEIGHTS[i] - HEIGHTS[i - 1]);
    linear(table[i - 1]).lerp(linear(table[i]), t)
}

fn arc(hour: f32) -> Vec3 {
    let turn = (hour - 6.0) / 24.0 * TAU;
    Vec3::new(turn.cos(), turn.sin() * 0.766, -turn.sin() * 0.643)
}

pub(crate) fn at_hour(hour: f32) -> Day {
    let sun = arc(hour).normalize();
    let up = sun.y;
    let night = 1.0 - smooth(-0.12, 0.08, up);
    let dusk = smooth(-0.18, -0.02, up) * (1.0 - smooth(0.08, 0.35, up));
    // the sky goes on lighting the ground well after the sun has set, while the moon comes up
    let by_day = smooth(-0.45, 0.1, up);
    // what lights the world moves in steps of a third of a degree, so that shadows do not shimmer
    let stepped = arc((hour * 50.0).round() / 50.0).normalize();
    let (mut to_light, light) = if stepped.y < -0.03 {
        let moon = Vec3::new(-stepped.x, -stepped.y * 0.81, stepped.y * 1.01).normalize();
        (moon, linear([0.55, 0.67, 0.96]) * 0.75 * smooth(0.03, 0.16, -up))
    } else {
        (stepped, at(&SUNLIGHT, up) * 2.5 * smooth(-0.03, 0.14, up))
    };
    to_light.y = to_light.y.max(0.2);
    Day {
        to_light: to_light.normalize(),
        light,
        // night is dim and blue, and still bright enough to find one's way by
        sky_light: Vec3::new(0.17, 0.25, 0.45).lerp(Vec3::new(0.50, 0.57, 0.70), by_day),
        zenith: at(&ZENITH, up),
        horizon: at(&HORIZON, up),
        glow: at(&SUNLIGHT, up) * 0.55 * dusk,
        sun,
        night,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_dims_the_day_and_not_the_night() {
        let storm = Weather { overcast: 1.0, gloom: 1.0, ..Default::default() };
        let ground = |d: &Day| (d.sky_light + d.light * d.to_light.y).dot(Vec3::new(0.21, 0.72, 0.07));
        let of = |hour, weather: &Weather| ground(&at_hour(hour).under(weather));
        assert_eq!(of(12.0, &Weather::default()), ground(&at_hour(12.0)), "a clear day is as it was");
        assert!(of(12.0, &storm) < of(12.0, &Weather::default()) * 0.5);
        assert!(of(12.0, &storm) > of(0.0, &storm) * 1.5, "a storm by day is no night");
        assert!(of(0.0, &storm) > of(0.0, &Weather::default()) * 0.7, "and a stormy night can be walked in");
    }

    #[test]
    fn a_dark_night_leaves_the_moon_its_shadows_and_the_day_alone() {
        let light = |v: Vec3| v.dot(Vec3::new(0.21, 0.72, 0.07));
        let [plain, dark] = [0.0, 1.0].map(|by| at_hour(0.0).darker(by));
        assert!(light(dark.sky_light) < light(plain.sky_light) * 0.2 && light(dark.light) > light(plain.light) * 0.6);
        // what the moon reaches is well over what it does not, and cloud takes most of it
        assert!(light(dark.light) * dark.to_light.y > light(dark.sky_light) * 2.0);
        let cloudy = at_hour(0.0).darker(1.0).under(&Weather { overcast: 1.0, ..Default::default() });
        assert!(light(cloudy.light) < light(dark.light) * 0.3);
        assert_eq!(at_hour(12.0).darker(1.0).sky_light, at_hour(12.0).sky_light);
    }

    #[test]
    fn the_sun_goes_round_and_the_night_is_dim_but_lit() {
        let [night, dawn, noon, dusk] = [0.0, 6.5, 12.0, 17.5].map(at_hour);
        assert!(dawn.sun.x > 0.9 && dusk.sun.x < -0.9 && noon.sun.y > 0.7 && night.sun.y < -0.7);
        assert!(noon.night == 0.0 && night.night == 1.0);
        assert!(noon.light.length() > 3.0 && night.light.length() > 0.4 && night.light.length() < noon.light.length() / 4.0);
        assert!(night.light.z > night.light.x, "moonlight is blue");
        // what reaches level ground, as the eye weighs it
        let ground = |hour| {
            let d = at_hour(hour);
            (d.sky_light + d.light * d.to_light.y).dot(Vec3::new(0.21, 0.72, 0.07))
        };
        assert!(ground(18.4) > ground(23.0), "dusk is darker than the night after it");
        assert!(dawn.light.x > dawn.light.z * 4.0, "a low sun is red");
        assert!(dawn.glow.x > 0.1 && noon.glow.x == 0.0);
        for day in [night, dawn, noon, dusk] {
            assert!(day.to_light.y >= 0.19 && day.to_light.is_normalized());
        }
    }
}
