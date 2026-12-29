//! The playable window: a splash at once, which keeps moving while the world is made and fades into
//! it, then WASD, Shift, Space, mouse to look, Esc to leave. A gamepad works as well:
//! left stick to move, right stick to look, the bottom face button to jump, the right trigger or
//! the left stick pressed in to run. Every key and button is handed to the world by name, with the
//! sticks, the pointer and the wheel; `World::controls` says which move the player. Minimised,
//! nothing is drawn or heard and the world stands still. F8 saves a bug report (see `report.rs`), and so
//! does a crash.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use gilrs::{Axis, EventType, Gilrs};
use rapier3d::glamx::Vec2;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, RawKeyEvent, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::window::{CursorGrabMode, Fullscreen, Icon, Window, WindowId};

use crate::front::{self, Art, Front, Moment};
use crate::hud::{Painter, on_screen, screen_of};
use crate::loading;
use crate::report::{self, Recorder};
use crate::shortcuts::Shortcuts;
use crate::sound::Output;
use crate::render::Card;
use crate::{DT, Input, Renderer, World};

/// How far from centre a stick must be pushed to count: worn sticks do not rest at zero.
const DEAD: f32 = 0.2;
/// Seconds the steps for one picture may take before it is drawn.
const LONG: f32 = 0.025;
/// Seconds the splash takes to fade into the game.
const FADE: f32 = 0.3;
/// Seconds a note of the engine's stays up.
const NOTE: f32 = 4.0;

/// The time the world still has to move after a picture that took `elapsed` more.
fn owing(owed: f32, elapsed: f32, speed: f32, most: u32) -> f32 {
    (owed + elapsed * speed.max(0.0)).min(most.max(1) as f32 * DT)
}

/// What it still has to move after a step, where the steps for this picture have taken `spent` so far. Once
/// that is `LONG` the picture goes first and the rest is let go: a step that takes nearly as long as it moves
/// the world would else be owed more of them with every picture, up to all there may be for one.
fn left(owed: f32, spent: f32) -> f32 {
    if spent < LONG { owed - DT } else { (owed - DT).rem_euclid(DT) }
}

/// Nothing inside the dead zone, and the rest of the travel rescaled to start from zero.
pub(crate) fn dead_zone(x: f32, y: f32) -> Vec2 {
    let length = x.hypot(y);
    if length <= DEAD {
        return Vec2::ZERO;
    }
    let scale = ((length - DEAD) / (1.0 - DEAD)).min(1.0) / length;
    Vec2::new(x, y) * scale
}

/// The wheel's notches; a touchpad gives pixels, of which forty are taken for one.
fn notches(delta: MouseScrollDelta) -> f32 {
    match delta {
        MouseScrollDelta::LineDelta(_, y) => y,
        MouseScrollDelta::PixelDelta(at) => at.y as f32 / 40.0,
    }
}

/// A check run is silent, as it leaves the mouse alone.
fn loudness(stop_after: Option<u32>) -> f32 {
    if stop_after.is_some() { 0.0 } else { 1.0 }
}

/// Hide the pointer and keep it in the window, or give it back.
fn point(window: &Window, free: bool) {
    let _ = grab(free, |mode| window.set_cursor_grab(mode));
    window.set_cursor_visible(free);
}

/// Keep the pointer in the window: confined where the system can, as Windows does, else locked
/// where it is, as macOS has it.
fn grab<E>(free: bool, mut set: impl FnMut(CursorGrabMode) -> Result<(), E>) -> Result<(), E> {
    if free {
        return set(CursorGrabMode::None);
    }
    set(CursorGrabMode::Confined).or_else(|_| set(CursorGrabMode::Locked))
}

/// In the middle of its screen: left to the system a window opens off to one side, and on a small
/// screen part of it is under the taskbar.
fn centre(window: &Window) {
    let Some(screen) = window.current_monitor() else { return };
    let (whole, part, from) = (screen.size(), window.outer_size(), screen.position());
    let half = |whole: u32, part: u32| (whole.saturating_sub(part) / 2) as i32;
    window.set_outer_position(winit::dpi::PhysicalPosition::new(from.x + half(whole.width, part.width), from.y + half(whole.height, part.height)));
}

/// Fill the screen with the window, or put it back: at `size` pixels, in the middle, if one is asked.
fn fill(window: &Window, full: bool, size: Option<[u32; 2]>) {
    window.set_fullscreen(full.then_some(Fullscreen::Borderless(None)));
    if let (false, Some([width, height])) = (full, size) {
        window.set_maximized(false);
        let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(width, height));
        centre(window);
    }
}

/// A key going down or up. True closes the window.
fn key(world: &mut World, code: KeyCode, down: bool) -> bool {
    if code == KeyCode::Escape && down && !world.keeps_escape {
        return true;
    }
    button(world, &format!("{code:?}"), down);
    false
}

fn button(world: &mut World, name: &str, down: bool) {
    if down { world.hold(name) } else { world.release(name) }
}

/// Where pictures go: the window's surface, or, with no window, one that nobody sees.
enum Target {
    Surface(wgpu::Surface<'static>),
    Unseen(wgpu::Texture),
    /// On Android, while the game is not in front and has no surface.
    Gone,
}

impl Target {
    /// Draw one picture with `draw`, and show it. An error when none could be taken, true when the
    /// surface has to be set up anew.
    fn show(&self, queue: &wgpu::Queue, draw: impl FnOnce(&wgpu::Texture)) -> Result<(), bool> {
        use wgpu::CurrentSurfaceTexture as Next;
        match self {
            Target::Gone => return Err(false),
            Target::Unseen(texture) => draw(texture),
            Target::Surface(surface) => match surface.get_current_texture() {
                Next::Success(texture) | Next::Suboptimal(texture) => {
                    draw(&texture.texture);
                    queue.present(texture);
                }
                Next::Outdated | Next::Lost => return Err(true),
                _ => return Err(false),
            },
        }
        Ok(())
    }
}

/// The splash and all it takes to draw it, so that a thread can.
struct Splash {
    front: Front,
    art: Art,
    painter: Painter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// When it went up, and how far the bar has got.
    up: Instant,
    done: f32,
    /// Pictures of it shown while loading, when the last was and the longest wait between two.
    frames: u32,
    last: Instant,
    longest: f32,
}

impl Splash {
    fn new(front: &Front, device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat, height: u32) -> Splash {
        Splash {
            front: front.clone(),
            art: Art::new(front, height),
            painter: Painter::new(device, queue, format),
            device: device.clone(),
            queue: queue.clone(),
            up: Instant::now(),
            done: 0.04,
            frames: 0,
            last: Instant::now(),
            longest: 0.0,
        }
    }

    /// Paint it as it is now over a picture, on `page`, a world of its own to write on.
    fn paint(&mut self, page: &mut World, doing: &'static str, solid: f32, on: &wgpu::Texture) {
        page.hud.screen = screen_of(on.width(), on.height());
        let at = Moment { t: self.up.elapsed().as_secs_f32(), done: self.done, doing, solid };
        front::splash(page, &self.front, &self.art, at);
        self.painter.paint(&self.device, &self.queue, &page.hud, on);
    }

    /// Show a moment of it, `stage` of loading. False if the window could not take one.
    fn show(&mut self, page: &mut World, target: &Target, stage: usize) -> bool {
        let queue = self.queue.clone();
        let shown = target.show(&queue, |on| self.paint(page, front::STAGES[stage].0, 1.0, on)).is_ok();
        if shown {
            self.waited();
        }
        shown
    }

    fn waited(&mut self) {
        self.longest = self.longest.max(self.last.elapsed().as_secs_f32());
        self.last = Instant::now();
    }

    /// Keep it moving until told to stop: the work of a thread of its own, while the thread that
    /// will hold the world, which cannot be handed over, makes it.
    fn keep_moving(mut self, target: &Target, stage: &AtomicUsize, stop: &AtomicBool) -> Splash {
        let mut page = World::new();
        let (mut at, mut told, mut since, mut from) = (0, 0.0, Instant::now(), self.done);
        while !stop.load(Relaxed) {
            if (stage.load(Relaxed), loading::told()) != (at, told) {
                (at, told, since, from) = (stage.load(Relaxed), loading::told(), Instant::now(), self.done);
            }
            self.done = front::progress(at, told, from, since.elapsed().as_secs_f32());
            if self.show(&mut page, target, at) {
                self.frames += 1;
                // with no screen to wait for: wait for the card, or pictures pile up on a slow one,
                // then as long as a screen would
                if matches!(target, Target::Unseen(_)) {
                    self.device.poll(wgpu::PollType::wait_indefinitely()).expect("the graphics device stopped");
                    std::thread::sleep(Duration::from_millis(16));
                }
            } else {
                // hidden, or a size it has not been told of yet
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        self
    }
}

/// The splash moving on a thread of its own.
struct Moving {
    /// Which of `front::STAGES` loading has come to.
    stage: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<Splash>,
}

impl Moving {
    fn start(splash: Splash, target: Arc<Target>) -> Moving {
        let stage = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let (told, ended) = (stage.clone(), stop.clone());
        let thread = std::thread::spawn(move || splash.keep_moving(&target, &told, &ended));
        Moving { stage, stop, thread }
    }

    /// Have it stop and give back the splash and the window. A splash that failed gives none, which
    /// is no reason not to play.
    fn end(self) -> Option<Splash> {
        self.stop.store(true, Relaxed);
        self.thread.join().ok()
    }
}

/// The splash going, over the first pictures of the game.
struct Fade {
    splash: Splash,
    page: World,
    since: Option<Instant>,
}

impl Fade {
    /// Lay it over a picture of the game, thinner each time. False once it is gone.
    fn over(&mut self, on: &wgpu::Texture) -> bool {
        let solid = 1.0 - self.since.get_or_insert_with(Instant::now).elapsed().as_secs_f32() / FADE;
        if solid <= 0.0 {
            return false;
        }
        self.splash.done = 1.0;
        self.splash.paint(&mut self.page, "", solid, on);
        true
    }
}

struct Screen {
    /// None for `--smoke`, which opens none.
    window: Option<Arc<Window>>,
    target: Arc<Target>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    /// The card, while the splash is up and there is no world yet to say what a renderer is to be
    /// built for: built before, it would be built a second time as soon as there is one.
    card: Option<Card>,
    drawing: Option<Drawing>,
}

/// What draws the world, and what of the window's size it draws into.
struct Drawing {
    renderer: Renderer,
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
}

impl Screen {
    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        (self.config.width, self.config.height) = (width, height);
        if let Target::Surface(surface) = &*self.target {
            surface.configure(&self.device, &self.config);
        }
        if let Some(Drawing { renderer, color, depth }) = &mut self.drawing {
            (*depth, *color) = (renderer.depth_view(width, height), renderer.color_view(width, height));
        }
    }

    /// Have the renderer as the world's settings ask, and its targets with it: built here, the first
    /// time there is a world to ask.
    fn fit(&mut self, world: &World) {
        let (width, height) = (self.config.width, self.config.height);
        let targets = |renderer: &Renderer| (renderer.color_view(width, height), renderer.depth_view(width, height));
        if let Some(card) = self.card.take() {
            let renderer = Renderer::fitted(card, world);
            let (color, depth) = targets(&renderer);
            self.drawing = Some(Drawing { renderer, color, depth });
        }
        if let Some(Drawing { renderer, color, depth }) = &mut self.drawing
            && renderer.fit_soon(world)
        {
            (*color, *depth) = targets(renderer);
        }
    }
}

/// What happened to the keyboard while a game was played, for faults that only show then: focus,
/// the keys that change other keys, controllers and long freezes, never what is typed. It is written
/// only if a file named as the program with `.input.log` is there already, beside it.
struct Diary {
    file: Option<std::fs::File>,
    /// The keys down as each device has sent them: only changes are written.
    held: Vec<(DeviceId, KeyCode)>,
    /// What Windows and the game last disagreed about, and when they were last asked.
    differ: Vec<KeyCode>,
    asked: Option<Instant>,
}

/// The keys a game is played with, and their numbers to Windows. Nothing else is written down.
const WATCHED: [(KeyCode, i32); 12] = [
    (KeyCode::KeyW, 0x57),
    (KeyCode::KeyA, 0x41),
    (KeyCode::KeyS, 0x53),
    (KeyCode::KeyD, 0x44),
    (KeyCode::Space, 0x20),
    (KeyCode::ShiftLeft, 0xA0),
    (KeyCode::ShiftRight, 0xA1),
    (KeyCode::ControlLeft, 0xA2),
    (KeyCode::AltLeft, 0xA4),
    (KeyCode::AltRight, 0xA5),
    (KeyCode::SuperLeft, 0x5B),
    (KeyCode::SuperRight, 0x5C),
];

#[cfg(windows)]
#[link(name = "user32")]
unsafe extern "system" {
    fn GetAsyncKeyState(key: i32) -> i16;
    fn keybd_event(key: u8, scan: u8, flags: u32, extra: usize);
    fn DisableProcessWindowsGhosting();
}

/// A keyboard that drops off the machine never says its keys came up, and Windows goes on having
/// them down in every program: say it for it.
fn let_go_in_windows() {
    #[cfg(windows)]
    for (_, number) in WATCHED {
        // SAFETY: any key number may be asked about, and 2 says only that it came up
        unsafe {
            if GetAsyncKeyState(number) < 0 {
                keybd_event(number as u8, 0, 2, 0);
            }
        }
    }
}

impl Diary {
    fn open() -> Diary {
        let path = std::env::current_exe().map(|exe| exe.with_extension("input.log"));
        Diary::of(path.ok().and_then(|path| std::fs::OpenOptions::new().append(true).open(path).ok()))
    }

    fn of(file: Option<std::fs::File>) -> Diary {
        Diary { file, held: Vec::new(), differ: Vec::new(), asked: None }
    }

    /// A key as the device itself sent it: what has no device was sent by a program.
    fn raw(&mut self, device: DeviceId, code: KeyCode, down: bool) {
        let was = self.held.contains(&(device, code));
        if self.file.is_none() || was == down || !WATCHED.iter().any(|&(k, _)| k == code) {
            return;
        }
        if down {
            self.held.push((device, code));
        } else {
            self.held.retain(|&k| k != (device, code));
        }
        #[cfg(windows)]
        let from = winit::platform::windows::DeviceIdExtWindows::persistent_identifier(&device);
        #[cfg(not(windows))]
        let from: Option<String> = None;
        // the path says who made it and which of theirs it is
        let from = from.as_deref().map_or("a program", |path| path.split('#').nth(1).unwrap_or(path));
        self.note(format_args!("{code:?} {} from {from}", if down { "down" } else { "up" }));
    }

    /// Once a second: where Windows has a key down and the game has it up, or the other way about.
    fn compare(&mut self, world: &World) {
        if self.file.is_none() || self.asked.is_some_and(|at| at.elapsed() < Duration::from_secs(1)) {
            return;
        }
        self.asked = Some(Instant::now());
        #[cfg(windows)]
        for (code, number) in WATCHED {
            // SAFETY: any key number may be asked about
            let system = unsafe { GetAsyncKeyState(number) } < 0;
            let ours = world.keys_down.iter().any(|name| *name == format!("{code:?}"));
            let differ = system != ours;
            if differ != self.differ.contains(&code) {
                if differ {
                    self.differ.push(code);
                } else {
                    self.differ.retain(|&k| k != code);
                }
                self.note(format_args!("{code:?}: Windows has it {}, the game {}", if system { "down" } else { "up" }, if ours { "down" } else { "up" }));
            }
        }
        #[cfg(not(windows))]
        let _ = world;
    }

    fn note(&mut self, what: std::fmt::Arguments) {
        if let Some(file) = &mut self.file {
            let at = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |t| t.as_secs()) % 86400;
            let _ = std::io::Write::write_fmt(file, format_args!("{:02}:{:02}:{:02}Z {what}\n", at / 3600, at / 60 % 60, at % 60));
        }
    }
}

struct App {
    /// Empty until the game's own has been made, behind the splash.
    world: World,
    build: Option<Box<dyn FnOnce() -> World>>,
    front: Front,
    /// The splash while the world is made, then its fading. While it moves, the window is its
    /// thread's: nothing else may draw to it or change its size.
    moving: Option<Moving>,
    fade: Option<Fade>,
    /// How many times round the splash has been, and how long it took to be up.
    waited: u32,
    splashed: f32,
    /// Pictures of the splash shown while loading, and the longest wait between two, in seconds.
    splash_frames: u32,
    splash_gap: f32,
    /// The longest the system waited for the window's answer as the world was made, in seconds.
    unanswered: f32,
    screen: Option<Screen>,
    /// What the window's surface was made by, to make another on Android.
    instance: Option<wgpu::Instance>,
    /// Whether the pointer was last left free, and the window filling the screen.
    freed: bool,
    filled: bool,
    /// The resolution the window was last shaped for.
    sized: Option<[u32; 2]>,
    /// Minimised.
    away: bool,
    pads: Option<Gilrs>,
    audio: Option<Output>,
    last: Instant,
    owed: f32,
    /// Seconds from one picture to the next of late.
    pace: f32,
    /// Words of the engine's own over the picture, and since when.
    note: Option<(World, Instant)>,
    /// Where bug reports go.
    reports: PathBuf,
    /// WAYFIRE_FRAMES=N closes after N frames and prints the frame rate, for checks.
    stop_after: Option<u32>,
    /// The system shortcuts that playing would set off, put away while the game has the focus.
    shortcuts: Shortcuts,
    diary: Diary,
    drawn: u32,
    started: Instant,
    /// How long the first picture of the game took: the world is made and goes to the card by then.
    loading: f32,
}

impl App {
    fn new(front: Front, build: Option<Box<dyn FnOnce() -> World>>, stop_after: Option<u32>) -> App {
        App {
            world: World::new(),
            build,
            front,
            moving: None,
            fade: None,
            waited: 0,
            shortcuts: Shortcuts::default(),
            diary: if stop_after.is_none() { Diary::open() } else { Diary::of(None) },
            splashed: 0.0,
            splash_frames: 0,
            splash_gap: 0.0,
            unanswered: 0.0,
            screen: None,
            instance: None,
            freed: false,
            filled: false,
            sized: None,
            away: false,
            pads: None,
            audio: None,
            last: Instant::now(),
            owed: 0.0,
            pace: 0.0,
            note: None,
            reports: "reports".into(),
            stop_after,
            drawn: 0,
            started: Instant::now(),
            loading: 0.0,
        }
    }

    /// Put the splash up, on the window if there is one, and set it moving.
    fn splash_up(
        &mut self,
        window: Option<Arc<Window>>,
        target: Target,
        card: Card,
        config: wgpu::SurfaceConfiguration,
    ) {
        let mut splash = Splash::new(&self.front, &card.device, &card.queue, card.painted(), config.height);
        let target = Arc::new(target);
        splash.show(&mut World::new(), &target, 0);
        if let Some(window) = &window {
            centre(window);
            window.set_visible(true);
        }
        splash.show(&mut World::new(), &target, 0);
        self.splashed = self.started.elapsed().as_secs_f32();
        // the waits are counted from when it can be seen
        (splash.last, splash.longest) = (Instant::now(), 0.0);
        self.screen = Some(Screen { window, target: target.clone(), config, device: card.device.clone(), card: Some(card), drawing: None });
        // it moves from here on, also while the window system settles the new window
        self.moving = Some(Moving::start(splash, target));
    }

    /// Go on to the world that this one gives way to, behind the splash again.
    fn again(&mut self, make: crate::again::Make) {
        if let Some(screen) = &self.screen
            && let Some(Drawing { renderer, .. }) = &screen.drawing
        {
            let splash = Splash::new(&self.front, &renderer.device, &renderer.queue, renderer.painter.format, screen.config.height);
            self.moving = Some(Moving::start(splash, screen.target.clone()));
        }
        // the old one's sounds end with it
        self.audio = None;
        let old = std::mem::take(&mut self.world);
        self.begin(Box::new(move || old.followed_by(make)));
        self.owed = 0.0;
    }

    /// One turn of the loop: the pads, the world's steps, the sound and a picture. False to leave.
    fn frame(&mut self) -> bool {
        if let Some(make) = self.world.next.take() {
            self.again(make);
        }
        let Some(screen) = &mut self.screen else { return true };
        // ponytail: asked once a second, as a phone turned right round sends nothing that says its
        // cutout is now at the other end; on Android's word of it if a second is seen to be long
        #[cfg(target_os = "android")]
        {
            if self.drawn % 60 == 0 {
                crate::android::ask_cutout();
            }
            self.world.cutout = crate::android::cutout();
        }
        // the keys and the mouse reach the world as they happen; the step adds what they ask of the player
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |since| since.as_secs());
        self.world.set_clock(now);
        // a pad's state is only brought up to date by taking its events
        if let Some(pads) = &mut self.pads {
            while let Some(event) = pads.next_event() {
                match event.event {
                    EventType::ButtonPressed(b, _) => button(&mut self.world, &format!("Pad{b:?}"), true),
                    EventType::ButtonReleased(b, _) => button(&mut self.world, &format!("Pad{b:?}"), false),
                    EventType::Connected => self.diary.note(format_args!("controller connected: {}", pads.gamepad(event.id).name())),
                    EventType::Disconnected => {
                        self.diary.note(format_args!("controller gone"));
                        self.world.keys_down.retain(|k| !k.starts_with("Pad"));
                        self.world.keys_dropped.retain(|k| !k.starts_with("Pad"));
                    }
                    _ => {}
                }
            }
        }
        let pad = self.pads.as_ref().and_then(|p| p.gamepads().next()).map(|(_, pad)| pad);
        let stick = |x, y| pad.map_or(Vec2::ZERO, |pad| dead_zone(pad.value(x), pad.value(y)));
        self.world.sticks = [stick(Axis::LeftStickX, Axis::LeftStickY), stick(Axis::RightStickX, Axis::RightStickY)];
        // the world always moves in whole frames of 1/60 s, whatever the screen does; with no screen
        // it moves one to a picture
        self.owed = match screen.window {
            Some(_) => owing(self.owed, self.last.elapsed().as_secs_f32(), self.world.speed, self.world.most_steps),
            None => DT,
        };
        let took = self.last.elapsed().as_secs_f32();
        self.pace += (took - self.pace) * if self.drawn < 20 { 0.5 } else { 0.05 };
        self.last = Instant::now();
        if screen.window.is_some() {
            self.world.frame_seconds = self.pace;
        }
        let began = Instant::now();
        while self.owed >= DT && !self.world.quitting && self.world.next.is_none() {
            self.world.step(&Input::default());
            self.owed = left(self.owed, began.elapsed().as_secs_f32());
        }
        if self.world.quitting {
            return false;
        }
        // a check run leaves the mouse and the screen alone
        let window = screen.window.as_ref().filter(|_| self.stop_after.is_none());
        if self.world.free_mouse != self.freed {
            self.freed = self.world.free_mouse;
            // what it moved while free is not a turn of the camera
            self.world.drag_new = Vec2::ZERO;
            if let Some(window) = window {
                point(window, self.freed);
            }
        }
        if (self.world.fullscreen, self.world.resolution) != (self.filled, self.sized) {
            (self.filled, self.sized) = (self.world.fullscreen, self.world.resolution);
            if let Some(window) = window {
                fill(window, self.filled, self.sized);
            }
        }
        let heard = std::mem::take(&mut self.world.sounds.new);
        if let Some(audio) = &mut self.audio {
            audio.update(&self.world, &heard);
        }
        screen.fit(&self.world);
        let size = (screen.config.width, screen.config.height);
        let Some(Drawing { renderer, color, depth }) = &mut screen.drawing else { return true };
        let queue = renderer.queue.clone();
        let shown = screen.target.show(&queue, |on| {
            let view = on.create_view(&Default::default());
            renderer.draw(&self.world, size, color, Some(&view), None, depth);
            renderer.overlay(&self.world, on);
            if let Some(fade) = &mut self.fade
                && !fade.over(on)
            {
                self.fade = None;
            }
            if let Some((note, since)) = &mut self.note {
                note.hud.screen = self.world.hud.screen;
                renderer.overlay(note, on);
                if since.elapsed().as_secs_f32() > NOTE {
                    self.note = None;
                }
            }
        });
        match shown {
            Ok(()) => {
                self.drawn += 1;
                if self.drawn == 1 {
                    if let Some(Fade { splash, .. }) = &mut self.fade {
                        // the wait for the game's first picture counts too
                        splash.waited();
                        (self.splash_frames, self.splash_gap) = (splash.frames, splash.longest);
                    }
                    // the frame rate is counted from here, not from the loading
                    self.loading = self.started.elapsed().as_secs_f32();
                    self.started = Instant::now();
                }
            }
            Err(true) => screen.resize(size.0, size.1),
            Err(false) => {}
        }
        // with no screen, wait for the card, or pictures pile up and the rate is that of asking
        if screen.window.is_none() {
            screen.device.poll(wgpu::PollType::wait_indefinitely()).expect("the graphics device stopped");
        }
        if self.stop_after.is_some_and(|n| self.drawn >= n) {
            let fps = (self.drawn - 1) as f32 / self.started.elapsed().as_secs_f32();
            println!(
                "{} frames={} splash_s={:.1} first_frame_s={:.1} splash_frames={} splash_gap_ms={:.0} unanswered_ms={:.0} fps={fps:.0} world_frames={} audio={} pad={} size={}x{}",
                if screen.window.is_some() { "window" } else { "smoke" },
                self.drawn, self.splashed, self.loading, self.splash_frames, 1000.0 * self.splash_gap, 1000.0 * self.unanswered, self.world.frame,
                self.audio.is_some(), pad.is_some(), size.0, size.1,
            );
            return false;
        }
        true
    }

    /// Make the world, with the splash moving meanwhile, and take the window for it.
    fn begin(&mut self, build: Box<dyn FnOnce() -> World>) {
        loading::begins();
        self.world = build();
        let moving = self.moving.take();
        if let Some(moving) = &moving {
            moving.stage.store(1, Relaxed);
        }
        let Some(screen) = &mut self.screen else { return };
        self.freed = self.world.free_mouse;
        (self.filled, self.sized) = (self.world.fullscreen, self.world.resolution);
        let size = (screen.config.width, screen.config.height);
        self.world.resized(size.0, size.1);
        loading::breathe();
        // after the window, which must be the first to set up COM on this thread
        self.pads = Gilrs::new().ok();
        self.audio = Output::open(loudness(self.stop_after));
        loading::breathe();
        screen.fit(&self.world);
        loading::breathe();
        if let Some(Drawing { renderer, color, depth }) = &mut screen.drawing {
            renderer.warm_up(&self.world, size, color, depth);
        }
        self.unanswered = loading::ends();
        self.fade = moving.and_then(Moving::end).map(|splash| Fade { splash, page: World::new(), since: None });
        if let Some(window) = screen.window.clone() {
            // the window answered nobody while the world was being made, and a taskbar that asked
            // for its icon then is left with a blank one: set them again
            let icon = |n| Icon::from_rgba((self.front.icon)(n), n, n).ok();
            window.set_window_icon(icon(32));
            #[cfg(windows)]
            {
                winit::platform::windows::WindowExtWindows::set_taskbar_icon(&*window, icon(48));
                // the icons just replaced are destroyed, and the class still had them
                class_icons(&window);
            }
            // what the window became while the splash had it
            let now = window.inner_size();
            if (now.width, now.height) != size && now.width > 0 && now.height > 0 {
                screen.resize(now.width, now.height);
                self.world.resized(now.width, now.height);
            }
            // only now, as a window that changes size cannot be drawn to until it is told of it
            if self.stop_after.is_none() {
                // a check run leaves the mouse and the screen alone
                point(&window, self.freed);
                fill(&window, self.filled, self.sized);
                // lost while the world was being made
                if !window.has_focus() {
                    self.world.focus(false);
                }
            }
        }
        self.world.recorder = Some(Recorder::new());
        self.last = Instant::now();
    }

    /// Save a bug report of what is on the window now, and say so on it; `crash` is what a panic said,
    /// after which nothing is drawn any more.
    fn report(&mut self, crash: Option<&str>) {
        let Some(screen) = &mut self.screen else { return };
        let size = (screen.config.width, screen.config.height);
        let mut renderer = screen.drawing.as_mut().map(|drawing| &mut drawing.renderer);
        let picture = renderer.as_mut().filter(|_| crash.is_none()).and_then(|renderer| renderer.capture_window(&self.world, size));
        let mut about = crash.map_or_else(String::new, |said| format!("the game stopped: {said}\n"));
        about += &format!(
            "window {}x{} fps={:.0} card={:?}\n", size.0, size.1, 1.0 / self.pace.max(0.0001), renderer.map_or("", |r| &r.card),
        );
        let said = match report::save(&self.reports, &mut self.world, picture, &about, crash.is_some()) {
            Ok(folder) => format!("Bug report saved: {}", folder.display()),
            Err(e) => format!("The bug report could not be saved: {e}"),
        };
        eprintln!("{said}");
        let mut note = World::new();
        note.hud.screen = self.world.hud.screen;
        let wide = note.text_size(&said, 22.0);
        note.draw_rect(Vec2::new(20.0, 20.0), wide + Vec2::new(28.0, 18.0), [0.0, 0.0, 0.0, 0.75]);
        note.draw_text(&said, Vec2::new(34.0, 29.0), 22.0, [1.0; 4]);
        self.note = Some((note, Instant::now()));
        // the time it took is not the game's to catch up on
        self.last = Instant::now();
    }

    /// Whether this key is the one for a bug report, which it then saves.
    fn bug_key(&mut self, code: KeyCode, down: bool, again: bool) -> bool {
        if self.world.recorder.is_none() || format!("{code:?}") != self.world.bug_key {
            return false;
        }
        if down && !again {
            self.report(None);
        }
        true
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if let Some(screen) = &mut self.screen {
            // Android takes the surface away while the game is not in front; its window gets a new one
            if matches!(*screen.target, Target::Gone)
                && let (Some(instance), Some(window)) = (&self.instance, screen.window.clone())
            {
                let surface = instance.create_surface(window.clone()).expect("cannot draw to the window");
                screen.target = Arc::new(Target::Surface(surface));
                let size = window.inner_size();
                screen.resize(size.width, size.height);
            }
            return;
        }
        self.started = Instant::now();
        #[cfg(windows)]
        own_taskbar_button(&self.front.title);
        // no more pixels than they are shown at, so that an icon can leave out what would only blur
        let icon = |n| Icon::from_rgba((self.front.icon)(n), n, n).ok();
        // unseen until the splash is on it, so that it does not open blank
        let attributes = Window::default_attributes()
            .with_title(self.front.title.clone())
            .with_window_icon(icon(32))
            .with_inner_size(winit::dpi::LogicalSize::new(1280, 720))
            .with_visible(false);
        #[cfg(windows)]
        let attributes = winit::platform::windows::WindowAttributesExtWindows::with_taskbar_icon(attributes, icon(48));
        let window = Arc::new(events.create_window(attributes).expect("cannot open a window"));
        #[cfg(windows)]
        class_icons(&window);
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone()).expect("cannot draw to the window");
        let card = Card::open(&instance, Some(&surface)).unwrap_or_else(|e| {
            eprintln!("cannot draw: {e}");
            std::process::exit(1)
        });
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: card.format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![card.painted()],
            color_space: Default::default(),
        };
        surface.configure(&card.device, &config);
        if let Some(name) = &card.software {
            println!("note: drawing in software, with {name}, not a graphics card");
        }
        self.instance = Some(instance);
        self.splash_up(Some(window), Target::Surface(surface), card, config);
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        // the splash's thread holds the surface too, which has to go before the window's does
        self.moving.take().and_then(Moving::end);
        if let Some(screen) = &mut self.screen {
            screen.target = Arc::new(Target::Gone);
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, device: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::Key(RawKeyEvent { physical_key: PhysicalKey::Code(code), state }) = event {
            self.diary.raw(device, code, state == ElementState::Pressed);
        }
        if let DeviceEvent::Added = event {
            self.diary.note(format_args!("a device was plugged in"));
        }
        // a keyboard gone takes its releases with it: let go of everything, here and in Windows
        if let DeviceEvent::Removed = event {
            self.diary.note(format_args!("a device dropped out; every key let go"));
            self.diary.held.clear();
            self.world.keys_down.clear();
            self.world.keys_dropped.clear();
            if self.stop_after.is_none() {
                let_go_in_windows();
            }
        }
        if let DeviceEvent::MouseMotion { delta } = event {
            self.world.drag_new += Vec2::new(delta.0 as f32, delta.1 as f32);
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if matches!(event, WindowEvent::RedrawRequested) && self.build.is_some() {
            // once round the event loop first, so that the system has surely shown the splash
            self.waited += 1;
            if self.waited == 2 && let Some(build) = self.build.take() {
                self.begin(build);
            }
            return;
        }
        if let WindowEvent::KeyboardInput { event: pressed, .. } = &event
            && let PhysicalKey::Code(code) = pressed.physical_key
            && self.bug_key(code, pressed.state == ElementState::Pressed, pressed.repeat)
        {
            return;
        }
        let Some(screen) = &mut self.screen else { return };
        match event {
            WindowEvent::CloseRequested => {
                self.moving.take().and_then(Moving::end);
                self.world.close();
                events.exit();
            }
            // a check run plays on whatever has the focus
            WindowEvent::Focused(has) => {
                #[cfg(target_os = "android")]
                if has {
                    crate::android::immerse();
                }
                self.world.focus(has || self.stop_after.is_some());
                if has && self.stop_after.is_none() {
                    self.shortcuts.quiet();
                } else {
                    self.shortcuts.restore();
                }
                self.diary.note(format_args!("focus {has}; sticky, toggle, filter flags {:?}", Shortcuts::now()));
            }
            // `begin` looks at the size once the window is its own again
            WindowEvent::Resized(_) if self.moving.is_some() => {}
            WindowEvent::Resized(size) => {
                screen.resize(size.width, size.height);
                if size.width > 0 && size.height > 0 {
                    self.world.resized(size.width, size.height);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let size = (screen.config.width, screen.config.height);
                let pixel = Vec2::new(position.x as f32, position.y as f32);
                self.world.mouse = Some(on_screen(self.world.hud.screen, size, pixel));
            }
            WindowEvent::CursorLeft { .. } => self.world.mouse = None,
            WindowEvent::MouseWheel { delta, .. } => self.world.wheel_new += notches(delta),
            WindowEvent::Touch(finger) => {
                let size = (screen.config.width, screen.config.height);
                let pixel = Vec2::new(finger.location.x as f32, finger.location.y as f32);
                let at = on_screen(self.world.hud.screen, size, pixel);
                let down = matches!(finger.phase, TouchPhase::Started | TouchPhase::Moved);
                self.world.touch(finger.id, down.then_some(at));
            }
            // a key "pressed" as the window comes forward is one the system thinks is down, not a press:
            // one stuck so would walk the player off on its own
            WindowEvent::KeyboardInput { event, is_synthetic, .. } => {
                use KeyCode::{AltLeft, AltRight, ControlLeft, ControlRight, F10, ShiftLeft, ShiftRight, SuperLeft, SuperRight};
                // Android's back button, which has no key's code, is Escape
                let physical = match &event.logical_key {
                    Key::Named(NamedKey::BrowserBack) if cfg!(target_os = "android") => PhysicalKey::Code(KeyCode::Escape),
                    _ => event.physical_key,
                };
                if let PhysicalKey::Code(code @ (ShiftLeft | ShiftRight | ControlLeft | ControlRight | AltLeft | AltRight | SuperLeft | SuperRight | F10)) = physical
                    && !event.repeat
                {
                    self.diary.note(format_args!("{code:?} {:?} made up {is_synthetic}", event.state));
                }
                if let PhysicalKey::Code(code) = physical
                    && !(is_synthetic && event.state == ElementState::Pressed)
                    && key(&mut self.world, code, event.state == ElementState::Pressed)
                {
                    self.world.close();
                    events.exit();
                }
            }
            WindowEvent::MouseInput { state, button: which, .. } => {
                if let MouseButton::Left | MouseButton::Right | MouseButton::Middle = which {
                    button(&mut self.world, &format!("Mouse{which:?}"), state == ElementState::Pressed);
                }
            }
            WindowEvent::RedrawRequested => {
                self.diary.compare(&self.world);
                // keys pressed meanwhile are heard late, or ring the system's bell
                let froze = self.last.elapsed().as_secs_f32();
                if froze > 0.5 && self.drawn > 1 {
                    self.diary.note(format_args!("froze for {froze:.1} s"));
                }
                // a crash leaves a report too, then goes its way
                match catch_unwind(AssertUnwindSafe(|| self.frame())) {
                    Ok(true) => {}
                    Ok(false) => events.exit(),
                    Err(crash) => {
                        let said = crash.downcast_ref::<String>().map(String::as_str);
                        let said = said.or_else(|| crash.downcast_ref::<&str>().copied()).unwrap_or("a panic");
                        self.report(Some(said));
                        resume_unwind(crash);
                    }
                }
            }
            _ => {}
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.shortcuts.restore();
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let Some(window) = self.screen.as_ref().and_then(|s| s.window.clone()) else { return };
        // minimised or not in front, nothing is drawn or heard and the world stands still, after one
        // step in which the game can see that the focus has gone: a game drawing flat out behind other
        // windows heats a laptop for nobody. A check run plays on whatever has the focus. Not before the
        // splash has given way to the game: else who looked elsewhere while it loaded is left with a
        // stopped loading bar.
        let behind = self.stop_after.is_none() && !window.has_focus();
        let gone = self.screen.as_ref().is_some_and(|s| matches!(*s.target, Target::Gone));
        let away = gone || self.build.is_none() && self.fade.is_none() && (window.is_minimized() == Some(true) || behind);
        if away != self.away {
            self.away = away;
            events.set_control_flow(if away { ControlFlow::Wait } else { ControlFlow::Poll });
            if away {
                // the screen may be taken before the focus is: the game is told it has gone either way
                self.world.focus(false);
                self.world.step(&Input::default());
                self.audio = None;
                if self.world.quitting {
                    events.exit();
                }
            } else {
                self.world.focus(true);
                // loops start again from their beginning
                self.audio = Output::open(loudness(self.stop_after));
                self.last = Instant::now();
            }
        }
        if !away {
            window.request_redraw();
        }
    }
}

pub(crate) fn open(front: Front, build: Box<dyn FnOnce() -> World>) {
    // The world is made on the window's own thread, which answers the system in between (`loading`). Should one
    // part of it take longer than 5 s on a slow machine, Windows would white the splash out and call the game
    // "Not Responding", though the splash is moving on a thread of its own: not with this.
    // ponytail: the window takes no clicks until it has loaded; making the world on another
    // thread would give it those, and needs `World` to be `Send`
    // SAFETY: takes nothing and returns nothing
    #[cfg(windows)]
    unsafe {
        DisableProcessWindowsGhosting()
    };
    #[allow(unused_mut)]
    let mut events = EventLoop::builder();
    // Alt and a letter would ring the system's bell: no window of ours has a menu to take it
    #[cfg(windows)]
    winit::platform::windows::EventLoopBuilderExtWindows::with_msg_hook(&mut events, |message| {
        // SAFETY: winit hands the hook the MSG it is about to send on, whose second field is its kind
        let kind = unsafe { *message.cast::<u8>().add(size_of::<usize>()).cast::<u32>() };
        // WM_SYSCHAR and WM_SYSDEADCHAR
        matches!(kind, 0x106 | 0x107)
    });
    #[cfg(target_os = "android")]
    winit::platform::android::EventLoopBuilderExtAndroid::with_android_app(
        &mut events,
        crate::android::APP.get().expect("started by `run_android`").clone(),
    );
    let events = events.build().expect("cannot start the window system");
    events.set_control_flow(ControlFlow::Poll);
    let frames = std::env::var("WAYFIRE_FRAMES").ok().and_then(|v| v.parse().ok());
    let mut app = App::new(front, Some(build), frames);
    events.run_app(&mut app).expect("the window failed");
}

/// What otherwise only a window runs, with no window and no screen awake: the splash while the
/// world is made, `frames` turns of the loop drawn as the window draws them, and the step that the
/// close button asks for. Returns the exit code: 0, 1 if the game made a mistake, 2 with nothing to
/// draw with.
pub(crate) fn smoke(front: Front, build: Box<dyn FnOnce() -> World>, frames: u32) -> i32 {
    let mut app = match unseen(front, build, frames) {
        Ok(app) => app,
        Err(e) => {
            eprintln!("cannot draw: {e}");
            return 2;
        }
    };
    while app.frame() {}
    if app.world.quitting {
        println!("quit frame={}", app.world.frame);
    } else {
        app.world.close();
    }
    i32::from(!app.world.mistakes.is_empty())
}

/// The game begun with no window, to stop after so many frames.
fn unseen(front: Front, build: Box<dyn FnOnce() -> World>, frames: u32) -> Result<App, String> {
    let mut app = App::new(front, None, Some(frames));
    let card = Card::open(&wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle()), None)?;
    if let Some(name) = &card.software {
        println!("note: drawing in software, with {name}, not a graphics card");
    }
    // as a window of the size one asks for is, on a screen that is not scaled
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format: card.format,
        width: 1280,
        height: 720,
        present_mode: wgpu::PresentMode::AutoVsync,
        desired_maximum_frame_latency: 2,
        alpha_mode: wgpu::CompositeAlphaMode::Auto,
        view_formats: vec![card.painted()],
        color_space: Default::default(),
    };
    let unseen = card.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: config.width, height: config.height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: config.format,
        usage: config.usage,
        view_formats: &config.view_formats,
        texture_binding_view_dimension: None,
    });
    app.splash_up(None, Target::Unseen(unseen), card, config);
    app.begin(build);
    Ok(app)
}

/// Give the window's class the window's own icons. While the world is being made the window answers
/// nobody, so a taskbar that asks it for its icon takes the class's, and one that has none gets the
/// system's blank.
#[cfg(windows)]
fn class_icons(window: &Window) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SendMessageW(window: isize, message: u32, w: usize, l: isize) -> isize;
        fn SetClassLongPtrW(window: isize, place: i32, value: isize) -> usize;
    }
    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
    let window = handle.hwnd.get();
    // WM_GETICON's small and big, and where the class keeps each
    for (size, place) in [(0, -34), (1, -14)] {
        // SAFETY: a window of ours, asked on its own thread; its icon lives as long as the window
        // holds it, and this is called again when the window is given another
        unsafe {
            let icon = SendMessageW(window, 0x7F, size, 0);
            if icon != 0 {
                SetClassLongPtrW(window, place, icon);
            }
        }
    }
}

/// Give the game a taskbar button of its own, which shows its window's icon: by the program's path
/// alone Windows keeps an icon it once read, as from a program that was being written over.
#[cfg(windows)]
fn own_taskbar_button(title: &str) {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SetCurrentProcessExplicitAppUserModelID(id: *const u16) -> i32;
    }
    let name: String = title.chars().filter(char::is_ascii_alphanumeric).take(100).collect();
    let id: Vec<u16> = format!("Wayfire.{name}").encode_utf16().chain([0]).collect();
    // SAFETY: a string that ends in a nought, read before the call returns
    unsafe { SetCurrentProcessExplicitAppUserModelID(id.as_ptr()) };
}

#[cfg(test)]
mod tests {
    use gilrs::Button;

    use super::*;
    use crate::script::is_key;

    #[test]
    fn keys_reach_the_world_by_name() {
        let mut world = World::new();
        assert!(!key(&mut world, KeyCode::KeyE, true));
        world.step(&Input::default());
        assert!(world.pressed("KeyE"));
        key(&mut world, KeyCode::KeyE, false);
        world.step(&Input::default());
        assert!(!world.held("KeyE"));
        // Escape closes the window until a game wants it
        assert!(key(&mut world, KeyCode::Escape, true));
        world.keeps_escape = true;
        assert!(!key(&mut world, KeyCode::Escape, true));
        world.step(&Input::default());
        assert!(world.pressed("Escape"));

        // what the window calls a key or a button is what a script can press
        for code in [KeyCode::KeyA, KeyCode::Digit0, KeyCode::F1, KeyCode::ArrowUp, KeyCode::ShiftRight, KeyCode::Numpad7] {
            assert!(is_key(&format!("{code:?}")), "{code:?}");
        }
        use Button::*;
        for b in [South, East, North, West, C, Z, LeftTrigger, LeftTrigger2, RightTrigger, RightTrigger2, Select, Start]
            .into_iter()
            .chain([Mode, LeftThumb, RightThumb, DPadUp, DPadDown, DPadLeft, DPadRight])
        {
            assert!(is_key(&format!("Pad{b:?}")), "{b:?}");
        }
        for b in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            assert!(is_key(&format!("Mouse{b:?}")), "{b:?}");
        }
    }

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_smoke_run_goes_the_way_of_the_window_with_none() {
        use std::{cell::Cell, rc::Rc};
        let (stepped, closed) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(false)));
        let (steps, close) = (stepped.clone(), closed.clone());
        let build = move || {
            let mut world = World::new();
            world.add_player(rapier3d::glamx::Vec3::ZERO, 0.0);
            world.on_step(move |world| {
                steps.set(steps.get() + 1);
                close.set(world.closing());
                world.draw_text("Smoke", Vec2::ZERO, 30.0, [1.0; 4]);
            });
            world
        };
        assert_eq!(smoke(Front::default(), Box::new(build), 5), 0);
        assert_eq!((stepped.get(), closed.get()), (6, true), "five frames and the closing one");
    }

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_window_builds_its_renderer_once_and_for_what_the_game_asks() {
        let built = || crate::render::BUILT.with(|built| built.get());
        let before = built();
        let build = || {
            let mut world = World::new();
            (world.quality.msaa, world.quality.shadows) = (1, crate::Shadows::Off);
            world
        };
        assert_eq!(smoke(Front::default(), Box::new(build), 2), 0);
        assert_eq!(built() - before, 1, "not once for the splash and again for the game");
    }

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_change_of_samples_as_a_game_plays_holds_no_picture_up() {
        let build = || {
            let mut world = World::new();
            world.quality.msaa = 4;
            world.add_box("box", rapier3d::glamx::Vec3::ZERO, rapier3d::glamx::Vec3::ONE, [1.0; 3], false);
            world.add_player(rapier3d::glamx::Vec3::new(0.0, 0.0, -6.0), 0.0);
            world.on_step(|world| {
                if world.frame() == 5 {
                    world.quality.msaa = 1;
                }
            });
            world
        };
        let mut app = unseen(Front::default(), Box::new(build), 100_000).expect("something to draw with");
        let samples = |app: &App| app.screen.as_ref().and_then(|s| s.drawing.as_ref()).map(|d| d.renderer.samples);
        // each picture: the samples it was drawn with, and the milliseconds it took
        let mut pictures = Vec::new();
        while samples(&app) != Some(1) && pictures.len() < 100_000 {
            let began = Instant::now();
            assert!(app.frame());
            pictures.push((samples(&app), began.elapsed().as_secs_f32() * 1000.0));
        }
        let after = &pictures[5.min(pictures.len())..];
        let worst = after.iter().map(|p| p.1).fold(0.0, f32::max);
        println!("{} pictures with 4 samples while those for 1 were built, the longest {worst:.1} ms", after.len());
        assert!(samples(&app) == Some(1) && after.len() > 1, "it went on drawing as it was, and then changed: {pictures:?}");
    }

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn the_bug_key_saves_what_can_be_played_again() {
        fn build() -> World {
            let mut world = World::new();
            world.add_box("red", rapier3d::glamx::Vec3::ZERO, rapier3d::glamx::Vec3::ONE, [1.0, 0.0, 0.0], false);
            world.add_player(rapier3d::glamx::Vec3::new(0.0, 0.0, -4.0), 0.0);
            world.on_step(|w| {
                let read = w.pressed("F8") as u8 as f32;
                w.report("read", read);
            });
            world
        }
        let mut app = unseen(Front::default(), Box::new(build), 100).expect("something to draw with");
        app.reports = std::env::temp_dir().join(format!("wayfire-bug-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&app.reports);
        for _ in 0..5 {
            app.world.drag_new += Vec2::new(3.0, 1.0);
            assert!(app.frame());
        }
        let state = app.world.fingerprint();
        assert!(app.bug_key(KeyCode::F8, true, false) && app.bug_key(KeyCode::F8, true, true) && app.bug_key(KeyCode::F8, false, false));
        assert!(!app.bug_key(KeyCode::KeyE, true, false));
        assert!(app.note.is_some() && app.world.fingerprint() == state, "saying so is not part of the game");
        assert!(app.frame());
        assert_eq!(app.world.value("read"), Some(0.0));

        let folder = app.reports.join("001");
        assert!(!app.reports.join("002").exists(), "a key held down asks once");
        let picture = image::open(folder.join("picture.png")).expect("a picture").to_rgba8();
        let middle = picture.get_pixel(picture.width() / 2, picture.height() / 2).0;
        assert!(picture.dimensions() == (1280, 720) && middle[3] == 255, "{middle:?}");
        let replay = std::fs::read_to_string(folder.join("replay.txt")).expect("a replay");
        assert_eq!(crate::run_script(build(), &replay), 0, "{replay}");
        assert!(replay.contains("clock ") && replay.contains("drag 3 1\n"), "{replay}");
        // turned off, the key is the game's
        app.world.bug_key.clear();
        assert!(!app.bug_key(KeyCode::F8, true, false));
        std::fs::remove_dir_all(&app.reports).expect("removed");
    }

    #[test]
    fn a_pointer_that_cannot_be_confined_is_locked() {
        let mut asked = Vec::new();
        let got = grab(false, |mode| {
            asked.push(mode);
            if mode == CursorGrabMode::Confined { Err(()) } else { Ok(()) }
        });
        assert_eq!((got, asked), (Ok(()), vec![CursorGrabMode::Confined, CursorGrabMode::Locked]));
    }

    #[test]
    fn a_pad_adds_to_the_keys() {
        // a stick resting a little off centre does nothing, and the rest of the travel starts at zero
        assert_eq!(dead_zone(0.1, -0.1), Vec2::ZERO);
        assert_eq!(dead_zone(0.0, 1.0), Vec2::Y);
        assert!((dead_zone(-0.6, 0.0) - Vec2::X * -0.5).length() < 1e-6);
        assert!(dead_zone(1.0, 1.0).length() <= 1.0 + 1e-6);

        // left stick up walks, right stick to the right turns right and up looks up
        let mut world = World::new();
        world.sticks = [dead_zone(0.0, 1.0), dead_zone(1.0, 0.0)];
        let input = world.controlled(Input::default());
        assert_eq!((input.forward, input.right, input.look, input.run, input.jump), (1.0, 0.0, 0.0, false, false));
        assert!((input.turn - 2.8 * DT).abs() < 1e-6);
        world.sticks = [dead_zone(-0.6, 0.0), dead_zone(0.0, 0.6)];
        let input = world.controlled(Input::default());
        assert!((input.right + 0.5).abs() < 1e-6 && (input.look - 0.5 * 1.8 * DT).abs() < 1e-6);

        // buttons
        world.sticks = [Vec2::ZERO; 2];
        for (name, run, jump) in [("PadSouth", false, true), ("PadRightTrigger2", true, false), ("PadLeftThumb", true, false)] {
            button(&mut world, name, true);
            let input = world.controlled(Input::default());
            assert_eq!((input.run, input.jump), (run, jump), "{name}");
            button(&mut world, name, false);
        }

        // keys and stick together go no faster than either alone, and the mouse still counts
        world.sticks[0] = Vec2::Y;
        button(&mut world, "KeyW", true);
        let both = world.controlled(Input { turn: 0.1, jump: true, ..Default::default() });
        assert_eq!((both.forward, both.turn, both.jump), (1.0, 0.1, true));
    }

    #[test]
    fn a_free_pointer_does_not_turn_the_camera() {
        let mut world = World::new();
        let looked = |world: &mut World| {
            world.drag_new = Vec2::new(100.0, -40.0);
            world.looked(Input::default())
        };
        let held = looked(&mut world);
        assert!((held.turn - 0.25).abs() < 1e-6 && (held.look - 0.1).abs() < 1e-6);
        world.free_mouse = true;
        let free = looked(&mut world);
        assert_eq!((free.turn, free.look), (0.0, 0.0));
        world.free_mouse = false;
        world.controls.look_speed = 2.0;
        let fast = looked(&mut world);
        assert!((fast.turn - 2.0 * held.turn).abs() < 1e-6 && (fast.look - 2.0 * held.look).abs() < 1e-6);
        world.camera.zoom = 4.0;
        let scoped = looked(&mut world);
        assert!((scoped.turn - fast.turn / 4.0).abs() < 1e-6 && (scoped.look - fast.look / 4.0).abs() < 1e-6);
        world.camera.zoom = 1.0;

        // the wheel adds up between steps and is told for one
        assert_eq!(notches(MouseScrollDelta::PixelDelta((0.0, -80.0).into())), -2.0);
        world.wheel_new += notches(MouseScrollDelta::LineDelta(0.0, 1.0));
        world.wheel_new += notches(MouseScrollDelta::LineDelta(0.0, 1.0));
        world.step(&Input::default());
        assert_eq!(world.wheel(), 2.0);
        world.step(&Input::default());
        assert_eq!(world.wheel(), 0.0);
    }

    #[test]
    fn a_slow_picture_owes_no_more_than_so_many_steps() {
        assert_eq!(owing(0.0, 1.0, 1.0, 4), 4.0 * DT);
        assert_eq!(owing(0.0, 0.01, 1.0, 4), 0.01);
        assert_eq!(owing(DT, DT, 1.0, 15), 2.0 * DT);
        // a world at twice the speed owes twice the steps, and no more than it may
        assert_eq!(owing(0.0, DT, 2.0, 15), 2.0 * DT);
        assert_eq!(owing(0.0, 1.0, 2.0, 4), 4.0 * DT);
    }

    /// The most steps one of forty pictures made where a step takes so long, after one that took a second.
    fn most_made(step: f32) -> [usize; 2] {
        let (mut owed, mut elapsed, mut made) = (0.0, 1.0, Vec::new());
        for _ in 0..40 {
            owed = owing(owed, elapsed, 1.0, 15);
            let mut steps = 0;
            while owed >= DT {
                steps += 1;
                owed = left(owed, steps as f32 * step);
            }
            made.push(steps);
            // (and the picture itself)
            elapsed = steps as f32 * step + 0.01;
        }
        [made[0], *made[20..].iter().max().unwrap()]
    }

    #[test]
    fn steps_that_take_long_do_not_hold_the_picture_up() {
        // what is quick makes up for all that was missed
        assert_eq!(most_made(0.001), [15, 1]);
        // and what is as slow as the world itself, or slower, has a picture after every second step at least
        assert!(most_made(0.016).iter().all(|&made| made <= 2), "{:?}", most_made(0.016));
        assert!(most_made(0.03).iter().all(|&made| made == 1), "{:?}", most_made(0.03));
    }
}
