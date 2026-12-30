//! Weather: rain and snow, how much cloud there is, and what it leaves on the ground and on people. The
//! game says what it is like now, in `World::weather`; how it looks is in `shader.wgsl`. Drops are
//! worked out from the time as they are drawn, so nothing is kept for them.

use rapier3d::glamx::{Mat4, Vec2, Vec3, camera};

use crate::{DT, World};

/// The weather now, each from 0 (none, as at the start) to 1 unless it says otherwise.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Weather {
    /// Cloud over the whole sky: the sun, its shadows and the stars go. At 0 a few clouds drift.
    pub overcast: f32,
    /// How much of the light the cloud swallows besides, and how early lamps are lit for it.
    pub gloom: f32,
    /// How many times thicker the haze is than on a clear day, less one: 1 is twice as thick.
    pub haze: f32,
    pub rain: f32,
    pub snow: f32,
    /// The wind that slants what falls and moves what grows (`World::sways`), in metres a second along x and z.
    pub wind: Vec2,
    /// How wet the ground and what lies open to the sky is; at 1 water stands in the hollows.
    pub wet: f32,
    /// How much snow lies on the ground, and on what faces up and is open to the sky.
    pub snowed: f32,
    /// Lightning: how bright it is just now, and the way it comes from. Its light takes the sun's place,
    /// in a world that has an hour.
    pub flash: f32,
    pub flash_from: Vec3,
}

/// What someone's clothes have been through, each from 0 to 1. See `World::set_worn`.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Worn {
    /// Wet up to here, as from wading: a share of the way from the soles to the top of the head.
    pub line: f32,
    /// Wet all over, as from rain.
    pub soak: f32,
    /// Snow caught on what faces up, and stuck to boots and legs.
    pub top: f32,
    pub legs: f32,
}

impl Worn {
    /// As the shader takes it, if it shows at all.
    pub(crate) fn told(&self) -> Option<[f32; 4]> {
        (self.line > 0.0 || self.soak.max(self.top).max(self.legs) > 0.01).then_some([self.line, self.soak, self.top, self.legs])
    }
}

/// Half the width of the square round the camera in which it is known what the rain reaches.
pub(crate) const OPEN_REACH: f32 = 24.0;
/// Metres above and below the camera that it is known for.
const OPEN_DEEP: f32 = 80.0;
/// That picture is drawn again when the camera has gone this far.
pub(crate) const OPEN_STEP: f32 = 4.0;
/// Side of that picture in pixels.
pub(crate) const OPEN_MAP: u32 = 1024;
/// Drops in the air and places being struck by one, in the hardest rain, and the flicks of a strike.
const DROPS: f32 = 8000.0;
const STRIKES: f32 = 1000.0;
const FLICKS: u32 = 3;
/// Flakes in the air in the heaviest snow.
const FLAKES: f32 = 8000.0;
/// Sides of the box round the camera that drops fall in: `shader.wgsl`'s `RAIN_BOX`.
const RAIN_BOX: f32 = 24.0;
/// And flakes: its `SNOW_BOX`.
const SNOW_BOX: f32 = 32.0;
/// The share of the wind that carries flakes, which are to be seen falling.
const DRIFTS: f32 = 0.4;
/// Seconds after which every drop and flake is back where it was: `shader.wgsl` gives them speeds to suit.
const ROUND: u64 = 128;
/// Metres a second that a drop falls, about, and a flake.
const FALL: [f32; 2] = [11.0, 1.4];

impl Weather {
    /// The way the rain falls, or the snow when there is more of that. The wind is taken in small steps,
    /// or what is kept of what the rain reaches would be drawn again every frame of a wind getting up.
    pub(crate) fn falling(&self) -> Vec3 {
        let wind = (self.wind * 4.0).round() / 4.0;
        if self.snow > self.rain {
            return Vec3::new(wind.x * DRIFTS, -FALL[1], wind.y * DRIFTS).normalize();
        }
        Vec3::new(wind.x, -FALL[0], wind.y).normalize()
    }

    /// Whether it matters what is open to the sky.
    pub(crate) fn reaches(&self) -> bool {
        [self.rain, self.snow, self.wet, self.snowed].iter().any(|&much| much > 0.0)
    }

    /// Vertices to draw for the drops, for where they strike, and for flakes.
    pub(crate) fn drops(&self) -> [u32; 3] {
        let share = self.rain.clamp(0.0, 1.0);
        [(DROPS * share) as u32 * 6, (STRIKES * share) as u32 * 6 * FLICKS, (FLAKES * self.snow.clamp(0.0, 1.0)) as u32 * 6]
    }

    /// The share of the light left to the sun.
    pub(crate) fn sun_left(&self) -> f32 {
        1.0 - self.overcast.clamp(0.0, 1.0) * (0.7 + 0.25 * self.gloom.clamp(0.0, 1.0))
    }
}

/// The rain's own view of the square round `at`, looking the way it falls, and the metres from the
/// near side of what it sees to the far one.
pub(crate) fn rain_view(falling: Vec3, at: Vec3) -> (Mat4, f32) {
    let view = camera::rh::view::look_at_mat4(-falling * 100.0, Vec3::ZERO, Vec3::Z);
    let (c, r) = (view.transform_point3(at), OPEN_REACH);
    let near = -c.z - OPEN_DEEP;
    let shape = camera::rh::proj::directx::orthographic(c.x - r, c.x + r, c.y - r, c.y + r, near, near + 2.0 * OPEN_DEEP);
    (shape * view, 2.0 * OPEN_DEEP)
}

impl World {
    /// Carry the drops along the wind. Every place in the box is as good as another, so only where
    /// in it they have got to is kept.
    pub(crate) fn blow(&mut self) {
        let wind = self.weather.wind * DT;
        let [drops, flakes] = self.blown;
        self.blown = [(drops, wind, RAIN_BOX), (flakes, wind * DRIFTS, SNOW_BOX)]
            .map(|(at, by, size)| (at + by).rem_euclid(Vec2::splat(size)));
    }

    /// How far drops have blown, and flakes.
    pub(crate) fn blown(&self) -> [f32; 4] {
        let [drops, flakes] = self.blown;
        [drops.x, drops.y, flakes.x, flakes.y]
    }

    /// How many seconds they have fallen.
    pub(crate) fn fallen(&self) -> f32 {
        (self.frame % (ROUND * 60)) as f32 * DT
    }

    /// Show what the clothes of a thing with bones (a character of `Skin`) have been through: dark and
    /// shining where they are wet, white where snow has stuck. It stays until the next call; the default is dry.
    pub fn set_worn(&mut self, name: &str, worn: Worn) {
        match self.things.iter_mut().find(|t| t.name == name) {
            Some(thing) => thing.worn = worn,
            None => self.unknown("set_worn", name),
        }
    }

    /// Tell the game something at its next step, as a script's `tell` line does: a name and a word. It is
    /// written down for the bug key, so what a game does otherwise when it is played than in a script
    /// goes through here, or its reports do not replay.
    pub fn tell(&mut self, name: &str, what: &str) {
        self.told.insert(name.into(), what.into());
    }

    /// What a script's `tell` line said of this name, once: for a game to be told by its tests what
    /// a player would have to wait for. A name nobody asks for is a mistake.
    pub fn told(&mut self, name: &str) -> Option<String> {
        self.told.remove(name)
    }
}

#[cfg(test)]
mod tests {
    use rapier3d::glamx::Mat4;

    use super::*;
    use crate::{Renderer, Terrain, run_script};

    #[test]
    fn the_rains_view_looks_the_way_it_falls() {
        for wind in [Vec2::ZERO, Vec2::new(2.2, 0.9)] {
            let falling = Weather { rain: 1.0, wind, ..Default::default() }.falling();
            assert!(falling.y < -0.9 && falling.is_normalized());
            let eye = Vec3::new(100.0, 20.0, -50.0);
            let (view, range) = rain_view(falling, eye);
            let (here, below) = (view.project_point3(eye), view.project_point3(eye + falling * 8.0));
            assert!(here.truncate().length() < 1e-3 && (here.z - 0.5).abs() < 1e-3, "{here}");
            assert!((below.x - here.x).abs() < 1e-3 && (below.y - here.y).abs() < 1e-3, "a drop stays on its line: {below}");
            assert!(((below.z - here.z) * range - 8.0).abs() < 0.01, "depth is metres of the way down");
        }
        // a wind getting up does not change the view at every step
        let of = |x| Weather { wind: Vec2::new(x, 0.0), ..Default::default() }.falling();
        assert_eq!(of(1.0), of(1.05));
        assert_ne!(of(1.0), of(1.3));
    }

    #[test]
    fn a_script_tells_the_game_and_reads_the_weather() {
        let game = || {
            let mut world = World::new();
            world.set_terrain(Terrain::from_fn(16, 2.0, |_, _| 0.0));
            world.add_player(Vec3::ZERO, 0.0);
            world.on_step(|w| {
                if let Some(how) = w.told("rain") {
                    w.weather.rain = how.parse().unwrap_or(0.0);
                    w.set_worn("player", Worn { soak: 0.5, line: 0.25, ..Default::default() });
                }
            });
            world
        };
        let script = "wait 5\nexpect rain 0\nexpect player.soak 0\ntell rain 0.75\nwait 1\nexpect rain 0.75\n\
                      expect player.soak 0.5\nexpect player.line 0.25\nexpect wet 0\nwait 60\nexpect rain 0.75";
        assert_eq!(run_script(game(), script), 0);
        assert_ne!(run_script(game(), "tell rian 1\nwait 1"), 0, "a name nobody asks for is a mistake");
    }

    /// Rain falls in the open and not under a roof, and the ground under the roof stays dry.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn it_rains_outside_and_not_under_a_roof() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(64, 2.0, |_, _| 0.0));
        world.add_box("roof", Vec3::new(0.0, 4.0, 0.0), Vec3::new(14.0, 0.2, 14.0), [0.5; 3], false);
        let mut renderer = Renderer::offscreen();
        // looking along the ground under the roof, and along the same ground beside it
        let views = [0.0, 60.0].map(|x| (Vec3::new(x, 1.6, -6.0), Vec3::new(x, 0.6, 0.0)));
        let mut differ = |world: &mut World, view, change: Weather| {
            world.camera.fixed = Some(view);
            world.weather = Weather::default();
            let dry = renderer.capture(world, 320, 180);
            world.weather = change;
            let wet = renderer.capture(world, 320, 180);
            // the near half of the ground
            (100 * 320..180 * 320).filter(|i| (0..3).any(|c| dry.rgba[4 * i + c].abs_diff(wet.rgba[4 * i + c]) > 6)).count()
        };
        let rain = Weather { rain: 1.0, ..Default::default() };
        let [under, open] = views.map(|view| differ(&mut world, view, rain));
        assert!(under == 0 && open > 100, "rain: {under} under the roof, {open} in the open");
        let wet = Weather { wet: 1.0, ..Default::default() };
        let [under, open] = views.map(|view| differ(&mut world, view, wet));
        assert!(under < 50 && open > 15_000, "wet ground: {under} under the roof, {open} in the open");
        let snow = Weather { snow: 1.0, ..Default::default() };
        let [under, open] = views.map(|view| differ(&mut world, view, snow));
        assert!(under == 0 && open > 30, "snow: {under} under the roof, {open} in the open");
        let lying = Weather { snowed: 1.0, ..Default::default() };
        let [under, open] = views.map(|view| differ(&mut world, view, lying));
        assert!(under < 50 && open > 15_000, "lying snow: {under} under the roof, {open} in the open");
    }

    /// What is taken out of a batch leaves no dry patch behind it, and what is put in makes one.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn snow_lies_where_scenery_was_and_not_under_what_is_new() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(64, 2.0, |_, _| 0.0));
        let crown = world.add_mesh(crate::Mesh::cuboid(Vec3::new(14.0, 0.2, 14.0), [0.5; 3]));
        let over = Mat4::from_translation(Vec3::Y * 4.0);
        let trees = world.add_batch(crate::Batch {
            name: "crown".into(),
            levels: vec![(crown, 100.0)],
            instances: vec![over],
            look: crate::Look::Plain,
            shadows: true,
        });
        world.camera.fixed = Some((Vec3::new(0.0, 1.6, -6.0), Vec3::new(0.0, 0.6, 0.0)));
        world.weather = Weather { snowed: 1.0, ..Default::default() };
        let mut renderer = Renderer::offscreen();
        let mut white = |world: &World| {
            let seen = renderer.capture(world, 320, 180);
            (100 * 320..180 * 320).filter(|i| (0..3).all(|c| seen.rgba[4 * i + c] > 150)).count()
        };
        let before = white(&world);
        world.set_instance(trees, 0, Mat4::ZERO);
        let felled = white(&world);
        world.set_instance(trees, 0, over);
        let again = white(&world);
        assert!(before < 50 && felled > 15_000 && again < 50, "{before} {felled} {again}");
    }

    /// Lightning lights a night from its own side.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn lightning_lights_the_night() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(64, 2.0, |_, _| 0.0));
        world.camera.fixed = Some((Vec3::new(0.0, 2.0, 0.0), Vec3::new(0.0, 0.0, 8.0)));
        world.hour = Some(0.0);
        let mut renderer = Renderer::offscreen();
        let mut light = |world: &World| renderer.capture(world, 320, 180).rgba.iter().map(|&v| v as u64).sum::<u64>() / 320 / 180;
        world.weather = Weather { overcast: 1.0, gloom: 1.0, ..Default::default() };
        let dark = light(&world);
        (world.weather.flash, world.weather.flash_from) = (1.0, Vec3::new(1.0, 1.0, 0.0));
        let lit = light(&world);
        assert!(lit > dark + 100, "{dark} {lit}");
    }

    /// Cloud takes the sun's light and its shadows, at any hour.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn an_overcast_sky_is_grey_and_dimmer() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(64, 2.0, |_, _| 0.0));
        world.camera.fixed = Some((Vec3::new(0.0, 2.0, 0.0), Vec3::new(0.0, 3.0, 8.0)));
        let mut renderer = Renderer::offscreen();
        for hour in [None, Some(12.0)] {
            world.hour = hour;
            world.weather = Weather::default();
            let fair = renderer.capture(&world, 320, 180);
            world.weather = Weather { overcast: 1.0, gloom: 1.0, ..Default::default() };
            let dull = renderer.capture(&world, 320, 180);
            let sum = |f: &crate::render::Frame, y: usize, c: usize| {
                (0..320).map(|x| f.rgba[4 * (y * 320 + x) + c] as i32).sum::<i32>() / 320
            };
            assert!(sum(&dull, 170, 1) < sum(&fair, 170, 1) * 3 / 4, "{hour:?}: the ground is as light as in the sun");
            let blue = |f| sum(f, 10, 2) - sum(f, 10, 0);
            assert!(blue(&dull) < blue(&fair) / 2, "{hour:?}: the sky is blue: {} {}", blue(&dull), blue(&fair));
        }
    }

    /// Wet clothes are darker, up to the line and no farther.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn clothes_are_dark_up_to_the_line() {
        let mut world = World::new();
        let mut mesh = crate::Mesh::cuboid(Vec3::new(0.4, 1.0, 0.1), [0.6; 3]);
        mesh.pulled = vec![crate::world::Pulled { bones: [0; 4], weights: [1.0, 0.0, 0.0, 0.0], hair: 0.0 }; mesh.vertices.len()].into();
        let mesh = world.add_mesh(mesh);
        world.add_static("anna", mesh, Mat4::from_translation(Vec3::Z * 3.0), None);
        world.set_bones("anna", vec![Mat4::IDENTITY]);
        world.camera.fixed = Some((Vec3::ZERO, Vec3::Z));
        let mut renderer = Renderer::offscreen();
        let mut light = |world: &World| {
            let frame = renderer.capture(world, 320, 180);
            // above and below the middle
            [60, 120].map(|y| frame.rgba[4 * (y * 320 + 160) + 1] as i32)
        };
        let dry = light(&world);
        world.set_worn("anna", Worn { line: 0.5, ..Default::default() });
        let waded = light(&world);
        assert!(waded[0] == dry[0] && waded[1] < dry[1] - 15, "{dry:?} {waded:?}");
        world.set_worn("anna", Worn { soak: 1.0, ..Default::default() });
        let soaked = light(&world);
        assert!(soaked[0] < dry[0] - 15 && soaked[1] < dry[1] - 15, "{dry:?} {soaked:?}");
    }
}
