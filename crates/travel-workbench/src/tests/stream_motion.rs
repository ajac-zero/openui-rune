use super::*;
use openui_lang::Value;

const FRAME: f64 = 1. / 60.;

fn streaming(scene: DemoScene, before: &str) -> Runtime<State> {
    let mut s = init();
    switch_scene(&mut s, scene);
    let start = s.source().find(before).expect("fixture statement");
    push_up_to(&mut s, start);
    s.next_at = 0.1;
    mounted(s, false)
}

fn mounted(s: State, reduced: bool) -> Runtime<State> {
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
    rt.set_system_reduced_motion(reduced);
    rt.frame(0.);
    rt
}

fn node(rt: &Runtime<State>, suffix: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.key
                    .as_ref()
                    .is_some_and(|k| k.starts_with("root/") && k.ends_with(suffix))
        })
        .unwrap_or_else(|| panic!("missing {suffix} at byte {}", rt.state.sent))
}

#[test]
fn a_patch_makes_room_before_the_new_button_becomes_opaque() {
    for reduced in [false, true] {
        let mut s = init();
        studio::complete(&mut s);
        s.phase = Phase::EditPending(0.1);
        let mut rt = mounted(s, reduced);
        let start = node(&rt, "/Button@remix#0").rect[0];
        rt.frame(0.1);
        assert!(rt.state.edit_applied);
        let mut last_x = start;
        let mut last_alpha = 0.;
        let mut slid = false;
        let mut faded = false;
        for _ in 0..60 {
            rt.frame(FRAME);
            let old = node(&rt, "/Button@remix#0");
            let new = node(&rt, "/Button@press#0");
            let x = old.rect[0];
            assert!(old.target[0] > start + 50.);
            assert!(
                x >= last_x - 0.1 && x <= old.target[0] + 0.1,
                "button overshoot"
            );
            assert!(
                old.opacity > 0.99 && new.opacity >= last_alpha - 0.01,
                "presence restarted"
            );
            if reduced {
                assert_eq!(old.rect, old.target);
                assert_eq!(new.rect, new.target);
            }
            if new.opacity > 0.5 {
                assert!(
                    x >= new.rect[0] + new.rect[2] - 1.,
                    "buttons overlap at half opacity: {x}"
                );
            }
            slid |= x > start + 1. && x < old.target[0] - 1.;
            faded |= (0.1..0.9).contains(&new.opacity);
            last_alpha = new.opacity;
            last_x = x;
            if !rt.animating() {
                break;
            }
        }
        assert_eq!(slid, !reduced);
        assert!(reduced || faded);
        assert_eq!(last_alpha, 1.);
        assert_eq!(last_x, node(&rt, "/Button@remix#0").target[0]);
        assert!(rt.next_wake().is_none() && !rt.animating());
    }
}

#[test]
fn sibling_arrival_resizes_the_field_without_losing_focus_or_keystrokes() {
    let mut rt = streaming(DemoScene::Studio, "artist = FormControl");
    let key = "/FormControl@album#0";
    let wide = node(&rt, key).rect[2];
    tap(&mut rt, "FormControl@album#0/Input");
    let focus = focused(&rt);
    assert!(focus.contains("FormControl@album"));
    type_text(&mut rt, " II");
    let mut resized = false;
    for _ in 0..35 {
        rt.frame(FRAME);
        let field = node(&rt, key);
        if field.rect[2] < wide - 1. && field.rect[2] > field.target[2] + 1. {
            resized = true;
            type_text(&mut rt, "!");
            break;
        }
    }
    assert!(resized, "field snapped");
    assert_eq!(focused(&rt), focus);
    assert_eq!(
        rt.state.ui.controller.state_value("$title"),
        Value::Str("Solstice II!".into())
    );
    assert!(has_label(&rt, |n| n == "SOLSTICE II!"));
    assert_eq!(rt.state.phase, Phase::Streaming);
}

#[test]
fn slider_drag_tracks_the_pointer_across_arriving_chunks() {
    let mut rt = streaming(DemoScene::Studio, "orbit = Slider");
    let sent = rt.state.sent;
    let [x, y, w, h] = node(&rt, "/Slider@radius#0").rect;
    let y = y + h / 2.;
    rt.pointer_down(x + w * 0.68, y);
    rt.frame(FRAME);
    let scale = |rt: &Runtime<State>| match rt.state.ui.controller.state_value("$scale") {
        Value::List(v) => match v.as_slice() {
            [Value::Num(n)] => *n,
            _ => panic!("scale: {v:?}"),
        },
        v => panic!("scale: {v:?}"),
    };
    rt.pointer_move(x + w * 0.2, y);
    rt.frame(FRAME);
    assert!(scale(&rt) < 50.);
    for _ in 0..20 {
        rt.frame(FRAME);
    }
    assert!(rt.state.sent > sent);
    rt.pointer_move(x + w * 0.9, y);
    rt.frame(FRAME);
    assert!(scale(&rt) > 85.);
    rt.pointer_up(x + w * 0.9, y);
    rt.frame(FRAME);
    assert!(scale(&rt) > 85.);
    assert_eq!(rt.state.phase, Phase::Streaming);
}

#[test]
fn partial_statements_never_flash_success_before_an_action() {
    for (scene, stmt, success) in [
        (DemoScene::Analyst, "savedCallout =", "Thresholds saved"),
        (DemoScene::Contract, "signedCallout =", "Signed off"),
    ] {
        let mut rt = streaming(scene, stmt);
        for _ in 0..8 {
            if rt.state.phase != Phase::Streaming {
                break;
            }
            rt.frame(rt.next_wake().expect("stream wake").as_secs_f64());
            assert!(
                !has_label(&rt, |n| n == success),
                "{success} at byte {}",
                rt.state.sent
            );
        }
    }
}

#[test]
fn prompt_precedes_answer_in_every_scene() {
    for scene in DemoScene::all() {
        let mut state = init();
        switch_scene(&mut state, scene);
        let mut rt = mounted(state, false);
        let line = scene.prompt_line();
        let mut seen = Vec::new();
        let mut elapsed = 0.;
        let mut full_at = None;
        for _ in 0..90 {
            if rt.state.sent > 0 {
                break;
            }
            let prompt = rt.state.visible_prompt();
            assert!(line.starts_with(prompt) && !prompt.is_empty());
            assert!(has_label(&rt, |name| name == prompt), "{scene:?}: {prompt}");
            let tree = rt.accessibility_json();
            for key in ["task-hint", "generated-pane", "empty-state"] {
                assert!(find_by_key(&tree, key).is_none(), "{scene:?} leaked {key}");
            }
            assert!(rt.state.ui.controller.tree().is_none());
            if prompt == line {
                full_at.get_or_insert(elapsed);
            }
            if seen.last() != Some(&prompt) {
                seen.push(prompt);
            }
            rt.frame(FRAME);
            elapsed += FRAME;
        }
        assert_eq!(
            seen.len(),
            line.split_whitespace().count(),
            "{scene:?}: {seen:?}"
        );
        assert!(
            rt.state.sent > 0 && elapsed < 1.1,
            "{scene:?} took {elapsed}"
        );
        assert!(elapsed - full_at.unwrap() >= 0.19);
        assert_eq!(rt.state.visible_prompt(), line);
    }
}

#[test]
fn prompt_restart_pause_switch_and_manual_override() {
    let mut s = init();
    assert!(s.introducing());
    poll_step(&mut s, 0.);
    poll_step(&mut s, 0.15);
    let prefix = s.visible_prompt();
    assert!(toggle_pause(&mut s));
    poll_step(&mut s, 5.);
    assert_eq!(prefix, s.visible_prompt());
    assert_eq!(s.sent, 0);
    assert!(toggle_pause(&mut s));
    poll_step(&mut s, 5.1);
    assert!(s.visible_prompt().len() > prefix.len());
    switch_scene(&mut s, DemoScene::Travel);
    assert_eq!(s.visible_prompt(), "Plan");
    assert!(toggle_pause(&mut s));
    assert!(step_once(&mut s));
    assert!(!s.introducing() && s.sent > 0);
    restart(&mut s);
    assert!(s.introducing());
    seek_to(&mut s, 0);
    assert!(!s.introducing());
    assert_eq!(s.visible_prompt(), s.scene.prompt_line());
}

// Follow-bottom should move the media card up, never pull it back down
// as the gallery, entity rows and additional cards arrive.
#[test]
fn gallery_media_flows_forward() {
    let mut rt = streaming(DemoScene::Gallery, "mediaCard =");
    let end = rt.state.source().find("blocksCard =").unwrap();
    let mut prev = None;
    let mut reverse = 0.0_f32;
    for _ in 0..1200 {
        rt.frame(FRAME);
        if rt.state.sent >= end {
            break;
        }
        let Some(item) = rt.elements().into_iter().find(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|k| k.ends_with("/Card@mediaCard#0"))
        }) else {
            continue;
        };
        let y = item.rect[1];
        if let Some(last) = prev
            && y > last
        {
            reverse += y - last;
        }
        prev = Some(y);
    }
    assert!(rt.state.sent >= end && prev.is_some_and(|y| y < 0.));
    eprintln!("Cumulative reverse motion: {reverse}px");
    assert!(reverse < 2., "media card moved back down {reverse}px");
}
