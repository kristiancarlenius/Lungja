//! The player's pack: a grid of item slots, the armor worn on the body and the weapon sets.
//!
//! Armor is either in the pack or on the body, never both. Weapons and spells always stay in the pack; a weapon
//! set's hands only point at them, so the same weapon can be in several sets. Every change is a drag and drop
//! from one `Place` to another (or to nowhere, off the grid), checked here on the host.

use net::{PACK, Place, SETS};

use crate::items::{self, Hands, ItemDef, ItemId, Loadouts, RIGHT, Worn};

pub type Bag = Vec<Option<ItemId>>;

/// The pack a new character starts with: the weapons and spells of the starting sets, in set order.
pub fn starting_bag(loadouts: &Loadouts) -> Bag {
    let mut bag: Bag = Vec::with_capacity(PACK);
    for id in loadouts.iter().flatten().flatten() {
        if !bag.contains(&Some(*id)) {
            bag.push(Some(*id));
        }
    }
    bag.resize(bag.len().max(PACK), None);
    bag
}

/// A pack holding every item there is (the all-items dev option), in whole rows.
pub fn everything(worn: &Worn) -> Bag {
    let mut bag: Bag = (0..items::ITEMS.len() as ItemId).filter(|i| !worn.contains(&Some(*i)) && !items::ITEMS[*i as usize].natural()).map(Some).collect();
    let cols = PACK / 3;
    let len = bag.len().max(PACK).div_ceil(cols) * cols;
    bag.resize(len, None);
    bag
}

pub fn owns(bag: &Bag, worn: &Worn, id: ItemId) -> bool {
    bag.contains(&Some(id)) || worn.contains(&Some(id))
}

/// Puts an item in the first free slot. False if the pack is full (or it is already there).
pub fn stow(bag: &mut Bag, id: ItemId) -> bool {
    if bag.contains(&Some(id)) {
        return false;
    }
    match bag.iter_mut().find(|s| s.is_none()) {
        Some(slot) => {
            *slot = Some(id);
            true
        }
        None => false,
    }
}

/// The player's gear, borrowed together so a move can touch all of it.
pub struct Gear<'a> {
    pub bag: &'a mut Bag,
    pub worn: &'a mut Worn,
    pub loadouts: &'a mut Loadouts,
}

impl Gear<'_> {
    /// What is at a place. A two handed weapon fills both hands of its set; either hand finds it.
    pub fn at(&self, p: Place) -> Option<ItemId> {
        match p {
            Place::Bag(i) => self.bag.get(i as usize).copied().flatten(),
            Place::Worn(s) => self.worn.get(s as usize).copied().flatten(),
            Place::Hand { set, hand } => {
                let set = self.loadouts.get(set as usize)?;
                set.get(hand as usize).copied().flatten().or_else(|| set[RIGHT].filter(|&i| items::get(i).is_some_and(|d| d.hands == Hands::Two)))
            }
        }
    }

    fn valid(&self, p: Place) -> bool {
        match p {
            Place::Bag(i) => (i as usize) < self.bag.len(),
            Place::Worn(s) => (s as usize) < self.worn.len(),
            Place::Hand { set, hand } => (set as usize) < SETS && hand < 2,
        }
    }

    /// Takes a weapon out of a set's hand (both hands for a two handed one).
    fn clear_hand(&mut self, set: u8, hand: u8) {
        let s = &mut self.loadouts[set as usize];
        if s[RIGHT].and_then(items::get).is_some_and(|d| d.hands == Hands::Two) {
            *s = [None, None];
        } else {
            s[hand as usize] = None;
        }
    }

    /// Does a drag and drop from `from` to `to`; `None` is off the grid. `can_use` says whether the player has
    /// the skill or level for an item. Returns true if anything changed.
    pub fn apply(&mut self, from: Place, to: Option<Place>, can_use: impl Fn(&ItemDef) -> bool) -> bool {
        if !self.valid(from) || to.is_some_and(|t| !self.valid(t)) || Some(from) == to {
            return false;
        }
        let Some(id) = self.at(from) else { return false };
        let Some(def) = items::get(id) else { return false };
        let fits_worn = |s: u8, d: &ItemDef| d.armor().is_some_and(|(slot, _)| slot as usize == s as usize);
        match (from, to) {
            (Place::Bag(a), Some(Place::Bag(b))) => {
                self.bag.swap(a as usize, b as usize);
                true
            }
            (Place::Bag(a), Some(Place::Worn(s))) => {
                if !fits_worn(s, def) || !can_use(def) {
                    return false;
                }
                self.bag[a as usize] = self.worn[s as usize].take();
                self.worn[s as usize] = Some(id);
                true
            }
            (Place::Worn(s), Some(Place::Bag(b))) => {
                match self.bag[b as usize] {
                    None => {
                        self.bag[b as usize] = self.worn[s as usize].take();
                        true
                    }
                    // Dropped on another piece for the same spot: swap them.
                    Some(other) if items::get(other).is_some_and(|d| fits_worn(s, d) && can_use(d)) => {
                        self.bag[b as usize] = Some(id);
                        self.worn[s as usize] = Some(other);
                        true
                    }
                    Some(_) => self.take_off(s),
                }
            }
            (Place::Worn(s), None) => self.take_off(s),
            (Place::Bag(_), Some(Place::Hand { set, hand })) => {
                if def.hands == Hands::Worn || !can_use(def) {
                    return false;
                }
                let before = self.loadouts[set as usize];
                items::equip(&mut self.loadouts[set as usize], hand as usize, Some(id));
                before != self.loadouts[set as usize]
            }
            (Place::Hand { set: s1, hand: h1 }, Some(Place::Hand { set: s2, hand: h2 })) => {
                let before = *self.loadouts;
                self.clear_hand(s1, h1);
                items::equip(&mut self.loadouts[s2 as usize], h2 as usize, Some(id));
                if self.at(Place::Hand { set: s2, hand: h2 }) != Some(id) {
                    // It did not fit there (an off hand item in the right hand): leave everything as it was.
                    *self.loadouts = before;
                    return false;
                }
                true
            }
            (Place::Hand { set, hand }, None | Some(Place::Bag(_))) => {
                self.clear_hand(set, hand);
                true
            }
            _ => false,
        }
    }

    /// Takes off an armor piece into the first free pack slot. False if the pack is full.
    fn take_off(&mut self, s: u8) -> bool {
        let Some(id) = self.worn[s as usize] else { return false };
        if stow(self.bag, id) {
            self.worn[s as usize] = None;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::{ArmorSlot, LEFT, find, starting_loadouts, starting_worn};

    fn kit() -> (Bag, Worn, Loadouts) {
        let loadouts = starting_loadouts();
        (starting_bag(&loadouts), starting_worn(), loadouts)
    }

    #[test]
    fn starting_kit_leaves_room() {
        let (bag, worn, loadouts) = kit();
        assert_eq!(bag.len(), PACK);
        assert!(bag.iter().filter(|s| s.is_none()).count() >= 6, "the starting pack should have room for loot");
        for id in loadouts.iter().flatten().flatten() {
            assert!(owns(&bag, &worn, *id));
        }
    }

    #[test]
    fn armor_moves_between_pack_and_body() {
        let (mut bag, mut worn, mut loadouts) = kit();
        let head = ArmorSlot::Head as u8;
        let hood = worn[head as usize].unwrap();
        let mut g = Gear { bag: &mut bag, worn: &mut worn, loadouts: &mut loadouts };
        let free = g.bag.iter().position(|s| s.is_none()).unwrap() as u8;
        assert!(g.apply(Place::Worn(head), Some(Place::Bag(free)), |_| true));
        assert_eq!(g.bag[free as usize], Some(hood));
        assert_eq!(g.worn[head as usize], None);
        // A weapon does not go on the head.
        let sword = find("iron_sword").unwrap();
        let at = g.bag.iter().position(|s| *s == Some(sword)).unwrap() as u8;
        assert!(!g.apply(Place::Bag(at), Some(Place::Worn(head)), |_| true));
        // The hood goes back on.
        assert!(g.apply(Place::Bag(free), Some(Place::Worn(head)), |_| true));
        assert_eq!(g.worn[head as usize], Some(hood));
        assert_eq!(g.bag[free as usize], None);
    }

    #[test]
    fn one_weapon_in_many_sets() {
        let (mut bag, mut worn, mut loadouts) = kit();
        let sword = find("iron_sword").unwrap();
        let mut g = Gear { bag: &mut bag, worn: &mut worn, loadouts: &mut loadouts };
        let at = g.bag.iter().position(|s| *s == Some(sword)).unwrap() as u8;
        for set in 0..SETS as u8 {
            g.apply(Place::Bag(at), Some(Place::Hand { set, hand: RIGHT as u8 }), |_| true);
            assert_eq!(g.loadouts[set as usize][RIGHT], Some(sword));
        }
        // Still in the pack, once.
        assert_eq!(g.bag.iter().filter(|s| **s == Some(sword)).count(), 1);
        // Dragged out of a set, it leaves that set only.
        assert!(g.apply(Place::Hand { set: 2, hand: RIGHT as u8 }, None, |_| true));
        assert_eq!(g.loadouts[2][RIGHT], None);
        assert_eq!(g.loadouts[3][RIGHT], Some(sword));
    }

    #[test]
    fn locked_items_stay_put() {
        let (mut bag, mut worn, mut loadouts) = kit();
        let sword = find("iron_sword").unwrap();
        let mut g = Gear { bag: &mut bag, worn: &mut worn, loadouts: &mut loadouts };
        let at = g.bag.iter().position(|s| *s == Some(sword)).unwrap() as u8;
        let before = g.loadouts[5];
        assert!(!g.apply(Place::Bag(at), Some(Place::Hand { set: 5, hand: LEFT as u8 }), |_| false));
        assert_eq!(g.loadouts[5], before);
    }

    #[test]
    fn full_pack_refuses() {
        let mut bag: Bag = (0..PACK as ItemId).map(Some).collect();
        assert!(!stow(&mut bag, 500));
    }
}
