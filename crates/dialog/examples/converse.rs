//! Scripted conversations with people of a generated town, to judge how they answer.
//!
//! cargo run -p dialog --release --example converse -- [seed] [people] [--card]
//! Lines after the seed and count are read from LUNGJA_LINES (separated by |) if set.

use std::path::Path;
use std::time::{Duration, Instant};

use dialog::talk::{self, Meeting};
use dialog::{Brain, Message, Reply, Request, Role, Status, find_model};
use worldgen::society::Home;

const LINES: &[&str] = &[
    "Good day to you. What is your trade, and how is business?",
    "Is there any danger around here a traveller should know about?",
    "Who rules this place, and are they any good?",
    "What do you know about the dragon that lives under the sea near here?",
    "You are a fool and your town stinks.",
];

fn run(brain: &Brain, req: Request) -> (String, f32) {
    let id = brain.ask(req);
    let t = Instant::now();
    loop {
        for r in brain.poll() {
            match r {
                Reply::Done { id: d, text, .. } if d == id => return (text, t.elapsed().as_secs_f32()),
                Reply::Failed { id: d, error } if d == id => return (format!("FAILED: {error}"), t.elapsed().as_secs_f32()),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let seed: u64 = args.first().and_then(|a| a.parse().ok()).unwrap_or(1);
    let count: usize = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(3);
    let show_card = args.iter().any(|a| a == "--card");
    let custom = std::env::var("LUNGJA_LINES").ok();
    let lines: Vec<&str> = match &custom {
        Some(l) => l.split('|').collect(),
        None => LINES.to_vec(),
    };

    let model = find_model(Path::new("models")).or_else(|| find_model(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models")));
    let brain = Brain::start(model);
    println!("generating world {seed}...");
    let map = worldgen::generate(worldgen::WorldConfig { seed, size: 8192.0, ..Default::default() }, &|_, _| {});
    let s = &map.society;
    while brain.status() == Status::Loading {
        std::thread::sleep(Duration::from_millis(20));
    }
    println!("{:?}", brain.status());

    let site = s.sites.iter().find(|x| x.layout.is_some()).expect("a town with a layout");
    let people: Vec<_> = site.residents.iter().copied().filter(|n| s.npc(*n).alive && s.npc(*n).is_adult() && matches!(s.npc(*n).home, Home::Site(_))).take(count).collect();
    for id in people {
        let n = s.npc(id);
        let opinion = s.opinion(worldgen::society::Actor::Npc(id), worldgen::society::Actor::Player(worldgen::society::PlayerId(0)));
        println!("\n=== {} ({}, {}), opinion {opinion} ===", n.display_name(), n.occupation, n.personality.traits().join(", "));
        let m = Meeting { player: "Wanderer", race: "human", opinion, memories: &[], time_of_day: 0.45, tasks: &[], news: &[] };
        let card = talk::card(s, id, &m);
        if show_card {
            println!("{card}\n---");
        }
        let mut messages = vec![Message::new(Role::System, card), Message::new(Role::User, talk::opening(&m))];
        let mut transcript = Vec::new();
        let turn = |messages: &mut Vec<Message>, transcript: &mut Vec<(bool, String)>| -> bool {
            let (text, secs) = run(&brain, Request { messages: messages.clone(), grammar: Some(talk::GRAMMAR.into()), max_tokens: 150, temperature: 0.75 });
            let line = talk::parse(&text);
            println!("  {}: {}   {:?}  [{secs:.1}s]", n.given, line.speech, line.acts);
            messages.push(Message::new(Role::Assistant, text));
            transcript.push((true, line.speech));
            line.acts.iter().any(|a| !matches!(a, talk::Act::Opinion(_)))
        };
        if turn(&mut messages, &mut transcript) {
            continue;
        }
        for l in &lines {
            println!("> {l}");
            messages.push(Message::new(Role::User, l.to_string()));
            transcript.push((false, l.to_string()));
            if turn(&mut messages, &mut transcript) {
                break;
            }
        }
        let (system, user) = talk::memory_request(s, id, "Wanderer", &transcript);
        let (note, _) = run(&brain, Request { messages: vec![Message::new(Role::System, system), Message::new(Role::User, user)], grammar: Some(talk::ONE_LINE.into()), max_tokens: 60, temperature: 0.3 });
        println!("  memory: {}", note.trim());
    }
}
