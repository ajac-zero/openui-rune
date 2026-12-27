//! Native Rune interaction tests through the headless Runtime: real
//! pointer/key events against the rendered element tree, asserting
//! runtime state, retained drafts, focus, and visible labels.

use openui_rune::{HostState, OpenUiState};
use rune::{Cx, El, Env, Key, KeyEvent, Runtime, col};
use rune_kit::root;

pub struct App {
    ui: OpenUiState,
}

impl HostState for App {
    fn openui(&mut self) -> &mut OpenUiState {
        &mut self.ui
    }
    fn openui_ref(&self) -> &OpenUiState {
        &self.ui
    }
}

fn view(state: &App, cx: &mut Cx<App>) -> El {
    let (win_w, _) = cx.window_size();
    let (base, layer) = openui_rune::render::render::<App>(state, true, win_w);
    root(
        col()
            .key("app")
            .w_full()
            .h_full()
            .padding(8.0)
            .gap(8.0)
            .child(base),
        layer,
    )
}

fn app_with(prog: &str) -> Runtime<App> {
    let mut ui = OpenUiState::new();
    ui.controller.set_source(prog, true);
    ui.sync_edits();
    let mut rt = Runtime::new(App { ui }, view, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn find_key(node: &rune::rune_json::Value, frag: &str) -> Option<String> {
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

fn tap(rt: &mut Runtime<App>, frag: &str) {
    let key =
        find_key(&rt.accessibility_json(), frag).unwrap_or_else(|| panic!("key {frag} in tree"));
    let (x, y) = rt.find(&key).unwrap_or_else(|| panic!("rect {frag}"));
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn tap_key(rt: &mut Runtime<App>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("rect {key}"));
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn type_text(rt: &mut Runtime<App>, text: &str) {
    for ch in text.chars() {
        rt.key(KeyEvent::from(Key::Text(ch.to_string())));
        rt.frame(1.0 / 60.0);
    }
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent::from(key));
    rt.frame(1.0 / 60.0);
}

fn has_label(rt: &Runtime<App>, pred: impl Fn(&str) -> bool) -> bool {
    fn walk(node: &rune::rune_json::Value, pred: &dyn Fn(&str) -> bool) -> bool {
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

fn focused(rt: &Runtime<App>) -> String {
    rt.presented_focus_key().unwrap_or("").to_string()
}

fn draft_of(rt: &Runtime<App>, pred: impl Fn(&openui_rune::FieldInstance) -> bool) -> String {
    rt.state
        .ui
        .controller
        .field_instances()
        .into_iter()
        .find(pred)
        .unwrap_or_else(|| panic!("field instance matching pred"))
        .draft_key
}

#[test]
fn repeated_statement_instances_have_independent_editors() {
    let prog = r#"
$name = "Alex"
root = Stack([ni, ni, tc])
ni = Input("name", "Name", null, null, $name)
tc = TextContent($name, "default")
"#;
    let mut rt = app_with(prog);
    let k0 = draft_of(&rt, |i| i.scoped_key.contains("Input@ni#0"));
    let k1 = draft_of(&rt, |i| i.scoped_key.contains("Input@ni#1"));
    assert_ne!(k0, k1, "distinct draft identities");
    let keys = rt.state.ui.controller.collect_field_keys();
    assert!(
        keys.contains(&k0) && keys.contains(&k1),
        "collect_field_keys: {keys:?}"
    );
    tap(&mut rt, "Input@ni#0");
    type_text(&mut rt, "Z");
    assert!(
        focused(&rt).contains("Input@ni#0"),
        "focus on first instance: {}",
        focused(&rt)
    );
    assert_eq!(rt.state.ui.edits[&k0].text, "AlexZ");
    // Shared $binding: the second instance's value follows, but its
    // editor/caret are its own and focus never moved.
    assert_eq!(
        rt.state.ui.edits[&k1].text, "AlexZ",
        "shared binding value follows"
    );
    assert_eq!(
        rt.state.ui.controller.state_value("$name"),
        openui_lang::Value::Str("AlexZ".into())
    );
    // Two distinct textbox elements exist in the tree.
    let all = rt.find_all_by_role("textbox", "Name");
    assert_eq!(all.len(), 2, "two textbox instances: {all:?}");
    let ks: Vec<&str> = all.iter().filter_map(|e| e.key.as_deref()).collect();
    assert_ne!(ks[0], ks[1], "instance keys differ: {ks:?}");
}

#[test]
fn reorder_preserves_focus_and_typing_continues() {
    let prog = r#"
$a = "A0"
$b = "B0"
root = Stack([ia, ib])
ia = Input("a", "A", null, null, $a)
ib = Input("b", "B", null, null, $b)
"#;
    let mut rt = app_with(prog);
    let ka = draft_of(&rt, |i| i.scoped_key.contains("Input@ia"));
    let kb = draft_of(&rt, |i| i.scoped_key.contains("Input@ib"));
    tap(&mut rt, "Input@ia#0");
    type_text(&mut rt, "Z");
    assert_eq!(rt.state.ui.edits[&ka].text, "A0Z");
    // Model edit reorders the root's children; identities follow the
    // statements, not their positions.
    rt.update(|st: &mut App, _: &mut rune::Tx| {
        st.ui.controller.apply_edit("root = Stack([ib, ia])\n");
        st.ui.sync_edits();
    });
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(
        focused(&rt).contains("Input@ia#0"),
        "focus retained on ia after reorder: {}",
        focused(&rt)
    );
    // Type more with no re-click: it must land in ia at the caret.
    type_text(&mut rt, "Q");
    assert_eq!(rt.state.ui.edits[&ka].text, "A0ZQ");
    assert_eq!(rt.state.ui.edits[&kb].text, "B0", "sibling untouched");
}

#[test]
fn slider_keyboard_and_drag() {
    let prog = r#"
$vol = [50]
root = Stack([sl])
sl = Slider("vol", "discrete", 0, 100, 10, [50], "Volume", null, $vol)
"#;
    let mut rt = app_with(prog);
    tap(&mut rt, "Slider@sl#0");
    let slider_info = rt
        .find_all_by_role("slider", "Volume")
        .into_iter()
        .next()
        .expect("slider role element");
    let slider_key = slider_info.key.clone().expect("slider key");
    rt.update(|_, tx| tx.focus(&slider_key, true));
    rt.frame(0.0);
    assert!(
        focused(&rt).contains("Slider@sl"),
        "slider focused: {}",
        focused(&rt)
    );
    press(&mut rt, Key::Right);
    assert_eq!(
        rt.state.ui.controller.state_value("$vol"),
        openui_lang::Value::List(vec![openui_lang::Value::Num(60.0)]),
        "ArrowRight steps the kit slider by the discrete step"
    );
    // Drag to near the right edge: quantized discrete value >= 90.
    let rect = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(slider_key.as_str()))
        .expect("slider element info")
        .rect;
    assert!(rect[2] > 40.0, "slider rect sane: {rect:?}");
    let (x, y, w, h) = (rect[0], rect[1], rect[2], rect[3]);
    let cy = y + h / 2.0;
    rt.pointer_down(x + w - 9.0, cy);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(x + w - 10.0, cy);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x + w - 10.0, cy);
    rt.frame(1.0 / 60.0);
    let v = rt.state.ui.controller.state_value("$vol");
    let n = match &v {
        openui_lang::Value::List(l) => match &l[0] {
            openui_lang::Value::Num(n) => *n,
            other => panic!("volume value {other:?}"),
        },
        other => panic!("volume {other:?}"),
    };
    assert!(
        n >= 90.0,
        "drag near right edge lands >= 90, got {n} ({v:?})"
    );
    assert_eq!(n % 10.0, 0.0, "discrete step quantization, got {n}");
}

#[test]
fn modal_escape_backdrop_and_focus_trap() {
    let prog = r#"
$open = false
root = Stack([ob, m])
ob = Button("Open dialog", Action([@Set($open, true)]), "primary")
m = Modal("Details", $open, [TextContent("Modal body text", "default")], "md")
"#;
    let mut rt = app_with(prog);
    assert!(
        !has_label(&rt, |n| n.starts_with("Modal body text")),
        "closed initially"
    );
    tap(&mut rt, "Button@ob#0");
    rt.frame(1.0 / 60.0);
    assert!(
        has_label(&rt, |n| n.starts_with("Modal body text")),
        "modal content shown"
    );
    // The kit Dialog focuses its close button on open (key "close").
    assert_eq!(focused(&rt), "close", "focus moved into the modal");
    // Tab must stay trapped inside the modal (only the close button is
    // focusable in this dialog body).
    for _ in 0..3 {
        press(&mut rt, Key::Tab);
    }
    assert_eq!(focused(&rt), "close", "tab trapped in modal");
    press(&mut rt, Key::Escape);
    assert!(
        !has_label(&rt, |n| n.starts_with("Modal body text")),
        "Escape closes the modal"
    );
    assert_eq!(
        rt.state.ui.controller.state_value("$open"),
        openui_lang::Value::Bool(false)
    );
    // Reopen and dismiss via backdrop click.
    tap(&mut rt, "Button@ob#0");
    rt.frame(1.0 / 60.0);
    assert!(
        has_label(&rt, |n| n.starts_with("Modal body text")),
        "reopened"
    );
    rt.pointer_down(6.0, 6.0);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(6.0, 6.0);
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert!(
        !has_label(&rt, |n| n.starts_with("Modal body text")),
        "backdrop click closes the modal"
    );
}

#[test]
fn carousel_pages_one_at_a_time() {
    let prog = r#"
root = Stack([car])
car = Carousel([[p1], [p2]])
p1 = TextContent("Page one", "default")
p2 = TextContent("Page two", "default")
"#;
    let mut rt = app_with(prog);
    assert!(has_label(&rt, |n| n == "Page one"));
    assert!(
        !has_label(&rt, |n| n == "Page two"),
        "second page hidden initially"
    );
    tap(&mut rt, "/next");
    assert!(has_label(&rt, |n| n == "Page two"), "next shows page two");
    assert!(!has_label(&rt, |n| n == "Page one"), "page one gone");
    tap(&mut rt, "/dot#0");
    assert!(
        has_label(&rt, |n| n == "Page one"),
        "dot returns to page one"
    );
    let car_key = find_key(&rt.accessibility_json(), "Carousel@car#0").unwrap();
    tap_key(&mut rt, &format!("{car_key}/prev"));
    assert!(
        has_label(&rt, |n| n == "Page one"),
        "prev at first page stays"
    );
}

#[test]
fn reset_button_works_while_invalid_then_valid_save_submits() {
    let prog = r#"
$name = "Alex"
root = Stack([Form("f", bb, [ni])])
bb = Buttons([saveB, resetB])
ni = FormControl("Name", Input("name", "Name", null, {required: true, minLength: 2}, $name))
saveB = Button("Save", Action([@ToAssistant("save")]), "primary")
resetB = Button("Reset", Action([@Reset($name)]), "secondary")
"#;
    let mut rt = app_with(prog);
    let name_key = draft_of(&rt, |i| i.name == "name");
    // Type an invalid one-char value, then Reset: reset is auxiliary, so
    // it must run despite the invalid form and resync editor + runtime.
    tap(&mut rt, "Input#0");
    for _ in 0..4 {
        press(&mut rt, Key::Backspace);
    }
    type_text(&mut rt, "Z");
    assert_eq!(rt.state.ui.edits[&name_key].text, "Z");
    tap(&mut rt, "Button@resetB#0");
    assert_eq!(
        rt.state.ui.edits[&name_key].text, "Alex",
        "editor resynced by Reset"
    );
    assert_eq!(
        rt.state.ui.controller.state_value("$name"),
        openui_lang::Value::Str("Alex".into()),
        "runtime resynced by Reset"
    );
    assert!(
        rt.state.ui.submissions.is_empty(),
        "Reset records no submission"
    );
    assert!(
        !rt.state.ui.field_errors.contains_key(&name_key),
        "Reset shows no validation error"
    );
    // Now type a valid name and Save: one validated submission + event.
    tap(&mut rt, "Input#0");
    for _ in 0..4 {
        press(&mut rt, Key::Backspace);
    }
    type_text(&mut rt, "Zoe");
    tap(&mut rt, "Button@saveB#0");
    assert_eq!(rt.state.ui.submissions.len(), 1, "valid save recorded once");
    assert_eq!(rt.state.ui.submissions[0]["fields"]["name"], "Zoe");
    let events = rt.state.ui.controller.drain_events();
    assert!(
        events.iter().any(|e| matches!(
            e,
            openui_rune::HostEvent::ToAssistant { message, .. } if message == "save"
        )),
        "host event emitted: {events:?}"
    );
}

#[test]
fn auxiliary_set_button_is_not_gated_or_a_submission() {
    let prog = r#"
$email = ""
$flag = false
root = Stack([Form("f", bb, [ei]), cc])
bb = Buttons([auxB, saveB])
ei = FormControl("Email", Input("email", "Email", "email", {required: true, email: true}, $email))
auxB = Button("Aux toggle", Action([@Set($flag, true)]), "secondary")
saveB = Button("Save", Action([@ToAssistant("save")]), "primary")
cc = Callout("info", "Aux ran", "toggled", $flag)
"#;
    let mut rt = app_with(prog);
    tap(&mut rt, "Input#0");
    type_text(&mut rt, "bad");
    tap(&mut rt, "Button@auxB#0");
    assert!(
        has_label(&rt, |n| n == "Aux ran"),
        "auxiliary @Set ran despite invalid form"
    );
    assert!(
        rt.state.ui.submissions.is_empty(),
        "auxiliary button records no submission"
    );
    assert!(
        !has_label(&rt, |n| n.contains("valid email")),
        "auxiliary button shows no validation error"
    );
    // The submitting button still gates on the invalid field.
    tap(&mut rt, "Button@saveB#0");
    assert!(rt.state.ui.submissions.is_empty(), "invalid submit blocked");
    assert!(
        has_label(&rt, |n| n.contains("valid email")),
        "validation error shown on submit: errors={:?}",
        rt.state.ui.field_errors
    );
}

#[test]
fn shared_binding_both_edited_stays_in_sync() {
    // Regression: after BOTH instances of a shared $binding are edited,
    // the first draft must converge on the latest user-originated
    // binding value (dirty suppression is for model edits only), and
    // later typing in the first must not roll back the second's input.
    let prog = r#"
$name = "Alex"
root = Stack([ni, ni, tc])
ni = Input("name", "Name", null, null, $name)
tc = TextContent($name, "default")
"#;
    let mut rt = app_with(prog);
    let k0 = draft_of(&rt, |i| i.scoped_key.contains("Input@ni#0"));
    let k1 = draft_of(&rt, |i| i.scoped_key.contains("Input@ni#1"));
    tap(&mut rt, "Input@ni#0");
    type_text(&mut rt, "Z");
    tap(&mut rt, "Input@ni#1");
    type_text(&mut rt, "Q");
    let openui_lang::Value::Str(value) = rt.state.ui.controller.state_value("$name") else {
        panic!("$name is a string");
    };
    assert_eq!(value, "AlexZQ");
    assert_eq!(
        rt.state.ui.edits[&k0].text, value,
        "first (dirty) instance converged on sibling's user write"
    );
    assert_eq!(rt.state.ui.edits[&k1].text, value);
    assert_eq!(
        rt.state.ui.edits[&k1].focus,
        value.len(),
        "second instance caret retained at its own end"
    );
    // Typing again in the first instance must not roll back Q.
    tap(&mut rt, "Input@ni#0");
    type_text(&mut rt, "!");
    let openui_lang::Value::Str(value2) = rt.state.ui.controller.state_value("$name") else {
        panic!("$name is a string");
    };
    assert!(
        value2.contains("Q"),
        "Q retained after first-instance typing: {value2:?}"
    );
    assert!(value2.contains('!'), "new char landed: {value2:?}");
    assert_eq!(rt.state.ui.edits[&k0].text, value2);
    assert_eq!(
        rt.state.ui.edits[&k1].text, value2,
        "second instance converged again (still dirty, user-originated)"
    );
}

#[test]
fn reorder_same_name_distinct_bindings_keeps_drafts() {
    // Regression: two distinct statements sharing one field name but
    // different $bindings must not exchange drafts when reordered.
    // Draft identity is the scoped statement instance, never a global
    // tree-order ordinal.
    let prog = r#"
$a = "A0"
$b = "B0"
root = Stack([ia, ib])
ia = Input("sharedname", "A", null, null, $a)
ib = Input("sharedname", "B", null, null, $b)
"#;
    let mut rt = app_with(prog);
    let ka = draft_of(&rt, |i| i.scoped_key.contains("Input@ia"));
    let kb = draft_of(&rt, |i| i.scoped_key.contains("Input@ib"));
    assert_ne!(ka, kb);
    tap(&mut rt, "Input@ia#0");
    type_text(&mut rt, "Z");
    assert_eq!(rt.state.ui.edits[&ka].text, "A0Z");
    rt.update(|st: &mut App, _: &mut rune::Tx| {
        st.ui.controller.apply_edit("root = Stack([ib, ia])\n");
        st.ui.sync_edits();
    });
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    let instances = rt.state.ui.controller.field_instances();
    let a = instances
        .iter()
        .find(|i| i.scoped_key.contains("Input@ia"))
        .unwrap();
    let b = instances
        .iter()
        .find(|i| i.scoped_key.contains("Input@ib"))
        .unwrap();
    assert_eq!(rt.state.ui.edits[&a.draft_key].text, "A0Z");
    assert_eq!(rt.state.ui.edits[&b.draft_key].text, "B0");
    // Focus and caret retained on ia across the reorder; typing after
    // the reorder (no re-click) continues in ia only.
    assert!(
        focused(&rt).contains("Input@ia#0"),
        "focus retained on ia: {}",
        focused(&rt)
    );
    type_text(&mut rt, "Q");
    assert_eq!(rt.state.ui.edits[&ka].text, "A0ZQ");
    assert_eq!(rt.state.ui.edits[&kb].text, "B0");
    assert_eq!(
        rt.state.ui.controller.state_value("$a"),
        openui_lang::Value::Str("A0ZQ".into())
    );
    assert_eq!(
        rt.state.ui.controller.state_value("$b"),
        openui_lang::Value::Str("B0".into())
    );
    // Remove and reinsert ia in the same scope: its draft (owned by the
    // scoped identity) survives the round-trip.
    rt.update(|st: &mut App, _: &mut rune::Tx| {
        st.ui.controller.apply_edit("root = Stack([ib])\n");
        st.ui.sync_edits();
    });
    rt.frame(1.0 / 60.0);
    rt.update(|st: &mut App, _: &mut rune::Tx| {
        st.ui.controller.apply_edit("root = Stack([ib, ia])\n");
        st.ui.sync_edits();
    });
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.ui.edits[&ka].text, "A0ZQ",
        "draft survives remove/reinsert at the same scoped identity"
    );
}

#[test]
fn same_name_distinct_forms_and_insert_before_keep_drafts() {
    // Same field name in two different forms (different $bindings), plus
    // a new distinct field inserted before both: existing draft owners
    // and focus must not move.
    let prog = r#"
$a = "A0"
$b = "B0"
$c = "C0"
root = Stack([f1, f2])
f1 = Form("one", bb, [ca])
f2 = Form("two", bb, [cb])
bb = Buttons([b])
b = Button("Save", Action([@ToAssistant("save")]), "primary")
ca = FormControl("A", Input("name", "A", null, null, $a))
cb = FormControl("B", Input("name", "B", null, null, $b))
ic = Input("name", "C", null, null, $c)
"#;
    let mut rt = app_with(prog);
    let ka = draft_of(&rt, |i| i.bind.as_deref() == Some("$a"));
    let kb = draft_of(&rt, |i| i.bind.as_deref() == Some("$b"));
    assert_ne!(ka, kb, "distinct forms own distinct drafts");
    tap(&mut rt, "FormControl@ca");
    type_text(&mut rt, "Z");
    assert_eq!(rt.state.ui.edits[&ka].text, "A0Z");
    assert_eq!(rt.state.ui.edits[&kb].text, "B0", "other form untouched");
    // Insert a new distinct same-name field BEFORE both forms.
    rt.update(|st: &mut App, _: &mut rune::Tx| {
        st.ui.controller.apply_edit("root = Stack([ic, f1, f2])\n");
        st.ui.sync_edits();
    });
    rt.frame(1.0 / 60.0);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.ui.edits[&ka].text, "A0Z",
        "insert-before did not steal the draft"
    );
    assert_eq!(rt.state.ui.edits[&kb].text, "B0");
    assert!(
        focused(&rt).contains("FormControl@ca"),
        "focus retained on f1 field: {}",
        focused(&rt)
    );
    type_text(&mut rt, "Q");
    assert_eq!(rt.state.ui.edits[&ka].text, "A0ZQ");
    assert_eq!(
        rt.state.ui.controller.state_value("$a"),
        openui_lang::Value::Str("A0ZQ".into())
    );
    assert_eq!(
        rt.state.ui.controller.state_value("$b"),
        openui_lang::Value::Str("B0".into()),
        "distinct form binding unchanged"
    );
}

/// Canonical-walk parity for fields nested inside synthesized
/// containers: typing, binding sync, paging/tab switches and model
/// edits must keep working through the one canonical key space.
#[test]
fn carousel_field_typing_survives_page_change_and_model_edit() {
    let prog = r#"
$x = "Ada"
root = Stack([car])
car = Carousel([[ia], [tc]])
ia = Input("x", "X field", null, null, $x)
tc = TextContent($x, "default")
"#;
    let mut rt = app_with(prog);
    let kx = draft_of(&rt, |i| i.name == "x");
    tap(&mut rt, "Input@ia");
    type_text(&mut rt, "Z");
    assert_eq!(rt.state.ui.edits[&kx].text, "AdaZ", "typed on page one");
    tap(&mut rt, "/next");
    assert!(
        has_label(&rt, |n| n == "AdaZ"),
        "page two shows bound value"
    );
    // Model edit while the field's page is hidden must not clobber the
    // dirty draft, and returning keeps editor + caret identity.
    rt.update(|st: &mut App, _: &mut rune::Tx| {
        st.ui.controller.apply_edit("$x = \"Model\"\n");
        st.ui.sync_edits();
    });
    rt.frame(1.0 / 60.0);
    tap(&mut rt, "/prev");
    assert_eq!(
        rt.state.ui.edits[&kx].text, "AdaZ",
        "draft survives paging + model edit"
    );
    tap(&mut rt, "Input@ia");
    type_text(&mut rt, "Q");
    assert_eq!(rt.state.ui.edits[&kx].text, "AdaZQ");
    assert_eq!(
        rt.state.ui.controller.state_value("$x"),
        openui_lang::Value::Str("AdaZQ".into()),
        "binding converged after user write"
    );
}

#[test]
fn tab_field_typing_survives_switch_and_back() {
    let prog = r#"
$x = "Ada"
root = Stack([tabs])
tabs = Tabs([t1, t2])
t1 = TabItem("one", "One", [ia])
t2 = TabItem("two", "Two", [tc])
ia = Input("x", "X field", null, null, $x)
tc = TextContent("second pane", "default")
"#;
    let mut rt = app_with(prog);
    let kx = draft_of(&rt, |i| i.name == "x");
    tap(&mut rt, "Input@ia");
    type_text(&mut rt, "Z");
    assert_eq!(rt.state.ui.edits[&kx].text, "AdaZ");
    tap(&mut rt, "/tab#1");
    assert!(has_label(&rt, |n| n == "second pane"));
    tap(&mut rt, "/tab#0");
    assert_eq!(
        rt.state.ui.edits[&kx].text, "AdaZ",
        "draft survives tab switch away and back"
    );
    tap(&mut rt, "Input@ia");
    type_text(&mut rt, "Q");
    assert_eq!(rt.state.ui.edits[&kx].text, "AdaZQ");
    assert_eq!(
        rt.state.ui.controller.state_value("$x"),
        openui_lang::Value::Str("AdaZQ".into())
    );
}

#[test]
fn modal_field_typing_survives_close_reopen_and_binding_syncs() {
    let prog = r#"
$open = false
$x = "Ada"
root = Stack([openB, mo])
openB = Button("Open", Action([@Set($open, true)]))
mo = Modal("Edit", $open, [ia, tc], "md")
ia = Input("x", "X field", null, null, $x)
tc = TextContent($x, "default")
"#;
    let mut rt = app_with(prog);
    let kx = draft_of(&rt, |i| i.name == "x");
    tap(&mut rt, "Button@openB");
    rt.frame(1.0 / 60.0);
    tap(&mut rt, "Input@ia");
    type_text(&mut rt, "Z");
    assert_eq!(rt.state.ui.edits[&kx].text, "AdaZ", "typed inside modal");
    assert!(
        has_label(&rt, |n| n == "AdaZ"),
        "sibling text follows binding"
    );
    press(&mut rt, Key::Escape);
    rt.frame(1.0 / 60.0);
    assert!(!has_label(&rt, |n| n == "AdaZ"), "Escape closed the modal");
    tap(&mut rt, "Button@openB");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.ui.edits[&kx].text, "AdaZ",
        "draft survives modal close/reopen"
    );
    tap(&mut rt, "Input@ia");
    type_text(&mut rt, "Q");
    assert_eq!(
        rt.state.ui.controller.state_value("$x"),
        openui_lang::Value::Str("AdaZQ".into()),
        "typing after reopen writes the binding"
    );
}

#[test]
fn accordion_field_typing_survives_collapse_reopen() {
    let prog = r#"
$x = "Ada"
root = Stack([acc])
acc = Accordion([a1])
a1 = AccordionItem("one", "One", [ia])
ia = Input("x", "X field", null, null, $x)
"#;
    let mut rt = app_with(prog);
    let kx = draft_of(&rt, |i| i.name == "x");
    tap(&mut rt, "/toggle");
    tap(&mut rt, "Input@ia");
    type_text(&mut rt, "Z");
    assert_eq!(rt.state.ui.edits[&kx].text, "AdaZ");
    tap(&mut rt, "/toggle");
    tap(&mut rt, "/toggle");
    assert_eq!(
        rt.state.ui.edits[&kx].text, "AdaZ",
        "draft survives collapse/reopen"
    );
    tap(&mut rt, "Input@ia");
    type_text(&mut rt, "Q");
    assert_eq!(rt.state.ui.edits[&kx].text, "AdaZQ");
}

#[test]
fn icons_render_native_glyphs_and_unknown_is_diagnostic() {
    let prog = r#"
root = Stack([icp, bad, it, tg, ib])
icp = Icon("plane")
bad = Icon("definitely-not-lucide")
it = IconText(Icon("heart"), null, "sm", "Loved", null, true)
tg = Tag("flight", Icon("Plane"), "sm", "info")
ib = IconButton("window seat", Icon("Star"), Action([@Set($picked, true)]), "primary", "md", "circle")
$picked = false
"#;
    let mut rt = app_with(prog);
    let icons = rt.find_all_by_role("icon", "Icon plane");
    assert_eq!(icons.len(), 1, "standalone Icon renders a glyph: {icons:?}");
    assert!(
        has_label(&rt, |n| n.contains("Unknown icon: definitely-not-lucide")),
        "unknown icon is an honest diagnostic"
    );
    assert_eq!(
        rt.find_all_by_role("icon", "heart").len(),
        1,
        "IconText glyph present"
    );
    assert_eq!(
        rt.find_all_by_role("icon", "Plane").len(),
        1,
        "Tag glyph resolves PascalCase names"
    );
    // IconButton glyph presses through the normal action path.
    tap(&mut rt, "IconButton@ib");
    assert_eq!(
        rt.state.ui.controller.state_value("$picked"),
        openui_lang::Value::Bool(true),
        "IconButton action ran"
    );
}

#[test]
fn table_cell_element_field_uses_canonical_instance() {
    let prog = r#"
$x = "Ada"
root = Stack([tb])
tb = Table([c1])
c1 = Col("Name", [ia, "plain"])
ia = Input("x", "X field", null, null, $x)
"#;
    let mut rt = app_with(prog);
    let kx = draft_of(&rt, |i| i.name == "x");
    tap(&mut rt, "Input@ia");
    type_text(&mut rt, "Z");
    assert_eq!(
        rt.state.ui.edits[&kx].text, "AdaZ",
        "cell input draft is the canonical instance draft"
    );
    assert_eq!(
        rt.state.ui.controller.state_value("$x"),
        openui_lang::Value::Str("AdaZ".into())
    );
}

/// Tiny loopback HTTP server for image tests: serves a generated PNG
/// at /img.png, a redirect at /redir, an SVG at /vec.svg, 404 else.
fn spawn_image_server() -> String {
    use std::io::{Read, Write};
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(6, 4, image::Rgba([180, 40, 40, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encode test png");
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("bind");
    let port = listener.local_addr().expect("addr").port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let png = png.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 2048];
                let Ok(n) = stream.read(&mut buf) else { return };
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .split('?')
                    .next()
                    .unwrap_or("/")
                    .to_string();
                match path.as_str() {
                    "/img.png" => {
                        let _ = write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            png.len()
                        );
                        let _ = stream.write_all(&png);
                    }
                    "/redir" => {
                        let _ = write!(
                            stream,
                            "HTTP/1.1 302 Found\r\nLocation: /img.png\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        );
                    }
                    "/vec.svg" => {
                        let body = "<svg xmlns='http://www.w3.org/2000/svg' width='8' height='8'><rect width='8' height='8' fill='#1e78c8'/></svg>";
                        let _ = write!(
                            stream,
                            "HTTP/1.1 200 OK\r\nContent-Type: image/svg+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                    }
                    _ => {
                        let _ = write!(
                            stream,
                            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        );
                    }
                }
            });
        }
    });
    format!("http://127.0.0.1:{port}")
}

fn app_with_images(prog: &str) -> Runtime<App> {
    let mut ui = OpenUiState::new();
    ui.controller.policy_mut().allow_loopback_images = true;
    ui.controller.set_source(prog, true);
    ui.sync_edits();
    let mut rt = Runtime::new(App { ui }, view, (800.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn pump_until_asset(
    rt: &mut Runtime<App>,
    url: &str,
    pred: impl Fn(&openui_rune::assets::AssetView) -> bool,
) {
    for _ in 0..300 {
        rt.update(|st: &mut App, _: &mut rune::Tx| {
            let _ = st.ui.controller.pump_assets();
        });
        rt.frame(1.0 / 60.0);
        if pred(&rt.state.ui.controller.asset_view(url)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("asset {url} never reached expected state");
}

#[test]
fn images_load_real_pixels_blocked_and_failed_states() {
    let base = spawn_image_server();
    let prog = format!(
        r#"
root = Stack([im1, im2, gal, blocked, local])
im1 = Image("red photo", "{base}/img.png")
im2 = ImageText("{base}/redir", "tiny", "Redirected", "via 302", false)
gal = ImageGallery(["{base}/img.png"])
blocked = Image("remote", "https://example.com/x.png")
local = Image("missing", "{base}/nope.png")
"#
    );
    let mut rt = app_with_images(&prog);
    // Loading first (policy allowed, fetch enqueued).
    assert!(matches!(
        rt.state
            .ui
            .controller
            .asset_view(&format!("{base}/img.png")),
        openui_rune::assets::AssetView::Loading | openui_rune::assets::AssetView::Ready(_)
    ));
    pump_until_asset(&mut rt, &format!("{base}/img.png"), |v| {
        matches!(v, openui_rune::assets::AssetView::Ready(_))
    });
    pump_until_asset(&mut rt, &format!("{base}/redir"), |v| {
        matches!(v, openui_rune::assets::AssetView::Ready(_))
    });
    pump_until_asset(&mut rt, &format!("{base}/nope.png"), |v| {
        matches!(v, openui_rune::assets::AssetView::Failed(_))
    });
    // Blocked: https host not allowlisted — never fetched.
    assert!(
        matches!(
            rt.state
                .ui
                .controller
                .asset_view("https://example.com/x.png"),
            openui_rune::assets::AssetView::Blocked(_)
        ),
        "remote https blocked by default policy"
    );
    assert!(
        has_label(&rt, |n| n.contains("blocked by host policy")),
        "blocked state visible"
    );
    assert!(
        has_label(&rt, |n| n.contains("failed to load")),
        "404 state visible"
    );
    assert_eq!(
        rt.find_all_by_role("img", "red photo").len(),
        1,
        "real pixel image carries alt label"
    );
    assert_eq!(
        rt.find_all_by_role("img", "tiny").len(),
        1,
        "redirected ImageText image renders pixels"
    );
    // SVG source: fetched under the same policy and decoded to real
    // pixels (not a failed panel).
    let prog2 = format!(
        r#"root = Stack([im])
im = Image("vector", "{base}/vec.svg")
"#
    );
    let mut rt2 = app_with_images(&prog2);
    pump_until_asset(&mut rt2, &format!("{base}/vec.svg"), |v| {
        matches!(v, openui_rune::assets::AssetView::Ready(_))
    });
    assert_eq!(
        rt2.find_all_by_role("img", "vector").len(),
        1,
        "decoded SVG renders as a real image with its alt label"
    );
    assert!(
        !has_label(&rt2, |n| n.contains("failed to load")),
        "decoded SVG shows no failure panel"
    );
}

#[test]
fn datepicker_single_and_range_select_write_runtime() {
    let prog = r#"
$v = "2026-04-15"
$r = null
$p = "2026-03-10"
root = Stack([f1])
f1 = Form("f", saveB, [dp1, dp2, dp3])
saveB = Button("Save", Action([@ToAssistant("save")]), "primary")
dp1 = DatePicker("d", null, null, $v)
dp2 = DatePicker("r", "range", null, $r)
dp3 = DatePicker("p", null, null, $p)
"#;
    let mut rt = app_with(prog);
    let kd = draft_of(&rt, |i| i.name == "d");
    // Calendar seeded from the runtime value; picker state retained.
    assert_eq!(
        rt.state.ui.date_pickers[&kd]
            .selected()
            .map(|d| d.to_string()),
        Some("2026-04-15".to_string())
    );
    // Click day 20 of the visible April grid.
    tap(&mut rt, "-day-2026-04-20");
    assert_eq!(
        rt.state.ui.controller.state_value("$v"),
        openui_lang::Value::Str("2026-04-20".into()),
        "single pick writes ISO string to the binding"
    );
    // Keyboard: focus the 20th cell, Right then Enter selects the 21st.
    tap(&mut rt, "-day-2026-04-20");
    press(&mut rt, Key::Right);
    press(&mut rt, Key::Enter);
    assert_eq!(
        rt.state.ui.controller.state_value("$v"),
        openui_lang::Value::Str("2026-04-21".into()),
        "keyboard navigation selects the focused day"
    );
    // Range: two picks commit a normalized {start, end} map. Scope the
    // frags to dp2's calendar (dp1 shows the same April grid first).
    // dp2 has no value yet, so its calendar opens on the kit default
    // anchor month (January 2026).
    tap(&mut rt, "DatePicker@dp2#0-day-2026-01-22");
    tap(&mut rt, "DatePicker@dp2#0-day-2026-01-24");
    match rt.state.ui.controller.state_value("$r") {
        openui_lang::Value::Map(m) => {
            assert_eq!(
                m.get("start"),
                Some(&openui_lang::Value::Str("2026-01-22".into()))
            );
            assert_eq!(
                m.get("end"),
                Some(&openui_lang::Value::Str("2026-01-24".into()))
            );
        }
        other => panic!("range value should be a map, got {other:?}"),
    }
    // A dirty picker's calendar is NOT moved by a model edit...
    rt.update(|st: &mut App, _: &mut rune::Tx| {
        st.ui.controller.apply_edit("$v = \"2026-05-01\"\n");
        st.ui.sync_edits();
    });
    rt.frame(1.0 / 60.0);
    let picked = rt.state.ui.date_pickers[&kd]
        .selected()
        .map(|d| d.to_string());
    assert_eq!(
        picked,
        Some("2026-04-21".to_string()),
        "dirty picker keeps user selection"
    );
    // ...but a pristine picker's calendar follows the model edit.
    let kp = draft_of(&rt, |i| i.name == "p");
    rt.update(|st: &mut App, _: &mut rune::Tx| {
        st.ui.controller.apply_edit("$p = \"2026-05-01\"\n");
        st.ui.sync_edits();
    });
    rt.frame(1.0 / 60.0);
    let picked = rt.state.ui.date_pickers[&kp]
        .selected()
        .map(|d| d.to_string());
    assert_eq!(
        picked,
        Some("2026-05-01".to_string()),
        "pristine picker follows model edit"
    );
}

#[test]
fn editable_table_writes_back_and_submits() {
    let prog = r#"
root = Stack([f1])
f1 = Form("f", saveB, [et1, et2])
saveB = Button("Save", Action([@ToAssistant("save")]), "primary")
et1 = EditableTable("rows", [{header: "City", type: "string"}, {header: "Nights", type: "number"}], [{id: "r1", values: ["Kyoto", 3]}, {id: "r2", values: ["Oslo", 2]}])
et2 = EditableTable("other", [{header: "City", type: "string"}], [{id: "x1", values: ["Rome"]}])
"#;
    let mut rt = app_with(prog);
    // Pristine seeding: declared rows are in the runtime store.
    let seeded = rt.state.ui.controller.field_value(Some("f"), "rows");
    assert!(
        format!("{seeded:?}").contains("Kyoto"),
        "rows seeded into runtime: {seeded:?}"
    );
    // Edit r1/city (append X) and r1/nights (replace 3 with 7).
    tap(&mut rt, "/r1/0");
    type_text(&mut rt, "X");
    tap(&mut rt, "/r1/1");
    press(&mut rt, Key::Backspace);
    type_text(&mut rt, "7");
    rt.frame(1.0 / 60.0);
    let v = rt.state.ui.controller.field_value(Some("f"), "rows");
    let text = format!("{v:?}");
    assert!(text.contains("KyotoX"), "city edit in runtime: {text}");
    assert!(text.contains("Num(7.0)"), "numeric column parsed: {text}");
    // Edit model-side rows: the dirty r1/city cell keeps its draft,
    // pristine r2/city follows the runtime.
    rt.update(|st: &mut App, _: &mut rune::Tx| {
        st.ui.controller.apply_edit(
            "et1 = EditableTable(\"rows\", [{header: \"City\", type: \"string\"}, {header: \"Nights\", type: \"number\"}], [{id: \"r1\", values: [\"Paris\", 9]}, {id: \"r2\", values: [\"Lima\", 4]}])\n",
        );
        st.ui.sync_edits();
    });
    rt.frame(1.0 / 60.0);
    let rows_key = draft_of(&rt, |i| i.component == "EditableTable" && i.name == "rows");
    let dirty = rt.state.ui.edits[&format!("{rows_key}/r1/0")].text.clone();
    assert_eq!(dirty, "KyotoX", "dirty cell survives model edit");
    let pristine = rt.state.ui.edits[&format!("{rows_key}/r2/0")].text.clone();
    assert_eq!(pristine, "Lima", "pristine cell follows model edit");
    // The independent second table is untouched.
    let other = rt.state.ui.controller.field_value(Some("f"), "other");
    assert!(
        format!("{other:?}").contains("Rome"),
        "second table independent: {other:?}"
    );
    // Submission payload carries the edited rows.
    tap(&mut rt, "Button@saveB");
    assert_eq!(rt.state.ui.submissions.len(), 1, "saved once");
    let payload = format!("{}", rt.state.ui.submissions[0]);
    assert!(payload.contains("KyotoX"), "payload has edit: {payload}");
    assert!(payload.contains("\"rows\""), "payload carries table field");
}

/// Two EditableTables sharing (form, name) are one canonical field:
/// writing in either converges BOTH editors (dirty or not), model
/// clears/reorders are honoured, and invalid numeric text blocks
/// submission instead of submitting as a number.
#[test]
fn shared_editable_table_instances_converge() {
    let prog = r#"
root = Stack([f1])
f1 = Form("f", saveB, [et1, et2])
saveB = Button("Save", Action([@ToAssistant("save")]), "primary")
et1 = EditableTable("rows", [{header: "City", type: "string"}, {header: "Nights", type: "number"}], [{id: "r1", values: ["Kyoto", 3]}, {id: "r2", values: ["Oslo", 2]}])
et2 = EditableTable("rows", [{header: "City", type: "string"}, {header: "Nights", type: "number"}], [{id: "r1", values: ["Kyoto", 3]}, {id: "r2", values: ["Oslo", 2]}])
"#;
    let mut rt = app_with(prog);
    let scoped = |rt: &Runtime<App>, frag: &str| {
        draft_of(rt, |i| {
            i.component == "EditableTable" && i.scoped_key.contains(frag)
        })
    };
    let k1 = scoped(&rt, "@et1");
    let k2 = scoped(&rt, "@et2");
    assert_ne!(k1, k2, "distinct instances, one canonical field");
    let cell = |rt: &Runtime<App>, table: &str, rid1: &str, ci: usize| {
        rt.state.ui.edits[&format!("{table}/{rid1}/{ci}")]
            .text
            .clone()
    };
    // Edit in et1: et2's same cell converges immediately.
    tap_key(&mut rt, &format!("{k1}/r1/0"));
    type_text(&mut rt, "X");
    assert_eq!(cell(&rt, &k1, "r1", 0), "KyotoX");
    assert_eq!(
        cell(&rt, &k2, "r1", 0),
        "KyotoX",
        "sibling table draft converges on canonical value"
    );
    // Both dirty now: typing in et2 still converges et1 (no rollback).
    tap_key(&mut rt, &format!("{k2}/r1/0"));
    type_text(&mut rt, "Y");
    assert_eq!(cell(&rt, &k2, "r1", 0), "KyotoXY");
    assert_eq!(
        cell(&rt, &k1, "r1", 0),
        "KyotoXY",
        "first writer does not roll back the second"
    );
    // Invalid numeric text in a number column blocks submission.
    tap_key(&mut rt, &format!("{k1}/r1/1"));
    press(&mut rt, Key::Backspace);
    type_text(&mut rt, "abc");
    tap(&mut rt, "Button@saveB");
    assert!(
        rt.state.ui.submissions.is_empty(),
        "invalid numeric blocked the submission"
    );
    assert!(
        has_label(&rt, |n| n.contains("must be a number")),
        "numeric validation message shown"
    );
    // Fix it: submission agrees with rendered cells.
    tap_key(&mut rt, &format!("{k1}/r1/1"));
    for _ in 0..3 {
        press(&mut rt, Key::Backspace);
    }
    type_text(&mut rt, "7");
    tap(&mut rt, "Button@saveB");
    assert_eq!(rt.state.ui.submissions.len(), 1, "valid numeric saves");
    let payload = format!("{}", rt.state.ui.submissions[0]);
    assert!(payload.contains("KyotoXY"), "payload city: {payload}");
    assert!(payload.contains("7"), "payload nights: {payload}");
    // Model edit reorders rows: drafts follow row ids, dirty city kept.
    rt.update(|st: &mut App, _: &mut rune::Tx| {
        st.ui.controller.apply_edit(
            "et1 = EditableTable(\"rows\", [{header: \"City\", type: \"string\"}, {header: \"Nights\", type: \"number\"}], [{id: \"r2\", values: [\"Lima\", 4]}, {id: \"r1\", values: [\"Paris\", 9]}])\n",
        );
        st.ui.sync_edits();
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        cell(&rt, &k1, "r1", 0),
        "KyotoXY",
        "dirty row draft follows its id"
    );
    assert_eq!(
        cell(&rt, &k1, "r2", 0),
        "Lima",
        "pristine row follows model reorder"
    );
    assert_eq!(
        cell(&rt, &k2, "r2", 0),
        "Lima",
        "sibling instance converges too"
    );
    // Model clear to an explicit empty list: runtime holds [], cell
    // drafts for removed rows are purged, nothing resurrects declared.
    rt.update(|st: &mut App, _: &mut rune::Tx| {
        st.ui.controller.apply_edit(
            "et1 = EditableTable(\"rows\", [{header: \"City\", type: \"string\"}, {header: \"Nights\", type: \"number\"}], [])\net2 = EditableTable(\"rows\", [{header: \"City\", type: \"string\"}, {header: \"Nights\", type: \"number\"}], [])\n",
        );
        st.ui.sync_edits();
    });
    rt.frame(1.0 / 60.0);
    let v = rt.state.ui.controller.field_value(Some("f"), "rows");
    assert_eq!(
        v,
        openui_lang::Value::List(vec![]),
        "explicit empty list is authoritative (not unset/null)"
    );
    assert!(
        !rt.state.ui.edits.contains_key(&format!("{k1}/r1/0")),
        "removed row drafts purged"
    );
    assert!(
        !has_label(&rt, |n| n == "KyotoXY"),
        "cleared rows not rendered"
    );
}

/// Table `Col.type` formatting is real rendered behavior: grouped
/// numbers, `$` currency, fraction percent, trimmed ISO dates, and
/// untouched pass-through for non-numeric text.
#[test]
fn table_typed_columns_format_and_align() {
    let prog = r#"
root = Stack([t1])
t1 = Table([c1, c2, c3, c4, c5])
c1 = Col("Hotel", ["Sakura Inn"])
c2 = Col("Nightly", [1234.5], "currency")
c3 = Col("Uptime", [0.995], "percent")
c4 = Col("Check-in", ["2026-04-15T15:00:00Z"], "date")
c5 = Col("Score", ["not-a-number"], "number")
"#;
    let rt = app_with(prog);
    for want in [
        "$1,234.50",
        "99.5%",
        "2026-04-15",
        "not-a-number",
        "Sakura Inn",
    ] {
        assert!(
            has_label(&rt, |n| n == want),
            "formatted cell {want} rendered"
        );
    }
    assert!(
        !has_label(&rt, |n| n.contains("T15:00")),
        "date cell trimmed to the date part"
    );
}

/// Carousel `variant` keywords select which controls render: dots
/// only hides the arrows, arrows only hides the dots, unset shows
/// both.
#[test]
fn carousel_variant_selects_controls() {
    let mk = |variant: &str| {
        app_with(&format!(
            r#"
root = Stack([car])
car = Carousel([[TextContent("Page one", "default")], [TextContent("Page two", "default")]], "{variant}")
"#
        ))
    };
    let dots_only = mk("dots");
    assert!(
        has_label(&dots_only, |n| n == "Page 2"),
        "dots variant pages"
    );
    assert!(
        !has_label(&dots_only, |n| n == "Next page"),
        "dots variant hides arrows"
    );
    let arrows_only = mk("arrows");
    assert!(
        has_label(&arrows_only, |n| n == "Next page"),
        "arrows variant shows arrows"
    );
    assert!(
        !has_label(&arrows_only, |n| n == "Page 2"),
        "arrows variant hides dots"
    );
    let both = mk("");
    assert!(has_label(&both, |n| n == "Next page"), "unset shows arrows");
    assert!(has_label(&both, |n| n == "Page 2"), "unset shows dots");
}

/// A card block `action` plan runs when a card is pressed (through
/// the gated submit path), and nested card buttons keep firing
/// their own actions instead of the block action.
#[test]
fn card_block_action_fires_and_nested_button_keeps_own() {
    let prog = r#"
root = Stack([blk])
blk = SnippetCardBlock([item1], "column", true, Action([@ToAssistant("card tapped")]), "m")
item1 = SnippetCardItem("i1", TextContent("Snippet title", "default"), TextContent("snippet body", "default"))
"#;
    let mut rt = app_with(prog);
    tap(&mut rt, "/press");
    let events = rt.state.ui.controller.drain_events();
    assert!(
        events.iter().any(|e| matches!(
            e,
            openui_rune::HostEvent::ToAssistant { message, .. } if message == "card tapped"
        )),
        "block action fired on card press: {events:?}"
    );

    // Composite footer button inside an actionable block: pressing
    // the button runs the button's plan, not the block's.
    let prog2 = r#"
root = Stack([blk2])
blk2 = CompositeCardBlock([citem], "column", true, Action([@ToAssistant("block tapped")]), "m")
citem = CompositeCardItem("c1", TextContent("Head", "default"), [TextContent("Body", "default")], {button: buyBtn})
buyBtn = Button("Buy", Action([@ToAssistant("buy tapped")]), "primary")
"#;
    let mut rt2 = app_with(prog2);
    tap(&mut rt2, "buyBtn");
    let events2 = rt2.state.ui.controller.drain_events();
    assert!(
        events2.iter().any(|e| matches!(
            e,
            openui_rune::HostEvent::ToAssistant { message, .. } if message == "buy tapped"
        )),
        "footer button fired its own action: {events2:?}"
    );
    assert!(
        !events2.iter().any(|e| matches!(
            e,
            openui_rune::HostEvent::ToAssistant { message, .. } if message == "block tapped"
        )),
        "block action did not steal the button press: {events2:?}"
    );
}

/// EditableTable `date` columns validate ISO dates on edit: a valid
/// date writes back and clears the error; an invalid date records a
/// field error and blocks submission until fixed.
#[test]
fn editable_table_date_column_validates_and_gates() {
    let prog = r#"
root = Stack([f1])
f1 = Form("f", saveB, [et1])
saveB = Button("Save", Action([@ToAssistant("save")]), "primary")
et1 = EditableTable("rows", [{header: "City", type: "string"}, {header: "Arrives", type: "date"}], [{id: "r1", values: ["Kyoto", "2026-04-15"]}])
"#;
    let mut rt = app_with(prog);
    let rows_key = draft_of(&rt, |i| i.component == "EditableTable" && i.name == "rows");
    // Break the date (2026 is not a leap year).
    tap(&mut rt, "/r1/1");
    type_text(&mut rt, "-99");
    rt.frame(1.0 / 60.0);
    let err = rt
        .state
        .ui
        .field_errors
        .get(&rows_key)
        .cloned()
        .unwrap_or_default();
    assert!(
        err.contains("must be a date"),
        "invalid date records a field error: {err:?}"
    );
    tap(&mut rt, "Button@saveB");
    assert!(
        rt.state.ui.submissions.is_empty(),
        "invalid date blocks submission"
    );
    // Fix it: "2026-04-15-99" minus "-99" and "15", then "20".
    tap(&mut rt, "/r1/1");
    for _ in 0..5 {
        press(&mut rt, Key::Backspace);
    }
    type_text(&mut rt, "20");
    rt.frame(1.0 / 60.0);
    assert!(
        !rt.state.ui.field_errors.contains_key(&rows_key),
        "valid date clears the error"
    );
    let v = rt.state.ui.controller.field_value(Some("f"), "rows");
    let text = format!("{v:?}");
    assert!(
        text.contains("2026-04-20"),
        "valid date written back to state: {text}"
    );
    tap(&mut rt, "Button@saveB");
    assert_eq!(rt.state.ui.submissions.len(), 1, "fixed date submits");
}

/// SwitchGroup `variant` changes the rendered switch size, and the
/// switch is individually addressable; RadialChart renders its
/// legend labels with values.
#[test]
fn switch_variant_sizes_and_radial_legend() {
    let mk = |variant: &str| {
        app_with(&format!(
            r#"
$v = {{auto: true}}
root = Stack([sg, rc])
sg = SwitchGroup("prefs", [sw1], "{variant}", $v)
sw1 = SwitchItem("Auto refresh", "Poll every 30s", "auto", true)
rc = RadialChart(["CPU", "RAM"], [70, 40])
"#
        ))
    };
    // Read the switch bounds [x, y, w, h] from the accessibility
    // tree (the knob itself has no a11y node).
    fn bounds_of(rt: &Runtime<App>, frag: &str) -> Vec<f64> {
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
        walk(&rt.accessibility_json(), frag).unwrap_or_else(|| panic!("bounds for {frag} in tree"))
    }
    let sm = mk("sm");
    let lg = mk("lg");
    for rt in [&sm, &lg] {
        assert!(
            has_label(rt, |n| n == "Auto refresh"),
            "switch label rendered"
        );
    }
    assert!(
        has_label(&sm, |n| n == "CPU · 70"),
        "radial legend shows label with value"
    );
    assert!(
        has_label(&sm, |n| n == "RAM · 40"),
        "radial legend shows second value"
    );
    // The lg track is wider than the sm track in the rendered tree.
    let sm_w = bounds_of(&sm, "/switch#0")[2];
    let lg_w = bounds_of(&lg, "/switch#0")[2];
    assert_eq!(sm_w, 30.0, "sm track width");
    assert_eq!(lg_w, 46.0, "lg track width");
}

fn a11y_bounds(rt: &Runtime<App>, frag: &str) -> Vec<f64> {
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
    walk(&rt.accessibility_json(), frag).unwrap_or_else(|| panic!("bounds for {frag} in tree"))
}

/// A clicked Markdown link goes through the same host allowlist
/// path as `@OpenUrl`: allowlisted hosts record
/// `OpenUrlAllowed`, others `OpenUrlBlocked`, and nothing is ever
/// opened by the renderer itself.
#[test]
fn markdown_link_click_uses_host_allowlist() {
    let prog = r#"
root = Stack([md])
md = MarkDownRenderer("See [the guide](https://burnthechat.com/guide) now", null)
"#;
    let mut rt = app_with(prog);
    let links = rt.find_all_by_role("link", "the guide");
    assert_eq!(links.len(), 1, "one clickable link: {links:?}");
    let link_key = links[0].key.clone().expect("link key");
    tap_key(&mut rt, &link_key);
    let events = rt.state.ui.controller.drain_events();
    assert!(
        events.iter().any(|e| matches!(
            e,
            openui_rune::HostEvent::OpenUrlAllowed { url } if url == "https://burnthechat.com/guide"
        )),
        "allowlisted click recorded: {events:?}"
    );
    // A non-allowlisted host is blocked, never opened.
    let prog = r#"
root = Stack([md])
md = MarkDownRenderer("See [evil](https://example.com/steal) now", null)
"#;
    let mut rt = app_with(prog);
    let links = rt.find_all_by_role("link", "evil");
    assert_eq!(links.len(), 1, "one clickable link: {links:?}");
    let link_key = links[0].key.clone().expect("link key");
    tap_key(&mut rt, &link_key);
    let events = rt.state.ui.controller.drain_events();
    assert!(
        events.iter().any(|e| matches!(
            e,
            openui_rune::HostEvent::OpenUrlBlocked { url } if url == "https://example.com/steal"
        )),
        "blocked click recorded: {events:?}"
    );
}

/// A `select` EditableTable column renders a native dropdown cell
/// editor: opening the trigger lists the declared options, and
/// choosing one writes the value back into bound runtime state and
/// the submission payload.
#[test]
fn editable_table_select_editor_writes_back_and_submits() {
    let prog = r#"
root = Stack([f1])
f1 = Form("f", saveB, [et1])
saveB = Button("Save", Action([@ToAssistant("save")]), "primary")
et1 = EditableTable("rows", [{header: "City", type: "string"}, {header: "Tier", type: "select", options: [{value: "basic", label: "Basic"}, {value: "plus", label: "Plus"}]}], [{id: "r1", values: ["Kyoto", "basic"]}])
"#;
    let mut rt = app_with(prog);
    let rows_key = draft_of(&rt, |i| i.component == "EditableTable" && i.name == "rows");
    let trigger = format!("{rows_key}/r1/1/trigger");
    // Closed: the trigger shows the current label, no options yet.
    assert!(rt.find(&trigger).is_some(), "select trigger rendered");
    assert!(!has_label(&rt, |n| n == "Plus"), "options closed initially");
    tap_key(&mut rt, &trigger);
    assert!(has_label(&rt, |n| n == "Plus"), "options open after tap");
    tap_key(&mut rt, &format!("{rows_key}/r1/1/option#1"));
    let v = rt.state.ui.controller.field_value(Some("f"), "rows");
    let text = format!("{v:?}");
    assert!(text.contains("plus"), "chosen value in runtime: {text}");
    let cell = rt.state.ui.edits[&format!("{rows_key}/r1/1")].text.clone();
    assert_eq!(cell, "plus", "cell draft follows the choice");
    tap(&mut rt, "Button@saveB");
    assert_eq!(rt.state.ui.submissions.len(), 1, "saved once");
    let payload = format!("{}", rt.state.ui.submissions[0]);
    assert!(
        payload.contains("plus"),
        "payload carries choice: {payload}"
    );
}

/// A ListItem action without an `actionLabel` still runs: the whole
/// item is the press target (with a chevron affordance), while a
/// label-less item without an action stays inert text.
#[test]
fn list_item_unlabeled_action_is_pressable() {
    let prog = r#"
root = Stack([f1])
f1 = Form("f", saveB, [lb])
saveB = Button("Save", Action([@ToAssistant("save")]), "primary")
lb = ListBlock([li1, li2])
li1 = ListItem("Open details", "tap me", null, null, Action([@ToAssistant("opened")]))
li2 = ListItem("Plain item")
"#;
    let mut rt = app_with(prog);
    assert!(
        has_label(&rt, |n| n.contains("Open details")),
        "title rendered"
    );
    // Inside a button, so it is drawn but not in the accessibility tree.
    assert!(
        rt.find("root/Form@f1#0/ListBlock@lb#0/ListItem@li1#0/chevron")
            .is_some(),
        "chevron affordance rendered"
    );
    // The subtitle is inside the button too, so it is its description.
    assert!(
        rt.accessibility_json()
            .to_string()
            .contains(r#""description":"tap me""#),
        "subtitle stays readable"
    );
    tap(&mut rt, "/press");
    assert_eq!(
        rt.state.ui.submissions.len(),
        1,
        "unlabeled action submitted"
    );
    let events = rt.state.ui.controller.drain_events();
    assert!(
        events.iter().any(|e| matches!(
            e,
            openui_rune::HostEvent::ToAssistant { message, .. } if message == "opened"
        )),
        "action reached the host: {events:?}"
    );
}

/// RadarChart axis labels sit at their vertices: each label is
/// clamped inside the plot box, and the first label (top vertex)
/// is centered above the plot center on the same axis.
#[test]
fn radar_labels_sit_at_vertices() {
    let prog = r#"
root = Stack([rc])
rc = RadarChart(["Speed", "Cost", "Quality", "Risk"], [sr])
sr = Series("Plan", [3, 4, 5, 2])
"#;
    let rt = app_with(prog);
    for label in ["Speed", "Cost", "Quality", "Risk"] {
        assert!(has_label(&rt, |n| n == label), "vertex label {label}");
    }
    let plot = a11y_bounds(&rt, "/radar-plot");
    let (px, py, pw, ph) = (plot[0], plot[1], plot[2], plot[3]);
    for i in 0..4 {
        let b = a11y_bounds(&rt, &format!("/vertex#{i}"));
        assert!(
            b[0] >= px - 0.5
                && b[1] >= py - 0.5
                && b[0] + b[2] <= px + pw + 0.5
                && b[1] + b[3] <= py + ph + 0.5,
            "vertex#{i} clamped inside plot: {b:?} vs plot {plot:?}"
        );
    }
    let top = a11y_bounds(&rt, "/vertex#0");
    let top_cx = top[0] + top[2] / 2.0;
    let plot_cx = px + pw / 2.0;
    assert!(
        (top_cx - plot_cx).abs() < 45.0,
        "first label on the top axis: cx={top_cx} plot_cx={plot_cx}"
    );
    assert!(top[1] < py + ph / 2.0, "first label above center: {top:?}");
}

/// PieChart with appearance tokens still renders its canvas and
/// legend labels headlessly (the token mapping itself is unit
/// tested in `render.rs`).
#[test]
fn pie_chart_appearance_variants_render() {
    for appearance in ["donut border", "shadow", "flat"] {
        let prog = format!(
            "root = Stack([pc])\npc = PieChart([\"A\", \"B\"], [3, 1], null, \"{appearance}\")\n"
        );
        let rt = app_with(&prog);
        assert!(
            has_label(&rt, |n| n.contains("A") && n.contains("3")),
            "legend for {appearance}"
        );
        let canvas = a11y_bounds(&rt, "/canvas");
        assert!(
            canvas[2] > 100.0 && canvas[3] > 100.0,
            "canvas sized: {canvas:?}"
        );
    }
}

/// Regression (M1 real-window check): pies rendered as ellipses
/// wider than tall because a wide logical view box was stretched
/// over a full-width canvas. The pie (and radial) plot must be
/// square — plot rect and canvas rect alike — at any pane width.
#[test]
fn pie_and_radial_plots_are_square() {
    let prog = r#"
root = Stack([pc, rc])
pc = PieChart(["A", "B"], [3, 1], "donut", null)
rc = RadialChart(["CPU", "RAM"], [70, 40])
"#;
    let rt = app_with(prog);
    for frag in ["PieChart@pc#0/pie-plot", "RadialChart@rc#0/pie-plot"] {
        let plot = a11y_bounds(&rt, frag);
        assert!(
            (plot[2] - plot[3]).abs() <= 1.0,
            "{frag} plot square: {plot:?}"
        );
        assert!(plot[2] > 50.0, "{frag} plot sized: {plot:?}");
    }
    for frag in ["PieChart@pc#0/canvas", "RadialChart@rc#0/canvas"] {
        let canvas = a11y_bounds(&rt, frag);
        assert!(
            (canvas[2] - canvas[3]).abs() <= 1.0,
            "{frag} canvas square: {canvas:?}"
        );
    }
}

/// A horizontal `Stack` of `w_full()` cards shares the row width
/// side-by-side on a wide pane (neither card claims the full row
/// and pushes the other off-edge), and stacks vertically on a
/// narrow pane so nothing clips horizontally.
#[test]
fn row_stack_shares_width_wide_and_stacks_narrow() {
    let prog = r#"
root = Stack([split], "column", "m")
split = Stack([cardA, cardB], "row", "m")
cardA = Card([CardHeader("Left card", "first column"), TextContent("Left body copy that wraps inside its own column.", "default")])
cardB = Card([CardHeader("Right card", "second column"), TextContent("Short.", "default")])
"#;
    let at = |size: (f32, f32)| {
        let mut ui = OpenUiState::new();
        ui.controller.set_source(prog, true);
        ui.sync_edits();
        let mut rt = Runtime::new(App { ui }, view, size, Env::new(true, 1.0));
        rt.frame(0.0);
        (
            a11y_bounds(&rt, "Card@cardA"),
            a11y_bounds(&rt, "Card@cardB"),
        )
    };
    // Wide: side-by-side, roughly equal shares, inside the window.
    let (a, b) = at((1000.0, 600.0));
    assert!(
        b[0] >= a[0] + a[2] - 1.0,
        "wide: right card starts after left card ends: {a:?} {b:?}"
    );
    assert!(
        (a[2] - b[2]).abs() <= 24.0,
        "wide: equal flex shares: {a:?} {b:?}"
    );
    assert!(
        (a[3] - b[3]).abs() <= 1.0,
        "wide: stretched to equal height despite shorter content: {a:?} {b:?}"
    );
    assert!(
        a[2] > 300.0 && a[2] < 560.0,
        "wide: left card is a share, not the full row: {a:?}"
    );
    assert!(b[0] + b[2] <= 1000.0, "wide: no horizontal overflow: {b:?}");
    // Narrow: stacked vertically, each at (near) full width.
    let (a, b) = at((500.0, 600.0));
    assert!(
        b[1] >= a[1] + a[3] - 1.0,
        "narrow: right card below left card: {a:?} {b:?}"
    );
    assert!(a[2] > 420.0, "narrow: stacked card full width: {a:?}");
    assert!(
        b[0] + b[2] <= 500.0,
        "narrow: no horizontal overflow: {b:?}"
    );
}

/// EditableTable cells share one vertical rhythm: short text,
/// number, date and select cells have the same height and their
/// glyphs/caret sit inset from both edges (not against the top),
/// while multiline prose stays a top-aligned wrapping editor whose
/// last line keeps its bottom inset. Measured on the focused
/// field's caret geometry, not just outer boxes.
#[test]
fn editable_table_cells_share_vertical_rhythm() {
    let prog = r#"
root = Stack([et])
et = EditableTable("rows", [{header: "City", type: "string"}, {header: "Notes", type: "string"}, {header: "Nights", type: "number"}, {header: "Day", type: "date"}, {header: "Tier", type: "select", options: [{value: "basic", label: "Basic"}, {value: "plus", label: "Plus"}]}], [{id: "r1", values: ["Kyoto", "A long prose note that wraps across several lines in a narrow cell and keeps editing in place", 3, "2026-04-15", "basic"]}])
"#;
    let mut rt = app_with(prog);

    fn cell(rt: &Runtime<App>, frag: &str) -> rune::ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| {
                !e.exiting
                    && e.key
                        .as_ref()
                        .is_some_and(|k| k.contains(frag) && !k.contains("/trigger"))
            })
            .unwrap_or_else(|| panic!("cell element {frag}"))
    }
    fn caret_insets(rt: &Runtime<App>, frag: &str) -> ([f32; 4], [f32; 4]) {
        let e = cell(rt, frag);
        let c = e
            .caret
            .unwrap_or_else(|| panic!("focused caret for {frag}"));
        (e.rect, c)
    }
    fn assert_centered(rect: [f32; 4], caret: [f32; 4], tag: &str) {
        let top = caret[1] - rect[1];
        let bottom = rect[1] + rect[3] - (caret[1] + caret[3]);
        assert!(
            (6.0..=10.0).contains(&top),
            "{tag}: caret top inset {top} in {rect:?}/{caret:?}"
        );
        assert!(
            (top - bottom).abs() <= 2.5,
            "{tag}: insets unbalanced top={top} bottom={bottom}"
        );
        assert!(
            caret[0] - rect[0] < 16.0,
            "{tag}: text stays left-aligned, caret x inset {}",
            caret[0] - rect[0]
        );
    }

    // Short text cell: centered caret, left-aligned text.
    tap(&mut rt, "/r1/0");
    press(&mut rt, Key::Home);
    let (city_rect, city_caret) = caret_insets(&rt, "/r1/0");
    assert_centered(city_rect, city_caret, "city");
    assert_eq!(city_rect[3], 32.0, "single-line cell height: {city_rect:?}");

    // Number and date cells: same height, same centered caret.
    tap(&mut rt, "/r1/2");
    press(&mut rt, Key::Home);
    let (num_rect, num_caret) = caret_insets(&rt, "/r1/2");
    assert_centered(num_rect, num_caret, "nights");
    assert_eq!(num_rect[3], city_rect[3], "number height matches text");
    tap(&mut rt, "/r1/3");
    press(&mut rt, Key::Home);
    let (day_rect, day_caret) = caret_insets(&rt, "/r1/3");
    assert_centered(day_rect, day_caret, "day");
    assert_eq!(day_rect[3], city_rect[3], "date height matches text");

    // Select trigger: same height, face text vertically centered.
    let els = rt.elements();
    let trig_idx = els
        .iter()
        .position(|e| e.key.as_ref().is_some_and(|k| k.contains("/r1/4/trigger")))
        .expect("select trigger");
    let trig = els[trig_idx].rect;
    assert_eq!(
        trig[3], city_rect[3],
        "select height matches text: {trig:?}"
    );
    let face = els[trig_idx + 1..]
        .iter()
        .find(|e| e.parent == Some(trig_idx))
        .expect("select face child");
    let face_center = face.rect[1] + face.rect[3] / 2.0;
    let trig_center = trig[1] + trig[3] / 2.0;
    assert!(
        (face_center - trig_center).abs() <= 2.0,
        "select face centered: face={face_center} trigger={trig_center}"
    );

    // Multiline prose: still a wrapping editor. First line is
    // top-aligned with the same top inset (not vertically
    // centered in the tall box), the box grows beyond one line,
    // and the caret can reach the last line without clipping.
    tap(&mut rt, "/r1/1");
    for _ in 0..12 {
        press(&mut rt, Key::Up);
    }
    press(&mut rt, Key::Home);
    let (notes_rect, first_caret) = caret_insets(&rt, "/r1/1");
    assert!(
        notes_rect[3] > city_rect[3] * 2.0,
        "multiline box grows: {notes_rect:?}"
    );
    let first_top = first_caret[1] - notes_rect[1];
    assert!(
        (6.0..=10.0).contains(&first_top),
        "multiline first line keeps top inset {first_top}: {notes_rect:?}/{first_caret:?}"
    );
    for _ in 0..12 {
        press(&mut rt, Key::Down);
    }
    press(&mut rt, Key::End);
    let (_, last_caret) = caret_insets(&rt, "/r1/1");
    let last_bottom = notes_rect[1] + notes_rect[3] - (last_caret[1] + last_caret[3]);
    assert!(
        last_caret[1] >= notes_rect[1] && last_bottom >= 4.0,
        "last line not clipped: bottom inset {last_bottom} rect={notes_rect:?} caret={last_caret:?}"
    );

    // Editing writes back, focus/draft survive a model edit.
    type_text(&mut rt, "!");
    assert!(
        focused(&rt).contains("/r1/1"),
        "focus retained in prose cell: {}",
        focused(&rt)
    );
    rt.update(|st: &mut App, _: &mut rune::Tx| {
        st.ui.controller.apply_edit(
            "et = EditableTable(\"rows\", [{header: \"City\", type: \"string\"}, {header: \"Notes\", type: \"string\"}, {header: \"Nights\", type: \"number\"}, {header: \"Day\", type: \"date\"}, {header: \"Tier\", type: \"select\", options: [{value: \"basic\", label: \"Basic\"}, {value: \"plus\", label: \"Plus\"}]}], [{id: \"r1\", values: [\"Osaka\", \"Replaced prose\", 5, \"2026-05-01\", \"plus\"]}])\n",
        );
        st.ui.sync_edits();
    });
    rt.frame(1.0 / 60.0);
    let rows_key = draft_of(&rt, |i| i.name == "rows");
    let notes = rt.state.ui.edits[&format!("{rows_key}/r1/1")].text.clone();
    assert!(notes.contains('!'), "dirty prose kept typed text: {notes}");
    let city = rt.state.ui.edits[&format!("{rows_key}/r1/0")].text.clone();
    assert_eq!(city, "Osaka", "pristine city follows model edit");
}

/// Badge numbers (Steps dots, Carousel dots/arrows) must be
/// optically centered in their fixed circles: the glyph box is
/// intrinsic-width and centered on both axes, at wide and narrow
/// widths, for active and inactive dots. Navigation still works.
#[test]
fn badge_numbers_are_centered_in_circles() {
    fn app_at(prog: &str, size: (f32, f32)) -> Runtime<App> {
        let mut ui = OpenUiState::new();
        ui.controller.set_source(prog, true);
        ui.sync_edits();
        let mut rt = Runtime::new(App { ui }, view, size, Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }
    fn centered(rt: &Runtime<App>, container_frag: &str, tag: &str) {
        let els = rt.elements();
        let idx = els
            .iter()
            .position(|e| !e.exiting && e.key.as_ref().is_some_and(|k| k.contains(container_frag)))
            .unwrap_or_else(|| panic!("{tag} container {container_frag}"));
        let c = els[idx].rect;
        let child = els[idx + 1..]
            .iter()
            .find(|e| e.parent == Some(idx))
            .unwrap_or_else(|| panic!("{tag} glyph child"));
        let g = child.rect;
        assert!(
            g[2] < c[2] * 0.65,
            "{tag}: glyph box must be intrinsic, not full-width: glyph={g:?} container={c:?}"
        );
        let dx = (g[0] + g[2] / 2.0) - (c[0] + c[2] / 2.0);
        let dy = (g[1] + g[3] / 2.0) - (c[1] + c[3] / 2.0);
        assert!(
            dx.abs() <= 1.5 && dy.abs() <= 1.5,
            "{tag}: glyph centered (dx={dx} dy={dy}) glyph={g:?} container={c:?}"
        );
    }
    let prog = r#"
root = Stack([steps, car])
steps = Steps([s1, s2])
s1 = StepsItem("Pick", "Choose something")
s2 = StepsItem("Save", "Confirm the choice")
car = Carousel([[p1], [p2], [p3]])
p1 = TextContent("Carousel page one", "default")
p2 = TextContent("Carousel page two", "default")
p3 = TextContent("Carousel page three", "default")
"#;
    for size in [(800.0, 600.0), (400.0, 600.0)] {
        let mut rt = app_at(prog, size);
        centered(&rt, "step-dot#0", "step 1");
        centered(&rt, "step-dot#1", "step 2");
        centered(&rt, "dot#0", "carousel active dot");
        centered(&rt, "dot#1", "carousel inactive dot");
        centered(&rt, "dot#2", "carousel third dot");
        centered(&rt, "/prev", "previous arrow");
        centered(&rt, "/next", "next arrow");
        // Navigation still lands: dot 3, then next clamps at end,
        // then prev returns.
        tap(&mut rt, "dot#2");
        rt.frame(1.0 / 60.0);
        assert!(
            has_label(&rt, |n| n == "Carousel page three"),
            "dot navigation shows page three at {size:?}"
        );
        tap(&mut rt, "/prev");
        rt.frame(1.0 / 60.0);
        assert!(
            has_label(&rt, |n| n == "Carousel page two"),
            "prev arrow returns to page two at {size:?}"
        );
    }
}
