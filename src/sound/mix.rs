//! How loud everything is: groups of sounds that a menu's sliders turn, and what weather, walls and
//! water take away. `Audio` holds all that a game sets once and the engine then plays by itself.

use super::{Bed, Footsteps, Music, Voices};
use crate::World;

/// What a sound belongs to, for its volume.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Group {
    /// Steps, knocks, clicks: what somebody or something does.
    #[default]
    Effects,
    /// Wind, rain, birds: what is there anyway. It is heard less indoors.
    Ambience,
    Music,
}

/// The volume of each group and of them all, 0 to 1, for a menu to set and a game to save.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volumes {
    pub all: f32,
    pub effects: f32,
    pub ambience: f32,
    pub music: f32,
}

impl Default for Volumes {
    fn default() -> Volumes {
        Volumes { all: 1.0, effects: 1.0, ambience: 1.0, music: 1.0 }
    }
}

impl Volumes {
    pub fn of(&self, group: Group) -> f32 {
        let own = match group {
            Group::Effects => self.effects,
            Group::Ambience => self.ambience,
            Group::Music => self.music,
        };
        self.all.clamp(0.0, 1.0) * own.clamp(0.0, 1.0)
    }
}

/// What it is like outside and whether one is there, each 0 to 1, as the game says in any step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outside {
    pub wind: f32,
    /// Falling now.
    pub rain: f32,
    pub snow: f32,
    /// How wet the ground is, and how much snow lies on it.
    pub wet: f32,
    pub snowed: f32,
    /// How far the listener is inside: 1 with the door shut.
    pub indoors: f32,
}

impl Default for Outside {
    fn default() -> Outside {
        Outside { wind: 0.3, rain: 0.0, snow: 0.0, wet: 0.0, snowed: 0.0, indoors: 0.0 }
    }
}

impl Outside {
    /// Weather that birds keep quiet in, 0 to 1.
    pub(super) fn bad(&self) -> f32 {
        self.rain.max(self.snow * 0.8).max((self.wind - 0.5) * 1.6).clamp(0.0, 1.0)
    }
}

/// What the engine plays by itself, `world.audio`. None of it is in a script's `state=`: it follows the
/// world and nothing in the world follows it.
#[derive(Default)]
pub struct Audio {
    pub volumes: Volumes,
    pub outside: Outside,
    pub footsteps: Option<Footsteps>,
    pub beds: Vec<Bed>,
    pub voices: Vec<Voices>,
    /// None fades out what is playing.
    pub music: Option<Music>,
}

/// The share of the ambience that walls leave, and how much of each new sample gets through them.
const WALLS: f32 = 0.35;
const MUTED: f32 = 0.25;
/// The share of the music that is left with the ear under water. It is not in the world, so it keeps
/// its high notes.
const MUSIC_UNDER: f32 = 0.5;

impl World {
    /// Say what a sound belongs to, for its volume. Those of `play` and `set_loop` are effects if nothing
    /// is said; those of beds, voices and music are put in their own group.
    pub fn set_group(&mut self, name: &str, group: Group) {
        match self.sounds.known.get_mut(name) {
            Some(sound) => sound.group = group,
            None => eprintln!("no sound named {name}"),
        }
    }

    /// The share of a group's sounds that is heard now, water aside.
    pub(crate) fn share(&self, group: Group) -> f32 {
        let around = match group {
            Group::Effects => 1.0,
            Group::Ambience => 1.0 + (WALLS - 1.0) * self.sounds.indoors,
            Group::Music if self.eye_under() => MUSIC_UNDER,
            Group::Music => 1.0,
        };
        self.audio.volumes.of(group) * around
    }

    /// How much of each new sample of a group's sounds gets through to the ear.
    pub(crate) fn through(&self, group: Group) -> f32 {
        match group {
            Group::Effects => self.clear(),
            Group::Ambience => self.clear().min(1.0 + (MUTED - 1.0) * self.sounds.indoors),
            Group::Music => 1.0,
        }
    }
}
