//! Side A: the host supplies one additional, pure display component.
//! Navigation and transport are host chrome. The entire workspace inside
//! it, including the layout and every edit and action, comes over the wire.
mod art;
mod deck;
mod print;
use print::{Cover, Export};

use super::{Controller, DemoScene, Mode, Phase, State, net_row, push_up_to, switch_scene};
use crate::showcase::{header, hex, icon, label, mono, skin, source_pane};
use art::{Ink, Plate, Press};
use openui_lang::{Element, Library, Value};
use openui_rune::render::{ROW_STACK_MIN_WIDTH, render_with};
use rune::{Cx, El, ScrollSpec, Tx, col, el, row, text};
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
        crate::showcase::extended(&[("RecordSleeve", include_str!("record.json"))])
    });
    Controller::with_library(LIB.clone())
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
    let pal = skin(accent);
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
        content = content.child(source_pane(s, stage_w, 170., accent));
    }
    content = content.child(doc);
    let mut stage = row().gap(20.).w(full).child(content);
    if split {
        stage = stage.child(source_pane(s, source_w - 20., side.max(485.), accent));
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
