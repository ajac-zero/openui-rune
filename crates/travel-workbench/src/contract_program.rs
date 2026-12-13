// Act 3 of INC-2048 — Vendor accountability: "Review Northwind
// Payments SLA for breach penalties." The `contract_review` query
// supplies the editable redline table. Layout: a vendor/verdict
// strip on top, then a two-column split — redlines + flagged
// clauses left, verdict + validated sign-off + gallery handoff
// right. The incremental edit self-corrects §7 (medium → low)
// without wiping reviewer edits.

/// Main streamed program for Act 3 (vendor SLA).
pub const CONTRACT_PROGRAM: &str = r##"
$reviewer = ""
$decision = "request-changes"
$attest = {accurate: false}
$contractSigned = false
review = Query("contract_review", {}, {rows: [{id: "f1", values: ["§4 Liability cap", "high", "Cap at 24 months of fees; carve out data-protection breaches"]}, {id: "f2", values: ["§7 Auto-renewal", "medium", "Require 90 days' notice and a termination-for-convenience right"]}, {id: "f3", values: ["§9 Payment retry SLA & data exit", "medium", "Name sub-processors; delete data within 30 days of exit"]}]})
root = Stack([topStrip, mainSplit], "column", "m")
topStrip = Stack([vendorCard, verdictChipCard, flaggedCard], "row", "s")
vendorCard = Card([TextContent("Northwind Payments LLP", "large-heavy"), TextContent("Master Processing SLA", "default")])
verdictChipCard = Card([verdictTag, verdictSub])
flaggedCard = Card([TextContent("3 clauses flagged", "large-heavy"), TextContent("1 high · 2 medium", "default")])
verdictTag = Tag("Request changes", Icon("scale"), "sm", "warning")
verdictSub = TextContent("Verdict · awaiting legal sign-off", "default")
mainSplit = Stack([reviewCol, signoffCol], "row", "m")
reviewCol = Stack([redlinesCard, clausesCard], "column", "s")
signoffCol = Stack([verdictCard, signoffCard], "column", "s")
redlinesCard = Card([CardHeader("Redlines", "Editable — your wording wins"), redlinesTable])
redlinesTable = EditableTable("redlines", [redClauseCol, redSevCol, redTextCol], review.rows)
redClauseCol = {header: "Clause", type: "string"}
redSevCol = {header: "Severity", type: "select", options: [{value: "high", label: "High"}, {value: "medium", label: "Medium"}, {value: "low", label: "Low"}]}
redTextCol = {header: "Proposed redline", type: "string"}
clausesCard = Card([CardHeader("Flagged Clauses", "Severity is the reviewer's call"), clausesAccordion])
clausesAccordion = Accordion([clause1Item, clause2Item, clause3Item])
clause1Item = AccordionItem("liability", "§4 Liability cap — high", [clause1Text, clause1Tag])
clause1Text = TextContent("“Aggregate liability shall not exceed fees paid in the three months preceding the claim.” Three months is thin cover, with no carve-out for data-protection breaches.", "default")
clause1Tag = Tag("high — extend the cap, add carve-outs", Icon("flame"), "sm", "danger")
clause2Item = AccordionItem("renewal", "§7 Auto-renewal — medium", [clause2Text, clause2Tag])
clause2Text = TextContent("“This agreement renews automatically unless notice is given within 30 days of expiry.” The opt-out window is easy to miss; ask for 90 days and termination for convenience.", "default")
clause2Tag = Tag("medium — silent renewal trap", Icon("bell"), "sm", "warning")
clause3Item = AccordionItem("retry", "§9 Payment retry SLA & data exit — medium", [clause3Text, clause3Tag])
clause3Text = TextContent("“Processor may engage sub-processors on general notice; data is returned or deleted as instructed.” No named sub-processors, no retry cap, no deletion deadline — pin all three down.", "default")
clause3Tag = Tag("medium — underspecified exit duties", Icon("database"), "sm", "warning")
verdictCard = Card([CardHeader("Verdict", "Where the review lands"), verdictNote])
verdictNote = Callout("warning", "Request changes before signing", "Blockers: §4 liability cap and §9 retry SLA & data exit. Edit the redlines at left — corrections will not overwrite them.")
signoffCard = Card([CardHeader("Sign off", "Closes INC-2048"), signoffForm, signedCallout, galleryButtons])
signoffForm = Form("signoff", signoffButtons, [nameControl, decisionControl, attestControl])
nameControl = FormControl("Reviewer name", nameInput, "Shown on the review record")
nameInput = Input("reviewer", "e.g. Priya Shah", null, {required: true, minLength: 2}, $reviewer)
decisionControl = FormControl("Decision", decisionSelect)
decisionSelect = Select("decision", [decApprove, decChanges, decReject], "Review outcome", null, $decision, "medium")
decApprove = SelectItem("approve", "Approve as-is")
decChanges = SelectItem("request-changes", "Request changes")
decReject = SelectItem("reject", "Reject")
attestControl = FormControl("Attestation", attestCheck, "Required")
attestCheck = CheckBoxGroup("attest", [attestItem], {required: true}, $attest)
attestItem = CheckBoxItem("I reviewed every clause above", "Including the severity annotations before signing off", "accurate", false)
signoffButtons = Buttons([signoffBtn, resetBtn])
signoffBtn = Button("Sign off & close INC-2048", Action([@Set($contractSigned, true), @ToAssistant("Sign off contract review")]), "primary")
resetBtn = Button("Reset", Action([@Reset($reviewer, $decision, $attest, $contractSigned)]), "secondary")
signedCallout = Callout("success", "Signed off — INC-2048 can close", "Verdict recorded against the Northwind SLA review.", $contractSigned)
galleryButtons = Buttons([galleryBtn])
galleryBtn = Button("Explore 82-component Gallery →", Action([@ToAssistant("Open component gallery")]), "tertiary")
"##;

/// Incremental self-correction: §7 is downgraded from medium to low
/// (the vendor's covering email allows 60 days' notice) and the
/// verdict note is corrected. No redline/sign-off statement is
/// resent, so reviewer edits survive.
pub const CONTRACT_EDIT_PATCH: &str = r##"
clause2Item = AccordionItem("renewal", "§7 Auto-renewal — low (corrected)", [clause2Text, clause2Tag2])
clause2Tag2 = Tag("low — corrected: covering email allows 60 days", Icon("bell"), "sm", "success")
verdictNote = Callout("warning", "Request changes before signing (corrected)", "Correction: §7 auto-renewal is downgraded to low — the vendor's covering email allows 60 days' notice. §4 and §9 remain the signing blockers. Your redlines are untouched.")
root = Stack([topStrip, mainSplit], "column", "m")
"##;

/// Deterministic host-side answer for the `contract_review` query
/// (stands in for a document-review tool; the replay is keyless).
#[allow(dead_code)]
pub fn contract_tool(tool: &str, _args: &openui_lang::Value) -> Option<openui_lang::Value> {
    if tool != "contract_review" {
        return None;
    }
    let json = serde_json::json!({
        "rows": [
            {"id": "f1", "values": ["§4 Liability cap", "high", "Cap at 24 months of fees; carve out data-protection breaches"]},
            {"id": "f2", "values": ["§7 Auto-renewal", "medium", "Require 90 days' notice and a termination-for-convenience right"]},
            {"id": "f3", "values": ["§9 Payment retry SLA & data exit", "medium", "Name sub-processors; delete data within 30 days of exit"]}
        ]
    });
    Some(openui_lang::Value::from_json(&json))
}
