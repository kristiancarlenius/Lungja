//! The world's named people in their towns: where they stand, how they stroll, and the host's side of talking
//! to them. The player's own machine runs the language model; the host only opens and closes conversations,
//! keeps what each person remembers, and decides whether what the model proposed actually happens.

use std::collections::HashMap;

use glam::{DVec2, DVec3, Quat, Vec3};
use hecs::Entity;
use net::{ClientId, CreatureKind, EntityKind, Race, ServerMsg, TalkAct, TalkEvent};
use worldgen::rng::Rng;
use worldgen::settlement::{BuildingKind, Settlement};
use worldgen::society::{Actor, Home, NpcId, PlayerId, data};

use crate::ai::{Creature, Spawn};
use crate::combat::Fighter;
use crate::world::{NetId, Sim, Transform};

/// At most this many people out and about in one town.
const PER_TOWN: usize = 28;
const WALK: f64 = 1.25;
const RUN: f64 = 4.5;
const TALK_RANGE: f64 = 4.5;
/// A conversation ends when the player walks further than this.
const LEAVE_RANGE: f64 = 7.0;
const ACTIVE_RANGE: f64 = 150.0;
/// The most a person's opinion of a player can move in one conversation.
const MAX_SHIFT: i16 = 30;
const MEMORIES: usize = 6;

pub(crate) struct Folk {
    pub npc: u32,
    pub race: Race,
    /// Places it strolls between: its door, the street outside, the square.
    anchors: Vec<DVec3>,
    /// Which anchors can be walked between in a straight line.
    links: Vec<(usize, usize)>,
    at: usize,
    goal: Option<DVec3>,
    wait: f32,
    pub yaw: f32,
    pub moving: bool,
    pub talking: Option<ClientId>,
    /// How far this conversation has moved their opinion so far.
    shift: i16,
    fleeing: f32,
    flee_from: DVec3,
    /// Players it will not talk to, with seconds left.
    refusing: HashMap<ClientId, f32>,
}

impl Folk {
    pub fn flags(&self) -> u16 {
        let mut f = 0;
        if self.moving {
            f |= net::FLAG_MOVING;
        }
        if self.talking.is_some() {
            f |= net::FLAG_TALKING;
        }
        if self.fleeing > 0.0 {
            f |= net::FLAG_DASH;
        }
        f
    }
}

/// Host side memory of conversations, per person and player name.
#[derive(Default)]
pub(crate) struct Talks {
    pub memories: HashMap<(u32, String), Vec<String>>,
    /// Stable ids for player names, for the society's opinion graph.
    pub ids: HashMap<String, u32>,
    /// Conversations whose memory note has not arrived yet.
    pending: HashMap<(ClientId, u64), u32>,
}

pub(crate) fn net_race(id: worldgen::society::RaceId) -> Race {
    match data::race(id).id.as_str() {
        "dwarf" => Race::Dwarf,
        "elf" => Race::Elf,
        "orc" | "hellborn" => Race::Orc,
        "goblin" => Race::Goblin,
        _ => Race::Human,
    }
}

/// Which kind of building someone of this trade works at.
fn workplace(occupation: &str) -> Option<BuildingKind> {
    Some(match occupation {
        "smith" | "runesmith" => BuildingKind::Smithy,
        "innkeeper" | "brewer" | "minstrel" | "cook" => BuildingKind::Tavern,
        "merchant" | "baker" | "weaver" | "tanner" | "trader" => BuildingKind::Shop,
        "priest" | "healer" => BuildingKind::Temple,
        "ruler" | "leader" | "scholar" | "guard" => BuildingKind::Hall,
        _ => return None,
    })
}

fn nearest_on_roads(town: &Settlement, p: DVec2) -> Option<DVec2> {
    town.roads
        .iter()
        .filter(|r| r.paved)
        .map(|r| {
            let ab = r.b - r.a;
            let t = ((p - r.a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
            r.a + ab * t
        })
        .min_by(|a, b| a.distance(p).total_cmp(&b.distance(p)))
}

impl Sim {
    fn clear(&self, a: DVec3, b: DVec3) -> bool {
        self.colliders.trace(&self.map, a + DVec3::Y, b + DVec3::Y, 0.3).is_none()
    }

    pub(crate) fn spawn_folk(&mut self) {
        let map = self.map.clone();
        let s = &map.society;
        let mut rng = Rng::new(map.cfg.seed ^ 0xF01C);
        let mut total = 0;
        for site in &s.sites {
            let Some(town) = site.layout.and_then(|l| map.settlements.get(l)) else { continue };
            let mut people: Vec<NpcId> = site.residents.iter().copied().filter(|n| s.npc(*n).alive && s.npc(*n).is_adult() && matches!(s.npc(*n).home, Home::Site(_))).collect();
            // The leader and people with a trade the town shows first, then the rest.
            people.sort_by_key(|n| (site.leader != Some(*n), workplace(&s.npc(*n).occupation).is_none(), n.0));
            people.truncate(PER_TOWN);
            let houses: Vec<usize> = town.buildings.iter().enumerate().filter(|(_, b)| b.kind == BuildingKind::House).map(|(i, _)| i).collect();
            for id in people {
                let n = s.npc(id);
                let kind = workplace(&n.occupation);
                let picks: Vec<usize> = match kind {
                    Some(k) => town.buildings.iter().enumerate().filter(|(_, b)| b.kind == k).map(|(i, _)| i).collect(),
                    None => houses.clone(),
                };
                let Some(&bi) = (if picks.is_empty() { None } else { Some(rng.pick(&picks)) }) else { continue };
                let b = &town.buildings[bi];
                let side = rng.range(-0.35, 0.35) * b.width;
                let door = b.to_world(Vec3::new(side, 0.0, b.depth / 2.0 + rng.range(1.6, 2.6)));
                let door = self.ground(door.x, door.z);
                let mut anchors = vec![door];
                if let Some(r) = nearest_on_roads(town, DVec2::new(door.x, door.z)) {
                    let off = DVec2::new(rng.range(-1.5, 1.5) as f64, rng.range(-1.5, 1.5) as f64);
                    anchors.push(self.ground(r.x + off.x, r.y + off.y));
                }
                let a = rng.range(0.0, std::f32::consts::TAU) as f64;
                let d = rng.range(0.2, 0.75) as f64 * town.plaza_radius;
                anchors.push(self.ground(town.center.x + a.cos() * d, town.center.y + a.sin() * d));
                let mut links = Vec::new();
                for i in 0..anchors.len() {
                    for j in i + 1..anchors.len() {
                        if anchors[i].distance(anchors[j]) < 60.0 && self.clear(anchors[i], anchors[j]) {
                            links.push((i, j));
                        }
                    }
                }
                let start = rng.below(anchors.len());
                let pos = anchors[start];
                let yaw = rng.range(0.0, std::f32::consts::TAU);
                let e = self.spawn_entity(EntityKind::Person(id.0), pos, Quat::from_rotation_y(yaw));
                let folk = Folk {
                    npc: id.0,
                    race: net_race(n.race),
                    anchors,
                    links,
                    at: start,
                    goal: None,
                    wait: rng.range(0.0, 8.0),
                    yaw,
                    moving: false,
                    talking: None,
                    shift: 0,
                    fleeing: 0.0,
                    flee_from: DVec3::ZERO,
                    refusing: HashMap::new(),
                };
                let _ = self.world.insert_one(e, folk);
                total += 1;
            }
        }
        log::info!("{total} people out in the towns");
    }

    fn player_pos(&self, client: ClientId) -> Option<(Entity, DVec3)> {
        let e = *self.players.get(&client)?;
        let t = self.world.get::<&Transform>(e).ok()?;
        Some((e, t.pos))
    }

    pub(crate) fn player_actor(&mut self, client: ClientId) -> Actor {
        let name = self.names.get(&client).cloned().unwrap_or_default();
        let next = self.talks.ids.len() as u32;
        Actor::Player(PlayerId(*self.talks.ids.entry(name).or_insert(next)))
    }

    fn folk_by_id(&mut self, entity: u64) -> Option<Entity> {
        self.world.query_mut::<(Entity, &NetId, &Folk)>().into_iter().find(|(_, id, _)| id.0 == entity).map(|(e, ..)| e)
    }

    pub(crate) fn talk(&mut self, client: ClientId, entity: u64) {
        let refuse = |sim: &mut Sim, reason: &str| sim.outbox.push((client, ServerMsg::Talk(TalkEvent::Refused { entity, reason: reason.into() })));
        let Some((_, me)) = self.player_pos(client) else { return };
        let Some(e) = self.folk_by_id(entity) else { return refuse(self, "There is nobody there.") };
        let player = self.player_actor(client);
        let name = self.names.get(&client).cloned().unwrap_or_default();
        let busy = self.world.query_mut::<&Folk>().into_iter().any(|f| f.talking == Some(client));
        let Ok((t, f)) = self.world.query_one_mut::<(&Transform, &mut Folk)>(e) else { return };
        if t.pos.distance(me) > TALK_RANGE {
            return refuse(self, "Too far away.");
        }
        if busy {
            return refuse(self, "You are already talking to someone.");
        }
        if f.talking.is_some_and(|c| c != client) {
            return refuse(self, "They are talking to someone else.");
        }
        if f.fleeing > 0.0 || f.refusing.contains_key(&client) {
            return refuse(self, "They will not talk to you.");
        }
        f.talking = Some(client);
        f.shift = 0;
        f.goal = None;
        let npc = f.npc;
        // Letters for them are handed over and finished deeds reported first, so their mood reflects it.
        let news = self.quest_meeting(client, NpcId(npc));
        let offers = self.quest_offers(client, NpcId(npc));
        let opinion = self.society.opinion(Actor::Npc(NpcId(npc)), player);
        let memories = self.talks.memories.get(&(npc, name)).cloned().unwrap_or_default();
        self.talks.pending.insert((client, entity), npc);
        self.outbox.push((client, ServerMsg::Talk(TalkEvent::Opened { entity, npc, opinion, memories, offers, news })));
    }

    pub(crate) fn said(&mut self, client: ClientId, entity: u64, acts: Vec<TalkAct>) {
        let player = self.player_actor(client);
        let Some((pe, me)) = self.player_pos(client) else { return };
        let Some(e) = self.folk_by_id(entity) else { return };
        let Ok(f) = self.world.query_one_mut::<&mut Folk>(e) else { return };
        if f.talking != Some(client) {
            return;
        }
        let npc = NpcId(f.npc);
        let mut delta = 0i16;
        for a in &acts {
            if let TalkAct::Opinion(n) = a {
                delta += n.clamp(&-5, &5).abs() as i16 * n.signum() as i16 * 2;
            }
        }
        let delta = (f.shift + delta).clamp(-MAX_SHIFT, MAX_SHIFT) - f.shift;
        f.shift += delta;
        let race = f.race;
        let mut close = false;
        let mut attack = false;
        for a in &acts {
            match a {
                TalkAct::End => close = true,
                TalkAct::Refuse => {
                    f.refusing.insert(client, 120.0);
                    close = true;
                }
                TalkAct::Flee => {
                    f.fleeing = 10.0;
                    f.flee_from = me;
                    f.refusing.insert(client, 90.0);
                    close = true;
                }
                TalkAct::Attack => attack = true,
                TalkAct::Opinion(_) => {}
            }
        }
        if close {
            f.talking = None;
        }
        if delta != 0 {
            self.society.affect(Actor::Npc(npc), player, delta);
            let opinion = self.society.opinion(Actor::Npc(npc), player);
            self.outbox.push((client, ServerMsg::Talk(TalkEvent::Opinion { entity, opinion })));
        }
        // Only someone who already has it in for the player can be talked into a fight.
        if attack && self.society.opinion(Actor::Npc(npc), player) <= -25 {
            let Ok(t) = self.world.get::<&Transform>(e).map(|t| (t.pos, t.rot)) else { return };
            let _ = self.world.despawn(e);
            let yaw = { let f = t.1 * glam::Vec3::Z; f.x.atan2(f.z) };
            let spawn = Spawn { person: Some(npc.0), ..Spawn::new(CreatureKind::Fighter(race, net::Class::Warrior), t.0, yaw) };
            let mut c = Creature::new(spawn);
            c.target = Some(pe);
            c.awake = true;
            let ce = self.spawn_entity(EntityKind::Creature(spawn.kind), t.0, t.1);
            let _ = self.world.insert_one(ce, c);
            close = true;
        }
        if close {
            self.outbox.push((client, ServerMsg::Talk(TalkEvent::Closed { entity })));
        }
    }

    pub(crate) fn talk_end(&mut self, client: ClientId, entity: u64, memory: Option<String>) {
        if let Some(e) = self.folk_by_id(entity)
            && let Ok(f) = self.world.query_one_mut::<&mut Folk>(e)
            && f.talking == Some(client)
        {
            f.talking = None;
        }
        let Some(memory) = memory else { return };
        let Some(npc) = self.talks.pending.remove(&(client, entity)) else { return };
        let memory: String = memory.trim().chars().take(300).collect();
        if memory.is_empty() {
            return;
        }
        let name = self.names.get(&client).cloned().unwrap_or_default();
        let list = self.talks.memories.entry((npc, name)).or_default();
        list.push(memory);
        if list.len() > MEMORIES {
            list.remove(0);
        }
    }

    pub(crate) fn step_folk(&mut self, dt: f32) {
        let players: Vec<(ClientId, DVec3, bool)> = self.world.query_mut::<(&Transform, &Fighter)>().into_iter().map(|(t, f)| (f.client, t.pos, f.dead.is_some())).collect();
        let map = self.map.clone();
        let colliders = self.colliders.clone();
        let rng = &mut self.rng;
        let mut closed = Vec::new();
        for (id, t, f) in self.world.query_mut::<(&NetId, &mut Transform, &mut Folk)>() {
            f.refusing.retain(|_, s| {
                *s -= dt;
                *s > 0.0
            });
            if let Some(c) = f.talking {
                match players.iter().find(|p| p.0 == c) {
                    Some(p) if !p.2 && p.1.distance(t.pos) < LEAVE_RANGE => {
                        f.moving = false;
                        f.yaw = crate::ai::turn_toward(f.yaw, p.1 - t.pos, 5.0 * dt);
                        t.rot = Quat::from_rotation_y(f.yaw);
                        continue;
                    }
                    _ => {
                        f.talking = None;
                        closed.push((c, id.0));
                    }
                }
            }
            if !players.iter().any(|p| p.1.distance(t.pos) < ACTIVE_RANGE) {
                f.moving = false;
                continue;
            }
            let speed;
            if f.fleeing > 0.0 {
                f.fleeing -= dt;
                let away = (t.pos - f.flee_from).with_y(0.0).normalize_or(DVec3::X);
                f.goal = Some(t.pos + away * 3.0);
                speed = RUN;
            } else {
                speed = WALK;
                if f.goal.is_none() {
                    f.wait -= dt;
                    if f.wait <= 0.0 {
                        let next: Vec<usize> = f.links.iter().filter_map(|&(a, b)| if a == f.at { Some(b) } else if b == f.at { Some(a) } else { None }).collect();
                        if !next.is_empty() && rng.chance(0.45) {
                            f.at = *rng.pick(&next);
                            f.goal = Some(f.anchors[f.at]);
                        } else {
                            let a = f.anchors[f.at];
                            let g = DVec3::new(a.x + rng.range(-2.5, 2.5) as f64, 0.0, a.z + rng.range(-2.5, 2.5) as f64);
                            f.goal = Some(g.with_y(map.height_at(g.x, g.z) as f64));
                        }
                        f.wait = rng.range(4.0, 14.0);
                    }
                }
            }
            f.moving = false;
            if let Some(g) = f.goal {
                let to = (g - t.pos).with_y(0.0);
                if to.length() < 0.3 {
                    f.goal = None;
                } else {
                    let step = to.normalize() * (speed * dt as f64).min(to.length());
                    let next = t.pos + step;
                    if colliders.trace(&map, t.pos + DVec3::Y, next + DVec3::Y + step.normalize_or_zero() * 0.4, 0.2).is_some() {
                        f.goal = None;
                        if f.fleeing <= 0.0 {
                            f.goal = Some(f.anchors[f.at]);
                        }
                    } else {
                        t.pos = next.with_y(map.height_at(next.x, next.z) as f64);
                        f.yaw = crate::ai::turn_toward(f.yaw, to, 6.0 * dt);
                        f.moving = true;
                    }
                }
            }
            t.rot = Quat::from_rotation_y(f.yaw);
        }
        for (c, entity) in closed {
            self.outbox.push((c, ServerMsg::Talk(TalkEvent::Closed { entity })));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use net::{ClientMsg, ClientTransport, PROTOCOL_VERSION, ServerTransport};
    use worldgen::WorldConfig;

    use super::*;

    fn talk_events(sim: &mut Sim) -> Vec<TalkEvent> {
        sim.client_messages().into_iter().filter_map(|(_, m)| if let ServerMsg::Talk(t) = m { Some(t) } else { None }).collect()
    }

    #[test]
    fn talking_changes_opinion_and_is_remembered() {
        let map = Arc::new(worldgen::generate(WorldConfig { seed: 3, size: 4096.0, ..Default::default() }, &|_, _| {}));
        let mut sim = Sim::new(Default::default(), map);
        let (mut server, mut client) = net::local::pair();
        let pump = |sim: &mut Sim, server: &mut net::local::LocalServer| {
            for ev in server.poll() {
                sim.handle(ev, server);
            }
        };
        client.send(ClientMsg::Hello { version: PROTOCOL_VERSION, name: "tester".into(), character: Default::default() });
        pump(&mut sim, &mut server);
        let people: Vec<_> = sim.snapshot_near(false).entities.into_iter().filter(|e| matches!(e.kind, EntityKind::Person(_))).collect();
        assert!(people.len() >= 8, "only {} people in town", people.len());
        let p = people[0];
        client.send(ClientMsg::PlayerState { pos: p.pos + DVec3::new(1.5, 0.0, 0.0), yaw: 0.0, pitch: 0.0, roll: 0.0, sprint: false, crouch: false, view_tick: 0.0 });
        client.send(ClientMsg::Talk { entity: p.id });
        pump(&mut sim, &mut server);
        let Some(TalkEvent::Opened { opinion, memories, .. }) = talk_events(&mut sim).pop() else { panic!("not opened") };
        assert!(memories.is_empty());
        client.send(ClientMsg::Said { entity: p.id, acts: vec![TalkAct::Opinion(5), TalkAct::Opinion(5), TalkAct::Opinion(5), TalkAct::Opinion(5)] });
        pump(&mut sim, &mut server);
        let Some(TalkEvent::Opinion { opinion: after, .. }) = talk_events(&mut sim).pop() else { panic!("no opinion change") };
        assert_eq!(after, (opinion + MAX_SHIFT).min(100), "opinion moved more than one conversation allows");
        client.send(ClientMsg::TalkEnd { entity: p.id, memory: Some("The tester was very kind.".into()) });
        client.send(ClientMsg::Talk { entity: p.id });
        pump(&mut sim, &mut server);
        let Some(TalkEvent::Opened { memories, .. }) = talk_events(&mut sim).pop() else { panic!("not opened again") };
        assert_eq!(memories, vec!["The tester was very kind.".to_string()]);
        client.send(ClientMsg::Said { entity: p.id, acts: vec![TalkAct::Refuse] });
        client.send(ClientMsg::Talk { entity: p.id });
        pump(&mut sim, &mut server);
        assert!(matches!(talk_events(&mut sim).last(), Some(TalkEvent::Refused { .. })));
        for _ in 0..60 {
            sim.step();
        }
    }
}
