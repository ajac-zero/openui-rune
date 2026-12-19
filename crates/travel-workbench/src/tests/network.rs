use super::*;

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
                |st| st.net_done && st.ui.controller.finished() && !st.ui.controller.is_streaming(),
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
                |st| st.net_done && st.ui.controller.finished() && !st.ui.controller.is_streaming(),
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
