// The second demo scene's OpenUI Lang program: a production service
// health dashboard, streamed through exactly the same runtime and
// renderer paths as the travel plan (replay clock, SSE transport,
// incremental edits). Plain model-style output only — no hand-built
// dashboard. The `ops_metrics` query is answered by the deterministic
// host tool below (and a smaller inline default keeps the pre-answer
// frames coherent, mirroring the travel program).

/// Main streamed program for the ops scene (chunked by the replay
/// clock in the app, selected with the header scene toggle, the
/// `1`/`2` keys, or `--program ops`).
pub const OPS_PROGRAM: &str = r##"
$owner = "sre-oncall"
$severity = "sev2"
$threshold = [250]
$windowStart = "2026-12-12"
$notify = {pager: true, chat: false}
$channels = {email: true, sms: false}
$opsSaved = false
ops = Query("ops_metrics", {}, {minutes: ["14:05", "14:15", "14:25"], latency: [182, 204, 197], serviceNames: ["api-gateway", "checkout"], errors: [12, 3], warnings: [30, 18], incidents: {title: ["Elevated 5xx on gateway"], service: ["api-gateway"], errors: [12], opened: ["2026-12-11"]}, services: {rows: [{id: "svc-api", values: ["api-gateway", 6, 182, "2026-12-10"]}, {id: "svc-checkout", values: ["checkout", 4, 164, "2026-12-09"]}]}})
root = Stack([headCard, metricsCard, trafficCard, incidentsCard, servicesCard, alertsCard], "column", "m")
headCard = Card([CardHeader("Production API · service health", "All regions · last 60 minutes"), headTags, errTag, euTag, oncallLine])
headTags = TagBlock(["all regions", "60 min window"], "sm")
euTag = Tag("eu-west nominal", Icon("check"), "sm", "success")
errTag = Tag("5xx elevated", Icon("flame"), "sm", "warning")
oncallLine = IconText(Icon("activity"), "muted", "sm", "On-call: sre-primary", "Acknowledgement target 5 minutes", false)
metricsCard = Card([CardHeader("Key indicators", "Host metrics, 30-day window"), availMetric, latencyMetric])
availMetric = MetricIndicatorInline("99.95%", "30-day availability", {direction: "up"})
latencyMetric = MetricIndicatorWithStrikethrough("182ms", "p95 latency across services", "210ms", {direction: "down"})
trafficCard = Card([CardHeader("Traffic and errors", "From the ops_metrics query"), trafficTabs])
trafficTabs = Tabs([tabLatency, tabErrors])
tabLatency = TabItem("latency", "p95 latency", [latencyChart])
latencyChart = LineChart(ops.minutes, [latencySeries], "smooth", "Time (UTC)", "ms", 160)
latencySeries = Series("p95 latency", ops.latency)
tabErrors = TabItem("errors", "Errors by service", [errorsChart])
errorsChart = BarChart(ops.serviceNames, [errorsSeries, warningsSeries], null, "Service", "count")
errorsSeries = Series("Errors (5xx)", ops.errors)
warningsSeries = Series("Warnings", ops.warnings)
incidentsCard = Card([CardHeader("Open incidents", "Typed table: grouped numbers, ISO dates"), incidentsTable])
incidentsTable = Table([incTitleCol, incServiceCol, incErrorsCol, incOpenedCol])
incTitleCol = Col("Incident", ops.incidents.title)
incServiceCol = Col("Service", ops.incidents.service)
incErrorsCol = Col("Errors", ops.incidents.errors, "number")
incOpenedCol = Col("Opened", ops.incidents.opened, "date")
servicesCard = Card([CardHeader("Service fleet", "Editable table — replicas, latency and deploy dates write back to state"), servicesTable, runbook])
servicesTable = EditableTable("services", [svcNameCol, svcReplicasCol, svcLatencyCol, svcDeployCol], ops.services.rows)
svcNameCol = {header: "Service", type: "string"}
svcReplicasCol = {header: "Replicas", type: "number"}
svcLatencyCol = {header: "p95 latency (ms)", type: "number"}
svcDeployCol = {header: "Last deploy", type: "date"}
runbook = Accordion([runbookItem])
runbookItem = AccordionItem("latency-spike", "Runbook: latency spike", [TextContent("Check the gateway error tab first, then compare deploys in the fleet table. Bad deploy dates block saving until corrected.", "default")])
alertsCard = Card([CardHeader("Alert preferences", "Validated form — a model re-send will not erase what you type"), alertsForm, opsSavedCallout])
alertsForm = Form("alerts", opsSaveButtons, [ownerControl, severityControl, thresholdControl, windowControl, notifyControl, channelsControl])
ownerControl = FormControl("On-call owner", ownerInput, "Pager rotation name")
ownerInput = Input("owner", "sre-oncall", null, {required: true, minLength: 2}, $owner)
severityControl = FormControl("Default severity", severitySelect)
severitySelect = Select("severity", [sev1Item, sev2Item, sev3Item], "Page severity", null, $severity, "medium")
sev1Item = SelectItem("sev1", "SEV1 — stop the line")
sev2Item = SelectItem("sev2", "SEV2 — page now")
sev3Item = SelectItem("sev3", "SEV3 — ticket")
thresholdControl = FormControl("Latency page threshold (ms)", thresholdSlider, "Arrow keys step the value; your setting sticks across the model edit")
thresholdSlider = Slider("threshold", "discrete", 100, 1000, 10, [250], "Latency threshold", null, $threshold)
windowControl = FormControl("Report window starts", windowPicker, "Calendar field with keyboard navigation")
windowPicker = DatePicker("windowStart", null, null, $windowStart)
notifyControl = FormControl("Notify via", notifySwitches)
notifySwitches = SwitchGroup("notify", [swPager, swChat], "lg", $notify)
swPager = SwitchItem("Pager", "Wake the primary on-call", "pager", true)
swChat = SwitchItem("Chat", "Post to #ops-alerts", "chat", false)
channelsControl = FormControl("Escalation channels", channelsCheck, "Pick at least one")
channelsCheck = CheckBoxGroup("channels", [chEmail, chSms], {required: true}, $channels)
chEmail = CheckBoxItem("Email", "Summary every 15 minutes", "email", true)
chSms = CheckBoxItem("SMS", "Only for SEV1", "sms", false)
opsSaveButtons = Buttons([opsSaveBtn, opsResetBtn])
opsSaveBtn = Button("Save alerts", Action([@Set($opsSaved, true), @ToAssistant("Save alert preferences")]), "primary")
opsResetBtn = Button("Reset form", Action([@Reset($owner, $severity, $threshold, $windowStart, $notify, $channels, $opsSaved)]), "secondary")
opsSavedCallout = Callout("success", "Alert preferences saved", "Thanks — the host received your validated alert preferences.", $opsSaved)
"##;

/// Incremental model-style edit applied after the ops stream
/// completes (changed statements only, merged by the runtime).
pub const OPS_EDIT_PATCH: &str = r##"
headCard = Card([CardHeader("Production API · service health · updated", "All regions · last 60 minutes"), headTags, oncallLine])
editNote = Callout("warning", "Model edit applied", "Window guidance changed upstream — the alert form values you edited are untouched.")
root = Stack([headCard, editNote, metricsCard, trafficCard, incidentsCard, servicesCard, alertsCard], "column", "m")
"##;

/// Deterministic host-side answer for the `ops_metrics` query
/// (stands in for a real metrics tool; the replay is keyless).
#[allow(dead_code)]
pub fn ops_tool(tool: &str, _args: &openui_lang::Value) -> Option<openui_lang::Value> {
    if tool != "ops_metrics" {
        return None;
    }
    let json = serde_json::json!({
        "minutes": ["14:05", "14:15", "14:25", "14:35", "14:45", "14:55"],
        "latency": [182, 204, 197, 231, 188, 176],
        "serviceNames": ["api-gateway", "checkout", "search", "billing"],
        "errors": [12, 3, 8, 1],
        "warnings": [30, 18, 22, 9],
        "incidents": {
            "title": ["Elevated 5xx on gateway", "Search p95 above SLO", "Billing webhook retries"],
            "service": ["api-gateway", "search", "billing"],
            "errors": [1240, 386, 57],
            "opened": ["2026-12-11", "2026-12-12", "2026-12-12"]
        },
        "services": {
            "rows": [
                {"id": "svc-api", "values": ["api-gateway", 6, 182, "2026-12-10"]},
                {"id": "svc-checkout", "values": ["checkout", 4, 164, "2026-12-09"]},
                {"id": "svc-search", "values": ["search", 3, 231, "2026-12-12"]},
                {"id": "svc-billing", "values": ["billing", 2, 141, "2026-12-08"]}
            ]
        }
    });
    Some(openui_lang::Value::from_json(&json))
}
