//! Organizations inside factions: thieves guilds, mage colleges, merchant and farmer unions, temple orders,
//! war lodges. Each has a seat, branches in other settlements, ranked members, a goal and relations.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::data::{self, GoalKind, OrgKind, OrgTemplate, Standing};
use super::ids::{Actor, FactionId, NpcId, OrgId, SiteId, Target};
use super::relations::Bond;
use super::{Goal, Society, names};
use crate::rng::Rng;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Organization {
    pub id: OrgId,
    /// Template id in `data/organizations.ron`.
    pub template: String,
    pub kind: OrgKind,
    pub name: String,
    pub faction: FactionId,
    pub seat: SiteId,
    pub branches: Vec<SiteId>,
    pub leader: Option<NpcId>,
    /// Members with their rank, an index into the template's ranks (the last rank is the leader's).
    pub members: Vec<(NpcId, u8)>,
    pub goal: Goal,
    pub hidden: bool,
    pub standing: Standing,
    pub founded: i32,
}

impl Organization {
    pub fn template(&self) -> &'static OrgTemplate {
        data::org_templates().iter().find(|t| t.id == self.template).expect("organization template exists")
    }

    pub fn rank_name(&self, rank: u8) -> &'static str {
        let ranks = &self.template().ranks;
        ranks.get(rank as usize).or(ranks.last()).map_or("member", String::as_str)
    }

    pub fn sites(&self) -> impl Iterator<Item = SiteId> + '_ {
        std::iter::once(self.seat).chain(self.branches.iter().copied())
    }
}

pub(super) fn generate(s: &mut Society, rng: &mut Rng) {
    let mut taken = BTreeSet::new();
    for fi in 0..s.factions.len() {
        let f = &s.factions[fi];
        let race = data::race(f.race);
        for t in data::org_templates() {
            if !rng.chance(t.chance_for(race)) {
                continue;
            }
            let fit: Vec<SiteId> = f.sites.iter().copied().filter(|x| s.sites[x.index()].kind.rank() >= t.min_site.rank()).collect();
            if fit.is_empty() {
                continue;
            }
            let preferred: Vec<SiteId> = fit.iter().copied().filter(|x| Some(s.sites[x.index()].kind) == t.prefer_site).collect();
            let seat = if !preferred.is_empty() {
                *rng.pick(&preferred)
            } else {
                let w: Vec<f32> = fit.iter().map(|x| 1.0 + s.sites[x.index()].kind.rank() as f32).collect();
                fit[rng.weighted(&w).unwrap_or(0)]
            };
            let mut branches: Vec<SiteId> = fit.iter().copied().filter(|x| *x != seat && rng.chance(0.5)).collect();
            branches.truncate(3);
            let place = s.sites[seat.index()].name.clone();
            let fname = f.name.clone();
            let name = names::unique(&mut taken, || {
                let adj = rng.pick(&t.adj).clone();
                let noun = rng.pick(&t.noun).clone();
                names::fill(rng.pick(&t.names), &[("adj", adj.as_str()), ("noun", noun.as_str()), ("place", place.as_str()), ("faction", fname.as_str())])
            });
            let founded = rng.int(f.founded + 5, -3);
            let id = OrgId(s.orgs.len() as u32);
            s.orgs.push(Organization {
                id,
                template: t.id.clone(),
                kind: t.kind,
                name,
                faction: f.id,
                seat,
                branches,
                leader: None,
                members: Vec::new(),
                goal: Goal::new(GoalKind::Prosper),
                hidden: t.hidden,
                standing: t.standing,
                founded,
            });
        }
    }
    relate(s, rng);
}

fn relate(s: &mut Society, rng: &mut Rng) {
    for o in &s.orgs {
        let (me, fac) = (Actor::Org(o.id), Actor::Faction(o.faction));
        let (from_faction, to_faction) = match o.standing {
            Standing::Sanctioned => (rng.int(25, 55), rng.int(20, 50)),
            Standing::Tolerated => (rng.int(-10, 15), rng.int(-5, 25)),
            Standing::Outlawed => (rng.int(-70, -35), rng.int(-40, -5)),
        };
        s.relations.set_opinion(fac, me, from_faction as i16);
        s.relations.set_opinion(me, fac, to_faction as i16);
    }
    for a in 0..s.orgs.len() {
        for b in a + 1..s.orgs.len() {
            let (oa, ob) = (&s.orgs[a], &s.orgs[b]);
            let (ta, tb) = (oa.template(), ob.template());
            let (xa, xb) = (Actor::Org(oa.id), Actor::Org(ob.id));
            let same_faction = oa.faction == ob.faction;
            let rivals = ta.rivals.contains(&tb.id) || tb.rivals.contains(&ta.id);
            let allies = ta.allies.contains(&tb.id) || tb.allies.contains(&ta.id);
            if rivals && (same_faction || rng.chance(0.2)) {
                s.relations.set_opinion(xa, xb, rng.int(-70, -30) as i16);
                s.relations.set_opinion(xb, xa, rng.int(-70, -30) as i16);
                s.relations.bond_both(xa, xb, Bond::Rival);
            } else if allies && same_faction {
                s.relations.set_opinion(xa, xb, rng.int(25, 60) as i16);
                s.relations.set_opinion(xb, xa, rng.int(25, 60) as i16);
                s.relations.bond_both(xa, xb, Bond::Ally);
            } else if ta.id == tb.id {
                // Sister chapters in different realms.
                s.relations.set_opinion(xa, xb, rng.int(0, 35) as i16);
                s.relations.set_opinion(xb, xa, rng.int(0, 35) as i16);
            }
        }
    }
}

/// Picks members for every organization among the people living in its seat and branches.
pub(super) fn recruit(s: &mut Society, rng: &mut Rng) {
    for oi in 0..s.orgs.len() {
        let o = &s.orgs[oi];
        let t = o.template();
        let ruler = s.factions[o.faction.index()].ruler;
        let mut candidates: Vec<(f32, NpcId, bool)> = Vec::new();
        for site in o.sites() {
            for &n in &s.sites[site.index()].residents {
                let npc = &s.npcs[n.index()];
                if !npc.is_adult() || Some(n) == ruler || npc.orgs.len() >= 2 {
                    continue;
                }
                let job = if t.occupations.contains(&npc.occupation) { 2.0 } else { 0.0 };
                let fit: f32 = npc.personality.big5.axes().iter().zip(t.bias.axes()).map(|(p, b)| p * b).sum::<f32>() * 3.0;
                let busy = npc.orgs.len() as f32 * 1.5;
                candidates.push((job + fit - busy + rng.range(0.0, 1.5), n, site == o.seat));
            }
        }
        candidates.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let want = rng.int(t.members.0 as i32, t.members.1 as i32) as usize;
        let chosen: Vec<(NpcId, bool)> = candidates.iter().take(want).map(|c| (c.1, c.2)).collect();
        let leader = chosen.iter().find(|c| c.1).or(chosen.first()).map(|c| c.0);
        let top = (t.ranks.len().max(1) - 1) as u8;
        let mut members = Vec::new();
        for (n, _) in chosen {
            let rank = if Some(n) == leader {
                top
            } else {
                let w: Vec<f32> = (0..top).map(|r| [4.0, 2.0, 1.0, 0.5][(r as usize).min(3)]).collect();
                rng.weighted(&w).unwrap_or(0) as u8
            };
            members.push((n, rank));
        }
        let (id, leader_title) = (s.orgs[oi].id, t.ranks.last().cloned());
        for &(n, rank) in &members {
            let npc = &mut s.npcs[n.index()];
            npc.orgs.push(super::npc::Membership { org: id, rank });
            let loyalty = if Some(n) == leader { rng.int(60, 95) } else { rng.int(10, 80) };
            s.relations.set_opinion(Actor::Npc(n), Actor::Org(id), loyalty as i16);
        }
        // Leaders of secret organizations do not go around with their rank as a title.
        if let Some(l) = leader.filter(|_| !s.orgs[oi].hidden) {
            let npc = &mut s.npcs[l.index()];
            if npc.title.is_none() {
                npc.title = leader_title;
            }
        }
        let o = &mut s.orgs[oi];
        o.members = members;
        o.leader = leader;
    }
}

pub(super) fn goals(s: &mut Society, rng: &mut Rng) {
    for oi in 0..s.orgs.len() {
        let o = &s.orgs[oi];
        let t = o.template();
        let me = Actor::Org(o.id);
        let w: Vec<f32> = t.goals.iter().map(|g| g.1).collect();
        let kind = t.goals[rng.weighted(&w).unwrap_or(0)].0;
        let seat = s.sites[o.seat.index()].pos;
        let target = match kind {
            GoalKind::Destroy => s
                .relations
                .with_bond(me, Bond::Rival)
                .min_by_key(|t| (s.relations.opinion(me, *t), *t))
                .map(Target::Actor)
                .or_else(|| s.camps.iter().filter(|c| c.territory == Some(o.faction) && c.hostile).min_by(|a, b| a.pos.distance(seat).total_cmp(&b.pos.distance(seat))).map(|c| Target::Camp(c.id))),
            GoalKind::Summon => s
                .camps
                .iter()
                .filter(|c| c.kind == super::camp::CampKind::Demon)
                .min_by(|a, b| a.pos.distance(seat).total_cmp(&b.pos.distance(seat)))
                .map(|c| Target::Camp(c.id)),
            GoalKind::Overthrow => s.factions[o.faction.index()].ruler.map(|r| Target::Actor(Actor::Npc(r))),
            GoalKind::Relic => s
                .camps
                .iter()
                .filter(|c| c.kind == super::camp::CampKind::SeraphRuin)
                .min_by(|a, b| a.pos.distance(seat).total_cmp(&b.pos.distance(seat)))
                .map(|c| Target::Camp(c.id)),
            GoalKind::Influence | GoalKind::Protect => Some(Target::Actor(Actor::Faction(o.faction))),
            GoalKind::Monopoly => Some(Target::Site(o.seat)),
            GoalKind::Conquer => s.factions[o.faction.index()].goal.target,
            _ => None,
        };
        s.orgs[oi].goal = Goal { kind, target };
    }
}
