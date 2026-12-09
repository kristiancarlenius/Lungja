//! Smooths the camera height over steps and stairs. The controller snaps the feet onto each step, which
//! would make the view jump; instead the eye eases up to a higher step and falls (with gravity, so faster)
//! down to a lower one. Jumps, falls, swimming and teleports are followed exactly.

/// How quickly the eye rises to a higher step, per second (exponential approach).
const RISE: f64 = 9.0;
/// Downward acceleration of the eye when stepping down, m/s².
const GRAVITY: f64 = 16.0;
/// The eye never lags further behind the feet than this.
const MAX_LAG: f64 = 0.5;
/// Height changes larger than this in one frame are teleports, not steps.
const SNAP: f64 = 1.0;

#[derive(Debug, Clone, Copy, Default)]
pub struct Eye {
    /// Smoothed feet height.
    pub y: f64,
    fall: f64,
    last: f64,
}

impl Eye {
    pub fn new(feet_y: f64) -> Self {
        Eye { y: feet_y, fall: 0.0, last: feet_y }
    }

    /// `grounded`: walking on the ground (not jumping, falling, swimming or flying).
    pub fn update(&mut self, feet_y: f64, grounded: bool, dt: f32) -> f64 {
        let dt = dt as f64;
        let moved = feet_y - self.last;
        self.last = feet_y;
        if !grounded || moved.abs() > SNAP || dt <= 0.0 {
            self.y = feet_y;
            self.fall = 0.0;
            return self.y;
        }
        if feet_y > self.y {
            self.y += (feet_y - self.y) * (1.0 - (-RISE * dt).exp());
            self.fall = 0.0;
        } else if feet_y < self.y {
            self.fall += GRAVITY * dt;
            self.y -= self.fall * dt;
            if self.y <= feet_y {
                // Caught up: keep falling only as fast as the ground goes down.
                self.y = feet_y;
                self.fall = (-moved / dt).max(0.0);
            }
        } else {
            self.fall = 0.0;
        }
        self.y = self.y.clamp(feet_y - MAX_LAG, feet_y + MAX_LAG);
        self.y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    /// Seconds until the eye is within 1 cm of a step of `height`.
    fn settle(height: f64) -> f32 {
        let mut eye = Eye::new(0.0);
        let mut t = 0.0;
        let mut last = eye.update(0.0, true, DT);
        while (eye.y - height).abs() > 0.01 {
            let y = eye.update(height, true, DT);
            assert!((y - last) * height.signum() >= -1e-9, "the eye should move steadily towards the step");
            last = y;
            t += DT;
            assert!(t < 2.0, "never settled");
        }
        t
    }

    #[test]
    fn steps_are_smooth_and_up_is_slower_than_down() {
        let up = settle(0.3);
        let down = settle(-0.3);
        assert!(up > 0.2, "rising should take a moment, took {up}");
        assert!(down > 0.05, "dropping should not be instant, took {down}");
        assert!(down < up, "down ({down}) should be faster than up ({up})");
    }

    #[test]
    fn jumps_and_teleports_are_followed_exactly() {
        let mut eye = Eye::new(0.0);
        assert_eq!(eye.update(0.8, false, DT), 0.8);
        assert_eq!(eye.update(50.0, true, DT), 50.0);
    }

    #[test]
    fn walking_down_a_slope_does_not_lag() {
        let mut eye = Eye::new(0.0);
        let mut feet = 0.0;
        for _ in 0..120 {
            feet -= 1.0 * DT as f64;
            eye.update(feet, true, DT);
        }
        assert!(eye.y - feet < 0.05, "lagging {} m behind on a slope", eye.y - feet);
    }
}
