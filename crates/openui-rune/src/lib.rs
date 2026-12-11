//! openui-rune: a reusable Rune-native renderer for streaming OpenUI Lang.
//!
//! Pipeline: [`Controller`] owns the pinned `openui-lang` runtime
//! ([`Stream`] -> [`Runtime`]); [`render::render_root`] turns the evaluated
//! element tree into a keyed Rune [`El`] tree. Host state is kept separate
//! from model/runtime values: user text edits live in retained
//! [`rune::TextEdit`] drafts keyed by stable field keys, so a streaming
//! commit never clobbers typing or focus (see [`OpenUiState::sync_edits`]).

pub mod registry;
pub mod render;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use openui_lang::runtime::{Effect, Runtime, ToolError};
use openui_lang::{Element, Library, Problem, Stream, Value};
use rune::TextEdit;

/// LibrarySpec JSON for the 82-component catalog derived from the pinned
/// upstream `openuiLibrary.tsx` (see THIRD_PARTY.md for derivation notes).
pub const LIBRARY_JSON: &str = include_str!("../library.json");

/// Hard bounds on untrusted model output.
pub const MAX_SOURCE_BYTES: usize = 256 * 1024;
pub const MAX_CHUNKS: usize = 4096;
pub const MAX_EVENTS: usize = 64;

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
    /// `@OpenUrl` whose host passed the allowlist in [`Policy`].
    OpenUrlAllowed { url: String },
    /// `@OpenUrl` refused by the allowlist (recorded, never opened).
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
}

impl Default for Policy {
    fn default() -> Self {
        Policy {
            allowed_url_hosts: vec!["www.burnthechat.com".into(), "burnthechat.com".into()],
        }
    }
}

impl Policy {
    pub fn url_allowed(&self, url: &str) -> bool {
        let Ok(u) = url::Url::parse(url) else {
            return false;
        };
        u.scheme() == "https"
            && u.host_str()
                .is_some_and(|h| self.allowed_url_hosts.iter().any(|a| a == h))
    }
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
    problems: Vec<Problem>,
    events: Vec<HostEvent>,
    pending_fetches: Vec<Effect>,
    /// Fields the user has typed into since seeding (draft wins over runtime).
    pub(crate) edited_fields: HashSet<String>,
    /// Last draft text seeded from the runtime, per field key.
    pub(crate) seeded_fields: HashMap<String, String>,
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
            problems: Vec::new(),
            events: Vec::new(),
            pending_fetches: Vec::new(),
            edited_fields: HashSet::new(),
            seeded_fields: HashMap::new(),
        }
    }

    pub fn with_policy(policy: Policy) -> Controller {
        let mut c = Self::new();
        c.policy = policy;
        c
    }

    pub fn library(&self) -> &Library {
        &self.lib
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

    /// The tree to draw: the latest parse, or the retained previous tree
    /// when the latest parse has no root yet.
    pub fn tree(&self) -> Option<&Element> {
        self.retained.as_ref()
    }

    pub fn drain_events(&mut self) -> Vec<HostEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn pending_fetch_count(&self) -> usize {
        self.pending_fetches.len()
    }

    fn process(&mut self, effects: Vec<Effect>) {
        for fx in effects {
            match fx {
                Effect::Fetch { .. } => self.pending_fetches.push(fx),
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
        if tree.is_some() {
            self.retained = tree;
        }
        self.problems = self.runtime.problems();
    }

    fn set_program(&mut self, parsed: openui_lang::Parsed, streaming: bool) {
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
    pub fn set_source(&mut self, text: &str, complete: bool) {
        self.stream = Stream::new();
        self.source.clear();
        self.chunks = 0;
        self.overflowed = false;
        self.finished = false;
        self.push_chunk(text, complete);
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

    /// Answer every pending fetch with the host's tool implementation.
    /// `tool` returns `None` for an unknown tool (a ToolError::NotFound is
    /// delivered, which stops the action plan, per spec).
    pub fn resolve_fetches(&mut self, tool: &mut dyn FnMut(&str, &Value) -> Option<Value>) {
        let mut guard = 0;
        while let Some(fx) = self.pending_fetches.first().cloned() {
            guard += 1;
            if guard > 64 {
                break;
            }
            self.pending_fetches.remove(0);
            if let Effect::Fetch {
                id,
                tool: name,
                args,
                ..
            } = fx
            {
                let result = match tool(&name, &args) {
                    Some(v) => Ok(v),
                    None => Err(ToolError::NotFound {
                        tools: vec![name.clone()],
                    }),
                };
                let fx = self.runtime.deliver(id, result, 0);
                self.process(fx);
                self.refresh_tree();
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

    /// `(key, field name, component, rules)` for every field of `form`
    /// (or every field when `form` is None), in tree order.
    pub fn form_field_specs(&self, form: Option<&str>) -> Vec<(String, String, String, Value)> {
        let mut out = Vec::new();
        if let Some(root) = &self.retained {
            collect_specs(root, form, None, &mut out);
        }
        out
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
}

impl OpenUiState {
    pub fn new() -> OpenUiState {
        OpenUiState::default()
    }

    /// Reconcile retained drafts with runtime values after any streaming
    /// commit. Rules (tested in `tests/streaming.rs`):
    /// - a field the user edited keeps its draft verbatim (text + caret);
    /// - a field the user has not edited follows the runtime value when it
    ///   changed (model re-send / incremental edit), via `replace_text`,
    ///   which keeps the edit buffer's identity and clamps the caret;
    /// - a new field is seeded from its runtime/default value.
    pub fn sync_edits(&mut self) {
        let keys = self.controller.collect_field_keys();
        for key in keys {
            let runtime_text = self.controller.field_text(&key);
            if self.controller.edited_fields.contains(&key) {
                continue;
            }
            match self.edits.get_mut(&key) {
                None => {
                    self.edits
                        .insert(key.clone(), TextEdit::new(runtime_text.clone()));
                    self.controller.seeded_fields.insert(key, runtime_text);
                }
                Some(edit) => {
                    if self.controller.seeded_fields.get(&key) != Some(&runtime_text) {
                        edit.replace_text(runtime_text.clone());
                        self.controller.seeded_fields.insert(key, runtime_text);
                    }
                }
            }
        }
    }

    /// Called from a field's input-change callback: record the draft as
    /// user-edited, push it to the runtime store, clear its error.
    pub fn on_field_typed(&mut self, form: Option<&str>, component: &str, name: &str, key: &str) {
        let text = self
            .edits
            .get(key)
            .map(|e| e.text.clone())
            .unwrap_or_default();
        self.controller.edited_fields.insert(key.to_string());
        self.controller
            .seeded_fields
            .insert(key.to_string(), text.clone());
        self.controller
            .set_field(form, component, name, Value::Str(text));
        self.field_errors.remove(key);
        self.sync_edits();
    }

    /// Set a non-text field (select/switch/checkbox/radio/slider/chips)
    /// through the runtime store, marking it user-edited so streaming
    /// commits cannot revert the choice.
    pub fn on_field_chosen(
        &mut self,
        form: Option<&str>,
        component: &str,
        name: &str,
        key: &str,
        value: Value,
    ) {
        self.controller.edited_fields.insert(key.to_string());
        self.controller.set_field(form, component, name, value);
        self.field_errors.remove(key);
    }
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

impl Controller {
    /// Stable field keys (`form/field` or `field`) for every bindable input
    /// in the current tree, in tree order.
    pub fn collect_field_keys(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(root) = &self.retained {
            collect_fields(root, None, &mut out);
        }
        out.sort();
        out.dedup();
        out
    }

    pub fn field_text(&self, key: &str) -> String {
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

fn collect_fields(el: &Element, form: Option<&str>, out: &mut Vec<String>) {
    let form = if el.name == "Form" {
        el.props
            .get("name")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .or_else(|| form.map(str::to_string))
    } else {
        form.map(str::to_string)
    };
    if registry::is_field(&el.name)
        && let Some(name) = el.props.get("name").and_then(|v| v.as_str())
    {
        let key = match &form {
            Some(f) => format!("{f}/{name}"),
            None => name.to_string(),
        };
        if !out.contains(&key) {
            out.push(key);
        }
    }
    for v in el.props.values() {
        collect_fields_value(v, form.as_deref(), out);
    }
}

fn collect_specs(
    el: &Element,
    want_form: Option<&str>,
    in_form: Option<&str>,
    out: &mut Vec<(String, String, String, Value)>,
) {
    let my_form = if el.name == "Form" {
        el.props
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::to_string)
    } else {
        in_form.map(str::to_string)
    };
    let in_scope = match want_form {
        None => true,
        Some(f) => my_form.as_deref() == Some(f),
    };
    if in_scope
        && registry::is_field(&el.name)
        && el.name != "EditableTable"
        && let Some(name) = el.props.get("name").and_then(|v| v.as_str())
    {
        let key = match &my_form {
            Some(f) => format!("{f}/{name}"),
            None => name.to_string(),
        };
        if !out.iter().any(|(k, _, _, _)| k == &key) {
            out.push((
                key,
                name.to_string(),
                el.name.clone(),
                el.props.get("rules").cloned().unwrap_or(Value::Null),
            ));
        }
    }
    for v in el.props.values() {
        collect_specs_value(v, want_form, my_form.as_deref(), out);
    }
}

fn collect_specs_value(
    v: &Value,
    want: Option<&str>,
    in_form: Option<&str>,
    out: &mut Vec<(String, String, String, Value)>,
) {
    match v {
        Value::Element(e) => collect_specs(e, want, in_form, out),
        Value::List(items) => {
            for i in items {
                collect_specs_value(i, want, in_form, out);
            }
        }
        Value::Map(m) => {
            for v in m.values() {
                collect_specs_value(v, want, in_form, out);
            }
        }
        _ => {}
    }
}

fn collect_fields_value(v: &Value, form: Option<&str>, out: &mut Vec<String>) {
    match v {
        Value::Element(e) => collect_fields(e, form, out),
        Value::List(items) => {
            for i in items {
                collect_fields_value(i, form, out);
            }
        }
        Value::Map(m) => {
            for v in m.values() {
                collect_fields_value(v, form, out);
            }
        }
        _ => {}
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
