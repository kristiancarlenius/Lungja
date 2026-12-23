//! Saving and loading a world. The world itself (terrain, towns, its people and their history before play) is
//! rebuilt from the seed, so a save only keeps what play changed: the players, opinions and the chronicle, who has
//! died, which camps are quiet, faction strength, quests, what people remember of conversations, camps waiting to
//! be taken over again and opened chests.
//!
//! Saves are RON files in `saves/`, one per world, with a small `.meta.ron` beside each for the load screen.
//! Fields have defaults, so saves keep loading as the game grows.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use glam::{DVec3, Quat};
use hecs::Entity;
use net::{ClientId, ServerMsg};
use serde::{Deserialize, Serialize};
use worldgen::society::{Event, Relations};

use crate::ai::{Creature, Group};
use crate::combat::Fighter;
use crate::items::{ItemId, Loadouts, Worn};
use crate::quest::{Book, Task};
use crate::stats::{Attributes, Skills};
use crate::world::{Chest, Sim, Transform};

pub const SAVE_VERSION: u32 = 1;
/// Seconds between autosaves.
pub const AUTOSAVE: f32 = 300.0;

/// What the load screen shows about a save.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SaveMeta {
    pub version: u32,
    pub world: String,
    pub seed: u64,
    pub size: f64,
    pub player: String,
    pub race: String,
    pub height: f32,
    pub level: u32,
    /// Seconds since 1970.
    pub saved_at: u64,
    pub play_secs: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PlayerSave {
    pub name: String,
    pub race: String,
    pub height: f32,
    pub pos: [f64; 3],
    pub yaw: f32,
    pub health: f32,
    pub stamina: f32,
    pub mana: f32,
    pub level: u32,
    pub xp: u32,
    pub attr: Attributes,
    pub skills: Skills,
    pub bag: Vec<Option<ItemId>>,
    pub worn: Worn,
    pub loadouts: Loadouts,
    pub active: usize,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct WorldSave {
    pub meta: SaveMeta,
    pub time_of_day: f32,
    pub tick: u64,
    pub players: Vec<PlayerSave>,
    pub relations: Relations,
    pub chronicle: Vec<Event>,
    /// Characters who have died.
    pub dead: Vec<u32>,
    /// Camps that are quiet (cleared and not yet taken over again).
    pub quiet: Vec<u32>,
    pub strength: Vec<f32>,
    pub books: Vec<(String, Book)>,
    pub next_quest: u32,
    pub battles: Vec<((u32, u32), u32)>,
    pub memories: Vec<((u32, String), Vec<String>)>,
    pub talk_ids: Vec<(String, u32)>,
    /// Creatures of camps, strongholds and coves who were killed, with the seconds until others take their place.
    pub away: Vec<(Group, f32)>,
    /// Chests that were opened: where, and what was left in them.
    pub chests: Vec<([f64; 3], Vec<ItemId>)>,
}

/// `x.ron` to `x.meta.ron`.
pub fn meta_path(path: &Path) -> PathBuf {
    path.with_extension("meta.ron")
}

/// Every save in a folder, newest first.
pub fn list(dir: &Path) -> Vec<(PathBuf, SaveMeta)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<(PathBuf, SaveMeta)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".meta.ron"))
        .filter_map(|meta| {
            let m: SaveMeta = ron::from_str(&std::fs::read_to_string(&meta).ok()?).ok()?;
            let save = PathBuf::from(meta.to_string_lossy().trim_end_matches(".meta.ron").to_string() + ".ron");
            save.exists().then_some((save, m))
        })
        .collect();
    out.sort_by_key(|(_, m)| std::cmp::Reverse(m.saved_at));
    out
}

/// Removes a save and its meta file.
pub fn delete(path: &Path) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(meta_path(path));
}

/// A file name for a new save of a world: its name and when it was started.
pub fn new_path(dir: &Path, world: &str) -> PathBuf {
    let slug: String = world.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    dir.join(format!("{}-{}.ron", slug.trim_matches('-'), now()))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn player_save(name: &str, f: &Fighter, t: &Transform) -> PlayerSave {
    PlayerSave {
        name: name.to_string(),
        race: f.race.clone(),
        height: f.height,
        pos: t.pos.to_array(),
        yaw: f.yaw,
        health: f.health.max(1.0),
        stamina: f.stamina,
        mana: f.mana,
        level: f.level,
        xp: f.xp,
        attr: f.attr,
        skills: f.skills.clone(),
        bag: f.bag.clone(),
        worn: f.worn,
        loadouts: f.loadouts,
        active: f.active,
    }
}

impl Sim {
    /// Keeps a leaving player's state for the next save and their return.
    pub(crate) fn remember_player(&mut self, client: ClientId) {
        let Some(&e) = self.players.get(&client) else { return };
        let name = self.names.get(&client).cloned().unwrap_or_default();
        if let Ok((f, t)) = self.world.query_one_mut::<(&Fighter, &Transform)>(e) {
            let p = player_save(&name, f, t);
            self.saved_players.insert(name, p);
        }
    }

    /// A returning player gets back where they were, with what they had.
    pub(crate) fn restore_player(&mut self, client: ClientId, e: Entity) {
        let name = self.names.get(&client).cloned().unwrap_or_default();
        let Some(p) = self.saved_players.get(&name).cloned() else { return };
        if let Ok((f, t)) = self.world.query_one_mut::<(&mut Fighter, &mut Transform)>(e) {
            f.race = p.race;
            f.height = p.height;
            f.level = p.level;
            f.xp = p.xp;
            f.attr = p.attr;
            f.skills = p.skills;
            f.bag = p.bag;
            crate::pack::tidy(&mut f.bag);
            f.worn = p.worn;
            f.loadouts = p.loadouts;
            f.active = p.active.min(f.loadouts.len() - 1);
            f.yaw = p.yaw;
            f.health = p.health.min(f.max_health());
            f.stamina = p.stamina.min(f.max_stamina());
            f.mana = p.mana.min(f.max_mana());
            t.pos = DVec3::from_array(p.pos);
            t.rot = Quat::from_rotation_y(-p.yaw);
            self.outbox.push((client, ServerMsg::Teleport(t.pos)));
        }
    }

    fn world_save(&mut self) -> WorldSave {
        let online: Vec<(ClientId, Entity)> = self.players.iter().map(|(c, e)| (*c, *e)).collect();
        for (c, _) in &online {
            self.remember_player(*c);
        }
        let local = online.iter().map(|(c, _)| *c).min().and_then(|c| self.names.get(&c).cloned());
        let main = local.as_ref().and_then(|n| self.saved_players.get(n)).or_else(|| self.saved_players.values().next()).cloned();
        let s = &self.society;
        let mut away: Vec<(Group, f32)> = self.respawns.iter().filter(|(_, sp)| sp.group.is_some_and(|g| g.is_lair())).map(|(t, sp)| (sp.group.unwrap(), *t)).collect();
        // Killed but not yet gone: they count as away for the whole wait.
        for c in self.world.query_mut::<&Creature>() {
            if c.dead.is_some()
                && let Some(g) = c.spawn.group.filter(|g| g.is_lair())
            {
                away.push((g, crate::ai::CAMP_RESPAWN));
            }
        }
        let chests = self.world.query_mut::<(&Transform, &Chest)>().into_iter().filter(|(_, c)| c.open && c.quest.is_none()).map(|(t, c)| (t.pos.to_array(), c.loot.clone())).collect();
        let books = self.quests.books.iter().map(|(n, b)| (n.clone(), b.clone())).collect();
        WorldSave {
            meta: SaveMeta {
                version: SAVE_VERSION,
                world: s.lore.world_name.clone(),
                seed: self.map.cfg.seed,
                size: self.map.cfg.size as f64,
                player: main.as_ref().map_or_else(String::new, |p| p.name.clone()),
                race: main.as_ref().map_or_else(String::new, |p| p.race.clone()),
                height: main.as_ref().map_or(1.8, |p| p.height),
                level: main.as_ref().map_or(1, |p| p.level),
                saved_at: now(),
                play_secs: self.played + self.tick as f64 / self.cfg.tick_rate as f64,
            },
            time_of_day: self.time_of_day,
            tick: 0,
            players: self.saved_players.values().cloned().collect(),
            relations: s.relations.clone(),
            chronicle: s.chronicle.clone(),
            dead: s.npcs.iter().filter(|n| !n.alive).map(|n| n.id.0).collect(),
            quiet: s.camps.iter().filter(|c| !c.hostile).map(|c| c.id.0).collect(),
            strength: s.factions.iter().map(|f| f.strength).collect(),
            books,
            next_quest: self.quests.next,
            battles: self.quests.battles.iter().map(|(k, v)| (*k, *v)).collect(),
            memories: self.talks.memories.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            talk_ids: self.talks.ids.iter().map(|(k, v)| (k.clone(), *v)).collect(),
            away,
            chests,
        }
    }

    /// Saves the world to its save file. With `wait` false the file is written on another thread.
    pub fn save(&mut self, wait: bool) -> bool {
        let Some(path) = self.cfg.save_path.clone() else { return false };
        let save = self.world_save();
        let write = move || -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let pretty = ron::ser::PrettyConfig::new().depth_limit(3);
            let text = ron::ser::to_string_pretty(&save, pretty).map_err(std::io::Error::other)?;
            // Write beside, then swap in, so a crash never leaves half a save.
            let tmp = path.with_extension("ron.tmp");
            std::fs::write(&tmp, text)?;
            std::fs::rename(&tmp, &path)?;
            std::fs::write(meta_path(&path), ron::to_string(&save.meta).map_err(std::io::Error::other)?)?;
            log::info!("saved {}", path.display());
            Ok(())
        };
        if wait {
            match write() {
                Ok(()) => true,
                Err(e) => {
                    log::warn!("could not save: {e}");
                    false
                }
            }
        } else {
            std::thread::spawn(move || {
                if let Err(e) = write() {
                    log::warn!("could not save: {e}");
                }
            });
            true
        }
    }

    /// Loads what a save changed onto a freshly built world.
    pub fn load(&mut self, path: &Path) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let s: WorldSave = ron::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        if s.meta.seed != self.map.cfg.seed {
            return Err(format!("the save is of seed {}, this world is {}", s.meta.seed, self.map.cfg.seed));
        }
        self.time_of_day = s.time_of_day;
        self.played = s.meta.play_secs;
        let soc = &mut self.society;
        soc.relations = s.relations;
        if !s.chronicle.is_empty() {
            soc.chronicle = s.chronicle;
        }
        for id in s.dead {
            if let Some(n) = soc.npcs.get_mut(id as usize) {
                n.alive = false;
            }
        }
        for id in s.quiet {
            if let Some(c) = soc.camps.get_mut(id as usize) {
                c.hostile = false;
            }
        }
        for (f, v) in soc.factions.iter_mut().zip(s.strength) {
            f.strength = v;
        }
        // The dead no longer walk the streets.
        let gone: Vec<Entity> = self.world.query_mut::<(Entity, &crate::folk::Folk)>().into_iter().filter(|(_, f)| !self.society.npcs[f.npc as usize].alive).map(|(e, _)| e).collect();
        for e in gone {
            let _ = self.world.despawn(e);
        }
        self.quests.books = s.books.into_iter().collect();
        self.quests.next = s.next_quest;
        self.quests.battles = s.battles.into_iter().collect();
        self.talks.memories = s.memories.into_iter().collect();
        self.talks.ids = s.talk_ids.into_iter().collect();
        self.saved_players = s.players.into_iter().map(|p| (p.name.clone(), p)).collect();

        // Camps that were (partly) emptied: as many of their people are away again, for the time that was left.
        for (g, wait) in s.away {
            let e = self.world.query_mut::<(Entity, &Creature)>().into_iter().find(|(_, c)| c.dead.is_none() && c.spawn.group == Some(g)).map(|(e, c)| (e, c.spawn));
            if let Some((e, spawn)) = e {
                let _ = self.world.despawn(e);
                self.respawns.push((wait, spawn));
            }
        }
        for (pos, loot) in s.chests {
            let at = DVec3::from_array(pos);
            for (t, c) in self.world.query_mut::<(&Transform, &mut Chest)>() {
                if c.quest.is_none() && t.pos.distance(at) < 0.5 {
                    c.open = true;
                    c.loot = loot.clone();
                }
            }
        }
        // Quest chests are placed again; battles start over when the player comes back to the field.
        let mut chests: Vec<(String, u32, Group, glam::DVec2)> = Vec::new();
        for (name, book) in &mut self.quests.books {
            for q in &mut book.quests {
                match &mut q.task {
                    Task::Fetch { group, pos, .. } if q.stage == net::QuestStage::Active => chests.push((name.clone(), q.id, *group, *pos)),
                    Task::Battle { spawned, left, .. } => {
                        *spawned = false;
                        *left = 0;
                    }
                    _ => {}
                }
            }
        }
        for (name, id, group, pos) in chests {
            let at = if matches!(group, Group::Dungeon(_)) { self.quest_chest_spot(group, pos) } else { self.ground(pos.x, pos.y) };
            let net = self.spawn_quest_chest(at, &name, id);
            if let Some(Task::Fetch { chest, .. }) = self.quests.books.get_mut(&name).and_then(|b| b.quests.iter_mut().find(|q| q.id == id)).map(|q| &mut q.task) {
                *chest = Some(net);
            }
        }
        log::info!("loaded {}: {} players, {} quest books", path.display(), self.saved_players.len(), self.quests.books.len());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use net::{ClientMsg, ClientTransport, PROTOCOL_VERSION, ServerTransport};
    use worldgen::WorldConfig;

    use super::*;
    use crate::world::SimConfig;

    fn join(sim: &mut Sim) -> (net::local::LocalServer, net::local::LocalClient) {
        let (mut server, mut client) = net::local::pair();
        client.send(ClientMsg::Hello { version: PROTOCOL_VERSION, name: "saver".into(), character: Default::default() });
        for ev in server.poll() {
            sim.handle(ev, &mut server);
        }
        (server, client)
    }

    #[test]
    fn a_world_comes_back_as_it_was_left() {
        let map = Arc::new(worldgen::generate(WorldConfig { seed: 5, size: 4096.0, ..Default::default() }, &|_, _| {}));
        let path = std::env::temp_dir().join(format!("lungja-save-test-{}.ron", now()));
        let cfg = SimConfig { save_path: Some(path.clone()), ..Default::default() };

        let mut sim = Sim::new(cfg.clone(), map.clone());
        let (_server, _client) = join(&mut sim);
        let e = *sim.players.values().next().unwrap();
        {
            let mut f = sim.world.get::<&mut Fighter>(e).unwrap();
            f.level = 7;
            crate::pack::stow(&mut f.bag, 3);
        }
        sim.world.get::<&mut Transform>(e).unwrap().pos = DVec3::new(1234.0, 50.0, 987.0);
        // A camp loses two of its people, someone dies, opinions change.
        let mut sizes: std::collections::HashMap<Group, usize> = Default::default();
        for c in sim.world.query_mut::<&Creature>() {
            if let Some(g) = c.spawn.group.filter(|g| g.is_lair()) {
                *sizes.entry(g).or_default() += 1;
            }
        }
        let g = sizes.into_iter().filter(|(_, n)| *n >= 4).map(|(g, _)| g).next().expect("no camp of four");
        let before = sim.world.query_mut::<&Creature>().into_iter().filter(|c| c.spawn.group == Some(g) && c.dead.is_none()).count();
        let mut killed = 0;
        for c in sim.world.query_mut::<&mut Creature>() {
            if c.spawn.group == Some(g) && killed < 2 {
                c.damage(1.0e6, 0.0, false);
                killed += 1;
            }
        }
        sim.society.npcs[3].alive = false;
        let a = worldgen::society::Actor::Npc(worldgen::society::NpcId(1));
        let b = worldgen::society::Actor::Npc(worldgen::society::NpcId(2));
        sim.society.relations.set_opinion(a, b, -77);
        sim.time_of_day = 0.81;
        assert!(sim.save(true));
        assert!(list(path.parent().unwrap()).iter().any(|(p, m)| *p == path && m.player == "saver" && m.level == 7));

        let mut sim = Sim::new(SimConfig { resume: true, ..cfg }, map);
        assert!((sim.time_of_day - 0.81).abs() < 1e-4);
        assert!(!sim.society.npcs[3].alive);
        assert_eq!(sim.society.relations.opinion(a, b), -77);
        let after = sim.world.query_mut::<&Creature>().into_iter().filter(|c| c.spawn.group == Some(g) && c.dead.is_none()).count();
        assert_eq!(after, before - 2, "the camp should still be missing the two who were killed");
        let (_server, _client) = join(&mut sim);
        let e = *sim.players.values().next().unwrap();
        let f = sim.world.get::<&Fighter>(e).unwrap();
        assert_eq!(f.level, 7);
        assert_eq!(f.bag.last().copied().flatten(), Some(3));
        drop(f);
        assert!(sim.world.get::<&Transform>(e).unwrap().pos.distance(DVec3::new(1234.0, 50.0, 987.0)) < 1e-6);
        delete(&path);
    }
}
