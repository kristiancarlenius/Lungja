use std::path::Path;

use engine::settings::Settings;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub player_name: String,
    pub seed: u64,
    pub world_size: f32,
    pub graphics: Settings,
}

impl Default for Config {
    fn default() -> Self {
        Self { player_name: "Wanderer".into(), seed: 1, world_size: 8192.0, graphics: Settings::default() }
    }
}

impl Config {
    pub fn load_or_create(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => match ron::from_str(&text) {
                Ok(cfg) => cfg,
                Err(e) => {
                    log::warn!("{} is invalid ({e}), using defaults", path.display());
                    Self::default()
                }
            },
            Err(_) => {
                let cfg = Self::default();
                cfg.save(path);
                cfg
            }
        }
    }

    pub fn save(&self, path: &Path) {
        let pretty = ron::ser::PrettyConfig::default();
        match ron::ser::to_string_pretty(self, pretty) {
            Ok(text) => {
                if let Err(e) = std::fs::write(path, text) {
                    log::warn!("could not write {}: {e}", path.display());
                }
            }
            Err(e) => log::warn!("could not serialize config: {e}"),
        }
    }
}
