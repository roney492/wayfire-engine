//! Fire: flames and smoke at a place, along a line or on a thing, the light they cast, and the
//! blink of a thing that was hit. The drops and puffs fly as spray.rs's do, and all fires are drawn
//! in three batches, however many there are.

use std::borrow::Cow;
use std::collections::BTreeMap;

use rapier3d::glamx::{Mat4, Quat, Vec3};

use crate::spray::{Spray, drops};
use crate::{Batch, DT, Lamp, Look, Mesh, Surface, World};

/// A fire's emitters have no turning on and off.
const ALWAYS: (f32, f32) = (f32::MIN, f32::MAX);
/// Under this heat a thing only smokes.
const FLAMES: f32 = 0.25;
/// Frames a hit shows.
const BLINK: u64 = 7;
/// Blazes a line is made of, at the most.
const BLAZES: usize = 12;
/// A fire smaller than this is the one still flame of a candle or a lighter, with no smoke to see.
const CANDLE: f32 = 0.1;
/// Flames, their bright hearts, and smoke.
pub(crate) const BATCHES: [&str; 3] = ["fire.flames", "fire.hearts", "fire.smoke"];

/// A fire burning at `from`, or all along from there to `to`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Fire {
    pub from: Vec3,
    pub to: Vec3,
    /// Metres across the foot of one blaze of it.
    pub size: f32,
    /// How hard it burns: 0 is out, under a quarter only smokes, 1 is well ablaze.
    pub heat: f32,
}

impl Fire {
    /// One in a place.
    pub fn at(at: Vec3, size: f32, heat: f32) -> Fire {
        Fire { from: at, to: at, size, heat }
    }

    /// Where its blazes stand: one, or a row of them about their own size apart.
    fn blazes(&self) -> impl Iterator<Item = Vec3> + '_ {
        let n = (1 + (self.from.distance(self.to) / self.size.max(0.1)) as usize).min(BLAZES);
        (0..n).map(move |k| if n == 1 { self.from.lerp(self.to, 0.5) } else { self.from.lerp(self.to, k as f32 / (n - 1) as f32) })
    }
}

#[derive(Default)]
pub(crate) struct Fires {
    /// By name, with the thing each is on, if on one.
    lit: BTreeMap<String, (Fire, Option<String>)>,
    /// The frame up to which each thing that was hit shows it.
    hit: BTreeMap<String, u64>,
    /// The lamps given to fires in place of the ones made for their size.
    lamps: BTreeMap<String, Lamp>,
    /// The batches are there.
    pub(crate) drawn: bool,
}

/// A tongue of flame: a metre in half width, with its point up +Y.
fn tongue(color: [f32; 3]) -> Mesh {
    let (top, low) = (Vec3::new(0.0, 3.0, 0.0), Vec3::new(0.0, -1.0, 0.0));
    let round = [Vec3::X, Vec3::NEG_Z, Vec3::NEG_X, Vec3::Z];
    let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
    for i in 0..4 {
        let (a, b) = (round[i], round[(i + 1) % 4]);
        for face in [[a, b, top], [b, a, low]] {
            let normal = (face[1] - face[0]).cross(face[2] - face[0]).normalize().to_array();
            let first = mesh.vertices.len() as u32;
            mesh.vertices.extend(face.map(|p| crate::Vertex { pos: p.to_array(), normal, color, uv: [0.0; 2] }));
            mesh.indices.extend([first, first + 1, first + 2]);
        }
    }
    mesh
}

impl World {
    /// Light the fire of this name, or change it; a heat of 0 puts it out. A script reads `burning`
    /// as how many are alight.
    pub fn set_fire(&mut self, name: &str, fire: Fire) {
        self.kindle(name, fire, None);
    }

    /// Set the thing of this name burning, sized to it, or with a heat of 0 put it out. It goes out
    /// of itself when the thing is removed.
    pub fn set_burning(&mut self, thing: &str, heat: f32) {
        let name = format!("burning:{thing}");
        if heat <= 0.0 {
            return self.kindle(&name, Fire::at(Vec3::ZERO, 0.0, 0.0), None);
        }
        let Some(i) = self.things.iter().position(|t| t.name == thing) else { return self.unknown("set_burning", thing) };
        let model = crate::render::model_of(self, i);
        let (low, high) = self.meshes[self.things[i].mesh]
            .vertices
            .iter()
            .map(|v| model.transform_point3(Vec3::from_array(v.pos)))
            .fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(p), h.max(p)));
        if low.x > high.x {
            return;
        }
        let (wide, middle) = (high - low, (low + high) * 0.5);
        // across its upper part, from corner towards corner
        let middle = Vec3::new(middle.x, low.y + wide.y * 0.55, middle.z);
        let reach = Vec3::new(wide.x, 0.0, wide.z) * 0.24;
        let size = (wide.x.max(wide.z) * 0.3).clamp(0.25, 2.0);
        self.kindle(&name, Fire { from: middle - reach, to: middle + reach, size, heat }, Some(thing.into()));
    }

    /// How hard the thing of this name burns, as `set_burning` was told: 0 when it does not.
    pub fn burning(&self, thing: &str) -> f32 {
        self.fires.lit.get(&format!("burning:{thing}")).map_or(0.0, |(fire, _)| fire.heat)
    }

    /// Give the fire of this name this lamp in place of the one made for its size: where it is, how far it
    /// reaches, the room it is in. It wavers and sinks with the fire, and goes when that is out. One with no
    /// colour gives no light, for a fire that burns beside others; `None` gives the fire its own again.
    pub fn set_firelight(&mut self, name: &str, lamp: Option<Lamp>) {
        match lamp.filter(|_| self.fires.lit.contains_key(name)) {
            Some(lamp) => self.fires.lamps.insert(name.into(), lamp),
            None => self.fires.lamps.remove(name),
        };
    }

    /// Show that the thing of this name was hit: it blinks white.
    pub fn flash(&mut self, name: &str) {
        self.fires.hit.insert(name.into(), self.frame + BLINK);
    }

    pub(crate) fn flashing(&self, name: &str) -> bool {
        self.fires.hit.get(name).is_some_and(|&until| self.frame < until)
    }

    fn kindle(&mut self, name: &str, fire: Fire, on: Option<String>) {
        if fire.heat <= 0.0 {
            self.fires.lit.remove(name);
            self.fires.lamps.remove(name);
            return;
        }
        if !self.fires.drawn {
            self.fires.drawn = true;
            let glows = [[1.2, 0.17, 0.0], [1.9, 0.75, 0.05]];
            for ((batch, color), glow) in BATCHES.into_iter().zip([[0.85, 0.1, 0.01], [1.0, 0.5, 0.04]]).zip(glows) {
                let mut mesh = tongue(color);
                mesh.material = Some(self.add_surface(Surface { glow, ..Surface::default() }));
                let mesh = self.add_mesh(mesh);
                self.add_batch(Batch { name: batch.into(), levels: vec![(mesh, 90.0)], instances: Vec::new(), look: Look::Plain, shadows: false });
                // flames go through whatever they are on
                self.allow("through", batch);
            }
            let mesh = self.add_mesh(Mesh::sheet([0.09, 0.085, 0.08]));
            self.add_batch(Batch { name: BATCHES[2].into(), levels: vec![(mesh, 90.0)], instances: Vec::new(), look: Look::Smoke, shadows: false });
        }
        self.fires.lit.insert(name.into(), (fire, on));
    }

    /// The lamps of the world and of its fires, which waver.
    pub(crate) fn lit(&self) -> Cow<'_, [Lamp]> {
        let mut burning = self.fires.lit.iter().filter(|(_, (f, _))| f.heat >= FLAMES).peekable();
        if burning.peek().is_none() {
            return Cow::Borrowed(&self.lamps);
        }
        let now = self.frame as f32 * DT;
        let mut lamps = self.lamps.clone();
        lamps.extend(burning.enumerate().filter_map(|(i, (name, (fire, _)))| {
            let waver = 0.85 + 0.15 * (now * 17.0 + i as f32 * 2.3).sin() * (now * 7.3 + i as f32).sin();
            if let Some(&lamp) = self.fires.lamps.get(name) {
                return (lamp.color != [0.0; 3]).then(|| Lamp { color: lamp.color.map(|c| c * fire.heat.min(1.0) * waver), ..lamp });
            }
            let strength = fire.heat * fire.size * waver;
            let (at, reach) = ((fire.from + fire.to) * 0.5 + Vec3::Y * fire.size, 2.0 + fire.size * 3.0);
            let room = [fire.from.min(fire.to) - Vec3::splat(reach), fire.from.max(fire.to) + Vec3::splat(reach)];
            Some(Lamp { at, color: [2.6 * strength, 1.1 * strength, 0.25 * strength], reach, room, sky: 1.0 })
        }));
        Cow::Owned(lamps)
    }

    /// Where each flame and puff is now.
    pub(crate) fn burn(&mut self) {
        let frame = self.frame;
        self.fires.hit.retain(|_, until| *until > frame);
        if !self.fires.drawn {
            return;
        }
        let things = &self.things;
        self.fires.lit.retain(|_, (_, on)| on.as_ref().is_none_or(|on| things.iter().any(|t| &t.name == on)));
        let lit = &self.fires.lit;
        self.fires.lamps.retain(|name, _| lit.contains_key(name));
        let now = frame as f32 * DT;
        let mut out: [Vec<Mat4>; 3] = Default::default();
        for (seed, (fire, _)) in self.fires.lit.values().enumerate() {
            let (size, heat) = (fire.size, fire.heat.min(1.0));
            if size < CANDLE {
                if heat >= FLAMES {
                    let at = (fire.from + fire.to) * 0.5;
                    let (lean, wide) = (Quat::from_rotation_z(0.12 * (now * 5.3).sin()) * Quat::from_rotation_x(0.1 * (now * 4.1).sin()), 0.25 * size);
                    let tall = wide * (0.7 + 0.5 * heat) * (1.0 + 0.12 * (now * 13.0).sin());
                    for (flames, share) in out.iter_mut().zip([1.0, 0.55]) {
                        flames.push(Mat4::from_scale_rotation_translation(Vec3::new(wide, tall, wide) * share, lean, at + Vec3::Y * tall));
                    }
                }
                continue;
            }
            for (k, at) in fire.blazes().enumerate() {
                let seed = (seed * BLAZES + k + 1) as u64;
                // blazes do not beat together
                let now = now + seed as f32 * 0.137;
                let base = Spray { from: at, mouth: 0.4 * size, way: Vec3::Y * 1.5 * size, spread: Vec3::new(0.35, 0.5, 0.35) * size, fall: -1.4 * size, life: 0.55, count: 14, size: [(0.12 + 0.14 * heat) * size, 0.02 * size], thick: 0.0 };
                if heat >= FLAMES {
                    let heart = Spray { mouth: 0.22 * size, way: Vec3::Y * 0.9 * size, life: 0.4, count: 8, size: [(0.07 + 0.08 * heat) * size, 0.02 * size], ..base };
                    out[0].extend(drops(&base, false, now, seed, ALWAYS).0);
                    out[1].extend(drops(&heart, false, now, seed, ALWAYS).0);
                }
                let smoke = Spray { from: at + Vec3::Y * size, mouth: 0.3 * size, way: Vec3::Y * 0.9, spread: Vec3::new(0.25, 0.2, 0.25), fall: -0.3, life: 2.2, count: 9, size: [0.3 * size, 1.1 * size], thick: 0.3 + 0.4 * heat };
                out[2].extend(drops(&smoke, true, now, seed, ALWAYS).0);
            }
        }
        for (name, instances) in BATCHES.into_iter().zip(out) {
            self.move_batch(name, instances);
        }
        let burning = self.fires.lit.len() as f32;
        self.report("burning", burning);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_script;

    #[test]
    fn a_thing_burns_as_hard_as_told_goes_out_with_it_and_blinks_when_hit() {
        let mut world = World::new();
        world.add_player(Vec3::ZERO, 0.0);
        world.add_box("shed", Vec3::new(0.0, 1.0, -6.0), Vec3::ONE, [0.5; 3], false);
        world.on_step(|w| {
            match w.frame {
                10 => w.set_burning("shed", 0.2),
                40 => w.set_burning("shed", 1.0),
                70 => w.set_fire("trail", Fire { from: Vec3::ZERO, to: Vec3::X * 3.0, size: 0.5, heat: 0.6 }),
                100 => {
                    w.remove_thing("shed");
                }
                130 => w.set_fire("trail", Fire::at(Vec3::ZERO, 0.5, 0.0)),
                150 => w.flash("shed"),
                _ => {}
            }
            let shown = |name: &str| {
                let batch = w.batches.iter().find(|b| b.name == name);
                batch.map_or(0.0, |b| b.instances.iter().filter(|m| m.x_axis.length() > 0.0).count() as f32)
            };
            let (flames, smoke, lamps, blink) = (shown("fire.flames"), shown("fire.smoke"), w.lit().len(), w.flashing("shed"));
            w.report("flames", flames);
            w.report("smoke", smoke);
            w.report("lamps", lamps as f32);
            w.report("blink", f32::from(u8::from(blink)));
        });
        // smoke alone when hurt, flames and a light when ablaze, along the trail, then out
        let script = "wait 30\nexpect burning 1\nexpect flames 0\nexpect smoke > 0\nexpect lamps 0\n\
                      wait 30\nexpect flames > 0\nexpect lamps 1\n\
                      wait 30\nexpect burning 2\nexpect lamps 2\n\
                      wait 30\nexpect burning 1\nwait 30\nexpect burning 0\nexpect flames 0\nexpect smoke 0\nexpect lamps 0\n\
                      wait 3\nexpect blink 1\nwait 12\nexpect blink 0";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn a_fire_takes_the_lamp_it_is_given_and_a_candle_is_one_flame() {
        let mut world = World::new();
        world.add_player(Vec3::ZERO, 0.0);
        let mine = Lamp { at: Vec3::Y, color: [4.0, 2.0, 1.0], reach: 9.0, room: [Vec3::splat(-9.0), Vec3::splat(9.0)], sky: 0.5 };
        world.set_firelight("torch", Some(mine));
        for (name, size) in [("torch", 0.3), ("candle", 0.03)] {
            world.set_fire(name, Fire::at(Vec3::Y, size, 1.0));
        }
        world.step(&Default::default());
        assert!(world.lit().iter().all(|l| l.reach < 9.0), "there was no such fire to give it to");
        world.set_firelight("torch", Some(mine));
        world.set_firelight("candle", Some(Lamp { color: [0.0; 3], ..mine }));
        let [lamp] = world.lit()[..] else { panic!("one lamp, and none for the candle") };
        assert!(lamp.reach == 9.0 && lamp.sky == 0.5 && lamp.color[0] > 2.5 && lamp.color[0] <= 4.0, "{:?}", lamp.color);
        // dims with the fire, and goes with it
        world.set_fire("torch", Fire::at(Vec3::Y, 0.3, 0.5));
        assert!(world.lit()[0].color[0] <= 2.0);
        world.set_fire("torch", Fire::at(Vec3::Y, 0.3, 0.0));
        world.step(&Default::default());
        assert!(world.lit().is_empty());
        let drawn = |name: &str| world.batches.iter().find(|b| b.name == name).map_or(0, |b| b.instances.len());
        assert_eq!([drawn("fire.flames"), drawn("fire.hearts"), drawn("fire.smoke")], [1, 1, 0]);
    }
}
