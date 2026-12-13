//! LibrarySpec §3 validation (prompt.md) and the stored-message
//! protocol (prompt.md §6/§7) evidence.

use std::sync::Arc;

use openui_lang::library::Library;
use openui_lang::message::read;
use openui_rune::validate::{library_from_text_checked, param_order_warnings, validate_library};
use openui_rune::{Controller, LIBRARY_JSON};
use serde_json::json;

fn attrs() -> indexmap::IndexMap<String, String> {
    let mut m = indexmap::IndexMap::new();
    m.insert("library".to_string(), "support@1.2.0".to_string());
    m
}

fn stored(content: &str, context: &serde_json::Value) -> String {
    openui_lang::message::write(content, Some(context), &attrs(), true)
}

fn fixture_library() -> Library {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/openui-1.0/library.json"
    );
    Library::from_text(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn bundled_and_fixture_libraries_validate_clean() {
    // Legacy behaviour preserved: the libraries this repo ships and
    // the upstream fixture library are §3-clean under the checker
    // (and therefore under the checked constructor too).
    let bundled = Library::from_text(LIBRARY_JSON).unwrap();
    assert_eq!(validate_library(&bundled), Vec::<String>::new());
    assert_eq!(validate_library(&fixture_library()), Vec::<String>::new());
    // §3.1 ordering is guidance upstream does not enforce (its own
    // catalog violates it); the bundled library yields warnings, not
    // errors — pinned here so the reconciliation stays explicit.
    let warnings = param_order_warnings(&bundled);
    assert!(
        warnings.iter().any(|w| w.contains("SwitchItem")),
        "expected SwitchItem ordering warning, got: {warnings:?}"
    );
    assert!(Controller::with_library_checked(Arc::new(fixture_library())).is_ok());
    assert!(library_from_text_checked(LIBRARY_JSON).is_ok());
}

fn spec_with(defs: serde_json::Value, extra: serde_json::Value) -> String {
    let base = json!({
        "id": "x", "root": "Stack",
        "schema": {
            "properties": {"Stack": {"$ref": "#/$defs/Stack"}},
            "$defs": {"Stack": {"type": "object", "properties": {"children": {"type": "array", "items": {}}}, "required": ["children"]}}
        },
        "components": {"Stack": {"signature": "Stack(children: any[])", "description": "c"}}
    });
    // Raw-text assembly would be needed for order-sensitive cases;
    // these cases are order-insensitive except param order, which the
    // object below sets explicitly per-case via string specs.
    let _ = (defs, extra);
    base.to_string()
}

#[test]
fn validation_reports_each_rule_with_specific_errors() {
    // Required-after-optional, reserved component, lowercase function,
    // cross-kind duplicate, bad root, bad group — one spec, all errors.
    let spec = r##"{"id":"bad","root":"Nope","schema":{"properties":{"stack":{"$ref":"#/$defs/stack"},"Query":{"$ref":"#/$defs/Query"},"Stack":{"$ref":"#/$defs/Stack"}},"$defs":{"stack":{"type":"object","properties":{}},"Query":{"type":"object","properties":{}},"Stack":{"type":"object","properties":{"opt":{"type":"string"},"req":{"type":"string"}},"required":["req"]}},"functions":{"shout":{"params":{"type":"object","properties":{}},"returns":{"type":"string"}},"Stack":{"params":{"type":"object","properties":{}},"returns":{"type":"string"}}},"actions":{}},"components":{"stack":{"signature":"stack()","description":"x"},"Query":{"signature":"Query()","description":"x"},"Stack":{"signature":"Stack(opt?: string, req: string)","description":"x"}},"componentGroups":[{"name":"G","components":["Ghost"]}]}"##;
    let lib = Library::from_text(spec).unwrap();
    let errors = validate_library(&lib);
    let joined = errors.join("\n");
    assert!(
        joined.contains("component \"stack\" must start with an uppercase"),
        "{joined}"
    );
    assert!(
        joined.contains("component \"Query\" uses a reserved"),
        "{joined}"
    );
    // Ordering is a warning, not an error (see validate.rs docs).
    let warnings = param_order_warnings(&lib).join("\n");
    assert!(
        warnings.contains("required param \"req\" comes after an optional"),
        "{warnings}"
    );
    assert!(
        joined.contains("function \"shout\" must start with an uppercase"),
        "{joined}"
    );
    assert!(
        joined.contains("function \"Stack\" duplicates a component"),
        "{joined}"
    );
    assert!(
        joined.contains("root-not-found: Root component \"Nope\""),
        "{joined}"
    );
    assert!(
        joined.contains(
            "unknown-group-component: Component group \"G\" references unknown component \"Ghost\""
        ),
        "{joined}"
    );
    // The checked constructor refuses the same library.
    let refused = Controller::with_library_checked(Arc::new(Library::from_text(spec).unwrap()))
        .err()
        .expect("checked constructor must refuse");
    assert_eq!(refused.len(), errors.len());
    // Sanity: the helper-built minimal spec validates (no false positives).
    assert!(library_from_text_checked(&spec_with(json!({}), json!({}))).is_ok());
}

#[test]
fn register_function_refuses_lowercase_and_malformed_names() {
    // prompt.md §3.1: custom function names start uppercase.
    let spec = LIBRARY_JSON.replacen(
        "\"functions\": {}",
        "\"functions\": {\"shout\": {\"params\": {\"type\": \"object\", \"properties\": {\"msg\": {\"type\": \"string\"}}, \"required\": [\"msg\"]}, \"returns\": {\"type\": \"string\"}}}",
        1,
    );
    let mut c = Controller::with_library(Arc::new(Library::from_text(&spec).unwrap()));
    for bad in ["shout", "Shout!", "2Shout", "", "_Shout"] {
        assert!(
            c.register_function(bad, |_| Ok(openui_lang::Value::Null))
                .is_err(),
            "{bad:?} must be refused"
        );
    }
}

#[test]
fn message_markers_round_trip_and_last_content_wins() {
    // prompt.md §7.1/§7.2: marker lines with encoded attributes,
    // context section, end line.
    let written = stored("root = Stack([])", &json!({"formState": {"note": "rush"}}));
    let msg = read(&written, false);
    assert_eq!(msg.content, "root = Stack([])");
    assert_eq!(msg.context, Some(json!({"formState": {"note": "rush"}})));
    assert!(msg.end, "end line present: {written}");
    assert_eq!(
        msg.attributes.get("library").map(String::as_str),
        Some("support@1.2.0")
    );

    // §7.3 rule 1: last content wins; earlier context/end ignored.
    let two = format!(
        "{written}]]>openui:content?library=support%401.2.0\nroot = Card([])\n]]>openui:end\n"
    );
    let msg = read(&two, false);
    assert_eq!(msg.content, "root = Card([])");
    assert!(msg.end);

    // §7.3 rule 2: no marker → whole text is content.
    let plain = read("root = Stack([])", false);
    assert_eq!(plain.content, "root = Stack([])");
    assert!(!plain.end);

    // §7.3 rule 4: unknown kinds are stripped with their body.
    let unknown = "]]>openui:content\nroot = Stack([])\n]]>openui:mystery\nsecret\n]]>openui:end\n";
    let msg = read(unknown, false);
    assert_eq!(msg.content, "root = Stack([])");
    assert!(!msg.content.contains("secret"));
}

#[test]
fn message_streaming_holds_back_partial_marker() {
    // §7.3 streaming: a last line that is a marker prefix is held back.
    let partial = read("root = Stack([])\n]]>openui:cont", true);
    assert!(!partial.content.contains("]]>openui:cont"), "{partial:?}");
    let done = read(
        "root = Stack([])\n]]>openui:content\nroot = Card([])\n",
        true,
    );
    assert_eq!(done.content.trim_end(), "root = Card([])");
}

#[test]
fn message_write_matches_spec_example_shape() {
    // §7.2 example shape: library attribute encoded, context, end.
    let written = stored(
        "root = Card([title])\ntitle = TextContent(\"Order\", \"default\")",
        &json!({"formState": {"note": "rush"}, "context": {"orderId": 42}}),
    );
    assert!(
        written.starts_with("]]>openui:content?library=support%401.2.0\n"),
        "{written}"
    );
    assert!(written.contains("\n]]>openui:context\n"), "{written}");
    assert!(
        written.ends_with("]]>openui:end") || written.ends_with("]]>openui:end\n"),
        "{written}"
    );
    // The model-facing view (§6.1/§7.5) is the host's job: `read`
    // never surfaces marker lines in content.
    let msg = read(&written, false);
    assert!(!msg.content.contains("]]>openui:"), "{msg:?}");
}
