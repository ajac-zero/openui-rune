//! Host-integration regressions (spec §6.2/§6.3/§6.4/§8.3): mutation
//! lifecycle through `@Run`, deferred host completion, action
//! ordering (a failed mutation stops the rest of the plan), tool
//! errors with the available-tools hint, generation fencing, the
//! change-only problem report, and custom library actions.
//!
//! The mutation program mirrors the demo's refund scene in miniature:
//! a mutation that must never run on load, a loading/success/error
//! surface driven by `refund.status`, and a plan
//! `[@Run(refund), @ToAssistant(...)]` whose second step must fire
//! only after a successful mutation.

use openui_lang::runtime::Effect;
use openui_lang::{Element, Library, Value};
use openui_rune::{Controller, FetchOutcome, HostEvent};
use std::sync::Arc;

const MUTATION_PROGRAM: &str = r#"
$simulate = {gateway: false}
refund = Mutation("issue_refund", {order: "4821", simulateFailure: $simulate})
root = Stack([statusText, approveBtn], "column", "m")
statusText = TextContent("status=" + refund.status + " err=" + refund.error, "default")
approveBtn = Button("Approve refund", Action([@Run(refund), @ToAssistant("Refund approved")]), "primary")
"#;

fn find_button_plan(el: &Element) -> openui_lang::Plan {
    fn search(el: &Element) -> Option<openui_lang::Plan> {
        if el.name == "Button"
            && let Some(Value::Plan(p)) = el.props.get("action")
        {
            return Some(p.clone());
        }
        for v in el.props.values() {
            match v {
                Value::Element(e) => {
                    if let Some(p) = search(e) {
                        return Some(p);
                    }
                }
                Value::List(items) => {
                    for i in items {
                        if let Value::Element(e) = i
                            && let Some(p) = search(e)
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
    search(el).expect("no Button with a plan in tree")
}

fn tree_text(el: &Element) -> String {
    let mut out = String::new();
    fn walk(el: &Element, out: &mut String) {
        for v in el.props.values() {
            match v {
                Value::Str(s) => {
                    out.push_str(s);
                    out.push(' ');
                }
                Value::Element(e) => walk(e, out),
                Value::List(items) => {
                    for i in items {
                        if let Value::Element(e) = i {
                            walk(e, out);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    walk(el, &mut out);
    out
}

fn loaded_mutation() -> Controller {
    let mut c = Controller::new();
    c.set_source(MUTATION_PROGRAM, true);
    c
}

fn press_approve(c: &mut Controller) {
    let plan = find_button_plan(c.tree().expect("tree"));
    c.act("Approve refund", None, Some(&plan));
}

#[test]
fn mutation_never_runs_on_load_and_loading_renders_until_completed() {
    let mut c = loaded_mutation();
    assert_eq!(c.pending_fetch_count(), 0, "no fetch on load (§6.2)");
    assert!(tree_text(c.tree().unwrap()).contains("status=idle"));

    press_approve(&mut c);
    assert_eq!(c.pending_fetch_count(), 1, "approve issued one fetch");
    match &c.pending_fetches()[0] {
        Effect::Fetch {
            tool,
            mutation,
            statement,
            ..
        } => {
            assert_eq!(tool, "issue_refund");
            assert!(*mutation, "fetch is a mutation");
            assert_eq!(statement, "refund");
        }
        other => panic!("expected fetch, got {other:?}"),
    }
    // Deferred completion: the tree visibly reads loading, and a
    // second press is rejected while one is in flight (§6.2).
    assert!(tree_text(c.tree().unwrap()).contains("status=loading"));
    press_approve(&mut c);
    assert_eq!(
        c.pending_fetch_count(),
        1,
        "second run while loading rejected"
    );

    // Complete it: success data lands, the waiting plan resumes and
    // its @ToAssistant reaches the host — in that order.
    let dgen = c.generation();
    let id = match c.pending_fetches()[0] {
        Effect::Fetch { id, .. } => id,
        _ => unreachable!(),
    };
    assert!(c.complete_fetch(
        dgen,
        id,
        FetchOutcome::Value(Value::from_json(&serde_json::json!({"receipt": "RF-1"}))),
        &["issue_refund".to_string()],
        100,
    ));
    assert!(tree_text(c.tree().unwrap()).contains("status=success"));
    let events = c.drain_events();
    assert!(
        events.iter().any(
            |e| matches!(e, HostEvent::ToAssistant { message, .. } if message == "Refund approved")
        ),
        "success resumed the plan: {events:?}"
    );
    // Double completion is refused.
    assert!(!c.complete_fetch(dgen, id, FetchOutcome::Value(Value::Null), &[], 101,));
}

#[test]
fn failed_mutation_stops_plan_carries_error_and_retries() {
    let mut c = loaded_mutation();
    press_approve(&mut c);
    let dgen = c.generation();
    let id = match c.pending_fetches()[0] {
        Effect::Fetch { id, .. } => id,
        _ => unreachable!(),
    };
    assert!(c.complete_fetch(
        dgen,
        id,
        FetchOutcome::Failed("simulated gateway timeout".into()),
        &["issue_refund".to_string()],
        100,
    ));
    let text = tree_text(c.tree().unwrap());
    assert!(text.contains("status=error"), "error status: {text}");
    assert!(
        text.contains("simulated gateway timeout"),
        "tool-error carried in refund.error: {text}"
    );
    assert!(
        c.drain_events().is_empty(),
        "failed mutation stopped the remaining actions (§6.3): no @ToAssistant"
    );

    // Retry: the same button re-runs the mutation and now succeeds.
    press_approve(&mut c);
    assert_eq!(c.pending_fetch_count(), 1, "retry issued a fresh fetch");
    assert!(tree_text(c.tree().unwrap()).contains("status=loading"));
    let id2 = match c.pending_fetches()[0] {
        Effect::Fetch { id, .. } => id,
        _ => unreachable!(),
    };
    assert!(c.complete_fetch(
        dgen,
        id2,
        FetchOutcome::Value(Value::from_json(&serde_json::json!({"receipt": "RF-2"}))),
        &["issue_refund".to_string()],
        200,
    ));
    assert!(tree_text(c.tree().unwrap()).contains("status=success"));
    assert!(
        c.drain_events()
            .iter()
            .any(|e| matches!(e, HostEvent::ToAssistant { .. })),
        "retry success resumed the plan"
    );
}

#[test]
fn not_found_hint_lists_available_tools_not_the_requested_one() {
    // Query path (spec §6.4): unknown tool → tool-not-found whose hint
    // lists the host's available tools.
    let mut c = Controller::new();
    c.set_source(
        "q = Query(\"missing_tool\", {}, {v: [1]})\nroot = Stack([t], \"column\", \"m\")\nt = TextContent(\"x\", \"default\")\n",
        true,
    );
    assert_eq!(c.pending_fetch_count(), 1);
    let available = vec!["trip_data".to_string(), "checkout_metrics".to_string()];
    let done = c.resolve_pending(&available, &mut |fx| match fx {
        Effect::Fetch { tool, .. } if tool == "missing_tool" => Some(FetchOutcome::NotFound),
        _ => Some(FetchOutcome::Failed("unexpected fetch".into())),
    });
    assert_eq!(done, 1);
    let p = c
        .reportable_problems()
        .into_iter()
        .find(|p| p.code == "tool-not-found")
        .expect("tool-not-found problem");
    assert_eq!(p.tool_name.as_deref(), Some("missing_tool"));
    let hint = p.hint.expect("hint present (§8.3 lists the tools)");
    assert!(
        hint.contains("trip_data"),
        "hint lists available tools: {hint}"
    );
    assert!(
        hint.contains("checkout_metrics"),
        "hint lists available tools: {hint}"
    );
    assert!(
        !hint.contains("missing_tool"),
        "hint must not list the requested name as if available: {hint}"
    );
}

#[test]
fn tool_error_on_query_keeps_defaults_and_reports() {
    let mut c = Controller::new();
    c.set_source(
        "q = Query(\"trip_data\", {}, {v: [1]})\nroot = Stack([t], \"column\", \"m\")\nt = TextContent(\"v=\" + q.v, \"default\")\n",
        true,
    );
    let done = c.resolve_pending(&["trip_data".to_string()], &mut |_| {
        Some(FetchOutcome::Failed("backend exploded".into()))
    });
    assert_eq!(done, 1);
    let p = c
        .reportable_problems()
        .into_iter()
        .find(|p| p.code == "tool-error")
        .expect("tool-error problem");
    assert_eq!(p.message, "backend exploded");
    assert_eq!(p.tool_name.as_deref(), Some("trip_data"));
}

#[test]
fn stale_generation_completion_is_refused_after_restart() {
    let mut c = loaded_mutation();
    press_approve(&mut c);
    let old_gen = c.generation();
    let old_id = match c.pending_fetches()[0] {
        Effect::Fetch { id, .. } => id,
        _ => unreachable!(),
    };
    c.restart();
    c.set_source(MUTATION_PROGRAM, true);
    press_approve(&mut c);
    // The new document issued its own fetch (ids may reuse numbers on
    // a fresh runtime); the old generation's completion is refused
    // even if the numeric id collides.
    assert!(!c.complete_fetch(old_gen, old_id, FetchOutcome::Value(Value::Null), &[], 100,));
    assert_eq!(c.pending_fetch_count(), 1, "new fetch still pending");
    assert!(tree_text(c.tree().unwrap()).contains("status=loading"));
}

#[test]
fn resolve_pending_defers_mutations_fifo_and_counts_completions() {
    let mut c = loaded_mutation();
    press_approve(&mut c);
    let done = c.resolve_pending(&["issue_refund".to_string()], &mut |fx| match fx {
        Effect::Fetch { mutation: true, .. } => None, // defer
        _ => Some(FetchOutcome::Value(Value::Null)),
    });
    assert_eq!(done, 0, "mutation deferred, pass stopped");
    assert!(tree_text(c.tree().unwrap()).contains("status=loading"));
}

#[test]
fn problem_report_emits_only_on_change_and_signals_recovery() {
    let mut c = Controller::new();
    // Stream a program whose only mid-stream state is a forward
    // reference: reportable list stays empty (§2.3/§8.2), and the
    // §8.3 report emits once (the initial empty list is a change
    // from "nothing emitted"), then never again while unchanged.
    c.push_chunk(
        "root = Stack([a], \"column\", \"m\")\na = Card([b])\n",
        false,
    );
    assert!(
        c.reportable_problems().is_empty(),
        "forward ref to b is not a reportable error while streaming: {:?}",
        c.reportable_problems()
    );
    let first = c.take_problem_report().expect("initial emission");
    assert!(first.is_empty());
    assert!(
        c.take_problem_report().is_none(),
        "unchanged list must not be re-emitted (§8.3)"
    );

    // A genuine error on a finished program reports exactly once.
    c.set_source(
        "root = Stack([a], \"column\", \"m\")\na = Card([b])\nb = Slider(\"s\", \"discrete\")\n",
        true,
    );
    let report = c.take_problem_report().expect("error emission");
    assert!(
        report.iter().any(|p| p.code == "missing-required"),
        "genuine missing-required surfaces at stream end: {report:?}"
    );
    assert!(c.take_problem_report().is_none(), "no re-emission");

    // Recovery: fixing the program emits an empty list.
    c.set_source(MUTATION_PROGRAM, true);
    let recovered = c.take_problem_report().expect("recovery emission");
    assert!(
        recovered.is_empty(),
        "recovery signals an empty list (§8.3)"
    );
}

#[test]
fn streaming_reportable_problems_withhold_only_transient_classes() {
    // A completed statement with a genuine scalar type error reports
    // even mid-stream (§8.2: scalar type checks run while streaming);
    // only no-root and unresolved-caused required errors withhold.
    let mut c = Controller::new();
    c.push_chunk(
        "root = Stack([a], \"column\", \"m\")\na = Slider(\"s\", \"discrete\", \"not-a-number\", 10)\n",
        false,
    );
    let codes: Vec<&str> = c.reportable_problems().iter().map(|p| p.code).collect();
    assert!(
        codes.contains(&"type-mismatch"),
        "genuine scalar type-mismatch reports mid-stream: {codes:?}"
    );
    assert!(
        !codes.contains(&"no-root"),
        "no-root waits for stream end: {codes:?}"
    );
}

#[test]
fn custom_library_action_reaches_host_as_custom_event() {
    // Extend the bundled LibrarySpec with one custom action and feed
    // it through the host-library constructor.
    // String-inject (never a serde round-trip: LibrarySpec property
    // order is positional and must be preserved).
    let spec = openui_rune::LIBRARY_JSON.replacen(
        "\"actions\": {}",
        "\"actions\": {\"Ping\": {\"params\": {\"type\": \"object\", \"properties\": {\"msg\": {\"type\": \"string\"}}, \"required\": [\"msg\"]}}}",
        1,
    );
    let lib = Arc::new(Library::from_text(&spec).unwrap());
    let mut c = Controller::with_library(lib);
    c.set_source(
        "root = Stack([b], \"column\", \"m\")\nb = Button(\"Ping it\", Action([@Ping(\"hello\")]), \"primary\")\n",
        true,
    );
    let plan = find_button_plan(c.tree().expect("tree"));
    c.act("Ping it", None, Some(&plan));
    let events = c.drain_events();
    assert!(
        events.iter().any(|e| matches!(
            e,
            HostEvent::Custom { name, params } if name == "Ping" && params["msg"] == "hello"
        )),
        "custom action event: {events:?}"
    );
}

#[test]
fn custom_library_function_is_the_documented_dependency_gap() {
    // The pinned runtime evaluates library functions only through its
    // internal Host::function hook, which its Runtime does not expose
    // (Page host keeps the default "no implementation" Err). So a
    // custom @function currently evaluates to null with a
    // runtime-error problem. This test pins that honest behavior; if
    // a future pinned runtime exposes the hook, this test should
    // flip to asserting the host value.
    let spec = openui_rune::LIBRARY_JSON.replacen(
        "\"functions\": {}",
        "\"functions\": {\"Shout\": {\"params\": {\"type\": \"object\", \"properties\": {\"msg\": {\"type\": \"string\"}}, \"required\": [\"msg\"]}, \"returns\": {\"type\": \"string\"}}}",
        1,
    );
    let lib = Arc::new(Library::from_text(&spec).unwrap());
    let mut c = Controller::with_library(lib);
    c.set_source(
        "root = Stack([t], \"column\", \"m\")\nt = TextContent(@Shout(\"hi\"), \"default\")\n",
        true,
    );
    let text = tree_text(c.tree().expect("tree"));
    assert!(
        !text.contains("HI"),
        "custom function has no host hook yet: {text}"
    );
    assert!(
        c.reportable_problems()
            .iter()
            .any(|p| p.code == "runtime-error"),
        "gap surfaces as runtime-error, never silently: {:?}",
        c.reportable_problems()
    );
}
