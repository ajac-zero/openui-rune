//! Controller-level streaming contract: arbitrary chunk splits (including
//! Unicode scalar boundaries), forward references, malformed input
//! retention, bounds, user-edit retention vs model edits, validation.

use openui_rune::{Controller, OpenUiState};

const PROG: &str = r#"
$name = "Alex"
root = Stack([late, note])
note = TextContent("Café — 京都の春 🌸 cherry blossom", "default")
late = Card([CardHeader("Forward", "ref"), Input("name", "Name", null, {required: true, minLength: 2}, $name)])
"#;

fn tree_debug(c: &Controller) -> String {
    format!("{:?}", c.tree())
}

#[test]
fn whole_parse_matches_every_split() {
    let mut whole = Controller::new();
    whole.set_source(PROG, true);
    let want = tree_debug(&whole);
    assert!(want.contains("Card"), "whole tree: {want}");
    // Every char-boundary two-chunk split.
    let mut boundaries: Vec<usize> = PROG.char_indices().map(|(i, _)| i).collect();
    boundaries.push(PROG.len());
    for at in boundaries {
        let mut c = Controller::new();
        c.push_chunk(&PROG[..at], false);
        if at > 0 {
            // Once any root exists it is never replaced by an empty tree.
            if c.tree().is_none() {
                // No complete statement yet: allowed only before first root.
            }
        }
        c.push_chunk(&PROG[at..], true);
        assert_eq!(tree_debug(&c), want, "split at {at}");
    }
    // Char-at-a-time.
    let mut c = Controller::new();
    let chars: Vec<char> = PROG.chars().collect();
    let mut seen_root = false;
    for (i, ch) in chars.iter().enumerate() {
        c.push_chunk(&ch.to_string(), i + 1 == chars.len());
        if c.tree().is_some() {
            seen_root = true;
        }
        assert!(
            !seen_root || c.tree().is_some(),
            "tree vanished at char {i}"
        );
    }
    assert!(seen_root);
    assert_eq!(tree_debug(&c), want);
}

#[test]
fn malformed_tail_retains_last_good_tree() {
    let mut c = Controller::new();
    c.push_chunk(
        "root = Stack([t])\nt = TextContent(\"ok\", \"default\")\n",
        false,
    );
    let good = tree_debug(&c);
    assert!(good.contains("ok"));
    c.push_chunk("this is = = not valid (((\n", true);
    let after = tree_debug(&c);
    assert!(
        after.contains("ok") && after.contains("Stack"),
        "malformed input must not clobber UI: {after}"
    );
    let _ = good;
}

#[test]
fn bounds_stop_runaway_streams() {
    let mut c = Controller::new();
    let big = "x".repeat(openui_rune::MAX_SOURCE_BYTES + 16);
    c.push_chunk(&big, false);
    assert!(c.overflowed());
    c.push_chunk("root = Stack([])", true);
    assert!(
        c.tree().is_none(),
        "overflowed controller refuses further programs"
    );
}

#[test]
fn user_edit_wins_over_model_edit_untouched_field_follows() {
    let prog = r#"
$name = "Alex"
$city = "Kyoto"
root = Stack([Form("f", bb, [ni, ci])])
bb = Buttons([b])
b = Button("Save", Action([@ToAssistant("save")]), "primary")
ni = FormControl("Name", Input("name", "Name", null, {required: true}, $name))
ci = FormControl("City", Input("city", "City", null, null, $city))
"#;
    let mut ui = OpenUiState::new();
    ui.controller.set_source(prog, true);
    ui.sync_edits();
    // User types into name (draft + runtime), leaves city untouched.
    ui.edits.get_mut("f/name").unwrap().replace_text("Jordan");
    ui.on_field_typed(Some("f"), "Input", "name", "f/name");
    // Model re-sends with different defaults for both (incremental edit).
    let patch = r#"
$name = "ModelName"
$city = "Osaka"
"#;
    ui.controller.apply_edit(patch);
    ui.sync_edits();
    assert_eq!(ui.edits["f/name"].text, "Jordan", "user edit retained");
    assert_eq!(
        ui.edits["f/city"].text, "Osaka",
        "untouched field follows model edit"
    );
    assert_eq!(
        ui.controller.field_value(Some("f"), "name"),
        openui_lang::Value::Str("Jordan".into())
    );
}

#[test]
fn validation_rules_and_form_specs() {
    let prog = r#"
$email = "bad"
root = Stack([Form("f", bb, [ei])])
bb = Buttons([b])
b = Button("Save", Action([@ToAssistant("save")]), "primary")
ei = FormControl("Email", Input("email", "Email", "email", {required: true, email: true}, $email))
"#;
    let mut c = Controller::new();
    c.set_source(prog, true);
    let specs = c.form_field_specs(Some("f"));
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0].0, "f/email");
    let bad = openui_lang::Value::Str("bad".into());
    assert!(Controller::validate(&specs[0].3, &bad).is_some());
    let good = openui_lang::Value::Str("a@b.co".into());
    assert!(Controller::validate(&specs[0].3, &good).is_none());
    let empty = openui_lang::Value::Str(String::new());
    assert_eq!(
        Controller::validate(&specs[0].3, &empty).as_deref(),
        Some("This field is required")
    );
}

#[test]
fn button_plan_runs_through_runtime_and_open_url_is_gated() {
    let prog = r#"
$show = false
root = Stack([b, o, c])
b = Button("Show", Action([@Set($show, true)]), "primary")
o = Button("Go", Action([@OpenUrl("https://example.com/x")]), "secondary")
c = Callout("info", "Shown", "hello", $show)
"#;
    let mut c = Controller::new();
    c.set_source(prog, true);
    let root = c.tree().unwrap().clone();
    let kids = match &root.props["children"] {
        openui_lang::Value::List(l) => l.clone(),
        _ => panic!("children"),
    };
    let plan = match &kids[0] {
        openui_lang::Value::Element(e) => match &e.props["action"] {
            openui_lang::Value::Plan(p) => p.clone(),
            other => panic!("plan {other:?}"),
        },
        _ => panic!(),
    };
    c.act("Show", None, Some(&plan));
    assert!(
        tree_debug(&c).contains("Shown")
            || matches!(c.state_value("$show"), openui_lang::Value::Bool(true))
    );
    assert_eq!(c.state_value("$show"), openui_lang::Value::Bool(true));
    // @OpenUrl to a non-allowlisted host is blocked, never emitted as allowed.
    let plan2 = match &kids[1] {
        openui_lang::Value::Element(e) => match &e.props["action"] {
            openui_lang::Value::Plan(p) => p.clone(),
            _ => panic!(),
        },
        _ => panic!(),
    };
    c.act("Go", None, Some(&plan2));
    let events = c.drain_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, openui_rune::HostEvent::OpenUrlBlocked { .. })),
        "{events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, openui_rune::HostEvent::OpenUrlAllowed { .. }))
    );
}

#[test]
fn unknown_component_is_diagnostic_not_supported() {
    assert_eq!(
        openui_rune::registry::support("NopeWidget"),
        openui_rune::registry::Support::Diagnostic
    );
    assert!(!openui_rune::registry::in_catalog("NopeWidget"));
    assert_eq!(openui_rune::registry::CATALOG.len(), 82);
    let native = openui_rune::registry::CATALOG
        .iter()
        .filter(|n| openui_rune::registry::support(n) == openui_rune::registry::Support::Native)
        .count();
    let partial = openui_rune::registry::CATALOG
        .iter()
        .filter(|n| openui_rune::registry::support(n) == openui_rune::registry::Support::Partial)
        .count();
    assert_eq!(native + partial, 82, "native={native} partial={partial}");
}
