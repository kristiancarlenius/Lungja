//! Conversations on the player's side: the dialog box, the local model that speaks for the person, and
//! passing what they chose to do on to the host.

use std::path::Path;

use dialog::talk::{self, Act, Meeting};
use dialog::{Brain, Message, Reply, Request, Role, Status};
use engine::egui::{self, Color32, RichText};
use net::{ClientMsg, QuestInfo, TalkAct, TalkEvent};
use worldgen::society::{Attitude, NpcId, Society};

use crate::client::Client;
use crate::theme::{BRONZE, BRONZE_DARK, GLASS, TEAL, TEXT, heading_font, title_font};

/// Rough budget for the conversation in the model's context, in characters (about 3.5 per token).
const MAX_CHARS: usize = 11_000;

pub struct Convo {
    pub entity: u64,
    npc: NpcId,
    name: String,
    role: String,
    opinion: i16,
    messages: Vec<Message>,
    lines: Vec<(bool, String)>,
    input: String,
    pending: Option<u64>,
    partial: String,
    /// Set once the conversation is over, with why.
    over: Option<String>,
    /// Quests they offer, and which of them the player took.
    offers: Vec<QuestInfo>,
    taken: Vec<u32>,
}

pub struct Talker {
    brain: Brain,
    pub convo: Option<Convo>,
    /// Asked the host to talk to this entity, waiting for an answer.
    waiting: Option<u64>,
    /// Memory notes being written: request id and the entity they are about.
    notes: Vec<(u64, u64)>,
    /// Why the last attempt to talk failed, for a toast.
    pub refused: Option<String>,
    /// Quests the player took in the dialog box, for the host.
    pub accepted: Vec<u32>,
}

fn act(a: Act) -> TalkAct {
    match a {
        Act::Opinion(n) => TalkAct::Opinion(n),
        Act::End => TalkAct::End,
        Act::Refuse => TalkAct::Refuse,
        Act::Flee => TalkAct::Flee,
        Act::Attack => TalkAct::Attack,
    }
}

fn mood(opinion: i16) -> &'static str {
    match Attitude::of(opinion) {
        Attitude::Hatred => "hateful",
        Attitude::Hostile => "hostile",
        Attitude::Wary => "wary",
        Attitude::Neutral => "neutral",
        Attitude::Friendly => "friendly",
        Attitude::Devoted => "devoted",
    }
}

impl Talker {
    pub fn new() -> Self {
        let model = dialog::find_model(Path::new("models"));
        match &model {
            Some(m) => log::info!("dialog model: {}", m.display()),
            None => log::warn!("no dialog model in models/: people cannot talk"),
        }
        Self { brain: Brain::start(model), convo: None, waiting: None, notes: Vec::new(), refused: None, accepted: Vec::new() }
    }

    /// True while a conversation is open or about to open: the keyboard belongs to the dialog box.
    pub fn busy(&self) -> bool {
        self.convo.is_some() || self.waiting.is_some()
    }

    pub fn open(&mut self, client: &mut Client, entity: u64) {
        if self.busy() {
            return;
        }
        self.waiting = Some(entity);
        client.send(ClientMsg::Talk { entity });
    }

    fn ask(&mut self) {
        let Some(c) = &mut self.convo else { return };
        while c.messages.iter().map(|m| m.text.len()).sum::<usize>() > MAX_CHARS && c.messages.len() > 4 {
            c.messages.drain(1..3);
        }
        let req = Request { messages: c.messages.clone(), grammar: Some(talk::GRAMMAR.into()), max_tokens: 150, temperature: 0.75 };
        c.partial.clear();
        c.pending = Some(self.brain.ask(req));
    }

    pub fn event(&mut self, ev: TalkEvent, society: &Society, client: &mut Client, player: &str, race: &str, time_of_day: f32) {
        match ev {
            TalkEvent::Opened { entity, npc, opinion, memories, offers, news } => {
                if self.waiting != Some(entity) {
                    client.send(ClientMsg::TalkEnd { entity, memory: None });
                    return;
                }
                self.waiting = None;
                let id = NpcId(npc);
                let n = society.npc(id);
                let tasks: Vec<String> = offers.iter().map(|q| format!("{}: {}", q.title, q.story)).collect();
                let m = Meeting { player, race, opinion, memories: &memories, time_of_day, tasks: &tasks, news: &news };
                let messages = vec![Message::new(Role::System, talk::card(society, id, &m)), Message::new(Role::User, talk::opening(&m))];
                self.convo = Some(Convo {
                    entity,
                    npc: id,
                    name: n.display_name(),
                    role: n.occupation.clone(),
                    opinion,
                    messages,
                    lines: Vec::new(),
                    input: String::new(),
                    pending: None,
                    partial: String::new(),
                    over: None,
                    offers,
                    taken: Vec::new(),
                });
                self.ask();
            }
            TalkEvent::Refused { entity, reason } => {
                if self.waiting == Some(entity) {
                    self.waiting = None;
                    self.refused = Some(reason);
                }
            }
            TalkEvent::Closed { entity } => {
                if let Some(c) = &mut self.convo
                    && c.entity == entity
                    && c.over.is_none()
                {
                    c.over = Some("They have nothing more to say.".into());
                }
            }
            TalkEvent::Opinion { entity, opinion } => {
                if let Some(c) = &mut self.convo
                    && c.entity == entity
                {
                    c.opinion = opinion;
                }
            }
        }
    }

    pub fn update(&mut self, client: &mut Client) {
        for reply in self.brain.poll() {
            match reply {
                Reply::Token { id, text } => {
                    if let Some(c) = &mut self.convo
                        && c.pending == Some(id)
                    {
                        c.partial.push_str(&text);
                    }
                }
                Reply::Done { id, text, tokens, seconds } => {
                    if let Some(k) = self.notes.iter().position(|n| n.0 == id) {
                        let (_, entity) = self.notes.remove(k);
                        log::info!("memory: {}", text.trim());
                        client.send(ClientMsg::TalkEnd { entity, memory: Some(text.trim().to_string()) });
                        continue;
                    }
                    let Some(c) = &mut self.convo else { continue };
                    if c.pending != Some(id) {
                        continue;
                    }
                    log::info!("{}: {} ({tokens} tokens, {:.1} tok/s)", c.name, text.replace('\n', " "), tokens as f32 / seconds.max(1e-3));
                    c.pending = None;
                    c.partial.clear();
                    let line = talk::parse(&text);
                    c.messages.push(Message::new(Role::Assistant, text));
                    if !line.speech.is_empty() {
                        c.lines.push((true, line.speech));
                    }
                    if !line.acts.is_empty() {
                        client.send(ClientMsg::Said { entity: c.entity, acts: line.acts.iter().map(|a| act(*a)).collect() });
                    }
                    for a in &line.acts {
                        let why = match a {
                            Act::End => "They end the conversation.",
                            Act::Refuse => "They turn their back on you.",
                            Act::Flee => "They run from you!",
                            Act::Attack => "They attack you!",
                            Act::Opinion(_) => continue,
                        };
                        c.over.get_or_insert_with(|| why.into());
                    }
                }
                Reply::Failed { id, error } => {
                    self.notes.retain(|n| n.0 != id);
                    if let Some(c) = &mut self.convo
                        && c.pending == Some(id)
                    {
                        log::warn!("dialog failed: {error}");
                        c.pending = None;
                        c.lines.push((true, "(They stare at you blankly.)".into()));
                    }
                }
            }
        }
    }

    fn say(&mut self) {
        let Some(c) = &mut self.convo else { return };
        let text = c.input.trim().to_string();
        if text.is_empty() || c.pending.is_some() || c.over.is_some() {
            return;
        }
        c.input.clear();
        c.lines.push((false, text.clone()));
        c.messages.push(Message::new(Role::User, text));
        self.ask();
    }

    /// Ends the conversation: frees the person on the host now, and sends their memory of it once written.
    pub fn close(&mut self, client: &mut Client, society: &Society, player: &str) {
        self.waiting = None;
        let Some(c) = self.convo.take() else { return };
        if let Some(id) = c.pending {
            self.brain.cancel(id);
        }
        client.send(ClientMsg::TalkEnd { entity: c.entity, memory: None });
        if c.lines.iter().any(|l| !l.0) {
            let (system, user) = talk::memory_request(society, c.npc, player, &c.lines);
            let req = Request { messages: vec![Message::new(Role::System, system), Message::new(Role::User, user)], grammar: Some(talk::ONE_LINE.into()), max_tokens: 60, temperature: 0.3 };
            self.notes.push((self.brain.ask(req), c.entity));
        }
    }

    /// For scripted test runs: take every quest on offer.
    pub fn accept_all(&mut self) {
        if let Some(c) = &mut self.convo {
            for q in &c.offers {
                if !c.taken.contains(&q.id) {
                    c.taken.push(q.id);
                    self.accepted.push(q.id);
                }
            }
        }
    }

    /// For scripted test runs: say something as the player.
    pub fn script_say(&mut self, text: &str) {
        if let Some(c) = &mut self.convo {
            c.input = text.to_string();
        }
        self.say();
    }

    /// The dialog box. Returns true when the player asked to leave.
    pub fn ui(&mut self, ctx: &egui::Context) -> bool {
        let status = self.brain.status();
        let Some(c) = &mut self.convo else { return false };
        let mut leave = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let mut send = false;
        let width = (ctx.content_rect().width() * 0.5).clamp(520.0, 820.0);
        egui::Area::new(egui::Id::unique("dialog")).anchor(egui::Align2::CENTER_BOTTOM, [0.0, -24.0]).show(ctx, |ui| {
            egui::Frame::new()
                .fill(GLASS.gamma_multiply(0.92))
                .stroke(egui::Stroke::new(1.5, BRONZE_DARK))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(18, 14))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&c.name).font(title_font(22.0)).color(BRONZE));
                        ui.label(RichText::new(format!("  {}  ·  {}", c.role, mood(c.opinion))).font(heading_font(16.0)).color(TEXT.gamma_multiply(0.7)));
                    });
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().max_height(260.0).stick_to_bottom(true).auto_shrink([false, true]).show(ui, |ui| {
                        for (npc, text) in &c.lines {
                            line(ui, *npc, text);
                        }
                        if c.pending.is_some() {
                            let so_far = talk::spoken(&c.partial);
                            let waiting = match &status {
                                Status::Loading => "(waking up the voices...)",
                                _ => "...",
                            };
                            line(ui, true, if so_far.is_empty() { waiting } else { so_far });
                        }
                        if let Status::Missing | Status::Failed(_) = &status {
                            let why = match &status {
                                Status::Failed(e) => format!("The dialog model failed to load: {e}"),
                                _ => "No dialog model found: put a .gguf model in the models folder.".into(),
                            };
                            ui.label(RichText::new(why).color(Color32::from_rgb(230, 120, 100)));
                        }
                        if let Some(why) = &c.over {
                            ui.label(RichText::new(why).italics().color(TEXT.gamma_multiply(0.6)));
                        }
                    });
                    for q in &c.offers {
                        ui.add_space(6.0);
                        let taken = c.taken.contains(&q.id);
                        egui::Frame::new().fill(Color32::from_rgba_unmultiplied(40, 32, 14, 140)).stroke(egui::Stroke::new(1.0, crate::journal::kind_color(q.kind).gamma_multiply(0.7))).corner_radius(4.0).inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("{}:", q.kind.name())).font(heading_font(15.0)).color(crate::journal::kind_color(q.kind)));
                                ui.label(RichText::new(&q.title).font(heading_font(17.0)).color(crate::journal::GOLD));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if taken {
                                        ui.label(RichText::new("In your journal").italics().color(TEAL));
                                    } else if ui.button(RichText::new("Accept").size(15.0)).clicked() {
                                        c.taken.push(q.id);
                                        self.accepted.push(q.id);
                                    }
                                });
                            });
                            if let Some(l) = &q.line {
                                ui.label(RichText::new(l).size(13.0).color(crate::journal::GOLD.gamma_multiply(0.85)));
                            }
                            ui.label(RichText::new(&q.story).size(15.0).color(TEXT.gamma_multiply(0.9)));
                            ui.label(RichText::new(format!("Danger: {}    Reward: {}", crate::journal::danger(q.danger).name(), q.reward)).size(13.0).color(TEXT.gamma_multiply(0.6)));
                        });
                    }
                    ui.add_space(8.0);
                    if c.over.is_none() {
                        let edit = egui::TextEdit::singleline(&mut c.input).hint_text("Say something...").desired_width(f32::INFINITY).font(egui::FontId::proportional(18.0));
                        let r = ui.add(edit);
                        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            send = true;
                        }
                        r.request_focus();
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new(if c.over.is_none() { "Enter: speak     Esc: leave" } else { "Esc or E: leave" }).size(14.0).color(TEXT.gamma_multiply(0.5)));
                    if c.over.is_some() && ui.input(|i| i.key_pressed(egui::Key::E)) {
                        leave = true;
                    }
                });
        });
        if send {
            self.say();
        }
        leave
    }
}

fn line(ui: &mut egui::Ui, npc: bool, text: &str) {
    let (who, color) = if npc { ("", TEXT) } else { ("You:  ", TEAL) };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if !who.is_empty() {
            ui.label(RichText::new(who).font(heading_font(17.0)).color(color.gamma_multiply(0.8)));
        }
        ui.label(RichText::new(text).size(18.0).color(if npc { color } else { color.gamma_multiply(0.85) }));
    });
    ui.add_space(4.0);
}
