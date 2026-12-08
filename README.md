# Lungja

First person open world fantasy RPG on a custom Rust engine. See `PLAN.md` for the design and roadmap.

## Running

Needs Rust (stable) and a GPU with Vulkan, DX12 or Metal.

```
cargo run -p game --release
```

`settings.ron` is created on first run next to where you start the game. Edit it for window size, vsync, FOV, mouse sensitivity, player name and world seed.

## Controls (M0)

| Key | Action |
|---|---|
| Left click | Capture mouse |
| Esc | Release mouse |
| WASD | Move |
| Space / Ctrl | Up / down |
| Shift | Move faster |
| Scroll | Change fly speed |
| F1 | Toggle debug panel |
| F11 | Fullscreen |

## Layout

- `crates/engine`: window, renderer, camera, input, meshes
- `crates/net`: protocol and transports (in-process for now)
- `crates/sim`: authoritative simulation, runs on the host thread
- `crates/game`: the client binary
