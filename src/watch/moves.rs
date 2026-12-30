//! How somebody moves, measured on the skin as it is drawn: what a script asks for with `motion NAME`. Each
//! joint's jolt, how far feet that are down slide, and, if a file is named, where every joint is at every
//! step, for whoever wants to draw it.

use std::fmt::Write;

use rapier3d::glamx::Vec3;

use super::posed;
use crate::World;
use crate::render::model_of;

/// A foot slides for all it goes over the ground when it is down, and for none of it this high and more.
const DOWN: f32 = 0.025;

pub(crate) struct Moves {
    name: String,
    file: Option<String>,
    rows: String,
    /// Where the joints were at the last step and the one before, and the feet's lowest ends.
    was: [Vec<Vec3>; 2],
    feet: Vec<[Vec3; 2]>,
    /// The most that any joint's way in a step has differed from its last, and all that feet have slid.
    jolt: f32,
    /// The same of what is jolted all along: a mean over a second, and the most of it.
    rough: [f32; 2],
    slid: f32,
    /// The least and the most that the hips were to either side of the body's place, and before and behind it.
    sways: Option<(Vec3, Vec3)>,
}

impl Moves {
    pub(crate) fn of(name: &str, file: Option<&str>) -> Moves {
        Moves { name: name.into(), file: file.map(Into::into), rows: String::new(), was: Default::default(), feet: Vec::new(), jolt: 0.0, rough: [0.0; 2], slid: 0.0, sways: None }
    }

    pub(crate) fn is(&self, name: &str) -> bool {
        self.name == name
    }

    /// After a step: `NAME.jolt` in metres, the most that a joint went otherwise in a step than in the one
    /// before; `NAME.rough`, the most of a mean of that over all joints and a second; `NAME.slid`, the
    /// metres that feet went over the ground they were on; and `NAME.sways`, how far the hips have been from one
    /// side to the other of where the body is, which is nothing in a statue.
    pub(crate) fn step(&mut self, world: &World) -> [(String, f32); 4] {
        if let Some(body) = posed(world).into_iter().find(|b| b.name == self.name) {
            let thing = &world.things[body.thing];
            let model = model_of(world, body.thing);
            let skeleton = &world.meshes.head(thing.mesh).skeleton;
            // (every part begins at a joint of its own)
            let now: Vec<Vec3> = body.parts.iter().map(|p| (model * thing.bones[p.bone]).transform_point3(skeleton[p.bone].1)).collect();
            let [was, before] = &self.was;
            if was.len() == now.len() && before.len() == now.len() {
                let jolts = || (0..now.len()).map(|i| (now[i] - 2.0 * was[i] + before[i]).length());
                let most = jolts().fold(0.0, f32::max);
                // put somewhere else by the script or the game, it has not moved
                if most < 0.5 {
                    self.jolt = self.jolt.max(most);
                    let mean = jolts().sum::<f32>() / now.len() as f32;
                    self.rough[0] += (mean - self.rough[0]) / 60.0;
                    self.rough[1] = self.rough[1].max(self.rough[0]);
                }
            }
            let origin = model.w_axis.truncate();
            if let Some(hips) = now.first().map(|h| (*h - origin).with_y(0.0)) {
                let (low, high) = self.sways.get_or_insert((hips, hips));
                (*low, *high) = (low.min(hips), high.max(hips));
            }
            let feet: Vec<[Vec3; 2]> = (0..body.parts.len())
                .filter(|&i| body.parts[i].name.to_ascii_lowercase().ends_with("foot"))
                .filter_map(|i| body.at[i].map(|(a, b, _)| [a, b]))
                .collect();
            let made: Vec<[f32; 2]> = body.parts.iter()
                .filter(|p| p.name.to_ascii_lowercase().ends_with("foot"))
                .map(|p| [p.a, p.b].map(|p| model.transform_point3(p).y - origin.y))
                .collect();
            for ((now, was), made) in feet.iter().zip(&self.feet).zip(&made) {
                // the end of it that is nearer the ground, heel or ball
                let high = |k: usize| now[k].y - world.floor_below(now[k] + Vec3::Y * 0.25).unwrap_or(origin.y) - made[k];
                let k = usize::from(high(1) < high(0));
                let went = (now[k] - was[k]).with_y(0.0).length();
                let down = (2.0 - 2f32.powf(high(k).max(0.0) / DOWN)).max(0.0);
                if went < 0.5 {
                    self.slid += went * down;
                }
            }
            if self.file.is_some() {
                if self.rows.is_empty() {
                    let names: Vec<&str> = body.parts.iter().map(|p| p.name.as_str()).collect();
                    let _ = writeln!(self.rows, "frame,x,y,z,{}", names.join(","));
                }
                let _ = write!(self.rows, "{},{:.4},{:.4},{:.4}", world.frame, origin.x, origin.y, origin.z);
                for p in &now {
                    let _ = write!(self.rows, ",{:.4} {:.4} {:.4}", p.x, p.y, p.z);
                }
                self.rows.push('\n');
            }
            self.feet = feet;
            self.was = [now, std::mem::take(&mut self.was[0])];
        }
        let sways = self.sways.map_or(0.0, |(low, high)| low.distance(high));
        [("jolt", self.jolt), ("rough", self.rough[1]), ("slid", self.slid), ("sways", sways)].map(|(what, much)| (format!("{}.{what}", self.name), much))
    }
}

impl Drop for Moves {
    fn drop(&mut self) {
        if let Some(file) = &self.file
            && let Err(e) = std::fs::write(file, &self.rows)
        {
            eprintln!("motion {}: {file}: {e}", self.name);
        }
    }
}
