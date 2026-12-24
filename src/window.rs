//! The playable window: WASD, Shift, Space, mouse to look, Esc to leave.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Instant;

use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

use crate::{DT, Input, Renderer, World};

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
                let mut input = Input {
                    forward: held(KeyCode::KeyW) - held(KeyCode::KeyS),
                    right: held(KeyCode::KeyD) - held(KeyCode::KeyA),
                    run: self.keys.contains(&KeyCode::ShiftLeft),
                    jump: self.keys.contains(&KeyCode::Space),
                    turn: self.mouse.0 * 0.0025,
                    look: -self.mouse.1 * 0.0025,
                };
                // the world always moves in whole frames of 1/60 s, whatever the screen does
                self.owed = (self.owed + self.last.elapsed().as_secs_f32()).min(0.25);
                self.last = Instant::now();
                while self.owed >= DT {
                    self.world.step(&input);
                    (input.turn, input.look) = (0.0, 0.0);
                    self.mouse = (0.0, 0.0);
                    self.owed -= DT;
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
                        "window frames={} first_frame_s={:.1} fps={fps:.0} world_frames={}",
                        self.drawn, self.loading, self.world.frame,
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
        last: Instant::now(),
        owed: 0.0,
        stop_after: std::env::var("WAYFIRE_FRAMES").ok().and_then(|v| v.parse().ok()),
        drawn: 0,
        started: Instant::now(),
        loading: 0.0,
    };
    events.run_app(&mut app).expect("the window failed");
}
