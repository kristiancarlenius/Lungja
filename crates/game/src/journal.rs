//! The quest journal (J): the quests in hand, the one being followed (its marker shows on the map and the compass),
//! the finished ones, and the player's story as the world's chronicle tells it.

use engine::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, RichText, Stroke, Vec2};
use net::{QuestInfo, QuestKind, QuestStage};
use sim::items::Tier;

use crate::theme::{self, BRASS_INK, INK, INK_FADED, OXBLOOD, heading_font, title_font};

pub const GOLD: Color32 = Color32::from_rgb(255, 205, 90);

/// Each kind of quest has its own ink.
pub fn kind_color(k: QuestKind) -> Color32 {
    match k {
        QuestKind::Retrieve => Color32::from_rgb(142, 96, 14),
        QuestKind::Slay => Color32::from_rgb(150, 38, 26),
        QuestKind::Deliver => Color32::from_rgb(28, 98, 88),
        QuestKind::War => Color32::from_rgb(96, 50, 142),
    }
}

pub fn danger(d: u8) -> Tier {
    Tier::ALL[(d as usize).min(Tier::ALL.len() - 1)]
}

#[derive(Default)]
pub struct Journal {
    pub quests: Vec<QuestInfo>,
    pub story: Vec<String>,
    /// The quest whose marker is shown.
    pub tracked: Option<u32>,
    /// The quest shown on the right of the journal.
    selected: Option<u32>,
    pub tab: usize,
    pub open: bool,
}

pub enum JournalAction {
    Abandon(u32),
}

fn active(q: &QuestInfo) -> bool {
    matches!(q.stage, QuestStage::Active | QuestStage::Return)
}

impl Journal {
    /// A new journal from the host. A quest just taken is followed; a finished one stops being followed.
    pub fn set(&mut self, quests: Vec<QuestInfo>, story: Vec<String>) {
        let new: Vec<u32> = quests.iter().filter(|q| active(q) && !self.quests.iter().any(|o| o.id == q.id)).map(|q| q.id).collect();
        self.quests = quests;
        self.story = story;
        if let Some(&id) = new.last() {
            self.tracked = Some(id);
            self.selected = Some(id);
        }
        if !self.tracked.is_some_and(|t| self.quests.iter().any(|q| q.id == t && active(q))) {
            self.tracked = self.quests.iter().rev().find(|q| active(q)).map(|q| q.id);
        }
    }

    pub fn tracked(&self) -> Option<&QuestInfo> {
        self.tracked.and_then(|t| self.quests.iter().find(|q| q.id == t))
    }

    pub fn ui(&mut self, ctx: &egui::Context) -> Option<JournalAction> {
        let mut action = None;
        let mut open = self.open;
        let height = (ctx.content_rect().height() - 160.0).clamp(320.0, 560.0);
        theme::window(ctx, "Journal", &mut open, |ui| {
            ui.horizontal(|ui| {
                for (k, name) in ["Quests", "Story"].iter().enumerate() {
                    ui.selectable_value(&mut self.tab, k, RichText::new(*name).font(heading_font(19.0)));
                }
            });
            ui.separator();
            if self.tab == 1 {
                self.story_tab(ui, height);
                return;
            }
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(270.0);
                    ui.set_min_height(height);
                    egui::ScrollArea::vertical().id_salt("quest list").max_height(height).show(ui, |ui| self.list(ui));
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_width(440.0);
                    action = self.details(ui, height);
                });
            });
        });
        self.open = open;
        action
    }

    fn list(&mut self, ui: &mut egui::Ui) {
        let rows: Vec<(u32, String, QuestKind, QuestStage, Option<String>)> = self.quests.iter().rev().map(|q| (q.id, q.title.clone(), q.kind, q.stage, q.line.clone())).collect();
        if rows.iter().all(|r| r.3 == QuestStage::Done) {
            ui.label(RichText::new("No quests in hand. Talk to people: some of them need help.").italics().color(INK_FADED));
        }
        let mut row = |ui: &mut egui::Ui, (id, title, kind, stage, line): &(u32, String, QuestKind, QuestStage, Option<String>)| {
            let tracked = self.tracked == Some(*id);
            let selected = self.selected == Some(*id);
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), egui::Sense::click());
            let p = ui.painter();
            if selected || resp.hovered() {
                p.rect_filled(rect, CornerRadius::same(4), Color32::from_rgba_unmultiplied(120, 70, 20, if selected { 46 } else { 22 }));
            }
            p.rect_filled(stripe(rect), CornerRadius::same(1), kind_color(*kind).gamma_multiply(if *stage == QuestStage::Done { 0.4 } else { 1.0 }));
            let done = *stage == QuestStage::Done;
            p.text(rect.left_top() + Vec2::new(12.0, 2.0), Align2::LEFT_TOP, title, FontId::proportional(17.0), if done { INK_FADED } else { INK });
            let sub = match (stage, line) {
                (QuestStage::Return, _) => "Return to the giver".to_string(),
                (QuestStage::Done, _) => "Done".to_string(),
                (_, Some(l)) => l.clone(),
                _ => kind.name().to_string(),
            };
            p.text(rect.left_bottom() + Vec2::new(12.0, -2.0), Align2::LEFT_BOTTOM, sub, FontId::proportional(13.0), kind_color(*kind));
            if tracked {
                pin(p, rect.right_center() + Vec2::new(-14.0, 0.0), 7.0);
            }
            if resp.clicked() {
                self.selected = Some(*id);
                // Selecting a quest in hand follows it: its marker shows on the map.
                if !done {
                    self.tracked = Some(*id);
                }
            }
        };
        for r in rows.iter().filter(|r| r.3 != QuestStage::Done) {
            row(ui, r);
        }
        let done: Vec<_> = rows.iter().filter(|r| r.3 == QuestStage::Done).collect();
        if !done.is_empty() {
            ui.add_space(8.0);
            egui::CollapsingHeader::new(RichText::new(format!("Completed ({})", done.len())).color(INK_FADED)).show(ui, |ui| {
                for r in done {
                    row(ui, r);
                }
            });
        }
    }

    fn details(&mut self, ui: &mut egui::Ui, height: f32) -> Option<JournalAction> {
        let mut action = None;
        let shown = self.selected.or(self.tracked).and_then(|id| self.quests.iter().find(|q| q.id == id)).cloned();
        let Some(q) = shown else {
            ui.label(RichText::new("Select a quest.").italics().color(INK_FADED));
            return None;
        };
        egui::ScrollArea::vertical().id_salt("quest details").max_height(height).show(ui, |ui| {
            if let Some(l) = &q.line {
                ui.label(RichText::new(l).font(heading_font(17.0)).color(BRASS_INK));
            }
            ui.label(RichText::new(&q.title).font(title_font(25.0)).color(Color32::from_rgb(86, 36, 14)));
            ui.label(RichText::new(format!("{}  ·  danger: {}", q.kind.name(), danger(q.danger).name())).color(kind_color(q.kind)));
            ui.label(RichText::new(format!("From {}", q.giver)).italics().color(INK_FADED));
            ui.add_space(8.0);
            ui.label(RichText::new(&q.story).size(17.0).color(INK));
            ui.add_space(10.0);
            if q.stage != QuestStage::Done {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Now: ").font(heading_font(18.0)).color(OXBLOOD));
                    ui.label(RichText::new(&q.objective).size(17.0).color(INK));
                });
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Reward: ").font(heading_font(18.0)).color(BRASS_INK));
                ui.label(RichText::new(&q.reward).size(16.0).color(INK));
            });
            ui.add_space(12.0);
            if q.stage != QuestStage::Done {
                ui.horizontal(|ui| {
                    let tracked = self.tracked == Some(q.id);
                    let label = if tracked { "Shown on the map" } else { "Show on the map" };
                    if ui.add_enabled(!tracked, egui::Button::new(label)).clicked() {
                        self.tracked = Some(q.id);
                    }
                    if ui.button("Abandon").on_hover_text("Give up this quest").clicked() {
                        action = Some(JournalAction::Abandon(q.id));
                    }
                });
            }
        });
        action
    }

    fn story_tab(&self, ui: &mut egui::Ui, height: f32) {
        ui.set_width(720.0);
        ui.set_min_height(height);
        if self.story.is_empty() {
            ui.label(RichText::new("Your story has not begun. What you do for the people of this world will be told here.").italics().color(INK_FADED));
            return;
        }
        egui::ScrollArea::vertical().id_salt("story").max_height(height).show(ui, |ui| {
            for (k, s) in self.story.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("{}. ", k + 1)).font(heading_font(18.0)).color(BRASS_INK));
                    ui.label(RichText::new(s).size(17.0).color(INK));
                });
                ui.add_space(4.0);
            }
        });
    }
}

fn stripe(r: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(r.min + Vec2::new(2.0, 5.0), Pos2::new(r.min.x + 6.0, r.max.y - 5.0))
}

/// The quest marker: a gold pin with a dark rim.
pub fn pin(p: &egui::Painter, at: Pos2, r: f32) {
    let tip = at + Vec2::new(0.0, r * 1.9);
    p.add(egui::Shape::convex_polygon(vec![at + Vec2::new(-r * 0.75, r * 0.55), tip, at + Vec2::new(r * 0.75, r * 0.55)], GOLD, Stroke::new(1.0, Color32::from_rgb(60, 40, 10))));
    p.circle_filled(at, r, GOLD);
    p.circle_stroke(at, r, Stroke::new(1.2, Color32::from_rgb(60, 40, 10)));
    p.circle_filled(at, r * 0.4, Color32::from_rgb(90, 60, 15));
}

/// Under the compass: the followed quest on a small framed note, what to do now and how far.
pub fn tracker(ctx: &egui::Context, q: &QuestInfo, distance: Option<f64>, top: f32) {
    egui::Area::new(egui::Id::unique("quest tracker")).anchor(Align2::LEFT_TOP, [6.0, top]).interactable(false).show(ctx, |ui| {
        theme::panel(ui, 0.42, |ui| {
            ui.set_max_width(260.0);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::new(14.0, 18.0), egui::Sense::hover());
                pin(ui.painter(), r.center() - Vec2::new(0.0, 3.0), 5.0);
                ui.label(RichText::new(&q.title).font(heading_font(17.0)).color(BRASS_INK));
            });
            let far = distance.map_or(String::new(), |d| if d > 1000.0 { format!("  ({:.1} km)", d / 1000.0) } else { format!("  ({d:.0} m)") });
            ui.label(RichText::new(format!("{}{far}", q.objective)).size(15.0).color(INK));
        });
    });
}
