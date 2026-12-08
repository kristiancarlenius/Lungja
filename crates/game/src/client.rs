use std::collections::{HashMap, VecDeque};
use std::time::Instant;

use engine::glam::{DVec3, Quat};
use net::{ClientMsg, ClientTransport, EntityKind, PROTOCOL_VERSION, ServerMsg, Snapshot, WorldInfo};

const INTERP_DELAY_TICKS: f64 = 2.0;

pub struct RenderEntity {
    pub id: u64,
    pub kind: EntityKind,
    pub pos: DVec3,
    pub rot: Quat,
}

pub enum Status {
    Connecting,
    InWorld { player: u64, world: WorldInfo },
    Failed(String),
}

/// Client view of the host: sends local player state, buffers snapshots and interpolates between them.
pub struct Client {
    transport: Box<dyn ClientTransport>,
    pub status: Status,
    tick_rate: f64,
    snapshots: VecDeque<Snapshot>,
    last_recv: Instant,
    pub just_joined: bool,
}

impl Client {
    pub fn connect(mut transport: Box<dyn ClientTransport>, name: &str) -> Self {
        transport.send(ClientMsg::Hello { version: PROTOCOL_VERSION, name: name.to_string() });
        Self {
            transport,
            status: Status::Connecting,
            tick_rate: 30.0,
            snapshots: VecDeque::new(),
            last_recv: Instant::now(),
            just_joined: false,
        }
    }

    pub fn update(&mut self) {
        for msg in self.transport.poll() {
            match msg {
                ServerMsg::Welcome { player, tick_rate, world } => {
                    log::info!("joined '{}' as entity {player}", world.name);
                    self.tick_rate = tick_rate as f64;
                    self.status = Status::InWorld { player, world };
                    self.just_joined = true;
                }
                ServerMsg::Rejected { reason } => self.status = Status::Failed(reason),
                ServerMsg::Snapshot(s) => {
                    if self.snapshots.back().is_none_or(|b| s.tick > b.tick) {
                        self.snapshots.push_back(s);
                        self.last_recv = Instant::now();
                    }
                    while self.snapshots.len() > 16 {
                        self.snapshots.pop_front();
                    }
                }
            }
        }
        if !self.transport.connected() && !matches!(self.status, Status::Failed(_)) {
            self.status = Status::Failed("lost connection to host".into());
        }
    }

    pub fn send(&mut self, msg: ClientMsg) {
        self.transport.send(msg);
    }

    pub fn latest(&self) -> Option<&Snapshot> {
        self.snapshots.back()
    }

    pub fn player_id(&self) -> Option<u64> {
        match self.status {
            Status::InWorld { player, .. } => Some(player),
            _ => None,
        }
    }

    pub fn interpolated(&self) -> Vec<RenderEntity> {
        let Some(latest) = self.snapshots.back() else { return Vec::new() };
        let render_tick = latest.tick as f64 + self.last_recv.elapsed().as_secs_f64() * self.tick_rate - INTERP_DELAY_TICKS;

        let mut b_idx = self.snapshots.len() - 1;
        for (i, s) in self.snapshots.iter().enumerate() {
            if s.tick as f64 >= render_tick {
                b_idx = i;
                break;
            }
        }
        let b = &self.snapshots[b_idx];
        let a = if b_idx > 0 { &self.snapshots[b_idx - 1] } else { b };
        let span = (b.tick - a.tick) as f64;
        let alpha = if span > 0.0 { ((render_tick - a.tick as f64) / span).clamp(0.0, 1.0) } else { 1.0 };

        let prev: HashMap<u64, _> = a.entities.iter().map(|e| (e.id, e)).collect();
        b.entities
            .iter()
            .map(|e| match prev.get(&e.id) {
                Some(p) => RenderEntity {
                    id: e.id,
                    kind: e.kind,
                    pos: p.pos.lerp(e.pos, alpha),
                    rot: p.rot.slerp(e.rot, alpha as f32),
                },
                None => RenderEntity { id: e.id, kind: e.kind, pos: e.pos, rot: e.rot },
            })
            .collect()
    }
}
