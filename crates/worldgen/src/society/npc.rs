//! Named characters: who they are, how they think, who they love and hate, and what they want.

use serde::{Deserialize, Serialize};

use super::camp::CampKind;
use super::data::{self, Big5, GoalKind, OrgKind, SiteKind, Value};
use super::history::{Event, EventKind, when};
use super::ids::{Actor, CampId, FactionId, NpcId, OrgId, RaceId, SiteId, Target};
use super::relations::Bond;
use super::{Goal, Society, lore, names};
use crate::rng::Rng;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Sex {
    Male,
    Female,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Home {
    Site(SiteId),
    Camp(CampId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Membership {
    pub org: OrgId,
    pub rank: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Personality {
    pub big5: Big5,
    /// What they care about most, strongest first.
    pub values: [Value; 2],
    pub quirk: Option<String>,
}

impl Personality {
    /// Plain words for prompts and the inspector: "curious", "harsh", "anxious"...
    pub fn traits(&self) -> Vec<&'static str> {
        let b = &self.big5;
        let mut t = Vec::new();
        let pairs = [
            (b.openness, "curious", "traditional"),
            (b.conscientiousness, "diligent", "careless"),
            (b.extraversion, "outgoing", "reserved"),
            (b.agreeableness, "kind", "harsh"),
            (b.neuroticism, "anxious", "calm"),
        ];
        for (v, hi, lo) in pairs {
            if v > 0.35 {
                t.push(hi);
            } else if v < -0.35 {
                t.push(lo);
            }
        }
        if b.agreeableness < -0.3 && b.conscientiousness < -0.2 {
            t.push("dishonest");
        }
        if b.openness > 0.3 && b.extraversion > 0.3 {
            t.push("adventurous");
        }
        if b.agreeableness > 0.3 && b.extraversion > 0.3 {
            t.push("warm");
        }
        if t.is_empty() {
            t.push("even-tempered");
        }
        t
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Npc {
    pub id: NpcId,
    pub name: String,
    pub given: String,
    pub family: String,
    pub race: RaceId,
    pub sex: Sex,
    pub age: u16,
    pub home: Home,
    pub faction: Option<FactionId>,
    pub occupation: String,
    /// "Queen", "Lord", "Guildmaster"...
    pub title: Option<String>,
    pub personality: Personality,
    pub orgs: Vec<Membership>,
    pub goal: Goal,
    /// How they treat strangers, players they have not met included, -100 to 100.
    pub disposition: i16,
    pub alive: bool,
}

impl Npc {
    pub fn is_adult(&self) -> bool {
        self.age >= data::race(self.race).adult_age
    }

    /// "Queen Alie Holloman", or "Tomith Coldby, Voice of Zeverar" for titles that read as a phrase.
    pub fn display_name(&self) -> String {
        match &self.title {
            Some(t) if t.contains(" of ") => format!("{}, {t}", self.name),
            Some(t) => format!("{t} {}", self.name),
            None => self.name.clone(),
        }
    }
}

const QUIRKS: &[&str] = &[
    "hums while working",
    "collects odd stones",
    "never forgets a slight",
    "speaks in proverbs",
    "is afraid of the dark",
    "laughs too loudly",
    "distrusts magic",
    "gambles whenever possible",
    "drinks too much",
    "is deeply superstitious",
    "writes poetry in secret",
    "talks to animals",
    "counts everything",
    "swears by the Seraphine",
    "hates the sea",
    "is a terrible liar",
    "keeps a diary of everyone's debts",
    "believes the Seraphine will return soon",
    "is always hungry",
    "tells the same three stories",
];

const FEUD_CAUSES: &[&str] = &[
    "a disputed field",
    "a broken betrothal",
    "a death in a tavern brawl",
    "a stolen herd",
    "an unpaid debt",
    "an insult at a wedding",
    "a poisoned well",
    "a contested inheritance",
    "a burned barn",
    "a rigged contest",
];

struct NewNpc<'a> {
    race: RaceId,
    sex: Sex,
    age: u16,
    family: &'a str,
    home: Home,
    faction: Option<FactionId>,
    occupation: String,
}

fn personality(race: RaceId, rng: &mut Rng) -> Personality {
    let t = &data::race(race).temperament;
    let base = t.big5.axes();
    let big5 = Big5::from_axes(base.map(|b| (b + rng.gauss() * 0.35).clamp(-1.0, 1.0)));
    let w: Vec<f32> = t.values.iter().map(|v| v.1).collect();
    let first = rng.weighted(&w).unwrap_or(0);
    let mut w2 = w.clone();
    w2[first] = 0.0;
    let second = rng.weighted(&w2).unwrap_or(first);
    let values = [t.values[first].0, t.values[second].0];
    let quirk = rng.chance(0.4).then(|| rng.pick(QUIRKS).to_string());
    Personality { big5, values, quirk }
}

fn spawn(s: &mut Society, n: NewNpc, rng: &mut Rng) -> NpcId {
    let r = data::race(n.race);
    let given = names::given(&r.names, n.sex == Sex::Female, rng);
    let name = names::full(&r.names, &given, n.family);
    let personality = personality(n.race, rng);
    let b = personality.big5;
    let disposition = (b.agreeableness * 30.0 + b.extraversion * 10.0 - b.neuroticism * 10.0).round() as i16;
    let id = NpcId(s.npcs.len() as u32);
    s.npcs.push(Npc {
        id,
        name,
        given,
        family: n.family.to_string(),
        race: n.race,
        sex: n.sex,
        age: n.age,
        home: n.home,
        faction: n.faction,
        occupation: n.occupation,
        title: None,
        personality,
        orgs: Vec::new(),
        goal: Goal::new(GoalKind::Family),
        disposition,
        alive: true,
    });
    match n.home {
        Home::Site(site) => s.sites[site.index()].residents.push(id),
        Home::Camp(camp) => s.camps[camp.index()].members.push(id),
    }
    if let Some(f) = n.faction {
        let loyalty = 25.0 + b.conscientiousness * 25.0 + b.agreeableness * 10.0 + rng.range(-20.0, 30.0);
        s.relations.set_opinion(Actor::Npc(id), Actor::Faction(f), loyalty.round() as i16);
    }
    id
}

fn sex(rng: &mut Rng) -> Sex {
    if rng.chance(0.5) { Sex::Female } else { Sex::Male }
}

fn job(race: RaceId, site: SiteKind, rng: &mut Rng) -> String {
    match site {
        SiteKind::Mine if rng.chance(0.6) => return "miner".into(),
        SiteKind::Fort if rng.chance(0.6) => return "soldier".into(),
        _ => {}
    }
    let occ = &data::race(race).occupations;
    let w: Vec<f32> = occ.iter().map(|o| o.1).collect();
    occ[rng.weighted(&w).unwrap_or(0)].0.clone()
}

fn link(s: &mut Society, a: NpcId, b: NpcId, bond: Bond, ab: (i32, i32), ba: (i32, i32), rng: &mut Rng) {
    let (xa, xb) = (Actor::Npc(a), Actor::Npc(b));
    s.relations.bond_both(xa, xb, bond);
    s.relations.set_opinion(xa, xb, rng.int(ab.0, ab.1) as i16);
    s.relations.set_opinion(xb, xa, rng.int(ba.0, ba.1) as i16);
}

/// One household: returns its adults.
/// `leader`: the household of the ruler or local leader, always a family with an older head.
fn household(s: &mut Society, site: SiteId, leader: bool, rng: &mut Rng) -> Vec<NpcId> {
    let st = &s.sites[site.index()];
    let (race, faction, kind) = (st.race, Some(st.faction), st.kind);
    let r = data::race(race);
    let (adult, life) = (r.adult_age as i32, r.lifespan as i32);
    let family = names::family(&r.names, rng);
    let home = Home::Site(site);
    let roll = if leader { 0.0 } else { rng.f32() };
    let mk = |s: &mut Society, sx: Sex, age: i32, rng: &mut Rng| {
        let occupation = if age < adult { "child".to_string() } else { job(race, kind, rng) };
        spawn(s, NewNpc { race, sex: sx, age: age.max(1) as u16, family: &family, home, faction, occupation }, rng)
    };

    let mut adults = Vec::new();
    let mut kids = Vec::new();
    if roll < 0.5 {
        // A couple and their children.
        let age = if leader { rng.int(adult + 10, life * 7 / 10) } else { rng.int(adult + 2, life * 6 / 10) };
        let a = mk(s, sex(rng), age, rng);
        let b_sex = if s.npcs[a.index()].sex == Sex::Male { Sex::Female } else { Sex::Male };
        let b = mk(s, b_sex, (age + rng.int(-6, 6) * life / 75).max(adult), rng);
        let unhappy = rng.chance(0.15);
        let love = if unhappy { (-30, 15) } else { (40, 90) };
        link(s, a, b, Bond::Spouse, love, love, rng);
        adults.extend([a, b]);
        let young = (age.min(s.npcs[b.index()].age as i32) - adult).max(0);
        for _ in 0..rng.int(0, 4) {
            if young < 1 {
                break;
            }
            kids.push(mk(s, sex(rng), rng.int(1, young), rng));
        }
    } else if roll < 0.65 {
        adults.push(mk(s, sex(rng), rng.int(adult, life * 7 / 10), rng));
    } else if roll < 0.77 {
        let age = rng.int(adult + 4, life * 6 / 10);
        adults.push(mk(s, sex(rng), age, rng));
        for _ in 0..rng.int(1, 3) {
            kids.push(mk(s, sex(rng), rng.int(1, (age - adult).max(1)), rng));
        }
    } else if roll < 0.9 {
        let age = rng.int(life * 6 / 10, life * 95 / 100);
        let a = mk(s, Sex::Male, age, rng);
        let b = mk(s, Sex::Female, (age + rng.int(-5, 5)).max(adult), rng);
        link(s, a, b, Bond::Spouse, (30, 90), (30, 90), rng);
        adults.extend([a, b]);
        if rng.chance(0.4) {
            kids.push(mk(s, sex(rng), rng.int(adult, (age - adult).max(adult)), rng));
        }
    } else {
        let age = rng.int(adult, life / 2);
        let a = mk(s, sex(rng), age, rng);
        let b = mk(s, sex(rng), (age + rng.int(-6, 6)).max(adult), rng);
        link(s, a, b, Bond::Sibling, (-20, 70), (-20, 70), rng);
        adults.extend([a, b]);
    }

    for &k in &kids {
        for &p in &adults {
            if s.npcs[p.index()].age > s.npcs[k.index()].age + adult as u16 / 2 {
                link(s, p, k, Bond::Parent, (40, 95), (10, 85), rng);
            }
        }
    }
    for (i, &a) in kids.iter().enumerate() {
        for &b in &kids[i + 1..] {
            link(s, a, b, Bond::Sibling, (-20, 80), (-20, 80), rng);
        }
    }
    let mut all = adults.clone();
    all.extend(kids.iter().filter(|k| s.npcs[k.index()].is_adult()));
    all
}

fn title(pair: &(String, String), sex: Sex) -> String {
    if sex == Sex::Female { pair.1.clone() } else { pair.0.clone() }
}

/// Fills every settlement with households, crowns the rulers and appoints local leaders.
pub(super) fn populate(s: &mut Society, rng: &mut Rng) {
    for si in 0..s.sites.len() {
        let site = SiteId(si as u32);
        let (kind, faction) = (s.sites[si].kind, s.sites[si].faction);
        let f = &s.factions[faction.index()];
        let rules = &data::race(f.race).factions;
        let is_seat = f.seat == site;
        let (lo, hi) = kind.notable_population();
        let target = rng.int(lo as i32, hi as i32) as usize;

        // The first household is the ruler's (at the seat) or the local leader's.
        let adults = household(s, site, true, rng);
        let head = adults[0];
        let sx = s.npcs[head.index()].sex;
        let pair = if is_seat { &rules.ruler } else { &rules.site_leader };
        s.npcs[head.index()].title = Some(title(pair, sx));
        s.npcs[head.index()].occupation = if is_seat { "ruler".into() } else { "leader".into() };
        s.sites[si].leader = Some(head);
        if is_seat {
            s.factions[faction.index()].ruler = Some(head);
            s.relations.set_opinion(Actor::Npc(head), Actor::Faction(faction), rng.int(60, 100) as i16);
            let age = s.npcs[head.index()].age as i32;
            let adult = data::race(s.npcs[head.index()].race).adult_age as i32;
            let year = -rng.int(1, (age - adult).max(2));
            let text = format!("{} became {} of {} {}.", s.npcs[head.index()].name, s.npcs[head.index()].title.clone().unwrap_or_default(), s.factions[faction.index()].name, when(year));
            s.chronicle.push(Event::new(year, EventKind::Succession, vec![Actor::Npc(head), Actor::Faction(faction)], text).at(site));
        }

        while s.sites[si].residents.len() < target {
            household(s, site, false, rng);
        }
    }
}

/// Named people in camps: bandit chiefs, cultists, hermits. Some have family in a nearby settlement.
pub(super) fn populate_camps(s: &mut Society, rng: &mut Rng) {
    let human = data::race_by_name("human").unwrap_or(RaceId(0));
    let hellborn = data::race_by_name(&data::lore().war.race).unwrap_or(human);
    for ci in 0..s.camps.len() {
        let c = &s.camps[ci];
        let (lo, hi) = c.kind.named();
        if hi == 0 {
            continue;
        }
        let (kind, camp, pos) = (c.kind, c.id, c.pos);
        let race = if c.kind == CampKind::Demon { hellborn } else { c.territory.map_or(human, |f| s.factions[f.index()].race) };
        let origin = c.territory;
        let r = data::race(race);
        let (adult, life) = (r.adult_age as i32, r.lifespan as i32);
        let count = rng.int(lo, hi);
        let near = s.sites.iter().filter(|x| x.race == race).min_by(|a, b| a.pos.distance(pos).total_cmp(&b.pos.distance(pos))).map(|x| x.id);
        let mut crew = Vec::new();
        for k in 0..count {
            let (job, boss) = match kind {
                CampKind::BanditHideout | CampKind::RoamingGang => (if k == 0 { "bandit chief" } else { "bandit" }, "Chief"),
                CampKind::CultLair => (if k == 0 { "cult leader" } else { "cultist" }, "Voice"),
                CampKind::NecromancerTower => ("necromancer", "Master"),
                CampKind::Demon => ("", ""),
                _ => ("hunter", ""),
            };
            let job = if kind == CampKind::Demon { lore::demon_title(rng) } else { job.to_string() };
            // A relative back home makes for good stories.
            let kin = near.filter(|_| rng.chance(0.3)).and_then(|site| {
                let res = &s.sites[site.index()].residents;
                let adults: Vec<NpcId> = res.iter().copied().filter(|n| s.npcs[n.index()].is_adult() && s.npcs[n.index()].title.is_none()).collect();
                (!adults.is_empty()).then(|| *rng.pick(&adults))
            });
            let family = match kin {
                Some(k) => s.npcs[k.index()].family.clone(),
                None => names::family(&r.names, rng),
            };
            let age = rng.int(adult + 2, life * 6 / 10);
            let id = spawn(s, NewNpc { race, sex: sex(rng), age: age as u16, family: &family, home: Home::Camp(camp), faction: None, occupation: job }, rng);
            if let Some(f) = origin {
                // Outlaws from the realm they prey on.
                s.relations.set_opinion(Actor::Npc(id), Actor::Faction(f), rng.int(-80, -30) as i16);
                s.relations.set_opinion(Actor::Faction(f), Actor::Npc(id), rng.int(-80, -40) as i16);
            }
            if let Some(k) = kin {
                link(s, id, k, Bond::Sibling, (-30, 60), (-60, 70), rng);
            }
            if k == 0 && !boss.is_empty() {
                s.npcs[id.index()].title = Some(boss.into());
                s.camps[ci].leader = Some(id);
            }
            crew.push(id);
        }
        if kind == CampKind::HunterCabin
            && let Some(&h) = crew.first()
        {
            s.camps[ci].name = format!("{}'s Cabin", s.npcs[h.index()].given);
            s.camps[ci].leader = Some(h);
        }
        if kind == CampKind::Demon
            && let Some(&d) = crew.first()
        {
            s.camps[ci].name = format!("the Scar of {}", s.npcs[d.index()].given);
            s.camps[ci].leader = Some(d);
        }
        for (i, &a) in crew.iter().enumerate() {
            for &b in &crew[i + 1..] {
                let bond = if rng.chance(0.7) { Bond::Friend } else { Bond::Rival };
                let range = if bond == Bond::Friend { (20, 70) } else { (-50, -10) };
                link(s, a, b, bond, range, range, rng);
            }
        }
    }
}

/// Friends, rivals, lovers, mentors, debts and family feuds, inside settlements and between them.
pub(super) fn socialize(s: &mut Society, rng: &mut Rng) {
    for si in 0..s.sites.len() {
        let adults: Vec<NpcId> = s.sites[si].residents.iter().copied().filter(|n| s.npcs[n.index()].is_adult()).collect();
        if adults.len() < 2 {
            continue;
        }
        for &a in &adults {
            for _ in 0..rng.int(0, 2) {
                let b = *rng.pick(&adults);
                if a == b || s.relations.get(Actor::Npc(a), Actor::Npc(b)).is_some() {
                    continue;
                }
                let (na, nb) = (&s.npcs[a.index()], &s.npcs[b.index()]);
                let same_job = na.occupation == nb.occupation;
                let gap = na.age as i32 - nb.age as i32;
                let single = |n: NpcId| s.relations.with_bond(Actor::Npc(n), Bond::Spouse).next().is_none();
                let roll = rng.f32();
                if same_job && gap >= 15 && roll < 0.3 {
                    link(s, a, b, Bond::Mentor, (20, 70), (10, 80), rng);
                } else if roll < 0.45 {
                    link(s, a, b, Bond::Friend, (25, 80), (25, 80), rng);
                } else if roll < 0.62 {
                    link(s, a, b, Bond::Rival, (-50, -10), (-50, -10), rng);
                } else if roll < 0.72 && ((single(a) && single(b)) || rng.chance(0.15)) && na.sex != nb.sex && gap.abs() < 15 {
                    link(s, a, b, Bond::Lover, (50, 95), (30, 95), rng);
                } else if roll < 0.85 {
                    link(s, a, b, Bond::Debtor, (-20, 25), (-35, 5), rng);
                }
            }
        }

        // Family feuds, inherited by everyone in both families.
        let feud_chance = 0.25 + 0.2 * s.sites[si].kind.rank() as f32;
        if rng.chance(feud_chance) {
            let a = *rng.pick(&adults);
            let b = *rng.pick(&adults);
            let (fa, fb) = (s.npcs[a.index()].family.clone(), s.npcs[b.index()].family.clone());
            if fa != fb && !fa.is_empty() && !fb.is_empty() {
                let side_a: Vec<NpcId> = adults.iter().copied().filter(|n| s.npcs[n.index()].family == fa).collect();
                let side_b: Vec<NpcId> = adults.iter().copied().filter(|n| s.npcs[n.index()].family == fb).collect();
                for &x in &side_a {
                    for &y in &side_b {
                        link(s, x, y, Bond::Feud, (-80, -30), (-80, -30), rng);
                    }
                }
                let cause = rng.pick(FEUD_CAUSES);
                let year = -rng.int(1, 60);
                let site = SiteId(si as u32);
                let text = format!("The {} and {} families of {} fell out over {} {} and have feuded ever since.", fa, fb, s.sites[si].name, cause, when(year));
                s.chronicle.push(Event::new(year, EventKind::Feud, vec![Actor::Npc(a), Actor::Npc(b)], text).at(site));
            }
        }
    }

    // A few ties that cross the map: old friends, rivals and creditors in other settlements of the realm.
    let all: Vec<NpcId> = s.npcs.iter().filter(|n| n.is_adult() && matches!(n.home, Home::Site(_))).map(|n| n.id).collect();
    for &a in &all {
        if !rng.chance(0.08) {
            continue;
        }
        let Some(f) = s.npcs[a.index()].faction else { continue };
        let home = s.npcs[a.index()].home;
        let others: Vec<NpcId> = s.factions[f.index()].sites.iter().filter(|x| Home::Site(**x) != home).flat_map(|x| s.sites[x.index()].residents.iter().copied()).filter(|n| s.npcs[n.index()].is_adult()).collect();
        if others.is_empty() {
            continue;
        }
        let b = *rng.pick(&others);
        match rng.below(3) {
            0 => link(s, a, b, Bond::Friend, (30, 80), (30, 80), rng),
            1 => link(s, a, b, Bond::Rival, (-60, -15), (-60, -15), rng),
            _ => link(s, a, b, Bond::Creditor, (-40, 10), (-15, 30), rng),
        }
    }
}

/// Each character's goal, from their position, ties and personality.
pub(super) fn goals(s: &mut Society, rng: &mut Rng) {
    for ni in 0..s.npcs.len() {
        let n = &s.npcs[ni];
        let me = Actor::Npc(n.id);
        let b = n.personality.big5;
        let values = n.personality.values;
        let has_value = |v: Value| values.contains(&v);
        let ruler_of = n.faction.filter(|f| s.factions[f.index()].ruler == Some(n.id));
        let parent_rules = n.faction.and_then(|f| s.factions[f.index()].ruler).filter(|r| s.relations.has_bond(me, Actor::Npc(*r), Bond::Child));
        let feud = s.relations.with_bond(me, Bond::Feud).min_by_key(|t| (s.relations.opinion(me, *t), *t));
        let lover = s.relations.with_bond(me, Bond::Lover).next();
        let debt = s.relations.with_bond(me, Bond::Debtor).next();
        let spouse = s.relations.with_bond(me, Bond::Spouse).next();
        let org = n.orgs.first().copied();
        let leads = org.filter(|m| s.orgs[m.org.index()].leader == Some(n.id));
        let crafty = matches!(n.occupation.as_str(), "smith" | "runesmith" | "carpenter" | "weaver" | "bowyer" | "stonemason" | "tinkerer" | "engineer" | "brewer" | "baker");

        let mut options: Vec<(Goal, f32)> = Vec::new();
        if let Some(f) = ruler_of {
            options.push((Goal::at(GoalKind::Duty, Target::Actor(Actor::Faction(f))), 2.0));
            options.push((Goal::at(GoalKind::Power, Target::Actor(Actor::Faction(f))), (-b.agreeableness).max(0.0) * 2.0));
        }
        if let Some(r) = parent_rules.filter(|_| n.is_adult()) {
            options.push((Goal::at(GoalKind::Power, Target::Actor(Actor::Npc(r))), 0.6 + (-b.agreeableness).max(0.0) * 1.5));
        }
        if let Some(t) = feud {
            options.push((Goal::at(GoalKind::Revenge, Target::Actor(t)), 1.5 * (1.0 - b.agreeableness)));
        }
        if let Some(l) = lover {
            options.push((Goal::at(GoalKind::Love, Target::Actor(l)), 1.5));
        } else if spouse.is_none() && n.is_adult() {
            options.push((Goal::new(GoalKind::Love), 0.4 + b.extraversion.max(0.0)));
        }
        if let Some(c) = debt {
            options.push((Goal::at(GoalKind::Wealth, Target::Actor(c)), 1.5));
        }
        if let Some(m) = leads {
            options.push((Goal::at(GoalKind::Duty, Target::Actor(Actor::Org(m.org))), 1.5));
        } else if let Some(m) = org {
            options.push((Goal::at(GoalKind::Power, Target::Actor(Actor::Org(m.org))), 0.5 + b.extraversion.max(0.0) + if has_value(Value::Power) { 1.0 } else { 0.0 }));
        }
        if let Home::Camp(c) = n.home {
            if s.camps[c.index()].kind == CampKind::Demon {
                options.push((Goal::new(GoalKind::Summon), 20.0));
            } else {
                options.push((Goal::new(GoalKind::Wealth), 1.0));
            }
        }
        if n.orgs.iter().any(|m| s.orgs[m.org.index()].kind == OrgKind::Cult) {
            options.push((Goal::new(GoalKind::Summon), 1.5));
        }
        options.push((Goal::new(GoalKind::Wealth), if has_value(Value::Wealth) { 1.0 } else { 0.3 }));
        options.push((Goal::new(GoalKind::Knowledge), (if has_value(Value::Knowledge) { 1.0 } else { 0.1 }) + b.openness.max(0.0) * 0.5));
        options.push((Goal::new(GoalKind::Fame), if has_value(Value::Glory) { 1.2 } else { 0.1 }));
        options.push((Goal::new(GoalKind::Faith), if has_value(Value::Faith) { 0.8 } else { 0.05 }));
        options.push((Goal::new(GoalKind::Family), if has_value(Value::Family) && spouse.is_some() { 1.0 } else { 0.2 }));
        options.push((Goal::new(GoalKind::Escape), (if has_value(Value::Freedom) { 0.6 } else { 0.1 }) + b.neuroticism.max(0.0) * 0.5));
        if crafty {
            options.push((Goal::new(GoalKind::Mastery), 0.8 + b.conscientiousness.max(0.0)));
        }
        let w: Vec<f32> = options.iter().map(|o| o.1).collect();
        let goal = options[rng.weighted(&w).unwrap_or(0)].0;
        s.npcs[ni].goal = goal;
    }
}
