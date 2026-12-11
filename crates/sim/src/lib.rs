mod ai;
mod combat;
pub use combat::{meteor_origin, meteor_target};
mod folk;
mod host;
pub mod items;
pub mod pack;
mod quest;
mod questline;
pub mod save;
pub mod moves;
pub mod physics;
pub mod stats;
mod world;

pub use ai::bestiary;
pub use combat::{MAX_HEALTH, MAX_MANA, MAX_STAMINA, PARRY_WINDOW, aim, armor_factor, level_factor, xp_next};
pub use host::{HostHandle, spawn_host};
pub use world::{Sim, SimConfig};
