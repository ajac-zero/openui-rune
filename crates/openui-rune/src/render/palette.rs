//! Theme palette, typography helpers, icons, and diagnostic fallback panels.

use openui_lang::{Element, Value};
use rune::tok::{self, type_};
use rune::{Color, El, col, el as rune_el, text};
use rune_kit::{ControlSize, Kit};

use super::s;
use crate::value_display;

/// Theme and widget-kit palette passed into [`super::render_with`].
pub struct Palette {
    /// Whether the palette uses dark-mode colors.
    pub dark: bool,
    /// Rune design-token theme derived from `dark`.
    pub t: tok::Theme,
    /// Widget kit styling used for buttons, inputs, dialogs, and Markdown.
    pub kit: Kit,
}

impl Palette {
    /// Builds the default neutral palette for light (`dark = false`) or dark mode.
    pub fn new(dark: bool) -> Palette {
        Palette {
            dark,
            t: tok::theme(dark),
            kit: Kit::neutral(dark),
        }
    }

    /// Returns the `i`-th categorical accent color for the current light/dark mode.
    pub fn accent(&self, i: usize) -> Color {
        tok::accent(i, self.dark)
    }
}

impl std::fmt::Debug for Palette {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Palette")
            .field("dark", &self.dark)
            .finish_non_exhaustive()
    }
}

pub(super) fn txt(
    _pal: &Palette,
    content: impl Into<String>,
    style: rune::TextStyle,
    color: Color,
) -> El {
    text(content.into())
        .font(style)
        .color(color)
        .w_full()
        .wrap()
}

/// Text for use as a flex-row child: content-sized, never `w_full`
/// (a full-width box per row child pushes siblings past the row's
/// right edge and paints clipped fragments at the card edge).
pub(super) fn inline_txt(
    _pal: &Palette,
    content: impl Into<String>,
    style: rune::TextStyle,
    color: Color,
) -> El {
    text(content.into()).font(style).color(color).wrap()
}

/// Compact label for fixed-size badge/circle containers (step
/// dots, carousel dots and arrows): intrinsic width, no wrapping,
/// so centering aligns the glyph box itself. `txt`'s w_full box
/// centers the box instead and leaves the glyphs at its left edge.
pub(super) fn badge_txt(
    _pal: &Palette,
    content: impl Into<String>,
    style: rune::TextStyle,
    color: Color,
) -> El {
    text(content.into()).font(style).color(color)
}

pub(super) fn heading(pal: &Palette, content: impl Into<String>) -> El {
    txt(pal, content, type_::TITLE, pal.t.text)
}

pub(super) fn body(pal: &Palette, content: impl Into<String>) -> El {
    txt(pal, content, type_::BODY, pal.t.text)
}

pub(super) fn muted(pal: &Palette, content: impl Into<String>) -> El {
    txt(pal, content, type_::BODY, pal.t.text_secondary)
}

pub(super) fn control_size_of(el: &Element) -> ControlSize {
    match s(el, "size").as_str() {
        "xs" | "mini" => ControlSize::Mini,
        "sm" | "small" => ControlSize::Small,
        "lg" | "large" => ControlSize::Large,
        "xl" => ControlSize::ExtraLarge,
        _ => ControlSize::Regular,
    }
}

pub(super) fn diagnostic(pal: &Palette, el: &Element, key: &str) -> El {
    let msg = if crate::registry::in_catalog(&el.name) {
        format!("Unsupported in this renderer: {}", el.name)
    } else {
        format!("Unknown component: {}", el.name)
    };
    col()
        .key(key.to_string())
        .role("alert")
        .label(msg.clone())
        .w_full()
        .padding(10.0)
        .radius(8.0)
        .fill(pal.accent(3).alpha(0.18))
        .child(txt(pal, msg, type_::LABEL, pal.t.text))
}

/// Icon name declared by an `icon` prop: a plain string, or an `Icon`
/// element whose `name` prop carries it.
pub(super) fn icon_name_prop(el: &Element) -> String {
    match el.props.get("icon") {
        Some(Value::Str(x)) => x.clone(),
        Some(Value::Element(e)) => {
            let n = s(e, "name");
            if !n.is_empty() {
                n
            } else {
                e.props
                    .values()
                    .find_map(|v| match v {
                        Value::Str(x) => Some(x.clone()),
                        _ => None,
                    })
                    .unwrap_or_default()
            }
        }
        Some(v) => value_display(v),
        None => String::new(),
    }
}

/// Native Lucide glyph for `name`, or a visible diagnostic note when
/// the name is unknown (never a silent text-name chip).
pub(super) fn glyph_or_note(
    ui: &crate::OpenUiState,
    pal: &Palette,
    name: &str,
    size: f32,
    color: Color,
    key: &str,
) -> El {
    if ui.controller.incomplete_literal(name) {
        return rune_el().key(key.to_owned()).size(size, size);
    }
    match crate::icons::icon_el(name, size, color) {
        Some(g) => g.key(key.to_string()).label(name.to_string()),
        None => txt(
            pal,
            format!("[unknown icon: {name}]"),
            type_::MONO_CAPTION,
            pal.accent(2),
        )
        .key(key.to_string()),
    }
}

pub(super) fn icon_size_of(raw: &str, default: f32) -> f32 {
    match raw {
        "xs" | "mini" => 14.0,
        "sm" | "small" => 16.0,
        "lg" | "large" => 24.0,
        "xl" => 28.0,
        _ => raw.parse().unwrap_or(default),
    }
}

pub(super) fn note_panel(pal: &Palette, msg: &str, key: &str) -> El {
    col()
        .key(key.to_string())
        .role("alert")
        .label(msg.to_string())
        .padding(10.0)
        .radius(8.0)
        .fill(pal.accent(3).alpha(0.18))
        .child(txt(pal, msg.to_string(), type_::LABEL, pal.t.text))
}

pub(super) fn token_mono() -> rune::TextStyle {
    type_::BODY.mono()
}

/// muted/secondary variants use the secondary text color, semantic
/// success/danger/warning variants use their accents, and anything
/// else (including unset) uses the primary accent (the historical
/// default). Color equality is exact, so tests can pin the mapping.
pub(super) fn icon_variant_color(pal: &Palette, variant: &str) -> Color {
    match variant {
        "subtle" | "muted" | "secondary" => pal.t.text_secondary,
        "success" => pal.accent(4),
        "danger" | "error" => pal.accent(2),
        "warning" => pal.accent(3),
        _ => pal.accent(0),
    }
}
