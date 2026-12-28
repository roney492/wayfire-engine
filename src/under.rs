//! Under the water: which side of the surface the camera is on, bubbles, the motes that drift in it,
//! and how sound is dulled. How it looks is in `under.wgsl`.

use std::collections::VecDeque;

use rapier3d::glamx::Vec3;
use rodio::Source;

use crate::render::filled;
use crate::{DT, World};

/// As many bursts of bubbles as are kept, bubbles drawn for one at most (`under.wgsl`'s `BUBBLES`),
/// and the seconds after which the last of them is gone, whatever the depth.
const BURSTS: usize = 48;
const BUBBLES: u32 = 40;
const LIFE: f32 = 16.0;
/// Motes drawn round the eye.
const MOTES: u32 = 1500;
/// The share of a sound's loudness that is left where the ear or the sound, or both, are under
/// water; and how much of each new sample gets through then: the high notes do not.
const DULLED: f32 = 0.4;
const DULL: f32 = 0.07;

/// Metres off, all is the colour of the water, even just under the surface; and what is above it is
/// seen only overhead.
pub(crate) const SIGHT: f32 = 40.0;

/// The height of an eye that looks from `far` off at something at `target`, moved so that it is on the
/// same side of the surface. It goes through quickly but without a jump.
pub(crate) fn same_side(eye: f32, target: f32, level: f32, far: f32) -> f32 {
    /// Off the surface by this, once what is looked at is so far on the other side.
    const CLEAR: f32 = 0.25;
    const THROUGH: f32 = 0.35;
    if target >= level {
        return eye.max(level + CLEAR);
    }
    let sunk = ((level - target) / THROUGH).min(1.0);
    let low = if sunk < 1.0 { level + CLEAR - (far + CLEAR) * sunk } else { f32::MIN };
    let high = level + far + (-CLEAR - far) * sunk;
    eye.max(low).min(high.max(low))
}

struct Burst {
    at: Vec3,
    born: u64,
    count: u32,
    spread: f32,
}

#[derive(Default)]
pub(crate) struct Bubbles {
    bursts: VecDeque<Burst>,
    pub(crate) made: u32,
}

impl World {
    /// So many bubbles, 40 at the most, let go within `spread` metres of a point under water: they
    /// wobble up and are gone at the surface.
    pub fn bubbles(&mut self, at: Vec3, count: u32, spread: f32) {
        let born = self.frame;
        let Some(water) = self.water.as_mut().filter(|w| at.y < w.level) else { return };
        let bubbles = &mut water.bubbles;
        while bubbles.bursts.front().is_some_and(|b| (born - b.born) as f32 * DT > LIFE) || bubbles.bursts.len() >= BURSTS {
            bubbles.bursts.pop_front();
        }
        bubbles.bursts.push_back(Burst { at, born, count: count.min(BUBBLES), spread });
        bubbles.made += 1;
    }

    /// Whether the camera is under the water.
    pub(crate) fn eye_under(&self) -> bool {
        // the level is what is drawn from, whatever wave goes over
        self.water_level().is_some_and(|level| self.camera().0.y < level)
    }

    /// The share of a sound that water leaves of it; `None` is all around.
    pub(crate) fn dulled(&self, at: Option<Vec3>) -> f32 {
        let under = self.eye_under();
        // what is made at the surface is heard on both sides of it
        let there = at.map(|at| self.water_depth(at) > 0.1);
        if under || there == Some(true) { DULLED } else { 1.0 }
    }

    /// How much of each new sample gets through to the ear.
    pub(crate) fn clear(&self) -> f32 {
        if self.eye_under() { DULL } else { 1.0 }
    }
}

/// A sound without its high notes, as much as `through` says at the time: 1 is all of it.
pub(crate) struct Dull<S, F> {
    sound: S,
    through: F,
    ears: [f32; 2],
    next: usize,
}

impl<S: Source, F: Fn() -> f32> Dull<S, F> {
    pub(crate) fn new(sound: S, through: F) -> Self {
        Dull { sound, through, ears: [0.0; 2], next: 0 }
    }
}

impl<S: Source, F: Fn() -> f32> Iterator for Dull<S, F> {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let sample = self.sound.next()?;
        // both ears of one moment, then both of the next
        let ear = &mut self.ears[self.next];
        self.next = 1 - self.next;
        *ear += (sample - *ear) * (self.through)();
        Some(*ear)
    }
}

impl<S: Source, F: Fn() -> f32> Source for Dull<S, F> {
    fn current_span_len(&self) -> Option<usize> {
        self.sound.current_span_len()
    }

    fn channels(&self) -> rodio::ChannelCount {
        self.sound.channels()
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        self.sound.sample_rate()
    }

    fn total_duration(&self) -> Option<std::time::Duration> {
        self.sound.total_duration()
    }
}

/// Draws what is in the water, when the eye is.
pub(crate) struct Afloat {
    bubbles: wgpu::RenderPipeline,
    motes: wgpu::RenderPipeline,
    bursts: wgpu::Buffer,
}

impl Afloat {
    /// `pipeline` makes one from the names of its two halves and what it reads for each burst.
    pub(crate) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipeline: impl Fn(&str, &str, &[Option<wgpu::VertexBufferLayout>]) -> wgpu::RenderPipeline,
    ) -> Afloat {
        let layout = wgpu::VertexBufferLayout {
            array_stride: size_of::<[f32; 8]>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4],
        };
        Afloat {
            bubbles: pipeline("vs_bubble", "fs_bubble", &[Some(layout)]),
            motes: pipeline("vs_mote", "fs_mote", &[]),
            bursts: filled(device, queue, bytemuck::cast_slice(&[[0.0f32; 8]; BURSTS]), wgpu::BufferUsages::VERTEX),
        }
    }

    pub(crate) fn draw(&self, queue: &wgpu::Queue, pass: &mut wgpu::RenderPass, world: &World) {
        let Some(water) = world.water.as_ref().filter(|_| world.eye_under()) else { return };
        pass.set_pipeline(&self.motes);
        pass.draw(0..MOTES * 6, 0..1);
        let told: Vec<[f32; 8]> = (water.bubbles.bursts.iter())
            .map(|b| {
                let age = world.frame.saturating_sub(b.born) as f32 * DT;
                // the seed goes by when and where they were made
                let seed = (b.born % 4096) as f32;
                [b.at.x, b.at.y, b.at.z, age, b.count as f32, b.spread, seed, 0.0]
            })
            .filter(|b| b[3] <= LIFE)
            .collect();
        if !told.is_empty() {
            queue.write_buffer(&self.bursts, 0, bytemuck::cast_slice(&told));
            pass.set_pipeline(&self.bubbles);
            pass.set_vertex_buffer(0, self.bursts.slice(..));
            pass.draw(0..BUBBLES * 6, 0..told.len() as u32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Renderer;
    use crate::{Input, Pose, Terrain, run_script};

    /// Level ground 6 m under the water.
    fn lake() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(64, 1.0, |_, _| -6.0));
        world.add_water(0.0, 32.0);
        world.add_player(Vec3::new(0.0, -1.35, 0.0), 0.0);
        world
    }

    #[test]
    fn one_dives_to_the_bed_drifts_up_and_rises() {
        let script = "wait 60\nexpect swimming 1\nexpect under 0\nexpect camera.depth 0\nKeyC 20\nexpect under 1\n\
                      dive 400\nexpect under 1\nexpect depth > 5.9\nexpect camera.depth > 1\n\
                      forward 120\nexpect swimming 1\nexpect z > 0.8\n\
                      wait 300\nexpect depth > 4.8\nexpect depth < 5.7\n\
                      jump 400\nexpect under 0\nexpect camera.depth 0\nexpect depth > 1.3\nexpect depth < 1.4\n\
                      dive 30\nexpect under 1\nwait 700\nexpect under 0\nexpect clips 0\nexpect warnings 0";
        assert_eq!(run_script(lake(), script), 0);
    }

    /// In water only just deep enough to swim in, and up and down a slope: no part goes into the bed.
    #[test]
    fn a_diver_keeps_off_the_bed() {
        for degrees in [0.0f32, 15.0, 30.0, 45.0] {
            let mut world = World::new();
            let fall = degrees.to_radians().tan();
            world.set_terrain(Terrain::from_fn(128, 0.5, move |_, z| (-1.5 - (z + 6.0) * fall).clamp(-7.0, 1.0)));
            world.add_water(0.0, 32.0);
            world.add_player(Vec3::new(0.0, -1.35, 0.0), 0.0);
            let mut under = 0;
            for step in 0..900 {
                let forward = if step < 60 { 0.0 } else if step < 400 { 1.0 } else { -1.0 };
                world.step(&Input { forward, dive: step > 30, ..Default::default() });
                assert!(world.clips.is_empty(), "{degrees} degrees, step {step}: {:?}", world.clips);
                under += world.swimming("player").is_some_and(|s| s.under) as u32;
            }
            assert!(under > 300, "{degrees} degrees: under for {under}");
        }
    }

    /// The camera goes through the surface without a jump, and is never just at it for long.
    #[test]
    fn the_eye_goes_with_what_it_looks_at() {
        for off in [-3.0, -1.0, 0.9, 3.9] {
            let at = |target: f32| same_side(target + off, target, 0.0, 4.2);
            assert!(at(0.4) >= 0.25 && at(-0.4) <= -0.25, "{off}: {} {}", at(0.4), at(-0.4));
            for k in -100..100 {
                let step = at(k as f32 * 0.01) - at((k + 1) as f32 * 0.01);
                assert!(step.abs() < 0.2, "{off}: {step} at {k}");
            }
        }
    }

    #[test]
    fn sound_is_dulled_under_water() {
        let mut world = lake();
        world.add_sound("bell", ["a.wav"]);
        let near = Vec3::new(0.0, 1.0, 2.0);
        let mut heard = |eye: Vec3, at: Option<Vec3>| {
            world.camera.fixed = Some((eye, eye + Vec3::Z));
            (world.hearing(at, 1.0).1, world.clear())
        };
        assert_eq!(heard(Vec3::Y, Some(near)), (1.0, 1.0));
        assert_eq!(heard(Vec3::Y, Some(near - Vec3::Y * 3.0)), (DULLED, 1.0), "one under water, heard over it");
        assert_eq!(heard(-Vec3::Y, Some(near)), (DULLED, DULL));
        assert_eq!(heard(-Vec3::Y, None), (DULLED, DULL), "the wind");

        // the slow part of a sound gets through and the quick part does not
        let left = |every: usize| {
            let tone = (0..8000).map(|i| if i / 2 / every % 2 == 0 { 1.0 } else { -1.0 });
            let sound = rodio::buffer::SamplesBuffer::new(
                2.try_into().expect("two ears"),
                44100.try_into().expect("a rate"),
                tone.collect::<Vec<f32>>(),
            );
            Dull::new(sound, || DULL).skip(4000).fold(0.0f32, |most, s| most.max(s.abs()))
        };
        assert!(left(200) > 0.9 && left(2) < 0.2, "{} {}", left(200), left(2));
    }

    #[test]
    fn bubbles_are_only_made_under_water_and_do_not_pile_up() {
        let mut world = lake();
        world.bubbles(Vec3::Y, 5, 0.1);
        assert_eq!(world.value("bubbles"), Some(0.0));
        (0..200).for_each(|_| world.bubbles(-Vec3::Y, 5, 0.1));
        let kept = &world.water.as_ref().expect("water").bubbles.bursts;
        assert!(kept.len() <= BURSTS && world.value("bubbles") == Some(200.0));
    }

    /// Under the water nothing falls and nothing shines or whitens for being wet or snowed on; over it
    /// the rain comes down as ever.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn it_does_not_rain_under_water() {
        let mut world = lake();
        world.add_box("stone", Vec3::new(0.0, -5.5, 4.0), Vec3::ONE, [0.5; 3], false);
        let mut renderer = Renderer::offscreen();
        for (y, falls) in [(-3.0, false), (1.5, true)] {
            world.camera.fixed = Some((Vec3::new(0.0, y, 0.0), Vec3::new(0.0, y - 2.0, 5.0)));
            world.weather = Default::default();
            let dry = renderer.capture(&world, 320, 180).rgba;
            world.weather = crate::Weather { rain: 1.0, snow: 1.0, wet: 1.0, snowed: 1.0, ..Default::default() };
            let wet = renderer.capture(&world, 320, 180).rgba;
            let differ = wet.iter().zip(&dry).filter(|(a, b)| a.abs_diff(**b) > 3).count();
            assert!(if falls { differ > 500 } else { differ == 0 }, "{differ} at {y}");
        }
    }

    /// Something 3 m off shows and the same at 16 m does not; bubbles are seen until they are up.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn water_is_seen_through_for_some_metres() {
        let mut world = lake();
        world.move_thing("player", Pose::from_translation(Vec3::new(20.0, -1.35, -20.0)));
        world.camera.fixed = Some((Vec3::new(0.0, -3.0, 0.0), Vec3::new(0.0, -3.0, 1.0)));
        let mut renderer = Renderer::offscreen();
        let mut change = |world: &World, before: &[u8]| {
            let now = renderer.capture(world, 320, 180).rgba;
            let far = |(a, b): (&u8, &u8)| (*a as i32 - *b as i32).abs();
            (now.iter().zip(before).map(far).max().unwrap_or(255), now)
        };
        let (_, empty) = change(&world, &[]);
        world.add_box("far", Vec3::new(0.0, -3.0, 17.0), Vec3::ONE, [1.0; 3], false);
        let (far, _) = change(&world, &empty);
        world.add_box("near", Vec3::new(0.0, -3.0, 4.0), Vec3::ONE, [1.0; 3], false);
        let (near, _) = change(&world, &empty);
        assert!(far < 12 && near > 40, "{far} {near}");
        world.remove_thing("near");
        world.bubbles(Vec3::new(0.0, -4.0, 2.0), 40, 0.4);
        world.frame += 90;
        assert!(change(&world, &empty).0 > 20, "no bubbles");
        world.frame += 60 * 15;
        let (_, later) = change(&world, &[]);
        world.water.as_mut().expect("water").bubbles.bursts.clear();
        assert!(change(&world, &later).0 == 0, "bubbles are still there when they should be up");
    }
}
