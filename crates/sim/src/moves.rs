/// Melee swing timing, shared by the host (for hits) and the client (for animation).
///
/// A swing connects at `HIT_AT` of its length. Pressing again late in a swing queues the next
/// swing of a combo; pressing early does nothing, so mashing is worse than timing.
pub const HIT_AT: f32 = 0.3;
pub const COMBO_OPEN: f32 = 0.5;
pub const COMBO_KEEP: f32 = 0.4;
pub const COMBO_STEPS: u8 = 3;

/// Swing length and damage multipliers for each step of a combo. The last step is a heavy finisher.
pub fn step_speed(step: u8) -> f32 {
    [1.0, 0.85, 1.2][step as usize % 3]
}

pub fn step_damage(step: u8) -> f32 {
    [1.0, 1.1, 1.6][step as usize % 3]
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Swing {
    pub t: f32,
    pub len: f32,
    pub step: u8,
    hit_done: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Melee {
    pub swing: Option<Swing>,
    pub queued: bool,
    since: f32,
    last_step: u8,
}

impl Default for Melee {
    fn default() -> Self {
        Self { swing: None, queued: false, since: 10.0, last_step: COMBO_STEPS - 1 }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct MeleeTick {
    /// The blade connects this tick, with this combo step.
    pub hit: Option<u8>,
    /// A queued follow up is ready to start.
    pub next: bool,
}

impl Melee {
    /// Returns true if a new swing should start now. Late presses during a swing queue a follow up instead.
    pub fn press(&mut self) -> bool {
        match self.swing {
            None => true,
            Some(s) => {
                if s.t >= COMBO_OPEN {
                    self.queued = true;
                }
                false
            }
        }
    }

    pub fn begin(&mut self, base: f32) {
        let step = if self.since <= COMBO_KEEP { (self.last_step + 1) % COMBO_STEPS } else { 0 };
        self.swing = Some(Swing { t: 0.0, len: base * step_speed(step), step, hit_done: false });
        self.queued = false;
    }

    pub fn cancel(&mut self) {
        self.swing = None;
        self.queued = false;
        self.since = 10.0;
    }

    pub fn busy(&self) -> bool {
        self.swing.is_some()
    }

    pub fn update(&mut self, dt: f32) -> MeleeTick {
        let mut out = MeleeTick::default();
        match &mut self.swing {
            Some(s) => {
                s.t += dt / s.len.max(0.05);
                if !s.hit_done && s.t >= HIT_AT {
                    s.hit_done = true;
                    out.hit = Some(s.step);
                }
                if s.t >= 1.0 {
                    self.last_step = s.step;
                    self.since = 0.0;
                    self.swing = None;
                    out.next = std::mem::take(&mut self.queued);
                }
            }
            None => {
                self.since += dt;
                if self.since > COMBO_KEEP {
                    self.last_step = COMBO_STEPS - 1;
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(m: &mut Melee, secs: f32) -> Vec<u8> {
        let mut hits = Vec::new();
        for _ in 0..(secs * 120.0) as usize {
            let t = m.update(1.0 / 120.0);
            if let Some(h) = t.hit {
                hits.push(h);
            }
            if t.next {
                m.begin(0.5);
            }
        }
        hits
    }

    #[test]
    fn timed_presses_chain_a_combo() {
        let mut m = Melee::default();
        assert!(m.press());
        m.begin(0.5);
        let mut hits = run(&mut m, 0.3);
        assert!(!m.press());
        hits.extend(run(&mut m, 0.45));
        assert!(!m.press());
        hits.extend(run(&mut m, 0.6));
        assert_eq!(hits, vec![0, 1, 2]);
    }

    #[test]
    fn mashing_early_does_not_queue() {
        let mut m = Melee::default();
        m.press();
        m.begin(0.5);
        run(&mut m, 0.05);
        assert!(!m.press());
        assert!(!m.queued);
        assert_eq!(run(&mut m, 2.0), vec![0]);
        assert!(m.press());
        m.begin(0.5);
        assert_eq!(m.swing.unwrap().step, 0);
    }
}
