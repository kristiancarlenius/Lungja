use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use engine::glam::{DVec3, Quat, Vec2, Vec3, Vec4};
use engine::render::{MAX_LIGHTS, PointLight};
use engine::{Engine, Game, KeyCode, MouseButton, egui};
use net::{ClientMsg, CreatureKind, EntityKind, FLAG_ATTACK, FLAG_DEAD, FLAG_HURT, GameEvent, PlayerStatus, ProjectileKind};
use sim::items::{LEFT, RIGHT, SLOTS};
use sim::physics::{Colliders, Controller, MoveInput, Obb};
use sim::{HostHandle, SimConfig};
use worldgen::blueprint::{DOOR_HEIGHT, DOOR_WIDTH};
use worldgen::{WorldConfig, WorldMap};

use crate::assets::Meshes;
use crate::client::{Client, RenderEntity, Status};
use crate::config::Config;
use crate::creatures::Creatures;
use crate::hud::{self, EnemyBar, InventoryAction, Marker, Toast};
use crate::sky;
use crate::terrain::Terrain;
use crate::town::Towns;
use crate::viewmodel::Viewmodel;

const SEND_INTERVAL: f32 = 1.0 / 30.0;
const MAP_PX: usize = 1024;
const WALK_SPEED: f32 = 4.2;
const RUN_SPEED: f32 = 7.5;
const DODGE_SPEED: f32 = 10.5;
const DODGE_TIME: f32 = 0.22;
const DODGE_COST: f32 = 18.0;
const REACH: f64 = 2.8;
const ENEMY_BARS: usize = 4;

type Progress = Arc<Mutex<(String, f32)>>;

enum Phase {
    Menu(crate::menu::Screen),
    Generating { progress: Progress, rx: Receiver<WorldMap> },
    Playing(Box<Session>),
}

struct Target {
    entity: u64,
    label: String,
    person: bool,
}

/// What you ride, as the client moves it: its entity and kind, its speed (m/s, negative backing up) and heading.
#[derive(Clone, Copy)]
struct Ride {
    id: u64,
    kind: CreatureKind,
    speed: f32,
    yaw: f32,
}

/// The weather where the camera is.
#[derive(Clone, Copy, Default)]
struct Sky {
    cloud: f32,
    fall: f32,
    /// 0 rain, 1 snow.
    snowy: f32,
    /// 1 under the open sky, 0 under a roof or underground.
    open: f32,
    wind: [f32; 2],
    /// How far the clouds have drifted (meters).
    drift: [f32; 2],
    /// Where it was last worked out: after a long jump (a teleport, a load) the weather is set at once.
    at: Option<DVec3>,
}

struct Session {
    map: Arc<WorldMap>,
    client: Client,
    host: Option<HostHandle>,
    terrain: Terrain,
    towns: Towns,
    colliders: Colliders,
    meshes: Meshes,
    creatures: Creatures,
    /// A ring for drawing hitboxes (LUNGJA_HITBOXES=1).
    hitbox_ring: Option<engine::render::MeshId>,
    view: Viewmodel,
    player: Controller,
    send_timer: f32,
    map_texture: Option<egui::TextureHandle>,
    /// Art review scene, with LUNGJA_GALLERY.
    gallery: Option<crate::gallery::Gallery>,
    /// Weapon set shown in the rolodex, and how far its cards are still sliding.
    shown_set: u8,
    roll: f32,
    /// HUD textures, loaded on first use.
    art: Option<hud::Art>,
    show_map: bool,
    show_inventory: bool,
    inventory_tab: usize,
    journal: crate::journal::Journal,
    joined_at: Instant,
    target: Option<Target>,
    entities: Vec<RenderEntity>,
    placed: bool,
    bob_phase: f32,
    eye: crate::eye::Eye,
    sprinting: bool,
    /// Crouched (C): slower and lower, and much harder for creatures to notice.
    crouching: bool,
    /// How far down into the crouch the view is, 0 to 1.
    crouch: f32,
    /// The animal form the body moves as (Druidry), following the host's word; your own height to return to.
    shape: Option<net::Form>,
    own_height: f64,
    /// Which way an animal's body faces (it turns toward where it runs; the camera orbits it).
    body_yaw: f32,
    /// Seconds left of a strike, to show the animal attacking.
    strike: f32,
    /// Bird Form in the air: the flight, and the stick the mouse moves (x roll, y pitch; it springs back).
    flight: Option<sim::flight::Flight>,
    stick: Vec2,
    /// Capture runs fly by these instead (pitch, roll, throttle).
    autopilot: Option<(f32, f32, f32)>,
    /// Riding a horse or donkey, or driving a coach.
    ride: Option<Ride>,
    /// Capture runs ride by these instead (ahead: -1 back, 1 on, 2 gallop; turn -1 to 1).
    reins: Option<(f32, f32)>,
    /// A loot window was open last frame (to take the mouse back when the host closes it).
    container_was_open: bool,
    effects: crate::effects::Effects,
    dash: Option<(Vec3, f32)>,
    dash_cooldown: f32,
    shake: f32,
    underground: f32,
    /// The weather where the camera is, eased so it never jumps.
    sky: Sky,
    precip_mesh: engine::render::MeshId,
    /// Weather forced by a capture run or LUNGJA_WEATHER: cloud cover and how hard it falls.
    forced_weather: Option<(f32, f32)>,
    enemies: Vec<EnemyBar>,
    prev_hp: HashMap<u64, u8>,
    marker: Marker,
    toasts: Vec<Toast>,
    banner: Option<(String, f32)>,
    time: f32,
    talker: crate::talk::Talker,
    /// The Escape menu, while it is open.
    pause: Option<crate::menu::Pause>,
    pause_requested: bool,
    player_name: String,
    race: String,
}

pub struct GameApp {
    cfg: Config,
    phase: Phase,
    show_debug: bool,
    fly_speed: f32,
    time_override: Option<f32>,
    fog_density: f32,
    /// Automated screenshot run (LUNGJA_CAPTURE).
    script: Option<crate::capture::Script>,
    /// HUD and menu art, loaded with the fonts on the first frame.
    art: Option<hud::Art>,
    /// Who the player made at character creation.
    character: net::Character,
    /// The save to continue, when loading.
    resume: Option<std::path::PathBuf>,
    /// Seconds since start, for menu animation.
    clock: f32,
}

fn door_box(e: &RenderEntity) -> Obb {
    let center = e.pos + (e.rot * Vec3::new(DOOR_WIDTH / 2.0, DOOR_HEIGHT / 2.0, 0.0)).as_dvec3();
    Obb::from_rot(center, Vec3::new(DOOR_WIDTH / 2.0, DOOR_HEIGHT / 2.0, 0.05), e.rot)
}

fn chest_box(e: &RenderEntity) -> Obb {
    Obb::from_rot(e.pos + DVec3::Y * 0.4, Vec3::new(0.62, 0.4, 0.42), e.rot)
}

fn clock(t: f32) -> String {
    let minutes = (t * 24.0 * 60.0) as u32;
    format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60)
}

fn yaw_toward(dir: DVec3) -> f32 {
    dir.x.atan2(-dir.z) as f32
}

/// An angle brought into -pi..pi.
fn wrap_angle(a: f32) -> f32 {
    (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

impl GameApp {
    pub fn new(eng: &mut Engine, cfg: Config) -> Self {
        crate::textures::load(&mut eng.renderer);
        eng.renderer.texture_style = std::env::var("LUNGJA_TEXTURES").ok().and_then(|v| v.parse().ok()).unwrap_or(cfg.graphics.textures).min(2);
        Self {
            cfg,
            phase: Phase::Menu(crate::menu::Screen::Main),
            show_debug: false,
            fly_speed: 30.0,
            time_override: std::env::var("LUNGJA_TIME").ok().and_then(|t| t.parse().ok()),
            fog_density: 0.0007,
            script: crate::capture::Script::from_env(),
            art: None,
            character: net::Character::default(),
            resume: None,
            clock: 0.0,
        }
    }

    /// Leaves character creation: generates the world in the background, then joins it.
    fn begin(&mut self, character: net::Character) {
        log::info!("new game as a {:.2} m {}", character.height, character.race);
        self.resume = None;
        self.generate(character);
    }

    /// Continues a saved world: builds it again from its seed, then the host loads what changed.
    fn load(&mut self, path: std::path::PathBuf, meta: sim::save::SaveMeta) {
        log::info!("loading {} ({}, seed {})", path.display(), meta.world, meta.seed);
        self.cfg.seed = meta.seed;
        if meta.size > 0.0 {
            self.cfg.world_size = meta.size as f32;
        }
        if !meta.player.is_empty() {
            self.cfg.player_name = meta.player.clone();
        }
        self.resume = Some(path);
        let character = if meta.race.is_empty() { net::Character::default() } else { net::Character { race: meta.race, height: meta.height } };
        self.generate(character);
    }

    fn generate(&mut self, character: net::Character) {
        self.character = character;
        let progress: Progress = Arc::new(Mutex::new(("Starting".into(), 0.0)));
        let (tx, rx) = channel();
        let p = progress.clone();
        let wcfg = WorldConfig { seed: self.cfg.seed, size: self.cfg.world_size, ..Default::default() };
        std::thread::Builder::new()
            .name("worldgen".into())
            .spawn(move || {
                let start = Instant::now();
                let map = worldgen::generate(wcfg, &|stage, f| *p.lock().unwrap() = (stage.to_string(), f));
                log::info!("world generated in {:.1}s: {}", start.elapsed().as_secs_f32(), map.stats());
                let _ = tx.send(map);
            })
            .expect("spawn worldgen thread");
        self.phase = Phase::Generating { progress, rx };
    }

    /// One step of an automated capture run that is not about the world itself.
    fn script_step(&mut self, step: crate::capture::Step, eng: &mut Engine, dir: &Path) {
        use crate::capture::Step;
        use crate::menu::{Draft, Screen};
        match step {
            Step::Textures(style) => eng.renderer.texture_style = style,
            Step::NewGame => self.phase = Phase::Menu(Screen::Character(Draft::default())),
            Step::Character { race, height } => {
                if let Phase::Menu(Screen::Character(d)) = &mut self.phase {
                    *d = d.with_race(race);
                    let r = d.race().height;
                    d.height = height.clamp(r.0, r.1);
                }
            }
            Step::Begin => {
                if let Phase::Menu(Screen::Character(d)) = &self.phase {
                    let c = d.character();
                    self.begin(c);
                }
            }
            Step::Shot(name) => {
                if !eng.renderer.capture(dir.join(format!("{name}.png"))) {
                    log::warn!("this GPU cannot read back the screen, no screenshots");
                }
            }
            Step::Quit => eng.quit(),
            Step::LoadLatest => match sim::save::list(Path::new(crate::menu::SAVES)).into_iter().next() {
                Some((path, meta)) => self.load(path, meta),
                None => log::warn!("no save to load"),
            },
            Step::Time(t) => self.time_override = Some(t),
            Step::Vsync(on) => eng.renderer.set_vsync(on),
            Step::Culling(on) => eng.renderer.culling = on,
            Step::Perf(name) => {
                let s = eng.renderer.stats;
                log::info!(
                    "PERF {name} culling {}: {:.0} fps ({:.2} ms), drawn {}, culled {}, shadow casters {}, triangles {}k, shadow triangles {}k",
                    if eng.renderer.culling { "on " } else { "off" },
                    eng.stats.fps,
                    1000.0 / eng.stats.fps.max(0.01),
                    s.drawn,
                    s.culled,
                    s.shadow_drawn,
                    s.triangles / 1000,
                    s.shadow_triangles / 1000
                );
            }
            step => {
                if let Phase::Playing(session) = &mut self.phase {
                    session.apply(&step, eng);
                }
            }
        }
    }

    fn start_session(&mut self, eng: &mut Engine, map: WorldMap) {
        let map = Arc::new(map);
        let (server_t, client_t) = net::local::pair();
        // Automated capture runs leave no saves behind, except the one about saving.
        let capture = std::env::var_os("LUNGJA_CAPTURE").is_some() && !matches!(std::env::var("LUNGJA_GALLERY").as_deref(), Ok("save" | "load"));
        let save_path = match self.resume.clone() {
            _ if capture => None,
            Some(p) => Some(p),
            None => Some(sim::save::new_path(Path::new(crate::menu::SAVES), &map.society.lore.world_name)),
        };
        let cfg = SimConfig { save_path, resume: self.resume.is_some(), world_name: map.society.lore.world_name.clone(), ..SimConfig::default() };
        let host = sim::spawn_host(cfg, map.clone(), Box::new(server_t));
        let client = Client::connect(Box::new(client_t), &self.cfg.player_name, self.character.clone());
        let terrain = Terrain::new(map.clone(), &mut eng.renderer);
        let towns = Towns::new(&map, &mut eng.renderer);
        let colliders = Colliders::for_world(&map);
        let meshes = Meshes::load(&mut eng.renderer);
        let mut creatures = Creatures::new(&mut eng.renderer);
        let mut view = Viewmodel::new(&mut eng.renderer);
        view.use_weapons(&creatures.library.weapons);
        creatures.fit_hitboxes(&mut eng.renderer, &eng.camera);
        {
            let race = self.character.race.to_lowercase();
            let arm = |side: &str| creatures.library.arms.get(&(race.clone(), side.to_string())).or_else(|| creatures.library.arms.get(&("human".to_string(), side.to_string()))).copied();
            view.use_arms(arm("l"), arm("r"));
        }
        let [x, y, z] = map.spawn;
        let mut player = Controller::new(DVec3::new(x as f64, y as f64, z as f64)).with_height(self.character.height as f64);
        let mut placed = false;
        if let Some(t) = map.settlements.first() {
            let (dx, dz) = (t.center.x - x as f64, t.center.y - z as f64);
            eng.camera.yaw = dx.atan2(-dz) as f32;
            eng.camera.pitch = 0.0;
        }
        let start = std::env::var("LUNGJA_START_AT").unwrap_or_default();
        if let Some(t) = map.settlements.first()
            && let Some(b) = t.buildings.iter().find(|b| b.kind.name().eq_ignore_ascii_case(&start))
        {
            let front = b.to_world(Vec3::new(0.0, 0.0, b.depth / 2.0 + 2.5));
            player.feet = DVec3::new(front.x, map.height_at(front.x, front.z) as f64, front.z);
            eng.camera.yaw = yaw_toward(b.pos - front);
            placed = true;
        }
        if let Some(d) = map.dungeons.first() {
            match start.as_str() {
                "dungeon" => {
                    let (at, facing) = d.entrance();
                    player.feet = at;
                    eng.camera.yaw = yaw_toward(facing);
                    placed = true;
                }
                "skeletons" => {
                    let room = d.rooms[0];
                    let p = d.to_world(worldgen::glam::Vec3::new((room.x0 as f32 + room.w as f32 / 2.0) * 4.0, 0.1, (room.z0 as f32 + 0.5) * 4.0));
                    player.feet = p;
                    eng.camera.yaw = yaw_toward(d.to_world(worldgen::glam::Vec3::new(p.x as f32, 0.0, 1000.0)) - d.to_world(worldgen::glam::Vec3::new(p.x as f32, 0.0, 0.0)));
                    placed = true;
                }
                _ => {}
            }
        }
        let eye = crate::eye::Eye::new(player.feet.y);
        let gallery = std::env::var_os("LUNGJA_GALLERY").is_some().then(|| crate::gallery::Gallery::new(&map, &mut eng.renderer));
        self.phase = Phase::Playing(Box::new(Session {
            map,
            client,
            host: Some(host),
            terrain,
            towns,
            colliders,
            meshes,
            creatures,
            hitbox_ring: std::env::var_os("LUNGJA_HITBOXES").map(|_| {
                // A thin flat ring of radius 1, seen from both sides.
                let mut m = engine::mesh::MeshData::default();
                for k in 0..40 {
                    let (a0, a1) = (k as f32 / 40.0 * std::f32::consts::TAU, (k + 1) as f32 / 40.0 * std::f32::consts::TAU);
                    let p = |a: f32, r: f32| Vec3::new(a.cos() * r, 0.0, a.sin() * r);
                    m.quad(p(a0, 1.0), p(a1, 1.0), p(a1, 0.95), p(a0, 0.95), Vec3::ONE);
                    m.quad(p(a0, 0.95), p(a1, 0.95), p(a1, 1.0), p(a0, 1.0), Vec3::ONE);
                }
                eng.renderer.upload_mesh(&m.glowing())
            }),
            view,
            player,
            send_timer: 0.0,
            map_texture: None,
            gallery,
            shown_set: 0,
            roll: 0.0,
            art: None,
            show_map: false,
            show_inventory: false,
            pause: None,
            pause_requested: false,
            inventory_tab: 0,
            journal: Default::default(),
            joined_at: Instant::now(),
            target: None,
            entities: Vec::new(),
            placed,
            bob_phase: 0.0,
            eye,
            sprinting: false,
            crouching: false,
            crouch: 0.0,
            shape: None,
            own_height: self.character.height as f64,
            body_yaw: 0.0,
            strike: 0.0,
            flight: None,
            stick: Vec2::ZERO,
            autopilot: None,
            ride: None,
            reins: None,
            container_was_open: false,
            effects: crate::effects::Effects::new(&mut eng.renderer),
            dash: None,
            dash_cooldown: 0.0,
            shake: 0.0,
            underground: 0.0,
            sky: Sky::default(),
            precip_mesh: eng.renderer.upload_mesh(&engine::mesh::MeshData::precipitation(9000, 0x5EED)),
            forced_weather: std::env::var("LUNGJA_WEATHER").ok().and_then(|s| worldgen::weather::Sky::parse(&s)).map(|k| k.looks()),
            enemies: Vec::new(),
            prev_hp: HashMap::new(),
            marker: Marker::default(),
            toasts: Vec::new(),
            banner: None,
            time: 0.0,
            talker: crate::talk::Talker::new(),
            player_name: self.cfg.player_name.clone(),
            race: self.character.race.clone(),
        }));
    }

}

impl Session {
    fn status(&self) -> PlayerStatus {
        self.client.player_status.clone().unwrap_or(PlayerStatus {
            health: 100.0,
            max_health: 100.0,
            stamina: 100.0,
            max_stamina: 100.0,
            mana: 100.0,
            max_mana: 100.0,
            level: 1,
            xp_next: 80,
            ..Default::default()
        })
    }

    fn dead(&self) -> bool {
        self.client.player_status.as_ref().is_some_and(|s| s.dead)
    }

    fn toast(&mut self, text: String, color: egui::Color32) {
        self.toasts.push(Toast { text, color, t: 3.0 });
        if self.toasts.len() > 5 {
            self.toasts.remove(0);
        }
    }

    fn movement(&mut self, eng: &mut Engine, fly_speed: &mut f32, dt: f32) {
        let form = if self.dead() { None } else { self.status().form };
        if form != self.shape {
            self.change_shape(eng, form);
        }
        self.strike = (self.strike - dt).max(0.0);
        let mount = if self.dead() { None } else { self.status().mount };
        if mount.map(|m| m.0) != self.ride.map(|r| r.id) {
            self.change_mount(eng, mount);
        }
        if self.ride.is_some() {
            self.ride_step(eng, dt);
            return;
        }
        if self.flight.is_some() {
            self.fly(eng, dt);
            return;
        }
        let input = &eng.input;
        // Typing in the dialog box moves nobody.
        let dead = self.dead() || self.talker.busy();
        if eng.mouse_captured() {
            let sens = eng.settings.mouse_sensitivity.to_radians();
            eng.camera.look(input.mouse_delta.x * sens, input.mouse_delta.y * sens);
            if self.player.flying && input.scroll != 0.0 {
                *fly_speed = (*fly_speed * 1.2f32.powf(input.scroll)).clamp(2.0, 1000.0);
            }
        }
        if input.pressed(KeyCode::KeyF) && !dead {
            self.player.flying = !self.player.flying;
        }

        let fwd = eng.camera.forward();
        let flat = Vec3::new(fwd.x, 0.0, fwd.z).normalize_or_zero();
        let right = eng.camera.right();
        let mut dir = Vec3::ZERO;
        if !dead {
            for (key, d) in [(KeyCode::KeyW, flat), (KeyCode::KeyS, -flat), (KeyCode::KeyD, right), (KeyCode::KeyA, -right)] {
                if input.held(key) {
                    dir += d;
                }
            }
        }
        let shift = input.held(KeyCode::ShiftLeft);
        let status = self.status();
        // Carrying more than you can: half speed, no sprinting or dodging.
        let heavy = status.load > status.capacity && !self.player.flying;
        self.sprinting = shift && !heavy && !self.player.flying && dir != Vec3::ZERO && status.stamina > 1.0 && input.held(KeyCode::KeyW);
        if !dead && !self.player.flying && self.shape != Some(net::Form::Bird) && eng.mouse_captured() && input.pressed(KeyCode::KeyC) {
            self.crouching = !self.crouching;
        }
        if self.sprinting || self.player.flying || dead || (input.pressed(KeyCode::Space) && self.player.on_ground) {
            self.crouching = false;
        }
        self.crouch += (if self.crouching { 1.0 } else { 0.0 } - self.crouch) * (dt * 10.0).min(1.0);

        self.dash_cooldown = (self.dash_cooldown - dt).max(0.0);
        if !dead
            && !self.player.flying
            && self.shape != Some(net::Form::Bird)
            && !heavy
            && input.pressed(KeyCode::ControlLeft)
            && self.player.on_ground
            && self.dash_cooldown <= 0.0
            && status.stamina >= DODGE_COST
            && eng.mouse_captured()
        {
            let d = if dir == Vec3::ZERO { -flat } else { dir.normalize() };
            self.dash = Some((d, DODGE_TIME));
            self.dash_cooldown = 0.45;
            self.player.vel = d * DODGE_SPEED + Vec3::Y * 1.5;
            self.player.on_ground = false;
            self.client.send(ClientMsg::Dodge);
        }

        let wish = if self.player.flying {
            for (key, d) in [(KeyCode::Space, Vec3::Y), (KeyCode::ControlLeft, -Vec3::Y), (KeyCode::KeyC, -Vec3::Y)] {
                if input.held(key) {
                    dir += d;
                }
            }
            dir.normalize_or_zero() * *fly_speed * if shift { 5.0 } else { 1.0 }
        } else if let Some((d, left)) = &mut self.dash {
            *left -= dt;
            let w = *d * DODGE_SPEED;
            if *left <= 0.0 {
                self.dash = None;
            }
            w
        } else {
            // An animal turns to run where it is going, so it never walks backwards.
            let back = input.held(KeyCode::KeyS) && !input.held(KeyCode::KeyW) && self.shape.is_none();
            let (walk, run) = self.shape.map_or((WALK_SPEED, RUN_SPEED), |f| (sim::forms::shape(f).walk, sim::forms::shape(f).run));
            let speed = if self.sprinting {
                run
            } else if self.crouching {
                walk * 0.5
            } else if back {
                walk * 0.7
            } else {
                walk
            };
            dir.normalize_or_zero() * speed * if heavy { 0.5 } else { 1.0 }
        };
        let mut jump = !dead && input.pressed(KeyCode::Space);
        if let Some(form) = self.shape {
            let held = input.button_held(MouseButton::Left) || input.button_held(MouseButton::Right);
            if held || self.strike > 0.0 {
                self.body_yaw = eng.camera.yaw;
            } else if dir != Vec3::ZERO {
                let want = yaw_toward(dir.as_dvec3());
                self.body_yaw += wrap_angle(want - self.body_yaw) * (dt * 10.0).min(1.0);
            }
            // A bird takes off with a leap and a few strong beats.
            let launch = jump || self.autopilot.is_some_and(|a| a.2 > 0.0);
            if form == net::Form::Bird && launch && !dead {
                self.flight = Some(sim::flight::Flight::launch(self.player.feet + DVec3::Y * 0.35, eng.camera.yaw));
                return;
            }
            if jump && self.player.on_ground {
                self.player.vel.y = sim::forms::shape(form).jump;
                self.player.on_ground = false;
            }
            jump = false;
        }

        let push = std::mem::take(&mut self.client.impulse);
        if push != Vec3::ZERO && !self.player.flying {
            self.player.vel += push;
            if push.y > 0.0 {
                self.player.on_ground = false;
            }
        }

        let solid: Vec<Obb> = self
            .entities
            .iter()
            .filter(|e| e.pos.distance(self.player.feet) < 8.0)
            .filter_map(|e| match e.kind {
                EntityKind::Door => Some(door_box(e)),
                EntityKind::Chest => Some(chest_box(e)),
                _ => None,
            })
            .collect();
        self.player.update(&self.map, &self.colliders, &solid, &MoveInput { wish, jump }, dt);
        // A hard landing hurts (the host decides how much); not in the first moments, while the world settles.
        let impact = std::mem::take(&mut self.player.impact);
        if impact > 12.0 && !self.player.flying && !dead && self.time > 2.0 {
            self.client.send(ClientMsg::Fall { speed: impact });
            self.shake = self.shake.max(((impact - 12.0) / 30.0).min(0.4));
        }

        let speed = self.player.horizontal_speed();
        if self.player.on_ground && !self.player.flying && speed > 0.5 {
            self.bob_phase += dt * speed * 1.7;
        }
        let amount = (speed / WALK_SPEED).min(1.4) * if self.player.on_ground { 1.0 } else { 0.0 };
        let bob = (self.bob_phase * 2.0).sin().abs() as f64 * 0.045 * amount as f64;
        let height = if dead { 0.35 } else { self.player.eye_height() * (1.0 - 0.33 * self.crouch as f64) };
        self.shake = (self.shake - dt).max(0.0);
        let s = self.shake as f64;
        let shake = DVec3::new((self.time * 61.0).sin() as f64, (self.time * 47.0).cos() as f64, (self.time * 53.0).sin() as f64) * s * 0.12;
        let grounded = self.player.on_ground && !self.player.flying && !self.player.swimming && !dead;
        let eye_y = self.eye.update(self.player.feet.y, grounded, dt);
        eng.camera.pos = self.player.feet.with_y(eye_y) + DVec3::Y * (height - 0.02 + bob) + shake;
        if let Some(form) = self.shape {
            self.follow_camera(eng, form, eye_y, dt);
            eng.camera.pos += shake;
        }
    }

    /// Gets on (the host said so) or off what you ride: onto its back where it stands, or down beside it.
    fn change_mount(&mut self, eng: &mut Engine, mount: Option<(u64, CreatureKind)>) {
        match mount {
            Some((id, kind)) => {
                let at = self.entities.iter().find(|e| e.id == id).map(|e| (e.pos, e.rot));
                // Beasts face +z of their turn; the view's yaw looks along -z.
                let yaw = at.map_or(eng.camera.yaw, |(_, rot)| yaw_toward((rot * Vec3::Z).as_dvec3()));
                if let Some((p, _)) = at {
                    self.player.feet = p;
                }
                self.player.vel = Vec3::ZERO;
                self.player.impact = 0.0;
                self.player.height = sim::steeds::gaits(kind).height;
                self.crouching = false;
                eng.camera.yaw = yaw;
                self.ride = Some(Ride { id, kind, speed: 0.0, yaw });
            }
            None => {
                if let Some(r) = self.ride.take() {
                    let right = DVec3::new(r.yaw.cos() as f64, 0.0, r.yaw.sin() as f64);
                    let side = self.player.feet + right * if r.kind == CreatureKind::Carriage { 2.2 } else { 1.3 };
                    self.player.feet = DVec3::new(side.x, self.colliders.terrain(&self.map, side).max(self.player.feet.y - 2.0) + 0.05, side.z);
                    self.player.height = self.own_height;
                    self.player.vel = Vec3::ZERO;
                    self.player.impact = 0.0;
                }
            }
        }
    }

    /// Riding: W on (Shift to gallop, tiring you), S to stop and back up, A and D to turn (tighter when slow),
    /// Space to jump; the mouse looks around, the camera follows behind.
    fn ride_step(&mut self, eng: &mut Engine, dt: f32) {
        let Some(mut ride) = self.ride else { return };
        let busy = self.talker.busy() || self.dead();
        let input = &eng.input;
        if eng.mouse_captured() && !busy {
            let sens = eng.settings.mouse_sensitivity.to_radians();
            eng.camera.look(input.mouse_delta.x * sens, input.mouse_delta.y * sens);
        }
        let g = sim::steeds::gaits(ride.kind);
        let status = self.status();
        let (mut ahead, mut turn, mut gallop) = (0.0f32, 0.0f32, false);
        if !busy {
            for (key, a, t) in [(KeyCode::KeyW, 1.0, 0.0), (KeyCode::KeyS, -1.0, 0.0), (KeyCode::KeyA, 0.0, -1.0), (KeyCode::KeyD, 0.0, 1.0)] {
                if input.held(key) {
                    ahead += a;
                    turn += t;
                }
            }
            gallop = input.held(KeyCode::ShiftLeft) && ahead > 0.0;
        }
        if let Some((a, t)) = self.reins {
            ahead = a.min(1.0);
            gallop = a > 1.0;
            turn = t;
        }
        gallop &= status.stamina > 1.0;
        let target = if ahead > 0.0 {
            if gallop { g.gallop } else { g.canter }
        } else if ahead < 0.0 {
            -1.2
        } else {
            0.0
        };
        let rate = if target.abs() > ride.speed.abs() { 3.5 } else { 7.0 };
        ride.speed += (target - ride.speed).clamp(-rate * dt, rate * dt);
        let fast = (ride.speed.abs() / g.gallop).min(1.0);
        ride.yaw = (ride.yaw + turn * (g.turn + (g.turn_fast - g.turn) * fast) * dt).rem_euclid(std::f32::consts::TAU);
        let fwd = Vec3::new(ride.yaw.sin(), 0.0, -ride.yaw.cos());
        if !busy && g.jump > 0.0 && input.pressed(KeyCode::Space) && self.player.on_ground {
            self.player.vel.y = g.jump;
            self.player.on_ground = false;
        }
        let before = self.player.feet;
        self.player.update(&self.map, &self.colliders, &[], &MoveInput { wish: fwd * ride.speed, jump: false }, dt);
        // Against a wall or a slope too steep, it slows to a stand.
        let went = (self.player.feet - before).with_y(0.0).length() as f32 / dt.max(1e-4);
        if ride.speed.abs() > 2.0 && went < ride.speed.abs() * 0.3 {
            ride.speed *= (1.0 - 4.0 * dt).max(0.0);
        }
        self.sprinting = gallop && ride.speed > g.canter;
        let impact = std::mem::take(&mut self.player.impact);
        if impact > 12.0 && self.time > 2.0 {
            self.client.send(ClientMsg::Fall { speed: impact });
            self.shake = self.shake.max(((impact - 12.0) / 30.0).min(0.4));
        }
        self.ride = Some(ride);
        // The camera, behind and above, orbiting with the mouse.
        self.shake = (self.shake - dt).max(0.0);
        eng.camera.roll = 0.0;
        let pivot = self.player.feet + DVec3::Y * (g.height * 0.85);
        let back = -eng.camera.forward().as_dvec3();
        let follow = g.follow as f64;
        let dist = match self.colliders.trace(&self.map, pivot, pivot + back * follow, 0.2) {
            Some(t) => (follow * t - 0.3).max(0.6),
            None => follow,
        };
        let mut cam = pivot + back * dist;
        cam.y = cam.y.max(self.colliders.terrain(&self.map, cam) + 0.4);
        eng.camera.pos = cam;
    }

    /// Takes on the body of a new form (or your own): its height; a bird in the air lands its momentum on you.
    fn change_shape(&mut self, eng: &mut Engine, form: Option<net::Form>) {
        if self.shape.is_none() {
            self.own_height = self.player.height;
        }
        if let Some(f) = self.flight.take() {
            self.player.feet = f.pos;
            self.player.vel = f.vel;
            self.player.on_ground = false;
        }
        self.player.height = form.map_or(self.own_height, |f| sim::forms::shape(f).height);
        self.crouching = false;
        self.body_yaw = eng.camera.yaw;
        self.stick = Vec2::ZERO;
        eng.camera.roll = 0.0;
        // A swirl of green light as the body changes.
        self.effects.burst(net::BurstKind::Heal, self.player.feet, 1.3);
        self.shape = form;
    }

    /// Behind an animal, orbiting with the mouse; pulled in front of walls, kept above the ground.
    fn follow_camera(&mut self, eng: &mut Engine, form: net::Form, feet_y: f64, dt: f32) {
        let s = sim::forms::shape(form);
        eng.camera.roll *= (-6.0 * dt).exp();
        let pivot = self.player.feet.with_y(feet_y) + DVec3::Y * (s.height * 0.9 + 0.35);
        let back = -eng.camera.forward().as_dvec3();
        let follow = s.follow as f64;
        let dist = match self.colliders.trace(&self.map, pivot, pivot + back * follow, 0.2) {
            Some(t) => (follow * t - 0.3).max(0.5),
            None => follow,
        };
        let mut cam = pivot + back * dist;
        cam.y = cam.y.max(self.colliders.terrain(&self.map, cam) + 0.4);
        eng.camera.pos = cam;
    }

    /// The highest of the ground and any water under a point.
    fn surface(&self, p: DVec3) -> f64 {
        let ground = self.colliders.terrain(&self.map, p);
        let water = if self.map.in_bounds(p.x, p.z) { self.map.water_at(p.x, p.z).map_or(f64::MIN, |w| w as f64) } else { f64::MIN };
        ground.max(water)
    }

    /// Bird Form in the air: the mouse is the stick (pitch and roll), A and D the rudder, W and S how hard the
    /// wings beat. Touching down slowly lands; faster, or into a wall, is a crash that hurts. The camera chases.
    fn fly(&mut self, eng: &mut Engine, dt: f32) {
        use sim::flight::{LAND_SPEED, Stick};
        let Some(mut f) = self.flight else { return };
        let input = &eng.input;
        let busy = self.talker.busy() || self.dead();
        let status = self.status();
        if eng.mouse_captured() && !busy {
            let k = eng.settings.mouse_sensitivity * 0.05;
            self.stick.x += input.mouse_delta.x * k;
            self.stick.y -= input.mouse_delta.y * k;
        }
        self.stick = self.stick.clamp(Vec2::splat(-1.0), Vec2::splat(1.0)) * (-3.0 * dt).exp();
        let mut rudder = 0.0;
        if !busy {
            if input.held(KeyCode::KeyA) {
                rudder -= 1.0;
            }
            if input.held(KeyCode::KeyD) {
                rudder += 1.0;
            }
            if input.held(KeyCode::KeyW) {
                f.throttle = (f.throttle + 0.7 * dt).min(1.0);
            }
            if input.held(KeyCode::KeyS) {
                f.throttle = (f.throttle - 0.7 * dt).max(0.0);
            }
        }
        let mut stick = Stick { pitch: self.stick.y, roll: self.stick.x, yaw: rudder };
        if let Some((pitch, roll, throttle)) = self.autopilot {
            stick = Stick { pitch, roll, yaw: 0.0 };
            f.throttle = throttle;
        }
        // Out of stamina the wings can only just keep it gliding.
        let power = if status.stamina > 1.0 { 1.0 } else { 0.3 };
        let from = f.pos;
        f.step(stick, power, dt);
        // Keep within the world: turn back at its edge.
        if !self.map.in_bounds(f.pos.x, f.pos.z) {
            f.pos = from;
            f.vel = -f.vel * 0.5;
            f.rot = Quat::from_rotation_y(std::f32::consts::PI) * f.rot;
        }
        let hit = self.colliders.trace(&self.map, from, f.pos, 0.25);
        if hit.is_some() || f.pos.y < self.surface(f.pos) + 0.25 {
            let at = hit.map_or(f.pos, |t| from.lerp(f.pos, (t - 0.15).max(0.0)));
            let speed = f.vel.length();
            if speed > LAND_SPEED || f.vel.y < -7.0 {
                self.client.send(ClientMsg::Fall { speed: speed.max(-f.vel.y) });
                self.shake = 0.5;
                self.toast("Crashed".into(), egui::Color32::from_rgb(240, 150, 120));
            }
            self.flight = None;
            self.player.feet = DVec3::new(at.x, (at.y - 0.35).max(self.surface(at)), at.z);
            self.player.vel = Vec3::ZERO;
            self.body_yaw = f.angles().0;
            return;
        }
        self.flight = Some(f);
        self.player.feet = f.pos;
        self.player.vel = f.vel;
        self.player.on_ground = false;

        // The chase camera: behind and a little above, looking where the bird points and goes, banking with it.
        let fwd = f.forward();
        let dir = (fwd * 0.65 + f.vel.normalize_or(fwd) * 0.35).normalize_or(fwd);
        let (yaw, pitch) = (dir.x.atan2(-dir.z), dir.y.clamp(-0.99, 0.99).asin().clamp(-1.3, 1.3));
        let k = (dt * 5.0).min(1.0);
        eng.camera.yaw = (eng.camera.yaw + wrap_angle(yaw - eng.camera.yaw) * k).rem_euclid(std::f32::consts::TAU);
        eng.camera.pitch += (pitch - eng.camera.pitch) * k;
        eng.camera.roll += (f.angles().2 * 0.55 - eng.camera.roll) * k;
        let follow = sim::forms::shape(net::Form::Bird).follow as f64;
        let mut cam = f.pos - eng.camera.forward().as_dvec3() * follow + DVec3::Y * 0.8;
        cam.y = cam.y.max(self.surface(cam) + 0.4);
        self.shake = (self.shake - dt).max(0.0);
        eng.camera.pos = cam;
    }

    /// Escape closes whatever window is open, or else opens the menu.
    fn escape(&mut self, eng: &mut Engine) {
        if let Some(screen) = &self.pause {
            if matches!(screen, crate::menu::Pause::Main) {
                self.resume(eng);
            }
        } else if self.talker.busy() {
            // The dialog box ends the talk itself.
        } else if self.client.container.is_some() {
            self.client.send(ClientMsg::CloseContainer);
            self.client.container = None;
            eng.set_mouse_captured(true);
        } else if self.show_inventory || self.show_map || self.journal.open {
            self.show_inventory = false;
            self.show_map = false;
            self.journal.open = false;
            eng.set_mouse_captured(true);
        } else {
            self.pause_requested = true;
        }
    }

    fn resume(&mut self, eng: &mut Engine) {
        self.pause = None;
        eng.set_mouse_captured(true);
    }

    fn leave(&mut self) {
        self.client.send(ClientMsg::Goodbye);
        if let Some(mut host) = self.host.take() {
            host.stop();
        }
    }

    fn end_talk(&mut self, eng: &mut Engine) {
        self.talker.close(&mut self.client, &self.map.society, &self.player_name);
        eng.set_mouse_captured(true);
    }

    /// Turns the view toward whoever the player is talking to.
    fn face_speaker(&mut self, eng: &mut Engine, dt: f32) {
        let Some(c) = &self.talker.convo else { return };
        let Some(e) = self.entities.iter().find(|e| e.id == c.entity) else { return };
        let to = e.pos + DVec3::Y * 1.55 - eng.camera.pos;
        let yaw = yaw_toward(to);
        let pitch = (to.y / to.with_y(0.0).length().max(0.3)).atan() as f32;
        let k = (dt * 6.0).min(1.0);
        let mut dy = (yaw - eng.camera.yaw) % std::f32::consts::TAU;
        if dy > std::f32::consts::PI {
            dy -= std::f32::consts::TAU;
        } else if dy < -std::f32::consts::PI {
            dy += std::f32::consts::TAU;
        }
        eng.camera.yaw += dy * k;
        eng.camera.pitch += (pitch - eng.camera.pitch) * k;
    }

    fn view_bob(&self) -> Vec3 {
        let speed = (self.player.horizontal_speed() / WALK_SPEED).min(1.4);
        Vec3::new(self.bob_phase.sin() * 0.012 * speed, -(self.bob_phase * 2.0).sin().abs() * 0.01 * speed, 0.0)
    }

    fn find_targets(&mut self, eng: &Engine) {
        let eye = eng.camera.pos;
        let fwd = eng.camera.forward().as_dvec3();
        self.target = None;
        let mut best = f64::MAX;
        for e in &self.entities {
            let (center, label, radius) = match e.kind {
                EntityKind::Door => (door_box(e).center, if e.state == 1 { "Close door" } else { "Open door" }.to_string(), 0.75),
                EntityKind::Chest => (e.pos + DVec3::Y * 0.5, if e.state == 0 { "Open chest" } else { "Search chest" }.to_string(), 0.8),
                EntityKind::Barrel => (e.pos + DVec3::Y * 0.55, "Search barrel".to_string(), 0.55),
                EntityKind::Creature(kind) if e.state & FLAG_DEAD != 0 && e.state & net::FLAG_LOOT != 0 => (e.pos + DVec3::Y * 0.4, format!("Search {}", kind.name()), (kind.extent() * 0.6).max(0.7)),
                EntityKind::Person(n) => {
                    let p = self.map.society.npc(worldgen::society::NpcId(n));
                    (e.pos + DVec3::Y * 1.0, format!("Talk to {}", p.display_name()), 0.6)
                }
                EntityKind::Creature(kind) if sim::steeds::is_steed(kind) && e.state & (net::FLAG_RIDDEN | FLAG_DEAD) == 0 && self.ride.is_none() && self.shape.is_none() => {
                    let (label, height, radius) = match kind {
                        CreatureKind::Horse => ("Ride horse", 1.3, 1.0),
                        CreatureKind::Donkey => ("Ride donkey", 1.0, 0.8),
                        _ => ("Drive coach", 1.3, 1.4),
                    };
                    (e.pos + DVec3::Y * height, label.to_string(), radius)
                }
                _ => continue,
            };
            let to = center - eye;
            let along = to.dot(fwd);
            if along > 0.0 && along <= REACH && (to - fwd * along).length() < radius && along < best {
                best = along;
                self.target = Some(Target { entity: e.id, label, person: matches!(e.kind, EntityKind::Person(_)) });
            }
        }
    }

    /// How something standing at `p` is lit: underground (no sun), indoors, or outdoors.
    fn light_at(&self, p: DVec3) -> Option<f32> {
        let head = p + DVec3::Y * 1.2;
        if self.colliders.underground(head) {
            return Some(-0.25);
        }
        let indoors = self.map.settlements.iter().any(|t| t.buildings.iter().any(|b| b.contains(p.x, p.z, -0.3) && p.y > b.pos.y - 0.5 && p.y < b.pos.y + 7.5));
        Some(if indoors { 0.0 } else { 1.0 })
    }

    /// Puts the player at `feet` looking along `yaw` and `pitch`.
    fn look_from(&mut self, eng: &mut Engine, feet: DVec3, yaw: f32, pitch: f32) {
        self.player.feet = feet + DVec3::Y * 0.05;
        self.player.vel = Vec3::ZERO;
        self.player.impact = 0.0;
        eng.camera.yaw = yaw;
        eng.camera.pitch = pitch;
    }

    /// One step of an automated capture run.
    fn apply(&mut self, step: &crate::capture::Step, eng: &mut Engine) {
        use crate::capture::Step;
        match *step {
            Step::Wait(_) => {}
            Step::Equip { set, hand, item } => {
                let item = item.and_then(sim::items::find);
                self.client.send(ClientMsg::Equip { slot: set, hand: hand as u8, item });
            }
            Step::Select(set) => self.client.send(ClientMsg::SelectSlot(set)),
            Step::Press(hand) => {
                let status = self.status();
                self.client.send(ClientMsg::Hand { hand: hand as u8, down: true });
                if self.shape.is_some() {
                    self.strike = 0.45;
                } else {
                    self.view.press(hand, status.stamina, status.mana);
                }
            }
            Step::Turn(by) => eng.camera.yaw += by,
            Step::Release(hand) => {
                self.client.send(ClientMsg::Hand { hand: hand as u8, down: false });
                self.view.release(hand);
            }
            Step::TalkNearest | Step::TalkNth(_) => {
                let me = self.player.feet;
                let nth = if let Step::TalkNth(k) = step { *k } else { 0 };
                let mut people: Vec<_> = self.entities.iter().filter(|e| matches!(e.kind, EntityKind::Person(_))).map(|e| (e.id, e.pos, e.rot)).collect();
                people.sort_by(|a, b| a.1.distance(me).total_cmp(&b.1.distance(me)));
                let near = people.get(nth).copied();
                match near {
                    Some((id, pos, rot)) => {
                        let front = pos + (rot * Vec3::Z).as_dvec3() * 2.3;
                        let feet = DVec3::new(front.x, self.map.height_at(front.x, front.z) as f64, front.z);
                        self.look_from(eng, feet, yaw_toward(pos - feet), -0.05);
                        self.client.send(ClientMsg::PlayerState { pos: self.player.feet, yaw: eng.camera.yaw, pitch: 0.0, roll: 0.0, sprint: false, crouch: false, view_tick: self.client.render_tick() });
                        self.talker.open(&mut self.client, id);
                    }
                    None => log::warn!("nobody to talk to"),
                }
            }
            Step::Say(text) => self.talker.script_say(text),
            Step::Leave => self.end_talk(eng),
            Step::Inventory(open) => self.show_inventory = open,
            Step::Move(from, to) => self.client.send(ClientMsg::Move { from, to }),
            Step::InventoryTab(tab) => self.inventory_tab = tab,
            Step::Map(open) => self.show_map = open,
            Step::Weather(fall) => {
                self.forced_weather = fall.map(|f| ((f * 1.5).min(1.0), f));
                if let Some(f) = fall {
                    self.sky = Sky { cloud: (f * 1.5).min(1.0), fall: f, ..self.sky };
                }
            }
            Step::Sky(kind) => {
                self.forced_weather = kind.map(|k| k.looks());
                if let Some((cloud, fall)) = self.forced_weather {
                    self.sky = Sky { cloud, fall, ..self.sky };
                }
            }
            Step::View(yaw, pitch) => {
                eng.camera.yaw = yaw;
                eng.camera.pitch = pitch;
            }
            Step::Pitch(pitch) => eng.camera.pitch = pitch,
            Step::Autopilot(a) => self.autopilot = a,
            Step::Reins(r) => self.reins = r,
            Step::Dismount => self.client.send(ClientMsg::Dismount),
            Step::NearSteed(kind, mount) => {
                let me = self.player.feet;
                let near = self.entities.iter().filter(|e| e.kind == EntityKind::Creature(kind) && e.state & net::FLAG_RIDDEN == 0).min_by(|a, b| a.pos.distance(me).total_cmp(&b.pos.distance(me))).map(|e| (e.id, e.pos, e.rot));
                match near {
                    Some((id, pos, rot)) => {
                        // Beside it, looking at it.
                        let side = pos + (rot * Vec3::X).as_dvec3() * 3.5;
                        let feet = DVec3::new(side.x, self.map.height_at(side.x, side.z) as f64, side.z);
                        self.look_from(eng, feet, yaw_toward(pos - feet), -0.1);
                        self.client.send(ClientMsg::PlayerState { pos: self.player.feet, yaw: eng.camera.yaw, pitch: 0.0, roll: 0.0, sprint: false, crouch: false, view_tick: self.client.render_tick() });
                        if mount {
                            self.client.send(ClientMsg::Interact { entity: id });
                        }
                    }
                    None => log::warn!("no free {} near", kind.name()),
                }
            }
            Step::OpenNearest(kind) => {
                let me = self.player.feet;
                let near = self.entities.iter().filter(|e| e.kind == kind).min_by(|a, b| a.pos.distance(me).total_cmp(&b.pos.distance(me))).map(|e| (e.id, e.pos, e.rot));
                match near {
                    Some((id, pos, rot)) => {
                        let front = pos + (rot * Vec3::Z).as_dvec3() * 1.6 + DVec3::new(0.4, 0.0, 0.0);
                        let feet = DVec3::new(front.x, self.map.height_at(front.x, front.z) as f64, front.z);
                        self.look_from(eng, feet, yaw_toward(pos - feet), -0.35);
                        self.client.send(ClientMsg::PlayerState { pos: self.player.feet, yaw: eng.camera.yaw, pitch: 0.0, roll: 0.0, sprint: false, crouch: false, view_tick: self.client.render_tick() });
                        self.client.send(ClientMsg::Interact { entity: id });
                    }
                    None => log::warn!("no {kind:?} near"),
                }
            }
            Step::TakeAll => self.client.send(ClientMsg::TakeAll),
            Step::CloseContainer => {
                self.client.send(ClientMsg::CloseContainer);
                self.client.container = None;
            }
            Step::RoadStart => {
                if let Some(&k) = sim::steeds::coach_roads(&self.map).first() {
                    let r = &self.map.roads.routes[k];
                    let (a, b) = (r.points[0], r.points[2.min(r.points.len() - 1)]);
                    let p = b + (b - a).normalize_or(worldgen::glam::DVec2::X).perp() * 12.0;
                    let feet = DVec3::new(p.x, self.map.height_at(p.x, p.y) as f64, p.y);
                    self.look_from(eng, feet, yaw_toward(DVec3::new(a.x - p.x, 0.0, a.y - p.y)), -0.05);
                }
            }
            Step::WatchCoach => {
                let me = self.player.feet;
                let coach = self.entities.iter().filter(|e| e.kind == EntityKind::Creature(CreatureKind::Carriage) && e.state & net::FLAG_RIDDEN != 0).min_by(|a, b| a.pos.distance(me).total_cmp(&b.pos.distance(me))).map(|e| (e.pos, e.rot));
                match coach {
                    Some((pos, rot)) => {
                        let side = pos + (rot * Vec3::new(9.0, 0.0, 4.0)).as_dvec3();
                        let feet = DVec3::new(side.x, self.map.height_at(side.x, side.z) as f64, side.z);
                        self.look_from(eng, feet, yaw_toward(pos - (rot * Vec3::Z).as_dvec3() * 1.5 - feet), -0.08);
                    }
                    None => log::warn!("no coach on the road near"),
                }
            }
            Step::Unshift => self.client.send(ClientMsg::Unshift),
            Step::Crouch(on) => self.crouching = on,
            Step::Journal(open) => self.journal.open = open,
            Step::Pause(open) => {
                self.pause_requested = open;
                if !open {
                    self.pause = None;
                }
            }
            Step::AcceptOffers => self.talker.accept_all(),
            Step::Save => self.client.send(ClientMsg::Save),
            Step::Gallery(row) => {
                if let Some(&(feet, yaw, pitch)) = self.gallery.as_ref().and_then(|g| g.views.get(row)) {
                    self.look_from(eng, feet, yaw, pitch);
                }
            }
            Step::Spot(spot) => match crate::gallery::spot(&self.map, spot) {
                Some((feet, yaw, pitch)) => self.look_from(eng, feet, yaw, pitch),
                None => log::warn!("no {spot:?} found in this world"),
            },
            _ => {}
        }
    }

    fn combat_input(&mut self, eng: &mut Engine, was_captured: bool) {
        if self.ride.is_some() {
            // Both hands on the reins.
            return;
        }
        let status = self.status();
        if !was_captured || self.dead() || self.show_inventory || self.show_map || self.journal.open || self.talker.busy() || self.client.container.is_some() {
            return;
        }
        let input = &eng.input;
        let mut slot = None;
        if !self.player.flying && input.scroll != 0.0 {
            let step = if input.scroll > 0.0 { SLOTS - 1 } else { 1 };
            slot = Some((status.active as usize + step) % SLOTS);
        }
        for (k, key) in [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3, KeyCode::Digit4, KeyCode::Digit5, KeyCode::Digit6].iter().take(SLOTS).enumerate() {
            if input.pressed(*key) {
                slot = Some(k);
            }
        }
        if let Some(s) = slot
            && s != status.active as usize
        {
            self.client.send(ClientMsg::SelectSlot(s as u8));
            self.view.update(0.0, status.loadouts[s], status.stamina, status.mana);
        }
        for (hand, button) in [(LEFT, MouseButton::Left), (RIGHT, MouseButton::Right)] {
            if input.button_pressed(button) {
                self.client.send(ClientMsg::Hand { hand: hand as u8, down: true });
                if self.shape.is_some() {
                    self.strike = 0.45;
                } else {
                    self.view.press(hand, status.stamina, status.mana);
                }
            }
            if input.button_released(button) {
                self.client.send(ClientMsg::Hand { hand: hand as u8, down: false });
                self.view.release(hand);
            }
        }
    }

    fn handle_events(&mut self) {
        let level = self.status().level;
        for ev in std::mem::take(&mut self.client.events) {
            match ev {
                GameEvent::Hit { target, head, kill, blocked, sneak, .. } => {
                    self.marker.hit(head, kill, blocked);
                    if sneak {
                        self.toast("Sneak attack".into(), egui::Color32::from_rgb(230, 200, 120));
                    }
                    self.view.impact(if kill { 0.09 } else if blocked { 0.035 } else { 0.06 }, if blocked { 1.4 } else { 1.0 });
                    let found = self.entities.iter().find(|e| e.id == target);
                    let before = self.prev_hp.get(&target).copied();
                    let existing = self.enemies.iter().position(|e| e.id == target).map(|i| self.enemies.remove(i));
                    let bar = match (existing, found) {
                        (Some(mut b), _) => {
                            b.since_hit = 0.0;
                            b
                        }
                        (None, Some(e)) => {
                            let EntityKind::Creature(kind) = e.kind else { continue };
                            let hp = e.hp as f32 / 255.0;
                            EnemyBar {
                                id: target,
                                name: kind.name(),
                                level: e.level,
                                hp,
                                chip: before.map_or(1.0, |b| b as f32 / 255.0).max(hp),
                                since_hit: 0.0,
                                dead_for: None,
                            }
                        }
                        (None, None) => continue,
                    };
                    self.enemies.insert(0, bar);
                    self.enemies.truncate(ENEMY_BARS);
                }
                GameEvent::Parry { .. } => {
                    self.marker.parry = 0.5;
                    self.view.impact(0.12, 1.6);
                }
                GameEvent::Hurt { blocked, .. } => {
                    self.shake = self.shake.max(if blocked { 0.12 } else { 0.28 });
                    if blocked {
                        self.view.impact(0.05, 1.2);
                    }
                }
                GameEvent::Xp { amount } => self.toast(format!("+{amount} xp"), egui::Color32::from_rgb(230, 200, 110)),
                GameEvent::LevelUp { level } => self.banner = Some((format!("Level {level}"), 3.5)),
                GameEvent::SkillUp { skill, level } => {
                    let name = sim::items::Skill::ALL.get(skill as usize).map_or("Skill", |s| s.name());
                    self.toast(format!("{name} {level}"), egui::Color32::from_rgb(140, 200, 255));
                }
                GameEvent::PackFull { left } => {
                    let names: Vec<&str> = left.iter().filter_map(|&i| sim::items::get(i)).map(|d| d.name.as_str()).collect();
                    self.toast(format!("Your pack is full: left {}", names.join(", ")), egui::Color32::from_rgb(230, 140, 90));
                }
                GameEvent::Quest { title, news } => self.toast(format!("{title}: {news}"), crate::journal::GOLD),
                GameEvent::Tidings { text } => self.banner = Some((text, 5.0)),
                GameEvent::Saved { ok } => {
                    if ok {
                        self.toast("Game saved".into(), egui::Color32::from_rgb(150, 220, 160));
                    } else {
                        self.toast("Could not save the game".into(), egui::Color32::from_rgb(230, 120, 100));
                    }
                }
                GameEvent::Loot { items } => {
                    for id in items {
                        if let Some(d) = sim::items::get(id) {
                            self.toast(format!("Found {}", d.name), hud::tier_color(d.tier));
                        }
                    }
                }
            }
        }
        let _ = level;
    }

    fn update_enemy_bars(&mut self, dt: f32) {
        for b in &mut self.enemies {
            b.since_hit += dt;
            match self.entities.iter().find(|e| e.id == b.id) {
                Some(e) => {
                    b.hp = e.hp as f32 / 255.0;
                    if e.state & FLAG_DEAD != 0 {
                        b.hp = 0.0;
                        *b.dead_for.get_or_insert(0.0) += dt;
                    }
                }
                None => *b.dead_for.get_or_insert(0.0) += dt * 2.0,
            }
            if b.since_hit > 0.45 || b.dead_for.is_some() {
                b.chip = (b.chip - dt * 0.9).max(b.hp);
            }
            b.chip = b.chip.max(b.hp);
        }
        self.enemies.retain(|b| b.dead_for.is_none_or(|t| t < 2.5) && b.since_hit < 25.0);
    }

    fn update(&mut self, eng: &mut Engine, fly_speed: &mut f32, was_captured: bool, dt: f32) {
        self.time += dt;
        self.client.update();
        if self.client.just_joined {
            self.client.just_joined = false;
            if let Status::InWorld { world, .. } = &self.client.status
                && !self.placed
            {
                self.player.feet = world.spawn;
            }
        }
        if let Some(p) = self.client.teleport.take() {
            self.player.feet = p;
            self.player.vel = Vec3::ZERO;
            self.player.impact = 0.0;
        }
        self.prev_hp = self.entities.iter().map(|e| (e.id, e.hp)).collect();
        self.entities = self.client.interpolated();
        if !self.placed
            && std::env::var("LUNGJA_START_AT").is_ok_and(|v| v == "wolves")
            && let Some(w) = self
                .entities
                .iter()
                .filter(|e| e.kind == EntityKind::Creature(CreatureKind::Wolf))
                .min_by(|a, b| a.pos.distance(self.player.feet).total_cmp(&b.pos.distance(self.player.feet)))
        {
            let back = DVec3::new(30.0, 0.0, 0.0);
            let p = w.pos + back;
            self.player.feet = DVec3::new(p.x, self.map.height_at(p.x, p.z) as f64, p.z);
            eng.camera.yaw = yaw_toward(-back);
            self.placed = true;
        }
        self.handle_events();
        for (kind, at, radius) in std::mem::take(&mut self.client.bursts) {
            self.effects.burst(kind, at, radius);
            let d = at.distance(self.player.eye()) as f32;
            if d < radius * 8.0 {
                self.shake = self.shake.max(0.5 * (1.0 - d / (radius * 8.0)) * if kind == net::BurstKind::Meteor { 1.6 } else { 1.0 });
            }
        }
        let time_of_day = self.client.latest().map_or(0.35, |s| s.time_of_day);
        for ev in std::mem::take(&mut self.client.talk) {
            self.talker.event(ev, &self.map.society, &mut self.client, &self.player_name, &self.race, time_of_day);
        }
        self.talker.update(&mut self.client);
        for id in std::mem::take(&mut self.talker.accepted) {
            self.client.send(ClientMsg::AcceptQuest(id));
        }
        if let Some((quests, story)) = self.client.journal.take() {
            self.journal.set(quests, story);
        }
        if let Some(why) = self.talker.refused.take() {
            self.toast(why, egui::Color32::from_rgb(230, 190, 150));
        }
        self.face_speaker(eng, dt);
        self.update_enemy_bars(dt);
        self.marker.update(dt);
        for t in &mut self.toasts {
            t.t -= dt;
        }
        self.toasts.retain(|t| t.t > 0.0);
        if let Some((_, t)) = &mut self.banner {
            *t -= dt;
            if *t <= 0.0 {
                self.banner = None;
            }
        }

        self.movement(eng, fly_speed, dt);
        let under = if self.colliders.underground(eng.camera.pos) { 1.0 } else { 0.0 };
        self.underground += (under - self.underground) * (dt * 2.5).min(1.0);
        self.update_weather(eng.camera.pos, dt);
        self.find_targets(eng);
        let busy = self.talker.busy();
        if self.client.container.is_some() {
            if eng.input.pressed(KeyCode::KeyE) {
                self.client.send(ClientMsg::CloseContainer);
                self.client.container = None;
                eng.set_mouse_captured(true);
            } else if eng.input.pressed(KeyCode::KeyR) {
                self.client.send(ClientMsg::TakeAll);
            }
        } else if self.ride.is_some() && eng.input.pressed(KeyCode::KeyE) && !busy {
            self.client.send(ClientMsg::Dismount);
        } else if eng.input.pressed(KeyCode::KeyE)
            && !busy
            && let Some(t) = &self.target
        {
            if t.person {
                self.talker.open(&mut self.client, t.entity);
                eng.set_mouse_captured(false);
            } else {
                self.client.send(ClientMsg::Interact { entity: t.entity });
            }
        }
        if busy && eng.input.pressed(KeyCode::Escape) {
            self.end_talk(eng);
        }
        if eng.input.pressed(KeyCode::Tab) && !busy {
            self.show_inventory = !self.show_inventory;
            eng.set_mouse_captured(!self.show_inventory);
        }
        if eng.input.pressed(KeyCode::KeyR) && !busy && self.shape.is_some() {
            self.client.send(ClientMsg::Unshift);
        }
        if eng.input.pressed(KeyCode::F5) && !busy {
            self.client.send(ClientMsg::Save);
        }
        if eng.input.pressed(KeyCode::KeyJ) && !busy {
            self.journal.open = !self.journal.open;
            eng.set_mouse_captured(!self.journal.open);
        }
        self.combat_input(eng, was_captured);
        let status = self.status();
        self.view.update(dt, status.loadouts[status.active as usize], status.stamina, status.mana);
        if status.active != self.shown_set {
            let n = SLOTS as u8;
            self.roll = if status.active == (self.shown_set + 1) % n {
                1.0
            } else if (status.active + 1) % n == self.shown_set {
                -1.0
            } else {
                0.0
            };
            self.shown_set = status.active;
        }
        self.roll *= (-14.0 * dt).exp();

        self.send_timer += dt;
        if self.send_timer >= SEND_INTERVAL {
            self.send_timer = 0.0;
            let cam = &eng.camera;
            let view_tick = self.client.render_tick();
            // An animal faces its body's way (and strikes there); a flying bird sends its whole attitude, and
            // beating its wings hard tires it like sprinting.
            let ((yaw, pitch, roll), sprint) = match (self.shape, &self.flight) {
                _ if let Some(r) = &self.ride => ((r.yaw, 0.0, 0.0), self.sprinting),
                (_, Some(f)) => (f.angles(), f.throttle > 0.55),
                (Some(net::Form::Bird), None) => ((self.body_yaw, 0.0, 0.0), false),
                (Some(_), None) => ((self.body_yaw, cam.pitch, 0.0), self.sprinting),
                (None, _) => ((cam.yaw, cam.pitch, 0.0), self.sprinting),
            };
            self.client.send(ClientMsg::PlayerState { pos: self.player.feet, yaw, pitch, roll, sprint, crouch: self.crouching, view_tick });
        }

        let camera = eng.camera.clone();
        self.terrain.update(&mut eng.renderer, &camera);
        self.towns.draw(&mut eng.renderer, &camera, self.time);
        self.draw_weather(&mut eng.renderer, &camera);
        if let Some(g) = &self.gallery {
            g.draw(&mut eng.renderer, &camera);
            self.creatures.draw_showcase(&mut eng.renderer, &camera, &g.showcase, dt);
        }
        let mut dynamic: Vec<PointLight> = Vec::new();
        let me = self.client.player_id();
        self.creatures.begin(dt);
        if let Some(r) = self.ride
            && !self.dead()
        {
            let moving = if r.speed.abs() > 0.2 { net::FLAG_MOVING } else { 0 };
            let e = RenderEntity { id: r.id, kind: EntityKind::Creature(r.kind), pos: self.player.feet, rot: Quat::from_rotation_y(std::f32::consts::PI - r.yaw), state: net::FLAG_RIDDEN | moving, hp: 255, level: 0 };
            let light = self.light_at(e.pos);
            let race = self.race.clone();
            self.creatures.draw_steed(&mut eng.renderer, &camera, &e, r.kind, dt, light, Some(&race));
        }
        if let (Some(form), Some(id)) = (self.shape, me)
            && !self.dead()
        {
            let (pos, rot, mut state) = match &self.flight {
                Some(f) => (f.pos, f.rot, net::FLAG_DRAW | if f.throttle > 0.55 { net::FLAG_DASH } else { 0 }),
                None => (self.player.feet, Quat::from_rotation_y(-self.body_yaw), 0),
            };
            state |= net::form_flags(Some(form));
            if self.strike > 0.0 {
                state |= FLAG_ATTACK;
            }
            let e = RenderEntity { id, kind: EntityKind::Player, pos, rot, state, hp: 255, level: 0 };
            let light = self.light_at(pos);
            self.creatures.draw_form(&mut eng.renderer, &camera, &e, form, dt, light);
        }
        for e in &self.entities {
            if Some(e.id) == me || self.ride.is_some_and(|r| r.id == e.id) || (e.kind == EntityKind::Player && net::mount_of(e.state).is_some()) {
                continue;
            }
            match e.kind {
                EntityKind::Chest => {
                    self.creatures.draw_chest(&mut eng.renderer, &camera, e, dt);
                    continue;
                }
                EntityKind::Person(n) => {
                    if e.pos.distance(camera.pos) < 140.0 {
                        let light = self.light_at(e.pos);
                        self.creatures.draw_person(&mut eng.renderer, &camera, e, self.map.society.npc(worldgen::society::NpcId(n)), dt, light);
                    }
                    continue;
                }
                EntityKind::Player if e.pos.distance(camera.pos) < 150.0 && self.creatures.draw_player(&mut eng.renderer, &camera, e, dt, self.light_at(e.pos)) => continue,
                EntityKind::Creature(kind) if kind != CreatureKind::Dummy => {
                    if e.pos.distance(camera.pos) < 140.0 + kind.extent() * 25.0 {
                        let light = self.light_at(e.pos);
                        self.creatures.draw(&mut eng.renderer, &camera, e, kind, dt, light);
                        if let Some(ring) = self.hitbox_ring {
                            // Debug (LUNGJA_HITBOXES=1): each hitbox sphere as three rings, gold for the head.
                            let s = kind.scale();
                            for h in kind.hitboxes() {
                                let c = e.pos + (e.rot * (h.center * s)).as_dvec3();
                                let tint = if h.head { Vec4::new(1.0, 0.8, 0.2, 1.0) } else { Vec4::new(0.2, 0.9, 1.0, 1.0) };
                                for turn in [engine::glam::Quat::IDENTITY, engine::glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), engine::glam::Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)] {
                                    eng.renderer.draw_no_shadow(&camera, ring, c, e.rot * turn, Vec3::splat(h.radius * s), tint);
                                }
                            }
                        }
                    }
                    continue;
                }
                _ => {}
            }
            let Some(mesh) = self.meshes.get(e.kind) else { continue };
            let mut pos = e.pos;
            let mut tint = Vec4::ONE;
            if let EntityKind::Creature(_) = e.kind {
                if e.state & FLAG_HURT != 0 {
                    tint = Vec4::new(1.4, 0.55, 0.5, 1.0);
                } else if e.state & FLAG_DEAD != 0 {
                    tint = Vec4::new(0.75, 0.7, 0.7, 1.0);
                }
                if e.state & FLAG_ATTACK != 0 {
                    pos += (e.rot * Vec3::Z).as_dvec3() * 0.35;
                }
            }
            if let EntityKind::Projectile(kind) = e.kind {
                self.effects.trail(e.pos, kind, dt);
                self.effects.halo(&mut eng.renderer, &camera, e.pos, kind);
                let color = match kind {
                    ProjectileKind::Firebolt => Some((Vec3::new(1.0, 0.5, 0.15) * 2.0, 7.0)),
                    ProjectileKind::Fireball => Some((Vec3::new(1.0, 0.5, 0.15) * 2.6, 9.0)),
                    ProjectileKind::Meteor => Some((Vec3::new(1.0, 0.45, 0.12) * 4.0, 18.0)),
                    ProjectileKind::Frost | ProjectileKind::IceCone => Some((Vec3::new(0.5, 0.85, 1.0) * 1.5, 5.0)),
                    ProjectileKind::Fear => Some((Vec3::new(0.7, 0.35, 1.0) * 1.5, 5.0)),
                    ProjectileKind::Wind => Some((Vec3::new(0.7, 0.8, 0.9), 4.0)),
                    ProjectileKind::Spark => Some((Vec3::new(1.0, 0.5, 0.95) * 1.5, 4.0)),
                    ProjectileKind::Arrow | ProjectileKind::Bolt | ProjectileKind::Dart | ProjectileKind::Stone => None,
                };
                if let Some((color, radius)) = color {
                    dynamic.push(PointLight { pos, color, radius, indoor: false, flicker: true, everywhere: true });
                }
            }
            eng.renderer.draw(&camera, mesh, pos, e.rot, Vec3::ONE, tint);
        }
        self.creatures.end();
        // Spells being held: the jet of a Fire Cast from the hand, the ring where a Meteor will fall.
        let status = self.status();
        let mut aim = None;
        if !self.dead() && !self.player.flying && self.shape.is_none() && self.ride.is_none() {
            match self.view.held_spell() {
                Some((hand, spell @ (sim::items::Spell::FireCast | sim::items::Spell::HealOther))) if status.mana > 0.0 => {
                    let heal = spell == sim::items::Spell::HealOther;
                    let side = if hand == sim::items::LEFT { -1.0 } else { 1.0 };
                    let from = camera.pos + (camera.right() * 0.3 * side - Vec3::Y * 0.25 + camera.forward() * 0.75).as_dvec3();
                    self.effects.flame_jet(from, camera.forward(), dt, heal);
                    let color = if heal { Vec3::new(0.4, 1.0, 0.45) } else { Vec3::new(1.0, 0.5, 0.15) * 2.5 };
                    dynamic.push(PointLight { pos: from + camera.forward().as_dvec3() * 2.0, color, radius: 9.0, indoor: false, flicker: !heal, everywhere: true });
                }
                Some((_, sim::items::Spell::Meteor)) => {
                    let target = sim::meteor_target(&self.map, &self.colliders, camera.pos, camera.forward().as_dvec3());
                    aim = Some((target, sim::items::Spell::Meteor.burst()));
                }
                _ => {}
            }
        }
        self.effects.aim(aim);
        self.effects.update(dt);
        dynamic.extend(self.effects.draw(&mut eng.renderer, &camera, self.time));
        if !self.dead() && !self.player.flying && self.talker.convo.is_none() && self.shape.is_none() && self.ride.is_none() {
            dynamic.extend(self.view.draw(&mut eng.renderer, &camera, self.view_bob()));
        }
        if let Some(g) = &self.gallery {
            dynamic.extend(g.lights.iter().cloned());
        }
        dynamic.sort_by(|a, b| a.pos.distance_squared(camera.pos).total_cmp(&b.pos.distance_squared(camera.pos)));
        dynamic.truncate(4);
        let mut lights = self.towns.nearest_lights(camera.pos, MAX_LIGHTS - dynamic.len());
        lights.extend(dynamic);
        eng.renderer.lights = lights;
    }

    fn hud(&mut self, ctx: &egui::Context, eng: &mut Engine) {
        let status = self.status();
        if self.flight.is_none() && self.ride.is_none() {
            hud::crosshair(ctx, self.view.bow_draw(), &self.marker);
        }
        if let Some(r) = self.ride
            && !status.dead
        {
            hud::riding(ctx, r.kind, r.speed);
        }
        hud::hurt(ctx, status.hurt);
        if let Some(form) = self.shape
            && !status.dead
        {
            let instruments = self.flight.map(|f| hud::Instruments { gauges: f.gauges(), throttle: f.throttle, height: (f.pos.y - self.surface(f.pos)) as f32, tired: status.stamina <= 1.0 });
            hud::form(ctx, form, instruments.as_ref());
        }
        if !self.player.flying {
            let art = self.art.get_or_insert_with(|| hud::Art::load(ctx)).clone();
            hud::vitals(ctx, &status, &art, self.time);
            if self.crouching && !status.dead {
                hud::sneak_eye(ctx, status.seen);
            }
            hud::rolodex(ctx, &status, self.roll, &art);
        }
        self.radar(ctx, eng);
        if let Some(q) = self.journal.tracked() {
            let me = self.player.feet;
            let far = q.target.map(|t| worldgen::glam::DVec2::new(t[0] - me.x, t[1] - me.z).length());
            crate::journal::tracker(ctx, q, far, hud::radar_bottom(ctx) + 6.0);
        }
        hud::enemies(ctx, &self.enemies, status.level);
        hud::toasts(ctx, &self.toasts);
        if let Some((text, t)) = &self.banner {
            hud::banner(ctx, text, *t);
        }
        if status.dead {
            hud::death(ctx);
        }

        if self.talker.ui(ctx) {
            self.end_talk(eng);
        }
        if let Some(t) = self.target.as_ref().filter(|_| !self.talker.busy()) {
            egui::Area::new(egui::Id::unique("prompt")).anchor(egui::Align2::CENTER_CENTER, [0.0, 60.0]).show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.label(egui::RichText::new(format!("[E]  {}", t.label)).size(18.0));
                });
            });
        }

        let p = self.player.feet;
        let place = self.map.town_at(p.x, p.z, 20.0).map(|t| t.name.clone()).or_else(|| {
            self.map.dungeons.iter().find(|d| d.plinth_distance(p.x, p.z) < 25.0 || d.tile_at(p).is_some()).map(|d| d.name.clone())
        }).or_else(|| self.map.strongholds.iter().find(|h| h.contains(p)).map(|h| h.name.clone()))
        .or_else(|| self.map.cities.iter().find(|c| c.contains(p)).map(|c| c.name.clone()))
        .or_else(|| self.map.warcamps.iter().find(|w| w.contains(p)).map(|w| w.name.clone()))
        .or_else(|| self.map.coves.iter().find(|c| c.contains(p)).map(|c| c.name.clone()));
        if let Some(name) = place {
            // The place's name on a brass plate at the top of the screen.
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("place")));
            crate::theme::plaque(&p, egui::Pos2::new(ctx.content_rect().center().x, 34.0), &name, crate::theme::heading_font(22.0));
        }

        if self.journal.open {
            match self.journal.ui(ctx) {
                Some(crate::journal::JournalAction::Abandon(id)) => self.client.send(ClientMsg::AbandonQuest(id)),
                None => {}
            }
            if !self.journal.open {
                eng.set_mouse_captured(true);
            }
        }
        if let Some(view) = self.client.container.clone() {
            if eng.mouse_captured() {
                eng.set_mouse_captured(false);
            }
            match crate::pack_ui::container(ctx, &view, &status) {
                Some(crate::pack_ui::LootAction::Take(k)) => self.client.send(ClientMsg::Take { index: k }),
                Some(crate::pack_ui::LootAction::TakeAll) => self.client.send(ClientMsg::TakeAll),
                Some(crate::pack_ui::LootAction::Leave(k)) => self.client.send(ClientMsg::Leave { index: k }),
                Some(crate::pack_ui::LootAction::Close) => {
                    self.client.send(ClientMsg::CloseContainer);
                    self.client.container = None;
                    eng.set_mouse_captured(true);
                }
                None => {}
            }
        } else if self.container_was_open {
            // The host closed it (walked off): back to looking around.
            if !self.show_inventory && !self.show_map && !self.journal.open {
                eng.set_mouse_captured(true);
            }
        }
        self.container_was_open = self.client.container.is_some();
        if self.show_inventory {
            let mut open = true;
            match hud::inventory(ctx, &status, &mut self.inventory_tab, &mut open) {
                Some(InventoryAction::Move { from, to }) => self.client.send(ClientMsg::Move { from, to }),
                Some(InventoryAction::Select(set)) => self.client.send(ClientMsg::SelectSlot(set)),
                None => {}
            }
            if !open {
                self.show_inventory = false;
            }
        }

        if !eng.mouse_captured() && self.joined_at.elapsed().as_secs_f32() < 15.0 && !self.show_inventory {
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::unique("hint")));
            let r = ctx.content_rect();
            crate::theme::shadowed(
                &p,
                egui::Pos2::new(r.center().x, r.bottom() - 130.0),
                egui::Align2::CENTER_BOTTOM,
                "Click to play   Mouse: left/right hand   Wheel or 1-6: weapon set   Ctrl: dodge   C: crouch   R: own shape   Tab: inventory   J: journal   M: map   F5: save   Esc: menu",
                egui::FontId::proportional(19.0),
                crate::theme::LIGHT,
            );
        }
    }

    /// Eases toward the weather where the camera is (`worldgen::weather`, from the host's clock).
    fn update_weather(&mut self, at: DVec3, dt: f32) {
        let secs = self.client.latest().map_or(0.0, |s| s.tick as f64 / self.client.tick_rate);
        let w = worldgen::weather::at(&self.map, at.x, at.z, secs);
        let (cloud, fall) = self.forced_weather.unwrap_or((w.cloud, w.fall));
        let jumped = self.sky.at.is_none_or(|p| p.distance(at) > 60.0);
        self.sky.at = Some(at);
        let ease = |v: &mut f32, to: f32, rate: f32| *v += (to - *v) * if jumped { 1.0 } else { (dt * rate).min(1.0) };
        ease(&mut self.sky.cloud, cloud, 0.2);
        ease(&mut self.sky.fall, fall, 0.25);
        ease(&mut self.sky.snowy, if w.snow { 1.0 } else { 0.0 }, 0.5);
        ease(&mut self.sky.open, if self.colliders.sheltered(at) { 0.0 } else { 1.0 }, 5.0);
        self.sky.wind = w.wind;
        // Winds aloft are stronger: the clouds cross the sky faster than the rain drifts.
        for k in 0..2 {
            self.sky.drift[k] = (self.sky.drift[k] + w.wind[k] * 6.0 * dt) % 1.0e5;
        }
    }

    /// Seconds into the world's clock (the host's ticks).
    fn world_secs(&self) -> f64 {
        self.client.latest().map_or(0.0, |s| s.tick as f64 / self.client.tick_rate)
    }

    /// Rain and snow around the camera, lit like the sky.
    fn draw_weather(&self, renderer: &mut engine::render::Renderer, camera: &engine::camera::Camera) {
        let amount = self.sky.fall * self.sky.open;
        if amount < 0.01 {
            return;
        }
        let light = (renderer.lighting.ambient + renderer.lighting.sun_color.length() * 0.25).min(1.1);
        let snow = amount * self.sky.snowy;
        let rain = amount * (1.0 - self.sky.snowy);
        if rain > 0.01 {
            renderer.draw_precipitation(camera, self.precip_mesh, (36.0, 20.0), false, rain, Vec3::new(0.66, 0.7, 0.78) * (0.35 + light));
        }
        if snow > 0.01 {
            renderer.draw_precipitation(camera, self.precip_mesh, (28.0, 14.0), true, snow, Vec3::new(0.95, 0.96, 1.0) * (0.3 + light));
        }
    }

    /// The world map picture, made on first use and shared by the map window and the radar.
    fn map_texture(&mut self, ctx: &egui::Context) -> egui::TextureHandle {
        self.map_texture
            .get_or_insert_with(|| {
                let pixels = worldgen::preview::render(&self.map, worldgen::preview::Layer::Political, MAP_PX);
                let img = egui::ColorImage::from_rgba_unmultiplied([MAP_PX, MAP_PX], &pixels);
                ctx.load_texture("world-map", img, egui::TextureOptions::LINEAR)
            })
            .clone()
    }

    fn radar(&mut self, ctx: &egui::Context, eng: &Engine) {
        let texture = self.map_texture(ctx).id();
        let art = self.art.get_or_insert_with(|| hud::Art::load(ctx)).clone();
        let me = eng.camera.pos;
        let near = |p: DVec3| p.with_y(0.0).distance(me.with_y(0.0)) < 400.0;
        let dots: Vec<(DVec3, egui::Color32)> = self
            .entities
            .iter()
            .filter(|e| e.state & FLAG_DEAD == 0 && near(e.pos))
            .filter_map(|e| match e.kind {
                EntityKind::Creature(CreatureKind::Dummy) => None,
                EntityKind::Creature(_) => Some((e.pos, egui::Color32::from_rgb(235, 60, 50))),
                EntityKind::Player if e.pos.distance(self.player.feet) > 1.0 => Some((e.pos, egui::Color32::from_rgb(90, 160, 255))),
                EntityKind::Person(_) => Some((e.pos, egui::Color32::from_rgb(150, 220, 140))),
                _ => None,
            })
            .collect();
        let places: Vec<(worldgen::glam::DVec2, &str)> = self
            .map
            .society
            .sites
            .iter()
            .filter(|s| near(DVec3::new(s.pos.x, 0.0, s.pos.y)))
            .map(|s| (s.pos, s.name.as_str()))
            .collect();
        let f = eng.camera.forward();
        hud::radar(
            ctx,
            &hud::Radar {
                texture,
                world_size: self.map.size() as f64,
                pos: me,
                forward: (f.x as f64, f.z as f64),
                dots: &dots,
                places: &places,
                quest: self.journal.tracked().and_then(|q| q.target).map(|t| worldgen::glam::DVec2::new(t[0], t[1])),
            },
            &art,
        );
    }

    fn map_window(&mut self, ctx: &egui::Context, eng: &mut Engine) {
        let tex = self.map_texture(ctx);
        // Room for the frame, the title plate and the legend.
        let side = (ctx.content_rect().height() - 260.0).clamp(280.0, 900.0);
        let size = self.map.size() as f64;
        let mut open = self.show_map;
        crate::theme::window(ctx, "Map", &mut open, |ui| {
            let img = egui::Image::new(egui::load::SizedTexture::new(tex.id(), egui::vec2(side, side))).sense(egui::Sense::click());
            let resp = ui.add(img);
            let rect = resp.rect;
            let to_screen = |x: f64, z: f64| rect.min + egui::vec2((x / size) as f32 * side, (z / size) as f32 * side);
            let p = eng.camera.pos;
            let me = to_screen(p.x, p.z);
            let f = eng.camera.forward();
            let painter = ui.painter_at(rect);
            for s in &self.map.society.sites {
                if s.kind.rank() < 2 && s.layout.is_none() {
                    continue;
                }
                let at = to_screen(s.pos.x, s.pos.y);
                let (font, color) = if s.layout.is_some() { (15.0, egui::Color32::WHITE) } else { (12.0, egui::Color32::from_rgb(235, 235, 210)) };
                painter.text(at + egui::vec2(0.0, -7.0), egui::Align2::CENTER_BOTTOM, &s.name, egui::FontId::proportional(font), color);
            }
            for c in &self.map.cities {
                let at = to_screen(c.center.x, c.center.z);
                painter.circle_filled(at, 5.5, egui::Color32::from_rgb(90, 200, 120));
                painter.text(at + egui::vec2(0.0, -8.0), egui::Align2::CENTER_BOTTOM, &c.name, egui::FontId::proportional(14.0), egui::Color32::from_rgb(190, 255, 200));
            }
            for c in &self.map.coves {
                let at = to_screen(c.center.x, c.center.z);
                let s = 6.0;
                painter.add(egui::Shape::convex_polygon(vec![at + egui::vec2(0.0, -s), at + egui::vec2(s, 0.0), at + egui::vec2(0.0, s), at + egui::vec2(-s, 0.0)], egui::Color32::from_rgb(120, 170, 60), egui::Stroke::NONE));
                painter.text(at + egui::vec2(0.0, -8.0), egui::Align2::CENTER_BOTTOM, &c.name, egui::FontId::proportional(13.0), egui::Color32::from_rgb(200, 240, 160));
            }
            for w in &self.map.warcamps {
                let at = to_screen(w.center.x, w.center.z);
                let s = 6.0;
                painter.add(egui::Shape::convex_polygon(vec![at + egui::vec2(0.0, -s), at + egui::vec2(s, s * 0.8), at + egui::vec2(-s, s * 0.8)], egui::Color32::from_rgb(180, 60, 40), egui::Stroke::NONE));
                painter.text(at + egui::vec2(0.0, -8.0), egui::Align2::CENTER_BOTTOM, &w.name, egui::FontId::proportional(13.0), egui::Color32::from_rgb(255, 190, 170));
            }
            for h in &self.map.strongholds {
                let at = to_screen(h.origin.x, h.origin.z);
                painter.rect_filled(egui::Rect::from_center_size(at, egui::vec2(9.0, 9.0)), 1.0, egui::Color32::from_rgb(200, 160, 60));
                painter.text(at + egui::vec2(0.0, -8.0), egui::Align2::CENTER_BOTTOM, &h.name, egui::FontId::proportional(14.0), egui::Color32::from_rgb(255, 225, 150));
            }
            for d in &self.map.dungeons {
                let c = d.crypt_origin();
                let at = to_screen(c.x, c.z);
                painter.rect_filled(egui::Rect::from_center_size(at, egui::vec2(7.0, 7.0)), 1.0, egui::Color32::from_rgb(60, 20, 20));
                painter.text(at + egui::vec2(0.0, -8.0), egui::Align2::CENTER_BOTTOM, &d.name, egui::FontId::proportional(13.0), egui::Color32::from_rgb(255, 210, 190));
            }
            for e in &self.entities {
                if e.kind == EntityKind::Creature(CreatureKind::Wolf) && e.state & FLAG_DEAD == 0 {
                    painter.circle_filled(to_screen(e.pos.x, e.pos.z), 2.0, egui::Color32::from_rgb(90, 90, 90));
                }
            }
            // The followed quest: a gold pin where it leads, pulsing.
            if let Some(q) = self.journal.tracked()
                && let Some(t) = q.target
            {
                let at = to_screen(t[0], t[1]);
                let pulse = (self.time * 3.0).sin() * 0.5 + 0.5;
                painter.circle_stroke(at, 9.0 + pulse * 6.0, egui::Stroke::new(2.0, crate::journal::GOLD.gamma_multiply(0.7 - pulse * 0.5)));
                crate::journal::pin(&painter, at - egui::vec2(0.0, 14.0), 7.0);
                painter.text(at + egui::vec2(0.0, 6.0), egui::Align2::CENTER_TOP, &q.title, egui::FontId::proportional(14.0), crate::journal::GOLD);
            }
            painter.line_segment([me, me + egui::vec2(f.x, f.z).normalized() * 14.0], egui::Stroke::new(2.0, egui::Color32::WHITE));
            painter.circle_filled(me, 5.0, egui::Color32::from_rgb(220, 40, 40));

            if let Some(pos) = resp.hover_pos() {
                let x = ((pos.x - rect.min.x) / side) as f64 * size;
                let z = ((pos.y - rect.min.y) / side) as f64 * size;
                let biome = self.map.biome_at(x, z).info().name;
                let h = self.map.height_at(x, z);
                let soc = &self.map.society;
                let here = worldgen::glam::DVec2::new(x, z);
                let mut info = format!("{biome}, {h:.0} m");
                if let Some(r) = soc.atlas.region_at(here) {
                    info += &format!("\n{}", soc.regions[r.index()].name);
                }
                if let Some(f) = soc.atlas.owner_at(here) {
                    info += &format!("\n{}", soc.faction(f).name);
                }
                let near = 120.0 * size / 8192.0;
                if let Some(s) = soc.sites.iter().find(|s| s.pos.distance(here) < near) {
                    info += &format!("\n{} ({})", s.name, s.kind.name());
                } else if let Some(c) = soc.camps.iter().find(|c| c.pos.distance(here) < near) {
                    info += &format!("\n{} ({})", c.name, c.kind.name());
                }
                resp.clone().on_hover_text(format!("{info}\nclick to teleport"));
                if resp.clicked() {
                    let ground = self.map.height_at(x, z).max(0.0) as f64;
                    self.player.feet = DVec3::new(x, ground + 1.0, z);
                    self.player.vel = Vec3::ZERO;
                }
            }
            ui.set_max_width(side);
            ui.label(egui::RichText::new("Red: you   Grey: wolves   White: settlements   Red dots: camps   Green: hunters   Gold: Seraph ruins   Orange: expert   Purple: legendary   Dark squares: crypts   Gold squares: dwarven holds   Green circles: elven cities   Red triangles: orc strongholds   Green diamonds: goblin coves").size(14.0).color(crate::theme::INK_FADED));
        });
        self.show_map = open;
    }
}

impl Game for GameApp {
    fn update(&mut self, eng: &mut Engine, dt: f32) {
        self.clock += dt;
        if let Some(script) = &mut self.script {
            let dir = script.dir.clone();
            let in_world = matches!(self.phase, Phase::Playing(_));
            for step in script.tick(dt, in_world) {
                self.script_step(step, eng, &dir);
            }
        }
        if let Phase::Generating { rx, .. } = &self.phase
            && let Ok(map) = rx.try_recv()
        {
            self.start_session(eng, map);
        }

        let was_captured = eng.mouse_captured();
        if eng.input.pressed(KeyCode::Escape) {
            eng.set_mouse_captured(false);
            if let Phase::Playing(s) = &mut self.phase {
                s.escape(eng);
            }
        }
        if let Phase::Playing(s) = &self.phase
            && s.pause.is_some()
        {
            eng.input.swallow();
        }
        let ui_open = match &self.phase {
            Phase::Playing(s) => s.show_inventory || s.talker.busy() || s.pause.is_some(),
            _ => true,
        };
        if eng.input.button_pressed(MouseButton::Left) && !eng.mouse_captured() && !eng.egui_wants_pointer && !ui_open {
            eng.set_mouse_captured(true);
        }
        if eng.input.pressed(KeyCode::F1) {
            self.show_debug = !self.show_debug;
        }
        if eng.input.pressed(KeyCode::F11) {
            eng.toggle_fullscreen();
        }

        let mut server_time = 0.35;
        let mut under = 0.0;
        let mut weather = (worldgen::weather::SUNNY, 0.0, 0.0);
        let mut drift = [0.0; 2];
        let mut secs = 0.0;
        if let Phase::Playing(session) = &mut self.phase {
            if eng.input.pressed(KeyCode::KeyM) && !session.talker.busy() {
                session.show_map = !session.show_map;
                if session.show_map {
                    eng.set_mouse_captured(false);
                }
            }
            session.update(eng, &mut self.fly_speed, was_captured, dt);
            server_time = session.client.latest().map_or(0.35, |s| s.time_of_day);
            under = session.underground;
            eng.renderer.overlay_light = session.light_at(session.player.feet);
            weather = (session.sky.cloud, session.sky.fall, session.sky.snowy);
            drift = session.sky.drift;
            secs = session.world_secs();
        }
        let time = self.time_override.unwrap_or(server_time);
        let lit = sky::weather(sky::lighting(time, self.fog_density, sky::moon_phase(secs)), weather.0, weather.1, weather.2, drift);
        eng.renderer.lighting = sky::underground(lit, under);
    }

    fn ui(&mut self, ctx: &egui::Context, eng: &mut Engine) {
        if self.art.is_none() {
            crate::theme::install(ctx);
        }
        let art = self.art.get_or_insert_with(|| hud::Art::load(ctx)).clone();
        let mut action = crate::menu::Action::None;
        let mut main_menu = false;
        match &mut self.phase {
            Phase::Menu(screen) => action = crate::menu::ui(ctx, screen, &art, &mut self.cfg, eng, self.clock),
            Phase::Generating { progress, .. } => {
                let (stage, f) = progress.lock().unwrap().clone();
                crate::menu::loading(ctx, &art, self.clock, &stage, f, self.cfg.seed);
            }
            Phase::Playing(session) => {
                session.art.get_or_insert_with(|| art.clone());
                if let Some(screen) = &mut session.pause {
                    match crate::menu::pause(ctx, screen, &art, &mut self.cfg, eng) {
                        crate::menu::PauseAction::None => {}
                        crate::menu::PauseAction::Resume => session.resume(eng),
                        crate::menu::PauseAction::Save => {
                            session.client.send(ClientMsg::Save);
                            session.resume(eng);
                        }
                        crate::menu::PauseAction::MainMenu => main_menu = true,
                        crate::menu::PauseAction::Quit => eng.quit(),
                    }
                } else {
                    session.hud(ctx, eng);
                    if session.show_map {
                        session.map_window(ctx, eng);
                    }
                    if session.pause_requested {
                        session.pause_requested = false;
                        session.pause = Some(crate::menu::Pause::open(ctx));
                    }
                }
            }
        }
        if main_menu {
            self.leave_world(eng);
        }
        if self.show_debug {
            self.debug_window(ctx, eng);
        }
        match action {
            crate::menu::Action::Begin(character) => self.begin(character),
            crate::menu::Action::Load(path, meta) => self.load(path, meta),
            crate::menu::Action::Quit => eng.quit(),
            crate::menu::Action::None => {}
        }
    }

    fn exiting(&mut self, eng: &mut Engine) {
        if let Phase::Playing(session) = &mut self.phase {
            session.leave();
        }
        self.cfg.graphics = eng.settings.clone();
        self.cfg.save(Path::new("settings.ron"));
    }
}

impl GameApp {
    /// Back to the main menu: the host saves the world as it stops.
    fn leave_world(&mut self, eng: &mut Engine) {
        if let Phase::Playing(session) = &mut self.phase {
            session.leave();
        }
        eng.set_mouse_captured(false);
        self.phase = Phase::Menu(crate::menu::Screen::Main);
    }

    fn debug_window(&mut self, ctx: &egui::Context, eng: &mut Engine) {
        let session = match &self.phase {
            Phase::Playing(s) => Some(s),
            _ => None,
        };
        let snap = session.and_then(|s| s.client.latest());
        let server_time = snap.map_or(0.35, |s| s.time_of_day);

        egui::Window::new("Debug").default_pos([12.0, 200.0]).resizable(false).show(ctx, |ui| {
            ui.label(format!("{:.0} fps  {:.2} ms", eng.stats.fps, eng.stats.frame_ms));
            ui.label(format!("GPU: {}", eng.renderer.adapter_name));
            ui.label(format!("triangles: {}   meshes: {}", eng.renderer.triangles_last_frame, eng.renderer.mesh_count()));
            let rs = eng.renderer.stats;
            ui.label(format!("drawn {}  culled {}  shadow casters {} ({}k tris)", rs.drawn, rs.culled, rs.shadow_drawn, rs.shadow_triangles / 1000));
            ui.checkbox(&mut eng.renderer.culling, "culling");
            if let Some(s) = session {
                let t = s.terrain.stats;
                ui.label(format!("terrain nodes: {} drawn, {} cached, {} building", t.drawn, t.cached, t.pending));
                ui.separator();
                let status = match &s.client.status {
                    Status::Connecting => "connecting".to_string(),
                    Status::InWorld { world, .. } => format!("in world '{}' (seed {})", world.name, world.seed),
                    Status::Failed(r) => format!("failed: {r}"),
                };
                ui.label(format!("status: {status}"));
                ui.label(format!("server tick: {}   entities: {}", snap.map_or(0, |s| s.tick), snap.map_or(0, |s| s.entities.len())));
                let p = s.player.feet;
                let mode = if s.player.flying {
                    "flying"
                } else if s.player.swimming {
                    "swimming"
                } else if s.underground > 0.5 {
                    "underground"
                } else {
                    "walking"
                };
                ui.label(format!("pos: {:.0} {:.1} {:.0}   {mode}", p.x, p.y, p.z));
                if s.map.in_bounds(p.x, p.z) {
                    let ground = s.map.height_at(p.x, p.z);
                    ui.label(format!("ground: {ground:.1} m   biome: {}", s.map.biome_at(p.x, p.z).info().name));
                }
            }
            ui.label(format!("fly speed: {:.0} m/s", self.fly_speed));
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
            ui.label("WASD move   Shift sprint   Space jump   Ctrl dodge   C crouch   E use");
            ui.label("Left/right mouse: left/right hand   Wheel or 1-6: weapon set");
            ui.label("Tab inventory   F fly   M map   F1 debug   F11 fullscreen");
        });
    }
}
