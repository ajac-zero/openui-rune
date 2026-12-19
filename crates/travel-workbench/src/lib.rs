//! Keyless OpenUI Lang → native Rune. Side A opens on a record
//! sleeve designer. The case study, gallery and developer scenes
//! share its replay engine and optional HTTP / SSE transport.

mod analyst_program;
mod contract_program;
mod desk;
#[cfg(test)]
mod functions_program;
mod gallery_program;
mod journal;
mod program;
mod refund_program;
mod showcase;
mod studio;

use openui_rune::transport::{
    StreamConfig, StreamFormat, TransportEvent, TransportHandle, start_stream,
};
use openui_rune::{Controller, HostState, OpenUiState, Policy};
use rune::tok::{self, type_};
use rune::{AppSpec, Cx, El, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Idle,
    Streaming,
    Held,
    EditPending(f64),
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Replay,
    Network,
}

/// Replay and network documents use the same view and input path.
/// The controller is scene-specific only for extended libraries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum DemoScene {
    #[default]
    Studio,
    Analyst,
    Contract,
    Refund,
    Travel,
    Gallery,
}

impl DemoScene {
    #[allow(dead_code)] // exercised by the stream tests
    fn all() -> [DemoScene; 6] {
        [
            DemoScene::Studio,
            DemoScene::Analyst,
            DemoScene::Contract,
            DemoScene::Refund,
            DemoScene::Travel,
            DemoScene::Gallery,
        ]
    }
    fn program(self) -> &'static str {
        match self {
            DemoScene::Studio => studio::PROGRAM,
            DemoScene::Analyst => analyst_program::ANALYST_PROGRAM,
            DemoScene::Contract => contract_program::CONTRACT_PROGRAM,
            DemoScene::Refund => refund_program::REFUND_PROGRAM,
            DemoScene::Gallery => gallery_program::GALLERY_PROGRAM,
            DemoScene::Travel => program::PROGRAM,
        }
    }
    fn edit_patch(self) -> &'static str {
        match self {
            DemoScene::Studio => studio::PATCH,
            DemoScene::Analyst => analyst_program::ANALYST_EDIT_PATCH,
            DemoScene::Contract => contract_program::CONTRACT_EDIT_PATCH,
            DemoScene::Refund => refund_program::REFUND_EDIT_PATCH,
            DemoScene::Gallery => gallery_program::GALLERY_EDIT_PATCH,
            DemoScene::Travel => program::EDIT_PATCH,
        }
    }
    fn key(self) -> &'static str {
        match self {
            DemoScene::Studio => "scene-studio",
            DemoScene::Analyst => "scene-analyst",
            DemoScene::Contract => "scene-contract",
            DemoScene::Refund => "scene-refund",
            DemoScene::Gallery => "scene-gallery",
            DemoScene::Travel => "scene-travel",
        }
    }
    /// The user prompt this scene answers, shown above the answer so the
    /// prompt → answer → interaction → update arc reads at a glance.
    fn prompt_line(self) -> &'static str {
        match self {
            DemoScene::Studio => "Design a record sleeve for a trip through space.",
            DemoScene::Analyst => "Why did checkout latency spike after the deploy?",
            DemoScene::Contract => "What should change in Northwind’s retry agreement?",
            DemoScene::Refund => "Reverse the duplicate charge on order #4821.",
            DemoScene::Gallery => "Show me the available UI components.",
            DemoScene::Travel => "Plan five nights in Kyoto.",
        }
    }
    /// Sidebar story titles for the three INC-2048 acts.
    fn act_title(self) -> &'static str {
        match self {
            DemoScene::Analyst => "Triage latency",
            DemoScene::Refund => "Refund #4821",
            DemoScene::Contract => "Vendor SLA",
            _ => "",
        }
    }
    /// 1-based story position for the three acts; `None` for the
    /// developer scenes.
    fn act_step(self) -> Option<usize> {
        match self {
            DemoScene::Analyst => Some(1),
            DemoScene::Refund => Some(2),
            DemoScene::Contract => Some(3),
            _ => None,
        }
    }
    /// Label of this scene's primary save/action button, for the
    /// footer hint.
    fn save_label(self) -> &'static str {
        match self {
            DemoScene::Studio => "Press vinyl",
            DemoScene::Analyst => "Save thresholds",
            DemoScene::Contract => "Sign off review",
            DemoScene::Refund => "Approve $84.50 refund",
            DemoScene::Gallery => "Save gallery picks",
            DemoScene::Travel => "Save preferences",
        }
    }
    /// Host tool names offered while this scene is live (the
    /// `tool-not-found` hint lists these, spec §6.4).
    fn tools(self) -> &'static [&'static str] {
        match self {
            DemoScene::Studio => &[],
            DemoScene::Analyst => &["checkout_metrics"],
            DemoScene::Contract => &["contract_review"],
            DemoScene::Refund => refund_program::REFUND_TOOLS,
            DemoScene::Gallery => &[],
            DemoScene::Travel => &["trip_data"],
        }
    }
    /// Default fixture endpoint path for this scene (loopback demo).
    fn endpoint_path(self) -> &'static str {
        match self {
            DemoScene::Studio => "/studio/sse",
            DemoScene::Analyst => "/analyst/sse",
            DemoScene::Contract => "/contract/sse",
            DemoScene::Refund => "/refund/sse",
            DemoScene::Gallery => "/gallery/sse",
            DemoScene::Travel => "/sse",
        }
    }
}

pub struct State {
    studio: studio::Studio,
    /// Inspection cursor in the incident trace, as a fraction of the displayed interval.
    probe: Option<f32>,
    ui: OpenUiState,
    /// Which bundled program the replay currently streams.
    scene: DemoScene,
    phase: Phase,
    sent: usize,
    /// Replay lead-in: number of words revealed. Zero primes the first
    /// deadline on the next poll; the first word is visible immediately.
    prompt_words: Option<usize>,
    /// Monotonic generation bumped on each prompt reveal so words fade in
    /// fresh on scene switch or replay without remounting once complete.
    prompt_gen: u64,
    next_at: f64,
    edit_at: f64,
    last_event: String,
    mode: Mode,
    transport: Option<TransportHandle>,
    net_gen: u64,
    net_origin: String,
    net_format_label: String,
    net_error: Option<String>,
    net_done: bool,
    /// Staged next document while a network stream connects: chunks
    /// feed this controller first; the visible controller is swapped
    /// atomically only once the staged parse yields a usable tree, so
    /// a failed or partial connect never blanks prior usable UI.
    staged: Option<openui_rune::Controller>,
    net_incomplete: bool,
    /// True when the currently displayed document is still the prior
    /// one (a staged connect failed before adoption); false once a
    /// new (possibly partial) document has been adopted.
    net_prior_retained: bool,
    endpoint: TextEdit,
    /// Source pane visible? Secondary by default (collapsed): the
    /// generated UI is the product; the source opens on demand
    /// (header button or `s`) as technical proof for reviewers.
    source_open: bool,
    /// Docked Source panel size: right-dock width at wide widths,
    /// bottom-dock height at narrow widths. Persisted across scene
    /// switches; the shell clamps the effective size on resize so
    /// the generated app always keeps usable space.
    dock_w: f32,
    dock_h: f32,
    /// Connection disclosure inside the Source inspector expanded?
    /// Collapsed by default so the code viewport keeps its height;
    /// the endpoint text lives in `endpoint` either way, and
    /// expanding swaps a bounded settings view into the code slot.
    conn_open: bool,
    /// Footer problem-detail list expanded (on-demand detail).
    show_problems: bool,
    /// Per-act completion for the case timeline: set when the
    /// user saves thresholds (Act 1), the refund mutation succeeds
    /// (Act 2), or the SLA review is signed off (Act 3).
    act1_done: bool,
    act2_done: bool,
    refund_failed: bool,
    review_copied: Option<bool>,
    act3_done: bool,
    /// Case-outcome snapshots captured at the moment each act
    /// genuinely completes: the saved threshold (ms), the refund
    /// receipt id from the successful mutation result, and the
    /// sign-off reviewer/decision. `None` until that act completes;
    /// reset/replay of the act clears its snapshot so a stale
    /// summary can never outlive the action that produced it.
    case_threshold_ms: Option<f64>,
    case_receipt: Option<String>,
    case_reviewer: Option<String>,
    case_decision: Option<String>,
    /// Last host restart counter (`net_gen`) whose Gallery
    /// generated-pane scroll was reset to the bottom (see
    /// `poll`): Replay/scene-entry re-attaches the streaming
    /// follow predictably instead of inheriting a detached
    /// offset from the previous run.
    pane_scroll_seq: u64,
    /// Whether the Gallery pane is currently following newly
    /// streamed cards. Detached on direct user scroll-up;
    /// re-attached when the user scrolls back to the bottom or
    /// restarts Replay.
    gallery_follow: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The scene's incremental follow-up edit has landed. This is
    /// patch *arrival* only; whether the user has edits of their own
    /// is read from `OpenUiState::edited_fields`, never asserted
    /// from this flag alone.
    edit_applied: bool,
    /// Pending mutation completion: (generation, fetch id, poll-clock
    /// seconds at which the host answers). Mutations are deferred so
    /// `loading` visibly renders; queries answer immediately.
    mutation_due: Option<(u64, u64, f64)>,
}

impl Default for State {
    fn default() -> Self {
        State {
            studio: studio::Studio::default(),
            probe: None,
            ui: OpenUiState::new(),
            scene: DemoScene::default(),
            phase: Phase::Idle,
            sent: 0,
            prompt_words: None,
            prompt_gen: 0,
            next_at: 0.0,
            edit_at: 0.0,
            last_event: String::new(),
            mode: Mode::Replay,
            transport: None,
            net_gen: 0,
            net_origin: String::new(),
            net_format_label: "SSE".to_string(),
            net_error: None,
            net_done: false,
            staged: None,
            net_incomplete: false,
            net_prior_retained: false,
            endpoint: TextEdit::new("http://127.0.0.1:18765/studio/sse"),
            source_open: false,
            dock_w: 340.,
            dock_h: 450.,
            conn_open: false,
            show_problems: false,
            act1_done: false,
            act2_done: false,
            refund_failed: false,
            review_copied: None,
            act3_done: false,
            case_threshold_ms: None,
            case_receipt: None,
            case_reviewer: None,
            case_decision: None,
            pane_scroll_seq: u64::MAX,
            gallery_follow: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
            edit_applied: false,
            mutation_due: None,
        }
    }
}

impl State {
    fn introducing(&self) -> bool {
        self.prompt_words.is_some()
            && matches!(self.phase, Phase::Streaming | Phase::Held)
            && self.mode == Mode::Replay
    }

    fn visible_prompt(&self) -> &'static str {
        let line = self.scene.prompt_line();
        if !self.introducing() {
            return line;
        }
        let words = self.prompt_words.unwrap_or_default().max(1);
        // Slice the original string only at word boundaries, preserving
        // punctuation and Unicode, including curly quotes and apostrophes.
        line.match_indices(char::is_whitespace)
            .nth(words - 1)
            .map_or(line, |(end, _)| &line[..end])
    }

    /// Share the replay clock and its pause/wake behavior. No program
    /// bytes are consumed until the full question has had a reading beat.
    fn advance_prompt(&mut self, now: f64) -> bool {
        let Some(shown) = self.prompt_words else {
            return false;
        };
        let count = self.scene.prompt_line().split_whitespace().count();
        if shown >= count {
            self.prompt_words = None;
            return false;
        }
        self.prompt_words = Some(shown + 1);
        self.next_at = now
            + if shown + 1 == count {
                0.20
            } else {
                (0.72 / (count - 1) as f64).clamp(0.065, 0.125)
            };
        true
    }

    /// The OpenUI source this scene's replay streams.
    fn source(&self) -> &'static str {
        self.scene.program()
    }
    fn edit_patch(&self) -> &'static str {
        self.scene.edit_patch()
    }
}

impl HostState for State {
    fn openui(&mut self) -> &mut OpenUiState {
        &mut self.ui
    }
    fn openui_ref(&self) -> &OpenUiState {
        &self.ui
    }
}

fn next_boundary(source: &str, from: usize) -> usize {
    let mut end = (from + 36).min(source.len());
    while end < source.len() && !source.is_char_boundary(end) {
        end += 1;
    }
    end
}

/// How long a mutation stays visibly `loading` before the simulated
/// host answers (seconds on the poll clock). Long enough to read the
/// loading state, short enough not to annoy.
const MUTATION_DELAY_S: f64 = 1.4;

fn tool_names(state: &State) -> Vec<String> {
    state.scene.tools().iter().map(|t| t.to_string()).collect()
}

/// Answer every *query* fetch now (deterministic, keyless); mutations
/// are deferred — `resolve_pending` stops at the first mutation and
/// leaves it pending, so its `loading` state renders until
/// [`complete_due_mutation`] answers it after [`MUTATION_DELAY_S`].
/// Unknown tools complete as `NotFound` with this scene's tool list
/// as the spec §8.3 hint.
fn resolve(state: &mut State) {
    let available = tool_names(state);
    state.ui.controller.resolve_pending(&available, &mut |fx| {
        let openui_lang::runtime::Effect::Fetch {
            tool,
            args,
            mutation,
            ..
        } = fx
        else {
            return None;
        };
        if *mutation {
            return None; // deferred: visible loading, answered later
        }
        let answer = program::trip_tool(tool, args)
            .or_else(|| analyst_program::analyst_tool(tool, args))
            .or_else(|| contract_program::contract_tool(tool, args));
        Some(match answer {
            Some(v) => openui_rune::FetchOutcome::Value(v),
            None => openui_rune::FetchOutcome::NotFound,
        })
    });
    state.ui.sync_edits();
    drain_host_events(state);
}

/// Host side of a deferred mutation: arm the completion deadline the
/// first time a mutation fetch is pending, then answer it when due.
/// Generation-fenced through `complete_fetch`: a scene switch or
/// restart in between makes the completion stale and it is refused.
fn complete_due_mutation(state: &mut State, t: f64) -> bool {
    use openui_lang::runtime::Effect;
    let pending_mutation = state
        .ui
        .controller
        .pending_fetches()
        .iter()
        .find_map(|fx| match fx {
            Effect::Fetch {
                id,
                mutation: true,
                args,
                ..
            } => Some((*id, args.clone())),
            _ => None,
        });
    let Some((id, args)) = pending_mutation else {
        state.mutation_due = None;
        return false;
    };
    let generation = state.ui.controller.generation();
    match state.mutation_due {
        Some((dgen, due_id, at)) if dgen == generation && due_id == id => {
            if t < at {
                return false;
            }
        }
        _ => {
            state.mutation_due = Some((generation, id, t + MUTATION_DELAY_S));
            return false;
        }
    }
    state.mutation_due = None;
    let outcome = match refund_program::refund_tool(&args) {
        Ok(v) => openui_rune::FetchOutcome::Value(v),
        Err(msg) => openui_rune::FetchOutcome::Failed(msg),
    };
    let succeeded = matches!(outcome, openui_rune::FetchOutcome::Value(_));
    // The case summary may only ever show a receipt the gateway
    // actually returned: read it out of the successful result
    // before the outcome moves into the controller, and clear any
    // earlier snapshot on failure so a timeout never leaves a
    // stale receipt looking current.
    let receipt = match &outcome {
        openui_rune::FetchOutcome::Value(openui_lang::Value::Map(m)) => match m.get("receipt") {
            Some(openui_lang::Value::Str(r)) if !r.is_empty() => Some(r.clone()),
            _ => None,
        },
        _ => None,
    };
    let available = tool_names(state);
    let now_ms = (t * 1000.0) as u64;
    let done = state
        .ui
        .controller
        .complete_fetch(generation, id, outcome, &available, now_ms);
    if done {
        if state.scene == DemoScene::Refund {
            state.act2_done = succeeded;
            state.refund_failed = !succeeded;
            state.case_receipt = if succeeded { receipt } else { None };
        }
        state.ui.sync_edits();
        drain_host_events(state);
    }
    done
}

/// Map an `@ToAssistant` message to a story action: completion
/// flags for the three acts' primary actions, and scene handoffs
/// for the in-UI "next act" buttons. Returns the scene to switch
/// to, if the message is a handoff.
fn story_action(state: &mut State, message: &str) -> Option<DemoScene> {
    match message {
        "Save checkout alert thresholds" => {
            state.act1_done = true;
            // Snapshot the threshold the user actually saved, so
            // the closing summary quotes their value, not a default.
            if let openui_lang::Value::List(v) = state.ui.controller.state_value("$threshold")
                && let Some(openui_lang::Value::Num(ms)) = v.first()
            {
                state.case_threshold_ms = Some(*ms);
            }
            None
        }
        "Refund approved for order #4821" => {
            // The press reaches the host before the simulated
            // gateway answers; the receipt snapshot (and therefore
            // the case summary) only lands on genuine success in
            // `complete_due_mutation`.
            state.act2_done = true;
            None
        }
        "Sign off contract review" => {
            state.act3_done = true;
            // Snapshot the actual reviewer/decision being signed
            // off; the summary must not assume "request changes".
            if let openui_lang::Value::Str(name) = state.ui.controller.state_value("$reviewer") {
                state.case_reviewer = Some(name);
            }
            if let openui_lang::Value::Str(d) = state.ui.controller.state_value("$decision") {
                state.case_decision = Some(d);
            }
            None
        }
        "Inspect impacted order #4821" => Some(DemoScene::Refund),
        "Review Northwind Payments SLA" => Some(DemoScene::Contract),
        "Open component gallery" => Some(DemoScene::Gallery),
        _ => None,
    }
}

/// Surface queued host events (button actions, `@OpenUrl`, clicked
/// Markdown links) in the footer line. Runs every poll, not only at
/// stream end, so a link click after the replay completes is shown
/// immediately. The demo never opens URLs itself: an allowlisted
/// click is reported, not navigated to. Returns true when a new
/// event line was set.
fn drain_host_events(state: &mut State) -> bool {
    let events = state.ui.controller.drain_events();
    if events.is_empty() {
        return false;
    }
    let mut handoff: Option<DemoScene> = None;
    for e in events {
        // Story handoffs/completions ride standard ToAssistant
        // messages; intercept before surfacing the event line.
        if let openui_rune::HostEvent::ToAssistant { message, .. } = &e
            && let Some(scene) = story_action(state, message)
        {
            handoff = Some(scene);
        }
        state.last_event = match e {
            openui_rune::HostEvent::ToAssistant { message, .. } => {
                format!("Host event: {message}")
            }
            openui_rune::HostEvent::OpenUrlAllowed { url } => {
                format!("Host event: link allowed by host policy (not auto-opened): {url}")
            }
            openui_rune::HostEvent::OpenUrlBlocked { url } => {
                format!("Blocked open_url / link (host not allowlisted, not opened): {url}")
            }
            openui_rune::HostEvent::Custom { name, .. } => format!("Host event: {name}"),
        };
    }
    if let Some(scene) = handoff
        && state.scene != scene
    {
        // Switch & stream the next act; restart clears the event
        // line, so restore it after the switch.
        let line = state.last_event.clone();
        switch_scene(state, scene);
        state.last_event = line;
    }
    true
}

/// Scrub the local replay timeline to `target` bytes (clamped to
/// a UTF-8 boundary at or before the target). This is the one seek
/// path for every bundled scene; live HTTP/SSE is not seekable.
///
/// Backward: the controller source is replaced with the prefix, so
/// later statements (and a landed follow-up patch) leave the tree
/// while retained dirty bindings survive in the edit state and
/// rebind on the way forward. Timeline-derived outcomes of the
/// current act are revoked with the future they came from, and any
/// pending mutation is fenced off so its result can never land as a
/// stale success. Forward: chunks push through the normal path and
/// deterministic queries re-resolve; mutations are never replayed
/// (they only ever come from user actions, which scrubbing does
/// not dispatch). Landing exactly at the end applies the follow-up
/// patch immediately, so end-of-timeline is the finished replay,
/// never a stranded EditPending. Every seek pauses (Held), except
/// at the end (Done).
fn seek_to(state: &mut State, target: usize) {
    if state.mode != Mode::Replay {
        return;
    }
    state.prompt_words = None;
    // Fence pending mutations first: a scrub abandons the timeline
    // position the user action was taken at, so its result must
    // never land afterwards as a stale success (and the deferred
    // machinery must not re-arm it). Completing them as failed
    // removes the pending fetch and stops the waiting plan; the
    // user can press again from the new position.
    {
        use openui_lang::runtime::Effect;
        let generation = state.ui.controller.generation();
        let available = tool_names(state);
        let pending: Vec<u64> = state
            .ui
            .controller
            .pending_fetches()
            .iter()
            .filter_map(|fx| match fx {
                Effect::Fetch {
                    id, mutation: true, ..
                } => Some(*id),
                _ => None,
            })
            .collect();
        for id in pending {
            state.ui.controller.complete_fetch(
                generation,
                id,
                openui_rune::FetchOutcome::Failed(
                    "Timeline scrubbed before the gateway answered".into(),
                ),
                &available,
                0,
            );
        }
        state.mutation_due = None;
    }
    let total = state.source().len();
    let target = state.source().floor_char_boundary(target.min(total));
    if target < state.sent {
        state.mutation_due = None;
        state.edit_applied = false;
        state.review_copied = None;
        match state.scene {
            DemoScene::Analyst => {
                state.act1_done = false;
                state.case_threshold_ms = None;
            }
            DemoScene::Refund => {
                state.act2_done = false;
                state.case_receipt = None;
                state.refund_failed = false;
            }
            DemoScene::Contract => {
                state.act3_done = false;
                state.case_reviewer = None;
                state.case_decision = None;
            }
            _ => {}
        }
        state
            .ui
            .controller
            .set_source(&state.source()[..target], target == total);
        state.ui.sync_edits();
        state.sent = target;
    } else if target > state.sent {
        state.mutation_due = None;
        push_up_to(state, target);
        // Answer deterministic queries for statements that just
        // arrived (resolve stops at mutations and never answers
        // them, and never dispatches user actions).
        resolve(state);
    }
    if target >= total {
        if !state.edit_applied {
            let patch = state.edit_patch();
            if !patch.is_empty() {
                state.ui.controller.apply_edit(patch);
                state.ui.sync_edits();
                state.edit_applied = true;
            }
        }
        state.phase = Phase::Done;
    } else {
        state.phase = Phase::Held;
    }
    state.next_at = 0.;
}

/// Push everything up to `target` bytes (as one chunk), for scenes/tests.
fn push_up_to(state: &mut State, target: usize) {
    let source = state.source();
    let target = source.floor_char_boundary(target.min(source.len()));
    if target <= state.sent {
        return;
    }
    state.prompt_words = None;
    let last = target >= source.len();
    let chunk = &source[state.sent..target];
    state.ui.controller.push_chunk(chunk, last);
    state.sent = target;
    state.ui.sync_edits();
    if last {
        resolve(state);
    }
}

/// The showcases add native leaves.
/// Preserve the host policy for both replay and network replacements.
fn scene_controller(scene: DemoScene, policy: Policy) -> Controller {
    let mut c = match scene {
        DemoScene::Studio => studio::controller(),
        DemoScene::Analyst | DemoScene::Refund | DemoScene::Contract => desk::controller(),
        DemoScene::Travel => journal::controller(),
        DemoScene::Gallery => {
            let mut c = Controller::new();
            c.register_image(
                "asset:kyoto/lanterns",
                include_bytes!("../../../assets/kyoto/lanterns.jpg"),
            );
            c.register_image(
                "asset:kyoto/bamboo",
                include_bytes!("../../../assets/kyoto/bamboo.jpg"),
            );
            c
        }
    };
    *c.policy_mut() = policy;
    c
}

fn restart(state: &mut State) {
    if let Some(h) = state.transport.take() {
        h.cancel();
    }
    state.studio.cancel_copy();
    state.net_gen += 1;
    state.mode = Mode::Replay;
    state.net_error = None;
    state.net_done = false;
    state.staged = None;
    state.net_incomplete = false;
    state.net_prior_retained = false;
    // Host policy (image allowlists/opt-ins) survives document
    // restarts: it is host configuration, not document state.
    let policy = state.ui.controller.policy().clone();
    state.ui = OpenUiState {
        controller: scene_controller(state.scene, policy),
        ..OpenUiState::new()
    };
    state.sent = 0;
    state.prompt_words = Some(0);
    state.prompt_gen = state.prompt_gen.wrapping_add(1);
    state.phase = Phase::Streaming;
    state.next_at = 0.0;
    state.last_event = String::new();
    state.mutation_due = None;
    state.edit_applied = false;
    state.probe = None;
    state.review_copied = None;
    state.refund_failed = false;
    // Replay opens a fresh document, not a second copy of the previous
    // receipt or signature. Keep the other steps checked on handoff,
    // and revoke the restarted act's case snapshot with its flag so
    // the closing summary can never show a value from a document
    // that replay has already discarded.
    match state.scene {
        DemoScene::Analyst => {
            state.act1_done = false;
            state.case_threshold_ms = None;
        }
        DemoScene::Refund => {
            state.act2_done = false;
            state.case_receipt = None;
        }
        DemoScene::Contract => {
            state.act3_done = false;
            state.case_reviewer = None;
            state.case_decision = None;
        }
        _ => {}
    }
}

/// Switch the bundled demo program (navigation or keys 0–5):
/// the current document is discarded (drafts are per-scene) and the
/// new program starts with its prompt, keyless as always.
fn switch_scene(state: &mut State, scene: DemoScene) {
    let default_endpoint = |sc: DemoScene| format!("http://127.0.0.1:18765{}", sc.endpoint_path());
    if state.endpoint.text == default_endpoint(state.scene) {
        state.endpoint = TextEdit::new(default_endpoint(scene));
        state.net_format_label = "SSE".into();
    }
    state.scene = scene;
    restart(state);
}

/// Host-selected stream endpoint format: explicit env override wins,
/// else a `/raw` path selects raw and everything else SSE.
fn endpoint_format(url: &str) -> StreamFormat {
    match std::env::var("OPENUI_STREAM_FORMAT").as_deref() {
        Ok("raw") => StreamFormat::Raw,
        Ok("sse") => StreamFormat::Sse,
        _ => {
            if url.contains("/raw") {
                StreamFormat::Raw
            } else {
                StreamFormat::Sse
            }
        }
    }
}

/// Start (or restart) a network stream from the endpoint field. The
/// previous document stays visible until the first bytes of the new
/// response arrive (pending restart), so a failed connect never blanks
/// usable UI. Any credential comes from the host's local environment
/// (`OPENUI_STREAM_AUTH`) and is never displayed.
fn connect(state: &mut State) {
    state.prompt_words = None;
    if let Some(h) = state.transport.take() {
        h.cancel();
    }
    state.studio.cancel_copy();
    state.net_gen += 1;
    let url = state.endpoint.text.trim().to_string();
    let format = endpoint_format(&url);
    state.net_format_label = match format {
        StreamFormat::Raw => "raw".to_string(),
        StreamFormat::Sse => "SSE".to_string(),
    };
    state.net_origin = StreamConfig::origin_of(&url).unwrap_or_else(|| "invalid URL".to_string());
    let mut cfg = StreamConfig::new(url, format);
    if let Ok(auth) = std::env::var("OPENUI_STREAM_AUTH")
        && !auth.is_empty()
    {
        cfg.authorization = Some(auth);
    }
    let staged = scene_controller(state.scene, state.ui.controller.policy().clone());
    state.staged = Some(staged);
    state.transport = Some(start_stream(cfg, state.net_gen));
    state.mode = Mode::Network;
    state.net_error = None;
    state.net_done = false;
    state.net_incomplete = false;
    state.net_prior_retained = true;
}

fn stop_network(state: &mut State) {
    if let Some(h) = state.transport.take() {
        h.cancel();
    }
    state.studio.cancel_copy();
    state.net_gen += 1;
    state.staged = None;
    state.net_error = Some("cancelled by user".to_string());
    state.net_done = false;
}

/// Transfer canonical user values from the old controller into its
/// replacement, for every field the user has edited and whose
/// identity (binding, or form+name+component) still exists in the new
/// document. Values move as typed `Value`s (select strings, switch
/// lists, slider numbers, date maps, table rows), never as stringified
/// drafts, and nothing emits host actions. Pristine fields are left
/// to follow the new document. Must run BEFORE sync/queries so
/// dependent UI and submissions agree with the visible drafts.
fn transplant_user_values(
    old: &openui_rune::Controller,
    new: &mut openui_rune::Controller,
    edited: &std::collections::HashSet<String>,
) {
    let new_instances = new.field_instances();
    let mut done_binds = std::collections::HashSet::new();
    for inst in old.field_instances() {
        if !edited.contains(&inst.draft_key) {
            continue;
        }
        if let Some(bind) = &inst.bind {
            if done_binds.insert(bind.clone())
                && new_instances
                    .iter()
                    .any(|n| n.bind.as_deref() == Some(bind.as_str()))
            {
                new.write(bind, old.state_value(bind));
            }
        } else if new_instances.iter().any(|n| {
            n.form == inst.form
                && n.name == inst.name
                && n.component == inst.component
                && n.bind.is_none()
        }) {
            new.set_field(
                inst.form.as_deref(),
                &inst.component,
                &inst.name,
                old.field_value(inst.form.as_deref(), &inst.name),
            );
        }
    }
}

/// Whether a controller may replace the visible document: it has a
/// usable tree, or it finished cleanly with an intentional empty
/// (null/rootless) document. Incomplete/malformed no-root parses are
/// never acceptable adoption targets.
fn adoption_acceptable(c: &openui_rune::Controller, finished: bool) -> bool {
    // Clean-empty is parser-derived (`finished_clean_empty`): the
    // tolerant parser drops malformed statements silently, so
    // `!parse_incomplete` alone would accept `root = @@@` as an
    // intentional empty document and wipe the prior UI.
    c.tree().is_some() || (finished && c.finished_clean_empty())
}

/// Swap the staged controller into view if it has produced a usable
/// tree. Returns true when adoption happened.
fn adopt_staged(state: &mut State) -> bool {
    let ready = state.staged.as_ref().is_some_and(|c| c.tree().is_some());
    if ready {
        let mut staged = state.staged.take().expect("staged present");
        transplant_user_values(&state.ui.controller, &mut staged, &state.ui.edited_fields);
        state.ui.controller = staged;
        state.net_incomplete = false;
        state.net_prior_retained = false;
        true
    } else {
        false
    }
}

/// Feed one text segment: into the staged controller while a new
/// document is connecting (adopting atomically at the first usable
/// tree), otherwise straight into the visible controller. Consecutive
/// transport Text events are coalesced by the caller into one segment
/// per poll, so parse/eval work on the UI thread is bounded to one
/// push per frame-batch (network/UTF-8 assembly stays off-thread).
fn feed_text(state: &mut State, text: &str) {
    let mut live = state.staged.is_none();
    if let Some(staged) = &mut state.staged {
        staged.push_chunk(text, false);
    } else {
        state.ui.controller.push_chunk(text, false);
    }
    if state.staged.is_some() && adopt_staged(state) {
        live = true;
    }
    if live {
        state.ui.sync_edits();
        resolve(state);
    }
}

fn feed_edit(state: &mut State, patch: &str) {
    let mut live = state.staged.is_none();
    if let Some(staged) = &mut state.staged {
        staged.apply_edit(patch);
    } else {
        state.ui.controller.apply_edit(patch);
    }
    if state.staged.is_some() && adopt_staged(state) {
        live = true;
    }
    if live {
        state.ui.sync_edits();
        resolve(state);
    }
}

/// Finish the current document at a clean transport end (raw EOF or
/// SSE `done`): the controller is marked finished, deferred host
/// queries resolve, and dirty drafts/caret survive via sync. If the
/// staged document never became usable, the prior UI is retained and
/// the end is reported as an error, never as accepted source. A
/// finished-but-incomplete adopted document sets `net_incomplete`.
fn finish_document(state: &mut State) {
    if let Some(mut staged) = state.staged.take() {
        staged.push_chunk("", true);
        if adoption_acceptable(&staged, true) {
            state.net_incomplete = staged.parse_incomplete();
            transplant_user_values(&state.ui.controller, &mut staged, &state.ui.edited_fields);
            state.ui.controller = staged;
            state.net_prior_retained = false;
        } else {
            state.net_incomplete = true;
            state.net_prior_retained = true;
            state.net_error = Some(
                "stream ended before a usable document arrived — previous UI retained".to_string(),
            );
            return;
        }
    } else {
        if !state.ui.controller.finished() {
            state.ui.controller.push_chunk("", true);
        }
        state.net_incomplete = state.ui.controller.parse_incomplete();
    }
    state.ui.sync_edits();
    resolve(state);
}

/// Adopt a complete final document (network `final` event or a model
/// re-send): subject to the adoption policy, user-edited values are
/// transplanted into it so typing/sliders/checkboxes survive.
fn apply_final(state: &mut State, t: &str) {
    let mut fresh = scene_controller(state.scene, state.ui.controller.policy().clone());
    fresh.set_source(t, true);
    state.staged = None;
    if adoption_acceptable(&fresh, true) {
        transplant_user_values(&state.ui.controller, &mut fresh, &state.ui.edited_fields);
        state.net_incomplete = fresh.parse_incomplete();
        state.ui.controller = fresh;
        state.net_prior_retained = false;
        state.ui.sync_edits();
        resolve(state);
    } else {
        state.net_incomplete = true;
        state.net_prior_retained = true;
        state.net_error =
            Some("final document was malformed or incomplete — previous UI retained".to_string());
    }
}

/// Drain transport events into the controller. Returns true when UI
/// state changed. Generation fencing lives in the handle: after a
/// restart/stop, stale events are dropped by generation mismatch.
fn pump_network(state: &mut State) -> bool {
    let Some(handle) = state.transport.as_mut() else {
        return false;
    };
    let events = handle.poll();
    if events.is_empty() {
        return false;
    }
    let mut changed = false;
    let mut terminal = false;
    let mut text_buf = String::new();
    for ev in events {
        match ev {
            TransportEvent::Text(t) => {
                text_buf.push_str(&t);
                changed = true;
            }
            TransportEvent::Edit(patch) => {
                if !text_buf.is_empty() {
                    feed_text(state, &text_buf);
                    text_buf.clear();
                }
                feed_edit(state, &patch);
                changed = true;
            }
            TransportEvent::Final(t) => {
                // A final document supersedes everything staged or
                // buffered — subject to the same adoption policy as
                // staged streams: usable tree, or clean intentional
                // empty. A malformed/incomplete final never replaces
                // the visible document; the prior UI is retained and
                // the rejection is reported. Accepted finals adopt
                // atomically, fully finished, with user values
                // transplanted before sync/queries.
                text_buf.clear();
                apply_final(state, &t);
                state.net_done = true;
                terminal = true;
                changed = true;
            }
            TransportEvent::Done => {
                if !text_buf.is_empty() {
                    feed_text(state, &text_buf);
                    text_buf.clear();
                }
                finish_document(state);
                state.net_done = true;
                terminal = true;
                changed = true;
            }
            TransportEvent::Failed(m) => {
                text_buf.clear();
                // Discard an unadopted staged document: the prior UI
                // (and typed drafts in it) stay exactly as they were.
                // An adopted partial doc stays visible and usable;
                // the error line reports the truncation honestly.
                let discarded = state.staged.take().is_some();
                state.net_prior_retained = discarded;
                if !discarded && !state.ui.controller.finished() {
                    state.net_incomplete = true;
                }
                state.net_error = Some(m);
                terminal = true;
                changed = true;
            }
        }
    }
    if !text_buf.is_empty() {
        feed_text(state, &text_buf);
    }
    if terminal {
        state.transport = None;
    }
    changed
}

/// Cadence at which a live network transport / image fetch is drained.
/// The transport and asset workers are plain threads with no waker, so
/// the host asks the shell for a poll while any of them is live.
const LIVE_POLL: std::time::Duration = std::time::Duration::from_millis(30);

/// Floor for every scheduled wake: a zero or near-zero `wake_after`
/// turns the shell loop at display rate for no benefit (each turn is a
/// poll, a commit check and, uncovered, a redraw request). Deadlines
/// closer than this simply fire at this cadence instead.
const MIN_WAKE: std::time::Duration = LIVE_POLL;

/// How long until `poll` next has work to do, or `None` when the app is
/// fully at rest (the shell may then sleep indefinitely). Rune only runs
/// `poll` on frames, and an idle window produces no frames, so every
/// timer-driven state change MUST be backed by a `Tx::wake_after` —
/// but at rest (`Done`/`Idle`/`Held`, nothing loading) nothing is
/// scheduled: a paused or finished app must cost 0% CPU, not a
/// perpetual timer.
fn next_poll_in(state: &State, t: f64) -> Option<std::time::Duration> {
    let until = |at: f64| std::time::Duration::from_secs_f64((at - t).max(0.0));
    let mut wake: Option<std::time::Duration> = None;
    let mut want = |d: std::time::Duration| {
        let d = d.max(MIN_WAKE);
        wake = Some(wake.map_or(d, |w| w.min(d)));
    };
    // Paused means paused: no asset polling either (fetches still land
    // on the next frame from input or resume).
    if state.phase != Phase::Held && state.ui.controller.assets_loading() {
        want(LIVE_POLL);
    }
    // A deferred mutation completion is timer work like any other:
    // wake at its deadline even when the replay itself is at rest.
    if let Some((_, _, at)) = state.mutation_due {
        want(until(at));
    }
    if state.mode == Mode::Network {
        if state.transport.is_some() {
            want(LIVE_POLL);
        }
    } else {
        match state.phase {
            Phase::Streaming => want(until(state.next_at)),
            Phase::EditPending(at) => want(until(at)),
            _ => {}
        }
    }
    wake
}

/// Native, keyboard-first control over the arriving stream: pause the
/// replay mid-flight (the half-built native UI stays fully interactive),
/// resume it, or step it one chunk at a time. Returns true if handled.
fn toggle_pause(state: &mut State) -> bool {
    if state.mode != Mode::Replay || state.sent >= state.source().len() {
        return false;
    }
    match state.phase {
        Phase::Streaming => state.phase = Phase::Held,
        Phase::Held => {
            state.phase = Phase::Streaming;
            state.next_at = 0.0;
        }
        _ => return false,
    }
    true
}

fn step_once(state: &mut State) -> bool {
    if state.mode != Mode::Replay
        || state.phase != Phase::Held
        || state.sent >= state.source().len()
    {
        return false;
    }
    let end = next_boundary(state.source(), state.sent);
    push_up_to(state, end);
    if state.sent >= state.source().len() {
        // Stepped onto the final chunk: hand over to the timed path so
        // the pending model edit is scheduled instead of stranding
        // the replay in Held at 100%.
        state.phase = Phase::Streaming;
        state.next_at = 0.0;
    }
    true
}

/// Keyboard-first stream control, all mid-stream safe: `Space`
/// pause/resume, `→` step one chunk, `0`–`5` switch scene (Side A / Act 1 Analyst /
/// Act 2 Refund / Act 3 Contract / Travel / Gallery, restarting that program's
/// keyless replay), `s` toggles the source pane, `r` restart the
/// current replay. App-level keys only arrive here when no focused
/// control consumed them (a focused text field eats printable keys
/// first — see `space_types_in_focused_field_and_only_pauses_when_unfocused`),
/// so scene keys can never corrupt typed drafts.
fn on_key(state: &mut State, ev: &rune::KeyEvent, _tx: &mut Tx) -> bool {
    if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt {
        return false;
    }
    match &ev.key {
        rune::Key::Text(t) if t == " " => toggle_pause(state),
        rune::Key::Right => step_once(state),
        rune::Key::Left if state.source_open && state.mode == Mode::Replay => {
            let total = state.source().len();
            seek_to(state, state.sent.saturating_sub((total / 20).max(1)));
            true
        }
        rune::Key::Home if state.source_open && state.mode == Mode::Replay => {
            seek_to(state, 0);
            true
        }
        rune::Key::End if state.source_open && state.mode == Mode::Replay => {
            seek_to(state, state.source().len());
            true
        }
        rune::Key::Text(t) if t == "0" => {
            switch_scene(state, DemoScene::Studio);
            true
        }
        rune::Key::Text(t) if t == "1" => {
            switch_scene(state, DemoScene::Analyst);
            true
        }
        rune::Key::Text(t) if t == "2" => {
            switch_scene(state, DemoScene::Refund);
            true
        }
        rune::Key::Text(t) if t == "3" => {
            switch_scene(state, DemoScene::Contract);
            true
        }
        rune::Key::Text(t) if t == "4" => {
            switch_scene(state, DemoScene::Travel);
            true
        }
        rune::Key::Text(t) if t == "5" => {
            switch_scene(state, DemoScene::Gallery);
            true
        }
        rune::Key::Text(t) if t == "s" || t == "S" => {
            state.source_open = !state.source_open;
            true
        }
        rune::Key::Text(t) if (t == "r" || t == "R") && state.mode == Mode::Replay => {
            restart(state);
            true
        }
        _ => false,
    }
}

fn poll(state: &mut State, t: f64, tx: &mut Tx) -> bool {
    // Both halves always run: short-circuiting the drain behind a
    // true poll_step (e.g. an image landing on the very frame a link
    // was clicked) could strand a host event in the queue with no
    // further frame scheduled to drain it at steady state.
    let current = state.scene;
    let mutated = complete_due_mutation(state, t);
    let stepped = poll_step(state, t);
    let drained = drain_host_events(state) || mutated;
    // Poll commits have no input event, so Rune normally snaps even
    // explicitly authored transitions. Opt in only on document work:
    // replay, HTTP/SSE, patches, asset arrivals, tool results and handoffs.
    // The display clock takes it from here. No extra polls or input delay.
    if stepped || mutated || current != state.scene {
        tx.animated();
    }
    let copied = state.studio.poll_copy(state.net_gen, tx);
    // The local Reset action clears its saved state without emitting
    // another @ToAssistant. Don't leave a stale check on the case route:
    // revoking the act also revokes its case snapshot.
    let reset = state.scene == DemoScene::Analyst
        && state.mode == Mode::Replay
        && state.act1_done
        && matches!(
            state.ui.controller.state_value("$analystSaved"),
            openui_lang::Value::Bool(false)
        );
    if reset {
        state.act1_done = false;
        state.case_threshold_ms = None;
    }
    // Gallery Replay/scene-entry is a fresh stream: put its pane
    // back at the bottom (instant; a stick_bottom viewport that
    // lands at its end follows again) so the follow state never
    // leaks from a detached offset in the previous run. Other
    // scenes keep their existing scroll behavior.
    if state.scene == DemoScene::Gallery && !state.introducing() {
        if state.pane_scroll_seq != state.net_gen {
            state.pane_scroll_seq = state.net_gen;
            state
                .gallery_follow
                .store(true, std::sync::atomic::Ordering::Relaxed);
            tx.scroll_to_bottom_instant("generated-pane");
        } else if (stepped || drained)
            && state
                .gallery_follow
                .load(std::sync::atomic::Ordering::Relaxed)
        {
            tx.scroll_to_bottom("generated-pane");
        }
    }
    // Same revocation for a contract Reset after sign-off.
    let unsigned = state.scene == DemoScene::Contract
        && state.mode == Mode::Replay
        && state.act3_done
        && matches!(
            state.ui.controller.state_value("$contractSigned"),
            openui_lang::Value::Bool(false)
        );
    if unsigned {
        state.act3_done = false;
        state.case_reviewer = None;
        state.case_decision = None;
    }
    let changed = stepped || drained || copied || reset || unsigned;
    if let Some(d) = next_poll_in(state, t) {
        tx.wake_after(d);
    }
    changed
}

fn poll_step(state: &mut State, t: f64) -> bool {
    // Drain finished image fetches every frame (non-blocking); a
    // completed image must invalidate the window even when no stream
    // events arrive.
    let assets_changed = state.ui.controller.pump_assets();
    if state.mode == Mode::Network {
        return pump_network(state) || assets_changed;
    }
    match state.phase {
        Phase::Streaming => {
            if t < state.next_at {
                return assets_changed;
            }
            if state.advance_prompt(t) {
                return true;
            }
            // Give the album fields time to be used while the controls
            // below them are still arriving. Other demos keep their cadence.
            state.next_at = t + if state.scene == DemoScene::Studio && state.sent > 240 {
                0.13
            } else {
                0.05
            };
            let end = next_boundary(state.source(), state.sent);
            push_up_to(state, end);
            if state.sent >= state.source().len() {
                state.phase = Phase::EditPending(t + 2.5);
                state.edit_at = t + 2.5;
            }
            true
        }
        Phase::EditPending(at) => {
            if t < at {
                return assets_changed;
            }
            state.ui.controller.apply_edit(state.edit_patch());
            state.ui.sync_edits();
            state.edit_applied = true;
            state.phase = Phase::Done;
            true
        }
        _ => assets_changed,
    }
}

fn status_line(state: &State) -> String {
    if state.mode == Mode::Network {
        if let Some(err) = &state.net_error {
            return format!("Network stream failed: {err} \u{b7} press Connect to retry");
        }
        // Live transport has no known total: report actual
        // received bytes, never an invented percent or seek.
        let received = state.ui.controller.source().len();
        if state.transport.is_some() {
            return format!(
                "Live HTTP {} stream from {} \u{b7} {received} bytes received \u{b7} try typing in the form now",
                state.net_format_label, state.net_origin
            );
        }
        if state.net_done && state.net_incomplete {
            return format!(
                "Stream from {} ended mid-document \u{b7} last usable source retained",
                state.net_origin
            );
        }
        if state.net_done {
            return format!(
                "Stream complete from {} \u{b7} {received} bytes received \u{b7} try the form",
                state.net_origin
            );
        }
        return "Network mode \u{b7} press Connect".to_string();
    }
    // Compact state only — position lives in the scrubber, and no
    // textual percent is printed anywhere.
    match state.phase {
        Phase::Idle => "Ready".to_string(),
        Phase::Held if state.sent < state.source().len() => "Paused".to_string(),
        Phase::Streaming | Phase::Held => "Playing".to_string(),
        Phase::EditPending(_) => "Streamed \u{b7} follow-up edit landing".to_string(),
        Phase::Done => "Done".to_string(),
    }
}

fn net_row(state: &State, kit: &Kit, dark: bool) -> El {
    let active = state.transport.is_some();
    let (label, variant) = if active {
        ("Stop", ButtonVariant::Danger)
    } else {
        ("Connect", ButtonVariant::Neutral)
    };
    let btn = Button::new(label)
        .variant(variant)
        .control_size(ControlSize::Regular)
        .on_press(|s: &mut State, _tx: &mut Tx| {
            if s.transport.is_some() {
                stop_network(s);
            } else {
                connect(s);
            }
            s.mode = Mode::Network;
        })
        .build(kit)
        .key("net-toggle");
    let theme = tok::theme(dark);
    let input = text_input(&state.endpoint, type_::BODY)
        .key("endpoint-input")
        .label("Stream endpoint URL")
        .role("textbox")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(36.0)
        .py(9.)
        .px(10.0)
        .fill(theme.control_off)
        .color(theme.text)
        .on_edit(|s: &mut State| &mut s.endpoint);
    // Stacked for the inspector's narrow widths: a horizontal row
    // let the endpoint text run under the format label and button.
    col().key("net-row").w_full().gap(6.0).child(input).child(
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                text(state.net_format_label.clone())
                    .font(type_::LABEL)
                    .color(tok::theme(dark).text_secondary),
            )
            .child(el().grow(1.0))
            .child(btn),
    )
}

fn problem_detail(state: &State) -> String {
    let reportable = state.ui.controller.reportable_problems();
    if reportable.is_empty() {
        "No reportable problems. (Expected mid-stream states \u{2014} unresolved forward references and a not-yet-arrived entry \u{2014} are withheld per spec \u{a7}2.3/\u{a7}8.2; genuine errors still surface here.)".to_string()
    } else {
        reportable
            .iter()
            .map(|p| {
                format!(
                    "[{:?}/{}{}] {}{}",
                    p.source,
                    p.code,
                    p.statement_id.as_deref().unwrap_or("-"),
                    p.message,
                    p.hint
                        .as_ref()
                        .map(|h| format!(" \u{2014} hint: {h}"))
                        .unwrap_or_default()
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// The one application shell every destination shares: the polished
/// Rune header (identical brand, height, navigation order and
/// Source position at any given window size), the scene body, the
/// compact disclosure strip, and — when Source is open — the docked
/// developer panel outside the app's own scroll. Wide windows dock
/// Source at the right edge full-height; narrow windows dock it at
/// the bottom with a bounded height. Scenes supply only their body
/// (generated app, task guidance, scene-local navigation).
fn view(state: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let (win_w, win_h) = cx.window_size();
    let accent = match state.scene {
        DemoScene::Studio => studio::accent(state),
        scene if scene.act_step().is_some() => desk::accent(scene),
        _ => tok::accent(0, dark),
    };
    let pal = showcase::skin(accent);
    let wide_dock = state.source_open && win_w >= 1000.;
    let dock_w = state.dock_w.clamp(280., (win_w - 380.).max(280.));
    let dock_h = state.dock_h.clamp(340., (win_h * 0.62).max(340.));
    let body_w = if wide_dock {
        (win_w - dock_w - 10.).max(280.)
    } else {
        win_w
    };
    let (body, layer, _hint) = if state.scene == DemoScene::Studio {
        studio::body(state, body_w, win_h)
    } else if state.scene.act_step().is_some() {
        desk::body(state, body_w, win_h)
    } else {
        generic_body(state, body_w, dark)
    };
    let assembly = if wide_dock {
        row()
            .key("shell-body")
            .w_full()
            .grow(1.)
            .shrink()
            .min_w(0.)
            .min_h(0.)
            .child(body)
            .child(showcase::dock_splitter(true, &pal))
            .child(showcase::inspector(state, dock_w, 0., &pal, accent))
    } else if state.source_open {
        col()
            .key("shell-body")
            .w_full()
            .grow(1.)
            .shrink()
            .min_w(0.)
            .min_h(0.)
            .child(body)
            .child(showcase::dock_splitter(false, &pal))
            .child(showcase::inspector(state, win_w, dock_h, &pal, accent))
    } else {
        col()
            .key("shell-body")
            .w_full()
            .grow(1.)
            .shrink()
            .min_w(0.)
            .min_h(0.)
            .child(body)
    };
    rune_kit::root(
        col()
            .key("travel-workbench")
            .w_full()
            .h_full()
            .fill(pal.t.bg)
            .child(showcase::header(
                state,
                win_w,
                accent,
                cx.titlebar_inset(),
                win_h < 730.,
            ))
            .child(el().w_full().h(1.).fill(pal.t.separator))
            .child(assembly),
        layer,
    )
}

/// Body for the developer scenes (Travel, Gallery): the
/// scene prompt and the scrolling generated pane. Navigation and
/// the Source toggle live in the shared shell header now; there is
/// no second sidebar or prompt-bar navigation system.
fn generic_body(state: &State, w: f32, dark: bool) -> (El, Vec<El>, Option<String>) {
    let t = tok::theme(dark);
    let ui = state.openui_ref();
    let prompt_bar = showcase::scene_prompt(state, w, tok::accent(0, dark));
    let body = col()
        .key("main-stage")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .min_h(0.0)
        .gap(8.0)
        .px(16.0)
        .py(12.0)
        .child(col().w_full().px(14.).child(prompt_bar));
    if state.introducing()
        || (state.mode == Mode::Replay
            && state.phase == Phase::Streaming
            && ui.controller.tree().is_none())
    {
        return (body, Vec::new(), None);
    }

    // Generated native UI (modal layers mount at the app root).
    // The renderer receives the pane's real width so horizontal
    // Stacks share width on wide panes and stack on narrow ones.
    let pane_width = (w - 64.).max(280.0);
    let (generated, layer) = if ui.controller.tree().is_none() {
        (
            text(if state.mode == Mode::Network {
                "Nothing streamed yet \u{2014} press Connect and watch native UI appear here as the OpenUI source arrives over HTTP."
            } else {
                "Nothing streamed yet \u{2014} press Replay and watch native UI appear here as the OpenUI source arrives."
            })
                .font(type_::BODY).color(t.text_secondary).w_full().wrap().key("empty-state"),
            Vec::new(),
        )
    } else if state.scene == DemoScene::Travel {
        journal::render(state, pane_width, dark)
    } else {
        openui_rune::render::render_root_layered_with_width::<State>(state, dark, pane_width)
    };
    let mut main_pane = col()
        .key("generated-pane")
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .min_w(0.0)
        .scroll(ScrollSpec {
            stick_bottom: state.scene == DemoScene::Gallery && state.phase == Phase::Done,
        })
        .child(col().w_full().padding(14.0).gap(14.0).child(generated));
    if state.scene == DemoScene::Gallery {
        let follow = state.gallery_follow.clone();
        main_pane = main_pane.on_scroll_offset(move |pos| {
            if matches!(
                pos.source,
                rune::ScrollSource::Direct | rune::ScrollSource::Momentum
            ) {
                let at_end = pos.max[1] <= 0.5 || (pos.max[1] - pos.offset[1]) <= 4.0;
                follow.store(at_end, std::sync::atomic::Ordering::Relaxed);
            }
        });
    }

    // Task guidance for the strip: latest event, last submission,
    // or which button to press. Technical progress/diagnostics
    // live in the Source dock; failures surface as a strip warning.
    let hint = if !state.last_event.is_empty() {
        state.last_event.clone()
    } else if let Some(last) = ui.submissions.last() {
        format!("Last validated submission: {last}")
    } else if state.scene == DemoScene::Travel {
        format!(
            "Try a detour. Enter an email below and press “{}”.",
            state.scene.save_label()
        )
    } else {
        format!(
            "Choose a tier and press “{}”, or try the Kyoto walks below.",
            state.scene.save_label()
        )
    };
    let body = body
        .child(
            showcase::label(hint.clone(), 12., 520., showcase::hex(0xadaeb6))
                .px(14.)
                .key("task-hint")
                .w_full()
                .min_w(0.)
                .wrap(),
        )
        .child(main_pane);
    (body, layer, Some(hint))
}

fn init() -> State {
    let mut st = State::default();
    // Host opt-in for the local fixture demo: loopback http images
    // only. Remote https images stay blocked until a host allowlists
    // their hosts in Policy::image_hosts.
    st.ui.controller.policy_mut().allow_loopback_images = true;
    st.phase = Phase::Streaming;
    st.prompt_words = Some(0);
    st.prompt_gen = st.prompt_gen.wrapping_add(1);
    // Host selects the initial endpoint via CLI (--url) or environment
    // (OPENUI_STREAM_URL); the header field stays editable either way.
    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--url" && i + 1 < args.len() {
            st.endpoint = TextEdit::new(args[i + 1].clone());
            i += 2;
        } else if args[i] == "--program" && i + 1 < args.len() {
            st.scene = match args[i + 1].as_str() {
                "studio" => DemoScene::Studio,
                "analyst" | "ops" => DemoScene::Analyst,
                "contract" => DemoScene::Contract,
                "refund" => DemoScene::Refund,
                "gallery" => DemoScene::Gallery,
                _ => DemoScene::Travel,
            };
            i += 2;
        } else {
            i += 1;
        }
    }
    {
        let policy = st.ui.controller.policy().clone();
        st.ui.controller = scene_controller(st.scene, policy);
    }
    if let Ok(url) = std::env::var("OPENUI_STREAM_URL")
        && !url.is_empty()
    {
        st.endpoint = TextEdit::new(url);
    } else if !args.iter().any(|a| a == "--url") {
        // No explicit endpoint: default to this scene's fixture route
        // so `--program contract --url` omitted still connects right.
        st.endpoint = TextEdit::new(format!(
            "http://127.0.0.1:18765{}",
            st.scene.endpoint_path()
        ));
    }
    st.net_format_label = match endpoint_format(&st.endpoint.text) {
        StreamFormat::Raw => "raw".to_string(),
        StreamFormat::Sse => "SSE".to_string(),
    };
    st
}

fn scene_idle(s: &mut State) {
    restart(s);
    s.phase = Phase::Idle;
}
fn scene_streaming(s: &mut State) {
    s.scene = DemoScene::Travel;
    restart(s);
    push_up_to(s, program::PROGRAM.len() * 55 / 100);
    s.phase = Phase::Held;
}
fn scene_complete(s: &mut State) {
    s.scene = DemoScene::Travel;
    restart(s);
    push_up_to(s, program::PROGRAM.len());
    s.phase = Phase::Done;
}
fn scene_edited(s: &mut State) {
    scene_complete(s);
    s.ui.controller.apply_edit(program::EDIT_PATCH);
    s.ui.sync_edits();
}

/// Evidence scenes for a headline program (`--program analyst` is
/// the windowed equivalent; these exist for headless captures).
/// `ops-*` capture names remain as aliases of the analyst scenes.
fn scene_analyst_streaming(s: &mut State) {
    s.scene = DemoScene::Analyst;
    restart(s);
    push_up_to(s, s.source().len() * 55 / 100);
    s.phase = Phase::Held;
}
fn scene_analyst_complete(s: &mut State) {
    s.scene = DemoScene::Analyst;
    restart(s);
    push_up_to(s, s.source().len());
    s.phase = Phase::Done;
}
/// Capture-only: Act 1 with its follow-up applied and the Source
/// inspector open (Desk counterpart of `studio-source`).
fn scene_analyst_source(s: &mut State) {
    scene_analyst_edited(s);
    s.source_open = true;
}

fn scene_analyst_edited(s: &mut State) {
    scene_analyst_complete(s);
    s.ui.controller.apply_edit(s.edit_patch());
    s.ui.sync_edits();
    s.edit_applied = true;
}
fn scene_contract_streaming(s: &mut State) {
    s.scene = DemoScene::Contract;
    restart(s);
    push_up_to(s, s.source().len() * 55 / 100);
    s.phase = Phase::Held;
}
fn scene_contract_complete(s: &mut State) {
    s.scene = DemoScene::Contract;
    restart(s);
    push_up_to(s, s.source().len());
    s.phase = Phase::Done;
}
fn scene_contract_edited(s: &mut State) {
    scene_contract_complete(s);
    s.ui.controller.apply_edit(s.edit_patch());
    s.ui.sync_edits();
    s.edit_applied = true;
}
fn scene_refund_streaming(s: &mut State) {
    s.scene = DemoScene::Refund;
    restart(s);
    push_up_to(s, s.source().len() * 55 / 100);
    s.phase = Phase::Held;
}
fn scene_refund_complete(s: &mut State) {
    s.scene = DemoScene::Refund;
    restart(s);
    push_up_to(s, s.source().len());
    s.phase = Phase::Done;
}
fn scene_refund_edited(s: &mut State) {
    scene_refund_complete(s);
    s.ui.controller.apply_edit(s.edit_patch());
    s.ui.sync_edits();
    s.edit_applied = true;
}

/// Capture-only: the Incident Desk with all three acts genuinely
/// completed, showing the closing case summary. The snapshots use
/// the same values the three-act story captures at each validated
/// action (see tests::clarity); this scene exists so the summary
/// layout can be eyeballed like the other evidence scenes.
fn scene_case_closed(s: &mut State) {
    s.scene = DemoScene::Contract;
    restart(s);
    push_up_to(s, s.source().len());
    s.phase = Phase::Done;
    s.ui.controller
        .write("$reviewer", openui_lang::Value::Str("Morgan Lee".into()));
    s.ui.controller
        .write("$decision", openui_lang::Value::Str("approve".into()));
    let mut attest = openui_lang::Map::new();
    attest.insert("accurate".to_string(), openui_lang::Value::Bool(true));
    s.ui.controller
        .write("$attest", openui_lang::Value::Map(attest));
    s.ui.controller
        .write("$contractSigned", openui_lang::Value::Bool(true));
    s.ui.sync_edits();
    s.act1_done = true;
    s.case_threshold_ms = Some(220.0);
    s.act2_done = true;
    s.case_receipt = Some("RF-4821-001".into());
    s.act3_done = true;
    s.case_reviewer = Some("Morgan Lee".into());
    s.case_decision = Some("approve".into());
}

/// Evidence scenes for the gallery program (capture-only, like ops).
fn scene_gallery_streaming(s: &mut State) {
    s.scene = DemoScene::Gallery;
    restart(s);
    push_up_to(s, s.source().len() * 55 / 100);
    s.phase = Phase::Held;
}
fn scene_gallery_complete(s: &mut State) {
    s.scene = DemoScene::Gallery;
    restart(s);
    push_up_to(s, s.source().len());
    s.phase = Phase::Done;
}
fn scene_gallery_edited(s: &mut State) {
    scene_gallery_complete(s);
    s.ui.controller.apply_edit(s.edit_patch());
    s.ui.sync_edits();
    s.edit_applied = true;
}
/// Evidence scene: connect to the fixture endpoint (set by --url /
/// OPENUI_STREAM_URL in init) so captures can show the real
/// network-complete state. Capture with --frames so the stream runs.
fn scene_network(s: &mut State) {
    restart(s);
    connect(s);
}

/// Evidence scene: one program exercising the newer components —
/// loaded + blocked + missing images, icons, a real DatePicker
/// calendar, and an EditableTable. Image URLs point at the loopback
/// fixture server (OPENUI_SHOWCASE_IMG overrides the base URL).
/// Capture-only: an EditableTable whose string column holds long
/// prose, so multiline cell layout can be eyeballed (top-aligned
/// wrapping with balanced vertical padding, no clipped last line).
/// Capture-only: Steps dots and Carousel dots/arrows at reading
/// size, so badge-number centering can be eyeballed.
fn scene_badges(s: &mut State) {
    s.scene = DemoScene::Gallery;
    restart(s);
    s.phase = Phase::Done;
    let prog = r#"
root = Stack([stepsCard, carCard], "column", "m")
stepsCard = Card([CardHeader("Steps", "Numbered circles"), tourSteps])
tourSteps = Steps([stepPick, stepSave])
stepPick = StepsItem("Pick", "Choose something")
stepSave = StepsItem("Save", "Confirm the choice")
carCard = Card([CardHeader("Carousel", "Arrows and numbered dots"), tourCarousel])
tourCarousel = Carousel([[carPage1], [carPage2], [carPage3]])
carPage1 = TextContent("Carousel page one", "default")
carPage2 = TextContent("Carousel page two", "default")
carPage3 = TextContent("Carousel page three", "default")
"#;
    s.ui.controller.set_source(prog, true);
    s.ui.sync_edits();
    resolve(s);
}

fn scene_table_prose(s: &mut State) {
    s.scene = DemoScene::Gallery;
    restart(s);
    s.phase = Phase::Done;
    let prog = r#"
root = Stack([et])
et = EditableTable("rows", [{header: "City", type: "string"}, {header: "Notes", type: "string"}, {header: "Nights", type: "number"}, {header: "Day", type: "date"}, {header: "Tier", type: "select", options: [{value: "basic", label: "Basic"}, {value: "plus", label: "Plus"}]}], [{id: "r1", values: ["Kyoto", "A long prose note that wraps across several lines in a narrow cell and keeps editing in place", 3, "2026-04-15", "basic"]}])
"#;
    s.ui.controller.set_source(prog, true);
    s.ui.sync_edits();
    resolve(s);
}

fn scene_showcase(s: &mut State) {
    restart(s);
    s.phase = Phase::Done;
    let base = std::env::var("OPENUI_SHOWCASE_IMG")
        .unwrap_or_else(|_| "http://127.0.0.1:18765".to_string());
    let prog = format!(
        r#"
$v = "2026-04-15"
root = Stack([img1, gal, it, dp, et, ic])
img1 = Image("fixture photo", "{base}/img.png")
gal = ImageGallery(["{base}/img.png", "https://example.com/blocked.png", "{base}/missing.png"])
it = IconText(Icon("plane"), null, "sm", "By plane", null, true)
dp = DatePicker("d", null, null, $v)
et = EditableTable("rows", [{{header: "City", type: "string"}}, {{header: "Nights", type: "number"}}], [{{id: "r1", values: ["Kyoto", 3]}}, {{id: "r2", values: ["Oslo", 2]}}])
ic = Icon("mountain")
"#
    );
    s.ui.controller.set_source(&prog, true);
    s.ui.sync_edits();
    resolve(s);
}

fn scene_modal(s: &mut State) {
    scene_complete(s);
    s.ui.controller
        .write("$showDetails", openui_lang::Value::Bool(true));
    s.ui.sync_edits();
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen::prelude::wasm_bindgen(start))]
pub fn start() {
    run_app();
}

pub fn run_app() {
    rune::run(AppSpec::<State> {
        scenes: &[
            ("studio-streaming", studio::streaming),
            ("studio-complete", studio::complete),
            ("studio-edited", studio::edited),
            ("studio-vinyl", studio::vinyl),
            ("studio-source", studio::source),
            ("start", scene_idle as fn(&mut State)),
            ("streaming", scene_streaming as fn(&mut State)),
            ("complete", scene_complete as fn(&mut State)),
            ("edited", scene_edited as fn(&mut State)),
            ("modal", scene_modal as fn(&mut State)),
            ("network", scene_network as fn(&mut State)),
            ("showcase", scene_showcase as fn(&mut State)),
            ("table-prose", scene_table_prose as fn(&mut State)),
            ("badges", scene_badges as fn(&mut State)),
            (
                "analyst-streaming",
                scene_analyst_streaming as fn(&mut State),
            ),
            ("analyst-complete", scene_analyst_complete as fn(&mut State)),
            ("analyst-edited", scene_analyst_edited as fn(&mut State)),
            ("analyst-source", scene_analyst_source as fn(&mut State)),
            (
                "contract-streaming",
                scene_contract_streaming as fn(&mut State),
            ),
            (
                "contract-complete",
                scene_contract_complete as fn(&mut State),
            ),
            ("contract-edited", scene_contract_edited as fn(&mut State)),
            ("refund-streaming", scene_refund_streaming as fn(&mut State)),
            ("refund-complete", scene_refund_complete as fn(&mut State)),
            ("refund-edited", scene_refund_edited as fn(&mut State)),
            ("case-closed", scene_case_closed as fn(&mut State)),
            // Legacy aliases for the superseded ops capture names.
            ("ops-streaming", scene_analyst_streaming as fn(&mut State)),
            ("ops-complete", scene_analyst_complete as fn(&mut State)),
            ("ops-edited", scene_analyst_edited as fn(&mut State)),
            (
                "gallery-streaming",
                scene_gallery_streaming as fn(&mut State),
            ),
            ("gallery-complete", scene_gallery_complete as fn(&mut State)),
            ("gallery-edited", scene_gallery_edited as fn(&mut State)),
        ],
        setup: Some(studio::setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new(showcase::APP_NAME, (1280.0, 800.0), init, view)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    mod clarity;
    mod side_a;
    mod stream_motion;

    fn travel_ui() -> OpenUiState {
        OpenUiState {
            controller: journal::controller(),
            ..OpenUiState::new()
        }
    }

    #[test]
    fn program_parses_and_renders_complete() {
        let mut s = State {
            ui: travel_ui(),
            phase: Phase::Held,
            sent: 0,
            next_at: 0.0,
            edit_at: 0.0,
            last_event: String::new(),
            scene: DemoScene::Travel,
            ..Default::default()
        };
        push_up_to(&mut s, program::PROGRAM.len());
        let tree = s.ui.controller.tree().expect("root");
        assert_eq!(tree.name, "Stack");
        assert!(!s.ui.controller.overflowed());
        let problems: Vec<String> =
            s.ui.controller
                .problems()
                .iter()
                .map(|p| format!("{} {:?}", p.code, p.message))
                .collect();
        assert!(problems.is_empty(), "problems: {problems:?}");
    }

    fn find_key(node: &serde_json::Value, frag: &str) -> Option<String> {
        if let Some(k) = node.get("key").and_then(|v| v.as_str())
            && k.contains(frag)
        {
            return Some(k.to_string());
        }
        node.get("children")?
            .as_array()?
            .iter()
            .find_map(|c| find_key(c, frag))
    }
    /// True when some tree node carries a label matching `pred`. Needed
    /// because the source pane's text always contains the program's
    /// strings; only an exact node label proves the widget itself shows.
    fn has_label(rt: &Runtime<State>, pred: impl Fn(&str) -> bool) -> bool {
        fn walk(node: &serde_json::Value, pred: &dyn Fn(&str) -> bool) -> bool {
            if let Some(name) = node.get("name").and_then(|v| v.as_str())
                && pred(name)
            {
                return true;
            }
            node.get("children")
                .and_then(|c| c.as_array())
                .is_some_and(|cs| cs.iter().any(|c| walk(c, pred)))
        }
        walk(&rt.accessibility_json(), &pred)
    }
    /// Text actually rendered inside the task-hint node (the
    /// user-visible guidance line in the scene body), as opposed
    /// to controller state. Empty when the scene shows no hint.
    fn hint_text(rt: &Runtime<State>) -> String {
        fn names(node: &serde_json::Value, out: &mut String) {
            if let Some(n) = node.get("name").and_then(|v| v.as_str()) {
                out.push_str(n);
                out.push(' ');
            }
            if let Some(cs) = node.get("children").and_then(|c| c.as_array()) {
                for c in cs {
                    names(c, out);
                }
            }
        }
        let tree = rt.accessibility_json();
        let Some(node) = find_by_key(&tree, "task-hint") else {
            return String::new();
        };
        let mut text = String::new();
        names(node, &mut text);
        text
    }
    fn tap(rt: &mut Runtime<State>, frag: &str) {
        let a11y = rt.accessibility_json();
        let key = find_key(&a11y, frag).unwrap_or_else(|| panic!("key {frag} in tree"));
        let (x, y) = rt.find(&key).unwrap_or_else(|| panic!("rect {frag}"));
        rt.pointer_down(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }
    fn type_text(rt: &mut Runtime<State>, text: &str) {
        for ch in text.chars() {
            rt.key(rune::KeyEvent::from(rune::Key::Text(ch.to_string())));
            rt.frame(1.0 / 60.0);
        }
    }
    fn press(rt: &mut Runtime<State>, key: rune::Key) {
        rt.key(rune::KeyEvent::from(key));
        rt.frame(1.0 / 60.0);
    }
    fn focused(rt: &Runtime<State>) -> String {
        rt.presented_focus_key().unwrap_or("").to_string()
    }
    fn draft_of(rt: &Runtime<State>, field: &str) -> String {
        rt.state
            .ui
            .controller
            .field_instances()
            .into_iter()
            .find(|i| i.name == field)
            .unwrap_or_else(|| panic!("draft for field {field}"))
            .draft_key
    }
    /// Wheel the generated pane until `frag` is inside the normal
    /// 1240x820 window, using real wheel events on the scroll pane.
    /// Wheel sign is probed from actual element movement first.
    fn scroll_to(rt: &mut Runtime<State>, frag: &str) {
        let y_of = |rt: &Runtime<State>| -> f32 {
            let a11y = rt.accessibility_json();
            let key = find_key(&a11y, frag).unwrap_or_else(|| panic!("key {frag} in tree"));
            rt.find(&key).unwrap_or_else(|| panic!("rect {frag}")).1
        };
        // Probe: which dy sign moves the element up-screen?
        let y0 = y_of(rt);
        rt.wheel(500.0, 400.0, 300.0);
        rt.frame(1.0 / 60.0);
        let dy_up = if y_of(rt) < y0 { 300.0 } else { -300.0 };
        for _ in 0..80 {
            let y = y_of(rt);
            // The pane ends at y=808. Leave 48px for the lower half
            // of the control; the last button cannot scroll past y=740.
            if (150.0..760.0).contains(&y) {
                return;
            }
            let dy = if y >= 760.0 { dy_up } else { -dy_up };
            rt.wheel(500.0, 400.0, dy);
            rt.frame(1.0 / 60.0);
        }
        panic!(
            "could not scroll {frag} into the 820px window (last y={})",
            y_of(rt)
        );
    }
    // Conditional OpenUI expressions yield anonymous descendants. Exercise
    // their actual buttons by accessible name, not positional widget paths.
    fn action_key(rt: &Runtime<State>, name: &str) -> String {
        let tree = rt.accessibility_json();
        let button = find_by_name(&tree, &|v| v == name).unwrap_or_else(|| panic!("action {name}"));
        assert_eq!(button["role"], "button", "{name} must be a button");
        button["key"].as_str().expect("button key").to_owned()
    }
    fn tap_action(rt: &mut Runtime<State>, name: &str) {
        let key = action_key(rt, name);
        tap_scrolled(rt, &key);
    }
    fn tap_scrolled(rt: &mut Runtime<State>, frag: &str) {
        scroll_to(rt, frag);
        tap(rt, frag);
    }

    /// Advance by requested wakes only, then finish any display frames
    /// still in flight. The last poll may have started a transition:
    /// next_wake() alone does not mean the window is at rest.
    fn run_hands_off(rt: &mut Runtime<State>, max_frames: usize) -> usize {
        let mut frames = 0;
        while frames < max_frames {
            let dt = match rt.next_wake() {
                Some(wait) => wait.as_secs_f64(),
                None if rt.animating() => 1. / 60.,
                None => break,
            };
            rt.frame(dt);
            frames += 1;
        }
        frames
    }

    fn replay_runtime() -> Runtime<State> {
        let mut s = init();
        // Most interaction tests drive the travel program.
        s.scene = DemoScene::Travel;
        restart(&mut s);
        s.next_at = 0.4;
        assert_eq!(s.phase, Phase::Streaming);
        let mut rt = Runtime::new(
            s,
            view,
            (1240.0, 820.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        // Same hook the shell installs from AppSpec.poll.
        rt.poll = Some(poll);
        rt
    }

    /// Regression for the macOS "stuck at 0%/98%" bug: the replay used
    /// to advance only inside `poll`, but `poll` only runs on frames and
    /// an idle window makes none. With no input event at all, the
    /// replay must schedule its own wakes and reach 100% + the model
    /// edit.
    #[test]
    fn analyst_program_parses_and_renders_complete() {
        let mut s = State {
            ui: OpenUiState {
                controller: desk::controller(),
                ..OpenUiState::new()
            },
            scene: DemoScene::Analyst,
            phase: Phase::Held,
            ..Default::default()
        };
        push_up_to(&mut s, analyst_program::ANALYST_PROGRAM.len());
        let tree = s.ui.controller.tree().expect("analyst root");
        assert_eq!(tree.name, "Stack");
        assert!(!s.ui.controller.overflowed());
        let problems: Vec<String> =
            s.ui.controller
                .problems()
                .iter()
                .filter(|p| !p.warning)
                .map(|p| format!("{} {:?}", p.code, p.message))
                .collect();
        assert!(
            problems.is_empty(),
            "analyst program evaluates clean: {problems:?}"
        );
        // The host tool answered: both incidents (incl. the second,
        // query-only row) are in the evaluated table.
        fn tree_has(el: &openui_lang::Element, needle: &str) -> bool {
            el.props.values().any(|v| match v {
                openui_lang::Value::Str(x) => x.contains(needle),
                openui_lang::Value::List(items) => items.iter().any(|i| match i {
                    openui_lang::Value::Element(e) => tree_has(e, needle),
                    openui_lang::Value::Str(x) => x.contains(needle),
                    _ => false,
                }),
                openui_lang::Value::Element(e) => tree_has(e, needle),
                _ => false,
            })
        }
        assert!(
            tree_has(tree, "Payment retry storm"),
            "checkout_metrics resolved with both incidents"
        );
    }

    /// The ops scene streams hands-off through the same wake-driven
    /// path as travel: switch, then drive only by `next_wake` to
    /// Done (including its incremental edit), ending at rest.
    #[test]
    fn analyst_replay_completes_hands_off() {
        let mut rt = replay_runtime();
        rt.frame(0.0);
        rt.update(|st: &mut State, _: &mut Tx| switch_scene(st, DemoScene::Analyst));
        assert_eq!(rt.state.scene, DemoScene::Analyst);
        assert_eq!(rt.state.sent, 0, "scene switch resets the stream");
        let frames = run_hands_off(&mut rt, 5000);
        assert!(frames > 10, "analyst replay frames by itself: {frames}");
        assert_eq!(rt.state.sent, analyst_program::ANALYST_PROGRAM.len());
        assert_eq!(rt.state.phase, Phase::Done, "analyst edit applied too");
        assert!(rt.state.ui.controller.finished());
        assert!(
            rt.next_wake().is_none(),
            "analyst replay rests with no wake: {:?}",
            rt.next_wake()
        );
        // The edit landed (updated heading is in the tree).
        assert!(
            has_label(&rt, |n| n.contains("Refined conclusion")),
            "analyst edit refined conclusion rendered"
        );
    }

    /// Header scene toggle: tapping "Analyst" switches the
    /// program and restarts streaming; tapping back restores travel.
    #[test]
    fn header_scene_toggle_switches_program() {
        let mut rt = replay_runtime();
        rt.frame(0.0);
        assert_eq!(rt.state.scene, DemoScene::Travel);
        tap(&mut rt, "scene-analyst");
        assert_eq!(rt.state.scene, DemoScene::Analyst, "toggle to analyst");
        assert_eq!(rt.state.phase, Phase::Streaming);
        // Restarted from zero: the tap's own frames may already have
        // streamed the first chunk, but not the whole program.
        assert!(
            rt.state.sent < analyst_program::ANALYST_PROGRAM.len(),
            "analyst stream restarted: {} bytes in",
            rt.state.sent
        );
        tap(&mut rt, "scene-travel");
        assert_eq!(rt.state.scene, DemoScene::Travel, "toggle back");
        assert_eq!(rt.state.phase, Phase::Streaming);
        assert!(
            rt.state.sent < program::PROGRAM.len(),
            "travel stream restarted: {} bytes in",
            rt.state.sent
        );
    }

    /// Native mid-stream interaction: `1` switches the scene while
    /// the travel replay is still arriving (the stream continues
    /// hands-off to the analyst edit), `r` restarts, and none of these
    /// keys are eaten from a focused text field — they type there.
    #[test]
    fn scene_shortcuts_switch_midstream_and_never_eat_typed_keys() {
        let mut rt = replay_runtime();
        rt.on_key = Some(on_key);
        rt.frame(0.0);
        // Wait for a real program chunk, not an arbitrary number of
        // wakes: the prompt now has its own replay ticks.
        for _ in 0..120 {
            if rt.state.sent > 0 {
                break;
            }
            let wait = rt.next_wake().expect("travel stream waking");
            rt.frame(wait.as_secs_f64());
        }
        assert!(
            rt.state.sent > 0
                && rt.state.sent < program::PROGRAM.len()
                && rt.state.scene == DemoScene::Travel,
            "travel streaming mid-flight ({} bytes)",
            rt.state.sent
        );
        press(&mut rt, rune::Key::Text("1".into()));
        assert_eq!(rt.state.scene, DemoScene::Analyst, "`1` switched scene");
        assert_eq!(rt.state.phase, Phase::Streaming);
        let frames = run_hands_off(&mut rt, 5000);
        assert!(frames > 10, "analyst replay frames by itself: {frames}");
        assert_eq!(rt.state.sent, analyst_program::ANALYST_PROGRAM.len());
        assert_eq!(rt.state.phase, Phase::Done, "analyst edit applied");
        assert!(
            has_label(&rt, |n| n.contains("Refined conclusion")),
            "analyst edit rendered after shortcut switch"
        );
        // `r` restarts the current scene's replay from zero.
        press(&mut rt, rune::Key::Text("r".into()));
        assert_eq!(rt.state.scene, DemoScene::Analyst);
        assert_eq!(rt.state.phase, Phase::Streaming);
        assert!(
            rt.state.sent < analyst_program::ANALYST_PROGRAM.len(),
            "restarted near zero: {} bytes",
            rt.state.sent
        );

        // Focused-field guard: typing `2` into the name field must
        // type, not switch. After blur the same key switches.
        let mut s = init();
        s.scene = DemoScene::Travel;
        s.scene = DemoScene::Travel;
        s.phase = Phase::Held;
        push_up_to(&mut s, program::PROGRAM.len() * 93 / 100);
        let mut rt = Runtime::new(
            s,
            view,
            (1240.0, 820.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.poll = Some(poll);
        rt.on_key = Some(on_key);
        rt.frame(0.0);
        let name_key = draft_of(&rt, "name");
        tap_scrolled(&mut rt, "Input@nameInput");
        assert!(focused(&rt).contains("Input@nameInput"));
        type_text(&mut rt, "2");
        assert!(
            rt.state.ui.edits[&name_key].text.ends_with('2'),
            "typed 2 landed in the focused field: {:?}",
            rt.state.ui.edits[&name_key].text
        );
        assert_eq!(
            rt.state.scene,
            DemoScene::Travel,
            "typed key did not switch scene"
        );
        rt.update(|_: &mut State, tx: &mut Tx| tx.blur());
        rt.frame(1.0 / 60.0);
        press(&mut rt, rune::Key::Text("2".into()));
        assert_eq!(
            rt.state.scene,
            DemoScene::Refund,
            "unfocused `2` switches to Act 2 (refund)"
        );
    }

    /// Window-size-responsive layout: at 1240px the source pane sits
    /// right of the generated UI at a fixed 400px; at 700px it
    /// stacks below, full width at a fixed height.
    #[test]
    fn narrow_window_stacks_source_below_generated() {
        fn bounds_of(rt: &Runtime<State>, frag: &str) -> Vec<f64> {
            fn walk(node: &serde_json::Value, frag: &str) -> Option<Vec<f64>> {
                if let Some(k) = node.get("key").and_then(|v| v.as_str())
                    && k.contains(frag)
                {
                    return node
                        .get("bounds")
                        .and_then(|b| b.as_array())
                        .map(|a| a.iter().filter_map(|v| v.as_f64()).collect());
                }
                node.get("children")?
                    .as_array()?
                    .iter()
                    .find_map(|c| walk(c, frag))
            }
            walk(&rt.accessibility_json(), frag).unwrap_or_else(|| panic!("bounds for {frag}"))
        }
        fn complete_at(size: (f32, f32)) -> Runtime<State> {
            let mut s = init();
            s.scene = DemoScene::Travel;
            s.source_open = true;
            restart(&mut s);
            let total = s.source().len();
            push_up_to(&mut s, total);
            s.phase = Phase::Done;
            let mut rt = Runtime::new(
                s,
                view,
                size,
                Env {
                    system_dark: true,
                    scale: 1.0,
                },
            );
            rt.frame(0.0);
            rt
        }

        let wide = complete_at((1240.0, 820.0));
        let (gen_b, src) = (
            bounds_of(&wide, "generated-pane"),
            bounds_of(&wide, "source-inspector"),
        );
        assert!(
            src[0] >= gen_b[0] + gen_b[2] - 1.5,
            "wide: dock right of generated pane, no overlap \
             (gen={gen_b:?} src={src:?})"
        );
        assert!(
            (330.0..350.0).contains(&src[2]),
            "wide: right dock at the persisted default width: {src:?}"
        );
        assert!(
            (src[0] + src[2] - 1240.).abs() <= 1.5,
            "wide: dock flush with the window right edge: {src:?}"
        );
        assert!(
            src[3] > 600.0,
            "wide: dock spans the full body height: {src:?}"
        );

        let narrow_rt = complete_at((700.0, 820.0));
        let (gen_b, src) = (
            bounds_of(&narrow_rt, "generated-pane"),
            bounds_of(&narrow_rt, "source-inspector"),
        );
        assert!(
            src[1] >= gen_b[1] + gen_b[3] - 1.5,
            "narrow: bottom dock below generated pane, no overlap \
             (gen={gen_b:?} src={src:?})"
        );
        assert!(src[2] > 690.0, "narrow: bottom dock full width: {src:?}");
        assert!(
            (440.0..460.0).contains(&src[3]),
            "narrow: bottom dock at its bounded default height so \
             the code viewport keeps a usable height: {src:?}"
        );
        // Header controls stay inside the 700px window (they wrap
        // rather than overflowing off the right edge), and the
        // active scene button is marked, not only colored.
        for frag in [
            "scene-travel",
            "scene-analyst",
            "scene-gallery",
            "play-replay",
        ] {
            let b = bounds_of(&narrow_rt, frag);
            assert!(
                b[0] >= 0.0 && b[0] + b[2] <= 700.5,
                "narrow: {frag} inside window: {b:?}"
            );
        }
        // Active destination is marked selected in the runtime
        // tree, not only by fill: Travel is current here.
        let nav = |key: &str| {
            narrow_rt
                .elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("nav element {key}"))
                .item_selected
        };
        assert!(nav("scene-travel"), "active scene button marked selected");
        assert!(!nav("scene-gallery"), "inactive scene button unmarked");
        assert!(!nav("scene-analyst"), "inactive desk button unmarked");
    }

    #[test]
    fn replay_completes_hands_off_without_any_input() {
        let mut rt = replay_runtime();
        rt.frame(0.0);
        assert!(
            rt.next_wake().is_some(),
            "after the first frame the replay must have a wake pending \
             (otherwise the shell sleeps forever at 0%)"
        );
        assert_eq!(rt.state.sent, 0);
        let frames = run_hands_off(&mut rt, 5000);
        assert!(frames > 10, "replay produced frames by itself: {frames}");
        assert_eq!(
            rt.state.sent,
            program::PROGRAM.len(),
            "every byte streamed with no input events"
        );
        assert_eq!(rt.state.phase, Phase::Done, "model edit applied too");
        assert!(rt.state.ui.controller.finished());
        // At rest afterwards: no wake pending, the loop may sleep.
        assert!(
            rt.next_wake().is_none(),
            "no busy wake once complete: {:?}",
            rt.next_wake()
        );
    }

    /// The first frames must show progress strictly increasing in
    /// small steps (not one jump), driven only by wakes.
    #[test]
    fn replay_progress_is_incremental_hands_off() {
        let mut rt = replay_runtime();
        rt.frame(0.0);
        let mut last = 0;
        let mut steps = 0;
        for _ in 0..400 {
            let Some(wait) = rt.next_wake() else { break };
            rt.frame(wait.as_secs_f64());
            let now = rt.state.sent;
            assert!(now - last <= 40, "step of {} bytes at once", now - last);
            if now > last {
                steps += 1;
            }
            last = now;
            if now >= program::PROGRAM.len() {
                break;
            }
        }
        assert!(steps > 50, "many incremental steps: {steps}");
        assert_eq!(last, program::PROGRAM.len());
    }

    /// Network chunks arrive on a transport thread with no waker; the
    /// poll must keep requesting wakes while the transport is live, so
    /// a hands-off run reaches the end of the stream.
    #[test]
    fn network_stream_completes_hands_off() {
        let (base, mut server) = spawn_fixture();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut s = init();
            s.scene = DemoScene::Travel;
            s.phase = Phase::Idle;
            s.endpoint = TextEdit::new(format!("{base}/raw"));
            let mut rt = Runtime::new(
                s,
                view,
                (1240.0, 820.0),
                Env {
                    system_dark: true,
                    scale: 1.0,
                },
            );
            rt.poll = Some(poll);
            rt.frame(0.0);
            rt.update(|st: &mut State, _: &mut Tx| connect(st));
            rt.frame(0.0);
            assert!(
                rt.next_wake().is_some(),
                "live transport keeps a wake pending"
            );
            let start = std::time::Instant::now();
            while rt.state.transport.is_some() && start.elapsed().as_secs() < 20 {
                // Real time passes between frames (the thread streams).
                std::thread::sleep(std::time::Duration::from_millis(15));
                let wait = rt.next_wake().unwrap_or_default();
                rt.frame(wait.as_secs_f64().max(0.001));
            }
            assert!(rt.state.transport.is_none(), "transport finished hands-off");
            assert!(rt.state.net_done, "stream reached its end marker");
            assert!(rt.state.ui.controller.finished());
            for _ in 0..60 {
                let Some(wait) = rt.next_wake() else { break };
                std::thread::sleep(std::time::Duration::from_millis(15));
                rt.frame(wait.as_secs_f64().max(0.001));
            }
            assert!(rt.next_wake().is_none(), "at rest after the stream ends");
        }));
        let _ = server.kill();
        let _ = server.wait();
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
    }

    /// The ops program streams over the same SSE path as travel:
    /// `/ops/sse` deltas + edit + done complete hands-off and the
    /// incremental edit lands.
    #[test]
    fn analyst_sse_stream_completes_hands_off() {
        let (base, mut server) = spawn_fixture();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut s = init();
            s.scene = DemoScene::Travel;
            s.phase = Phase::Idle;
            s.scene = DemoScene::Analyst;
            s.endpoint = TextEdit::new(format!("{base}/ops/sse"));
            let mut rt = Runtime::new(
                s,
                view,
                (1240.0, 820.0),
                Env {
                    system_dark: true,
                    scale: 1.0,
                },
            );
            rt.poll = Some(poll);
            rt.frame(0.0);
            rt.update(|st: &mut State, _: &mut Tx| connect(st));
            let start = std::time::Instant::now();
            while rt.state.transport.is_some() && start.elapsed().as_secs() < 20 {
                std::thread::sleep(std::time::Duration::from_millis(15));
                let wait = rt.next_wake().unwrap_or_default();
                rt.frame(wait.as_secs_f64().max(0.001));
            }
            assert!(rt.state.transport.is_none(), "analyst transport finished");
            assert!(rt.state.net_done, "analyst SSE reached done");
            assert!(rt.state.net_error.is_none(), "clean analyst SSE");
            assert!(rt.state.ui.controller.finished());
            assert!(
                rt.state
                    .ui
                    .controller
                    .source()
                    .contains("double-charged order #4821"),
                "ops edit event merged into the document"
            );
            assert!(
                has_label(&rt, |n| n.contains("Refined conclusion")),
                "analyst edit heading rendered after SSE"
            );
            assert!(rt.next_wake().is_none(), "at rest after analyst SSE");
        }));
        let _ = server.kill();
        let _ = server.wait();
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
    }

    /// Priority 2: while the replay is still arriving, type, toggle a
    /// checkbox and move the slider; the rest of the stream (driven by its
    /// own wakes), the model edit and a full model re-send of the same
    /// form must neither erase values nor steal focus.
    #[test]
    fn midstream_form_state_survives_stream_edit_and_resend() {
        use openui_lang::Value;
        let mut s = init();
        s.scene = DemoScene::Travel;
        s.scene = DemoScene::Travel;
        s.phase = Phase::Held;
        push_up_to(&mut s, program::PROGRAM.len() * 93 / 100);
        let mut rt = Runtime::new(
            s,
            view,
            (1240.0, 820.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.poll = Some(poll);
        rt.frame(0.0);
        let name_key = draft_of(&rt, "name");

        tap_scrolled(&mut rt, "interestsCheck#0/item#1");
        let interests = rt.state.ui.controller.state_value("$interests");
        assert!(
            format!("{interests:?}").contains("food"),
            "checkbox toggled mid-stream: {interests:?}"
        );
        scroll_to(&mut rt, "Slider@budgetSlider");
        let slider_key = rt
            .find_all_by_role("slider", "Total budget")
            .into_iter()
            .next()
            .and_then(|i| i.key)
            .expect("budget slider");
        rt.update(|_, tx| tx.focus(&slider_key, true));
        rt.frame(0.0);
        press(&mut rt, rune::Key::Right);
        press(&mut rt, rune::Key::Right);
        assert_eq!(
            rt.state.ui.controller.state_value("$budget"),
            Value::List(vec![Value::Num(2000.0)])
        );
        tap_scrolled(&mut rt, "Input@nameInput");
        let base = rt.state.ui.edits[&name_key].text.clone();
        type_text(&mut rt, "Ann");
        let typed = format!("{base}Ann");
        assert_eq!(rt.state.ui.edits[&name_key].text, typed);

        // Resume the stream hands-off through finish + model edit.
        rt.update(|st: &mut State, _: &mut Tx| {
            st.phase = Phase::Streaming;
            st.next_at = 0.0;
        });
        rt.frame(0.0);
        run_hands_off(&mut rt, 5000);
        assert_eq!(rt.state.phase, Phase::Done);
        let check = |rt: &Runtime<State>, text: &str, when: &str| {
            assert_eq!(
                rt.state.ui.controller.state_value("$budget"),
                Value::List(vec![Value::Num(2000.0)]),
                "slider value kept {when}"
            );
            let i = rt.state.ui.controller.state_value("$interests");
            assert!(
                format!("{i:?}").contains("food"),
                "checkbox kept {when}: {i:?}"
            );
            assert_eq!(rt.state.ui.edits[&name_key].text, text, "text kept {when}");
            assert!(
                focused(rt).contains("Input@nameInput"),
                "focus kept {when}: {}",
                focused(rt)
            );
        };
        check(&rt, &typed, "after stream end + model edit");
        type_text(&mut rt, "!");
        let typed = format!("{typed}!");
        assert_eq!(rt.state.ui.edits[&name_key].text, typed);

        // Model re-sends the whole same form.
        rt.update(|st: &mut State, _: &mut Tx| apply_final(st, program::PROGRAM));
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        check(&rt, &typed, "after full re-send");
        type_text(&mut rt, "?");
        assert_eq!(rt.state.ui.edits[&name_key].text, format!("{typed}?"));
    }

    /// Real-network reconnect, hands-off: a dropped SSE stream keeps the
    /// prior document and reports failure; pressing Connect again to a
    /// hostile (junk + tiny TCP splits) SSE stream completes by itself
    /// and the user's typing survives the adoption.
    #[test]
    fn sse_reconnect_after_drop_and_garbled_stream_complete_hands_off() {
        let (base, mut server) = spawn_fixture();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut s = init();
            s.scene = DemoScene::Travel;
            s.phase = Phase::Held;
            push_up_to(&mut s, program::PROGRAM.len());
            let mut rt = Runtime::new(
                s,
                view,
                (1240.0, 820.0),
                Env {
                    system_dark: true,
                    scale: 1.0,
                },
            );
            rt.poll = Some(poll);
            rt.frame(0.0);
            let name_key = draft_of(&rt, "name");
            tap_scrolled(&mut rt, "Input@nameInput");
            type_text(&mut rt, "Zed");
            let typed = rt.state.ui.edits[&name_key].text.clone();

            let drive = |rt: &mut Runtime<State>| {
                let start = std::time::Instant::now();
                while rt.state.transport.is_some() && start.elapsed().as_secs() < 30 {
                    std::thread::sleep(std::time::Duration::from_millis(15));
                    // Frames must come from the app's own wakes, never
                    // from test-injected input: while the transport is
                    // live a wake is always pending.
                    let wait = rt
                        .next_wake()
                        .expect("live transport keeps a wake pending (hands-off)");
                    rt.frame(wait.as_secs_f64().max(0.001));
                }
                assert!(rt.state.transport.is_none(), "transport ended");
            };
            // 1. Drop: SSE EOF without done.
            rt.update(|st: &mut State, _: &mut Tx| {
                st.endpoint = TextEdit::new(format!("{base}/drop"));
                connect(st);
            });
            rt.frame(0.0);
            drive(&mut rt);
            assert!(rt.state.net_error.is_some(), "drop reported as failure");
            assert!(rt.state.ui.controller.tree().is_some(), "prior UI retained");
            assert_eq!(rt.state.ui.edits[&name_key].text, typed);
            // 2. Reconnect to the hostile stream.
            rt.update(|st: &mut State, _: &mut Tx| {
                st.endpoint = TextEdit::new(format!("{base}/sse-garbled"));
                connect(st);
            });
            rt.frame(0.0);
            assert!(rt.state.net_error.is_none(), "reconnect clears the error");
            drive(&mut rt);
            assert!(rt.state.net_done, "garbled stream reached done");
            assert!(rt.state.net_error.is_none(), "{:?}", rt.state.net_error);
            assert!(!rt.state.net_incomplete);
            assert!(rt.state.ui.controller.finished());
            assert!(
                !rt.state
                    .ui
                    .controller
                    .source()
                    .contains("truncated envelope"),
                "junk never reached the source"
            );
            assert_eq!(
                rt.state.ui.edits[&name_key].text, typed,
                "typed text survives reconnect adoption"
            );
        }));
        let _ = server.kill();
        let _ = server.wait();
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
    }

    /// Native mid-stream interaction: Space pauses the arriving stream
    /// (the app goes fully idle — no wake pending), the half-built form
    /// stays usable, → steps one chunk, Space resumes to the end.
    #[test]
    fn space_pauses_steps_and_resumes_stream_midstream() {
        let mut rt = replay_runtime();
        rt.on_key = Some(on_key);
        rt.frame(0.0);
        // Run until ~half way, hands-off.
        while rt.state.sent < program::PROGRAM.len() / 2 {
            let w = rt.next_wake().expect("stream has wakes");
            rt.frame(w.as_secs_f64());
        }
        press(&mut rt, rune::Key::Text(" ".into()));
        assert_eq!(rt.state.phase, Phase::Held, "Space pauses");
        let at = rt.state.sent;
        // Let in-flight reveal animations settle; then fully idle.
        for _ in 0..600 {
            match rt.next_wake() {
                Some(w) => rt.frame(w.as_secs_f64().max(1.0 / 60.0)),
                None => break,
            };
        }
        assert!(
            rt.next_wake().is_none(),
            "paused stream settles to fully idle: {:?}",
            rt.next_wake()
        );
        rt.frame(5.0);
        assert_eq!(rt.state.sent, at, "no progress while paused");
        assert!(status_line(&rt.state).contains("Paused"));
        press(&mut rt, rune::Key::Right);
        assert!(
            rt.state.sent > at && rt.state.sent - at <= 40,
            "→ steps a chunk"
        );
        assert_eq!(rt.state.phase, Phase::Held, "still paused after a step");
        press(&mut rt, rune::Key::Text(" ".into()));
        assert_eq!(rt.state.phase, Phase::Streaming, "Space resumes");
        run_hands_off(&mut rt, 5000);
        assert_eq!(rt.state.phase, Phase::Done);
        assert_eq!(rt.state.sent, program::PROGRAM.len());
    }

    /// The Space pause shortcut must not eat a typed space: AppSpec
    /// `on_key` only sees keys the focused control did not handle, so
    /// with the name field focused Space types and → does not step
    /// the stream out from under the caret; after blur, Space pauses
    /// again and stepping onto the final chunk hands over to the
    /// timed edit instead of stranding in Held at 100%.
    #[test]
    fn space_types_in_focused_field_and_only_pauses_when_unfocused() {
        let mut s = init();
        s.scene = DemoScene::Travel;
        s.scene = DemoScene::Travel;
        s.phase = Phase::Held;
        push_up_to(&mut s, program::PROGRAM.len() * 93 / 100);
        let mut rt = Runtime::new(
            s,
            view,
            (1240.0, 820.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.poll = Some(poll);
        rt.on_key = Some(on_key);
        rt.frame(0.0);
        let name_key = draft_of(&rt, "name");
        tap_scrolled(&mut rt, "Input@nameInput");
        assert!(focused(&rt).contains("Input@nameInput"));
        let sent_before = rt.state.sent;
        type_text(&mut rt, "A B");
        assert!(
            rt.state.ui.edits[&name_key].text.ends_with("A B"),
            "space typed into the focused field: {:?}",
            rt.state.ui.edits[&name_key].text
        );
        assert_eq!(rt.state.phase, Phase::Held, "typing did not pause/resume");
        assert_eq!(
            rt.state.sent, sent_before,
            "typing did not advance the stream"
        );
        // Blur: shortcuts reach the app again.
        rt.update(|_: &mut State, tx: &mut Tx| tx.blur());
        rt.frame(1.0 / 60.0);
        press(&mut rt, rune::Key::Text(" ".into()));
        assert_eq!(
            rt.state.phase,
            Phase::Streaming,
            "Space resumes when unfocused"
        );
        press(&mut rt, rune::Key::Text(" ".into()));
        assert_eq!(rt.state.phase, Phase::Held, "Space pauses again");
        // Step (unfocused) onto the final chunk.
        for _ in 0..200 {
            if rt.state.sent >= program::PROGRAM.len() {
                break;
            }
            press(&mut rt, rune::Key::Right);
        }
        assert_eq!(rt.state.sent, program::PROGRAM.len());
        assert!(
            matches!(rt.state.phase, Phase::Streaming | Phase::EditPending(_)),
            "final step hands over to the timed edit path, got {:?}",
            rt.state.phase
        );
        run_hands_off(&mut rt, 5000);
        assert_eq!(
            rt.state.phase,
            Phase::Done,
            "model edit applied after stepping to the end"
        );
    }

    /// Steady-state CPU guard, unit level: `next_poll_in` is the ONLY
    /// source of `wake_after` calls, so it must return `None` in every
    /// at-rest phase (Done/Idle/Held with nothing loading) and must
    /// never return a zero/near-zero delay while work is pending. A
    /// perpetual wake here is a perpetual timer in the windowed shell:
    /// every wake is a poll turn and, uncovered, a redraw request.
    #[test]
    fn next_poll_in_is_none_at_rest_and_floored_while_streaming() {
        use std::time::Duration;
        let t = 10.0;
        let mut s = init();
        s.scene = DemoScene::Travel;
        for phase in [Phase::Done, Phase::Idle, Phase::Held] {
            s.phase = phase;
            assert_eq!(
                next_poll_in(&s, t),
                None,
                "{phase:?} at rest must schedule no wake"
            );
        }
        // Streaming: the 50 ms chunk cadence, and past-due deadlines
        // floor at MIN_WAKE instead of collapsing to zero.
        s.phase = Phase::Streaming;
        s.next_at = t + 0.05;
        assert_eq!(next_poll_in(&s, t), Some(Duration::from_millis(50)));
        s.next_at = t - 5.0;
        assert_eq!(
            next_poll_in(&s, t),
            Some(MIN_WAKE),
            "past-due streaming deadline floors, never zero"
        );
        s.next_at = t + 0.001;
        assert_eq!(
            next_poll_in(&s, t),
            Some(MIN_WAKE),
            "near-due streaming deadline floors, never near-zero"
        );
        // EditPending: remaining time when far, floored when due.
        s.phase = Phase::EditPending(t + 2.5);
        assert_eq!(next_poll_in(&s, t), Some(Duration::from_millis(2500)));
        s.phase = Phase::EditPending(t - 1.0);
        assert_eq!(
            next_poll_in(&s, t),
            Some(MIN_WAKE),
            "past-due edit deadline floors, never zero"
        );
        assert!(MIN_WAKE >= Duration::from_millis(30));
    }

    /// Steady-state CPU guard, runtime level: after the replay reaches
    /// Done hands-off and framework animations settle, the runtime
    /// must hold no pending wake at all — and producing further frames
    /// by hand must not schedule one. Same for the Idle start state.
    /// (Animations schedule their own short wakes while settling;
    /// once settled, our poll must add none.)
    #[test]
    fn done_and_idle_steady_states_schedule_no_wake() {
        fn settle(rt: &mut Runtime<State>) {
            for _ in 0..2000 {
                match rt.next_wake() {
                    Some(w) => {
                        rt.frame(w.as_secs_f64().max(1.0 / 60.0));
                    }
                    None => break,
                }
            }
        }
        let mut rt = replay_runtime();
        rt.frame(0.0);
        run_hands_off(&mut rt, 5000);
        assert_eq!(rt.state.phase, Phase::Done);
        settle(&mut rt);
        assert!(
            rt.next_wake().is_none(),
            "Done at steady state holds no wake: {:?}",
            rt.next_wake()
        );
        rt.frame(5.0);
        rt.frame(5.0);
        assert!(
            rt.next_wake().is_none(),
            "extra Done frames schedule no wake: {:?}",
            rt.next_wake()
        );
        assert_eq!(rt.state.phase, Phase::Done);

        let s = State {
            phase: Phase::Idle,
            scene: DemoScene::Travel,
            ..Default::default()
        };
        let mut rt = Runtime::new(
            s,
            view,
            (1240.0, 820.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.poll = Some(poll);
        rt.frame(0.0);
        settle(&mut rt);
        assert!(
            rt.next_wake().is_none(),
            "Idle at steady state holds no wake: {:?}",
            rt.next_wake()
        );
        rt.frame(5.0);
        assert!(
            rt.next_wake().is_none(),
            "extra Idle frames schedule no wake"
        );
    }

    #[test]
    fn headless_midstream_typing_survives_stream_and_edit() {
        let mut s = State {
            ui: travel_ui(),
            phase: Phase::Held,
            sent: 0,
            next_at: 0.0,
            edit_at: 0.0,
            last_event: String::new(),
            scene: DemoScene::Travel,
            ..Default::default()
        };
        // Stream most of the program (form present), hold before the end.
        push_up_to(&mut s, program::PROGRAM.len() * 93 / 100);
        assert!(
            s.ui.controller
                .field_instances()
                .iter()
                .any(|i| i.form.as_deref() == Some("prefs") && i.name == "name"),
            "form field present mid-stream: {:?}",
            s.ui.controller.collect_field_keys()
        );
        // Normal laptop viewport: reach the form by scrolling, not by
        // enlarging the window.
        let mut rt = Runtime::new(
            s,
            view,
            (1240.0, 820.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        let name_key = draft_of(&rt, "name");
        let email_key = draft_of(&rt, "email");
        tap_scrolled(&mut rt, "Input@nameInput");
        assert!(
            focused(&rt).contains("Input@nameInput"),
            "runtime focus on name input: {}",
            focused(&rt)
        );
        type_text(&mut rt, "ZZ");
        let draft = rt.state.ui.edits[&name_key].text.clone();
        assert!(draft.contains("ZZ"), "typed text in draft: {draft:?}");
        let caret = rt.state.ui.edits[&name_key].focus;
        assert_eq!(caret, draft.len(), "caret at end after typing");
        // Finish the stream, then apply the incremental model edit.
        rt.update(|st: &mut State, _: &mut Tx| {
            push_up_to(st, program::PROGRAM.len());
            st.ui.controller.apply_edit(program::EDIT_PATCH);
            st.ui.sync_edits();
        });
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert!(
            focused(&rt).contains("Input@nameInput"),
            "runtime focus retained across stream end + edit: {}",
            focused(&rt)
        );
        let edit = rt.state.ui.edits.get(&name_key).expect("draft after edit");
        assert_eq!(edit.text, draft, "draft survives stream end + model edit");
        assert_eq!(edit.focus, caret, "caret preserved across commits");
        // Type a distinct suffix AFTER the update with no re-click: it
        // must land in the still-focused field at the caret.
        type_text(&mut rt, "!");
        let after = rt.state.ui.edits[&name_key].text.clone();
        assert_eq!(after, format!("{draft}!"), "suffix landed in focused field");
        let val = rt.state.ui.controller.field_value(Some("prefs"), "name");
        assert!(
            format!("{val:?}").contains("!"),
            "runtime value updated: {val:?}"
        );
        // Non-end caret: Home, Right x2, insert "q" mid-text.
        press(&mut rt, rune::Key::Home);
        press(&mut rt, rune::Key::Right);
        press(&mut rt, rune::Key::Right);
        type_text(&mut rt, "q");
        let mid = rt.state.ui.edits[&name_key].text.clone();
        assert_eq!(
            mid.as_bytes()[2],
            b'q',
            "mid-text insertion at caret: {mid:?}"
        );
        assert_eq!(
            rt.state.ui.edits[&name_key].focus, 3,
            "caret after inserted char"
        );
        // Tab routing moves focus to the next field (email); typing goes there.
        press(&mut rt, rune::Key::Tab);
        assert!(
            focused(&rt).contains("Input@emailInput"),
            "Tab routed focus to email input: {}",
            focused(&rt)
        );
        type_text(&mut rt, "a@b.co");
        assert_eq!(rt.state.ui.edits[&email_key].text, "a@b.co");
        assert_eq!(
            rt.state.ui.edits[&name_key].text, mid,
            "name draft unchanged while typing in email"
        );
    }

    #[test]
    fn headless_validation_gate_select_and_modal() {
        let mut s = State {
            ui: travel_ui(),
            phase: Phase::Held,
            sent: 0,
            next_at: 0.0,
            edit_at: 0.0,
            last_event: String::new(),
            scene: DemoScene::Travel,
            ..Default::default()
        };
        push_up_to(&mut s, program::PROGRAM.len());
        // Normal 1240x820 window: every target is reached by scrolling
        // the generated pane with real wheel events.
        let mut rt = Runtime::new(
            s,
            view,
            (1240.0, 820.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        // Invalid email blocks submission and shows the runtime's message.
        tap_scrolled(&mut rt, "Input@emailInput");
        type_text(&mut rt, "bad");
        tap_scrolled(&mut rt, "Button@saveBtn");
        assert!(
            has_label(&rt, |n| n.contains("valid email")),
            "validation message shown: errors={:?}",
            rt.state.ui.field_errors
        );
        assert!(
            rt.state.ui.submissions.is_empty(),
            "invalid submit recorded nothing"
        );
        assert!(
            !has_label(&rt, |n| n == "Preferences saved"),
            "no success callout yet"
        );
        // Fix the email: clear with backspaces, type a valid address, save.
        tap_scrolled(&mut rt, "Input@emailInput");
        for _ in 0..3 {
            press(&mut rt, rune::Key::Backspace);
        }
        type_text(&mut rt, "a@b.co");
        tap_scrolled(&mut rt, "Button@saveBtn");
        assert_eq!(
            rt.state.ui.submissions.len(),
            1,
            "validated submission recorded: {:?}",
            rt.state.ui.submissions
        );
        assert!(
            has_label(&rt, |n| n == "Preferences saved"),
            "success callout via @Set"
        );
        // Select: open it, choose "Family of four".
        tap_scrolled(&mut rt, "travelersSelect#0/trigger");
        // Let the newly inserted options finish their entrance
        // animation before clicking (presented rects overlap neighbors
        // mid-animation).
        for _ in 0..16 {
            rt.frame(1.0 / 60.0);
        }
        tap_scrolled(&mut rt, "option#2");
        assert_eq!(
            rt.state
                .ui
                .controller
                .field_value(Some("prefs"), "travelers"),
            openui_lang::Value::Str("4".into())
        );
        // Modal overlay: details button opens it; Escape closes it.
        tap_scrolled(&mut rt, "Button@detailsBtn");
        rt.frame(1.0 / 60.0);
        assert!(
            has_label(&rt, |n| n.starts_with("Arrive at Kansai Airport at 11:40")),
            "modal content shown"
        );
        press(&mut rt, rune::Key::Escape);
        assert!(
            !has_label(&rt, |n| n.starts_with("Arrive at Kansai Airport at 11:40")),
            "Escape closed the modal"
        );
        // Reopen and close via the content Close button (@Set false).
        tap_scrolled(&mut rt, "Button@detailsBtn");
        rt.frame(1.0 / 60.0);
        assert!(
            has_label(&rt, |n| n.starts_with("Arrive at Kansai Airport at 11:40")),
            "modal reopened"
        );
        tap(&mut rt, "Button@modalCloseBtn");
        rt.frame(1.0 / 60.0);
        assert!(
            !has_label(&rt, |n| n.starts_with("Arrive at Kansai Airport at 11:40")),
            "Close button closed the modal"
        );
    }

    /// Spawn the loopback fixture server (`--port 0`) and return its
    /// base URL and child handle. The binary sits next to the test
    /// binary's debug dir; it is built incrementally on demand so a
    /// stale sibling from an earlier build is never reused.
    fn spawn_fixture() -> (String, std::process::Child) {
        use std::io::{BufRead, BufReader};
        use std::process::{Command, Stdio};
        // Locate the sibling fixture binary without assuming a plain
        // target/debug layout: CARGO_BIN_EXE when cargo provides it,
        // else walk up from this test binary, else build on demand.
        // (A plain `cargo test -p travel-workbench` from a clean
        // target does not leave target/debug/fixture_server behind.)
        fn find_fixture() -> Option<std::path::PathBuf> {
            if let Some(p) = option_env!("CARGO_BIN_EXE_fixture_server") {
                let p = std::path::PathBuf::from(p);
                if p.exists() {
                    return Some(p);
                }
            }
            let bin = format!("fixture_server{}", std::env::consts::EXE_SUFFIX);
            let exe = std::env::current_exe().expect("test exe");
            for anc in exe.ancestors() {
                let cand = anc.join(&bin);
                if cand.exists() {
                    return Some(cand);
                }
            }
            let mut root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
            root.pop();
            root.pop();
            let debug = root.join("target").join("debug").join(&bin);
            if debug.exists() {
                return Some(debug);
            }
            None
        }
        // Always run the (incremental) build first: a sibling
        // binary left in target/ by an earlier build may be stale
        // relative to the fixture sources, and reusing it makes
        // network tests hunt ghosts. When nothing changed this is
        // a cargo no-op; when sources moved it rebuilds in place.
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
        let status = Command::new(&cargo)
            .args(["build", "-p", "travel-workbench", "--bin", "fixture_server"])
            .status()
            .expect("build fixture_server on demand");
        assert!(status.success(), "fixture_server build failed");
        let server = find_fixture();
        let server = server.unwrap_or_else(|| {
            panic!(
                "fixture_server binary not found and build did not place it;                  run `cargo build -p travel-workbench --bin fixture_server` first"
            )
        });
        let mut child = Command::new(server)
            .arg("--port")
            .arg("0")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn fixture server");
        let stdout = child.stdout.take().expect("server stdout");
        let mut line = String::new();
        BufReader::new(stdout)
            .read_line(&mut line)
            .expect("read listening line");
        let port = line
            .trim()
            .rsplit(':')
            .next()
            .expect("port in listening line")
            .to_string();
        (format!("http://127.0.0.1:{port}"), child)
    }

    /// Pump transport events (the headless Runtime does not run the
    /// windowed poll callback) until `pred` holds or the real-time
    /// budget runs out. Returns the final predicate value.
    fn pump_until(
        rt: &mut Runtime<State>,
        pred: impl Fn(&State) -> bool,
        budget: std::time::Duration,
    ) -> bool {
        let start = std::time::Instant::now();
        loop {
            rt.update(|st: &mut State, _: &mut Tx| {
                pump_network(st);
            });
            rt.frame(1.0 / 60.0);
            if pred(&rt.state) {
                return true;
            }
            if start.elapsed() >= budget {
                return pred(&rt.state);
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    }

    #[test]
    fn headless_network_typing_cancel_and_failure_keep_ui() {
        let (base, mut server) = spawn_fixture();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut s = State {
                ui: travel_ui(),
                phase: Phase::Idle,
                sent: 0,
                next_at: 0.0,
                edit_at: 0.0,
                last_event: String::new(),
                scene: DemoScene::Travel,
                ..Default::default()
            };
            s.endpoint = TextEdit::new(format!("{base}/raw"));
            let mut rt = Runtime::new(
                s,
                view,
                (1240.0, 820.0),
                Env {
                    system_dark: true,
                    scale: 1.0,
                },
            );
            rt.frame(0.0);
            rt.update(|st: &mut State, _: &mut Tx| connect(st));
            assert_eq!(rt.state.mode, Mode::Network);
            // Wait until the streamed form exists, then type while the
            // rest of the /raw stream is still in flight.
            let form_ready = pump_until(
                &mut rt,
                |st| {
                    st.ui
                        .controller
                        .field_instances()
                        .iter()
                        .any(|i| i.form.as_deref() == Some("prefs") && i.name == "name")
                },
                std::time::Duration::from_secs(15),
            );
            assert!(form_ready, "network stream produced the prefs form");
            let name_key = draft_of(&rt, "name");
            tap_scrolled(&mut rt, "Input@nameInput");
            assert!(
                focused(&rt).contains("Input@nameInput"),
                "runtime focus on name input during transport: {}",
                focused(&rt)
            );
            type_text(&mut rt, "Z");
            let during = rt.state.ui.edits[&name_key].text.clone();
            assert!(during.contains('Z'), "typed during stream: {during:?}");
            // Stream completes (raw EOF ends it); the draft and focus
            // must survive the later commits.
            let done = pump_until(
                &mut rt,
                |st| st.net_done || st.net_error.is_some(),
                std::time::Duration::from_secs(15),
            );
            assert!(done, "stream reached a terminal state");
            assert!(
                rt.state.net_error.is_none(),
                "clean stream, no error: {:?}",
                rt.state.net_error
            );
            assert!(rt.state.net_done, "stream marked done");
            assert!(
                focused(&rt).contains("Input@nameInput"),
                "focus retained after stream end: {}",
                focused(&rt)
            );
            assert_eq!(
                rt.state.ui.edits[&name_key].text, during,
                "draft survives stream completion"
            );
            type_text(&mut rt, "!");
            assert_eq!(
                rt.state.ui.edits[&name_key].text,
                format!("{during}!"),
                "typing continues in the same field after transport"
            );
            let kept = rt.state.ui.edits[&name_key].text.clone();

            // Cancel/restart fencing: start a new stream, cancel it at
            // once; nothing stale may mutate the current document.
            rt.update(|st: &mut State, _: &mut Tx| {
                st.endpoint = TextEdit::new(format!("{base}/raw"));
                connect(st);
                stop_network(st);
            });
            let fenced = pump_until(
                &mut rt,
                |st| st.mode == Mode::Network && st.transport.is_none(),
                std::time::Duration::from_secs(5),
            );
            assert!(fenced, "cancelled stream is no longer live");
            std::thread::sleep(std::time::Duration::from_millis(300));
            rt.update(|st: &mut State, _: &mut Tx| {
                pump_network(st);
            });
            rt.frame(1.0 / 60.0);
            assert_eq!(
                rt.state.ui.edits[&name_key].text, kept,
                "cancelled stream did not mutate the document"
            );
            assert_eq!(
                rt.state.ui.controller.tree().map(|t| t.name.as_str()),
                Some("Stack"),
                "prior UI intact after cancel"
            );

            // Network failure leaves the usable prior UI in place.
            rt.update(|st: &mut State, _: &mut Tx| {
                st.endpoint = TextEdit::new(format!("{base}/fail"));
                connect(st);
            });
            let failed = pump_until(
                &mut rt,
                |st| st.net_error.is_some(),
                std::time::Duration::from_secs(15),
            );
            assert!(failed, "HTTP 500 surfaced as a transport error");
            assert_eq!(
                rt.state.ui.edits[&name_key].text, kept,
                "draft intact after network failure"
            );
            assert_eq!(
                rt.state.ui.controller.tree().map(|t| t.name.as_str()),
                Some("Stack"),
                "prior UI intact after network failure"
            );
        }));
        let _ = server.kill();
        let _ = server.wait();
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
    }

    /// Staged adoption + finish semantics over real transport:
    /// partial-then-disconnect streams never adopt (typed prior form
    /// stays usable), while clean /raw EOF and SSE done both finish
    /// the controller (finished, not streaming, queries resolved,
    /// last source retained, dirty draft preserved).
    #[test]
    fn headless_network_staged_failure_and_finish_semantics() {
        let (base, mut server) = spawn_fixture();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut s = State {
                ui: travel_ui(),
                phase: Phase::Held,
                sent: 0,
                next_at: 0.0,
                edit_at: 0.0,
                last_event: String::new(),
                scene: DemoScene::Travel,
                ..Default::default()
            };
            push_up_to(&mut s, program::PROGRAM.len());
            let mut rt = Runtime::new(
                s,
                view,
                (1240.0, 820.0),
                Env {
                    system_dark: true,
                    scale: 1.0,
                },
            );
            rt.frame(0.0);
            let name_key = draft_of(&rt, "name");
            tap_scrolled(&mut rt, "Input@nameInput");
            type_text(&mut rt, "ZQ");
            assert_eq!(rt.state.ui.edits[&name_key].text, "AlexZQ");
            let retained_source = rt.state.ui.controller.source().to_string();

            // 1) SSE partial statement then EOF without done: staged
            // doc never becomes usable, prior typed form untouched.
            rt.update(|st: &mut State, _: &mut Tx| {
                st.endpoint = TextEdit::new(format!("{base}/partial-sse"));
                connect(st);
            });
            assert!(
                pump_until(
                    &mut rt,
                    |st| st.net_error.is_some(),
                    std::time::Duration::from_secs(15)
                ),
                "partial SSE surfaced an error"
            );
            assert_eq!(
                rt.state.ui.controller.source(),
                retained_source,
                "prior source retained after staged failure"
            );
            assert_eq!(
                rt.state.ui.controller.tree().map(|t| t.name.as_str()),
                Some("Stack"),
                "prior UI tree retained"
            );
            assert_eq!(
                rt.state.ui.edits[&name_key].text, "AlexZQ",
                "typed draft intact"
            );
            assert!(
                focused(&rt).contains("Input@nameInput"),
                "focus retained on prior form: {}",
                focused(&rt)
            );
            type_text(&mut rt, "!");
            assert_eq!(rt.state.ui.edits[&name_key].text, "AlexZQ!");

            // 2) Raw partial EOF: clean transport end, unusable doc —
            // same retention, reported as an error (not accepted).
            rt.update(|st: &mut State, _: &mut Tx| {
                st.endpoint = TextEdit::new(format!("{base}/raw-partial"));
                connect(st);
            });
            assert!(
                pump_until(
                    &mut rt,
                    |st| st.net_done && st.net_error.is_some(),
                    std::time::Duration::from_secs(15)
                ),
                "raw partial EOF reported honestly"
            );
            assert_eq!(rt.state.ui.edits[&name_key].text, "AlexZQ!");
            assert_eq!(
                rt.state.ui.controller.source(),
                retained_source,
                "raw-partial did not replace prior source"
            );

            // 3) Clean /raw EOF finishes the controller: finished, not
            // streaming, query resolved (hotel data in tree), source
            // retained, dirty draft preserved through adoption.
            rt.update(|st: &mut State, _: &mut Tx| {
                st.endpoint = TextEdit::new(format!("{base}/raw"));
                connect(st);
            });
            assert!(
                pump_until(
                    &mut rt,
                    |st| st.net_done
                        && st.ui.controller.finished()
                        && !st.ui.controller.is_streaming(),
                    std::time::Duration::from_secs(20)
                ),
                "raw EOF finished the controller"
            );
            assert!(
                rt.state.ui.controller.source().contains("modalCloseBtn"),
                "last source retained after finish"
            );
            assert_eq!(
                rt.state.ui.controller.pending_fetch_count(),
                0,
                "deferred host query resolved at finish"
            );
            assert!(
                has_label(&rt, |n| n == "Hotel Sakura Inn"),
                "query data visible after finish"
            );
            assert_eq!(
                rt.state.ui.edits[&name_key].text, "AlexZQ!",
                "dirty draft survives adoption + finish"
            );

            // 4) SSE done finishes the same way (deltas + edit + done).
            rt.update(|st: &mut State, _: &mut Tx| {
                st.endpoint = TextEdit::new(format!("{base}/sse"));
                connect(st);
            });
            assert!(
                pump_until(
                    &mut rt,
                    |st| st.net_done
                        && st.ui.controller.finished()
                        && !st.ui.controller.is_streaming(),
                    std::time::Duration::from_secs(20)
                ),
                "SSE done finished the controller"
            );
            assert!(
                rt.state.net_error.is_none(),
                "clean SSE: {:?}",
                rt.state.net_error
            );
            assert_eq!(rt.state.ui.edits[&name_key].text, "AlexZQ!");
            assert!(
                rt.state.ui.controller.source().contains("modalCloseBtn"),
                "SSE last source retained"
            );
        }));
        let _ = server.kill();
        let _ = server.wait();
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
    }

    /// Groves adoption repro (unit level): a dirty draft must stay
    /// canonical-equal after staged adoption — editor, controller
    /// field value, and $binding all agree; pristine fields follow
    /// the replacement document.
    #[test]
    fn adoption_transplants_canonical_typed_values() {
        let mut s = State {
            ui: travel_ui(),
            phase: Phase::Held,
            sent: 0,
            next_at: 0.0,
            edit_at: 0.0,
            last_event: String::new(),
            scene: DemoScene::Travel,
            ..Default::default()
        };
        push_up_to(&mut s, program::PROGRAM.len());
        let inst =
            s.ui.controller
                .field_instances()
                .into_iter()
                .find(|i| i.name == "name")
                .expect("name field");
        let email_before =
            s.ui.controller
                .field_instances()
                .into_iter()
                .find(|i| i.name == "email")
                .expect("email field");
        let email_text_before = s.ui.controller.field_text_for(&email_before);
        s.ui.edits
            .get_mut(&inst.draft_key)
            .expect("name draft")
            .replace_text("USER_CANARY");
        s.ui.on_field_typed(
            inst.form.as_deref(),
            &inst.component,
            &inst.name,
            &inst.draft_key,
            inst.bind.as_deref(),
        );
        assert_eq!(s.ui.controller.field_text_for(&inst), "USER_CANARY");
        // Staged adoption of the identical program text.
        s.staged = Some(journal::controller());
        feed_text(&mut s, program::PROGRAM);
        assert!(s.staged.is_none(), "staged doc adopted");
        finish_document(&mut s);
        assert!(s.ui.controller.finished());
        assert_eq!(
            s.ui.edits[&inst.draft_key].text, "USER_CANARY",
            "visible draft retained"
        );
        let adopted =
            s.ui.controller
                .field_instances()
                .into_iter()
                .find(|i| i.name == "name")
                .expect("name field after adoption");
        assert_eq!(
            s.ui.controller.field_text_for(&adopted),
            "USER_CANARY",
            "canonical field value agrees with visible draft"
        );
        assert_eq!(
            s.ui.controller.state_value("$name"),
            openui_lang::Value::Str("USER_CANARY".into()),
            "$binding agrees after adoption"
        );
        assert_eq!(
            s.ui.controller.field_value(Some("prefs"), "name"),
            openui_lang::Value::Str("USER_CANARY".into()),
            "submission slot agrees"
        );
        let email_after =
            s.ui.controller
                .field_instances()
                .into_iter()
                .find(|i| i.name == "email")
                .expect("email after adoption");
        assert_eq!(
            s.ui.controller.field_text_for(&email_after),
            email_text_before,
            "pristine field follows the replacement document"
        );
    }

    /// Intentional finished null/rootless documents adopt cleanly
    /// (prior UI cleared, no error); incomplete staged chunks do not.
    #[test]
    fn finished_intentional_null_adopts_and_clears() {
        let mut s = State {
            ui: travel_ui(),
            phase: Phase::Held,
            sent: 0,
            next_at: 0.0,
            edit_at: 0.0,
            last_event: String::new(),
            scene: DemoScene::Travel,
            ..Default::default()
        };
        push_up_to(&mut s, program::PROGRAM.len());
        assert!(s.ui.controller.tree().is_some());
        s.staged = Some(openui_rune::Controller::new());
        feed_text(&mut s, "root = null\n");
        finish_document(&mut s);
        assert!(
            s.ui.controller.tree().is_none(),
            "intentional finished null must clear prior document"
        );
        assert!(s.ui.controller.finished());
        assert!(s.net_error.is_none(), "no error: {:?}", s.net_error);
        assert!(!s.net_incomplete);
        assert!(!s.net_prior_retained);
    }

    /// Runtime-level: typing survives a final-only SSE adoption with
    /// canonical agreement and a real submission; a final null then
    /// clears the document without error.
    #[test]
    fn headless_network_final_adoption_and_null() {
        let (base, mut server) = spawn_fixture();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut s = State {
                ui: travel_ui(),
                phase: Phase::Held,
                sent: 0,
                next_at: 0.0,
                edit_at: 0.0,
                last_event: String::new(),
                scene: DemoScene::Travel,
                ..Default::default()
            };
            push_up_to(&mut s, program::PROGRAM.len());
            let mut rt = Runtime::new(
                s,
                view,
                (1240.0, 820.0),
                Env {
                    system_dark: true,
                    scale: 1.0,
                },
            );
            rt.frame(0.0);
            let name_key = draft_of(&rt, "name");
            tap_scrolled(&mut rt, "Input@nameInput");
            type_text(&mut rt, "Z");
            let email_key = draft_of(&rt, "email");
            tap_scrolled(&mut rt, "Input@emailInput");
            type_text(&mut rt, "a@b.co");
            tap_scrolled(&mut rt, "Input@nameInput");
            assert_eq!(rt.state.ui.edits[&name_key].text, "AlexZ");
            assert_eq!(rt.state.ui.edits[&email_key].text, "a@b.co");
            // Named-final adoption over real transport.
            rt.update(|st: &mut State, _: &mut Tx| {
                st.endpoint = TextEdit::new(format!("{base}/final"));
                connect(st);
            });
            assert!(
                pump_until(
                    &mut rt,
                    |st| st.net_done && st.ui.controller.finished(),
                    std::time::Duration::from_secs(20)
                ),
                "final adoption finished"
            );
            assert!(rt.state.net_error.is_none(), "{:?}", rt.state.net_error);
            assert_eq!(
                rt.state.ui.controller.state_value("$name"),
                openui_lang::Value::Str("AlexZ".into()),
                "canonical $name survived final adoption"
            );
            assert_eq!(rt.state.ui.edits[&name_key].text, "AlexZ");
            // Real submission agrees with the visible drafts.
            tap_scrolled(&mut rt, "Button@saveBtn");
            assert_eq!(rt.state.ui.submissions.len(), 1, "saved after adoption");
            let fields = &rt.state.ui.submissions[0]["fields"];
            assert_eq!(fields["name"], "AlexZ", "payload name: {fields}");
            assert_eq!(fields["email"], "a@b.co", "payload email: {fields}");
            // Focused typing afterwards still converges.
            tap_scrolled(&mut rt, "Input@nameInput");
            type_text(&mut rt, "!");
            assert_eq!(
                rt.state.ui.controller.state_value("$name"),
                openui_lang::Value::Str("AlexZ!".into())
            );
            // Intentional final null clears the document, no error.
            rt.update(|st: &mut State, _: &mut Tx| {
                st.endpoint = TextEdit::new(format!("{base}/final-null"));
                connect(st);
            });
            assert!(
                pump_until(
                    &mut rt,
                    |st| st.net_done && st.ui.controller.finished(),
                    std::time::Duration::from_secs(20)
                ),
                "final null finished"
            );
            assert!(rt.state.net_error.is_none(), "{:?}", rt.state.net_error);
            assert!(
                rt.state.ui.controller.tree().is_none(),
                "intentional null cleared stale UI"
            );
        }));
        let _ = server.kill();
        let _ = server.wait();
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
    }

    /// Acceptance gate, parameterized: malformed finished sources
    /// (parser dropped every statement) are rejected; clean parses
    /// with no tree (null/rootless/empty/conditional-null) accept.
    /// `!parse_incomplete` alone is NOT clean evidence — the pinned
    /// tolerant parser recovers silently from `root = @@@`.
    #[test]
    fn adoption_acceptance_distinguishes_malformed_from_clean_empty() {
        let cases: &[(&str, bool)] = &[
            ("root = @@@\n", false),
            ("$x = \"unterminated", false),
            ("root = null\n", true),
            ("$x = 1\n", true),
            ("// just a comment\n", true),
            ("", true),
            ("$flag = false\nroot = $flag ? null : null\n", true),
            // Valid unsupported component: clean parse, never a
            // malformed rejection (nested it retains a diagnostic tree).
            ("root = MissingComp()\n", true),
            ("root = Stack([MissingComp()])\n", true),
            ("root = TextContent(\"hi\", \"default\")\n", true),
        ];
        for (src, accept) in cases {
            let mut c = openui_rune::Controller::new();
            c.set_source(src, true);
            assert_eq!(
                adoption_acceptable(&c, true),
                *accept,
                "acceptance for {src:?} (clean_empty={} incomplete={} problems={})",
                c.finished_clean_empty(),
                c.parse_incomplete(),
                c.problems().len()
            );
            assert!(
                adoption_acceptable(&c, true) || !c.finished_clean_empty() || c.tree().is_some(),
                "rejected sources are never clean-empty: {src:?}"
            );
        }
        // Mid-stream (not finished): clean-empty evidence never applies.
        let mut c = openui_rune::Controller::new();
        c.set_source("root = null\n", false);
        assert!(
            !c.finished_clean_empty(),
            "unfinished null is not clean-empty yet"
        );
    }

    /// Malformed finished documents over real transport (named final
    /// and raw EOF) must retain the prior typed UI exactly: tree,
    /// editor draft, canonical $binding, and focus.
    #[test]
    fn headless_network_malformed_final_and_raw_retain_prior_ui() {
        let (base, mut server) = spawn_fixture();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut s = State {
                ui: travel_ui(),
                phase: Phase::Held,
                sent: 0,
                next_at: 0.0,
                edit_at: 0.0,
                last_event: String::new(),
                scene: DemoScene::Travel,
                ..Default::default()
            };
            push_up_to(&mut s, program::PROGRAM.len());
            let mut rt = Runtime::new(
                s,
                view,
                (1240.0, 820.0),
                Env {
                    system_dark: true,
                    scale: 1.0,
                },
            );
            rt.frame(0.0);
            let name_key = draft_of(&rt, "name");
            tap_scrolled(&mut rt, "Input@nameInput");
            type_text(&mut rt, "Z");
            assert_eq!(rt.state.ui.edits[&name_key].text, "AlexZ");
            let prior_source = rt.state.ui.controller.source().to_string();
            for route in ["/final-malformed", "/raw-malformed"] {
                rt.update(|st: &mut State, _: &mut Tx| {
                    st.endpoint = TextEdit::new(format!("{base}{route}"));
                    connect(st);
                });
                assert!(
                    pump_until(
                        &mut rt,
                        |st| st.net_done && st.net_error.is_some(),
                        std::time::Duration::from_secs(20)
                    ),
                    "{route} reached terminal rejection"
                );
                assert_eq!(
                    rt.state.ui.controller.tree().map(|t| t.name.as_str()),
                    Some("Stack"),
                    "{route}: prior tree retained"
                );
                assert_eq!(
                    rt.state.ui.controller.source(),
                    prior_source,
                    "{route}: prior source retained"
                );
                assert_eq!(
                    rt.state.ui.edits[&name_key].text, "AlexZ",
                    "{route}: typed draft retained"
                );
                assert_eq!(
                    rt.state.ui.controller.state_value("$name"),
                    openui_lang::Value::Str("AlexZ".into()),
                    "{route}: canonical $name retained"
                );
                assert!(
                    rt.state.net_prior_retained,
                    "{route}: status tracks prior-retained"
                );
                assert!(
                    focused(&rt).contains("Input@nameInput"),
                    "{route}: focus retained: {}",
                    focused(&rt)
                );
            }
            // Still fully usable after both rejections.
            type_text(&mut rt, "!");
            assert_eq!(
                rt.state.ui.controller.state_value("$name"),
                openui_lang::Value::Str("AlexZ!".into()),
                "typing converges after malformed rejections"
            );
        }));
        let _ = server.kill();
        let _ = server.wait();
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
    }

    fn complete_runtime(scene: DemoScene, size: (f32, f32)) -> Runtime<State> {
        let mut s = init();
        switch_scene(&mut s, scene);
        s.source_open = true;
        let total = s.source().len();
        push_up_to(&mut s, total);
        s.phase = Phase::Done;
        let mut rt = Runtime::new(
            s,
            view,
            size,
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        rt
    }

    fn node_bounds(node: &serde_json::Value) -> Option<[f64; 4]> {
        node.get("bounds")?.as_array().and_then(|a| {
            let v: Vec<f64> = a.iter().filter_map(|x| x.as_f64()).collect();
            if v.len() == 4 {
                Some([v[0], v[1], v[2], v[3]])
            } else {
                None
            }
        })
    }

    fn find_by_key<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
        if node.get("key").and_then(|v| v.as_str()) == Some(key) {
            return Some(node);
        }
        node.get("children")?
            .as_array()?
            .iter()
            .find_map(|c| find_by_key(c, key))
    }

    fn bounds_by_key(root: &serde_json::Value, key: &str) -> [f64; 4] {
        let node = find_by_key(root, key).unwrap_or_else(|| panic!("a11y node with key {key}"));
        node_bounds(node).unwrap_or_else(|| panic!("bounds for {key}"))
    }

    fn find_by_name<'a>(
        node: &'a serde_json::Value,
        pred: &dyn Fn(&str) -> bool,
    ) -> Option<&'a serde_json::Value> {
        if let Some(name) = node.get("name").and_then(|v| v.as_str())
            && pred(name)
        {
            return Some(node);
        }
        node.get("children")?
            .as_array()?
            .iter()
            .find_map(|c| find_by_name(c, pred))
    }

    /// Regression (PR #3 real-window check): the first source line
    /// painted over the "N / N bytes received" header in both scenes.
    /// The old justify_end column overflowed upward whenever the
    /// rendered lines were taller than the pane. The lines now live
    /// in a bottom-sticking scroll viewport below the headers, which
    /// clips on both axes; assert the layout separation, the
    /// viewport-inside-pane containment, and that the tail really
    /// renders flush at the viewport bottom at wide, narrow and
    /// short window sizes.
    #[test]
    fn source_pane_viewport_sits_below_header_and_sticks_to_bottom() {
        for scene in [DemoScene::Travel, DemoScene::Analyst, DemoScene::Gallery] {
            for size in [
                (1240.0, 820.0),
                (700.0, 820.0),
                (1240.0, 600.0),
                (700.0, 600.0),
            ] {
                let rt = complete_runtime(scene, size);
                let tree = rt.accessibility_json();
                let pane = bounds_by_key(&tree, "source-inspector");
                let viewport = bounds_by_key(&tree, "source-lines");
                let bytes_node = find_by_key(&tree, "source-meta")
                    .unwrap_or_else(|| panic!("bytes line {scene:?}@{size:?}"));
                let bytes = node_bounds(bytes_node).expect("bytes bounds");
                assert!(
                    bytes[1] + bytes[3] <= viewport[1] + 1.0,
                    "{scene:?}@{size:?}: bytes line (bottom {}) must end above the \
                     source viewport (top {}); pane={pane:?}",
                    bytes[1] + bytes[3],
                    viewport[1]
                );
                assert!(
                    viewport[1] >= pane[1] - 1.0
                        && viewport[1] + viewport[3] <= pane[1] + pane[3] + 1.0
                        && viewport[0] >= pane[0] - 1.0
                        && viewport[0] + viewport[2] <= pane[0] + pane[2] + 1.0,
                    "{scene:?}@{size:?}: viewport {viewport:?} inside pane {pane:?}"
                );
                // Every source line stays within the pane horizontally,
                // and the last line renders flush at the viewport
                // bottom (stick_bottom), inside the pane.
                let mut lines: Vec<(usize, [f64; 4])> = Vec::new();
                fn collect(node: &serde_json::Value, out: &mut Vec<(usize, [f64; 4])>) {
                    if let Some(key) = node.get("key").and_then(|v| v.as_str())
                        && let Some(idx) = key
                            .strip_prefix("source-line#")
                            .and_then(|s| s.parse::<usize>().ok())
                        && let Some(b) = node_bounds(node)
                    {
                        out.push((idx, b));
                    }
                    if let Some(cs) = node.get("children").and_then(|c| c.as_array()) {
                        for c in cs {
                            collect(c, out);
                        }
                    }
                }
                collect(&tree, &mut lines);
                assert!(
                    lines.len() >= rt.state.ui.controller.source().lines().count().min(100),
                    "{scene:?}@{size:?}: source tail rendered ({} lines)",
                    lines.len()
                );
                for (idx, b) in &lines {
                    assert!(
                        b[0] >= pane[0] - 1.0 && b[0] + b[2] <= pane[0] + pane[2] + 1.0,
                        "{scene:?}@{size:?}: source-line#{idx} {b:?} escapes pane {pane:?} horizontally"
                    );
                }
                let last_idx = lines.iter().map(|(i, _)| *i).max().expect("last line");
                let last = lines
                    .iter()
                    .find(|(i, _)| *i == last_idx)
                    .map(|(_, b)| *b)
                    .expect("last bounds");
                let vp_bottom = viewport[1] + viewport[3];
                assert!(
                    last[1] >= viewport[1] - 1.0
                        && last[1] + last[3] <= vp_bottom + 1.0
                        && last[1] + last[3] >= vp_bottom - 20.0,
                    "{scene:?}@{size:?}: last source line {last:?} flush inside \
                     viewport bottom {vp_bottom} (top {})",
                    viewport[1]
                );
                // Scrolling is actually engaged: content is taller
                // than the viewport, so the clip (not layout luck) is
                // what keeps lines off the header.
                let content = bounds_by_key(&tree, "source-content");
                assert!(
                    content[3] > viewport[3] + 100.0,
                    "{scene:?}@{size:?}: scroll content {} taller than viewport {}",
                    content[3],
                    viewport[3]
                );
            }
        }
    }

    /// Regression (PR #3 real-window check): the ops "Key indicators"
    /// card painted stray clipped fragments ("30-", "210") at its
    /// right edge, and the DatePicker Clear button and switch labels
    /// escaped the generated pane at narrow widths. Every generated
    /// node's box must stay inside the pane horizontally (vertical
    /// overflow is the pane's scroll viewport's job) at the default
    /// window size and below the 900px stacking breakpoint, in all
    /// three scenes.
    #[test]
    fn generated_content_fits_pane_horizontally_wide_and_narrow() {
        fn scan(
            node: &serde_json::Value,
            pane: Option<[f64; 4]>,
            label: &str,
            out: &mut Vec<String>,
        ) {
            let key = node.get("key").and_then(|v| v.as_str()).unwrap_or("");
            let name = node.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let b = node_bounds(node);
            let next_pane = if key == "generated-pane" { b } else { pane };
            if let (Some(p), Some(b)) = (next_pane, b) {
                // The pane node itself trivially fits; check descendants.
                if key != "generated-pane" && (b[0] < p[0] - 1.0 || b[0] + b[2] > p[0] + p[2] + 1.0)
                {
                    out.push(format!(
                        "{label}: key={key} name={name:?} bounds={b:?} pane={p:?}"
                    ));
                }
            }
            if let Some(cs) = node.get("children").and_then(|c| c.as_array()) {
                for c in cs {
                    scan(c, next_pane, label, out);
                }
            }
        }
        for scene in [DemoScene::Travel, DemoScene::Analyst, DemoScene::Gallery] {
            for size in [(1240.0, 820.0), (700.0, 820.0)] {
                let rt = complete_runtime(scene, size);
                let tree = rt.accessibility_json();
                let mut escapes = Vec::new();
                scan(&tree, None, &format!("{scene:?}@{size:?}"), &mut escapes);
                assert!(
                    escapes.is_empty(),
                    "{scene:?}@{size:?}: {} nodes escape the generated pane horizontally:\n{}",
                    escapes.len(),
                    escapes.join("\n")
                );
                if scene == DemoScene::Analyst {
                    // The exact reported fragments now sit inside
                    // their metric row/card.
                    let metric_key = find_key(&tree, "MetricIndicatorWithStrikethrough@errMetric")
                        .unwrap_or_else(|| panic!("latency metric key"));
                    let metric = find_by_key(&tree, &metric_key)
                        .unwrap_or_else(|| panic!("latency metric node"));
                    let mb = node_bounds(metric).expect("metric bounds");
                    for frag in ["0.4% at 14:05", "41 failed attempts at 14:15"] {
                        let n = find_by_name(&tree, &|x: &str| x == frag)
                            .unwrap_or_else(|| panic!("metric fragment {frag} rendered"));
                        let fb = node_bounds(n).expect("fragment bounds");
                        assert!(
                            fb[0] + fb[2] <= mb[0] + mb[2] + 1.0,
                            "{frag} {fb:?} inside metric row {mb:?}"
                        );
                    }
                    assert!(
                        has_label(&rt, |n| n.contains("231 ms peak p95")),
                        "peak latency metric value rendered"
                    );
                }
            }
        }
    }

    /// Regression (PR #3 real-window check): the ops footer still
    /// said press "Save preferences" (travel wording). The idle
    /// footer hint must name the active scene's save button.
    #[test]
    fn task_hint_names_active_scene_save_button() {
        for (scene, want, other) in [
            (DemoScene::Travel, "Save preferences", "Save thresholds"),
            (DemoScene::Analyst, "Save thresholds", "Save preferences"),
            (
                DemoScene::Refund,
                "Approve $84.50 refund",
                "Save preferences",
            ),
            (DemoScene::Contract, "Sign off review", "Save preferences"),
            (DemoScene::Gallery, "Save gallery picks", "Save preferences"),
        ] {
            let rt = complete_runtime(scene, (1240.0, 820.0));
            let tree = rt.accessibility_json();
            // Desk completion beats live in the app body (cue-strip);
            // generic guidance stays in the app strip.
            let seek_key = if scene.act_step().is_some() {
                "cue-strip"
            } else {
                "task-hint"
            };
            let footer =
                find_by_key(&tree, seek_key).unwrap_or_else(|| panic!("{seek_key} {scene:?}"));
            fn names(node: &serde_json::Value, out: &mut String) {
                if let Some(n) = node.get("name").and_then(|v| v.as_str()) {
                    out.push_str(n);
                    out.push(' ');
                }
                if let Some(cs) = node.get("children").and_then(|c| c.as_array()) {
                    for c in cs {
                        names(c, out);
                    }
                }
            }
            let mut text = String::new();
            names(footer, &mut text);
            assert!(
                text.contains(&if scene.act_step().is_some() {
                    format!("3. {want}")
                } else {
                    format!("press \u{201c}{want}\u{201d}")
                }),
                "{scene:?}: footer hint names {want:?}: {text:?}"
            );
            assert!(
                !text.contains(other),
                "{scene:?}: footer must not name {other:?}: {text:?}"
            );
        }
    }

    #[test]
    fn gallery_program_parses_and_renders_complete() {
        let mut s = State {
            scene: DemoScene::Gallery,
            phase: Phase::Held,
            ..Default::default()
        };
        push_up_to(&mut s, gallery_program::GALLERY_PROGRAM.len());
        let tree = s.ui.controller.tree().expect("gallery root");
        assert_eq!(tree.name, "Stack");
        assert!(!s.ui.controller.overflowed());
        let problems: Vec<String> =
            s.ui.controller
                .problems()
                .iter()
                .filter(|p| !p.warning)
                .map(|p| format!("{} {:?}", p.code, p.message))
                .collect();
        assert!(problems.is_empty(), "gallery evaluates clean: {problems:?}");
        let rt = complete_runtime(DemoScene::Gallery, (1240.0, 820.0));
        for frag in ["Speed", "Cost", "Quality", "Risk"] {
            assert!(
                has_label(&rt, |n| n == frag),
                "radar vertex label {frag} rendered"
            );
        }
        assert!(
            has_label(&rt, |n| n == "Donut pie"),
            "donut pie section rendered"
        );
        assert!(
            has_label(&rt, |n| n.contains("Flights")),
            "pie legend rendered"
        );
    }

    /// Key `5` switches to the gallery mid-stream and the gallery
    /// replay then completes hands-off (including its model edit),
    /// resting with no wake pending.
    #[test]
    fn gallery_replay_completes_hands_off_via_key5() {
        let mut rt = replay_runtime();
        rt.on_key = Some(on_key);
        rt.frame(0.0);
        press(&mut rt, rune::Key::Text("5".into()));
        assert_eq!(rt.state.scene, DemoScene::Gallery, "`5` switched scene");
        assert_eq!(rt.state.phase, Phase::Streaming);
        let frames = run_hands_off(&mut rt, 8000);
        assert!(frames > 10, "gallery replay frames by itself: {frames}");
        assert_eq!(rt.state.sent, gallery_program::GALLERY_PROGRAM.len());
        assert_eq!(rt.state.phase, Phase::Done, "gallery edit applied");
        assert!(rt.state.ui.controller.finished());
        assert!(
            has_label(&rt, |n| n.contains("renderer tour · updated")),
            "gallery edit heading rendered"
        );
        assert!(
            rt.next_wake().is_none(),
            "gallery replay rests with no wake: {:?}",
            rt.next_wake()
        );
    }

    /// The gallery program streams over the same SSE path as travel
    /// and ops: `/gallery/sse` deltas + edit + done complete
    /// hands-off and the incremental edit lands.
    #[test]
    fn gallery_sse_stream_completes_hands_off() {
        let (base, mut server) = spawn_fixture();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut s = init();
            s.scene = DemoScene::Travel;
            s.phase = Phase::Idle;
            s.scene = DemoScene::Gallery;
            s.endpoint = TextEdit::new(format!("{base}/gallery/sse"));
            let mut rt = Runtime::new(
                s,
                view,
                (1240.0, 820.0),
                Env {
                    system_dark: true,
                    scale: 1.0,
                },
            );
            rt.poll = Some(poll);
            rt.frame(0.0);
            rt.update(|st: &mut State, _: &mut Tx| connect(st));
            let start = std::time::Instant::now();
            while rt.state.transport.is_some() && start.elapsed().as_secs() < 20 {
                std::thread::sleep(std::time::Duration::from_millis(15));
                let wait = rt.next_wake().unwrap_or_default();
                rt.frame(wait.as_secs_f64().max(0.001));
            }
            assert!(rt.state.transport.is_none(), "gallery transport finished");
            assert!(rt.state.net_done, "gallery SSE reached done");
            assert!(rt.state.net_error.is_none(), "clean gallery SSE");
            assert!(rt.state.ui.controller.finished());
            assert!(
                rt.state
                    .ui
                    .controller
                    .source()
                    .contains("Your drafts stay yours"),
                "gallery edit event merged into the document"
            );
            assert!(
                has_label(&rt, |n| n.contains("renderer tour · updated")),
                "gallery edit heading rendered after SSE"
            );
        }));
        let _ = server.kill();
        let _ = server.wait();
        if let Err(e) = result {
            std::panic::resume_unwind(e);
        }
    }

    /// Typed-key guard for `4`: with the gallery note field focused,
    /// `4` types into the draft and does not switch; after blur the
    /// same key switches back to travel.
    #[test]
    fn gallery_key4_types_in_focused_note_and_switches_when_unfocused() {
        let mut rt = complete_runtime(DemoScene::Gallery, (1240.0, 820.0));
        rt.poll = Some(poll);
        rt.on_key = Some(on_key);
        rt.frame(0.0);
        let note_key = draft_of(&rt, "note");
        tap_scrolled(&mut rt, &note_key);
        assert!(
            focused(&rt).contains("note"),
            "note field focused: {}",
            focused(&rt)
        );
        type_text(&mut rt, "4");
        assert!(
            rt.state.ui.edits[&note_key].text.ends_with('4'),
            "typed 4 landed in the note: {:?}",
            rt.state.ui.edits[&note_key].text
        );
        assert_eq!(
            rt.state.scene,
            DemoScene::Gallery,
            "typed key did not switch scene"
        );
        rt.update(|_: &mut State, tx: &mut Tx| tx.blur());
        rt.frame(1.0 / 60.0);
        press(&mut rt, rune::Key::Text("4".into()));
        assert_eq!(
            rt.state.scene,
            DemoScene::Travel,
            "unfocused `4` switches scene"
        );
    }

    /// Markdown links in the gallery go through the host allowlist:
    /// the burnthechat.com click is reported in the footer as allowed
    /// (never auto-opened), the example.com click as blocked.
    #[test]
    fn gallery_markdown_links_show_allowlist_and_blocked_in_footer() {
        let mut rt = complete_runtime(DemoScene::Gallery, (1240.0, 820.0));
        rt.poll = Some(poll);
        rt.frame(0.0);
        let links = rt.find_all_by_role("link", "the guide");
        assert_eq!(links.len(), 1, "one allowlisted link: {links:?}");
        let link_key = links[0].key.clone().expect("link key");
        scroll_to(&mut rt, &link_key);
        tap(&mut rt, &link_key);
        assert!(
            rt.state
                .last_event
                .contains("link allowed by host policy (not auto-opened)"),
            "allowed click shown in footer: {:?}",
            rt.state.last_event
        );
        assert!(
            rt.state
                .last_event
                .contains("https://burnthechat.com/guide"),
            "allowed URL shown: {:?}",
            rt.state.last_event
        );
        // The rendered footer line itself carries the host event
        // (regression: the real window kept showing the idle hint).
        assert!(
            hint_text(&rt).contains("link allowed by host policy (not auto-opened)"),
            "footer renders allowed host event: {:?}",
            hint_text(&rt)
        );
        let links = rt.find_all_by_role("link", "the blocked link");
        assert_eq!(links.len(), 1, "one blocked link: {links:?}");
        let link_key = links[0].key.clone().expect("blocked link key");
        scroll_to(&mut rt, &link_key);
        tap(&mut rt, &link_key);
        assert!(
            rt.state.last_event.contains("Blocked open_url / link"),
            "blocked click shown in footer: {:?}",
            rt.state.last_event
        );
        assert!(
            rt.state.last_event.contains("https://example.com/steal"),
            "blocked URL shown: {:?}",
            rt.state.last_event
        );
        assert!(
            hint_text(&rt).contains("Blocked open_url / link"),
            "footer renders blocked host event: {:?}",
            hint_text(&rt)
        );
    }

    /// Gallery table select edits write back to state and ride the
    /// validated submission (the footer summary); the unlabeled
    /// ListItem whole-item action reveals its callout.
    #[test]
    fn gallery_table_select_writes_back_and_list_item_shows_result() {
        let mut rt = complete_runtime(DemoScene::Gallery, (1240.0, 820.0));
        rt.poll = Some(poll);
        rt.frame(0.0);
        // Unlabeled ListItem: tap the row's press target, callout appears.
        let tree = rt.accessibility_json();
        fn find_press_key(node: &serde_json::Value) -> Option<String> {
            if let Some(k) = node.get("key").and_then(|v| v.as_str())
                && k.contains("pickItem")
                && k.contains("press")
            {
                return Some(k.to_string());
            }
            node.get("children")?
                .as_array()?
                .iter()
                .find_map(find_press_key)
        }
        let row_key = find_press_key(&tree).unwrap_or_else(|| {
            let row = find_by_name(&tree, &|n: &str| n == "Open the Kyoto row")
                .unwrap_or_else(|| panic!("list item row rendered"));
            row.get("key")
                .and_then(|k| k.as_str())
                .expect("row key")
                .to_string()
        });
        scroll_to(&mut rt, &row_key);
        tap(&mut rt, &row_key);
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert!(
            has_label(&rt, |n| n == "List item opened"),
            "list item action revealed its callout"
        );
        assert!(
            rt.state.last_event.contains("gallery list item opened"),
            "list action reached the host footer: {:?}",
            rt.state.last_event
        );
        assert!(
            hint_text(&rt).contains("gallery list item opened"),
            "rendered footer shows the list host event: {:?}",
            hint_text(&rt)
        );
        // Select column: open the tier dropdown, pick Plus.
        let rows_key = rt
            .state
            .ui
            .controller
            .field_instances()
            .into_iter()
            .find(|i| i.component == "EditableTable" && i.name == "picks")
            .expect("gallery table instance")
            .draft_key;
        let trigger = format!("{rows_key}/r1/1/trigger");
        scroll_to(&mut rt, &trigger);
        tap(&mut rt, &trigger);
        let option = format!("{rows_key}/r1/1/option#1");
        scroll_to(&mut rt, &option);
        tap(&mut rt, &option);
        let v = rt.state.ui.controller.field_value(Some("gallery"), "picks");
        assert!(
            format!("{v:?}").contains("plus"),
            "select choice written back to state: {v:?}"
        );
        tap_scrolled(&mut rt, "Button@gallerySaveBtn");
        assert!(
            has_label(&rt, |n| n == "Gallery picks saved"),
            "save revealed its callout"
        );
        let last = rt
            .state
            .ui
            .submissions
            .last()
            .expect("gallery save submission");
        assert!(
            format!("{last}").contains("plus"),
            "submission summary carries the choice: {last}"
        );
    }

    /// The README "Gallery scene" list is generated from the program
    /// source: this fails if the scene stops using a claimed
    /// component (or gains an unclaimed one), and pins the required
    /// gallery features in the program text.
    #[test]
    fn readme_gallery_section_matches_program() {
        let src = gallery_program::GALLERY_PROGRAM;
        let used = openui_rune::registry::components_used_in(src);
        for required in [
            "MarkDownRenderer",
            "EditableTable",
            "RadarChart",
            "PieChart",
            "ListItem",
            "Image",
            "ImageBlock",
            "Icon",
        ] {
            assert!(
                used.contains(&required),
                "gallery must exercise {required}: {used:?}"
            );
        }
        assert!(src.contains("https://burnthechat.com/guide"));
        assert!(src.contains("https://example.com/steal"));
        assert!(src.contains("\"donut\""), "donut pie variant present");
        assert!(src.contains("type: \"select\""), "select column present");
        let readme_path = format!("{}/../../README.md", env!("CARGO_MANIFEST_DIR"));
        let readme = std::fs::read_to_string(&readme_path)
            .unwrap_or_else(|e| panic!("read {readme_path}: {e}"));
        let block = readme
            .split_once("<!-- gallery:generated:start -->")
            .and_then(|(_, rest)| {
                rest.split_once("<!-- gallery:generated:end -->")
                    .map(|(b, _)| b)
            })
            .unwrap_or_else(|| panic!("README missing gallery markers"));
        assert_eq!(
            block.trim(),
            openui_rune::registry::gallery_markdown(src).trim(),
            "README gallery block is stale; regenerate with \
             `cargo run -q -p openui-rune --bin coverage -- --readme README.md`"
        );
        assert!(
            readme.contains("## Gallery scene"),
            "README has a Gallery scene section"
        );
        // The replay program embeds its media; the fixture-URL
        // variant exists only for the /gallery/sse route.
        assert!(
            src.contains("data:image/png;base64,"),
            "replay program embeds the PNG"
        );
        assert!(
            src.contains("data:image/svg+xml;base64,"),
            "replay embeds SVG"
        );
        let url_variant = gallery_program::gallery_fixture_url_program();
        assert!(
            url_variant.contains("http://127.0.0.1:18765/img.png"),
            "SSE variant carries the fixture photo URL"
        );
        assert!(
            !url_variant.contains("data:image"),
            "SSE variant has no embedded media left: {}",
            &url_variant[..url_variant.len().min(200)]
        );
    }

    /// Regression (M1 real-window check): pies rendered as ellipses
    /// wider than tall. Both gallery pie plots (and their canvases)
    /// must be square at wide and narrow pane widths.
    #[test]
    fn gallery_pie_plots_are_square_at_wide_and_narrow_widths() {
        fn bounds_with_suffix(
            node: &serde_json::Value,
            needle: &str,
            suffix: &str,
        ) -> Option<[f64; 4]> {
            if let Some(k) = node.get("key").and_then(|v| v.as_str())
                && k.contains(needle)
                && k.ends_with(suffix)
            {
                return node_bounds(node);
            }
            node.get("children")?
                .as_array()?
                .iter()
                .find_map(|c| bounds_with_suffix(c, needle, suffix))
        }
        for size in [(1240.0, 820.0), (700.0, 820.0)] {
            let rt = complete_runtime(DemoScene::Gallery, size);
            let tree = rt.accessibility_json();
            for stmt in ["plainPie", "donutPie"] {
                let plot = bounds_with_suffix(&tree, &format!("PieChart@{stmt}"), "/pie-plot")
                    .unwrap_or_else(|| panic!("{stmt} pie-plot at {size:?}"));
                assert!(
                    (plot[2] - plot[3]).abs() <= 1.0,
                    "{stmt} pie-plot square at {size:?}: {plot:?}"
                );
                assert!(plot[2] > 50.0, "{stmt} pie-plot sized: {plot:?}");
                let canvas = bounds_with_suffix(&tree, &format!("PieChart@{stmt}"), "/canvas")
                    .unwrap_or_else(|| panic!("{stmt} canvas at {size:?}"));
                assert!(
                    (canvas[2] - canvas[3]).abs() <= 1.0,
                    "{stmt} canvas square at {size:?}: {canvas:?}"
                );
            }
        }
    }

    #[test]
    fn travel_album_is_offline_interactive_and_stable_across_edits() {
        use openui_rune::assets::AssetView;
        let mut st = init();
        scene_complete(&mut st);
        let mut rt = Runtime::new(
            st,
            view,
            (1240., 820.),
            Env {
                system_dark: true,
                scale: 1.,
            },
        );
        rt.poll = Some(poll);
        rt.frame(0.);
        run_hands_off(&mut rt, 2000);
        for name in ["inari", "bamboo", "gold", "market", "lanterns"] {
            assert!(
                matches!(
                    rt.state
                        .ui
                        .controller
                        .asset_view(&format!("asset:kyoto/{name}")),
                    AssetView::Ready(_)
                ),
                "{name} failed to decode offline"
            );
        }
        assert!(has_label(&rt, |n| n.contains("Late afternoon")
            && !n.starts_with("Show ")));
        tap(&mut rt, "/pick#1");
        run_hands_off(&mut rt, 100);
        assert!(has_label(&rt, |n| n.contains("First light")
            && !n.starts_with("Show ")));
        tap(&mut rt, "/route#1/1");
        run_hands_off(&mut rt, 100);
        assert!(has_label(&rt, |n| n.contains("Iwatayama")));
        tap(&mut rt, "/pick#0");
        run_hands_off(&mut rt, 100);
        assert!(has_label(&rt, |n| n.contains("Kitsune udon")));
        tap(&mut rt, "/pick#1");
        run_hands_off(&mut rt, 100);
        rt.update(|st: &mut State, _: &mut Tx| {
            st.ui.controller.apply_edit(program::EDIT_PATCH);
            st.ui.sync_edits();
        });
        rt.frame(0.);
        run_hands_off(&mut rt, 100);
        assert!(has_label(&rt, |n| n.contains("Earlier start")));
        assert!(has_label(&rt, |n| n.contains("Iwatayama")));
        tap(&mut rt, "/route#1/0");
        run_hands_off(&mut rt, 100);
        assert!(has_label(&rt, |n| n.contains("Coffee beside the river")));
        assert!(has_label(&rt, |n| n.contains("First light")
            && !n.starts_with("Show ")));
    }

    #[test]
    fn travel_registration_is_exact_and_survives_controller_restart() {
        use openui_rune::assets::AssetView;
        let mut c = Controller::new();
        let url = "asset:kyoto/inari";
        assert!(matches!(c.asset_view(url), AssetView::Blocked(_)));
        c.register_image(url, include_bytes!("../../../assets/kyoto/inari.jpg"));
        c.restart();
        assert!(matches!(c.asset_view(url), AssetView::Loading));
        for unknown in [
            "asset:kyoto/inari.jpg",
            "asset:kyoto/../inari",
            "file:///tmp/inari.jpg",
        ] {
            assert!(matches!(c.asset_view(unknown), AssetView::Blocked(_)));
        }
    }

    /// Regression (M1 real-window check): with only the app running
    /// (no fixture server), the gallery replay's embedded PNG and
    /// SVG and both Context photos decode to real pixels offline.
    #[test]
    fn gallery_embedded_media_decodes_offline() {
        let mut rt = complete_runtime(DemoScene::Gallery, (1240.0, 820.0));
        rt.poll = Some(poll);
        rt.frame(0.0);
        // Drive by the app's own wakes until every asset settles.
        let _ = run_hands_off(&mut rt, 2000);
        let png = format!("data:image/png;base64,{}", gallery_program::PHOTO_B64);
        let svg = format!("data:image/svg+xml;base64,{}", gallery_program::VECTOR_B64);
        assert!(!gallery_program::GALLERY_PROGRAM.contains("http://127.0.0.1"));
        for (label, url) in [
            ("embedded PNG", png.as_str()),
            ("embedded SVG", svg.as_str()),
        ] {
            assert!(
                matches!(
                    rt.state.ui.controller.asset_view(url),
                    openui_rune::assets::AssetView::Ready(_)
                ),
                "{label} must decode offline"
            );
        }
        assert!(matches!(
            rt.state.ui.controller.asset_view("asset:kyoto/lanterns"),
            openui_rune::assets::AssetView::Ready(_)
        ));
        tap_scrolled(&mut rt, "SnippetCardItem@snippetItem");
        run_hands_off(&mut rt, 2000);
        assert!(has_label(&rt, |n| n.contains("Arashiyama at dawn")));
        assert!(matches!(
            rt.state.ui.controller.asset_view("asset:kyoto/bamboo"),
            openui_rune::assets::AssetView::Ready(_)
        ));
        assert!(
            !rt.state.ui.controller.assets_loading(),
            "all gallery assets settled"
        );
    }

    #[test]
    fn streaming_image_waits_for_the_literal_not_the_whole_document() {
        use openui_rune::assets::AssetView;
        let mut c = Controller::new();
        c.push_chunk("root = ImageBlock(\"", false);
        let url = format!("data:image/svg+xml;base64,{}", gallery_program::VECTOR_B64);
        for (i, byte) in url.as_bytes().iter().enumerate() {
            c.push_chunk(&char::from(*byte).to_string(), false);
            assert!(
                matches!(c.asset_view(&url[..=i]), AssetView::Loading),
                "byte {i}"
            );
            assert!(!c.assets_loading(), "no worker for prefix {i}");
        }
        c.push_chunk("\", \"Sunset\")\n", false);
        assert!(c.assets_loading());
        assert!(c.is_streaming());

        // A real decode error is visible even before the next statement completes.
        let mut c = Controller::new();
        let bad = "data:image/svg+xml;base64,Zm9v";
        c.push_chunk(
            &format!("root = ImageBlock(\"{bad}\")\nother = Text(\""),
            false,
        );
        for _ in 0..200 {
            if c.pump_assets() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(matches!(c.asset_view(bad), AssetView::Failed(_)));
        assert!(matches!(
            c.asset_view("file:///private"),
            AssetView::Blocked(_)
        ));
    }

    /// Mid-stream problem counter regression (spec §2.3/§8.2/§8.3):
    /// streaming every bundled scene in replay-size chunks must
    /// report ZERO reportable problems at every step — the raw
    /// parser list contains transient missing-required/no-root noise
    /// from forward references, which the controller withholds from
    /// the reportable list — and zero raw problems once finished.
    #[test]
    fn scene_streams_report_zero_problems_throughout() {
        for scene in DemoScene::all() {
            let src = scene.program();
            let mut c = scene_controller(scene, Policy::default());
            let mut at = 0usize;
            while at < src.len() {
                let end = next_boundary(src, at);
                let last = end >= src.len();
                c.push_chunk(&src[at..end], last);
                at = end;
                let reportable = c.reportable_problems();
                assert!(
                    reportable.is_empty(),
                    "{scene:?}@{at}: reportable problems mid-stream: {:?}",
                    reportable
                        .iter()
                        .map(|p| format!(
                            "{} stmt={:?} comp={:?} path={:?}: {}",
                            p.code, p.statement_id, p.component, p.path, p.message
                        ))
                        .collect::<Vec<_>>()
                );
            }
            // Resolve the scene's queries like the demo host does,
            // then the finished program must also be clean raw.
            let mut s = State {
                ui: OpenUiState {
                    controller: c,
                    ..OpenUiState::new()
                },
                scene,
                ..Default::default()
            };
            resolve(&mut s);
            let raw: Vec<String> =
                s.ui.controller
                    .problems()
                    .iter()
                    .filter(|p| !p.warning)
                    .map(|p| {
                        format!(
                            "{} stmt={:?} comp={:?} path={:?}: {}",
                            p.code, p.statement_id, p.component, p.path, p.message
                        )
                    })
                    .collect();
            assert!(raw.is_empty(), "{scene:?} finished clean: {raw:?}");
            assert!(
                s.ui.controller.reportable_problems().is_empty(),
                "{scene:?} finished reportable clean"
            );
        }
    }

    /// Analyst: a follow-up incremental edit refines the conclusion
    /// while the user's threshold edits survive byte-for-byte.
    #[test]
    fn analyst_edit_refines_conclusion_without_wiping_threshold_edits() {
        let mut s = State {
            ui: OpenUiState {
                controller: desk::controller(),
                ..OpenUiState::new()
            },
            scene: DemoScene::Analyst,
            phase: Phase::Held,
            ..Default::default()
        };
        push_up_to(&mut s, analyst_program::ANALYST_PROGRAM.len());
        // User edits: threshold slider to 420, alert email typed.
        let slider_key = draft_of_state(&s, "threshold");
        s.ui.on_field_chosen(
            Some("thresholds"),
            "Slider",
            "threshold",
            &slider_key,
            openui_lang::Value::List(vec![openui_lang::Value::Num(420.0)]),
            Some("$threshold"),
        );
        let email_key = draft_of_state(&s, "alertEmail");
        s.ui.edits
            .get_mut(&email_key)
            .expect("email draft")
            .replace_text("night-ops@example.com".to_string());
        s.ui.on_field_typed(
            Some("thresholds"),
            "Input",
            "alertEmail",
            &email_key,
            Some("$alertEmail"),
        );
        // The follow-up edit lands.
        s.ui.controller
            .apply_edit(analyst_program::ANALYST_EDIT_PATCH);
        s.ui.sync_edits();
        assert_eq!(
            s.ui.controller.field_value(Some("thresholds"), "threshold"),
            openui_lang::Value::List(vec![openui_lang::Value::Num(420.0)]),
            "user threshold survived the edit"
        );
        // (The slider's hidden text draft is not its display value;
        // the runtime value above is what the widget renders.)
        let _ = slider_key;
        assert_eq!(s.ui.edits[&email_key].text, "night-ops@example.com");
        let text = format!("{:?}", s.ui.controller.tree().expect("tree"));
        assert!(
            text.contains("Refined conclusion"),
            "refined conclusion rendered after edit"
        );
    }

    /// Contract: the self-correction edit downgrades §7 and fixes the
    /// verdict while reviewer redline + sign-off edits survive.
    #[test]
    fn contract_edit_self_corrects_without_wiping_reviewer_edits() {
        let mut s = State {
            ui: OpenUiState {
                controller: desk::controller(),
                ..OpenUiState::new()
            },
            scene: DemoScene::Contract,
            phase: Phase::Held,
            ..Default::default()
        };
        push_up_to(&mut s, contract_program::CONTRACT_PROGRAM.len());
        // Reviewer edits a redline cell and types their name.
        let table_key = draft_of_state(&s, "redlines");
        let cellkey = format!("{table_key}/f1/2");
        if let Some(edit) = s.ui.edits.get_mut(&cellkey) {
            edit.replace_text("Cap at 36 months of fees".to_string());
        }
        s.ui.on_table_cell_edited_typed(
            None,
            "redlines",
            &table_key,
            &cellkey,
            "f1",
            2,
            "Cap at 36 months of fees",
            "string",
        );
        let name_key = draft_of_state(&s, "reviewer");
        s.ui.edits
            .get_mut(&name_key)
            .expect("reviewer draft")
            .replace_text("Priya Shah".to_string());
        s.ui.on_field_typed(None, "Input", "reviewer", &name_key, Some("$reviewer"));
        // Self-correction edit lands.
        s.ui.controller
            .apply_edit(contract_program::CONTRACT_EDIT_PATCH);
        s.ui.sync_edits();
        assert_eq!(
            s.ui.edits[&name_key].text, "Priya Shah",
            "sign-off name survived"
        );
        let rows_text = format!("{:?}", s.ui.controller.field_value(None, "redlines"));
        assert!(
            rows_text.contains("Cap at 36 months of fees"),
            "reviewer redline survived the edit: {rows_text}"
        );
        let text = format!("{:?}", s.ui.controller.tree().expect("tree"));
        assert!(
            text.contains("low (corrected)"),
            "§7 downgraded by the correction"
        );
        assert!(
            text.contains("Updated evidence vs your retained review"),
            "verdict separates updated evidence from the retained review"
        );
        assert!(
            text.contains("does not rewrite your redline ratings or text"),
            "verdict leaves the user's redlines theirs to edit"
        );
        assert!(
            !text.contains("not legal advice"),
            "no disclaimer wall inside the product UI"
        );
    }

    fn draft_of_state(s: &State, field: &str) -> String {
        s.ui.controller
            .field_instances()
            .into_iter()
            .find(|i| i.name == field)
            .unwrap_or_else(|| panic!("draft for field {field}"))
            .draft_key
    }

    /// Refund operator flow end-to-end on the real Runtime: nothing
    /// runs on load; Approve drives loading → success (with the
    /// plan's confirmation reaching the host footer); the demo
    /// simulation switch drives failure → retry → success.
    #[test]
    fn refund_approve_drives_loading_success_failure_and_retry() {
        // --- success path ---
        let mut rt = complete_runtime(DemoScene::Refund, (1240.0, 820.0));
        rt.poll = Some(poll);
        rt.frame(0.0);
        assert_eq!(
            rt.state.ui.controller.pending_fetch_count(),
            0,
            "mutation never runs on scene load"
        );
        assert!(
            has_label(&rt, |n| n.contains("Status: idle")),
            "idle status rendered before approval"
        );
        tap_action(&mut rt, "Approve $84.50 refund");
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.ui.controller.pending_fetch_count(),
            1,
            "approve issued the deferred mutation"
        );
        assert!(
            has_label(&rt, |n| n.contains("Processing refund")),
            "loading state visibly renders while the host holds the mutation"
        );
        // Hands-off: the host deadline completes it with no input.
        let frames = run_hands_off(&mut rt, 2000);
        assert!(frames > 0, "mutation completion woke the app by itself");
        assert!(
            has_label(&rt, |n| n == "Refund issued"),
            "success callout rendered"
        );
        assert!(
            rt.state
                .last_event
                .contains("Refund approved for order #4821"),
            "plan confirmation reached the host after success: {:?}",
            rt.state.last_event
        );

        assert!(has_label(&rt, |n| n == "REFUNDED"));
        assert!(has_label(&rt, |n| n == "RF-4821-001"));
        assert!(has_label(&rt, |n| n == "−$84.50"));
        assert!(!has_label(&rt, |n| n == "$169.00"));
        assert!(!has_label(&rt, |n| n == "Approve $84.50 refund"));

        // --- failure → retry path ---
        let mut rt = complete_runtime(DemoScene::Refund, (1240.0, 820.0));
        rt.poll = Some(poll);
        rt.frame(0.0);
        tap_scrolled(&mut rt, "/switch#0");
        rt.frame(1.0 / 60.0);
        tap_action(&mut rt, "Approve $84.50 refund");
        rt.frame(1.0 / 60.0);
        let _ = run_hands_off(&mut rt, 2000);
        assert!(
            has_label(&rt, |n| n == "Refund failed"),
            "failure callout rendered when the simulation switch is on"
        );
        assert!(
            !rt.state.last_event.contains("Refund approved"),
            "failed mutation stopped the confirmation: {:?}",
            rt.state.last_event
        );
        assert!(!rt.state.act2_done && rt.state.refund_failed);
        assert!(has_label(&rt, |n| n == "TIMEOUT"));
        assert!(!has_label(&rt, |n| n == "Review Northwind SLA →"));
        // Turn the simulation off and retry with the same button.
        tap_scrolled(&mut rt, "/switch#0");
        rt.frame(1.0 / 60.0);
        tap_action(&mut rt, "Retry $84.50 refund");
        rt.frame(1.0 / 60.0);
        let _ = run_hands_off(&mut rt, 2000);
        assert!(
            has_label(&rt, |n| n == "Refund issued"),
            "retry succeeds after the switch is turned off"
        );
        assert!(
            rt.state
                .last_event
                .contains("Refund approved for order #4821"),
            "retry confirmation reached the host: {:?}",
            rt.state.last_event
        );
    }

    /// The three headline fixture routes serve their programs over
    /// real loopback HTTP (raw split mid-multibyte, SSE envelope).
    #[test]
    fn headline_fixture_routes_serve_programs() {
        let (base, mut server) = spawn_fixture();
        let get = |path: &str| -> String {
            use std::io::{Read, Write as _};
            let host = base.strip_prefix("http://").expect("base url");
            let mut stream = std::net::TcpStream::connect(host).expect("connect fixture");
            stream
                .write_all(format!("GET {path} HTTP/1.0\r\nHost: x\r\n\r\n").as_bytes())
                .expect("write request");
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).expect("read response");
            String::from_utf8_lossy(&bytes).into_owned()
        };
        for (path, needle) in [
            ("/studio/raw", "RecordSleeve"),
            ("/studio/sse", "Press vinyl"),
            ("/analyst/raw", "Why did checkout latency spike?"),
            ("/analyst/sse", "checkout_metrics"),
            ("/contract/raw", "Northwind Payments LLP"),
            ("/contract/sse", "contract_review"),
            ("/refund/raw", "Approve $84.50 refund"),
            ("/refund/sse", "issue_refund"),
            // Legacy alias still serves the analyst program.
            ("/ops/raw", "Why did checkout latency spike?"),
        ] {
            let body = get(path);
            assert!(
                body.contains(needle),
                "{path} serves its program (needle {needle:?})"
            );
        }
        let _ = server.kill();
        let _ = server.wait();
    }

    /// The connected story: Act 1's in-UI handoff streams Act 2,
    /// saving thresholds checks Act 1 off, a successful refund
    /// checks Act 2 off, Act 2's handoff streams Act 3, sign-off
    /// checks Act 3 off, and the gallery handoff opens the Gallery.
    #[test]
    fn story_handoffs_chain_all_acts_to_gallery() {
        let mut rt = complete_runtime(DemoScene::Analyst, (1280.0, 800.0));
        rt.poll = Some(poll);
        rt.frame(0.0);
        // Act 1: valid email, save thresholds -> timeline check.
        let email_key = draft_of(&rt, "alertEmail");
        rt.update(|st: &mut State, _: &mut Tx| {
            st.ui
                .edits
                .get_mut(&email_key)
                .expect("email draft")
                .replace_text("night-ops@example.com".to_string());
            st.ui.on_field_typed(
                Some("thresholds"),
                "Input",
                "alertEmail",
                &email_key,
                Some("$alertEmail"),
            );
        });
        rt.frame(1.0 / 60.0);
        tap_scrolled(&mut rt, "saveBtn");
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.act1_done, "saving thresholds completes Act 1");
        assert!(
            has_label(&rt, |n| n.contains("\u{2713} 1 \u{b7} Triage latency")),
            "route checks Act 1 off live"
        );
        // Act 1 -> Act 2 handoff.
        tap_scrolled(&mut rt, "handoffBtn");
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.scene, DemoScene::Refund, "handoff streamed Act 2");
        assert_eq!(rt.state.phase, Phase::Streaming);
        rt.update(|st: &mut State, _: &mut Tx| {
            let total = st.source().len();
            push_up_to(st, total);
            st.phase = Phase::Done;
        });
        rt.frame(1.0 / 60.0);
        tap_action(&mut rt, "Approve $84.50 refund");
        rt.frame(1.0 / 60.0);
        let _ = run_hands_off(&mut rt, 2000);
        assert!(rt.state.act2_done, "successful refund completes Act 2");
        assert!(
            has_label(&rt, |n| n.contains("\u{2713} 2 \u{b7} Refund #4821")),
            "route checks Act 2 off live"
        );
        // Act 2 -> Act 3 handoff.
        tap_action(&mut rt, "Review Northwind SLA →");
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.scene,
            DemoScene::Contract,
            "handoff streamed Act 3"
        );
        rt.update(|st: &mut State, _: &mut Tx| {
            st.source_open = false;
            let total = st.source().len();
            push_up_to(st, total);
            st.phase = Phase::Done;
            st.ui.controller.write(
                "$reviewer",
                openui_lang::Value::Str("Priya Shah".to_string()),
            );
            let mut attest = openui_lang::Map::new();
            attest.insert("accurate".to_string(), openui_lang::Value::Bool(true));
            st.ui
                .controller
                .write("$attest", openui_lang::Value::Map(attest));
        });
        rt.frame(1.0 / 60.0);
        tap_action(&mut rt, "Sign off review");
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.act3_done, "sign-off completes Act 3");
        assert!(
            has_label(&rt, |n| n.contains("\u{2713} 3 \u{b7} Vendor SLA")),
            "route checks Act 3 off live"
        );
        // Act 3 -> Gallery handoff.
        tap_scrolled(&mut rt, "galleryBtn");
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.scene,
            DemoScene::Gallery,
            "handoff opened the Gallery"
        );
    }

    /// All three acts fit their two-column hierarchy side-by-side
    /// at 1280x800 (source closed) with zero horizontal overflow,
    /// and stack vertically with zero overflow at 720x800.
    #[test]
    fn acts_fit_two_columns_wide_and_stack_narrow() {
        fn bounds_frag(rt: &Runtime<State>, frag: &str) -> [f64; 4] {
            let tree = rt.accessibility_json();
            let key = find_key(&tree, frag).unwrap_or_else(|| panic!("key for {frag}"));
            let node = find_by_key(&tree, &key).unwrap_or_else(|| panic!("node {frag}"));
            node_bounds(node).unwrap_or_else(|| panic!("bounds {frag}"))
        }
        fn escapes(rt: &Runtime<State>, label: &str) -> Vec<String> {
            fn scan(
                node: &serde_json::Value,
                pane: Option<[f64; 4]>,
                label: &str,
                out: &mut Vec<String>,
            ) {
                let key = node.get("key").and_then(|v| v.as_str()).unwrap_or("");
                let b = node_bounds(node);
                let next_pane = if key == "generated-pane" { b } else { pane };
                if let (Some(p), Some(b)) = (next_pane, b)
                    && key != "generated-pane"
                    && (b[0] < p[0] - 1.0 || b[0] + b[2] > p[0] + p[2] + 1.0)
                {
                    out.push(format!("{label}: key={key} bounds={b:?} pane={p:?}"));
                }
                if let Some(cs) = node.get("children").and_then(|c| c.as_array()) {
                    for c in cs {
                        scan(c, next_pane, label, out);
                    }
                }
            }
            let tree = rt.accessibility_json();
            let mut out = Vec::new();
            scan(&tree, None, label, &mut out);
            out
        }
        fn complete_no_source(scene: DemoScene, size: (f32, f32)) -> Runtime<State> {
            let mut s = init();
            s.scene = scene;
            s.source_open = false;
            restart(&mut s);
            let total = s.source().len();
            push_up_to(&mut s, total);
            s.phase = Phase::Done;
            let mut rt = Runtime::new(
                s,
                view,
                size,
                Env {
                    system_dark: true,
                    scale: 1.0,
                },
            );
            rt.frame(0.0);
            rt
        }
        for (scene, left, right, visual, action) in [
            (
                DemoScene::Analyst,
                "Stack@evidenceCol",
                "Stack@actionCol",
                "LatencyTrace@trace",
                "Save thresholds",
            ),
            (
                DemoScene::Refund,
                "Stack@orderCol",
                "Stack@operatorCol",
                "RefundReceipt@slip",
                "Approve $84.50 refund",
            ),
            (
                DemoScene::Contract,
                "Stack@reviewCol",
                "Stack@signoffCol",
                "ReviewSeal@proof",
                "Sign off review",
            ),
        ] {
            let wide = complete_no_source(scene, (1280.0, 800.0));
            let l = bounds_frag(&wide, left);
            let r = bounds_frag(&wide, right);
            assert!(
                r[0] >= l[0] + l[2] - 1.0,
                "{scene:?} wide: right column beside left: L={l:?} R={r:?}"
            );
            for frag in [visual, action_key(&wide, action).as_str()] {
                let b = bounds_frag(&wide, frag);
                assert!(
                    b[3] >= 28. && b[1] + b[3] <= 800.,
                    "{scene:?} must show {frag} above the fold: {b:?}"
                );
            }
            let esc = escapes(&wide, &format!("{scene:?}@1280"));
            assert!(
                esc.is_empty(),
                "{scene:?}@1280 escapes:\n{}",
                esc.join("\n")
            );
            let narrow = complete_no_source(scene, (720.0, 800.0));
            let l = bounds_frag(&narrow, left);
            let r = bounds_frag(&narrow, right);
            assert!(
                r[1] >= l[1] + l[3] - 1.0,
                "{scene:?} narrow: right column below left: L={l:?} R={r:?}"
            );
            let esc = escapes(&narrow, &format!("{scene:?}@720"));
            assert!(esc.is_empty(), "{scene:?}@720 escapes:\n{}", esc.join("\n"));
        }
    }

    /// Mid-stream user edits survive the incremental follow-up
    /// patch in all three acts (edited before the stream completes
    /// — Act 1's panel now streams after its evidence — patch
    /// applied after the stream completes).
    #[test]
    fn midstream_edits_survive_patches_in_all_acts() {
        // Act 1: threshold slider + email.
        let mut s = State {
            ui: OpenUiState {
                controller: desk::controller(),
                ..OpenUiState::new()
            },
            scene: DemoScene::Analyst,
            phase: Phase::Held,
            ..Default::default()
        };
        // 90%: evidence streamed first and the whole form has
        // arrived, but the stream is still incomplete (handoff
        // button not yet streamed) — genuinely mid-stream.
        push_up_to(&mut s, analyst_program::ANALYST_PROGRAM.len() * 90 / 100);
        let slider_key = draft_of_state(&s, "threshold");
        s.ui.on_field_chosen(
            Some("thresholds"),
            "Slider",
            "threshold",
            &slider_key,
            openui_lang::Value::List(vec![openui_lang::Value::Num(420.0)]),
            Some("$threshold"),
        );
        let total = analyst_program::ANALYST_PROGRAM.len();
        push_up_to(&mut s, total);
        s.ui.controller
            .apply_edit(analyst_program::ANALYST_EDIT_PATCH);
        s.ui.sync_edits();
        assert_eq!(
            s.ui.controller.field_value(Some("thresholds"), "threshold"),
            openui_lang::Value::List(vec![openui_lang::Value::Num(420.0)]),
            "Act 1 mid-stream threshold survived"
        );

        // Act 2: refund reason + timeout switch.
        let mut s = State {
            ui: OpenUiState {
                controller: desk::controller(),
                ..OpenUiState::new()
            },
            scene: DemoScene::Refund,
            phase: Phase::Held,
            ..Default::default()
        };
        push_up_to(&mut s, refund_program::REFUND_PROGRAM.len() * 70 / 100);
        s.ui.controller
            .write("$reason", openui_lang::Value::Str("other".to_string()));
        let mut sim = openui_lang::Map::new();
        sim.insert("gateway".to_string(), openui_lang::Value::Bool(true));
        s.ui.controller
            .write("$simulateFailure", openui_lang::Value::Map(sim));
        let total = refund_program::REFUND_PROGRAM.len();
        push_up_to(&mut s, total);
        s.ui.controller
            .apply_edit(refund_program::REFUND_EDIT_PATCH);
        s.ui.sync_edits();
        assert!(
            matches!(s.ui.controller.state_value("$reason"), openui_lang::Value::Str(ref v) if v == "other"),
            "Act 2 mid-stream reason survived: {:?}",
            s.ui.controller.state_value("$reason")
        );
        let tree_text = format!("{:?}", s.ui.controller.tree().expect("tree"));
        assert!(
            tree_text.contains("statement match confirmed"),
            "Act 2 case note landed"
        );

        // Act 3: reviewer name typed mid-stream.
        let mut s = State {
            ui: OpenUiState {
                controller: desk::controller(),
                ..OpenUiState::new()
            },
            scene: DemoScene::Contract,
            phase: Phase::Held,
            ..Default::default()
        };
        push_up_to(&mut s, contract_program::CONTRACT_PROGRAM.len() * 95 / 100);
        let name_key = draft_of_state(&s, "reviewer");
        if let Some(edit) = s.ui.edits.get_mut(&name_key) {
            edit.replace_text("Priya Shah".to_string());
        }
        s.ui.on_field_typed(None, "Input", "reviewer", &name_key, Some("$reviewer"));
        let total = contract_program::CONTRACT_PROGRAM.len();
        push_up_to(&mut s, total);
        s.ui.controller
            .apply_edit(contract_program::CONTRACT_EDIT_PATCH);
        s.ui.sync_edits();
        assert_eq!(
            s.ui.edits[&name_key].text, "Priya Shah",
            "Act 3 mid-stream reviewer survived"
        );
    }

    #[test]
    fn desk_trace_inspects_measured_samples_and_reacts_to_the_rule() {
        let mut rt = complete_runtime(DemoScene::Analyst, (1280., 800.));
        assert!(has_label(&rt, |n| n
            .contains("231 ms at 14:35 UTC; 0 of 51 samples above 250 ms")));
        let tree = rt.accessibility_json();
        let key = find_key(&tree, "LatencyTrace@trace#0/scope").expect("plot");
        let b = node_bounds(find_by_key(&tree, &key).unwrap()).unwrap();
        let (x, y) = rt.find(&key).unwrap();
        let end = (b[0] + b[2] * 0.2) as f32;
        rt.pointer_down(x, y);
        rt.frame(1. / 60.);
        rt.pointer_move(end, y);
        rt.frame(1. / 60.);
        rt.pointer_up(end, y);
        rt.frame(1. / 60.);
        assert!(has_label(&rt, |n| n.contains("204 ms at 14:15 UTC")));
        let slider = draft_of(&rt, "threshold");
        rt.update(|s: &mut State, _: &mut Tx| {
            s.ui.on_field_chosen(
                Some("thresholds"),
                "Slider",
                "threshold",
                &slider,
                openui_lang::Value::List(vec![openui_lang::Value::Num(220.)]),
                Some("$threshold"),
            )
        });
        rt.frame(1. / 60.);
        assert!(has_label(&rt, |n| n
            .contains("204 ms at 14:15 UTC; 4 of 51 samples above 220 ms")));
        tap_action(&mut rt, "Return to peak");
        assert!(has_label(&rt, |n| n
            .contains("231 ms at 14:35 UTC; 4 of 51 samples above 220 ms")));
    }

    #[test]
    fn desk_review_requires_attestation_and_copies_only_signed_redlines() {
        let mut rt = complete_runtime(DemoScene::Contract, (1280., 800.));
        rt.poll = Some(poll);
        rt.frame(0.);
        tap_scrolled(&mut rt, "/Input");
        type_text(&mut rt, "Priya Shah");
        assert!(has_label(&rt, |n| n == "Priya Shah"));
        tap_action(&mut rt, "Sign off review");
        rt.frame(1. / 60.);
        assert!(!rt.state.act3_done);
        assert!(!has_label(&rt, |n| n == "Copy review"));
        let key = draft_of(&rt, "redlines");
        rt.update(|s: &mut State, _: &mut Tx| {
            s.ui.on_table_cell_edited_typed(
                None,
                "redlines",
                &key,
                &format!("{key}/f1/2"),
                "f1",
                2,
                "Cap at 36 months of fees",
                "string",
            );
            s.ui.controller.apply_edit(s.edit_patch());
            s.ui.sync_edits();
            s.edit_applied = true;
        });
        rt.frame(1. / 60.);
        tap_scrolled(&mut rt, "CheckBoxGroup#2/item#0");
        assert!(has_label(&rt, |n| n.contains("ATTESTED")));
        tap_action(&mut rt, "Sign off review");
        rt.frame(1. / 60.);
        assert!(has_label(&rt, |n| n.contains("SIGNED")));
        assert!(!has_label(&rt, |n| n == "Sign off review"));
        assert!(has_label(&rt, |n| n == "Cap at 36 months of fees"));
        assert!(rt.take_copy_request().is_none());
        tap_action(&mut rt, "Copy review");
        let request = rt.take_copy_request().expect("explicit copy");
        let text = request.content().text();
        for part in [
            "Northwind Payments LLP",
            "Priya Shah",
            "Request changes",
            "Cap at 36 months of fees",
            "§7",
            "§9",
        ] {
            assert!(text.contains(part), "missing {part} in {text}");
        }
        assert!(rt.complete_copy(request.id().unwrap(), Ok(())));
        rt.frame(1. / 60.);
        assert!(has_label(&rt, |n| n == "Copied!"));
        tap(&mut rt, "play-replay");
        assert!(!rt.state.act3_done && rt.state.review_copied.is_none());
    }

    /// The 3-beat cue strip tracks stream -> edit -> act.
    #[test]
    fn cue_strip_progresses_stream_edit_act() {
        let mut rt = complete_runtime(DemoScene::Analyst, (1280.0, 800.0));
        rt.poll = Some(poll);
        rt.frame(0.0);
        assert!(
            has_label(&rt, |n| n == "\u{2713} 1. Stream"),
            "beat 1 checked once streamed"
        );
        assert!(
            has_label(&rt, |n| n.contains("2. Interact")),
            "beat 2 guides interaction before the edit"
        );
        assert!(
            has_label(&rt, |n| n.contains("Save thresholds")),
            "beat 3 names the primary action"
        );
        rt.update(|st: &mut State, _: &mut Tx| {
            st.ui.controller.apply_edit(st.edit_patch());
            st.ui.sync_edits();
            st.edit_applied = true;
        });
        rt.frame(1.0 / 60.0);
        assert!(
            has_label(&rt, |n| n == "\u{2713} 2. Follow-up applied"),
            "beat 2 names patch arrival when the user has made no edits"
        );
        assert!(
            !has_label(&rt, |n| n.contains("stay yours")),
            "beat 2 must not claim preserved edits the user never made"
        );
        let email_key = draft_of(&rt, "alertEmail");
        rt.update(|st: &mut State, _: &mut Tx| {
            st.ui
                .edits
                .get_mut(&email_key)
                .expect("email draft")
                .replace_text("night-ops@example.com".to_string());
            st.ui.on_field_typed(
                Some("thresholds"),
                "Input",
                "alertEmail",
                &email_key,
                Some("$alertEmail"),
            );
        });
        rt.frame(1.0 / 60.0);
        assert!(
            has_label(&rt, |n| n
                == "\u{2713} 2. Follow-up applied \u{b7} your edits stay yours"),
            "beat 2 names the user's real edit once one exists"
        );
        tap_scrolled(&mut rt, "saveBtn");
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert!(
            has_label(&rt, |n| n == "\u{2713} 3. Done"),
            "beat 3 checks Done once the action fires"
        );
        tap_action(&mut rt, "Reset");
        rt.frame(1. / 60.);
        assert!(!rt.state.act1_done);
        assert!(!has_label(&rt, |n| n == "Thresholds saved"));
    }
}
