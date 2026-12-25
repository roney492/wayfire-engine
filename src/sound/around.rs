//! What is heard with nobody doing anything: beds of wind, rain, day and night that fade into each
//! other, birds and owls that call from places, and music now and then.

use rapier3d::glamx::Vec3;

use super::{Group, chance, length};
use crate::{DT, World};

/// When a bed or a voice is heard. With no `hour` set it is always day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    Always,
    /// Daylight, less in bad weather. Voices are most at dawn, from an hour before the light, and few
    /// at noon.
    Day,
    /// The dark, less in bad weather.
    Night,
    /// As much as `outside.wind`; a bed goes up and down in gusts.
    Wind,
    /// As much as `outside.rain`.
    Rain,
}

/// A sound that goes round all about one, coming and going with the hour and the weather.
#[derive(Clone, Debug)]
pub struct Bed {
    pub sound: String,
    pub when: When,
    /// At its most, 0 to 1.
    pub volume: f32,
}

impl Bed {
    pub fn new(sound: &str, when: When, volume: f32) -> Bed {
        Bed { sound: sound.into(), when, volume }
    }
}

/// Birds, owls and the like: one now and then calls from one of these places, a few times over.
#[derive(Clone, Debug)]
pub struct Voices {
    pub sound: String,
    /// Where they sit, such as the tops of the trees: those 6 to 70 m from the camera are used.
    pub places: Vec<Vec3>,
    pub when: When,
    /// Seconds from one to the next, on average, at an ordinary time of theirs.
    pub every: f32,
    /// As heard 5 m off. Quiet clips may have more than 1.
    pub volume: f32,
}

/// Now and then a piece of music, never the same twice running.
#[derive(Clone, Debug)]
pub struct Music {
    /// The sound whose files are the pieces.
    pub sound: String,
    pub volume: f32,
    /// Seconds of quiet before the first piece, and the least and the most between two.
    pub first: f32,
    pub pause: [f32; 2],
    /// Seconds a piece takes to come in and to go out.
    pub fade: f32,
}

impl Music {
    pub fn new(sound: &str, volume: f32) -> Music {
        Music { sound: sound.into(), volume, first: 60.0, pause: [180.0, 420.0], fade: 5.0 }
    }
}

/// Seconds a bed takes to come and go, and the listener to get used to being indoors.
const FADE: f32 = 4.0;
const DOOR: f32 = 0.5;
/// Voices calling at a time.
const SINGERS: usize = 6;
/// How near and how far they sit.
const NEAREST: f32 = 6.0;
const FARTHEST: f32 = 70.0;
/// Seconds for a clip that cannot be read.
const UNREAD: f32 = 2.0;

struct Singer {
    sound: String,
    at: Vec3,
    volume: f32,
    left: u32,
    next: u64,
}

pub(crate) struct Piece {
    pub(crate) sound: String,
    pub(crate) file: usize,
    /// Which piece of the run this is, so that the window knows a new one.
    pub(crate) number: u32,
    pub(crate) began: u64,
    seconds: f32,
    level: f32,
    volume: f32,
    ending: bool,
}

#[derive(Default)]
pub(crate) struct Around {
    /// How loud each bed is, before the volume of its group.
    pub(crate) beds: Vec<(String, f32)>,
    singers: Vec<Singer>,
    pub(crate) piece: Option<Piece>,
    pieces: u32,
    /// The music asked for, and the frame at which the next piece starts.
    asked: Option<String>,
    next: u64,
}

/// 0 up to `from`, 1 past `to`, and smoothly between.
fn rise(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn day(hour: f32) -> f32 {
    rise(5.0, 6.5, hour) * (1.0 - rise(19.0, 20.5, hour))
}

/// How much is sung at an hour: 1 on an ordinary morning.
fn song(hour: f32) -> f32 {
    let near = |at: f32, wide: f32| (-((hour - at) / wide).powi(2)).exp();
    let light = rise(4.0, 4.8, hour) * (1.0 - rise(19.8, 20.8, hour));
    light * (1.0 + 3.0 * near(5.5, 1.2) - 0.6 * near(13.0, 2.5) + 0.6 * near(19.0, 1.0))
}

/// Gusts, 0 to 1: they follow each other at some 5 to 20 seconds and never quite repeat.
fn gust(seconds: f32) -> f32 {
    let wave = |every: f32, off: f32| (seconds * std::f32::consts::TAU / every + off).sin();
    (0.5 + 0.22 * wave(17.3, 0.0) + 0.17 * wave(9.1, 1.7) + 0.13 * wave(5.3, 4.1)).clamp(0.0, 1.0)
}

fn frames(seconds: f32) -> u64 {
    (seconds.max(0.0) / DT) as u64
}

impl World {
    /// How loud a bed for this is now, 0 to 1.
    fn bed_level(&self, when: When) -> f32 {
        let outside = &self.audio.outside;
        let (day, fair) = (self.hour.map_or(1.0, day), 1.0 - 0.7 * outside.bad());
        match when {
            When::Always => 1.0,
            When::Day => day * fair,
            When::Night => (1.0 - day) * fair,
            When::Wind => {
                let wind = outside.wind.clamp(0.0, 1.0);
                wind.sqrt() * (1.0 - (0.35 + 0.35 * wind) * gust(self.frame as f32 * DT))
            }
            When::Rain => outside.rain.clamp(0.0, 1.0).sqrt(),
        }
    }

    /// How often such a voice calls now, as a share of the ordinary.
    fn voice_rate(&self, when: When) -> f32 {
        let outside = &self.audio.outside;
        let fair = (1.0 - outside.bad()).powi(2);
        match when {
            When::Always => 1.0,
            When::Day => self.hour.map_or(1.0, song) * fair,
            When::Night => self.hour.map_or(0.0, |h| 1.0 - day(h)) * fair,
            When::Wind => outside.wind.clamp(0.0, 1.0),
            When::Rain => outside.rain.clamp(0.0, 1.0),
        }
    }

    /// Everything that plays by itself, once a step, after the game's own code.
    pub(crate) fn sound_around(&mut self) {
        let inside = self.audio.outside.indoors.clamp(0.0, 1.0);
        self.sounds.indoors += (inside - self.sounds.indoors).clamp(-DT / DOOR, DT / DOOR);
        self.make_beds();
        self.follow_music();
        if !self.paused {
            self.sound_steps();
            self.call();
        }
    }

    fn make_beds(&mut self) {
        // what plays at the start has been playing all along
        let most = if self.frame <= 1 { 1.0 } else { DT / FADE };
        let mut beds = std::mem::take(&mut self.sounds.around.beds);
        for bed in &self.audio.beds {
            if !beds.iter().any(|(name, _)| *name == bed.sound) {
                match self.sounds.known.get_mut(&bed.sound) {
                    Some(sound) => sound.group = Group::Ambience,
                    None => {
                        if self.frame <= 1 {
                            eprintln!("no sound named {}", bed.sound);
                        }
                        continue;
                    }
                }
                beds.push((bed.sound.clone(), 0.0));
            }
        }
        for (name, level) in &mut beds {
            // of two beds with one sound the louder; one that has been taken away fades out
            let asked = self.audio.beds.iter().filter(|b| b.sound == *name);
            let to = asked.map(|b| self.bed_level(b.when) * b.volume).fold(0.0, f32::max);
            *level += (to - *level).clamp(-most, most);
        }
        beds.retain(|(name, level)| *level > 0.0 || self.audio.beds.iter().any(|b| b.sound == *name));
        self.sounds.around.beds = beds;
    }

    fn call(&mut self) {
        let now = self.frame;
        let mut singers = std::mem::take(&mut self.sounds.around.singers);
        for kind in 0..self.audio.voices.len() {
            let voices = &self.audio.voices[kind];
            let share = self.voice_rate(voices.when) * DT / voices.every.max(DT);
            let seed = now.wrapping_mul(64).wrapping_add(kind as u64);
            if singers.len() >= SINGERS || chance(seed, 1) >= share {
                continue;
            }
            let ear = self.camera().0;
            let near: Vec<Vec3> =
                voices.places.iter().copied().filter(|p| (NEAREST..FARTHEST).contains(&p.distance(ear))).collect();
            if near.is_empty() {
                continue;
            }
            let at = near[(chance(seed, 2) * near.len() as f32) as usize % near.len()];
            let left = 1 + (chance(seed, 3) * 4.0) as u32;
            let (sound, volume) = (voices.sound.clone(), voices.volume * (0.6 + 0.4 * chance(seed, 4)));
            match self.sounds.known.get_mut(&sound) {
                Some(known) => known.group = Group::Ambience,
                None => continue,
            }
            singers.push(Singer { sound, at, volume, left, next: now });
        }
        for singer in singers.iter_mut().filter(|s| s.next <= now) {
            self.play_varied(&singer.sound, singer.at, singer.volume);
            singer.left -= 1;
            let known = &self.sounds.known[&singer.sound];
            let seconds = known.last.and_then(|file| length(&known.files[file])).unwrap_or(UNREAD);
            // a slower take lasts longer
            singer.next = now + frames(seconds * 1.1 + 0.6 + 2.5 * chance(now, singer.left as u64 + 5));
        }
        singers.retain(|s| s.left > 0);
        self.sounds.around.singers = singers;
    }

    fn follow_music(&mut self) {
        let now = self.frame;
        let music = self.audio.music.clone();
        let around = &mut self.sounds.around;
        let asked = music.as_ref().map(|m| m.sound.clone());
        if around.asked != asked {
            around.next = now + frames(music.as_ref().map_or(0.0, |m| m.first));
            around.asked = asked;
            if let Some(piece) = &mut around.piece {
                piece.ending = true;
            }
        }
        if let Some(piece) = &mut around.piece {
            let fade = music.as_ref().map_or(3.0, |m| m.fade).max(DT);
            if let Some(m) = music.as_ref().filter(|_| !piece.ending) {
                piece.volume = m.volume;
            }
            let gone = (now - piece.began) as f32 * DT;
            let to = if piece.ending || gone > piece.seconds - fade { 0.0 } else { 1.0 };
            piece.level += (to - piece.level).clamp(-DT / fade, DT / fade);
            if gone >= piece.seconds || piece.ending && piece.level <= 0.0 {
                let wait = match &music {
                    Some(m) if !piece.ending => {
                        m.pause[0] + (m.pause[1] - m.pause[0]).max(0.0) * chance(piece.number as u64, 6)
                    }
                    _ => 0.0,
                };
                around.next = around.next.max(now + frames(wait));
                around.piece = None;
            }
            return;
        }
        let Some(music) = music.filter(|_| now >= around.next) else { return };
        let Some(sound) = self.sounds.known.get_mut(&music.sound) else {
            // said once: it is not asked for again
            eprintln!("no sound named {}", music.sound);
            self.audio.music = None;
            return;
        };
        sound.group = Group::Music;
        let Some(file) = sound.another() else { return };
        let seconds = length(&sound.files[file]).unwrap_or(UNREAD);
        around.pieces += 1;
        around.piece = Some(Piece {
            sound: music.sound,
            file,
            number: around.pieces,
            began: now,
            seconds,
            level: 0.0,
            volume: music.volume,
            ending: false,
        });
    }

    /// The music's volume as it is heard now.
    pub(crate) fn music_volume(&self) -> f32 {
        self.sounds.around.piece.as_ref().map_or(0.0, |p| p.level * p.volume * self.share(Group::Music))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Input, run_script};

    fn world(sounds: &[&str]) -> World {
        let mut world = World::new();
        sounds.iter().for_each(|name| world.add_sound(name, ["a.wav", "b.wav", "c.wav"]));
        world
    }

    fn after(world: &mut World, seconds: f32) {
        (0..frames(seconds)).for_each(|_| world.step(&Input::default()));
    }

    #[test]
    fn day_goes_over_into_night_and_walls_and_rain_quieten_it() {
        let mut w = world(&["day", "night", "rain"]);
        w.hour = Some(12.0);
        w.audio.beds =
            vec![Bed::new("day", When::Day, 0.4), Bed::new("night", When::Night, 0.5), Bed::new("rain", When::Rain, 0.8)];
        let now = |w: &World| ["day", "night", "rain"].map(|n| w.value(&format!("loop.{n}")).unwrap());
        w.step(&Input::default());
        assert_eq!(now(&w), [0.4, 0.0, 0.0], "from the first step");
        w.hour = Some(23.0);
        after(&mut w, 1.0);
        let [day, night, _] = now(&w);
        assert!(day > 0.1 && night > 0.1, "both at once on the way: {day} {night}");
        after(&mut w, 3.0);
        assert_eq!(now(&w), [0.0, 0.5, 0.0]);
        w.audio.outside.rain = 1.0;
        after(&mut w, 5.0);
        let [_, night, rain] = now(&w);
        assert!((night - 0.15).abs() < 0.001 && (rain - 0.8).abs() < 0.001, "{night} {rain}");
        assert_eq!(w.through(Group::Ambience), 1.0);
        w.audio.outside.indoors = 1.0;
        after(&mut w, 1.0);
        assert!((now(&w)[2] - 0.8 * 0.35).abs() < 0.001 && w.through(Group::Ambience) == 0.25);
        assert_eq!(w.through(Group::Effects), 1.0, "steps in the room are clear");
        w.audio.beds.clear();
        after(&mut w, 5.0);
        assert_eq!(now(&w), [0.0; 3]);
    }

    #[test]
    fn wind_goes_up_and_down_and_a_gale_is_louder_than_a_breeze() {
        let range = |wind: f32| {
            let mut w = world(&["wind"]);
            w.audio.beds = vec![Bed::new("wind", When::Wind, 1.0)];
            w.audio.outside.wind = wind;
            let mut heard = Vec::new();
            for _ in 0..3600 {
                w.step(&Input::default());
                heard.push(w.value("loop.wind").unwrap());
            }
            let jump = heard.windows(2).map(|p| (p[1] - p[0]).abs()).fold(0.0, f32::max);
            assert!(jump < 0.01, "{jump} in a frame");
            (heard.iter().copied().fold(1.0, f32::min), heard.iter().copied().fold(0.0, f32::max))
        };
        let (breeze, gale) = (range(0.2), range(0.9));
        assert!(gale.1 - gale.0 > 0.35 && breeze.1 - breeze.0 > 0.1 && gale.1 > breeze.1 + 0.2, "{breeze:?} {gale:?}");
        assert_eq!(range(0.0), (0.0, 0.0));
    }

    #[test]
    fn birds_sing_most_at_dawn_and_not_in_rain_and_owls_only_at_night() {
        let calls = |hour: f32, rain: f32| {
            let mut w = world(&["bird", "owl"]);
            w.hour = Some(hour);
            w.audio.outside.rain = rain;
            let places: Vec<Vec3> = (0..40).map(|k| Vec3::new(k as f32 * 5.0 - 100.0, 6.0, 20.0)).collect();
            for (sound, when, every) in [("bird", When::Day, 8.0), ("owl", When::Night, 30.0)] {
                w.audio.voices.push(Voices { sound: sound.into(), places: places.clone(), when, every, volume: 1.0 });
            }
            after(&mut w, 600.0);
            let heard = std::mem::take(&mut w.sounds.new);
            assert!(heard.iter().all(|h| (NEAREST..FARTHEST).contains(&h.distance)));
            let from = |side: f32| heard.iter().any(|h| h.pan * side > 0.3);
            assert!(heard.len() < 20 || from(-1.0) && from(1.0), "all about");
            ["bird", "owl"].map(|n| w.value(&format!("heard.{n}")).unwrap())
        };
        let [dawn, noon, night, wet] = [calls(5.6, 0.0), calls(13.0, 0.0), calls(0.0, 0.0), calls(5.6, 1.0)];
        println!("dawn {dawn:?} noon {noon:?} night {night:?} rain {wet:?}");
        assert!(dawn[0] > noon[0] * 2.0 && noon[0] > 10.0 && night[0] == 0.0 && wet == [0.0, 0.0]);
        assert!(night[1] >= 10.0 && noon[1] == 0.0);
    }

    #[test]
    fn music_comes_and_goes_with_long_pauses() {
        // real files: how long a piece is, is read from it
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/valley/assets/sounds");
        let mut w = World::new();
        w.add_sound("tune", ["wind.wav", "rain.wav"].map(|f| folder.join(f)));
        w.audio.music = Some(Music { first: 2.0, pause: [10.0, 20.0], fade: 1.0, ..Music::new("tune", 0.5) });
        let (mut on, mut starts, mut files, mut quiet) = (false, Vec::new(), Vec::new(), 0);
        for frame in 0..7200 {
            w.step(&Input::default());
            let volume = w.value("loop.tune").unwrap();
            assert!(volume <= 0.5);
            let playing = w.sounds.around.piece.is_some();
            if playing && !on {
                assert!(volume < 0.02, "fades in");
                starts.push(frame);
                files.push(w.sounds.around.piece.as_ref().unwrap().file);
            } else if !playing && on {
                quiet += 1;
            }
            on = playing;
        }
        assert!(starts[0] == 119 && starts.len() >= 4 && quiet >= 3, "{starts:?}");
        assert!(files.windows(2).all(|p| p[0] != p[1]), "{files:?}");
        for (pair, file) in starts.windows(2).zip(&files) {
            let pause = (pair[1] - pair[0]) as f32 * DT - [12.0, 8.0][*file];
            assert!((9.9..20.2).contains(&pause), "{pause}");
        }
        // the menu's slider, and the game wanting none
        while w.value("loop.tune") != Some(0.5) {
            w.step(&Input::default());
        }
        w.audio.volumes.music = 0.4;
        assert!((w.value("loop.tune").unwrap() - 0.2).abs() < 1e-5);
        w.audio.music = None;
        after(&mut w, 1.5);
        let half = w.value("loop.tune").unwrap();
        assert!(half > 0.05 && half < 0.15, "{half}");
        after(&mut w, 2.0);
        assert!(w.sounds.around.piece.is_none());
    }

    /// The same walk with every sound on and with none comes to the same state.
    #[test]
    fn nothing_that_plays_by_itself_changes_the_state() {
        let state = |loud: bool, volume: f32| {
            let mut w = world(&["bird", "wind", "step", "tune", "bite"]);
            w.set_terrain(crate::Terrain::from_fn(32, 2.0, |x, _| (x * 0.2).sin()));
            w.add_player(Vec3::ZERO, 0.0);
            w.hour = Some(6.0);
            let mut cues = super::super::Cues::new([(0.5, "bite")]).round();
            w.on_step(move |w| {
                let t = w.frame as f32 * DT % 1.0;
                w.report("t", t);
                if loud {
                    cues.reach(w, t, Vec3::ZERO, 1.0);
                }
            });
            if loud {
                w.audio.volumes.all = volume;
                w.audio.beds = vec![Bed::new("wind", When::Wind, 1.0)];
                w.audio.music = Some(Music { first: 1.0, ..Music::new("tune", 1.0) });
                let (sound, places) = ("bird".into(), vec![Vec3::Y * 20.0]);
                w.audio.voices = vec![Voices { sound, places, when: When::Day, every: 1.0, volume: 1.0 }];
                w.audio.footsteps = Some(super::super::Footsteps::new(|_, _| super::super::Underfoot::outdoors("step")));
            }
            let input = Input { forward: 1.0, run: true, ..Default::default() };
            (0..900).for_each(|_| w.step(&input));
            let heard = ["bird", "step", "tune", "bite"].map(|n| w.value(&format!("heard.{n}")).unwrap());
            assert_eq!(heard.map(|h| h > 0.0), [loud; 4], "{heard:?}");
            w.fingerprint()
        };
        assert_eq!(state(false, 1.0), state(true, 1.0));
        assert_eq!(state(true, 0.3), state(true, 1.0));
    }

    #[test]
    fn a_script_reads_it_all() {
        let mut w = world(&["wind", "tune"]);
        w.audio.beds = vec![Bed::new("wind", When::Always, 0.5)];
        w.audio.music = Some(Music { first: 0.0, fade: 0.5, ..Music::new("tune", 0.6) });
        let script = "wait 60\nexpect loop.wind 0.5\nexpect loop.tune 0.6\nexpect heard.tune 1\nlisten";
        assert_eq!(run_script(w, script), 0);
    }
}
