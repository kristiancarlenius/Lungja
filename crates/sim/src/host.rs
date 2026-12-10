use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use net::{ServerMsg, ServerTransport};
use worldgen::WorldMap;

use crate::world::{Sim, SimConfig};

/// Runs the authoritative simulation on its own thread at a fixed tick rate.
/// Single player runs this in-process; a dedicated host would run the same loop.
pub struct HostHandle {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl HostHandle {
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for HostHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn spawn_host(cfg: SimConfig, map: Arc<WorldMap>, mut transport: Box<dyn ServerTransport>) -> HostHandle {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let thread = std::thread::Builder::new()
        .name("host".into())
        .spawn(move || {
            let tick = Duration::from_secs_f64(1.0 / cfg.tick_rate as f64);
            let mut sim = Sim::new(cfg, map);
            log::info!("host started: world '{}' seed {}", sim.cfg.world_name, sim.map.cfg.seed);
            let mut next = Instant::now();
            while !flag.load(Ordering::Relaxed) {
                for ev in transport.poll() {
                    sim.handle(ev, transport.as_mut());
                }
                sim.step();
                let snap = sim.snapshot();
                for c in transport.clients() {
                    transport.send(c, ServerMsg::Snapshot(snap.clone()));
                }
                for (c, msg) in sim.client_messages() {
                    transport.send(c, msg);
                }

                next += tick;
                let now = Instant::now();
                if next > now {
                    std::thread::sleep(next - now);
                } else if now - next > tick * 5 {
                    next = now;
                }
            }
            sim.save(true);
            log::info!("host stopped at tick {}", sim.tick);
        })
        .expect("failed to spawn host thread");
    HostHandle { stop, thread: Some(thread) }
}
