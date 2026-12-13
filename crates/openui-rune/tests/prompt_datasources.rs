//! Prompt generation (spec/prompt.md §4/§5) and data provenance
//! (lang-core `dataSources` semantics) through the host APIs.

use std::sync::Arc;

use openui_lang::library::Library;
use openui_lang::parse::parse;
use openui_rune::prompt::{
    PromptOptions, ToolSpec, generate_system_prompt, generate_system_prompt_for_spec,
};
use openui_rune::{Controller, LIBRARY_JSON};
use serde_json::json;

#[test]
fn prompt_is_deterministic_and_orders_sections_per_spec() {
    let opts = PromptOptions {
        tools: vec![ToolSpec {
            name: "list_tickets".into(),
            description: Some("List tickets".into()),
            input_schema: Some(
                json!({"type": "object", "properties": {"status": {"type": "string"}}}),
            ),
            output_schema: Some(
                json!({"type": "object", "properties": {"rows": {"type": "array"}}}),
            ),
        }],
        edit_mode: true,
        ..Default::default()
    };
    let a = generate_system_prompt_for_spec(LIBRARY_JSON, &opts).unwrap();
    let b = generate_system_prompt_for_spec(LIBRARY_JSON, &opts).unwrap();
    assert_eq!(a, b, "§4.1: same inputs, byte-identical prompt");
    // §4.4 order: syntax, components, built-ins/tools, hoisting, edit.
    let pos = |needle: &str| {
        a.find(needle)
            .unwrap_or_else(|| panic!("missing section: {needle}"))
    };
    assert!(pos("## Syntax Rules") < pos("## Component Signatures"));
    assert!(pos("## Component Signatures") < pos("## Built-in Functions"));
    assert!(pos("## Built-in Functions") < pos("## Available Tools"));
    assert!(pos("## Available Tools") < pos("## Hoisting & Streaming"));
    assert!(pos("## Hoisting & Streaming") < pos("## Edit Mode"));
    // §4.3 teachings.
    assert!(a.contains("`root` is the entry point"), "root taught");
    assert!(a.contains("@Count"), "built-ins listed");
    assert!(a.contains("list_tickets"), "tool listed");
    assert!(
        a.contains("Button(") || a.contains("Button"),
        "components listed"
    );
}

#[test]
fn prompt_never_teaches_disabled_features() {
    // §1/§4.2: with tool calls and bindings off and no custom
    // functions, no Query/Mutation/$binding teaching appears.
    let opts = PromptOptions {
        tool_calls: Some(false),
        bindings: Some(false),
        ..Default::default()
    };
    let text = generate_system_prompt_for_spec(LIBRARY_JSON, &opts).unwrap();
    assert!(!text.contains("## Query"), "{text}");
    assert!(!text.contains("## Mutation"), "{text}");
    assert!(!text.contains("@Count"), "built-ins off: {text}");
    assert!(!text.contains("## Edit Mode"));
    assert!(!text.contains("## Inline Mode"));
    // Turning edit mode on adds exactly its section.
    let opts = PromptOptions {
        edit_mode: true,
        ..opts.clone()
    };
    let text2 = generate_system_prompt_for_spec(LIBRARY_JSON, &opts).unwrap();
    assert!(text2.contains("## Edit Mode"));
}

#[test]
fn prompt_lists_custom_functions_and_actions_with_builtins() {
    // §2.5/§4.2: custom functions print next to built-ins whenever the
    // library has any; custom actions list with the action steps.
    let spec = LIBRARY_JSON
        .replacen(
            "\"functions\": {}",
            "\"functions\": {\"Percent\": {\"params\": {\"type\": \"object\", \"properties\": {\"part\": {\"type\": \"number\"}, \"total\": {\"type\": \"number\"}}, \"required\": [\"part\", \"total\"]}, \"returns\": {\"type\": \"string\"}, \"description\": \"Format part / total\"}}",
            1,
        )
        .replacen(
            "\"actions\": {}",
            "\"actions\": {\"Copy\": {\"params\": {\"type\": \"object\", \"properties\": {\"text\": {\"type\": \"string\"}}, \"required\": [\"text\"]}, \"description\": \"Copy text\"}}",
            1,
        );
    let lib = Library::from_text(&spec).unwrap();
    let text = generate_system_prompt(&lib, &PromptOptions::default());
    assert!(text.contains("@Percent"), "{text}");
    assert!(text.contains("part"), "{text}");
    assert!(text.contains("@Copy"), "{text}");
}

#[test]
fn prompt_groups_components_when_groups_present() {
    let spec = json!({
        "id": "g", "root": "Stack",
        "schema": {
            "properties": {"Stack": {"$ref": "#/$defs/Stack"}, "Badge": {"$ref": "#/$defs/Badge"}},
            "$defs": {
                "Stack": {"type": "object", "properties": {"children": {"type": "array", "items": {}}}, "required": ["children"]},
                "Badge": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}
            }
        },
        "components": {
            "Stack": {"signature": "Stack(children: any[])", "description": "column"},
            "Badge": {"signature": "Badge(text: string)", "description": "label"}
        },
        "componentGroups": [{"name": "Layout", "components": ["Stack"]}]
    });
    let lib = Library::from_text(&spec.to_string()).unwrap();
    let text = generate_system_prompt(&lib, &PromptOptions::default());
    assert!(text.contains("### Layout"), "{text}");
    assert!(text.contains("### Other"), "{text}");
    assert!(text.find("### Layout").unwrap() < text.find("### Other").unwrap());
}

#[test]
fn data_sources_traces_query_via_and_state() {
    // totals -> (via: now) -> Metric.value; $min read by the card.
    let lib = Arc::new(Library::from_text(LIBRARY_JSON).unwrap());
    let mut c = Controller::with_library(lib.clone());
    c.set_source(
        "$min = 2\ntotals = Query(\"t\", {since: $min}, {revenue: 0})\nnow = totals.revenue\nroot = Stack([m], \"column\", \"m\")\nm = TextContent(now, \"default\")\n",
        true,
    );
    let sources = c.data_sources().expect("provenance for a parsed program");
    let metric = sources.components.get("m").expect("text component listed");
    let value = metric.props.get("text").expect("text prop");
    assert_eq!(value.queries, vec!["totals".to_string()], "{metric:?}");
    assert_eq!(value.via, vec!["now".to_string()], "{metric:?}");
    assert_eq!(value.state, vec!["$min".to_string()], "{metric:?}");
    let formula = sources.formulas.get("now").expect("via formula kept");
    assert!(formula.contains("totals.revenue"), "{formula}");
    // The parent sees its child's sources too (deep gather).
    let root = sources.components.get("root").expect("root listed");
    assert!(root.queries.contains(&"totals".to_string()), "{root:?}");
}

#[test]
fn data_sources_empty_parse_is_none_and_each_traces_the_list() {
    let lib = Library::from_text(LIBRARY_JSON).unwrap();
    let empty = parse("", &lib);
    assert!(openui_rune::datasources::data_sources(&empty, &lib).is_none());

    let mut c = Controller::with_library(Arc::new(Library::from_text(LIBRARY_JSON).unwrap()));
    c.set_source(
        "tickets = Query(\"t\", {}, {rows: []})\nroot = Stack([list], \"column\", \"m\")\nlist = @Each(tickets.rows, \"r\", TextContent(r.title, \"default\"))\n",
        true,
    );
    let sources = c.data_sources().expect("provenance");
    // The @Each list statement is a via for root, tracing to the query.
    let root = sources.components.get("root").expect("root");
    assert!(root.queries.contains(&"tickets".to_string()), "{root:?}");
    assert!(root.via.contains(&"list".to_string()), "{root:?}");
}
