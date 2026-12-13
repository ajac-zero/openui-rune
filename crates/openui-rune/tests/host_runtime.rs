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

fn shout_library() -> Arc<Library> {
    let spec = openui_rune::LIBRARY_JSON.replacen(
        "\"functions\": {}",
        "\"functions\": {\"Shout\": {\"params\": {\"type\": \"object\", \"properties\": {\"msg\": {\"type\": \"string\"}}, \"required\": [\"msg\"]}, \"returns\": {\"type\": \"string\"}}}",
        1,
    );
    Arc::new(Library::from_text(&spec).unwrap())
}

const SHOUT_PROGRAM: &str =
    "root = Stack([t], \"column\", \"m\")\nt = TextContent(@Shout(\"hi\"), \"default\")\n";

#[test]
fn custom_library_function_reaches_host_and_throws_are_reported() {
    // Spec §3.6: a registered library function runs on the host; an
    // unregistered one, and one that throws, evaluates to null with a
    // `runtime-error` attributed to the prop being evaluated.
    let mut c = Controller::with_library(shout_library());
    c.set_source(SHOUT_PROGRAM, true);
    let text = tree_text(c.tree().expect("tree"));
    assert!(!text.contains("HI"), "unregistered: {text}");
    let problems = c.reportable_problems();
    let err = problems
        .iter()
        .find(|p| p.code == "runtime-error")
        .expect("unregistered function must report runtime-error");
    assert_eq!(err.statement_id.as_deref(), Some("t"), "{problems:?}");
    assert_eq!(
        err.component.as_deref(),
        Some("TextContent"),
        "{problems:?}"
    );
    assert!(err.message.contains("Shout"), "{}", err.message);

    c.register_function("Shout", |args| {
        Ok(Value::Str(match args.get("msg") {
            Some(Value::Str(s)) => s.to_uppercase(),
            _ => String::new(),
        }))
    })
    .unwrap();
    assert!(c.has_function("Shout"));
    let text = tree_text(c.tree().expect("tree"));
    assert!(text.contains("HI"), "registered: {text}");
    assert!(
        !c.reportable_problems()
            .iter()
            .any(|p| p.code == "runtime-error"),
        "no runtime-error once registered: {:?}",
        c.reportable_problems()
    );

    // Re-registering replaces; a throwing implementation is null +
    // runtime-error, never a crash or a silent empty string.
    c.register_function("Shout", |_| Err("boom".to_string()))
        .unwrap();
    assert!(!tree_text(c.tree().expect("tree")).contains("HI"));
    assert!(
        c.reportable_problems()
            .iter()
            .any(|p| p.code == "runtime-error" && p.message.contains("boom")),
        "{:?}",
        c.reportable_problems()
    );

    // Unregistering restores the honest unregistered behavior.
    assert!(c.unregister_function("Shout"));
    assert!(!c.has_function("Shout"));
    assert!(!c.unregister_function("Shout"));
}

#[test]
fn function_registration_protects_reserved_builtin_component_and_action_names() {
    // Spec §3.6/§1.3: built-ins are looked up first; a library (and
    // therefore a host) MUST NOT register a built-in name, a reserved
    // call form, a component, or an action as a function.
    let spec = openui_rune::LIBRARY_JSON
        .replacen(
            "\"functions\": {}",
            "\"functions\": {\"Shout\": {\"params\": {\"type\": \"object\", \"properties\": {\"msg\": {\"type\": \"string\"}}, \"required\": [\"msg\"]}, \"returns\": {\"type\": \"string\"}}}",
            1,
        )
        .replacen(
            "\"actions\": {}",
            "\"actions\": {\"Ping\": {\"params\": {\"type\": \"object\", \"properties\": {\"msg\": {\"type\": \"string\"}}, \"required\": [\"msg\"]}}}",
            1,
        );
    let mut c = Controller::with_library(Arc::new(Library::from_text(&spec).unwrap()));
    for (name, why) in [
        ("Count", "built-in"),
        ("Each", "built-in"),
        ("Set", "built-in action"),
        ("Query", "reserved"),
        ("Mutation", "reserved"),
        ("Action", "reserved"),
        ("TextContent", "component"),
        ("Ping", "action"),
        ("Nope", "undeclared"),
    ] {
        let err = c
            .register_function(name, |_| Ok(Value::Null))
            .expect_err(&format!("{name} ({why}) must be refused"));
        assert!(!err.is_empty(), "{name}");
        assert!(!c.has_function(name), "{name} must stay unregistered");
    }
    c.register_function("Shout", |_| Ok(Value::Null)).unwrap();
}

#[test]
fn function_registration_is_per_controller_and_survives_restart() {
    // Isolation: one controller's registration never leaks into
    // another over the same library. Restart: registrations belong
    // to the host/library pairing, so they are re-applied.
    let lib = shout_library();
    let mut a = Controller::with_library(lib.clone());
    let mut b = Controller::with_library(lib);
    a.register_function("Shout", |_| Ok(Value::Str("A".into())))
        .unwrap();
    a.set_source(SHOUT_PROGRAM, true);
    b.set_source(SHOUT_PROGRAM, true);
    assert!(tree_text(a.tree().expect("tree")).contains('A'));
    assert!(!tree_text(b.tree().expect("tree")).contains('A'));
    a.restart();
    assert!(a.has_function("Shout"), "restart keeps registrations");
    a.set_source(SHOUT_PROGRAM, true);
    assert!(tree_text(a.tree().expect("tree")).contains('A'));
}

#[test]
fn custom_function_argument_checks_keep_spec_recovery() {
    // Spec §3.6: literal arguments are checked at parse with the usual
    // codes; a required argument null at run time (no default) makes
    // the call null with NO error; invalid runtime values report
    // runtime-error. The host implementation must not run for a call
    // the checker rejected.
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = calls.clone();
    let mut c = Controller::with_library(shout_library());
    c.register_function("Shout", move |args| {
        seen.fetch_add(1, Ordering::SeqCst);
        Ok(Value::Str(match args.get("msg") {
            Some(Value::Str(s)) => s.clone(),
            _ => String::new(),
        }))
    })
    .unwrap();

    // Type-mismatched literal: parser reports type-mismatch (the call
    // is dropped to null by the checker before dispatch).
    c.set_source(
        "root = Stack([t], \"column\", \"m\")\nt = TextContent(@Shout(7), \"default\")\n",
        true,
    );
    let codes: Vec<&str> = c.reportable_problems().iter().map(|p| p.code).collect();
    assert!(codes.contains(&"type-mismatch"), "{codes:?}");

    // Required argument read from an unset $variable: null, no error.
    c.set_source(
        "$unset = null\nroot = Stack([t], \"column\", \"m\")\nt = TextContent(@Shout($unset), \"default\")\n",
        true,
    );
    let codes: Vec<&str> = c.reportable_problems().iter().map(|p| p.code).collect();
    assert!(
        !codes.contains(&"runtime-error"),
        "null required arg is silent per §3.6: {codes:?} {:?}",
        c.reportable_problems()
    );
}

#[test]
fn deferred_query_survives_unrelated_edit_and_equivalent_resend() {
    let program = "q = Query(\"trip_data\", {}, {v: [\"default\"]})\nroot = Stack([t, note], \"column\", \"m\")\nt = TextContent(\"v=\" + q.v, \"default\")\nnote = TextContent(\"hello\", \"default\")\n";
    let mut c = Controller::new();
    c.set_source(program, true);
    assert_eq!(c.pending_fetch_count(), 1, "query issued at stream end");
    let (dgen, id) = (
        c.generation(),
        match c.pending_fetches()[0] {
            Effect::Fetch { id, .. } => id,
            _ => unreachable!(),
        },
    );
    // Unrelated model edit lands while the host still holds the fetch.
    c.apply_edit("note = TextContent(\"changed\", \"default\")\n");
    assert_eq!(
        c.pending_fetch_count(),
        1,
        "no duplicate fetch after unrelated edit"
    );
    assert_eq!(
        match c.pending_fetches()[0] {
            Effect::Fetch { id, .. } => id,
            _ => unreachable!(),
        },
        id,
        "same fetch survives the edit (runtime did not reissue)"
    );
    assert!(c.complete_fetch(
        dgen,
        id,
        FetchOutcome::Value(Value::from_json(&serde_json::json!({"v": ["live"]}))),
        &["trip_data".to_string()],
        100,
    ));
    assert!(
        tree_text(c.tree().unwrap()).contains("live"),
        "answer landed after edit"
    );

    // Equivalent full re-send: again the same single fetch, no duplicate.
    let mut c = Controller::new();
    c.set_source(program, true);
    let id = match c.pending_fetches()[0] {
        Effect::Fetch { id, .. } => id,
        _ => unreachable!(),
    };
    c.set_source(program, true);
    assert_eq!(
        c.pending_fetch_count(),
        1,
        "equivalent resend must not duplicate"
    );
    assert_eq!(
        match c.pending_fetches()[0] {
            Effect::Fetch { id, .. } => id,
            _ => unreachable!(),
        },
        id
    );
    assert!(c.complete_fetch(
        c.generation(),
        id,
        FetchOutcome::Value(Value::from_json(&serde_json::json!({"v": ["live2"]}))),
        &["trip_data".to_string()],
        100,
    ));
    assert!(tree_text(c.tree().unwrap()).contains("live2"));
    assert!(!c.complete_fetch(
        c.generation(),
        id,
        FetchOutcome::Value(Value::Null),
        &[],
        101,
    ));
}

#[test]
fn changed_query_args_reissue_and_stale_answer_is_discarded() {
    let mut c = Controller::new();
    c.set_source(
        "q = Query(\"trip_data\", {x: 1}, {v: [\"d1\"]})\nroot = Stack([t], \"column\", \"m\")\nt = TextContent(\"v=\" + q.v, \"default\")\n",
        true,
    );
    let old_id = match c.pending_fetches()[0] {
        Effect::Fetch { id, .. } => id,
        _ => unreachable!(),
    };
    c.apply_edit("q = Query(\"trip_data\", {x: 2}, {v: [\"d1\"]})\n");
    assert_eq!(
        c.pending_fetch_count(),
        2,
        "changed args reissue a fresh fetch"
    );
    // Completing the stale id is accepted into the void: the runtime
    // discards it (stale arguments, spec section 6.1).
    assert!(c.complete_fetch(
        c.generation(),
        old_id,
        FetchOutcome::Value(Value::from_json(&serde_json::json!({"v": ["stale"]}))),
        &["trip_data".to_string()],
        100,
    ));
    assert!(
        !tree_text(c.tree().unwrap()).contains("stale"),
        "stale answer discarded"
    );
    let new_id = match c.pending_fetches()[0] {
        Effect::Fetch { id, .. } => id,
        _ => unreachable!(),
    };
    assert_ne!(new_id, old_id);
    assert!(c.complete_fetch(
        c.generation(),
        new_id,
        FetchOutcome::Value(Value::from_json(&serde_json::json!({"v": ["fresh"]}))),
        &["trip_data".to_string()],
        101,
    ));
    assert!(tree_text(c.tree().unwrap()).contains("fresh"));
}

#[test]
fn pending_fetch_for_deleted_statement_is_pruned_on_edit() {
    let mut c = Controller::new();
    c.set_source(
        "q = Query(\"trip_data\", {}, {v: [\"d\"]})\nroot = Stack([t], \"column\", \"m\")\nt = TextContent(\"v=\" + q.v, \"default\")\n",
        true,
    );
    assert_eq!(c.pending_fetch_count(), 1);
    c.apply_edit("q = null\nroot = Stack([n], \"column\", \"m\")\nn = TextContent(\"no query\", \"default\")\n");
    assert_eq!(
        c.pending_fetch_count(),
        0,
        "orphaned fetch pruned, not stranded"
    );
}

#[test]
fn deferred_mutation_survives_unrelated_edit_and_resend_without_duplicate() {
    // Unrelated edit while loading: the waiting plan must still resume.
    let mut c = loaded_mutation();
    press_approve(&mut c);
    let (dgen, id) = (
        c.generation(),
        match c.pending_fetches()[0] {
            Effect::Fetch { id, .. } => id,
            _ => unreachable!(),
        },
    );
    c.apply_edit("statusText = TextContent(\"state=\" + refund.status, \"default\")\n");
    assert_eq!(
        c.pending_fetch_count(),
        1,
        "mutation fetch survives unrelated edit"
    );
    assert_eq!(
        match c.pending_fetches()[0] {
            Effect::Fetch { id, .. } => id,
            _ => unreachable!(),
        },
        id
    );
    assert!(tree_text(c.tree().unwrap()).contains("state=loading"));
    assert!(c.complete_fetch(
        dgen,
        id,
        FetchOutcome::Value(Value::from_json(&serde_json::json!({"receipt": "RF-9"}))),
        &["issue_refund".to_string()],
        100,
    ));
    let events = c.drain_events();
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, HostEvent::ToAssistant { .. }))
            .count(),
        1,
        "waiting plan resumed exactly once after edit: {events:?}"
    );

    // Equivalent full re-send while loading: no duplicate mutation run.
    let mut c = loaded_mutation();
    press_approve(&mut c);
    let id = match c.pending_fetches()[0] {
        Effect::Fetch { id, .. } => id,
        _ => unreachable!(),
    };
    c.set_source(MUTATION_PROGRAM, true);
    assert_eq!(
        c.pending_fetch_count(),
        1,
        "resend must not re-run the mutation"
    );
    assert_eq!(
        match c.pending_fetches()[0] {
            Effect::Fetch { id, .. } => id,
            _ => unreachable!(),
        },
        id,
        "same mutation fetch after resend"
    );
    assert!(c.complete_fetch(
        c.generation(),
        id,
        FetchOutcome::Value(Value::from_json(&serde_json::json!({"receipt": "RF-10"}))),
        &["issue_refund".to_string()],
        100,
    ));
    assert_eq!(
        c.drain_events()
            .iter()
            .filter(|e| matches!(e, HostEvent::ToAssistant { .. }))
            .count(),
        1,
        "plan resumed exactly once after resend"
    );
}

#[test]
fn mixed_genuine_and_unresolved_required_errors_attribute_per_prop() {
    // Mid-stream: a completed Slider genuinely missing /max reports,
    // while FormControl's /input (forward reference) is withheld.
    let mut c = Controller::new();
    c.set_source(
        "root = Stack([sl, fc], \"column\", \"m\")\nsl = Slider(\"s\", \"discrete\", 0)\nfc = FormControl(\"X\", later)\n",
        false,
    );
    let reportable = c.reportable_problems();
    assert!(
        reportable
            .iter()
            .any(|p| p.statement_id.as_deref() == Some("sl") && p.path.as_deref() == Some("/max")),
        "genuine missing /max on completed statement reports mid-stream: {reportable:?}"
    );
    assert!(
        !reportable
            .iter()
            .any(|p| p.statement_id.as_deref() == Some("fc")),
        "unresolved-caused FormControl error withheld: {reportable:?}"
    );

    // Same statement, two props: /title genuinely absent reports,
    // /icon (argument references the not-yet-streamed laterIcon) withholds.
    let mut c = Controller::new();
    c.set_source(
        "root = Stack([it], \"column\", \"m\")\nit = IconText(laterIcon)\n",
        false,
    );
    let reportable = c.reportable_problems();
    assert!(
        reportable.iter().any(|p| p.statement_id.as_deref() == Some("it")
            && p.path.as_deref() == Some("/title")),
        "genuine missing /title reports even though /icon is unresolved-caused: {reportable:?}"
    );
    assert!(
        !reportable
            .iter()
            .any(|p| p.path.as_deref() == Some("/icon")),
        "unresolved-caused /icon withheld per-prop: {reportable:?}"
    );

    // At stream end both classes report (nothing withheld when finished).
    let mut c = Controller::new();
    c.set_source(
        "root = Stack([it], \"column\", \"m\")\nit = IconText(laterIcon)\n",
        true,
    );
    let reportable = c.reportable_problems();
    assert!(
        reportable
            .iter()
            .any(|p| p.path.as_deref() == Some("/title"))
            && reportable
                .iter()
                .any(|p| p.path.as_deref() == Some("/icon")),
        "finished document reports every genuine error: {reportable:?}"
    );
}

#[test]
fn pending_overflow_fails_explicitly_not_silently() {
    // 70 queries against a 64-fetch bound: 64 stay pending, 6 fail
    // immediately with a visible tool-error (defaults kept).
    let mut program = String::new();
    for i in 0..70 {
        program.push_str(&format!(
            "q{i} = Query(\"trip_data\", {{}}, {{v: [{i}]}})\n"
        ));
    }
    program.push_str(
        "root = Stack([t], \"column\", \"m\")\nt = TextContent(\"v=\" + q0.v, \"default\")\n",
    );
    let mut c = Controller::new();
    c.set_source(&program, true);
    assert_eq!(c.pending_fetch_count(), openui_rune::MAX_PENDING_FETCHES);
    let reportable = c.reportable_problems();
    let capacity_errors: Vec<_> = reportable
        .iter()
        .filter(|p| p.code == "tool-error" && p.message.contains("capacity exceeded"))
        .collect();
    assert_eq!(
        capacity_errors.len(),
        6,
        "every excess fetch failed explicitly: {capacity_errors:?}"
    );

    // A mutation issued beyond the bound lands in error status and
    // stops its plan instead of loading forever.
    let mut program = String::new();
    for i in 0..64 {
        program.push_str(&format!(
            "q{i} = Query(\"trip_data\", {{}}, {{v: [{i}]}})\n"
        ));
    }
    program.push_str(MUTATION_PROGRAM.strip_prefix("\n").unwrap());
    let mut c = Controller::new();
    c.set_source(&program, true);
    assert_eq!(c.pending_fetch_count(), openui_rune::MAX_PENDING_FETCHES);
    press_approve(&mut c);
    let text = tree_text(c.tree().unwrap());
    assert!(
        text.contains("status=error") && text.contains("capacity exceeded"),
        "overflowed mutation surfaces explicit error: {text}"
    );
    assert!(
        c.drain_events().is_empty(),
        "overflowed mutation stopped its plan"
    );
}

#[test]
fn restart_preserves_report_emission_semantics() {
    let clean = "root = Stack([t], \"column\", \"m\")\nt = TextContent(\"ok\", \"default\")\n";
    let dirty = "root = Stack([a], \"column\", \"m\")\na = Slider(\"s\", \"discrete\")\n";
    let mut c = Controller::new();
    c.set_source(clean, true);
    assert!(
        c.take_problem_report()
            .expect("initial emission")
            .is_empty()
    );
    assert!(
        c.take_problem_report().is_none(),
        "unchanged empty not re-emitted"
    );
    // Restart into another clean document: still unchanged empty — silent.
    c.restart();
    c.set_source(clean, true);
    assert!(
        c.take_problem_report().is_none(),
        "restart must not re-emit an unchanged empty list"
    );
    // Error document emits; restart into clean emits the recovery empty list.
    c.set_source(dirty, true);
    let report = c.take_problem_report().expect("error emission");
    assert!(!report.is_empty());
    assert!(c.take_problem_report().is_none());
    c.restart();
    c.set_source(clean, true);
    let recovered = c
        .take_problem_report()
        .expect("recovery emission after restart");
    assert!(recovered.is_empty());
    assert!(c.take_problem_report().is_none());
}
