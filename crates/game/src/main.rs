mod assets;
mod client;
mod config;
mod game;
mod sky;

use std::path::Path;

use client::Client;
use config::Config;
use sim::SimConfig;

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,wgpu_core=warn,wgpu_hal=warn,naga=warn")).init();

    let cfg = Config::load_or_create(Path::new("settings.ron"));
    let (server_transport, client_transport) = net::local::pair();
    let host = sim::spawn_host(SimConfig { seed: cfg.seed, ..Default::default() }, Box::new(server_transport));
    let client = Client::connect(Box::new(client_transport), &cfg.player_name);

    let graphics = cfg.graphics.clone();
    engine::run("Lungja", graphics, move |eng| game::GameApp::new(eng, client, host, cfg))
}
