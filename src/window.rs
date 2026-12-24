//! The playable window: WASD, Shift, Space, mouse to look, Esc to leave. A gamepad works as well:
//! left stick to move, right stick to look, the bottom face button to jump, the right trigger or
//! the left stick pressed in to run.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use gilrs::{Axis, Button, Gilrs};
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

use crate::sound::Output;
use crate::{DT, Input, Renderer, World};

/// How far from centre a stick must be pushed to count: worn sticks do not rest at zero.
const DEAD: f32 = 0.2;
/// Radians a second with the right stick pushed all the way, sideways and up or down.
const TURN: f32 = 2.8;
const TILT: f32 = 1.8;

/// Nothing inside the dead zone, and the rest of the travel rescaled to start from zero.
fn dead_zone(x: f32, y: f32) -> (f32, f32) {
    let length = x.hypot(y);
    if length <= DEAD {
        return (0.0, 0.0);
    }
    let scale = ((length - DEAD) / (1.0 - DEAD)).min(1.0) / length;
    (x * scale, y * scale)
}

/// The keys and mouse with a gamepad added, for one frame of the world. Sticks run from -1 to 1,
/// right and up positive.
fn with_pad(keys: Input, stick: impl Fn(Axis) -> f32, pressed: impl Fn(Button) -> bool) -> Input {
    let (right, forward) = dead_zone(stick(Axis::LeftStickX), stick(Axis::LeftStickY));
    let (turn, tilt) = dead_zone(stick(Axis::RightStickX), stick(Axis::RightStickY));
    Input {
        forward: (keys.forward + forward).clamp(-1.0, 1.0),
        right: (keys.right + right).clamp(-1.0, 1.0),
        run: keys.run || pressed(Button::RightTrigger2) || pressed(Button::LeftThumb),
        jump: keys.jump || pressed(Button::South),
        turn: keys.turn + turn * TURN * DT,
        look: keys.look + tilt * TILT * DT,
    }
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
    world: World,
    screen: Option<Screen>,
    keys: HashSet<KeyCode>,
    mouse: (f32, f32),
    pads: Option<Gilrs>,
    audio: Option<Output>,
    last: Instant,
    owed: f32,
    /// WAYFIRE_FRAMES=N closes after N frames and prints the frame rate, for checks.
    stop_after: Option<u32>,
    drawn: u32,
    started: Instant,
    /// How long the first frame took: that is when meshes and pictures go to the card.
    loading: f32,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.screen.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("Wayfire Engine")
            .with_inner_size(winit::dpi::LogicalSize::new(1280, 720));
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
            view_formats: vec![],
            color_space: Default::default(),
        };
        surface.configure(&renderer.device, &config);
        let depth = renderer.depth_view(config.width, config.height);
        let color = renderer.color_view(config.width, config.height);
        if self.stop_after.is_none() {
            // a check run leaves the mouse alone
            let _ = window.set_cursor_grab(CursorGrabMode::Confined);
            window.set_cursor_visible(false);
        }
        self.screen = Some(Screen { window, surface, config, renderer, color, depth });
        // after the window, which must be the first to set up COM on this thread
        self.pads = Gilrs::new().ok();
        // a check run is silent, as it leaves the mouse alone
        self.audio = Output::open(if self.stop_after.is_some() { 0.0 } else { 1.0 });
        self.last = Instant::now();
        self.started = Instant::now();
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event {
            self.mouse.0 += delta.0 as f32;
            self.mouse.1 += delta.1 as f32;
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(screen) = &mut self.screen else { return };
        match event {
            WindowEvent::CloseRequested => events.exit(),
            WindowEvent::Focused(false) => self.keys.clear(),
            WindowEvent::Resized(size) => screen.resize(size.width, size.height),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    if code == KeyCode::Escape {
                        events.exit();
                    } else if event.state == ElementState::Pressed {
                        self.keys.insert(code);
                    } else {
                        self.keys.remove(&code);
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                let held = |k| self.keys.contains(&k) as i32 as f32;
                let mut keys = Input {
                    forward: held(KeyCode::KeyW) - held(KeyCode::KeyS),
                    right: held(KeyCode::KeyD) - held(KeyCode::KeyA),
                    run: self.keys.contains(&KeyCode::ShiftLeft),
                    jump: self.keys.contains(&KeyCode::Space),
                    turn: self.mouse.0 * 0.0025,
                    look: -self.mouse.1 * 0.0025,
                };
                // a pad's state is only brought up to date by taking its events
                if let Some(pads) = &mut self.pads {
                    while pads.next_event().is_some() {}
                }
                let pad = self.pads.as_ref().and_then(|p| p.gamepads().next()).map(|(_, pad)| pad);
                // the world always moves in whole frames of 1/60 s, whatever the screen does
                self.owed = (self.owed + self.last.elapsed().as_secs_f32()).min(0.25);
                self.last = Instant::now();
                while self.owed >= DT {
                    let input = match &pad {
                        Some(pad) => with_pad(keys, |a| pad.value(a), |b| pad.is_pressed(b)),
                        None => keys,
                    };
                    self.world.step(&input);
                    (keys.turn, keys.look) = (0.0, 0.0);
                    self.mouse = (0.0, 0.0);
                    self.owed -= DT;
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
                        "window frames={} first_frame_s={:.1} fps={fps:.0} world_frames={} audio={} pad={}",
                        self.drawn, self.loading, self.world.frame, self.audio.is_some(), pad.is_some(),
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

pub(crate) fn open(world: World) {
    let events = EventLoop::new().expect("cannot start the window system");
    events.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        world,
        screen: None,
        keys: HashSet::new(),
        mouse: (0.0, 0.0),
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
    use super::*;

    #[test]
    fn a_pad_adds_to_the_keys() {
        let none = |_| false;
        // a stick resting a little off centre does nothing
        let drift = with_pad(Input::default(), |_| 0.1, none);
        assert_eq!((drift.forward, drift.right, drift.turn, drift.look), (0.0, 0.0, 0.0, 0.0));

        // left stick up walks, right stick to the right turns right
        let stick = |a| match a {
            Axis::LeftStickY => 1.0,
            Axis::RightStickX => 1.0,
            _ => 0.0,
        };
        let input = with_pad(Input::default(), stick, none);
        assert_eq!((input.forward, input.right, input.look, input.run, input.jump), (1.0, 0.0, 0.0, false, false));
        assert!((input.turn - TURN * DT).abs() < 1e-6);
        // the other two axes pushed to 0.6: half, once the dead zone is taken off
        let stick = |a| match a {
            Axis::LeftStickX => -0.6,
            Axis::RightStickY => 0.6,
            _ => 0.0,
        };
        let input = with_pad(Input::default(), stick, none);
        assert!((input.right + 0.5).abs() < 1e-6 && (input.look - 0.5 * TILT * DT).abs() < 1e-6);

        // buttons
        assert!(with_pad(Input::default(), |_| 0.0, |b| b == Button::South).jump);
        assert!(with_pad(Input::default(), |_| 0.0, |b| b == Button::RightTrigger2).run);
        assert!(with_pad(Input::default(), |_| 0.0, |b| b == Button::LeftThumb).run);

        // keys and stick together go no faster than either alone, and the mouse still counts
        let keys = Input { forward: 1.0, turn: 0.1, jump: true, ..Default::default() };
        let both = with_pad(keys, |a| if a == Axis::LeftStickY { 1.0 } else { 0.0 }, none);
        assert_eq!((both.forward, both.turn, both.jump), (1.0, 0.1, true));
    }
}
