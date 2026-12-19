//! Snapshot and demo scene setup helpers for headless captures and tests.

use crate::network::connect;
use crate::{DemoScene, Phase, State, program, push_up_to, resolve, restart};

pub(crate) fn scene_idle(s: &mut State) {
    restart(s);
    s.phase = Phase::Idle;
}

pub(crate) fn scene_streaming(s: &mut State) {
    s.scene = DemoScene::Travel;
    restart(s);
    push_up_to(s, program::PROGRAM.len() * 55 / 100);
    s.phase = Phase::Held;
}

pub(crate) fn scene_complete(s: &mut State) {
    s.scene = DemoScene::Travel;
    restart(s);
    push_up_to(s, program::PROGRAM.len());
    s.phase = Phase::Done;
}

pub(crate) fn scene_edited(s: &mut State) {
    scene_complete(s);
    s.ui.controller.apply_edit(program::EDIT_PATCH);
    s.ui.sync_edits();
}

/// Evidence scenes for a headline program (`--program analyst` is
/// the windowed equivalent; these exist for headless captures).
/// `ops-*` capture names remain as aliases of the analyst scenes.
pub(crate) fn scene_analyst_streaming(s: &mut State) {
    s.scene = DemoScene::Analyst;
    restart(s);
    push_up_to(s, s.source().len() * 55 / 100);
    s.phase = Phase::Held;
}

pub(crate) fn scene_analyst_complete(s: &mut State) {
    s.scene = DemoScene::Analyst;
    restart(s);
    push_up_to(s, s.source().len());
    s.phase = Phase::Done;
}

/// Capture-only: Act 1 with its follow-up applied and the Source
/// inspector open (Desk counterpart of `studio-source`).
pub(crate) fn scene_analyst_source(s: &mut State) {
    scene_analyst_edited(s);
    s.source_open = true;
}

pub(crate) fn scene_analyst_edited(s: &mut State) {
    scene_analyst_complete(s);
    s.ui.controller.apply_edit(s.edit_patch());
    s.ui.sync_edits();
    s.edit_applied = true;
}

pub(crate) fn scene_contract_streaming(s: &mut State) {
    s.scene = DemoScene::Contract;
    restart(s);
    push_up_to(s, s.source().len() * 55 / 100);
    s.phase = Phase::Held;
}

pub(crate) fn scene_contract_complete(s: &mut State) {
    s.scene = DemoScene::Contract;
    restart(s);
    push_up_to(s, s.source().len());
    s.phase = Phase::Done;
}

pub(crate) fn scene_contract_edited(s: &mut State) {
    scene_contract_complete(s);
    s.ui.controller.apply_edit(s.edit_patch());
    s.ui.sync_edits();
    s.edit_applied = true;
}

pub(crate) fn scene_refund_streaming(s: &mut State) {
    s.scene = DemoScene::Refund;
    restart(s);
    push_up_to(s, s.source().len() * 55 / 100);
    s.phase = Phase::Held;
}

pub(crate) fn scene_refund_complete(s: &mut State) {
    s.scene = DemoScene::Refund;
    restart(s);
    push_up_to(s, s.source().len());
    s.phase = Phase::Done;
}

pub(crate) fn scene_refund_edited(s: &mut State) {
    scene_refund_complete(s);
    s.ui.controller.apply_edit(s.edit_patch());
    s.ui.sync_edits();
    s.edit_applied = true;
}

/// Capture-only: the Incident Desk with all three acts genuinely
/// completed, showing the closing case summary. The snapshots use
/// the same values the three-act story captures at each validated
/// action (see tests::clarity); this scene exists so the summary
/// layout can be eyeballed like the other evidence scenes.
pub(crate) fn scene_case_closed(s: &mut State) {
    s.scene = DemoScene::Contract;
    restart(s);
    push_up_to(s, s.source().len());
    s.phase = Phase::Done;
    s.ui.controller
        .write("$reviewer", openui_lang::Value::Str("Morgan Lee".into()));
    s.ui.controller
        .write("$decision", openui_lang::Value::Str("approve".into()));
    let mut attest = openui_lang::Map::new();
    attest.insert("accurate".to_string(), openui_lang::Value::Bool(true));
    s.ui.controller
        .write("$attest", openui_lang::Value::Map(attest));
    s.ui.controller
        .write("$contractSigned", openui_lang::Value::Bool(true));
    s.ui.sync_edits();
    s.act1_done = true;
    s.case_threshold_ms = Some(220.0);
    s.act2_done = true;
    s.case_receipt = Some("RF-4821-001".into());
    s.act3_done = true;
    s.case_reviewer = Some("Morgan Lee".into());
    s.case_decision = Some("approve".into());
}

/// Evidence scenes for the gallery program (capture-only, like ops).
pub(crate) fn scene_gallery_streaming(s: &mut State) {
    s.scene = DemoScene::Gallery;
    restart(s);
    push_up_to(s, s.source().len() * 55 / 100);
    s.phase = Phase::Held;
}

pub(crate) fn scene_gallery_complete(s: &mut State) {
    s.scene = DemoScene::Gallery;
    restart(s);
    push_up_to(s, s.source().len());
    s.phase = Phase::Done;
}

pub(crate) fn scene_gallery_edited(s: &mut State) {
    scene_gallery_complete(s);
    s.ui.controller.apply_edit(s.edit_patch());
    s.ui.sync_edits();
    s.edit_applied = true;
}

/// Evidence scene: connect to the fixture endpoint (set by --url /
/// OPENUI_STREAM_URL in init) so captures can show the real
/// network-complete state. Capture with --frames so the stream runs.
pub(crate) fn scene_network(s: &mut State) {
    restart(s);
    connect(s);
}

/// Capture-only: Steps dots and Carousel dots/arrows at reading
/// size, so badge-number centering can be eyeballed.
pub(crate) fn scene_badges(s: &mut State) {
    s.scene = DemoScene::Gallery;
    restart(s);
    s.phase = Phase::Done;
    let prog = r#"
root = Stack([stepsCard, carCard], "column", "m")
stepsCard = Card([CardHeader("Steps", "Numbered circles"), tourSteps])
tourSteps = Steps([stepPick, stepSave])
stepPick = StepsItem("Pick", "Choose something")
stepSave = StepsItem("Save", "Confirm the choice")
carCard = Card([CardHeader("Carousel", "Arrows and numbered dots"), tourCarousel])
tourCarousel = Carousel([[carPage1], [carPage2], [carPage3]])
carPage1 = TextContent("Carousel page one", "default")
carPage2 = TextContent("Carousel page two", "default")
carPage3 = TextContent("Carousel page three", "default")
"#;
    s.ui.controller.set_source(prog, true);
    s.ui.sync_edits();
    resolve(s);
}

/// Capture-only: an EditableTable whose string column holds long
/// prose, so multiline cell layout can be eyeballed (top-aligned
/// wrapping with balanced vertical padding, no clipped last line).
pub(crate) fn scene_table_prose(s: &mut State) {
    s.scene = DemoScene::Gallery;
    restart(s);
    s.phase = Phase::Done;
    let prog = r#"
root = Stack([et])
et = EditableTable("rows", [{header: "City", type: "string"}, {header: "Notes", type: "string"}, {header: "Nights", type: "number"}, {header: "Day", type: "date"}, {header: "Tier", type: "select", options: [{value: "basic", label: "Basic"}, {value: "plus", label: "Plus"}]}], [{id: "r1", values: ["Kyoto", "A long prose note that wraps across several lines in a narrow cell and keeps editing in place", 3, "2026-04-15", "basic"]}])
"#;
    s.ui.controller.set_source(prog, true);
    s.ui.sync_edits();
    resolve(s);
}

/// Evidence scene: one program exercising the newer components —
/// loaded + blocked + missing images, icons, a real DatePicker
/// calendar, and an EditableTable. Image URLs point at the loopback
/// fixture server (OPENUI_SHOWCASE_IMG overrides the base URL).
pub(crate) fn scene_showcase(s: &mut State) {
    restart(s);
    s.phase = Phase::Done;
    let base = std::env::var("OPENUI_SHOWCASE_IMG")
        .unwrap_or_else(|_| "http://127.0.0.1:18765".to_string());
    let prog = format!(
        r#"
$v = "2026-04-15"
root = Stack([img1, gal, it, dp, et, ic])
img1 = Image("fixture photo", "{base}/img.png")
gal = ImageGallery(["{base}/img.png", "https://example.com/blocked.png", "{base}/missing.png"])
it = IconText(Icon("plane"), null, "sm", "By plane", null, true)
dp = DatePicker("d", null, null, $v)
et = EditableTable("rows", [{{header: "City", type: "string"}}, {{header: "Nights", type: "number"}}], [{{id: "r1", values: ["Kyoto", 3]}}, {{id: "r2", values: ["Oslo", 2]}}])
ic = Icon("mountain")
"#
    );
    s.ui.controller.set_source(&prog, true);
    s.ui.sync_edits();
    resolve(s);
}

pub(crate) fn scene_modal(s: &mut State) {
    scene_complete(s);
    s.ui.controller
        .write("$showDetails", openui_lang::Value::Bool(true));
    s.ui.sync_edits();
}
