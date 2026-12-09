//! The living layer of a world, generated on top of the terrain:
//!
//! 1. Geography: the atlas and its named regions (`atlas`), on top of the terrain from `generate.rs`.
//! 2. Factions: kingdoms, strongholds, forest realms, outposts, coves, with territory and settlements (`faction`).
//! 3. Organizations inside factions: guilds, orders, unions (`org`).
//! 4. Characters with families, personalities, ties and goals (`npc`).
//! 5. Enemy camps: hideouts, dens, crypts, ruins (`camp`).
//!
//! Everything that can hold an opinion is an `Actor`, and all opinions and ties live in one graph
//! (`relations`), so players change the world simply by changing that graph. Lore shared by every world
//! (the Seraphine who shaped them all) is in `data/lore.ron`; content is in `data/races.ron` and
//! `data/organizations.ron`.

pub mod atlas;
pub mod camp;
pub mod data;
pub mod faction;
pub mod history;
pub mod ids;
pub mod lore;
mod names;
pub mod npc;
pub mod org;
pub mod relations;
pub mod report;

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

pub use atlas::{Atlas, Region, RegionKind};
pub use camp::{Beast, Camp, CampKind, Dragon, Foe, FoeGroup};
pub use data::{GoalKind, SiteKind};
pub use faction::{Faction, Site};
pub use history::{Event, EventKind};
pub use ids::{Actor, CampId, FactionId, NpcId, OrgId, PlayerId, QuestGiver, RaceId, RegionId, SiteId, Target};
pub use lore::WorldLore;
pub use npc::{Home, Npc, Sex};
pub use org::Organization;
pub use relations::{Attitude, Bond, Relation, Relations};

use crate::generate::ProgressFn;
use crate::map::WorldMap;
use crate::rng::Rng;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Goal {
    pub kind: GoalKind,
    pub target: Option<Target>,
}

impl Goal {
    pub fn new(kind: GoalKind) -> Self {
        Goal { kind, target: None }
    }

    pub fn at(kind: GoalKind, target: Target) -> Self {
        Goal { kind, target: Some(target) }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Society {
    pub lore: WorldLore,
    pub atlas: Atlas,
    pub regions: Vec<Region>,
    pub factions: Vec<Faction>,
    pub sites: Vec<Site>,
    pub orgs: Vec<Organization>,
    pub npcs: Vec<Npc>,
    pub camps: Vec<Camp>,
    /// Changes during play. Host authoritative, part of the save.
    pub relations: Relations,
    /// Oldest first.
    pub chronicle: Vec<Event>,
}

/// Builds the society for a world whose terrain, towns and dungeons already exist.
pub fn generate(map: &WorldMap, progress: ProgressFn) -> Society {
    let mut rng = Rng::new(map.cfg.seed ^ 0x50C1_E7A1);
    let lore = lore::generate(&mut rng.fork(1));
    progress("Naming the land", 0.985);
    let mut atlas = Atlas::from_map(map);
    let regions = atlas::regions(&mut atlas, &mut rng.fork(2));

    progress("Founding kingdoms", 0.988);
    let (mut factions, mut sites) = faction::found(&mut atlas, lore.shaper(), lore.years_since_seeding, &mut rng.fork(3));
    faction::link_layouts(map, &atlas, &mut factions, &mut sites);
    let mut s = Society { lore, atlas, regions, factions, sites, ..Default::default() };
    faction::relate(&mut s, &mut rng.fork(4));

    progress("Raising bandits and beasts", 0.991);
    camp::generate(&mut s, map, &mut rng.fork(5));
    org::generate(&mut s, &mut rng.fork(6));

    progress("Peopling the world", 0.994);
    npc::populate(&mut s, &mut rng.fork(7));
    npc::populate_camps(&mut s, &mut rng.fork(8));
    org::recruit(&mut s, &mut rng.fork(9));
    npc::socialize(&mut s, &mut rng.fork(10));

    progress("Writing history", 0.997);
    faction::goals(&mut s, &mut rng.fork(11));
    org::goals(&mut s, &mut rng.fork(12));
    camp::link(&mut s, &mut rng.fork(13));
    npc::goals(&mut s, &mut rng.fork(14));
    chronicle(&mut s, &mut rng.fork(15));
    s
}

/// Foundings, raids and discoveries; then sorts the chronicle by year.
fn chronicle(s: &mut Society, rng: &mut Rng) {
    let shaper = s.lore.shaper();
    let text = format!("{} {} shaped {} and set the peoples upon it.", shaper.name, shaper.title, s.lore.world_name);
    s.chronicle.push(Event::new(-s.lore.years_since_seeding, EventKind::Seeding, Vec::new(), text));
    let war = &data::lore().war;
    let world = s.lore.world_name.clone();
    let text = format!("{} reached {}: {}, {}, made war on the Seraphine.", lore::capitalize(&war.name), world, war.enemy, war.enemy_title);
    s.chronicle.push(Event::new(s.lore.war_year, EventKind::Myth, Vec::new(), text));
    let text = format!("Wounded in {}, the Seraphine left {} and the galaxy behind.", war.name, world);
    s.chronicle.push(Event::new(s.lore.departure_year, EventKind::Myth, Vec::new(), text));
    for c in s.camps.iter().filter(|c| c.kind == CampKind::Demon) {
        let Some(l) = c.leader else { continue };
        // Every pattern continues with a verb after {demon}, so the epithet is closed with a comma.
        let demon = format!("{}, {},", s.npcs[l.index()].name, s.npcs[l.index()].occupation);
        let region = c.region.map_or_else(|| "the wilds".to_string(), |r| s.regions[r.index()].name.clone());
        let text = names::fill(rng.pick(&war.fall), &[("demon", demon.as_str()), ("region", region.as_str()), ("world", world.as_str())]);
        s.chronicle.push(Event::new(s.lore.war_year, EventKind::Myth, vec![Actor::Npc(l)], text).camp(c.id));
    }
    for f in &s.factions {
        let seat = &s.sites[f.seat.index()];
        let text = format!("{} was founded at {} {}.", f.name, seat.name, history::when(f.founded));
        s.chronicle.push(Event::new(f.founded, EventKind::Founding, vec![Actor::Faction(f.id)], text).at(seat.id));
    }
    for o in &s.orgs {
        let seat = &s.sites[o.seat.index()];
        let text = format!("{} was founded in {} {}.", o.name, seat.name, history::when(o.founded));
        s.chronicle.push(Event::new(o.founded, EventKind::OrgFounded, vec![Actor::Org(o.id)], text).at(seat.id));
        if o.goal.kind == GoalKind::Relic
            && let Some(Target::Camp(c)) = o.goal.target
        {
            let year = -rng.int(1, 25);
            let text = format!("{} learned of {} {} and has sought it ever since.", o.name, s.camps[c.index()].name, history::when(year));
            s.chronicle.push(Event::new(year, EventKind::Discovery, vec![Actor::Org(o.id)], text).camp(c));
        }
    }
    for c in &s.camps {
        if let Some(Goal { kind: GoalKind::Raid, target: Some(Target::Site(site)) }) = c.goal {
            for _ in 0..rng.int(0, 2) {
                let year = -rng.int(0, 4);
                let text = format!("Raiders from {} attacked {} {}.", c.name, s.sites[site.index()].name, history::when(year));
                let mut e = Event::new(year, EventKind::Raid, Vec::new(), text).at(site).camp(c.id);
                if let Some(l) = c.leader {
                    e.actors.push(Actor::Npc(l));
                }
                s.chronicle.push(e);
            }
        }
    }
    s.chronicle.sort_by_key(|e| e.year);
}

impl Society {
    pub fn npc(&self, id: NpcId) -> &Npc {
        &self.npcs[id.index()]
    }

    pub fn faction(&self, id: FactionId) -> &Faction {
        &self.factions[id.index()]
    }

    pub fn site(&self, id: SiteId) -> &Site {
        &self.sites[id.index()]
    }

    pub fn org(&self, id: OrgId) -> &Organization {
        &self.orgs[id.index()]
    }

    pub fn camp(&self, id: CampId) -> &Camp {
        &self.camps[id.index()]
    }

    pub fn name_of(&self, a: Actor) -> String {
        match a {
            Actor::Npc(n) => self.npc(n).display_name(),
            Actor::Org(o) => self.org(o).name.clone(),
            Actor::Faction(f) => self.faction(f).name.clone(),
            Actor::Player(p) => format!("player {}", p.0),
        }
    }

    pub fn target_name(&self, t: Target) -> String {
        match t {
            Target::Actor(a) => self.name_of(a),
            Target::Site(s) => self.site(s).name.clone(),
            Target::Camp(c) => self.camp(c).name.clone(),
            Target::Region(r) => self.regions[r.index()].name.clone(),
        }
    }

    /// "Conquer the Kingdom of Ashford", "Revenge on Tom Blackwood".
    pub fn describe_goal(&self, g: &Goal) -> String {
        let t = g.target.map(|t| self.target_name(t));
        let k = format!("{:?}", g.kind);
        match (g.kind, t) {
            (GoalKind::Revenge, Some(t)) => format!("revenge on {t}"),
            (GoalKind::Love, Some(t)) => format!("win the heart of {t}"),
            (GoalKind::Wealth, Some(t)) => format!("pay off the debt to {t}"),
            (GoalKind::Power, Some(t)) => format!("gain power over {t}"),
            (GoalKind::Duty, Some(t)) => format!("serve {t}"),
            (GoalKind::Raid, Some(t)) => format!("raid {t}"),
            (GoalKind::Relic, Some(t)) => format!("claim the relics of {t}"),
            (GoalKind::Freedom, Some(t)) => format!("break free of {t}"),
            (GoalKind::Summon, Some(t)) => format!("free {t} and open the way for {}'s return", data::lore().war.enemy),
            (GoalKind::Summon, None) => format!("open the way for {}'s return", data::lore().war.enemy),
            (_, Some(t)) => format!("{} {t}", k.to_lowercase()),
            (_, None) => k.to_lowercase(),
        }
    }

    /// The faction an actor belongs to, if any.
    pub fn faction_of(&self, a: Actor) -> Option<FactionId> {
        match a {
            Actor::Npc(n) => self.npc(n).faction,
            Actor::Org(o) => Some(self.org(o).faction),
            Actor::Faction(f) => Some(f),
            Actor::Player(_) => None,
        }
    }

    /// What `from` thinks of `to`. Characters who have never dealt with a player judge them by their own
    /// temper and by the player's standing with their faction and organizations.
    pub fn opinion(&self, from: Actor, to: Actor) -> i16 {
        if let Some(r) = self.relations.get(from, to) {
            return r.opinion;
        }
        match (from, to) {
            (Actor::Npc(n), Actor::Player(_)) => {
                let npc = self.npc(n);
                let mut v = npc.disposition as i32;
                if let Some(f) = npc.faction {
                    v += self.relations.opinion(Actor::Faction(f), to) as i32 / 3;
                }
                for m in &npc.orgs {
                    v += self.relations.opinion(Actor::Org(m.org), to) as i32 / 4;
                }
                v.clamp(-100, 100) as i16
            }
            _ => 0,
        }
    }

    pub fn attitude(&self, from: Actor, to: Actor) -> Attitude {
        Attitude::of(self.opinion(from, to))
    }

    fn shift(&mut self, from: Actor, to: Actor, delta: i16) {
        if delta != 0 && from != to {
            let v = self.opinion(from, to).saturating_add(delta);
            self.relations.set_opinion(from, to, v);
        }
    }

    /// `subject`'s opinion of `toward` changes by `delta` because of something `toward` did (helped them,
    /// robbed them, finished their quest). For a character it ripples one step: family and friends share
    /// part of the feeling, feuding families take the opposite view, and their faction and organizations
    /// notice a little.
    pub fn affect(&mut self, subject: Actor, toward: Actor, delta: i16) {
        if delta == 0 || subject == toward {
            return;
        }
        self.shift(subject, toward, delta);
        let Actor::Npc(n) = subject else { return };

        let ties: Vec<(Actor, Bond)> =
            self.relations.outgoing(subject).filter(|(t, _)| matches!(t, Actor::Npc(_)) && *t != toward).flat_map(|(t, r)| r.bonds.iter().map(move |b| (t, *b))).collect();
        let mut done = BTreeSet::new();
        for (t, bond) in ties {
            let share = match bond {
                b if b.is_family() => 0.5,
                Bond::Friend | Bond::Lover | Bond::Mentor | Bond::Student => 0.3,
                Bond::Feud | Bond::Rival => -0.25,
                _ => continue,
            };
            if !done.insert(t) {
                continue;
            }
            // Relatives who despise them do not share their feelings.
            let share = if share > 0.0 && self.relations.opinion(t, subject) < -30 { -share * 0.5 } else { share };
            self.shift(t, toward, (delta as f32 * share).round() as i16);
        }

        let groups = (delta as f32 / 10.0).round() as i16;
        let npc = &self.npcs[n.index()];
        let faction = npc.faction;
        let orgs: Vec<_> = npc.orgs.clone();
        if let Some(f) = faction {
            self.shift(Actor::Faction(f), toward, groups);
        }
        for m in orgs {
            let leader = self.org(m.org).leader == Some(n);
            self.shift(Actor::Org(m.org), toward, if leader { groups * 3 } else { groups });
        }
    }

    /// Everyone at a settlement who could hand out a quest: its adult residents, organizations with a
    /// presence there, and the faction itself at its seat.
    pub fn quest_givers_at(&self, site: SiteId) -> Vec<QuestGiver> {
        let st = self.site(site);
        let mut out: Vec<QuestGiver> = st.residents.iter().filter(|n| self.npc(**n).alive && self.npc(**n).is_adult()).map(|n| QuestGiver::Npc(*n)).collect();
        out.extend(self.orgs.iter().filter(|o| o.sites().any(|x| x == site)).map(|o| QuestGiver::Org(o.id)));
        if self.faction(st.faction).seat == site {
            out.push(QuestGiver::Faction(st.faction));
        }
        out
    }

    pub fn stats(&self) -> String {
        let mut per_race: Vec<String> = Vec::new();
        for (ri, r) in data::races().iter().enumerate() {
            let n = self.factions.iter().filter(|f| f.race.index() == ri).count();
            if n > 0 {
                per_race.push(format!("{n} {} {}{}", r.adjective, r.factions.kind.to_lowercase(), if n == 1 { "" } else { "s" }));
            }
        }
        format!(
            "world {} ({}), {}; {} sites, {} organizations, {} characters, {} camps, {} relations, {} chronicle entries",
            self.lore.world_name,
            self.lore.shaper().name,
            per_race.join(", "),
            self.sites.len(),
            self.orgs.len(),
            self.npcs.len(),
            self.camps.len(),
            self.relations.len(),
            self.chronicle.len()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{WorldConfig, generate as gen_world};

    fn world(seed: u64) -> WorldMap {
        gen_world(WorldConfig { seed, size: 3072.0, ..Default::default() }, &|_, _| {})
    }

    #[test]
    fn data_files_are_consistent() {
        let races = data::races();
        assert!(!races.is_empty());
        let known = |id: &str| races.iter().any(|r| r.id == id);
        for r in races {
            assert!(!r.factions.sites.is_empty(), "{} has no site rules", r.id);
            assert!(r.attitudes.iter().all(|(o, _)| known(o)), "{} has an attitude to an unknown race", r.id);
        }
        let orgs = data::org_templates();
        for t in orgs {
            assert!(t.races.iter().all(|(r, _)| known(r)), "{} names an unknown race", t.id);
            assert!(t.rivals.iter().chain(&t.allies).all(|o| orgs.iter().any(|x| x.id == *o)), "{} names an unknown organization", t.id);
            assert!(!t.ranks.is_empty() && !t.names.is_empty() && !t.adj.is_empty() && !t.noun.is_empty(), "{} is missing words", t.id);
        }
        assert!(data::lore().shapers.iter().all(|s| s.favours.iter().all(|(r, _)| known(r))));
        assert!(known(&data::lore().war.race), "the war's race is not in races.ron");
    }

    #[test]
    fn same_seed_same_society() {
        let (a, b) = (world(11), world(11));
        let names = |s: &Society| s.npcs.iter().map(|n| n.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&a.society), names(&b.society));
        assert_eq!(a.society.relations.len(), b.society.relations.len());
        assert_eq!(a.society.stats(), b.society.stats());
    }

    #[test]
    fn society_is_well_formed() {
        for seed in [1, 2, 3] {
            let m = world(seed);
            let s = &m.society;
            assert!(!s.factions.is_empty(), "seed {seed}: no factions");
            for f in &s.factions {
                assert_eq!(s.site(f.seat).faction, f.id);
                let ruler = f.ruler.expect("every faction has a ruler");
                assert_eq!(s.npc(ruler).faction, Some(f.id));
            }
            for o in &s.orgs {
                for (n, _) in &o.members {
                    assert_eq!(s.npc(*n).faction, Some(o.faction), "{} recruits outside its faction", o.name);
                }
            }
            assert!(s.camps.iter().filter(|c| c.kind == CampKind::TrollKing).count() <= 1, "seed {seed}: more than one troll king");
            for c in &s.camps {
                if c.tier >= crate::Tier::Expert {
                    assert!(c.foe_count() + c.members.len() as u32 == 1, "{} ({}) should be a single opponent", c.name, c.kind.name());
                } else {
                    assert!(c.foes.iter().all(|g| g.tier <= crate::Tier::Veteran), "{} has a lone-tier foe in a group", c.name);
                }
            }
            for (a, b, r) in s.relations.iter() {
                assert_ne!(a, b);
                for bond in &r.bonds {
                    if bond.is_family() {
                        assert!(s.relations.has_bond(b, a, bond.inverse()), "family tie without its inverse");
                    }
                }
            }
        }
    }

    #[test]
    fn helping_someone_pleases_their_family() {
        let mut m = world(4);
        let s = &mut m.society;
        let player = Actor::Player(PlayerId(0));
        let (a, b) = s
            .relations
            .iter()
            .find(|(a, b, r)| matches!((a, b), (Actor::Npc(_), Actor::Npc(_))) && r.has(Bond::Spouse) && r.opinion > 30 && s.relations.opinion(*b, *a) > 30)
            .map(|(a, b, _)| (a, b))
            .expect("a happy couple");
        let (a_before, b_before) = (s.opinion(a, player), s.opinion(b, player));
        s.affect(a, player, 40);
        assert_eq!(s.opinion(a, player), (a_before + 40).min(100));
        assert!(s.opinion(b, player) > b_before, "spouse should approve");
    }
}
