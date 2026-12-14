//! INC-2048. The route and the player are host chrome. Each act is an
//! OpenUI document with one native visual, not a hard-coded screen.
mod paper;
mod trace;

use crate::showcase::{
    InspectorOpts, extended, header, hex, icon, inspector, label, mono, skin, status_strip,
};
use crate::{Controller, DemoScene, Mode, Phase, State, status_line, switch_scene};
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

/// Task guidance stays in the always-visible app strip. The
/// retry hint is guidance, not telemetry: it appears exactly when
/// the gateway timeout actually failed the refund.
fn desk_hint(s: &State) -> String {
    if s.scene == DemoScene::Refund && s.refund_failed {
        "No refund issued · turn off the timeout and try again.".into()
    } else {
        match s.scene {
            DemoScene::Analyst => {
                "Lower the threshold to 220 ms to see which minutes would page.".into()
            }
            DemoScene::Refund => "Try a timeout, then retry the same refund.".into(),
            _ => "Type your name to preview the signed record.".into(),
        }
    }
}

/// Streaming/patch beats are technical evidence and now live in the
/// Source inspector (same strings and keys as the old player bar).
/// Patch arrival is not evidence of user edits: beat 2 only claims
/// retained edits when the controller actually holds edited fields.
fn desk_beats(s: &State) -> Option<El> {
    if s.mode != Mode::Replay {
        return None;
    }
    let tint = accent(s.scene);
    let quiet = hex(0xb2b4be);
    let streamed = s.sent >= s.source().len();
    let beat1 = if streamed {
        "\u{2713} 1. Stream".to_string()
    } else {
        status_line(s)
    };
    let beat2 = if s.edit_applied {
        if s.ui.edited_fields.is_empty() {
            "\u{2713} 2. Follow-up applied"
        } else {
            "\u{2713} 2. Follow-up applied · your edits stay yours"
        }
    } else {
        "2. Interact"
    };
    let retry = s.scene == DemoScene::Refund && s.refund_failed;
    let action = if retry {
        "Retry $84.50 refund"
    } else {
        s.scene.save_label()
    };
    let completed = done(s, s.scene);
    let beat3 = if s.mutation_due.is_some() {
        "Waiting for the gateway\u{2026}".to_string()
    } else if completed {
        "\u{2713} 3. Done".to_string()
    } else if matches!(s.phase, Phase::Streaming | Phase::Held) {
        action.to_string()
    } else {
        format!("3. {action}")
    };
    let mut col_el = col()
        .key("cue-strip")
        .w_full()
        .gap(3.)
        .child(
            label(beat1, 12., 540., if streamed { quiet } else { tint })
                .key("cue-beat-1")
                .w_full()
                .min_w(0.)
                .wrap(),
        )
        .child(
            label(beat2, 12., 540., if s.edit_applied { tint } else { quiet })
                .key("cue-beat-2")
                .w_full()
                .min_w(0.)
                .wrap(),
        )
        .child(
            label(
                beat3,
                12.,
                540.,
                if completed { hex(MINT) } else { hex(0xf4f3ef) },
            )
            .key("cue-beat-3")
            .w_full()
            .min_w(0.)
            .wrap(),
        );
    if completed {
        let next = match s.scene {
            DemoScene::Analyst => "Inspect order #4821",
            DemoScene::Refund => "Review Northwind SLA",
            _ => "Explore the Gallery",
        };
        col_el = col_el.child(label(next, 12., 500., quiet).w_full().min_w(0.).wrap());
    }
    Some(col_el)
}

fn desk_opts(s: &State) -> InspectorOpts {
    InspectorOpts {
        extra_status: desk_beats(s),
        seek: None,
        controls_override: None,
    }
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
        body = body.child(inspector(s, full, 400., &pal, tint, desk_opts(s)));
    }
    let mut content = row()
        .w(full)
        .gap(20.)
        .child(col().key("generated-pane").w(stage).min_w(0.).child(doc));
    if split {
        content = content.child(inspector(
            s,
            300.,
            (h - 286.).clamp(470., 720.),
            &pal,
            tint,
            desk_opts(s),
        ));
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
        .child(status_strip(s, &pal, Some(desk_hint(s))));
    rune_kit::root(root, layer)
}

fn number(v: Option<&Value>) -> usize {
    match v {
        Some(Value::Num(n)) => n.clamp(0., 999_999.) as usize,
        _ => 0,
    }
}
