//! Structured card blocks and parent-rendered card item components.

use openui_lang::{Element, Value};
use rune::{Color, El, col, el as rune_el, row};

use super::content::{ImgFit, image_place};
use super::forms::submit;
use super::layout::{apply_layout, gap_of};
use super::palette::{body, heading};
use super::{
    Palette, Viewport, elems, node_key, plan_of, prop_elem, render_named, s, sibling_keys,
};
use crate::HostState;

pub(super) fn render_card_block<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let items = elems(el, "items");
    let ikeys = sibling_keys(key, &items);
    let layout_row = s(el, "layout").contains("row");
    let mut c = if layout_row {
        let mut r = row().key(key.to_string()).w_full().gap(gap_of(el));
        // `responsive=false` opts out of wrapping: items stay on one
        // row (and may overflow the container rather than reflow).
        // Unset keeps the historical wrapping row.
        if card_wrap_enabled(el) {
            r = r.flex_wrap();
        }
        apply_layout(r, el)
    } else {
        col().key(key.to_string()).w_full().gap(gap_of(el))
    };
    // A block-level `action` plan runs when any card is pressed
    // (through the same validation-gated submit path as buttons).
    // Nested pressables inside a card (e.g. a Composite footer
    // button) keep their own handlers: Rune hit-testing prefers the
    // innermost pressable.
    let action = plan_of(el);
    let form = vp.form.clone();
    for (i, item) in items.into_iter().enumerate() {
        let rendered = if crate::registry::in_catalog(&item.name)
            && crate::registry::support(&item.name) == crate::registry::Support::ViaParent
        {
            render_card_item::<S>(item, pal, ui, &ikeys[i], vp)
        } else {
            render_named::<S>(item, pal, ui, &ikeys[i], i, vp)
        };
        let rendered = match &action {
            Some(plan) => {
                let plan = plan.clone();
                let form_c = form.clone();
                rune_el()
                    .key(format!("{}/press", ikeys[i]))
                    // No label: Rune then keeps the card's content in the
                    // accessibility tree and names the button from it.
                    .role("button")
                    .focusable(true)
                    .w_full()
                    .on_press(move |st: &mut S| {
                        submit(st.openui(), form_c.as_deref(), "", Some(&plan));
                    })
                    .child(rendered)
            }
            None => rendered,
        };
        c = c.child(rendered);
    }
    c
}

/// Whether a row-layout card block may wrap (`responsive` prop;
/// explicit `false` disables wrapping, unset wraps).
pub(super) fn card_wrap_enabled(el: &Element) -> bool {
    !matches!(el.props.get("responsive"), Some(Value::Bool(false)))
}

fn render_card_item<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let mut c = col()
        .key(key.to_string())
        .w_full()
        .padding(12.0)
        .gap(8.0)
        .radius(10.0)
        .fill(pal.t.card);
    let render_one = |c: El, kid: &Element, kk: &str, vp: &mut Viewport| -> El {
        c.child(render_named::<S>(kid, pal, ui, kk, 0, vp))
    };
    match el.name.as_str() {
        "SnippetCardItem" => {
            c = c.fill(pal.t.control_off);
            if let Some(lhs) = prop_elem(el, "lhs") {
                c = render_one(c, lhs, &node_key(key, lhs, 0, 0), vp);
            }
            if let Some(rhs) = prop_elem(el, "rhs") {
                c = render_one(c, rhs, &node_key(key, rhs, 0, 0), vp);
            }
        }
        "OverviewCardItem" => {
            if let Some(top) = prop_elem(el, "top") {
                c = render_one(c, top, &node_key(key, top, 0, 0), vp);
            }
            if let Some(bottom) = prop_elem(el, "bottom") {
                c = render_one(c, bottom, &node_key(key, bottom, 0, 0), vp);
            }
        }
        "ContextCardItem" => {
            let bg = s(el, "bgColor");
            let hex = bg.strip_prefix('#').unwrap_or(&bg);
            if hex.len() == 6
                && let Ok(v) = u32::from_str_radix(hex, 16)
            {
                c = c.fill(Color {
                    r: ((v >> 16) & 0xff) as f32 / 255.0,
                    g: ((v >> 8) & 0xff) as f32 / 255.0,
                    b: (v & 0xff) as f32 / 255.0,
                    a: 1.0,
                });
            }
            let bg_src = s(el, "bgImageSrc");
            if !bg_src.is_empty() {
                c = c.child(
                    image_place(
                        pal,
                        ui,
                        &bg_src,
                        &s(el, "bgImageAlt"),
                        &format!("{key}/bgimg"),
                        ImgFit::Fill,
                    )
                    .w_full()
                    .h(110.0),
                );
            }
            if !s(el, "title").is_empty() {
                c = c.child(heading(pal, s(el, "title")));
            }
            if !s(el, "body").is_empty() {
                c = c.child(body(pal, s(el, "body")));
            }
        }
        "VisualCardItem" => {
            let bg_src = s(el, "bgImageSrc");
            if !bg_src.is_empty() {
                c = c.child(
                    image_place(
                        pal,
                        ui,
                        &bg_src,
                        &s(el, "bgImageAlt"),
                        &format!("{key}/bgimg"),
                        ImgFit::Fill,
                    )
                    .w_full()
                    .h(110.0),
                );
            }
            if let Some(b) = prop_elem(el, "body") {
                c = render_one(c, b, &node_key(key, b, 0, 0), vp);
            }
            if let Some(t) = prop_elem(el, "tag") {
                c = render_one(c, t, &node_key(key, t, 0, 0), vp);
            }
        }
        "CompositeCardItem" => {
            if let Some(h) = prop_elem(el, "header") {
                c = render_one(c, h, &node_key(key, h, 0, 0), vp);
            }
            let body_kids = elems(el, "body");
            let bkeys = sibling_keys(key, &body_kids);
            for (i, kid) in body_kids.into_iter().enumerate() {
                c = c.child(render_named::<S>(kid, pal, ui, &bkeys[i], i, vp));
            }
            if let Some(Value::Map(footer)) = el.props.get("footer") {
                let mut fr = row().w_full().gap(8.0).center_y();
                if let Some(price) = footer.get("price")
                    && let Value::Element(pe) = price
                {
                    // A block price element is w_full by default;
                    // let it shrink beside the footer button.
                    fr = fr.child(
                        render_named::<S>(pe, pal, ui, &node_key(key, pe.as_ref(), 0, 0), 0, vp)
                            .shrink()
                            .min_w(0.0),
                    );
                }
                if let Some(Value::Element(be)) = footer.get("button") {
                    fr = fr.child(render_named::<S>(
                        be,
                        pal,
                        ui,
                        &node_key(key, be.as_ref(), 0, 0),
                        0,
                        vp,
                    ));
                }
                c = c.child(fr);
            }
        }
        _ => {}
    }
    c
}
