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
        openui_rune::render::render::<State>(state, dark, pane_width)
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
mod tests;
