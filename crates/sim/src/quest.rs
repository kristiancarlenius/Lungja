//! Quests: what the world's people ask of the player, grown out of who they are. A letter goes to a sister in
//! another town, raiders who struck a town are hunted down, a guild wants a Seraph relic it has sought for years,
//! a kingdom at war calls on those who stand with it. Finishing one changes the world: opinions ripple through
//! families, factions and guilds, camps fall silent, wars turn, and each deed joins the world's chronicle as the
//! player's own story.
//!
//! Four kinds, see `net::QuestKind`: retrieve, slay (a foe, a camp, a stronghold, a crypt), deliver, and war,
//! which only comes late, from a faction at war that counts the player as one of its own.

use std::collections::HashMap;

use glam::{DVec2, DVec3};
use hecs::Entity;
use serde::{Deserialize, Serialize};
use net::{Class, ClientId, CreatureKind, GameEvent, QuestInfo, QuestKind, QuestStage, ServerMsg};
use worldgen::Tier;
use worldgen::rng::Rng;
use worldgen::society::data::{OrgKind, Value};
use worldgen::society::{Actor, Bond, Camp, CampId, CampKind, Event, EventKind, FactionId, GoalKind, Home, NpcId, QuestGiver, Sex, SiteId, Society, Target, history};

use crate::ai::{Creature, Group, Spawn};
use crate::combat::Fighter;
use crate::folk::{Folk, net_race};
use crate::items::{self, ItemId};
use crate::world::{Sim, Transform};

/// Level from which factions at war call on the player: war quests are late game.
pub const WAR_LEVEL: u32 = 8;
/// How much a faction must like the player before it counts them as one of its own.
pub const ALIGNED: i16 = 15;
/// How far a camp may be from a town and still trouble it.
const NEAR: f64 = 1500.0;
/// Seconds between the factions weighing whether to go to war.
const POLITICS: f32 = 300.0;
/// A battle starts when the player comes this close to the field.
const BATTLE_RANGE: f64 = 160.0;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) enum Task {
    Clear { group: Group, place: String, pos: DVec2, left: u32, total: u32 },
    Fetch { item: String, group: Group, place: String, pos: DVec2, chest: Option<u64> },
    Deliver { to: NpcId, mend: Mend },
    Battle { ours: FactionId, theirs: FactionId, field: DVec2, name: String, spawned: bool, left: u32, total: u32 },
}

/// What a letter is for, which decides what it changes between the two.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Mend {
    News,
    Peace,
    Debt,
    Secret,
    Forgive,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Quest {
    pub id: u32,
    pub kind: QuestKind,
    /// The same deed is only ever offered once per player.
    pub key: String,
    /// Who asked, and who hears the outcome.
    pub contact: NpcId,
    /// On whose behalf: the contact themselves, their organization or their faction.
    pub giver: QuestGiver,
    pub title: String,
    pub story: String,
    pub tier: Tier,
    pub xp: u32,
    pub item: Option<ItemId>,
    pub task: Task,
    pub stage: QuestStage,
    /// What the chronicle will say once it is done, with `{player}` for the player's name.
    pub deed: String,
    /// What the contact will be told when it is done, for the dialog model.
    pub news: String,
    /// How likely a person is to bring this up rather than their other concerns.
    pub weight: f32,
    /// The questline it is a chapter of (its key) and which chapter, from 0.
    #[serde(default)]
    pub line: Option<(String, u8)>,
}

/// One player's quests, by name.
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Book {
    pub quests: Vec<Quest>,
    /// Offered in the current conversation.
    #[serde(skip)]
    pub offered: Vec<Quest>,
    /// The player's deeds, as the chronicle tells them.
    pub story: Vec<String>,
    /// How far the player is along each questline, by its key.
    pub lines: HashMap<String, crate::questline::LineState>,
    /// Ranks earned by finishing questlines: "Magister of the Grey Tower".
    pub titles: Vec<String>,
}

#[derive(Default)]
pub(crate) struct Quests {
    pub books: HashMap<String, Book>,
    pub next: u32,
    /// Battles won per war, (our faction, theirs).
    pub battles: HashMap<(u32, u32), u32>,
    politics: f32,
    refresh: f32,
}

pub(crate) fn pronouns(sex: Sex) -> (&'static str, &'static str, &'static str) {
    match sex {
        Sex::Male => ("he", "his", "him"),
        Sex::Female => ("she", "her", "her"),
    }
}

pub(crate) fn cap(s: &str) -> String {
    worldgen::society::lore::capitalize(s)
}

pub(crate) fn xp_for(tier: Tier) -> u32 {
    [80, 160, 300, 550, 1000][tier as usize]
}

/// "son", "sister", "old master": who `other` is to the giver, from the giver's side of the bond.
fn kin_word(bond: Bond, other: Sex) -> &'static str {
    let m = other == Sex::Male;
    match bond {
        Bond::Parent => if m { "son" } else { "daughter" },
        Bond::Child => if m { "father" } else { "mother" },
        Bond::Sibling => if m { "brother" } else { "sister" },
        Bond::Spouse => if m { "husband" } else { "wife" },
        Bond::Lover => "beloved",
        Bond::Mentor => "apprentice",
        Bond::Student => "old master",
        _ => "friend",
    }
}

/// Something worth getting back, by what the person cares about and does: what follows "Mira's".
fn keepsake(s: &Society, id: NpcId, rng: &mut Rng) -> &'static str {
    let n = s.npc(id);
    let v = n.personality.values;
    let options: &[&'static str] = match n.occupation.as_str() {
        "smith" | "runesmith" => &["grandfather's hammer", "masterwork blade"],
        "priest" | "priestess" | "acolyte" => &["silver chalice", "book of old prayers"],
        "merchant" | "trader" => &["strongbox", "ledger of debts"],
        "scholar" | "sage" | "scribe" => &["star charts", "life's notes"],
        _ if v.contains(&Value::Family) => &["mother's ring", "family sword"],
        _ if v.contains(&Value::Faith) => &["holy relic", "prayer book"],
        _ if v.contains(&Value::Wealth) => &["savings", "purse of gold"],
        _ => &["father's sword", "wedding ring", "silver locket"],
    };
    rng.pick(options)
}

/// Crypts, necromancers' towers and Seraph ruins: the old places that are delved and cleared.
pub(crate) fn is_old_place(kind: CampKind) -> bool {
    matches!(kind, CampKind::Crypt | CampKind::NecromancerTower | CampKind::SeraphRuin)
}

/// How often a person's request (and their duty) is to delve an old place, when they have one to ask about.
const DELVE_COIN: f32 = 0.4;

/// How far people look for old places to send the player into.
pub(crate) const DELVE_REACH: f64 = 3500.0;

/// Why an old place should be cleared, as the town sees it.
pub(crate) fn delve_why(c: &Camp, site: &str) -> String {
    match c.kind {
        CampKind::SeraphRuin => format!("Guardians the Seraphine left behind still walk {} and turn back everyone who comes; nobody from {site} has seen what lies inside.", c.name),
        CampKind::NecromancerTower => format!("Lights burn at night in {}, and the graves around {site} have been dug up from below.", c.name),
        _ => format!("{} has woken: the dead walk its halls and come up at night toward {site}.", c.name),
    }
}

pub(crate) fn camp_group(c: &Camp) -> Group {
    match c.dungeon {
        Some(d) => Group::Dungeon(d as u32),
        None => Group::Camp(c.id.0),
    }
}

/// "The wolves of Greyfang Den hunt the roads around Oakvale."
pub(crate) fn trouble(s: &Society, c: &Camp, site: &str) -> String {
    let leader = c.leader.filter(|l| s.npc(*l).alive).map(|l| s.npc(l).display_name());
    match c.kind {
        CampKind::BanditHideout | CampKind::RoamingGang => match leader {
            Some(l) => format!("Bandits under {l} hide at {} and rob the roads to {site}.", c.name),
            None => format!("Bandits hide at {} and rob the roads to {site}.", c.name),
        },
        CampKind::BeastDen(_) => format!("The beasts of {} prey on travellers and flocks around {site}.", c.name),
        CampKind::TrollCamp => format!("Young trolls have made a camp at {} and grow bolder every season.", c.name),
        CampKind::TrollLair => format!("A troll has made its lair at {}, too close to {site}.", c.name),
        CampKind::TrollKing => format!("The troll king at {} eyes {site} as his own.", c.name),
        CampKind::DragonLair(_) => format!("The dragon at {} has burned farms within sight of {site}.", c.name),
        CampKind::CultLair => match leader {
            Some(l) => format!("{l} gathers cultists at {}, and children have gone missing from {site}.", c.name),
            None => format!("Cultists gather at {}, and children have gone missing from {site}.", c.name),
        },
        CampKind::NecromancerTower | CampKind::Crypt => format!("The dead do not rest at {}, and they wander toward {site} at night.", c.name),
        CampKind::Demon => match leader {
            Some(l) => format!("{l}, one of Zeverar's hellborn, waits at {}. Nobody from {site} who went there came back.", c.name),
            None => format!("Something from the old war waits at {}.", c.name),
        },
        CampKind::HunterCabin | CampKind::SeraphRuin => format!("Something is wrong at {}.", c.name),
    }
}

impl Sim {
    pub(crate) fn player_name(&self, client: ClientId) -> String {
        self.names.get(&client).cloned().unwrap_or_default()
    }

    pub(crate) fn client_named(&self, name: &str) -> Option<ClientId> {
        self.names.iter().find(|(_, n)| n.as_str() == name).map(|(c, _)| *c)
    }

    pub(crate) fn folk_positions(&mut self) -> HashMap<u32, DVec2> {
        self.world.query_mut::<(&Folk, &Transform)>().into_iter().map(|(f, t)| (f.npc, DVec2::new(t.pos.x, t.pos.z))).collect()
    }

    /// Living, hostile creatures in each group.
    pub(crate) fn group_counts(&mut self) -> HashMap<Group, u32> {
        let mut out = HashMap::new();
        for c in self.world.query_mut::<&Creature>() {
            if let Some(g) = c.spawn.group
                && c.dead.is_none()
                && !c.spawn.ally
            {
                *out.entry(g).or_insert(0) += 1;
            }
        }
        out
    }

    pub(crate) fn who(&self, id: NpcId) -> String {
        let n = self.society.npc(id);
        match n.home {
            Home::Site(h) => format!("{}, {} in {}", n.display_name(), n.occupation, self.society.site(h).name),
            Home::Camp(c) => format!("{} of {}", n.display_name(), self.society.camp(c).name),
        }
    }

    pub(crate) fn reward_item(&self, tier: Tier, id: u32) -> Option<ItemId> {
        let tier = tier.max(Tier::Skilled);
        let pool: Vec<ItemId> = items::ITEMS.iter().enumerate().filter(|(_, d)| d.tier == tier && !d.natural() && (d.skill.is_some() || d.armor().is_some())).map(|(k, _)| k as ItemId).collect();
        if pool.is_empty() { None } else { Some(pool[(id as usize * 7 + 3) % pool.len()]) }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn quest(&self, kind: QuestKind, key: String, contact: NpcId, giver: QuestGiver, title: String, story: String, tier: Tier, task: Task, deed: String, news: String) -> Quest {
        let xp = match kind {
            QuestKind::Deliver => 0,
            QuestKind::War => 900,
            _ => xp_for(tier),
        };
        Quest { id: 0, kind, key, contact, giver, title, story, tier, xp, item: None, task, stage: QuestStage::Offered, deed, news, weight: 1.0, line: None }
    }

    /// The quests this person could give the player right now: what they want themselves first, then what their
    /// organization or faction wants of a capable stranger.
    fn candidates(&mut self, npc: NpcId, player: Actor, level: u32) -> (Vec<Quest>, Vec<Quest>) {
        let folk = self.folk_positions();
        let alive = self.group_counts();
        let s = &self.society;
        let n = s.npc(npc);
        let Home::Site(home) = n.home else { return Default::default() };
        let site = s.site(home);
        let me = Actor::Npc(npc);
        let (he, his, him) = pronouns(n.sex);
        let given = n.given.clone();
        let mut rng = Rng::new(self.map.cfg.seed ^ (npc.0 as u64).wrapping_mul(0x9E37_79B9));
        let mut mine: Vec<Quest> = Vec::new();
        let mut duty: Vec<Quest> = Vec::new();
        let live = |g: Group| alive.get(&g).copied().unwrap_or(0);
        let near_camps: Vec<&Camp> = {
            let mut v: Vec<&Camp> = s.camps.iter().filter(|c| c.hostile && c.pos.distance(site.pos) < NEAR && live(camp_group(c)) > 0).collect();
            v.sort_by(|a, b| a.pos.distance(site.pos).total_cmp(&b.pos.distance(site.pos)));
            v
        };

        // Raids on this town: the raiders hunted down, or what they took brought back.
        let mut raided: Vec<CampId> = Vec::new();
        for e in s.chronicle.iter().rev().filter(|e| e.kind == EventKind::Raid && e.site == Some(home)) {
            let Some(c) = e.camp.map(|c| s.camp(c)) else { continue };
            // The latest raid by each camp is the one people talk about.
            if !c.hostile || live(camp_group(c)) == 0 || raided.contains(&c.id) {
                continue;
            }
            raided.push(c.id);
            let when = history::when(e.year);
            let wants_back = n.personality.values.iter().any(|v| matches!(v, Value::Family | Value::Wealth | Value::Tradition)) || rng.chance(0.4);
            if wants_back {
                let thing = keepsake(s, npc, &mut rng);
                let item = format!("{given}'s {thing}");
                let keeper = c.leader.filter(|l| s.npc(*l).alive).map_or_else(|| "the raiders".to_string(), |l| s.npc(l).display_name());
                let story = format!("Raiders from {} attacked {} {when}. They carried off {item}, and {keeper} keeps their spoils at {}.", c.name, site.name, c.name);
                let task = Task::Fetch { item: item.clone(), group: camp_group(c), place: c.name.clone(), pos: c.pos, chest: None };
                mine.push(self.quest(
                    QuestKind::Retrieve,
                    format!("fetch:{}:{}", npc.0, c.id.0),
                    npc,
                    QuestGiver::Npc(npc),
                    cap(&item),
                    story,
                    c.tier,
                    task,
                    format!("{{player}} took back {item} from the raiders of {}.", c.name),
                    format!("The traveller has brought back your {thing} from {}.", c.name),
                ));
                mine.last_mut().unwrap().weight = 3.0;
            } else {
                let story = format!("Raiders from {} attacked {} {when}. {given} wants them gone before they come again.", c.name, site.name);
                mine.push(self.slay(npc, QuestGiver::Npc(npc), c, &live, format!("The Raiders of {}", c.name), story));
                mine.last_mut().unwrap().weight = 3.0;
            }
        }

        // Revenge on someone who now lives in a camp.
        if n.goal.kind == GoalKind::Revenge
            && let Some(Target::Actor(Actor::Npc(t))) = n.goal.target
            && let Home::Camp(cid) = s.npc(t).home
            && s.npc(t).alive
        {
            let c = s.camp(cid);
            if c.hostile && live(camp_group(c)) > 0 {
                let story = format!("{given} has sworn revenge on {}, who now hides at {}. {} cannot do it alone.", s.npc(t).display_name(), c.name, cap(he));
                mine.push(self.slay(npc, QuestGiver::Npc(npc), c, &live, format!("Revenge on {}", s.npc(t).given), story));
                mine.last_mut().unwrap().weight = 4.0;
            }
        }

        // Letters: an offer of peace between feuding families, a debt paid, a word to a secret lover, an apology
        // to an estranged relative, news for family and friends in another town.
        let married = s.relations.with_bond(me, Bond::Spouse).next().is_some();
        let mut ties: Vec<(NpcId, Vec<Bond>, i16)> = s
            .relations
            .outgoing(me)
            .filter_map(|(t, r)| if let Actor::Npc(t) = t { Some((t, r.bonds.clone(), r.opinion)) } else { None })
            .filter(|(t, _, _)| *t != npc && folk.contains_key(&t.0) && s.npc(*t).alive)
            .collect();
        ties.sort_by_key(|t| t.0);
        for (t, bonds, op) in ties {
            let other = s.npc(t);
            let Home::Site(th) = other.home else { continue };
            let there = s.site(th).name.clone();
            let away = th != home;
            let theirs = s.relations.opinion(Actor::Npc(t), me);
            let (o_he, _, o_him) = pronouns(other.sex);
            let kin = bonds.iter().copied().find(|b| b.is_family() || matches!(b, Bond::Mentor | Bond::Student));
            let name = other.display_name();
            let letter = if bonds.contains(&Bond::Feud) && n.personality.big5.agreeableness > -0.3 {
                Some((
                    Mend::Peace,
                    format!("The {} and the {} have hated each other for as long as anyone in {} remembers. {given} is tired of it, and has written {name} an offer of peace. {} cannot bring it {}self without starting a fight.", n.family, other.family, site.name, cap(he), him),
                    "An Offer of Peace".to_string(),
                    format!("{{player}} carried an offer of peace from {} to {name}, between the {} and the {} families.", n.display_name(), n.family, other.family),
                    format!("The traveller has brought you an offer of peace from {} {}. Your families have long been enemies; decide for yourself what you make of it.", given, n.family),
                ))
            } else if bonds.contains(&Bond::Debtor) {
                Some((
                    Mend::Debt,
                    format!("{given} owes {name} money, and has finally scraped together the payment. {} would rather not face {o_him} {}self.", cap(he), him),
                    format!("{given}'s Debt"),
                    format!("{{player}} paid {}'s debt to {name}.", n.display_name()),
                    format!("The traveller has brought you {given}'s payment of what {he} owed you."),
                ))
            } else if bonds.contains(&Bond::Lover) && married {
                Some((
                    Mend::Secret,
                    format!("{given} is married, but {his} heart belongs to {name}{}. {} asks you to carry a letter, and to tell no one.", if away { format!(" in {there}") } else { String::new() }, cap(he)),
                    format!("A Secret Letter for {}", other.given),
                    format!("{{player}} carried a secret letter from {} to {name}.", n.display_name()),
                    format!("The traveller has brought you a secret letter from {given}, your lover. Keep your voice down."),
                ))
            } else if let Some(k) = kin.filter(|_| op < 0 || theirs < 0) {
                let word = kin_word(k, other.sex);
                Some((
                    Mend::Forgive,
                    format!("{given} and {his} {word} {name} have not spoken since a bitter quarrel. {} has written to ask forgiveness, but is afraid {o_he} will not open the door.", cap(he)),
                    format!("Words for {}", other.given),
                    format!("{{player}} carried a letter of apology from {} to {} {word}, {name}.", n.display_name(), his),
                    format!("The traveller has brought you a letter from your {} {given}, who asks your forgiveness.", kin_word(k.inverse(), n.sex)),
                ))
            } else if let Some(k) = kin.or(bonds.iter().copied().find(|b| matches!(b, Bond::Friend | Bond::Lover))).filter(|_| away) {
                let word = kin_word(k, other.sex);
                Some((
                    Mend::News,
                    format!("{given} has not seen {his} {word} {name} since {o_he} went to live in {there}. {} has written {o_him} a letter.", cap(he)),
                    format!("A Letter for {}", other.given),
                    format!("{{player}} carried a letter from {} in {} to {name} in {there}.", n.display_name(), site.name),
                    format!("The traveller has brought you a letter from your {} {given}.", kin_word(k.inverse(), n.sex)),
                ))
            } else {
                None
            };
            if let Some((mend, story, title, deed, news)) = letter {
                let mut q = self.quest(QuestKind::Deliver, format!("deliver:{}:{}", npc.0, t.0), npc, QuestGiver::Npc(npc), title, story, Tier::Common, Task::Deliver { to: t, mend }, deed, news);
                q.xp = (60.0 + site.pos.distance(s.site(th).pos) / 30.0).min(260.0) as u32;
                q.weight = if mend == Mend::News { 2.0 } else { 3.0 };
                mine.push(q);
                break;
            }
        }

        // A relic of the Seraphine, for fame or knowledge.
        if matches!(n.goal.kind, GoalKind::Knowledge | GoalKind::Fame | GoalKind::Wealth)
            && rng.chance(0.2)
            && let Some(c) = s.camps.iter().filter(|c| c.kind == CampKind::SeraphRuin && c.pos.distance(site.pos) < NEAR * 1.5).min_by(|a, b| a.pos.distance(site.pos).total_cmp(&b.pos.distance(site.pos)))
        {
            let why = match n.goal.kind {
                GoalKind::Knowledge => "to learn what the Seraphine knew".to_string(),
                GoalKind::Fame => format!("to make {his} name"),
                _ => "to sell it for a fortune".to_string(),
            };
            let story = format!("{given} wants a relic of the Seraphine from the ruins of {}, {why}. The Seraphine left guardians behind.", c.name);
            let task = Task::Fetch { item: "a Seraph relic".into(), group: camp_group(c), place: c.name.clone(), pos: c.pos, chest: None };
            mine.push(self.quest(
                QuestKind::Retrieve,
                format!("relic:{}:{}", npc.0, c.id.0),
                npc,
                QuestGiver::Npc(npc),
                format!("A Relic from {}", c.name),
                story,
                c.tier,
                task,
                format!("{{player}} brought {} a relic from the ruins of {}.", n.display_name(), c.name),
                format!("The traveller has brought you the relic from {}.", c.name),
            ));
        }

        // Whatever troubles the town most, by what this person fears or hates.
        if let Some(c) = near_camps.iter().find(|c| !is_old_place(c.kind) && c.kind != CampKind::HunterCabin).filter(|_| rng.chance(0.3)) {
            let story = format!("{} {given} asks you to put an end to it.", trouble(s, c, &site.name));
            mine.push(self.slay(npc, QuestGiver::Npc(npc), c, &live, format!("Trouble at {}", c.name), story));
        }

        // An old place to delve: for the gods, for knowledge, for glory, or for a grandfather who never came back.
        let mut old: Vec<&Camp> = s.camps.iter().filter(|c| c.hostile && is_old_place(c.kind) && c.pos.distance(site.pos) < DELVE_REACH && live(camp_group(c)) > 0).collect();
        old.sort_by(|a, b| a.pos.distance(site.pos).total_cmp(&b.pos.distance(site.pos)));
        old.truncate(3);
        if !old.is_empty() {
            let c = old[rng.below(old.len())];
            let v = n.personality.values;
            let reason = if v.contains(&Value::Faith) {
                format!("{given} prays every night that the dead there are put to rest.")
            } else if v.contains(&Value::Knowledge) {
                format!("{given} would give a great deal to know what is down there.")
            } else if v.contains(&Value::Family) {
                format!("{given}'s grandfather went into {} and never came back.", c.name)
            } else if v.contains(&Value::Glory) {
                format!("{given} says whoever clears it will be sung about for a hundred years.")
            } else {
                format!("{given} wants it done with.")
            };
            let story = format!("{} {reason}", delve_why(c, &site.name));
            let mut q = self.slay(npc, QuestGiver::Npc(npc), c, &live, format!("Into {}", c.name), story);
            q.weight = 2.0;
            mine.push(q);
        }

        // A dragon's or troll's hoard holds what a family lost long ago.
        if n.personality.values.iter().any(|v| matches!(v, Value::Glory | Value::Tradition | Value::Family))
            && rng.chance(0.2)
            && let Some(c) = s.camps.iter().find(|c| c.goal.is_some_and(|g| g.kind == GoalKind::Hoard) && c.hostile && c.pos.distance(site.pos) < NEAR * 1.5)
        {
            let item = format!("the {} family sword", n.family);
            let story = format!("The {} family sword was lost when {}'s grandfather went up against {}. It lies there still, in the hoard. {given} wants it home.", n.family, given, c.name);
            let task = Task::Fetch { item: item.clone(), group: camp_group(c), place: c.name.clone(), pos: c.pos, chest: None };
            mine.push(self.quest(
                QuestKind::Retrieve,
                format!("hoard:{}:{}", npc.0, c.id.0),
                npc,
                QuestGiver::Npc(npc),
                format!("The {} Sword", n.family),
                story,
                c.tier.max(Tier::Veteran),
                task,
                format!("{{player}} took {item} back from the hoard of {}.", c.name),
                format!("The traveller has brought {item} home from {}.", c.name),
            ));
        }

        // Duty: the faction's wars, for those it counts as its own.
        let fid = n.faction;
        let commands = fid.is_some_and(|f| s.faction(f).ruler == Some(npc)) || site.leader == Some(npc) || n.orgs.iter().any(|m| matches!(s.org(m.org).kind, OrgKind::Martial | OrgKind::Law));
        if let Some(f) = fid
            && commands
            && level >= WAR_LEVEL
            && s.opinion(Actor::Faction(f), player) >= ALIGNED
        {
            for e in s.relations.with_bond(Actor::Faction(f), Bond::War) {
                let Actor::Faction(theirs) = e else { continue };
                let won = self.quests.battles.get(&(f.0, theirs.0)).copied().unwrap_or(0);
                if let Some((field, name)) = self.battlefield(f, theirs) {
                    let (fa, fb) = (s.faction(f), s.faction(theirs));
                    let ruler = fa.ruler.map_or_else(|| fa.name.clone(), |r| s.npc(r).display_name());
                    let story = format!(
                        "{} is at war with {}. {ruler} calls on all who stand with {} to meet the enemy at {name}. Their army is camped there; ours will hold the line until you come.",
                        fa.name, fb.name, fa.name
                    );
                    let task = Task::Battle { ours: f, theirs, field, name: name.clone(), spawned: false, left: 0, total: 0 };
                    duty.push(self.quest(
                        QuestKind::War,
                        format!("battle:{}:{}:{won}", f.0, theirs.0),
                        npc,
                        QuestGiver::Faction(f),
                        format!("The Battle of {name}"),
                        story,
                        Tier::Expert,
                        task,
                        format!("{{player}} fought for {} against {} at {name}, and the field was won.", fa.name, fb.name),
                        format!("The traveller fought for {} at {name}, and the battle was won.", fa.name),
                    ));
                }
            }
        }

        // Duty: what their organizations want.
        for m in &n.orgs {
            let o = s.org(m.org);
            if o.hidden || o.kind == OrgKind::Cult {
                continue;
            }
            let giver = QuestGiver::Org(o.id);
            match (o.goal.kind, o.goal.target) {
                (GoalKind::Destroy, Some(Target::Camp(c))) if s.camp(c).hostile && live(camp_group(s.camp(c))) > 0 => {
                    let c = s.camp(c);
                    let story = format!("{} has sworn to destroy {}. {}", o.name, c.name, trouble(s, c, &site.name));
                    duty.push(self.slay(npc, giver, c, &live, format!("{} Must Fall", c.name), story));
                }
                (GoalKind::Relic, Some(Target::Camp(c))) => {
                    let c = s.camp(c);
                    let since = s.chronicle.iter().find(|e| e.kind == EventKind::Discovery && e.involves(Actor::Org(o.id))).map_or_else(String::new, |e| format!(" since {}", history::when(e.year)));
                    let story = format!("{} has sought the relics of {}{since}. Its people have tried and failed; the Seraphine's guardians still keep the ruin.", o.name, c.name);
                    let task = Task::Fetch { item: "the relic of the Seraphine".into(), group: camp_group(c), place: c.name.clone(), pos: c.pos, chest: None };
                    duty.push(self.quest(
                        QuestKind::Retrieve,
                        format!("orgrelic:{}", o.id.0),
                        npc,
                        giver,
                        format!("The Relic of {}", c.name),
                        story,
                        c.tier.max(Tier::Veteran),
                        task,
                        format!("{{player}} recovered the relic of {} for {}.", c.name, o.name),
                        format!("The traveller has recovered the relic of {} for {}.", c.name, o.name),
                    ));
                }
                _ => {}
            }
            // Soldiers and lawmen want the orcs and goblins gone, the faithful the undead and the cults.
            if matches!(o.kind, OrgKind::Martial | OrgKind::Law) {
                let flat = |p: DVec3| DVec2::new(p.x, p.z);
                let near_warcamp = self.map.warcamps.iter().enumerate().map(|(k, w)| (Group::Warcamp(k as u32), flat(w.center), w.name.clone())).chain(self.map.coves.iter().enumerate().map(|(k, c)| (Group::Cove(k as u32), flat(c.center), c.name.clone())));
                if let Some((g, pos, name)) = near_warcamp.filter(|(g, p, _)| p.distance(site.pos) < NEAR * 1.4 && live(*g) > 0).min_by(|a, b| a.1.distance(site.pos).total_cmp(&b.1.distance(site.pos))) {
                    let (what, tier) = if matches!(g, Group::Warcamp(_)) { ("orc stronghold", Tier::Veteran) } else { ("goblin cove", Tier::Skilled) };
                    let story = format!("The {what} of {name} sends raiders against {} and its roads. {} will pay well to see it emptied.", site.name, o.name);
                    duty.push(self.quest(
                        QuestKind::Slay,
                        format!("clear:{g:?}"),
                        npc,
                        giver,
                        format!("Clear {name}"),
                        story,
                        tier,
                        Task::Clear { group: g, place: name.clone(), pos, left: live(g), total: live(g) },
                        format!("{{player}} cleared the {what} of {name} for {}.", o.name),
                        format!("The traveller has emptied the {what} of {name}."),
                    ));
                }
            }
            if matches!(o.kind, OrgKind::Faith | OrgKind::Arcane | OrgKind::Nature | OrgKind::Martial | OrgKind::Law) {
                let mut old: Vec<&Camp> = s.camps.iter().filter(|c| c.hostile && is_old_place(c.kind) && c.pos.distance(site.pos) < DELVE_REACH && live(camp_group(c)) > 0).collect();
                old.sort_by(|a, b| a.pos.distance(site.pos).total_cmp(&b.pos.distance(site.pos)));
                if let Some(c) = old.get((o.id.0 as usize + npc.0 as usize) % old.len().clamp(1, 3)) {
                    let story = format!("{} {} wants it cleared, and will remember who did it.", delve_why(c, &site.name), o.name);
                    duty.push(self.slay(npc, giver, c, &live, format!("Into {}", c.name), story));
                }
            }
            if o.kind == OrgKind::Faith
                && let Some(c) = near_camps.iter().find(|c| matches!(c.kind, CampKind::CultLair | CampKind::Crypt | CampKind::NecromancerTower))
            {
                let story = format!("{} {} asks for it to be cleansed.", trouble(s, c, &site.name), o.name);
                duty.push(self.slay(npc, giver, c, &live, format!("Cleanse {}", c.name), story));
            }
            // Traders send word to their people in another town.
            if matches!(o.kind, OrgKind::Trade | OrgKind::Labor | OrgKind::Arcane)
                && let Some(&(t, _)) = o.members.iter().filter(|(t, _)| *t != npc && folk.contains_key(&t.0) && matches!(s.npc(*t).home, Home::Site(h) if h != home)).min_by_key(|(t, rank)| (std::cmp::Reverse(*rank), t.0))
            {
                let other = s.npc(t);
                let Home::Site(th) = other.home else { continue };
                let there = &s.site(th).name;
                let what = match o.kind {
                    OrgKind::Trade => "the season's ledgers",
                    OrgKind::Arcane => "a sealed letter of findings",
                    _ => "a list of work and wages",
                };
                let story = format!("{} must send {what} to {}, {} of {} in {there}.", o.name, other.display_name(), o.rank_name(o.members.iter().find(|m| m.0 == t).map_or(0, |m| m.1)), o.name);
                let mut q = self.quest(
                    QuestKind::Deliver,
                    format!("orgletter:{}:{}", o.id.0, t.0),
                    npc,
                    giver,
                    format!("Word for {there}"),
                    story,
                    Tier::Common,
                    Task::Deliver { to: t, mend: Mend::News },
                    format!("{{player}} carried {what} for {} to {there}.", o.name),
                    format!("The traveller has brought you {what} from {} in {}.", n.display_name(), site.name),
                );
                q.xp = (40.0 + site.pos.distance(s.site(th).pos) / 30.0).min(260.0) as u32;
                duty.push(q);
            }
        }

        // Duty: rulers and town leaders write to their allies, and want the enemy's hirelings gone.
        if let Some(f) = fid.filter(|f| s.faction(*f).ruler == Some(npc) || site.leader == Some(npc)) {
            let fa = s.faction(f);
            for a in s.relations.with_bond(Actor::Faction(f), Bond::Ally) {
                let Actor::Faction(af) = a else { continue };
                let other = s.faction(af);
                let envoy = other.ruler.filter(|r| folk.contains_key(&r.0)).or_else(|| s.site(other.seat).leader.filter(|r| folk.contains_key(&r.0)));
                if let Some(t) = envoy {
                    let o = s.npc(t);
                    let Home::Site(th) = o.home else { continue };
                    let story = format!("{} and {} are allies. {given} has a sealed letter for {} in {}, and trusts no common courier with it.", fa.name, other.name, o.display_name(), s.site(th).name);
                    let mut q = self.quest(
                        QuestKind::Deliver,
                        format!("envoy:{}:{}", f.0, af.0),
                        npc,
                        QuestGiver::Faction(f),
                        format!("A Sealed Letter for {}", other.name),
                        story,
                        Tier::Common,
                        Task::Deliver { to: t, mend: Mend::News },
                        format!("{{player}} carried a sealed letter from {} to {}.", fa.name, other.name),
                        format!("The traveller has brought you a sealed letter from {} of {}.", n.display_name(), fa.name),
                    );
                    q.xp = 220;
                    duty.push(q);
                    break;
                }
            }
            for c in near_camps.iter().filter(|c| matches!(c.patron, Some(Actor::Faction(p)) if p != f)) {
                let Some(Actor::Faction(p)) = c.patron else { continue };
                let story = format!("{} {} pays them in secret. {given} wants them gone, and {} to know it.", trouble(s, c, &site.name), s.faction(p).name, s.faction(p).name);
                duty.push(self.slay(npc, QuestGiver::Faction(f), c, &live, format!("{}'s Hirelings", s.faction(p).name), story));
            }
        }
        let _ = him;
        (mine, duty)
    }

    pub(crate) fn slay(&self, npc: NpcId, giver: QuestGiver, c: &Camp, live: &dyn Fn(Group) -> u32, title: String, story: String) -> Quest {
        let g = camp_group(c);
        let single = c.tier >= Tier::Expert;
        let deed = match (single, giver) {
            (true, _) => format!("{{player}} slew the {} of {}.", c.kind.name(), c.name),
            (false, QuestGiver::Org(o)) => format!("{{player}} cleared {} for {}.", c.name, self.society.org(o).name),
            (false, QuestGiver::Faction(f)) => format!("{{player}} cleared {} for {}.", c.name, self.society.faction(f).name),
            (false, QuestGiver::Npc(_)) => format!("{{player}} cleared {} at the request of {}.", c.name, self.society.npc(npc).display_name()),
        };
        self.quest(
            QuestKind::Slay,
            format!("clear:{g:?}"),
            npc,
            giver,
            title,
            story,
            c.tier,
            Task::Clear { group: g, place: c.name.clone(), pos: c.pos, left: live(g), total: live(g) },
            deed,
            format!("The traveller has dealt with {} as you asked.", c.name),
        )
    }

    /// Where two factions' armies meet: dry, open ground between their nearest towns.
    pub(crate) fn battlefield(&self, ours: FactionId, theirs: FactionId) -> Option<(DVec2, String)> {
        let s = &self.society;
        let mut best: Option<(f64, SiteId, SiteId)> = None;
        for a in &s.faction(ours).sites {
            for b in &s.faction(theirs).sites {
                let d = s.site(*a).pos.distance(s.site(*b).pos);
                if best.is_none_or(|x| d < x.0) {
                    best = Some((d, *a, *b));
                }
            }
        }
        let (_, a, b) = best?;
        let (pa, pb) = (s.site(a).pos, s.site(b).pos);
        let side = (pb - pa).perp().normalize_or_zero();
        let towns = |p: DVec2| self.map.settlements.iter().any(|t| t.center.distance(p) < t.radius + 60.0);
        for t in [0.5, 0.42, 0.58, 0.35, 0.65, 0.28] {
            for off in [0.0, 60.0, -60.0, 140.0, -140.0] {
                let p = pa.lerp(pb, t) + side * off;
                if self.map.in_bounds(p.x, p.y) && self.map.water_at(p.x, p.y).is_none() && !towns(p) && self.map.height_at(p.x, p.y) > 0.5 {
                    let name = match s.atlas.region_at(p) {
                        Some(r) => s.regions[r.index()].name.clone(),
                        None => format!("{} Fields", s.site(a).name),
                    };
                    return Some((p, name));
                }
            }
        }
        None
    }

    pub(crate) fn info(&self, q: &Quest, folk: &HashMap<u32, DVec2>) -> QuestInfo {
        let s = &self.society;
        let at = |p: DVec2| Some([p.x, p.y]);
        let (objective, target) = match (q.stage, &q.task) {
            (QuestStage::Done, _) => ("Done.".to_string(), None),
            (QuestStage::Return, _) => (format!("Return to {}", self.who(q.contact)), folk.get(&q.contact.0).and_then(|p| at(*p))),
            (_, Task::Clear { place, pos, left, total, .. }) => {
                let count = if *total > 1 && q.stage == QuestStage::Active { format!(" ({left} of {total} left)") } else { String::new() };
                (format!("Clear {place}{count}"), at(*pos))
            }
            (_, Task::Fetch { item, place, pos, .. }) => (format!("Find {item} at {place}"), at(*pos)),
            (_, Task::Deliver { to, .. }) => (format!("Bring the letter to {}", self.who(*to)), folk.get(&to.0).and_then(|p| at(*p))),
            (_, Task::Battle { name, field, spawned, left, total, .. }) => {
                if *spawned { (format!("Win the battle at {name} ({left} of {total} enemies left)"), at(*field)) } else { (format!("Join the army at {name}"), at(*field)) }
            }
        };
        let behalf = match q.giver {
            QuestGiver::Npc(_) => String::new(),
            QuestGiver::Org(o) => format!(", for {}", s.org(o).name),
            QuestGiver::Faction(f) => format!(", for {}", s.faction(f).name),
        };
        let mut reward = if q.xp > 0 { format!("{} XP", q.xp) } else { String::new() };
        if let Some(d) = q.item.and_then(items::get) {
            reward += &format!("{}{}", if reward.is_empty() { "" } else { ", " }, d.name);
        }
        reward += &format!("{}the good will of {}", if reward.is_empty() { "" } else { ", and " }, s.npc(q.contact).given);
        QuestInfo {
            id: q.id,
            kind: q.kind,
            stage: q.stage,
            title: q.title.clone(),
            giver: format!("{}{behalf}", self.who(q.contact)),
            story: q.story.clone(),
            objective,
            target,
            danger: q.tier as u8,
            reward,
            line: self.line_label(&q.line),
        }
    }

    pub(crate) fn send_journal(&mut self, client: ClientId) {
        let name = self.player_name(client);
        let folk = self.folk_positions();
        let Some(book) = self.quests.books.get(&name) else {
            self.outbox.push((client, ServerMsg::Journal { quests: Vec::new(), story: Vec::new() }));
            return;
        };
        let quests = book.quests.iter().map(|q| self.info(q, &folk)).collect();
        let story = book.story.clone();
        self.outbox.push((client, ServerMsg::Journal { quests, story }));
    }

    pub(crate) fn news(&mut self, client: ClientId, title: &str, news: impl Into<String>) {
        self.outbox.push((client, ServerMsg::Event(GameEvent::Quest { title: title.to_string(), news: news.into() })));
    }

    pub(crate) fn level_of(&self, client: ClientId) -> u32 {
        self.players.get(&client).and_then(|e| self.world.get::<&Fighter>(*e).ok().map(|f| f.level)).unwrap_or(1)
    }

    /// The quests a person offers when the player talks to them. They are kept until the next conversation.
    pub(crate) fn quest_offers(&mut self, client: ClientId, npc: NpcId) -> Vec<QuestInfo> {
        let name = self.player_name(client);
        let player = self.player_actor(client);
        let level = self.level_of(client);
        let book = self.quests.books.entry(name.clone()).or_default();
        book.offered.clear();
        if self.society.opinion(Actor::Npc(npc), player) < -7 {
            return Vec::new();
        }
        let (mine, duty) = self.candidates(npc, player, level);
        // A questline's next chapter is always offered, besides one other duty (a call to war comes first).
        let chapter = self.line_offer(&name, npc, player, level);
        let keys: Vec<String> = self.quests.books.entry(name.clone()).or_default().quests.iter().map(|x| x.key.clone()).collect();
        let taken = |q: &Quest| keys.contains(&q.key);
        // Each person brings up one concern of their own, the same one every time until it is dealt with (or
        // nothing, now and then), and at most one duty.
        // About half of what people ask is to delve an old place (a crypt, a ruin, a dungeon): each slot flips a coin
        // between those and everything else, the same way every time until something is taken.
        let mut picked: Vec<Quest> = Vec::new();
        let open: Vec<Quest> = mine.into_iter().filter(|q| !taken(q)).collect();
        let mut rng = Rng::new(self.map.cfg.seed ^ (npc.0 as u64).wrapping_mul(0x51_7CC1_B727) ^ open.len() as u64);
        let (delves, others): (Vec<Quest>, Vec<Quest>) = open.into_iter().partition(|q| self.is_delve(q));
        // A coin decides which kind this person brings up; if they have nothing of that kind, they ask nothing. It
        // leans a little away from delves, which nearly everyone has to offer, to keep them about half of all quests.
        let pool = if rng.chance(DELVE_COIN) { delves } else { others };
        let mut w: Vec<f32> = pool.iter().map(|q| q.weight).collect();
        w.push(0.6);
        if let Some(k) = rng.weighted(&w).filter(|k| *k < pool.len()) {
            picked.push(pool[k].clone());
        }
        let duty: Vec<Quest> = duty.into_iter().filter(|q| !taken(q) && !picked.iter().any(|p| p.key == q.key) && chapter.as_ref().is_none_or(|c| c.key != q.key)).collect();
        let war = duty.iter().position(|q| q.kind == QuestKind::War);
        let delve = duty.iter().position(|q| self.is_delve(q));
        let other = duty.iter().position(|q| q.kind != QuestKind::War && !self.is_delve(q));
        let pick = war.or(if rng.chance(DELVE_COIN) { delve } else { other });
        if let Some(k) = pick {
            picked.push(duty[k].clone());
        }
        if let Some(q) = chapter.filter(|q| !picked.iter().any(|p| p.key == q.key)) {
            picked.push(q);
        }
        for q in &mut picked {
            self.quests.next += 1;
            q.id = self.quests.next;
            if q.kind != QuestKind::Deliver {
                q.item = self.reward_item(q.tier, q.id);
            }
        }
        let folk = self.folk_positions();
        let infos = picked.iter().map(|q| self.info(q, &folk)).collect();
        self.quests.books.entry(name).or_default().offered = picked;
        infos
    }

    /// When the player talks to someone: letters for them are handed over, and finished deeds are reported.
    /// Returns what happened, for the dialog model.
    pub(crate) fn quest_meeting(&mut self, client: ClientId, npc: NpcId) -> Vec<String> {
        let name = self.player_name(client);
        let Some(book) = self.quests.books.get(&name) else { return Vec::new() };
        let due: Vec<u32> = book
            .quests
            .iter()
            .filter(|q| match (&q.task, q.stage) {
                (Task::Deliver { to, .. }, QuestStage::Active) => *to == npc,
                (_, QuestStage::Return) => q.contact == npc,
                _ => false,
            })
            .map(|q| q.id)
            .collect();
        let mut said = Vec::new();
        for id in due {
            if let Some(news) = self.finish(client, id) {
                said.push(news);
            }
        }
        said
    }

    pub(crate) fn accept_quest(&mut self, client: ClientId, id: u32) {
        let name = self.player_name(client);
        let Some(book) = self.quests.books.get_mut(&name) else { return };
        let Some(k) = book.offered.iter().position(|q| q.id == id) else { return };
        let mut q = book.offered.remove(k);
        if book.quests.iter().any(|x| x.key == q.key) {
            return;
        }
        q.stage = QuestStage::Active;
        let counts = self.group_counts();
        match &mut q.task {
            Task::Clear { group, left, total, .. } => {
                *total = counts.get(group).copied().unwrap_or(0).max(1);
                *left = *total;
            }
            Task::Fetch { group, pos, chest, .. } => {
                let at = self.quest_chest_spot(*group, *pos);
                *pos = DVec2::new(at.x, at.z);
                *chest = Some(self.spawn_quest_chest(at, &name, q.id));
            }
            _ => {}
        }
        let title = q.title.clone();
        self.quests.books.entry(name).or_default().quests.push(q);
        self.news(client, &title, "Quest taken. It is in your journal (J).");
        self.send_journal(client);
    }

    pub(crate) fn abandon_quest(&mut self, client: ClientId, id: u32) {
        let name = self.player_name(client);
        let Some(book) = self.quests.books.get_mut(&name) else { return };
        let Some(k) = book.quests.iter().position(|q| q.id == id && q.stage != QuestStage::Done) else { return };
        let q = book.quests.remove(k);
        match q.task {
            Task::Fetch { chest: Some(c), .. } => self.despawn_net(c),
            Task::Battle { spawned: true, .. } => self.disband(q.id, true),
            _ => {}
        }
        self.news(client, &q.title, "Quest abandoned.");
        self.send_journal(client);
    }

    /// A quest to clear an old place: a crypt, a necromancer's tower, a Seraph ruin or a dungeon.
    pub(crate) fn is_delve(&self, q: &Quest) -> bool {
        match q.task {
            Task::Clear { group: Group::Dungeon(_), .. } => true,
            Task::Clear { group: Group::Camp(c), .. } => self.society.camps.get(c as usize).is_some_and(|c| is_old_place(c.kind)),
            _ => false,
        }
    }

    fn despawn_net(&mut self, id: u64) {
        let e: Option<Entity> = self.world.query_mut::<(Entity, &crate::world::NetId)>().into_iter().find(|(_, n)| n.0 == id).map(|(e, _)| e);
        if let Some(e) = e {
            let _ = self.world.despawn(e);
        }
    }

    /// Sends a battle's soldiers home: all of them, or only the player's side once it is won.
    fn disband(&mut self, quest: u32, all: bool) {
        let gone: Vec<Entity> = self.world.query_mut::<(Entity, &Creature)>().into_iter().filter(|(_, c)| c.spawn.group == Some(Group::Army(quest)) && (all || c.spawn.ally)).map(|(e, _)| e).collect();
        for e in gone {
            let _ = self.world.despawn(e);
        }
    }

    pub(crate) fn quest_chest_spot(&self, g: Group, pos: DVec2) -> DVec3 {
        if let Group::Dungeon(k) = g
            && let Some(d) = self.map.dungeons.get(k as usize)
        {
            let (p, _) = d.chest;
            return d.to_world(p + glam::Vec3::new(1.3, 0.0, 0.0));
        }
        self.ground(pos.x + 1.5, pos.y + 1.0)
    }

    /// The player opened the chest that holds what a quest is after.
    pub(crate) fn quest_chest_opened(&mut self, client: ClientId, id: u32) {
        let name = self.player_name(client);
        let Some(q) = self.quests.books.get_mut(&name).and_then(|b| b.quests.iter_mut().find(|q| q.id == id)) else { return };
        if q.stage != QuestStage::Active {
            return;
        }
        q.stage = QuestStage::Return;
        let (title, item) = (q.title.clone(), match &q.task {
            Task::Fetch { item, .. } => item.clone(),
            _ => String::new(),
        });
        let contact = q.contact;
        let back = self.society.npc(contact).given.clone();
        self.news(client, &title, format!("You found {item}. Bring it to {back}."));
        self.send_journal(client);
    }

    /// A creature of a group died, by anyone's hand.
    pub(crate) fn fallen(&mut self, g: Group, ally: bool) {
        if ally {
            return;
        }
        let mut moved: Vec<(String, u32, String, String)> = Vec::new();
        for (name, book) in &mut self.quests.books {
            for q in book.quests.iter_mut().filter(|q| q.stage == QuestStage::Active) {
                let (left, place) = match &mut q.task {
                    Task::Clear { group, left, place, .. } if *group == g => (left, place.clone()),
                    Task::Battle { left, name, spawned: true, .. } if g == Group::Army(q.id) => (left, name.clone()),
                    _ => continue,
                };
                *left = left.saturating_sub(1);
                if *left == 0 {
                    q.stage = QuestStage::Return;
                    moved.push((name.clone(), q.id, q.title.clone(), place));
                } else {
                    moved.push((name.clone(), q.id, String::new(), String::new()));
                }
            }
        }
        for (name, id, title, place) in moved {
            let Some(client) = self.client_named(&name) else { continue };
            if !title.is_empty() {
                let back = self.quests.books.get(&name).and_then(|b| b.quests.iter().find(|q| q.id == id)).map(|q| self.society.npc(q.contact).given.clone()).unwrap_or_default();
                if let Group::Army(_) = g {
                    self.battle_won(client, id);
                }
                self.news(client, &title, format!("{place} is won. Return to {back}."));
            }
            self.send_journal(client);
        }
        // A camp with nobody left in it is quiet, until others move in.
        if let Group::Camp(c) = g
            && self.group_counts().get(&g).copied().unwrap_or(0) == 0
        {
            let camp = &mut self.society.camps[c as usize];
            if camp.hostile {
                camp.hostile = false;
                let leader = camp.leader;
                let text = format!("{} fell silent this year; none of its people are left.", camp.name);
                if let Some(l) = leader {
                    self.society.npcs[l.index()].alive = false;
                }
                self.society.chronicle.push(Event::new(0, EventKind::Cleared, Vec::new(), text).camp(CampId(c)));
            }
        }
    }

    /// Someone has moved into a camp that was cleared.
    pub(crate) fn camp_returns(&mut self, c: u32) {
        let Some(camp) = self.society.camps.get_mut(c as usize) else { return };
        if camp.hostile {
            return;
        }
        camp.hostile = true;
        let text = format!("{} was taken over again.", camp.name);
        self.society.chronicle.push(Event::new(0, EventKind::Cleared, Vec::new(), text).camp(CampId(c)));
    }

    /// The enemy army is beaten: the war turns, and may end.
    fn battle_won(&mut self, client: ClientId, id: u32) {
        let name = self.player_name(client);
        let Some(q) = self.quests.books.get(&name).and_then(|b| b.quests.iter().find(|q| q.id == id)).cloned() else { return };
        let Task::Battle { ours, theirs, name: field, .. } = q.task else { return };
        self.disband(id, false);
        let player = self.player_actor(client);
        let won = {
            let n = self.quests.battles.entry((ours.0, theirs.0)).or_insert(0);
            *n += 1;
            *n
        };
        self.society.factions[theirs.index()].strength *= 0.8;
        self.society.affect(Actor::Faction(ours), player, 20);
        self.society.affect(Actor::Faction(theirs), player, -30);
        let (a, b) = (Actor::Faction(ours), Actor::Faction(theirs));
        let (na, nb) = (self.society.faction(ours).name.clone(), self.society.faction(theirs).name.clone());
        let text = format!("{na} defeated {nb} at {field} this year; {} fought in the front line.", self.player_name(client));
        self.society.chronicle.push(Event::new(0, EventKind::WarWon, vec![a, b, player], text));
        let (sa, sb) = (self.society.faction(ours).strength, self.society.faction(theirs).strength);
        if won >= 3 || sb < sa * 0.5 {
            self.society.relations.remove_bond(a, b, Bond::War);
            self.society.relations.remove_bond(b, a, Bond::War);
            let text = format!("{nb} sued for peace with {na}.");
            self.society.chronicle.push(Event::new(0, EventKind::Peace, vec![a, b], text.clone()));
            self.tidings(text);
        }
    }

    fn tidings(&mut self, text: String) {
        let clients: Vec<ClientId> = self.players.keys().copied().collect();
        for c in clients {
            self.outbox.push((c, ServerMsg::Event(GameEvent::Tidings { text: text.clone() })));
        }
    }

    /// The quest is done: rewards, opinions, the chronicle. Returns what the contact is told.
    fn finish(&mut self, client: ClientId, id: u32) -> Option<String> {
        let name = self.player_name(client);
        let player = self.player_actor(client);
        let q = self.quests.books.get_mut(&name)?.quests.iter_mut().find(|q| q.id == id)?;
        q.stage = QuestStage::Done;
        let q = q.clone();
        let contact = Actor::Npc(q.contact);
        self.society.affect(contact, player, 20);
        match q.giver {
            QuestGiver::Org(o) => self.society.affect(Actor::Org(o), player, 10),
            QuestGiver::Faction(f) => self.society.affect(Actor::Faction(f), player, 10),
            QuestGiver::Npc(_) => {}
        }
        if let Some(f) = self.society.npc(q.contact).faction {
            self.society.affect(Actor::Faction(f), player, 4);
        }
        match q.task {
            Task::Deliver { to, mend } => {
                let to = Actor::Npc(to);
                self.society.affect(to, player, 12);
                let (warm, cools) = match mend {
                    Mend::Peace => (25, Some(Bond::Feud)),
                    Mend::Debt => (15, Some(Bond::Debtor)),
                    Mend::Forgive => (25, None),
                    Mend::Secret | Mend::News => (10, None),
                };
                self.society.relations.adjust(to, contact, warm);
                self.society.relations.adjust(contact, to, warm);
                // A debt paid is gone; a feud ends once both sides think well enough of each other.
                if let Some(b) = cools
                    && (b == Bond::Debtor || (self.society.relations.opinion(to, contact) > 0 && self.society.relations.opinion(contact, to) > 0))
                {
                    self.society.relations.remove_bond(contact, to, b);
                    self.society.relations.remove_bond(to, contact, b.inverse());
                }
            }
            Task::Clear { group: Group::Camp(c), .. } => {
                if let Some(p) = self.society.camps[c as usize].patron {
                    self.society.affect(p, player, -15);
                }
            }
            _ => {}
        }
        let deed = q.deed.replace("{player}", &name);
        let actors = vec![player, contact];
        self.society.chronicle.push(Event::new(0, EventKind::Deed, actors, deed.clone()));
        if let Some(b) = self.quests.books.get_mut(&name) {
            b.story.push(deed);
        }
        if let Some((key, n)) = &q.line {
            self.line_step(client, key, *n, &q.deed);
        }
        if let Some(&e) = self.players.get(&client) {
            if q.xp > 0 {
                self.reward(e, q.xp);
            }
            if let Some(item) = q.item
                && let Ok(mut f) = self.world.get::<&mut Fighter>(e)
            {
                let ok = !f.owns(item) && crate::pack::stow(&mut f.bag, item);
                drop(f);
                let ev = if ok { GameEvent::Loot { items: vec![item] } } else { GameEvent::PackFull { left: vec![item] } };
                self.outbox.push((client, ServerMsg::Event(ev)));
            }
        }
        self.news(client, &q.title, "Quest complete.");
        self.send_journal(client);
        Some(q.news)
    }

    fn spawn_battle(&mut self, id: u32, ours: FactionId, theirs: FactionId, field: DVec2, level: u32) -> u32 {
        let s = &self.society;
        let (our_race, their_race) = (net_race(s.faction(ours).race), net_race(s.faction(theirs).race));
        let dir = (s.site(s.faction(theirs).seat).pos - s.site(s.faction(ours).seat).pos).normalize_or(DVec2::X);
        let side = dir.perp();
        let tier = (level / 6).min(3) as u8;
        let mut rng = Rng::new(id as u64 * 0x2545_F491 + 17);
        let foes = 8 + tier as u32 * 2;
        let yaw_to = |d: DVec2| (d.x).atan2(d.y) as f32;
        for k in 0..foes {
            let p = field + dir * (18.0 + rng.range(0.0, 8.0) as f64) + side * ((k as f64 - foes as f64 / 2.0) * 3.2);
            let class = *rng.pick(&[Class::Warrior, Class::Warrior, Class::Assassin, Class::Mage]);
            let spawn = Spawn { tier, group: Some(Group::Army(id)), ..Spawn::new(CreatureKind::Fighter(their_race, class), self.ground(p.x, p.y), yaw_to(-dir)) };
            self.spawn_creature(spawn);
        }
        for k in 0..6 {
            let p = field - dir * (12.0 + rng.range(0.0, 5.0) as f64) + side * ((k as f64 - 2.5) * 3.5);
            let class = *rng.pick(&[Class::Warrior, Class::Warrior, Class::Assassin]);
            let spawn = Spawn { tier, group: Some(Group::Army(id)), ally: true, ..Spawn::new(CreatureKind::Fighter(our_race, class), self.ground(p.x, p.y), yaw_to(dir)) };
            self.spawn_creature(spawn);
        }
        foes
    }

    pub(crate) fn step_quests(&mut self, dt: f32) {
        // Battles begin when the player reaches the field.
        let mut start: Vec<(String, u32, FactionId, FactionId, DVec2)> = Vec::new();
        for (name, book) in &self.quests.books {
            for q in &book.quests {
                if let (QuestStage::Active, Task::Battle { ours, theirs, field, spawned: false, .. }) = (q.stage, &q.task) {
                    start.push((name.clone(), q.id, *ours, *theirs, *field));
                }
            }
        }
        for (name, id, ours, theirs, field) in start {
            let Some(client) = self.client_named(&name) else { continue };
            let Some(pos) = self.players.get(&client).and_then(|e| self.world.get::<&Transform>(*e).ok().map(|t| DVec2::new(t.pos.x, t.pos.z))) else { continue };
            if pos.distance(field) > BATTLE_RANGE {
                continue;
            }
            let level = self.level_of(client);
            let total = self.spawn_battle(id, ours, theirs, field, level);
            if let Some(q) = self.quests.books.get_mut(&name).and_then(|b| b.quests.iter_mut().find(|q| q.id == id))
                && let Task::Battle { spawned, left, total: t, .. } = &mut q.task
            {
                *spawned = true;
                *left = total;
                *t = total;
                let title = q.title.clone();
                self.news(client, &title, "The enemy army is in sight. To battle!");
                self.send_journal(client);
            }
        }

        // People walk about; keep the markers of letters and reports on them.
        self.quests.refresh -= dt;
        if self.quests.refresh <= 0.0 {
            self.quests.refresh = 8.0;
            let moving: Vec<String> = self
                .quests
                .books
                .iter()
                .filter(|(_, b)| b.quests.iter().any(|q| q.stage == QuestStage::Return || (q.stage == QuestStage::Active && matches!(q.task, Task::Deliver { .. }))))
                .map(|(n, _)| n.clone())
                .collect();
            for name in moving {
                if let Some(c) = self.client_named(&name) {
                    self.send_journal(c);
                }
            }
        }

        // Late in the game, old hatreds boil over into new wars.
        self.quests.politics -= dt;
        if self.quests.politics > 0.0 {
            return;
        }
        self.quests.politics = POLITICS;
        let late = self.world.query_mut::<&Fighter>().into_iter().any(|f| f.level >= WAR_LEVEL);
        if !late || !self.rng.chance(0.5) {
            return;
        }
        let s = &self.society;
        let nf = s.factions.len();
        let mut worst: Option<(i32, usize, usize)> = None;
        for a in 0..nf {
            for b in a + 1..nf {
                let (fa, fb) = (Actor::Faction(FactionId(a as u32)), Actor::Faction(FactionId(b as u32)));
                if s.relations.has_bond(fa, fb, Bond::War) {
                    continue;
                }
                let hate = s.relations.opinion(fa, fb) as i32 + s.relations.opinion(fb, fa) as i32;
                let near = s.site(s.factions[a].seat).pos.distance(s.site(s.factions[b].seat).pos) < 3500.0;
                if hate < -70 && near && worst.is_none_or(|w| hate < w.0) {
                    worst = Some((hate, a, b));
                }
            }
        }
        if let Some((_, a, b)) = worst {
            let (fa, fb) = (Actor::Faction(FactionId(a as u32)), Actor::Faction(FactionId(b as u32)));
            self.society.relations.bond_both(fa, fb, Bond::War);
            let text = format!("{} declared war on {}.", self.society.factions[a].name, self.society.factions[b].name);
            self.society.chronicle.push(Event::new(0, EventKind::WarStarted, vec![fa, fb], text.clone()));
            self.tidings(text);
        }
    }

    /// For tests and the capture gallery: a player stands with a faction at war.
    #[allow(dead_code)]
    pub(crate) fn align(&mut self, client: ClientId, f: FactionId, opinion: i16) {
        let player = self.player_actor(client);
        self.society.relations.set_opinion(Actor::Faction(f), player, opinion);
    }
}


#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use net::{ClientMsg, ClientTransport, EntityKind, PROTOCOL_VERSION, ServerTransport, TalkEvent};
    use worldgen::WorldConfig;

    use super::*;

    struct Rig {
        sim: Sim,
        server: net::local::LocalServer,
        client: net::local::LocalClient,
        inbox: Vec<ServerMsg>,
    }

    impl Rig {
        fn new(seed: u64) -> Rig {
            let map = Arc::new(worldgen::generate(WorldConfig { seed, size: 4096.0, ..Default::default() }, &|_, _| {}));
            let sim = Sim::new(Default::default(), map);
            let (server, client) = net::local::pair();
            let mut r = Rig { sim, server, client, inbox: Vec::new() };
            r.client.send(ClientMsg::Hello { version: PROTOCOL_VERSION, name: "tester".into(), character: Default::default() });
            r.pump();
            r
        }

        fn pump(&mut self) {
            for ev in self.server.poll() {
                self.sim.handle(ev, &mut self.server);
            }
            self.inbox.extend(self.sim.client_messages().into_iter().map(|(_, m)| m).filter(|m| !matches!(m, ServerMsg::Status(_))));
        }

        fn steps(&mut self, n: usize) {
            for _ in 0..n {
                self.sim.step();
            }
            self.pump();
        }

        fn people(&self) -> Vec<(u64, u32, DVec3)> {
            self.sim.snapshot_near(false).entities.into_iter().filter_map(|e| if let EntityKind::Person(n) = e.kind { Some((e.id, n, e.pos)) } else { None }).collect()
        }

        fn goto(&mut self, pos: DVec3) {
            self.client.send(ClientMsg::PlayerState { pos, yaw: 0.0, pitch: 0.0, roll: 0.0, sprint: false, crouch: false, view_tick: 0.0 });
            self.pump();
        }

        /// Talks to someone and walks away: their offers and what was settled with them.
        fn talk(&mut self, entity: u64) -> (Vec<QuestInfo>, Vec<String>) {
            let pos = self.people().into_iter().find(|p| p.0 == entity).unwrap().2;
            self.goto(pos + DVec3::new(1.5, 0.0, 0.0));
            self.inbox.retain(|m| matches!(m, ServerMsg::Journal { .. }));
            self.client.send(ClientMsg::Talk { entity });
            self.pump();
            let opened = self.inbox.iter().find_map(|m| match m {
                ServerMsg::Talk(TalkEvent::Opened { offers, news, .. }) => Some((offers.clone(), news.clone())),
                _ => None,
            });
            self.client.send(ClientMsg::TalkEnd { entity, memory: None });
            self.pump();
            opened.unwrap_or_default()
        }

        fn journal(&self) -> Vec<QuestInfo> {
            self.inbox.iter().rev().find_map(|m| if let ServerMsg::Journal { quests, .. } = m { Some(quests.clone()) } else { None }).unwrap_or_default()
        }

        fn story(&self) -> Vec<String> {
            self.inbox.iter().rev().find_map(|m| if let ServerMsg::Journal { story, .. } = m { Some(story.clone()) } else { None }).unwrap_or_default()
        }

        fn client_id(&self) -> ClientId {
            *self.sim.players.keys().next().unwrap()
        }

        fn nearest_person(&self, at: [f64; 2]) -> u64 {
            let p = DVec2::new(at[0], at[1]);
            self.people().into_iter().min_by(|a, b| DVec2::new(a.2.x, a.2.z).distance(p).total_cmp(&DVec2::new(b.2.x, b.2.z).distance(p))).unwrap().0
        }

        fn kill_group(&mut self, g: Group) -> usize {
            let mut n = 0;
            for c in self.sim.world.query_mut::<&mut Creature>() {
                if c.spawn.group == Some(g) && !c.spawn.ally && c.dead.is_none() {
                    c.damage(1.0e6, 0.0, false);
                    n += 1;
                }
            }
            n
        }

        fn task(&self, id: u32) -> Task {
            self.sim.quests.books["tester"].quests.iter().find(|q| q.id == id).unwrap().task.clone()
        }
    }

    #[test]
    fn letters_and_camps() {
        let mut r = Rig::new(3);
        let mut kinds: HashMap<&str, usize> = HashMap::new();
        let mut heard: Vec<(u64, QuestInfo)> = Vec::new();
        for (entity, _, _) in r.people() {
            let (offers, _) = r.talk(entity);
            for o in offers {
                *kinds.entry(o.kind.name()).or_default() += 1;
                assert!(!o.story.is_empty() && !o.title.is_empty(), "an empty quest: {o:?}");
                assert!(o.target.is_some(), "{} has no place on the map", o.title);
                eprintln!("[{}] {} | {} | {} | {}", o.kind.name(), o.title, o.giver, o.story, o.objective);
                heard.push((entity, o));
            }
        }
        eprintln!("offers by kind: {kinds:?}");
        // Someone asks the same thing when talked to again; take a letter and a camp to clear.
        let mut take = |r: &mut Rig, kind: QuestKind| -> (u64, QuestInfo) {
            let (entity, first) = heard.iter().find(|(_, o)| o.kind == kind).cloned().unwrap_or_else(|| panic!("nobody offered a {kind:?} quest"));
            let (offers, _) = r.talk(entity);
            let o = offers.into_iter().find(|o| o.title == first.title).expect("a different offer the second time");
            r.client.send(ClientMsg::AcceptQuest(o.id));
            r.pump();
            heard.retain(|(e, _)| *e != entity);
            (entity, o)
        };
        let (_, letter) = take(&mut r, QuestKind::Deliver);
        let (giver, slay) = take(&mut r, QuestKind::Slay);
        assert_eq!(r.journal().iter().filter(|q| q.stage == QuestStage::Active).count(), 2);

        // The letter reaches whoever it is for.
        let to = r.nearest_person(letter.target.unwrap());
        let (_, news) = r.talk(to);
        assert!(!news.is_empty(), "the letter was not handed over");
        assert!(r.journal().iter().any(|q| q.id == letter.id && q.stage == QuestStage::Done));
        assert_eq!(r.story().len(), 1);

        // The camp is cleared, then reported to whoever asked.
        let Task::Clear { group, .. } = r.task(slay.id) else { panic!("not a camp") };
        assert!(r.kill_group(group) > 0);
        r.steps(3);
        assert!(r.journal().iter().any(|q| q.id == slay.id && q.stage == QuestStage::Return), "clearing the camp did not count");
        if let Group::Camp(c) = group {
            assert!(!r.sim.society.camps[c as usize].hostile, "an empty camp should be gone from the world");
        }
        let (_, news) = r.talk(giver);
        assert!(!news.is_empty());
        assert!(r.journal().iter().any(|q| q.id == slay.id && q.stage == QuestStage::Done));
        assert_eq!(r.story().len(), 2);
        eprintln!("story: {:?}", r.story());
        // Nobody offers the same deed twice.
        let (offers, _) = r.talk(giver);
        assert!(offers.iter().all(|o| o.title != slay.title));
    }

    #[test]
    fn war_calls_the_aligned() {
        let mut r = Rig::new(3);
        // A town leader out in the streets, and a faction for them to be at war with.
        let s = &r.sim.society;
        let people = r.people();
        let (entity, leader) = people.iter().find_map(|(e, n, _)| s.sites.iter().find(|x| x.leader == Some(NpcId(*n))).map(|_| (*e, NpcId(*n)))).expect("no town leader in the streets");
        let ours = s.npc(leader).faction.unwrap();
        let theirs = s.factions.iter().map(|f| f.id).find(|f| *f != ours).expect("only one faction");
        r.sim.society.relations.bond_both(Actor::Faction(ours), Actor::Faction(theirs), Bond::War);

        // Not yet: too green, and not one of theirs.
        let (offers, _) = r.talk(entity);
        assert!(offers.iter().all(|o| o.kind != QuestKind::War));
        let cid = r.client_id();
        let e = r.sim.players[&cid];
        r.sim.world.get::<&mut Fighter>(e).unwrap().level = WAR_LEVEL + 2;
        r.sim.align(cid, ours, 40);
        let (offers, _) = r.talk(entity);
        let war = offers.into_iter().find(|o| o.kind == QuestKind::War).expect("no call to war");
        eprintln!("{} | {} | {}", war.title, war.giver, war.story);
        r.client.send(ClientMsg::AcceptQuest(war.id));
        r.pump();

        // The armies meet when the player arrives, and fight each other while the player watches from afar.
        let field = war.target.unwrap();
        let near = r.sim.ground(field[0] - 30.0, field[1]);
        r.goto(near);
        r.steps(2);
        let Task::Battle { spawned, total, .. } = r.task(war.id) else { panic!() };
        assert!(spawned && total > 0);
        let watch = r.sim.ground(field[0], field[1] - 110.0);
        r.goto(watch);
        r.steps(900);
        let hurt = r.sim.world.query_mut::<&Creature>().into_iter().filter(|c| c.spawn.group == Some(Group::Army(war.id)) && !c.spawn.ally && (c.dead.is_some() || c.health < c.stats().health)).count();
        assert!(hurt > 0, "the allied soldiers did not fight");

        r.kill_group(Group::Army(war.id));
        r.steps(3);
        assert!(r.journal().iter().any(|q| q.id == war.id && q.stage == QuestStage::Return));
        let (_, news) = r.talk(entity);
        assert!(!news.is_empty());
        assert!(r.story().iter().any(|s| s.contains("tester")));
    }

    /// Does whatever a quest asks, the quick way.
    fn complete(r: &mut Rig, id: u32) {
        match r.task(id) {
            Task::Clear { group, .. } => {
                r.kill_group(group);
                r.steps(3);
            }
            Task::Fetch { chest, pos, .. } => {
                let chest = chest.expect("no chest placed");
                let at = r.sim.world.query_mut::<(&crate::world::NetId, &Transform)>().into_iter().find(|(n, _)| n.0 == chest).map(|(_, t)| t.pos).unwrap_or(r.sim.ground(pos.x, pos.y));
                r.goto(at + DVec3::new(1.0, 0.0, 0.0));
                r.client.send(ClientMsg::Interact { entity: chest });
                r.pump();
            }
            Task::Deliver { to: npc, .. } => {
                let target = r.journal().into_iter().find(|q| q.id == id).and_then(|q| q.target).expect("no recipient");
                // The recipient may live in another town: go there first, so they are in sight.
                r.goto(r.sim.ground(target[0], target[1]));
                r.steps(2);
                let to = r.people().into_iter().find(|p| p.1 == npc.0).map_or_else(|| r.nearest_person(target), |p| p.0);
                r.talk(to);
            }
            Task::Battle { field, .. } => {
                r.goto(r.sim.ground(field.x - 30.0, field.y));
                r.steps(2);
                r.kill_group(Group::Army(id));
                r.steps(3);
            }
        }
    }

    #[test]
    fn a_guild_questline_runs_to_the_end() {
        let mut r = Rig::new(3);
        let cid = r.client_id();
        let e = r.sim.players[&cid];
        r.sim.world.get::<&mut Fighter>(e).unwrap().level = 20;
        // Someone in town with a questline to give.
        let people = r.people();
        // A guild's or an order's line rather than the realm's (the war test covers factions).
        let mut found = None;
        for (entity, _, _) in &people {
            let (offers, _) = r.talk(*entity);
            if let Some(o) = offers.into_iter().find(|o| o.line.as_deref().is_some_and(|l| !l.starts_with("In the Service"))) {
                found = Some((*entity, o));
                break;
            }
        }
        let (giver, mut offer) = found.expect("nobody offered a questline");
        let line = offer.line.clone().unwrap();
        eprintln!("line: {line}");
        let mut chapters = 0;
        let mut done = false;
        for _ in 0..8 {
            eprintln!("  [{}] {} | {} | {}", offer.kind.name(), offer.line.as_deref().unwrap_or(""), offer.title, offer.story);
            // Take it in a fresh conversation (offers last until the next one).
            let (offers, _) = r.talk(giver);
            let o = offers.into_iter().find(|o| o.title == offer.title && o.line.is_some()).expect("the chapter was not offered again");
            r.client.send(ClientMsg::AcceptQuest(o.id));
            r.pump();
            complete(&mut r, o.id);
            // A letter's chapter ends where it is delivered; the others are handed in to the giver.
            let delivered = r.journal().iter().any(|q| q.id == o.id && q.stage == QuestStage::Done);
            r.inbox.clear();
            let (offers, news) = r.talk(giver);
            assert!(delivered || !news.is_empty() || r.journal().iter().any(|q| q.id == o.id && q.stage == QuestStage::Done), "chapter {} was not handed in", chapters + 1);
            chapters += 1;
            let finished = r.sim.quests.books["tester"].titles.len() == 1;
            if finished {
                done = true;
                assert!(offers.iter().all(|x| x.line.as_deref().is_none_or(|l| !l.starts_with(line.split(" · ").next().unwrap()))), "the line goes on after its end");
                break;
            }
            offer = offers.into_iter().find(|x| x.line.is_some()).expect("no next chapter after handing one in");
            assert!(offer.line.as_ref().unwrap().starts_with(line.split(" · ").next().unwrap()), "a different line came next");
        }
        assert!(done, "the line never finished");
        eprintln!("title: {:?} after {chapters} chapters; story: {:?}", r.sim.quests.books["tester"].titles, r.story());
        assert!(chapters >= 2);
        assert!(r.story().iter().any(|s| s.contains("was named")));
    }

    #[test]
    fn questlines_differ_between_worlds() {
        let mut lengths = std::collections::BTreeMap::new();
        let mut names = std::collections::BTreeSet::new();
        let (mut chapters, mut delves) = (0, 0);
        for seed in [3, 9, 21] {
            let r = Rig::new(seed);
            for o in 0..r.sim.society.orgs.len() {
                if let Some(l) = r.sim.line_def(&format!("org:{o}")) {
                    assert!((2..=6).contains(&l.len()), "{} has {} chapters", l.name, l.len());
                    *lengths.entry(l.len()).or_insert(0) += 1;
                    names.insert(l.name.clone());
                    chapters += l.len();
                    delves += l.delves();
                }
            }
            for f in 0..r.sim.society.factions.len() {
                let l = r.sim.line_def(&format!("faction:{f}")).unwrap();
                assert_eq!(l.len(), 5, "{} should have five chapters", l.name);
                chapters += 5;
                delves += l.delves();
            }
        }
        let share = delves as f32 / chapters as f32;
        eprintln!("lengths {lengths:?}, {} names, {:.0}% of chapters delve", names.len(), share * 100.0);
        assert!(lengths.len() >= 4, "too little variety in length: {lengths:?}");
        assert!((0.4..0.62).contains(&share), "{:.0}% of chapters delve", share * 100.0);
    }

    #[test]
    fn half_the_quests_are_delves() {
        let (mut all, mut delves) = (0, 0);
        for seed in [3, 9, 21] {
        let mut r = Rig::new(seed);
        let cid = r.client_id();
        let e = r.sim.players[&cid];
        r.sim.world.get::<&mut Fighter>(e).unwrap().level = 12;
        for (entity, _, _) in r.people() {
            r.talk(entity);
            for q in r.sim.quests.books["tester"].offered.clone() {
                all += 1;
                if r.sim.is_delve(&q) {
                    delves += 1;
                }
                eprintln!("  {} {:?} {} [{}]", if r.sim.is_delve(&q) { "D" } else { "-" }, q.kind, q.title, q.line.as_ref().map_or("", |l| l.0.as_str()));
            }
        }
        }
        let share = delves as f32 / all as f32;
        eprintln!("{delves} of {all} offers delve ({:.0}%)", share * 100.0);
        assert!(all > 10);
        assert!((0.35..0.65).contains(&share), "{:.0}% of offers delve", share * 100.0);
    }

    #[test]
    fn seraph_ruins_are_guarded() {
        let mut r = Rig::new(3);
        let ruins: Vec<u32> = r.sim.society.camps.iter().filter(|c| c.kind == CampKind::SeraphRuin && c.dungeon.is_none()).map(|c| c.id.0).collect();
        assert!(!ruins.is_empty(), "no Seraph ruin in this world");
        let guards = r.sim.world.query_mut::<&Creature>().into_iter().filter(|c| matches!(c.spawn.group, Some(Group::Camp(k)) if ruins.contains(&k))).count();
        assert!(guards >= ruins.len() * 2, "{guards} guardians for {} ruins", ruins.len());
    }
}
