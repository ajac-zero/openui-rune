//! Streaming OpenUI Lang runtime controller, host events, and fetch outcomes.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use openui_lang::runtime::{Effect, HostFunction, Runtime, ToolError};
use openui_lang::{Element, Library, Map, Problem, Stream, Value};

use crate::{Policy, assets, datasources, validate};

/// LibrarySpec JSON for the 82-component catalog derived from the pinned
/// upstream `openuiLibrary.tsx` (see `THIRD_PARTY.md` for derivation notes).
pub const LIBRARY_JSON: &str = include_str!("../library.json");

/// Maximum accumulated OpenUI Lang source size in bytes accepted by [`Controller`].
pub const MAX_SOURCE_BYTES: usize = 256 * 1024;

/// Maximum number of streamed chunks accepted by [`Controller`] per document.
pub const MAX_CHUNKS: usize = 4096;

/// Maximum number of unread [`HostEvent`] values buffered before dropping new events.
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
        /// Human-readable message or button label to send back to the assistant.
        message: String,
        /// Optional structured context payload attached to the action.
        context: Option<serde_json::Value>,
        /// Snapshot of the current form state serialized as JSON.
        form_state: serde_json::Value,
        /// Name of the enclosing `Form`, if the action originated inside one.
        form_name: Option<String>,
    },
    /// `@OpenUrl` (or a clicked Markdown link) whose host passed the
    /// allowlist in [`Policy`]. Recorded for the host; this crate
    /// never opens it.
    OpenUrlAllowed {
        /// The allowlisted HTTPS URL requested by the document or user click.
        url: String,
    },
    /// `@OpenUrl` / Markdown link refused by the allowlist
    /// (recorded, never opened).
    OpenUrlBlocked {
        /// The URL rejected by [`Policy::url_allowed`].
        url: String,
    },
    /// A library custom action reached the host.
    Custom {
        /// Action name declared in the active [`Library`].
        name: String,
        /// Evaluated action parameters serialized as JSON.
        params: serde_json::Value,
    },
}

/// Owns the streaming parse + runtime for one page. Feed it chunks; read
/// [`Controller::tree`] after every chunk. The last non-empty tree is
/// retained, so a transient empty parse never replaces good UI.
///
/// # Examples
///
/// Stream OpenUI Lang chunks incrementally and inspect the evaluated tree
/// and reportable diagnostics:
///
/// ```
/// use openui_rune::Controller;
///
/// let mut ctrl = Controller::new();
/// ctrl.push_chunk("root = Stack([hdr])\n", false);
/// assert!(ctrl.tree().is_some());
/// // Forward references to statements that have not arrived yet are transient.
/// assert!(ctrl.reportable_problems().is_empty());
///
/// ctrl.push_chunk("hdr = TextContent(\"Hello\", \"large\")\n", true);
/// assert!(ctrl.finished());
/// assert!(ctrl.reportable_problems().is_empty());
/// assert_eq!(ctrl.tree().unwrap().name, "Stack");
/// ```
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

impl std::fmt::Debug for Controller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Controller")
            .field("generation", &self.generation)
            .field("streaming", &self.streaming)
            .field("finished", &self.finished)
            .field("overflowed", &self.overflowed)
            .field("chunks", &self.chunks)
            .field("source_bytes", &self.source.len())
            .field("has_tree", &self.retained.is_some())
            .field("parse_incomplete", &self.parse_incomplete)
            .field("statement_count", &self.statement_count)
            .field("problems", &self.problems.len())
            .field("events", &self.events.len())
            .field("pending_fetches", &self.pending_fetches.len())
            .field("functions", &self.functions.len())
            .field("policy", &self.policy)
            .finish_non_exhaustive()
    }
}

impl Controller {
    /// Creates a new controller initialized with the bundled stock [`LIBRARY_JSON`]
    /// catalog and [`Policy::default`].
    ///
    /// # Panics
    ///
    /// Panics if the bundled [`LIBRARY_JSON`] asset fails to parse.
    pub fn new() -> Controller {
        let lib = Arc::new(Library::from_text(LIBRARY_JSON).expect("bundled library.json parses"));
        Self::with_library(lib)
    }

    /// A controller over a host-supplied [`Library`] (custom components,
    /// functions and actions from the host's own LibrarySpec, spec
    /// `prompt.md` §2). Custom actions reach the host as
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
    /// [`crate::OpenUiState`] is untouched (drafts are keyed by scoped instance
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
    /// validated against `prompt.md` §3 (`validate::library_from_text_checked`
    /// semantics on an already-compiled library): on any violation the
    /// constructor refuses and returns the §3 errors instead.
    ///
    /// # Errors
    ///
    /// Returns `Err(errors)` containing all validation messages reported by
    /// [`validate::validate_library`] when `lib` violates `prompt.md` §3 rules
    /// (such as invalid schema shape, a missing root component, unresolved
    /// `$ref` targets, unknown group components, invalid `required` lists, or
    /// invalid, reserved, or duplicate symbol names).
    pub fn with_library_checked(lib: Arc<Library>) -> Result<Controller, Vec<String>> {
        let errors = validate::validate_library(&lib);
        if errors.is_empty() {
            Ok(Controller::with_library(lib))
        } else {
            Err(errors)
        }
    }

    /// Creates a controller using the stock catalog and the supplied host [`Policy`].
    pub fn with_policy(policy: Policy) -> Controller {
        let mut c = Self::new();
        c.policy = policy;
        c
    }

    /// Returns the active host [`Policy`].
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
    /// Only this exact `asset:` identifier is resolved. No path or network
    /// lookup is performed. The usual worker decode and cache limits apply.
    /// Panics on duplicate keys, other schemes or oversized blobs.
    pub fn register_image(&mut self, uri: &'static str, bytes: &'static [u8]) {
        self.assets.register(uri, bytes);
    }

    /// The parser closes unfinished literals for display. Never fetch or
    /// decode a URL prefix as though the model had supplied its closing quote.
    pub(crate) fn incomplete_literal(&self, url: &str) -> bool {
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

    /// Returns the compiled [`Library`] backing this controller.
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
    ///
    /// # Errors
    ///
    /// Returns `Err` with an explanatory message if `name` is not a valid
    /// uppercase identifier (`prompt.md` §3.1), matches a reserved or built-in
    /// call name, names a component or library action, or is not declared as a
    /// function in this controller's [`Library`].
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

    /// Returns the accumulated OpenUI Lang source text for the current document.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Returns `true` while the stream is still open and expecting more chunks.
    pub fn is_streaming(&self) -> bool {
        self.streaming && !self.finished
    }

    /// Returns `true` once the stream has completed (or overflowed).
    pub fn finished(&self) -> bool {
        self.finished
    }

    /// Returns `true` if the document exceeded [`MAX_SOURCE_BYTES`] or [`MAX_CHUNKS`].
    pub fn overflowed(&self) -> bool {
        self.overflowed
    }

    /// Returns the raw diagnostics reported by the runtime for the current parse.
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

    /// Drains and returns all pending [`HostEvent`] values emitted since the last call.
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

    /// Returns the number of host fetches currently awaiting completion.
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
    /// answer them with [`Controller::resolve_pending`] or [`Controller::complete_fetch`]).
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
    /// implementation — the legacy replay path.
    ///
    /// `tool` returns `None` for an unknown tool. Because this legacy
    /// signature cannot name the host's available tools, the delivered
    /// `tool-not-found` hint lists none; use [`Controller::resolve_pending`] with
    /// its `available_tools` for the spec §8.3 hint.
    #[deprecated(
        note = "prefer resolve_pending or complete_fetch so tool-not-found hints list available tools"
    )]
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

    /// Reads the current runtime value of a field, resolving `$binding`
    /// references and falling back to declared defaults or page-level state.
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
