use std::path::Path;
use std::time::Instant;

use engine::glam::{DVec3, Quat, Vec3, Vec4};
use engine::{Engine, Game, KeyCode, MouseButton, egui};
use net::ClientMsg;
use sim::HostHandle;

use crate::assets::Meshes;
use crate::client::{Client, Status};
use crate::config::Config;
use crate::sky;

const SEND_INTERVAL: f32 = 1.0 / 30.0;

pub struct GameApp {
    client: Client,
    host: Option<HostHandle>,
    cfg: Config,
    meshes: Meshes,
    show_debug: bool,
    fly_speed: f32,
    send_timer: f32,
    time_override: Option<f32>,
    fog_density: f32,
    started: Instant,
}

impl GameApp {
    pub fn new(eng: &mut Engine, client: Client, host: HostHandle, cfg: Config) -> Self {
        let meshes = Meshes::load(&mut eng.renderer);
        eng.camera.pos = DVec3::new(0.0, 1.7, 12.0);
        Self {
            client,
            host: Some(host),
            cfg,
            meshes,
            show_debug: true,
            fly_speed: 8.0,
            send_timer: 0.0,
            time_override: None,
            fog_density: 0.0012,
            started: Instant::now(),
        }
    }

    fn fly(&mut self, eng: &mut Engine, dt: f32) {
        let input = &eng.input;
        if eng.mouse_captured() {
            let sens = eng.settings.mouse_sensitivity.to_radians();
            eng.camera.look(input.mouse_delta.x * sens, input.mouse_delta.y * sens);
            if input.scroll != 0.0 {
                self.fly_speed = (self.fly_speed * 1.15f32.powf(input.scroll)).clamp(1.0, 500.0);
            }
        }

        let fwd = eng.camera.forward();
        let flat = Vec3::new(fwd.x, 0.0, fwd.z).normalize_or_zero();
        let right = eng.camera.right();
        let mut dir = Vec3::ZERO;
        if input.held(KeyCode::KeyW) {
            dir += flat;
        }
        if input.held(KeyCode::KeyS) {
            dir -= flat;
        }
        if input.held(KeyCode::KeyD) {
            dir += right;
        }
        if input.held(KeyCode::KeyA) {
            dir -= right;
        }
        if input.held(KeyCode::Space) {
            dir += Vec3::Y;
        }
        if input.held(KeyCode::ControlLeft) || input.held(KeyCode::KeyC) {
            dir -= Vec3::Y;
        }
        let boost = if input.held(KeyCode::ShiftLeft) { 5.0 } else { 1.0 };
        let step = dir.normalize_or_zero() * self.fly_speed * boost * dt;
        eng.camera.pos += step.as_dvec3();
        eng.camera.pos.y = eng.camera.pos.y.max(0.3);
    }

    fn debug_window(&mut self, ctx: &egui::Context, eng: &mut Engine) {
        let snap = self.client.latest();
        let tick = snap.map_or(0, |s| s.tick);
        let entities = snap.map_or(0, |s| s.entities.len());
        let server_time = snap.map_or(0.0, |s| s.time_of_day);
        let status = match &self.client.status {
            Status::Connecting => "connecting".to_string(),
            Status::InWorld { world, .. } => format!("in world '{}' (seed {})", world.name, world.seed),
            Status::Failed(r) => format!("failed: {r}"),
        };

        egui::Window::new("Debug")
            .default_pos([12.0, 12.0])
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!("{:.0} fps  {:.2} ms", eng.stats.fps, eng.stats.frame_ms));
                ui.label(format!("GPU: {}", eng.renderer.adapter_name));
                ui.label(format!("triangles: {}", eng.renderer.triangles_last_frame));
                ui.separator();
                ui.label(format!("status: {status}"));
                ui.label(format!("server tick: {tick}   entities: {entities}"));
                let p = eng.camera.pos;
                ui.label(format!("pos: {:.1} {:.1} {:.1}", p.x, p.y, p.z));
                ui.label(format!("fly speed: {:.1} m/s", self.fly_speed));
                ui.separator();

                let mut overriding = self.time_override.is_some();
                ui.horizontal(|ui| {
                    ui.label(format!("time of day: {}", clock(self.time_override.unwrap_or(server_time))));
                    if ui.checkbox(&mut overriding, "override").changed() {
                        self.time_override = overriding.then_some(server_time);
                    }
                });
                if let Some(t) = &mut self.time_override {
                    ui.add(egui::Slider::new(t, 0.0..=1.0).show_value(false));
                }
                ui.add(egui::Slider::new(&mut self.fog_density, 0.0..=0.01).logarithmic(true).text("fog"));
                if ui.add(egui::Slider::new(&mut eng.settings.fov_degrees, 50.0..=110.0).text("fov")).changed() {
                    eng.camera.fov_y = eng.settings.fov_degrees.to_radians();
                }
                ui.add(egui::Slider::new(&mut eng.settings.mouse_sensitivity, 0.02..=0.5).text("mouse"));
                if ui.checkbox(&mut eng.settings.vsync, "vsync").changed() {
                    eng.renderer.set_vsync(eng.settings.vsync);
                }
                ui.separator();
                ui.label("Click: capture mouse   Esc: release");
                ui.label("WASD move   Space/Ctrl up/down   Shift fast");
                ui.label("Scroll: fly speed   F1: debug   F11: fullscreen");
            });
    }
}

fn clock(t: f32) -> String {
    let minutes = (t * 24.0 * 60.0) as u32;
    format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60)
}

impl Game for GameApp {
    fn update(&mut self, eng: &mut Engine, dt: f32) {
        self.client.update();
        if self.client.just_joined {
            self.client.just_joined = false;
            if let Status::InWorld { world, .. } = &self.client.status {
                eng.camera.pos = world.spawn;
            }
        }

        if eng.input.pressed(KeyCode::Escape) {
            eng.set_mouse_captured(false);
        }
        if eng.input.button_pressed(MouseButton::Left) && !eng.mouse_captured() && !eng.egui_wants_pointer {
            eng.set_mouse_captured(true);
        }
        if eng.input.pressed(KeyCode::F1) {
            self.show_debug = !self.show_debug;
        }
        if eng.input.pressed(KeyCode::F11) {
            eng.toggle_fullscreen();
        }

        self.fly(eng, dt);

        self.send_timer += dt;
        if self.send_timer >= SEND_INTERVAL {
            self.send_timer = 0.0;
            let cam = &eng.camera;
            self.client.send(ClientMsg::PlayerState { pos: cam.pos - DVec3::Y * 1.7, yaw: cam.yaw, pitch: cam.pitch });
        }

        let server_time = self.client.latest().map_or(0.35, |s| s.time_of_day);
        eng.renderer.lighting = sky::lighting(self.time_override.unwrap_or(server_time), self.fog_density);

        let camera = eng.camera.clone();
        eng.renderer.draw(&camera, self.meshes.ground, DVec3::ZERO, Quat::IDENTITY, Vec3::ONE, Vec4::ONE);
        let me = self.client.player_id();
        for e in self.client.interpolated() {
            if Some(e.id) == me {
                continue;
            }
            if let Some(mesh) = self.meshes.get(e.kind) {
                eng.renderer.draw(&camera, mesh, e.pos, e.rot, Vec3::ONE, Vec4::ONE);
            }
        }
    }

    fn ui(&mut self, ctx: &egui::Context, eng: &mut Engine) {
        if self.show_debug {
            self.debug_window(ctx, eng);
        }
        if !eng.mouse_captured() && self.started.elapsed().as_secs_f32() < 8.0 {
            egui::Area::new(egui::Id::unique("hint"))
                .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -40.0])
                .show(ctx, |ui| ui.heading("Click to look around"));
        }
    }

    fn exiting(&mut self, eng: &mut Engine) {
        self.client.send(ClientMsg::Goodbye);
        if let Some(mut host) = self.host.take() {
            host.stop();
        }
        self.cfg.graphics = eng.settings.clone();
        self.cfg.save(Path::new("settings.ron"));
    }
}
