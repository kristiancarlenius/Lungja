use serde::{Deserialize, Serialize};

macro_rules! id {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub struct $name(pub u32);

        impl $name {
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }
    };
}

id!(/// Index into `races()`.
    RaceId);
id!(/// Index into `Society::regions`.
    RegionId);
id!(/// Index into `Society::factions`.
    FactionId);
id!(/// Index into `Society::sites`.
    SiteId);
id!(/// Index into `Society::orgs`.
    OrgId);
id!(/// Index into `Society::npcs`.
    NpcId);
id!(/// Index into `Society::camps`.
    CampId);
id!(/// A connected player. Assigned by the host, stable for a character across sessions.
    PlayerId);

/// Anything that can hold an opinion, be the target of one, or give a quest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Actor {
    Npc(NpcId),
    Org(OrgId),
    Faction(FactionId),
    Player(PlayerId),
}

/// Quests always come from a character, an organization or a faction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum QuestGiver {
    Npc(NpcId),
    Org(OrgId),
    Faction(FactionId),
}

impl From<QuestGiver> for Actor {
    fn from(g: QuestGiver) -> Actor {
        match g {
            QuestGiver::Npc(n) => Actor::Npc(n),
            QuestGiver::Org(o) => Actor::Org(o),
            QuestGiver::Faction(f) => Actor::Faction(f),
        }
    }
}

/// What a goal points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    Actor(Actor),
    Site(SiteId),
    Camp(CampId),
    Region(RegionId),
}
