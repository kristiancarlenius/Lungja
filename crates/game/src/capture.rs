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
    /// Stand in front of a row of the art gallery (LUNGJA_GALLERY).
    Gallery(usize),
    /// Go and look at a kind of place.
    Spot(crate::gallery::Spot),
    /// Set the time of day (0 midnight, 0.5 noon).
    Time(f32),
    /// Turn vsync on or off (off to measure frame rate).
    Vsync(bool),
    /// Turn the renderer's culling on or off, to compare.
    Culling(bool),
    /// Write frame rate and what was drawn to the log, under a name.
    Perf(&'static str),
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
    /// A drag and drop in the inventory, as the host receives it.
    Move(net::Place, Option<net::Place>),
    InventoryTab(usize),
    Map(bool),
    Shot(&'static str),
    /// Walk up to the nearest person in town and start talking.
    TalkNearest,
    /// Talk to the n-th nearest person (0 is the nearest).
    TalkNth(usize),
    /// Take every quest offered in the open conversation.
    AcceptOffers,
    /// Save the world (F5).
    Save,
    /// Force how hard it rains or snows, or `None` for the world's own weather.
    Weather(Option<f32>),
    /// Force a kind of sky, or `None` for the world's own.
    Sky(Option<worldgen::weather::Sky>),
    /// Look this way (yaw, pitch).
    View(f32, f32),
    /// Look up or down, keeping the heading.
    Pitch(f32),
    /// Crouch, or stand.
    Crouch(bool),
    /// Fly a bird by these (pitch, roll, throttle) instead of the mouse; None hands back control. On the ground a
    /// throttle above zero takes off.
    Autopilot(Option<(f32, f32, f32)>),
    /// Back to your own shape.
    Unshift,
    /// Turn the view by this much (radians), keeping the pitch.
    Turn(f32),
    /// Ride by these (ahead: -1 back, 1 on, 2 gallop; turn -1 to 1) instead of the keys; None hands them back.
    Reins(Option<(f32, f32)>),
    Dismount,
    /// Stand beside the nearest free one of these, looking at it; with `true`, get on it.
    NearSteed(net::CreatureKind, bool),
    /// Stand by the road, watching the nearest coach that travels it.
    WatchCoach,
    /// Stand by the start of the longest coach road (where its coach sets off).
    RoadStart,
    /// Stand by the nearest chest or barrel and open it.
    OpenNearest(net::EntityKind),
    TakeAll,
    CloseContainer,
    /// Continue the newest save, as the main menu's Continue does.
    LoadLatest,
    Journal(bool),
    /// Open or close the Escape menu.
    Pause(bool),
    /// How surfaces are drawn: 0 painted, 1 photo textures, 2 pixel art.
    Textures(u32),
    /// Say something in the open conversation.
    Say(&'static str),
    /// End the conversation.
    Leave,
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
            steps: if std::env::var_os("LUNGJA_PERF").is_some() {
                perf_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("weather") {
                weather_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("riding") {
                riding_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("druid") {
                druid_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("spells") {
                spell_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("country") {
                country_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("sky") {
                sky_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("nature") {
                nature_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("save") {
                save_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("load") {
                load_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("quests") {
                quest_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("talk") {
                talk_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("looks") {
                looks_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("lake") {
                lake_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("pause") {
                pause_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("inventory") {
                inventory_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("characters") {
                character_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("bestiary") {
                bestiary_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("goblins") {
                goblin_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("orcs") {
                orc_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("city") {
                city_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("hold") {
                hold_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("seams") {
                seams_steps()
            } else if std::env::var("LUNGJA_GALLERY").as_deref() == Ok("town") {
                town_steps()
            } else if std::env::var_os("LUNGJA_GALLERY").is_some() {
                gallery_steps()
            } else {
                steps()
            },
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

/// Performance: frame rate and draw counts at a few places, with culling off and on.
fn perf_steps() -> Vec<Step> {
    use crate::gallery::Spot;
    use Step::*;
    let mut v = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Vsync(false), Wait(6.0)];
    for (spot, name) in [(Spot::Town, "town"), (Spot::Forest, "forest"), (Spot::Plains, "plains"), (Spot::River, "river"), (Spot::Mountain, "mountain")] {
        v.extend([Spot(spot), Wait(5.0), Culling(false), Wait(2.5), Perf(name), Culling(true), Wait(2.5), Perf(name), Shot(name)]);
    }
    v.push(Quit);
    v
}

/// Thick forest, tall grass plains, and a camp fire, each shot twice a moment apart to show the wind and flames
/// moving.
fn nature_steps() -> Vec<Step> {
    use crate::gallery::{CampSpot, Spot};
    use Step::*;
    let mut steps = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(3.0)];
    for (spot, name) in [(Spot::Forest, "n_forest"), (Spot::Plains, "n_plains"), (Spot::Camp(CampSpot::Fire), "n_fire")] {
        steps.extend([Spot(spot), Wait(6.0), Shot(name), Wait(0.35), Shot(Box::leak(format!("{name}_b").into_boxed_str()))]);
    }
    steps.push(Quit);
    steps
}

/// Weather: rain on the plains and in town, snow on a snowfield, at day and dusk.
fn weather_steps() -> Vec<Step> {
    use crate::gallery::Spot;
    use Step::*;
    let mut steps = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(3.0), Weather(Some(1.0))];
    for (spot, name) in [(Spot::Plains, "w_rain_plains"), (Spot::Town, "w_rain_town"), (Spot::Snowfield, "w_snow")] {
        steps.extend([Spot(spot), Wait(5.0), Shot(name)]);
    }
    steps.extend([Weather(Some(0.4)), Wait(2.0), Shot("w_light_snow"), Weather(Some(0.0)), Wait(1.0), Shot("w_clear_snow"), Quit]);
    steps
}

/// The sky through a day and in each weather: sunny, clear and overcast at noon, a sunny sunset, a clear night with
/// the moon and the stars, the milky way overhead, an overcast night, and dawn. On the plains, looking east (+x).
fn sky_steps() -> Vec<Step> {
    use crate::gallery::Spot;
    use std::f32::consts::FRAC_PI_2;
    use worldgen::weather::Sky as K;
    use Step::*;
    let (east, west) = (FRAC_PI_2, -FRAC_PI_2);
    let mut v = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(3.0), Spot(Spot::Plains), Wait(4.0)];
    let views: [(&str, K, f32, f32, f32); 10] = [
        ("k_sunny_noon", K::Sunny, 0.5, east, 0.25),
        ("k_clear_noon", K::Clear, 0.5, east, 0.25),
        ("k_overcast_noon", K::Overcast, 0.5, east, 0.15),
        ("k_sunny_afternoon", K::Sunny, 0.72, west, 0.12),
        ("k_sunset", K::Sunny, 0.865, west, 0.08),
        ("k_dusk", K::Clear, 0.9, west, 0.2),
        ("k_night_moon", K::Clear, 0.95, east, 0.7),
        ("k_night_stars", K::Clear, 0.0, 0.0, 1.0),
        ("k_night_overcast", K::Overcast, 0.0, east, 0.3),
        ("k_dawn", K::Sunny, 0.13, east, 0.1),
    ];
    for (name, kind, time, yaw, pitch) in views {
        v.extend([Sky(Some(kind)), Time(time), View(yaw, pitch), Wait(1.5), Shot(name)]);
    }
    v.push(Quit);
    v
}

/// Elementalism and sneaking, on open ground at noon (run with LUNGJA_ALL_ITEMS=1, so every spell can be
/// used): a fireball in flight and bursting, a Fire Cast's jet, an ice cone, a spray of stones, a Meteor aimed,
/// falling and bursting, and the sneaking eye while crouched.
fn spell_steps() -> Vec<Step> {
    use crate::gallery::Spot;
    use Step::*;
    let r = sim::items::RIGHT;
    let mut v = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(3.0), Time(0.45), Sky(Some(worldgen::weather::Sky::Sunny)), Spot(Spot::Plains), Wait(3.0)];
    let cast = |v: &mut Vec<Step>, item: &'static str| v.extend([Equip { set: 0, hand: r, item: Some(item) }, Select(0), Wait(0.8)]);
    cast(&mut v, "firebolt");
    v.extend([Pitch(0.12), Press(r), Wait(0.1), Release(r), Wait(0.15), Shot("m_fireball_flight"), Wait(0.45), Shot("m_fireball_burst"), Wait(0.2), Shot("m_fireball_burst_2"), Wait(1.5)]);
    cast(&mut v, "firecast");
    v.extend([Pitch(-0.05), Press(r), Wait(0.9), Shot("m_firecast"), Release(r), Wait(0.8)]);
    cast(&mut v, "frostbite");
    v.extend([Pitch(0.02), Press(r), Wait(0.08), Release(r), Wait(0.06), Shot("m_ice_cone"), Wait(1.5)]);
    cast(&mut v, "stones");
    v.extend([Pitch(-0.02), Press(r), Wait(0.06), Release(r), Wait(0.05), Shot("m_stones"), Wait(1.2)]);
    cast(&mut v, "meteor");
    v.extend([Pitch(-0.22), Press(r), Wait(0.8), Shot("m_meteor_aim"), Release(r), Wait(0.1), Pitch(0.05), Wait(0.6), Shot("m_meteor_fall"), Wait(0.35), Shot("m_meteor_burst"), Wait(0.25), Shot("m_meteor_burst_2"), Wait(2.0)]);
    cast(&mut v, "wind");
    v.extend([Pitch(-0.03), Press(r), Wait(0.06), Release(r), Wait(0.2), Shot("m_wind"), Wait(1.5)]);
    cast(&mut v, "healing_circle");
    v.extend([Pitch(-0.35), Press(r), Wait(0.06), Release(r), Wait(0.35), Shot("m_heal_circle"), Wait(1.5)]);
    cast(&mut v, "ward");
    v.extend([Press(r), Wait(0.06), Release(r), Wait(0.3), Shot("m_ward"), Wait(1.0), Pitch(-0.05), Wait(0.5), Shot("m_ward_hud")]);
    v.extend([Pitch(-0.05), Crouch(true), Wait(1.0), Shot("m_crouched"), Crouch(false), Quit]);
    v
}

/// Horses, donkeys and coaches at noon: the horses grazing by a town's fields, riding one (canter, gallop, a turn,
/// getting off), the coach by the gate and driving it, a donkey at a hamlet and riding it, and a coach on its road.
fn riding_steps() -> Vec<Step> {
    use crate::gallery::{CountrySpot, Spot};
    use net::CreatureKind as K;
    use Step::*;
    let mut v = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(3.0), Time(0.45), Sky(Some(worldgen::weather::Sky::Sunny))];
    v.extend([Spot(Spot::Country(CountrySpot::Farms)), Wait(3.0), NearSteed(K::Horse, false), Wait(1.0), Shot("r_horses")]);
    v.extend([NearSteed(K::Horse, true), Wait(1.0), Pitch(-0.2), Wait(0.5), Shot("r_mounted")]);
    v.extend([Reins(Some((1.0, 0.0))), Wait(3.0), Shot("r_canter"), Reins(Some((2.0, 0.0))), Wait(3.0), Shot("r_gallop"), Reins(Some((2.0, 1.0))), Wait(1.0), Shot("r_turn")]);
    v.extend([Reins(Some((0.0, 0.0))), Wait(3.0), Reins(None), Dismount, Wait(1.5), Shot("r_dismounted")]);
    v.extend([Spot(Spot::Gate), Wait(3.0), NearSteed(K::Carriage, false), Wait(1.0), Shot("r_coach"), NearSteed(K::Carriage, true), Wait(1.0), Pitch(-0.15)]);
    v.extend([Reins(Some((1.0, 0.0))), Wait(4.0), Shot("r_driving"), Reins(Some((1.0, 0.6))), Wait(2.0), Shot("r_driving_turn"), Reins(None), Dismount, Wait(1.0)]);
    v.extend([Spot(Spot::Country(CountrySpot::Hamlet)), Wait(3.0), NearSteed(K::Donkey, false), Wait(1.0), Shot("r_donkey"), NearSteed(K::Donkey, true), Wait(1.0), Reins(Some((1.0, 0.3))), Wait(2.5), Shot("r_donkey_ride"), Reins(None), Dismount]);
    v.extend([RoadStart, Wait(12.0), WatchCoach, Wait(1.5), Shot("r_coach_road"), Quit]);
    v
}

/// Druidry on open ground at noon (run with LUNGJA_ALL_ITEMS=1): the bear standing and striking, the wolf from
/// behind and the side, and the bird on the ground, taking off, climbing, banking, gliding, diving and stalling.
fn druid_steps() -> Vec<Step> {
    use crate::gallery::Spot;
    use Step::*;
    let (l, r) = (sim::items::LEFT, sim::items::RIGHT);
    let mut v = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(3.0), Time(0.45), Sky(Some(worldgen::weather::Sky::Sunny)), Spot(Spot::Plains), Wait(3.0)];
    let shift = |v: &mut Vec<Step>, item: &'static str| v.extend([Unshift, Wait(0.5), Equip { set: 0, hand: r, item: Some(item) }, Select(0), Wait(0.5), Press(r), Wait(0.1), Release(r), Wait(1.5)]);
    shift(&mut v, "bear_form");
    v.extend([Pitch(-0.25), Wait(0.3), Shot("d_bear"), Press(l), Wait(0.25), Shot("d_bear_strike"), Release(l), Wait(1.0)]);
    shift(&mut v, "wolf_form");
    v.extend([Pitch(-0.2), Wait(0.3), Shot("d_wolf"), Turn(1.4), Wait(0.5), Shot("d_wolf_side"), Turn(-1.4)]);
    shift(&mut v, "bird_form");
    // Away from the hillside the spot looks up at, then off.
    v.extend([Pitch(-0.3), Wait(0.3), Shot("d_bird_ground"), Turn(std::f32::consts::PI), Wait(0.3)]);
    v.extend([Autopilot(Some((0.0, 0.0, 1.0))), Wait(1.2), Shot("d_bird_takeoff"), Autopilot(Some((0.04, 0.0, 1.0))), Wait(6.0), Shot("d_bird_climb")]);
    // At the top of the climb: pull into a stall, then let go and let the nose drop until it flies again.
    v.extend([Autopilot(Some((1.0, 0.0, 0.0))), Wait(1.6), Shot("d_bird_stall"), Autopilot(Some((0.0, 0.0, 0.6))), Wait(3.0), Shot("d_bird_recovered")]);
    // A turn: roll into a bank of about 40 degrees, pull through it, roll level again.
    v.extend([Autopilot(Some((0.0, 0.45, 0.8))), Wait(0.5), Autopilot(Some((0.15, 0.0, 0.8))), Wait(1.0), Shot("d_bird_bank"), Wait(1.0), Autopilot(Some((0.0, -0.45, 0.8))), Wait(0.5)]);
    v.extend([Autopilot(Some((0.0, 0.0, 0.0))), Wait(3.0), Shot("d_bird_glide"), Autopilot(Some((-0.35, 0.0, 0.0))), Wait(1.2), Shot("d_bird_dive"), Autopilot(Some((0.3, 0.0, 0.6))), Wait(2.0)]);
    v.extend([Autopilot(None), Quit]);
    v
}

/// The country between the towns: farmland and a windmill, a hamlet, a road bridge from beside and on it, a gorge,
/// a mountain trail and a coastal range. LUNGJA_ONLY=<name> keeps the views whose name has it.
fn country_steps() -> Vec<Step> {
    use crate::gallery::{CountrySpot as C, Spot};
    use Step::*;
    let only = std::env::var("LUNGJA_ONLY").ok();
    let mut v = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(3.0), Time(0.45), Sky(Some(worldgen::weather::Sky::Sunny))];
    for (spot, name) in [
        (C::Farms, "c_farms"),
        (C::Windmill, "c_windmill"),
        (C::Hamlet, "c_hamlet"),
        (C::Bridge, "c_bridge"),
        (C::OnBridge, "c_on_bridge"),
        (C::Gorge, "c_gorge"),
        (C::Trail, "c_trail"),
        (C::Coast, "c_coast"),
    ] {
        if only.as_deref().is_none_or(|o| name.contains(o)) {
            v.extend([Spot(Spot::Country(spot)), Wait(5.0), Shot(name)]);
        }
    }
    v.push(Quit);
    v
}

/// Saving: a new game, a quest taken, a save, and quit (which saves again). Run `load` after it.
fn save_steps() -> Vec<Step> {
    use crate::gallery::Spot;
    use Step::*;
    let mut steps = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(4.0), Spot(Spot::Town), Wait(3.0)];
    for k in 0..4 {
        steps.extend([TalkNth(k), Wait(1.5), AcceptOffers, Wait(0.6), Leave, Wait(0.4)]);
    }
    steps.extend([Save, Wait(2.0), Shot("s_saved"), Quit]);
    steps
}

/// Loading: continue the newest save, as the main menu's Continue does, and look at the journal.
fn load_steps() -> Vec<Step> {
    use Step::*;
    vec![Wait(0.5), LoadLatest, WaitForWorld, Wait(4.0), Shot("l_loaded"), Journal(true), Wait(0.6), Shot("l_journal"), Quit]
}

/// Quests: ask around town and take what people offer, then the journal, the map with the followed quest, and
/// the compass marker.
fn quest_steps() -> Vec<Step> {
    use crate::gallery::Spot;
    use Step::*;
    let mut steps = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(4.0), Spot(Spot::Town), Wait(3.0)];
    for k in 0..8 {
        steps.extend([TalkNth(k), Wait(1.5)]);
        if k == 0 {
            steps.push(Shot("q_offer"));
        }
        steps.extend([AcceptOffers, Wait(0.6)]);
        if k == 0 {
            steps.push(Shot("q_accepted"));
        }
        steps.extend([Leave, Wait(0.4)]);
    }
    steps.extend([
        Wait(1.0),
        Shot("q_hud"),
        Journal(true),
        Wait(0.6),
        Shot("q_journal"),
        Journal(false),
        Map(true),
        Wait(0.6),
        Shot("q_map"),
        Map(false),
        Quit,
    ]);
    steps
}

/// Dialog: walk up to someone in town, hear their greeting, ask two things, leave, and talk to someone else.
fn talk_steps() -> Vec<Step> {
    use crate::gallery::Spot;
    use Step::*;
    vec![
        NewGame,
        Wait(0.3),
        Begin,
        WaitForWorld,
        Wait(4.0),
        Spot(Spot::Town),
        Wait(4.0),
        Shot("t_town"),
        TalkNearest,
        Wait(9.0),
        Shot("t_greet"),
        Say("Good day to you. What is your trade, and how is business?"),
        Wait(9.0),
        Shot("t_trade"),
        Say("Is there any danger around here a traveller should know about?"),
        Wait(9.0),
        Shot("t_danger"),
        Leave,
        Wait(6.0),
        Shot("t_after"),
        Quit,
    ]
}

/// Art review: every row of the gallery, then places in the world by day and the town by night.
/// Character review: the gallery's row of rigged characters, a closer look, then skeletons in the crypt.
/// The equipment screen as a new character sees it, then after a few drags: the hood taken off into the pack, the
/// sword put into the last weapon set too, the spear into the fifth, a pack item moved; then the character tab.
/// The same places painted, with photo textures and as pixel art.
fn looks_steps() -> Vec<Step> {
    use crate::gallery::Spot;
    use Step::*;
    let mut steps = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(3.0), Time(0.4)];
    let spots = [
        (Spot::Town, "town"),
        (Spot::Market, "market"),
        (Spot::Room, "room"),
        (Spot::Inn, "inn"),
        (Spot::Plains, "plains"),
        (Spot::Forest, "forest"),
        (Spot::Lake, "lake"),
        (Spot::Mountain, "mountain"),
        (Spot::Snowfield, "snow"),
    ];
    // LUNGJA_LOOKS=all compares every style; otherwise photo textures only.
    let styles: &[(u32, &str)] = if std::env::var("LUNGJA_LOOKS").as_deref() == Ok("all") { &[(0, "painted"), (1, "photo"), (2, "pixel")] } else { &[(1, "photo")] };
    for (spot, name) in spots {
        steps.extend([Spot(spot), Wait(6.0)]);
        for &(style, look) in styles {
            steps.extend([Textures(style), Wait(0.3), Shot(Box::leak(format!("t_{name}_{look}").into_boxed_str()))]);
        }
    }
    steps.push(Quit);
    steps
}

/// A lake shore by day.
fn lake_steps() -> Vec<Step> {
    use crate::gallery::Spot;
    use Step::*;
    vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(3.0), Time(0.42), Spot(Spot::Lake), Wait(7.0), Shot("l_lake"), Quit]
}

/// The Escape menu over the world, and its settings page.
fn pause_steps() -> Vec<Step> {
    use Step::*;
    vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(3.0), Pause(true), Wait(0.5), Shot("p_pause"), Pause(false), Wait(0.5), Shot("p_resumed"), Quit]
}

fn inventory_steps() -> Vec<Step> {
    use Step::*;
    use net::Place;
    let hand = |set: u8, hand: u8| Some(Place::Hand { set, hand });
    vec![
        NewGame,
        Wait(0.3),
        Begin,
        WaitForWorld,
        Wait(3.0),
        Inventory(true),
        Wait(0.5),
        Shot("i_equipment"),
        Move(Place::Worn(0), None),
        Move(Place::Bag(1), hand(5, 1)),
        Move(Place::Hand { set: 3, hand: 1 }, None),
        Wait(0.6),
        Shot("i_equipment_moved"),
        InventoryTab(1),
        Wait(0.4),
        Shot("i_character"),
        Inventory(false),
        // Looting: a barrel in town, then a chest.
        Spot(crate::gallery::Spot::Market),
        Wait(2.0),
        OpenNearest(net::EntityKind::Barrel),
        Wait(1.0),
        Shot("i_barrel"),
        CloseContainer,
        OpenNearest(net::EntityKind::Chest),
        Wait(1.5),
        Shot("i_chest"),
        TakeAll,
        Wait(0.6),
        Shot("i_chest_taken"),
        CloseContainer,
        Quit,
    ]
}

fn character_steps() -> Vec<Step> {
    use Step::*;
    let mut v = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(5.0)];
    if std::env::var("LUNGJA_START_AT").as_deref() == Ok("skeletons") {
        // In a crypt room: the skeletons notice the player and come at the camera.
        for (k, wait) in [1.0f32, 1.5, 1.0, 1.0, 1.5].into_iter().enumerate() {
            v.extend([Wait(wait), Shot(["c_crypt_a", "c_crypt_b", "c_crypt_c", "c_crypt_d", "c_crypt_e"][k])]);
        }
        v.push(Quit);
        return v;
    }
    for t in [0.0f32, 0.7, 1.4] {
        v.extend([Gallery(15), Wait(if t == 0.0 { 2.0 } else { 0.7 }), Shot(["c_row_a", "c_row_b", "c_row_c"][(t / 0.7) as usize])]);
    }
    v.push(Quit);
    v
}

/// Bestiary review: each beast and monster up close, then the races' warriors, mages and assassins. Each picture
/// is taken twice, a moment apart, to catch them between moves. LUNGJA_ONLY=<n> keeps the views whose name has it.
fn bestiary_steps() -> Vec<Step> {
    use Step::*;
    const NAMES: [&str; 19] = [
        "b_rat", "b_giant_rat", "b_wolf", "b_dire_wolf", "b_bear", "b_polar_bear", "b_pixie", "b_ghoul", "b_serpent", "b_troll_young", "b_troll_teen", "b_troll_adult", "b_dragon_ruby",
        "b_dragon_emerald", "b_troll_king", "b_warden", "b_warriors", "b_mages", "b_assassins",
    ];
    const LATER: [&str; 19] = [
        "b_rat_2", "b_giant_rat_2", "b_wolf_2", "b_dire_wolf_2", "b_bear_2", "b_polar_bear_2", "b_pixie_2", "b_ghoul_2", "b_serpent_2", "b_troll_young_2", "b_troll_teen_2",
        "b_troll_adult_2", "b_dragon_ruby_2", "b_dragon_emerald_2", "b_troll_king_2", "b_warden_2", "b_warriors_2", "b_mages_2", "b_assassins_2",
    ];
    let only = std::env::var("LUNGJA_ONLY").ok();
    let mut v = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(6.0)];
    for (k, name) in NAMES.iter().enumerate() {
        if only.as_deref().is_none_or(|o| name.contains(o)) {
            v.extend([Gallery(16 + k), Wait(1.5), Shot(name), Wait(1.6), Shot(LATER[k])]);
        }
    }
    v.push(Quit);
    v
}

/// Goblin cove review: the two prop rows, then the gate, the boardwalks, the boss's shack, a shack and the banks.
fn goblin_steps() -> Vec<Step> {
    use crate::gallery::{CoveSpot, Spot};
    use Step::*;
    let only = std::env::var("LUNGJA_ONLY").ok();
    let mut v = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(5.0), Gallery(13), Wait(2.0), Shot("g_props_a"), Gallery(14), Wait(1.0), Shot("g_props_b")];
    let spots = [
        (CoveSpot::Gate, "g_gate"),
        (CoveSpot::Causeway, "g_causeway"),
        (CoveSpot::Boss, "g_boss"),
        (CoveSpot::BossInside, "g_boss_inside"),
        (CoveSpot::Shack, "g_shack"),
        (CoveSpot::ShackInside, "g_shack_inside"),
        (CoveSpot::Walks, "g_walks"),
        (CoveSpot::Dock, "g_dock"),
        (CoveSpot::Workshop, "g_workshop"),
        (CoveSpot::Shaman, "g_shaman"),
    ];
    for (spot, name) in spots {
        if only.as_deref().is_none_or(|o| name.contains(o)) {
            v.extend([Spot(Spot::Cove(spot)), Wait(4.0), Shot(name)]);
        }
    }
    if only.is_none() {
        v.extend([Time(0.93), Spot(Spot::Cove(CoveSpot::Causeway)), Wait(3.0), Shot("g_causeway_night"), Spot(Spot::Cove(CoveSpot::Shaman)), Wait(2.0), Shot("g_shaman_night")]);
    }
    v.push(Quit);
    v
}

/// Orc stronghold review: the two prop rows, then outside, on the walls and through the first stronghold.
fn orc_steps() -> Vec<Step> {
    use crate::gallery::{CampSpot, Spot};
    use Step::*;
    let only = std::env::var("LUNGJA_ONLY").ok();
    let mut v = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(5.0), Gallery(11), Wait(2.0), Shot("o_props_a"), Gallery(12), Wait(1.0), Shot("o_props_b")];
    let spots = [
        (CampSpot::Gate, "o_gate"),
        (CampSpot::GateTower, "o_gate_tower"),
        (CampSpot::Wall, "o_wall"),
        (CampSpot::Fire, "o_fire"),
        (CampSpot::Hall, "o_hall"),
        (CampSpot::Throne, "o_throne"),
        (CampSpot::Hut, "o_hut"),
        (CampSpot::HutInside, "o_hut_inside"),
        (CampSpot::Pit, "o_pit"),
        (CampSpot::Forge, "o_forge"),
        (CampSpot::Pen, "o_pen"),
    ];
    for (spot, name) in spots {
        if only.as_deref().is_none_or(|o| name.contains(o)) {
            v.extend([Spot(Spot::Camp(spot)), Wait(4.0), Shot(name)]);
        }
    }
    if only.is_none() {
        v.extend([Time(0.93), Spot(Spot::Camp(CampSpot::Fire)), Wait(3.0), Shot("o_fire_night"), Spot(Spot::Camp(CampSpot::Gate)), Wait(2.0), Shot("o_gate_night")]);
    }
    v.push(Quit);
    v
}

/// Elven city review: the prop row, then around, up and across the first elven city.
fn city_steps() -> Vec<Step> {
    use crate::gallery::{CitySpot, Spot};
    use Step::*;
    let mut v = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(5.0), Gallery(10), Wait(2.0), Shot("e_props")];
    let only = std::env::var("LUNGJA_ONLY").ok();
    let spots = [
        (CitySpot::Gate, "e_gate"),
        (CitySpot::Plaza, "e_plaza"),
        (CitySpot::Moonwell, "e_moonwell"),
        (CitySpot::Stair, "e_stair"),
        (CitySpot::Platform, "e_platform"),
        (CitySpot::Bridge, "e_bridge"),
        (CitySpot::Council, "e_council"),
        (CitySpot::Overview, "e_overview"),
        (CitySpot::House, "e_house"),
        (CitySpot::Market, "e_market"),
        (CitySpot::Shrine, "e_shrine"),
    ];
    for (spot, name) in spots {
        if only.as_deref().is_none_or(|o| name.contains(o)) {
            v.extend([Spot(Spot::City(spot)), Wait(4.0), Shot(name)]);
        }
    }
    if only.is_none() {
        v.extend([Time(0.93), Spot(Spot::City(CitySpot::Plaza)), Wait(3.0), Shot("e_plaza_night"), Spot(Spot::City(CitySpot::Overview)), Wait(2.0), Shot("e_overview_night")]);
    }
    v.push(Quit);
    v
}

/// Dwarven stronghold review: the prop row, then around and through the first stronghold.
fn hold_steps() -> Vec<Step> {
    use crate::gallery::{HoldSpot, Spot};
    use Step::*;
    let mut v = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(5.0), Gallery(9), Wait(2.0), Shot("h_props")];
    let only = std::env::var("LUNGJA_ONLY").ok();
    let spots = [
        (HoldSpot::Gate, "h_gate"),
        (HoldSpot::GateHall, "h_gate_hall"),
        (HoldSpot::Stairs, "h_stairs"),
        (HoldSpot::GreatHall, "h_great_hall"),
        (HoldSpot::Throne, "h_throne"),
        (HoldSpot::Forge, "h_forge"),
        (HoldSpot::Mead, "h_mead"),
        (HoldSpot::Quarters, "h_quarters"),
        (HoldSpot::Room, "h_room"),
        (HoldSpot::Mine, "h_mine"),
        (HoldSpot::Chasm, "h_chasm"),
        (HoldSpot::Lava, "h_lava"),
    ];
    for (spot, name) in spots {
        if only.as_deref().is_none_or(|o| name.contains(o)) {
            v.extend([Spot(Spot::Hold(spot)), Wait(4.0), Shot(name)]);
        }
    }
    if only.is_none() {
        v.extend([Time(0.93), Spot(Spot::Hold(HoldSpot::Gate)), Wait(3.0), Shot("h_gate_night")]);
    }
    v.push(Quit);
    v
}

/// Where built things meet the ground: streets and paths, the plaza, walls, gates, a bridge, an elven city, an orc
/// camp and a goblin cove, near and far. For checking gaps, flickering edges and dark lines.
fn seams_steps() -> Vec<Step> {
    use crate::gallery::{CampSpot, CitySpot, CoveSpot, Spot};
    use Step::*;
    let mut v = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(5.0)];
    let only = std::env::var("LUNGJA_ONLY").ok();
    let spots = [
        (Spot::Street, "s_street"),
        (Spot::Market, "s_plaza"),
        (Spot::Gate, "s_gate"),
        (Spot::WallTop, "s_walltop"),
        (Spot::Bridge, "s_bridge"),
        (Spot::TownFar, "s_town_far"),
        (Spot::City(CitySpot::Plaza), "s_city_plaza"),
        (Spot::City(CitySpot::Gate), "s_city_gate"),
        (Spot::Camp(CampSpot::Fire), "s_camp_fire"),
        (Spot::Camp(CampSpot::Gate), "s_camp_gate"),
        (Spot::Camp(CampSpot::Wall), "s_camp_wall"),
        (Spot::Cove(CoveSpot::Causeway), "s_cove_causeway"),
        (Spot::Cove(CoveSpot::Walks), "s_cove_walks"),
    ];
    for (spot, name) in spots {
        if only.as_deref().is_none_or(|o| name.contains(o)) {
            v.extend([Spot(spot), Wait(4.0), Shot(name)]);
        }
    }
    v.push(Quit);
    v
}

/// Town art review: the new gallery rows, then the town's buildings, rooms and what is built around it.
fn town_steps() -> Vec<Step> {
    use crate::gallery::Spot;
    use Step::*;
    use worldgen::settlement::HouseStyle;
    let mut v = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(5.0)];
    for (k, name) in [(6, "t_props"), (7, "t_houses"), (8, "t_castle")] {
        v.extend([Gallery(k), Wait(2.0), Shot(name)]);
    }
    let spots = [
        (Spot::Gate, "t_gate"),
        (Spot::Market, "t_market"),
        (Spot::House(HouseStyle::Cottage), "t_cottage"),
        (Spot::House(HouseStyle::Townhouse), "t_townhouse"),
        (Spot::House(HouseStyle::Longhouse), "t_longhouse"),
        (Spot::House(HouseStyle::Manor), "t_manor"),
        (Spot::Stairs, "t_stairs"),
        (Spot::Inn, "t_inn"),
        (Spot::Upstairs, "t_upstairs"),
        (Spot::Shop, "t_shop"),
        (Spot::Forge, "t_forge"),
        (Spot::Bridge, "t_bridge"),
        (Spot::BridgeSide, "t_bridge_side"),
        (Spot::Mine, "t_mine"),
    ];
    // LUNGJA_ONLY=mine keeps only the spots whose picture name contains "mine".
    let only = std::env::var("LUNGJA_ONLY").ok();
    if only.is_some() {
        v.truncate(5);
    }
    for (spot, name) in spots {
        if only.as_deref().is_none_or(|o| name.contains(o)) {
            v.extend([Spot(spot), Wait(4.0), Shot(name)]);
        }
    }
    if only.is_some() {
        v.push(Quit);
        return v;
    }
    v.extend([Time(0.93), Spot(Spot::Gate), Wait(3.0), Shot("t_gate_night"), Spot(Spot::Inn), Wait(2.0), Shot("t_inn_night"), Quit]);
    v
}

fn gallery_steps() -> Vec<Step> {
    use crate::gallery::Spot;
    use Step::*;
    let mut v = vec![NewGame, Wait(0.3), Begin, WaitForWorld, Wait(5.0)];
    for (k, name) in ["g0_trees", "g1_nature", "g2_village", "g3_furniture", "g4_ground", "g5_materials"].into_iter().enumerate() {
        v.extend([Gallery(k), Wait(2.0), Shot(name)]);
    }
    for (spot, name) in [(Spot::River, "s_river"), (Spot::Swamp, "s_swamp"), (Spot::Forest, "s_forest"), (Spot::Mountain, "s_mountain"), (Spot::Town, "s_town"), (Spot::Room, "s_room")] {
        v.extend([Spot(spot), Wait(5.0), Shot(name)]);
    }
    v.extend([Time(0.93), Spot(Spot::Town), Wait(3.0), Shot("s_town_night"), Gallery(2), Wait(2.0), Shot("g2_village_night"), Quit]);
    v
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
        Shot("12_inventory_equipment"),
        InventoryTab(1),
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
