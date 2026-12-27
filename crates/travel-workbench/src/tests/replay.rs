use super::*;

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
        fn walk(node: &rune::rune_json::Value, frag: &str) -> Option<Vec<f64>> {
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
            fn collect(node: &rune::rune_json::Value, out: &mut Vec<(usize, [f64; 4])>) {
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
        node: &rune::rune_json::Value,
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
            if key != "generated-pane" && (b[0] < p[0] - 1.0 || b[0] + b[2] > p[0] + p[2] + 1.0) {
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
        let footer = find_by_key(&tree, seek_key).unwrap_or_else(|| panic!("{seek_key} {scene:?}"));
        fn names(node: &rune::rune_json::Value, out: &mut String) {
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
