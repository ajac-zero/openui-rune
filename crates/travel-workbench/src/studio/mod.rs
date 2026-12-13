//! Side A: the host supplies one additional, pure display component.
//! Navigation and transport are host chrome. The entire workspace inside
//! it, including the layout and every edit and action, comes over the wire.
mod art;
mod deck;
mod print;
use print::{Cover, Export};

use super::{
    Controller, DemoScene, Mode, Phase, State, net_row, push_up_to, restart, switch_scene,
};
use art::{Ink, Plate, Press};
use openui_lang::{Element, Library, Value};
use openui_rune::render::{Palette, ROW_STACK_MIN_WIDTH, render_with};
use rune::{Color, Cx, El, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::{ButtonMetrics, Kit, PaletteSeed};
use std::sync::{Arc, LazyLock};

pub const PROGRAM: &str = include_str!("side-a.oui");
pub const PATCH: &str = include_str!("press.oui");

#[derive(Default)]
pub struct Studio {
    press: Press,
    export: Export,
}

impl Studio {
    pub fn cancel_copy(&mut self) {
        self.export.cancel();
    }
    pub fn poll_copy(&mut self, generation: u64, tx: &mut Tx) -> bool {
        self.export.poll(generation, tx)
    }
}

pub fn setup(state: &mut State, wake: rune::Waker) {
    state.studio.export.wake = Some(wake);
}

pub fn controller() -> Controller {
    static LIB: LazyLock<Arc<Library>> = LazyLock::new(|| {
        // Positional arguments depend on source order, so extend the library
        // as ordered JSON, without reserializing or editing schema text.
        use openui_lang::ordered::OJ;
        let mut spec = OJ::parse(openui_rune::LIBRARY_JSON).expect("stock library");
        let OJ::Obj(root) = &mut spec else {
            panic!("library object")
        };
        let OJ::Obj(schema) = &mut root["schema"] else {
            panic!("schema object")
        };
        let OJ::Obj(defs) = &mut schema["$defs"] else {
            panic!("definitions")
        };
        defs.insert(
            "RecordSleeve".into(),
            OJ::parse(include_str!("record.json")).expect("sleeve schema"),
        );
        let OJ::Obj(props) = &mut schema["properties"] else {
            panic!("components")
        };
        props.insert(
            "RecordSleeve".into(),
            OJ::obj([("$ref", OJ::Str("#/$defs/RecordSleeve".into()))]),
        );
        Arc::new(Library::from_ordered(&spec))
    });
    Controller::with_library(LIB.clone())
}

fn hex(code: u32) -> Color {
    rune::color::hex(&format!("#{code:06x}")).expect("six-digit studio colors")
}

fn mono(size: f32) -> TextStyle {
    TextStyle::new(size, 600.).mono().tracking(size * 0.08)
}

fn icon(name: &str, size: f32, color: Color) -> El {
    openui_rune::icons::icon_el(name, size, color).unwrap_or_else(|| el().size(size, size))
}

fn skin(ink: Ink) -> Palette {
    let mut pal = Palette::new(true);
    pal.t.bg = hex(0x101113);
    pal.t.card = hex(0x1d1e21);
    pal.t.text = hex(0xf6f4ee);
    pal.t.text_secondary = hex(0xadaeb6);
    pal.t.control_off = hex(0x2a2b30);
    pal.kit = Kit::from_palette(PaletteSeed {
        bg: pal.t.card,
        fg: pal.t.text,
        accent: hex(ink.accent()),
    });
    pal.kit.c.bg_icon_button_contrast = hex(ink.accent());
    pal.kit.c.submit_fg = pal.t.bg;
    pal.kit.c.submit_icon = pal.t.bg;
    pal.kit.c.bg_button_neutral = hex(0x333439);
    let mut metrics = ButtonMetrics::kit(&pal.kit);
    metrics.large.height = 36.;
    metrics.large.padding_x = 18.;
    pal.kit.metrics.button = Some(metrics);
    pal
}

fn label(s: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(s.into())
        .font(TextStyle::new(size, weight))
        .color(color)
}

fn tool(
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

fn header(s: &State, w: f32, accent: Color, inset: f32, short: bool) -> El {
    // Don't put the brand under the native macOS window controls.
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
            true,
            compact,
            |s| switch_scene(s, DemoScene::Studio),
        ))
        .child(tool(
            "scene-analyst",
            "Incident Desk",
            "activity",
            false,
            compact,
            |s| switch_scene(s, DemoScene::Analyst),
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

fn sleeve(press: &Press, node: &Element, key: &str, side: f32) -> (El, Cover) {
    let string = |name: &str| match node.props.get(name) {
        Some(Value::Str(s)) => s.as_str(),
        _ => "",
    };
    let value = |name: &str, lo: i32, hi: i32| match node.props.get(name) {
        Some(Value::List(v)) => match v.first() {
            Some(Value::Num(n)) => (*n as i32).clamp(lo, hi),
            _ => lo,
        },
        _ => lo,
    };
    let plate = Plate {
        ink: Ink::parse(string("ink")),
        tilt: value("tilt", -35, 35),
        scale: value("scale", 30, 100),
        relief: value("relief", 0, 100),
    };
    let pressed = matches!(node.props.get("pressed"), Some(Value::Bool(true)));
    let accent = hex(plate.ink.accent());
    let title = string("title");
    let artist = string("artist");
    let small = mono(side * 0.021);
    let print = Cover {
        pixels: press.cover(plate),
        title: title.to_owned(),
        artist: artist.to_owned(),
    };
    let cover = print.view(&format!("{key}/print"), side);
    let radius = side * 0.15;
    let disc = el()
        .key(format!("{key}/disc"))
        .motion(rune::Spring::new(0.58, 0.04))
        .size(side * 0.96, side * 0.96)
        .pixels(press.vinyl())
        .absolute(side * 0.02, side * 0.02)
        .child(
            col()
                .size(radius * 2., radius * 2.)
                .radius(radius)
                .fill(accent)
                .absolute(side * 0.33, side * 0.33)
                .items_center()
                .justify_center()
                .gap(side * 0.016)
                .child(label("A", side * 0.044, 830., hex(0x141416)))
                .child(
                    el().size(side * 0.025, side * 0.025)
                        .radius(40.)
                        .fill(hex(0x111214)),
                )
                .child(text("RN—001").font(small).color(hex(0x141416))),
        )
        .rotate(if pressed { 0. } else { -1.6 })
        .scale(if pressed { 0.61 } else { 0.98 })
        .offset(if pressed { side * 0.198 } else { 0. }, 0.);
    let jacket = el()
        .key(format!("{key}/jacket"))
        .motion(rune::Spring::new(0.58, 0.04))
        .size(side, side)
        .absolute(0., 0.)
        .shadow(9., 22., hex(0x000000).alpha(0.46))
        .child(cover)
        .scale(if pressed { 0.61 } else { 1. })
        .offset(if pressed { -side * 0.192 } else { 0. }, 0.);
    let preview = col()
        .key(key.to_string())
        .w_full()
        .items_center()
        .justify_center()
        .role("img")
        .label(format!(
            "{title} by {artist} — {} in {}",
            if pressed { "vinyl" } else { "sleeve" },
            string("ink")
        ))
        .child(
            el().key(format!("{key}/proof"))
                .size(side, side)
                .child(disc)
                .child(jacket),
        );
    (preview, print)
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let (w, h) = cx.window_size();
    let ink = Ink::parse(&openui_rune::value_display(
        &s.ui.controller.state_value("$ink"),
    ));
    let accent = hex(ink.accent());
    let pal = skin(ink);
    let short = h < 730.;
    let margin = if w < 660. { 16. } else { 36. };
    let full = (w - margin * 2.).clamp(200., 1160.);
    let split = s.source_open && full >= 1060.;
    let source_w = if split { 320. } else { 0. };
    let stage_w = full - source_w;
    let available = if stage_w >= ROW_STACK_MIN_WIDTH {
        (stage_w - 32.) * 0.5
    } else {
        stage_w
    };
    let side = available.min((h - 242.).clamp(330., 570.));
    let first_cover = std::cell::OnceCell::new();
    let (doc, layer) = render_with(s, stage_w, &pal, &|node, key| {
        if node.name != "RecordSleeve" {
            return None;
        }
        let (preview, cover) = sleeve(&s.studio.press, node, key, side);
        first_cover.get_or_init(|| cover);
        Some(preview)
    });
    let mut prompt = row()
        .gap(10.)
        .w_full()
        .min_h(30.)
        .center_y()
        .child(icon("sparkles", 18., accent))
        .child(
            label(
                s.scene.prompt_line(),
                if w > 800. { 20. } else { 16. },
                530.,
                pal.t.text,
            )
            .grow(1.)
            .min_w(0.)
            .wrap(),
        );
    if let Some(cover) = first_cover.into_inner() {
        prompt = prompt.child(s.studio.export.button(cover, w < 650.));
    }
    let mut content = col().w(stage_w).min_w(0.).gap(14.);
    if s.source_open && !split {
        content = content.child(deck::source_pane(s, stage_w, 170., accent));
    }
    content = content.child(doc);
    let mut stage = row().gap(20.).w(full).child(content);
    if split {
        stage = stage.child(deck::source_pane(s, source_w - 20., side.max(485.), accent));
    }
    let mut root = col()
        .w_full()
        .h_full()
        .key("side-a")
        .fill(pal.t.bg)
        .child(header(s, w, accent, cx.titlebar_inset(), short))
        .child(el().w_full().h(1.).fill(hex(0x2a2b2f)));
    if s.net_open || s.transport.is_some() {
        root = root.child(
            el().w_full()
                .px(margin)
                .pt(8.)
                .child(net_row(s, &pal.kit, true)),
        );
    }
    root = root
        .child(
            col()
                .grow(1.)
                .min_h(0.)
                .shrink()
                .w_full()
                .items_center()
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    col()
                        .w(full)
                        .py(if short { 9. } else { 22. })
                        .gap(if short { 9. } else { 18. })
                        .child(prompt)
                        .child(stage),
                ),
        )
        .child(deck::transport(s, w, accent));
    rune_kit::root(root, layer)
}

// Reproducible visual checkpoints use the same push / merge / view path.
pub fn streaming(s: &mut State) {
    switch_scene(s, DemoScene::Studio);
    push_up_to(s, PROGRAM.find("radius =").unwrap());
    s.phase = Phase::Held;
}
pub fn complete(s: &mut State) {
    switch_scene(s, DemoScene::Studio);
    push_up_to(s, PROGRAM.len());
    s.phase = Phase::Done;
}
pub fn edited(s: &mut State) {
    complete(s);
    s.ui.controller.apply_edit(PATCH);
    s.ui.sync_edits();
    s.edit_applied = true;
}
pub fn vinyl(s: &mut State) {
    edited(s);
    s.ui.controller.write("$pressed", Value::Bool(true));
    s.ui.sync_edits();
}
pub fn source(s: &mut State) {
    edited(s);
    s.source_open = true;
}
