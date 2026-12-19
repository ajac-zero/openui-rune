//! Evaluated OpenUI [`Element`] tree to Rune [`El`] rendering.
//!
//! Every node gets a stable scoped key (`parent/Name@statement#occ` or
//! `parent/Name#index`) so Rune retains identity (focus, caret, scroll) across
//! streaming commits. Handlers close over owned labels, plans, and field keys
//! and talk to [`crate::Controller`]; model output itself gets no host powers
//! beyond the runtime's effect list (fetches and events are host-mediated).
//!
//! Use [`render`] for the standard light/dark neutral palette, or
//! [`render_with`] to supply a custom [`Palette`] and host-defined custom
//! component leaves.

mod cards;
mod charts;
mod content;
mod forms;
mod layout;
mod overlays;
mod palette;
mod table;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use openui_lang::{Element, Plan, Value};
use rune::tok::type_;
use rune::{El, Spring, SpringPair, Transition, col, el as rune_el};

pub use layout::ROW_STACK_MIN_WIDTH;
pub use palette::Palette;

use crate::{FieldInstance, HostState, value_display};

/// Render the controller's current tree using the default neutral [`Palette`]
/// and available pane `width` (in logical pixels), returning `(body, overlays)`.
///
/// Mount `overlays` (such as open `Modal` dialogs) at your application root
/// with `rune_kit::root(body, overlays)`. Pass `width = 0.0` if the pane width
/// is unknown; horizontal `Stack` containers collapse vertically below
/// [`ROW_STACK_MIN_WIDTH`] once a positive width is provided.
pub fn render<S: HostState + 'static>(state: &S, dark: bool, width: f32) -> (El, Vec<El>) {
    render_with(state, width, &Palette::new(dark), &|_, _| None)
}

/// Render the evaluated document with a custom [`Palette`] and optional native
/// component leaves declared in the host's LibrarySpec.
///
/// The `leaf` callback receives evaluated props and the node's stable scoped
/// key. Built-in stock components keep precedence; returning `None` falls back
/// to the standard unknown-component diagnostic. Nothing is global: two panes
/// may use different libraries and palettes simultaneously.
pub fn render_with<S: HostState + 'static>(
    state: &S,
    width: f32,
    pal: &Palette,
    leaf: &dyn Fn(&Element, &str) -> Option<El>,
) -> (El, Vec<El>) {
    let ui = state.openui_ref();
    let fields: HashMap<String, FieldInstance> = ui
        .controller
        .field_instances()
        .into_iter()
        .map(|i| (i.scoped_key.clone(), i))
        .collect();
    let layer = Rc::new(RefCell::new(Vec::new()));
    let mut vp = Viewport {
        leaf,
        form: None,
        fields,
        layer: layer.clone(),
        width,
    };
    let base = match ui.controller.tree() {
        // Retarget from the current position and velocity if another
        // chunk lands mid-flight. Leave app chrome and input events alone.
        Some(root) => {
            render_node::<S>(root, pal, ui, "root", &mut vp).motion(Spring::new(0.25, 0.0))
        }
        None => rune_el().size(1.0, 1.0),
    };
    let drained = std::mem::take(&mut *layer.borrow_mut());
    (base, drained)
}

#[derive(Clone)]
pub(super) struct Viewport<'a> {
    pub(super) leaf: &'a dyn Fn(&Element, &str) -> Option<El>,
    pub(super) form: Option<String>,
    /// Canonical field instances by scoped node key (see
    /// `Controller::field_instances`).
    pub(super) fields: HashMap<String, FieldInstance>,
    /// Overlay layer (Modal dialogs) mounted at the app root by the host.
    pub(super) layer: Rc<RefCell<Vec<El>>>,
    /// Width (px) available to the generated pane, as supplied by
    /// the host (`0` = unknown). Drives responsive row-stack layout.
    pub(super) width: f32,
}

pub(super) fn s(el: &Element, prop: &str) -> String {
    match el.props.get(prop) {
        Some(v) => value_display(v),
        None => String::new(),
    }
}

pub(super) fn resolved(ui: &crate::OpenUiState, el: &Element, prop: &str) -> Option<Value> {
    match el.props.get(prop) {
        Some(Value::Bind(name)) => Some(ui.controller.state_value(name)),
        Some(v) => Some(v.clone()),
        None => None,
    }
}

pub(super) fn resolved_truthy(ui: &crate::OpenUiState, el: &Element, prop: &str) -> bool {
    matches!(resolved(ui, el, prop), Some(Value::Bool(true)))
}

pub(super) fn truthy(el: &Element, prop: &str) -> bool {
    matches!(el.props.get(prop), Some(Value::Bool(true)))
}

pub(super) fn num(el: &Element, prop: &str) -> f64 {
    match el.props.get(prop) {
        Some(Value::Num(n)) => *n,
        Some(v) => value_display(v).parse().unwrap_or(0.0),
        None => 0.0,
    }
}

pub(super) fn nums(v: &Value) -> Vec<f64> {
    match v {
        Value::List(items) => items
            .iter()
            .map(|i| match i {
                Value::Num(n) => *n,
                other => value_display(other).parse().unwrap_or(0.0),
            })
            .collect(),
        _ => Vec::new(),
    }
}

pub(super) fn collect_elems<'a>(v: &'a Value, out: &mut Vec<&'a Element>) {
    match v {
        Value::Element(e) => out.push(e.as_ref()),
        Value::List(items) => {
            for i in items {
                collect_elems(i, out);
            }
        }
        _ => {}
    }
}

pub(super) fn elems<'a>(el: &'a Element, prop: &str) -> Vec<&'a Element> {
    let mut out = Vec::new();
    if let Some(v) = el.props.get(prop) {
        collect_elems(v, &mut out);
    }
    out
}

pub(super) fn prop_elem<'a>(el: &'a Element, prop: &str) -> Option<&'a Element> {
    match el.props.get(prop) {
        Some(Value::Element(e)) => Some(e.as_ref()),
        _ => None,
    }
}

pub(super) fn children(el: &Element) -> Vec<&Element> {
    for p in ["children", "items", "content", "fields", "body"] {
        let v = elems(el, p);
        if !v.is_empty() {
            return v;
        }
    }
    Vec::new()
}

pub(super) fn bind_name(el: &Element, prop: &str) -> Option<String> {
    match el.props.get(prop) {
        Some(Value::Bind(name)) => Some(name.clone()),
        Some(Value::Expr(_)) => None,
        _ => None,
    }
}

pub(super) fn plan_of(el: &Element) -> Option<Plan> {
    match el.props.get("action") {
        Some(Value::Plan(p)) => Some(p.clone()),
        _ => None,
    }
}

/// Stable scoped key for a node: statement identity plus occurrence
/// ordinal among same-statement siblings when the runtime kept a
/// statement (distinct statements survive reordering; repeated
/// references to one statement stay distinct instances), else the index
/// among siblings. Mirrors `segment` in `fields.rs` exactly.
pub(super) fn node_key(prefix: &str, el: &Element, index: usize, occ: usize) -> String {
    match &el.statement {
        Some(st) => format!("{prefix}/{}@{st}#{occ}", el.name),
        None => format!("{prefix}/{}#{index}", el.name),
    }
}

/// Scoped keys for a sibling list, counting same-statement occurrences.
pub(super) fn sibling_keys(prefix: &str, kids: &[&Element]) -> Vec<String> {
    let mut occs: HashMap<String, usize> = HashMap::new();
    kids.iter()
        .enumerate()
        .map(|(i, k)| {
            let occ = {
                let c = occs
                    .entry(format!(
                        "{}@{}",
                        k.name,
                        k.statement.clone().unwrap_or_default()
                    ))
                    .or_insert(0);
                let o = *c;
                *c += 1;
                o
            };
            node_key(prefix, k, i, occ)
        })
        .collect()
}

fn render_node<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    prefix: &str,
    vp: &mut Viewport,
) -> El {
    render_named::<S>(el, pal, ui, prefix, 0, vp)
}

pub(super) fn render_children<S: HostState + 'static>(
    kids: &[&Element],
    pal: &Palette,
    ui: &crate::OpenUiState,
    prefix: &str,
    vp: &mut Viewport,
) -> Vec<El> {
    let keys = sibling_keys(prefix, kids);
    kids.iter()
        .enumerate()
        .map(|(i, k)| render_named::<S>(k, pal, ui, &keys[i], i, vp))
        .collect()
}

// Animate presence on the component's stable key, never on the byte
// offset or its current text. A new chunk can retarget the layout
// without replaying the entrance of everything that came before it.
pub(super) fn render_named<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    _index: usize,
    vp: &mut Viewport,
) -> El {
    let node = component::<S>(el, pal, ui, key, vp);
    let fade = Transition::opacity();
    let mut enter = match el.name.as_str() {
        "Card" | "Callout" | "TextCallout" => fade.combined(Transition::offset(0., 6.)),
        "FormControl" | "Slider" | "Button" | "Tabs" | "EditableTable" => {
            fade.combined(Transition::offset(0., 4.))
        }
        _ => fade,
    };
    // Give existing controls a head start moving out of the way.
    // This is a window on the same spring, not a queue of delays.
    if matches!(el.name.as_str(), "Button" | "FormControl") {
        enter.insertion.opacity_window = (0.42, 1.);
    }
    node.transition(Transition::asymmetric(enter, fade).springs(SpringPair::new(
        Spring::new(0.34, 0.),
        Spring::new(0.14, 0.),
    )))
}

fn component<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    match el.name.as_str() {
        // Layout
        "Stack" => layout::render_stack::<S>(el, pal, ui, key, vp),
        "Card" => layout::render_card::<S>(el, pal, ui, key, vp),
        "CardHeader" => layout::render_card_header(pal, el, key),
        "InlineHeader" => layout::render_inline_header(pal, el, key),
        "Separator" => layout::render_separator(pal, el, key),
        "Steps" => layout::render_steps(pal, el, key),
        "Tabs" => layout::render_tabs::<S>(el, pal, ui, key, vp),
        "Accordion" => layout::render_accordion::<S>(el, pal, ui, key, vp),
        "Carousel" => layout::render_carousel::<S>(el, pal, ui, key, vp),
        "Buttons" => layout::render_buttons::<S>(el, pal, ui, key, vp),

        // Content, media & lists
        "TextContent" => content::render_text_content(pal, el, key),
        "Text" | "BoldText" => content::render_text_pair(pal, el, key),
        "MarkDownRenderer" => content::render_markdown::<S>(pal, el, key),
        "Label" => palette::txt(pal, s(el, "text"), type_::LABEL, pal.t.text).key(key.to_string()),
        "CodeBlock" => content::render_code_block(pal, el, key),
        "Callout" | "TextCallout" => content::render_callout(pal, ui, el, key),
        "Tag" => content::render_tag(pal, ui, el, key),
        "TagBlock" => content::render_tag_block(pal, el, key),
        "Icon" => content::render_icon(pal, ui, el, key),
        "IconText" => content::render_icon_text(pal, ui, el, key),
        "MetricIndicatorInline" | "MetricIndicatorWithStrikethrough" => {
            content::render_metric_indicator(pal, el, key)
        }
        "Image" | "ImageBlock" | "ImageText" | "ImageTextLarge" => {
            content::render_image_like(pal, ui, el, key)
        }
        "ImageGallery" => content::render_image_gallery::<S>(el, pal, ui, key, vp),
        "EntityList" => content::render_entity_list(el, pal, ui, key, vp),
        "ListBlock" => content::render_list_block::<S>(el, pal, ui, key, vp),
        "ListItem" => content::render_list_item::<S>(el, pal, ui, key, vp),

        // Forms & controls
        "Form" => forms::render_form::<S>(el, pal, ui, key, vp),
        "FormControl" => forms::render_form_control::<S>(el, pal, ui, key, vp),
        "Input" | "TextArea" => forms::render_text_field::<S>(el, pal, ui, key, vp),
        "DatePicker" => forms::render_date_picker::<S>(pal, ui, el, key, vp),
        "Select" => forms::render_select::<S>(el, pal, ui, key, vp),
        "Slider" => forms::render_slider::<S>(el, pal, ui, key, vp),
        "CheckBoxGroup" => forms::render_check_group::<S>(el, pal, ui, key, vp),
        "RadioGroup" => forms::render_radio_group::<S>(el, pal, ui, key, vp),
        "SwitchGroup" => forms::render_switch_group::<S>(el, pal, ui, key, vp),
        "Chips" => forms::render_chips::<S>(el, pal, ui, key, vp, false),
        "OptionCards" => forms::render_chips::<S>(el, pal, ui, key, vp, true),
        "Button" => forms::render_button::<S>(el, pal, key, vp),
        "IconButton" => forms::render_icon_button::<S>(el, pal, key, vp),

        // Overlays
        "Modal" => overlays::render_modal::<S>(el, pal, ui, key, vp),

        // Tables
        "Table" => table::render_table::<S>(el, pal, ui, key, vp),
        "EditableTable" => table::render_editable_table::<S>(pal, ui, el, key, vp),

        // Charts
        "BarChart"
        | "LineChart"
        | "AreaChart"
        | "HorizontalBarChart"
        | "PieChart"
        | "RadialChart"
        | "SingleStackedBarChart"
        | "RadarChart"
        | "ScatterChart" => charts::render_chart(pal, el, key),

        // Card blocks
        "SnippetCardBlock" | "OverviewCardBlock" | "ContextCardBlock" | "CompositeCardBlock"
        | "VisualCardBlock" => cards::render_card_block::<S>(el, pal, ui, key, vp),

        // Data-only children: assessed through their parents (which read
        // their props directly or dispatch to the item renderer).
        // Standalone use is invalid upstream, so say so honestly instead
        // of faking a standalone widget.
        "Series" | "ScatterSeries" | "Point" | "Slice" | "SelectItem" | "ChipItem"
        | "OptionCard" | "CheckBoxItem" | "RadioItem" | "SwitchItem" | "TabItem"
        | "AccordionItem" | "StepsItem" | "Col" | "SnippetCardItem" | "OverviewCardItem"
        | "ContextCardItem" | "CompositeCardItem" | "VisualCardItem" => {
            let msg = format!(
                "{} is rendered by its parent component, not standalone",
                el.name
            );
            col()
                .key(key.to_string())
                .role("alert")
                .label(msg.clone())
                .w_full()
                .padding(8.0)
                .radius(8.0)
                .fill(pal.accent(3).alpha(0.16))
                .child(palette::txt(pal, msg, type_::LABEL, pal.t.text_secondary))
        }
        _ => (vp.leaf)(el, key).unwrap_or_else(|| palette::diagnostic(pal, el, key)),
    }
}

#[cfg(test)]
mod tests {
    use super::cards::card_wrap_enabled;
    use super::charts::{PieAppearance, pie_appearance};
    use super::forms::switch_dims;
    use super::palette::icon_variant_color;
    use super::table::{column_options, format_typed_value};
    use super::*;

    #[test]
    fn typed_table_formatting_rules() {
        let n = |v: f64| Value::Num(v);
        assert_eq!(format_typed_value("number", &n(1234.5)), "1,234.5");
        assert_eq!(format_typed_value("number", &n(1000000.0)), "1,000,000");
        assert_eq!(format_typed_value("number", &n(-42.0)), "-42");
        assert_eq!(format_typed_value("currency", &n(1234.5)), "$1,234.50");
        assert_eq!(format_typed_value("currency", &n(-1234.5)), "-$1,234.50");
        assert_eq!(format_typed_value("percent", &n(0.25)), "25%");
        assert_eq!(format_typed_value("percent", &n(0.125)), "12.5%");
        assert_eq!(
            format_typed_value("date", &Value::Str("2026-04-15T09:30:00Z".into())),
            "2026-04-15"
        );
        assert_eq!(
            format_typed_value("date", &Value::Str("2026-04-15".into())),
            "2026-04-15"
        );
        assert_eq!(
            format_typed_value("date", &Value::Str("April 15".into())),
            "April 15"
        );
        // Non-numeric values in numeric columns are never reformatted.
        assert_eq!(
            format_typed_value("number", &Value::Str("n/a".into())),
            "n/a"
        );
        assert_eq!(format_typed_value("text", &n(3.0)), "3");
    }

    #[test]
    fn variant_mapping_fns_are_stable() {
        assert_eq!(switch_dims("sm"), (30.0, 18.0, 14.0));
        assert_eq!(switch_dims("lg"), (46.0, 26.0, 22.0));
        assert_eq!(switch_dims(""), (38.0, 22.0, 18.0));
        assert_eq!(switch_dims("anything"), (38.0, 22.0, 18.0));
        let pal = Palette::new(false);
        assert_eq!(icon_variant_color(&pal, "muted"), pal.t.text_secondary);
        assert_eq!(icon_variant_color(&pal, "success"), pal.accent(4));
        assert_eq!(icon_variant_color(&pal, "danger"), pal.accent(2));
        assert_eq!(icon_variant_color(&pal, ""), pal.accent(0));
        assert_eq!(icon_variant_color(&pal, "primary"), pal.accent(0));
    }

    #[test]
    fn card_wrap_honours_responsive_false_only() {
        let mk = |responsive: Option<Value>| {
            let mut el = Element {
                name: "SnippetCardBlock".into(),
                statement: None,
                props: openui_lang::Map::new(),
                dynamic: false,
                partial: false,
            };
            if let Some(v) = responsive {
                el.props.insert("responsive".into(), v);
            }
            el
        };
        assert!(card_wrap_enabled(&mk(None)));
        assert!(card_wrap_enabled(&mk(Some(Value::Bool(true)))));
        assert!(!card_wrap_enabled(&mk(Some(Value::Bool(false)))));
    }

    #[test]
    fn pie_appearance_tokens_map() {
        let plain = pie_appearance("", "");
        assert_eq!(
            plain,
            PieAppearance {
                donut: false,
                separators: false,
                shadow: false
            }
        );
        assert!(pie_appearance("donut", "").donut);
        assert!(pie_appearance("", "ring").donut);
        assert!(pie_appearance("", "Donut").donut);
        assert!(pie_appearance("", "border").separators);
        assert!(pie_appearance("", "segmented").separators);
        assert!(pie_appearance("", "shadow").shadow);
        assert!(pie_appearance("", "elevated").shadow);
        // Unknown tokens keep the default slices.
        assert_eq!(
            pie_appearance("flat", "circular"),
            PieAppearance {
                donut: false,
                separators: false,
                shadow: false
            }
        );
    }

    #[test]
    fn column_options_read_scalars_maps_and_elements() {
        let scalar = Value::Map({
            let mut m = openui_lang::Map::new();
            m.insert(
                "options".into(),
                Value::List(vec![Value::Str("a".into()), Value::Str("b".into())]),
            );
            m
        });
        assert_eq!(
            column_options(&scalar),
            vec![
                ("a".to_string(), "a".to_string()),
                ("b".to_string(), "b".to_string())
            ]
        );
        let mapped = Value::Map({
            let mut opt = openui_lang::Map::new();
            opt.insert("value".into(), Value::Str("plus".into()));
            opt.insert("label".into(), Value::Str("Plus".into()));
            let mut m = openui_lang::Map::new();
            m.insert("items".into(), Value::List(vec![Value::Map(opt)]));
            m
        });
        assert_eq!(
            column_options(&mapped),
            vec![("plus".to_string(), "Plus".to_string())]
        );
        assert!(column_options(&Value::Null).is_empty());
    }

    #[test]
    fn iso_date_validation_rules() {
        assert!(crate::is_valid_iso_date("2026-04-15"));
        assert!(crate::is_valid_iso_date("2024-02-29")); // leap year
        assert!(!crate::is_valid_iso_date("2026-02-29"));
        assert!(!crate::is_valid_iso_date("2026-13-01"));
        assert!(!crate::is_valid_iso_date("2026-04-31"));
        assert!(!crate::is_valid_iso_date("2026-4-15"));
        assert!(!crate::is_valid_iso_date("15-04-2026"));
        assert!(!crate::is_valid_iso_date("2026-04-15T10:00:00"));
        assert!(!crate::is_valid_iso_date(""));
    }
}
