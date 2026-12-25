//! Sounds by name. What a world plays is written down, so a script can read it without ears; the
//! window plays it. No file is opened until a window plays it, and no script opens an audio device.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::Duration;

use rapier3d::glamx::Vec3;
use rodio::source::{ChannelVolume, from_iter};
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Source};

use crate::World;
use crate::under::Dull;
use crate::world::Print;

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
}

impl Sounds {
    /// What has been played, and the loops that are on.
    pub(crate) fn print(&self, print: &mut Print) {
        print.add(self.all.value());
        for (name, &(at, volume)) in self.loops.iter().filter(|(_, l)| l.1 > 0.0) {
            print.text(name);
            print.floats(&at.map_or([0.0; 3], |a| a.to_array()));
            print.floats(&[at.is_some() as u8 as f32, volume]);
        }
    }
}

pub(crate) struct Sound {
    files: Vec<PathBuf>,
    pub(crate) played: usize,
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
    /// Not anywhere, as a menu's click, and so the same under water.
    nowhere: bool,
}

impl World {
    /// Name a sound. Several files give variety: each play takes the next one.
    pub fn add_sound(&mut self, name: &str, files: impl IntoIterator<Item = impl Into<PathBuf>>) {
        let files = files.into_iter().map(Into::into).collect();
        self.sounds.known.insert(name.into(), Sound { files, played: 0 });
    }

    /// Play a sound once at a place, or `None` for one that is not anywhere, as a menu's click;
    /// `volume` is 0 to 1.
    pub fn play(&mut self, name: &str, at: impl Into<Option<Vec3>>, volume: f32) {
        let (at, asked) = (at.into(), volume);
        let (distance, volume, pan) = if at.is_some() { self.hearing(at, volume) } else { (0.0, volume, 0.0) };
        let frame = self.frame;
        let Some(sound) = self.sounds.known.get_mut(name) else {
            return eprintln!("no sound named {name}");
        };
        let file = sound.played % sound.files.len().max(1);
        sound.played += 1;
        // as asked for, not as heard: a script's camera changes what is heard
        let all = &mut self.sounds.all;
        all.text(name);
        all.add(frame);
        all.floats(&at.map_or([0.0; 3], |a| a.to_array()));
        all.floats(&[at.is_some() as u8 as f32, asked]);
        self.sounds.new.push(Heard { frame, name: name.into(), file, distance, volume, pan, nowhere: at.is_none() });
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

/// The speakers, for the window.
pub(crate) struct Output {
    device: MixerDeviceSink,
    /// Over everything: a check run is silent.
    volume: f32,
    /// The loops that have been started, and the volume of each of their ears.
    loops: BTreeMap<String, Arc<[AtomicU32; 2]>>,
    /// How much of each new sample gets through to an ear that may be under water.
    clear: Arc<AtomicU32>,
}

impl Output {
    /// None if there is nothing to play on; the game then carries on without sound.
    pub(crate) fn open(volume: f32) -> Option<Output> {
        let mut device = DeviceSinkBuilder::open_default_sink().ok()?;
        device.log_on_drop(false);
        Some(Output { device, volume, loops: BTreeMap::new(), clear: Arc::new(AtomicU32::new(1f32.to_bits())) })
    }

    /// Start what has been played since the last call, and keep the loops as the world has them.
    pub(crate) fn update(&mut self, world: &World, heard: &[Heard]) {
        self.clear.store(world.clear().to_bits(), Relaxed);
        let through = |shared: &Arc<AtomicU32>| {
            let shared = shared.clone();
            move || f32::from_bits(shared.load(Relaxed))
        };
        for h in heard {
            if let Some(clip) = world.sounds.known[&h.name].files.get(h.file).and_then(|f| open(f)) {
                let ears = ears(h.volume * self.volume, h.pan);
                let sound = ChannelVolume::new(clip, ears.to_vec());
                if h.nowhere {
                    self.device.mixer().add(sound);
                } else {
                    self.device.mixer().add(Dull::new(sound, through(&self.clear)));
                }
            }
        }
        for (name, &(at, volume)) in &world.sounds.loops {
            let (_, volume, pan) = world.hearing(at, volume);
            let gains = self.loops.entry(name.clone()).or_insert_with(|| {
                let gains: Arc<[AtomicU32; 2]> = Arc::default();
                let shared = gains.clone();
                let going = ChannelVolume::new(round_and_round(&world.sounds.known[name].files), vec![0.0; 2]);
                let going = going.periodic_access(Duration::from_millis(20), move |going| {
                    for (ear, gain) in shared.iter().enumerate() {
                        going.set_volume(ear, f32::from_bits(gain.load(Relaxed)));
                    }
                });
                self.device.mixer().add(Dull::new(going, through(&self.clear)));
                gains
            });
            for (gain, ear) in gains.iter().zip(ears(volume * self.volume, pan)) {
                gain.store(ear.to_bits(), Relaxed);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let heard = std::mem::take(&mut world.sounds.new);
        output.update(&world, &heard);

        // the device takes samples: a clip of a quarter of a second is used up within two
        let player = rodio::Player::connect_new(output.device.mixer());
        player.set_volume(0.0);
        player.append(open(&clip).expect("a clip that reads"));
        std::thread::sleep(Duration::from_secs(2));
        assert!(player.empty(), "the device took nothing");
    }
}
