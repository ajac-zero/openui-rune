use super::*;

#[test]
fn studio_stream_is_editable_before_the_patch_and_after_seeking() {
    use openui_lang::Value;
    let s = init();
    assert_eq!(s.scene, DemoScene::Studio);
    let mut rt = Runtime::new(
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
    assert!(rt.state.sent < studio::PROGRAM.len());
    assert!(!has_label(&rt, |n| n == "Press vinyl"));
    tap(&mut rt, "FormControl@album#0/Input");
    type_text(&mut rt, " 01");
    assert_eq!(rt.state.scene, DemoScene::Studio);
    assert_eq!(rt.state.phase, Phase::Streaming);
    let title = rt.state.ui.controller.state_value("$title");
    assert_eq!(title, Value::Str("Solstice 01".into()));
    assert!(has_label(&rt, |n| n == "SOLSTICE 01"));
    run_hands_off(&mut rt, 500);
    assert!(rt.state.edit_applied);
    assert_eq!(rt.state.ui.controller.state_value("$title"), title);
    assert!(has_label(&rt, |n| n == "Press vinyl"));
    assert!(rt.state.ui.controller.reportable_problems().is_empty());
    tap(&mut rt, "Button@ice");
    assert_eq!(
        rt.state.ui.controller.state_value("$ink"),
        Value::Str("Glacier".into())
    );
    tap(&mut rt, "Button@press");
    assert_eq!(
        rt.state.ui.controller.state_value("$pressed"),
        Value::Bool(true)
    );
    assert!(has_label(&rt, |n| n == "Back to sleeve"));
    tap(&mut rt, "Button@press");
    tap(&mut rt, "Button@remix");
    assert_eq!(
        rt.state.ui.controller.state_value("$ink"),
        Value::Str("Iris".into())
    );
    assert_eq!(
        rt.state.ui.controller.state_value("$scale"),
        Value::List(vec![Value::Num(52.)])
    );
    assert_eq!(
        rt.state.ui.controller.state_value("$tilt"),
        Value::List(vec![Value::Num(-18.)])
    );
    // Playback (waveform seek, step, pause) now lives in the
    // Source inspector; opening it must not lose the edit above.
    tap(&mut rt, "toggle-source");
    tap(&mut rt, "byte-trace");
    assert_eq!(rt.state.phase, Phase::Held);
    assert!(!rt.state.edit_applied);
    assert!(!has_label(&rt, |n| n == "Press vinyl"));
    let cursor = rt.state.sent;
    assert!((800..900).contains(&cursor));
    assert_eq!(rt.state.ui.controller.source(), &studio::PROGRAM[..cursor]);
    tap(&mut rt, "step-replay");
    assert!(rt.state.sent > cursor);
    tap(&mut rt, "pause-replay");
    run_hands_off(&mut rt, 500);
    assert_eq!(rt.state.phase, Phase::Done);
    assert!(rt.state.edit_applied);
    assert!(has_label(&rt, |n| n == "SOLSTICE 01"));
    assert!(rt.next_wake().is_none());
    tap(&mut rt, "Button@reset");
    assert_eq!(
        rt.state.ui.controller.state_value("$ink"),
        Value::Str("Ember".into())
    );
    assert_eq!(rt.state.ui.controller.state_value("$title"), title);
    // (Source was opened above for the waveform; it stays open.)
    assert!(rt.state.source_open);
    assert!(find_key(&rt.accessibility_json(), "source-inspector").is_some());
    tap(&mut rt, "scene-analyst");
    assert_eq!(rt.state.scene, DemoScene::Analyst);
    assert!(rt.state.endpoint.text.ends_with("/analyst/sse"));
    tap(&mut rt, "scene-studio");
    assert_eq!(rt.state.scene, DemoScene::Studio);
    assert!(rt.state.endpoint.text.ends_with("/studio/sse"));
}

#[test]
fn studio_action_fits_above_the_transport_on_a_short_laptop() {
    let mut s = init();
    studio::edited(&mut s);
    let mut rt = Runtime::new(
        s,
        view,
        (900., 680.),
        Env {
            system_dark: true,
            scale: 1.,
        },
    );
    rt.frame(0.);
    let tree = rt.accessibility_json();
    let press = find_key(&tree, "Button@press").expect("patched action");
    let [_, y, _, height] = bounds_by_key(&tree, &press);
    assert!(y + height < bounds_by_key(&tree, "demo-footer")[1]);
}

#[test]
fn studio_sse_adopts_the_extension_and_retains_user_edits_on_final() {
    use openui_lang::Value;
    let (base, mut server) = spawn_fixture();
    let mut s = init();
    s.endpoint = TextEdit::new(format!("{base}/studio/sse"));
    connect(&mut s);
    let start = std::time::Instant::now();
    let title = Value::Str("Aurora".into());
    let mut wrote = false;
    while s.transport.is_some() && start.elapsed().as_secs() < 15 {
        std::thread::sleep(std::time::Duration::from_millis(15));
        pump_network(&mut s);
        if !wrote
            && s.ui
                .controller
                .field_instances()
                .iter()
                .any(|i| i.name == "title")
            && s.transport.is_some()
        {
            let draft = draft_of_state(&s, "title");
            s.ui.on_field_chosen(
                None,
                "Input",
                "title",
                &draft,
                title.clone(),
                Some("$title"),
            );
            wrote = true;
        }
    }
    let _ = server.kill();
    let _ = server.wait();
    assert!(
        wrote && s.net_done && s.net_error.is_none(),
        "{:?}",
        s.net_error
    );
    assert!(s.ui.controller.source().contains("Press vinyl"));
    assert!(s.ui.controller.reportable_problems().is_empty());
    assert_eq!(s.ui.controller.state_value("$title"), title);
    apply_final(&mut s, studio::PROGRAM);
    assert_eq!(s.ui.controller.state_value("$title"), title);
    assert!(s.ui.controller.reportable_problems().is_empty());
    let mut rt = Runtime::new(
        s,
        view,
        (1120., 740.),
        Env {
            system_dark: true,
            scale: 1.,
        },
    );
    rt.frame(0.);
    assert!(has_label(&rt, |n| n == "AURORA"));
    assert!(has_label(&rt, |n| n == "Copy cover"));
}

#[test]
fn copy_cover_sends_only_the_lettered_square_even_with_vinyl_out() {
    // Act as the clipboard host: test the actual PNG and both write
    // callbacks without touching the developer's system clipboard.
    fn capture(rt: &mut Runtime<State>, accept: bool) -> Vec<u8> {
        let (wake, ready) = std::sync::mpsc::channel();
        studio::setup(
            &mut rt.state,
            std::sync::Arc::new(move || {
                let _ = wake.send(());
            }),
        );
        tap(rt, "copy-cover");
        ready
            .recv_timeout(std::time::Duration::from_secs(15))
            .expect("export completion wake");
        rt.frame(1. / 60.);
        let request = rt.take_copy_request().expect("host copy request");
        let image = request.content().image().expect("PNG artwork");
        assert_eq!(image.size(), (1024, 1024));
        let result = if accept {
            Ok(())
        } else {
            Err(rune::CopyError::Failed("unavailable".into()))
        };
        assert!(rt.complete_copy(request.id().unwrap(), result));
        rt.frame(1. / 60.);
        let notice = if accept { "Copied!" } else { "Copy failed" };
        assert!(has_label(rt, |n| n == notice));
        image.png().to_vec()
    }

    let mut s = init();
    studio::edited(&mut s);
    let mut rt = Runtime::new(
        s,
        view,
        (1280., 800.),
        Env {
            system_dark: true,
            scale: 1.,
        },
    );
    rt.poll = Some(poll);
    rt.frame(0.);
    assert!(rt.take_copy_request().is_none());
    let original = capture(&mut rt, true);
    tap(&mut rt, "FormControl@album#0/Input");
    type_text(&mut rt, " II");
    let edited = capture(&mut rt, true);
    assert!(original != edited, "lettering missing");
    tap(&mut rt, "Button@press");
    for _ in 0..60 {
        rt.frame(1. / 60.);
    }
    assert!(has_label(&rt, |n| n == "Back to sleeve"));
    assert!(
        capture(&mut rt, false) == edited,
        "disc or controls leaked into print"
    );
}

/// Toggling Source while the stream is actively running is a pure
/// view change: progress keeps advancing with the inspector open
/// and after closing it, and the early-typed draft survives both.
#[test]
fn source_toggle_while_streaming_preserves_draft_and_progress() {
    use openui_lang::Value;
    let s = init();
    assert_eq!(s.scene, DemoScene::Studio);
    let mut rt = Runtime::new(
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
    assert_eq!(rt.state.phase, Phase::Streaming);
    tap(&mut rt, "FormControl@album#0/Input");
    type_text(&mut rt, " 01");
    assert_eq!(
        rt.state.ui.controller.state_value("$title"),
        Value::Str("Solstice 01".into())
    );
    let sent0 = rt.state.sent;
    // Open Source mid-stream: the stream keeps advancing behind it.
    tap(&mut rt, "toggle-source");
    assert!(rt.state.source_open);
    for _ in 0..4 {
        match rt.next_wake() {
            Some(d) => {
                rt.frame(d.as_secs_f64());
            }
            None => break,
        }
    }
    let sent1 = rt.state.sent;
    assert!(
        sent1 > sent0,
        "stream advanced while Source open ({sent0} -> {sent1})"
    );
    assert_eq!(
        rt.state.ui.controller.state_value("$title"),
        Value::Str("Solstice 01".into()),
        "draft survives opening Source mid-stream"
    );
    // Close it again: progress never rewinds, draft intact.
    tap(&mut rt, "toggle-source");
    assert!(!rt.state.source_open);
    for _ in 0..4 {
        match rt.next_wake() {
            Some(d) => {
                rt.frame(d.as_secs_f64());
            }
            None => break,
        }
    }
    assert!(
        rt.state.sent >= sent1,
        "progress never rewound by closing Source"
    );
    assert_eq!(
        rt.state.ui.controller.state_value("$title"),
        Value::Str("Solstice 01".into()),
        "draft survives closing Source mid-stream"
    );
}

/// Waveform seeking stays restricted to the keyless local Studio
/// replay: in network mode the trace still renders inside Source
/// but tapping it cannot move the stream.
#[test]
fn studio_seek_is_inert_in_network_mode() {
    let mut s = init();
    s.mode = Mode::Network;
    s.source_open = true;
    let mut rt = Runtime::new(
        s,
        view,
        (1280., 800.),
        Env {
            system_dark: true,
            scale: 1.,
        },
    );
    rt.poll = Some(poll);
    rt.frame(0.);
    assert!(find_key(&rt.accessibility_json(), "byte-trace").is_some());
    let sent_before = rt.state.sent;
    tap(&mut rt, "byte-trace");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.sent, sent_before,
        "network mode: waveform tap must not seek"
    );
}
