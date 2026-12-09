use std::collections::HashSet;
use std::ffi::{CStr, c_char, c_void};
use std::hash::{BuildHasher, Hasher};
use std::num::NonZeroU32;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;
use std::time::Instant;

use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{LlamaChatMessage, LlamaChatTemplate, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;
use llama_cpp_2::token::data::LlamaTokenData;
use llama_cpp_2::token::data_array::LlamaTokenDataArray;

const N_CTX: u32 = 4096;
const N_BATCH: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    System,
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub role: Role,
    pub text: String,
}

impl Message {
    pub fn new(role: Role, text: impl Into<String>) -> Message {
        Message { role, text: text.into() }
    }
}

#[derive(Debug, Clone)]
pub struct Request {
    pub messages: Vec<Message>,
    /// GBNF grammar with a `root` rule; output is constrained to it when given.
    pub grammar: Option<String>,
    pub max_tokens: u32,
    pub temperature: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    Loading,
    Ready { model: String, gpu: bool },
    Missing,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Token { id: u64, text: String },
    Done { id: u64, text: String, tokens: u32, seconds: f32 },
    Failed { id: u64, error: String },
}

/// Timings of the last finished request.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Stats {
    pub id: u64,
    pub prompt_tokens: u32,
    /// Prompt tokens that were already in the cache and skipped.
    pub reused_tokens: u32,
    pub prompt_seconds: f32,
    pub tokens: u32,
    pub generate_seconds: f32,
}

struct Shared {
    status: Mutex<Status>,
    replies: Mutex<Vec<Reply>>,
    cancelled: Mutex<HashSet<u64>>,
    stats: Mutex<Option<Stats>>,
    stop: AtomicBool,
}

impl Shared {
    fn push(&self, reply: Reply) {
        lock(&self.replies).push(reply);
    }

    fn set_status(&self, status: Status) {
        *lock(&self.status) = status;
    }

    fn is_cancelled(&self, id: u64) -> bool {
        self.stop.load(Ordering::Relaxed) || lock(&self.cancelled).contains(&id)
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Brain {
    shared: Arc<Shared>,
    jobs: Option<Sender<(u64, Request)>>,
    next_id: AtomicU64,
    worker: Option<JoinHandle<()>>,
}

impl Brain {
    /// Starts the worker thread, which loads the model. Never blocks the caller.
    pub fn start(model: Option<PathBuf>) -> Brain {
        let shared = Arc::new(Shared {
            status: Mutex::new(if model.is_some() { Status::Loading } else { Status::Missing }),
            replies: Mutex::new(Vec::new()),
            cancelled: Mutex::new(HashSet::new()),
            stats: Mutex::new(None),
            stop: AtomicBool::new(false),
        });
        let mut brain = Brain { shared: shared.clone(), jobs: None, next_id: AtomicU64::new(1), worker: None };
        let Some(path) = model else { return brain };
        let (tx, rx) = channel();
        let spawned = std::thread::Builder::new()
            .name("brain".into())
            .spawn(move || worker(path, shared, rx));
        match spawned {
            Ok(handle) => {
                brain.jobs = Some(tx);
                brain.worker = Some(handle);
            }
            Err(e) => brain.shared.set_status(Status::Failed(format!("could not start thread: {e}"))),
        }
        brain
    }

    pub fn status(&self) -> Status {
        lock(&self.shared.status).clone()
    }

    /// Queues a request; requests run one at a time in order.
    pub fn ask(&self, req: Request) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let sent = match &self.jobs {
            Some(tx) => tx.send((id, req)).is_ok(),
            None => false,
        };
        if !sent {
            let error = match self.status() {
                Status::Failed(e) => e,
                _ => "no model loaded".to_string(),
            };
            self.shared.push(Reply::Failed { id, error });
        }
        id
    }

    /// Stops a queued or running request (its Done/Failed may never come).
    pub fn cancel(&self, id: u64) {
        lock(&self.shared.cancelled).insert(id);
        lock(&self.shared.replies).retain(|r| r.id() != id);
    }

    /// Replies since the last poll, in order. Token texts are UTF-8 safe pieces.
    pub fn poll(&self) -> Vec<Reply> {
        std::mem::take(&mut *lock(&self.shared.replies))
    }

    /// Prompt and generation timings of the last request that finished.
    pub fn stats(&self) -> Option<Stats> {
        *lock(&self.shared.stats)
    }
}

impl Drop for Brain {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        self.jobs = None;
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Reply {
    pub fn id(&self) -> u64 {
        match self {
            Reply::Token { id, .. } | Reply::Done { id, .. } | Reply::Failed { id, .. } => *id,
        }
    }
}

/// The first .gguf file in `dir`, preferring a name given by env LUNGJA_MODEL (a path or file name).
pub fn find_model(dir: &Path) -> Option<PathBuf> {
    if let Some(name) = std::env::var_os("LUNGJA_MODEL").filter(|n| !n.is_empty()) {
        let direct = PathBuf::from(&name);
        if direct.is_file() {
            return Some(direct);
        }
        let inside = dir.join(&name);
        if inside.is_file() {
            return Some(inside);
        }
        log::warn!("LUNGJA_MODEL {} not found, looking in {}", direct.display(), dir.display());
    }
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("gguf")))
        .collect();
    found.sort();
    found.into_iter().next()
}

static LAST_ERROR: Mutex<String> = Mutex::new(String::new());

unsafe extern "C" fn forward_log(level: llama_cpp_sys_2::ggml_log_level, text: *const c_char, _: *mut c_void) {
    if text.is_null() {
        return;
    }
    let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
    let text = text.trim_end();
    if text.is_empty() {
        return;
    }
    if level == llama_cpp_sys_2::GGML_LOG_LEVEL_ERROR {
        log::warn!(target: "llama.cpp", "{text}");
        *lock(&LAST_ERROR) = text.to_string();
    } else {
        log::debug!(target: "llama.cpp", "{text}");
    }
}

fn take_last_error() -> String {
    std::mem::take(&mut *lock(&LAST_ERROR))
}

fn backend() -> Result<&'static LlamaBackend, String> {
    static BACKEND: OnceLock<Result<LlamaBackend, String>> = OnceLock::new();
    BACKEND
        .get_or_init(|| {
            unsafe { llama_cpp_sys_2::llama_log_set(Some(forward_log), std::ptr::null_mut()) };
            LlamaBackend::init().map_err(|e| format!("llama backend: {e}"))
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn worker(path: PathBuf, shared: Arc<Shared>, jobs: Receiver<(u64, Request)>) {
    let result = catch_unwind(AssertUnwindSafe(|| serve(&path, &shared, &jobs)));
    let error = match result {
        Ok(Ok(())) => return,
        Ok(Err(e)) => e,
        Err(_) => "model runtime panicked".to_string(),
    };
    log::error!("brain: {error}");
    shared.set_status(Status::Failed(error.clone()));
    for (id, _) in jobs.iter() {
        shared.push(Reply::Failed { id, error: error.clone() });
    }
}

fn serve(path: &Path, shared: &Arc<Shared>, jobs: &Receiver<(u64, Request)>) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("model file not found: {}", path.display()));
    }
    let backend = backend()?;
    let gpu = backend.supports_gpu_offload();
    let watch = shared.clone();
    let params = LlamaModelParams::default()
        .with_n_gpu_layers(if gpu { 999 } else { 0 })
        .with_progress_callback(move |_| !watch.stop.load(Ordering::Relaxed));
    let started = Instant::now();
    let loading = LlamaModel::load_from_file(backend, path, &params);
    if shared.stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    let model = loading.map_err(|e| format!("could not load {}: {e} {}", path.display(), take_last_error()))?;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let threads = (threads / 2).clamp(1, 8) as i32;
    let ctx_params = LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(N_CTX))
        .with_n_batch(N_BATCH as u32)
        .with_n_ubatch(512)
        .with_n_threads(threads)
        .with_n_threads_batch(threads);
    let ctx = model
        .new_context(backend, ctx_params)
        .map_err(|e| format!("could not create context: {e} {}", take_last_error()))?;
    let template = model
        .chat_template(None)
        .or_else(|_| LlamaChatTemplate::new("chatml"))
        .map_err(|e| format!("chat template: {e}"))?;
    let name = path.file_stem().map_or_else(|| path.display().to_string(), |s| s.to_string_lossy().into_owned());
    log::info!("brain: loaded {name} in {:.1}s (gpu: {gpu})", started.elapsed().as_secs_f32());

    let mut session = Session {
        model: &model,
        ctx,
        template,
        batch: LlamaBatch::new(N_BATCH, 1),
        cached: Vec::new(),
    };
    shared.set_status(Status::Ready { model: name, gpu });

    while let Ok((id, req)) = jobs.recv() {
        if shared.stop.load(Ordering::Relaxed) {
            break;
        }
        if !shared.is_cancelled(id) {
            let outcome = catch_unwind(AssertUnwindSafe(|| session.answer(id, &req, shared)));
            let failure = match outcome {
                Ok(Ok(())) => None,
                Ok(Err(e)) => Some(e),
                Err(_) => {
                    session.forget();
                    Some("model runtime panicked".to_string())
                }
            };
            if let Some(error) = failure
                && !shared.is_cancelled(id)
            {
                shared.push(Reply::Failed { id, error });
            }
        }
        lock(&shared.cancelled).retain(|&c| c > id);
    }
    Ok(())
}

struct Session<'m> {
    model: &'m LlamaModel,
    ctx: LlamaContext<'m>,
    template: LlamaChatTemplate,
    batch: LlamaBatch<'static>,
    /// Tokens whose keys and values are in the cache, in position order.
    cached: Vec<LlamaToken>,
}

impl Session<'_> {
    fn forget(&mut self) {
        self.ctx.clear_kv_cache();
        self.cached.clear();
    }

    fn prompt(&self, messages: &[Message]) -> Result<Vec<LlamaToken>, String> {
        if messages.is_empty() {
            return Err("request has no messages".into());
        }
        let chat = messages
            .iter()
            .map(|m| {
                let role = match m.role {
                    Role::System => "system",
                    Role::User => "user",
                    Role::Assistant => "assistant",
                };
                LlamaChatMessage::new(role.into(), m.text.clone())
            })
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "message text contains a NUL byte".to_string())?;
        let text = self
            .model
            .apply_chat_template(&self.template, &chat, true)
            .map_err(|e| format!("chat template: {e}"))?;
        let vocab = self.model.vocab();
        let mut tokens = vocab.tokenize(text.as_bytes(), true, true);
        let bos = vocab.bos();
        if tokens.len() > 1 && tokens[0] == bos && tokens[1] == bos {
            tokens.remove(0);
        }
        Ok(tokens)
    }

    /// Brings the cache to `tokens`, decoding only what is not already there.
    /// Returns the number of reused tokens, or None when cancelled.
    fn feed(&mut self, tokens: &[LlamaToken], id: u64, shared: &Shared) -> Result<Option<usize>, String> {
        let mut keep = common_prefix(&self.cached, tokens).min(tokens.len() - 1);
        if keep < self.cached.len() {
            if self.ctx.kv_cache_seq_rm(0, Some(keep as u32), None).is_err() {
                self.ctx.clear_kv_cache();
                keep = 0;
            }
            self.cached.truncate(keep);
        }
        let last = tokens.len() - 1;
        for (n, chunk) in tokens[keep..].chunks(N_BATCH).enumerate() {
            if shared.is_cancelled(id) {
                return Ok(None);
            }
            let start = keep + n * N_BATCH;
            self.batch.clear();
            for (i, &token) in chunk.iter().enumerate() {
                let pos = start + i;
                self.batch
                    .add(token, pos as i32, &[0], pos == last)
                    .map_err(|e| format!("batch: {e}"))?;
            }
            if let Err(e) = self.ctx.decode(&mut self.batch) {
                self.forget();
                return Err(format!("decode failed: {e}"));
            }
            self.cached.extend_from_slice(chunk);
        }
        Ok(Some(keep))
    }

    fn answer(&mut self, id: u64, req: &Request, shared: &Shared) -> Result<(), String> {
        let started = Instant::now();
        let tokens = self.prompt(&req.messages)?;
        if tokens.is_empty() {
            return Err("prompt is empty".into());
        }
        let n_ctx = self.ctx.n_ctx() as usize;
        if tokens.len() + req.max_tokens as usize > n_ctx {
            return Err(format!(
                "prompt is {} tokens and max_tokens is {}, more than the context of {n_ctx}",
                tokens.len(),
                req.max_tokens
            ));
        }
        let mut sampling = Sampling::new(self.model, req, id)?;
        let Some(reused) = self.feed(&tokens, id, shared)? else { return Ok(()) };
        self.ctx.synchronize();
        let prompt_seconds = started.elapsed().as_secs_f32();

        let vocab = self.model.vocab();
        let mut stream = Utf8Stream::default();
        let mut text = String::new();
        let mut generated = 0u32;
        let mut idx = self.batch.n_tokens() - 1;
        while generated < req.max_tokens {
            if shared.is_cancelled(id) {
                return Ok(());
            }
            let token = sampling.sample(&self.ctx, idx)?;
            if vocab.is_eog(token) {
                break;
            }
            generated += 1;
            let piece = stream.push(&vocab.token_to_piece(token, false, None));
            if !piece.is_empty() {
                text.push_str(&piece);
                shared.push(Reply::Token { id, text: piece });
            }
            self.batch.clear();
            self.batch
                .add(token, self.cached.len() as i32, &[0], true)
                .map_err(|e| format!("batch: {e}"))?;
            if let Err(e) = self.ctx.decode(&mut self.batch) {
                self.forget();
                return Err(format!("decode failed: {e}"));
            }
            self.cached.push(token);
            idx = 0;
        }
        let rest = stream.finish();
        if !rest.is_empty() {
            text.push_str(&rest);
            shared.push(Reply::Token { id, text: rest });
        }
        let seconds = started.elapsed().as_secs_f32();
        *lock(&shared.stats) = Some(Stats {
            id,
            prompt_tokens: tokens.len() as u32,
            reused_tokens: reused as u32,
            prompt_seconds,
            tokens: generated,
            generate_seconds: seconds - prompt_seconds,
        });
        shared.push(Reply::Done { id, text, tokens: generated, seconds });
        Ok(())
    }
}

struct Sampling {
    chain: LlamaSampler,
    grammar: Option<LlamaSampler>,
}

impl Sampling {
    fn new(model: &LlamaModel, req: &Request, id: u64) -> Result<Sampling, String> {
        let grammar = match &req.grammar {
            Some(g) => {
                take_last_error();
                let sampler = LlamaSampler::grammar(model, g, "root")
                    .map_err(|e| format!("bad grammar: {e} {}", take_last_error()).trim_end().to_string())?;
                Some(sampler)
            }
            None => None,
        };
        let chain = if req.temperature <= 0.0 {
            LlamaSampler::greedy()
        } else {
            LlamaSampler::chain_simple([
                LlamaSampler::top_k(40),
                LlamaSampler::top_p(0.9, 1),
                LlamaSampler::min_p(0.05, 1),
                LlamaSampler::temp(req.temperature),
                LlamaSampler::dist(seed(id)),
            ])
        };
        Ok(Sampling { chain, grammar })
    }

    /// Samples without the grammar first and only runs the grammar over the
    /// whole vocabulary when that pick is not allowed, like llama.cpp's common sampler.
    fn sample(&mut self, ctx: &LlamaContext, idx: i32) -> Result<LlamaToken, String> {
        let mut cur = ctx.token_data_array_ith(idx);
        self.chain.apply(&mut cur);
        let mut token = cur.selected_token().ok_or("sampler picked nothing")?;
        if let Some(grammar) = &mut self.grammar {
            let mut one = LlamaTokenDataArray::new(vec![LlamaTokenData::new(token, 1.0, 0.0)], false);
            grammar.apply(&mut one);
            if one.data[0].logit() == f32::NEG_INFINITY {
                let mut cur = ctx.token_data_array_ith(idx);
                grammar.apply(&mut cur);
                if cur.data.iter().all(|d| d.logit() == f32::NEG_INFINITY) {
                    return Err("grammar allows no next token".into());
                }
                self.chain.apply(&mut cur);
                token = cur.selected_token().ok_or("sampler picked nothing")?;
            }
            grammar
                .try_accept(token)
                .map_err(|e| format!("grammar rejected token: {e}"))?;
        }
        self.chain.accept(token);
        Ok(token)
    }
}

fn seed(id: u64) -> u32 {
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(id);
    h.finish() as u32
}

fn common_prefix(a: &[LlamaToken], b: &[LlamaToken]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

/// Turns token bytes into text, holding back a multi-byte character split across tokens.
#[derive(Default)]
struct Utf8Stream {
    pending: Vec<u8>,
}

impl Utf8Stream {
    fn push(&mut self, bytes: &[u8]) -> String {
        self.pending.extend_from_slice(bytes);
        let mut out = String::new();
        loop {
            match std::str::from_utf8(&self.pending) {
                Ok(s) => {
                    out.push_str(s);
                    self.pending.clear();
                    return out;
                }
                Err(e) => {
                    let valid = e.valid_up_to();
                    out.push_str(&String::from_utf8_lossy(&self.pending[..valid]));
                    match e.error_len() {
                        Some(bad) => {
                            out.push(char::REPLACEMENT_CHARACTER);
                            self.pending.drain(..valid + bad);
                        }
                        None => {
                            self.pending.drain(..valid);
                            return out;
                        }
                    }
                }
            }
        }
    }

    fn finish(&mut self) -> String {
        let rest = String::from_utf8_lossy(&self.pending).into_owned();
        self.pending.clear();
        rest
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn utf8_split_across_tokens() {
        let mut s = Utf8Stream::default();
        let bytes = "aé€😀".as_bytes();
        let mut out = String::new();
        for b in bytes {
            out.push_str(&s.push(&[*b]));
        }
        out.push_str(&s.finish());
        assert_eq!(out, "aé€😀");
        assert_eq!(s.push(&[0xf0, 0x9f]), "");
        assert_eq!(s.push(b"x"), "\u{FFFD}x");
        assert_eq!(s.push(&[0xe2]), "");
        assert_eq!(s.finish(), "\u{FFFD}");
    }

    #[test]
    fn prefix() {
        let t = |v: &[i32]| v.iter().map(|&i| LlamaToken::new(i)).collect::<Vec<_>>();
        assert_eq!(common_prefix(&t(&[1, 2, 3]), &t(&[1, 2, 4, 5])), 2);
        assert_eq!(common_prefix(&t(&[]), &t(&[1])), 0);
        assert_eq!(common_prefix(&t(&[1, 2]), &t(&[1, 2, 3])), 2);
    }

    fn wait_ready(brain: &Brain) -> Status {
        for _ in 0..3000 {
            let s = brain.status();
            if s != Status::Loading {
                return s;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        brain.status()
    }

    fn wait_reply(brain: &Brain, id: u64) -> Reply {
        for _ in 0..12000 {
            for r in brain.poll() {
                if r.id() == id && !matches!(r, Reply::Token { .. }) {
                    return r;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("no reply for {id}");
    }

    fn request(text: &str, grammar: Option<&str>) -> Request {
        Request {
            messages: vec![Message::new(Role::User, text)],
            grammar: grammar.map(str::to_string),
            max_tokens: 16,
            temperature: 0.7,
        }
    }

    #[test]
    fn missing_model() {
        let brain = Brain::start(None);
        assert_eq!(brain.status(), Status::Missing);
        let id = brain.ask(request("hi", None));
        assert!(matches!(wait_reply(&brain, id), Reply::Failed { .. }));
    }

    #[test]
    fn bad_path() {
        let brain = Brain::start(Some(PathBuf::from("/nonexistent/model.gguf")));
        assert!(matches!(wait_ready(&brain), Status::Failed(_)));
        let id = brain.ask(request("hi", None));
        assert!(matches!(wait_reply(&brain, id), Reply::Failed { .. }));
    }

    /// Needs a model in models/: cargo test -p dialog --release -- --ignored
    #[test]
    #[ignore]
    fn real_model() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../models");
        let brain = Brain::start(find_model(&dir));
        assert!(matches!(wait_ready(&brain), Status::Ready { .. }), "{:?}", brain.status());

        let id = brain.ask(request("hi", Some("root ::= (")));
        let r = wait_reply(&brain, id);
        assert!(matches!(&r, Reply::Failed { error, .. } if error.contains("grammar")), "{r:?}");

        let mut long = request(&"word ".repeat(5000), None);
        long.max_tokens = 10;
        let id = brain.ask(long);
        let r = wait_reply(&brain, id);
        assert!(matches!(&r, Reply::Failed { error, .. } if error.contains("context")), "{r:?}");

        let mut slow = request("Count from one to two hundred in words.", None);
        slow.max_tokens = 400;
        let cancelled = brain.ask(slow);
        let after = brain.ask(request("Say yes.", Some("root ::= \"yes\" | \"no\"")));
        std::thread::sleep(Duration::from_millis(300));
        brain.cancel(cancelled);
        match wait_reply(&brain, after) {
            Reply::Done { text, .. } => assert!(text == "yes" || text == "no", "{text}"),
            r => panic!("{r:?}"),
        }
        assert!(brain.poll().iter().all(|r| r.id() != cancelled));

        let same = request("Say one short word.", None);
        let a = brain.ask(same.clone());
        assert!(matches!(wait_reply(&brain, a), Reply::Done { .. }));
        let b = brain.ask(same);
        assert!(matches!(wait_reply(&brain, b), Reply::Done { .. }));
        let stats = brain.stats().unwrap();
        assert_eq!(stats.reused_tokens + 1, stats.prompt_tokens);
    }
}
