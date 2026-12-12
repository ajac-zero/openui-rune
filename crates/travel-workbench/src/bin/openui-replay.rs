//! Deterministic keyless replay of an OpenUI Lang file (or stdin) through
//! the same runtime + renderer tree the app draws. No model, no network.
//!
//! Usage: openui-replay [FILE|-] [--chunk N] [--edit FILE]
//! Prints one progress line per chunk and a JSON summary at the end.

use std::io::Read;

use openui_rune::Controller;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut file: Option<String> = None;
    let mut edit_file: Option<String> = None;
    let mut chunk_n: usize = 64;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--chunk" => i += 1,
            "--edit" => {
                i += 1;
                edit_file = args.get(i).cloned();
            }
            other if !other.starts_with("--") => file = Some(other.to_string()),
            _ => {}
        }
        if args.get(i).is_some_and(|a| a.parse::<usize>().is_ok())
            && args.get(i - 1).is_some_and(|a| a == "--chunk")
        {
            chunk_n = args[i].parse().unwrap();
        }
        i += 1;
    }
    let mut text = String::new();
    match file.as_deref() {
        None | Some("-") => {
            std::io::stdin()
                .read_to_string(&mut text)
                .expect("read stdin");
        }
        Some(path) => text = std::fs::read_to_string(path).expect("read file"),
    }
    let mut c = Controller::new();
    let mut sent = 0usize;
    let mut chunks = 0usize;
    while sent < text.len() {
        let mut end = (sent + chunk_n.max(1)).min(text.len());
        while end < text.len() && !text.is_char_boundary(end) {
            end += 1;
        }
        let last = end >= text.len();
        c.push_chunk(&text[sent..end], last);
        sent = end;
        chunks += 1;
        println!(
            "chunk {chunks}: {} bytes, tree={}",
            c.source().len(),
            c.tree()
                .map(|t| t.name.clone())
                .unwrap_or_else(|| "<none>".into())
        );
    }
    if text.is_empty() {
        c.push_chunk("", true);
    }
    c.resolve_fetches(&mut |tool, _| match tool {
        "trip_data" => Some(openui_lang::Value::from_json(&serde_json::json!({
            "days": ["Day 1"], "lodging": [120], "food": [80], "transit": [22],
            "hotels": {"name": ["Hotel Sakura Inn"], "nightly": [128], "walk": ["6 min"], "breakfast": ["Included"]},
            "itin": [{"day": "Day 1", "title": "Arrive", "detail": "Train in."}]
        }))),
        "ops_metrics" => Some(openui_lang::Value::from_json(&serde_json::json!({
            "minutes": ["14:05"], "latency": [182],
            "serviceNames": ["api-gateway"], "errors": [12], "warnings": [30],
            "incidents": {"title": ["Elevated 5xx"], "service": ["api-gateway"], "errors": [12], "opened": ["2026-12-11"]},
            "services": {"rows": [{"id": "svc-api", "values": ["api-gateway", 6, 182, "2026-12-10"]}]}
        }))),
        _ => None,
    });
    if let Some(path) = &edit_file {
        let patch = std::fs::read_to_string(path).expect("read edit file");
        c.apply_edit(&patch);
        c.resolve_fetches(&mut |_, _| None);
        println!("edit applied: {} bytes now", c.source().len());
    }
    let events: Vec<String> = c.drain_events().iter().map(|e| format!("{e:?}")).collect();
    let summary = serde_json::json!({
        "bytes": c.source().len(),
        "chunks": chunks,
        "overflowed": c.overflowed(),
        "finished": c.finished(),
        "root": c.tree().map(|t| t.name.clone()),
        "problems": c.problems().len(),
        "pending_fetches": c.pending_fetch_count(),
        "events": events,
        "fields": c.collect_field_keys(),
    });
    println!("{}", serde_json::to_string_pretty(&summary).unwrap());
}
