use serde::{Deserialize, Serialize};

use super::ids::{Actor, CampId, SiteId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EventKind {
    Seeding,
    /// The War of the Seventh Hell and the Seraphine leaving.
    Myth,
    Founding,
    /// actors[0] beat actors[1].
    WarWon,
    /// Ongoing, actors are the sides.
    WarStarted,
    Alliance,
    Fealty,
    TradePact,
    OrgFounded,
    Feud,
    Raid,
    Succession,
    Discovery,
    /// A player's deed: a quest done.
    Deed,
    /// A war ended.
    Peace,
    /// A camp emptied of its people.
    Cleared,
}

/// One entry in the world's chronicle. The dialog system pulls these in as facts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    /// Relative to the present: -40 is forty years ago.
    pub year: i32,
    pub kind: EventKind,
    pub actors: Vec<Actor>,
    pub site: Option<SiteId>,
    pub camp: Option<CampId>,
    pub text: String,
}

impl Event {
    pub fn new(year: i32, kind: EventKind, actors: Vec<Actor>, text: String) -> Self {
        Event { year, kind, actors, site: None, camp: None, text }
    }

    pub fn at(mut self, site: SiteId) -> Self {
        self.site = Some(site);
        self
    }

    pub fn camp(mut self, camp: CampId) -> Self {
        self.camp = Some(camp);
        self
    }

    pub fn involves(&self, a: Actor) -> bool {
        self.actors.contains(&a)
    }
}

/// "40 years ago", "this year".
pub fn when(year: i32) -> String {
    match -year {
        ..=0 => "this year".into(),
        1 => "last year".into(),
        y => format!("{y} years ago"),
    }
}
