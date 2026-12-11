//! What a character is told before a conversation, the shape their answers must take, and reading them back.
//!
//! A character only knows what is in its card: itself, its people, its home, nearby dangers, local history
//! and what it remembers of the player. Anything else it does not know, so it says so.

use std::fmt::Write;

use worldgen::society::data::{self, OrgKind};
use worldgen::society::{Actor, Attitude, Bond, Home, NpcId, Sex, Society};

/// Answers are one spoken line, then in braces how the character feels about what was said and what it does.
pub const GRAMMAR: &str = r#"root ::= speech "\n{" mood ("; " act)* "}"
speech ::= [^{}\n] [^{}\n]*
mood ::= "delighted" | "pleased" | "calm" | "annoyed" | "offended" | "furious" | "afraid"
act ::= "end" | "refuse" | "flee" | "attack"
"#;

/// How a mood moves the character's opinion of the player.
fn mood_shift(mood: &str) -> Option<i8> {
    Some(match mood {
        "delighted" => 4,
        "pleased" => 2,
        "calm" => 0,
        "annoyed" => -2,
        "offended" => -4,
        "furious" => -5,
        "afraid" => -1,
        _ => return None,
    })
}

/// One line of plain text, for memory notes.
pub const ONE_LINE: &str = "root ::= [^\\n]+\n";

/// What a character may do while talking. The host decides whether it happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// How much the player's words pleased (+) or offended (-) them, 1 to 5.
    Opinion(i8),
    End,
    /// Will not talk to the player for a while.
    Refuse,
    Flee,
    Attack,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Line {
    pub speech: String,
    pub acts: Vec<Act>,
}

/// Who the character is talking to and what it already thinks of them.
pub struct Meeting<'a> {
    pub player: &'a str,
    /// Race id, as in data/races.ron.
    pub race: &'a str,
    /// The character's opinion of the player, -100 to 100.
    pub opinion: i16,
    /// Notes from earlier conversations with this player, oldest first.
    pub memories: &'a [String],
    /// 0 midnight, 0.5 noon.
    pub time_of_day: f32,
    /// Tasks the character has for the player (the game shows them to the player to accept).
    pub tasks: &'a [String],
    /// Quest matters just settled with the player: a letter handed over, a deed reported.
    pub news: &'a [String],
}

/// The speech part of an answer that is still coming in.
pub fn spoken(partial: &str) -> &str {
    partial.split(['\n', '{']).next().unwrap_or("").trim()
}

pub fn parse(text: &str) -> Line {
    let speech = spoken(text).to_string();
    let mut acts = Vec::new();
    if let (Some(a), Some(b)) = (text.find('{'), text.rfind('}'))
        && a < b
    {
        for part in text[a + 1..b].split([';', ',']).map(str::trim) {
            let act = match part {
                "end" => Act::End,
                "refuse" => Act::Refuse,
                "flee" => Act::Flee,
                "attack" => Act::Attack,
                p => match mood_shift(p) {
                    Some(0) | None => continue,
                    Some(n) => Act::Opinion(n),
                },
            };
            acts.push(act);
        }
    }
    Line { speech, acts }
}

fn feeling(opinion: i16, sex: Sex) -> String {
    let them = if sex == Sex::Female { "her" } else { "him" };
    match opinion {
        41.. => format!("you love {them}"),
        11..=40 => format!("you like {them}"),
        -10..=10 => format!("you have no strong feelings about {them}"),
        -40..=-11 => format!("you dislike {them}"),
        _ => format!("you hate {them}"),
    }
}

/// "your wife", "your son"... for a tie seen from the character's side.
fn kin(bond: Bond, other: Sex) -> Option<&'static str> {
    let f = other == Sex::Female;
    Some(match bond {
        Bond::Parent => if f { "daughter" } else { "son" },
        Bond::Child => if f { "mother" } else { "father" },
        Bond::Sibling => if f { "sister" } else { "brother" },
        Bond::Spouse => if f { "wife" } else { "husband" },
        Bond::Friend => "friend",
        Bond::Lover => "lover",
        Bond::Rival => "rival",
        Bond::Feud => "family's enemy",
        Bond::Mentor => "apprentice",
        Bond::Student => "teacher",
        Bond::Debtor => "creditor (you owe them money)",
        Bond::Creditor => "debtor (they owe you money)",
        _ => return None,
    })
}

fn compass(dx: f64, dz: f64) -> &'static str {
    const NAMES: [&str; 8] = ["north", "north-east", "east", "south-east", "south", "south-west", "west", "north-west"];
    let a = dx.atan2(-dz).to_degrees().rem_euclid(360.0);
    NAMES[((a + 22.5) / 45.0) as usize % 8]
}

fn hour_words(t: f32) -> &'static str {
    match (t * 24.0) as u32 {
        // The sun rises at three and sets at nine.
        3..=10 => "morning",
        11..=13 => "midday",
        14..=17 => "afternoon",
        18..=21 => "evening",
        _ => "night",
    }
}

/// How this character talks, from temper, race and age.
fn voice(s: &Society, id: NpcId) -> String {
    let n = s.npc(id);
    let b = &n.personality.big5;
    let mut v: Vec<&str> = Vec::new();
    if b.extraversion > 0.35 {
        v.push("chatty and lively");
    } else if b.extraversion < -0.35 {
        v.push("terse, using few words");
    }
    if b.agreeableness > 0.35 {
        v.push("warm and polite");
    } else if b.agreeableness < -0.35 {
        v.push("blunt and rude");
    }
    if b.conscientiousness > 0.35 {
        v.push("careful and proper");
    } else if b.conscientiousness < -0.35 {
        v.push("rambling");
    }
    if b.neuroticism > 0.35 {
        v.push("nervous");
    }
    if b.openness > 0.35 {
        v.push("curious, often asking questions back");
    }
    v.push(match data::race(n.race).id.as_str() {
        "dwarf" => "gruff and proud, fond of talk of stone, ale and craft",
        "elf" => "formal and old fashioned, a little aloof",
        "orc" => "blunt, with short simple words, respecting strength",
        "goblin" => "sly and quick, wheedling and boastful",
        "hellborn" => "cold and menacing",
        _ => "plain everyday speech",
    });
    v.join(", ")
}

/// The system prompt: who the character is, what it knows, and how to answer.
pub fn card(s: &Society, id: NpcId, m: &Meeting) -> String {
    let n = s.npc(id);
    let race = data::race(n.race);
    let me = Actor::Npc(id);
    let mut o = String::new();
    let sex = match n.sex {
        Sex::Male => "man",
        Sex::Female => "woman",
    };
    let (place, site) = match n.home {
        Home::Site(h) => (s.site(h).name.clone(), Some(s.site(h))),
        Home::Camp(c) => (s.camp(c).name.clone(), None),
    };
    let _ = writeln!(o, "You are {}, a {} year old {} {sex}, {} in {place}.", n.display_name(), n.age, race.adjective, a(&n.occupation));
    let _ = writeln!(o, "This is a role-play in a medieval fantasy world called {}. Stay in character at all times. You are not an AI and know nothing of one.", s.lore.world_name);

    let _ = writeln!(o, "\nYour nature: {}.", n.personality.traits().join(", "));
    let values: Vec<String> = n.personality.values.iter().map(|v| format!("{v:?}").to_lowercase()).collect();
    let _ = writeln!(o, "You care most about {}.", values.join(" and "));
    if let Some(q) = &n.personality.quirk {
        let _ = writeln!(o, "Your habit: {q}.");
    }
    let _ = writeln!(o, "What you want most: {}.", s.describe_goal(&n.goal));
    let _ = writeln!(o, "You speak {}.", voice(s, id));

    let mut secrets: Vec<String> = Vec::new();
    for mb in &n.orgs {
        let org = s.org(mb.org);
        let line = format!("You are {} of {}.", org.rank_name(mb.rank), org.name);
        if org.hidden || org.kind == OrgKind::Cult || org.kind == OrgKind::Criminal {
            secrets.push(format!("{line} Nobody must know."));
        } else {
            let _ = writeln!(o, "{line}");
        }
    }

    if let Some(st) = site {
        let f = s.faction(st.faction);
        let _ = writeln!(o, "\nYour home: {}, a {} of {} ({} {}).", st.name, format!("{:?}", st.kind).to_lowercase(), f.name, race.adjective, f.kind.to_lowercase());
        if let Some(l) = st.leader.filter(|l| *l != id) {
            let _ = writeln!(o, "{} rules {}; {}.", s.npc(l).display_name(), st.name, feeling(s.opinion(me, Actor::Npc(l)), s.npc(l).sex));
        }
        if let Some(r) = f.ruler.filter(|r| *r != id && Some(*r) != st.leader) {
            let _ = writeln!(o, "{} rules {}.", s.npc(r).display_name(), f.name);
        }
        if let Some(rg) = st.region {
            let _ = writeln!(o, "{} lies in {}.", st.name, s.regions[rg.index()].name);
        }
        let others: Vec<&str> = f.sites.iter().filter(|x| **x != st.id).take(5).map(|x| s.site(*x).name.as_str()).collect();
        if !others.is_empty() {
            let _ = writeln!(o, "Other places of {}: {}.", f.name, others.join(", "));
        }
        let fa = Actor::Faction(f.id);
        for (t, r) in s.relations.outgoing(fa) {
            if let Actor::Faction(other) = t {
                for b in &r.bonds {
                    if matches!(b, Bond::War | Bond::Ally | Bond::Overlord | Bond::Vassal | Bond::TradePact) {
                        let verb = if *b == Bond::TradePact { "" } else { "is " };
                        let _ = writeln!(o, "{} {verb}{} {}.", f.name, b.name(), s.faction(other).name);
                    }
                }
            }
        }

        let mut dangers: Vec<(f64, String)> = s
            .camps
            .iter()
            .filter(|c| c.hostile)
            .map(|c| (c.pos.distance(st.pos), c))
            .filter(|(d, _)| *d < 3000.0)
            .map(|(d, c)| {
                let far = if d < 1000.0 { "less than an hour's walk".to_string() } else { format!("about {:.0} hours' walk", (d / 4500.0).max(1.0)) };
                (d, format!("a {} called {}, {far} {} of here", c.kind.name(), c.name, compass(c.pos.x - st.pos.x, c.pos.y - st.pos.y)))
            })
            .collect();
        dangers.sort_by(|a, b| a.0.total_cmp(&b.0));
        if !dangers.is_empty() {
            let _ = writeln!(o, "Dangers people talk about: {}.", dangers.iter().take(4).map(|d| d.1.as_str()).collect::<Vec<_>>().join("; "));
        }
    }

    let mut people: Vec<(i32, String)> = Vec::new();
    for (t, r) in s.relations.outgoing(me) {
        let Actor::Npc(other) = t else { continue };
        let on = s.npc(other);
        for b in &r.bonds {
            if *b == Bond::Patron || *b == Bond::Client {
                continue;
            }
            let Some(word) = kin(*b, on.sex) else { continue };
            let dead = if on.alive { "" } else { ", now dead" };
            let away = match (on.home, n.home) {
                (Home::Site(x), Home::Site(y)) if x != y => format!(", who lives in {}", s.site(x).name),
                _ => String::new(),
            };
            let line = format!("{} ({}{away}{dead}) is your {word}; {}.", on.name, on.occupation, feeling(r.opinion, on.sex));
            let married = s.relations.with_bond(me, Bond::Spouse).next().is_some();
            if *b == Bond::Lover && married {
                secrets.push(format!("{line} It is an affair."));
            } else {
                let rank = if b.is_family() { 0 } else { 1 };
                people.push((rank, line));
            }
        }
    }
    people.sort_by_key(|p| p.0);
    if !people.is_empty() {
        let _ = writeln!(o, "\nYour people:");
        for (_, p) in people.iter().take(9) {
            let _ = writeln!(o, "- {p}");
        }
    }
    for (t, r) in s.relations.outgoing(me) {
        if r.has(Bond::Patron) {
            secrets.push(format!("You secretly back {}.", target_name(s, t)));
        }
    }
    for c in s.camps.iter().filter(|c| c.patron == Some(me)) {
        secrets.push(format!("You secretly pay and protect {}, a {}.", c.name, c.kind.name()));
    }

    let mine = |a: Actor| -> bool {
        match a {
            Actor::Npc(x) => x == id || s.relations.get(me, a).is_some_and(|r| r.bonds.iter().any(|b| b.is_family())),
            Actor::Faction(f) => n.faction == Some(f),
            Actor::Org(org) => n.orgs.iter().any(|m| m.org == org),
            Actor::Player(_) => false,
        }
    };
    let home_site = match n.home {
        Home::Site(h) => Some(h),
        Home::Camp(_) => None,
    };
    let history: Vec<String> = s
        .chronicle
        .iter()
        .filter(|e| e.year > -400 && (e.actors.iter().any(|a| mine(*a)) || (e.site.is_some() && e.site == home_site)))
        .rev()
        .take(6)
        .map(|e| format!("- {}", e.text))
        .collect();
    if !history.is_empty() {
        let _ = writeln!(o, "\nWhat you know of recent history:");
        for h in history.iter().rev() {
            let _ = writeln!(o, "{h}");
        }
    }
    let _ = writeln!(o, "\nWhat everyone knows: {}", s.lore.summary());

    let attitude = Attitude::of(m.opinion);
    if !secrets.is_empty() {
        if attitude >= Attitude::Friendly {
            let _ = writeln!(o, "\nYour secrets. Only share them if the traveller has truly earned your trust:");
            for x in &secrets {
                let _ = writeln!(o, "- {x}");
            }
        } else {
            let _ = writeln!(o, "\nYou have secrets you will not share with this traveller.");
        }
    }

    let player_race = data::race_by_name(m.race).map_or(m.race.to_string(), |r| data::race(r).adjective.clone());
    let _ = writeln!(o, "\nIt is {}. A {player_race} traveller called {} is talking to you.", hour_words(m.time_of_day), m.player);
    if m.memories.is_empty() {
        let _ = writeln!(o, "You have never met them before.");
    } else {
        let _ = writeln!(o, "You have met them before. You remember:");
        for x in m.memories {
            let _ = writeln!(o, "- {x}");
        }
    }
    let mood = match attitude {
        Attitude::Hatred => "You hate them.",
        Attitude::Hostile => "You are hostile to them.",
        Attitude::Wary => "You are wary of them.",
        Attitude::Neutral => "You are neither friendly nor unfriendly to them yet.",
        Attitude::Friendly => "You are friendly toward them.",
        Attitude::Devoted => "You are devoted to them.",
    };
    let _ = writeln!(o, "{mood}");
    if !m.news.is_empty() {
        let _ = writeln!(o, "\nJust now:");
        for x in m.news {
            let _ = writeln!(o, "- {x}");
        }
        let _ = writeln!(o, "Speak of this first.");
    }
    if !m.tasks.is_empty() {
        let _ = writeln!(o, "\nYou need help with this, and may ask the traveller (they can agree to it themselves; do not explain how):");
        for x in m.tasks {
            let _ = writeln!(o, "- {x}");
        }
    }

    let _ = write!(
        o,
        "\nHow to answer:\n\
         - Say only what {given} says out loud, 1 to 3 short sentences, in your own voice. No narration, no lists, never your own name in front.\n\
         - You only know what is written above and what anyone in your place would know. If asked about anything else, say you do not know, or guess and say it is a guess. Never invent places, people or events as if they were sure.\n\
         - You cannot give, sell or promise items; you can only talk. If you need help with something (above), you may bring it up.\n\
         - Then, on a new line, in braces, how their last words made you feel: delighted, pleased, calm, annoyed, offended, furious or afraid.\n\
         \x20 Praise, kindness, respect and good news please you; insults, threats, rudeness and nosiness about private matters annoy or offend you.\n\
         - After the feeling you may add, separated by \"; \", what you do: end (you end the conversation), refuse (you will not talk to them again),\n\
         \x20 flee (you fear for your life), attack (only if you already hate them and they provoke you to violence).\n\
         Examples:\n\
         Aye, the forge is hot today. What brings you here?\n\
         {{calm}}\n\
         Watch your tongue, stranger. We are done here.\n\
         {{offended; end}}",
        given = n.given
    );
    o
}

fn a(word: &str) -> String {
    let vowel = word.chars().next().is_some_and(|c| "aeiouAEIOU".contains(c));
    format!("{} {word}", if vowel { "an" } else { "a" })
}

fn target_name(s: &Society, a: Actor) -> String {
    s.name_of(a)
}

/// The stage direction that starts a conversation: the character speaks first.
pub fn opening(m: &Meeting) -> String {
    if m.memories.is_empty() {
        format!("({} walks up to you.)", m.player)
    } else {
        format!("({} walks up to you again.)", m.player)
    }
}

/// System and user messages asking for a one sentence memory of a finished conversation.
pub fn memory_request(s: &Society, id: NpcId, player: &str, lines: &[(bool, String)]) -> (String, String) {
    let n = s.npc(id);
    let system = "You write short memory notes for characters in a role-play. One sentence, at most 25 words, in the past tense, about the traveller.".to_string();
    let mut user = format!("{} just talked with a traveller called {player}:\n", n.name);
    for (npc, text) in lines {
        let _ = writeln!(user, "{}: {text}", if *npc { n.given.as_str() } else { player });
    }
    let _ = write!(user, "\nWrite what {} will remember about {player}: what they asked, said or promised, and how {} felt about it.", n.given, n.given);
    (system, user)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_answers() {
        let l = parse("Off with you, then.\n{offended; end}");
        assert_eq!(l.speech, "Off with you, then.");
        assert_eq!(l.acts, vec![Act::Opinion(-4), Act::End]);
        assert_eq!(parse("Well met.\n{calm}").acts, vec![]);
        assert_eq!(parse("Cut short").speech, "Cut short");
        assert_eq!(spoken("Hello there\n{opi"), "Hello there");
    }

    #[test]
    fn cards_for_town_folk() {
        let map = worldgen::generate(worldgen::WorldConfig { seed: 3, size: 4096.0, ..Default::default() }, &|_, _| {});
        let s = &map.society;
        let site = s.sites.iter().find(|x| x.layout.is_some()).expect("a town");
        let id = *site.residents.iter().find(|n| s.npc(**n).is_adult()).unwrap();
        let m = Meeting { player: "Tester", race: "human", opinion: 30, memories: &["Tester asked about the mine.".into()], time_of_day: 0.4, tasks: &[], news: &[] };
        let card = card(s, id, &m);
        assert!(card.contains(&s.npc(id).name));
        assert!(card.contains("Tester"));
        assert!(card.len() < 9000, "card is {} bytes", card.len());
    }
}
