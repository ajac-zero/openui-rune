// Remediation. Only @Run submits a refund; the host replies asynchronously.

pub const REFUND_PROGRAM: &str = include_str!("desk/refund.oui");
pub const REFUND_EDIT_PATCH: &str = include_str!("desk/refund-edit.oui");

/// The simulated `issue_refund` host tool. Returns the fabricated
/// receipt, or a failure when the demo's timeout switch was on.
/// Never touches a network or a real payment system.
#[allow(dead_code)]
pub fn refund_tool(args: &openui_lang::Value) -> Result<openui_lang::Value, String> {
    let simulate = match args {
        openui_lang::Value::Map(m) => match m.get("simulateFailure") {
            Some(openui_lang::Value::Map(inner)) => {
                matches!(inner.get("gateway"), Some(openui_lang::Value::Bool(true)))
            }
            _ => false,
        },
        _ => false,
    };
    if simulate {
        return Err(
            "simulated gateway timeout — no refund was issued (timeout switch is on)".to_string(),
        );
    }
    let json = serde_json::json!({
        "receipt": "RF-4821-001",
        "order": "4821",
        "amountUsd": 84.5,
        "status": "issued",
        "rail": "original payment method"
    });
    Ok(openui_lang::Value::from_json(&json))
}

/// Tool names this scene's host offers (for `tool-not-found` hints).
#[allow(dead_code)]
pub const REFUND_TOOLS: &[&str] = &["issue_refund"];
