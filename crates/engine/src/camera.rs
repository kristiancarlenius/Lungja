use glam::{DVec3, Mat4, Quat, Vec3};

/// Positions are f64 so the world can grow without precision loss.
/// Rendering happens relative to the camera, in f32.
#[derive(Debug, Clone)]
pub struct Camera {
    pub pos: DVec3,
    pub yaw: f32,
    pub pitch: f32,
    /// Bank about the view direction (a flying bird's chase camera); 0 keeps the horizon level.
    pub roll: f32,
    pub fov_y: f32,
    pub near: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self { pos: DVec3::ZERO, yaw: 0.0, pitch: 0.0, roll: 0.0, fov_y: 75f32.to_radians(), near: 0.05 }
    }
}

impl Camera {
    pub fn forward(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        Vec3::new(cp * sy, sp, -cp * cy)
    }

    pub fn right(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        Vec3::new(cy, 0.0, sy)
    }

    pub fn look(&mut self, dx: f32, dy: f32) {
        self.yaw = (self.yaw + dx).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch - dy).clamp(-1.55, 1.55);
    }

    /// Orientation of the camera: local -Z is forward, +X right, +Y up.
    pub fn rotation(&self) -> Quat {
        Quat::from_rotation_y(-self.yaw) * Quat::from_rotation_x(self.pitch) * Quat::from_rotation_z(self.roll)
    }

    pub fn view_rotation(&self) -> Mat4 {
        let up = if self.roll == 0.0 { Vec3::Y } else { self.rotation() * Vec3::Y };
        glam::camera::rh::view::look_to_mat4(Vec3::ZERO, self.forward(), up)
    }

    /// Reverse Z with an infinite far plane.
    pub fn projection(&self, aspect: f32) -> Mat4 {
        glam::camera::rh::proj::directx::perspective_infinite_reverse(self.fov_y, aspect, self.near)
    }

    pub fn relative(&self, world: DVec3) -> Vec3 {
        (world - self.pos).as_vec3()
    }
}
