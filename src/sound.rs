//! Sounds by name. What a world plays is written down, so a script can read it without ears; the
//! window plays it. No script opens an audio device, and no file is opened until a window plays it, but
//! for a look at how long a piece of music or a bird's call is.
//! What plays by itself is in `sound/`: steps, moments of an animation, beds, voices and music.

mod around;
mod cues;
mod mix;
mod steps;

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::Duration;

use rapier3d::glamx::Vec3;
use rodio::source::{ChannelVolume, from_iter};
use rodio::{ChannelCount, Decoder, DeviceSinkBuilder, MixerDeviceSink, SampleRate, Source};

use crate::{DT, World};
use crate::under::Dull;
use crate::world::Print;

use around::Around;
pub use around::{Bed, Music, Voices, When};
pub use cues::Cues;
pub use mix::{Audio, Group, Outside, Volumes};
pub use steps::{Footsteps, Underfoot};
use steps::Tread;

/// Samples a second of a sound the engine makes itself (`add_synth`).
pub(crate) const RATE: u32 = 44100;

/// Nearer the camera than this a sound is at its full volume; farther, it falls as one over distance.
const NEAR: f32 = 5.0;

#[derive(Default)]
pub(crate) struct Sounds {
    pub(crate) known: BTreeMap<String, Sound>,
    /// Played and not yet taken, by a script's `listen` or by the window.
    pub(crate) new: Vec<Heard>,
    /// Where each loop comes from (none is all around) and how loud it is there.
    pub(crate) loops: BTreeMap<String, (Option<Vec3>, f32)>,
    /// All that has been played, in order, for the fingerprint.
    all: Print,
    /// Everybody's feet, by name.
    treads: BTreeMap<String, Tread>,
    pub(crate) around: Around,
    /// How far indoors the listener is, eased.
    indoors: f32,
    /// How much faster than made each loop goes round, when not as it is.
    pitches: BTreeMap<String, f32>,
}

impl Sounds {
    /// The bytes of the sounds that are held: those the engine made. A file is read as it is played.
    pub(crate) fn held(&self) -> usize {
        self.known.values().filter_map(|s| s.made.as_ref()).map(|m| size_of_val(&**m)).sum()
    }

    /// What has been played, and the loops that are on.
    pub(crate) fn print(&self, print: &mut Print) {
        print.add(self.all.value());
        for (name, &(at, volume)) in self.loops.iter().filter(|(_, l)| l.1 > 0.0) {
            print.text(name);
            print.floats(&at.map_or([0.0; 3], |a| a.to_array()));
            print.floats(&[at.is_some() as u8 as f32, volume]);
            if let Some(&pitch) = self.pitches.get(name) {
                print.floats(&[pitch]);
            }
        }
    }
}

/// A made sound as it is held, in the 16 bits a recording has: half of what it is made in.
pub(crate) type Samples = Arc<[i16]>;

pub(crate) fn held_small(samples: &[f32]) -> Samples {
    samples.iter().map(|v| (v.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16).collect()
}

pub(crate) struct Sound {
    files: Vec<PathBuf>,
    /// One the engine made, in place of files.
    made: Option<Samples>,
    pub(crate) played: usize,
    /// The file played last.
    last: Option<usize>,
    group: Group,
}

impl Sound {
    /// Take one of the files as chance has it, but not the one before; none if there are no files.
    fn another(&mut self) -> Option<usize> {
        let count = self.files.len().max(self.made.is_some() as usize);
        let any = |of: usize| (chance(self.played as u64, count as u64) * of as f32) as usize % of.max(1);
        let file = match self.last {
            Some(last) if count > 1 => (last + 1 + any(count - 1)) % count,
            _ => any(count),
        };
        self.played += 1;
        self.last = Some(file).filter(|_| count > 0);
        self.last
    }
}

/// 0 to 1, by chance but always the same for the same two numbers.
fn chance(a: u64, b: u64) -> f32 {
    let mut v = a.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ b.wrapping_add(1).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    v = (v ^ (v >> 30)).wrapping_mul(0x94d0_49bb_1331_11eb);
    v = (v ^ (v >> 27)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    ((v ^ (v >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

/// How many seconds a file plays, if it can be read.
fn length(file: &Path) -> Option<f32> {
    let clip = Decoder::try_from(File::open(file).ok()?).ok()?;
    clip.total_duration().map(|d| d.as_secs_f32())
}

/// One sound as it reached the camera.
pub(crate) struct Heard {
    pub(crate) frame: u64,
    pub(crate) name: String,
    file: usize,
    pub(crate) distance: f32,
    pub(crate) volume: f32,
    /// -1 is hard left, 1 hard right.
    pub(crate) pan: f32,
    /// How much faster than recorded, and so higher.
    pitch: f32,
    /// Not anywhere, as a menu's click, and so the same under water.
    nowhere: bool,
}

impl World {
    /// Name a sound. Several files give variety: each play takes the next one.
    pub fn add_sound(&mut self, name: &str, files: impl IntoIterator<Item = impl Into<PathBuf>>) {
        let files = files.into_iter().map(Into::into).collect();
        self.sounds.known.insert(name.into(), Sound { files, made: None, played: 0, last: None, group: Group::Effects });
    }

    /// Name a sound made by the game or the engine rather than recorded: mono samples of -1 to 1 at
    /// 44100 a second. It is played and looped as any other, and `set_pitch` bends its loop.
    pub fn add_synth(&mut self, name: &str, samples: impl Into<Arc<[f32]>>) {
        self.add_made(name, held_small(&samples.into()));
    }

    /// The same of one that several names share.
    pub(crate) fn add_made(&mut self, name: &str, samples: Samples) {
        let made = Some(samples);
        self.sounds.known.insert(name.into(), Sound { files: Vec::new(), made, played: 0, last: None, group: Group::Effects });
    }

    /// Whether there is a sound by this name.
    pub fn has_sound(&self, name: &str) -> bool {
        self.sounds.known.contains_key(name)
    }

    /// The same sound under a second name, so that two of it can be heard at once. False without it.
    pub fn copy_sound(&mut self, name: &str, other: &str) -> bool {
        let Some(sound) = self.sounds.known.get(name) else { return false };
        let copy = Sound { files: sound.files.clone(), made: sound.made.clone(), played: 0, last: None, group: sound.group };
        self.sounds.known.insert(other.into(), copy);
        true
    }

    /// How fast the loop of a made sound goes round, and so how high it is: 1 as it was made.
    /// A script reads it as `pitch.name`. Recorded loops are left as they are.
    pub fn set_pitch(&mut self, name: &str, pitch: f32) {
        if pitch == 1.0 {
            self.sounds.pitches.remove(name);
        } else {
            self.sounds.pitches.insert(name.into(), pitch);
        }
    }

    pub(crate) fn pitch(&self, name: &str) -> Option<f32> {
        self.sounds.known.get(name)?;
        Some(self.sounds.pitches.get(name).copied().unwrap_or(1.0))
    }

    /// Play a sound once at a place, or `None` for one that is not anywhere, as a menu's click;
    /// `volume` is 0 to 1.
    pub fn play(&mut self, name: &str, at: impl Into<Option<Vec3>>, volume: f32) {
        let at = at.into();
        let frame = self.frame;
        let Some(sound) = self.sounds.known.get_mut(name) else {
            return eprintln!("no sound named {name}");
        };
        let file = sound.played % sound.files.len().max(1);
        sound.played += 1;
        sound.last = Some(file);
        // as asked for, not as heard: a script's camera changes what is heard
        let all = &mut self.sounds.all;
        all.text(name);
        all.add(frame);
        all.floats(&at.map_or([0.0; 3], |a| a.to_array()));
        all.floats(&[at.is_some() as u8 as f32, volume]);
        self.sound_out(name, file, at, volume, 1.0);
    }

    /// Play a sound that is heard over and over, as a step or an axe: one of its files as chance has
    /// it but never the same twice running, a little higher or lower and louder or softer each time.
    /// It is not in a script's `state=`, as `play` is.
    pub fn play_varied(&mut self, name: &str, at: impl Into<Option<Vec3>>, volume: f32) {
        let Some(sound) = self.sounds.known.get_mut(name) else {
            return eprintln!("no sound named {name}");
        };
        let Some(file) = sound.another() else { return };
        let either = |what| chance(sound.played as u64, what) * 2.0 - 1.0;
        let (pitch, louder) = (1.0 + 0.07 * either(100), 1.0 + 0.15 * either(101));
        self.sound_out(name, file, at.into(), volume * louder, pitch);
    }

    /// Put a sound among those to be heard, as it reaches the camera.
    fn sound_out(&mut self, name: &str, file: usize, at: Option<Vec3>, volume: f32, pitch: f32) {
        let volume = volume * self.share(self.sounds.known[name].group);
        let (distance, volume, pan) = if at.is_some() { self.hearing(at, volume) } else { (0.0, volume, 0.0) };
        let (frame, name, nowhere) = (self.frame, name.into(), at.is_none());
        self.sounds.new.push(Heard { frame, name, file, distance, volume, pan, pitch, nowhere });
    }

    /// Every loop there is, the game's and the beds: its name, and the distance, volume and pan at which it is
    /// heard now.
    pub(crate) fn loops_heard(&self) -> impl Iterator<Item = (&str, f32, f32, f32)> {
        let own = &self.sounds.loops;
        let beds = self.sounds.around.beds.iter().filter(|(name, _)| !own.contains_key(name));
        let all = own.iter().map(|(name, &(at, volume))| (name, at, volume)).chain(beds.map(|(n, v)| (n, None, *v)));
        all.map(|(name, at, volume)| {
            let (distance, volume, pan) = self.hearing(at, volume * self.share(self.sounds.known[name].group));
            (name.as_str(), distance, volume, pan)
        })
    }

    /// The volume at which a loop, a bed or the music of this name is heard now; none for no such sound.
    pub(crate) fn loop_volume(&self, name: &str) -> Option<f32> {
        self.sounds.known.get(name)?;
        let music = self.sounds.around.piece.as_ref().filter(|p| p.sound == name).map(|_| self.music_volume());
        let going = || self.loops_heard().find(|l| l.0 == name).map(|l| l.2);
        Some(music.or_else(going).unwrap_or(0.0))
    }

    /// Keep a sound going round at this loudness, its files one after another. Call it again to
    /// move it or change it; volume 0 silences it.
    pub fn set_loop(&mut self, name: &str, at: Option<Vec3>, volume: f32) {
        if !self.sounds.known.contains_key(name) {
            return eprintln!("no sound named {name}");
        }
        self.sounds.loops.insert(name.into(), (at, volume));
    }

    /// Distance from the camera, the volume that reaches it, less through water, and how far to the
    /// right it comes from.
    pub(crate) fn hearing(&self, at: Option<Vec3>, volume: f32) -> (f32, f32, f32) {
        let volume = volume * self.dulled(at);
        let Some(at) = at else { return (0.0, volume, 0.0) };
        let (eye, target) = self.camera();
        let right = (target - eye).cross(Vec3::Y).normalize_or_zero();
        let to = at - eye;
        let distance = to.length();
        (distance, volume * NEAR / distance.max(NEAR), to.normalize_or_zero().dot(right))
    }
}

/// The volume for the left and the right ear.
fn ears(volume: f32, pan: f32) -> [f32; 2] {
    [volume * (1.0 - pan).min(1.0), volume * (1.0 + pan).min(1.0)]
}

fn open(file: &Path) -> Option<Decoder<BufReader<File>>> {
    let clip = File::open(file).map_err(|e| e.to_string());
    clip.and_then(|f| Decoder::try_from(f).map_err(|e| e.to_string()))
        .map_err(|e| eprintln!("cannot play {}: {e}", file.display()))
        .ok()
}

/// The files one after another, then round again without end.
fn round_and_round(files: &[PathBuf]) -> impl Source + Send + use<> {
    let clips: Vec<_> = files.iter().filter_map(|f| open(f)).collect();
    from_iter(clips).repeat_infinite()
}

/// A made sound as it is played: once, or round and round, at a pitch that may change as it goes.
struct Made {
    samples: Samples,
    at: f64,
    pitch: Arc<AtomicU32>,
    round: bool,
}

impl Iterator for Made {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let (i, n) = (self.at as usize, self.samples.len());
        if i >= n {
            return None;
        }
        let sample = |i: usize| self.samples[i] as f32 / i16::MAX as f32;
        let next = if i + 1 < n { sample(i + 1) } else if self.round { sample(0) } else { 0.0 };
        let value = sample(i) + (next - sample(i)) * self.at.fract() as f32;
        self.at += f32::from_bits(self.pitch.load(Relaxed)) as f64;
        if self.round {
            self.at %= n as f64;
        }
        Some(value)
    }
}

impl Source for Made {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::MIN
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(RATE).expect("not nothing")
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// The speakers, for the window.
pub(crate) struct Output {
    device: MixerDeviceSink,
    /// Over everything: a check run is silent.
    volume: f32,
    /// The loops that have been started, the volume of each of their ears and their pitch.
    loops: BTreeMap<String, (Arc<[AtomicU32; 2]>, Arc<AtomicU32>)>,
    /// How much of each new sample gets through to an ear that may be under water, and of the ambience
    /// to one that may be indoors as well.
    clear: [Arc<AtomicU32>; 2],
    /// The music that is on: which piece, and its volume, below zero to stop it.
    music: Option<(u32, Arc<AtomicU32>)>,
}

impl Output {
    /// None if there is nothing to play on; the game then carries on without sound.
    pub(crate) fn open(volume: f32) -> Option<Output> {
        let mut device = DeviceSinkBuilder::open_default_sink().ok()?;
        device.log_on_drop(false);
        Some(Output { device, volume, loops: BTreeMap::new(), clear: [shared(1.0), shared(1.0)], music: None })
    }

    /// Start what has been played since the last call, and keep the loops as the world has them.
    pub(crate) fn update(&mut self, world: &World, heard: &[Heard]) {
        for (shared, group) in self.clear.iter().zip([Group::Effects, Group::Ambience]) {
            shared.store(world.through(group).to_bits(), Relaxed);
        }
        let clear = &self.clear;
        let through = |name: &str| {
            let shared = clear[(world.sounds.known[name].group == Group::Ambience) as usize].clone();
            move || f32::from_bits(shared.load(Relaxed))
        };
        for h in heard {
            let known = &world.sounds.known[&h.name];
            let clip: Box<dyn Source + Send> = match &known.made {
                Some(made) => Box::new(Made { samples: made.clone(), at: 0.0, pitch: shared(h.pitch), round: false }),
                None => match known.files.get(h.file).and_then(|f| open(f)) {
                    Some(clip) => Box::new(clip.speed(h.pitch)),
                    None => continue,
                },
            };
            let sound = ChannelVolume::new(clip, ears(h.volume * self.volume, h.pan).to_vec());
            if h.nowhere {
                self.device.mixer().add(sound);
            } else {
                self.device.mixer().add(Dull::new(sound, through(&h.name)));
            }
        }
        // a bed that has been taken away is not among those heard
        self.loops.values().flat_map(|(gains, _)| gains.iter()).for_each(|gain| gain.store(0, Relaxed));
        for (name, _, volume, pan) in world.loops_heard() {
            // no file is opened before it is heard
            if volume <= 0.0 && !self.loops.contains_key(name) {
                continue;
            }
            let (gains, pitch) = self.loops.entry(name.into()).or_insert_with(|| {
                let gains: Arc<[AtomicU32; 2]> = Arc::default();
                let (heard, pitch) = (gains.clone(), shared(1.0));
                let known = &world.sounds.known[name];
                let going: Box<dyn Source + Send> = match &known.made {
                    Some(made) => Box::new(Made { samples: made.clone(), at: 0.0, pitch: pitch.clone(), round: true }),
                    None => Box::new(round_and_round(&known.files)),
                };
                let going = ChannelVolume::new(going, vec![0.0; 2]).periodic_access(Duration::from_millis(20), move |going| {
                    for (ear, gain) in heard.iter().enumerate() {
                        going.set_volume(ear, f32::from_bits(gain.load(Relaxed)));
                    }
                });
                self.device.mixer().add(Dull::new(going, through(name)));
                (gains, pitch)
            });
            pitch.store(world.pitch(name).unwrap_or(1.0).to_bits(), Relaxed);
            for (gain, ear) in gains.iter().zip(ears(volume * self.volume, pan)) {
                gain.store(ear.to_bits(), Relaxed);
            }
        }
        self.play_music(world);
    }

    fn play_music(&mut self, world: &World) {
        let piece = world.sounds.around.piece.as_ref();
        if self.music.as_ref().map(|m| m.0) != piece.map(|p| p.number) {
            if let Some((_, gain)) = self.music.take() {
                gain.store((-1f32).to_bits(), Relaxed);
            }
            if let Some(piece) = piece {
                let gain = shared(0.0);
                if let Some(clip) = world.sounds.known[&piece.sound].files.get(piece.file).and_then(|f| open(f)) {
                    // a window that was minimised takes it up where it is
                    let gone = Duration::from_secs_f32((world.frame - piece.began) as f32 * DT);
                    let told = gain.clone();
                    // both ears as they were recorded
                    let clip = clip.skip_duration(gone).amplify(0.0).stoppable();
                    self.device.mixer().add(clip.periodic_access(Duration::from_millis(5), move |clip| {
                        match f32::from_bits(told.load(Relaxed)) {
                            stop if stop < 0.0 => clip.stop(),
                            volume => clip.inner_mut().set_factor(volume),
                        }
                    }));
                }
                self.music = Some((piece.number, gain));
            }
        }
        if let Some((_, gain)) = &self.music {
            gain.store((world.music_volume() * self.volume).to_bits(), Relaxed);
        }
    }
}

fn shared(value: f32) -> Arc<AtomicU32> {
    Arc::new(AtomicU32::new(value.to_bits()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_made_sound_goes_round_and_its_pitch_bends_it() {
        let wave = held_small(&(0..441).map(|i| (i as f32 / 441.0 * std::f32::consts::TAU).sin()).collect::<Vec<_>>());
        // how many times it rises through nothing in a tenth of a second
        let rises = |pitch: f32, round: bool| {
            let samples: Vec<f32> = Made { samples: wave.clone(), at: 0.0, pitch: shared(pitch), round }.take(4410).collect();
            (samples.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count(), samples.len())
        };
        assert_eq!((rises(1.0, true).0, rises(2.0, true).0), (9, 19));
        assert_eq!(rises(1.0, false).1, 441);
    }

    #[test]
    fn what_is_played_is_written_down() {
        // with no player the camera is at (0, 4, -8) and looks along +Z, so -X is on its right
        let mut world = World::new();
        world.add_sound("knock", ["a.wav", "b.wav"]);
        world.play("knock", Vec3::new(0.0, 4.0, -6.0), 0.8);
        world.play("knock", Vec3::new(20.0, 4.0, -8.0), 1.0);
        world.play("knock", Vec3::new(0.0, 4.0, -6.0), 0.8);
        world.play("nothing", Vec3::ZERO, 1.0);
        let heard = &world.sounds.new;
        assert_eq!(heard.iter().map(|h| h.file).collect::<Vec<_>>(), [0, 1, 0]);
        assert!((heard[0].distance - 2.0).abs() < 1e-4 && heard[0].volume == 0.8 && heard[0].pan.abs() < 1e-4);
        assert!((heard[1].distance - 20.0).abs() < 1e-4 && (heard[1].volume - 0.25).abs() < 1e-4);
        assert!(heard[1].pan < -0.8, "a sound on the left has pan {}", heard[1].pan);
        assert_eq!(world.value("heard.knock"), Some(3.0));
        assert_eq!(world.value("heard.nothing"), None, "a mistyped name is not a count of zero");
        world.play("knock", None, 0.6);
        let click = world.sounds.new.last().expect("played");
        assert_eq!((click.distance, click.volume, click.pan), (0.0, 0.6, 0.0));

        assert_eq!(world.value("loop.knock"), Some(0.0));
        world.set_loop("knock", None, 0.3);
        assert_eq!(world.value("loop.knock"), Some(0.3));
        assert_eq!(ears(0.5, 0.0), [0.5, 0.5]);
        assert_eq!(ears(0.5, 1.0), [0.0, 0.5]);
    }

    #[test]
    fn a_varied_sound_is_never_the_same_twice_running() {
        let mut world = World::new();
        world.add_sound("step", ["a.wav", "b.wav", "c.wav", "d.wav"]);
        world.add_sound("one", ["a.wav"]);
        for _ in 0..200 {
            world.play_varied("step", None, 0.5);
            world.play_varied("one", None, 0.5);
        }
        let of = |name: &str| world.sounds.new.iter().filter(|h| h.name == name).collect::<Vec<_>>();
        let steps = of("step");
        assert!(steps.windows(2).all(|p| p[0].file != p[1].file && p[0].pitch != p[1].pitch));
        for file in 0..4 {
            let share = steps.iter().filter(|h| h.file == file).count();
            assert!((30..=70).contains(&share), "file {file} {share} times in 200");
        }
        for h in steps.iter().chain(&of("one")) {
            assert!((0.93..=1.07).contains(&h.pitch) && (0.42..=0.58).contains(&h.volume), "{} {}", h.pitch, h.volume);
        }
    }

    #[test]
    fn each_group_has_its_volume() {
        let mut world = World::new();
        for (name, group) in [("knock", Group::Effects), ("river", Group::Ambience)] {
            world.add_sound(name, ["a.wav"]);
            world.set_group(name, group);
        }
        world.set_loop("river", None, 0.8);
        world.audio.volumes = Volumes { all: 0.5, effects: 0.5, ambience: 0.25, music: 1.0 };
        world.play("knock", None, 1.0);
        assert_eq!(world.sounds.new[0].volume, 0.25);
        assert_eq!(world.value("loop.river"), Some(0.1));
        assert_eq!(world.audio.volumes.of(Group::Music), 0.5);
        // under water the ambience is dulled as all else is, and music only softer
        world.set_terrain(crate::Terrain::from_fn(16, 2.0, |_, _| -8.0));
        world.add_water(0.0, 16.0);
        world.camera.fixed = Some((Vec3::NEG_Y * 2.0, Vec3::new(0.0, -2.0, 1.0)));
        let groups = [Group::Effects, Group::Ambience, Group::Music];
        assert_eq!(groups.map(|g| world.through(g) < 0.1), [true, true, false]);
        assert_eq!(world.share(Group::Music), 0.25);
    }

    #[test]
    fn a_loop_goes_round_all_its_files() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/valley/assets/sounds");
        let files = [folder.join("step_grass.wav"), folder.join("step_wood.wav")];
        let once: Vec<_> = files.iter().flat_map(|f| open(f).expect("a clip that reads")).collect();
        let thrice: Vec<_> = round_and_round(&files).take(once.len() * 3).collect();
        assert!(once.len() > 1000 && thrice == once.repeat(3), "{} samples, then {}", once.len(), thrice.len());
    }

    #[test]
    #[ignore = "needs an audio device; plays at zero volume: cargo test --release -- --ignored"]
    fn the_output_opens_and_plays() {
        let clip = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/valley/assets/sounds/step_grass.wav");
        let mut output = Output::open(0.0).expect("an audio device");
        let mut world = World::new();
        world.add_sound("step", [clip.clone()]);
        world.play("step", Vec3::ZERO, 1.0);
        world.set_loop("step", Some(Vec3::ZERO), 1.0);
        world.play_varied("step", Vec3::ZERO, 1.0);
        world.add_sound("tune", [clip.clone()]);
        world.audio.music = Some(Music { first: 0.0, ..Music::new("tune", 1.0) });
        world.step(&crate::Input::default());
        let heard = std::mem::take(&mut world.sounds.new);
        output.update(&world, &heard);
        assert!(output.music.is_some() && output.loops.contains_key("step"));
        world.sounds.around.piece = None;
        output.update(&world, &[]);
        assert!(output.music.is_none());

        // the device takes samples: a clip of a quarter of a second is used up within two
        let player = rodio::Player::connect_new(output.device.mixer());
        player.set_volume(0.0);
        player.append(open(&clip).expect("a clip that reads"));
        std::thread::sleep(Duration::from_secs(2));
        assert!(player.empty(), "the device took nothing");
    }
}
