//! Content definitions loaded from `data/*.ron`. The files are compiled in so worlds generate the same
//! everywhere; later a mod folder can replace them.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use super::ids::RaceId;
use crate::biome::Biome;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SiteKind {
    Capital,
    Town,
    Village,
    Hamlet,
    Fort,
    Mine,
    /// Orc outposts, goblin coves: a fortified camp that is the whole settlement.
    Camp,
}

impl SiteKind {
    /// Rough size class, used for population and for organization requirements.
    pub fn rank(self) -> u8 {
        match self {
            SiteKind::Camp | SiteKind::Hamlet => 0,
            SiteKind::Village | SiteKind::Mine | SiteKind::Fort => 1,
            SiteKind::Town => 2,
            SiteKind::Capital => 3,
        }
    }

    /// How many named, fully modeled people live there.
    pub fn notable_population(self) -> (u32, u32) {
        match self {
            SiteKind::Capital => (36, 50),
            SiteKind::Town => (18, 28),
            SiteKind::Village => (8, 14),
            SiteKind::Hamlet => (4, 7),
            SiteKind::Fort => (6, 10),
            SiteKind::Mine => (5, 9),
            SiteKind::Camp => (8, 14),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SiteKind::Capital => "capital",
            SiteKind::Town => "town",
            SiteKind::Village => "village",
            SiteKind::Hamlet => "hamlet",
            SiteKind::Fort => "fort",
            SiteKind::Mine => "mine",
            SiteKind::Camp => "camp",
        }
    }
}

/// What someone or something is working towards. Shared by factions, organizations, characters and camps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GoalKind {
    // Factions and organizations
    Conquer,
    Defend,
    Expand,
    Prosper,
    Unite,
    Avenge,
    Overthrow,
    Destroy,
    Monopoly,
    Influence,
    Knowledge,
    Relic,
    Isolation,
    Faith,
    Protect,
    // Characters
    Wealth,
    Power,
    Love,
    Revenge,
    Escape,
    Fame,
    Mastery,
    Duty,
    Freedom,
    Family,
    // Camps
    Raid,
    Hoard,
    Survive,
    /// Open the way for Zeverar's return (hellborn and the cults that serve them).
    Summon,
}

/// What a character cares about most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Value {
    Honor,
    Wealth,
    Faith,
    Family,
    Power,
    Knowledge,
    Freedom,
    Tradition,
    Nature,
    Glory,
}

/// Big Five personality, each axis from -1 to 1.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Big5 {
    pub openness: f32,
    pub conscientiousness: f32,
    pub extraversion: f32,
    pub agreeableness: f32,
    pub neuroticism: f32,
}

impl Big5 {
    pub fn axes(&self) -> [f32; 5] {
        [self.openness, self.conscientiousness, self.extraversion, self.agreeableness, self.neuroticism]
    }

    pub fn from_axes(a: [f32; 5]) -> Self {
        Big5 { openness: a[0], conscientiousness: a[1], extraversion: a[2], agreeableness: a[3], neuroticism: a[4] }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Habitat {
    pub biomes: Vec<(Biome, f32)>,
    pub water: f32,
    pub max_slope: f32,
    pub min_height: f32,
    pub max_height: f32,
}

impl Habitat {
    pub fn biome(&self, b: Biome) -> f32 {
        self.biomes.iter().find(|(x, _)| *x == b).map_or(0.0, |(_, w)| *w)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct SiteRule {
    pub kind: SiteKind,
    pub count: (u32, u32),
}

#[derive(Debug, Clone, Deserialize)]
pub struct FactionRules {
    pub kind: String,
    pub count: (u32, u32),
    pub per_km2: f32,
    pub reach: f32,
    pub ruler: (String, String),
    pub site_leader: (String, String),
    pub names: Vec<String>,
    pub sites: Vec<SiteRule>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Temperament {
    pub big5: Big5,
    pub aggression: f32,
    pub values: Vec<(Value, f32)>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NameStyle {
    pub given_start: Vec<String>,
    pub male_end: Vec<String>,
    pub female_end: Vec<String>,
    pub family_start: Vec<String>,
    pub family_end: Vec<String>,
    pub family_format: String,
    pub place_start: Vec<String>,
    pub place_end: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RaceDef {
    pub id: String,
    /// Can be chosen at character creation.
    #[serde(default)]
    pub playable: bool,
    /// Shortest and tallest adult, in meters.
    pub height: (f32, f32),
    pub name: String,
    pub plural: String,
    pub adjective: String,
    pub lifespan: u16,
    pub adult_age: u16,
    pub habitat: Habitat,
    pub factions: FactionRules,
    pub temperament: Temperament,
    pub attitudes: Vec<(String, i16)>,
    pub occupations: Vec<(String, f32)>,
    pub names: NameStyle,
}

impl RaceDef {
    pub fn attitude_to(&self, other: &RaceDef) -> i16 {
        if other.id == self.id {
            return 0;
        }
        self.attitudes.iter().find(|(r, _)| *r == other.id).map_or(0, |(_, v)| *v)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OrgKind {
    Criminal,
    Arcane,
    Trade,
    Labor,
    Faith,
    Law,
    Martial,
    Nature,
    Cult,
}

/// How the faction an organization lives in treats it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Standing {
    Sanctioned,
    #[default]
    Tolerated,
    Outlawed,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OrgTemplate {
    pub id: String,
    pub kind: OrgKind,
    pub races: Vec<(String, f32)>,
    pub min_site: SiteKind,
    #[serde(default)]
    pub prefer_site: Option<SiteKind>,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub standing: Standing,
    pub names: Vec<String>,
    pub adj: Vec<String>,
    pub noun: Vec<String>,
    pub ranks: Vec<String>,
    pub members: (u32, u32),
    pub goals: Vec<(GoalKind, f32)>,
    #[serde(default)]
    pub rivals: Vec<String>,
    #[serde(default)]
    pub allies: Vec<String>,
    #[serde(default)]
    pub occupations: Vec<String>,
    #[serde(default)]
    pub bias: Big5,
}

impl OrgTemplate {
    pub fn chance_for(&self, race: &RaceDef) -> f32 {
        self.races.iter().find(|(r, _)| *r == race.id).map_or(0.0, |(_, p)| *p)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct ShaperDef {
    pub name: String,
    pub title: String,
    pub domain: String,
    pub favours: Vec<(String, f32)>,
}

impl ShaperDef {
    pub fn favour(&self, race: &RaceDef) -> f32 {
        self.favours.iter().find(|(r, _)| *r == race.id).map_or(1.0, |(_, f)| *f)
    }
}

/// The War of the Seventh Hell: Zeverar's host against the Seraphine.
#[derive(Debug, Clone, Deserialize)]
pub struct WarDef {
    pub name: String,
    pub enemy: String,
    pub enemy_title: String,
    pub realm: String,
    pub host: String,
    /// Race id of the host's soldiers in races.ron.
    pub race: String,
    pub titles: Vec<String>,
    pub fall: Vec<String>,
}

/// A faith shared by every world.
#[derive(Debug, Clone, Deserialize)]
pub struct FaithDef {
    pub name: String,
    pub worships: String,
    pub creed: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LoreDef {
    pub creators: String,
    pub creator: String,
    pub myth: String,
    pub shapers: Vec<ShaperDef>,
    pub war: WarDef,
    /// The church of the Seraphine.
    pub church: FaithDef,
    /// What the cults believe.
    pub cults: FaithDef,
    pub world_start: Vec<String>,
    pub world_end: Vec<String>,
    pub age_adjectives: Vec<String>,
    pub ruin_names: Vec<String>,
}

static RACES: LazyLock<Vec<RaceDef>> = LazyLock::new(|| ron::from_str(include_str!("../../../../data/races.ron")).unwrap_or_else(|e| panic!("data/races.ron is invalid: {e}")));
static ORGS: LazyLock<Vec<OrgTemplate>> =
    LazyLock::new(|| ron::from_str(include_str!("../../../../data/organizations.ron")).unwrap_or_else(|e| panic!("data/organizations.ron is invalid: {e}")));
static LORE: LazyLock<LoreDef> = LazyLock::new(|| ron::from_str(include_str!("../../../../data/lore.ron")).unwrap_or_else(|e| panic!("data/lore.ron is invalid: {e}")));

pub fn races() -> &'static [RaceDef] {
    &RACES
}

pub fn race(id: RaceId) -> &'static RaceDef {
    &RACES[id.index()]
}

pub fn race_by_name(id: &str) -> Option<RaceId> {
    RACES.iter().position(|r| r.id == id).map(|k| RaceId(k as u32))
}

pub fn org_templates() -> &'static [OrgTemplate] {
    &ORGS
}

pub fn lore() -> &'static LoreDef {
    &LORE
}
