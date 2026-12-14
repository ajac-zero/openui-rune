//! INC-2048. The route and the player are host chrome. Each act is an
//! OpenUI document with one native visual, not a hard-coded screen.
mod paper;
mod trace;

use crate::showcase::{
    controls, extended, header, hex, icon, label, mono, skin, source_pane, tool,
};
use crate::{
    Controller, DemoScene, Mode, Phase, State, net_row, problem_detail, status_line, switch_scene,
};
use openui_lang::{Library, Value};
use openui_rune::render::{ROW_STACK_MIN_WIDTH, render_with};
use rune::{Color, Cx, El, ScrollSpec, col, el, row, text};
use std::sync::{Arc, LazyLock};

pub fn controller() -> Controller {
    static LIB: LazyLock<Arc<Library>> = LazyLock::new(|| {
        extended(&[
            ("LatencyTrace", include_str!("trace.json")),
            ("RefundReceipt", include_str!("receipt.json")),
            ("ReviewSeal", include_str!("review.json")),
        ])
    });
    Controller::with_library(LIB.clone())
}

const ROUTE: [DemoScene; 3] = [DemoScene::Analyst, DemoScene::Refund, DemoScene::Contract];
const MINT: u32 = 0x6fdfbf;
const AMBER: u32 = 0xffad65;
const LILAC: u32 = 0xc7adff;

pub fn done(s: &State, act: DemoScene) -> bool {
    match act {
        DemoScene::Analyst => s.act1_done,
        DemoScene::Refund => s.act2_done,
        DemoScene::Contract => s.act3_done,
        _ => false,
    }
}

/// The closing case summary is only truthful once all three acts
/// genuinely completed *and* their outcome snapshots were captured
/// from the validated actions (saved threshold, issued receipt,
/// signed reviewer/decision). A pressed refund button, a timeout,
/// or a reset document can never satisfy this on its own.
pub fn case_complete(s: &State) -> bool {
    s.act1_done
        && s.act2_done
        && s.act3_done
        && s.case_threshold_ms.is_some()
        && s.case_receipt.as_deref().is_some_and(|r| !r.is_empty())
        && s.case_reviewer.as_deref().is_some_and(|r| !r.is_empty())
        && s.case_decision.as_deref().is_some_and(|d| !d.is_empty())
}

fn case_summary(s: &State) -> El {
    let threshold = s.case_threshold_ms.unwrap_or_default();
    let threshold_text = if threshold.fract() == 0.0 {
        format!("{}", threshold as i64)
    } else {
        format!("{threshold}")
    };
    let receipt = s.case_receipt.as_deref().unwrap_or_default();
    let reviewer = s.case_reviewer.as_deref().unwrap_or_default();
    let decision = s.case_decision.as_deref().unwrap_or_default();
    col()
        .key("case-summary")
        .w_full()
        .gap(6.)
        .px(14.)
        .py(11.)
        .radius(12.)
        .fill(hex(0x1d2321))
        .child(
            row()
                .w_full()
                .gap(8.)
                .center_y()
                .child(icon("circle-check", 17., hex(MINT)))
                .child(
                    label("Case outcome · INC-2048", 14., 700., hex(0xf4f3ef))
                        .shrink()
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .child(
                    label("simulated tools", 11., 500., hex(0xa9adb6))
                        .shrink()
                        .min_w(0.)
                        .wrap_anywhere(),
                ),
        )
        .child(
            label(
                format!(
                    "Thresholds saved · page when checkout p95 exceeds {threshold_text} ms"
                ),
                13.,
                540.,
                hex(0xd8d5cd),
            )
            .w_full()
            .min_w(0.)
            .wrap(),
        )
        .child(
            label(
                format!("Refund issued · $84.50 · receipt {receipt} · original payment method"),
                13.,
                540.,
                hex(0xd8d5cd),
            )
            .w_full()
            .min_w(0.)
            .wrap(),
        )
        .child(
            label(
                format!(
                    "Review signed off by {reviewer} · decision: {decision} · this signs off the review, not the agreement"
                ),
                13.,
                540.,
                hex(0xd8d5cd),
            )
            .w_full()
            .min_w(0.)
            .wrap_anywhere(),
        )
}

fn accent(act: DemoScene) -> Color {
    hex(match act {
        DemoScene::Analyst => AMBER,
        DemoScene::Refund => MINT,
        _ => LILAC,
    })
}

fn code(value: impl Into<String>, size: f32, color: Color) -> El {
    text(value.into()).font(mono(size)).color(color)
}

fn route(s: &State, w: f32) -> El {
    let quiet = hex(0xa9adb6);
    let tiny = w < 510.;
    let all = case_complete(s);
    let mut steps = row()
        .key("case-route")
        .w_full()
        .center_y()
        .gap(if tiny { 4. } else { 10. });
    if w > 670. {
        steps = steps.child(
            row()
                .gap(8.)
                .center_y()
                .pr(if w > 900. { 20. } else { 4. })
                .child(icon("layers", 16., quiet))
                .child(code("INC-2048", 12., hex(0xe4e4e7))),
        );
    }
    for (i, act) in ROUTE.into_iter().enumerate() {
        let active = act == s.scene;
        let complete = done(s, act);
        let tint = if complete {
            hex(MINT)
        } else if active {
            accent(act)
        } else {
            quiet
        };
        if i > 0 {
            steps = steps.child(
                el().grow(1.)
                    .min_w(0.)
                    .h(1.)
                    .fill(if done(s, ROUTE[i - 1]) {
                        hex(0x42685f)
                    } else {
                        hex(0x383b40)
                    }),
            );
        }
        let prefix = if complete { "✓ " } else { "" };
        let step = i + 1;
        let title = act.act_title();
        let mut button = row()
            .key(act.key())
            .center_y()
            .gap(9.)
            .px(if tiny { 6. } else { 12. })
            .h(38.)
            .radius(9.)
            .role("button")
            .label(format!("{prefix}{step} · {title}"))
            .focusable(true)
            .fill(if active {
                tint.alpha(0.105)
            } else {
                Color::TRANSPARENT
            })
            .hover_fill(hex(0x292b32))
            .on_press(move |s: &mut State| {
                if s.scene != act {
                    switch_scene(s, act)
                }
            })
            .child(if complete {
                icon("circle-check", 19., tint)
            } else {
                code(format!("0{step}"), 12., tint)
            });
        if !tiny || active {
            button = button.child(label(
                title,
                14.,
                600.,
                if active { hex(0xf9f6f2) } else { quiet },
            ));
        }
        steps = steps.child(button);
    }
    if w > 900. || all && w > 810. {
        let n = ROUTE.into_iter().filter(|sc| done(s, *sc)).count();
        let status = if all {
            "Case closed".to_string()
        } else {
            format!("{n} of 3 complete")
        };
        steps = steps.child(
            row()
                .center_y()
                .pl(18.)
                .gap(7.)
                .child(icon(
                    if all { "check-check" } else { "circle-dashed" },
                    15.,
                    if all { hex(MINT) } else { quiet },
                ))
                .child(label(
                    status,
                    13.,
                    550.,
                    if all { hex(MINT) } else { quiet },
                )),
        );
    }
    steps
}

// These acts call host tools. Pause, resume, step and replay are safe;
// seeking backwards through a mutation, unlike Side A, is not.
fn player(s: &State, w: f32) -> El {
    let local = s.mode == Mode::Replay;
    let compact = w < 970.;
    let tint = accent(s.scene);
    let quiet = hex(0xb2b4be);
    let received = s.ui.controller.source().len();
    let completed = done(s, s.scene);
    let retry = s.scene == DemoScene::Refund && s.refund_failed;
    let action = if retry {
        "Retry $84.50 refund"
    } else {
        s.scene.save_label()
    };
    let count =
        s.ui.controller
            .reportable_problems()
            .iter()
            .filter(|p| !p.warning)
            .count();
    let mut bar = row()
        .w_full()
        .center_y()
        .gap(10.)
        .child(controls(s, compact));
    let mut cues = row()
        .key("cue-strip")
        .center_y()
        .grow(1.)
        .min_w(0.)
        .gap(12.);
    if local && !compact {
        let streamed = s.sent >= s.source().len();
        let beat = if streamed {
            "✓ 1. Stream".to_string()
        } else {
            status_line(s)
        };
        cues = cues
            .child(label(beat, 13., 550., if streamed { quiet } else { tint }).key("cue-beat-1"));
        cues = cues.child(icon("chevron-right", 14., hex(0x717479)));
        // Patch arrival is not evidence of user edits: only claim
        // the user's own work survives when the controller actually
        // holds edited fields. Otherwise just name the patch.
        let edit = if s.edit_applied {
            if s.ui.edited_fields.is_empty() {
                "✓ 2. Follow-up applied"
            } else {
                "✓ 2. Follow-up applied · your edits stay yours"
            }
        } else {
            "2. Interact"
        };
        cues = cues.child(
            label(edit, 13., 550., if s.edit_applied { tint } else { quiet }).key("cue-beat-2"),
        );
        cues = cues.child(icon("chevron-right", 14., hex(0x717479)));
    }
    let next = match s.scene {
        DemoScene::Analyst => "Inspect order #4821",
        DemoScene::Refund => "Review Northwind SLA",
        _ => "Explore the Gallery",
    };
    let task = if !local {
        status_line(s)
    } else if s.mutation_due.is_some() {
        "Waiting for the gateway…".into()
    } else if completed {
        "✓ 3. Done".into()
    } else if matches!(s.phase, Phase::Streaming | Phase::Held) {
        if compact {
            status_line(s)
        } else {
            action.to_owned()
        }
    } else {
        format!("3. {action}")
    };
    cues = cues.child(
        label(
            task,
            13.,
            550.,
            if completed { hex(MINT) } else { hex(0xf4f3ef) },
        )
        .key("cue-beat-3")
        .min_w(0.)
        .shrink()
        .wrap_anywhere(),
    );
    if completed && local && w > 1040. {
        cues = cues.child(label(next, 12., 500., quiet));
    }
    bar = bar.child(cues);
    if w > 740. {
        bar = bar
            .child(tool("scene-travel", "Travel", "plane", false, true, |s| {
                switch_scene(s, DemoScene::Travel)
            }))
            .child(tool(
                "scene-functions",
                "Functions",
                "braces",
                false,
                true,
                |s| switch_scene(s, DemoScene::Functions),
            ));
    }
    bar = bar.child(tool(
        "toggle-problems",
        &format!("{count} issues"),
        if count > 0 {
            "circle-alert"
        } else {
            "circle-check"
        },
        s.show_problems || count > 0,
        compact,
        |s| s.show_problems = !s.show_problems,
    ));
    let mut detail = row()
        .center_y()
        .w_full()
        .gap(12.)
        .child(code(
            if local { "LOCAL REPLAY" } else { "HTTP STREAM" },
            10.,
            quiet,
        ))
        .child(label("Simulated tools", 12., 530., quiet));
    if w > 720. && local {
        let hint = match (s.scene, s.edit_applied) {
            (DemoScene::Refund, _) if retry => {
                "No refund issued · turn off the timeout and try again."
            }
            (DemoScene::Analyst, true) => "Patch · linked the retry to order #4821",
            (DemoScene::Refund, true) => "Patch · matched both charges to the statement",
            (_, true) => {
                "Patch · §7 evidence updated (30 → 60 days) · your redlines stay yours to edit"
            }
            (DemoScene::Analyst, _) => {
                "Lower the threshold to 220 ms to see which minutes would page."
            }
            (DemoScene::Refund, _) => "Try a timeout, then retry the same refund.",
            _ => "Type your name to preview the signed record.",
        };
        detail = detail
            .child(el().grow(1.))
            .child(label(hint, 12., 520., tint).min_w(0.).shrink().wrap());
    }
    detail = detail.child(el().grow(1.));
    if w > 430. {
        detail = detail.child(code(
            if local && s.edit_applied {
                format!("{} B + {} B edit", s.sent, s.edit_patch().len())
            } else {
                format!("{received} B")
            },
            10.,
            quiet,
        ));
    }
    let mut footer = col().key("demo-footer").w_full().fill(hex(0x191a1e));
    if local {
        let fraction = s.sent as f32 / s.source().len() as f32;
        footer = footer.child(
            el().w_full()
                .h(2.)
                .fill(hex(0x303237))
                .child(el().h(2.).w(w * fraction.min(1.)).fill(tint)),
        );
    }
    footer = footer.child(
        col()
            .w_full()
            .gap(6.)
            .px(if compact { 14. } else { 32. })
            .py(10.)
            .child(bar)
            .child(detail),
    );
    if s.show_problems {
        footer = footer.child(
            col()
                .w_full()
                .h(70.)
                .px(24.)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    label(problem_detail(s), 12., 510., quiet)
                        .w_full()
                        .wrap_anywhere(),
                ),
        );
    }
    footer
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let (w, h) = cx.window_size();
    let short = h < 735.;
    let pad = if short { 9. } else { 16. };
    let full = (w - if w < 900. { 32. } else { 72. }).clamp(240., 1160.);
    let split = s.source_open && full >= 1060.;
    let stage = if split { full - 320. } else { full };
    let column = if stage >= ROW_STACK_MIN_WIDTH {
        (stage - 24.) * 0.5
    } else {
        stage
    };
    let tint = accent(s.scene);
    let pal = skin(tint);
    let (doc, layer) = render_with(s, stage, &pal, &|node, key| {
        let inner = match node.name.as_str() {
            "LatencyTrace" => trace::view(node, key, s.probe, column, short),
            "RefundReceipt" => paper::receipt(node, key, column),
            "ReviewSeal" => paper::review(node, key, column, s),
            _ => return None,
        };
        Some(inner.key(key.to_owned()))
    });
    let mut root = col()
        .w_full()
        .h_full()
        .key("incident-desk")
        .fill(pal.t.bg)
        .child(header(s, w, tint, cx.titlebar_inset(), short))
        .child(el().h(1.).w_full().fill(hex(0x2a2b2f)));
    if s.net_open || s.transport.is_some() {
        root = root.child(
            el().w_full()
                .px(16.)
                .pt(6.)
                .child(net_row(s, &pal.kit, true)),
        );
    }
    let mut body = col().w(full).gap(pad).py(pad).child(route(s, full)).child(
        row()
            .w_full()
            .center_y()
            .gap(11.)
            .child(icon("sparkles", 19., tint))
            .child(
                label(
                    s.scene.prompt_line(),
                    if w < 800. { 17. } else { 22. },
                    620.,
                    pal.t.text,
                )
                .key("scene-prompt")
                .min_w(0.)
                .grow(1.)
                .wrap(),
            ),
    );
    if case_complete(s) {
        body = body.child(case_summary(s));
    }
    if s.source_open && !split {
        body = body.child(source_pane(s, full, 180., tint));
    }
    let mut content = row()
        .w(full)
        .gap(20.)
        .child(col().key("generated-pane").w(stage).min_w(0.).child(doc));
    if split {
        content = content.child(source_pane(s, 300., (h - 286.).clamp(380., 660.), tint));
    }
    body = body.child(content);
    root = root
        .child(
            col()
                .key(format!("case/{}", s.scene.key()))
                .w_full()
                .grow(1.)
                .shrink()
                .min_h(0.)
                .items_center()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(body),
        )
        .child(player(s, w));
    rune_kit::root(root, layer)
}

fn number(v: Option<&Value>) -> usize {
    match v {
        Some(Value::Num(n)) => n.clamp(0., 999_999.) as usize,
        _ => 0,
    }
}
