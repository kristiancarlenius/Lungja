mod assets;
mod capture;
mod client;
mod config;
mod creatures;
mod beasts;
mod character;
mod eye;
mod effects;
mod hitfit;
mod icons;
mod journal;
mod pack_ui;
mod gallery;
mod game;
mod hud;
mod menu;
mod props;
mod sky;
mod talk;
mod terrain;
mod textures;
mod theme;
mod town;
mod viewmodel;

use std::path::Path;

use config::Config;

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,wgpu_core=warn,wgpu_hal=warn,naga=warn")).init();
    let cfg = Config::load_or_create(Path::new("settings.ron"));
    let graphics = cfg.graphics.clone();
    engine::run("Lungja", graphics, move |eng| game::GameApp::new(eng, cfg))
}
