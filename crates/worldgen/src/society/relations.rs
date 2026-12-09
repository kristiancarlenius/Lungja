//! One directed graph for every relationship in the world: character to character, character to player,
//! organization to organization, faction to faction, and any mix. Worldgen fills it, the simulation keeps
//! changing it while you play (it is part of the save), so relations are never fixed.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::ids::{Actor, NpcId};

pub const MIN_OPINION: i16 = -100;
pub const MAX_OPINION: i16 = 100;

/// A typed tie, seen from the holder's side: `Parent` on (a, b) means a is b's parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Bond {
    // Family
    Parent,
    Child,
    Sibling,
    Spouse,
    // Personal
    Friend,
    Lover,
    Rival,
    /// A grudge between families. Inherited by children.
    Feud,
    Mentor,
    Student,
    Debtor,
    Creditor,
    // Between factions and organizations
    Ally,
    War,
    Overlord,
    Vassal,
    TradePact,
    /// Secretly funds or protects the other side.
    Patron,
    Client,
}

impl Bond {
    pub fn is_family(self) -> bool {
        matches!(self, Bond::Parent | Bond::Child | Bond::Sibling | Bond::Spouse)
    }

    /// The same tie seen from the other side.
    pub fn inverse(self) -> Bond {
        match self {
            Bond::Parent => Bond::Child,
            Bond::Child => Bond::Parent,
            Bond::Mentor => Bond::Student,
            Bond::Student => Bond::Mentor,
            Bond::Debtor => Bond::Creditor,
            Bond::Creditor => Bond::Debtor,
            Bond::Overlord => Bond::Vassal,
            Bond::Vassal => Bond::Overlord,
            Bond::Patron => Bond::Client,
            Bond::Client => Bond::Patron,
            b => b,
        }
    }

    /// Reads from the holder's side, followed by the other's name: "parent of", "owes money to".
    pub fn name(self) -> &'static str {
        match self {
            Bond::Parent => "parent of",
            Bond::Child => "child of",
            Bond::Sibling => "sibling of",
            Bond::Spouse => "married to",
            Bond::Friend => "friend of",
            Bond::Lover => "lover of",
            Bond::Rival => "rival of",
            Bond::Feud => "feuding with",
            Bond::Mentor => "mentor of",
            Bond::Student => "student of",
            Bond::Debtor => "owes money to",
            Bond::Creditor => "is owed money by",
            Bond::Ally => "allied with",
            Bond::War => "at war with",
            Bond::Overlord => "overlord of",
            Bond::Vassal => "vassal of",
            Bond::TradePact => "trades with",
            Bond::Patron => "secret patron of",
            Bond::Client => "secretly backed by",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Relation {
    /// -100 (hatred) to 100 (devotion).
    pub opinion: i16,
    pub bonds: Vec<Bond>,
}

impl Relation {
    pub fn has(&self, b: Bond) -> bool {
        self.bonds.contains(&b)
    }
}

/// Coarse reading of an opinion, for dialog prompts and AI decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Attitude {
    Hatred,
    Hostile,
    Wary,
    Neutral,
    Friendly,
    Devoted,
}

impl Attitude {
    pub fn of(opinion: i16) -> Attitude {
        match opinion {
            ..=-60 => Attitude::Hatred,
            -59..=-25 => Attitude::Hostile,
            -24..=-8 => Attitude::Wary,
            -7..=14 => Attitude::Neutral,
            15..=59 => Attitude::Friendly,
            _ => Attitude::Devoted,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Relations {
    edges: BTreeMap<(Actor, Actor), Relation>,
}

const FIRST: Actor = Actor::Npc(NpcId(0));

impl Relations {
    pub fn len(&self) -> usize {
        self.edges.len()
    }

    pub fn is_empty(&self) -> bool {
        self.edges.is_empty()
    }

    pub fn get(&self, from: Actor, to: Actor) -> Option<&Relation> {
        self.edges.get(&(from, to))
    }

    /// What `from` thinks of `to`, 0 if they have never met.
    pub fn opinion(&self, from: Actor, to: Actor) -> i16 {
        self.get(from, to).map_or(0, |r| r.opinion)
    }

    pub fn has_bond(&self, from: Actor, to: Actor, bond: Bond) -> bool {
        self.get(from, to).is_some_and(|r| r.has(bond))
    }

    fn entry(&mut self, from: Actor, to: Actor) -> &mut Relation {
        debug_assert_ne!(from, to, "an actor cannot relate to itself");
        self.edges.entry((from, to)).or_default()
    }

    pub fn set_opinion(&mut self, from: Actor, to: Actor, opinion: i16) {
        self.entry(from, to).opinion = opinion.clamp(MIN_OPINION, MAX_OPINION);
    }

    /// Changes an opinion and returns the new value.
    pub fn adjust(&mut self, from: Actor, to: Actor, delta: i16) -> i16 {
        let r = self.entry(from, to);
        r.opinion = r.opinion.saturating_add(delta).clamp(MIN_OPINION, MAX_OPINION);
        r.opinion
    }

    pub fn add_bond(&mut self, from: Actor, to: Actor, bond: Bond) {
        let r = self.entry(from, to);
        if !r.bonds.contains(&bond) {
            r.bonds.push(bond);
        }
    }

    pub fn remove_bond(&mut self, from: Actor, to: Actor, bond: Bond) {
        if let Some(r) = self.edges.get_mut(&(from, to)) {
            r.bonds.retain(|b| *b != bond);
        }
    }

    /// Adds `bond` on a -> b and its inverse on b -> a.
    pub fn bond_both(&mut self, a: Actor, b: Actor, bond: Bond) {
        self.add_bond(a, b, bond);
        self.add_bond(b, a, bond.inverse());
    }

    /// Everything `from` has an opinion about or a tie to.
    pub fn outgoing(&self, from: Actor) -> impl Iterator<Item = (Actor, &Relation)> {
        self.edges.range((from, FIRST)..).take_while(move |((f, _), _)| *f == from).map(|((_, t), r)| (*t, r))
    }

    /// Everyone tied to `from` by `bond`.
    pub fn with_bond(&self, from: Actor, bond: Bond) -> impl Iterator<Item = Actor> + '_ {
        self.outgoing(from).filter(move |(_, r)| r.has(bond)).map(|(t, _)| t)
    }

    pub fn iter(&self) -> impl Iterator<Item = (Actor, Actor, &Relation)> {
        self.edges.iter().map(|((a, b), r)| (*a, *b, r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::society::ids::{FactionId, PlayerId};

    #[test]
    fn opinions_are_directed_and_clamped() {
        let mut r = Relations::default();
        let (a, b) = (Actor::Npc(NpcId(1)), Actor::Player(PlayerId(0)));
        assert_eq!(r.adjust(a, b, 70), 70);
        assert_eq!(r.adjust(a, b, 70), MAX_OPINION);
        assert_eq!(r.opinion(b, a), 0);
    }

    #[test]
    fn outgoing_only_lists_own_edges() {
        let mut r = Relations::default();
        let (a, b, c) = (Actor::Npc(NpcId(0)), Actor::Npc(NpcId(1)), Actor::Faction(FactionId(0)));
        r.bond_both(a, b, Bond::Parent);
        r.set_opinion(b, c, 10);
        assert_eq!(r.outgoing(a).count(), 1);
        assert!(r.has_bond(b, a, Bond::Child));
        assert_eq!(r.with_bond(b, Bond::Child).collect::<Vec<_>>(), vec![a]);
        assert_eq!(r.outgoing(b).count(), 2);
    }
}
