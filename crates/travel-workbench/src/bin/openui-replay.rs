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
    let available: Vec<String> = [
        "trip_data",
        "checkout_metrics",
        "contract_review",
        "issue_refund",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let answer = |tool: &str, _args: &openui_lang::Value| -> Option<openui_rune::FetchOutcome> {
        let v = |j: serde_json::Value| {
            Some(openui_rune::FetchOutcome::Value(
                openui_lang::Value::from_json(&j),
            ))
        };
        match tool {
            "trip_data" => v(serde_json::json!({
                "days": ["Day 1"], "lodging": [120], "food": [80], "transit": [22],
                "hotels": {"name": ["Hotel Sakura Inn"], "nightly": [128], "walk": ["6 min"], "breakfast": ["Included"]},
                "itin": [{"day": "Day 1", "title": "Arrive", "detail": "Train in."}]
            })),
            "checkout_metrics" => v(serde_json::json!({
                "minutes": ["14:05"], "latency": [182], "budget": [250],
                "errorRate": [0.4], "services": ["checkout-web"], "errors": [41],
                "incidents": {"title": ["Elevated"], "service": ["checkout-web"], "errors": [12], "opened": ["2026-12-12"]},
                "deploys": {"version": ["v2.14.0"], "service": ["checkout-web"], "at": ["14:32"]}
            })),
            "contract_review" => v(serde_json::json!({
                "rows": [{"id": "f1", "values": ["§4 Liability cap", "high", "Cap at 24 months of fees"]}]
            })),
            "issue_refund" => v(serde_json::json!({
                "receipt": "RF-4821-001", "order": "4821", "amountUsd": 84.5,
                "status": "issued", "rail": "original payment method (simulated)"
            })),
            _ => Some(openui_rune::FetchOutcome::NotFound),
        }
    };
    c.resolve_pending(&available, &mut |fx| match fx {
        openui_lang::runtime::Effect::Fetch { tool, args, .. } => answer(tool, args),
        _ => None,
    });
    if let Some(path) = &edit_file {
        let patch = std::fs::read_to_string(path).expect("read edit file");
        c.apply_edit(&patch);
        c.resolve_pending(&available, &mut |_| {
            Some(openui_rune::FetchOutcome::NotFound)
        });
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
        "reportable_problems": c.reportable_problems().len(),
        "pending_fetches": c.pending_fetch_count(),
        "events": events,
        "fields": c.collect_field_keys(),
    });
    println!("{}", serde_json::to_string_pretty(&summary).unwrap());
}
