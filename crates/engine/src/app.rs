use std::sync::Arc;
use std::time::Instant;

use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{DeviceEvent, DeviceId, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::PhysicalKey;
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

use crate::camera::Camera;
use crate::input::Input;
use crate::render::{EguiFrame, Renderer};
use crate::settings::Settings;

pub trait Game {
    fn update(&mut self, engine: &mut Engine, dt: f32);
    fn ui(&mut self, _ctx: &egui::Context, _engine: &mut Engine) {}
    fn exiting(&mut self, _engine: &mut Engine) {}
}

#[derive(Default, Clone, Copy)]
pub struct FrameStats {
    pub fps: f32,
    pub frame_ms: f32,
    pub frame: u64,
}

pub struct Engine {
    pub window: Arc<Window>,
    pub renderer: Renderer,
    pub camera: Camera,
    pub input: Input,
    pub settings: Settings,
    pub stats: FrameStats,
    pub egui_wants_pointer: bool,
    pub egui_wants_keyboard: bool,
    mouse_captured: bool,
    quit: bool,
}

impl Engine {
    pub fn mouse_captured(&self) -> bool {
        self.mouse_captured
    }

    pub fn set_mouse_captured(&mut self, captured: bool) {
        if captured == self.mouse_captured {
            return;
        }
        // Capture runs never take the user's cursor.
        if background() {
            self.mouse_captured = captured;
            return;
        }
        if captured {
            let ok = self
                .window
                .set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| self.window.set_cursor_grab(CursorGrabMode::Confined));
            if let Err(e) = ok {
                log::warn!("cursor grab failed: {e}");
            }
        } else {
            let _ = self.window.set_cursor_grab(CursorGrabMode::None);
        }
        self.window.set_cursor_visible(!captured);
        self.mouse_captured = captured;
    }

    pub fn toggle_fullscreen(&mut self) {
        let fs = self.window.fullscreen().is_none();
        self.window.set_fullscreen(fs.then_some(Fullscreen::Borderless(None)));
        self.settings.fullscreen = fs;
    }

    pub fn quit(&mut self) {
        self.quit = true;
    }
}

const BACKGROUND_POS: i32 = 30_000;

/// True for automated runs that should stay out of the user's way.
pub fn background() -> bool {
    std::env::var_os("LUNGJA_CAPTURE").is_some()
}

type MakeGame<G> = Box<dyn FnOnce(&mut Engine) -> G>;

struct Runner<G: Game> {
    settings: Settings,
    title: String,
    make: Option<MakeGame<G>>,
    state: Option<(Engine, G, egui_winit::State)>,
    last_frame: Instant,
    fps_timer: f32,
    fps_frames: u32,
}

pub fn run<G: Game + 'static>(title: &str, settings: Settings, make: impl FnOnce(&mut Engine) -> G + 'static) -> anyhow::Result<()> {
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut runner = Runner {
        settings,
        title: title.to_string(),
        make: Some(Box::new(make)),
        state: None,
        last_frame: Instant::now(),
        fps_timer: 0.0,
        fps_frames: 0,
    };
    event_loop.run_app(&mut runner)?;
    Ok(())
}

impl<G: Game> ApplicationHandler for Runner<G> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let s = &self.settings;
        let mut attrs = Window::default_attributes()
            .with_title(&self.title)
            .with_inner_size(PhysicalSize::new(s.width, s.height));
        // Automated capture runs (LUNGJA_CAPTURE) must not get in the way of whoever is using the screen:
        // the window opens off screen, without focus.
        if background() {
            attrs = attrs.with_active(false).with_position(PhysicalPosition::new(BACKGROUND_POS, BACKGROUND_POS));
        } else if s.fullscreen {
            attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        let window = Arc::new(event_loop.create_window(attrs).expect("failed to create window"));
        let renderer = Renderer::new(window.clone(), event_loop.owned_display_handle(), s.vsync, s.msaa)
            .expect("failed to initialise renderer");

        let egui_ctx = egui::Context::default();
        let egui_state = egui_winit::State::new(egui_ctx, egui::ViewportId::ROOT, &window, Some(window.scale_factor() as f32), None, None);

        let camera = Camera { fov_y: s.fov_degrees.to_radians(), ..Default::default() };
        let mut engine = Engine {
            window,
            renderer,
            camera,
            input: Input::default(),
            settings: self.settings.clone(),
            stats: FrameStats::default(),
            egui_wants_pointer: false,
            egui_wants_keyboard: false,
            mouse_captured: false,
            quit: false,
        };
        let game = (self.make.take().unwrap())(&mut engine);
        self.state = Some((engine, game, egui_state));
        self.last_frame = Instant::now();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some((engine, game, egui_state)) = &mut self.state else { return };

        // Capture runs are driven by their script alone: real keys and mouse are ignored, in case the window
        // manager puts the window on screen anyway.
        if background() && matches!(event, WindowEvent::KeyboardInput { .. } | WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } | WindowEvent::CursorMoved { .. } | WindowEvent::CursorEntered { .. } | WindowEvent::CursorLeft { .. }) {
            return;
        }
        let consumed = if engine.mouse_captured { false } else { egui_state.on_window_event(&engine.window, &event).consumed };

        match event {
            WindowEvent::CloseRequested => {
                game.exiting(engine);
                event_loop.exit();
            }
            WindowEvent::Resized(size) => engine.renderer.resize(size.width, size.height),
            WindowEvent::Focused(false) => {
                engine.input.release_all();
                engine.set_mouse_captured(false);
            }
            WindowEvent::KeyboardInput { event, is_synthetic, .. } => {
                if is_synthetic {
                    return;
                }
                if let PhysicalKey::Code(code) = event.physical_key
                    && !(consumed && engine.egui_wants_keyboard)
                {
                    engine.input.key(code, event.state, event.repeat);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if !(consumed && engine.egui_wants_pointer) {
                    engine.input.button(button, state);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                engine.input.scroll += match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = (now - self.last_frame).as_secs_f32().min(0.1);
                self.last_frame = now;
                self.fps_timer += dt;
                self.fps_frames += 1;
                engine.stats.frame += 1;
                engine.stats.frame_ms = dt * 1000.0;
                if self.fps_timer >= 0.5 {
                    engine.stats.fps = self.fps_frames as f32 / self.fps_timer;
                    self.fps_timer = 0.0;
                    self.fps_frames = 0;
                }

                // Window managers often ignore where a new window asks to open and keep it on screen: minimize a capture
                // run's window once it is up.
                if background() && engine.stats.frame == 3 {
                    engine.window.set_minimized(true);
                }
                game.update(engine, dt);

                let raw = egui_state.take_egui_input(&engine.window);
                let ctx = egui_state.egui_ctx().clone();
                let out = ctx.run_pass(raw, |ctx| game.ui(ctx, engine));
                engine.egui_wants_pointer = ctx.egui_wants_pointer_input();
                engine.egui_wants_keyboard = ctx.egui_wants_keyboard_input();
                egui_state.handle_platform_output(&engine.window, out.platform_output);
                let primitives = ctx.tessellate(out.shapes, out.pixels_per_point);
                let egui_frame = EguiFrame { primitives, textures: out.textures_delta, pixels_per_point: out.pixels_per_point };

                let camera = engine.camera.clone();
                engine.renderer.render(&camera, Some(egui_frame));
                engine.input.end_frame();

                if engine.quit {
                    game.exiting(engine);
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _event_loop: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
        let Some((engine, _, _)) = &mut self.state else { return };
        if let DeviceEvent::MouseMotion { delta } = event
            && engine.mouse_captured
            && !background()
        {
            engine.input.mouse_delta += glam::Vec2::new(delta.0 as f32, delta.1 as f32);
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some((engine, _, _)) = &self.state {
            engine.window.request_redraw();
        }
    }
}
