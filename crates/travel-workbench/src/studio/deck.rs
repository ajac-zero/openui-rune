//! The transport plays code, not sound. Seeking changes how much of
//! the *real* program is present; no pre-rendered frames are involved.
use super::{
    Color, El, Mode, PATCH, PROGRAM, Phase, ScrollSpec, State, col, el, hex, label, mono, restart,
    row, text, tool,
};
use crate::{next_boundary, step_once, toggle_pause};
use rune::{Span, Tx};

// Use the same lexer as the evaluator. Its offsets are UTF-8 byte
// offsets and the trailing Eof bounds even a partial final token.
fn highlight(line: &str, accent: Color) -> Vec<Span> {
    use openui_lang::lex::{Tok, tokenize};
    tokenize(line)
        .windows(2)
        .filter_map(|pair| {
            let color = match pair[0].t {
                Tok::Str(_) => hex(0xb5ddb2),
                Tok::State(_) | Tok::At(_) => accent,
                Tok::Type(_) => hex(0x9bbfff),
                Tok::True | Tok::False | Tok::Num(_) | Tok::Null => hex(0xd7b5fe),
                _ => return None,
            };
            Some(Span::new(pair[0].start, pair[1].start).color(color))
        })
        .collect()
}

pub fn source_pane(s: &State, width: f32, height: f32, accent: Color) -> El {
    let received = s.ui.controller.source();
    let mut lines = col().w_full().gap(7.);
    let total = received.lines().count();
    // Bound layout work even for an endpoint sending very long lines.
    for (i, line) in received.lines().enumerate().skip(total.saturating_sub(100)) {
        let line = if line.len() > 1024 {
            format!("{}…", &line[..line.floor_char_boundary(1024)])
        } else {
            line.to_owned()
        };
        let changed = s.mode == Mode::Replay && s.edit_applied && PATCH.lines().any(|l| l == line);
        let spans = highlight(&line, accent);
        let code = text(line)
            .key(format!("source-line#{i}"))
            .font(mono(11.).tracking(0.))
            .color(hex(0xd4d5da))
            .spans(spans)
            .grow(1.)
            .min_w(0.)
            .wrap_anywhere();
        let mut r = row()
            .gap(8.)
            .w_full()
            .child(
                text(format!("{:02}", i + 1))
                    .font(mono(10.))
                    .color(if changed { accent } else { hex(0x92949b) }),
            )
            .child(code);
        if changed {
            r = r.fill(accent.alpha(0.09)).radius(4.);
        }
        lines = lines.child(r);
    }
    col()
        .key("source-pane")
        .w(width)
        .h(height)
        .padding(15.)
        .gap(12.)
        .fill(hex(0x1d1e21))
        .radius(12.)
        .child(
            row()
                .w_full()
                .center_y()
                .child(text("OPENUI LANG").font(mono(11.)).color(accent))
                .child(el().grow(1.))
                .child(
                    text(format!("{total} lines"))
                        .font(mono(10.))
                        .color(hex(0xa9abb2)),
                ),
        )
        .child(
            col()
                .key("source-lines")
                .w_full()
                .grow(1.)
                .min_h(0.)
                .shrink()
                .scroll(ScrollSpec { stick_bottom: true })
                .child(lines),
        )
}

// Only the keyless local Studio program is seekable. Never replay an
// external stream or a scene with host tools/side effects. A backwards
// seek reuses the same controller so dirty $bindings survive even when
// their inputs temporarily leave the tree.
fn seek(s: &mut State, fraction: f32) {
    if s.mode != Mode::Replay || s.scene != super::DemoScene::Studio {
        return;
    }
    let target = (fraction.clamp(0., 1.) * PROGRAM.len() as f32).round() as usize;
    let mut end = 0;
    while end < target {
        end = next_boundary(PROGRAM, end);
    }
    if end < s.sent || s.edit_applied {
        s.ui.controller
            .set_source(&PROGRAM[..end], end == PROGRAM.len());
        s.ui.sync_edits();
        s.sent = end;
        s.edit_applied = false;
    } else {
        super::push_up_to(s, end);
    }
    // At 100%, hand over to the same delayed patch as stepping to the end.
    s.phase = if end == PROGRAM.len() {
        Phase::Streaming
    } else {
        Phase::Held
    };
    s.next_at = 0.;
}

fn waveform(s: &State, w: f32, accent: Color) -> El {
    let local = s.mode == Mode::Replay;
    let sample = if local {
        PROGRAM
    } else {
        s.ui.controller.source()
    };
    let count = (w / 7.5).clamp(18., 158.) as usize;
    let mut trace = row()
        .key("byte-trace")
        .grow(1.)
        .min_w(0.)
        .h(34.)
        .center_y()
        .gap(2.);
    for i in 0..count {
        let lo = i * sample.len() / count;
        let hi = (i + 1) * sample.len() / count;
        let amp = sample.as_bytes()[lo..hi]
            .iter()
            .filter(|b| !b.is_ascii_alphanumeric())
            .count() as f32;
        let lit = if local {
            lo < s.sent
        } else {
            !sample.is_empty()
        };
        let height = if hi == lo {
            4.
        } else {
            4. + (amp * 36. / (hi - lo) as f32).min(27.)
        };
        trace = trace.child(el().grow(1.).h(height).radius(1.7).fill(if lit {
            accent
        } else {
            hex(0x41434b)
        }));
    }
    if local {
        trace = trace.label("Drag to seek through OpenUI source").on_drag(
            |s: &mut State, d: &mut rune::Drag, _: &mut Tx| {
                if d.w > 0. && !d.cancelled() {
                    seek(s, d.x / d.w);
                }
            },
        );
    }
    trace
}

fn controls(s: &State, narrow: bool) -> El {
    let mut buttons = row().w(if narrow { 126. } else { 202. }).gap(5.).center_y();
    if s.mode == Mode::Replay && matches!(s.phase, Phase::Streaming | Phase::Held) {
        let held = s.phase == Phase::Held;
        let (name, glyph) = if held {
            ("Resume", "play")
        } else {
            ("Pause", "pause")
        };
        buttons = buttons.child(tool("pause-replay", name, glyph, true, narrow, |s| {
            toggle_pause(s);
        }));
        if held {
            buttons = buttons.child(tool(
                "step-replay",
                "Step",
                "step-forward",
                false,
                true,
                |s| {
                    step_once(s);
                },
            ));
        }
        buttons = buttons.child(tool(
            "play-replay",
            "Replay",
            "rotate-ccw",
            false,
            true,
            restart,
        ));
    } else {
        buttons = buttons.child(tool(
            "play-replay",
            "Replay",
            "rotate-ccw",
            true,
            narrow,
            restart,
        ));
        if !narrow && s.mode == Mode::Replay {
            buttons = buttons.child(label("Drag to seek", 12., 500., hex(0xbabcc4)));
        }
    }
    buttons
}

pub fn transport(s: &State, w: f32, accent: Color) -> El {
    let muted = hex(0xadaeb6);
    let source = s.ui.controller.source();
    let local = s.mode == Mode::Replay;
    let narrow = w < 730.;
    let message = if !local {
        crate::status_line(s)
    } else if s.edit_applied {
        if narrow {
            "Patch applied".into()
        } else {
            "Patch added “Press vinyl”".into()
        }
    } else if matches!(s.phase, Phase::EditPending(_)) {
        "Adding vinyl…".into()
    } else {
        crate::status_line(s)
    };
    let mut bar = row()
        .w_full()
        .center_y()
        .gap(10.)
        .child(controls(s, narrow));
    if w >= 440. {
        bar = bar.child(waveform(s, w, accent));
    } else {
        bar = bar.child(el().grow(1.));
    }
    let width = if !local {
        w * 0.46
    } else if narrow {
        108.
    } else {
        178.
    };
    bar = bar.child(
        row().w(width).child(el().grow(1.)).child(
            label(message, 13., 540., hex(0xedeff2))
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        ),
    );
    let mut detail = row().w_full().center_y().gap(15.).child(
        text(if local { "LOCAL REPLAY" } else { "HTTP STREAM" })
            .font(mono(10.))
            .color(muted),
    );
    if !narrow {
        let last = source.lines().rfind(|l| !l.is_empty()).unwrap_or("");
        let cap = ((w - 335.) / 7.) as usize;
        let short = if last.chars().count() > cap {
            format!("{}…", last.chars().take(cap).collect::<String>())
        } else {
            last.to_owned()
        };
        let spans = highlight(&short, accent);
        detail = detail.child(
            text(short)
                .spans(spans)
                .font(mono(11.).tracking(0.))
                .color(hex(0xd3d4db))
                .grow(1.)
                .min_w(0.),
        );
    } else {
        detail = detail.child(el().grow(1.));
    }
    let bytes = if local && s.edit_applied {
        format!("{} B + {} B edit", s.sent, PATCH.len())
    } else {
        format!("{} B", source.len())
    };
    detail = detail.child(text(bytes).font(mono(10.)).color(muted));
    col()
        .key("demo-footer")
        .w_full()
        .gap(9.)
        .px(if narrow { 14. } else { 32. })
        .py(14.)
        .fill(hex(0x1b1c20))
        .child(bar)
        .child(detail)
}
