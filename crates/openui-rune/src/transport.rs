#![cfg_attr(target_arch = "wasm32", allow(dead_code))]
//! Host-configured HTTP streaming transport for OpenUI source.
//!
//! The worker thread does all network, byte assembly, incremental UTF-8
//! decoding and SSE framing; the UI thread only receives small tagged
//! events through a bounded channel and feeds them to the controller.
//! Parsing/evaluation itself runs on the UI thread inside
//! `Controller::push_chunk` — hosts should coalesce events per frame
//! (the demo merges consecutive text events into one push per poll)
//! so a burst cannot stall rendering. Nothing in this module runs on
//! the render path.
//!
//! Wire formats (documented, deliberately narrow — SSE is framing, not a
//! universal model API):
//!
//! - **Raw**: the response body is the OpenUI source as a UTF-8 stream.
//!   EOF is completion. This matches simple local proxies and test
//!   servers.
//! - **SSE** (`text/event-stream`): standard Server-Sent Events framing
//!   (CRLF or LF lines, `:` comments/heartbeats ignored, multi-line
//!   `data:` joined with `\n`, blank line dispatches). Event types:
//!   - `event: delta` — `data:` is a raw OpenUI text fragment.
//!   - `event: final` — `data:` is the complete document (replaces any
//!     partial assembly; the controller is fed it as a finished source).
//!   - `event: edit` — `data:` is an incremental edit patch.
//!   - `event: done` — explicit end of stream (required for SSE: EOF
//!     without `done`/`final` is an error, never silent completion).
//!   - `event: error` — `data:` is a server error message.
//!
//! Events with no `event:` field may instead carry a JSON envelope:
//! `{"type":"delta","text":"…"}`, `{"type":"final","text":"…"}`, or
//! `{"type":"edit","text":"…"}`. Non-JSON default events are treated
//! as deltas.
//!
//! Safety rules: only GET is ever issued (a stream request is replayed
//! by nothing, automatically or otherwise). Redirects are followed
//! manually at most 3 times, each hop re-validated, and the
//! `Authorization` header is never forwarded to a different origin. The
//! caller resolves any credential from its own environment/config and
//! passes the header value in; it is never logged here. Total bytes and
//! in-flight events are bounded; cancellation is checked between reads.
//! Every event is tagged with the caller's generation so a superseded
//! response can never mutate the current document (fencing).

#[cfg(not(target_arch = "wasm32"))]
use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc::SyncSender;
use std::sync::mpsc::{Receiver, sync_channel};
use std::time::Duration;

/// Wire framing used by an HTTP OpenUI Lang stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamFormat {
    /// Raw UTF-8 OpenUI Lang text streamed directly in the HTTP response body.
    Raw,
    /// Server-Sent Events stream carrying `delta`, `edit`, `final`, and `done` events.
    Sse,
}

/// Configuration for a bounded background HTTP/SSE stream started with [`start_stream`].
#[derive(Clone)]
pub struct StreamConfig {
    /// Host-selected endpoint URL. Model output never chooses this.
    pub url: String,
    /// Wire framing expected from the endpoint.
    pub format: StreamFormat,
    /// Optional pre-resolved `Authorization` header value (for example
    /// read by the host from its environment). Sent only to the first
    /// origin; dropped on cross-origin redirects. Never logged.
    pub authorization: Option<String>,
    /// Inactivity timeout applied to connects and reads.
    pub timeout: Duration,
    /// Hard cap on total response bytes; exceeding it fails the stream.
    pub max_bytes: usize,
}

impl std::fmt::Debug for StreamConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamConfig")
            .field("url", &self.url)
            .field("format", &self.format)
            .field(
                "authorization",
                &self.authorization.as_ref().map(|_| "<redacted>"),
            )
            .field("timeout", &self.timeout)
            .field("max_bytes", &self.max_bytes)
            .finish()
    }
}

impl StreamConfig {
    /// Creates a [`StreamConfig`] with default 15-second timeout, 4 MiB cap,
    /// and no authorization header.
    pub fn new(url: impl Into<String>, format: StreamFormat) -> Self {
        StreamConfig {
            url: url.into(),
            format,
            authorization: None,
            timeout: Duration::from_secs(15),
            max_bytes: 4 * 1024 * 1024,
        }
    }

    /// Origin (`scheme://host[:port]`) of a URL, for redirect checks.
    pub fn origin_of(url: &str) -> Option<String> {
        let after = url.split_once("://")?;
        let (scheme, rest) = after;
        if scheme.is_empty() || rest.is_empty() {
            return None;
        }
        let authority = rest.split(['/', '?', '#']).next()?;
        if authority.is_empty() {
            return None;
        }
        // Strip any userinfo for origin comparison/display.
        let hostport = authority.rsplit('@').next().unwrap_or(authority);
        Some(format!("{scheme}://{hostport}"))
    }
}

/// Events emitted by a background stream and polled via [`TransportHandle::poll`].
#[derive(Clone, Debug, PartialEq)]
pub enum TransportEvent {
    /// Incremental OpenUI source text (raw mode chunks, SSE deltas).
    Text(String),
    /// Complete final document (SSE `final`).
    Final(String),
    /// Incremental edit patch (SSE `edit`).
    Edit(String),
    /// Clean end of stream.
    Done,
    /// Failure with a human-readable, secret-free message. The last
    /// good UI stays usable; the host shows the error.
    Failed(String),
}

/// Handle to an active background HTTP/SSE stream created by [`start_stream`].
pub struct TransportHandle {
    generation: u64,
    cancel: Arc<AtomicBool>,
    rx: Receiver<(u64, TransportEvent)>,
}

impl std::fmt::Debug for TransportHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TransportHandle")
            .field("generation", &self.generation)
            .field("cancelled", &self.cancelled())
            .finish_non_exhaustive()
    }
}

impl TransportHandle {
    /// Returns the host-assigned generation tag fencing events from this stream.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Ask the worker to stop. It checks between reads and drops out;
    /// events already delivered keep their generation tag so the host
    /// can fence them.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// Returns `true` if [`Self::cancel`] has been called on this handle.
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// Drain pending events for this handle's generation.
    pub fn poll(&mut self) -> Vec<TransportEvent> {
        let mut out = Vec::new();
        while let Ok((generation, ev)) = self.rx.try_recv() {
            if generation == self.generation {
                let done = matches!(ev, TransportEvent::Done | TransportEvent::Failed(_));
                out.push(ev);
                if done {
                    break;
                }
            }
        }
        out
    }
}

/// Start a streaming GET on a worker thread. `generation` tags every
/// event; start a new generation (and cancel the old handle) to fence a
/// superseded response.
#[cfg(target_arch = "wasm32")]
pub fn start_stream(_cfg: StreamConfig, generation: u64) -> TransportHandle {
    let cancel = Arc::new(AtomicBool::new(false));
    let (tx, rx) = sync_channel::<(u64, TransportEvent)>(1);
    let _ = tx.try_send((
        generation,
        TransportEvent::Failed("HTTP/SSE transport is not available in WebAssembly".to_string()),
    ));
    TransportHandle {
        generation,
        cancel,
        rx,
    }
}

/// Start a streaming GET on a worker thread. `generation` tags every
/// event; start a new generation (and cancel the old handle) to fence a
/// superseded response.
#[cfg(not(target_arch = "wasm32"))]
pub fn start_stream(cfg: StreamConfig, generation: u64) -> TransportHandle {
    let cancel = Arc::new(AtomicBool::new(false));
    let (tx, rx) = sync_channel::<(u64, TransportEvent)>(64);
    let worker_cancel = cancel.clone();
    std::thread::spawn(move || {
        run(cfg, generation, worker_cancel, tx);
    });
    TransportHandle {
        generation,
        cancel,
        rx,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn send(
    tx: &SyncSender<(u64, TransportEvent)>,
    generation: u64,
    ev: TransportEvent,
    cancel: &AtomicBool,
) -> bool {
    if cancel.load(Ordering::SeqCst) {
        return false;
    }
    tx.send((generation, ev)).is_ok() && !cancel.load(Ordering::SeqCst)
}

#[cfg(not(target_arch = "wasm32"))]
fn run(
    cfg: StreamConfig,
    generation: u64,
    cancel: Arc<AtomicBool>,
    tx: SyncSender<(u64, TransportEvent)>,
) {
    match run_inner(&cfg, generation, &cancel, &tx) {
        Ok(()) => {}
        Err(msg) => {
            // Terminal events are delivered even for cancellation (the
            // generation tag lets hosts fence them); a dropped receiver
            // simply ends the worker.
            let _ = tx.send((generation, TransportEvent::Failed(msg)));
        }
    }
}

/// Perform the request (with manual bounded redirects) and return the
/// final 2xx response. Each hop is re-validated as http/https; the
/// Authorization header is dropped when the origin changes.
#[cfg(not(target_arch = "wasm32"))]
fn open_response(cfg: &StreamConfig, cancel: &AtomicBool) -> Result<ureq::Response, String> {
    // Validate/canonicalize the host-configured URL up front. URLs with
    // embedded credentials are refused (secrets belong in the
    // Authorization header channel, never in a URL we might echo).
    let parsed = url::Url::parse(&cfg.url)
        .map_err(|_| "invalid stream URL (expected scheme://host)".to_string())?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("stream URL must not contain credentials".to_string());
    }
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err("stream URL scheme must be http or https".to_string());
    }
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(cfg.timeout)
        .redirects(0)
        .max_idle_connections(0)
        .build();
    let mut url = parsed;
    let mut authorization = cfg.authorization.clone();
    let mut origin = origin_of_url(&url);
    for hop in 0..=3 {
        if cancel.load(Ordering::SeqCst) {
            return Err("cancelled".to_string());
        }
        let mut req = agent.get(url.as_str());
        req = req.set(
            "Accept",
            match cfg.format {
                StreamFormat::Raw => "text/plain; charset=utf-8",
                StreamFormat::Sse => "text/event-stream",
            },
        );
        if let Some(auth) = &authorization {
            req = req.set("Authorization", auth);
        }
        // Error strings never embed the request URL or the dependency's
        // Display text (ureq errors can contain the full URL): status
        // codes and validated origins only.
        let resp = match req.call() {
            Ok(r) => r,
            Err(ureq::Error::Status(code, _)) => {
                return Err(format!("HTTP {code} from {origin}"));
            }
            Err(ureq::Error::Transport(_)) => {
                return Err(format!("request failed ({origin})"));
            }
        };
        let status = resp.status();
        if (300..400).contains(&status) {
            if hop == 3 {
                return Err("too many redirects".to_string());
            }
            let Some(location) = resp.header("Location").map(str::to_string) else {
                return Err(format!("HTTP {status} without Location"));
            };
            let next = url
                .join(&location)
                .map_err(|_| "invalid redirect Location".to_string())?;
            if next.scheme() != "http" && next.scheme() != "https" {
                return Err("redirect to non-http(s) refused".to_string());
            }
            if url.scheme() == "https" && next.scheme() == "http" {
                return Err("redirect downgraded https to http".to_string());
            }
            if !next.username().is_empty() || next.password().is_some() {
                return Err("redirect URL must not contain credentials".to_string());
            }
            let next_origin = origin_of_url(&next);
            if next_origin != origin {
                // Never forward credentials across origins.
                authorization = None;
                origin = next_origin;
            }
            url = next;
            continue;
        }
        if !(200..300).contains(&status) {
            return Err(format!("HTTP {status} from {origin}"));
        }
        return Ok(resp);
    }
    Err("too many redirects".to_string())
}

/// Canonical `scheme://host[:port]` for an already-parsed URL.
#[cfg(not(target_arch = "wasm32"))]
fn origin_of_url(u: &url::Url) -> String {
    match u.host_str() {
        Some(host) => match u.port() {
            Some(port) => format!("{}://{host}:{port}", u.scheme()),
            None => format!("{}://{host}", u.scheme()),
        },
        None => u.scheme().to_string(),
    }
}

fn sanitize(s: &str) -> String {
    // Keep error strings single-line and bounded; URLs in errors show
    // scheme+origin only in callers, but headers/query must never leak.
    let one_line: String = s
        .chars()
        .take(120)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    one_line
}

#[cfg(not(target_arch = "wasm32"))]
fn run_inner(
    cfg: &StreamConfig,
    generation: u64,
    cancel: &AtomicBool,
    tx: &SyncSender<(u64, TransportEvent)>,
) -> Result<(), String> {
    let resp = open_response(cfg, cancel)?;
    let mut reader = resp.into_reader();
    match cfg.format {
        StreamFormat::Raw => run_raw_stream(&mut reader, cfg.max_bytes, generation, cancel, tx),
        StreamFormat::Sse => run_sse_stream(&mut reader, cfg.max_bytes, generation, cancel, tx),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn run_raw_stream(
    reader: &mut dyn Read,
    max_bytes: usize,
    generation: u64,
    cancel: &AtomicBool,
    tx: &SyncSender<(u64, TransportEvent)>,
) -> Result<(), String> {
    let mut decoder = IncrementalUtf8::new();
    let mut total: usize = 0;
    let mut buf = [0u8; 8192];
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("cancelled".to_string());
        }
        match reader.read(&mut buf) {
            Ok(0) => {
                let tail = decoder.finish();
                if !tail.is_empty() && !send(tx, generation, TransportEvent::Text(tail), cancel) {
                    return Ok(());
                }
                let _ = send(tx, generation, TransportEvent::Done, cancel);
                return Ok(());
            }
            Ok(n) => {
                total += n;
                if total > max_bytes {
                    return Err(format!("stream exceeded {max_bytes} byte cap"));
                }
                let text = decoder.push(&buf[..n]);
                if !text.is_empty() && !send(tx, generation, TransportEvent::Text(text), cancel) {
                    return Err("cancelled".to_string());
                }
            }
            Err(e) => {
                if cancel.load(Ordering::SeqCst) {
                    return Err("cancelled".to_string());
                }
                return Err(format!("read failed ({:?})", e.kind()));
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn run_sse_stream(
    reader: &mut dyn Read,
    max_bytes: usize,
    generation: u64,
    cancel: &AtomicBool,
    tx: &SyncSender<(u64, TransportEvent)>,
) -> Result<(), String> {
    let mut decoder = IncrementalUtf8::new();
    let mut parser = SseParser::new();
    let mut total: usize = 0;
    let mut buf = [0u8; 8192];
    let mut saw_terminal = false;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("cancelled".to_string());
        }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                total += n;
                if total > max_bytes {
                    return Err(format!("stream exceeded {max_bytes} byte cap"));
                }
                let text = decoder.push(&buf[..n]);
                // Feed the decoded text through the line parser
                // (it buffers incomplete lines itself).
                for ev in parser.feed(&text) {
                    let SseAction::Event(t) = classify_sse(ev) else {
                        continue;
                    };
                    // `final` is terminal by contract: the worker stops
                    // here and never waits for a following `done`.
                    let terminal = matches!(
                        t,
                        TransportEvent::Final(_) | TransportEvent::Done | TransportEvent::Failed(_)
                    );
                    if terminal {
                        saw_terminal = true;
                    }
                    if !send(tx, generation, t, cancel) {
                        return Err("cancelled".to_string());
                    }
                    if terminal {
                        return Ok(());
                    }
                }
            }
            Err(e) => {
                if cancel.load(Ordering::SeqCst) {
                    return Err("cancelled".to_string());
                }
                return Err(format!("read failed ({:?})", e.kind()));
            }
        }
    }
    if !saw_terminal {
        return Err("SSE connection closed before done/final event".to_string());
    }
    Ok(())
}

enum SseAction {
    Event(TransportEvent),
    Ignore,
}

fn classify_named_sse(event: &str, data: String) -> SseAction {
    match event {
        "delta" => SseAction::Event(TransportEvent::Text(data)),
        "final" => SseAction::Event(TransportEvent::Final(data)),
        "edit" => SseAction::Event(TransportEvent::Edit(data)),
        "done" => SseAction::Event(TransportEvent::Done),
        "error" => SseAction::Event(TransportEvent::Failed(sanitize(&data))),
        _ => SseAction::Ignore,
    }
}

/// Classify a default (unnamed) SSE payload as a JSON envelope if it
/// parses as one, or ignore it when it looks like a truncated/malformed
/// envelope (`{"type"...`) so partial JSON is never appended as source.
/// Returns `None` for plain non-JSON text.
fn classify_json_envelope(data: &str) -> Option<SseAction> {
    match serde_json::from_str::<serde_json::Value>(data) {
        Ok(v) => {
            let ty = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
            let text = v
                .get("text")
                .or_else(|| v.get("delta"))
                .or_else(|| v.get("final"))
                .or_else(|| v.get("edit"))
                .and_then(|t| t.as_str());
            let action = match (ty, text) {
                ("delta", Some(t)) => SseAction::Event(TransportEvent::Text(t.to_string())),
                ("final", Some(t)) => SseAction::Event(TransportEvent::Final(t.to_string())),
                ("edit", Some(t)) => SseAction::Event(TransportEvent::Edit(t.to_string())),
                ("done", _) => SseAction::Event(TransportEvent::Done),
                ("error", Some(t)) => SseAction::Event(TransportEvent::Failed(sanitize(t))),
                _ => SseAction::Ignore,
            };
            Some(action)
        }
        Err(_) if data.trim_start().starts_with("{\"type\"") => Some(SseAction::Ignore),
        Err(_) => None,
    }
}

fn classify_default_sse(data: String) -> SseAction {
    if let Some(action) = classify_json_envelope(&data) {
        return action;
    }
    if data.is_empty() {
        SseAction::Ignore
    } else {
        SseAction::Event(TransportEvent::Text(data))
    }
}

fn classify_sse((event, data): (String, String)) -> SseAction {
    if !event.is_empty() {
        classify_named_sse(&event, data)
    } else {
        classify_default_sse(data)
    }
}

/// Incremental line-buffered SSE parser: handles CRLF, comments,
/// multi-line data, and lines split across chunks.
struct SseParser {
    buf: String,
    event: String,
    data: Vec<String>,
}

impl SseParser {
    fn new() -> Self {
        SseParser {
            buf: String::new(),
            event: String::new(),
            data: Vec::new(),
        }
    }

    fn feed(&mut self, text: &str) -> Vec<(String, String)> {
        self.buf.push_str(text);
        let mut out = Vec::new();
        while let Some(pos) = self.buf.find('\n') {
            let mut line: String = self.buf.drain(..=pos).collect();
            if line.ends_with('\n') {
                line.pop();
            }
            if line.ends_with('\r') {
                line.pop();
            }
            if line.is_empty() {
                if !self.data.is_empty() || !self.event.is_empty() {
                    out.push((std::mem::take(&mut self.event), self.data.join("\n")));
                    self.data.clear();
                }
                continue;
            }
            if line.starts_with(':') {
                continue; // comment / heartbeat
            }
            match line.split_once(':') {
                Some((field, value)) => {
                    let value = value.strip_prefix(' ').unwrap_or(value);
                    match field {
                        "event" => self.event = value.to_string(),
                        "data" => self.data.push(value.to_string()),
                        _ => {}
                    }
                }
                None => {
                    // A line with no colon is a field name with an
                    // empty value (per SSE spec, e.g. bare "data").
                    if line == "data" {
                        self.data.push(String::new());
                    }
                }
            }
        }
        out
    }
}

/// Incremental UTF-8 decoder: bytes of an incomplete trailing sequence
/// are carried to the next chunk; genuinely invalid bytes become U+FFFD
/// without losing surrounding valid text.
struct IncrementalUtf8 {
    pending: Vec<u8>,
}

impl IncrementalUtf8 {
    fn new() -> Self {
        IncrementalUtf8 {
            pending: Vec::new(),
        }
    }

    fn push(&mut self, chunk: &[u8]) -> String {
        let mut buf = std::mem::take(&mut self.pending);
        buf.extend_from_slice(chunk);
        let mut out = String::new();
        let mut rest: &[u8] = &buf;
        loop {
            match std::str::from_utf8(rest) {
                Ok(s) => {
                    out.push_str(s);
                    break;
                }
                Err(e) => {
                    let valid = e.valid_up_to();
                    if let Ok(s) = std::str::from_utf8(&rest[..valid]) {
                        out.push_str(s);
                    }
                    match e.error_len() {
                        Some(len) => {
                            out.push('\u{FFFD}');
                            rest = &rest[valid + len..];
                        }
                        None => {
                            // Incomplete sequence at the end: carry over.
                            self.pending = rest[valid..].to_vec();
                            break;
                        }
                    }
                }
            }
        }
        out
    }

    fn finish(&mut self) -> String {
        if self.pending.is_empty() {
            return String::new();
        }
        let pending = std::mem::take(&mut self.pending);
        String::from_utf8_lossy(&pending).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_envelope_is_ignored_not_appended_as_source() {
        let bad = (
            "".to_string(),
            "{\"type\":\"delta\",\"text\":\"oops".to_string(),
        );
        assert!(matches!(classify_sse(bad), SseAction::Ignore));
        let ok = ("".to_string(), "root = Stack([])".to_string());
        assert!(matches!(
            classify_sse(ok),
            SseAction::Event(TransportEvent::Text(_))
        ));
    }

    #[test]
    fn utf8_split_at_every_boundary() {
        let text = "Kyoto · spring — café €";
        let bytes = text.as_bytes();
        for cut in 0..=bytes.len() {
            let mut d = IncrementalUtf8::new();
            let a = d.push(&bytes[..cut]);
            let b = d.push(&bytes[cut..]);
            let c = d.finish();
            assert_eq!(format!("{a}{b}{c}"), text, "split at {cut}");
        }
    }

    #[test]
    fn utf8_invalid_bytes_become_replacement() {
        let mut d = IncrementalUtf8::new();
        let out = d.push(b"ok \xFF\xFE end");
        assert_eq!(out, "ok \u{FFFD}\u{FFFD} end");
    }

    #[test]
    fn sse_multiline_crlf_comments_and_split_chunks() {
        let mut p = SseParser::new();
        let mut all = Vec::new();
        for chunk in [
            ": heartbeat\r\nev",
            "ent: delta\r\ndata: first\n",
            "data: second\r\n\r\n",
            "\n",
        ] {
            all.extend(p.feed(chunk));
        }
        assert_eq!(
            all,
            vec![("delta".to_string(), "first\nsecond".to_string())]
        );
    }

    #[test]
    fn sse_json_envelope_and_raw_default() {
        let a = classify_sse(("".into(), r#"{"type":"delta","text":"abc"}"#.into()));
        assert!(matches!(a, SseAction::Event(TransportEvent::Text(ref t)) if t == "abc"));
        let b = classify_sse(("".into(), "plain text".into()));
        assert!(matches!(b, SseAction::Event(TransportEvent::Text(ref t)) if t == "plain text"));
        let c = classify_sse(("done".into(), "".into()));
        assert!(matches!(c, SseAction::Event(TransportEvent::Done)));
    }

    #[test]
    fn origin_parsing_strips_userinfo_and_query() {
        assert_eq!(
            StreamConfig::origin_of("https://user@ex.com:8443/p?q=1"),
            Some("https://ex.com:8443".into())
        );
        assert_eq!(
            StreamConfig::origin_of("http://127.0.0.1:8765/sse"),
            Some("http://127.0.0.1:8765".into())
        );
        assert_eq!(StreamConfig::origin_of("noscheme"), None);
    }

    #[test]
    fn stream_config_debug_redacts_authorization() {
        let mut cfg = StreamConfig::new("https://example.com/sse", StreamFormat::Sse);
        assert!(format!("{cfg:?}").contains("authorization: None"));
        cfg.authorization = Some("Bearer super-secret-token".into());
        let dbg = format!("{cfg:?}");
        assert!(!dbg.contains("super-secret-token"));
        assert!(dbg.contains("<redacted>"));
    }
}
