// Act 1 of INC-2048 — Triage latency: "Why did checkout latency
// spike at 14:32?" The `checkout_metrics` query is answered by the
// fixed host tool below. Layout: a KPI strip on top, then a
// two-column split — evidence (tabs) left, diagnosis + editable
// alert thresholds + the Act 2 handoff right. Statements stream
// KPI strip, then evidence, then the action panel (left-to-right),
// and the action panel is editable while the stream still arrives. The
// incremental edit refines the diagnosis (confirming the retry
// storm double-charged order #4821) without touching user edits.

/// Main streamed program for Act 1 (triage).
pub const ANALYST_PROGRAM: &str = r##"
$threshold = [250]
$alertEmail = ""
$sevDefault = "sev2"
$analystSaved = false
metrics = Query("checkout_metrics", {}, {minutes: ["14:05", "14:15", "14:25"], latency: [182, 204, 197], budget: [250, 250, 250], errorRate: [0.4, 0.9, 0.6], services: ["checkout-web", "payments-api"], errors: [41, 12], incidents: {title: ["Checkout p95 above budget"], service: ["checkout-web"], errors: [1240], opened: ["2026-12-12"]}, deploys: {version: ["v2.13.2"], service: ["checkout-web"], at: ["14:02"]}})
root = Stack([kpiStrip, mainSplit], "column", "m")
kpiStrip = Stack([kpi1, kpi2, kpi3], "row", "s")
kpi1 = Card([peakMetric])
kpi2 = Card([errMetric])
kpi3 = Card([deployTag, deploySub])
peakMetric = MetricIndicatorInline("231 ms peak p95", "14:35 peak · 250 ms budget", {direction: "up", sentiment: "negative"})
errMetric = MetricIndicatorWithStrikethrough("0.9% error rate", "41 failed attempts at 14:15", "0.4% at 14:05", {direction: "up", sentiment: "negative"})
deployTag = Tag("v2.14 deploy @ 14:32", Icon("rocket"), "sm", "warning")
deploySub = TextContent("checkout-web · fraud-check path", "default")
mainSplit = Stack([evidenceCol, actionCol], "row", "m")
evidenceCol = Stack([evidenceCard], "column", "s")
evidenceCard = Card([CardHeader("Evidence", "checkout_metrics · last 60 minutes"), trafficTabs])
trafficTabs = Tabs([tabLatency, tabErrors, tabTrail])
tabLatency = TabItem("latency", "p95 Latency", [latencyChart])
latencyChart = LineChart(metrics.minutes, [latencySeries, budgetSeries], "smooth", "Time (UTC)", "ms", 145)
latencySeries = Series("p95 latency", metrics.latency)
budgetSeries = Series("Budget 250 ms", metrics.budget)
tabErrors = TabItem("errors", "Errors by Service", [errorsChart])
errorsChart = BarChart(metrics.services, [errorsSeries], null, "Service", "failed attempts")
errorsSeries = Series("Failed attempts", metrics.errors)
tabTrail = TabItem("trail", "Deploy & Incident Trail", [incidentsTable, deploysTable])
incidentsTable = Table([incTitleCol, incServiceCol, incErrorsCol, incOpenedCol])
incTitleCol = Col("Incident", metrics.incidents.title)
incServiceCol = Col("Service", metrics.incidents.service)
incErrorsCol = Col("Errors", metrics.incidents.errors, "number")
incOpenedCol = Col("Opened", metrics.incidents.opened, "date")
deploysTable = Table([depVersionCol, depServiceCol, depAtCol])
depVersionCol = Col("Deploy", metrics.deploys.version)
depServiceCol = Col("Service", metrics.deploys.service)
depAtCol = Col("At (UTC)", metrics.deploys.at)
actionCol = Stack([actionCard], "column", "s")
actionCard = Card([CardHeader("Why did checkout latency spike?", "Diagnosis · INC-2048"), diagnosisNote, thresholdsForm, savedCallout, handoffButtons])
diagnosisNote = Callout("warning", "Likely deploy-related, errors a separate thread", "p95 rose one window after the 14:32 v2.14 deploy (peak 231 ms, under budget). The 14:15 error peak came first — investigate Northwind retries separately.")
thresholdsForm = Form("thresholds", saveButtons, [thresholdControl, emailControl, sevControl])
thresholdControl = FormControl("Page when p95 exceeds (ms)", thresholdSlider, "Arrow keys step the value")
thresholdSlider = Slider("threshold", "discrete", 100, 800, 10, [250], "Latency page threshold", null, $threshold)
emailControl = FormControl("Alert email", emailInput, "Validated on save")
emailInput = Input("alertEmail", "oncall@example.com", "email", {required: true, email: true}, $alertEmail)
sevControl = FormControl("Default severity", sevSelect)
sevSelect = Select("sevDefault", [sev1Item, sev2Item, sev3Item], "Page severity", null, $sevDefault, "medium")
sev1Item = SelectItem("sev1", "SEV1 — stop the line")
sev2Item = SelectItem("sev2", "SEV2 — page now")
sev3Item = SelectItem("sev3", "SEV3 — ticket")
saveButtons = Buttons([saveBtn, resetBtn])
saveBtn = Button("Save thresholds", Action([@Set($analystSaved, true), @ToAssistant("Save checkout alert thresholds")]), "primary")
resetBtn = Button("Reset", Action([@Reset($threshold, $alertEmail, $sevDefault, $analystSaved)]), "secondary")
savedCallout = Callout("success", "Thresholds saved", "Alert routing updated for the on-call.", $analystSaved)
handoffButtons = Buttons([handoffBtn])
handoffBtn = Button("Inspect impacted order #4821 →", Action([@ToAssistant("Inspect impacted order #4821")]), "tertiary")
"##;

/// Incremental follow-up edit: the diagnosis is refined — the 14:15
/// Northwind retry storm is confirmed as the error thread and it
/// double-charged order #4821 (the Act 2 handoff). No form statement
/// is resent, so user threshold edits survive untouched.
pub const ANALYST_EDIT_PATCH: &str = r##"
diagnosisNote = Callout("warning", "Refined conclusion: deploy drove latency; retries double-charged #4821", "Confirmed: v2.14 fits the latency rise. The 14:15 Northwind retry storm is the separate error thread — and it double-charged order #4821 ($84.50). Next: refund #4821, then review the Northwind SLA.")
root = Stack([kpiStrip, mainSplit], "column", "m")
"##;

/// Deterministic host-side answer for the `checkout_metrics` query
/// (stands in for a metrics tool; the replay is keyless).
#[allow(dead_code)]
pub fn analyst_tool(tool: &str, _args: &openui_lang::Value) -> Option<openui_lang::Value> {
    if tool != "checkout_metrics" {
        return None;
    }
    let json = serde_json::json!({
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
