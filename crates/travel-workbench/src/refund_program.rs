// Act 2 of INC-2048 — Customer remediation: "Refund order #4821
// from the 14:15 retry storm." The refund runs only through the
// Approve button's `@Run(refund)` (mutations never run on load).
// The host completes the mutation after a short delay so `loading`
// visibly renders; the gateway-timeout switch drives the
// failure → retry path. Layout: KPI strip on top, then a
// two-column split — order breakdown left, operator mutation
// panel right — with the Act 3 SLA handoff below the outcome.

/// Main streamed program for Act 2 (refund).
pub const REFUND_PROGRAM: &str = r##"
$simulateFailure = {gateway: false}
$reason = "duplicate-charge"
refund = Mutation("issue_refund", {order: "4821", amountUsd: 84.5, simulateFailure: $simulateFailure})
root = Stack([kpiStrip, mainSplit], "column", "m")
kpiStrip = Stack([kpi1, kpi2, kpi3], "row", "s")
kpi1 = Card([TextContent("$84.50 duplicate charge", "large-heavy"), TextContent("Order #4821 · charged twice", "default")])
kpi2 = Card([TextContent("Northwind · 14:15 retry", "large-heavy"), TextContent("Retry storm double-charge", "default")])
kpi3 = Card([statusLine, statusSub])
statusLine = TextContent("Status: " + refund.status, "large-heavy")
statusSub = TextContent("Live mutation state", "default")
mainSplit = Stack([orderCol, operatorCol], "row", "m")
orderCol = Stack([orderCard], "column", "s")
operatorCol = Stack([actionCard], "column", "s")
orderCard = Card([CardHeader("Order #4821", "Why this refund is due"), orderTable])
orderTable = Table([ordItemCol, ordDetailCol])
ordItemCol = Col("Item", ["Order total", "Duplicate charge", "Refund due"])
ordDetailCol = Col("Detail", ["$84.50", "$84.50 · Northwind · 14:15 retry", "$84.50 to the original payment method"])
actionCard = Card([CardHeader("Refund operator", "Approve to run the refund mutation"), simControl, reasonControl, approveButtons, loadingNote, successNote, errorNote, handoffButtons])
simControl = FormControl("Simulate gateway timeout", simSwitches, "On: the next approval fails — turn it off and approve again to retry")
simSwitches = SwitchGroup("simulateFailure", [simItem], null, $simulateFailure)
simItem = SwitchItem("Simulate gateway timeout", "Payment gateway times out on the next attempt", "gateway", false)
reasonControl = FormControl("Refund reason", reasonSelect)
reasonSelect = Select("reason", [rsnDup, rsnCancel, rsnOther], "Why is this being refunded?", null, $reason, "medium")
rsnDup = SelectItem("duplicate-charge", "Duplicate charge")
rsnCancel = SelectItem("customer-cancelled", "Customer cancelled")
rsnOther = SelectItem("other", "Other — see case notes")
approveButtons = Buttons([approveBtn])
approveBtn = Button("Approve $84.50 refund", Action([@Run(refund), @ToAssistant("Refund approved for order #4821")]), "primary")
loadingNote = Callout("info", "Processing refund…", "Asking the gateway to refund $84.50 for order #4821.", refund.status == "loading")
successNote = Callout("success", "Refund issued", "Receipt RF-4821-001 · $84.50 back to the original payment method.", refund.status == "success")
errorNote = Callout("error", "Refund failed — no refund was issued", "Last error: " + refund.error + " Turn off the timeout switch and approve again to retry.", refund.status == "error")
handoffButtons = Buttons([handoffBtn])
handoffBtn = Button("Review Northwind SLA penalty →", Action([@ToAssistant("Review Northwind Payments SLA")]), "tertiary")
"##;

/// Incremental edit for Act 2: a case note confirming the statement
/// match lands in the left column. It deliberately does not touch
/// the mutation, the reason select, or the simulation switch.
pub const REFUND_EDIT_PATCH: &str = r##"
caseNote = Callout("info", "Case note: statement match confirmed", "Support confirmed the duplicate $84.50 charge on the statement — refund due in full to the original payment method.")
orderCol = Stack([orderCard, caseNote], "column", "s")
root = Stack([kpiStrip, mainSplit], "column", "m")
"##;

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
