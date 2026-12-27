//! Fog of war: what of the ground each side sees now, and what it has ever seen.

use std::collections::HashMap;

use rapier3d::glamx::{IVec2, Vec2, Vec3};

use crate::render::model_of;
use crate::{Terrain, World};

/// The most squares that the ground is cut into along a side, and the fewest metres one is across.
pub(crate) const MOST: usize = 256;
const LEAST: f32 = 2.0;
/// Metres over the ground that one looks from, and that somebody standing there shows up to.
const EYE: f32 = 1.7;
const HEAD: f32 = 1.6;
/// All who look about are gone through once in so many steps, some in each.
const TURNS: u32 = 8;
/// How much of the way from dark to light, of 255, the picture goes in a step.
const EASE: u8 = 17;

#[derive(Default)]
pub(crate) struct Fog {
    /// By the name of a walker or a thing: its side, and how many metres it sees.
    sight: HashMap<String, (u32, f32)>,
    /// The side whose view is drawn.
    view: Option<u32>,
    /// How many squares there are along a side of the ground, how many metres one is across, and how
    /// high the ground is in the middle of each.
    pub count: usize,
    cell: f32,
    heights: Vec<f32>,
    /// A bit for each side that sees the square, that has ever seen it, and that is found to see it
    /// while all are gone through once more.
    now: Vec<u32>,
    ever: Vec<u32>,
    next: Vec<u32>,
    turn: u32,
    /// Ever and now as they are drawn for that side, going from one to the other over a moment.
    shown: Vec<[u8; 2]>,
    /// The things that stay where they are and are not drawn for now.
    hidden: Vec<usize>,
}

impl Fog {
    fn lay(ground: &Terrain) -> Fog {
        let across = half(ground) * 2.0;
        let cell = LEAST.max(across / MOST as f32);
        let count = ((across / cell).ceil() as usize).clamp(1, MOST);
        let middle = |i: usize| (i as f32 + 0.5) * cell - half(ground);
        let heights = (0..count * count).map(|k| ground.height_at(middle(k % count), middle(k / count))).collect();
        let none = vec![0; count * count];
        Fog { count, cell, heights, now: none.clone(), ever: none.clone(), next: none, ..Fog::default() }
    }

    fn square(&self, at: IVec2) -> Option<usize> {
        let inside = |v: i32| (0..self.count as i32).contains(&v);
        (inside(at.x) && inside(at.y)).then(|| at.y as usize * self.count + at.x as usize)
    }

    /// Find what one who is in the square `from`, with eyes so high, sees within so many metres: a line
    /// goes out to every square of the rim, and what rises along it hides what is lower behind.
    fn look(&mut self, from: IVec2, eye: f32, metres: f32, side: u32) {
        // who is off the ground sees none of it, and no further is needed than from corner to corner
        let Some(own) = self.square(from) else { return };
        let metres = metres.min(self.count as f32 * self.cell * 1.5);
        let reach = ((metres / self.cell).ceil() as i32).max(1);
        self.next[own] |= 1 << side;
        for s in -reach..reach {
            for rim in [IVec2::new(s, -reach), IVec2::new(reach, s), IVec2::new(-s, reach), IVec2::new(-reach, -s)] {
                // (in whole numbers, of which a square has 65536: rounding a fraction takes far longer)
                let (step, start) = (rim * 65536 / reach, from * 65536 + 32768);
                let long = rim.as_vec2().length() * self.cell / reach as f32;
                let mut steepest = f32::MIN;
                for k in 1..=reach.min((metres / long) as i32) {
                    let Some(at) = self.square((start + step * k) >> 16) else { break };
                    let (rises, nearness) = (self.heights[at] - eye, 1.0 / (long * k as f32));
                    if (rises + HEAD) * nearness >= steepest {
                        self.next[at] |= 1 << side;
                    }
                    steepest = steepest.max(rises * nearness);
                }
            }
        }
    }

    /// Bring what is drawn nearer to what is so, or `at_once` all the way.
    fn show(&mut self, at_once: bool) {
        let Some(side) = self.view else { return self.shown.clear() };
        let at_once = at_once || self.shown.len() != self.now.len();
        self.shown.resize(self.now.len(), [0, 0]);
        for ((shown, now), ever) in self.shown.iter_mut().zip(&self.now).zip(&self.ever) {
            for (v, bits) in shown.iter_mut().zip([ever, now]) {
                let to = if bits >> side & 1 == 1 { 255 } else { 0 };
                *v = if at_once { to } else { to.clamp(v.saturating_sub(EASE), v.saturating_add(EASE)) };
            }
        }
    }

    /// What there is of it, for the fingerprint.
    pub fn print(&self) -> impl Iterator<Item = u64> + '_ {
        let view = self.view.map(|side| side as u64);
        view.into_iter().chain(self.now.iter().zip(&self.ever).map(|(&now, &ever)| (now as u64) << 32 | ever as u64))
    }
}

/// From the middle of the ground to its edge.
fn half(ground: &Terrain) -> f32 {
    ground.cells as f32 * ground.cell * 0.5
}

impl World {
    /// Say which side the walker or the thing of this name is on, by a number from 0 to 31, and how many
    /// metres it sees round it: 0 for what is a side's and sees nothing, as a wall, or what one of its
    /// soldiers carries. What a side sees is told by `sees`, and `view_as` draws it. High ground
    /// hides what is behind it; walls and trees do not. All look about anew about seven times a second.
    pub fn set_sight(&mut self, name: &str, side: u32, metres: f32) {
        if side >= u32::BITS {
            return self.mistake(format!("set_sight: {name} is on side {side}, and sides go from 0 to 31"));
        }
        if !self.things.iter().any(|t| t.name == name) {
            return self.unknown("set_sight", name);
        }
        self.fog.sight.insert(name.into(), (side, metres));
    }

    /// Draw the world as one side sees it: ground it has never seen is black, ground it does not see now
    /// is dim and has lost its colour, and what is on another side is drawn only where it is seen now.
    /// None, as at the start, draws all there is.
    pub fn view_as(&mut self, side: Option<u32>) {
        if side.is_some_and(|side| side >= u32::BITS) {
            return self.mistake(format!("view_as: sides go from 0 to 31, and this is {side:?}"));
        }
        if self.fog.view != side {
            self.fog.view = side;
            self.fog.show(true);
            self.hide();
        }
    }

    /// Forget all that any side has seen or sees, as when a match begins again on the same ground.
    /// What is still looked at is seen again within a moment.
    pub fn forget_seen(&mut self) {
        // what is seen now may be seen by ones just taken away
        for squares in [&mut self.fog.ever, &mut self.fog.now, &mut self.fog.next] {
            squares.fill(0);
        }
        self.fog.show(true);
    }

    /// Whether a side sees who stands at this point now. It goes by where on the ground that is, not by
    /// how high over it.
    // ponytail: a flyer behind a hill is not seen over it; look along a line to `at` when there are any
    pub fn sees(&self, side: u32, at: Vec3) -> bool {
        self.of_fog(&self.fog.now, side, at)
    }

    /// Whether a side sees the walker or the thing of this name now; it always sees its own.
    pub fn sees_thing(&self, side: u32, name: &str) -> bool {
        self.things.iter().position(|t| t.name == name).is_some_and(|i| self.shows_to(side, i))
    }

    /// Whether a side has ever seen the ground at this point.
    pub fn has_seen(&self, side: u32, at: Vec3) -> bool {
        self.of_fog(&self.fog.ever, side, at)
    }

    fn of_fog(&self, squares: &[u32], side: u32, at: Vec3) -> bool {
        let on = self.square_at(at).and_then(|at| self.fog.square(at));
        side < u32::BITS && on.is_some_and(|k| squares[k] >> side & 1 == 1)
    }

    /// The square of the fog that a point is over, which may be past the edge; none with no fog.
    fn square_at(&self, at: Vec3) -> Option<IVec2> {
        let ground = self.terrain.as_ref().filter(|_| self.fog.count > 0)?;
        Some(((Vec2::new(at.x, at.z) + half(ground)) / self.fog.cell).floor().as_ivec2())
    }

    fn shows_to(&self, side: u32, thing: usize) -> bool {
        let own = self.fog.sight.get(&self.things[thing].name).is_some_and(|sight| sight.0 == side);
        own || self.sees(side, self.stands_at(thing))
    }

    /// Whether a thing is left out of the picture: on another side than the one whose view it is, and
    /// not seen by that one.
    pub(crate) fn hides(&self, thing: usize) -> bool {
        self.fog.view.is_some_and(|side| self.fog.sight.contains_key(&self.things[thing].name) && !self.shows_to(side, thing))
    }

    /// The fog as the shader takes it, how many squares it has along a side, and what is known of each;
    /// none while no side's view is drawn.
    pub(crate) fn fog_told(&self) -> Option<([f32; 4], u32, &[[u8; 2]])> {
        let (fog, most) = (&self.fog, MOST as f32);
        let ground = self.terrain.as_ref().filter(|_| fog.count > 0 && !fog.shown.is_empty())?;
        let told = [1.0, half(ground), 1.0 / (fog.cell * most), (fog.count as f32 - 0.5) / most];
        Some((told, fog.count as u32, &fog.shown))
    }

    /// For `NAME.seen` in a script: whether the side whose view is drawn sees it.
    pub(crate) fn seen_value(&self, thing: usize) -> Option<f32> {
        self.fog.view.map(|side| self.shows_to(side, thing) as u8 as f32)
    }

    fn stands_at(&self, thing: usize) -> Vec3 {
        let body = &self.physics.bodies[self.things[thing].body];
        // a fixed thing is where it is drawn: its body is at the origin until it is moved
        if body.is_fixed() { model_of(self, thing).w_axis.truncate() } else { body.translation() }
    }

    /// A step of the fog: some look about, and once all have, what they found is so.
    pub(crate) fn look_about(&mut self) {
        // (once there is a fog it goes on: the last to look about may have gone)
        if self.fog.sight.is_empty() && self.fog.count == 0 {
            return;
        }
        let Some(ground) = &self.terrain else {
            return self.mistake("set_sight: what a side sees is kept for the terrain, and there is none".into());
        };
        // the first time all of them do
        let first = self.fog.count == 0;
        if first {
            let laid = Fog::lay(ground);
            self.fog = Fog { sight: std::mem::take(&mut self.fog.sight), view: self.fog.view, ..laid };
        }
        let turn = self.fog.turn;
        // (by the number of its body, which stays the same as others go)
        let looks = |thing: &crate::world::Thing| first || thing.body.into_raw_parts().0 % TURNS == turn;
        for i in 0..self.things.len() {
            let thing = &self.things[i];
            let Some(&(side, metres)) = self.fog.sight.get(&thing.name).filter(|sight| sight.1 > 0.0 && looks(thing)) else { continue };
            let at = self.stands_at(i);
            let Some(from) = self.square_at(at) else { continue };
            // a walker's middle is so much under their eyes; one on a tower looks from up there
            let eye = (at.y + EYE - 0.9).max(self.height_at(at.x, at.z).unwrap_or(0.0) + EYE);
            self.fog.look(from, eye, metres, side);
        }
        let fog = &mut self.fog;
        fog.turn = (turn + 1) % TURNS;
        if first || fog.turn == 0 {
            std::mem::swap(&mut fog.now, &mut fog.next);
            fog.next.fill(0);
            fog.ever.iter_mut().zip(&fog.now).for_each(|(ever, now)| *ever |= now);
            self.hide();
        }
        self.fog.show(first);
    }

    /// Have the far shadows drawn again when something that stays where it is comes into view or goes.
    fn hide(&mut self) {
        let fixed = |i: &usize| self.physics.bodies[self.things[*i].body].is_fixed();
        let hidden: Vec<usize> = (0..self.things.len()).filter(|i| fixed(i) && self.hides(*i)).collect();
        if hidden != self.fog.hidden {
            self.fog.hidden = hidden;
            self.still += 1;
        }
    }

    /// What has gone is on no side.
    pub(crate) fn forget_sight(&mut self, name: &str) {
        self.fog.sight.remove(name);
    }
}

#[cfg(test)]
mod tests {
    use rapier3d::glamx::{Mat4, Vec3};

    use crate::{Input, Mesh, Renderer, Terrain, World};

    /// A ridge across a field at z = 0, with one of side 0 before it and one of side 1 behind.
    fn field(ridge: f32) -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(64, 2.0, move |_, z| ridge * (-(z / 5.0).powi(2)).exp()));
        world.add_walker("anna", Vec3::new(0.0, 0.0, -20.0), 0.0);
        world.add_walker("bert", Vec3::new(0.0, 0.0, 20.0), 0.0);
        world.set_sight("anna", 0, 50.0);
        world.set_sight("bert", 1, 10.0);
        world
    }

    fn steps(world: &mut World, count: usize) {
        (0..count).for_each(|_| world.step(&Input::default()));
    }

    #[test]
    fn what_is_forgotten_is_seen_again_only_where_one_looks() {
        let mut world = field(0.0);
        steps(&mut world, 1);
        let far = Vec3::new(0.0, 0.0, -20.0);
        world.set_sight("anna", 0, 0.0);
        world.move_thing("anna", rapier3d::prelude::Pose::from_translation(Vec3::new(0.0, 0.0, 60.0)));
        steps(&mut world, 20);
        assert!(!world.sees(0, far) && world.has_seen(0, far));
        world.forget_seen();
        assert!(!world.has_seen(0, far));
        world.set_sight("anna", 0, 12.0);
        let near = Vec3::new(0.0, 0.0, 40.0);
        world.move_thing("anna", rapier3d::prelude::Pose::from_translation(near));
        steps(&mut world, 20);
        assert!(world.sees(0, near));
        world.remove_thing("anna");
        world.forget_seen();
        assert!(!world.has_seen(0, near), "one just taken away leaves nothing behind");
    }

    #[test]
    fn a_side_sees_as_far_as_its_own_do_and_not_through_a_hill() {
        let mut flat = field(0.0);
        steps(&mut flat, 1);
        assert!(flat.sees_thing(0, "bert") && !flat.sees_thing(1, "anna"));
        assert!(flat.sees_thing(1, "bert"), "its own is always seen");
        // there is no hole in what is seen, and nothing past it
        for (x, z) in (-30..30).flat_map(|x| (-30..30).map(move |z| (x as f32 * 2.0, z as f32 * 2.0))) {
            let far = Vec3::new(x, 0.0, z).distance(Vec3::new(0.0, 0.0, -20.0));
            let seen = flat.sees(0, Vec3::new(x, 0.0, z));
            assert!(if far < 46.0 { seen } else { far < 54.0 || !seen }, "{x} {z}, {far} m off: {seen}");
        }
        assert!(!flat.sees(0, Vec3::new(500.0, 0.0, 0.0)), "off the ground nothing is seen");

        let mut hilly = field(6.0);
        steps(&mut hilly, 1);
        assert!(!hilly.sees_thing(0, "bert") && hilly.sees(0, Vec3::ZERO), "the ridge is seen and what is behind is not");
        // from the ridge both sides of it are
        hilly.move_thing("anna", rapier3d::prelude::Pose::from_translation(Vec3::new(0.0, 6.0, 0.0)));
        steps(&mut hilly, 20);
        assert!(hilly.sees_thing(0, "bert"));
        // one who sees without end sees all there is, and one off the ground none of it
        let corner = Vec3::new(63.0, 0.0, 63.0);
        hilly.set_sight("bert", 1, f32::INFINITY);
        hilly.add_static("moon", 0, Mat4::from_translation(Vec3::new(1e7, 0.0, 0.0)), None);
        hilly.set_sight("moon", 2, 1e9);
        steps(&mut hilly, 20);
        assert!(hilly.sees(1, corner) && !hilly.sees(2, corner));
    }

    #[test]
    fn what_was_seen_is_remembered_and_what_has_gone_sees_nothing() {
        let mut world = field(0.0);
        let there = Vec3::new(0.0, 0.0, -30.0);
        assert!(!world.sees(0, there) && !world.has_seen(0, there), "nobody has looked yet");
        steps(&mut world, 1);
        assert!(world.sees(0, there) && world.has_seen(0, there) && !world.has_seen(1, there));
        world.remove_thing("anna");
        steps(&mut world, 20);
        assert!(!world.sees(0, there) && world.has_seen(0, there));
        world.remove_thing("bert");
        steps(&mut world, 20);
        assert!(!world.sees(1, Vec3::new(0.0, 0.0, 20.0)), "nobody is left to look");
        world.add_walker("bert", Vec3::new(0.0, 0.0, 20.0), 0.0);
        assert!(world.mistakes.is_empty());
        world.set_sight("carl", 0, 5.0);
        world.set_sight("bert", 32, 5.0);
        world.view_as(Some(40));
        assert_eq!(world.mistakes.len(), 3);
        assert_eq!(world.value("bert.seen"), None);
        world.view_as(Some(0));
        assert_eq!(world.value("bert.seen"), Some(0.0));
    }

    /// The ground is black, dim or as it was, and one of another side is drawn only where they are seen.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn only_what_a_side_sees_is_drawn() {
        let mut world = field(0.0);
        let post = world.add_mesh(Mesh::cuboid(Vec3::new(0.5, 3.0, 0.5), [0.8, 0.1, 0.1]));
        world.add_static("post", post, Mat4::from_translation(Vec3::new(4.0, 3.0, 20.0)), None);
        world.set_sight("post", 1, 0.0);
        world.camera.fixed = Some((Vec3::new(0.0, 60.0, -40.0), Vec3::new(0.0, 0.0, 0.0)));
        steps(&mut world, 1);
        let mut renderer = Renderer::offscreen();
        // how light the ground is by anna, and which things are in the picture
        let mut taken = |world: &World| {
            let picture = renderer.capture(world, 320, 180);
            let light: u32 = (150 * 320 + 100..150 * 320 + 140).map(|i| picture.rgba[i * 4 + 1] as u32).sum();
            let drawn: Vec<&str> = (1..=world.things.len()).filter(|&i| picture.ids.contains(&(i as u32))).map(|i| world.things[i - 1].name.as_str()).collect();
            (light / 40, drawn.join(" "))
        };
        let (all, drawn) = taken(&world);
        assert_eq!(drawn, "ground anna bert post");
        world.view_as(Some(0));
        assert_eq!(taken(&world), (all, drawn), "what is seen now is as it was");
        world.view_as(Some(1));
        let (black, drawn) = taken(&world);
        assert_eq!(drawn, "ground bert post");
        world.view_as(Some(0));
        world.remove_thing("anna");
        steps(&mut world, 40);
        let (dim, drawn) = taken(&world);
        assert_eq!(drawn, "ground", "nobody sees them");
        assert!(black * 4 < dim && dim * 3 < all * 2, "black {black}, dim {dim}, seen {all}");
    }
}
