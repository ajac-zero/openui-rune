// Headline scene 1 — Analyst: "Why did checkout latency spike?"
// A deterministic, keyless replay: the `checkout_metrics` query is
// answered by the fixed host tool below (standing in for a metrics
// service). The answer is a small investigation — KPI cards, a latency
// chart against the p95 budget, the incident table, and an actionable
// conclusion — plus editable alert thresholds the user controls. The
// incremental edit at the end refines the conclusion without touching
// the user's threshold edits. Plain model-style output only.

/// Main streamed program for the analyst scene.
pub const ANALYST_PROGRAM: &str = r##"
$threshold = [250]
$alertEmail = ""
$sevDefault = "sev2"
$analystSaved = false
metrics = Query("checkout_metrics", {}, {minutes: ["14:05", "14:15", "14:25"], latency: [182, 204, 197], budget: [250, 250, 250], errorRate: [0.4, 0.9, 0.6], services: ["checkout-web", "payments-api"], errors: [41, 12], incidents: {title: ["Checkout p95 above budget"], service: ["checkout-web"], errors: [1240], opened: ["2026-12-12"]}, deploys: {version: ["v2.13.2"], service: ["checkout-web"], at: ["14:02"]}})
root = Stack([headCard, kpiCard, chartCard, incidentCard, conclusionCard, thresholdsCard], "column", "m")
headCard = Card([CardHeader("Why did checkout latency spike?", "Checkout · last 60 minutes · deterministic replay — not a live query"), headTags, headLine])
headTags = TagBlock(["checkout", "60 min window", "p95 budget 250 ms"], "sm")
headLine = TextContent("Diagnosis: p95 latency peaked at 231 ms at 14:35 (still under the 250 ms budget), one window after the 14:32 checkout-web v2.14 deploy — timing consistent with a deploy-related latency regression, not proof of causation. The error-rate peak (0.9% at 14:15) came before that deploy, so it is a separate thread. Confidence: medium — check the v2.14 changes and the 14:15 retry window before acting.", "default")
kpiCard = Card([CardHeader("Key indicators", "From the checkout_metrics query"), peakMetric, errMetric, deployTag])
peakMetric = MetricIndicatorInline("231 ms peak p95", "14:35 peak, budget 250 ms", {direction: "up", sentiment: "negative"})
errMetric = MetricIndicatorWithStrikethrough("0.9% error rate", "payment attempts, peak at 14:15 — before the deploy", "0.4% at 14:05", {direction: "up", sentiment: "negative"})
deployTag = Tag("checkout-web v2.14 deployed 14:32", Icon("rocket"), "sm", "warning")
chartCard = Card([CardHeader("Latency against budget", "p95 by five-minute window; the flat purple line is the 250 ms budget"), trafficTabs])
trafficTabs = Tabs([tabLatency, tabErrors])
tabLatency = TabItem("latency", "p95 latency", [latencyChart])
latencyChart = LineChart(metrics.minutes, [latencySeries, budgetSeries], "smooth", "Time (UTC)", "ms", 145)
latencySeries = Series("p95 latency", metrics.latency)
budgetSeries = Series("Budget 250 ms", metrics.budget)
tabErrors = TabItem("errors", "Errors by service", [errorsChart])
errorsChart = BarChart(metrics.services, [errorsSeries], null, "Service", "failed attempts")
errorsSeries = Series("Failed attempts", metrics.errors)
incidentCard = Card([CardHeader("Incident and deploy trail", "What changed, and when"), incidentsTable, deploysTable])
incidentsTable = Table([incTitleCol, incServiceCol, incErrorsCol, incOpenedCol])
incTitleCol = Col("Incident", metrics.incidents.title)
incServiceCol = Col("Service", metrics.incidents.service)
incErrorsCol = Col("Errors", metrics.incidents.errors, "number")
incOpenedCol = Col("Opened", metrics.incidents.opened, "date")
deploysTable = Table([depVersionCol, depServiceCol, depAtCol])
depVersionCol = Col("Deploy", metrics.deploys.version)
depServiceCol = Col("Service", metrics.deploys.service)
depAtCol = Col("At (UTC)", metrics.deploys.at)
conclusionCard = Card([CardHeader("Conclusion", "What to do next"), conclusionNote])
conclusionNote = Callout("warning", "Two threads, different timings", "Latency: peak 231 ms at 14:35, one window after v2.14 (14:32), recovering by 14:55 — timing fits a deploy effect, so inspect v2.14 first (consider rollback or flag-shedding its synchronous fraud check). Errors: the rate peaked earlier, 0.9% at 14:15, before the deploy — investigate payment retries in that window separately; do not attribute it to v2.14. Neither thread is proven causal from aggregates alone.")
thresholdsCard = Card([CardHeader("Your alert thresholds", "Editable — a model follow-up edit will not erase what you set here"), thresholdsForm, savedCallout])
thresholdsForm = Form("thresholds", saveButtons, [thresholdControl, emailControl, sevControl])
thresholdControl = FormControl("Page when p95 exceeds (ms)", thresholdSlider, "Arrow keys step the value; your setting sticks across the model edit")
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
resetBtn = Button("Reset thresholds", Action([@Reset($threshold, $alertEmail, $sevDefault, $analystSaved)]), "secondary")
savedCallout = Callout("success", "Thresholds saved", "Thanks — the host received your validated threshold settings.", $analystSaved)
"##;

/// Incremental follow-up edit: the conclusion is refined (the deploy
/// plus retry-storm mechanism is now confirmed), but no form statement
/// is resent, so user threshold edits survive untouched.
pub const ANALYST_EDIT_PATCH: &str = r##"
conclusionNote = Callout("warning", "Refined conclusion: latency fits the deploy timing; errors do not", "Refined after review of the windows: v2.14 still best explains the latency shape (rise within one window of 14:32), but the 14:15 error peak predates it, so retries are a separate investigation — pull retry logs for 14:10-14:20 and diff v2.14's fraud-check path. Watch p95 for two windows after any rollback. Caution: aggregate timing only, not proof. Your threshold settings below were not resent by this edit.")
editNote = Callout("info", "Follow-up edit applied", "This refinement arrived as an incremental edit. Your threshold settings were not resent and are untouched.")
root = Stack([headCard, kpiCard, chartCard, incidentCard, conclusionCard, editNote, thresholdsCard], "column", "m")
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
