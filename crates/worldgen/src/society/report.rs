//! A plain text dump of a generated society, for reviewing worlds without starting the game.

use std::fmt::Write;

use super::data;
use super::ids::Actor;
use super::npc::Home;
use super::relations::Attitude;
use super::{Society, history};

fn pos(p: glam::DVec2) -> String {
    format!("({:.0}, {:.0})", p.x, p.y)
}

pub fn report(s: &Society) -> String {
    let mut o = String::new();
    let l = &s.lore;
    let sh = l.shaper();
    let _ = writeln!(o, "# {}\n", l.world_name);
    let _ = writeln!(o, "{}\n", l.summary());
    let _ = writeln!(o, "Shaper: {} {} ({}). {}\n", sh.name, sh.title, sh.domain, s.stats());

    let _ = writeln!(o, "## Regions\n");
    for r in &s.regions {
        let _ = writeln!(o, "- {} ({}, {:.1} km2) at {}", r.name, r.kind.name(), r.area_km2, pos(r.center));
    }

    let _ = writeln!(o, "\n## Factions\n");
    for f in &s.factions {
        let race = data::race(f.race);
        let me = Actor::Faction(f.id);
        let _ = writeln!(o, "### {} ({} {}, founded {}, {:.1} km2, strength {:.0})", f.name, race.adjective, f.kind.to_lowercase(), history::when(f.founded), f.territory_km2, f.strength);
        if let Some(r) = f.ruler {
            let _ = writeln!(o, "Ruler: {}", s.npc(r).display_name());
        }
        let _ = writeln!(o, "Goal: {}", s.describe_goal(&f.goal));
        let _ = writeln!(o, "Settlements:");
        for id in &f.sites {
            let st = s.site(*id);
            let region = st.region.map(|r| format!(", {}", s.regions[r.index()].name)).unwrap_or_default();
            let built = if st.layout.is_some() { ", built" } else { "" };
            let leader = st.leader.map(|n| s.npc(n).display_name()).unwrap_or_default();
            let _ = writeln!(o, "  - {} ({}{}{}) at {}, {} people, led by {}", st.name, st.kind.name(), region, built, pos(st.pos), st.residents.len(), leader);
        }
        let mut rel: Vec<String> = Vec::new();
        for (t, r) in s.relations.outgoing(me) {
            if let Actor::Faction(_) = t
                && (r.opinion.abs() >= 25 || !r.bonds.is_empty())
            {
                let bonds: Vec<&str> = r.bonds.iter().map(|b| b.name()).collect();
                let lead = if bonds.is_empty() { "thinks of".to_string() } else { bonds.join(" and ") };
                rel.push(format!("{lead} {} ({}, {:?})", s.name_of(t), r.opinion, Attitude::of(r.opinion)));
            }
        }
        if !rel.is_empty() {
            let _ = writeln!(o, "Relations: {}", rel.join("; "));
        }
        let _ = writeln!(o);
    }

    let _ = writeln!(o, "## Organizations\n");
    for g in &s.orgs {
        let hidden = if g.hidden { ", secret" } else { "" };
        let leader = g.leader.map(|n| s.npc(n).display_name()).unwrap_or_else(|| "nobody".into());
        let branches: Vec<&str> = g.branches.iter().map(|b| s.site(*b).name.as_str()).collect();
        let _ = writeln!(
            o,
            "- {} ({:?}{hidden}, {:?} by {}) seat {}{}; led by {}; {} members; goal: {}",
            g.name,
            g.kind,
            g.standing,
            s.faction(g.faction).name,
            s.site(g.seat).name,
            if branches.is_empty() { String::new() } else { format!(", branches {}", branches.join(", ")) },
            leader,
            g.members.len(),
            s.describe_goal(&g.goal)
        );
    }

    let _ = writeln!(o, "\n## Camps\n");
    for c in &s.camps {
        let whose = c.territory.map(|f| format!(" in {}", s.faction(f).name)).unwrap_or_else(|| " in the wilds".into());
        let leader = c.leader.map(|n| format!(", led by {}", s.npc(n).display_name())).unwrap_or_default();
        let patron = c.patron.map(|p| format!(", secretly backed by {}", s.name_of(p))).unwrap_or_default();
        let goal = c.goal.map(|g| format!(", wants to {}", s.describe_goal(&g))).unwrap_or_default();
        let built = if c.dungeon.is_some() { ", built" } else { "" };
        let foes: Vec<String> = c.foes.iter().map(|g| format!("{} {} {}", g.count, g.tier.name().to_lowercase(), g.foe.name())).collect();
        let foes = if foes.is_empty() { String::new() } else { format!(", {}", foes.join(" and ")) };
        let _ = writeln!(o, "- {} ({}, {}{built}){whose} at {}{foes}{leader}{patron}{goal}", c.name, c.kind.name(), c.tier.name(), pos(c.pos));
    }

    let _ = writeln!(o, "\n## Chronicle\n");
    for e in &s.chronicle {
        let _ = writeln!(o, "- [{}] {}", e.year, e.text);
    }

    let _ = writeln!(o, "\n## Characters\n");
    for n in &s.npcs {
        let r = data::race(n.race);
        let home = match n.home {
            Home::Site(x) => s.site(x).name.clone(),
            Home::Camp(c) => s.camp(c).name.clone(),
        };
        let orgs: Vec<String> = n.orgs.iter().map(|m| format!("{} of {}", s.org(m.org).rank_name(m.rank), s.org(m.org).name)).collect();
        let _ = writeln!(
            o,
            "### {} ({}, {:?}, {}), {} at {}",
            n.display_name(),
            r.name.to_lowercase(),
            n.sex,
            n.age,
            n.occupation,
            home
        );
        let quirk = n.personality.quirk.as_ref().map(|q| format!(", {q}")).unwrap_or_default();
        let _ = writeln!(
            o,
            "{} ; values {:?} and {:?}{quirk}; to strangers: {:?}",
            n.personality.traits().join(", "),
            n.personality.values[0],
            n.personality.values[1],
            Attitude::of(n.disposition)
        );
        if !orgs.is_empty() {
            let _ = writeln!(o, "Member: {}", orgs.join(", "));
        }
        let _ = writeln!(o, "Wants: {}", s.describe_goal(&n.goal));
        let ties: Vec<String> = s
            .relations
            .outgoing(Actor::Npc(n.id))
            .filter(|(t, r)| matches!(t, Actor::Npc(_)) && !r.bonds.is_empty())
            .map(|(t, r)| format!("{} {} ({})", r.bonds.iter().map(|b| b.name()).collect::<Vec<_>>().join(" and "), s.name_of(t), r.opinion))
            .collect();
        if !ties.is_empty() {
            let _ = writeln!(o, "Ties: {}", ties.join("; "));
        }
        let _ = writeln!(o);
    }
    o
}
