//! Shared, native navigation, inspector and styling for the two showcases.
//! The host adds leaves to its own library, never to the stock registry.
use crate::{
    DemoScene, Mode, Phase, State, net_row, problem_detail, restart, seek_to, status_line,
    step_once, switch_scene, toggle_pause,
};
use openui_lang::{Library, ordered::OJ};
use openui_rune::render::Palette;
use rune::{
    Color, Drag, El, Key, KeyEvent, Phase as DragPhase, ScrollSpec, Span, Spring, SpringPair,
    TextStyle, Transition, Tx, col, el, row, text,
};
use rune_kit::{ButtonMetrics, Kit, PaletteSeed};
use std::sync::Arc;

pub fn extended(leaves: &[(&str, &str)]) -> Arc<Library> {
    // Positional arguments are determined by JSON insertion order.
    let mut spec = OJ::parse(openui_rune::LIBRARY_JSON).expect("stock library");
    let OJ::Obj(root) = &mut spec else {
        panic!("library object")
    };
    let OJ::Obj(schema) = &mut root["schema"] else {
        panic!("schema object")
    };
    for &(name, source) in leaves {
        let OJ::Obj(defs) = &mut schema["$defs"] else {
            panic!("definitions")
        };
        defs.insert(name.into(), OJ::parse(source).expect("component schema"));
        let OJ::Obj(props) = &mut schema["properties"] else {
            panic!("components")
        };
        props.insert(
            name.into(),
            OJ::obj([("$ref", OJ::Str(format!("#/$defs/{name}")))]),
        );
    }
    Arc::new(Library::from_ordered(&spec))
}

pub fn hex(code: u32) -> Color {
    rune::color::hex(&format!("#{code:06x}")).expect("six-digit showcase colors")
}

pub fn mono(size: f32) -> TextStyle {
    TextStyle::new(size, 600.).mono().tracking(size * 0.08)
}

pub fn icon(name: &str, size: f32, color: Color) -> El {
    openui_rune::icons::icon_el(name, size, color).unwrap_or_else(|| el().size(size, size))
}

pub fn skin(accent: Color) -> Palette {
    let mut pal = Palette::new(true);
    pal.t.bg = hex(0x101113);
    pal.t.card = hex(0x1d1e21);
    pal.t.text = hex(0xf6f4ee);
    pal.t.text_secondary = hex(0xadaeb6);
    pal.t.control_off = hex(0x2a2b30);
    pal.kit = Kit::from_palette(PaletteSeed {
        bg: pal.t.card,
        fg: pal.t.text,
        accent,
    });
    pal.kit.c.bg_icon_button_contrast = accent;
    pal.kit.c.submit_fg = pal.t.bg;
    pal.kit.c.submit_icon = pal.t.bg;
    pal.kit.c.bg_button_neutral = hex(0x333439);
    let mut metrics = ButtonMetrics::kit(&pal.kit);
    metrics.large.height = 36.;
    metrics.large.padding_x = 18.;
    pal.kit.metrics.button = Some(metrics);
    pal
}

pub fn label(s: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(s.into())
        .font(TextStyle::new(size, weight))
        .color(color)
}

pub fn tool(
    key: &str,
    name: &str,
    glyph: &str,
    active: bool,
    compact: bool,
    press: impl Fn(&mut State) + 'static,
) -> El {
    let ink = if active { hex(0xf7f5ef) } else { hex(0xb9bac1) };
    let mut button = row()
        .key(key.to_owned())
        .role("button")
        .label(name.to_owned())
        .focusable(true)
        .center_y()
        .gap(7.)
        .px(11.)
        .h(34.)
        .radius(8.)
        .fill(if active {
            hex(0x303135)
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(hex(0x36373a))
        .on_press(press)
        .child(icon(glyph, 16., ink));
    if !compact {
        button = button.child(label(name, 13., 560., ink));
    }
    button
}

/// Conditional header indicator for actionable failures, visible
/// even with the dock closed. Absent when healthy. Opens Source at
/// the remedy: expanded Connection for a connection failure,
/// problem details for a runtime issue.
fn header_warn(s: &State) -> El {
    let net_failure = s.net_error.is_some();
    let failing = net_failure
        || s.ui
            .controller
            .reportable_problems()
            .iter()
            .any(|p| !p.warning);
    if !failing {
        return el().w(0.).h(0.);
    }
    tool(
        "source-warn-open",
        if net_failure { "Connection" } else { "Issues" },
        "triangle-alert",
        true,
        true,
        move |s| {
            s.source_open = true;
            if net_failure {
                s.conn_open = true;
            } else {
                s.show_problems = true;
            }
        },
    )
    .focus_selected(s.source_open)
}

/// Truthful transport disclosure, shown compactly inside the dock
/// (there is no always-on footer any more).
fn mode_disclosure(s: &State) -> String {
    let simulated = s.scene != DemoScene::Studio;
    if s.mode == Mode::Network {
        if simulated {
            "Live HTTP/SSE \u{b7} tools simulated".to_string()
        } else {
            "Live HTTP/SSE".to_string()
        }
    } else if simulated {
        "Local replay \u{b7} Simulated tools".to_string()
    } else {
        "Local replay".to_string()
    }
}

pub fn scene_prompt(s: &State, w: f32, accent: Color) -> El {
    let prompt = s.visible_prompt();
    let size = if w > 800. { 20. } else { 16. };
    let gap = if w > 800. { 6. } else { 5. };
    let fade = Transition::opacity();
    let enter = fade.combined(Transition::offset(0., 3.));
    let word_transition = Transition::asymmetric(enter, fade).springs(SpringPair::new(
        Spring::new(0.28, 0.),
        Spring::new(0.14, 0.),
    ));
    let mut words = row()
        .key("scene-prompt")
        .label(prompt)
        .grow(1.)
        .min_w(0.)
        .flex_wrap()
        .gap(gap);
    for (i, word) in prompt.split_whitespace().enumerate() {
        words = words.child(
            label(word, size, 530., hex(0xf6f4ee))
                .key(format!("scene-prompt-{}-{i}", s.prompt_gen))
                .transition(word_transition),
        );
    }
    row()
        .key("prompt-bar")
        .gap(10.)
        .w_full()
        .min_h(30.)
        .center_y()
        .child(icon("sparkles", 18., accent))
        .child(words)
}

pub const APP_NAME: &str = "OpenUI-Rune";

fn wordmark(w: f32, accent: Color) -> El {
    static MARK: std::sync::OnceLock<rune::OwnedIcon> = std::sync::OnceLock::new();
    let mark = MARK.get_or_init(|| {
        rune::OwnedIcon::from_restricted_svg(
            "openui-rune".to_owned(),
            include_str!("../../../assets/rune.svg"),
        )
        .expect("bundled Rune mark")
    });
    let glyph = rune::icon(mark.clone(), 26.).color(accent);
    // Reserve room for all five controls and the optional warning.
    // Collapse to the mark rather than clipping the product name.
    if w < 410. {
        return glyph.label(APP_NAME);
    }
    row().center_y().gap(7.).child(glyph).child(
        label(
            APP_NAME,
            if w < 500. { 16. } else { 19. },
            710.,
            hex(0xfffaf0),
        )
        .key("app-title"),
    )
}

pub fn header(s: &State, w: f32, accent: Color, inset: f32, short: bool) -> El {
    // Don't put the brand under the native macOS window controls.
    let desk = s.scene.act_step().is_some();
    let w = w - inset;
    let compact = w < 790.;
    let pad = if compact { 12. } else { 26. };
    let bar = row()
        .w_full()
        .gap(if compact { 2. } else { 7. })
        .center_y()
        .pl(inset + pad)
        .pr(pad)
        .h(if short { 50. } else { 64. })
        .window_drag()
        .child(wordmark(w, accent));
    // Active destination is exactly the scene family on screen:
    // Side A only in Studio, Incident Desk in any act, each
    // developer destination only in itself. focus_selected marks
    // it in the accessibility tree as well as the fill.
    let on_studio = s.scene == DemoScene::Studio;
    let on_gallery = s.scene == DemoScene::Gallery;
    let on_travel = s.scene == DemoScene::Travel;
    bar.child(el().grow(1.))
        .child(
            tool(
                "scene-studio",
                "Side A",
                "disc-3",
                on_studio,
                compact,
                |s| switch_scene(s, DemoScene::Studio),
            )
            .focus_selected(on_studio),
        )
        .child(
            tool(
                "scene-analyst",
                "Incident Desk",
                "activity",
                desk,
                compact,
                |s| {
                    if s.scene.act_step().is_none() {
                        switch_scene(s, DemoScene::Analyst)
                    }
                },
            )
            .focus_selected(desk),
        )
        .child(
            tool("scene-travel", "Travel", "plane", on_travel, compact, |s| {
                switch_scene(s, DemoScene::Travel)
            })
            .focus_selected(on_travel),
        )
        .child(
            tool(
                "scene-gallery",
                "Gallery",
                "layout-grid",
                on_gallery,
                compact,
                |s| switch_scene(s, DemoScene::Gallery),
            )
            .focus_selected(on_gallery),
        )
        .child(el().grow(1.))
        // Conditional failure indicator: only present while a
        // connection/runtime failure needs attention, and it opens
        // Source at the remedy. No always-on footer replaces it.
        .child(header_warn(s))
        // No standalone HTTP/SSE entry: Source is the single entry
        // point, and Connection settings live inside it.
        .child(
            tool(
                "toggle-source",
                "Source",
                "code-xml",
                s.source_open,
                w < 500.,
                |s| s.source_open = !s.source_open,
            )
            .focus_selected(s.source_open),
        )
}

// Use the same lexer as the evaluator. Its offsets are UTF-8 byte
// offsets and the trailing Eof bounds even a partial final token.
pub fn highlight(line: &str, accent: Color) -> Vec<Span> {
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

/// The reconciled OpenUI lines with follow-up patch statements
/// highlighted (replay only, once the patch has actually landed).
fn source_lines(s: &State, accent: Color) -> El {
    let received = s.ui.controller.source();
    let mut lines = col().key("source-content").w_full().gap(7.);
    let total = received.lines().count();
    // Bound layout work even for an endpoint sending very long lines.
    for (i, line) in received.lines().enumerate().skip(total.saturating_sub(100)) {
        let line = if line.len() > 1024 {
            format!("{}…", &line[..line.floor_char_boundary(1024)])
        } else {
            line.to_owned()
        };
        let changed = s.mode == Mode::Replay
            && s.edit_applied
            && s.edit_patch().lines().any(|l| !l.is_empty() && l == line);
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
    lines
}

/// Reconciled source size in the units every scene now reports the
/// same way: bytes of the current source and its line count.
fn source_meta(s: &State) -> String {
    let received = s.ui.controller.source();
    let patch_note = if s.mode == Mode::Replay && s.edit_applied {
        " · patch highlighted"
    } else {
        ""
    };
    format!(
        "{} bytes · {} lines{patch_note}",
        received.len(),
        received.lines().count()
    )
}

/// Follow-up patch evidence, read from real controller state:
/// patch *arrival* is named on its own; the user's own edits are
/// only claimed when the edited-field set is actually non-empty.
pub fn patch_status(s: &State) -> Option<String> {
    if s.mode != Mode::Replay {
        return None;
    }
    if s.edit_applied {
        if s.ui.edited_fields.is_empty() {
            Some("Follow-up patch applied".into())
        } else {
            Some("Follow-up patch applied · your edits stay yours".into())
        }
    } else if matches!(s.phase, Phase::EditPending(_)) {
        Some("Follow-up patch arriving…".into())
    } else {
        None
    }
}

/// The one Source dock every scene shares, structurally identical
/// in Studio, Desk acts and the developer scenes: compact toolbar
/// (title, metadata, close), common Replay/Pause/Step controls,
/// one-line streaming progress and patch status, highlighted
/// OpenUI code in its own bottom-sticking scroll, explicit
/// bytes/lines, a collapsed-by-default Connection disclosure, and
/// runtime diagnostics. This is a docked developer panel, not a
/// card: flush edges, no radius, compact padding; the shell owns
/// the divider and the size. Opening, closing or resizing it is a
/// pure view change; playback and drafts live in state, not here.
/// Height 0 means stretch to the parent (wide right dock use).
/// The common replay scrubber: one thin track with a visible
/// thumb in every scene's dock, reflecting actual replay position
/// as it streams. Clicking or dragging seeks (and pauses there);
/// arrow/Home/End keys seek when focused. No waveform, no percent
/// text. Live HTTP/SSE renders the same bar inert with a concise
/// explanation — there is no known total to scrub.
fn scrubber(s: &State, width: f32, pal: &Palette, accent: Color) -> El {
    let live = s.mode == Mode::Network;
    let total = s.source().len();
    let frac = if total > 0 {
        (s.sent as f32 / total as f32).clamp(0., 1.)
    } else {
        0.
    };
    let ink = if live { pal.t.text_secondary } else { accent };
    let track = if live {
        pal.t.separator
    } else {
        pal.t.text_secondary
    };
    let inner = (width - 20.).max(60.);
    let thumb_w = 11.;
    let filled = (frac * (inner - thumb_w)).max(0.);
    let mut bar = row()
        .key("source-scrubber")
        .role("slider")
        .label(if live {
            "Live stream position (not seekable)"
        } else {
            "Seek replay position"
        })
        .w_full()
        .h(18.)
        .center_y()
        .child(el().w(filled).h(3.).radius(1.5).fill(ink))
        .child(el().w(thumb_w).h(thumb_w).radius(6.).fill(ink))
        .child(el().grow(1.).h(3.).radius(1.5).fill(track));
    if !live {
        bar = bar
            .focusable(true)
            .on_drag(|s: &mut State, d: &mut Drag, _: &mut Tx| {
                if d.w > 0. && !d.cancelled() {
                    let total = s.source().len();
                    let target = ((d.x / d.w).clamp(0., 1.) * total as f32).round() as usize;
                    seek_to(s, target);
                }
            })
            .on_key(|s: &mut State, ev: &KeyEvent, _: &mut Tx| -> bool {
                if s.mode != Mode::Replay {
                    return false;
                }
                let total = s.source().len();
                let step = (total / 20).max(1);
                match ev.key {
                    Key::Left => {
                        seek_to(s, s.sent.saturating_sub(step));
                        true
                    }
                    Key::Right => {
                        seek_to(s, (s.sent + step).min(total));
                        true
                    }
                    Key::Home => {
                        seek_to(s, 0);
                        true
                    }
                    Key::End => {
                        seek_to(s, total);
                        true
                    }
                    _ => false,
                }
            });
    }
    if live {
        col()
            .key("source-scrubber-wrap")
            .w_full()
            .gap(2.)
            .child(bar)
            .child(
                label(
                    "Live stream \u{b7} scrubbing unavailable",
                    11.,
                    510.,
                    pal.t.text_secondary,
                )
                .key("scrubber-note")
                .w_full()
                .min_w(0.)
                .wrap_anywhere(),
            )
    } else {
        bar
    }
}

pub fn inspector(s: &State, width: f32, height: f32, pal: &Palette, accent: Color) -> El {
    let mut root = col()
        .key("source-inspector")
        .w(width)
        .px(10.)
        .py(8.)
        .gap(8.)
        .fill(pal.t.card);
    root = if height > 0.0 {
        root.h(height)
    } else {
        root.h_full().min_h(0.)
    };
    // Header: title row, then metadata stacked on its own row so
    // the two can never run together at narrow widths.
    let mut header = col().key("source-header").w_full().gap(2.);
    header = header.child(
        row()
            .w_full()
            .center_y()
            .gap(8.)
            .child(icon("code-xml", 15., accent))
            .child(
                label("Source", 13., 650., pal.t.text)
                    .key("source-title")
                    .shrink()
                    .min_w(0.)
                    .wrap_anywhere(),
            )
            .child(el().grow(1.))
            .child(tool("close-source", "Close", "x", false, false, |s| {
                s.source_open = false
            })),
    );
    header = header.child(
        text(source_meta(s))
            .key("source-meta")
            .font(mono(10.))
            .color(pal.t.text_secondary)
            .w_full()
            .min_w(0.)
            .shrink()
            .wrap_anywhere(),
    );
    root = root.child(header);
    root = root.child(
        row()
            .key("source-controls")
            .w_full()
            .gap(8.)
            .center_y()
            .child(playback_controls(s, pal)),
    );
    root = root.child(scrubber(s, width, pal, accent));
    let mut status = col().key("source-status").w_full().gap(4.);
    status = status.child(
        label(status_line(s), 12., 540., pal.t.text_secondary)
            .key("source-progress")
            .w_full()
            .min_w(0.)
            .wrap(),
    );
    if let Some(patch) = patch_status(s) {
        status = status.child(
            label(patch, 12., 540., accent)
                .key("source-patch-status")
                .w_full()
                .min_w(0.)
                .wrap(),
        );
    }
    root = root.child(status);
    if s.conn_open {
        // Expanded Connection swaps the code for its own bounded
        // settings scroll in the same slot: the endpoint keeps its
        // text, and the code viewport returns untouched on collapse.
        // Settings overflow scrolls here instead of squeezing code.
        root = root.child(
            col()
                .key("connection-settings")
                .w_full()
                .grow(1.)
                .min_h(0.)
                .shrink()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(net_row(s, &pal.kit, true)),
        );
    } else {
        root = root.child(
            col()
                .key("source-lines")
                .w_full()
                .grow(1.)
                .min_h(0.)
                .shrink()
                .scroll(ScrollSpec { stick_bottom: true })
                .child(source_lines(s, accent)),
        );
    }
    // Connection settings and diagnostics live here, not in the
    // demo body. Failures also surface in the app strip (see
    // `status_strip`), so nothing is hidden by closing this pane.
    // Connection is a collapsed-by-default disclosure: the code
    // viewport keeps its height unless the user explicitly opens
    // the settings. Expanding swaps to a bounded settings view in
    // the same space (see the `conn_open` branch below) rather
    // than squeezing the code to nothing.
    root = root.child(
        row()
            .key("source-connection-row")
            .w_full()
            .center_y()
            .gap(8.)
            .child(label("Connection", 12., 600., pal.t.text))
            .child(el().grow(1.))
            .child(tool(
                "toggle-connection",
                if s.conn_open {
                    "Hide connection"
                } else {
                    "Show connection"
                },
                if s.mode == Mode::Network {
                    "radio-tower"
                } else {
                    "unplug"
                },
                s.conn_open,
                true,
                |s| s.conn_open = !s.conn_open,
            )),
    );
    root = root.child(
        label(mode_disclosure(s), 11., 510., pal.t.text_secondary)
            .key("mode-disclosure")
            .w_full()
            .min_w(0.)
            .wrap_anywhere(),
    );
    let reportable = s.ui.controller.reportable_problems();
    let n_problems = reportable.iter().filter(|p| !p.warning).count();
    let mut diagnostics = col().key("source-diagnostics").w_full().gap(6.);
    diagnostics = diagnostics.child(
        row()
            .w_full()
            .center_y()
            .gap(8.)
            .child(label("Runtime issues", 12., 600., pal.t.text))
            .child(
                label(format!("{n_problems}"), 12., 540., pal.t.text_secondary)
                    .key("problem-count")
                    .shrink()
                    .min_w(0.),
            )
            .child(el().grow(1.))
            .child(tool(
                "toggle-problems",
                if s.show_problems {
                    "Hide problems"
                } else {
                    "Problem details"
                },
                if n_problems > 0 {
                    "circle-alert"
                } else {
                    "circle-check"
                },
                s.show_problems || n_problems > 0,
                true,
                |s| s.show_problems = !s.show_problems,
            )),
    );
    if s.show_problems {
        diagnostics = diagnostics.child(
            col()
                .w_full()
                .h(84.)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    label(problem_detail(s), 11., 510., pal.t.text_secondary)
                        .key("problem-detail")
                        .w_full()
                        .min_w(0.)
                        .wrap_anywhere(),
                ),
        );
    }
    root = root.child(diagnostics);
    root
}

/// Drag handle on the dock edge. `vertical` is the wide right
/// dock (a vertical bar; dragging left widens `dock_w`); otherwise
/// the bottom dock's horizontal bar (dragging up grows `dock_h`).
/// The chosen size persists in state across scene switches; the
/// shell clamps the effective size so the app keeps usable space.
pub fn dock_splitter(vertical: bool, pal: &Palette) -> El {
    let drag = move |s: &mut State, d: &mut Drag, _: &mut Tx| {
        if d.cancelled() {
            return;
        }
        match d.phase {
            DragPhase::Down => {
                d.data = if vertical { s.dock_w } else { s.dock_h };
            }
            _ => {
                let v = if vertical {
                    d.data - d.dx
                } else {
                    d.data - d.dy
                };
                if vertical {
                    s.dock_w = v.clamp(280., 640.);
                } else {
                    s.dock_h = v.clamp(340., 560.);
                }
            }
        }
    };
    if vertical {
        row()
            .key("dock-splitter")
            .role("button")
            .label("Resize Source panel")
            .focusable(true)
            .w(10.)
            .h_full()
            .justify_center()
            .on_drag(drag)
            .child(el().w(2.).h_full().fill(pal.t.separator))
    } else {
        col()
            .key("dock-splitter")
            .role("button")
            .label("Resize Source panel")
            .focusable(true)
            .w_full()
            .h(10.)
            .items_center()
            .on_drag(drag)
            .child(el().w_full().h(2.).fill(pal.t.separator))
    }
}

/// The one playback row every scene's inspector shares: full
/// Replay / Pause / Resume / Step labels at every width (a 300pt
/// panel fits labeled Replay; icon-only is never forced by width).
pub fn playback_controls(s: &State, _pal: &Palette) -> El {
    controls(s, false)
}

pub fn controls(s: &State, narrow: bool) -> El {
    // Content-sized: labeled Pause/Resume + Step + Replay must
    // fit a 300pt panel without clipping.
    let mut buttons = row().gap(5.).center_y();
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
                narrow,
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
            narrow,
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
    }
    buttons
}
