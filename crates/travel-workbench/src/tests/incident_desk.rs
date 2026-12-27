use super::*;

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
            node: &rune::rune_json::Value,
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
