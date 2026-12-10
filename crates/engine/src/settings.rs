use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    pub vsync: bool,
    pub msaa: u32,
    pub fov_degrees: f32,
    pub mouse_sensitivity: f32,
    pub view_distance: f32,
    /// How surfaces are drawn: 0 painted, 1 photo textures, 2 pixel art.
    pub textures: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            width: 1600,
            height: 900,
            fullscreen: false,
            vsync: true,
            msaa: 4,
            fov_degrees: 75.0,
            mouse_sensitivity: 0.12,
            view_distance: 4000.0,
            textures: 1,
        }
    }
}
