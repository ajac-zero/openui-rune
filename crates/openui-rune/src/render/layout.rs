//! Structural layout containers: stacks, cards, tabs, accordions, steps, and carousels.

use openui_lang::{Element, Value};
use rune::tok::type_;
use rune::{Color, El, Spring, col, el as rune_el, row};

use super::palette::{badge_txt, heading, muted, txt};
use super::{
    Palette, Viewport, children, collect_elems, elems, render_children, render_named, s,
    sibling_keys, truthy,
};
use crate::HostState;

/// Available width (px) below which a `Stack(..., "row")` lays its
/// children out vertically instead of side-by-side, so narrow panes
/// never clip horizontally. Hosts pass the generated pane's real
/// width via [`super::render`] or [`super::render_with`]; a width of `0`
/// means "unknown" and keeps the side-by-side row.
pub const ROW_STACK_MIN_WIDTH: f32 = 740.0;

fn stack(kids: Vec<El>, fill_height: &[bool], direction_row: bool, gap: f32, key: &str) -> El {
    let mut base = if direction_row { row() } else { col() };
    base = base.key(key.to_string()).gap(gap).w_full();
    for (i, k) in kids.into_iter().enumerate() {
        base = if direction_row {
            // Flex child: share the row's width equally instead of
            // letting a `w_full()` child (Card, charts, tables…)
            // claim the whole row width and push siblings off-edge.
            // The wrapper shrinks to `min_w(0)`; the child keeps its
            // own width inside the wrapper. Card/Stack children also
            // fill the wrapper's stretched height, so side-by-side
            // KPI cards align on both edges (only in the horizontal
            // layout — a flipped vertical stack never marks fill).
            let k = if fill_height.get(i).copied().unwrap_or(false) {
                k.h_full()
            } else {
                k
            };
            // Keep the flex slot with its component, not its index. A
            // streamed sibling can be inserted ahead of a focused field.
            let mut slot = col().grow(1.0).shrink().min_w(0.0);
            if let Some(id) = k.key_ref() {
                slot = slot.key(format!("slot:{id}"));
            }
            base.child(slot.child(k))
        } else {
            base.child(k)
        };
    }
    base
}

/// Map Stack/Card `align` / `justify` / `wrap` props onto Rune flex
/// layout. Unknown values leave the default (stretch/start).
pub(super) fn apply_layout(base: El, el: &Element) -> El {
    let mut base = base;
    base = match s(el, "align").as_str() {
        "center" => base.items_center(),
        "end" => base.items_end(),
        "stretch" => base.items_stretch(),
        "baseline" => base.items_baseline(),
        "start" => base.items_start(),
        _ => base,
    };
    base = match s(el, "justify").as_str() {
        "center" => base.justify_center(),
        "end" => base.justify_end(),
        "between" | "space-between" => base.justify_between(),
        "start" => base.justify_start(),
        _ => base,
    };
    if truthy(el, "wrap") {
        base = base.flex_wrap();
    }
    base
}

pub(super) fn gap_of(el: &Element) -> f32 {
    match s(el, "gap").as_str() {
        "none" => 0.0,
        "xs" => 4.0,
        "s" => 8.0,
        "l" => 16.0,
        "xl" => 24.0,
        "2xl" => 32.0,
        other => other.parse().unwrap_or(12.0),
    }
}

pub(super) fn render_stack<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let child_elems = children(el);
    // Direct Card/Stack children fill the stretched row
    // height (equal-height KPI cards); deeper descendants
    // keep auto height so column stacks never overflow.
    let fill_height: Vec<bool> = child_elems
        .iter()
        .map(|c| c.name == "Card" || c.name == "Stack")
        .collect();
    let kids = render_children::<S>(&child_elems, pal, ui, key, vp);
    // Responsive horizontal stack: a row stack on a narrow
    // pane lays out vertically (children keep full width),
    // so side-by-side content never clips horizontally.
    // Width `0` keeps the plain row.
    let is_row =
        s(el, "direction") == "row" && (vp.width <= 0.0 || vp.width >= ROW_STACK_MIN_WIDTH);
    let mut laid = apply_layout(stack(kids, &fill_height, is_row, gap_of(el), key), el);
    // Wide row stacks stretch children to equal height by
    // default (unless the program chose an explicit align),
    // so side-by-side cards align on both edges.
    if is_row && s(el, "align").is_empty() {
        laid = laid.items_stretch();
    }
    laid
}

pub(super) fn render_card<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let kids = render_children::<S>(&children(el), pal, ui, key, vp);
    let mut c = if s(el, "direction") == "row" {
        row()
    } else {
        col()
    };
    c = c
        .key(key.to_string())
        .w_full()
        .padding(16.0)
        .gap(gap_of(el))
        .radius(12.0)
        .clip_fade(0., 0., 0., 12.);
    c = c.fill(if s(el, "variant") == "clear" {
        Color::TRANSPARENT
    } else {
        pal.t.card
    });
    for k in kids {
        c = c.child(k);
    }
    apply_layout(c, el)
}

pub(super) fn render_card_header(pal: &Palette, el: &Element, key: &str) -> El {
    let mut c = col().key(key.to_string()).w_full().gap(2.0);
    if !s(el, "title").is_empty() {
        c = c.child(heading(pal, s(el, "title")));
    }
    if !s(el, "subtitle").is_empty() {
        c = c.child(muted(pal, s(el, "subtitle")));
    }
    c
}

pub(super) fn render_inline_header(pal: &Palette, el: &Element, key: &str) -> El {
    let mut c = col()
        .key(key.to_string())
        .w_full()
        .gap(2.0)
        .child(heading(pal, s(el, "heading")));
    if !s(el, "description").is_empty() {
        c = c.child(muted(pal, s(el, "description")));
    }
    c
}

pub(super) fn render_separator(pal: &Palette, el: &Element, key: &str) -> El {
    if s(el, "orientation") == "vertical" {
        rune_el()
            .key(key.to_string())
            .w(1.0)
            .h_full()
            .min_h(12.0)
            .fill(pal.t.separator)
    } else {
        rune_el()
            .key(key.to_string())
            .w_full()
            .h(1.0)
            .fill(pal.t.separator)
    }
}

pub(super) fn render_steps(pal: &Palette, el: &Element, key: &str) -> El {
    let mut c = col().key(key.to_string()).w_full().gap(10.0);
    for (i, item) in elems(el, "items").into_iter().enumerate() {
        let mut r = row().w_full().gap(10.0);
        r = r.child(
            rune_el()
                .key(format!("{key}/step-dot#{i}"))
                .size(22.0, 22.0)
                .radius(11.0)
                .center()
                .fill(pal.accent(0))
                .child(badge_txt(
                    pal,
                    format!("{}", i + 1),
                    type_::LABEL,
                    Color::WHITE,
                )),
        );
        let mut tc = col()
            .gap(1.0)
            .child(txt(pal, s(item, "title"), type_::LABEL, pal.t.text));
        if !s(item, "details").is_empty() {
            tc = tc.child(muted(pal, s(item, "details")));
        }
        c = c.child(r.child(tc));
    }
    c
}

pub(super) fn render_buttons<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let mut r = if s(el, "direction") == "column" {
        col()
    } else {
        row()
    };
    r = r
        .key(key.to_string())
        .w_full()
        .gap(8.0)
        .motion(Spring::new(0.19, 0.));
    let buttons = elems(el, "buttons");
    let bkeys = sibling_keys(key, &buttons);
    for (i, b) in buttons.into_iter().enumerate() {
        r = r.child(render_named::<S>(b, pal, ui, &bkeys[i], i, vp));
    }
    r
}

pub(super) fn render_accordion<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let mut c = col().key(key.to_string()).w_full().gap(6.0);
    let acc_items = elems(el, "items");
    let acc_keys = sibling_keys(key, &acc_items);
    for (i, item) in acc_items.into_iter().enumerate() {
        let ikey = acc_keys[i].clone();
        let open_key = ikey.clone();
        let open = ui.accordion_open.contains(&open_key);
        let trig = s(item, "trigger");
        let ck = format!("{ikey}/toggle");
        let ok2 = open_key.clone();
        let mut cc = col()
            .key(ikey.clone())
            .w_full()
            .radius(8.0)
            .fill(pal.t.card)
            .padding(10.0)
            .gap(8.0);
        let btn = rune_el()
            .key(ck.clone())
            .role("button")
            .label(trig.clone())
            .focusable(true)
            .w_full()
            .py(4.0)
            .on_press(move |st: &mut S| {
                let s2 = ok2.clone();
                let u = st.openui();
                if !u.accordion_open.remove(&s2) {
                    u.accordion_open.insert(s2);
                }
            })
            .child(txt(
                pal,
                format!("{} {}", if open { "-" } else { "+" }, trig),
                type_::LABEL,
                pal.t.text,
            ));
        cc = cc.child(btn);
        if open {
            let kids = elems(item, "content");
            let kkeys = sibling_keys(&ikey, &kids);
            for (j, kid) in kids.into_iter().enumerate() {
                cc = cc.child(render_named::<S>(kid, pal, ui, &kkeys[j], j, vp));
            }
        }
        c = c.child(cc);
    }
    c
}

pub(super) fn render_tabs<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let items = elems(el, "items");
    let stored = ui.tabs.get(key);
    let active = items
        .iter()
        .map(|i| s(i, "value"))
        .find(|v| stored.is_some_and(|x| x == v))
        .or_else(|| items.first().map(|i| s(i, "value")))
        .unwrap_or_default();
    let mut c = col().key(key.to_string()).w_full().gap(8.0);
    let mut bar = row().w_full().gap(6.0);
    for (i, item) in items.iter().enumerate() {
        let v = s(item, "value");
        let is_active = v == active;
        let kk = key.to_string();
        let vv = v.clone();
        let tab = rune_el()
            .key(format!("{key}/tab#{i}"))
            .role("button")
            .label(s(item, "trigger"))
            .focusable(true)
            .px(12.0)
            .py(6.0)
            .radius(8.0)
            .fill(if is_active {
                pal.kit.c.bg_icon_button_contrast
            } else {
                pal.t.control_off
            })
            .on_press(move |st: &mut S| {
                st.openui().tabs.insert(kk.clone(), vv.clone());
            })
            .child(txt(
                pal,
                s(item, "trigger"),
                type_::LABEL,
                if is_active {
                    pal.kit.c.submit_fg
                } else {
                    pal.t.text
                },
            ));
        bar = bar.child(tab);
    }
    c = c.child(bar);
    for (i, item) in items.iter().enumerate() {
        if s(item, "value") == active {
            let ikey = {
                let items2 = elems(el, "items");
                sibling_keys(key, &items2)[i].clone()
            };
            let mut pane = col().key(format!("{ikey}/pane")).w_full().gap(8.0);
            let kids = elems(item, "content");
            let kkeys = sibling_keys(&ikey, &kids);
            for (j, kid) in kids.into_iter().enumerate() {
                pane = pane.child(render_named::<S>(kid, pal, ui, &kkeys[j], j, vp));
            }
            c = c.child(pane);
        }
    }
    c
}

pub(super) fn render_carousel<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    // Pages arrive either as a list of element lists (one list per page)
    // or as a flat list of elements (one element per page).
    let mut pages: Vec<Vec<&Element>> = Vec::new();
    if let Some(Value::List(items)) = el.props.get("children") {
        for it in items {
            match it {
                Value::List(kids) => {
                    let mut v = Vec::new();
                    for kid in kids {
                        collect_elems(kid, &mut v);
                    }
                    pages.push(v);
                }
                Value::Element(e) => pages.push(vec![e.as_ref()]),
                _ => {}
            }
        }
    }
    let mut c = col().key(key.to_string()).w_full().gap(8.0);
    if pages.is_empty() {
        return c.child(muted(pal, "No pages").key(format!("{key}/empty")));
    }
    let idx = ui
        .carousel
        .get(key)
        .copied()
        .unwrap_or(0)
        .min(pages.len() - 1);
    let page_prefix = format!("{key}/page#{idx}");
    let mut page = col().key(page_prefix.clone()).w_full().gap(8.0);
    // Canonical-walk parity: the walk flattens the nested page lists
    // into one element order, so page children are keyed by their
    // flattened position (no `page#` segment). Draft identity then
    // survives paging instead of depending on the active page index.
    let flat: Vec<&Element> = pages.iter().flat_map(|p| p.iter().copied()).collect();
    let flat_keys = sibling_keys(key, &flat);
    let start = pages[..idx].iter().map(|p| p.len()).sum::<usize>();
    let kids = &pages[idx];
    for (j, kid) in kids.iter().enumerate() {
        page = page.child(render_named::<S>(
            kid,
            pal,
            ui,
            &flat_keys[start + j],
            j,
            vp,
        ));
    }
    c = c.child(page);
    let variant = s(el, "variant");
    let show_arrows = variant.contains("arrow") || !variant.contains("dot");
    let show_dots = variant.contains("dot") || !variant.contains("arrow");
    let mut controls = row()
        .key(format!("{key}/controls"))
        .w_full()
        .gap(8.0)
        .center_y();
    let map_key = key.to_string();
    let nav = |controls: El, glyph: &str, label: &str, target: usize, kk: String| -> El {
        let mk = map_key.clone();
        controls.child(
            rune_el()
                .key(kk)
                .role("button")
                .label(label.to_string())
                .focusable(true)
                .px(10.0)
                .py(4.0)
                .radius(8.0)
                .fill(pal.t.control_off)
                .on_press(move |st: &mut S| {
                    st.openui().carousel.insert(mk.clone(), target);
                })
                .child(badge_txt(pal, glyph.to_string(), type_::LABEL, pal.t.text)),
        )
    };
    if show_arrows && pages.len() > 1 {
        controls = nav(
            controls,
            "<",
            "Previous page",
            idx.saturating_sub(1),
            format!("{key}/prev"),
        );
    }
    if show_dots && pages.len() > 1 {
        let mut dots = row()
            .key(format!("{key}/dots"))
            .gap(6.0)
            .center_y()
            .grow(1.0);
        for i in 0..pages.len() {
            let dk = format!("{key}/dot#{i}");
            let dk2 = map_key.clone();
            let active = i == idx;
            dots = dots.child(
                rune_el()
                    .key(dk)
                    .role("button")
                    .label(format!("Page {}", i + 1))
                    .focusable(true)
                    .size(22.0, 22.0)
                    .radius(11.0)
                    .center()
                    .fill(if active {
                        pal.accent(0)
                    } else {
                        pal.t.control_off
                    })
                    .on_press(move |st: &mut S| {
                        st.openui().carousel.insert(dk2.clone(), i);
                    })
                    .child(badge_txt(
                        pal,
                        format!("{}", i + 1),
                        type_::LABEL,
                        if active { Color::WHITE } else { pal.t.text },
                    )),
            );
        }
        controls = controls.child(dots);
    }
    if show_arrows && pages.len() > 1 {
        controls = nav(
            controls,
            ">",
            "Next page",
            (idx + 1).min(pages.len() - 1),
            format!("{key}/next"),
        );
    }
    if show_arrows || show_dots {
        c = c.child(controls);
    }
    c
}
