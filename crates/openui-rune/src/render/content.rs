//! Text, Markdown, code blocks, callouts, tags, icons, metrics, media, and lists.

use openui_lang::{Element, Value};
use rune::tok::type_;
use rune::{Color, El, col, el as rune_el, row};
use rune_kit::ControlSize;

use super::forms::{ButtonSpec, kit_button, submit};
use super::palette::{
    body, glyph_or_note, icon_name_prop, icon_size_of, icon_variant_color, inline_txt, muted,
    note_panel, token_mono, txt,
};
use super::{
    Palette, Viewport, elems, num, plan_of, prop_elem, render_named, resolved, resolved_truthy, s,
    sibling_keys, truthy,
};
use crate::{HostState, value_display};

pub(super) fn render_text_content(pal: &Palette, el: &Element, key: &str) -> El {
    let size = s(el, "size");
    let style = if size.contains("large") {
        rune::TextStyle::new(20.0, if size.contains("heavy") { 700.0 } else { 600.0 })
    } else if size == "small" || size == "small-heavy" {
        rune::TextStyle::new(12.0, if size.contains("heavy") { 600.0 } else { 400.0 })
    } else {
        type_::BODY
    };
    txt(pal, s(el, "text"), style, pal.t.text)
        .key(key.to_string())
        .wrap_greedy()
        .reveal(0.12)
}

pub(super) fn render_text_pair(pal: &Palette, el: &Element, key: &str) -> El {
    let big = s(el, "size") == "lg";
    let style = rune::TextStyle::new(
        if big { 17.0 } else { 13.5 },
        if el.name == "BoldText" { 650.0 } else { 400.0 },
    );
    let value_color = if s(el, "variant") == "subtle" {
        pal.t.text_secondary
    } else {
        pal.t.text
    };
    let mut c = col().key(key.to_string()).w_full().gap(1.0).child(txt(
        pal,
        s(el, "value"),
        style,
        value_color,
    ));
    if !s(el, "subtext").is_empty() {
        c = c.child(muted(pal, s(el, "subtext")));
    }
    c
}

pub(super) fn render_markdown<S: HostState + 'static>(
    pal: &Palette,
    el: &Element,
    key: &str,
) -> El {
    // `variant` selects the body text size (compact/small and
    // large tokens); anything else uses the kit default body
    // style. Links are clickable (Tab stops, Enter/Space or
    // pointer): a click is recorded through the same host
    // allowlist path as `@OpenUrl`
    // (`Controller::note_link_clicked`) and never opens
    // anything by itself. The kit's default link context
    // menu (which would open http(s) destinations in the
    // system browser) is explicitly disabled.
    let mut style = rune_kit::MarkdownStyle::from_kit(&pal.kit);
    let variant = s(el, "variant");
    if variant.contains("compact") || matches!(variant.as_str(), "sm" | "small") {
        style = style.body_font(rune::TextStyle::new(12.5, 400.0));
    } else if variant.contains("large") || matches!(variant.as_str(), "lg") {
        style = style.body_font(rune::TextStyle::new(17.0, 400.0));
    }
    rune_kit::Markdown::new(s(el, "textMarkdown"))
        .key(key.to_string())
        .on_link::<S>(move |st: &mut S, url: &str| {
            st.openui().controller.note_link_clicked(url);
        })
        .link_menu(false)
        .render(&style)
}

pub(super) fn render_code_block(pal: &Palette, el: &Element, key: &str) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .padding(12.0)
        .radius(8.0)
        .fill(pal.t.control_off)
        .child(txt(
            pal,
            format!("// {}", s(el, "language")),
            token_mono(),
            pal.t.text_secondary,
        ))
        .child(txt(pal, s(el, "codeString"), token_mono(), pal.t.text))
}

pub(super) fn render_callout(
    pal: &Palette,
    ui: &crate::OpenUiState,
    el: &Element,
    key: &str,
) -> El {
    if !resolved_truthy(ui, el, "visible") && (el.props.contains_key("visible")) {
        return rune_el().key(key.to_string()).size(1.0, 1.0);
    }
    let variant = s(el, "variant");
    let acc = match variant.as_str() {
        "error" | "danger" => pal.accent(2),
        "success" => pal.accent(4),
        "warning" => pal.accent(3),
        _ => pal.accent(0),
    };
    let title = s(el, "title");
    let desc = s(el, "description");
    let mut c = col()
        .key(key.to_string())
        .role("alert")
        .w_full()
        .padding(12.0)
        .gap(4.0)
        .radius(10.0)
        .fill(acc.alpha(0.16));
    if !title.is_empty() {
        c = c.child(txt(pal, title, type_::LABEL, pal.t.text));
    }
    if !desc.is_empty() {
        c = c.child(body(pal, desc));
    }
    c
}

pub(super) fn render_tag(pal: &Palette, ui: &crate::OpenUiState, el: &Element, key: &str) -> El {
    let variant = s(el, "variant");
    let acc = match variant.as_str() {
        "danger" => pal.accent(2),
        "success" => pal.accent(4),
        "warning" => pal.accent(3),
        "info" => pal.accent(0),
        _ => pal.t.control_off,
    };
    let (px, py, font) = match s(el, "size").as_str() {
        "sm" | "small" => (6.0, 2.0, type_::MONO_CAPTION),
        "lg" | "large" => (12.0, 6.0, type_::BODY),
        _ => (8.0, 3.0, type_::LABEL),
    };
    let glyph_size = match s(el, "size").as_str() {
        "sm" | "small" => 14.0,
        "lg" | "large" => 20.0,
        _ => 16.0,
    };
    let mut inner = row().key(format!("{key}/inner")).gap(4.0).center_y();
    let iname = icon_name_prop(el);
    if !iname.is_empty() {
        inner = inner.child(glyph_or_note(
            ui,
            pal,
            &iname,
            glyph_size,
            pal.t.text,
            &format!("{key}/icon"),
        ));
    }
    inner = inner.child(txt(pal, s(el, "text"), font, pal.t.text));
    rune_el()
        .key(key.to_string())
        .role("status")
        .label(s(el, "text"))
        .px(px)
        .py(py)
        .radius(999.0)
        .fill(acc.alpha(0.25))
        .child(inner)
}

pub(super) fn render_tag_block(pal: &Palette, el: &Element, key: &str) -> El {
    let mut r = row().key(key.to_string()).w_full().gap(6.0);
    if let Some(Value::List(tags)) = el.props.get("tags") {
        for (i, t) in tags.iter().enumerate() {
            r = r.child(
                rune_el()
                    .key(format!("{key}/tag#{i}"))
                    .px(8.0)
                    .py(3.0)
                    .radius(999.0)
                    .fill(pal.t.control_off)
                    .child(txt(pal, value_display(t), type_::LABEL, pal.t.text)),
            );
        }
    }
    r
}

pub(super) fn render_icon(pal: &Palette, ui: &crate::OpenUiState, el: &Element, key: &str) -> El {
    let name = resolved(ui, el, "name")
        .map(|v| value_display(&v))
        .unwrap_or_default();
    // `category` names an icon set upstream; Lucide is the only
    // bundled set, so it is accepted but does not change lookup.
    let _category = resolved(ui, el, "category");
    if ui.controller.incomplete_literal(&name) {
        rune_el().key(key.to_owned()).size(20., 20.)
    } else if name.is_empty() {
        note_panel(pal, "Icon element without a name", key)
    } else {
        match crate::icons::icon_el(&name, 20.0, pal.t.text) {
            Some(g) => g.key(key.to_string()).label(format!("Icon {name}")),
            None => note_panel(pal, &format!("Unknown icon: {name}"), key),
        }
    }
}

pub(super) fn render_icon_text(
    pal: &Palette,
    ui: &crate::OpenUiState,
    el: &Element,
    key: &str,
) -> El {
    let vertical = s(el, "layout").contains("col");
    let mut r = if vertical { col() } else { row() }
        .key(key.to_string())
        .w_full()
        .gap(8.0)
        .center_y();
    let iname = icon_name_prop(el);
    if !iname.is_empty() {
        r = r.child(glyph_or_note(
            ui,
            pal,
            &iname,
            icon_size_of(&s(el, "iconSize"), 18.0),
            icon_variant_color(pal, &s(el, "iconVariant")),
            &format!("{key}/icon"),
        ));
    }
    let mut c = col().gap(1.0);
    if !vertical {
        c = c.grow(1.).shrink().min_w(0.);
    }
    c = c.child(txt(
        pal,
        s(el, "title"),
        if truthy(el, "bold") {
            type_::LABEL
        } else {
            type_::BODY
        },
        pal.t.text,
    ));
    if !s(el, "subtitle").is_empty() {
        c = c.child(muted(pal, s(el, "subtitle")));
    }
    r.child(c)
}

pub(super) fn render_metric_indicator(pal: &Palette, el: &Element, key: &str) -> El {
    // Glyph follows direction; color follows sentiment when
    // the trend carries one — a *rising* latency or error
    // rate is bad news and must not render green just for
    // pointing up. Without sentiment, legacy behavior keeps
    // up=green / down=red.
    let (direction, sentiment) = trend_parts(el);
    let glyph = match direction.as_str() {
        "up" | "increase" | "upward" => "▲ ",
        "down" | "decrease" | "downward" => "▼ ",
        "positive" => "▲ ",
        "negative" => "▼ ",
        _ => "",
    };
    let glyph_color = match sentiment.as_str() {
        "negative" | "bad" | "warning" | "down" | "decrease" => pal.accent(2),
        "positive" | "good" | "up" | "increase" => pal.accent(4),
        _ => match direction.as_str() {
            "up" | "positive" | "increase" | "upward" => pal.accent(4),
            "down" | "negative" | "decrease" | "downward" => pal.accent(2),
            _ => pal.t.text,
        },
    };
    let mut r = row()
        .key(key.to_string())
        .w_full()
        .gap(8.0)
        .center_y()
        .child(inline_txt(
            pal,
            format!("{glyph}{}", s(el, "value")),
            rune::TextStyle::new(16.0, 650.0),
            if glyph.is_empty() {
                pal.t.text
            } else {
                glyph_color
            },
        ));
    if el.name == "MetricIndicatorWithStrikethrough" && !s(el, "previousValue").is_empty() {
        r = r.child(inline_txt(
            pal,
            s(el, "previousValue"),
            type_::BODY,
            pal.t.text_secondary,
        ));
    }
    if !s(el, "subtext").is_empty() {
        r = r.child(
            inline_txt(pal, s(el, "subtext"), type_::BODY, pal.t.text_secondary)
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
    }
    r
}

pub(super) fn render_image_gallery<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &Viewport,
) -> El {
    let mut c = row().key(key.to_string()).w_full().gap(8.0).flex_wrap();
    if let Some(Value::List(imgs)) = el.props.get("images") {
        // A short captioned album gets a large preview and an
        // interactive strip. Bare URL lists keep the wrapping grid.
        if let Some(album) = captioned_album::<S>(imgs, pal, ui, key, vp.width) {
            return album;
        }
        for (i, im) in imgs.iter().enumerate() {
            let (src, alt) = match im {
                Value::Map(m) => (
                    m.get("src").map(value_display).unwrap_or_default(),
                    m.get("alt").map(value_display).unwrap_or_default(),
                ),
                Value::Element(e) => (s(e, "src"), s(e, "alt")),
                Value::Str(x) => (x.clone(), String::new()),
                other => (value_display(other), String::new()),
            };
            c = c.child(
                image_place(pal, ui, &src, &alt, &format!("{key}/img#{i}"), ImgFit::Fill)
                    .size(140.0, 100.0),
            );
        }
    }
    c
}

/// The pinned schema types `trend` as an object; read its direction
/// word from the map (a plain string trend is also accepted for
/// robustness, though the runtime's schema validation drops those).
/// `(direction, sentiment)` from a trend prop: a string trend is a
/// direction with legacy sentiment; a map may carry both keys
/// (`{direction: "up", sentiment: "negative"}` = rising, bad).
fn trend_parts(el: &Element) -> (String, String) {
    match el.props.get("trend") {
        Some(Value::Str(t)) => (t.clone(), String::new()),
        Some(Value::Map(m)) => {
            let get = |k: &str| m.get(k).map(value_display).unwrap_or_default();
            let direction = ["direction", "trend", "type", "value"]
                .iter()
                .map(|k| get(k))
                .find(|v| !v.is_empty())
                .unwrap_or_default();
            (direction, get("sentiment"))
        }
        _ => (String::new(), String::new()),
    }
}

/// How a decoded image is fitted into its placement box: `Contain`
/// letterboxes (`Fit`, aspect preserved, never cropped or stretched)
/// for hero/large images; `Fill` crops for small fixed thumbs.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum ImgFit {
    Fill,
    Contain,
}

/// A native, reduced-motion-aware activity indicator. No timers or host
/// state: the cycle disappears with the loading element.
fn loading_image(pal: &Palette, key: &str, alt: &str) -> El {
    use rune::{Cycle, DotCycle, DotCycleDot};
    const fn dot(x: f32, phase: f32) -> DotCycleDot {
        DotCycleDot {
            x,
            y: 10.,
            size: 4.,
            radius: 2.,
            still: 0.7,
            cycle: Some(Cycle {
                period: 1.,
                phase,
                stops: &[(0., 0.25), (0.3, 1.), (0.6, 0.25), (1., 0.25)],
                still: 0.7,
                fps: 24.,
            }),
        }
    }
    const DOTS: &[DotCycleDot] = &[dot(2., 0.4), dot(10., 0.2), dot(18., 0.)];
    rune_el()
        .key(key.to_owned())
        .role("status")
        .label(if alt.is_empty() {
            "Loading image".to_owned()
        } else {
            format!("Loading image: {alt}")
        })
        .center()
        .radius(8.)
        .fill(pal.t.control_off)
        .child(rune_el().size(24., 24.).dot_cycle(DotCycle {
            view: 24.,
            color: pal.accent(0),
            fps: 24.,
            dots: DOTS,
            essential: false,
        }))
}

/// One image placement: real pixels when the host policy allowed the
/// fetch and decode finished, otherwise an honest loading / blocked /
/// failed panel that keeps the alt text.
pub(super) fn image_place(
    pal: &Palette,
    ui: &crate::OpenUiState,
    src: &str,
    alt: &str,
    key: &str,
    fit: ImgFit,
) -> El {
    use crate::assets::AssetView;
    match ui.controller.asset_view(src) {
        AssetView::Ready(img) => {
            let mut e = rune_el()
                .key(key.to_string())
                .role("img")
                .label(if alt.is_empty() {
                    src.to_string()
                } else {
                    alt.to_string()
                })
                .radius(8.0);
            e = match fit {
                ImgFit::Contain => e.pixels_fit(img.pixels(), rune::SurfaceFit::Fit),
                ImgFit::Fill => e.pixels_fit(img.pixels(), rune::SurfaceFit::Fill),
            };
            e
        }
        AssetView::Loading => loading_image(pal, key, alt),
        AssetView::Blocked(msg) => note_panel(
            pal,
            &format!(
                "Image blocked by host policy ({msg}){}",
                if alt.is_empty() {
                    String::new()
                } else {
                    format!(": {alt}")
                }
            ),
            key,
        ),
        AssetView::Failed(msg) => note_panel(
            pal,
            &format!(
                "Image failed to load ({msg}){}",
                if alt.is_empty() {
                    String::new()
                } else {
                    format!(": {alt}")
                }
            ),
            key,
        ),
    }
}

/// Captioned galleries are navigable without adding application state or
/// changing the document. The scoped node key keeps the selection stable
/// across edits, just like Carousel.
fn captioned_album<S: HostState + 'static>(
    images: &[Value],
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    width: f32,
) -> Option<El> {
    if images.is_empty() || images.len() > 6 {
        return None;
    }
    let mut photos = Vec::new();
    for image in images {
        let Value::Map(m) = image else { return None };
        let (Value::Str(src), Value::Str(alt), Value::Str(caption)) =
            (m.get("src")?, m.get("alt")?, m.get("caption")?)
        else {
            return None;
        };
        photos.push((src.as_str(), alt.as_str(), caption.as_str()));
    }
    let active = ui
        .carousel
        .get(key)
        .copied()
        .unwrap_or(0)
        .min(photos.len() - 1);
    let (src, alt, caption) = photos[active];
    // Reserve the preview without fading a loading message over
    // the arriving photo. Errors still use the normal policy panel.
    let preview_key = format!("{key}/preview");
    let preview = if matches!(
        ui.controller.asset_view(src),
        crate::assets::AssetView::Loading
    ) {
        col()
            .key(preview_key)
            .role("img")
            .label(format!("Loading: {alt}"))
            .radius(8.)
            .fill(pal.t.text.alpha(0.05))
    } else {
        image_place(pal, ui, src, alt, &preview_key, ImgFit::Fill)
    }
    .w_full()
    .h(if width < 540. { 195. } else { 244. });
    let mut strip = row().w_full().gap(6.);
    for (i, &(url, description, title)) in photos.iter().enumerate() {
        let id = key.to_owned();
        let selected = i == active;
        // Show error details only in the large preview. A thumbnail
        // can be narrower than a single word on a small screen.
        let thumb_key = format!("{key}/img#{i}");
        let thumb = if matches!(
            ui.controller.asset_view(url),
            crate::assets::AssetView::Ready(_)
        ) {
            image_place(pal, ui, url, description, &thumb_key, ImgFit::Fill)
        } else {
            col()
                .key(thumb_key)
                .radius(8.)
                .fill(pal.accent(3).alpha(0.18))
        }
        .w_full()
        .h(if width < 540. { 44. } else { 56. });
        strip = strip.child(
            col()
                .key(format!("{key}/pick#{i}"))
                .role("button")
                .label(format!("Show {title}"))
                .focusable(true)
                .focus_selected(selected)
                .grow(1.)
                .shrink()
                .min_w(0.)
                .padding(2.)
                .radius(10.)
                .fill(if selected {
                    pal.accent(0)
                } else {
                    Color::TRANSPARENT
                })
                .on_press(move |st: &mut S| {
                    st.openui().carousel.insert(id.clone(), i);
                })
                .child(thumb),
        );
    }
    Some(
        col()
            .key(key.to_string())
            .w_full()
            .gap(8.)
            .child(preview)
            .child(strip)
            .child(
                txt(pal, caption.to_owned(), type_::LABEL, pal.t.text)
                    .key(format!("{key}/caption"))
                    .wrap(),
            ),
    )
}

pub(super) fn render_image_like(
    pal: &Palette,
    ui: &crate::OpenUiState,
    el: &Element,
    key: &str,
) -> El {
    let src = s(el, "src");
    let alt = s(el, "alt");
    let texts = |mut c: El| -> El {
        if !s(el, "title").is_empty() {
            c = c.child(txt(
                pal,
                s(el, "title"),
                if truthy(el, "bold") {
                    type_::TITLE
                } else {
                    type_::BODY
                },
                pal.t.text,
            ));
        }
        if !s(el, "subtitle").is_empty() {
            c = c.child(muted(pal, s(el, "subtitle")));
        }
        c
    };
    match el.name.as_str() {
        "ImageText" => {
            let size = num(el, "imageSize");
            let box_px = if size > 0.0 { size as f32 } else { 96.0 };
            let img = image_place(pal, ui, &src, &alt, &format!("{key}/img"), ImgFit::Contain)
                .size(box_px, box_px);
            let vertical = s(el, "layout").contains("col");
            if vertical {
                texts(col().key(key.to_string()).w_full().gap(8.0).child(img))
            } else {
                // Title/subtitle live in their own grow/shrink column:
                // as direct row children their `w_full` boxes would
                // each claim the full row width and push past the pane.
                let text_col = texts(
                    col()
                        .key(format!("{key}/text"))
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .gap(1.0),
                );
                row()
                    .key(key.to_string())
                    .w_full()
                    .gap(10.0)
                    .center_y()
                    .child(img)
                    .child(text_col)
            }
        }
        "ImageTextLarge" => {
            let img = image_place(pal, ui, &src, &alt, &format!("{key}/img"), ImgFit::Contain)
                .w_full()
                .h(200.0);
            texts(col().key(key.to_string()).w_full().gap(8.0).child(img))
        }
        // Image / ImageBlock: contained (aspect preserved, never
        // cropped or stretched) in a bounded hero area at most
        // 210px tall, so a wide source stays a compact strip
        // instead of dominating the scroll.
        _ => {
            let img = image_place(pal, ui, &src, &alt, key, ImgFit::Contain)
                .w_full()
                .h(210.0);
            if src.is_empty()
                && alt.is_empty()
                && !(ui.controller.is_streaming() && ui.controller.parse_incomplete())
            {
                note_panel(pal, &format!("{} without src", el.name), key)
            } else {
                img
            }
        }
    }
}

pub(super) fn render_entity_list(
    el: &Element,
    pal: &Palette,
    _ui: &crate::OpenUiState,
    key: &str,
    _vp: &mut Viewport,
) -> El {
    let mut c = col().key(key.to_string()).w_full().gap(6.0);
    let small = matches!(s(el, "size").as_str(), "s" | "sm" | "small");
    let row_of = |c: El, idx: usize, left: &str, right: &str| -> El {
        // Row children must be content-sized (`txt` is w_full and
        // would push the right column past the pane edge).
        let r = row()
            .key(format!("{key}/row#{idx}"))
            .w_full()
            .gap(12.0)
            .child(
                inline_txt(
                    pal,
                    left.to_string(),
                    if small { type_::LABEL } else { type_::BODY },
                    pal.t.text_secondary,
                )
                .grow(1.0)
                .shrink()
                .min_w(0.0),
            )
            .child(
                inline_txt(pal, right.to_string(), type_::LABEL, pal.t.text)
                    .shrink()
                    .min_w(0.0),
            );
        c.child(r)
    };
    if let Some(h) = prop_elem(el, "header") {
        c = row_of(c, 900, &s(h, "left"), &s(h, "right"));
    }
    if let Some(Value::List(rows)) = el.props.get("rows") {
        for (i, r) in rows.iter().enumerate() {
            if let Value::Map(m) = r {
                let l = m.get("left").map(value_display).unwrap_or_default();
                let rr = m.get("right").map(value_display).unwrap_or_default();
                c = row_of(c, i, &l, &rr);
            }
        }
    }
    if let Some(f) = prop_elem(el, "footer") {
        c = row_of(c, 901, &s(f, "left"), &s(f, "right"));
    }
    c
}

pub(super) fn render_list_item<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let (img_src, img_alt) = match el.props.get("image") {
        Some(Value::Map(m)) => (
            m.get("src").map(value_display).unwrap_or_default(),
            m.get("alt").map(value_display).unwrap_or_default(),
        ),
        Some(Value::Element(e)) => (s(e, "src"), s(e, "alt")),
        Some(Value::Str(x)) => (x.clone(), String::new()),
        _ => (String::new(), String::new()),
    };
    let mut text_col = col()
        .key(format!("{key}/text"))
        .gap(1.0)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(txt(pal, s(el, "title"), type_::LABEL, pal.t.text));
    if !s(el, "subtitle").is_empty() {
        text_col = text_col.child(muted(pal, s(el, "subtitle")));
    }
    // An action with no `actionLabel` still runs: the whole item
    // becomes the press target (with a visible chevron affordance)
    // instead of rendering no button at all. With a label, the
    // labelled button below keeps its existing shape.
    let plan = plan_of(el);
    let unlabeled_action = s(el, "actionLabel").is_empty() && plan.is_some();
    let mut c = col().key(key.to_string()).w_full().gap(4.0);
    let mut inner_row = row()
        .key(format!("{key}/row"))
        .w_full()
        .gap(10.0)
        .center_y();
    if !img_src.is_empty() {
        let thumb = image_place(
            pal,
            ui,
            &img_src,
            &img_alt,
            &format!("{key}/img"),
            ImgFit::Fill,
        )
        .size(56.0, 56.0);
        inner_row = inner_row.child(thumb);
    }
    inner_row = inner_row.child(text_col);
    if unlabeled_action {
        inner_row = inner_row.child(
            inline_txt(pal, "\u{203a}", type_::TITLE, pal.t.text_secondary)
                .key(format!("{key}/chevron")),
        );
    }
    if unlabeled_action {
        let plan = plan.clone();
        let form = vp.form.clone();
        let title = s(el, "title");
        c = c.child(
            rune_el()
                .key(format!("{key}/press"))
                .role("button")
                .label(title)
                // Rune hides a button's children from assistive technology.
                .append_control_description(s(el, "subtitle"))
                .append_control_description(&img_alt)
                .focusable(true)
                .w_full()
                .on_press(move |st: &mut S| {
                    submit(st.openui(), form.as_deref(), "", plan.as_ref());
                })
                .child(inner_row),
        );
    } else {
        c = c.child(inner_row);
    }
    if !s(el, "actionLabel").is_empty() {
        let action_key = format!("{key}/action");
        c = c.child(kit_button::<S>(
            pal,
            ButtonSpec {
                label: s(el, "actionLabel"),
                variant: "secondary",
                destructive: false,
                size: ControlSize::Regular,
                key: &action_key,
                form: None,
                plan: plan_of(el),
            },
        ));
    }
    c
}

pub(super) fn render_list_block<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    // `size` sets the vertical gap between items and the marker text
    // size (sm/md/lg/xl tokens; unset is the historical md spacing).
    let (gap, marker_style) = match s(el, "size").as_str() {
        "xs" | "sm" | "s" | "small" => (4.0, type_::MONO_CAPTION),
        "lg" | "l" | "large" => (12.0, type_::BODY),
        "xl" => (16.0, type_::BODY),
        _ => (8.0, type_::LABEL),
    };
    let mut c = col().key(key.to_string()).w_full().gap(gap);
    let numbered = s(el, "variant") != "image";
    let items = elems(el, "items");
    let ikeys = sibling_keys(key, &items);
    for (i, item) in items.into_iter().enumerate() {
        let inner = render_named::<S>(item, pal, ui, &ikeys[i], i, vp);
        if numbered {
            // Marker is a flex-row child: content-sized (`inline_txt`,
            // never the `w_full` `txt`), and the item gets the
            // remaining width via a grow/shrink wrapper — otherwise
            // marker + full-width item overflow the pane's right edge.
            let r = row()
                .w_full()
                .gap(8.0)
                .child(inline_txt(
                    pal,
                    format!("{}.", i + 1),
                    marker_style,
                    pal.accent(0),
                ))
                .child(col().grow(1.0).shrink().min_w(0.0).child(inner));
            c = c.child(r);
        } else {
            c = c.child(inner);
        }
    }
    c
}
