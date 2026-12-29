//! What the wind does to what grows: grass lies over in gusts that travel with it, trees bend, their boughs
//! swing and their leaves flutter. How that looks is in `wind.wgsl`, for each corner as it is drawn; here is how
//! hard it blows, how far the gusts have come and what gives to it. Nothing of it is part of what is played.

use crate::{DT, World};

/// How far a plant gives to the wind: see [`World::sways`]. Each is for a gale, whose hardest gusts take it half as
/// far again.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Sways {
    /// Metres it is tall, about, and how far over its top leans, in radians. It bends the more the higher up, so
    /// that a trunk hardly moves near the ground.
    pub tall: f32,
    pub bend: f32,
    /// How far boughs swing for each metre they reach out from the stem, in metres.
    pub boughs: f32,
    /// How far leaves flutter, in metres: 0 for bare wood.
    pub leaves: f32,
}

impl Sways {
    /// A tree's crown. Its trunk and boughs are to have the same without `leaves`, to stay in it.
    pub const TREE: Sways = Sways { tall: 10.0, bend: 0.16, boughs: 0.09, leaves: 0.05 };
    pub const BUSH: Sways = Sways { tall: 1.2, bend: 0.3, boughs: 0.1, leaves: 0.025 };
    /// Ferns, crops and flowers.
    pub const HERB: Sways = Sways { tall: 0.5, bend: 0.4, boughs: 0.08, leaves: 0.008 };

    /// The same without its leaves.
    pub const fn wood(self) -> Sways {
        Sways { leaves: 0.0, ..self }
    }
}

/// Metres off from which plants move less, and past which they do not: it could not be seen.
pub(crate) const FADES: [f32; 2] = [180.0, 280.0];
/// And past which only their wood and boughs do, and no leaf flutters by itself.
pub(crate) const LEAVES: f32 = 100.0;
/// Metres of a gust along the wind: `wind.wgsl`'s 13.
const GUST: f32 = 13.0;

impl World {
    /// Let every batch of this name sway in `World::weather`'s wind: each copy from its own origin, where it is
    /// rooted, up. Its solids stay where they are. Grass (`Look::Grass`) does without being asked.
    pub fn sways(&mut self, name: &str, how: Sways) {
        self.swaying.insert(name.into(), how);
    }

    /// How hard the wind blows on plants, 0 in still air up to 1 in a gale: half of that in a breeze already.
    pub(crate) fn blowing(&self) -> f32 {
        1.0 - (-self.weather.wind.length()).exp()
    }

    /// Carry the gusts on: faster than the wind that slants the rain, as they are seen to go over a field.
    pub(crate) fn carry_gusts(&mut self) {
        let speed = self.weather.wind.length();
        if speed > 0.0 {
            self.gusts += f64::from((4.0 + 2.0 * speed) * DT / GUST);
        }
    }

    /// What the shader is told: the way it blows along x and z, how hard, and how many gusts have gone by.
    pub(crate) fn wind_told(&self) -> [f32; 4] {
        let way = self.weather.wind.normalize_or_zero();
        [way.x, way.y, self.blowing(), self.gusts as f32]
    }

    /// How the copies of a batch give to it, as the shader takes it; none when they stand still.
    pub(crate) fn swaying(&self, batch: &str) -> Option<[f32; 3]> {
        let how = self.swaying.get(batch).filter(|_| self.blowing() > 0.0)?;
        Some([how.bend / how.tall.max(0.01), how.boughs, how.leaves])
    }
}

/// The share of that left so far from the eye.
pub(crate) fn left(far: f32) -> f32 {
    ((FADES[1] - far) / (FADES[1] - FADES[0])).clamp(0.0, 1.0)
}
