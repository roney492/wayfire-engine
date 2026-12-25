//! The sound of feet: when a foot comes down, found from where the game's pose puts the soles, from how
//! far through a stride it says somebody is, or from how far they have walked; and on what.

use rapier3d::glamx::{Vec2, Vec3};

use crate::world::Person;
use crate::{DT, World};

/// Farther from the camera than this nobody's steps are heard.
const EARSHOT: f32 = 35.0;
/// Metres for a step at a walk and at a run, and for a stroke, when the game does not pose the feet.
const WALK: f32 = 0.75;
const RUN: f32 = 1.3;
const STROKE: f32 = 1.2;
/// A foot this near the ground, moving over it at less than half their pace, is down.
const DOWN: f32 = 0.06;
/// A foot put down nearer than this to where it was, and not lifted clear, has only shifted.
const SHIFT: f32 = 0.2;
const CLEAR: f32 = 0.08;
/// Frames off the floor that make a jump or a drop, and not a bump.
const JUMP: u32 = 15;

/// What a foot comes down on.
#[derive(Clone, Debug, PartialEq)]
pub struct Underfoot {
    /// The sound of a step on it; an empty name is none.
    pub sound: String,
    /// Under the open sky: rain wets it and snow lies on it.
    pub open: bool,
    /// Wet anyway, 0 to 1, as a puddle is.
    pub wet: f32,
}

impl Underfoot {
    pub fn outdoors(sound: &str) -> Underfoot {
        Underfoot { sound: sound.into(), open: true, wet: 0.0 }
    }

    pub fn indoors(sound: &str) -> Underfoot {
        Underfoot { open: false, ..Underfoot::outdoors(sound) }
    }
}

type Under = Box<dyn Fn(&World, Vec3) -> Underfoot>;

/// Steps for the player and every walker. The names are those of sounds; an empty one is not played.
pub struct Footsteps {
    /// What there is to step on at a point.
    pub surface: Under,
    /// In place of the surface's own where snow lies under the open sky.
    pub snow: String,
    /// On top of the surface's own where it is wet, louder the wetter it is.
    pub wet: String,
    /// In water one can stand in, and at each stroke in deeper.
    pub wade: String,
    pub stroke: String,
    /// Coming down from a jump or a drop.
    pub land: String,
    pub volume: f32,
}

impl Footsteps {
    pub fn new(surface: impl Fn(&World, Vec3) -> Underfoot + 'static) -> Footsteps {
        let none = String::new;
        Footsteps {
            surface: Box::new(surface),
            snow: none(),
            wet: none(),
            wade: none(),
            stroke: none(),
            land: none(),
            volume: 1.0,
        }
    }
}

/// Somebody's feet, from one step of the world to the next.
#[derive(Default)]
pub(crate) struct Tread {
    /// Where the game's pose has the soles, left and right, and the frame it said so.
    soles: Option<([Vec3; 2], u64)>,
    /// Where they were, if they were told of in the step before.
    before: Option<[Vec3; 2]>,
    lifted: [bool; 2],
    /// Where each came down last.
    stood: [Vec3; 2],
    /// How far through a stride the game says they are, when it did, and how far they were.
    phase: Option<(f32, u64)>,
    phased: Option<f32>,
    walked: f32,
    in_air: u32,
}

impl Tread {
    /// Whether a stride that is `phase` through has put a foot down since the last step: it does at
    /// 0 and at 0.5.
    fn passes(&mut self, phase: f32) -> bool {
        let half = |p: f32| (p.rem_euclid(1.0) * 2.0) as u32;
        let was = self.phased.replace(phase);
        was.is_some_and(|was| half(was) != half(phase) && (phase - was).rem_euclid(1.0) < 0.5)
    }

    /// The feet that have come down since the last step, by where the soles are. A foot swings
    /// faster than its owner goes and is still when it is down, whatever the ground is like.
    fn planted(&mut self, soles: [Vec3; 2], speed: f32, floor: impl Fn(Vec3) -> f32) -> [bool; 2] {
        let before = self.before.replace(soles);
        std::array::from_fn(|side| {
            let Some(was) = before.map(|b| b[side]) else { return false };
            let moved = soles[side] - was;
            let pace = Vec2::new(moved.x, moved.z).length() / DT;
            let over = soles[side].y - floor(soles[side]);
            if pace > speed * 1.2 + 0.2 || over > CLEAR {
                self.lifted[side] = true;
                if over > CLEAR {
                    self.stood[side].x = f32::MAX;
                }
            } else if self.lifted[side] && over < DOWN && pace < speed * 0.5 + 0.3 {
                self.lifted[side] = false;
                let from = std::mem::replace(&mut self.stood[side], soles[side]);
                return from.distance(soles[side]) > SHIFT;
            }
            false
        })
    }
}

impl World {
    /// Where a walker's pose has the left and the right foot, in the world: the middle of each, always the
    /// same point of it, at the height of the lowest part of its sole. Said in every step, their steps
    /// sound as each foot touches the ground; it moves nothing.
    pub fn place_feet(&mut self, name: &str, soles: [Vec3; 2]) {
        let now = self.frame;
        self.sounds.treads.entry(name.into()).or_default().soles = Some((soles, now));
    }

    /// How far through a stride of two steps a walker's animation is, 0 to 1: a foot comes down at 0 and
    /// at 0.5, and in deep water there is a stroke. For a game that does not know where the soles are.
    pub fn stride(&mut self, name: &str, phase: f32) {
        let now = self.frame;
        self.sounds.treads.entry(name.into()).or_default().phase = Some((phase, now));
    }

    pub(super) fn sound_steps(&mut self) {
        let Some(steps) = self.audio.footsteps.take() else { return };
        let ear = self.camera().0;
        let mut treads = std::mem::take(&mut self.sounds.treads);
        treads.retain(|name, _| self.walker_motion(name).is_some());
        // what to play: the name, where and how loud
        let mut heard: Vec<(String, Vec3, f32)> = Vec::new();
        for person in self.people() {
            if !treads.contains_key(person.name) {
                treads.insert(person.name.into(), Tread::default());
            }
            let tread = treads.get_mut(person.name).expect("just put there");
            if person.held || person.feet.distance(ear) > EARSHOT {
                *tread = Tread::default();
                continue;
            }
            self.tread(&steps, &person, tread, &mut heard);
        }
        self.sounds.treads = treads;
        self.audio.footsteps = Some(steps);
        for (name, at, volume) in heard {
            self.play_varied(&name, at, volume);
        }
    }

    fn tread(&self, steps: &Footsteps, person: &Person, tread: &mut Tread, heard: &mut Vec<(String, Vec3, f32)>) {
        let Some(m) = self.walker_motion(person.name) else { return };
        let mut say = |name: &str, at: Vec3, volume: f32| {
            if !name.is_empty() {
                heard.push((name.into(), at, volume * steps.volume));
            }
        };
        let fresh = |said: u64| said == self.frame;
        let phase = tread.phase.filter(|p| fresh(p.1)).map(|p| p.0);
        let gone = m.speed * DT;
        if person.swimming {
            tread.in_air = 0;
            tread.before = None;
            tread.walked += gone;
            let stroke = match phase {
                Some(phase) => tread.passes(phase) && m.speed > 0.2,
                None => tread.walked >= STROKE,
            };
            if stroke {
                tread.walked = 0.0;
                let under = self.swimming(person.name).is_some_and(|s| s.under);
                let at = m.feet.with_y(if under { m.feet.y + 1.0 } else { self.water_level().unwrap_or(m.feet.y) });
                say(&steps.stroke, at, (0.3 + 0.15 * m.speed).min(1.0) * if under { 0.5 } else { 1.0 });
            }
            return;
        }
        if !m.grounded && !person.climbing {
            tread.in_air += 1;
            // what the feet do up there is not walking
            tread.before = None;
            tread.lifted = [false; 2];
            return;
        }
        let landed = tread.in_air > JUMP;
        tread.in_air = 0;
        let loud = (0.35 + 0.1 * m.speed).min(0.9);
        if landed {
            say(&steps.land, m.feet, 0.9);
            tread.walked = 0.0;
            self.step_on(steps, m.feet, 0.9, &mut say);
            return;
        }
        if let Some((soles, _)) = tread.soles.filter(|s| fresh(s.1)) {
            // from the knee, so that a foot a little inside a slope is still over it
            let floor = |p: Vec3| self.floor_below(p + Vec3::Y * 0.35).unwrap_or(m.feet.y);
            let down = tread.planted(soles, m.speed, floor);
            for (side, _) in down.iter().enumerate().filter(|(_, down)| **down) {
                self.step_on(steps, soles[side], loud, &mut say);
            }
            return;
        }
        tread.walked += gone;
        let step = match phase {
            Some(phase) => tread.passes(phase) && m.speed > 0.2,
            None => tread.walked >= if m.speed > 3.0 { RUN } else { WALK },
        };
        if step {
            tread.walked = 0.0;
            self.step_on(steps, m.feet, loud, &mut say);
        }
    }

    /// A foot comes down at a point.
    fn step_on(&self, steps: &Footsteps, at: Vec3, loud: f32, say: &mut impl FnMut(&str, Vec3, f32)) {
        let depth = self.water_depth(at);
        if depth > 0.03 && !steps.wade.is_empty() {
            // where the water is broken, which is heard clearly
            return say(&steps.wade, at + Vec3::Y * depth, loud * (0.6 + depth).min(1.3));
        }
        let surface = (steps.surface)(self, at);
        let outside = self.audio.outside;
        if surface.open && outside.snowed > 0.3 && !steps.snow.is_empty() {
            return say(&steps.snow, at, loud);
        }
        say(&surface.sound, at, loud);
        let wet = surface.wet.max(if surface.open { outside.wet } else { 0.0 }).min(1.0);
        if wet > 0.2 {
            say(&steps.wet, at, loud * wet * 0.7);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Input, Terrain, run_script};

    fn flat(height: f32) -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(32, 2.0, move |_, _| height));
        for name in ["grass", "boards", "snow", "squelch", "wade", "stroke", "land"] {
            world.add_sound(name, ["a.wav", "b.wav", "c.wav"]);
        }
        world.audio.footsteps = Some(Footsteps {
            snow: "snow".into(),
            wet: "squelch".into(),
            wade: "wade".into(),
            stroke: "stroke".into(),
            land: "land".into(),
            ..Footsteps::new(|world, at| match world.name_below(at + Vec3::Y * 0.3) {
                Some("deck") => Underfoot::indoors("boards"),
                _ => Underfoot::outdoors("grass"),
            })
        });
        world
    }

    #[test]
    fn steps_are_of_what_is_underfoot() {
        let go = |change: &dyn Fn(&mut World), expects: &str| {
            let mut world = flat(0.0);
            world.add_player(Vec3::ZERO, 0.0);
            change(&mut world);
            assert_eq!(run_script(world, &format!("wait 30\nforward 200\n{expects}\nlisten")), 0, "{expects}");
        };
        go(&|_| {}, "expect heard.grass >= 5\nexpect heard.squelch 0\nexpect heard.snow 0\nexpect heard.land 0");
        go(&|w| w.audio.outside.wet = 0.8, "expect heard.grass >= 5\nexpect heard.squelch >= 5");
        go(&|w| w.audio.outside.snowed = 0.8, "expect heard.snow >= 5\nexpect heard.grass 0");
        // under a roof it is neither wet nor white
        let deck = |w: &mut World| {
            w.add_box("deck", Vec3::new(0.0, 0.05, 6.0), Vec3::new(3.0, 0.1, 9.0), [1.0; 3], false);
            w.move_thing("player", crate::Pose::from_translation(Vec3::new(0.0, 0.15, 0.0)));
            (w.audio.outside.snowed, w.audio.outside.wet) = (1.0, 1.0);
        };
        go(&deck, "expect heard.boards >= 5\nexpect heard.snow 0\nexpect heard.squelch 0");
        go(&|w| w.add_water(0.4, 30.0), "expect heard.wade >= 5\nexpect heard.grass 0");
        go(&|w| w.add_water(2.0, 30.0), "expect swimming 1\nexpect heard.stroke >= 2\nexpect heard.wade 0");
    }

    #[test]
    fn a_jump_lands_once() {
        let mut world = flat(0.0);
        world.add_player(Vec3::ZERO, 0.0);
        assert_eq!(run_script(world, "wait 30\njump 1\nwait 70\nexpect heard.land 1\nexpect heard.grass 1"), 0);
    }

    /// Feet as a walk has them: each is still for more than half of the stride and then swings past the
    /// other, close over the ground half way, as a real one is.
    #[test]
    fn a_step_is_heard_in_the_frame_the_foot_comes_down() {
        for (speed, stride) in [(1.8f32, 1.5f32), (4.8, 2.6)] {
            let mut tread = Tread::default();
            let mut heard = Vec::new();
            let mut due = Vec::new();
            for frame in 0..600 {
                let gone = speed * frame as f32 * DT / stride;
                let foot = |off: f32| {
                    let (whole, part) = ((gone + off).floor(), (gone + off).fract());
                    let swing = ((part - 0.6) / 0.4).max(0.0);
                    let lift = (swing * std::f32::consts::PI * 2.0).sin().abs() * 0.1 + if swing > 0.0 { 0.01 } else { 0.0 };
                    Vec3::new(0.0, lift, (whole + swing - off) * stride)
                };
                let part = |off: f32| (gone + off).fract();
                let before = |off: f32| (speed * (frame as f32 - 1.0) * DT / stride + off).rem_euclid(1.0);
                for (side, off) in [0.0, 0.5].into_iter().enumerate() {
                    if frame > 60 && part(off) < before(off) {
                        due.push((frame, side));
                    }
                }
                let down = tread.planted([foot(0.0), foot(0.5)], speed, |_| 0.0);
                heard.extend((0..2).filter(|&s| down[s] && frame > 60).map(|s| (frame, s)));
            }
            assert!(due.len() > 10 && due.len() == heard.len(), "at {speed}: due {due:?}\nheard {heard:?}");
            for (d, h) in due.iter().zip(&heard) {
                assert!(d.1 == h.1 && (0..=2).contains(&(h.0 - d.0)), "at {speed}: due {d:?}, heard {h:?}");
            }
        }
    }

    #[test]
    fn a_stride_puts_a_foot_down_twice() {
        let mut world = flat(0.0);
        world.add_walker("anna", Vec3::ZERO, 0.0);
        world.steer("anna", crate::Steer { go: Vec3::Z, ..Default::default() });
        let mut at = 0.0;
        world.on_step(move |w| {
            at += DT;
            w.stride("anna", at % 1.0);
        });
        (0..600).for_each(|_| world.step(&Input::default()));
        let steps = world.value("heard.grass").unwrap();
        assert!((18.0..=20.0).contains(&steps), "{steps} in 10 strides");
    }

    #[test]
    fn who_sits_or_is_far_off_makes_no_steps() {
        let mut world = flat(0.0);
        world.add_walker("anna", Vec3::new(20.0, 0.0, -28.0), 0.0);
        world.camera.fixed = Some((Vec3::new(-28.0, 2.0, 20.0), Vec3::ZERO));
        world.steer("anna", crate::Steer { go: Vec3::Z, ..Default::default() });
        (0..200).for_each(|_| world.step(&Input::default()));
        assert_eq!(world.value("heard.grass"), Some(0.0));
    }
}
