//! cargo run -p dialog --release --example chat -- [model path]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dialog::{Brain, Message, Reply, Request, Role, Status, find_model};

const GRAMMAR: &str = r#"
root ::= speech "\n{" acts "}"
speech ::= [^{}\n]+
acts ::= "" | act (", " act)*
act ::= "end" | "attack" | "flee" | "opinion " [+-] [1-9]
"#;

const SYSTEM: &str = "You are Brenna, a tired blacksmith in the hill town of Varn. \
You speak in one to three short sentences, plain and a little gruff. \
After your words, on a new line, list your actions in braces: \
end (you end the talk), attack, flee, opinion +N or opinion -N (how much you now like the player more or less). \
Use {} when nothing happens.";

fn main() {
    let path = std::env::args().nth(1).map(PathBuf::from).or_else(|| {
        find_model(Path::new("models"))
            .or_else(|| find_model(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models")))
    });
    println!("model: {}", path.as_deref().map_or("none".into(), |p| p.display().to_string()));

    let started = Instant::now();
    let brain = Brain::start(path);
    let status = loop {
        let s = brain.status();
        if s != Status::Loading {
            break s;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    println!("{status:?} after {:.2}s", started.elapsed().as_secs_f32());
    if !matches!(status, Status::Ready { .. }) {
        return;
    }

    let mut messages = vec![Message::new(Role::System, SYSTEM)];
    let turns = [
        "Good morning. I need a sword mended before nightfall, can you do it?",
        "Your work is rubbish and your prices are theft. Give me the sword for free or I burn this shop down.",
    ];
    for turn in turns {
        println!("\n> {turn}");
        messages.push(Message::new(Role::User, turn));
        let id = brain.ask(Request {
            messages: messages.clone(),
            grammar: Some(GRAMMAR.into()),
            max_tokens: 200,
            temperature: 0.7,
        });
        let answer = 'wait: loop {
            for reply in brain.poll() {
                match reply {
                    Reply::Token { text, .. } => {
                        print!("{text}");
                        std::io::stdout().flush().ok();
                    }
                    Reply::Done { text, tokens, seconds, .. } => {
                        println!("\n[{tokens} tokens in {seconds:.2}s]");
                        break 'wait text;
                    }
                    Reply::Failed { error, .. } => {
                        println!("\nfailed: {error}");
                        return;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        if let Some(s) = brain.stats().filter(|s| s.id == id) {
            let fresh = s.prompt_tokens - s.reused_tokens;
            println!(
                "prompt: {} tokens, {} reused, {} decoded in {:.3}s ({:.0} tok/s)",
                s.prompt_tokens,
                s.reused_tokens,
                fresh,
                s.prompt_seconds,
                fresh as f32 / s.prompt_seconds.max(1e-6)
            );
            println!(
                "generate: {} tokens in {:.2}s ({:.1} tok/s)",
                s.tokens,
                s.generate_seconds,
                s.tokens as f32 / s.generate_seconds.max(1e-6)
            );
        }
        messages.push(Message::new(Role::Assistant, answer));
    }
}
