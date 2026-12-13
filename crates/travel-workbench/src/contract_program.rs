// Review. A correction updates the evidence, not the reviewer’s draft.

pub const CONTRACT_PROGRAM: &str = include_str!("desk/contract.oui");
pub const CONTRACT_EDIT_PATCH: &str = include_str!("desk/contract-edit.oui");

/// Deterministic host-side answer for the `contract_review` query
/// (stands in for a document-review tool; the replay is keyless).
#[allow(dead_code)]
pub fn contract_tool(tool: &str, _args: &openui_lang::Value) -> Option<openui_lang::Value> {
    if tool != "contract_review" {
        return None;
    }
    let json = serde_json::json!({
        "rows": [
            {"id": "f1", "values": ["§4 Liability cap", "high", "24 months of fees; exclude data breaches"]},
            {"id": "f2", "values": ["§7 Auto-renewal", "medium", "Require 90 days’ notice"]},
            {"id": "f3", "values": ["§9 Retry & exit", "medium", "Cap retries at one; delete data in 30 days"]}
        ]
    });
    Some(openui_lang::Value::from_json(&json))
}
