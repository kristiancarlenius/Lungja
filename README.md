# Lungja

First person open world fantasy RPG on a custom Rust engine. See `PLAN.md` for the design and roadmap.

## Running

Needs Rust (stable) and a GPU with Vulkan, DX12 or Metal.

```
cargo run -p game --release
```

People in towns answer in their own words through a small local language model. Put a GGUF model in `models/` (the game picks the first one, or the file named by `LUNGJA_MODEL`); we use Qwen3 4B Instruct 2507 at Q4_K_M:

```
curl -L -o models/Qwen3-4B-Instruct-2507-Q4_K_M.gguf https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF/resolve/main/Qwen3-4B-Instruct-2507-Q4_K_M.gguf
```

By default the model runs on the CPU (a few seconds per answer). On an NVIDIA card build with `--features cuda` (answers in a fraction of a second, about 3.5 GB of VRAM). That needs CUDA 12.8 or newer with its cuBLAS development files (`sudo apt install libcublas-dev-12-8`); `.cargo/config.toml` points the build at `/usr/local/cuda-12.8` and the RTX 50 series (`CMAKE_CUDA_ARCHITECTURES = "120"`), change both for another machine.

```
cargo run -p game --release --features cuda
```

`settings.ron` is created on first run next to where you start the game. Edit it for window size, vsync, FOV, mouse sensitivity, player name, world seed and world size (meters per side).

## World maps without starting the game

```
cargo run -p tools --release -- worldgen --seeds 1-8 --out maps
cargo run -p tools --release -- worldgen --seed 5 --size 16384 --all-layers --out maps
```

Writes `maps/seedN_relief.png` (and height, moisture, temperature with `--all-layers`).

```
cargo run -p tools --release -- worldgen --seeds 1-4 --society --out maps
```

Also writes `maps/seedN_political.png` (territories, settlements, camps) and `maps/seedN_society.md`: the world's lore, regions, factions, organizations, camps, chronicle and every character with their personality, ties and goal.

## World art

Everything is low poly and made by code. Meshes carry a surface material (`engine::mesh::material`) and the
shader paints the detail: grass, dirt, sand, snow, swamp mud, moss, rock strata, bricks, stone walls, wood grain,
thatch, roof tiles, cloth, metal, glass and bark, plus moss or snow on top of anything. Water ripples, flows
downhill and foams at the shore. The props (trees, rocks, logs, barrels, lamps, torches, tables, beds, carpets
with any colors and five prints, windows, walls) are in `crates/game/src/props.rs`.

## UI art

The interface is steampunk: brass and copper riveted over dark walnut, ink on parchment, ivory dials. The
panels, glass vials, compass, window frame, brass name plate and the parchment tile are painted by code in
`crates/uiart` (shapes lit like metal). `cargo run -p tools --release -- uiart` rewrites them into
`assets/ui/`. The game loads those PNGs, so you can also edit them in any image editor; regenerating overwrites
such edits. The fluids, the turning compass ring, the map in the compass and all the words are drawn live on
top. Windows and panels are framed with `theme::window` and `theme::panel` (nine slices of the frame over tiled
parchment).

## Fonts

Alegreya (text), IM Fell English SC (headings) and Cinzel (titles) under the SIL Open Font License, and Special
Elite (numbers) under the Apache License 2.0; the license texts are next to the fonts in `assets/fonts/`.

## World content

- `data/races.ron`: races, where they live, how many factions they form, their settlements, temperament, names, jobs.
- `data/organizations.ron`: guilds, orders, unions and gangs that live inside factions.
- `data/lore.ron`: the Seraphine, the angels who shaped every world, and the Shapers that make each world lean one way.

Edit these to change what worlds contain; no code changes needed. `cargo test -p worldgen` checks that they are consistent.

## Controls

| Key | Action |
|---|---|
| Left click | Capture mouse (when released) |
| Esc | Close the open window, or open the menu (Resume, Save, Settings, Main menu, Quit). Arrows or W/S and Enter pick an entry, here and on the main menu |
| WASD | Walk |
| Shift | Sprint (uses stamina) |
| Space | Jump (swim up in water) |
| R | Return to your own shape from an animal form (picking a weapon set does too) |
| C | Crouch and sneak (slower, much harder to notice; an eye on the HUD shows whether anything has seen you). Sprinting or jumping stands you up |
| Left mouse | Use the item in your left hand (block with a shield, cast, attack) |
| Right mouse | Use the item in your right hand |
| Mouse wheel or 1-6 | Switch between the six weapon sets |
| Tab | Inventory: a list of everything you carry (tabs for weapons, armor and magic). Click a weapon or spell to put it in the right hand of the set in use, right click for the left hand, click again to put it away; click armor to wear it, or a worn piece to take it off. Under the list, the six weapon sets: click one to use it, right click a hand to empty it |
| E on a chest, barrel or corpse | Search it: what is in it beside your pack; click to take or to leave something, R takes all, E or Esc closes |
| E | Use (open and close doors), talk to a person (type and press Enter to speak, Esc to leave), ride a horse or donkey or drive a coach; E again gets off |
| F | Toggle flying (Space/Ctrl up and down, scroll for speed) |
| F5 | Save the world (it also saves on quit and every 5 minutes) |
| J | Journal: quests in hand (select one to show it on the map and compass), finished quests, and your story |
| M | World map with territories (hover for biome, region, realm and place, click to teleport) |
| F1 | Debug panel (time of day, fog, FOV, vsync) |
| F11 | Fullscreen |

Two handed weapons attack with the right mouse button and block with the left. A one handed weapon in the right hand with an empty left hand blocks with the left button. Hold the right button to draw the bow and release to shoot.

Spells: Elementalism has Fireball (bursts where it hits), Fire Cast (hold: a flame thrower), Ice Cone (a large cone that slows), Stones (a shotgun spray of eight stones), Meteor (hold to aim at the ground, release to call it down from the sky, or from just under the ceiling indoors) and Windpush (a ball of wind that throws everything near it back: far for light things like pixies and wolves, hardly at all for trolls and dragons). Grace has Heal (hold, on yourself), Heal Other (hold, on whoever you aim at), Healing Circle, and Ward, Ward Other and Ward Circle (extra armor for 30 seconds). Druidry turns you into an animal: Bear Form (much more health and armor, heavy claws), Wolf Form (fast, quick bites, harder to notice) or Bird Form. In a form you see yourself from behind, both mouse buttons attack with claws or teeth, and R changes you back. The bird flies like a small flight simulator: Space takes off, the mouse is the stick (pitch and roll), A and D the rudder, W and S how hard the wings beat (beating hard tires you). Lift comes from airspeed: fly too slowly or pull too hard and the wings stall and the nose drops; dive to gain speed. Gauges show airspeed, height and climb. Touch down slowly to land; hitting the ground or a wall fast is a crash that hurts. Horses graze by the fields outside every walled town, saddled; hamlets keep donkeys; a coach waits by the road out of most town gates, and coaches with a coachman travel the longest roads between the cities. E on one gets you on: W goes (canter), Shift gallops (it tires you, like sprinting), S stops and backs up, A and D turn (tighter when slow), Space jumps (not a coach), the mouse looks around while the camera follows, and E gets off. Your hands are on the reins, so there is no fighting from the saddle yet. Hurt a horse and it bolts. Everything has a weight (shown in the inventory; spells weigh nothing) and you can carry 120 kg, 4 kg more each level (Carry on the character page). Worn armor counts. Carry more and you are over-encumbered: you walk at half speed and cannot sprint or dodge (riding is not slowed). Falls hurt: a drop of about 3 m is safe, beyond that it hurts more and more steeply, and about 16 m kills (armor does not help; water breaks a fall). Wolves land lighter, bears harder. Hitting a creature that has not noticed you while crouched is a sneak attack (2 to 2.5 times the damage, by the Sneak skill).

Weapons, shields, spells and armor are defined in `data/items.ron`. Item ids are their place in the list (saves keep the numbers), so new items go in its `added:` section at the end. Every item has a tier (Common, Skilled, Veteran, Expert, Legendary). Using a weapon or spell trains its skill; skill raises damage and unlocks higher tier weapons, character level unlocks higher tier armor. Crossbows and blowpipes reload by themselves and fire at full power. The Tab window shows your attributes and skills.

## Developer shortcuts

- `LUNGJA_START_AT=tavern` (or `house`, `smithy`, `"general store"`, `"town hall"`, `temple`) starts you in front of that building. `LUNGJA_START_AT=wolves` starts you near a wolf pack.
- `LUNGJA_TIME=0.9` fixes the time of day (0 midnight, 0.5 noon).
- `cargo run -p tools --release -- worldgen --seed 1 --town --out maps` writes a plan view of the town.
- `LUNGJA_GALLERY=1` lays out every prop and material in rows near the spawn. With `LUNGJA_CAPTURE` it becomes an art review: a picture of each row, a river, a swamp, a forest, a mountain, the town by day and night, and a room. `LUNGJA_GALLERY=characters` shows the rigged characters (with `LUNGJA_START_AT=skeletons`, the crypt's skeletons instead). `LUNGJA_GALLERY=bestiary` lines up every kind of enemy near the spawn (they stand still and show their moves) and takes a picture of each beast and monster and of the races' warriors, mages and assassins. `LUNGJA_GALLERY=goblins` reviews the first goblin cove: its props, the gate, the causeway and boardwalks, the boss's shack inside and out, a shack, the pier, workshop and shaman. `LUNGJA_GALLERY=orcs` reviews the first orc stronghold: its props, the gate, the walls, the war fire, the hall and throne, a hut inside and out, the fighting pit, forge and pens. `LUNGJA_GALLERY=city` reviews the first elven city, on the ground, up the trees and across the bridges. `LUNGJA_GALLERY=hold` reviews the first dwarven stronghold, outside and through every hall. `LUNGJA_GALLERY=town` instead reviews the town: house styles, castle pieces and props in rows, then the gate, market, each house style, stairs, inn (down and upstairs), shop, forge, bridge and mine. Add `LUNGJA_ONLY=<name>` (for example `mine`) to take only the pictures whose name contains it.
- `LUNGJA_GALLERY=talk` with `LUNGJA_CAPTURE` walks up to someone in the town, records their greeting and two answers, then leaves. `cargo run -p dialog --release --example converse -- [seed] [people] [--card]` holds the same kind of scripted conversations in the terminal and prints each person's card, answers, timings and the memory they keep (`LUNGJA_LINES="first|second"` sets what the player says).
- `LUNGJA_WEATHER=clear|sunny|overcast|rain|snow` holds the sky at one kind of weather instead of the world's own.
- `LUNGJA_GALLERY=sky` captures the sky through a day and in each weather: sunny, clear and overcast noon, afternoon, sunset, dusk, a moonlit night, the milky way overhead, an overcast night and dawn.
- `LUNGJA_GALLERY=weather` captures heavy rain on the plains and in town, a blizzard on a snowfield, then light snow and clearing.
- `LUNGJA_GALLERY=country` captures the country between the towns: fields and a windmill outside a town's wall, a windmill close up, a hamlet on its road, the highest road bridge from beside and from the road, a gorge from its rim, a mountain trail and a coastal range from the beach (`LUNGJA_ONLY` picks views).
- `cargo run -p tools --release -- worldgen --seeds 1-4` draws each world's relief with its roads (brown), orc and goblin tracks, elven paths (white), mountain trails (red), bridges, towns, hamlets, fields and windmills; `RUST_LOG=worldgen=info` tells what was built.
- `LUNGJA_GALLERY=nature` captures thick forest, tall grass plains and a camp fire, each twice a moment apart (wind and flames move).
- `LUNGJA_GALLERY=save`, then `LUNGJA_GALLERY=load`: a new game that takes quests and saves, then Continue from the menu and the journal after loading. Other capture runs write no saves.
- `LUNGJA_GALLERY=quests` with `LUNGJA_CAPTURE` talks to people in town, takes the quests they offer, and captures the dialog box, the journal, the map pin and the compass marker.
- `LUNGJA_GALLERY=pause` with `LUNGJA_CAPTURE` captures the Escape menu over the world.
- `LUNGJA_GALLERY=looks` with `LUNGJA_CAPTURE` captures a town, the market, a room, the inn, the plains, a forest, a lake shore, a mountain and a snowfield with photo textures (`LUNGJA_LOOKS=all` adds painted and pixel art). `LUNGJA_GALLERY=lake` captures one lake shore.
- Creature models (`tools/blender/creatures/build_creature.py`, `build_all.sh`) and first person arms (`tools/blender/build_arms.py`) are built with the same Blender; credits in `assets/models/creatures/CREDITS.txt` (the rat is Poly Haven's CC0 Street Rat, the pixie a MakeHuman CC0 person from `tools/blender/people/pixie_body.json`).
- People and weapon models are built with Blender 4.5 and MPFB2 from `tools/blender/` (see the script docstrings); credits are in `assets/models/people/CREDITS.txt` and `assets/models/weapons/CREDITS.txt` (the four historical swords are CC-BY 3.0, "Swords by Clint Bellanger", which the game's credits must name).
- `LUNGJA_TEXTURES=0|1|2` overrides the Surfaces setting (painted, photo textures, pixel art; photo is the default). The photos are CC0 from Poly Haven and ambientCG, listed in `assets/textures/CREDITS.txt`; which material uses which is in `crates/game/src/textures.rs`.
- `LUNGJA_GALLERY=inventory` with `LUNGJA_CAPTURE` captures the equipment screen as a new character sees it and after a few changes, the character page, then searching a barrel in town and a chest (before and after taking all).
- `LUNGJA_GALLERY=seams` with `LUNGJA_CAPTURE` checks where built things meet the ground: streets and footpaths, the plaza, the town wall's walkway, the gate, the bridge, the town from afar, an elven city, an orc camp and a goblin cove.
- `LUNGJA_PERF=1` with `LUNGJA_CAPTURE` measures frame rate and draw counts in the town, a forest, by a river and on a mountain, with culling off and on, and writes them to the log (lines starting with PERF).
- `LUNGJA_GALLERY=spells` with `LUNGJA_CAPTURE` and `LUNGJA_ALL_ITEMS=1` casts each spell on open ground at noon and captures it: a fireball in flight and bursting, Fire Cast, an ice cone, stones, a Meteor aimed, falling and bursting, Windpush, Healing Circle, Ward with its line on the HUD, and the sneaking eye while crouched.
- `LUNGJA_GALLERY=druid` with `LUNGJA_CAPTURE` and `LUNGJA_ALL_ITEMS=1` takes Bear, Wolf and Bird Form on open ground and captures each, then flies the bird on autopilot: take off, climb, a banked turn, a glide, a dive, a stall and recovering.
- `LUNGJA_GALLERY=riding` with `LUNGJA_CAPTURE` captures horses grazing by a town's fields, riding one (canter, gallop, a turn, getting off), the coach by a gate and driving it, a donkey at a hamlet and riding it, and a coach on its road.
- `LUNGJA_HITBOXES=1` draws every creature's hitboxes (fitted to its model at startup) as rings, gold for the head.
- `LUNGJA_ALL_ITEMS=1` starts you with every item, every skill at 100 and level 25, for trying out gear.
- `LUNGJA_CAPTURE=maps/capture` runs an automated screenshot pass: the window opens off screen without focus, equips every weapon type, swings, casts, opens each inventory tab and the map, saves a PNG of each into that folder, and quits. The steps are in `crates/game/src/capture.rs`.

## Layout

- `crates/engine`: window, renderer, camera, input, meshes
- `crates/worldgen`: deterministic world generation (terrain, erosion, rivers, lakes, climate, biomes, towns, building blueprints)
- `crates/worldgen/src/society`: the living world on top of the terrain: regions, factions and territory, organizations, characters, enemy camps, the relation graph and the chronicle
- `crates/tools`: command line tools, currently the map generator
- `crates/net`: protocol and transports (in-process for now)
- `crates/dialog`: conversations: the local language model (llama.cpp) on its own thread, and the character cards and answer format
- `crates/sim`: authoritative simulation on the host thread: combat, creatures, doors, collision, items
- `crates/game`: the client binary

## Credits

- Character models and animations: KayKit Adventurers and KayKit Skeletons by Kay Lousberg (www.kaylousberg.com), CC0. See assets/models/kaykit/LICENSE-*.txt.
