// Triage. The patch connects an earlier retry storm to one order.

pub const ANALYST_PROGRAM: &str = include_str!("desk/triage.oui");
pub const ANALYST_EDIT_PATCH: &str = include_str!("desk/triage-edit.oui");

/// Deterministic host-side answer for the `checkout_metrics` query
/// (stands in for a metrics tool; the replay is keyless).
#[allow(dead_code)]
pub fn analyst_tool(tool: &str, _args: &openui_lang::Value) -> Option<openui_lang::Value> {
    if tool != "checkout_metrics" {
        return None;
    }
    let json = serde_json::json!({
        // One sample per minute, 14:05–14:55 UTC. The six points in
        // the streaming fallback are every tenth sample of this fixture.
        "step": 1,
        "samples": [
            182, 183, 179, 184, 185, 181, 182, 186, 190, 198,
            204, 199, 189, 186, 184, 189, 183, 186, 194, 192,
            197, 196, 190, 188, 186, 190, 191, 194, 207, 221,
            231, 226, 223, 216, 204, 198, 201, 193, 195, 188,
            188, 182, 186, 188, 184, 183, 180, 183, 179, 180, 176
        ],
        "minutes": ["14:05", "14:15", "14:25", "14:35", "14:45", "14:55"],
        "latency": [182, 204, 197, 231, 188, 176],
        "budget": [250, 250, 250, 250, 250, 250],
        "errorRate": [0.4, 0.9, 0.6, 0.5, 0.3, 0.3],
        "services": ["checkout-web", "payments-api"],
        "errors": [41, 12],
        "incidents": {
            "title": ["Checkout p95 elevated near budget", "Payment retry storm"],
            "service": ["checkout-web", "payments-api"],
            "errors": [1240, 386],
            "opened": ["2026-12-12", "2026-12-12"]
        },
        "deploys": {
            "version": ["v2.13.2", "v2.14.0"],
            "service": ["checkout-web", "checkout-web"],
            "at": ["13:58", "14:32"]
        }
    });
    Some(openui_lang::Value::from_json(&json))
}
