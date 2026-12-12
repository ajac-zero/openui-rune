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

fn draft_key_of(ui: &OpenUiState, frag: &str) -> String {
    ui.controller
        .field_instances()
        .into_iter()
        .find(|i| i.scoped_key.contains(frag))
        .unwrap_or_else(|| panic!("field instance {frag}"))
        .draft_key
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
    let name_key = draft_key_of(&ui, "FormControl@ni");
    let city_key = draft_key_of(&ui, "FormControl@ci");
    // User types into name (draft + runtime), leaves city untouched.
    ui.edits.get_mut(&name_key).unwrap().replace_text("Jordan");
    ui.on_field_typed(Some("f"), "Input", "name", &name_key, Some("$name"));
    // Model re-sends with different defaults for both (incremental edit).
    let patch = r#"
$name = "ModelName"
$city = "Osaka"
"#;
    ui.controller.apply_edit(patch);
    ui.sync_edits();
    assert_eq!(ui.edits[&name_key].text, "Jordan", "user edit retained");
    assert_eq!(
        ui.edits[&city_key].text, "Osaka",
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
    assert_eq!(specs[0].1, "email");
    assert!(
        specs[0].0.contains("Input"),
        "spec key is the scoped instance key: {}",
        specs[0].0
    );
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
    use openui_rune::registry::Support;
    let count = |want: Support| {
        openui_rune::registry::CATALOG
            .iter()
            .filter(|n| openui_rune::registry::support(n) == want)
            .count()
    };
    let (native, partial, diag, via) = (
        count(Support::Native),
        count(Support::Partial),
        count(Support::Diagnostic),
        count(Support::ViaParent),
    );
    assert_eq!(
        native + partial + diag + via,
        82,
        "native={native} partial={partial} diagnostic={diag} via-parent={via}"
    );
    // Image components load real raster and SVG pixels under host
    // policy (SVG via resvg/usvg; SVG text elements do not render —
    // see the registry notes): Native, never a silent placeholder
    // counted as support. The decode itself is proven in
    // assets::tests and the loopback image test.
    for n in [
        "Image",
        "ImageBlock",
        "ImageGallery",
        "ImageText",
        "ImageTextLarge",
    ] {
        assert_eq!(openui_rune::registry::support(n), Support::Native, "{n}");
    }
}

#[test]
fn conditional_root_null_clears_retained_then_visible_again() {
    let prog = r#"
$show = true
root = $show ? Stack([t]) : null
t = TextContent("now you see me", "default")
"#;
    let mut c = Controller::new();
    c.set_source(prog, true);
    assert!(
        tree_debug(&c).contains("now you see me"),
        "visible root retained"
    );
    // Valid complete parse whose root now evaluates to null: intentional
    // removal must drop the stale tree, not keep showing it.
    c.write("$show", openui_lang::Value::Bool(false));
    assert!(
        c.tree().is_none(),
        "null conditional root must clear retained tree: {:?}",
        c.problems()
    );
    c.write("$show", openui_lang::Value::Bool(true));
    assert!(
        tree_debug(&c).contains("now you see me"),
        "root visible again"
    );
}

#[test]
fn complete_rootless_document_clears_but_transient_stream_retains() {
    let mut c = Controller::new();
    c.set_source(
        "root = Stack([t])\nt = TextContent(\"good\", \"default\")\n",
        true,
    );
    assert!(tree_debug(&c).contains("good"));
    // A legitimate complete document with no root statement is empty.
    c.set_source("x = TextContent(\"orphan\", \"default\")\n", true);
    assert!(
        c.tree().is_none(),
        "complete rootless doc must not retain previous app"
    );
    // While streaming, a rootless incomplete chunk is transient: retain.
    c.set_source(
        "root = Stack([t])\nt = TextContent(\"good2\", \"default\")\n",
        true,
    );
    assert!(tree_debug(&c).contains("good2"));
    c.set_source("y = TextContent(\"unterminated", false);
    assert!(
        tree_debug(&c).contains("good2"),
        "incomplete transient chunk retains last good tree"
    );
}

#[test]
fn reset_after_type_restores_draft_and_runtime() {
    let prog = r#"
$name = "Alex"
root = Stack([Form("f", bb, [ni])])
bb = Buttons([rb])
ni = FormControl("Name", Input("name", "Name", null, {required: true, minLength: 2}, $name))
rb = Button("Reset", Action([@Reset($name)]), "secondary")
"#;
    let mut ui = OpenUiState::new();
    ui.controller.set_source(prog, true);
    ui.sync_edits();
    let root = ui.controller.tree().unwrap().clone();
    // Find the Reset plan in the evaluated tree.
    fn find_plan(el: &openui_lang::Element, label: &str) -> Option<openui_lang::Plan> {
        if el.name == "Button"
            && el.props.get("label").map(|v| v.to_json()) == Some(serde_json::json!(label))
            && let Some(openui_lang::Value::Plan(p)) = el.props.get("action")
        {
            return Some(p.clone());
        }
        for v in el.props.values() {
            match v {
                openui_lang::Value::Element(e) => {
                    if let Some(p) = find_plan(e, label) {
                        return Some(p);
                    }
                }
                openui_lang::Value::List(l) => {
                    for it in l {
                        if let openui_lang::Value::Element(e) = it
                            && let Some(p) = find_plan(e, label)
                        {
                            return Some(p);
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }
    let plan = find_plan(&root, "Reset").expect("reset plan in tree");
    // User types an invalid one-char name.
    let name_key = draft_key_of(&ui, "FormControl@ni");
    ui.edits.get_mut(&name_key).unwrap().replace_text("Z");
    ui.on_field_typed(Some("f"), "Input", "name", &name_key, Some("$name"));
    assert_eq!(
        ui.controller.state_value("$name"),
        openui_lang::Value::Str("Z".into())
    );
    // Explicit Reset runs and wins over the retained draft.
    ui.controller.act("Reset", Some("f"), Some(&plan));
    ui.sync_edits_after_action();
    assert_eq!(
        ui.edits[&name_key].text, "Alex",
        "editor resynced after Reset"
    );
    assert_eq!(
        ui.controller.state_value("$name"),
        openui_lang::Value::Str("Alex".into()),
        "runtime resynced after Reset"
    );
    assert!(ui.submissions.is_empty(), "reset is not a submission");
}

/// Parser-derived clean-empty evidence: malformed finished sources
/// (statements silently dropped by the tolerant parser) must not be
/// mistaken for intentional empty documents, while valid null /
/// rootless / empty / conditional-null finishes are clean.
#[test]
fn finished_clean_empty_distinguishes_malformed_from_intentional() {
    // (source, clean_empty, has_tree)
    let cases: &[(&str, bool, bool)] = &[
        ("root = @@@\n", false, false),
        ("$x = \"unterminated", false, false),
        ("root = null\n", true, false),
        ("$x = 1\n", true, false),
        ("// just a comment\n", true, false),
        ("", true, false),
        ("$flag = false\nroot = $flag ? null : null\n", true, false),
        // Unsupported-but-valid component: parses cleanly (never a
        // malformed rejection). At the root the pinned runtime yields
        // no tree; nested, the element is retained for diagnostics.
        ("root = MissingComp()\n", true, false),
        ("root = Stack([MissingComp()])\n", false, true),
        ("root = TextContent(\"hi\", \"default\")\n", false, true),
    ];
    for (src, clean, tree) in cases {
        let mut c = Controller::new();
        c.set_source(src, true);
        assert!(c.finished(), "finished for {src:?}");
        assert_eq!(
            c.finished_clean_empty(),
            *clean,
            "clean_empty for {src:?} (incomplete={} problems={})",
            c.parse_incomplete(),
            c.problems().len()
        );
        assert_eq!(c.tree().is_some(), *tree, "tree presence for {src:?}");
    }
}
