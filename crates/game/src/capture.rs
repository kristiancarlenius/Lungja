//! Automated screenshot run, for checking the game without taking over the screen.
//!
//! `LUNGJA_CAPTURE=<dir>` opens the window off screen and without focus, waits for the world, then equips
//! weapons, swings and casts, opens the inventory and the map, saves a PNG of each, and quits.

use std::path::PathBuf;

use sim::items::{LEFT, RIGHT};

#[derive(Clone, Copy)]
pub enum Step {
    Wait(f32),
    /// Main menu: open character creation.
    NewGame,
    /// Character creation: pick a race and height.
    Character { race: &'static str, height: f32 },
    /// Character creation: start the game.
    Begin,
    /// Hold until the world is generated and joined.
    WaitForWorld,
    /// Put an item (by id in items.ron, or nothing) in a hand of a weapon set.
    Equip {
        set: u8,
        hand: usize,
        item: Option<&'static str>,
    },
    Select(u8),
    Press(usize),
    Release(usize),
    Inventory(bool),
    InventoryTab(usize),
    Map(bool),
    Shot(&'static str),
    Quit,
}

pub struct Script {
    pub dir: PathBuf,
    steps: Vec<Step>,
    next: usize,
    wait: f32,
}

impl Script {
    pub fn from_env() -> Option<Script> {
        let dir = PathBuf::from(std::env::var_os("LUNGJA_CAPTURE")?);
        if let Err(e) = std::fs::create_dir_all(&dir) {
            log::warn!("cannot create {}: {e}", dir.display());
            return None;
        }
        Some(Script {
            dir,
            steps: steps(),
            next: 0,
            wait: 0.0,
        })
    }

    /// Steps to perform this frame. Stops at a wait until it has passed.
    pub fn tick(&mut self, dt: f32, in_world: bool) -> Vec<Step> {
        self.wait -= dt;
        let mut out = Vec::new();
        while self.wait <= 0.0 && self.next < self.steps.len() {
            let s = self.steps[self.next];
            if matches!(s, Step::WaitForWorld) && !in_world {
                break;
            }
            self.next += 1;
            match s {
                Step::Wait(t) => self.wait = t,
                Step::WaitForWorld => {}
                // The picture is taken when this frame is drawn, so nothing else may change before then.
                Step::Shot(_) => {
                    out.push(s);
                    break;
                }
                _ => out.push(s),
            }
        }
        out
    }
}

fn steps() -> Vec<Step> {
    use Step::*;
    // Menus first: the main menu, then character creation as two races, then into the world as a goblin
    // so the screenshots show the low point of view.
    let mut v = vec![
        Wait(1.5),
        Shot("a_menu"),
        NewGame,
        Wait(0.5),
        Character { race: "dwarf", height: 1.32 },
        Wait(0.4),
        Shot("b_character_dwarf"),
        Character { race: "orc", height: 2.15 },
        Wait(0.4),
        Shot("c_character_orc"),
        Character { race: "goblin", height: 1.0 },
        Wait(0.2),
        Begin,
        Wait(0.4),
        Shot("d_loading"),
        WaitForWorld,
        Wait(8.0),
        Shot("00_world"),
    ];
    // One picture per weapon, in hand, then one mid swing or mid cast.
    // With LUNGJA_ALL_ITEMS the higher tiers can be equipped too.
    let showcase: [(&str, Option<&str>, &str); 12] = [
        ("01_longsword_shield", Some("oak_shield"), "iron_sword"),
        ("02_shortsword_fear", Some("fear"), "iron_shortsword"),
        ("03_dagger_axe", Some("iron_dagger"), "iron_axe"),
        ("04_mace_firebolt", Some("firebolt"), "iron_mace"),
        ("05_spear_blowpipe", Some("blowpipe"), "iron_spear"),
        ("06_greatsword", None, "steel_greatsword"),
        ("07_battleaxe", None, "emberite_battleaxe"),
        ("08_warhammer", None, "duskiron_warhammer"),
        ("09_crossbow", None, "light_crossbow"),
        ("09b_moonsilver_sword_shield", Some("moonsilver_shield"), "moonsilver_sword"),
        ("09c_starsteel_axe_mace", Some("starsteel_mace"), "starsteel_axe"),
        ("09d_seraphite_hellbrass", Some("hellbrass_sword"), "seraphite_sword"),
    ];
    for (k, (name, left, right)) in showcase.into_iter().enumerate() {
        let set = (k % 2) as u8;
        v.extend([
            Equip {
                set,
                hand: RIGHT,
                item: Some(right),
            },
            Equip {
                set,
                hand: LEFT,
                item: left,
            },
            Wait(0.4),
            Select(set),
            Wait(1.0),
            Shot(name),
        ]);
    }
    v.extend([
        Select(0),
        Equip {
            set: 0,
            hand: RIGHT,
            item: Some("iron_sword"),
        },
        Equip {
            set: 0,
            hand: LEFT,
            item: Some("firebolt"),
        },
        Wait(1.0),
        Press(RIGHT),
        Wait(0.2),
        Shot("10_swing"),
        Release(RIGHT),
        Wait(0.8),
        Press(LEFT),
        Wait(0.1),
        Shot("11_cast"),
        Release(LEFT),
        Wait(0.6),
        // The rolodex mid roll, then settled.
        Select(1),
        Wait(0.06),
        Shot("10b_rolodex_rolling"),
        Wait(0.6),
        Shot("10c_rolodex"),
        Select(0),
        Wait(0.6),
        Inventory(true),
        InventoryTab(0),
        Wait(0.5),
        Shot("12_inventory_weapons"),
        InventoryTab(1),
        Wait(0.3),
        Shot("13_inventory_armor"),
        InventoryTab(2),
        Wait(0.3),
        Shot("14_inventory_character"),
        Inventory(false),
        Map(true),
        Wait(1.5),
        Shot("15_map"),
        Map(false),
        Wait(0.3),
        Quit,
    ]);
    v
}
