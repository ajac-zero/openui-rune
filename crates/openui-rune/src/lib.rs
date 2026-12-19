//! openui-rune: a reusable Rune-native renderer for streaming OpenUI Lang.
//!
//! Pipeline: [`Controller`] owns the pinned `openui-lang` runtime
//! ([`Stream`] -> [`Runtime`]); [`render::render_root`] turns the evaluated
//! element tree into a keyed Rune [`rune::El`] tree. Host state is kept separate
//! from model/runtime values: user text edits live in retained
//! [`rune::TextEdit`] drafts keyed by stable field keys, so a streaming
//! commit never clobbers typing or focus (see [`OpenUiState::sync_edits`]).

#![forbid(unsafe_code)]

pub mod assets;
pub mod datasources;
pub mod icons;
pub mod prompt;
pub mod registry;
pub mod render;
pub mod transport;
pub mod validate;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use openui_lang::runtime::{Effect, HostFunction, Runtime, ToolError};
use openui_lang::{Element, Library, Map, Problem, Stream, Value};
use rune::TextEdit;

/// LibrarySpec JSON for the 82-component catalog derived from the pinned
/// upstream `openuiLibrary.tsx` (see THIRD_PARTY.md for derivation notes).
pub const LIBRARY_JSON: &str = include_str!("../library.json");

/// Hard bounds on untrusted model output.
pub const MAX_SOURCE_BYTES: usize = 256 * 1024;
pub const MAX_CHUNKS: usize = 4096;
pub const MAX_EVENTS: usize = 64;
/// Upper bound on host fetches awaiting completion at once. Programs
/// are source-size bounded, so this is a backstop, not an expected
/// limit. A fetch beyond the bound is failed explicitly and
/// immediately (a `tool-error` delivery: a query keeps its defaults
/// and reports the error; a mutation lands in `error` status and
/// stops its waiting plan) — never silently dropped, which would
/// strand the statement in `loading`/in-flight forever.
pub const MAX_PENDING_FETCHES: usize = 64;

/// How one host fetch (query or mutation, spec §6.4) completed.
#[derive(Clone, Debug)]
pub enum FetchOutcome {
    /// The tool answered.
    Value(Value),
    /// No tool with the requested name exists. The delivered
    /// `tool-not-found` problem's hint lists the host's available tool
    /// names (supplied to the completion call), per spec §8.3 — never
    /// the requested name.
    NotFound,
    /// The tool ran and failed; the message becomes the `tool-error`.
    Failed(String),
}

/// A host-approved side effect the runtime asked for. Model output never
/// acts by itself: the host decides what each event means (and may ignore it).
#[derive(Clone, Debug, PartialEq)]
pub enum HostEvent {
    /// `@ToAssistant` / a bare button press: continue the conversation.
    ToAssistant {
        message: String,
        context: Option<serde_json::Value>,
        form_state: serde_json::Value,
        form_name: Option<String>,
    },
    /// `@OpenUrl` (or a clicked Markdown link) whose host passed the
    /// allowlist in [`Policy`]. Recorded for the host; this crate
    /// never opens it.
    OpenUrlAllowed { url: String },
    /// `@OpenUrl` / Markdown link refused by the allowlist
    /// (recorded, never opened).
    OpenUrlBlocked { url: String },
    /// A library custom action reached the host.
    Custom {
        name: String,
        params: serde_json::Value,
    },
}

/// What the host allows model output to do.
#[derive(Clone, Debug)]
pub struct Policy {
    /// URL hosts `@OpenUrl` may target (exact host match, https only).
    pub allowed_url_hosts: Vec<String>,
    /// URL hosts model-referenced images may be fetched from (exact
    /// host match, https only). Empty by default: no image host is
    /// fetched unless the host opts in.
    pub image_hosts: Vec<String>,
    /// Allow http images from loopback hosts only (local fixtures and
    /// dev servers). Off by default; enabling it never allows
    /// non-loopback http, file URLs, or credential-bearing URLs.
    pub allow_loopback_images: bool,
}

impl Default for Policy {
    fn default() -> Self {
        Policy {
            allowed_url_hosts: vec!["www.burnthechat.com".into(), "burnthechat.com".into()],
            image_hosts: Vec::new(),
            allow_loopback_images: false,
        }
    }
}

impl Policy {
    /// Why this image URL may not be fetched, or `None` when the host
    /// policy allows it. Secret-free; safe to show in the UI.
    pub fn image_url_error(&self, url: &str) -> Option<String> {
        // Embedded `data:` image URIs fetch nothing: they are allowed
        // for a fixed image mediatype list under the same decoded-size
        // cap as remote images (strict base64 validation happens once
        // at decode, in `assets`). Everything else about `data:` —
        // and every non-image scheme below — stays refused.
        if url.len() >= 5 && url[..5].eq_ignore_ascii_case("data:") {
            return assets::data_uri_error(url).map(|why| format!("image URL refused ({why})"));
        }
        // Fail closed: an unparseable URL is refused, never allowed by
        // default. (Regression: `%%%CANARY…` once slipped through `?`.)
        let Ok(u) = url::Url::parse(url) else {
            return Some("image URL refused (invalid URL)".to_string());
        };
        let reject = |why: &str| Some(format!("image URL refused ({why})"));
        if !u.username().is_empty() || u.password().is_some() {
            return reject("credentials in URL");
        }
        let Some(host) = u.host_str().map(str::to_string) else {
            return reject("missing host");
        };
        match u.scheme() {
            "https" => {
                if self.image_hosts.iter().any(|h| h == &host) {
                    None
                } else {
                    reject("https host not allowlisted by host policy")
                }
            }
            "http" => {
                if self.allow_loopback_images && is_loopback_host(&host) {
                    None
                } else {
                    reject("http allowed only for loopback when host enables it")
                }
            }
            other => reject(&format!("unsupported scheme {other}")),
        }
    }

    pub fn url_allowed(&self, url: &str) -> bool {
        let Ok(u) = url::Url::parse(url) else {
            return false;
        };
        u.scheme() == "https"
            && u.host_str()
                .is_some_and(|h| self.allowed_url_hosts.iter().any(|a| a == h))
    }
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// Owns the streaming parse + runtime for one page. Feed it chunks; read
/// [`Controller::tree`] after every chunk. The last non-empty tree is
/// retained, so a transient empty parse never replaces good UI.
pub struct Controller {
    lib: Arc<Library>,
    stream: Stream,
    runtime: Runtime,
    policy: Policy,
    source: String,
    chunks: usize,
    streaming: bool,
    finished: bool,
    overflowed: bool,
    retained: Option<Element>,
    /// Last parse ended inside a string/bracket: the current chunk is
    /// transient, so the last good tree is retained (see `refresh_tree`).
    parse_incomplete: bool,
    /// Statements the pinned parser actually produced for the current
    /// source (`Parsed.count`). Zero on a finished source means the
    /// parser dropped everything (malformed) or there was nothing
    /// (empty/comments-only) — see `finished_clean_empty`.
    statement_count: usize,
    /// The last parse contained a root statement (component or root
    /// expression). A rootless parse only means "nothing yet" while
    /// streaming; a finished rootless document is intentionally empty.
    has_root_statement: bool,
    problems: Vec<Problem>,
    events: Vec<HostEvent>,
    pending_fetches: Vec<Effect>,
    assets: assets::AssetStore,
    /// Bumped only by `restart` (a fresh runtime, fetch ids reset):
    /// any fetch id issued for an older generation is stale and its
    /// completion is refused, so a slow host answer can never land in
    /// a newer runtime (stale-result safety). Same-runtime
    /// replacements (`set_source`/`apply_edit`) keep live fetches —
    /// see `set_source` for the survival/reissue policy.
    generation: u64,
    /// Host-supplied clock (ms), monotonic-max; passed to the runtime
    /// on delivery so refresh scheduling and `read_at` see real time.
    clock_ms: u64,
    /// Host implementations of library functions (spec §3.6), kept so a
    /// `restart` (fresh runtime) re-registers them. Applied to the
    /// runtime on registration and on restart.
    functions: HashMap<String, HostFunction>,
    /// Serialized last problem report handed out by
    /// [`Controller::take_problem_report`] (spec §8.3 change-only
    /// emission). `None` means nothing emitted yet for this document.
    last_report_key: Option<String>,
}

impl Default for Controller {
    fn default() -> Self {
        Self::new()
    }
}

impl Controller {
    pub fn new() -> Controller {
        let lib = Arc::new(Library::from_text(LIBRARY_JSON).expect("bundled library.json parses"));
        Controller {
            runtime: Runtime::new(lib.clone()),
            stream: Stream::new(),
            lib,
            policy: Policy::default(),
            source: String::new(),
            chunks: 0,
            streaming: true,
            finished: false,
            overflowed: false,
            retained: None,
            parse_incomplete: false,
            statement_count: 0,
            has_root_statement: false,
            problems: Vec::new(),
            events: Vec::new(),
            pending_fetches: Vec::new(),
            assets: assets::AssetStore::default(),
            generation: 0,
            clock_ms: 0,
            functions: HashMap::new(),
            last_report_key: None,
        }
    }

    /// A controller over a host-supplied [`Library`] (custom components,
    /// functions and actions from the host's own LibrarySpec, spec
    /// prompt.md §2). Custom actions reach the host as
    /// [`HostEvent::Custom`]; custom `@functions` reach the host through
    /// [`Controller::register_function`] (unregistered ones evaluate to
    /// null with a `runtime-error` problem, spec §3.6).
    pub fn with_library(lib: Arc<Library>) -> Controller {
        Controller {
            runtime: Runtime::new(lib.clone()),
            stream: Stream::new(),
            lib,
            policy: Policy::default(),
            source: String::new(),
            chunks: 0,
            streaming: true,
            finished: false,
            overflowed: false,
            retained: None,
            parse_incomplete: false,
            statement_count: 0,
            has_root_statement: false,
            problems: Vec::new(),
            events: Vec::new(),
            pending_fetches: Vec::new(),
            assets: assets::AssetStore::default(),
            generation: 0,
            clock_ms: 0,
            functions: HashMap::new(),
            last_report_key: None,
        }
    }

    /// Start a fresh document on this controller: new stream/runtime,
    /// no retained tree, no pending effects. Host-side draft state in
    /// `OpenUiState` is untouched (drafts are keyed by scoped instance
    /// identity, so a re-sent identical program reattaches them).
    /// Used when a new network response supersedes the previous one.
    pub fn restart(&mut self) {
        self.runtime = Runtime::new(self.lib.clone());
        // Host function registrations survive a restart (they belong to
        // the host/library pairing, not to one document).
        for (name, f) in &self.functions {
            let _ = self.runtime.register_function(name, f.clone());
        }
        self.stream = Stream::new();
        self.source.clear();
        self.chunks = 0;
        self.streaming = true;
        self.finished = false;
        self.overflowed = false;
        self.retained = None;
        self.parse_incomplete = false;
        self.statement_count = 0;
        self.has_root_statement = false;
        self.problems.clear();
        self.events.clear();
        self.pending_fetches.clear();
        self.assets.clear();
        self.generation += 1;
        // §8.3 emission state deliberately survives the restart: the
        // next `take_problem_report` emits an empty list exactly when
        // the previous document's last emitted report was non-empty
        // (the required recovery signal), and stays silent when it
        // was already empty (unchanged lists are never re-emitted).
        // Resetting it here would re-emit an unchanged empty list on
        // every restart.
    }

    /// Like [`Controller::with_library`], but the LibrarySpec is first
    /// validated against prompt.md §3 (`validate::library_from_text_checked`
    /// semantics on an already-compiled library): on any violation the
    /// constructor refuses and returns the §3 errors instead.
    pub fn with_library_checked(lib: Arc<Library>) -> Result<Controller, Vec<String>> {
        let errors = validate::validate_library(&lib);
        if errors.is_empty() {
            Ok(Controller::with_library(lib))
        } else {
            Err(errors)
        }
    }

    pub fn with_policy(policy: Policy) -> Controller {
        let mut c = Self::new();
        c.policy = policy;
        c
    }

    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    /// Whether the latest parse ended mid-string/mid-bracket (the
    /// retained tree is a last-good partial, not a complete source).
    pub fn parse_incomplete(&self) -> bool {
        self.parse_incomplete
    }

    /// True when this controller finished with a *clean* intentional
    /// empty document: no tree because the document legitimately has
    /// none (`root = null`, rootless statements, conditional-null, or
    /// empty/comments-only source), as opposed to a malformed finished
    /// source whose statements the tolerant pinned parser dropped.
    ///
    /// Evidence is parser-derived, not problem-list-derived (the
    /// tolerant parser recovers silently on bad syntax, so
    /// `problems()` can be empty for `root = @@@`):
    /// - at least one statement was actually parsed and the parse did
    ///   not end incomplete (`statement_count > 0 && !parse_incomplete`), or
    /// - the prepared source (fences/comments stripped by the pinned
    ///   runtime's own `source::prepare`) is empty.
    ///
    /// Malformed no-tree finishes have statement count 0 with
    /// non-empty prepared source and are rejected.
    pub fn finished_clean_empty(&self) -> bool {
        if !self.finished || self.retained.is_some() {
            return false;
        }
        if self.statement_count > 0 && !self.parse_incomplete {
            return true;
        }
        openui_lang::source::prepare(&self.source).is_empty()
    }

    /// Mutable host policy (image allowlists). Changing it takes
    /// effect on the next tree refresh / pump.
    pub fn policy_mut(&mut self) -> &mut Policy {
        &mut self.policy
    }

    /// Register a trusted, compiled-in image before streaming a document.
    /// Only this exact asset: identifier is resolved. No path or network
    /// lookup is performed. The usual worker decode and cache limits apply.
    /// Panics on duplicate keys, other schemes or oversized blobs.
    pub fn register_image(&mut self, uri: &'static str, bytes: &'static [u8]) {
        self.assets.register(uri, bytes);
    }

    /// The parser closes unfinished literals for display. Never fetch or
    /// decode a URL prefix as though the model had supplied its closing quote.
    fn incomplete_literal(&self, url: &str) -> bool {
        self.is_streaming()
            && self.parse_incomplete
            && (url.is_empty()
                || self
                    .source
                    .strip_suffix(url)
                    .is_some_and(|prefix| prefix.ends_with(['"', '\''])))
    }

    /// Snapshot of one image URL for the renderer: blocked by policy,
    /// still loading, ready pixels, or a secret-free failure.
    pub fn asset_view(&self, url: &str) -> assets::AssetView {
        if self.incomplete_literal(url) {
            return assets::AssetView::Loading;
        }
        self.assets.view(&self.policy, url)
    }

    /// Drain finished image fetches into the cache and enqueue any
    /// newly visible allowed URLs. Call once per frame from the host
    /// poll; non-blocking. Returns true when image state changed, so
    /// hosts can invalidate an otherwise idle window.
    pub fn pump_assets(&mut self) -> bool {
        let changed = self.assets.pump();
        let needed = self.assets.needed().to_vec();
        let policy = self.policy.clone();
        self.assets.observe(&policy, &needed);
        changed
    }

    /// True while any allowed image fetch is still in flight. Hosts use
    /// this to keep requesting polls (e.g. `Tx::wake_after`) so a finished
    /// image appears without any input event.
    pub fn assets_loading(&self) -> bool {
        self.assets.loading()
    }

    pub fn library(&self) -> &Library {
        &self.lib
    }

    /// Data provenance for the current parse: per component/prop, the
    /// queries, intermediate statements (`via`, with formulas), and
    /// `$variables` it reads. See [`datasources`].
    pub fn data_sources(&self) -> Option<datasources::ProgramSources> {
        datasources::data_sources(self.runtime.parsed(), &self.lib)
    }

    /// Registers (or replaces) the host implementation of a library
    /// function declared in this controller's [`Library`] (spec §3.6:
    /// pure, synchronous; the runtime may call it any number of times,
    /// in any order, on every streamed update). `f` receives checked
    /// arguments keyed by param name; returning `Err` makes the call
    /// evaluate to null and reports `runtime-error` attributed to the
    /// prop being evaluated. Built-in, reserved (`Query`/`Mutation`/
    /// `Action`), component, action, and undeclared names are refused
    /// with the reason. Registrations are per-controller (isolated)
    /// and survive [`Controller::restart`].
    pub fn register_function<F>(&mut self, name: &str, f: F) -> Result<(), String>
    where
        F: Fn(&Map) -> Result<Value, String> + Send + Sync + 'static,
    {
        let arc: HostFunction = Arc::new(f);
        self.runtime.register_function(name, arc.clone())?;
        self.functions.insert(name.to_string(), arc);
        // The retained tree was evaluated without this implementation;
        // re-evaluate so the next `tree()` shows the host values.
        self.refresh_tree();
        Ok(())
    }

    /// Drops a registered implementation. Returns whether one existed.
    pub fn unregister_function(&mut self, name: &str) -> bool {
        self.functions.remove(name);
        let was = self.runtime.unregister_function(name);
        if was {
            self.refresh_tree();
        }
        was
    }

    /// Whether an implementation is registered for `name`.
    pub fn has_function(&self, name: &str) -> bool {
        self.functions.contains_key(name)
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn is_streaming(&self) -> bool {
        self.streaming && !self.finished
    }

    pub fn finished(&self) -> bool {
        self.finished
    }

    pub fn overflowed(&self) -> bool {
        self.overflowed
    }

    pub fn problems(&self) -> &[Problem] {
        &self.problems
    }

    /// Names the current parse could not resolve (spec §2.3: parse
    /// metadata, *not* the error list). A reference to one of these is
    /// expected mid-stream — its statement simply has not arrived yet.
    pub fn unresolved_refs(&self) -> &[String] {
        &self.runtime.parsed().unresolved
    }

    /// Stamp the host clock (ms). Deliveries carry the latest stamp to
    /// the runtime (refresh scheduling, saved-read times). Monotonic:
    /// earlier stamps are ignored.
    pub fn set_clock_ms(&mut self, now_ms: u64) {
        if now_ms > self.clock_ms {
            self.clock_ms = now_ms;
        }
    }

    /// The problems a host should *report* right now (spec §8.3),
    /// as opposed to the raw [`Controller::problems`] list.
    ///
    /// While the stream is still arriving, two classes are transient
    /// by construction and are withheld — with the precise causes
    /// named, never blanket suppression:
    ///
    /// - `no-root`: while streaming a missing entry is not an error
    ///   (§2.2), and `no-root`/enum checks wait for stream end (§8.2).
    /// - `missing-required` / `null-required` attributed to the
    ///   *offending prop* whose own argument (transitively)
    ///   references a still-unresolved name (§2.3: clients SHOULD
    ///   NOT report required-prop errors caused only by unresolved
    ///   references), or an absent prop on the trailing in-progress
    ///   statement (its remaining arguments have not arrived). The
    ///   attribution is per-prop (problem `path` → the matching
    ///   component call's argument for that prop), never
    ///   statement-wide: a genuine missing prop on the same
    ///   statement as an unresolved-caused one still reports.
    ///
    /// Everything else — scalar `type-mismatch`, unknown components,
    /// `tool-error`, `tool-not-found`, runtime errors, and *all*
    /// problems once finished — is reported verbatim. A genuine error
    /// on a completed statement surfaces as soon as the stream ends,
    /// or immediately when it is not caused by an unresolved ref.
    pub fn reportable_problems(&self) -> Vec<Problem> {
        if self.finished || !self.is_streaming() {
            return self.problems.clone();
        }
        let parsed = self.runtime.parsed();
        let unresolved: HashSet<&str> = parsed.unresolved.iter().map(String::as_str).collect();
        let tail_stmt = if self.parse_incomplete {
            self.tail_statement_id()
        } else {
            None
        };
        self.problems
            .iter()
            .filter(|p| {
                if p.code == "no-root" {
                    return false;
                }
                if matches!(p.code, "missing-required" | "null-required")
                    && self.required_is_transient(p, &unresolved, tail_stmt.as_deref())
                {
                    return false;
                }
                true
            })
            .cloned()
            .collect()
    }

    /// True when a `missing-required`/`null-required` problem is
    /// caused *only* by mid-stream state, attributed to its offending
    /// prop: the argument for that prop on the matching component
    /// call (same statement, same component name) transitively
    /// reaches an unresolved name or the in-progress tail statement,
    /// or the prop is absent on the tail statement itself (its
    /// arguments have not arrived). An absent prop on a completed
    /// statement, or a prop whose own argument is self-contained, is
    /// genuine and reports — even when another prop of the same
    /// statement is unresolved-caused.
    fn required_is_transient(
        &self,
        p: &Problem,
        unresolved: &HashSet<&str>,
        tail_stmt: Option<&str>,
    ) -> bool {
        let parsed = self.runtime.parsed();
        let Some(id) = &p.statement_id else {
            return false;
        };
        let Some(stmt) = parsed.statements.get(id) else {
            return false;
        };
        let is_tail = tail_stmt == Some(id.as_str());
        // The in-progress statement itself is provisional as a whole:
        // any required problem on it (absent arg, or a present arg
        // whose nested component is still arriving, e.g.
        // `IconButton("x", Icon("st…`) can still change with the next
        // chunk. Per-prop attribution below governs completed
        // statements, where a genuine absent prop must report.
        if is_tail {
            return true;
        }
        // Offending prop: last `/`-segment of the problem path,
        // JSON-Pointer unescaped.
        let prop = p
            .path
            .as_deref()
            .and_then(|path| path.rsplit('/').next())
            .map(|s| s.replace("~1", "/").replace("~0", "~"));
        let mut transient = false;
        let mut found_call = false;
        stmt.expr().walk(&mut |n| {
            let openui_lang::Node::Call(call) = n else {
                return;
            };
            if p.component.as_deref().is_some_and(|c| c != call.name) {
                return;
            }
            found_call = true;
            let arg = prop.as_deref().and_then(|prop| self.prop_arg(call, prop));
            match arg {
                Some(arg) => {
                    if self.node_reaches_transient(arg, unresolved, tail_stmt) {
                        transient = true;
                    }
                }
                None => {
                    // Prop absent (or unattributable path): only the
                    // in-progress tail statement explains it.
                    if is_tail {
                        transient = true;
                    }
                }
            }
        });
        if !found_call && is_tail {
            return true;
        }
        transient
    }

    /// The argument node for `prop` on a component call: named when
    /// the call carries names, else positional via the component's
    /// parameter order in the library.
    fn prop_arg<'a>(
        &self,
        call: &'a openui_lang::value::Call,
        prop: &str,
    ) -> Option<&'a openui_lang::Node> {
        if let Some(named) = &call.named {
            return named.iter().find(|(k, _)| k == prop).map(|(_, v)| v);
        }
        let pos = self
            .lib
            .component(&call.name)?
            .params
            .iter()
            .position(|par| par.name == prop)?;
        call.args.get(pos)
    }

    /// True when `node` transitively references (through statement
    /// expressions) an unresolved name or the tail statement.
    fn node_reaches_transient(
        &self,
        node: &openui_lang::Node,
        unresolved: &HashSet<&str>,
        tail_stmt: Option<&str>,
    ) -> bool {
        let parsed = self.runtime.parsed();
        let mut seen: HashSet<String> = HashSet::new();
        let mut queue: Vec<String> = Vec::new();
        let push_ref = |r: &str, seen: &mut HashSet<String>, queue: &mut Vec<String>| {
            if seen.insert(r.to_string()) {
                queue.push(r.to_string());
            }
        };
        node.walk(&mut |n| {
            let r = match n {
                openui_lang::Node::Ref(r) | openui_lang::Node::Missing(r) => Some(r.as_str()),
                openui_lang::Node::Result { name, .. } => Some(name.as_str()),
                _ => None,
            };
            if let Some(r) = r {
                push_ref(r, &mut seen, &mut queue);
            }
        });
        while let Some(cur) = queue.pop() {
            if unresolved.contains(cur.as_str()) || tail_stmt == Some(cur.as_str()) {
                return true;
            }
            if let Some(stmt) = parsed.statements.get(&cur) {
                stmt.expr().walk(&mut |n| {
                    let r = match n {
                        openui_lang::Node::Ref(r) | openui_lang::Node::Missing(r) => {
                            Some(r.as_str())
                        }
                        openui_lang::Node::Result { name, .. } => Some(name.as_str()),
                        _ => None,
                    };
                    if let Some(r) = r {
                        push_ref(r, &mut seen, &mut queue);
                    }
                });
            }
        }
        false
    }

    /// The statement still arriving while `parse_incomplete`: the
    /// last raw statement by parser span (the pinned parser's own
    /// `prepare` → `tokenize` → `split` boundaries over the prepared
    /// source — never a textual search, so legal spacing/indentation
    /// and `name =` inside multiline strings cannot confuse it).
    fn tail_statement_id(&self) -> Option<String> {
        if !self.parse_incomplete {
            return None;
        }
        let prepared = openui_lang::source::prepare(&self.source);
        let raws = openui_lang::syntax::split(&openui_lang::lex::tokenize(&prepared));
        raws.last().map(|r| r.id.clone())
    }

    /// Spec §8.3 emission: `Some(report)` only when the reportable
    /// problem list changed since the last call (including changing
    /// to empty — the recovery signal); `None` when unchanged, so a
    /// host never re-emits an identical list. Comparison is over the
    /// serialized error objects (source/code/statement/component/
    /// path/message/hint/tool/severity).
    pub fn take_problem_report(&mut self) -> Option<Vec<Problem>> {
        let report = self.reportable_problems();
        let key = serde_json::to_string(&report).unwrap_or_default();
        if self.last_report_key.as_deref() == Some(key.as_str()) {
            return None;
        }
        self.last_report_key = Some(key);
        Some(report)
    }

    /// The tree to draw: the latest parse, or the retained previous tree
    /// when the latest parse has no root yet.
    pub fn tree(&self) -> Option<&Element> {
        self.retained.as_ref()
    }

    pub fn drain_events(&mut self) -> Vec<HostEvent> {
        std::mem::take(&mut self.events)
    }

    /// Record a user click on a Markdown link through the same host
    /// allowlist path as `@OpenUrl`: the click becomes an
    /// [`HostEvent::OpenUrlAllowed`] / [`HostEvent::OpenUrlBlocked`]
    /// the host may surface, but nothing is ever opened here —
    /// model-authored links never auto-open. Bounded like every
    /// other host event.
    pub fn note_link_clicked(&mut self, url: &str) {
        let event = if self.policy.url_allowed(url) {
            HostEvent::OpenUrlAllowed {
                url: url.to_string(),
            }
        } else {
            HostEvent::OpenUrlBlocked {
                url: url.to_string(),
            }
        };
        if self.events.len() < MAX_EVENTS {
            self.events.push(event);
        }
    }

    pub fn pending_fetch_count(&self) -> usize {
        self.pending_fetches.len()
    }

    fn process(&mut self, effects: Vec<Effect>) {
        // Worklist: overflowing a fetch delivers an explicit failure
        // whose own effects (redraw, follow-up fetches) re-enter the
        // same queue. The guard bounds total work per call.
        let mut queue: std::collections::VecDeque<Effect> = effects.into();
        let mut guard = 0usize;
        while let Some(fx) = queue.pop_front() {
            guard += 1;
            if guard > 10_000 {
                break;
            }
            match fx {
                Effect::Fetch { id, .. } => {
                    if self.pending_fetches.len() < MAX_PENDING_FETCHES {
                        self.pending_fetches.push(fx);
                    } else {
                        // Explicit bounded failure, never a silent
                        // drop: deliver `tool-error` now so a query
                        // reports it (keeping defaults) and a mutation
                        // surfaces `error` + stops its waiting plan,
                        // instead of loading forever.
                        let failed = self.runtime.deliver(
                            id,
                            Err(ToolError::Failed(format!(
                                "host fetch capacity exceeded ({MAX_PENDING_FETCHES} fetches already pending); this fetch failed without reaching a tool"
                            ))),
                            self.clock_ms,
                        );
                        queue.extend(failed);
                    }
                }
                Effect::Event(ev) => {
                    let event = match ev.kind.as_str() {
                        "continue_conversation" => HostEvent::ToAssistant {
                            message: ev.message,
                            context: ev.params.get("context").map(|v| v.to_json()),
                            form_state: ev.form_state.to_json(),
                            form_name: ev.form_name,
                        },
                        "open_url" => {
                            let url = ev.message.clone();
                            if self.policy.url_allowed(&url) {
                                HostEvent::OpenUrlAllowed { url }
                            } else {
                                HostEvent::OpenUrlBlocked { url }
                            }
                        }
                        _ => HostEvent::Custom {
                            name: ev.kind.clone(),
                            params: Value::Map(ev.params.clone()).to_json(),
                        },
                    };
                    if self.events.len() < MAX_EVENTS {
                        self.events.push(event);
                    }
                }
                Effect::Wake { .. } | Effect::Redraw => {}
            }
        }
    }

    fn refresh_tree(&mut self) {
        let (tree, _) = self.runtime.tree();
        match tree {
            Some(t) => self.retained = Some(t),
            // The latest chunk ended mid-string/mid-bracket: transient
            // malformed input must never replace good UI.
            None if self.parse_incomplete => {}
            // A complete parse whose root evaluates to nothing (e.g. a
            // conditional root that is currently null) is an intentional
            // removal, not a transient: drop the stale tree.
            None if self.has_root_statement => self.retained = None,
            // A finished document with no root statement is legitimately
            // empty. While still streaming, a root may simply not have
            // arrived yet, so the retained tree (if any) stays.
            None if self.finished => self.retained = None,
            None => {}
        }
        self.problems = self.runtime.problems();
        let mut needed = self
            .retained
            .as_ref()
            .map(assets::collect_image_srcs)
            .unwrap_or_default();
        needed.retain(|url| !self.incomplete_literal(url));
        self.assets.observe(&self.policy, &needed);
    }

    fn set_program(&mut self, parsed: openui_lang::Parsed, streaming: bool) {
        self.parse_incomplete = parsed.incomplete;
        self.statement_count = parsed.count;
        self.has_root_statement = parsed.root.is_some() || parsed.root_expr.is_some();
        let fx = self.runtime.set_program(parsed, streaming);
        self.process(fx);
        self.refresh_tree();
    }

    /// Push one streamed chunk. `is_last` ends the stream (queries may run;
    /// answer them with [`Controller::resolve_fetches`]).
    pub fn push_chunk(&mut self, chunk: &str, is_last: bool) {
        if self.finished || self.overflowed {
            return;
        }
        self.chunks += 1;
        if self.chunks > MAX_CHUNKS || self.source.len() + chunk.len() > MAX_SOURCE_BYTES {
            self.overflowed = true;
            self.streaming = false;
            self.finished = true;
            return;
        }
        self.source.push_str(chunk);
        let parsed = self.stream.push(chunk, is_last, &self.lib);
        self.streaming = !is_last;
        if is_last {
            self.finished = true;
        }
        self.set_program(parsed, !is_last);
        if is_last {
            let fx = self.runtime.stream_ended();
            self.process(fx);
            self.refresh_tree();
        }
    }

    /// Replace the whole program (CLI/file input, tests). Resets the stream
    /// but keeps the runtime store, so user edits survive a re-send.
    ///
    /// Pending-fetch policy across a same-runtime replacement
    /// (`set_source`, and `apply_edit` which merges through it):
    /// fetches that are still live in the retained runtime survive —
    /// an unchanged query keeps its in-flight id (the runtime does
    /// not reissue it) and an in-flight mutation keeps its `Loading`
    /// entry and its waiting action plan, so an unrelated model edit
    /// or an equivalent full re-send never strands them and never
    /// duplicates a side effect. A changed query (tool/args) is
    /// reissued by the runtime under a new id; completing the old id
    /// is then discarded by the runtime itself (stale arguments,
    /// spec §6.1) — that id match is the stale-result fence here.
    /// Fetches whose statement no longer exists in the new program
    /// are pruned. Only [`Controller::restart`] (a fresh runtime,
    /// ids reset) clears every pending fetch and bumps the
    /// generation that `complete_fetch` fences on.
    pub fn set_source(&mut self, text: &str, complete: bool) {
        self.stream = Stream::new();
        self.source.clear();
        self.chunks = 0;
        self.overflowed = false;
        self.finished = false;
        self.push_chunk(text, complete);
        // Prune fetches for statements the new program dropped;
        // keep everything the retained runtime can still answer.
        let parsed = self.runtime.parsed();
        let live: HashSet<&str> = parsed
            .queries
            .iter()
            .map(|q| q.id.as_str())
            .chain(parsed.mutations.iter().map(|m| m.id.as_str()))
            .collect();
        self.pending_fetches.retain(|fx| match fx {
            Effect::Fetch { statement, .. } => live.contains(statement.as_str()),
            _ => true,
        });
    }

    /// Apply a model-style incremental edit: only the changed statements in
    /// `patch` are merged into the current source (spec §7 via wenod merge).
    pub fn apply_edit(&mut self, patch: &str) {
        if self.overflowed {
            return;
        }
        let merged = openui_lang::merge::merge(&self.source, patch);
        if merged.len() > MAX_SOURCE_BYTES {
            self.overflowed = true;
            return;
        }
        let was_finished = self.finished;
        self.set_source(&merged, was_finished);
    }

    /// Current document generation. Capture it with a pending-fetch
    /// snapshot and pass it back to [`Controller::complete_fetch`]: a
    /// completion carrying an older generation is stale and refused.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Snapshot of the fetches awaiting a host answer, in issue order.
    /// The host may complete them later (async/delayed), out of band,
    /// or not at all yet — a mutation meanwhile reads `loading` in the
    /// tree, which is exactly how a host renders progress (spec §6.2).
    pub fn pending_fetches(&self) -> &[Effect] {
        &self.pending_fetches
    }

    /// Complete one pending fetch. Returns `false` (and changes
    /// nothing) when `id` is not pending in the current generation —
    /// stale-result safety after a restart/re-send, or a double
    /// completion. On success the runtime answer runs (a finished
    /// mutation resumes its waiting action plan; a failed mutation
    /// stops it, spec §6.3), new effects are queued, and the tree is
    /// refreshed. `available_tools` names the host's tools for the
    /// `tool-not-found` hint (§8.3); `now_ms` stamps the delivery.
    pub fn complete_fetch(
        &mut self,
        generation: u64,
        id: u64,
        outcome: FetchOutcome,
        available_tools: &[String],
        now_ms: u64,
    ) -> bool {
        if generation != self.generation {
            return false;
        }
        let Some(pos) = self
            .pending_fetches
            .iter()
            .position(|fx| matches!(fx, Effect::Fetch { id: fid, .. } if *fid == id))
        else {
            return false;
        };
        self.pending_fetches.remove(pos);
        self.set_clock_ms(now_ms);
        let result = match outcome {
            FetchOutcome::Value(v) => Ok(v),
            FetchOutcome::NotFound => Err(ToolError::NotFound {
                tools: available_tools.to_vec(),
            }),
            FetchOutcome::Failed(msg) => Err(ToolError::Failed(msg)),
        };
        let fx = self.runtime.deliver(id, result, self.clock_ms);
        self.process(fx);
        self.refresh_tree();
        true
    }

    /// Answer pending fetches in issue order through `handler`, which
    /// sees the full [`Effect::Fetch`] (tool, args, `mutation` flag,
    /// statement) and returns `Some(outcome)` to complete it or `None`
    /// to defer — deferred fetches stay pending (a mutation visibly
    /// `loading`) and stop this pass, preserving order. Returns how
    /// many fetches completed. Bounded: at most
    /// [`MAX_PENDING_FETCHES`] completions per call.
    pub fn resolve_pending(
        &mut self,
        available_tools: &[String],
        handler: &mut dyn FnMut(&Effect) -> Option<FetchOutcome>,
    ) -> usize {
        let generation = self.generation;
        let mut done = 0;
        while done < MAX_PENDING_FETCHES {
            let Some(fx) = self.pending_fetches.first().cloned() else {
                break;
            };
            let Some(outcome) = handler(&fx) else {
                break;
            };
            let Effect::Fetch { id, .. } = fx else {
                break;
            };
            let now = self.clock_ms;
            if self.complete_fetch(generation, id, outcome, available_tools, now) {
                done += 1;
            } else {
                break;
            }
        }
        done
    }

    /// Answer every pending fetch synchronously with the host's tool
    /// implementation — the easy replay path. Retained for simple
    /// hosts; prefer [`Controller::resolve_pending`] /
    /// [`Controller::complete_fetch`] when outcomes must distinguish
    /// not-found from failure, or completion is delayed.
    ///
    /// `tool` returns `None` for an unknown tool. Because this legacy
    /// signature cannot name the host's available tools, the delivered
    /// `tool-not-found` hint lists none; use `resolve_pending` with
    /// its `available_tools` for the spec §8.3 hint. (This previously
    /// listed the *requested* name — wrong per §6.4/§8.3.)
    pub fn resolve_fetches(&mut self, tool: &mut dyn FnMut(&str, &Value) -> Option<Value>) {
        let generation = self.generation;
        let mut guard = 0;
        while let Some(fx) = self.pending_fetches.first().cloned() {
            guard += 1;
            if guard > MAX_PENDING_FETCHES {
                break;
            }
            let Effect::Fetch {
                id,
                tool: name,
                args,
                ..
            } = fx
            else {
                break;
            };
            let outcome = match tool(&name, &args) {
                Some(v) => FetchOutcome::Value(v),
                None => FetchOutcome::NotFound,
            };
            let now = self.clock_ms;
            if !self.complete_fetch(generation, id, outcome, &[], now) {
                break;
            }
        }
    }

    /// Run a button/action plan through the runtime (spec §6.3).
    pub fn act(&mut self, label: &str, form: Option<&str>, action: Option<&openui_lang::Plan>) {
        let fx = self.runtime.act(label, form, action);
        self.process(fx);
        self.refresh_tree();
    }

    /// Write a `$name` (two-way bound control, `@Set` target, modal close).
    pub fn write(&mut self, name: &str, value: Value) {
        let fx = self.runtime.write(name, value);
        self.process(fx);
        self.refresh_tree();
    }

    pub fn field_value(&self, form: Option<&str>, name: &str) -> Value {
        let v = self.runtime.field(form, name);
        if let Value::Bind(b) = &v {
            return self.state_value(b);
        }
        if matches!(v, Value::Null)
            && let Some(bv) = self.bound_value(form, name)
            && !matches!(bv, Value::Bind(_))
        {
            return bv;
        }
        if matches!(v, Value::Null) && form.is_none() {
            // Page-level `$name` state is stored under its `$`-prefixed key.
            let alt = if let Some(stripped) = name.strip_prefix('$') {
                stripped.to_string()
            } else {
                format!("${name}")
            };
            let v2 = self.runtime.field(None, &alt);
            if !matches!(v2, Value::Null) {
                return v2;
            }
        }
        v
    }

    /// Current value of a `$binding` (the evaluated tree keeps `Bind`
    /// unresolved; the runtime store holds the live value).
    pub fn state_value(&self, bind: &str) -> Value {
        self.field_value(None, bind)
    }

    /// Set a form field value from user input (marks the store non-pristine,
    /// so later model re-sends cannot clobber it).
    pub fn set_field(&mut self, form: Option<&str>, component: &str, name: &str, value: Value) {
        let fx = self.runtime.set_field(form, component, name, value);
        self.process(fx);
        self.refresh_tree();
    }

    /// Validate one field value against structured rules (spec §5.4).
    pub fn validate(rules: &Value, value: &Value) -> Option<String> {
        openui_lang::rules::check(value, &openui_lang::rules::parse(rules))
    }

    /// `(draft key, field name, component, rules)` for every field of
    /// `form` (or every field when `form` is None), in canonical tree
    /// order. Draft keys are the instance-scoped keys from
    /// [`Controller::field_instances`], so repeated same-name fields in
    /// one form each validate against their own rules.
    pub fn form_field_specs(&self, form: Option<&str>) -> Vec<(String, String, String, Value)> {
        self.field_instances()
            .into_iter()
            .filter(|i| form.is_none() || i.form.as_deref() == form)
            .map(|i| (i.draft_key, i.name, i.component, i.rules))
            .collect()
    }

    /// Validate every field of `form` that carries rules. The renderer calls
    /// this on submit/blur and shows the returned messages.
    pub fn validate_form_fields(&self, fields: &[(String, Value, Value)]) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for (name, value, rules) in fields {
            if let Some(msg) = Self::validate(rules, value) {
                out.push((name.clone(), msg));
            }
        }
        out
    }
}

/// Everything a host app keeps next to its own state: the controller plus
/// retained per-field drafts and disclosure state, all keyed by stable keys.
#[derive(Default)]
pub struct OpenUiState {
    pub controller: Controller,
    /// Retained text drafts, keyed by stable field key. The draft (its text,
    /// caret, anchor, undo) is the source of truth while the user is typing.
    pub edits: HashMap<String, TextEdit>,
    /// Active tab value per Tabs key.
    pub tabs: HashMap<String, String>,
    /// Expanded accordion item values per Accordion key.
    pub accordion_open: HashSet<String>,
    /// Validation messages per field key, shown under the field.
    pub field_errors: HashMap<String, String>,
    /// Latest submitted form payloads (validated), as JSON, for the host.
    pub submissions: Vec<serde_json::Value>,
    /// Focused field key, set from input focus callbacks when available.
    pub focused_field: Option<String>,
    /// Select dropdowns currently expanded (by stable field key).
    pub open_selects: HashSet<String>,
    /// Active page index per Carousel scoped key.
    pub carousel: HashMap<String, usize>,
    /// Fields the user has typed into since seeding (draft wins over
    /// runtime). Host-state owned (not Controller) so markers survive
    /// staged-controller adoption during network document swaps.
    pub edited_fields: HashSet<String>,
    /// Last draft text seeded from the runtime, per field key.
    pub seeded_fields: HashMap<String, String>,
    /// Last declared-rows signature seeded per EditableTable instance
    /// (separate from `seeded_fields`, which the generic draft loop
    /// owns). A changed signature means a model edit re-declared the
    /// table's `data` and the runtime field must be re-seeded.
    pub table_signatures: HashMap<String, String>,
    /// Retained calendar state per DatePicker field instance (draft
    /// key): visible month, roving focus, range anchor. Seeded and
    /// reconciled in `sync_edits` alongside text drafts.
    pub date_pickers: HashMap<String, rune_kit::DatePickerState>,
}

impl OpenUiState {
    pub fn new() -> OpenUiState {
        OpenUiState::default()
    }

    /// Reconcile retained drafts with runtime values after a streaming
    /// commit (model-originated change). Rules (tested in
    /// `tests/streaming.rs`):
    /// - a field the user edited keeps its draft verbatim (text + caret);
    /// - a field the user has not edited follows the runtime value when it
    ///   changed (model re-send / incremental edit), via `replace_text`,
    ///   which keeps the edit buffer's identity and clamps the caret;
    /// - a new field is seeded from its runtime/default value.
    pub fn sync_edits(&mut self) {
        self.sync_edits_mode(SyncMode::Model);
    }

    /// Reconcile after an explicit user action (`@Set`/`@Reset`/button
    /// plan) ran through the runtime. An intentional reset or set must
    /// win over a retained draft: fields whose runtime value diverged
    /// from the last seeded text have their drafts replaced and their
    /// user-edited marker cleared. Fields the action did not change are
    /// untouched, so typing in one field survives actions on others.
    pub fn sync_edits_after_action(&mut self) {
        self.sync_edits_mode(SyncMode::AfterAction);
    }

    /// Reconcile after a user-originated field write (typing or choosing
    /// in some instance). Instances sharing the origin's `$binding`, or
    /// the same canonical (form, name) slot, must converge on the new
    /// value even when already dirty — dirty suppression is only for
    /// model-originated changes, never for sibling user writes. Caret
    /// and selection stay per instance (`replace_text` clamps, it does
    /// not reset position), and dirty markers are kept.
    fn sync_edits_after_user_write(&mut self, bind: Option<&str>, form: Option<&str>, name: &str) {
        self.sync_edits_mode(SyncMode::UserWrite {
            bind: bind.map(str::to_string),
            form: form.map(str::to_string),
            name: name.to_string(),
        });
    }

    /// Reconcile one DatePicker's calendar state with its runtime
    /// value. Dirty fields keep the user's calendar (model edits do
    /// not clobber); pristine fields follow runtime/bind changes.
    fn sync_date_picker(&mut self, inst: &FieldInstance, mode: &SyncMode) {
        let key = inst.draft_key.clone();
        let dirty = self.edited_fields.contains(&key);
        if dirty && matches!(mode, SyncMode::Model) {
            let value = self.controller.field_value_for(inst);
            self.date_pickers
                .entry(key)
                .or_insert_with(|| date_picker_state_for_value(&value, inst.range_mode));
            return;
        }
        let value = self.controller.field_value_for(inst);
        let want = date_picker_state_for_value(&value, inst.range_mode);
        match self.date_pickers.get_mut(&key) {
            None => {
                self.date_pickers.insert(key, want);
            }
            Some(cur) => {
                let differs = if inst.range_mode {
                    cur.selected_range() != want.selected_range()
                } else {
                    cur.selected() != want.selected()
                };
                if differs {
                    if inst.range_mode {
                        cur.set_selected_range(want.selected_range());
                    } else {
                        cur.set_selected(want.selected());
                    }
                    // Keep the visible month aligned with the value.
                    if let Some(d) = want
                        .selected()
                        .or_else(|| want.selected_range().map(|r| r.start))
                    {
                        cur.set_view_month(d.year(), d.month());
                    }
                }
                if matches!(mode, SyncMode::AfterAction) {
                    self.edited_fields.remove(&key);
                }
            }
        }
    }

    /// Seed/sync one EditableTable.
    ///
    /// Model-originated sync: the declared `data` rows are the model
    /// source — when their signature changes, the runtime field is
    /// re-seeded with declared rows overlaid by dirty cell drafts, so
    /// pristine cells follow model edits (including clearing to an
    /// explicit empty list) while edited cells keep their text.
    ///
    /// User-write / after-action sync: the canonical runtime field is
    /// the source of truth, so every instance sharing the same
    /// (form, name) converges on the latest written rows — including
    /// already-dirty sibling editors, whose drafts are replaced with
    /// the converged value (caret survives via `replace_text`).
    fn sync_editable_table(&mut self, inst: &FieldInstance, mode: &SyncMode) {
        let model_mode = matches!(mode, SyncMode::Model);
        let declared = inst.table_rows.clone();
        if model_mode {
            let sig = rows_to_value(&declared).to_json().to_string();
            let sig_changed = self.table_signatures.get(&inst.draft_key) != Some(&sig);
            if sig_changed {
                let mut merged = declared.clone();
                for (rid, vals) in merged.iter_mut() {
                    for (ci, cell) in vals.iter_mut().enumerate() {
                        let cellkey = format!("{}/{rid}/{ci}", inst.scoped_key);
                        if self.edited_fields.contains(&cellkey)
                            && let Some(edit) = self.edits.get(&cellkey)
                        {
                            let numeric =
                                inst.table_col_types.get(ci).is_some_and(|t| t == "number")
                                    || matches!(cell, Value::Num(_));
                            *cell = if numeric && let Ok(n) = edit.text.parse::<f64>() {
                                Value::Num(n)
                            } else {
                                Value::Str(edit.text.clone())
                            };
                        }
                    }
                }
                let merged_value = rows_to_value(&merged);
                let current = self
                    .controller
                    .field_value(inst.form.as_deref(), &inst.name);
                if current != merged_value {
                    self.controller.set_field(
                        inst.form.as_deref(),
                        "EditableTable",
                        &inst.name,
                        merged_value,
                    );
                }
                self.table_signatures.insert(inst.draft_key.clone(), sig);
            }
        }
        // Effective rows always come from the canonical runtime field
        // once it holds a list (the model-mode merge above just wrote
        // declared+dirty-overlay there); declaration is only the
        // fallback for a still-unset field. This is what makes
        // same-(form,name) siblings converge even when their declared
        // data diverges after an edit to one statement.
        let runtime_rows = parse_rows_value(&self.controller.field_value_for(inst));
        let effective = match self.controller.field_value_for(inst) {
            Value::List(_) => runtime_rows.clone(),
            _ => declared.clone(),
        };
        let mut valid_cells: HashSet<String> = HashSet::new();
        for (rid, vals) in &effective {
            for (ci, v) in vals.iter().enumerate() {
                let cellkey = format!("{}/{rid}/{ci}", inst.scoped_key);
                valid_cells.insert(cellkey.clone());
                let cell_dirty = self.edited_fields.contains(&cellkey);
                if cell_dirty && model_mode {
                    continue;
                }
                let text = value_display(v);
                match self.edits.get_mut(&cellkey) {
                    None => {
                        self.edits
                            .insert(cellkey.clone(), TextEdit::new(text.clone()));
                        self.seeded_fields.insert(cellkey, text);
                    }
                    Some(edit) => {
                        if self.seeded_fields.get(&cellkey) != Some(&text) {
                            edit.replace_text(text.clone());
                            self.seeded_fields.insert(cellkey.clone(), text);
                            if matches!(mode, SyncMode::AfterAction) {
                                self.edited_fields.remove(&cellkey);
                            }
                        }
                    }
                }
            }
        }
        // Rows removed by a model edit (or cleared to empty) lose
        // their drafts/markers instead of leaking stale cell state.
        let prefix = format!("{}/", inst.scoped_key);
        self.edits
            .retain(|k, _| !k.starts_with(&prefix) || valid_cells.contains(k));
        self.edited_fields
            .retain(|k| !k.starts_with(&prefix) || valid_cells.contains(k));
        self.seeded_fields
            .retain(|k, _| !k.starts_with(&prefix) || valid_cells.contains(k));
    }

    fn sync_edits_mode(&mut self, mode: SyncMode) {
        let instances = self.controller.field_instances();
        for inst in &instances {
            if inst.component == "DatePicker" {
                self.sync_date_picker(inst, &mode);
            }
            if inst.component == "EditableTable" {
                self.sync_editable_table(inst, &mode);
            }
        }
        for inst in &instances {
            if inst.component == "EditableTable" {
                continue;
            }
            let key = inst.draft_key.clone();
            let runtime_text = self.controller.field_text_for(inst);
            if self.edited_fields.contains(&key) {
                let skip = match &mode {
                    SyncMode::Model => true,
                    SyncMode::AfterAction => false,
                    SyncMode::UserWrite { bind, form, name } => {
                        let same_bind = bind.is_some() && inst.bind.as_deref() == bind.as_deref();
                        let same_slot =
                            inst.form.as_deref() == form.as_deref() && &inst.name == name;
                        !(same_bind || same_slot)
                    }
                };
                if skip {
                    continue;
                }
            }
            match self.edits.get_mut(&key) {
                None => {
                    self.edits
                        .insert(key.clone(), TextEdit::new(runtime_text.clone()));
                    self.seeded_fields.insert(key, runtime_text);
                }
                Some(edit) => {
                    if self.seeded_fields.get(&key) != Some(&runtime_text) {
                        edit.replace_text(runtime_text.clone());
                        self.seeded_fields.insert(key.clone(), runtime_text);
                        if matches!(mode, SyncMode::AfterAction) {
                            self.edited_fields.remove(&key);
                        }
                    }
                }
            }
        }
    }

    /// Called from a field's input-change callback: record the draft as
    /// user-edited, push it to the runtime store (and to its `$binding`
    /// variable when the control is two-way bound, so other readers of
    /// the same binding stay in sync), and clear its error.
    pub fn on_field_typed(
        &mut self,
        form: Option<&str>,
        component: &str,
        name: &str,
        key: &str,
        bind: Option<&str>,
    ) {
        let text = self
            .edits
            .get(key)
            .map(|e| e.text.clone())
            .unwrap_or_default();
        self.edited_fields.insert(key.to_string());
        self.seeded_fields.insert(key.to_string(), text.clone());
        self.controller
            .set_field(form, component, name, Value::Str(text.clone()));
        if let Some(b) = bind {
            self.controller.write(b, Value::Str(text));
        }
        self.field_errors.remove(key);
        self.sync_edits_after_user_write(bind, form, name);
    }

    /// Set a non-text field (select/switch/checkbox/radio/slider/chips)
    /// through the runtime store, marking it user-edited so streaming
    /// commits cannot revert the choice. When bound, the `$binding`
    /// variable is written too (shared-binding semantics: every instance
    /// of the same binding reflects the choice; per-instance drafts keep
    /// their own caret/focus).
    pub fn on_field_chosen(
        &mut self,
        form: Option<&str>,
        component: &str,
        name: &str,
        key: &str,
        value: Value,
        bind: Option<&str>,
    ) {
        self.edited_fields.insert(key.to_string());
        self.controller
            .set_field(form, component, name, value.clone());
        if let Some(b) = bind {
            self.controller.write(b, value);
        }
        if let Some(inst) = self
            .controller
            .field_instances()
            .into_iter()
            .find(|i| i.draft_key == key)
        {
            let seeded = self.controller.field_text_for(&inst);
            self.seeded_fields.insert(key.to_string(), seeded);
        }
        self.field_errors.remove(key);
        self.sync_edits_after_user_write(bind, form, name);
    }

    /// Record one EditableTable cell edit: mark the cell (and table)
    /// user-edited, write the whole rows value back into the runtime
    /// field store (so validation/submission payloads carry edits),
    /// and converge sibling instances of the same table field.
    /// `numeric` columns parse to numbers; use
    /// [`Self::on_table_cell_edited_typed`] for date columns.
    #[allow(clippy::too_many_arguments)]
    pub fn on_table_cell_edited(
        &mut self,
        form: Option<&str>,
        table_name: &str,
        table_key: &str,
        cellkey: &str,
        rid: &str,
        ci: usize,
        text: &str,
        numeric: bool,
    ) {
        self.on_table_cell_edited_typed(
            form,
            table_name,
            table_key,
            cellkey,
            rid,
            ci,
            text,
            if numeric { "number" } else { "string" },
        );
    }

    /// Typed variant of [`Self::on_table_cell_edited`]: `number`
    /// columns parse to `Value::Num`, `date` columns must be a valid
    /// ISO `YYYY-MM-DD` date (invalid text stays a string cell and
    /// records a field error, so submission is blocked downstream by
    /// the same gate that catches invalid numbers). `select`
    /// columns write plain string cells through the native dropdown
    /// editor; a value outside the column's declared options also
    /// records a field error. Other column types are plain text.
    #[allow(clippy::too_many_arguments)]
    pub fn on_table_cell_edited_typed(
        &mut self,
        form: Option<&str>,
        table_name: &str,
        table_key: &str,
        cellkey: &str,
        rid: &str,
        ci: usize,
        text: &str,
        col_type: &str,
    ) {
        self.edited_fields.insert(cellkey.to_string());
        self.edited_fields.insert(table_key.to_string());
        self.seeded_fields
            .insert(cellkey.to_string(), text.to_string());
        let Some(inst) = self
            .controller
            .field_instances()
            .into_iter()
            .find(|i| i.draft_key == table_key)
        else {
            return;
        };
        let mut rows = self.controller.editable_table_rows(&inst);
        let value = if col_type == "number"
            && let Ok(n) = text.parse::<f64>()
        {
            Value::Num(n)
        } else {
            Value::Str(text.to_string())
        };
        for (row_id, vals) in rows.iter_mut() {
            if row_id == rid
                && let Some(cell) = vals.get_mut(ci)
            {
                *cell = value.clone();
            }
        }
        self.controller
            .set_field(form, "EditableTable", table_name, rows_to_value(&rows));
        // Recompute the table error from the written rows so fixing one
        // cell never hides another cell's invalid value.
        let mut error: Option<String> = None;
        for (row_id, vals) in &rows {
            for (cell_ci, cell) in vals.iter().enumerate() {
                let ty = inst.table_col_types.get(cell_ci).map_or("", |t| t.as_str());
                let opts: &[String] = inst
                    .table_col_options
                    .get(cell_ci)
                    .map_or(&[], |v| v.as_slice());
                let invalid = match (ty, cell) {
                    ("number", Value::Str(t)) => t.parse::<f64>().is_err(),
                    ("date", Value::Str(t)) => !is_valid_iso_date(t),
                    ("date", _) => true,
                    _ if ty.eq_ignore_ascii_case("select") && !opts.is_empty() => {
                        !opts.iter().any(|o| o == &value_display(cell))
                    }
                    _ => false,
                };
                if invalid {
                    error = Some(if ty == "date" {
                        format!("row {row_id} column {cell_ci} must be a date (YYYY-MM-DD)")
                    } else if ty.eq_ignore_ascii_case("select") {
                        format!("row {row_id} column {cell_ci} must be one of the declared options")
                    } else {
                        format!("row {row_id} column {cell_ci} must be a number")
                    });
                    break;
                }
            }
            if error.is_some() {
                break;
            }
        }
        match error {
            Some(msg) => {
                self.field_errors.insert(table_key.to_string(), msg);
            }
            None => {
                self.field_errors.remove(table_key);
            }
        }
        self.sync_edits_after_user_write(inst.bind.as_deref(), form, table_name);
    }
}

/// Strict `YYYY-MM-DD` calendar validation (month/day ranges with the
/// proleptic leap-year rule). Year must be exactly four digits.
pub fn is_valid_iso_date(text: &str) -> bool {
    let mut parts = text.split('-');
    let (Some(y), Some(m), Some(d), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if y.len() != 4 || m.len() != 2 || d.len() != 2 {
        return false;
    }
    let (Ok(y), Ok(m), Ok(d)) = (y.parse::<u32>(), m.parse::<u32>(), d.parse::<u32>()) else {
        return false;
    };
    if !(1..=12).contains(&m) {
        return false;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let dim = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if leap {
                29
            } else {
                28
            }
        }
    };
    (1..=dim).contains(&d)
}

enum SyncMode {
    Model,
    AfterAction,
    UserWrite {
        bind: Option<String>,
        form: Option<String>,
        name: String,
    },
}

/// Implemented by host app state that embeds [`OpenUiState`].
pub trait HostState {
    fn openui(&mut self) -> &mut OpenUiState;
    fn openui_ref(&self) -> &OpenUiState;
}

impl HostState for OpenUiState {
    fn openui(&mut self) -> &mut OpenUiState {
        self
    }
    fn openui_ref(&self) -> &OpenUiState {
        self
    }
}

/// One bindable field occurrence in the current tree, with its stable
/// scoped identity. Identity rules, shared with the renderer:
///
/// - `scoped_key` is the renderer's node-key path (`root/...`): a shared
///   statement reference keeps its statement name plus an occurrence
///   ordinal among same-statement siblings, so repeated references are
///   distinct instances and distinct statements survive reordering.
/// - `draft_key` IS the canonical scoped instance key (same string).
///   It is structural identity, never a global tree-order ordinal:
///   reordering distinct statements, inserting a new distinct field
///   before an existing one, or removing and reinserting it keeps the
///   same draft owner. Truly indistinguishable repeated references to
///   one statement use their occurrence ordinal among same-statement
///   siblings (upstream supplies no per-item key), so swapping two
///   identical references swaps their local editors — a documented
///   limit, not arbitrary-list-reorder identity. Editor/caret/focus
///   state is per instance (draft key); the runtime value slot stays
///   canonical per (form, name) plus the `$binding` variable when
///   bound — instances sharing a `$binding` intentionally share the
///   value, never the caret.
#[derive(Clone, Debug)]
pub struct FieldInstance {
    pub scoped_key: String,
    pub form: Option<String>,
    pub name: String,
    pub component: String,
    pub draft_key: String,
    /// `$binding` variable name when the control's value prop is a bind.
    pub bind: Option<String>,
    pub rules: Value,
    /// Declared `defaultValue` prop, when present.
    pub default: Option<Value>,
    /// DatePicker only: `mode` prop selects range selection.
    pub range_mode: bool,
    /// EditableTable only: declared rows as (row id, cell values),
    /// parsed from the `data` prop at walk time.
    pub table_rows: Vec<(String, Vec<Value>)>,
    /// EditableTable only: per-column editor type strings from the
    /// `columns` declarations (`"number"`, `"string"`, …).
    pub table_col_types: Vec<String>,
    /// EditableTable only: per-column declared option values for
    /// `select` columns (empty when the column declares none).
    pub table_col_options: Vec<Vec<String>>,
}

impl Controller {
    /// Every bindable field occurrence in the current tree, in canonical
    /// (props DFS) order. This is the single source both draft sync and
    /// the renderer subscribe to.
    pub fn field_instances(&self) -> Vec<FieldInstance> {
        let mut out = Vec::new();
        if let Some(root) = &self.retained {
            walk_fields(root, "root", None, &mut out);
        }
        out
    }

    /// Stable draft keys for every bindable input in the current tree.
    pub fn collect_field_keys(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .field_instances()
            .into_iter()
            .map(|i| i.draft_key)
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Display text of a draft key's current runtime value.
    pub fn field_text(&self, key: &str) -> String {
        if let Some(inst) = self
            .field_instances()
            .into_iter()
            .find(|i| i.draft_key == key)
        {
            return self.field_text_for(&inst);
        }
        let (form, name) = match key.split_once('/') {
            Some((f, n)) => (Some(f), n),
            None => (None, key),
        };
        let v = self.field_value(form, name);
        let v = if matches!(v, Value::Null) {
            self.bound_value(form, name).unwrap_or(v)
        } else {
            v
        };
        match v {
            Value::Str(s) => s,
            Value::Null => String::new(),
            other => value_display(&other),
        }
    }

    /// Display text of one field instance's current value: its `$binding`
    /// variable when bound, else the (form, name) store slot, else its
    /// declared default.
    pub fn field_text_for(&self, inst: &FieldInstance) -> String {
        let v = match &inst.bind {
            Some(b) => {
                let v = self.state_value(b);
                if matches!(v, Value::Null) {
                    self.field_value(inst.form.as_deref(), &inst.name)
                } else {
                    v
                }
            }
            None => self.field_value(inst.form.as_deref(), &inst.name),
        };
        let v = match (v, &inst.default) {
            (Value::Null, Some(d)) => d.clone(),
            (v, _) => v,
        };
        match v {
            Value::Str(s) => s,
            Value::Null => String::new(),
            other => value_display(&other),
        }
    }
}

/// Scoped-key segment for one element among siblings: statement identity
/// plus occurrence ordinal when the runtime kept a statement, else the
/// sibling index. Mirrors `render::sibling_keys` exactly.
fn segment(el: &Element, index: usize, occ: usize) -> String {
    match &el.statement {
        Some(st) => format!("{}@{st}#{occ}", el.name),
        None => format!("{}#{index}", el.name),
    }
}

/// Option values declared on one EditableTable column (`options`
/// or `items`; scalar entries are their own value, map/element
/// entries carry `value`). Mirrors the renderer's
/// `column_options`; the schema declares no options shape, so
/// reading is liberal.
fn table_column_option_values(c: &Value) -> Vec<String> {
    let raw = match c {
        Value::Map(m) => m.get("options").or_else(|| m.get("items")),
        Value::Element(e) => e.props.get("options").or_else(|| e.props.get("items")),
        _ => None,
    };
    let Some(Value::List(items)) = raw else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|it| match it {
            Value::Map(m) => m.get("value").map(value_display),
            Value::Element(e) => {
                let v = value_display(e.props.get("value").unwrap_or(&Value::Null));
                if v.is_empty() { None } else { Some(v) }
            }
            other => {
                let v = value_display(other);
                if v.is_empty() { None } else { Some(v) }
            }
        })
        .collect()
}

fn walk_fields(el: &Element, scoped: &str, form: Option<&str>, out: &mut Vec<FieldInstance>) {
    let my_form = if el.name == "Form" {
        match el.props.get("name") {
            Some(Value::Str(n)) => Some(n.clone()),
            _ => form.map(str::to_string),
        }
    } else {
        form.map(str::to_string)
    };
    if registry::is_field(&el.name)
        && let Some(Value::Str(name)) = el.props.get("name")
    {
        out.push(FieldInstance {
            scoped_key: scoped.to_string(),
            form: my_form.clone(),
            name: name.clone(),
            component: el.name.clone(),
            draft_key: scoped.to_string(),
            bind: match el.props.get("value") {
                Some(Value::Bind(b)) => Some(b.clone()),
                _ => None,
            },
            rules: el.props.get("rules").cloned().unwrap_or(Value::Null),
            default: el.props.get("defaultValue").cloned(),
            range_mode: matches!(el.props.get("mode"), Some(v) if value_display(v).contains("range")),
            table_rows: match el.props.get("data") {
                Some(v) => parse_rows_value(v),
                None => Vec::new(),
            },
            table_col_types: match el.props.get("columns") {
                Some(Value::List(cols)) => cols
                    .iter()
                    .map(|c| match c {
                        Value::Map(m) => m
                            .get("type")
                            .map(value_display)
                            .unwrap_or_default(),
                        Value::Element(e) => value_display(
                            e.props.get("type").unwrap_or(&Value::Null),
                        ),
                        _ => String::new(),
                    })
                    .collect(),
                _ => Vec::new(),
            },
            table_col_options: match el.props.get("columns") {
                Some(Value::List(cols)) => {
                    cols.iter().map(table_column_option_values).collect()
                }
                _ => Vec::new(),
            },
        });
    }
    for v in el.props.values() {
        walk_value(v, scoped, my_form.as_deref(), out);
    }
}

fn walk_value(v: &Value, prefix: &str, form: Option<&str>, out: &mut Vec<FieldInstance>) {
    match v {
        Value::Element(e) => {
            let seg = segment(e, 0, 0);
            walk_fields(e, &format!("{prefix}/{seg}"), form, out);
        }
        Value::List(items) => {
            let mut elems: Vec<&Element> = Vec::new();
            collect_elem_refs(items, &mut elems);
            let mut occs: HashMap<String, usize> = HashMap::new();
            for (i, e) in elems.iter().enumerate() {
                let occ = {
                    let c = occs
                        .entry(format!(
                            "{}@{}",
                            e.name,
                            e.statement.clone().unwrap_or_default()
                        ))
                        .or_insert(0);
                    let o = *c;
                    *c += 1;
                    o
                };
                let seg = segment(e, i, occ);
                walk_fields(e, &format!("{prefix}/{seg}"), form, out);
            }
        }
        Value::Map(m) => {
            for mv in m.values() {
                walk_value(mv, prefix, form, out);
            }
        }
        _ => {}
    }
}

fn collect_elem_refs<'a>(items: &'a [Value], out: &mut Vec<&'a Element>) {
    for it in items {
        match it {
            Value::Element(e) => out.push(e.as_ref()),
            Value::List(l) => collect_elem_refs(l, out),
            _ => {}
        }
    }
}

impl Controller {
    /// Value of a field's `$binding` target (its declared default), used to
    /// seed form drafts before the user has typed (upstream seeds the same
    /// way via `useStateField(name, value)`).
    fn bound_value(&self, form: Option<&str>, name: &str) -> Option<Value> {
        fn find(
            el: &Element,
            form: Option<&str>,
            want_form: Option<&str>,
            name: &str,
            c: &Controller,
        ) -> Option<Value> {
            let my = if el.name == "Form" {
                el.props
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            } else {
                form.map(str::to_string)
            };
            if my.as_deref() == want_form
                && crate::registry::is_field(&el.name)
                && el.props.get("name").and_then(|v| v.as_str()) == Some(name)
            {
                if let Some(Value::Bind(b)) = el.props.get("value") {
                    return Some(c.state_value(b));
                }
                if let Some(v) = el.props.get("defaultValue") {
                    return Some(v.clone());
                }
            }
            for v in el.props.values() {
                let r = match v {
                    Value::Element(e) => find(e, my.as_deref(), want_form, name, c),
                    Value::List(l) => l.iter().find_map(|x| match x {
                        Value::Element(e) => find(e, my.as_deref(), want_form, name, c),
                        _ => None,
                    }),
                    _ => None,
                };
                if r.is_some() {
                    return r;
                }
            }
            None
        }
        self.retained
            .as_ref()
            .and_then(|r| find(r, None, form, name, self))
    }
}

/// Parse EditableTable `data` (or a runtime field value) into
/// (row id, cell values). Rows are maps `{id?, values}` or scalars.
pub fn parse_rows_value(v: &Value) -> Vec<(String, Vec<Value>)> {
    let Value::List(items) = v else {
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .map(|(i, row)| match row {
            Value::Map(m) => {
                let rid = m
                    .get("id")
                    .map(value_display)
                    .unwrap_or_else(|| i.to_string());
                let vals = match m.get("values") {
                    Some(Value::List(l)) => l.clone(),
                    _ => Vec::new(),
                };
                (rid, vals)
            }
            other => (i.to_string(), vec![other.clone()]),
        })
        .collect()
}

fn rows_to_value(rows: &[(String, Vec<Value>)]) -> Value {
    Value::List(
        rows.iter()
            .map(|(rid, vals)| {
                let mut m = openui_lang::Map::new();
                m.insert("id".into(), Value::Str(rid.clone()));
                m.insert("values".into(), Value::List(vals.clone()));
                Value::Map(m)
            })
            .collect(),
    )
}

/// Build calendar state from a runtime value. Accepted shapes:
/// single: `"YYYY-MM-DD"` string; range: `"start..end"` string,
/// `{start, end}` map, or `[start, end]` list. (Documented mapping:
/// the pinned schema types `value` as a string and gives no range
/// enum, so range reads are liberal and writes use the map form.)
fn date_picker_state_for_value(v: &Value, range_mode: bool) -> rune_kit::DatePickerState {
    use rune_kit::{DateRange, DateValue};
    let parse = |x: &Value| match x {
        Value::Str(s) => DateValue::parse(s),
        _ => None,
    };
    if range_mode {
        let range = match v {
            Value::Map(m) => match (m.get("start"), m.get("end")) {
                (Some(a), Some(b)) => match (parse(a), parse(b)) {
                    (Some(start), Some(end)) => Some(DateRange { start, end }),
                    _ => None,
                },
                _ => None,
            },
            Value::List(l) if l.len() == 2 => match (parse(&l[0]), parse(&l[1])) {
                (Some(start), Some(end)) => Some(DateRange { start, end }),
                _ => None,
            },
            Value::Str(s) => s.split_once("..").and_then(|(a, b)| {
                match (DateValue::parse(a), DateValue::parse(b)) {
                    (Some(start), Some(end)) => Some(DateRange { start, end }),
                    _ => None,
                }
            }),
            _ => None,
        };
        return rune_kit::DatePickerState::new_range(range.map(DateRange::normalized));
    }
    let selected = match v {
        Value::Str(s) => DateValue::parse(s),
        _ => None,
    };
    rune_kit::DatePickerState::new(selected)
}

impl Controller {
    /// Runtime value of a field instance (binding first, then the
    /// (form, name) slot, then declared default).
    pub fn field_value_for(&self, inst: &FieldInstance) -> Value {
        let v = match &inst.bind {
            Some(b) => {
                let v = self.state_value(b);
                if matches!(v, Value::Null) {
                    self.field_value(inst.form.as_deref(), &inst.name)
                } else {
                    v
                }
            }
            None => self.field_value(inst.form.as_deref(), &inst.name),
        };
        match (v, &inst.default) {
            (Value::Null, Some(d)) => d.clone(),
            (v, _) => v,
        }
    }

    /// Effective EditableTable rows: an explicit runtime list (even
    /// empty — a cleared table) wins over the declared `data`; only
    /// an unset/null runtime value falls back to the declaration.
    pub fn editable_table_rows(&self, inst: &FieldInstance) -> Vec<(String, Vec<Value>)> {
        match self.field_value_for(inst) {
            Value::List(_) => parse_rows_value(&self.field_value_for(inst)),
            _ => inst.table_rows.clone(),
        }
    }
}

/// Human display form of a scalar runtime value.
pub fn value_display(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Num(n) => {
            if n.fract() == 0.0 && n.abs() < 1e15 {
                format!("{}", *n as i64)
            } else {
                format!("{n}")
            }
        }
        Value::Str(s) => s.clone(),
        other => other.to_json().to_string(),
    }
}
