# Lungja: Development Plan

Working title. A first person 3D open world fantasy RPG (melee, archery, magic) built on our own engine, stylized low poly, targeting Steam. Every world is fully generated before play: geography, races, kingdoms, factions, history, and a population of NPCs with personalities. Conversations are free text, and a small local LLM answers in character.

Workflow: I build in small increments, you test and give feedback, we adjust.

---

## 1. Key decisions

### 1.1 Language and stack

Rust, as a Cargo workspace. We write the engine ourselves, but we build on proven low level libraries instead of reinventing them:

| Area | Library | Why |
|---|---|---|
| Window, input | winit, gilrs | Cross platform, gamepad support |
| Rendering | wgpu | Vulkan/DX12/Metal behind one API |
| Math | glam | Fast, SIMD |
| ECS | hecs (wrapped by us) | Small, easy to replace later |
| Physics | rapier3d | Character controller, ray casts, colliders |
| Models, animation | gltf | Standard asset format |
| Audio | kira | Spatial audio, mixing |
| Debug UI and early game UI | egui | Fast to build tools and the dialog box |
| Networking | quinn (QUIC) | Reliable streams and unreliable datagrams on one UDP socket |
| LLM | llama.cpp via llama-cpp-2 | Runs GGUF models on GPU (CUDA or Vulkan) or CPU |
| World database | SQLite (rusqlite) | Queryable NPC, fact and history data, also the save format |
| Data files | RON | Races, items, spells, quest templates. Moddable |

The engine is ours: frame loop, renderer, terrain and streaming, asset pipeline, scene/ECS layer, networking protocol, simulation. Using Godot or Bevy would be faster to a first playable, but a custom engine gives us full control over world streaming and the simulation, which is where this game is unusual.

### 1.2 Multiplayer: host authoritative "listen server" instead of pure P2P

Pure peer to peer (every peer owns part of the world) is feasible for small games, but it is a bad fit here:

- NPCs, factions and quests are shared state. Two peers disagreeing about whether a king is dead is very hard to reconcile.
- The world needs one owner for its save file.
- Desync bugs in a mesh are extremely hard to debug.

Recommendation: one player hosts their own world, others connect directly to that player. No servers run by us, which keeps the property you want. Technically the host runs the simulation and the others are clients.

- Single player is exactly the same thing with one player: the game always runs a simulation ("server") and a client in the same process, connected by an in-memory channel. Multiplayer replaces that channel with a network transport. This means multiplayer is built in from day one, not bolted on later.
- Because the simulation is a separate crate, the same code can run as a headless dedicated host if someone wants an always-on world.
- Connectivity, in order: LAN and direct IP first, then Steam Networking Sockets (we ship on Steam, which gives NAT traversal and free relays). The transport is behind a trait so other options stay open.
- Target 2 to 8 players.
- Joining: the host sends the seed plus the world database. Terrain is regenerated locally from the seed and verified per chunk by hash, with download as fallback.
- Limitation: the world is only online when the host is. Later we can add world export so another player can host.

### 1.3 LLM dialog

- One model instance per machine, loaded once, used for one conversation at a time. Model: a 3 to 4B instruct model, Q4 quantized (around 2.5 GB VRAM). The model is just a file, so we can swap and compare.
- In multiplayer, the player who talks runs the model on their own machine. The host receives the transcript summary and proposed state changes, validates them, and applies them. If a client cannot run the model, the host can run it for them (queued).
- An NPC can only be in one conversation at a time.
- The LLM never changes game state directly. It can only propose actions from a fixed list, and the simulation checks them against rules. This handles both hallucination and players trying to talk an NPC into giving them everything.

### 1.4 Decided

- Rust, stylized low poly, first person only, release on Steam, 2 to 8 players, 8 x 8 km world to start (must be easy to grow).

### 1.5 Art direction

Asset production is the biggest non code risk. Recommendation: stylized low poly. It suits procedural generation (buildings and vegetation can be generated), and good CC0 packs exist for placeholders (Quaternius, KayKit, Kenney). Realistic can still be a later decision since the renderer does not lock us in.

---

## 2. Architecture

```
lungja/
  crates/
    engine/     window, renderer, terrain rendering, assets, audio, input, frame loop
    worldgen/   deterministic world generation, no graphics dependency
    sim/        authoritative game simulation: ECS, rules, AI, combat, quests, world ticking
    net/        protocol, in-memory transport, QUIC transport, replication
    dialog/     LLM runtime, prompt building, memory, action parsing
    game/       the client binary: renders sim state, UI, input
    tools/      CLI: generate worlds headless, dump maps as PNG, inspect world DB
  data/
    races/      one file per race
    cultures/ factions/ items/ spells/ quests/ names/
  assets/
```

`worldgen` and `sim` never depend on `engine`. That lets us generate and test worlds from the command line, run a headless host, and write tests for simulation logic.

### Extensibility of races

A race is a data file, for example `data/races/dwarf.ron`:

- body: height range, lifespan, model set
- habitat: biome preferences and weights, altitude and climate tolerances, underground affinity
- society: typical government types, settlement types, architecture style, population density
- temperament: personality trait distributions (baseline per race, varied per culture and individual)
- language: phoneme set and naming rules
- relations: default attitude toward each other race
- abilities: stat modifiers, magic affinity

Adding a race means adding a file and models. No code changes for the common case. Starting set: humans, elves, dwarves, orcs, goblins.

---

## 3. World generation pipeline

Runs before the first play session, with a progress screen that shows the map forming. Every stage is seeded and deterministic. Target: under 5 minutes on a normal machine.

1. **Landmass and terrain.** Plate style macro shapes, noise layered heightmap, hydraulic and thermal erosion, coastlines. Starting world size 8 x 8 km. Size is a single config value and nothing assumes a fixed size: terrain is chunked and streamed, coordinates are stored relative to chunks (no float precision problems far from the origin), and settlement and NPC counts scale with land area.
2. **Climate and biomes.** Temperature from latitude and altitude, moisture from wind and rain shadow, biome classification.
3. **Hydrology.** Rivers following flow accumulation, lakes in basins.
4. **Resources.** Ore, timber, farmland quality, fish, magical sites.
5. **Race placement.** Each race seeds homelands where its habitat score is highest. Dwarves get mountains, elves forests, orcs steppes and badlands, goblins swamps and caves, humans plains and coasts. Rules come from race data, not code.
6. **Settlements.** Site scoring (water, flat land, resources, defensibility). Cities, towns, villages, forts, mines, camps. Roads via A* over a terrain cost map.
7. **Kingdoms and factions.** Territory grown from capitals. Factions: kingdoms, noble houses, guilds, religious orders, mage circles, bandit clans, cults. Each faction has goals, resources, leaders and relationships to other factions.
8. **History simulation.** A few hundred simulated years at coarse resolution: dynasties, wars, alliances, migrations, disasters, ruined settlements, legendary figures, artifacts. This is what gives the world grudges, ruins and lore.
9. **Population.** Named NPCs with families, jobs, homes, personalities, loyalties, secrets and knowledge (section 4). A few thousand fully modeled NPCs, plus lightweight generic ones.
10. **Story seeding.** The world state at the end of history produces the active storylines (section 5).
11. **Lore text.** Structured data is generated procedurally. The LLM writes prose (backstories, book texts, descriptions) for important NPCs during generation, and for everyone else lazily on first meeting. Prose is saved, so it never changes once written.

---

## 4. NPCs and dialog

### 4.1 NPC record

- identity: name, race, culture, age, gender, appearance, home, job
- personality: Big Five traits, values (honor, wealth, faith, family, power, knowledge), quirks, speech style (formal, crude, terse, rambling, dialect markers)
- social: family, friends, rivals, faction memberships and ranks, loyalty score per faction
- goals and fears: what they want now and long term
- secrets: each with a reveal condition (trust threshold, bribe, threat, specific knowledge)
- knowledge: which facts they know, scoped by location, faction, job and social circle. Some facts are rumors and may be false.
- state: mood, health, schedule, what they are doing now
- memory: summaries of past conversations per player, attitude toward each player
- talkable flag: all named NPCs are talkable. Creatures and some enemies are not.

### 4.2 Conversation pipeline

1. Player opens a conversation and types freely.
2. Prompt builder assembles: role play rules, the character card in compact form, relevant facts retrieved from the world DB (filtered by what this NPC knows), the player's reputation and memory of past meetings, and the conversation so far.
3. The model generates with a grammar constraint (llama.cpp GBNF): spoken text first (streamed to screen as it is produced), then an action block.
4. Actions are validated by the simulation. Initial set: `end_conversation`, `attitude(+/-n)`, `offer_trade`, `give_item`, `offer_quest`, `accept_quest_report`, `reveal_secret`, `share_fact`, `follow_player`, `attack`, `call_guards`, `flee`.
5. When the conversation ends, a short summary is written to the NPC's memory, and any facts the player told the NPC are stored (marked as "heard from player", so they can be wrong).

The NPC answers "I don't know" naturally because facts it does not know are never in its prompt.

---

## 5. Story hierarchy

All levels live in the same graph of entities, facts and events in the world DB, so a change at one level is visible to the others.

| Level | Scope | Example |
|---|---|---|
| 0. History | Generated past | The dwarf hold Karak fell to goblins 80 years ago |
| 1. World arcs | 2 to 4 active world scale tensions | Succession crisis in the human kingdom, orc warbands uniting |
| 2. Faction plans | Multi step goals of factions | A noble house wants the throne: gather allies, discredit the rival heir, seize the capital |
| 3. Quests | Concrete tasks derived from plan steps and NPC needs | Deliver a letter, find proof of treason, clear a mine |
| 4. Personal | Individual NPC goals, relationships, gossip | A smith wants revenge on the man who ruined his brother |

A story director ticks the world at coarse resolution (daily in game time). Factions advance their plans whether or not the player helps, and outcomes are resolved off screen. Players change outcomes by acting, and dialog can resolve quests too (persuasion, lies, information).

### 5.1 Quests (built, `crates/sim/src/quest.rs`)

Four kinds, more can be added as `Task` variants: **retrieve**, **slay** (a foe, a camp, an orc stronghold, a goblin cove, a crypt), **deliver** and **war**. Every quest comes from a person you talk to, on their own behalf, their organization's or their faction's, and is built from the society graph so it is part of their story:

- Personal (one concern per person, weighted; the same one every time until it is dealt with):
  - raids on their town in the chronicle: the raiders hunted down, or what they stole brought back from the camp;
  - revenge on someone who now lives in a camp;
  - letters: an offer of peace between feuding families, a debt repaid, a secret letter to a lover, an apology to an estranged relative, news for family in another town;
  - a Seraph relic, for knowledge, fame or money;
  - whatever camp troubles the town;
  - a family sword lost in a dragon's or troll's hoard.
- Duty (at most one):
  - organizations' goals: destroy a camp, a relic sought since the chronicle's discovery event;
  - soldiers and lawmen want orc strongholds and goblin coves cleared, the faithful want cult lairs and crypts cleansed;
  - traders send ledgers to members elsewhere;
  - rulers write to allied rulers and want rival factions' hired bandits gone;
  - **war**: from level 8, a faction at war calls on players it counts as its own (its opinion of them at least 15).

Doing a quest changes the world:
- Opinions ripple through families, organizations and factions (`Society::affect`).
- Letters change what the two people think of each other: peace can end a feud, and payment ends a debt.
- A camp with nobody left is gone: it is no longer hostile, its leader is dead, and the chronicle records it.
- Battles weaken the losing faction, and after three, or once it is half as strong, it sues for peace.
- Each deed is written into the chronicle with the player as an actor, and these entries are the player's **story** (journal, Story tab).
- From level 8, every five minutes, the two nearby factions that hate each other most may declare war, and everyone hears of it.

Rules:
- Creatures belong to a `Group` (camp, stronghold, cove, crypt or army). Kills count toward slay quests whoever makes them.
- Camps, strongholds and coves are taken over again about 25 minutes after they are cleared (`CAMP_RESPAWN`), never while a player is within 140 m; a camp that comes back is hostile again and the chronicle says so. Crypts refill after 5 minutes.
- A war battle spawns when the player reaches the field. It has two armies: allied soldiers fight the enemy army and never the player, and players cannot hit them.
- Retrieve quests put a chest at the place that only that player can open.
- Letters are handed over, and deeds reported, simply by talking to the person.
- Offers appear in the dialog box with an Accept button. The dialog model is told about the person's tasks and what was just settled, so they can talk about it.
- The journal (J) lists quests in hand. Selecting one follows it:
  - a gold pin on the map;
  - a marker on the compass, or an arrow on its rim when far;
  - the objective and distance under the compass.
- Quests live on the host per player name and are saved with the world (see the save entry under Progress).

---

## 6. Milestones

Each milestone is several small builds you can run and test. Dialog is pulled forward because it is the most unusual and the riskiest feature.

| # | Milestone | What you test |
|---|---|---|
| M0 | Foundation: workspace, window, wgpu renderer, fly camera, debug overlay, fixed tick loop, in-process sim/client split | It runs, FPS is fine, you can fly around a test scene |
| M1 | Terrain: headless worldgen CLI producing PNG maps, chunked terrain with LOD in game, basic texturing, sky, fog | Try seeds, judge landscapes, give feedback on scale and shape |
| M2 | Player: first person character controller, collision, water, day/night cycle | Walking around feels right |
| M3 | Civilizations: races, settlements, roads, kingdoms, factions, history; map screen with political overlay; placeholder buildings; lore browser | Do worlds feel plausible and varied |
| M4 | People: NPC generation, spawning, schedules, navigation, NPC inspector | Towns feel alive, NPC sheets make sense |
| M5 | Dialog: LLM integration, text input, streaming replies, memory, validated actions | Talk to NPCs, judge how in character they are, compare models |
| M6 | Combat: swords, bows, magic, health/stamina/mana, enemy AI, death and loot | Fights feel good |
| M7 | Multiplayer: direct IP and LAN, join flow and world transfer, replication, then NAT traversal | Play with a friend |
| M8 | Story: world arcs, faction plans, quest generation, journal, reputation | Quests emerge and connect to the world |
| M9 | RPG systems: inventory, equipment, trading, skills and leveling, crafting, save/load | Progression loop |
| M10+ | Content and polish: art pipeline, animation, audio, UI, more races | Ongoing |

---

## 6b. Progress

- M0 done.
- M1 done: island terrain, erosion, rivers, lakes, climate, biomes, LOD terrain, water, vegetation, world map.
- Pulled forward on request: one generated town per world (plaza, streets, houses, tavern, smithy, shop, hall, temple) with furnished interiors, doors owned by the host, first person walking with collision, sun shadows, indoor and outdoor point lights.
- First combat pass (pulled forward from M6 on request): five weapon sets switched with the wheel, independent left and right hands (dual wielding), swords, daggers, axes, maces, greatsword, shield blocking, bow with draw, firebolt, frostbite, healing, health/stamina/magicka, wolves with simple AI, training dummies, death and respawn. All host authoritative.
- Buildings enlarged, two storey houses with jetties, timber framing, stone temple and hall, bell tower, roof collision.
- M3/M4 structure (data only, not yet spawned in the 3D world): `worldgen::society`. Per world: lore (the Seraphine, one Shaper per world), named regions, factions per race with territory and planned settlements, organizations inside factions, named characters in households (personality, values, quirks, family, friends, rivals, lovers, debts, feuds, org ranks, goals), enemy camps (bandits, roaming gangs, giants, hunters, beast dens, cults, necromancers, crypts, Seraph ruins) with leaders and secret patrons, a chronicle, and one directed relation graph for everything including players. Overarching lore: the Seraphine shaped every world of the galaxy; while the worlds were young Zeverar, Supreme Lord of the Seventh Hell, made war on them with his demon-like host; the Seraphine won but were so wounded they left the galaxy; Zeverar survived and his soldiers (race `hellborn`) are scattered across the worlds as legendary camps, on par with golden dragons and troll kings (0 to 2 legendary camps per world). Cults serve Zeverar and want him back. One tier scale for enemies and gear: Common, Skilled, Veteran, Expert, Legendary. Common to Veteran enemies come in groups, their tier set by how dangerous the area is; Expert and Legendary are lone late game opponents. Dragons: ruby, emerald, sapphire (Expert), golden (Legendary). Trolls: baby (man sized, Skilled), teen (Veteran), adult (3x a man, Expert), troll king (Legendary, at most one per world).
- Character and gear: attributes (health, magic, stamina and their regeneration), 17 skills (short sword, dagger, long sword, greatsword (two-handed), axe, two-handed axe, two-handed hammer, mace, shield, bow, crossbow, spear, destruction, healing, conjuration, illusion, blow darts; since renamed Elementalism and Grace, and Sneak added) trained by use; skill multiplies damage (1x at 20, 2x at 100) and gates weapon tiers (20/40/60/80), character level gates armor tiers. Five armor slots: head, upper body, gloves, pants, boots. New: crossbow and blowpipe (reload, full power), spear, two-handed axe and hammer, short sword, Fear (illusion: enemies flee). Conjuration has no spell yet (needs summoned allies).
- Materials (data/items.ron): cloth and chainmail (armor, Common), iron (Common), steel (Skilled), then fantasy metals above Skilled: Moonsilver and Duskiron (Veteran), Starsteel and Emberite (Expert), Seraphite and Hellbrass (Legendary). Every weapon type is forged in every metal and every armor piece made in every material; the material sets tier, power and model color. Camera eases up steps and falls down them (crates/game/src/eye.rs).
- HUD: art generated by crates/uiart into assets/ui (tools uiart); steampunk since 2026-12-11, see below. Bottom left: health, magic, stamina as fluids in glass tubes. Bottom right: weapon sets as a rolodex on a screen. Top left: radar inside a compass whose ring turns so N points north. Top right: enemy health.
- Main menu (new game, load placeholder until saving exists, settings), character creation (race and height; height sets eye height, body height and hitboxes), loading screen. Fonts: Alegreya, IM Fell English SC, Cinzel (OFL), Special Elite (Apache). Lore: the Church of the Seraphine worships the angels; the cults worship Zeverar and his devils. Content in `data/races.ron`, `data/organizations.ron`, `data/lore.ron`. The existing town and crypt are linked into it. Tools: `--society` writes a political map and a full report.
- World art, first pass: surface materials painted in the shader (ground types, snow caps on peaks, rock, bricks, stone walls, wood, thatch, tiles, cloth, metal, glass, bark, moss and snow overlays), flowing water with foam, a prop library (7 trees, rocks, logs, barrels, lamps, torches, tables, beds, carpets with colors and prints, windows, walls) used by terrain and towns, and an art gallery (LUNGJA_GALLERY).
- Rendering performance: the renderer culls by bounding sphere: only what is in view and bigger than about a pixel is drawn, and only casters inside the sun's shadow box go into the shadow map. Measured on the laptop (Intel Arc 130V, vsync off): forest 29 to 142 fps, town 57 to 162, river 50 to 140, mountain 54 to 127. Still to do as the world fills up: level of detail for props and characters, simulating and sending only what is near each player (interest management), and grouping many small props into one draw.
- Towns, second pass (human): four house styles (thatched cottage; narrow two storey townhouse with its gable to the street; long, low longhouse of dark boards under a hipped roof; manor with a stone ground floor, hipped roof and dormers), real staircases with handrails and an open stairwell upstairs in every two storey building, furnished upper floors (bedrooms, inn rooms), cobbled streets and square, an inn bar with kegs and bottle shelves, a shop counter with goods, a forge with hood, bellows and quench trough, anvil and grindstone, market stalls with striped awnings and goods, crates, sacks. Around the town: a stone wall on a ring with eight sided towers (conical roofs or battlements), a gatehouse with portcullis, open gates, banners and torches where each street leaves, dirt roads out of the gates, a stone arch bridge over the nearest river and a mine (timbered portal, rails, ore cart, ore and spoil) at the foot of a nearby hill. LUNGJA_GALLERY=town reviews them.
- Dwarven strongholds (first pass): each dwarven faction's capital is built as a hold carved into the nearest mountainside that can cover it (`worldgen::hold`). Outside: a terrace with two giant statues and braziers, a carved façade with pilasters, a carved face, banners and a great doorway framed in glowing runes. Inside: a pillared gate hall with a market and armoury, a grand stair 12 m down, a great hall with lava channels, banners and a throne on a dais, a forge hall with three forges and a lava fall, a mead hall with kegs and a hearth, living quarters with eight rooms, and a mine with crystals, ore carts and a railed bridge over a lava chasm. New: carved dwarven stone and animated lava materials, statue, brazier, hanging brazier, throne, armour stand, weapon rack and crystal props. Gold squares on the map. LUNGJA_GALLERY=hold reviews it. Still to do: dwarves living in it, lava that hurts, mines and forts as smaller holds, and a dwarven first person weapon lighting fix (held items are lit as if outdoors).
- Elven forest cities (first pass): each elven realm's capital is built in the nearest level forest (`worldgen::grove`), with the wild forest left standing between its parts. A 74 m council tree in the middle carries the council hall (marble columns under a leaf roof, benches, the High Lord's seat) on a platform 13 m up; a ring of seven home trees each have a stair winding up the trunk to a railed platform with round tree houses (curved walls, tiered leaf roofs, a bed and a lantern inside); railed bridges join the platforms. On the ground: pale stone paths in through three arched gates, lamps along them, a glowing moonwell, market pavilions, a shrine with a statue of one of the Seraphine, gardens, ground houses and an archery range. New: marble material, great tree, elven lamp, Seraph statue, flowers, archery target and the High Lord's seat. Green circles on the map. LUNGJA_GALLERY=city reviews it. Still to do: elves living in it, the realm's villages and hamlets.
- Character models (first pass): rigged, animated glTF characters with GPU skinning. Models are the KayKit Adventurers (Knight, Barbarian, Mage, Rogue, hooded Rogue) and Skeletons (Minion, Warrior, Rogue, Mage) packs by Kay Lousberg, CC0, in assets/models/kaykit. The importer bakes each model's palette texture into flat vertex colors, merges outfit pieces (hats, helmets, capes) into the skinned body and turns hand-held things into items any model can hold (they share one rig). Clips are sampled and cross-faded on the CPU, joint matrices go to the GPU in a storage buffer. Crypt skeletons now use these models, picking clips from the host's state flags (walk, run, idle, wind-up, attack, aim, block, hit, stagger, death); other players are drawn as the Knight. Characters and held weapons are lit as outdoor, indoor or underground from where they stand. LUNGJA_GALLERY=characters reviews them (add LUNGJA_START_AT=skeletons for the crypt). Still to do: models with normal adult proportions (the KayKit ones are stylized, big heads), race looks (dwarf, elf, orc, goblin), NPCs in towns, holds and cities using them, wolves and other animals.
- Orc strongholds (first pass): every orc warband's seat is built as a palisaded war camp on the nearest open, level ground (`worldgen::warcamp`), 42 to 62 m across depending on the warband's territory. A ring of sharpened logs with a walkway behind it and watchtowers with stairs along it; one or two gatehouses with towers, opened log gates, a lintel hung with skulls, great tusks arching over the way and fire baskets; spiked barricades and skull pikes outside. Inside: a war fire ringed by log benches and totems with a boar on a spit, the warchief's long hall (log walls, steep hide roof with crossed timbers, a long fire pit, tables, the bone throne on a dais), round hide huts with furs and a fire, tents, a fighting pit with a sand floor, a forge, beast pens, hide racks, cages and bone piles. The ground is flattened under each building. New: hide and rough log materials, a collider-only part kind for see-through fences, and props: totem, skull pike, bone throne, war banner, war drum, tusk arch, cage, spiked barricade, hide rack, bonfire, roast spit, fire basket, fire pit, fur bed, bone pile. Red triangles on the map. LUNGJA_GALLERY=orcs reviews it. Still to do: orcs living in it (orc character models), wargs in the pens, smaller orc outposts and raiding camps.
- Goblin swamp coves (first pass): every goblin gang's seat is built as a stilt village around a lagoon dug into the nearest level swamp (`worldgen::cove`); the ground around turns to swamp. The boss's shack stands on a platform in the middle of the water (a second crooked storey, rag flags, a throne of junk and heaps of loot inside); ramshackle shacks of odd boards under reed or rusty tin roofs ring the shore on stilts, each with a bed, a lantern and junk inside; rickety boardwalks with rope rails and green tin lanterns join them to the boss's platform and to each other. A causeway runs in from a gate of junk, a pier with canoes juts out on the far side. On the banks: a tinker's workshop with a scrap heap, the shaman's lean-to and bubbling cauldron, fish racks, junk totems, glowing mushrooms, reeds in the shallows, a crow's nest, a gibbet over the water, a crooked fence and bear traps on the approach. New: rusty tin material and props: canoe, fish rack, scrap heap, cauldron, glowing mushrooms, tin lantern, junk totem, bear trap, gibbet, reeds, loot pile, junk throne. Green diamonds on the map. LUNGJA_GALLERY=goblins reviews it. Still to do: goblins living in it, the gangs' hamlets, murky swamp water.
- Enemies (first pass): wolves, dire wolves, bears, polar bears, large rats, giant rats, pixies, ghouls, trolls (young, teen, great and the troll king), dragons (ruby, emerald, sapphire, golden) and serpent worms, plus every playable race as warrior, mage and assassin, besides the crypt skeletons. Beasts and monsters are puppets built in code (`game::beasts`): four legged gaits, jaws, bears rearing, trolls with clubs, pixies on flapping wings, dragons with neck, tail and wings and a fan of fire, worms bursting out of a mound. People use the rigged models with race skins, builds (dwarves short and broad, goblins small, orcs big), ears, tusks and beards, and class weapons and moves. Fighting styles in the host: melee, heavy combos (bears, giant rats, trolls; trolls heal), casters keeping their distance (mages cast fire, frost or sparks by race, pixies sting), assassins dashing in and circling, dragons biting and breathing fire, worms travelling under the ground and bursting out. Spawned from the society's camps (dens, troll camps and lairs, dragon lairs, bandits, cultists, the undead), orc strongholds, goblin coves, crypts (rats and a giant rat) and the wild by biome; levels rise with the camp's tier or the distance from the start. Creatures far from every player stand still and are not sent to clients. LUNGJA_GALLERY=bestiary reviews them. Still to do: spiders, boars, flying dragons, enemies keeping to camps' buildings, sounds.
- Surface detail, first pass: every material in the mesh shader now gives a height as well as a color, turned into lighting relief per pixel (surface gradient bump from screen space derivatives, fading out past about 60 m so it does not shimmer), with darker cavities. Bricks stand proud or sunken with chipped edges, burnt and pale ones and salt stains; stone walls bulge out of deep mortar with tinted, cracked and lichened stones; wood has raised grain, sunken seams, knots, nails and grey weathering; plaster is uneven, cracked and fallen away in places to show bricks; slate and thatch lie in rows; rock has strata, fractures and lichen; building surfaces get grime near the ground and rain streaks; moss grows on tops and in hollows. Ground: grass in tufts with dry patches, clover, bare earth and flowers, dirt with pebbles, sand ripples, snow drifts, swamp puddles. The terrain has small rises and dips a few meters across (off in settlements and flattened sites), the nearest terrain level is twice as fine (2 m), and real grass tufts colored like the ground grow within about 40 m of the camera. A test validates the shader. Still to do: more geometry where silhouettes matter (stones and beams standing out of walls, roof ridges, sills), trees, rocks, worn paths, scattered stones and fallen leaves.
- Detail, second pass: trees rebuilt with crooked forking limbs, root flares and many small leaf clumps shaded per face (pines in ragged drooping tiers, willows with hanging strands, split dead trees, bushes with berries or flowers); rocks as split boulders, stacked strata or broken blocks; logs with sawn, snapped or hollow ends and fungus; a test keeps each within a triangle budget. Town buildings and structures got geometry where silhouettes show: capped plinths with proud and fallen stones, quoins, beams standing out with ends past the corners, king posts, jetty brackets, sills and lintels, shutters ajar, flower boxes, door frames and steps, rafter ends, ridge tiles and slipped tiles, chimney pots, uneven merlons, arrow slits with depth, corbels, buttresses, drain spouts, arch stones and braced mine timbers (all decorative, collision unchanged). Ground: dirt tracks with wheel ruts, a grassy hump and ragged edges, footpaths worn from doors to the road, and around the player pebbles, fallen leaves and twigs, ferns, mushrooms, meadow flowers and beach shells by biome. Bark detail no longer depends on the mesh origin. Triangles drawn rose about 2.5 times (forest 1.6 to 4.2 million); next for speed: lower detail trees at middle distance and merging small props.
- Dialog, first pass (M5 pulled forward): the named people of each human town now live in it (up to 28 per town, from the society's residents, the leader and people with a trade first). They stand at the door of their workplace (smith at the smithy, innkeeper and minstrel at the tavern, merchants at the shop, priests and healers at the temple, rulers, guards and scholars at the hall, everyone else at a house) and stroll between the door, the street outside and the square, dressed by trade (guards in armour with sword and shield, innkeepers with a mug, priests with a staff). Press E to talk: a dialog box opens, the view turns to them, and they greet you first; type freely and their answer streams in. The model (llama.cpp through `llama-cpp-2`, Qwen3 4B Instruct Q4 from `models/`) runs on the player's own machine on a worker thread, with the prompt prefix kept in its cache so each turn only reads the new words (crates/dialog). Each person gets a card built from the society: who they are, temper and speech (from Big Five and race), values, habit, goal, ranks, home, its ruler and the realm's ruler, other places of the realm, wars and pacts, hostile camps within 3 km with direction and distance, family, friends, rivals and debts with how they feel about each, recent history touching them, the shared lore, and what they remember of the player. Secrets (secret organizations, affairs, secretly backed camps) are only in the card when they like the player. Answers are held to a grammar: one spoken line, then how the player's words made them feel (delighted to furious, or afraid) and what they do (end, refuse, flee, attack). The host decides: feelings move their opinion in the relation graph (rippling to family and faction, at most 30 points per conversation), refusing keeps them from talking to that player for two minutes, fleeing makes them run, and only someone who already hates the player can be talked into attacking (they become a fighter who never respawns, and stay dead). When a conversation ends the model writes a one sentence memory, which the host keeps (last six per person and player) and hands back next time. One conversation per person at a time; walking away ends it. On the RTX 5070 an answer starts in about 0.02 s and streams at about 140 tokens a second; on the CPU the first answer of a conversation takes about 10 s and later ones 2 to 4 s. `LUNGJA_GALLERY=talk` and `dialog --example converse` test it. Still to do: people in holds, cities, war camps and coves, schedules (home at night), interiors, trading, quests and items through dialog, guards answering a call, a voice per race, and a setting to run the model on the CPU when VRAM is tight.
- Next: build the planned settlements and camps in 3D (other races' architecture), spawn the characters with schedules, then quests from characters, organizations and factions.

## 7. Risks

- **Scope.** This is a very large project. The milestone order means we always have something playable, and the most uncertain parts (dialog, worldgen) come early.
- **Small model quality.** 3 to 4B models can break character or ignore rules. Mitigations: compact prompts, grammar constrained output, few shot examples, strict knowledge scoping, validation of every action, and the option to fine tune a model on our own format later.
- **VRAM sharing.** Game and LLM share the GPU. Budget: around 2.5 GB for the model, the rest for the game. CPU fallback for weaker machines, slower.
- **Determinism across machines.** Floating point can differ between CPUs. Handled by hash verification per chunk with download fallback.
- **Art.** Handled by the low poly direction and CC0 placeholders.

- Clean seams where built things meet the ground (2026-12-10). Roads, streets, the plaza, door footpaths, elven paths, orc yards and goblin mud are no longer separate meshes draped over the terrain (they had gaps, terrain poking through, flicker in the distance and wedges at bends). `worldgen::marks` collects them as segments and discs with a grid index, and each terrain vertex carries the frame of the two nearest marks: signed distance across and along a straight segment, which interpolates exactly across a triangle of any size. The shader paints them per pixel with antialiased edges (ragged for dirt, wheel ruts and a grassy hump on roads, darker border setts on paved streets), so they stay sharp at every level of detail. Terrain skirts take the color, material and marks of the ground they hang from and point their normals up, so cracks between detail levels no longer show as dark lines. Every blueprint part grows by its own 1 to 8 mm, so coplanar faces of different parts never fight and touching parts overlap. Town walls build their body, walkway and parapet as unbroken runs over pieces of equal height. The shader's thin lines (cracks, mortar, joints, seams, veins) are drawn with `aa_step`, never thinner than a pixel and fading as they shrink below it, which removes the dotted lines up close and crawling streaks far away. Sky light in the shade is toned halfway to grey so shaded ledges no longer paint blue stripes. LUNGJA_GALLERY=seams reviews streets, plaza, wall top, gate, bridge, a far view, an elven city, an orc camp and a goblin cove.

- Realistic creatures, Seraph wardens and first person arms (2026-12-11).
  - Creatures:
    - Twelve models in assets/models/creatures: wolf, dire wolf, bear, polar bear, rat, giant rat, serpent, pixie and the four dragon breeds. Built by tools/blender/creatures/build_creature.py (build_all.sh rebuilds them and the arms).
    - Wolves, bears, dragons and the serpent are sculpted from metaballs (ellipsoids and capsules melting like muscle groups), then voxel remeshed, smoothed, roughened and decimated (16k to 38k triangles).
    - Eyes, nose, ears, jaw, teeth, claws, horns, back spikes and wing membranes are separate pieces.
    - Surfaces are tagged by material name (mat_FUR, mat_SKIN, mat_BONE, mat_HIDE, mat_GLOW) for the game's photo materials and tinted by vertex colors (dark back, pale belly and chest, dark muzzle).
    - The rat is Poly Haven's CC0 Street Rat scan, scaled up, tail straightened, rigged and decimated.
    - Searched first: no free realistic rigged animals exist without a login; the rigged free ones are low poly.
  - How they move:
    - Every bone is named after a part of the creature's puppet in beasts.rs (torso, head, jaw, leg_front_n_0, tail_2, wing_p_1, neck_1, ring_4...).
    - The puppet still works out its pose (trot, lunge, a bear rearing, wing beats, the worm's strike), but with a model it records each part's place and turn instead of drawing it.
    - The joints come from those records: placed part times the bone's rest turn times its inverse bind. A bone's rest pivot only has to agree with its own mesh, so chains like the worm can be modelled straight.
    - Kinds without a model keep their puppet. Fire, the pixie's orb and the worm's mound are still drawn as meshes.
    - Skinned meshes now read vertex colors and material tags (`read_skinned`).
  - Seraph wardens:
    - A new creature kind, `CreatureKind::Warden` (protocol 13), that Seraph ruins spawn instead of skeleton stand-ins. Stats a little above the Barrow Lord; a heavy fighter with a greatsword.
    - Drawn with a MakeHuman model (tools/blender/people/seraph_warden.json): 2.3 m, pale blue-white skin, ice eyes, pale gold mail tunic, ivory trousers, gold boots and gloves, a bronze Corinthian helmet.
  - First person arms:
    - tools/blender/build_arms.py takes each race's male warrior, curls the fingers into a grip, bakes it, and keeps the gloved hand and sleeve to mid forearm (about 2k triangles, left and right).
    - The game moves them into the frame of the model's hand slot (where held weapons sit), so they grip the realistic weapons exactly as the people do. They replace the box fist and sleeve; the player's race picks the arms.
  - The Blender toolchain also runs on the laptop: portable Blender 4.5.17 in ~/.local/opt, MPFB 2.0.18 and the seven MakeHuman CC0 packs in ~/.local/share/lungja-assets (a rebuilt person matched the committed file to within 140 bytes).
  - The pixie: a 45 cm MakeHuman woman (tools/blender/people/pixie_body.json: pointed ears, pink bob, green and black
    suit), arms lowered, skin under the suit deleted so nothing pokes through, on the puppet's bones (body, head, arms)
    with four glowing veined insect wings. The puppet's shoulders moved to the model's.
- One continent, cities, roads and the country between (2026-12-11).
  - Terrain (`generate.rs`): one continent with open sea all around (its coast a wandering radius with bays and
    capes; smaller islands are sunk). No more cone rising to the middle: lowlands and uplands with a gentle rise
    inland, hills in some country, winding valleys. Mountains stand in three kinds of places: ranges right behind parts
    of the coast (facing the sea), one long range off the middle, and scattered massifs.
  - Gorges: in hilly country some rivers cut 15 to 25 m below the land, with a narrow floor and cliff walls following
    the river (measured from each river piece, not the grid). The cut fades in from any lake or the sea so water never
    stands above the river leaving it, and tributaries ease down into a gorge at a steady grade.
  - Cities (`settlement::found_cities`): every human capital and town the society planned gets a walled town near
    where it was planned (capitals four streets), at least 1.4 km apart; 10 to 12 per 8 km world. Towns that do not
    fit stay on the political map only.
  - Roads (`roads.rs`): a path search over a 16 m grid that weighs slope, never wades (a cell is wet if water stands
    anywhere in it), follows roads already laid, keeps out of walls and camps, and bridges rivers and gorges with a
    stone bridge (tall arches over a gorge, like a viaduct). Human towns and dwarven holds are joined by dirt roads
    (a spanning tree plus shortcuts that close loops); orc strongholds by trampled tracks and goblin coves by muddy
    ones, to each other and out to the nearest road; elven cities by flagstone paths only where the forest joins
    them. Roads are graded into the ground (cut and fill). About 25 roads, 30 tracks and 30 bridges per world.
  - Mountain trails: up to the great summits (the highest point for 500 m around, 1.3 km apart), each a spiral around
    the mountain, straight up the fall line or switchbacks, with a trail from its foot to the nearest road.
  - Hamlets (`settlement::hamlets`): five to eight houses either side of the road between towns, a well, a field or
    two and sometimes a windmill; each takes over a village or hamlet the society planned nearby, with its people
    and its name. 9 to 19 per world.
  - Farmland (`settlement::farmland`): 22 to 30 ploughed fields outside each town's wall, mostly along the roads out
    of its gates, farmhouses at their ends and one to three windmills on the rises. Fields are ground marks: furrows
    along the field with wheat, green crops, barley or bare earth on the ridges, blurring to their average far off.
  - Windmills: a whitewashed or stone tower mill with a shingled cap, door, windows and four lattice sails (most with
    canvas) turning slowly.
  - Bridges have colliders; houses and props are drawn within a distance by their size (walls, towers, bridges and
    holds to the horizon), which won back some of the cost of the extra towns.
  - Two sim tests updated for the world having more towns (a letter's recipient may live in another town; the lone
    oak for the collision test stands on level ground). A worldgen test checks one continent, a road to every walled
    town, no road under water off its bridges, bridges and trails.
  - Frame rate on the laptop (perf pass): town 71 fps (108 before), plains 60 (89), mountain 50 (65); the forest and
    river views now land in dense forest and are tree bound (31 and 27 fps).
  - Not done: elven paths are rare (most worlds have one elven realm); hills and gorge rims show the 8 m terrain grid
    as a slight sawtooth; humped bridge decks still step.
- Steampunk interface (2026-12-11), replacing the cyberpunk one (circuits, teal glow, hazard stripes, barcodes,
  screens).
  - Art (crates/uiart): polished brass with tarnish and a little verdigris, copper, dark walnut grain, parchment and
    ivory, domed rivets, engraved lines, gears. Vitals: three glass vials with brass caps and etched marks in velvet
    lined bays on a walnut board, ivory dials for the numbers, brass name plates, an ivory strip for level and armor,
    an amber glass channel for experience and a copper steam pipe with a valve wheel. Weapon sets: a card file with a
    parchment window and a crank gear. Compass: knurled brass on four scrolled brackets with an ivory scale ring (ink
    ticks, red N) and a sepia chart under warm glass; you are a brass and red needle. New: a nine slice window frame
    (brass beads, walnut, brass corner caps), a brass name plate and a seamless parchment tile.
  - `theme`: ink on parchment (brass plates for buttons, oxblood for the selected tab and what matters, verdigris for
    your own words, darker ink versions of the tier colors); `theme::window` frames a window with its title on a
    brass plate and a brass close knob, `theme::panel` frames dialogs and notes; `theme::plaque` and
    `theme::shadowed` for words over the world. Inventory, journal, map, dialog and the quest note all use them.
  - Menus: a walnut backdrop with gaslight and big faint brass gears turning; the title cast in brass; entries in
    IM Fell capitals with a brass pointer; the compass shows an ivory rose with a needle that swings and settles;
    the loading bar is a brass sleeved amber channel.
  - Fonts: Alegreya, IM Fell English SC, Special Elite and Cinzel (Rajdhani and Share Tech Mono removed).
- Day and night, moon, stars and kinds of sky (2026-12-11).
  - The sun is up three quarters of the 48 minute day, rising at 03:00 and setting at 21:00 (`sky::sun_angle`): it
    crawls through the day and hurries under the ground at night, its speed changing smoothly. Dialog's hour words
    follow.
  - Night sky, drawn in the sky shader: two layers of stars (most faint, a few bright, blue white to orange,
    twinkling) wheeling once a day about a tilted pole, a milky way band with dark lanes, and a moon opposite the sun
    with grey seas, a halo and phases (full at the start, waning to a crescent and back over eight days, never new).
    Moonlight is brighter toward full.
  - Clouds: a layer 1.2 km up, drifting with the wind aloft. Fair weather heaps at cover 0.3 leave the sun alone; as
    cover thickens to overcast they become one grey sheet, hide the sun, moon and stars, grey the sky and flatten
    the light.
  - Kinds of sky (`worldgen::weather::Sky`): clear, sunny (the usual), overcast, rain, snow. A second, slower and wider
    noise pattern lays clear, sunny and overcast spells under the rain fronts (dry steppes and badlands clearer,
    swamps and taiga greyer). Over a test world: sunny 44%, overcast 23%, clear 17%, rain or snow 16%.
  - LUNGJA_WEATHER forces a kind of sky; LUNGJA_GALLERY=sky reviews them.
  - Not done: cloud shadows on the ground.
- Weight and carrying (2026-12-23). Every item has a weight in kilograms (`ItemDef::weight`, optional in
  data/items.ron; otherwise `default_weight` by type, and for armor by piece and cloth, mail or plate; spells
  weigh nothing). A new attribute, carry (`Attributes::carry`, 120 kg, older saves get the same), plus 4 kg a
  level is how much a character can carry (`Fighter::capacity`); the pack and worn armor count (`Fighter::load`).
  Over it, the host refuses sprinting and the client walks at half speed with no dodge (not when riding). The
  status carries load and capacity: the inventory and loot windows show "Carrying x / y kg" with a bar and each
  item's weight, the character page Carry, and the HUD "Over-encumbered" above the vitals. LUNGJA_ALL_ITEMS lifts
  the limit. Unit tested (`everything_weighs_something_and_too_much_slows_you`).
- Looting and a list inventory (2026-12-23). Protocol 17.
  - The pack is a list with no limit (two of an item are two entries); the grid is gone. Saved packs keep their
    format (a list of optional ids) and lose their gaps on load (`pack::tidy`). `pack::remove` takes an item out
    and, when the last of it goes, out of the weapon sets.
  - Equipment screen (`pack_ui`): the paper doll (click a worn piece to take it off) beside a scrolling list with
    tabs All, Weapons, Armor, Magic; duplicates stack; worn pieces head their tab; tags show the hands and sets an
    item is in (R1, L2, LR3). Click: a weapon or spell into the right hand of the set in use (off hand items into
    the left), armor on; right click: the left hand; again: put away. The six weapon sets under it: click to use,
    right click a hand to empty it. Requirements in red.
  - Containers (`sim::loot`): `Interact` opens a chest, a barrel or a corpse; the host sends what is in it
    (`ServerMsg::Container`) after every change; `Take`, `TakeAll`, `Leave`, `CloseContainer`; it closes when the
    player walks off, dies or mounts. Quest chests still open only for their player and count as found.
  - Where: the towns' barrel props are searchable (an invisible `EntityKind::Barrel` on each; about half hold a
    common item), a chest by every society camp (2 to 4 items of the camp's tier) and in each orc war camp, the
    crypt chests. Corpses: people (80%, one or two items), skeletons, ghouls, trolls and dragons (a hoard of four)
    carry loot of their danger tier, now and then a tier better; beasts carry nothing. A corpse with loot shows
    `FLAG_LOOT`, reads "Search ..." and stays until searched or five minutes. Opened chests and barrels and what is
    left in them are saved.
  - Unit tested (`chests_barrels_and_corpses_are_searched`, pack tests). LUNGJA_GALLERY=inventory reviews it.
  - Not done: gold and goods (food, potions, ingots) to find, a carry weight, chests inside houses, stealing.
- Horses, donkeys, carriages and riding (2026-12-23). Protocol 16.
  - New creature kinds Horse, Donkey (drawn at 0.78) and Carriage. Models: tools/blender/creatures `equine()`
    (metaballs on the four-legged puppet's bones; the head bone sits at the withers, so the neck lowers to
    graze), assets/models/creatures/horse.glb and donkey.glb. The puppet (`Snout::Horse`) grazes on `FLAG_GRAZE`,
    lets the tail hang and stream out at a gallop, and wears a saddle. A carriage is drawn as two harnessed
    horses at its position and a coach (cabin on springs, lanterns, the coachman's box, four spoked wheels that
    turn) following their path back 4.6 m, so it tilts with slopes and bridges.
  - `sim::steeds`: three saddled horses by the first field of every walled town, a coach beside the road just out
    of a gate (10 of 12 towns in the default world), two donkeys at each hamlet, and a coach with a coachman on each
    of the six longest roads (`coach_roads`), travelling end to end and resting 20 s at each town, level across
    bridges. Left alone, horses and donkeys amble near where they were left and graze; hurt, they bolt (30 m).
  - Riding: `Interact` on one mounts it (in reach, free, alive, in your own shape); `ClientMsg::Dismount`. The
    client moves it like the player (`Gaits`: walk, canter with W, gallop with Shift; turn rates slow at speed;
    jump; the controller's height becomes horse and rider), the host puts the animal under its rider each tick
    (`step_steed`) and keeps the two agreeing (`sync_mounts`: off when dead, shifted or gone). Galloping drains
    stamina as sprinting; riders are noticed at 1.3; hands are on the reins (no attacks); falls use the horse's
    limits. Others see the rider on the animal (player mount bits `mount_flags`, creature `FLAG_RIDDEN`), sitting
    in the `Sit_Chair_Idle` clip; coaches show their coachman. Third-person camera; a HUD line shows the pace.
  - Unit tested (`horses_are_ridden_and_coaches_travel`, `coaches_travel_the_roads`). LUNGJA_GALLERY=riding reviews it.
  - Not done: a straddling rider pose (the chair sit puts the legs forward into the horse's shoulders), fighting
    from the saddle, passengers in coaches, owning or stealing horses, stables, mounts following you.
- Fall damage (2026-12-23). The movement controller records the hardest landing (`Controller::impact`, not when
  landing in water); the client sends it (`ClientMsg::Fall`, which also carries a flying bird's crash speed) and
  the host applies `Fighter::fall`: nothing up to the safe speed, then a share of maximum health rising with the
  1.4th power to all of it at the deadly speed; armor does not count. Person 13.5 / 30 m/s (about a 3 m and a 16 m
  drop with the game's 28 m/s^2 gravity), wolf 15 / 32, bear 12.5 / 28, bird 13 / 36 (its whole airspeed). Not
  in the first two seconds, nor after teleports. Unit tested (`a_landing_records_how_hard_it_was`,
  `falls_hurt_by_how_hard_you_land`).
- Druidry: animal forms and flight (2026-12-22). Protocol 15.
  - New skill Druidry (19th) and spells Bear Form, Wolf Form and Bird Form (Common loot). Casting one turns you into
    the animal (`Fighter::shift`); R, or picking a weapon set, turns you back. Health keeps its share of the
    maximum. `sim::forms::shape` holds each form's health multiplier, armor, speeds, jump, body height, camera
    distance, weight, how noticeable it is and its natural weapon.
  - Bear (health x1.8, +60 armor, slow) and wolf (fast, high jump, quick bites, 0.7 as noticeable) fight with both
    mouse buttons through the normal melee code: `Fighter::item` returns the hidden items bear_claws / wolf_fangs
    (`ItemDef::natural`, never looted, carried or equipped).
  - Everyone sees the animal: the player's snapshot state carries the form in two bits (`net::form_flags`), plus
    strike, airborne and wing beat; the game draws it with the beast puppets and models (new `CreatureKind::Bird`
    puppet: folded wings and a hop on the ground, spread or beating in the air). You see yourself from behind on
    a third-person camera that orbits with the mouse and pulls in front of walls.
  - Flight (`sim::flight`, unit tested): lift from airspeed squared and angle of attack up to a stall at about 15
    degrees, induced and stall drag, flapping thrust that fades with speed, gravity; the body weathervanes into the
    airflow, so it holds a glide by itself, banks into turns, drops its nose in a stall, and controls go soft when
    slow. Mouse is a spring-centred stick (pitch, roll), A/D rudder, W/S throttle; flapping hard drains stamina like
    sprinting and an empty bar only lets it glide. The client flies it, sends yaw, pitch and roll (`PlayerState`
    gained `roll`), lands under 13 m/s and crashes faster (`ClientMsg::Fall`, the host hurts the bird). Chase
    camera banks partly with the bird (`Camera::roll`). Brass gauges: airspeed, height, climb, wing beat, STALL.
  - Creatures' melee cannot reach a bird more than 2 m above them; archers and casters can.
  - LUNGJA_GALLERY=druid (with LUNGJA_ALL_ITEMS=1) reviews it.
  - Not done: flying through tree crowns (trees are not in the flight's collision), dedicated bear/wolf strike
    animations beyond the beasts' lunge, a rigged bird model, thermals or wind.
- Elementalism, Grace and sneaking (2026-12-15). Protocol 14.
  - Schools renamed: Destruction is now Elementalism, Healing is now Grace (placeholder names, open to change). Firebolt is
    now Fireball and Frostbite Ice Cone (same item ids).
  - Elementalism: Fireball (bursts on impact, 4 m), Fire Cast (held: pulses of fire in a cone up to 8 m, in sight),
    Ice Cone (large, slows), Stones (eight stones in a spread), Meteor (held to aim, a ring shows where; on release
    falls from 60 m up beyond the target, or from just under the ceiling indoors via `Colliders::ceiling`; bursts 7 m),
    Windpush (a ball of wind that bursts 3 m and shoves everything by `WIND_SHOVE / weight`).
  - Weight: `sim::ai::weight` per creature kind (pixie 2 kg, wolf 45, bear 320, troll king 900, dragon 4000) and
    `combat::person_weight` by race build and height for people and players. Players' knockback from blows scales
    with it too.
  - Grace: Heal (self, held), Heal Other (held, on the friend aimed at), Healing Circle (8 m), Ward, Ward Other and
    Ward Circle (armor for 30 s, on players and allied creatures; shown on the HUD). Friends are players and allied
    creatures; a spell aimed at nobody gives its mana back.
  - Sneak skill (18th): crouched (C) you are noticed at a fraction of the usual range (less with skill, less again
    standing still, more when sprinting), only with line of sight, and less from behind; creatures lose a sneaking
    target out of reach for 4 s. Sneak attacks on a creature that has not noticed you do 2 to 2.5 times damage.
    Old saves pad the new skill (`stats::padded`).
  - New items go in the `added:` section of data/items.ron, appended after the generated list, so saved item ids
    stay put. Fire Cast, Stones, Windpush, Heal Other, Ward and Ward Other are Common loot, Healing Circle and Ward
    Circle Skilled, Meteor Veteran; none are in the start kit.
  - Effects (`game::effects`): bursts, embers, flame jet, heal and ward motes and rings, halos on spells in flight,
    drawn in a new additive glow pass in the engine (`Renderer::draw_glow`, soft at the silhouette and near the eye).
  - LUNGJA_GALLERY=spells (with LUNGJA_ALL_ITEMS=1) reviews them.
  - Not done: Conjuration spells, the hand orbs in first person are still flat icospheres, sounds.
- Hitboxes fitted to the models (2026-12-11).
  - At startup the game poses every model the way it stands (the puppet's idle pose for beasts, the idle clip each
    kind is drawn in for people, trolls, the ghoul and wardens), skins it on the CPU and fits a capsule to the vertices
    of each bone (main axis of the points, ends at the 4th and 96th percentile, radius at the 70th). Fingers count
    toward the hand. The head (and jaw) are head-shot zones.
  - Capsules go to the host as chains of spheres (`net::fit_hitboxes`), so the hit code is unchanged; `hitboxes()`
    prefers the fitted set. Legs, arms, tails, necks, wings and the head now take hits where they are drawn
    (wolves 70 spheres, dragons 96, people about 40).
  - Fighters are fitted per race and class idle and scaled to 1.8 m (the kind's scale is the race's height); trolls,
    the ghoul and wardens to their model size over their kind's scale.
  - Kinds without a model, and a host without the game (tests), keep the hand placed spheres.
  - LUNGJA_HITBOXES=1 draws every creature's hitboxes as rings (gold for the head).
  - Not done: hitboxes follow the idle pose, not the animation (a swing or a rearing bear keeps the standing shape).
- Variety and delving (2026-12-10).
  - Questlines differ from world to world. Each line's dice come from the world seed and its key:
    - organizations get 2 to 6 chapters, factions always 5;
    - a name from three per theme ("Ashes of Grimtooth", "Coin and Caravan", "Oath to Crown of Fengate");
    - middle chapters from the theme's pool, the theme's finale last (the sworn camp, the relic, the charter, a champion's deed, the war);
    - a faction's rank from Champion, Sworn Blade or Knight.
    Across three test worlds: lengths spread over 2 to 6, 14 line names.
  - About half of all quests clear an old place: a crypt, a necromancer's tower, a Seraph ruin or a built dungeon.
    - Questlines: about half their chapters are Delve, placed anywhere before the finale (51% across three worlds).
    - Townsfolk: a coin picks whether a person's own request, and their duty, is a delve, for reasons that fit them (faith, curiosity, a grandfather who never came back, glory). Soldiers, lawmen, priests, mages and druids also give delves as duties. The coin leans 40/60, since nearly everyone has an old place to ask about (54% of offers across three worlds).
    - Old places are looked for up to 3.5 km from town; "Trouble at…" quests no longer pick them.
  - Seraph ruins are guarded now: their wardens spawn as skeleton guards and the odd skeleton lord, at Veteran strength or more (stand-ins until wardens get a model). Before, ruins were empty and could not be cleared.
- Questlines (2026-12-10), `crates/sim/src/questline.rs`.
  - Every organization (not cults or hidden ones) and every faction has a questline of four chapters, shaped by what the group wants:
    - sworn to destroy a camp: carry the summons, steal the enemy's orders, clear the camp, a champion's deed;
    - after a relic: an old map from a crypt, take it to the order's scholar, the relic, then the cult that wants it;
    - traders: ledgers, bandits on the roads, stolen goods, a charter for the ruler;
    - soldiers and lawmen: bandits, a goblin cove, an orc stronghold, the worst beast near home;
    - faiths, scholars and others: word, an old map, the restless dead, a champion's deed;
    - factions: a trouble near home, a sealed letter, an orc stronghold, then their war (or a champion's deed).
  - Each chapter's target is chosen when it is offered, from the world as it is then; a chapter that cannot be met (no one to carry word to, nothing of that kind left) is skipped.
  - Handing a chapter in to whoever gave it opens the next, offered in the same conversation, and its story starts from the last deed ("You cleared Grim Hollow for the Free Wolves. Now Liaa has more for you...").
  - Members of an organization give its chapters. Rulers, town leaders, soldiers and lawmen give their faction's.
  - A person offers the next chapter besides their own concern and one other duty (a call to war first).
  - Finishing a line names the player to the group's second highest rank (Lieutenant of the Free Wolves, Champion of Crown of Fengate). It also raises the group's opinion of them, and is told in the chronicle and the journal's Story tab.
  - The journal and the dialog box show each chapter's line and part ("Steel and Oath · part 2 of 4").
  - Progress is saved with the book. Tested by playing a guild line and a faction line to the end.
- Weather (2026-12-10), `worldgen::weather`.
  - Fronts of cloud and rain drift across the land with a slowly veering wind, building and breaking up over about 15 minutes. Badlands and steppe are drier, swamps and forests wetter.
  - Weather is a pure function of the seed, the place and the host's clock (the snapshot tick), so every player sees the same sky with nothing sent. At any one place it rains about 13% of the time (tested).
  - Where the ground is white (the Snow biome and above the snowline) it snows instead.
  - Clouds grey the sky and dim the sun; rain and snow thicken the fog (snow more). Values ease over seconds, and snap after a teleport or a load.
  - Drops and flakes are one mesh of 9000 quads in a box around the camera (`MeshData::precipitation`, `Renderer::draw_precipitation`, a blended pass). The vertex shader moves each drop through the box, wraps it around, keeps it anchored to the world and faces it to you: wind-slanted streaks for rain, soft round drifting flakes for snow. How hard it falls thins the drops out.
  - Nothing falls under a roof or underground (`Colliders::sheltered`). Drops near you still fall through roofs and awnings you are not under.
  - LUNGJA_GALLERY=weather forces rain or snow (`Step::Weather`) on the plains, in town and on a snowfield.
- Save and load (2026-12-10), `crates/sim/src/save.rs`.
  - The host saves the world to `saves/<world>-<started>.ron`: on quit, every 5 minutes, and on F5. A small `.meta.ron` beside each save feeds the load screen.
  - The world itself is rebuilt from the seed, so a save keeps only what play changed:
    - every player (place, health, level, skills, pack, worn gear, weapon sets);
    - opinions and the chronicle, who has died, which camps are quiet, and faction strength;
    - quest books, what people remember of conversations, opened chests;
    - creatures of camps waiting to come back, with the time left.
  - On load, quest chests are placed again, and battles start over when the player returns to the field.
  - RON with defaulted fields, so old saves keep loading as fields are added.
  - Main menu: Continue (the newest save), and Load (every save with world, player, level, when and play time; delete).
  - Capture runs write no saves, except LUNGJA_GALLERY=save and then =load, which test the whole loop.
- Vegetation (2026-12-10), `worldgen::flora`.
  - Where every tree, bush, log and rock stands is a pure function of the seed and a 4 m cell. The renderer draws it and the physics collides with it, so trunks, logs and rocks are solid (the player and anything walking with a body).
  - Forests are about three times as thick as before, with dense stands and clearings from value noise. Grasslands are open plains of tall grass (up to about a meter, wider blades) with a rare grove; steppe is similar but drier.
  - Grass bends in rolling gusts and flames lick and flicker. Both are done in the vertex shader with `material::SWAY` and `material::FLAME`; the vertex `mark` carries the bend weight or the flame's height, phase and size. Flames also flicker in brightness.
  - To pay for the trees:
    - full detail trees only in the finest terrain nodes (`FINEST_SPLIT`), and only the nearest of those cast shadows;
    - further out, tiered low trees, then single cones, thinned out with distance and drawn a little bigger.
  - On the laptop (Arc 130V, LUNGJA_PERF): about 100 fps in town and on the plains, and 53 fps standing in dense forest (it was 142 with the old sparse forest).
  - Next step if needed: a camera-centred tree LOD (full trees within about 50 m, mid detail beyond) instead of per terrain node.
- Quests and journal (2026-12-10), see 5.1. LUNGJA_GALLERY=quests asks around town, takes what is offered and captures the dialog, journal, map and compass.
- Inventory with drag and drop (2026-12-10). The equipment tab shows a paper doll with armor slots on the head, torso, hands, legs and feet (each body part takes on the color of what is worn), beside a 6 x 4 grid: three rows of pack slots (18) and a bottom row of six weapon sets drawn as split tiles, left hand | right hand. Items move by drag and drop; the host checks every move (`sim::pack`, unit tested). Armor is in the pack or on the body; weapons and spells always stay in the pack and a set's hands only point at them, so one weapon can be in several sets. Dragging a weapon out of a set (anywhere off the grid) empties that hand; a two handed weapon spans both halves of its set. Double click is a quick equip. Items that need more skill or level show a red tint and cannot be equipped. Icons are drawn as vector shapes for every weapon type, school of magic and armor piece, tinted by material, with a tier stripe; hovering shows name, tier, stats, requirements and which sets use the item. Loot that does not fit stays in the chest (a toast says the pack is full). A new character now starts with only the weapons in their six sets and the cloth outfit. Weapon sets went from five to six (keys 1-6). LUNGJA_GALLERY=inventory captures the screen before and after a few moves.
- Escape menu (2026-12-10). Esc in the world closes the open window (inventory, map, journal), or else opens a menu over the dimmed world: Resume, Save, Settings (view and mouse only; seed and world size belong to new worlds), Main menu (the host saves as it stops), Quit. The big entries on it and on the main menu follow the arrows or W/S and Enter as well as the mouse; Esc steps back from Load, Settings and character creation. Clicking the menu backdrop no longer grabs and hides the cursor. LUNGJA_GALLERY=pause captures it.
- Rain falls straight down; snow still drifts with the wind (2026-12-10).
- Hipped roofs have a flat ceiling inside; their collision now stops at it, so jumping from a table no longer puts the head into the attic. Unit tested on every table in a world (2026-12-10).
- Lake shores (2026-12-10): a lake now floods its whole basin, shallows included, once the world is built, except under anything built or a road, so the world itself does not change. A smooth water level spread a few cells past every shore (`WorldMap::level`, `water_level`) drives where the ground loses its small bumps and where it turns to wet mud, so shorelines follow the ground instead of the 8 m grid.
- Surfaces setting (2026-12-10): Painted (the shader's own materials), Photo textures (CC0 photos from Poly Haven in assets/textures, one texture array, laid over the game's colors and leaning toward the photo's hues, with a less saturated grade) or Pixel art (the same photos read from a coarse mip without filtering, the painted materials snapped to 16 texels per meter, fewer shades). Cloth, metal, glass, leaves and the dwarven, orc and goblin materials stay painted for now. No cost in frame rate (photo is slightly faster).
- Photo textures everywhere, now the default (2026-12-10). Every material has its photos (61 in assets/textures, 2 to 4 per material for ground, walls, wood, roofs, cloth, metal, bark, plaster, cobbles; new materials FUR, BONE, CERAMIC and SKIN). Natural surfaces use hex tiling (each hexagon of the plane gets its own shift and turn of the photo, so no grid shows; bark, cloth and thatch only shift, keeping their grain) and patches of their different photos meeting along the photos' own bumps; bricks, stone walls, planks, metal and dwarven stone take one photo per object (a seed from where the object stands), roofs choose slate or clay tiles by their color. A broad wash of lighter and darker breaks up what is left. Beasts, props, characters (by swatch color), first person weapons and building details that were plain now have the right material. Glass, lava and flames stay drawn by the shader. About 7 to 10 percent slower than painted.
- Realistic people and weapons (2026-12-10). 37 people models (assets/models/people: human, dwarf, elf, orc and goblin, male and female, in common, warrior and robe dress; trolls of four ages, a ghoul, hellborn) made with MakeHuman's Blender add-on MPFB2 from CC0 assets by tools/blender/build_person.py from JSON specs (tools/blender/build_all_people.sh rebuilds all), and 29 weapons and props (assets/models/weapons, CC0 and CC-BY sources plus hand-modelled bow, crossbow, staff, mug, spellbook; tools/blender/weapons/). The people keep MakeHuman's game engine skeleton and play the KayKit clips through per-frame retargeting (`Retarget` in character.rs: every matched joint turns from rest the way its partner does, hips scaled). Skinned vertices carry UVs and a texture layer, drawn with alpha cutout; images are shared between models by content and the whole texture array is BC3 compressed (256 layers). Townsfolk pick a model by race, sex and occupation, fighters by race and class, trolls and ghouls use theirs; held KayKit items are swapped for the realistic weapons, also in first person. Town frame rate 660 to 578 fps. Blender and the MakeHuman packs live outside the repo (~/.local/opt, ~/.local/share/lungja-assets). Not done: realistic animals (no free rigged ones without a login), first person arms, players' race in snapshots.

---

## 8. Environment setup needed

Two machines: the home desktop (RTX 5070) and a laptop (Intel Arc 130V). Each needs:

- rustup (stable toolchain) and, on Windows, the Visual Studio Build Tools with the "Desktop development with C++" workload (the MSVC linker)

For the LLM later (home desktop first):

- cmake and clang (to build llama.cpp)
- Vulkan SDK or CUDA 12.8+ (for GPU LLM inference; the 5070 needs CUDA 12.8 or newer)
