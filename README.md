# Lungja

First person open world fantasy RPG on a custom Rust engine. See `PLAN.md` for the design and roadmap.

## Running

Needs Rust (stable) and a GPU with Vulkan, DX12 or Metal.

```
cargo run -p game --release
```

`settings.ron` is created on first run next to where you start the game. Edit it for window size, vsync, FOV, mouse sensitivity, player name, world seed and world size (meters per side).

## World maps without starting the game

```
cargo run -p tools --release -- worldgen --seeds 1-8 --out maps
cargo run -p tools --release -- worldgen --seed 5 --size 16384 --all-layers --out maps
```

Writes `maps/seedN_relief.png` (and height, moisture, temperature with `--all-layers`).

## Controls

| Key | Action |
|---|---|
| Left click | Capture mouse (when released) |
| Esc | Release mouse |
| WASD | Walk |
| Shift | Sprint (uses stamina) |
| Space | Jump (swim up in water) |
| Left mouse | Use the item in your left hand (block with a shield, cast, attack) |
| Right mouse | Use the item in your right hand |
| Mouse wheel or 1-5 | Switch between the five weapon sets |
| Tab | Inventory: put items in the left or right hand of a weapon set |
| E | Use (open and close doors) |
| F | Toggle flying (Space/Ctrl up and down, scroll for speed) |
| M | World map (hover for biome and height, click to teleport) |
| F1 | Debug panel (time of day, fog, FOV, vsync) |
| F11 | Fullscreen |

Two handed weapons attack with the right mouse button and block with the left. A one handed weapon in the right hand with an empty left hand blocks with the left button. Hold the right button to draw the bow and release to shoot.

Weapons, shields and spells are defined in `data/items.ron`.

## Developer shortcuts

- `LUNGJA_START_AT=tavern` (or `house`, `smithy`, `"general store"`, `"town hall"`, `temple`) starts you in front of that building. `LUNGJA_START_AT=wolves` starts you near a wolf pack.
- `LUNGJA_TIME=0.9` fixes the time of day (0 midnight, 0.5 noon).
- `cargo run -p tools --release -- worldgen --seed 1 --town --out maps` writes a plan view of the town.

## Layout

- `crates/engine`: window, renderer, camera, input, meshes
- `crates/worldgen`: deterministic world generation (terrain, erosion, rivers, lakes, climate, biomes, towns, building blueprints)
- `crates/tools`: command line tools, currently the map generator
- `crates/net`: protocol and transports (in-process for now)
- `crates/sim`: authoritative simulation on the host thread: combat, creatures, doors, collision, items
- `crates/game`: the client binary
