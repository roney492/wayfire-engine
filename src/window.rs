//! The playable window: a splash at once, then WASD, Shift, Space, mouse to look, Esc to leave. A gamepad works as well:
//! left stick to move, right stick to look, the bottom face button to jump, the right trigger or
//! the left stick pressed in to run. Every key and button is handed to the world by name, with the
//! sticks, the pointer and the wheel; `World::controls` says which move the player.

use std::sync::Arc;
use std::time::Instant;

use gilrs::{Axis, EventType, Gilrs};
use rapier3d::glamx::Vec2;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Fullscreen, Icon, Window, WindowId};

use crate::front::{self, Front};
use crate::hud::{on_screen, screen_of};
use crate::sound::Output;
use crate::{DT, Input, Renderer, World};

/// How far from centre a stick must be pushed to count: worn sticks do not rest at zero.
const DEAD: f32 = 0.2;

/// Nothing inside the dead zone, and the rest of the travel rescaled to start from zero.
pub(crate) fn dead_zone(x: f32, y: f32) -> Vec2 {
    let length = x.hypot(y);
    if length <= DEAD {
        return Vec2::ZERO;
    }
    let scale = ((length - DEAD) / (1.0 - DEAD)).min(1.0) / length;
    Vec2::new(x, y) * scale
}

/// What the mouse's movement asks of the camera: nothing while the pointer is free.
fn looked(world: &World, (x, y): (f32, f32)) -> Input {
    if world.free_mouse {
        return Input::default();
    }
    let speed = 0.0025 * world.controls.look_speed;
    Input { turn: x * speed, look: -y * speed, ..Default::default() }
}

/// The wheel's notches; a touchpad gives pixels, of which forty are taken for one.
fn notches(delta: MouseScrollDelta) -> f32 {
    match delta {
        MouseScrollDelta::LineDelta(_, y) => y,
        MouseScrollDelta::PixelDelta(at) => at.y as f32 / 40.0,
    }
}

/// Hide the pointer and keep it in the window, or give it back.
fn point(window: &Window, free: bool) {
    let _ = window.set_cursor_grab(if free { CursorGrabMode::None } else { CursorGrabMode::Confined });
    window.set_cursor_visible(free);
}

/// Fill the screen with the window, or put it back.
fn fill(window: &Window, full: bool) {
    window.set_fullscreen(full.then_some(Fullscreen::Borderless(None)));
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

struct Screen {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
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
        self.surface.configure(&self.renderer.device, &self.config);
        self.depth = self.renderer.depth_view(width, height);
        self.color = self.renderer.color_view(width, height);
    }
}

struct App {
    /// Empty until the game's own has been made, behind the splash.
    world: World,
    build: Option<Box<dyn FnOnce() -> World>>,
    front: Front,
    /// How many times round the splash has been, and how long it took to be up.
    waited: u32,
    splashed: f32,
    screen: Option<Screen>,
    mouse: (f32, f32),
    /// Whether the pointer was last left free, and the window filling the screen.
    freed: bool,
    filled: bool,
    pads: Option<Gilrs>,
    audio: Option<Output>,
    last: Instant,
    owed: f32,
    /// WAYFIRE_FRAMES=N closes after N frames and prints the frame rate, for checks.
    stop_after: Option<u32>,
    drawn: u32,
    started: Instant,
    /// How long the first frame took: that is when the world is made and goes to the card.
    loading: f32,
}

impl App {
    /// Put the splash on the window: all there is to see until the world is made.
    fn splash(&mut self) {
        let Some(screen) = &mut self.screen else { return };
        let (width, height) = (screen.config.width, screen.config.height);
        let mut page = World::new();
        page.hud.screen = screen_of(width, height);
        front::splash(&mut page, &self.front, height);
        use wgpu::CurrentSurfaceTexture as Next;
        if let Next::Success(texture) | Next::Suboptimal(texture) = screen.surface.get_current_texture() {
            screen.renderer.overlay(&page, &texture.texture);
            screen.renderer.queue.present(texture);
        }
    }

    /// Make the world, behind the splash, and take the window for it.
    fn begin(&mut self, build: Box<dyn FnOnce() -> World>) {
        self.world = build();
        let Some(screen) = &self.screen else { return };
        self.freed = self.world.free_mouse;
        self.filled = self.world.fullscreen;
        if self.stop_after.is_none() {
            // a check run leaves the mouse and the screen alone
            point(&screen.window, self.freed);
            fill(&screen.window, self.filled);
        }
        self.world.hud.screen = screen_of(screen.config.width, screen.config.height);
        // after the window, which must be the first to set up COM on this thread
        self.pads = Gilrs::new().ok();
        // a check run is silent, as it leaves the mouse alone
        self.audio = Output::open(if self.stop_after.is_some() { 0.0 } else { 1.0 });
        self.mouse = (0.0, 0.0);
        self.last = Instant::now();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.screen.is_some() {
            return;
        }
        self.started = Instant::now();
        let icon = |n| Icon::from_rgba((self.front.icon)(n), n, n).ok();
        // unseen until the splash is on it, so that it does not open blank
        let attributes = Window::default_attributes()
            .with_title(self.front.title.clone())
            .with_window_icon(icon(64))
            .with_inner_size(winit::dpi::LogicalSize::new(1280, 720))
            .with_visible(false);
        #[cfg(windows)]
        let attributes = winit::platform::windows::WindowAttributesExtWindows::with_taskbar_icon(attributes, icon(256));
        let window = Arc::new(events.create_window(attributes).expect("cannot open a window"));
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone()).expect("cannot draw to the window");
        let renderer = Renderer::new(&instance, Some(&surface), 4);
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: renderer.format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![renderer.painter.format],
            color_space: Default::default(),
        };
        surface.configure(&renderer.device, &config);
        let depth = renderer.depth_view(config.width, config.height);
        let color = renderer.color_view(config.width, config.height);
        self.screen = Some(Screen { window: window.clone(), surface, config, renderer, color, depth });
        self.splash();
        window.set_visible(true);
        self.splash();
        self.splashed = self.started.elapsed().as_secs_f32();
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event {
            self.mouse.0 += delta.0 as f32;
            self.mouse.1 += delta.1 as f32;
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if matches!(event, WindowEvent::RedrawRequested) && self.build.is_some() {
            // once round the event loop first, so that the system has surely shown the splash
            self.splash();
            self.waited += 1;
            if self.waited == 2 && let Some(build) = self.build.take() {
                self.begin(build);
            }
            return;
        }
        let Some(screen) = &mut self.screen else { return };
        match event {
            WindowEvent::CloseRequested => {
                self.world.close();
                events.exit();
            }
            WindowEvent::Focused(false) => self.world.keys_down.clear(),
            WindowEvent::Resized(size) => {
                screen.resize(size.width, size.height);
                if size.width > 0 && size.height > 0 {
                    self.world.hud.screen = screen_of(size.width, size.height);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let size = (screen.config.width, screen.config.height);
                let pixel = Vec2::new(position.x as f32, position.y as f32);
                self.world.mouse = Some(on_screen(self.world.hud.screen, size, pixel));
            }
            WindowEvent::CursorLeft { .. } => self.world.mouse = None,
            WindowEvent::MouseWheel { delta, .. } => self.world.wheel_new += notches(delta),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key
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
                // the keys reach the world as they happen; the step adds what they ask of the player
                let mut mouse = looked(&self.world, self.mouse);
                // a pad's state is only brought up to date by taking its events
                if let Some(pads) = &mut self.pads {
                    while let Some(event) = pads.next_event() {
                        match event.event {
                            EventType::ButtonPressed(b, _) => button(&mut self.world, &format!("Pad{b:?}"), true),
                            EventType::ButtonReleased(b, _) => button(&mut self.world, &format!("Pad{b:?}"), false),
                            EventType::Disconnected => self.world.keys_down.retain(|k| !k.starts_with("Pad")),
                            _ => {}
                        }
                    }
                }
                let pad = self.pads.as_ref().and_then(|p| p.gamepads().next()).map(|(_, pad)| pad);
                let stick = |x, y| pad.map_or(Vec2::ZERO, |pad| dead_zone(pad.value(x), pad.value(y)));
                self.world.sticks = [
                    stick(Axis::LeftStickX, Axis::LeftStickY),
                    stick(Axis::RightStickX, Axis::RightStickY),
                ];
                // the world always moves in whole frames of 1/60 s, whatever the screen does
                self.owed = (self.owed + self.last.elapsed().as_secs_f32()).min(0.25);
                self.last = Instant::now();
                while self.owed >= DT && !self.world.quitting {
                    self.world.step(&mouse);
                    (mouse.turn, mouse.look) = (0.0, 0.0);
                    self.mouse = (0.0, 0.0);
                    self.owed -= DT;
                }
                if self.world.quitting {
                    events.exit();
                    return;
                }
                if self.world.free_mouse != self.freed {
                    self.freed = self.world.free_mouse;
                    // what it moved while free is not a turn of the camera
                    self.mouse = (0.0, 0.0);
                    if self.stop_after.is_none() {
                        point(&screen.window, self.freed);
                    }
                }
                if self.world.fullscreen != self.filled {
                    self.filled = self.world.fullscreen;
                    if self.stop_after.is_none() {
                        fill(&screen.window, self.filled);
                    }
                }
                let heard = std::mem::take(&mut self.world.sounds.new);
                if let Some(audio) = &mut self.audio {
                    audio.update(&self.world, &heard);
                }
                use wgpu::CurrentSurfaceTexture as Next;
                match screen.surface.get_current_texture() {
                    Next::Success(texture) | Next::Suboptimal(texture) => {
                        let shown = texture.texture.create_view(&Default::default());
                        let size = (screen.config.width, screen.config.height);
                        screen.renderer.draw(&self.world, size, &screen.color, Some(&shown), None, &screen.depth);
                        screen.renderer.overlay(&self.world, &texture.texture);
                        screen.renderer.queue.present(texture);
                        self.drawn += 1;
                        if self.drawn == 1 {
                            // the frame rate is counted from here, not from the loading
                            self.loading = self.started.elapsed().as_secs_f32();
                            self.started = Instant::now();
                        }
                    }
                    Next::Outdated | Next::Lost => screen.resize(screen.config.width, screen.config.height),
                    _ => {}
                }
                if self.stop_after.is_some_and(|n| self.drawn >= n) {
                    let fps = (self.drawn - 1) as f32 / self.started.elapsed().as_secs_f32();
                    println!(
                        "window frames={} splash_s={:.1} first_frame_s={:.1} fps={fps:.0} world_frames={} audio={} pad={}",
                        self.drawn, self.splashed, self.loading, self.world.frame, self.audio.is_some(), pad.is_some(),
                    );
                    events.exit();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        if let Some(screen) = &self.screen {
            screen.window.request_redraw();
        }
    }
}

pub(crate) fn open(front: Front, build: Box<dyn FnOnce() -> World>) {
    let events = EventLoop::new().expect("cannot start the window system");
    events.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        world: World::new(),
        build: Some(build),
        front,
        waited: 0,
        splashed: 0.0,
        screen: None,
        mouse: (0.0, 0.0),
        freed: false,
        filled: false,
        pads: None,
        audio: None,
        last: Instant::now(),
        owed: 0.0,
        stop_after: std::env::var("WAYFIRE_FRAMES").ok().and_then(|v| v.parse().ok()),
        drawn: 0,
        started: Instant::now(),
        loading: 0.0,
    };
    events.run_app(&mut app).expect("the window failed");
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
        let held = looked(&world, (100.0, -40.0));
        assert!((held.turn - 0.25).abs() < 1e-6 && (held.look - 0.1).abs() < 1e-6);
        world.free_mouse = true;
        let free = looked(&world, (100.0, -40.0));
        assert_eq!((free.turn, free.look), (0.0, 0.0));
        world.free_mouse = false;
        world.controls.look_speed = 2.0;
        let fast = looked(&world, (100.0, -40.0));
        assert!((fast.turn - 2.0 * held.turn).abs() < 1e-6 && (fast.look - 2.0 * held.look).abs() < 1e-6);

        // the wheel adds up between steps and is told for one
        assert_eq!(notches(MouseScrollDelta::PixelDelta((0.0, -80.0).into())), -2.0);
        world.wheel_new += notches(MouseScrollDelta::LineDelta(0.0, 1.0));
        world.wheel_new += notches(MouseScrollDelta::LineDelta(0.0, 1.0));
        world.step(&Input::default());
        assert_eq!(world.wheel(), 2.0);
        world.step(&Input::default());
        assert_eq!(world.wheel(), 0.0);
    }
}
