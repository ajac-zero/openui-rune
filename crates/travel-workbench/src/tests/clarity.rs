//! Clarity/completeness regressions: the closing case summary may
//! only quote outcomes that genuinely happened, follow-up cues must
//! distinguish patch arrival from real user edits, the §7 evidence
//! correction must never overwrite the reviewer's retained ratings,
//! and the gallery must exercise every previously missing schema.

use super::*;
use openui_lang::Value;

fn texts_under(node: &serde_json::Value) -> String {
    let mut out = String::new();
    fn walk(node: &serde_json::Value, out: &mut String) {
        if let Some(name) = node.get("name").and_then(|v| v.as_str()) {
            out.push_str(name);
            out.push(' ');
        }
        if let Some(cs) = node.get("children").and_then(|c| c.as_array()) {
            for c in cs {
                walk(c, out);
            }
        }
    }
    walk(node, &mut out);
    out
}

fn inspector_text(rt: &Runtime<State>) -> String {
    let tree = rt.accessibility_json();
    find_by_key(&tree, "source-inspector")
        .map(texts_under)
        .unwrap_or_default()
}

fn summary_text(rt: &Runtime<State>) -> Option<String> {
    let tree = rt.accessibility_json();
    find_by_key(&tree, "case-summary").map(texts_under)
}

/// Scroll an element into the middle band by wheeling over its
/// own centre (fixed wheel points can miss the pane at narrow
/// widths), then tap it.
fn scroll_tap_key(rt: &mut Runtime<State>, frag: &str) {
    let key = find_key(&rt.accessibility_json(), frag).unwrap_or_else(|| panic!("element {frag}"));
    for _ in 0..300 {
        let (x, y) = rt.find(&key).unwrap_or_else(|| panic!("rect for {key}"));
        if (150.0..650.0).contains(&y) {
            break;
        }
        let dy = if y > 650.0 { -300.0 } else { 300.0 };
        rt.wheel(x.max(10.0), 400.0, dy);
        rt.frame(1.0 / 60.0);
    }
    tap(rt, &key);
}

/// Drive Act 1 with a valid email and a non-default threshold, then
/// save. Returns once Act 1 is genuinely complete.
fn complete_act1(rt: &mut Runtime<State>, threshold_ms: f64) {
    let email_key = draft_of(rt, "alertEmail");
    rt.update(|st: &mut State, _: &mut Tx| {
        let slider_key = draft_of_state(st, "threshold");
        st.ui.on_field_chosen(
            Some("thresholds"),
            "Slider",
            "threshold",
            &slider_key,
            Value::List(vec![Value::Num(threshold_ms)]),
            Some("$threshold"),
        );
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
    scroll_tap_key(rt, "saveBtn");
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
}

#[test]
fn case_summary_waits_for_genuine_outcomes_then_shows_actual_values() {
    let mut rt = complete_runtime(DemoScene::Analyst, (1280.0, 800.0));
    rt.poll = Some(poll);
    rt.frame(0.0);
    assert!(summary_text(&rt).is_none(), "no summary before any act");

    complete_act1(&mut rt, 220.0);
    assert!(rt.state.act1_done);
    assert_eq!(rt.state.case_threshold_ms, Some(220.0));
    assert!(
        summary_text(&rt).is_none(),
        "saving thresholds alone never closes the case"
    );

    // Act 1 -> Act 2.
    tap_scrolled(&mut rt, "handoffBtn");
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.scene, DemoScene::Refund);
    rt.update(|st: &mut State, _: &mut Tx| {
        let total = st.source().len();
        push_up_to(st, total);
        st.phase = Phase::Done;
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.case_threshold_ms,
        Some(220.0),
        "snapshot survives the normal Act 1 -> Act 2 handoff"
    );

    // Timeout first: no receipt, no summary, no false success.
    tap_scrolled(&mut rt, "/switch#0");
    rt.frame(1.0 / 60.0);
    tap_action(&mut rt, "Approve $84.50 refund");
    rt.frame(1.0 / 60.0);
    let _ = run_hands_off(&mut rt, 2000);
    assert!(rt.state.refund_failed);
    assert!(!rt.state.act2_done, "timeout does not complete Act 2");
    assert_eq!(rt.state.case_receipt, None, "timeout issued no receipt");
    assert!(summary_text(&rt).is_none());

    // Retry with the timeout off: the real simulated receipt lands.
    tap_scrolled(&mut rt, "/switch#0");
    rt.frame(1.0 / 60.0);
    tap_action(&mut rt, "Retry $84.50 refund");
    rt.frame(1.0 / 60.0);
    let _ = run_hands_off(&mut rt, 2000);
    assert!(rt.state.act2_done);
    assert_eq!(rt.state.case_receipt.as_deref(), Some("RF-4821-001"));
    assert!(summary_text(&rt).is_none(), "Act 3 still outstanding");

    // Act 2 -> Act 3 with an approve decision (not the default).
    tap_action(&mut rt, "Review Northwind SLA \u{2192}");
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.scene, DemoScene::Contract);
    rt.update(|st: &mut State, _: &mut Tx| {
        let total = st.source().len();
        push_up_to(st, total);
        st.phase = Phase::Done;
        st.ui
            .controller
            .write("$reviewer", Value::Str("Morgan Lee".to_string()));
        st.ui
            .controller
            .write("$decision", Value::Str("approve".to_string()));
        let mut attest = openui_lang::Map::new();
        attest.insert("accurate".to_string(), Value::Bool(true));
        st.ui.controller.write("$attest", Value::Map(attest));
    });
    rt.frame(1.0 / 60.0);
    assert!(
        summary_text(&rt).is_none(),
        "no summary before the review is actually signed off"
    );

    tap_action(&mut rt, "Sign off review");
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.act3_done);
    let summary = summary_text(&rt).expect("summary after all three acts");
    for needle in [
        "220 ms",
        "$84.50",
        "RF-4821-001",
        "Morgan Lee",
        "decision: approve",
        "not the agreement",
    ] {
        assert!(
            summary.contains(needle),
            "summary missing {needle:?}: {summary}"
        );
    }
    assert!(
        !summary.contains("request-changes"),
        "summary must show the chosen decision, not assume one: {summary}"
    );
    assert!(
        has_label(&rt, |n| n.contains("Case closed")),
        "route reports closure only with the genuine summary"
    );
}

#[test]
fn reset_and_replay_revoke_stale_case_snapshots() {
    // In-UI Reset on Act 1 revokes flag + snapshot via poll.
    let mut rt = complete_runtime(DemoScene::Analyst, (1280.0, 800.0));
    rt.poll = Some(poll);
    rt.frame(0.0);
    complete_act1(&mut rt, 300.0);
    assert!(rt.state.act1_done && rt.state.case_threshold_ms == Some(300.0));
    tap_action(&mut rt, "Reset");
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.act1_done, "reset un-completes Act 1");
    assert_eq!(
        rt.state.case_threshold_ms, None,
        "reset revokes the snapshot"
    );

    // Replay (restart) of Acts 2/3 revokes their snapshots too.
    let mut s = init();
    switch_scene(&mut s, DemoScene::Refund);
    s.act2_done = true;
    s.case_receipt = Some("RF-4821-001".to_string());
    restart(&mut s);
    assert!(!s.act2_done && s.case_receipt.is_none());

    switch_scene(&mut s, DemoScene::Contract);
    s.act3_done = true;
    s.case_reviewer = Some("Morgan Lee".to_string());
    s.case_decision = Some("approve".to_string());
    restart(&mut s);
    assert!(!s.act3_done && s.case_reviewer.is_none() && s.case_decision.is_none());
}

#[test]
fn contract_correction_keeps_edited_seven_rating_and_redline_text() {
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
    // The reviewer rates §7 high and asks for 120 days — neither the
    // old evidence (medium/30) nor the new (low/60) may overwrite it.
    let table_key = draft_of_state(&s, "redlines");
    s.ui.on_table_cell_edited_typed(
        None,
        "redlines",
        &table_key,
        &format!("{table_key}/f2/1"),
        "f2",
        1,
        "high",
        "select",
    );
    s.ui.on_table_cell_edited_typed(
        None,
        "redlines",
        &table_key,
        &format!("{table_key}/f2/2"),
        "f2",
        2,
        "Require 120 days notice",
        "string",
    );
    s.ui.controller
        .apply_edit(contract_program::CONTRACT_EDIT_PATCH);
    s.ui.sync_edits();

    let rows = s.ui.controller.field_value(None, "redlines");
    let Value::List(list) = &rows else {
        panic!("redline rows: {rows:?}");
    };
    let f2 = list.iter().find(|r| format!("{r:?}").contains("\"f2\""));
    let f2 = f2.expect("§7 row still present after the patch");
    let row_text = format!("{f2:?}");
    assert!(row_text.contains("high"), "retained rating: {row_text}");
    assert!(
        row_text.contains("Require 120 days notice"),
        "retained redline text: {row_text}"
    );

    let text = format!("{:?}", s.ui.controller.tree().expect("tree"));
    assert!(text.contains("low (corrected)"), "§7 evidence downgraded");
    assert!(
        text.contains("30 to 60 days"),
        "evidence states its before/after"
    );
    assert!(
        text.contains("Evidence updated"),
        "tag names the evidence visually"
    );
    assert!(
        text.contains("Updated evidence vs your retained review"),
        "verdict separates evidence from the retained review"
    );
}

#[test]
fn studio_cues_follow_real_edit_state() {
    use rune::{Env, Runtime as UiRuntime};
    // Mid-stream: typing early is invited only once the user has
    // actually edited, and the patch cue names their real edits.
    let s = init();
    assert_eq!(s.scene, DemoScene::Studio);
    let mut rt = UiRuntime::new(
        s,
        view,
        (1280., 800.),
        Env {
            system_dark: true,
            scale: 1.,
        },
    );
    rt.poll = Some(poll);
    rt.on_key = Some(on_key);
    rt.frame(0.);
    for _ in 0..100 {
        if rt.state.sent >= studio::PROGRAM.find("artPanel =").unwrap() {
            break;
        }
        rt.frame(rt.next_wake().expect("replay wake").as_secs_f64());
    }
    assert!(
        !footer_text(&rt).contains("stay yours"),
        "no edits yet: {footer_text}",
        footer_text = footer_text(&rt)
    );
    tap(&mut rt, "FormControl@album#0/Input");
    type_text(&mut rt, " 01");
    assert_eq!(
        rt.state.ui.controller.state_value("$title"),
        Value::Str("Solstice 01".into())
    );
    let mid = footer_text(&rt);
    assert!(
        mid.contains("stay yours"),
        "early typing is cued from the real edit: {mid}"
    );
    run_hands_off(&mut rt, 500);
    assert!(rt.state.edit_applied);
    // Patch evidence is technical chrome now: it lives in the
    // Source inspector, not the always-visible strip.
    assert!(
        !footer_text(&rt).contains("Patch added"),
        "strip stays free of transport detail: {}",
        footer_text(&rt)
    );
    tap(&mut rt, "toggle-source");
    let done = inspector_text(&rt);
    assert!(
        done.contains("Follow-up patch applied"),
        "patch arrival named: {done}"
    );
    assert!(
        done.contains("your edits stay yours"),
        "retained edits named from real state: {done}"
    );
    assert!(has_label(&rt, |n| n == "SOLSTICE 01"));

    // No user edits at all: the patch cue must not invent any.
    let mut s2 = init();
    studio::edited(&mut s2);
    let mut rt2 = UiRuntime::new(
        s2,
        view,
        (1280., 800.),
        Env {
            system_dark: true,
            scale: 1.,
        },
    );
    rt2.frame(0.);
    tap(&mut rt2, "toggle-source");
    let plain = inspector_text(&rt2);
    assert!(plain.contains("Follow-up patch applied"), "{plain}");
    assert!(
        !plain.contains("stay yours"),
        "patch arrival alone claims no edits: {plain}"
    );
}

#[test]
fn gallery_exercises_every_missing_schema_with_fixture_transport() {
    let used = openui_rune::registry::components_used_in(gallery_program::GALLERY_PROGRAM);
    for name in [
        "ImageGallery",
        "LineChart",
        "DatePicker",
        "EntityList",
        "ImageTextLarge",
        "OverviewCardBlock",
        "OverviewCardItem",
        "CompositeCardBlock",
        "CompositeCardItem",
        "VisualCardBlock",
        "VisualCardItem",
        "Slice",
    ] {
        assert!(used.contains(&name), "gallery must exercise {name}");
    }

    let mut rt = complete_runtime(DemoScene::Gallery, (1280.0, 800.0));
    rt.poll = Some(poll);
    for needle in [
        "Large image card",
        "Order #4821",
        "Checkout p95",
        "Northwind SLA",
        "Kyoto nights",
        "Visit date",
    ] {
        assert!(
            has_label(&rt, |n| n == needle),
            "gallery renders {needle:?}"
        );
    }
    assert!(
        find_key(&rt.accessibility_json(), "ImageGallery").is_some(),
        "ImageGallery renders its embedded media"
    );

    // Date selection writes the bound value.
    let date_key = draft_of(&rt, "visitDate");
    rt.update(|st: &mut State, _: &mut Tx| {
        st.ui.on_field_chosen(
            None,
            "DatePicker",
            "visitDate",
            &date_key,
            Value::Str("2026-05-01".into()),
            Some("$visitDate"),
        );
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.ui.controller.state_value("$visitDate"),
        Value::Str("2026-05-01".into())
    );

    // Pressing the composite card runs its block action plan.
    // scroll_to usually stops at the window's bottom edge, so
    // nudge once more to bring the tap point clear of the footer
    // (with the Gallery pane following the stream bottom,
    // scroll_to may already land it mid-window; only nudge then
    // when it actually sits near the footer).
    let item_key = find_key(&rt.accessibility_json(), "CompositeCardItem@compositeItem")
        .expect("composite item rendered");
    scroll_to(&mut rt, &item_key);
    if let Some((_, y)) = rt.find(&item_key)
        && y > 650.0
    {
        rt.wheel(500.0, 400.0, -300.0);
        rt.frame(1.0 / 60.0);
    }
    tap(&mut rt, &item_key);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.ui.controller.state_value("$itemOpened"),
        Value::Bool(true),
        "composite block action set $itemOpened"
    );
    assert!(
        rt.state.last_event.contains("composite card opened"),
        "composite block action reached the host: {:?}",
        rt.state.last_event
    );

    // The Line tab mounts the LineChart pane.
    tap_action(&mut rt, "Line");
    rt.frame(1.0 / 60.0);
    assert!(
        find_key(&rt.accessibility_json(), "LineChart").is_some(),
        "LineChart pane renders after its tab is tapped"
    );

    // Real HTTP/SSE fixture: same additions, media swapped to loopback.
    assert!(
        !gallery_program::gallery_fixture_url_program().contains("data:image/png"),
        "fixture variant swaps embedded media for loopback URLs"
    );
    let (base, mut server) = spawn_fixture();
    use std::io::{Read, Write as _};
    let host = base.strip_prefix("http://").expect("base url");
    let mut stream = std::net::TcpStream::connect(host).expect("connect fixture");
    stream
        .write_all(b"GET /gallery/sse HTTP/1.0\r\nHost: x\r\n\r\n")
        .expect("write request");
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).expect("read response");
    let body = String::from_utf8_lossy(&bytes).into_owned();
    let _ = server.kill();
    let _ = server.wait();
    for needle in [
        "ImageGallery(",
        "DatePicker(",
        "Slice(",
        "EntityList(",
        "img.png",
    ] {
        assert!(body.contains(needle), "gallery SSE serves {needle:?}");
    }
    assert!(
        !body.contains("data:image/png"),
        "gallery SSE uses fixture media URLs, not embedded data"
    );
}

/// The case summary is host chrome outside the generated pane, so
/// the generated-pane fit test never sees it. Drive all three acts
/// genuinely at narrow widths with a long reviewer name and require
/// every summary line to stay inside the case panel.
#[test]
fn case_summary_stays_inside_panel_at_narrow_widths() {
    const LONG_NAME: &str = "Alexandria Featherstonehaugh-Willoughby III";
    // scroll_to wheels over a fixed point that can miss the pane at
    // narrow widths; wheel over the element's own centre instead.
    fn tap_centered(rt: &mut Runtime<State>, name: &str, win_w: f32) {
        let key = action_key(rt, name);
        for _ in 0..240 {
            let (x, y) = rt.find(&key).unwrap_or_else(|| panic!("rect for {name}"));
            if (150.0..650.0).contains(&y) {
                break;
            }
            let dy = if y > 650.0 { -300.0 } else { 300.0 };
            rt.wheel(x.clamp(10.0, win_w - 10.0), 400.0, dy);
            rt.frame(1.0 / 60.0);
        }
        tap(rt, &key);
    }
    for size in [(700.0, 800.0), (520.0, 800.0)] {
        let mut rt = complete_runtime(DemoScene::Analyst, size);
        rt.poll = Some(poll);
        tap(&mut rt, "toggle-source");
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.source_open, "dock closed for the drive");
        complete_act1(&mut rt, 220.0);
        assert!(rt.state.act1_done, "{size:?}");
        scroll_tap_key(&mut rt, "handoffBtn");
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.scene, DemoScene::Refund, "{size:?}");
        rt.update(|st: &mut State, _: &mut Tx| {
            let total = st.source().len();
            push_up_to(st, total);
            st.phase = Phase::Done;
        });
        rt.frame(1.0 / 60.0);
        tap_centered(&mut rt, "Approve $84.50 refund", size.0);
        rt.frame(1.0 / 60.0);
        let _ = run_hands_off(&mut rt, 2000);
        assert!(rt.state.act2_done, "{size:?}");
        tap_centered(&mut rt, "Review Northwind SLA \u{2192}", size.0);
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.scene, DemoScene::Contract, "{size:?}");
        rt.update(|st: &mut State, _: &mut Tx| {
            let total = st.source().len();
            push_up_to(st, total);
            st.phase = Phase::Done;
            st.ui
                .controller
                .write("$reviewer", Value::Str(LONG_NAME.to_string()));
            st.ui
                .controller
                .write("$decision", Value::Str("approve".to_string()));
            let mut attest = openui_lang::Map::new();
            attest.insert("accurate".to_string(), Value::Bool(true));
            st.ui.controller.write("$attest", Value::Map(attest));
        });
        rt.frame(1.0 / 60.0);
        tap_centered(&mut rt, "Sign off review", size.0);
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.act3_done, "{size:?}");

        let summary = summary_text(&rt).unwrap_or_else(|| panic!("summary at {size:?}"));
        assert!(summary.contains(LONG_NAME), "actual reviewer: {summary}");
        assert!(summary.contains("RF-4821-001"), "{summary}");
        assert!(summary.contains("220 ms"), "{summary}");

        // Every descendant of the summary panel stays inside the
        // panel (and the window) horizontally.
        fn scan(
            node: &serde_json::Value,
            panel: [f64; 4],
            win_w: f64,
            label: &str,
            out: &mut Vec<String>,
        ) {
            let key = node.get("key").and_then(|v| v.as_str()).unwrap_or("");
            let name = node.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if let Some(b) = node_bounds(node)
                && key != "case-summary"
                && (b[0] < panel[0] - 1.0
                    || b[0] + b[2] > panel[0] + panel[2] + 1.0
                    || b[0] < -1.0
                    || b[0] + b[2] > win_w + 1.0)
            {
                out.push(format!(
                    "{label}: key={key} name={name:?} bounds={b:?} panel={panel:?}"
                ));
            }
            if let Some(cs) = node.get("children").and_then(|c| c.as_array()) {
                for c in cs {
                    scan(c, panel, win_w, label, out);
                }
            }
        }
        let tree = rt.accessibility_json();
        let panel_node = find_by_key(&tree, "case-summary")
            .unwrap_or_else(|| panic!("case-summary node at {size:?}"));
        let panel = node_bounds(panel_node).expect("summary panel bounds");
        assert!(
            panel[0] >= 0.0 && panel[0] + panel[2] <= f64::from(size.0) + 1.0,
            "panel itself escapes the window at {size:?}: {panel:?}"
        );
        let mut escapes = Vec::new();
        scan(
            panel_node,
            panel,
            f64::from(size.0),
            &format!("case-summary@{size:?}"),
            &mut escapes,
        );
        assert!(
            escapes.is_empty(),
            "summary lines escape the panel at {size:?}:\n{}",
            escapes.join("\n")
        );
    }
}

/// Gallery streaming follow (Rune `stick_bottom`, Gallery pane
/// only): while attached, newly arrived cards stay visible at the
/// pane bottom; wheeling up detaches without fighting the user;
/// wheeling back to the bottom re-attaches; after completion a
/// detached reader is not yanked by interactions; Replay from
/// detached-at-top follows again once content regrows. Driven on real scroll geometry.
#[test]
fn gallery_streaming_follows_until_user_detaches() {
    use rune::{Env, Runtime as UiRuntime};
    let mut s = init();
    switch_scene(&mut s, DemoScene::Gallery);
    let mut rt = UiRuntime::new(
        s,
        view,
        (1240., 820.),
        Env {
            system_dark: true,
            scale: 1.,
        },
    );
    rt.poll = Some(poll);
    rt.on_key = Some(on_key);
    rt.frame(0.);

    let sent_at = |rt: &Runtime<State>, stmt: &str| -> usize {
        rt.state
            .source()
            .find(stmt)
            .unwrap_or_else(|| panic!("statement {stmt}"))
    };
    let advance_until = |rt: &mut Runtime<State>, target: usize| {
        for _ in 0..9000 {
            if rt.state.sent >= target {
                return;
            }
            let dt = rt
                .next_wake()
                .map(|w| w.as_secs_f64())
                .unwrap_or(1.0 / 60.0);
            rt.frame(dt);
        }
        panic!(
            "stream never reached byte {target} (sent {})",
            rt.state.sent
        );
    };
    let rect_of = |rt: &Runtime<State>, frag: &str| -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_ref().is_some_and(|k| k.contains(frag)))
            .unwrap_or_else(|| panic!("element {frag} at sent {}", rt.state.sent))
            .rect
    };
    let pane = |rt: &Runtime<State>| -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| {
                !e.exiting
                    && e.key
                        .as_ref()
                        .is_some_and(|k| k.ends_with("generated-pane"))
            })
            .expect("generated pane")
            .rect
    };
    let at_bottom = |rt: &Runtime<State>, frag: &str| -> bool {
        let p = pane(rt);
        let r = rect_of(rt, frag);
        r[1] < p[1] + p[3] && r[1] + r[3] <= p[1] + p[3] + 1.5
    };
    let wheel = |rt: &mut Runtime<State>, dy: f32| {
        let p = pane(rt);
        rt.wheel(p[0] + p[2] / 2.0, p[1] + p[3] / 2.0, dy);
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
    };

    // Attached from the start: once the Media card has fully
    // arrived (Controls statements begin), it sits at the bottom.
    let controls_at = sent_at(&rt, "controlsCard =");
    advance_until(&mut rt, controls_at);
    assert!(
        at_bottom(&rt, "Card@mediaCard"),
        "following keeps the newest card visible: pane={:?} media={:?}",
        pane(&rt),
        rect_of(&rt, "Card@mediaCard")
    );

    // Wheel up: detach. Further growth must not move the anchor.
    let anchor_before = rect_of(&rt, "Card@introCard")[1];
    for _ in 0..4 {
        wheel(&mut rt, 600.0);
    }
    let anchor = rect_of(&rt, "Card@introCard")[1];
    assert!(
        anchor > anchor_before + 100.0,
        "wheel-up actually scrolled (anchor {anchor_before} -> {anchor})"
    );
    let blocks_at = sent_at(&rt, "blocksCard =");
    advance_until(&mut rt, blocks_at);
    let anchor_after = rect_of(&rt, "Card@introCard")[1];
    assert!(
        (anchor_after - anchor).abs() <= 1.5,
        "detached: streaming did not yank the reader (anchor {anchor} -> {anchor_after})"
    );
    assert!(
        !at_bottom(&rt, "Card@controlsCard"),
        "detached: newest card stays below the fold"
    );

    // Wheel back down to the bottom: re-attach and follow again.
    let modal_at = sent_at(&rt, "galleryModal =");
    let mut reattached = false;
    for _ in 0..40 {
        if at_bottom(&rt, "Card@controlsCard") {
            reattached = true;
            break;
        }
        wheel(&mut rt, -600.0);
    }
    assert!(reattached, "wheel-down returned to the bottom");
    advance_until(&mut rt, modal_at);
    assert!(
        at_bottom(&rt, "Card@blocksCard"),
        "re-attached: growth follows to the bottom again"
    );

    // Completion while attached ends at the bottom (edit included).
    let _ = run_hands_off(&mut rt, 9000);
    assert_eq!(rt.state.phase, Phase::Done, "stream completed");
    assert!(
        at_bottom(&rt, "Card@blocksCard"),
        "completed stream rests at the bottom"
    );

    // Detached after completion: interacting (opening the help
    // modal) must not yank the pane.
    for _ in 0..4 {
        wheel(&mut rt, 600.0);
    }
    let anchor = rect_of(&rt, "Card@introCard")[1];
    tap(&mut rt, "helpBtn");
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    let after = rect_of(&rt, "Card@introCard")[1];
    assert!(
        (after - anchor).abs() <= 1.5,
        "completed+detached interaction did not jump the pane ({anchor} -> {after})"
    );

    // Replay while detached-at-top: content restarts short, the
    // offset clamps to the bottom, and follow engages again as
    // the stream grows past the viewport. Playback lives in the
    // Source inspector now.
    tap(&mut rt, "toggle-source");
    tap(&mut rt, "play-replay");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.scene, DemoScene::Gallery);
    assert!(rt.state.sent < controls_at, "replay restarted the stream");
    advance_until(&mut rt, controls_at);
    assert!(
        at_bottom(&rt, "Card@mediaCard"),
        "after Replay the pane follows again"
    );
}

/// The Source inspector is one common shell across every scene:
/// closed by default (no code, waveform or playback chrome in the
/// demo body, only the disclosure strip), and the same toggle
/// opens it everywhere with the same controls inside.
#[test]
fn inspector_is_common_and_closed_by_default() {
    use rune::{Env, Runtime as UiRuntime};
    for scene in [
        DemoScene::Studio,
        DemoScene::Analyst,
        DemoScene::Refund,
        DemoScene::Contract,
        DemoScene::Gallery,
        DemoScene::Functions,
        DemoScene::Travel,
    ] {
        let mut s = init();
        switch_scene(&mut s, scene);
        assert!(!s.source_open, "{scene:?} starts closed");
        let mut rt = UiRuntime::new(
            s,
            view,
            (1240., 820.),
            Env {
                system_dark: true,
                scale: 1.,
            },
        );
        rt.poll = Some(poll);
        rt.on_key = Some(on_key);
        rt.frame(0.);
        let closed = rt.accessibility_json();
        for absent in [
            "source-inspector",
            "source-lines",
            "play-replay",
            "toggle-network",
        ] {
            assert!(
                find_key(&closed, absent).is_none(),
                "{scene:?}: no {absent} chrome by default"
            );
        }
        let strip = footer_text(&rt);
        assert!(
            strip.contains("Local replay"),
            "{scene:?} disclosure: {strip}"
        );
        if scene == DemoScene::Studio {
            assert!(!strip.contains("Simulated"), "{scene:?}: {strip}");
            assert!(
                find_key(&closed, "byte-trace").is_none(),
                "closed: no waveform"
            );
        } else {
            assert!(strip.contains("Simulated tools"), "{scene:?}: {strip}");
        }
        tap(&mut rt, "toggle-source");
        rt.frame(1.0 / 60.0);
        let open = rt.accessibility_json();
        for present in [
            "source-inspector",
            "source-lines",
            "play-replay",
            "source-meta",
            "toggle-connection",
        ] {
            assert!(
                find_key(&open, present).is_some(),
                "{scene:?}: inspector shows {present} when open"
            );
        }
        // Source is the single network entry point: no standalone
        // HTTP/SSE toggle anywhere, and Connection settings stay
        // collapsed (endpoint field absent) until expanded.
        for absent in ["toggle-network", "connection-settings", "endpoint-input"] {
            assert!(
                find_key(&open, absent).is_none(),
                "{scene:?}: no {absent} in the open inspector by default"
            );
        }
        // Shared playback keeps full text labels at this width:
        // an icon-only Replay would be far narrower.
        let replay = bounds_by_key(&open, "play-replay");
        assert!(
            replay[2] > 60.0,
            "{scene:?}: Replay keeps its full label (width {}), not icon-only",
            replay[2]
        );
        assert!(
            find_key(&open, "byte-trace").is_none(),
            "{scene:?}: no seek waveform in any Source dock"
        );
        tap(&mut rt, "toggle-source");
        rt.frame(1.0 / 60.0);
        assert!(
            find_key(&rt.accessibility_json(), "source-inspector").is_none(),
            "{scene:?}: closing Source removes the inspector"
        );
    }
}

/// Opening/closing Source is a pure view toggle: drafts, live
/// progress and pane scroll survive it in both directions.
#[test]
fn inspector_toggle_preserves_drafts_progress_and_scroll() {
    // Gallery at a narrow stacked width: pane width does not
    // change when the inspector opens below it.
    let mut rt = complete_runtime(DemoScene::Gallery, (700.0, 820.0));
    rt.poll = Some(poll);
    // Close the inspector complete_runtime opened, then draft a note.
    tap(&mut rt, "toggle-source");
    rt.frame(1.0 / 60.0);
    let note_key = draft_of(&rt, "note");
    rt.update(|st: &mut State, _: &mut Tx| {
        st.ui
            .edits
            .get_mut(&note_key)
            .expect("note draft")
            .replace_text("keep this draft".to_string());
        st.ui
            .on_field_typed(None, "TextArea", "note", &note_key, Some("$note"));
    });
    rt.frame(1.0 / 60.0);
    let sent_before = rt.state.sent;
    // Scroll up and anchor on the intro card.
    let pane_center = {
        let els = rt.elements();
        let p = els
            .iter()
            .find(|e| {
                !e.exiting
                    && e.key
                        .as_ref()
                        .is_some_and(|k| k.ends_with("generated-pane"))
            })
            .expect("pane")
            .rect;
        (p[0] + p[2] / 2.0, p[1] + p[3] / 2.0)
    };
    for _ in 0..6 {
        rt.wheel(pane_center.0, pane_center.1, 600.0);
        rt.frame(1.0 / 60.0);
    }
    let anchor = |rt: &Runtime<State>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_ref().is_some_and(|k| k.contains("Card@introCard")))
            .expect("intro card")
            .rect[1]
    };
    let before = anchor(&rt);
    tap(&mut rt, "toggle-source");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.source_open);
    assert_eq!(
        rt.state.ui.controller.state_value("$note"),
        Value::Str("keep this draft".into()),
        "draft survives opening Source"
    );
    assert_eq!(rt.state.sent, sent_before, "progress untouched by toggle");
    let opened = anchor(&rt);
    assert!(
        (opened - before).abs() <= 1.5,
        "scroll preserved across open ({before} -> {opened})"
    );
    tap(&mut rt, "toggle-source");
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.source_open);
    assert_eq!(
        rt.state.ui.controller.state_value("$note"),
        Value::Str("keep this draft".into()),
        "draft survives closing Source"
    );
    let closed = anchor(&rt);
    assert!(
        (closed - before).abs() <= 1.5,
        "scroll preserved across close ({before} -> {closed})"
    );
}

/// The inspector header (title + stacked metadata) never overlaps
/// itself or escapes the panel at supported widths.
#[test]
fn inspector_header_never_overlaps() {
    for scene in [DemoScene::Studio, DemoScene::Gallery] {
        for size in [(520.0, 800.0), (700.0, 800.0), (1240.0, 800.0)] {
            let mut rt = complete_runtime(scene, size);
            rt.frame(0.);
            let tree = rt.accessibility_json();
            let panel = find_by_key(&tree, "source-inspector")
                .and_then(node_bounds)
                .unwrap_or_else(|| panic!("inspector {scene:?}@{size:?}"));
            let title = find_by_key(&tree, "source-title")
                .and_then(node_bounds)
                .expect("source title");
            let meta = find_by_key(&tree, "source-meta")
                .and_then(node_bounds)
                .expect("source meta");
            let overlap = title[0] < meta[0] + meta[2]
                && meta[0] < title[0] + title[2]
                && title[1] < meta[1] + meta[3]
                && meta[1] < title[1] + title[3];
            assert!(
                !overlap,
                "{scene:?}@{size:?}: header title/meta overlap {title:?} {meta:?}"
            );
            for (tag, b) in [("title", title), ("meta", meta)] {
                assert!(
                    b[0] >= panel[0] - 1.0
                        && b[0] + b[2] <= panel[0] + panel[2] + 1.0
                        && b[1] >= panel[1] - 1.0
                        && b[1] + b[3] <= panel[1] + panel[3] + 1.0,
                    "{scene:?}@{size:?}: {tag} {b:?} escapes panel {panel:?}"
                );
            }
        }
    }
}

/// Diagnostics and connection settings are reachable in the
/// inspector; a network failure still warns in the closed app view.
#[test]
fn inspector_diagnostics_and_network_failure_surface() {
    use rune::{Env, Runtime as UiRuntime};
    let mut s = init();
    switch_scene(&mut s, DemoScene::Gallery);
    let mut rt = UiRuntime::new(
        s,
        view,
        (1240., 820.),
        Env {
            system_dark: true,
            scale: 1.,
        },
    );
    rt.poll = Some(poll);
    rt.frame(0.);
    // Failure while closed: concise strip warning, no inspector.
    rt.update(|st: &mut State, _: &mut Tx| {
        st.mode = Mode::Network;
        st.net_error = Some("connection refused".into());
    });
    rt.frame(1.0 / 60.0);
    let strip = footer_text(&rt);
    assert!(
        strip.contains("Connection failed"),
        "closed strip warns on failure: {strip}"
    );
    assert!(find_key(&rt.accessibility_json(), "source-inspector").is_none());
    // The strip warning opens Source with Connection expanded:
    // the failure's remedy (endpoint field) is one tap away, and
    // Source -> Connection is the only network entry point.
    tap(&mut rt, "source-warn-open");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.source_open && rt.state.conn_open);
    let insp = inspector_text(&rt);
    assert!(
        insp.contains("Network stream failed"),
        "status detail: {insp}"
    );
    assert!(insp.contains("connection refused"), "error detail: {insp}");
    assert!(
        find_key(&rt.accessibility_json(), "endpoint-input").is_some(),
        "endpoint field lives in Source -> Connection"
    );
    // Collapsing Connection returns the code slot.
    tap(&mut rt, "toggle-connection");
    rt.frame(1.0 / 60.0);
    assert!(find_key(&rt.accessibility_json(), "source-lines").is_some());
    assert!(find_key(&rt.accessibility_json(), "endpoint-input").is_none());
    assert!(
        insp.contains("Runtime issues"),
        "diagnostics section: {insp}"
    );
    tap(&mut rt, "toggle-problems");
    rt.frame(1.0 / 60.0);
    assert!(
        find_key(&rt.accessibility_json(), "problem-detail").is_some(),
        "problem detail expands inside the inspector"
    );
}

/// The code viewport keeps a usable height (>= 160pt) in the
/// normal Source view at every supported width, split and
/// stacked alike. Presence of the node is not enough: the
/// measured viewport box must fit inside the panel.
#[test]
fn source_code_viewport_stays_usable_at_supported_widths() {
    for scene in [DemoScene::Studio, DemoScene::Analyst, DemoScene::Gallery] {
        for size in [(520.0, 800.0), (700.0, 800.0), (1240.0, 800.0)] {
            let rt = complete_runtime(scene, size);
            let tree = rt.accessibility_json();
            let panel = bounds_by_key(&tree, "source-inspector");
            let code = bounds_by_key(&tree, "source-lines");
            assert!(
                code[3] >= 160.0,
                "{scene:?}@{size:?}: code viewport {}pt < 160pt (panel {panel:?} code {code:?})",
                code[3]
            );
            assert!(
                code[1] >= panel[1] - 1.0
                    && code[1] + code[3] <= panel[1] + panel[3] + 1.0
                    && code[0] >= panel[0] - 1.0
                    && code[0] + code[2] <= panel[0] + panel[2] + 1.0,
                "{scene:?}@{size:?}: code {code:?} escapes panel {panel:?}"
            );
        }
    }
}

/// Connection is a collapsed-by-default disclosure inside Source:
/// expanding swaps a bounded settings view into the code slot,
/// preserves the endpoint text, and makes no network request.
#[test]
fn connection_disclosure_swaps_settings_without_losing_endpoint() {
    let mut rt = complete_runtime(DemoScene::Gallery, (1240.0, 800.0));
    assert!(!rt.state.conn_open, "Connection collapsed by default");
    let tree = rt.accessibility_json();
    assert!(find_key(&tree, "source-lines").is_some());
    assert!(
        find_key(&tree, "endpoint-input").is_none(),
        "no endpoint field while collapsed"
    );
    assert!(find_key(&tree, "connection-settings").is_none());
    rt.update(|st: &mut State, _: &mut Tx| {
        st.endpoint
            .replace_text("http://127.0.0.1:9999/custom/sse".to_string());
    });
    rt.frame(1.0 / 60.0);
    tap(&mut rt, "toggle-connection");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.conn_open);
    assert_eq!(rt.state.mode, Mode::Replay, "expanding connects nothing");
    assert!(rt.state.transport.is_none());
    let tree = rt.accessibility_json();
    assert!(
        find_key(&tree, "endpoint-input").is_some(),
        "endpoint reachable via Source -> Connection"
    );
    assert!(
        find_key(&tree, "source-lines").is_none(),
        "settings take the code slot while expanded"
    );
    let settings = bounds_by_key(&tree, "connection-settings");
    assert!(
        settings[3] >= 160.0,
        "settings view gets the bounded slot: {settings:?}"
    );
    assert_eq!(rt.state.endpoint.text, "http://127.0.0.1:9999/custom/sse");
    tap(&mut rt, "toggle-connection");
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.conn_open);
    let tree = rt.accessibility_json();
    assert!(
        find_key(&tree, "source-lines").is_some(),
        "code returns on collapse"
    );
    assert_eq!(
        rt.state.endpoint.text, "http://127.0.0.1:9999/custom/sse",
        "endpoint survives collapse/expand"
    );
}

/// The shared inspector playback controls drive the real stream
/// (runtime presses, measured progress), in a generic scene whose
/// bespoke button row was removed and in a Desk act.
#[test]
fn shared_playback_controls_drive_pause_step_resume_replay() {
    use rune::{Env, Runtime as UiRuntime};
    for scene in [DemoScene::Gallery, DemoScene::Analyst] {
        let mut s = init();
        switch_scene(&mut s, scene);
        let mut rt = UiRuntime::new(
            s,
            view,
            (1240., 820.),
            Env {
                system_dark: true,
                scale: 1.,
            },
        );
        rt.poll = Some(poll);
        rt.on_key = Some(on_key);
        rt.frame(0.);
        for _ in 0..40 {
            if rt.state.sent > 0 && rt.state.phase == Phase::Streaming {
                break;
            }
            let dt = rt
                .next_wake()
                .map(|d| d.as_secs_f64())
                .unwrap_or(1.0 / 60.0);
            rt.frame(dt);
        }
        assert_eq!(rt.state.phase, Phase::Streaming, "{scene:?} streaming");
        tap(&mut rt, "toggle-source");
        rt.frame(1.0 / 60.0);
        // Pause freezes progress.
        tap(&mut rt, "pause-replay");
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.phase, Phase::Held, "{scene:?} pause holds");
        let held_at = rt.state.sent;
        for _ in 0..10 {
            rt.frame(1.0 / 60.0);
        }
        assert_eq!(rt.state.sent, held_at, "{scene:?} no progress while held");
        // Step advances one chunk and stays held.
        tap(&mut rt, "step-replay");
        rt.frame(1.0 / 60.0);
        assert!(rt.state.sent > held_at, "{scene:?} step advances");
        assert_eq!(
            rt.state.phase,
            Phase::Held,
            "{scene:?} still held after one step"
        );
        // Resume (same key) streams forward again.
        tap(&mut rt, "pause-replay");
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.phase, Phase::Streaming, "{scene:?} resumes");
        let resumed_at = rt.state.sent;
        for _ in 0..6 {
            let dt = rt
                .next_wake()
                .map(|d| d.as_secs_f64())
                .unwrap_or(1.0 / 60.0);
            rt.frame(dt);
        }
        assert!(
            rt.state.sent > resumed_at,
            "{scene:?} progress after resume"
        );
        // Replay restarts from the beginning and streams again.
        let before_replay = rt.state.sent;
        tap(&mut rt, "play-replay");
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.sent < before_replay,
            "{scene:?} replay resets progress ({} !< {})",
            rt.state.sent,
            before_replay
        );
        assert_eq!(
            rt.state.phase,
            Phase::Streaming,
            "{scene:?} replay streams again"
        );
    }
}

/// One persistent shell: at any given window size every destination
/// shows the same header (same height, same Source position, same
/// nav order) with exactly its own destination marked selected, and
/// no legacy sidebar anywhere.
#[test]
fn shared_header_is_stable_with_correct_active_state_everywhere() {
    use rune::{Env, Runtime as UiRuntime};
    let expected = [
        (DemoScene::Studio, "scene-studio"),
        (DemoScene::Analyst, "scene-analyst"),
        (DemoScene::Refund, "scene-analyst"),
        (DemoScene::Contract, "scene-analyst"),
        (DemoScene::Gallery, "scene-gallery"),
        (DemoScene::Travel, "scene-travel"),
        (DemoScene::Functions, "scene-functions"),
    ];
    let nav_keys = [
        "scene-studio",
        "scene-analyst",
        "scene-gallery",
        "scene-travel",
        "scene-functions",
    ];
    for size in [(1240.0, 800.0), (700.0, 800.0)] {
        let mut reference: Option<[f64; 4]> = None;
        for (scene, active_key) in expected {
            let mut s = init();
            switch_scene(&mut s, scene);
            let mut rt = UiRuntime::new(
                s,
                view,
                size,
                Env {
                    system_dark: true,
                    scale: 1.,
                },
            );
            rt.poll = Some(poll);
            rt.on_key = Some(on_key);
            rt.frame(0.);
            let tree = rt.accessibility_json();
            assert!(
                find_key(&tree, "sidebar").is_none(),
                "{scene:?}@{size:?}: no legacy sidebar"
            );
            for key in nav_keys {
                assert!(
                    find_by_key(&tree, key).is_some(),
                    "{scene:?}@{size:?}: nav {key} present"
                );
            }
            // Exactly the current destination is marked selected.
            let els = rt.elements();
            for key in nav_keys {
                let el = els
                    .iter()
                    .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                    .unwrap_or_else(|| panic!("{key} element {scene:?}"));
                assert_eq!(
                    el.item_selected,
                    key == active_key,
                    "{scene:?}@{size:?}: {key} selected={} want={}",
                    el.item_selected,
                    key == active_key
                );
            }
            // Header geometry is identical across destinations:
            // same Source toggle bounds at the same window size.
            let src_btn = bounds_by_key(&tree, "toggle-source");
            match reference {
                None => reference = Some(src_btn),
                Some(r) => assert!(
                    (src_btn[0] - r[0]).abs() <= 1.5
                        && (src_btn[1] - r[1]).abs() <= 1.5
                        && (src_btn[2] - r[2]).abs() <= 1.5
                        && (src_btn[3] - r[3]).abs() <= 1.5,
                    "{scene:?}@{size:?}: Source toggle bounds {src_btn:?} \
                     differ from first destination {r:?}"
                ),
            }
        }
    }
}

/// The dock is flush with the window edge, spans the body height
/// (wide) or full width at bounded height (narrow), never overlaps
/// the generated pane, and scrolls independently of it.
#[test]
fn source_dock_is_flush_outside_app_scroll() {
    use rune::Runtime as UiRuntime;
    // Wide: right dock flush right, top under header, bottom at strip.
    let rt = complete_runtime(DemoScene::Gallery, (1240.0, 800.0));
    let tree = rt.accessibility_json();
    let dock = bounds_by_key(&tree, "source-inspector");
    let pane = bounds_by_key(&tree, "generated-pane");
    let strip = bounds_by_key(&tree, "demo-footer");
    assert!(
        (dock[0] + dock[2] - 1240.).abs() <= 1.5,
        "wide: dock flush right {dock:?}"
    );
    assert!(
        (dock[1] + dock[3] - strip[1]).abs() <= 1.5,
        "wide: dock bottom meets strip top {dock:?} strip {strip:?}"
    );
    assert!(
        dock[0] >= pane[0] + pane[2] - 1.5,
        "wide: no overlap with pane {pane:?} dock {dock:?}"
    );
    assert!(find_key(&tree, "dock-splitter").is_some(), "wide splitter");
    // Narrow: bottom dock full width, bottom at strip, below pane.
    let rt = complete_runtime(DemoScene::Gallery, (700.0, 800.0));
    let tree = rt.accessibility_json();
    let dock = bounds_by_key(&tree, "source-inspector");
    let strip = bounds_by_key(&tree, "demo-footer");
    assert!(
        dock[0] <= 1.5 && dock[2] >= 698.,
        "narrow: full width {dock:?}"
    );
    assert!(
        (dock[1] + dock[3] - strip[1]).abs() <= 1.5,
        "narrow: dock bottom meets strip top {dock:?} strip {strip:?}"
    );
    assert!(
        find_key(&tree, "dock-splitter").is_some(),
        "narrow splitter"
    );

    // Independent scrolling at narrow width: wheeling the dock
    // moves code but not the app; wheeling the app moves the app
    // but not the dock.
    let mut rt = complete_runtime(DemoScene::Gallery, (700.0, 800.0));
    let line_y = |rt: &UiRuntime<State>| {
        rt.elements()
            .into_iter()
            .find(|e| {
                !e.exiting
                    && e.key
                        .as_ref()
                        .is_some_and(|k| k.ends_with("source-line#115"))
            })
            .expect("last source line")
            .rect[1]
    };
    let card_y = |rt: &UiRuntime<State>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_ref().is_some_and(|k| k.contains("Card@introCard")))
            .expect("intro card")
            .rect[1]
    };
    let (code_x, code_y) = {
        let b = bounds_by_key(&rt.accessibility_json(), "source-lines");
        ((b[0] + b[2] / 2.) as f32, (b[1] + b[3] / 2.) as f32)
    };
    let line_before = line_y(&rt);
    let card_before = card_y(&rt);
    for _ in 0..6 {
        rt.wheel(code_x, code_y, 600.0);
        rt.frame(1.0 / 60.0);
    }
    assert!(
        line_y(&rt) > line_before + 10.,
        "dock scroll moved through code history ({} -> {})",
        line_before,
        line_y(&rt)
    );
    assert!(
        (card_y(&rt) - card_before).abs() <= 1.5,
        "dock scroll left the app untouched ({} -> {})",
        card_before,
        card_y(&rt)
    );
    let line_after_dock = line_y(&rt);
    let (pane_x, pane_y) = {
        let b = bounds_by_key(&rt.accessibility_json(), "generated-pane");
        (
            (b[0] + b[2] / 2.) as f32,
            ((b[1] + 40.).min(b[1] + b[3] - 5.)) as f32,
        )
    };
    for _ in 0..6 {
        rt.wheel(pane_x, pane_y, 600.0);
        rt.frame(1.0 / 60.0);
    }
    assert!(
        (card_y(&rt) - card_before).abs() > 10.,
        "app scroll moved the app ({} -> {})",
        card_before,
        card_y(&rt)
    );
    assert!(
        (line_y(&rt) - line_after_dock).abs() <= 1.5,
        "app scroll left the dock untouched ({} -> {})",
        line_after_dock,
        line_y(&rt)
    );
}

/// The splitter drags the dock size (wide width and narrow height),
/// the choice persists across scene switches, and the shell clamps
/// outrageous values so the app keeps usable space.
#[test]
fn dock_splitter_resizes_and_clamps() {
    let mut rt = complete_runtime(DemoScene::Gallery, (1240.0, 800.0));
    let split = bounds_by_key(&rt.accessibility_json(), "dock-splitter");
    let (cx, cy) = (
        (split[0] + split[2] / 2.) as f32,
        (split[1] + split[3] / 2.) as f32,
    );
    let w0 = rt.state.dock_w;
    rt.pointer_down(cx, cy);
    rt.pointer_move(cx - 80., cy);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(cx - 160., cy);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(cx - 160., cy);
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state.dock_w > w0 + 100.,
        "drag left widened dock ({} -> {})",
        w0,
        rt.state.dock_w
    );
    let widened = bounds_by_key(&rt.accessibility_json(), "source-inspector");
    assert!(
        widened[2] > 400.,
        "dock visibly widened: {widened:?} (was {w0})"
    );
    // Persisted across a scene switch.
    let kept = rt.state.dock_w;
    tap(&mut rt, "scene-analyst");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.dock_w, kept, "size persists across scenes");

    // Outrageous stored sizes clamp at layout: wide dock leaves the
    // app at least 380px; bottom dock stays within its bound.
    let mut rt = complete_runtime(DemoScene::Gallery, (1240.0, 800.0));
    rt.update(|st: &mut State, _: &mut Tx| st.dock_w = 9999.);
    rt.frame(1.0 / 60.0);
    let dock = bounds_by_key(&rt.accessibility_json(), "source-inspector");
    assert!(
        dock[2] <= 860.5 && dock[2] >= 280.,
        "wide dock clamped: {dock:?}"
    );
    let mut rt = complete_runtime(DemoScene::Gallery, (700.0, 800.0));
    rt.update(|st: &mut State, _: &mut Tx| st.dock_h = 9999.);
    rt.frame(1.0 / 60.0);
    let dock = bounds_by_key(&rt.accessibility_json(), "source-inspector");
    assert!(
        dock[3] <= 496.5 && dock[3] >= 340.,
        "bottom dock clamped: {dock:?}"
    );
}

/// The Source dock structure is identical in every scene and in
/// streaming and done states; Desk task beats stay in the app body.
#[test]
fn source_dock_structure_is_identical_across_scenes() {
    let keys = [
        "source-inspector",
        "source-title",
        "source-meta",
        "source-controls",
        "play-replay",
        "close-source",
        "source-progress",
        "source-lines",
        "toggle-connection",
        "source-diagnostics",
    ];
    for scene in [DemoScene::Studio, DemoScene::Analyst, DemoScene::Gallery] {
        // Done state (complete_runtime opens the dock).
        let rt = complete_runtime(scene, (1240.0, 800.0));
        let tree = rt.accessibility_json();
        let dock_node = find_by_key(&tree, "source-inspector").expect("dock");
        for key in keys {
            assert!(
                find_by_key(dock_node, key).is_some(),
                "{scene:?} done: dock shows {key}"
            );
        }
        assert!(
            find_by_key(dock_node, "byte-trace").is_none(),
            "{scene:?}: no seek waveform in dock"
        );
        assert!(
            find_by_key(dock_node, "cue-strip").is_none(),
            "{scene:?}: task beats are not inside the dock"
        );
        assert!(
            find_by_key(dock_node, "connection-settings").is_none(),
            "{scene:?}: Connection collapsed by default"
        );
    }
}
