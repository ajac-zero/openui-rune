//! Travel-planning workbench: a deterministic, keyless replay of a model
//! streaming OpenUI Lang. The left pane is the native Rune UI produced by
//! the `openui-rune` renderer; the right pane shows the exact OpenUI source
//! arriving so far. No model API, no network: fetches are answered by a
//! fixed host tool (`trip_data` in program.rs).

mod program;

use openui_rune::{Controller, HostState, OpenUiState};
use rune::tok::{self, type_};
use rune::{AppSpec, Cx, El, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    Streaming,
    Held,
    EditPending(f64),
    Done,
}

pub struct State {
    ui: OpenUiState,
    phase: Phase,
    sent: usize,
    next_at: f64,
    edit_at: f64,
    last_event: String,
}

impl HostState for State {
    fn openui(&mut self) -> &mut OpenUiState {
        &mut self.ui
    }
    fn openui_ref(&self) -> &OpenUiState {
        &self.ui
    }
}

fn next_boundary(from: usize) -> usize {
    let mut end = (from + 36).min(program::PROGRAM.len());
    while end < program::PROGRAM.len() && !program::PROGRAM.is_char_boundary(end) {
        end += 1;
    }
    end
}

fn resolve(state: &mut State) {
    state.ui.controller.resolve_fetches(&mut program::trip_tool);
    state.ui.sync_edits();
    let events = state.ui.controller.drain_events();
    for e in events {
        state.last_event = match e {
            openui_rune::HostEvent::ToAssistant { message, .. } => format!("Host event: {message}"),
            openui_rune::HostEvent::OpenUrlAllowed { url } => format!("Host event: open {url}"),
            openui_rune::HostEvent::OpenUrlBlocked { url } => format!("Blocked open_url: {url}"),
            openui_rune::HostEvent::Custom { name, .. } => format!("Host event: {name}"),
        };
    }
}

/// Push everything up to `target` bytes (as one chunk), for scenes/tests.
fn push_up_to(state: &mut State, target: usize) {
    let target = target.min(program::PROGRAM.len());
    if target <= state.sent {
        return;
    }
    let last = target >= program::PROGRAM.len();
    let chunk = &program::PROGRAM[state.sent..target];
    state.ui.controller.push_chunk(chunk, last);
    state.sent = target;
    state.ui.sync_edits();
    if last {
        resolve(state);
    }
}

fn restart(state: &mut State) {
    state.ui = OpenUiState {
        controller: Controller::new(),
        ..OpenUiState::new()
    };
    state.sent = 0;
    state.phase = Phase::Streaming;
    state.next_at = 0.0;
    state.last_event = String::new();
}

fn poll(state: &mut State, t: f64, _tx: &mut Tx) -> bool {
    match state.phase {
        Phase::Streaming => {
            if t < state.next_at {
                return false;
            }
            state.next_at = t + 0.05;
            let end = next_boundary(state.sent);
            push_up_to(state, end);
            if state.sent >= program::PROGRAM.len() {
                state.phase = Phase::EditPending(t + 2.5);
                state.edit_at = t + 2.5;
            }
            true
        }
        Phase::EditPending(at) => {
            if t < at {
                return false;
            }
            state.ui.controller.apply_edit(program::EDIT_PATCH);
            state.ui.sync_edits();
            state.phase = Phase::Done;
            true
        }
        _ => false,
    }
}

fn status_line(state: &State) -> String {
    let total = program::PROGRAM.len();
    let pct = (state.sent * 100).checked_div(total).unwrap_or(0);
    match state.phase {
        Phase::Idle => "Press Play — deterministic replay, no model or network".to_string(),
        Phase::Streaming | Phase::Held => {
            format!(
                "● Streaming OpenUI source… {pct}% ({}) — try typing in the form now",
                state.sent
            )
        }
        Phase::EditPending(_) => {
            format!("✓ Stream complete ({pct}%) — query answered by host tool · model edit in 2s")
        }
        Phase::Done => {
            "✓ Stream + incremental model edit complete — try the form, tabs and buttons"
                .to_string()
        }
    }
}

fn view(state: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let t = tok::theme(dark);
    let kit = Kit::neutral(dark);
    let ui = state.openui_ref();

    // Header: what this is, one clear Play/Replay, unmistakable status.
    let play_label = if state.phase == Phase::Idle {
        "▶ Play replay"
    } else {
        "↺ Replay"
    };
    let play = Button::new(play_label)
        .variant(ButtonVariant::Submit)
        .control_size(ControlSize::Regular)
        .on_press(|s: &mut State, _tx: &mut Tx| restart(s))
        .build(&kit)
        .key("play-replay");
    let header = col().key("demo-header").w_full().gap(4.0).px(18.0).pt(14.0)
        .child(row().w_full().gap(12.0).center_y()
            .child(text("Burn the Chat — OpenUI in Rune").font(type_::TITLE).color(t.text).grow(1.0))
            .child(play))
        .child(text("AI answers with a native interface, not a wall of text. The OpenUI source streams in on the right; the real native UI renders on the left, progressively.")
            .font(type_::BODY).color(t.text_secondary).w_full())
        .child(text(status_line(state)).font(type_::LABEL).color(tok::accent(0, dark)).w_full().key("stream-status"));

    // Left: generated native UI.
    let generated = if ui.controller.tree().is_none() {
        text("Nothing streamed yet — press Play replay and watch native UI appear here as the OpenUI source arrives.")
            .font(type_::BODY).color(t.text_secondary).w_full().wrap().key("empty-state")
    } else {
        openui_rune::render::render_root::<State>(state, dark)
    };
    let main_pane = col()
        .key("generated-pane")
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(col().w_full().padding(14.0).gap(14.0).child(generated));

    // Right: arriving source.
    let received = ui.controller.source();
    let source_view = text(received.to_string())
        .font(type_::BODY.mono())
        .color(t.text)
        .w_full()
        .wrap_anywhere();
    let source_pane = col()
        .key("source-pane")
        .w(400.0)
        .shrink()
        .min_h(0.0)
        .gap(8.0)
        .padding(14.0)
        .radius(12.0)
        .fill(t.card)
        .child(
            text("OpenUI source (live)")
                .font(type_::LABEL)
                .color(t.text)
                .w_full(),
        )
        .child(
            text(format!(
                "{} / {} bytes received",
                received.len(),
                program::PROGRAM.len()
            ))
            .font(type_::MONO_CAPTION)
            .color(t.text_secondary)
            .w_full(),
        )
        .child(
            col()
                .key("source-scroll")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: true })
                .child(source_view),
        );

    // Footer: host-observed effects (proves buttons/forms really ran).
    let mut footer_text =
        String::from("Host: no actions yet — press “Save preferences” in the generated form.");
    if let Some(last) = ui.submissions.last() {
        footer_text = format!("Last validated submission: {last}");
    }
    if !state.last_event.is_empty() {
        footer_text = state.last_event.clone();
    }
    let n_problems = ui
        .controller
        .problems()
        .iter()
        .filter(|p| !p.warning)
        .count();
    let footer = row()
        .key("demo-footer")
        .w_full()
        .gap(12.0)
        .px(18.0)
        .py(8.0)
        .child(
            text(footer_text)
                .font(type_::MONO_CAPTION)
                .color(t.text_secondary)
                .grow(1.0),
        )
        .child(
            text(format!("runtime problems: {n_problems}"))
                .font(type_::MONO_CAPTION)
                .color(t.text_secondary),
        );

    col()
        .key("travel-workbench")
        .w_full()
        .h_full()
        .fill(t.bg)
        .gap(10.0)
        .child(header)
        .child(
            row()
                .key("demo-body")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .px(18.0)
                .gap(14.0)
                .child(main_pane)
                .child(source_pane),
        )
        .child(footer)
        .child(el().size(1.0, 1.0))
}

fn init() -> State {
    State {
        ui: OpenUiState::new(),
        phase: Phase::Streaming,
        sent: 0,
        next_at: 0.4,
        edit_at: 0.0,
        last_event: String::new(),
    }
}

fn scene_idle(s: &mut State) {
    restart(s);
    s.phase = Phase::Idle;
}
fn scene_streaming(s: &mut State) {
    restart(s);
    push_up_to(s, program::PROGRAM.len() * 55 / 100);
    s.phase = Phase::Held;
}
fn scene_complete(s: &mut State) {
    restart(s);
    push_up_to(s, program::PROGRAM.len());
    s.phase = Phase::Done;
}
fn scene_edited(s: &mut State) {
    scene_complete(s);
    s.ui.controller.apply_edit(program::EDIT_PATCH);
    s.ui.sync_edits();
}

fn main() {
    rune::run(AppSpec::<State> {
        scenes: &[
            ("start", scene_idle as fn(&mut State)),
            ("streaming", scene_streaming as fn(&mut State)),
            ("complete", scene_complete as fn(&mut State)),
            ("edited", scene_edited as fn(&mut State)),
        ],
        poll: Some(poll),
        ..AppSpec::new(
            "OpenUI Rune — Travel Workbench",
            (1240.0, 820.0),
            init,
            view,
        )
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    #[test]
    fn program_parses_and_renders_complete() {
        let mut s = State {
            ui: OpenUiState::new(),
            phase: Phase::Held,
            sent: 0,
            next_at: 0.0,
            edit_at: 0.0,
            last_event: String::new(),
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
        println!("problems: {problems:?}");
    }

    #[test]
    fn headless_midstream_typing_survives_stream_and_edit() {
        use rune::{Key, KeyEvent};
        let mut s = State {
            ui: OpenUiState::new(),
            phase: Phase::Held,
            sent: 0,
            next_at: 0.0,
            edit_at: 0.0,
            last_event: String::new(),
        };
        // Stream most of the program (form present), hold before the end.
        push_up_to(&mut s, program::PROGRAM.len() * 88 / 100);
        assert!(
            s.ui.controller
                .collect_field_keys()
                .contains(&"prefs/name".to_string()),
            "form field present mid-stream: {:?}",
            s.ui.controller.collect_field_keys()
        );
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let mut rt = Runtime::new(s, view, (1240.0, 1500.0), env); // tall viewport: form is below the fold at 820
        rt.frame(0.0);
        // Click the name input (find by accessibility key fragment).
        let a11y = rt.accessibility_json();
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
        let input_key = find_key(&a11y, "Input@nameInput").expect("name input in tree");
        let (x, y) = rt.find(&input_key).expect("name input rect");
        rt.pointer_down(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        for ch in "ZZ".chars() {
            rt.key(KeyEvent::from(Key::Text(ch.to_string())));
            rt.frame(1.0 / 60.0);
        }
        let draft = rt
            .state
            .ui
            .edits
            .get("prefs/name")
            .expect("draft")
            .text
            .clone();
        assert!(draft.contains("ZZ"), "typed text in draft: {draft:?}");
        let caret = rt.state.ui.edits.get("prefs/name").unwrap().focus;
        assert_eq!(caret, draft.len(), "caret at end after typing");
        // Finish the stream, then apply the incremental model edit.
        rt.update(|st: &mut State, _: &mut Tx| {
            push_up_to(st, program::PROGRAM.len());
            st.ui.controller.apply_edit(program::EDIT_PATCH);
            st.ui.sync_edits();
        });
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        let edit = rt
            .state
            .ui
            .edits
            .get("prefs/name")
            .expect("draft after edit");
        assert_eq!(edit.text, draft, "draft survives stream end + model edit");
        assert_eq!(edit.focus, caret, "caret preserved across commits");
        let val = rt.state.ui.controller.field_value(Some("prefs"), "name");
        assert!(format!("{val:?}").contains("ZZ"), "runtime value: {val:?}");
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
    fn a11y_text(rt: &Runtime<State>) -> String {
        serde_json::to_string(&rt.accessibility_json()).unwrap()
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

    #[test]
    fn headless_validation_gate_select_and_modal() {
        let mut s = State {
            ui: OpenUiState::new(),
            phase: Phase::Held,
            sent: 0,
            next_at: 0.0,
            edit_at: 0.0,
            last_event: String::new(),
        };
        push_up_to(&mut s, program::PROGRAM.len());
        // Tall viewport: the save/details buttons and the in-flow modal
        // sit below y=2000 in this layout; taps outside the window miss.
        let mut rt = Runtime::new(
            s,
            view,
            (1240.0, 2600.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        // Invalid email blocks submission and shows the runtime's message.
        tap(&mut rt, "Input@emailInput");
        type_text(&mut rt, "bad");
        tap(&mut rt, "Button@saveBtn");
        let text = a11y_text(&rt);
        assert!(text.contains("valid email"), "validation message shown");
        assert!(
            rt.state.ui.submissions.is_empty(),
            "invalid submit recorded nothing"
        );
        assert!(
            !has_label(&rt, |n| n == "Preferences saved"),
            "no success callout yet"
        );
        // Fix the email: clear with backspaces, type a valid address, save.
        tap(&mut rt, "Input@emailInput");
        for _ in 0..3 {
            rt.key(rune::KeyEvent::from(rune::Key::Backspace));
            rt.frame(1.0 / 60.0);
        }
        type_text(&mut rt, "a@b.co");
        tap(&mut rt, "Button@saveBtn");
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
        tap(&mut rt, "Select@travelersSelect/trigger");
        tap(&mut rt, "option#2");
        assert_eq!(
            rt.state
                .ui
                .controller
                .field_value(Some("prefs"), "travelers"),
            openui_lang::Value::Str("4".into())
        );
        // Modal: details button opens it, its Close button (@Set false) closes.
        tap(&mut rt, "Button@detailsBtn");
        assert!(
            has_label(&rt, |n| n.starts_with("Flights land 11:40")),
            "modal content shown"
        );
        tap(&mut rt, "Button@modalCloseBtn");
        rt.frame(1.0 / 60.0);
        assert!(
            !has_label(&rt, |n| n.starts_with("Flights land 11:40")),
            "modal closed"
        );
    }
}
