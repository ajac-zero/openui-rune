//! Shared, native navigation, inspector and styling for the two showcases.
//! The host adds leaves to its own library, never to the stock registry.
use crate::{DemoScene, Mode, Phase, State, restart, step_once, switch_scene, toggle_pause};
use openui_lang::{Library, ordered::OJ};
use openui_rune::render::Palette;
use rune::{Color, El, ScrollSpec, Span, TextStyle, col, el, row, text};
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

pub fn header(s: &State, w: f32, accent: Color, inset: f32, short: bool) -> El {
    // Don't put the brand under the native macOS window controls.
    let desk = s.scene.act_step().is_some();
    let w = w - inset;
    let compact = w < 790.;
    let pad = if compact { 12. } else { 26. };
    let mut bar = row()
        .w_full()
        .gap(if compact { 2. } else { 7. })
        .center_y()
        .pl(inset + pad)
        .pr(pad)
        .h(if short { 50. } else { 64. })
        .window_drag()
        .child(icon("audio-lines", 26., accent));
    if w >= 350. {
        bar = bar.child(label("Rune", 21., 760., hex(0xfffaf0)));
    }
    if !compact {
        bar = bar.child(label("/", 17., 420., hex(0x74757a))).child(label(
            "OpenUI",
            16.,
            510.,
            hex(0xadaeb6),
        ));
    }
    bar.child(el().grow(1.))
        .child(tool(
            "scene-studio",
            "Side A",
            "disc-3",
            !desk,
            compact,
            |s| switch_scene(s, DemoScene::Studio),
        ))
        .child(tool(
            if desk { "desk-home" } else { "scene-analyst" },
            "Incident Desk",
            "activity",
            desk,
            compact,
            |s| {
                if s.scene.act_step().is_none() {
                    switch_scene(s, DemoScene::Analyst)
                }
            },
        ))
        .child(tool(
            "scene-gallery",
            "Gallery",
            "layout-grid",
            false,
            compact,
            |s| switch_scene(s, DemoScene::Gallery),
        ))
        .child(el().grow(1.))
        .child(tool(
            "toggle-network",
            "HTTP / SSE",
            "radio",
            s.net_open || s.mode == Mode::Network,
            w < 990.,
            |s| s.net_open = !s.net_open,
        ))
        .child(tool(
            "toggle-source",
            "Source",
            "code-xml",
            s.source_open,
            w < 500.,
            |s| s.source_open = !s.source_open,
        ))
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

pub fn source_pane(s: &State, width: f32, height: f32, accent: Color) -> El {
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
                    text({
                        let patch_note = if s.mode == Mode::Replay && s.edit_applied {
                            " · patch highlighted"
                        } else {
                            ""
                        };
                        if s.scene.act_step().is_some() {
                            // The inspector displays the reconciled source. A patch
                            // replaces some statements, so its length is not the
                            // sum of the bytes delivered by the player.
                            let bytes = if s.mode == Mode::Replay {
                                s.sent
                                    + if s.edit_applied {
                                        s.edit_patch().len()
                                    } else {
                                        0
                                    }
                            } else {
                                received.len()
                            };
                            format!("{bytes} bytes received{patch_note}")
                        } else {
                            format!("{total} lines{patch_note}")
                        }
                    })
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

pub fn controls(s: &State, narrow: bool) -> El {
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
        if !narrow && s.mode == Mode::Replay && s.scene == DemoScene::Studio {
            buttons = buttons.child(label("Drag to seek", 12., 500., hex(0xbabcc4)));
        }
    }
    buttons
}
