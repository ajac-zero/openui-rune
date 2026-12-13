//! Data provenance (lang-core `dataSources` semantics) through the
//! host APIs. Prompt generation tests live in `tests/prompt.rs`.

use std::sync::Arc;

use openui_lang::library::Library;
use openui_lang::parse::parse;
use openui_rune::Controller;
use openui_rune::LIBRARY_JSON;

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
