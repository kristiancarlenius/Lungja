//! Questlines: every organization and faction has a run of chapters for the player, one after another. Finishing
//! a chapter (reporting back to whoever gave it) opens the next, offered by the same person in the same
//! conversation; finishing the last makes the player one of the group's high ranks.
//!
//! A line is a list of wants (carry word, steal the enemy's orders, clear a camp, recover a relic, fight a battle,
//! a champion's deed) chosen from what the group is after. Each chapter's target is chosen when it is offered, from
//! the world as it is then, so a camp someone else cleared is never asked for; a want that cannot be met now is
//! skipped. Chapter stories carry on from the last deed.

use glam::DVec2;
use net::{ClientId, GameEvent, QuestStage, ServerMsg};
use serde::{Deserialize, Serialize};
use worldgen::rng::Rng;
use worldgen::Tier;
use worldgen::society::data::OrgKind;
use worldgen::society::{Actor, Bond, CampId, CampKind, Event, EventKind, FactionId, GoalKind, Home, NpcId, QuestGiver, Target};

use crate::ai::Group;
use crate::quest::{DELVE_REACH, Mend, Quest, Task, WAR_LEVEL, camp_group, cap, delve_why, is_old_place, trouble};
use crate::world::Sim;

/// How far a line reaches for its targets from the giver's town, in meters.
const REACH: f64 = 3500.0;

/// A player's place along one questline.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct LineState {
    /// The next chapter to offer.
    pub next: u8,
    /// What the player did in the last chapter, to open the next one's story.
    pub last: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Want {
    /// Carry the group's summons or a sealed letter to one of its people.
    Word,
    /// Steal the enemy's written orders from their camp.
    Plans,
    /// Recover an old map from a crypt or a cult's lair.
    Lore,
    Clear(Prey),
    /// A relic from a Seraph ruin.
    Relic,
    /// A charter for the group, to the realm's ruler.
    Charter,
    /// Fight in the faction's war (a champion's deed when there is none).
    War,
    /// The worst thing near the group's home.
    Champion,
    /// Clear an old place: a crypt, a necromancer's tower, a Seraph ruin, a dungeon.
    Delve,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Prey {
    /// The camp the group is sworn against.
    Target,
    Bandits,
    Beasts,
    Dead,
    Cult,
    Orcs,
    Goblins,
    Any,
}

pub(crate) struct Line {
    pub key: String,
    pub name: String,
    pub giver: QuestGiver,
    wants: Vec<Want>,
    target: Option<CampId>,
    /// The rank the player earns: "Magister".
    pub rank: String,
    /// Whose line it is: "the Grey Tower".
    pub of: String,
}

impl Line {
    pub fn len(&self) -> usize {
        self.wants.len()
    }

    /// How many chapters delve an old place.
    #[cfg(test)]
    pub fn delves(&self) -> usize {
        self.wants.iter().filter(|w| **w == Want::Delve).count()
    }
}

/// Somewhere to clear.
#[derive(Clone)]
struct Lair {
    group: Group,
    name: String,
    pos: DVec2,
    tier: Tier,
    camp: Option<CampId>,
    prey: Prey,
    /// An old place, for delving.
    old: bool,
}

fn prey_of(kind: CampKind) -> Prey {
    match kind {
        CampKind::BanditHideout | CampKind::RoamingGang => Prey::Bandits,
        CampKind::Crypt | CampKind::NecromancerTower => Prey::Dead,
        CampKind::CultLair | CampKind::Demon => Prey::Cult,
        _ => Prey::Beasts,
    }
}

impl Sim {
    /// The questline behind a key ("org:3", "faction:1"). Its name, length (2 to 6 chapters for organizations,
    /// always 5 for factions) and chapters come from the world's seed, so each world's lines differ; about half
    /// the chapters delve an old place, and each line ends on its theme's finale.
    pub(crate) fn line_def(&self, key: &str) -> Option<Line> {
        use Want::*;
        let s = &self.society;
        let mut h = key.bytes().fold(0xCBF2_9CE4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01B3)) ^ self.map.cfg.seed;
        // Scramble it well: lines with similar keys must not get similar dice.
        h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        let mut rng = Rng::new(h ^ (h >> 31));
        if let Some(id) = key.strip_prefix("org:").and_then(|v| v.parse::<u32>().ok()) {
            let o = s.orgs.get(id as usize)?;
            if o.hidden || o.kind == OrgKind::Cult {
                return None;
            }
            let target = match o.goal.target {
                Some(Target::Camp(c)) => Some(c),
                _ => None,
            };
            let t = target.map_or_else(String::new, |c| s.camp(c).name.clone());
            let (names, opener, pool, finale): (Vec<String>, Want, Vec<Want>, Want) = match (o.goal.kind, target) {
                (GoalKind::Destroy, Some(_)) => (
                    vec![format!("The Fall of {t}"), format!("Ashes of {t}"), format!("The Reckoning at {t}")],
                    Word,
                    vec![Plans, Clear(Prey::Bandits), Word, Champion],
                    Clear(Prey::Target),
                ),
                (GoalKind::Relic, Some(_)) => (
                    vec![format!("The Relic of {t}"), "What the Seraphine Left".into(), "The Long Search".into()],
                    Lore,
                    vec![Word, Clear(Prey::Cult), Lore],
                    Relic,
                ),
                _ => match o.kind {
                    OrgKind::Trade | OrgKind::Labor => (vec!["The Open Road".into(), "Coin and Caravan".into(), "The Merchants' War".into()], Word, vec![Clear(Prey::Bandits), Plans, Word], Charter),
                    OrgKind::Martial | OrgKind::Law => {
                        (vec!["Steel and Oath".into(), "The Watch on the Walls".into(), "Blood and Iron".into()], Clear(Prey::Bandits), vec![Clear(Prey::Goblins), Clear(Prey::Orcs), Clear(Prey::Beasts)], Champion)
                    }
                    OrgKind::Criminal => (vec!["Debts in the Dark".into(), "The Quiet Knife".into(), "Honour Among Thieves".into()], Word, vec![Plans, Clear(Prey::Bandits)], Champion),
                    _ => (vec!["Against the Dark".into(), "The Lantern Road".into(), "The Old Places".into()], Word, vec![Lore, Clear(Prey::Dead), Clear(Prey::Cult)], Champion),
                },
            };
            let len = rng.int(2, 6) as usize;
            let wants = sequence(&mut rng, len, opener, &pool, finale);
            let ranks = &o.template().ranks;
            let rank = o.rank_name(ranks.len().saturating_sub(2) as u8).to_string();
            let name = rng.pick(&names).clone();
            return Some(Line { key: key.to_string(), name, giver: QuestGiver::Org(o.id), wants, target, rank, of: o.name.clone() });
        }
        if let Some(id) = key.strip_prefix("faction:").and_then(|v| v.parse::<u32>().ok()) {
            let f = s.factions.get(id as usize)?;
            let names = [format!("In the Service of {}", f.name), format!("Oath to {}", f.name), format!("For {}", f.name)];
            let wants = sequence(&mut rng, 5, Clear(Prey::Any), &[Word, Clear(Prey::Orcs), Clear(Prey::Goblins), Champion], War);
            let rank = rng.pick(&["Champion", "Sworn Blade", "Knight"]).to_string();
            return Some(Line { key: key.to_string(), name: rng.pick(&names).clone(), giver: QuestGiver::Faction(f.id), wants, target: None, rank, of: f.name.clone() });
        }
        None
    }

    /// "The Fall of Grimtooth · part 2 of 4".
    pub(crate) fn line_label(&self, line: &Option<(String, u8)>) -> Option<String> {
        let (key, n) = line.as_ref()?;
        let l = self.line_def(key)?;
        Some(format!("{} · part {} of {}", l.name, n + 1, l.len()))
    }

    /// The lines this person can give chapters of: their organizations', and their faction's if they command.
    fn lines_of(&self, npc: NpcId) -> Vec<String> {
        let s = &self.society;
        let n = s.npc(npc);
        let mut keys: Vec<String> = n.orgs.iter().map(|m| format!("org:{}", m.org.0)).collect();
        if let Some(f) = n.faction {
            let leads = s.faction(f).ruler == Some(npc) || matches!(n.home, Home::Site(h) if s.site(h).leader == Some(npc));
            let soldier = n.orgs.iter().any(|m| matches!(s.org(m.org).kind, OrgKind::Martial | OrgKind::Law));
            if leads || soldier {
                keys.push(format!("faction:{}", f.0));
            }
        }
        keys
    }

    /// The next chapter of a questline this person can give, if the player is not in the middle of one.
    pub(crate) fn line_offer(&mut self, name: &str, npc: NpcId, player: Actor, level: u32) -> Option<Quest> {
        for key in self.lines_of(npc) {
            let Some(line) = self.line_def(&key) else { continue };
            let book = self.quests.books.entry(name.to_string()).or_default();
            let state = book.lines.get(&key).cloned().unwrap_or_default();
            if state.next as usize >= line.len() || book.quests.iter().any(|q| q.stage != QuestStage::Done && q.line.as_ref().is_some_and(|l| l.0 == key)) {
                continue;
            }
            let taken: Vec<String> = book.quests.iter().map(|q| q.key.clone()).collect();
            let actor = match line.giver {
                QuestGiver::Org(o) => Actor::Org(o),
                QuestGiver::Faction(f) => Actor::Faction(f),
                QuestGiver::Npc(n) => Actor::Npc(n),
            };
            if self.society.opinion(actor, player) < -24 {
                continue;
            }
            for n in state.next..line.len() as u8 {
                if let Some(mut q) = self.chapter(&line, n, npc, level, &state.last, &taken) {
                    q.line = Some((key.clone(), n));
                    if n as usize + 1 == line.len() {
                        q.story += &format!(" It is the last thing {} will ask of you.", line.of);
                    }
                    return Some(q);
                }
            }
        }
        None
    }

    fn lairs(&mut self) -> Vec<Lair> {
        let counts = self.group_counts();
        let live = |g: Group| counts.get(&g).copied().unwrap_or(0) > 0;
        let flat = |p: glam::DVec3| DVec2::new(p.x, p.z);
        let mut out: Vec<Lair> = self
            .society
            .camps
            .iter()
            .filter(|c| c.hostile && live(camp_group(c)))
            .map(|c| Lair { group: camp_group(c), name: c.name.clone(), pos: c.pos, tier: c.tier, camp: Some(c.id), prey: prey_of(c.kind), old: is_old_place(c.kind) })
            .collect();
        for (k, w) in self.map.warcamps.iter().enumerate() {
            let g = Group::Warcamp(k as u32);
            if live(g) {
                out.push(Lair { group: g, name: w.name.clone(), pos: flat(w.center), tier: Tier::Veteran, camp: None, prey: Prey::Orcs, old: false });
            }
        }
        for (k, c) in self.map.coves.iter().enumerate() {
            let g = Group::Cove(k as u32);
            if live(g) {
                out.push(Lair { group: g, name: c.name.clone(), pos: flat(c.center), tier: Tier::Skilled, camp: None, prey: Prey::Goblins, old: false });
            }
        }
        out
    }

    /// Someone spawned in town to carry word to.
    fn recipient(&mut self, line: &Line, npc: NpcId) -> Option<NpcId> {
        let folk = self.folk_positions();
        let s = &self.society;
        let here = |n: &NpcId| *n != npc && folk.contains_key(&n.0) && s.npc(*n).alive;
        match line.giver {
            QuestGiver::Org(o) => s.org(o).members.iter().filter(|(n, _)| here(n)).max_by_key(|(n, rank)| (*rank, std::cmp::Reverse(n.0))).map(|(n, _)| *n),
            QuestGiver::Faction(f) => {
                let allies: Vec<FactionId> = s.relations.with_bond(Actor::Faction(f), Bond::Ally).filter_map(|a| if let Actor::Faction(x) = a { Some(x) } else { None }).collect();
                let ally = allies.iter().filter_map(|a| s.faction(*a).ruler).find(here);
                ally.or_else(|| s.faction(f).ruler.filter(here))
                    .or_else(|| s.faction(f).sites.iter().filter_map(|x| s.site(*x).leader).find(here))
                    .or_else(|| s.orgs.iter().filter(|o| o.faction == f && !o.hidden).filter_map(|o| o.leader).find(here))
                    // Failing those, someone of standing in one of the realm's own orders.
                    .or_else(|| {
                        s.orgs.iter().filter(|o| o.faction == f && !o.hidden).flat_map(|o| o.members.iter()).filter(|(n, rank)| *rank >= 1 && here(n)).max_by_key(|(n, rank)| (*rank, std::cmp::Reverse(n.0))).map(|(n, _)| *n)
                    })
            }
            QuestGiver::Npc(_) => None,
        }
    }

    /// One chapter of a line, with targets chosen from the world as it is now.
    #[allow(clippy::too_many_arguments)]
    fn chapter(&mut self, line: &Line, n: u8, npc: NpcId, level: u32, last: &str, taken: &[String]) -> Option<Quest> {
        let home = match self.society.npc(npc).home {
            Home::Site(h) => h,
            Home::Camp(_) => return None,
        };
        let site_pos = self.society.site(home).pos;
        let site_name = self.society.site(home).name.clone();
        let given = self.society.npc(npc).given.clone();
        let lead = if n == 0 { format!("{} could use someone like you.", cap(&line.of)) } else { format!("{last} Now {given} has more for you.") };
        let key = |what: &str| format!("line:{}:{n}:{what}", line.key);
        let mut lairs: Vec<Lair> = self.lairs().into_iter().filter(|l| l.pos.distance(site_pos) < if l.old { DELVE_REACH } else { REACH } && !taken.contains(&format!("clear:{:?}", l.group))).collect();
        lairs.sort_by(|a, b| a.pos.distance(site_pos).total_cmp(&b.pos.distance(site_pos)));
        let want = line.wants[n as usize];
        let target_lair = line.target.and_then(|c| lairs.iter().find(|l| l.camp == Some(c)).cloned());
        match want {
            Want::Word | Want::Charter => {
                let to = if want == Want::Charter {
                    let s = &self.society;
                    let f = s.npc(npc).faction?;
                    let folk = self.folk_positions();
                    let s = &self.society;
                    let ok = |x: &NpcId| *x != npc && folk.contains_key(&x.0);
                    s.faction(f).ruler.filter(ok).or_else(|| s.site(home).leader.filter(ok))?
                } else {
                    self.recipient(line, npc)?
                };
                let s = &self.society;
                let other = s.npc(to);
                let (title, what, story) = match (want, line.giver) {
                    (Want::Charter, _) => ("The Charter".to_string(), "the charter", format!("{lead} {} wants its rights written down and sealed by the realm. Carry the charter to {}.", line.of, other.display_name())),
                    (_, QuestGiver::Faction(_)) => ("A Sealed Letter".to_string(), "a sealed letter", format!("{lead} {given} has a sealed letter for {}, and trusts no common courier with it.", other.display_name())),
                    _ => {
                        let rank = match line.giver {
                            QuestGiver::Org(o) => s.org(o).members.iter().find(|m| m.0 == to).map_or("member", |m| s.org(o).rank_name(m.1)),
                            _ => "member",
                        };
                        ("The Summons".to_string(), "the summons", format!("{lead} {} is gathering its people. Carry {given}'s summons to {}, {rank}.", line.of, other.display_name()))
                    }
                };
                let mut q = self.quest(
                    net::QuestKind::Deliver,
                    key("word"),
                    npc,
                    line.giver,
                    title,
                    story,
                    Tier::Common,
                    Task::Deliver { to, mend: Mend::News },
                    format!("{{player}} carried {what} of {} to {}.", line.of, other.display_name()),
                    format!("The traveller has brought you {what} from {} of {}.", given, line.of),
                );
                q.xp = 180;
                Some(q)
            }
            Want::Plans | Want::Lore => {
                let lair = if want == Want::Plans {
                    target_lair.clone().or_else(|| lairs.iter().find(|l| matches!(l.prey, Prey::Bandits | Prey::Cult) && l.camp.is_some()).cloned())
                } else {
                    lairs.iter().find(|l| matches!(l.prey, Prey::Dead | Prey::Cult) && l.camp.is_some()).cloned().or_else(|| lairs.iter().find(|l| l.camp.is_some()).cloned())
                }?;
                let camp = self.society.camp(lair.camp?);
                let leader = camp.leader.filter(|l| self.society.npc(*l).alive).map(|l| self.society.npc(l).display_name());
                let (item, title, story) = if want == Want::Plans {
                    let item = leader.as_ref().map_or_else(|| "the raiders' orders".to_string(), |l| format!("{l}'s orders"));
                    let story = format!("{lead} Before {} moves against {}, it must know what they are planning. The orders are kept at {}; bring them back.", line.of, lair.name, lair.name);
                    (item, "Their Orders".to_string(), story)
                } else {
                    let story = format!("{lead} An old map of the ruins, drawn before the Seraphine left, is said to lie in {}. {} needs it.", lair.name, cap(&line.of));
                    ("an old map of the ruins".to_string(), "The Old Map".to_string(), story)
                };
                let task = Task::Fetch { item: item.clone(), group: lair.group, place: lair.name.clone(), pos: lair.pos, chest: None };
                Some(self.quest(
                    net::QuestKind::Retrieve,
                    key("fetch"),
                    npc,
                    line.giver,
                    title,
                    story,
                    lair.tier,
                    task,
                    format!("{{player}} took {item} from {} for {}.", lair.name, line.of),
                    format!("The traveller has brought you {item} from {}.", lair.name),
                ))
            }
            Want::Relic => {
                let s = &self.society;
                let ruin = line
                    .target
                    .filter(|c| s.camp(*c).kind == CampKind::SeraphRuin)
                    .map(|c| s.camp(c))
                    .or_else(|| s.camps.iter().filter(|c| c.kind == CampKind::SeraphRuin && c.pos.distance(site_pos) < REACH).min_by(|a, b| a.pos.distance(site_pos).total_cmp(&b.pos.distance(site_pos))))?;
                let item = format!("the relic of {}", ruin.name);
                let story = format!("{lead} With the map, the way into {} is known at last. Bring {} the relic, past whatever the Seraphine left to guard it.", ruin.name, line.of);
                let task = Task::Fetch { item: item.clone(), group: camp_group(ruin), place: ruin.name.clone(), pos: ruin.pos, chest: None };
                Some(self.quest(
                    net::QuestKind::Retrieve,
                    key("relic"),
                    npc,
                    line.giver,
                    "The Relic".into(),
                    story,
                    ruin.tier.max(Tier::Veteran),
                    task,
                    format!("{{player}} recovered {item} for {}.", line.of),
                    format!("The traveller has brought you {item}."),
                ))
            }
            Want::Clear(prey) => {
                let lair = match prey {
                    Prey::Target => target_lair,
                    Prey::Any => lairs.first().cloned(),
                    p => lairs.iter().find(|l| l.prey == p).cloned(),
                }?;
                let why = match lair.camp {
                    Some(c) => trouble(&self.society, self.society.camp(c), &site_name),
                    None => format!("{} sends raiders against {} and its roads.", lair.name, site_name),
                };
                Some(self.clear_chapter(line, npc, &lair, lair.name.clone(), format!("{lead} {why} {} wants it cleared.", cap(&line.of))))
            }
            Want::War => {
                let s = &self.society;
                let f = match line.giver {
                    QuestGiver::Faction(f) => f,
                    _ => s.npc(npc).faction?,
                };
                let enemy = s.relations.with_bond(Actor::Faction(f), Bond::War).find_map(|a| if let Actor::Faction(x) = a { Some(x) } else { None });
                if let Some(theirs) = enemy.filter(|_| level >= WAR_LEVEL)
                    && let Some((field, name)) = self.battlefield(f, theirs)
                {
                    let (na, nb) = (s.faction(f).name.clone(), s.faction(theirs).name.clone());
                    let story = format!("{lead} {na} is at war with {nb}, and the armies meet at {name}. Stand in the line with our soldiers.");
                    let task = Task::Battle { ours: f, theirs, field, name: name.clone(), spawned: false, left: 0, total: 0 };
                    return Some(self.quest(
                        net::QuestKind::War,
                        key("war"),
                        npc,
                        line.giver,
                        format!("The Battle of {name}"),
                        story,
                        Tier::Expert,
                        task,
                        format!("{{player}} fought for {na} against {nb} at {name}, and the field was won."),
                        format!("The traveller fought for {na} at {name}, and the battle was won."),
                    ));
                }
                self.champion(line, npc, &lairs, &lead, &site_name)
            }
            Want::Champion => self.champion(line, npc, &lairs, &lead, &site_name),
            Want::Delve => {
                // One of the nearest few old places, chosen by the line and chapter so lines differ.
                let old: Vec<&Lair> = lairs.iter().filter(|l| l.old).take(3).collect();
                if old.is_empty() {
                    return None;
                }
                let pick = line.key.bytes().fold(n as usize, |h, b| h.wrapping_mul(31).wrapping_add(b as usize)) % old.len();
                let lair = old[pick].clone();
                let camp = self.society.camp(lair.camp?);
                let why = delve_why(camp, &site_name);
                let story = format!("{lead} {why} {} wants it cleared to the last room.", cap(&line.of));
                Some(self.clear_chapter(line, npc, &lair, format!("Into {}", lair.name), story))
            }
        }
    }

    /// The worst thing near home, for a line's last deed.
    fn champion(&self, line: &Line, npc: NpcId, lairs: &[Lair], lead: &str, site: &str) -> Option<Quest> {
        // The most dangerous; of equals, the nearest (the list is nearest first).
        let worst = lairs.iter().map(|l| l.tier).max()?;
        let lair = lairs.iter().find(|l| l.tier == worst)?;
        let why = match lair.camp {
            Some(c) => trouble(&self.society, self.society.camp(c), site),
            None => format!("{} is the greatest danger to {site}.", lair.name),
        };
        let story = format!("{lead} {why} Whoever ends it will be named {} of {}.", line.rank, line.of);
        Some(self.clear_chapter(line, npc, lair, format!("The Champion's Deed: {}", lair.name), story))
    }

    fn clear_chapter(&self, line: &Line, npc: NpcId, lair: &Lair, title: String, story: String) -> Quest {
        let g = lair.group;
        let deed = if lair.tier >= Tier::Expert {
            format!("{{player}} went to {} and slew what dwelt there, for {}.", lair.name, line.of)
        } else {
            format!("{{player}} cleared {} for {}.", lair.name, line.of)
        };
        let task = Task::Clear { group: g, place: lair.name.clone(), pos: lair.pos, left: 0, total: 0 };
        self.quest(net::QuestKind::Slay, format!("clear:{g:?}"), npc, line.giver, title, story, lair.tier, task, deed, format!("The traveller has cleared {} for {}.", lair.name, line.of))
    }

    /// A chapter is done: the line moves on, and when it is finished the player takes a rank in the group.
    pub(crate) fn line_step(&mut self, client: ClientId, key: &str, n: u8, deed: &str) {
        let Some(line) = self.line_def(key) else { return };
        let name = self.player_name(client);
        let player = self.player_actor(client);
        let book = self.quests.books.entry(name.clone()).or_default();
        let state = book.lines.entry(key.to_string()).or_default();
        state.next = state.next.max(n + 1);
        state.last = cap(&deed.replace("{player}", "you"));
        if (state.next as usize) < line.len() {
            return;
        }
        let title = format!("{} of {}", line.rank, line.of);
        book.titles.push(title.clone());
        let text = format!("{name} was named {title}.");
        book.story.push(text.clone());
        let actor = match line.giver {
            QuestGiver::Org(o) => Actor::Org(o),
            QuestGiver::Faction(f) => Actor::Faction(f),
            QuestGiver::Npc(n) => Actor::Npc(n),
        };
        self.society.affect(actor, player, 30);
        self.society.chronicle.push(Event::new(0, EventKind::Deed, vec![player, actor], text));
        self.outbox.push((client, ServerMsg::Event(GameEvent::Quest { title: line.name.clone(), news: format!("Questline complete: you are now {title}.") })));
    }
}

/// `len` chapters: about half of them delve an old place, the rest open with the theme's opener, end with its
/// finale and draw from its pool between.
fn sequence(rng: &mut Rng, len: usize, opener: Want, pool: &[Want], finale: Want) -> Vec<Want> {
    let delves = ((len as f32 * 0.5 + rng.range(-0.5, 0.5)).round() as usize).clamp(1, len - 1);
    let plain = len - delves;
    let mut out: Vec<Want> = match plain {
        1 => vec![finale],
        n => {
            let mut v = vec![opener];
            for _ in 0..n - 2 {
                let options: Vec<Want> = pool.iter().copied().filter(|w| v.last() != Some(w)).collect();
                v.push(*rng.pick(if options.is_empty() { pool } else { &options }));
            }
            v.push(finale);
            v
        }
    };
    for _ in 0..delves {
        // Anywhere before the finale.
        let at = rng.below(out.len());
        out.insert(at, Want::Delve);
    }
    out
}
