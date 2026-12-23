//! Flight in Bird Form, played like a small flight simulator. The bird is a glider with a flapping engine: its
//! wings give lift that grows with the square of the airspeed and with the angle the air meets them at (the angle
//! of attack), up to the stall, past which lift collapses and drag soars. Flapping pushes it forward (strongest
//! when slow, and it tires you: the client spends stamina on it), drag holds it back, and gravity pulls it down.
//!
//! The stick turns the body: pitch and roll (the mouse) and a little yaw (the rudder, A and D). The body is stable
//! like a well trimmed plane: its nose swings into the airflow, so it holds a glide on its own, a bank turns it,
//! and a stall drops the nose until the speed comes back. Controls bite less at low speed.
//!
//! Frame: like the camera, local -Z is forward, +X the right wing, +Y up.

use glam::{DVec3, Quat, Vec3};

/// Kilograms.
pub const MASS: f32 = 6.0;
/// Square meters of wing.
const WING_AREA: f32 = 0.9;
const AIR: f32 = 1.2;
const GRAVITY: f32 = 9.81;
/// Lift coefficient at no angle of attack (the wings are cambered), and its growth per radian of angle.
const CL0: f32 = 0.25;
const CL_SLOPE: f32 = 5.0;
/// The angle of attack (radians, about 15.5 degrees) past which the wings stall.
pub const STALL: f32 = 0.27;
const CD0: f32 = 0.03;
const INDUCED: f32 = 0.06;
/// Flapping at full throttle, in newtons when still; it helps less as the speed rises and stops at `THRUST_FADE`.
const THRUST: f32 = 62.0;
const THRUST_FADE: f32 = 32.0;
pub const MAX_SPEED: f32 = 62.0;
/// Turn rates at full stick (radians a second).
const PITCH_RATE: f32 = 1.8;
const ROLL_RATE: f32 = 3.2;
const YAW_RATE: f32 = 0.9;
/// The angle of attack the body settles at by itself.
const TRIM: f32 = 0.06;
/// Speed at which the controls have full authority.
const FULL_CONTROL: f32 = 14.0;
/// Slower than this, touching the ground is a landing; faster is a crash.
pub const LAND_SPEED: f32 = 13.0;
/// The client integrates in steps no longer than this.
const STEP: f32 = 1.0 / 120.0;

/// Stick and rudder, each from -1 to 1: pitch up, roll right, yaw right.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stick {
    pub pitch: f32,
    pub roll: f32,
    pub yaw: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Flight {
    /// The body's center.
    pub pos: DVec3,
    pub vel: Vec3,
    pub rot: Quat,
    /// How hard the wings beat, 0 to 1 (W and S).
    pub throttle: f32,
    /// Seconds into the wing beat, for drawing.
    pub beat: f32,
}

/// What the instruments show.
#[derive(Clone, Copy, Debug)]
pub struct Gauges {
    pub speed: f32,
    /// Climb (+) or sink (-), m/s.
    pub climb: f32,
    /// Angle of attack, radians.
    pub alpha: f32,
    pub stalled: bool,
    /// Lift over weight: 1 in level flight, more in a pull or a tight turn.
    pub load: f32,
}

impl Flight {
    /// Leaping into the air from standing, facing `yaw` (the camera's): a few strong beats up and forward.
    pub fn launch(pos: DVec3, yaw: f32) -> Self {
        let rot = Quat::from_rotation_y(-yaw) * Quat::from_rotation_x(0.12);
        let fwd = rot * -Vec3::Z;
        Self { pos, vel: fwd * 12.0 + Vec3::Y * 4.5, rot, throttle: 0.9, beat: 0.0 }
    }

    pub fn forward(&self) -> Vec3 {
        self.rot * -Vec3::Z
    }

    pub fn up(&self) -> Vec3 {
        self.rot * Vec3::Y
    }

    pub fn right(&self) -> Vec3 {
        self.rot * Vec3::X
    }

    /// Yaw, pitch and roll the way the camera and `PlayerState` count them.
    pub fn angles(&self) -> (f32, f32, f32) {
        let (y, x, z) = self.rot.to_euler(glam::EulerRot::YXZ);
        (-y, x, z)
    }

    /// Angle of attack: how far below the nose the air comes from.
    pub fn alpha(&self) -> f32 {
        if self.vel.length() < 0.5 {
            return 0.0;
        }
        (-self.vel.dot(self.up())).atan2(self.vel.dot(self.forward()))
    }

    pub fn gauges(&self) -> Gauges {
        let speed = self.vel.length();
        let alpha = self.alpha();
        let lift = 0.5 * AIR * speed * speed * WING_AREA * lift_coefficient(alpha);
        Gauges { speed, climb: self.vel.y, alpha, stalled: alpha.abs() > STALL && speed > 1.0, load: lift / (MASS * GRAVITY) }
    }

    /// Flies for `dt` seconds. `power` (0 to 1) caps the throttle: a tired bird can only glide.
    pub fn step(&mut self, stick: Stick, power: f32, dt: f32) {
        let n = (dt / STEP).ceil().max(1.0) as usize;
        for _ in 0..n {
            self.substep(stick, power, dt / n as f32);
        }
    }

    fn substep(&mut self, stick: Stick, power: f32, dt: f32) {
        let speed = self.vel.length();
        let authority = (speed / FULL_CONTROL).clamp(0.2, 1.0);
        let (fwd, up, right) = (self.forward(), self.up(), self.right());
        let alpha = self.alpha();
        let slip = if speed > 0.5 { (self.vel.dot(right) / speed).clamp(-1.0, 1.0).asin() } else { 0.0 };

        // Turning the body: the stick, and the nose swinging into the airflow (stronger the faster it flies). With
        // no air over the wings at all, gravity tips the nose down.
        let weathervane = (speed / FULL_CONTROL).clamp(0.0, 1.5);
        let mut pitch = stick.pitch.clamp(-1.0, 1.0) * PITCH_RATE * authority - (alpha - TRIM) * 2.6 * weathervane;
        let yaw = stick.yaw.clamp(-1.0, 1.0) * YAW_RATE * authority + slip * 3.0 * weathervane;
        let roll = stick.roll.clamp(-1.0, 1.0) * ROLL_RATE * authority;
        if speed < 4.0 {
            pitch -= fwd.y.max(-0.2) * (4.0 - speed) * 0.4;
        }
        let turn = Quat::from_rotation_x(pitch * dt) * Quat::from_rotation_y(-yaw * dt) * Quat::from_rotation_z(-roll * dt);
        self.rot = (self.rot * turn).normalize();

        // Forces.
        let mut force = Vec3::new(0.0, -MASS * GRAVITY, 0.0);
        if speed > 0.1 {
            let dir = self.vel / speed;
            let q = 0.5 * AIR * speed * speed;
            let cl = lift_coefficient(alpha);
            let lift_dir = (up - dir * dir.dot(up)).normalize_or_zero();
            force += lift_dir * q * WING_AREA * cl;
            let stall_drag = if alpha.abs() > STALL { 0.35 * ((alpha.abs() - STALL) / 0.3).min(1.0) } else { 0.0 };
            force -= dir * q * WING_AREA * (CD0 + INDUCED * cl * cl + stall_drag);
            // The body and tail resist flying sideways.
            force -= right * q * 0.25 * slip.sin();
        }
        let throttle = self.throttle.min(power).clamp(0.0, 1.0);
        force += fwd * THRUST * throttle * (1.0 - speed / THRUST_FADE).max(0.15);

        self.vel += force / MASS * dt;
        if self.vel.length() > MAX_SPEED {
            self.vel = self.vel.normalize() * MAX_SPEED;
        }
        self.pos += self.vel.as_dvec3() * dt as f64;
        self.beat += dt * (0.4 + 0.6 * throttle);
    }
}

/// Lift for an angle of attack: rising straight up to the stall, then collapsing.
fn lift_coefficient(alpha: f32) -> f32 {
    let a = alpha.abs();
    if a <= STALL {
        CL0 + CL_SLOPE * alpha
    } else {
        let peak = CL0 + CL_SLOPE * STALL;
        let fallen = peak * (0.6 - (a - STALL) * 0.9).max(0.15);
        if alpha > 0.0 { fallen } else { -fallen * 0.6 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level(speed: f32, throttle: f32) -> Flight {
        // Level at the trim angle, so the first moments are calm.
        let rot = Quat::from_rotation_x(TRIM);
        Flight { pos: DVec3::new(0.0, 500.0, 0.0), vel: -Vec3::Z * speed, rot, throttle, beat: 0.0 }
    }

    fn fly(f: &mut Flight, stick: Stick, secs: f32) {
        for _ in 0..(secs * 60.0) as usize {
            f.step(stick, 1.0, 1.0 / 60.0);
        }
    }

    fn heading(f: &Flight) -> f32 {
        let v = f.vel;
        v.x.atan2(-v.z)
    }

    #[test]
    fn hands_off_it_glides() {
        let mut f = level(15.0, 0.0);
        fly(&mut f, Stick::default(), 20.0);
        let g = f.gauges();
        let lost = 500.0 - f.pos.y;
        assert!(g.speed > 9.0 && g.speed < 30.0, "gliding at {:.1} m/s", g.speed);
        assert!(lost > 5.0 && lost < 80.0, "lost {lost:.1} m in 20 s of gliding");
        assert!(f.up().y > 0.8, "rolled over while gliding");
        assert!(-f.pos.z > 150.0, "went only {:.0} m forward", -f.pos.z);
    }

    #[test]
    fn beating_the_wings_climbs() {
        let mut f = level(14.0, 1.0);
        fly(&mut f, Stick::default(), 20.0);
        assert!(f.pos.y > 520.0, "full throttle reached only {:.0} m from 500", f.pos.y);
    }

    #[test]
    fn a_bank_turns_it() {
        let mut f = level(16.0, 0.6);
        let before = heading(&f);
        fly(&mut f, Stick { roll: 1.0, ..Default::default() }, 0.25);
        fly(&mut f, Stick { pitch: 0.35, ..Default::default() }, 3.0);
        let turned = heading(&f) - before;
        assert!(turned > 0.5, "banking right turned it {turned:.2} rad");
    }

    #[test]
    fn pulling_up_stalls_and_letting_go_recovers() {
        let mut f = level(14.0, 0.0);
        let mut stalled = false;
        for _ in 0..240 {
            f.step(Stick { pitch: 1.0, ..Default::default() }, 1.0, 1.0 / 60.0);
            stalled |= f.gauges().stalled;
        }
        assert!(stalled, "never stalled pulling up for 4 s");
        fly(&mut f, Stick::default(), 8.0);
        let g = f.gauges();
        assert!(!g.stalled && g.speed > 10.0, "after letting go: {:.1} m/s, stalled {}", g.speed, g.stalled);
    }

    #[test]
    fn a_dive_gathers_speed() {
        let mut f = level(14.0, 0.0);
        f.rot = Quat::from_rotation_x(-1.0);
        f.vel = f.forward() * 14.0;
        fly(&mut f, Stick { pitch: -0.3, ..Default::default() }, 4.0);
        assert!(f.gauges().speed > 30.0, "diving reached only {:.1} m/s", f.gauges().speed);
    }

    #[test]
    fn angles_round_trip() {
        let mut f = level(10.0, 0.0);
        f.rot = Quat::from_rotation_y(-0.7) * Quat::from_rotation_x(0.2) * Quat::from_rotation_z(0.4);
        let (yaw, pitch, roll) = f.angles();
        assert!((yaw - 0.7).abs() < 1e-4 && (pitch - 0.2).abs() < 1e-4 && (roll - 0.4).abs() < 1e-4);
    }
}
