// Headline scene 3 — Operator: "Refund order #4821."
// Deterministic, keyless replay of a *simulated* operator action.
// The refund runs only through the Approve button's `@Run(refund)`
// (spec §6.2: mutations never run on load). The host completes the
// mutation fetch after a short delay, so `loading` visibly renders;
// the simulated-failure switch lets the reviewer drive the
// failure → retry path. No real refund, no external network action:
// the host tool below only fabricates a receipt locally, and only
// when the user presses Approve.

/// Main streamed program for the refund scene.
pub const REFUND_PROGRAM: &str = r##"
$simulateFailure = {gateway: false}
$reason = "duplicate-charge"
refund = Mutation("issue_refund", {order: "4821", amountUsd: 84.5, simulateFailure: $simulateFailure})
root = Stack([headCard, orderCard, actionCard], "column", "m")
headCard = Card([CardHeader("Refund order #4821", "Operator console · simulated action — no real money moves"), headLine, simTag])
headLine = TextContent("A customer was charged twice for order #4821 (USD 84.50). Approving below runs the simulated refund — nothing happens until you press the button, and the result lands here when the (simulated) gateway answers.", "default")
simTag = Tag("simulation — local only", Icon("activity"), "sm", "warning")
orderCard = Card([CardHeader("Order #4821", "Why this refund is due"), orderTable])
orderTable = Table([ordItemCol, ordDetailCol])
ordItemCol = Col("Item", ["Order total", "Duplicate charge", "Refund due"])
ordDetailCol = Col("Detail", ["USD 84.50", "USD 84.50 charged twice on 2026-12-11", "USD 84.50 to the original payment method"])
actionCard = Card([CardHeader("Approve the refund", "Your press runs the mutation; failure stops the confirmation and can be retried"), statusLine, simControl, reasonControl, approveButtons, loadingNote, successNote, errorNote, retryHint])
statusLine = TextContent("Refund status: " + refund.status, "large-heavy")
simControl = FormControl("Simulate gateway failure (demo switch)", simSwitches, "On: the next approval fails — turn it off and press Approve again to retry")
simSwitches = SwitchGroup("simulateFailure", [simItem], null, $simulateFailure)
simItem = SwitchItem("Simulate failure", "Payment gateway times out on the next attempt", "gateway", false)
reasonControl = FormControl("Refund reason", reasonSelect)
reasonSelect = Select("reason", [rsnDup, rsnCancel, rsnOther], "Why is this being refunded?", null, $reason, "medium")
rsnDup = SelectItem("duplicate-charge", "Duplicate charge")
rsnCancel = SelectItem("customer-cancelled", "Customer cancelled")
rsnOther = SelectItem("other", "Other — see case notes")
approveButtons = Buttons([approveBtn])
approveBtn = Button("Approve refund", Action([@Run(refund), @ToAssistant("Refund approved for order #4821")]), "primary")
loadingNote = Callout("info", "Processing refund…", "The simulated payment gateway is being asked to refund USD 84.50 for order #4821. This takes a moment — the confirmation appears here when it answers.", refund.status == "loading")
successNote = Callout("success", "Refund issued (simulated)", "Receipt RF-4821-001: USD 84.50 back to the original payment method. No real money moved — this approval ran entirely in the local simulation.", refund.status == "success")
errorNote = Callout("error", "Refund failed before completion", "The simulated gateway did not confirm, so no refund was issued and no confirmation was sent. Last error: " + refund.error + " Turn off the simulation switch and press Approve refund to retry.", refund.status == "error")
retryHint = TextContent("You can press Approve refund again — a failed mutation can be re-run; a second press while one is already processing is ignored.", "default")
"##;

/// Incremental edit for the refund scene: a case-note line is added
/// after the (simulated) outcome. It deliberately does not touch the
/// mutation, the reason select, or the simulation switch.
pub const REFUND_EDIT_PATCH: &str = r##"
caseNote = Callout("info", "Case note added by follow-up edit", "Support confirmed the duplicate charge on the statement. This note arrived as an incremental edit; your reason and simulation settings were not resent.")
root = Stack([headCard, orderCard, caseNote, actionCard], "column", "m")
"##;

/// The simulated `issue_refund` host tool. Returns the fabricated
/// receipt, or a failure when the demo's simulation switch was on.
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
            "simulated gateway timeout — no refund was issued (demo switch is on)".to_string(),
        );
    }
    let json = serde_json::json!({
        "receipt": "RF-4821-001",
        "order": "4821",
        "amountUsd": 84.5,
        "status": "issued",
        "rail": "original payment method (simulated)"
    });
    Ok(openui_lang::Value::from_json(&json))
}

/// Tool names this scene's host offers (for `tool-not-found` hints).
#[allow(dead_code)]
pub const REFUND_TOOLS: &[&str] = &["issue_refund"];
