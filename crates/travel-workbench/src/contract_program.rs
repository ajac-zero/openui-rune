// Headline scene 2 — Pedantic reviewer: "Review this vendor contract."
// Deterministic, keyless replay. The vendor ("Northwind Analytics
// LLP"), clauses and findings are synthetic and fictional, written
// for this renderer demo. This is NOT legal advice and must not be
// used as such. The `contract_review` query supplies the editable
// redline table; the incremental edit self-corrects one severity
// finding without wiping the reviewer's own redline edits.

/// Main streamed program for the contract-review scene.
pub const CONTRACT_PROGRAM: &str = r##"
$reviewer = ""
$decision = "request-changes"
$attest = {accurate: false}
$contractSigned = false
review = Query("contract_review", {}, {rows: [{id: "f1", values: ["§4 Liability cap", "high", "Cap at 24 months of fees; carve out data-protection breaches"]}, {id: "f2", values: ["§7 Auto-renewal", "medium", "Require 90 days' notice and a termination-for-convenience right"]}, {id: "f3", values: ["§9 Data processing", "medium", "Name sub-processors; delete data within 30 days of exit"]}]})
root = Stack([headCard, clausesCard, redlinesCard, verdictCard, signoffCard], "column", "m")
headCard = Card([CardHeader("Review this vendor contract", "Northwind Analytics LLP — fictional vendor, synthetic clauses"), disclaimerNote, verdictTag])
disclaimerNote = Callout("info", "Synthetic example — not legal advice", "Northwind Analytics LLP, its clauses and these findings are invented for a renderer demo. Do not rely on them for any real contract.")
verdictTag = Tag("Verdict so far: request changes", Icon("scale"), "sm", "warning")
clausesCard = Card([CardHeader("Clauses under review", "Read each clause; severity tags are the reviewer's annotations"), clausesAccordion])
clausesAccordion = Accordion([clause1Item, clause2Item, clause3Item])
clause1Item = AccordionItem("liability", "§4 Liability — severity: high", [clause1Text, clause1Tag])
clause1Text = TextContent("Fictional excerpt: “In no event shall either party's aggregate liability exceed the fees paid in the three months preceding the claim.” Reviewer note: three months is thin cover for a data-processing contract, and there is no carve-out for confidentiality or data-protection breaches.", "default")
clause1Tag = Tag("high — uncapped risk sits elsewhere", Icon("flame"), "sm", "danger")
clause2Item = AccordionItem("renewal", "§7 Renewal and termination — severity: medium", [clause2Text, clause2Tag])
clause2Text = TextContent("Fictional excerpt: “This agreement renews automatically for successive one-year terms unless notice is given within 30 days of expiry.” Reviewer note: the opt-out window is easy to miss; 90 days and a termination-for-convenience right are customary asks.", "default")
clause2Tag = Tag("medium — silent renewal trap", Icon("bell"), "sm", "warning")
clause3Item = AccordionItem("data", "§9 Data processing — severity: medium", [clause3Text, clause3Tag])
clause3Text = TextContent("Fictional excerpt: “Processor may engage sub-processors on general notice. On termination, Processor will return or delete personal data as instructed.” Reviewer note: no named sub-processor list, no deletion deadline, no return format — all three should be pinned down before signing.", "default")
clause3Tag = Tag("medium — underspecified exit duties", Icon("database"), "sm", "warning")
redlinesCard = Card([CardHeader("Redline table", "Editable — your wording wins over the model-edited rows"), redlinesTable])
redlinesTable = EditableTable("redlines", [redClauseCol, redSevCol, redTextCol], review.rows)
redClauseCol = {header: "Clause", type: "string"}
redSevCol = {header: "Severity", type: "select", options: [{value: "high", label: "High"}, {value: "medium", label: "Medium"}, {value: "low", label: "Low"}]}
redTextCol = {header: "Proposed redline", type: "string"}
verdictCard = Card([CardHeader("Reviewer verdict", "Where the review lands"), verdictNote])
verdictNote = Callout("warning", "Request changes before signing", "Three findings need vendor responses: the §4 liability cap, the §7 silent-renewal window, and §9's underspecified data-exit duties. The redlines below are yours to edit — a follow-up correction will not overwrite them.")
signoffCard = Card([CardHeader("Sign off the review", "Validated form — your name and decision are required"), signoffForm, signedCallout])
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
signoffBtn = Button("Sign off review", Action([@Set($contractSigned, true), @ToAssistant("Sign off contract review")]), "primary")
resetBtn = Button("Reset sign-off", Action([@Reset($reviewer, $decision, $attest, $contractSigned)]), "secondary")
signedCallout = Callout("success", "Review signed off", "Thanks — the host received your validated sign-off.", $contractSigned)
"##;

/// Incremental self-correction: the §7 finding is downgraded from
/// medium to low (the vendor's covering email does give 60 days'
/// notice — still worth flagging, not a blocker) and the verdict
/// note is corrected. No redline/sign-off statement is resent, so
/// reviewer edits to the table and form survive.
pub const CONTRACT_EDIT_PATCH: &str = r##"
clause2Item = AccordionItem("renewal", "§7 Renewal and termination — severity: low (corrected)", [clause2Text, clause2Tag2])
clause2Tag2 = Tag("low — corrected: covering email allows 60 days", Icon("bell"), "sm", "success")
verdictNote = Callout("warning", "Request changes before signing (corrected)", "Correction applied: §7 auto-renewal is downgraded to low — the vendor's covering email allows 60 days' notice, so it is worth flagging but not a blocker. The §4 liability cap and §9 data-exit duties remain the signing blockers. Your redline edits and sign-off details were not resent by this edit.")
editNote = Callout("info", "Reviewer correction applied", "This self-correction arrived as an incremental edit — statements you did not change were not resent, and your redline edits are untouched.")
root = Stack([headCard, clausesCard, redlinesCard, verdictCard, editNote, signoffCard], "column", "m")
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
            {"id": "f3", "values": ["§9 Data processing", "medium", "Name sub-processors; delete data within 30 days of exit"]}
        ]
    });
    Some(openui_lang::Value::from_json(&json))
}
