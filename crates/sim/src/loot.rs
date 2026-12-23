//! Looting: chests, barrels and corpses.
//!
//! Using one (`ClientMsg::Interact`) opens it: the client gets its contents (`ServerMsg::Container`) and shows them
//! beside the pack. Items can be taken one at a time or all at once, and anything in the pack can be left in it.
//! It closes when the player walks off, dies, or closes it.
//!
//! Chests stand in crypts, at bandit hideouts and other camps, and in orc war camps; the barrels by town houses,
//! taverns, smithies and shops can be searched (the town draws them; the host only keeps what is inside); people,
//! skeletons, trolls and dragons leave what they carried on their corpses, which stay until searched (or five
//! minutes). Beasts carry nothing.

use glam::{DVec2, Quat};
use hecs::Entity;
use net::{ClientId, ContainerView, CreatureKind, EntityKind, ServerMsg};
use worldgen::rng::Rng;

use crate::ai::Creature;
use crate::combat::Fighter;
use crate::items::{self, ItemId, Tier};
use crate::world::{Chest, Kind, NetId, Sim, Transform};

/// How near a chest or barrel must be to search it (from the player's feet); corpses add their size.
const LOOT_RANGE: f64 = 4.5;
/// How long a corpse with something on it stays.
pub(crate) const CORPSE_LOOT_SECS: f32 = 300.0;

/// Tier by index, 0 Common to 4 Legendary.
fn tier(n: usize) -> Tier {
    [Tier::Common, Tier::Skilled, Tier::Veteran, Tier::Expert, Tier::Legendary][n.min(4)]
}

/// Weapons, spells and armor of a tier that can turn up as loot.
fn pool(t: Tier) -> Vec<ItemId> {
    items::ITEMS.iter().enumerate().filter(|(_, d)| d.tier == t && !d.natural() && (d.skill.is_some() || d.armor().is_some())).map(|(k, _)| k as ItemId).collect()
}

/// `n` items of a tier (now and then one better).
pub(crate) fn roll(rng: &mut Rng, t: Tier, n: usize) -> Vec<ItemId> {
    (0..n)
        .filter_map(|_| {
            let t = if rng.chance(0.15) { tier(t as usize + 1) } else { t };
            let p = pool(t);
            (!p.is_empty()).then(|| p[rng.below(p.len())])
        })
        .collect()
}

/// What a creature leaves on its corpse: people their gear, the undead old weapons, trolls and dragons a hoard.
pub(crate) fn corpse_loot(kind: CreatureKind, danger: u8, rng: &mut Rng) -> Vec<ItemId> {
    let t = |up: usize| tier(danger as usize + up);
    let (chance, n, up) = match kind {
        CreatureKind::Fighter(..) => (0.8, if rng.chance(0.35) { 2 } else { 1 }, 0),
        CreatureKind::Skeleton | CreatureKind::SkeletonGuard | CreatureKind::SkeletonArcher => (0.5, 1, 0),
        CreatureKind::SkeletonLord | CreatureKind::Warden => (1.0, 2, 1),
        CreatureKind::Ghoul => (0.3, 1, 0),
        CreatureKind::Troll(net::TrollAge::King) => (1.0, 3, 2),
        CreatureKind::Troll(net::TrollAge::Adult) => (0.8, 2, 1),
        CreatureKind::Troll(_) => (0.3, 1, 0),
        CreatureKind::Dragon(_) => (1.0, 4, 2),
        _ => (0.0, 0, 0),
    };
    if n == 0 || !rng.chance(chance) {
        return Vec::new();
    }
    roll(rng, t(up), n)
}

impl Sim {
    /// Barrels on the towns' barrel props, and chests at camps and war camps.
    pub(crate) fn spawn_containers(&mut self) {
        let map = self.map.clone();
        let mut rng = Rng::new(map.cfg.seed ^ 0xBA22E1);
        for town in &map.settlements {
            for p in town.props.iter().filter(|p| p.kind == worldgen::settlement::PropKind::Barrel) {
                // Most hold nothing worth taking; some a piece of common gear.
                let n = if rng.chance(0.45) { 1 + rng.chance(0.3) as usize } else { 0 };
                let loot = roll(&mut rng, Tier::Common, n);
                let e = self.spawn_entity(EntityKind::Barrel, p.pos, Quat::from_rotation_y(p.yaw));
                let _ = self.world.insert_one(e, Chest { open: false, loot, quest: None });
            }
        }
        let clear = |p: DVec2| map.in_bounds(p.x, p.y) && map.water_at(p.x, p.y).is_none();
        for camp in &map.society.camps {
            let p = camp.pos + DVec2::new(3.5, 2.5);
            if !clear(p) {
                continue;
            }
            let n = 2 + rng.below(3);
            let loot = roll(&mut rng, camp.tier, n);
            let e = self.spawn_entity(EntityKind::Chest, self.ground(p.x, p.y), Quat::from_rotation_y(rng.range(0.0, std::f32::consts::TAU)));
            let _ = self.world.insert_one(e, Chest { open: false, loot, quest: None });
        }
        for w in &map.warcamps {
            let p = DVec2::new(w.center.x + 6.0, w.center.z + 2.0);
            if !clear(p) {
                continue;
            }
            let loot = roll(&mut rng, Tier::Skilled, 3);
            let e = self.spawn_entity(EntityKind::Chest, self.ground(p.x, p.y), Quat::IDENTITY);
            let _ = self.world.insert_one(e, Chest { open: false, loot, quest: None });
        }
    }

    /// The thing with this id, if it can be searched: a chest or barrel, or a corpse with something on it.
    fn container(&mut self, target: u64) -> Option<Entity> {
        self.world.query_mut::<(Entity, &NetId)>().into_iter().find(|(_, id)| id.0 == target).map(|(e, _)| e).filter(|&e| {
            self.world.get::<&Chest>(e).is_ok() || self.world.get::<&Creature>(e).is_ok_and(|c| c.dead.is_some() && !c.loot.is_empty())
        })
    }

    /// What is in a container, and what it is called.
    fn contents(&self, e: Entity) -> Option<(String, Vec<ItemId>)> {
        if let Ok(c) = self.world.get::<&Chest>(e) {
            let name = if self.world.get::<&Kind>(e).is_ok_and(|k| k.0 == EntityKind::Barrel) { "Barrel" } else { "Chest" };
            return Some((name.to_string(), c.loot.clone()));
        }
        self.world.get::<&Creature>(e).ok().filter(|c| c.dead.is_some()).map(|c| (c.kind.name().to_string(), c.loot.clone()))
    }

    fn with_contents<R>(&mut self, e: Entity, f: impl FnOnce(&mut Vec<ItemId>) -> R) -> Option<R> {
        if let Ok(mut c) = self.world.get::<&mut Chest>(e) {
            return Some(f(&mut c.loot));
        }
        self.world.get::<&mut Creature>(e).ok().map(|mut c| f(&mut c.loot))
    }

    /// How far the player is from a container, less its size.
    fn reach(&self, player: Entity, e: Entity) -> f64 {
        let (Ok(a), Ok(b)) = (self.world.get::<&Transform>(player), self.world.get::<&Transform>(e)) else { return f64::MAX };
        let size = self.world.get::<&Creature>(e).map_or(0.0, |c| c.kind.extent());
        a.pos.distance(b.pos) - size
    }

    /// Opens a chest, barrel or corpse for a player. False if the target is not one (so it is something else).
    pub(crate) fn open_container(&mut self, client: ClientId, player: Entity, target: u64) -> bool {
        let Some(e) = self.container(target) else { return false };
        if self.reach(player, e) > LOOT_RANGE || self.world.get::<&Fighter>(player).is_ok_and(|f| f.dead.is_some() || f.mount.is_some() || f.form.is_some()) {
            return true;
        }
        // A quest's chest opens only for the player sent for it, and opening it finds what the quest is after.
        let name = self.names.get(&client).cloned().unwrap_or_default();
        let quest = self.world.get::<&Chest>(e).ok().and_then(|c| c.quest.clone());
        if let Some((owner, q)) = quest {
            if owner != name {
                return true;
            }
            let first = self.world.get::<&Chest>(e).is_ok_and(|c| !c.open);
            if first {
                if let Ok(mut c) = self.world.get::<&mut Chest>(e) {
                    c.open = true;
                }
                self.quest_chest_opened(client, q);
            }
        }
        if let Ok(mut c) = self.world.get::<&mut Chest>(e) {
            c.open = true;
        }
        self.looting.insert(client, e);
        self.send_container(client);
        true
    }

    fn send_container(&mut self, client: ClientId) {
        let view = self.looting.get(&client).copied().and_then(|e| {
            let entity = self.world.get::<&NetId>(e).ok()?.0;
            let (name, items) = self.contents(e)?;
            Some(ContainerView { entity, name, items })
        });
        self.outbox.push((client, ServerMsg::Container(view)));
    }

    /// Takes the item at `index` from the open container (or, None, everything) into the pack.
    pub(crate) fn take(&mut self, client: ClientId, index: Option<u16>) {
        let (Some(&e), Some(&player)) = (self.looting.get(&client), self.players.get(&client)) else { return };
        let taken = self
            .with_contents(e, |loot| match index {
                Some(i) if (i as usize) < loot.len() => vec![loot.remove(i as usize)],
                Some(_) => Vec::new(),
                None => std::mem::take(loot),
            })
            .unwrap_or_default();
        if let Ok(mut f) = self.world.get::<&mut Fighter>(player) {
            for id in &taken {
                crate::pack::stow(&mut f.bag, *id);
            }
        }
        self.send_container(client);
    }

    /// Leaves the item at `index` in the pack in the open container.
    pub(crate) fn leave(&mut self, client: ClientId, index: u16) {
        let (Some(&e), Some(&player)) = (self.looting.get(&client), self.players.get(&client)) else { return };
        let left = self.world.get::<&mut Fighter>(player).ok().and_then(|mut f| {
            let f = &mut *f;
            let before = f.loadouts;
            let id = crate::pack::remove(&mut f.bag, &mut f.loadouts, index as usize);
            if f.loadouts != before {
                f.hands = Default::default();
            }
            id
        });
        if let Some(id) = left {
            self.with_contents(e, |loot| loot.push(id));
        }
        self.send_container(client);
    }

    pub(crate) fn close_container(&mut self, client: ClientId) {
        if self.looting.remove(&client).is_some() {
            self.outbox.push((client, ServerMsg::Container(None)));
        }
    }

    /// Closes containers whose player walked off, died, left or got on a horse, or that are gone.
    pub(crate) fn check_containers(&mut self) {
        let open: Vec<(ClientId, Entity)> = self.looting.iter().map(|(c, e)| (*c, *e)).collect();
        for (client, e) in open {
            let gone = match self.players.get(&client) {
                Some(&p) => self.reach(p, e) > LOOT_RANGE + 1.5 || self.contents(e).is_none() || self.world.get::<&Fighter>(p).is_ok_and(|f| f.dead.is_some() || f.mount.is_some()),
                None => true,
            };
            if gone {
                self.close_container(client);
            }
        }
    }
}

/// Where a corpse's loot glints for the client: dead with something on it.
pub(crate) fn has_loot(c: &Creature) -> bool {
    c.dead.is_some() && !c.loot.is_empty()
}
