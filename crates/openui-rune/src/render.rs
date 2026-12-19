//! Element -> Rune tree rendering.
//!
//! Every node gets a stable scoped key (`parent/Name@statement-or-index`)
//! so Rune retains identity (focus, caret, scroll) across streaming
//! commits. Handlers close over owned labels/plans/field keys and talk to
//! the [`crate::Controller`]; model output itself gets no host powers
//! beyond the runtime's effect list (fetches/events are host-mediated).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use openui_lang::{Element, Plan, Value};
use rune::tok::{self, type_};
use rune::{
    Color, El, Shape, Spring, SpringPair, TextEdit, Transition, canvas, col, el as rune_el, row,
    text, text_input,
};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Dialog, Kit, RangeHandle, RangeSlider, Slider as KitSlider,
};

use crate::FieldInstance;

use crate::{HostState, value_display};

pub struct Palette {
    pub dark: bool,
    pub t: tok::Theme,
    pub kit: Kit,
}

impl Palette {
    pub fn new(dark: bool) -> Palette {
        Palette {
            dark,
            t: tok::theme(dark),
            kit: Kit::neutral(dark),
        }
    }
    pub fn accent(&self, i: usize) -> Color {
        tok::accent(i, self.dark)
    }
}

fn s(el: &Element, prop: &str) -> String {
    match el.props.get(prop) {
        Some(v) => value_display(v),
        None => String::new(),
    }
}

fn resolved(ui: &crate::OpenUiState, el: &Element, prop: &str) -> Option<Value> {
    match el.props.get(prop) {
        Some(Value::Bind(name)) => Some(ui.controller.state_value(name)),
        Some(v) => Some(v.clone()),
        None => None,
    }
}

fn resolved_truthy(ui: &crate::OpenUiState, el: &Element, prop: &str) -> bool {
    matches!(resolved(ui, el, prop), Some(Value::Bool(true)))
}

fn truthy(el: &Element, prop: &str) -> bool {
    matches!(el.props.get(prop), Some(Value::Bool(true)))
}

fn num(el: &Element, prop: &str) -> f64 {
    match el.props.get(prop) {
        Some(Value::Num(n)) => *n,
        Some(v) => value_display(v).parse().unwrap_or(0.0),
        None => 0.0,
    }
}

fn nums(v: &Value) -> Vec<f64> {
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

fn collect_elems_value<'a>(v: &'a Value, out: &mut Vec<&'a Element>) {
    match v {
        Value::Element(e) => out.push(e.as_ref()),
        Value::List(items) => {
            for i in items {
                collect_elems_value(i, out);
            }
        }
        _ => {}
    }
}

fn collect_elems<'a>(v: &'a Value, out: &mut Vec<&'a Element>) {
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

fn elems<'a>(el: &'a Element, prop: &str) -> Vec<&'a Element> {
    let mut out = Vec::new();
    if let Some(v) = el.props.get(prop) {
        collect_elems(v, &mut out);
    }
    out
}

fn prop_elem<'a>(el: &'a Element, prop: &str) -> Option<&'a Element> {
    match el.props.get(prop) {
        Some(Value::Element(e)) => Some(e.as_ref()),
        _ => None,
    }
}

fn children(el: &Element) -> Vec<&Element> {
    for p in ["children", "items", "content", "fields", "body"] {
        let v = elems(el, p);
        if !v.is_empty() {
            return v;
        }
    }
    Vec::new()
}

fn bind_name(el: &Element, prop: &str) -> Option<String> {
    match el.props.get(prop) {
        Some(Value::Bind(name)) => Some(name.clone()),
        Some(Value::Expr(_)) => None,
        _ => None,
    }
}

fn plan_of(el: &Element) -> Option<Plan> {
    match el.props.get("action") {
        Some(Value::Plan(p)) => Some(p.clone()),
        _ => None,
    }
}

/// Render the controller's current tree. Returns an empty (zero-size) tree
/// only when nothing has parsed yet; callers keep showing retained state.
/// Overlay layers (Modal dialogs) are mounted at the root; hosts that
/// embed this tree inside their own chrome should use
/// [`render_root_layered`] and mount the layer with `rune_kit::root`.
pub fn render_root<S: HostState + 'static>(state: &S, dark: bool) -> El {
    let (base, layer) = render_root_layered::<S>(state, dark);
    if layer.is_empty() {
        base
    } else {
        rune_kit::root(base, layer)
    }
}

/// Like [`render_root`], but returns the overlay layer separately so the
/// host can mount it at its own root (`rune_kit::root(chrome, layer)`).
pub fn render_root_layered<S: HostState + 'static>(state: &S, dark: bool) -> (El, Vec<El>) {
    render_root_layered_with_width::<S>(state, dark, 0.0)
}

/// Available width (px) below which a `Stack(..., "row")` lays its
/// children out vertically instead of side-by-side, so narrow panes
/// never clip horizontally. Hosts pass the generated pane's real
/// width via [`render_root_layered_with_width`]; a width of `0`
/// (the legacy entry points) means "unknown" and keeps the
/// side-by-side row.
pub const ROW_STACK_MIN_WIDTH: f32 = 740.0;

/// Like [`render_root_layered`], but the host supplies the width
/// (px) available to the generated pane, so horizontal `Stack`s
/// can switch to a vertical layout on narrow panes (see
/// [`ROW_STACK_MIN_WIDTH`]) and share width equally on wide ones.
pub fn render_root_layered_with_width<S: HostState + 'static>(
    state: &S,
    dark: bool,
    width: f32,
) -> (El, Vec<El>) {
    render_with(state, width, &Palette::new(dark), &|_, _| None)
}

/// Render the evaluated document with an app palette and optional native
/// leaves declared in the host's LibrarySpec. The callback gets evaluated
/// props and the stable scoped key; it cannot override built-in handlers.
/// Return None for unrecognized names to retain the usual diagnostic.
/// Nothing is global: two panes may have different libraries and skins.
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
struct Viewport<'a> {
    leaf: &'a dyn Fn(&Element, &str) -> Option<El>,
    form: Option<String>,
    /// Canonical field instances by scoped node key (see
    /// `Controller::field_instances`).
    fields: HashMap<String, FieldInstance>,
    /// Overlay layer (Modal dialogs) mounted at the app root by the host.
    layer: Rc<RefCell<Vec<El>>>,
    /// Width (px) available to the generated pane, as supplied by
    /// the host (`0` = unknown). Drives responsive row-stack layout.
    width: f32,
}

/// Stable scoped key for a node: statement identity plus occurrence
/// ordinal among same-statement siblings when the runtime kept a
/// statement (distinct statements survive reordering; repeated
/// references to one statement stay distinct instances), else the index
/// among siblings. Mirrors `segment` in lib.rs exactly.
fn node_key(prefix: &str, el: &Element, index: usize, occ: usize) -> String {
    match &el.statement {
        Some(st) => format!("{prefix}/{}@{st}#{occ}", el.name),
        None => format!("{prefix}/{}#{index}", el.name),
    }
}

/// Scoped keys for a sibling list, counting same-statement occurrences.
fn sibling_keys(prefix: &str, kids: &[&Element]) -> Vec<String> {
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

fn render_children<S: HostState + 'static>(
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
fn apply_layout(base: El, el: &Element) -> El {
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

fn txt(_pal: &Palette, content: impl Into<String>, style: rune::TextStyle, color: Color) -> El {
    text(content.into())
        .font(style)
        .color(color)
        .w_full()
        .wrap()
}

/// Text for use as a flex-row child: content-sized, never `w_full`
/// (a full-width box per row child pushes siblings past the row's
/// right edge and paints clipped fragments at the card edge).
fn inline_txt(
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
fn badge_txt(
    _pal: &Palette,
    content: impl Into<String>,
    style: rune::TextStyle,
    color: Color,
) -> El {
    text(content.into()).font(style).color(color)
}

fn heading(pal: &Palette, content: impl Into<String>) -> El {
    txt(pal, content, type_::TITLE, pal.t.text)
}

fn body(pal: &Palette, content: impl Into<String>) -> El {
    txt(pal, content, type_::BODY, pal.t.text)
}

fn muted(pal: &Palette, content: impl Into<String>) -> El {
    txt(pal, content, type_::BODY, pal.t.text_secondary)
}

fn gap_of(el: &Element) -> f32 {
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

fn field_key(form: Option<&str>, el: &Element) -> String {
    let name = s(el, "name");
    match form {
        Some(f) => format!("{f}/{name}"),
        None => name,
    }
}

/// The canonical field instance for a scoped node key, when the walk
/// found one (fields under renderer-synthesized keys such as Carousel
/// pages fall back to their scoped key as draft identity).
fn inst_for<'a>(vp: &'a Viewport, key: &str) -> Option<&'a FieldInstance> {
    vp.fields.get(key)
}

/// Draft identity for the field rendered at `key`: its canonical
/// instance draft key (the scoped key itself). Synthesized containers
/// (Carousel pages, Tabs panes, Modal layer, Table cells, card-item
/// slots) key their children exactly as the canonical walk does, so
/// this normally finds the instance; the scoped key remains as a
/// safety-net fallback, still instance-unique.
fn draft_key_of(vp: &Viewport, key: &str, _form: Option<&str>, _el: &Element) -> String {
    match inst_for(vp, key) {
        Some(i) => i.draft_key.clone(),
        None => key.to_string(),
    }
}

fn bind_of(vp: &Viewport, key: &str, el: &Element) -> Option<String> {
    inst_for(vp, key)
        .and_then(|i| i.bind.clone())
        .or_else(|| bind_name(el, "value"))
}

/// Whether an action plan submits form state to the host (canonical
/// semantics: the runtime itself never validates; validation gating is
/// host policy for submissions). A plan submits iff it contains
/// `@ToAssistant`; a bare button (no plan) inside a form submits its
/// label event with form state. Auxiliary plans (`@Set`, `@Reset`,
/// `@OpenUrl`, custom) never gate and never record a submission, so
/// Reset/Cancel work while the form is invalid.
fn plan_submits(plan: Option<&Plan>) -> bool {
    match plan {
        None => true,
        Some(p) => p
            .steps
            .iter()
            .any(|step| matches!(step, openui_lang::Step::ToAssistant { .. })),
    }
}

/// Run a button press: submitting actions inside a form are validated
/// first (errors shown, plan blocked, nothing recorded); every other
/// action runs immediately. Valid submissions record one payload.
/// Afterwards drafts reconcile in after-action mode, so explicit
/// `@Set`/`@Reset` writes win over retained drafts while untouched
/// fields keep the user's typing.
fn submit(ui: &mut crate::OpenUiState, form: Option<&str>, label: &str, plan: Option<&Plan>) {
    if let Some(f) = form.filter(|_| plan_submits(plan)) {
        let specs = ui.controller.form_field_specs(Some(f));
        let mut errors = Vec::new();
        let mut payload = serde_json::Map::new();
        for (key, name, comp, rules) in &specs {
            let value = ui.controller.field_value(Some(f), name);
            if !matches!(rules, Value::Null)
                && let Some(msg) = crate::Controller::validate(rules, &value)
            {
                errors.push((key.clone(), msg));
            }
            // EditableTable numeric columns: invalid text stays a
            // string in the cell draft/runtime, and must block the
            // submission instead of submitting as a valid number.
            if comp == "EditableTable"
                && let Some(inst) = ui
                    .controller
                    .field_instances()
                    .into_iter()
                    .find(|i| &i.draft_key == key)
                && let Value::List(rows) = &value
            {
                for row in rows {
                    let (rid, vals) = match row {
                        Value::Map(m) => (
                            m.get("id").map(value_display).unwrap_or_default(),
                            match m.get("values") {
                                Some(Value::List(l)) => l.clone(),
                                _ => Vec::new(),
                            },
                        ),
                        other => (String::new(), vec![other.clone()]),
                    };
                    for (ci, cell) in vals.iter().enumerate() {
                        let ty = inst.table_col_types.get(ci).map_or("", |t| t.as_str());
                        let opts: &[String] =
                            inst.table_col_options.get(ci).map_or(&[], |v| v.as_slice());
                        let bad = match (ty, cell) {
                            ("number", Value::Str(text)) => text.parse::<f64>().is_err(),
                            ("date", Value::Str(text)) => !crate::is_valid_iso_date(text),
                            ("date", _) => true,
                            _ if ty.eq_ignore_ascii_case("select") && !opts.is_empty() => {
                                !opts.iter().any(|o| o == &value_display(cell))
                            }
                            _ => false,
                        };
                        if bad {
                            let what = if ty == "date" {
                                "must be a date (YYYY-MM-DD)"
                            } else if ty.eq_ignore_ascii_case("select") {
                                "must be one of the declared options"
                            } else {
                                "must be a number"
                            };
                            errors.push((key.clone(), format!("row {rid} column {ci} {what}")));
                        }
                    }
                }
            }
            payload.insert(name.clone(), value.to_json());
        }
        if !errors.is_empty() {
            for (k, m) in errors {
                ui.field_errors.insert(k, m);
            }
            return;
        }
        for (key, ..) in &specs {
            ui.field_errors.remove(key);
        }
        ui.submissions
            .push(serde_json::json!({ "form": f, "fields": payload }));
        if ui.submissions.len() > 16 {
            ui.submissions.remove(0);
        }
    }
    ui.controller.act(label, form, plan);
    ui.sync_edits_after_action();
}

fn control_size_of(el: &Element) -> ControlSize {
    match s(el, "size").as_str() {
        "xs" | "mini" => ControlSize::Mini,
        "sm" | "small" => ControlSize::Small,
        "lg" | "large" => ControlSize::Large,
        "xl" => ControlSize::ExtraLarge,
        _ => ControlSize::Regular,
    }
}

#[allow(clippy::too_many_arguments)]
fn kit_button<S: HostState + 'static>(
    pal: &Palette,
    label: String,
    variant: &str,
    destructive: bool,
    size: ControlSize,
    key: &str,
    form: Option<String>,
    plan: Option<Plan>,
) -> El {
    let v = if destructive {
        ButtonVariant::Danger
    } else {
        match variant {
            "primary" => ButtonVariant::Submit,
            "tertiary" | "ghost" => ButtonVariant::Ghost,
            _ => ButtonVariant::Neutral,
        }
    };
    let lbl = label.clone();
    Button::new(label)
        .variant(v)
        .control_size(size)
        .on_press(move |st: &mut S| {
            submit(st.openui(), form.as_deref(), &lbl, plan.as_ref());
        })
        .build(&pal.kit)
        .key(key.to_string())
}

fn diagnostic(pal: &Palette, el: &Element, key: &str) -> El {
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
fn icon_name_prop(el: &Element) -> String {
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
fn glyph_or_note(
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

fn icon_size_of(raw: &str, default: f32) -> f32 {
    match raw {
        "xs" | "mini" => 14.0,
        "sm" | "small" => 16.0,
        "lg" | "large" => 24.0,
        "xl" => 28.0,
        _ => raw.parse().unwrap_or(default),
    }
}

fn note_panel(pal: &Palette, msg: &str, key: &str) -> El {
    col()
        .key(key.to_string())
        .role("alert")
        .label(msg.to_string())
        .padding(10.0)
        .radius(8.0)
        .fill(pal.accent(3).alpha(0.18))
        .child(txt(pal, msg.to_string(), type_::LABEL, pal.t.text))
}

// Animate presence on the component's stable key, never on the byte
// offset or its current text. A new chunk can retarget the layout
// without replaying the entrance of everything that came before it.
fn render_named<S: HostState + 'static>(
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
        "Stack" => {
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
            // Width `0` (legacy hosts) keeps the plain row.
            let row =
                s(el, "direction") == "row" && (vp.width <= 0.0 || vp.width >= ROW_STACK_MIN_WIDTH);
            let mut laid = apply_layout(stack(kids, &fill_height, row, gap_of(el), key), el);
            // Wide row stacks stretch children to equal height by
            // default (unless the program chose an explicit align),
            // so side-by-side cards align on both edges.
            if row && s(el, "align").is_empty() {
                laid = laid.items_stretch();
            }
            laid
        }
        "Card" => {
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
        "CardHeader" => {
            let mut c = col().key(key.to_string()).w_full().gap(2.0);
            if !s(el, "title").is_empty() {
                c = c.child(heading(pal, s(el, "title")));
            }
            if !s(el, "subtitle").is_empty() {
                c = c.child(muted(pal, s(el, "subtitle")));
            }
            c
        }
        "InlineHeader" => {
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
        "TextContent" => {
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
        "Text" | "BoldText" => {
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
        "MarkDownRenderer" => {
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
        "Label" => txt(pal, s(el, "text"), type_::LABEL, pal.t.text).key(key.to_string()),
        "Separator" => {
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
        "CodeBlock" => col()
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
            .child(txt(pal, s(el, "codeString"), token_mono(), pal.t.text)),
        "Callout" | "TextCallout" => {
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
        "Tag" => {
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
        "TagBlock" => {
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
        "Icon" => {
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
        "IconText" => {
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
        "MetricIndicatorInline" | "MetricIndicatorWithStrikethrough" => {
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
        "Image" | "ImageBlock" | "ImageText" | "ImageTextLarge" => {
            render_image_like(pal, ui, el, key)
        }
        "EntityList" => render_entity_list(el, pal, ui, key, vp),
        "ListBlock" => render_list_block::<S>(el, pal, ui, key, vp),
        "ListItem" => render_list_item::<S>(el, pal, ui, key, vp),
        "Steps" => {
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
                let mut tc =
                    col()
                        .gap(1.0)
                        .child(txt(pal, s(item, "title"), type_::LABEL, pal.t.text));
                if !s(item, "details").is_empty() {
                    tc = tc.child(muted(pal, s(item, "details")));
                }
                c = c.child(r.child(tc));
            }
            c
        }
        _ => render_rest::<S>(el, pal, ui, key, vp),
    }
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

fn token_mono() -> rune::TextStyle {
    type_::BODY.mono()
}

/// How a decoded image is fitted into its placement box: `Contain`
/// letterboxes (`Fit`, aspect preserved, never cropped or stretched)
/// for hero/large images; `Fill` crops for small fixed thumbs.
#[derive(Clone, Copy, PartialEq)]
enum ImgFit {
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
fn image_place(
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

fn render_image_like(pal: &Palette, ui: &crate::OpenUiState, el: &Element, key: &str) -> El {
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

fn render_entity_list(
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

/// `iconVariant` tokens for IconText, mapped onto palette colors:
/// muted/secondary variants use the secondary text color, semantic
/// success/danger/warning variants use their accents, and anything
/// else (including unset) uses the primary accent (the historical
/// default). Color equality is exact, so tests can pin the mapping.
fn icon_variant_color(pal: &Palette, variant: &str) -> Color {
    match variant {
        "subtle" | "muted" | "secondary" => pal.t.text_secondary,
        "success" => pal.accent(4),
        "danger" | "error" => pal.accent(2),
        "warning" => pal.accent(3),
        _ => pal.accent(0),
    }
}

fn render_list_item<S: HostState + 'static>(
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
        let lbl = s(el, "actionLabel");
        let plan = plan_of(el);
        let form = None::<String>;
        c = c.child(kit_button::<S>(
            pal,
            lbl.clone(),
            "secondary",
            false,
            ControlSize::Regular,
            &format!("{key}/action"),
            form,
            plan,
        ));
    }
    c
}

fn render_list_block<S: HostState + 'static>(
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

fn render_rest<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    match el.name.as_str() {
        "Form" => {
            let prev = vp.form.clone();
            vp.form = Some(s(el, "name"));
            let mut c = col()
                .key(key.to_string())
                .role("form")
                .label(s(el, "name"))
                .w_full()
                .gap(12.0);
            let fields = elems(el, "fields");
            let fkeys = sibling_keys(key, &fields);
            for (i, f) in fields.into_iter().enumerate() {
                c = c.child(render_named::<S>(f, pal, ui, &fkeys[i], i, vp));
            }
            // Fields may also arrive as `children` in older programs.
            if elems(el, "fields").is_empty() {
                let kids = children(el);
                let kkeys = sibling_keys(key, &kids);
                for (i, f) in kids.into_iter().enumerate() {
                    c = c.child(render_named::<S>(f, pal, ui, &kkeys[i], i, vp));
                }
            }
            if let Some(b) = prop_elem(el, "buttons") {
                let bk = node_key(key, b, 0, 0);
                c = c.child(render_named::<S>(b, pal, ui, &bk, 0, vp));
            }
            vp.form = prev;
            c
        }
        "FormControl" => {
            let mut c = col().key(key.to_string()).w_full().gap(4.0).child(txt(
                pal,
                s(el, "label"),
                type_::LABEL,
                pal.t.text,
            ));
            if let Some(input) = prop_elem(el, "input") {
                let ik = node_key(key, input, 0, 0);
                c = c.child(render_named::<S>(input, pal, ui, &ik, 0, vp));
            }
            if !s(el, "hint").is_empty() {
                c = c.child(muted(pal, s(el, "hint")));
            }
            c
        }
        "Input" | "TextArea" => render_text_field::<S>(el, pal, ui, key, vp),
        "DatePicker" => render_date_picker::<S>(pal, ui, el, key, vp),
        "Select" => render_select::<S>(el, pal, ui, key, vp),
        "Slider" => render_slider::<S>(el, pal, ui, key, vp),
        "CheckBoxGroup" => render_check_group::<S>(el, pal, ui, key, vp),
        "RadioGroup" => render_radio_group::<S>(el, pal, ui, key, vp),
        "SwitchGroup" => render_switch_group::<S>(el, pal, ui, key, vp),
        "Chips" => render_chips::<S>(el, pal, ui, key, vp, false),
        "OptionCards" => render_chips::<S>(el, pal, ui, key, vp, true),
        "Button" => {
            let lbl = s(el, "label");
            kit_button::<S>(
                pal,
                lbl,
                &s(el, "variant"),
                s(el, "type") == "destructive",
                control_size_of(el),
                key,
                vp.form.clone(),
                plan_of(el),
            )
        }
        "Buttons" => {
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
        "IconButton" => {
            let icon_name = icon_name_prop(el);
            let name = s(el, "name");
            let box_px = match s(el, "size").as_str() {
                "xs" | "mini" => 26.0,
                "sm" | "small" => 30.0,
                "lg" | "large" => 40.0,
                "xl" => 46.0,
                _ => 34.0,
            };
            let variant = s(el, "variant");
            let (fill_c, ink) = match variant.as_str() {
                "primary" => (pal.accent(0), Color::WHITE),
                "destructive" | "danger" => (pal.accent(2), Color::WHITE),
                "ghost" | "tertiary" => (Color::TRANSPARENT, pal.t.text),
                _ => (pal.t.control_off, pal.t.text),
            };
            let radius = match s(el, "shape").as_str() {
                "circle" | "round" => box_px / 2.0,
                "square" => 3.0,
                _ => 8.0,
            };
            match crate::icons::icon_el(&icon_name, box_px * 0.55, ink) {
                Some(glyph) => {
                    let form = vp.form.clone();
                    let plan = plan_of(el);
                    let lbl = name.clone();
                    rune_el()
                        .key(key.to_string())
                        .role("button")
                        .label(if name.is_empty() {
                            icon_name.clone()
                        } else {
                            name
                        })
                        .focusable(true)
                        .size(box_px, box_px)
                        .radius(radius)
                        .fill(fill_c)
                        .center()
                        .on_press(move |st: &mut S| {
                            submit(st.openui(), form.as_deref(), &lbl, plan.as_ref());
                        })
                        .child(glyph.key(format!("{key}/glyph")))
                }
                None => kit_button::<S>(
                    pal,
                    if icon_name.is_empty() {
                        name
                    } else {
                        format!("[unknown icon: {icon_name}]")
                    },
                    &variant,
                    false,
                    control_size_of(el),
                    key,
                    vp.form.clone(),
                    plan_of(el),
                ),
            }
        }
        "Tabs" => render_tabs::<S>(el, pal, ui, key, vp),
        "Accordion" => {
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
        "Carousel" => render_carousel::<S>(el, pal, ui, key, vp),
        "Modal" => render_modal::<S>(el, pal, ui, key, vp),
        "Table" => render_table::<S>(el, pal, ui, key, vp),
        "EditableTable" => render_editable_table::<S>(pal, ui, el, key, vp),
        "ImageGallery" => {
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
        "BarChart"
        | "LineChart"
        | "AreaChart"
        | "HorizontalBarChart"
        | "PieChart"
        | "RadialChart"
        | "SingleStackedBarChart"
        | "RadarChart"
        | "ScatterChart" => render_chart(pal, el, key),
        "SnippetCardBlock" | "OverviewCardBlock" | "ContextCardBlock" | "CompositeCardBlock"
        | "VisualCardBlock" => render_card_block::<S>(el, pal, ui, key, vp),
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
                .child(txt(pal, msg, type_::LABEL, pal.t.text_secondary))
        }
        _ => (vp.leaf)(el, key).unwrap_or_else(|| diagnostic(pal, el, key)),
    }
}

fn field_shell(pal: &Palette, ui: &crate::OpenUiState, el: &Element, key: &str, control: El) -> El {
    let _ = el;
    let mut c = col()
        .key(format!("{key}/shell"))
        .w_full()
        .gap(4.0)
        .child(control);
    if let Some(err) = ui.field_errors.get(key) {
        c = c.child(txt(pal, err.clone(), type_::LABEL, pal.accent(2)));
    }
    c
}

fn render_text_field<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let fkey = draft_key_of(vp, key, vp.form.as_deref(), el);
    let name = s(el, "name");
    let placeholder = s(el, "placeholder");
    let seed = match inst_for(vp, key) {
        Some(inst) => ui.controller.field_text_for(inst),
        None => ui.controller.field_text(&field_key(vp.form.as_deref(), el)),
    };
    let fallback = TextEdit::new(seed.clone());
    let edit = ui.edits.get(&fkey).unwrap_or(&fallback);
    let form = vp.form.clone();
    let comp = el.name.clone();
    let multi = el.name == "TextArea";
    let rows = if multi {
        num(el, "rows").max(1.0) as usize
    } else {
        1
    };
    let mut input = text_input(edit, type_::BODY)
        .key(key.to_string())
        .label(if placeholder.is_empty() {
            name.clone()
        } else {
            placeholder.clone()
        })
        .role("textbox")
        .w_full()
        .h(if multi {
            (rows as f32 * 20.0 + 16.0).max(36.0)
        } else {
            36.0
        })
        .px(10.0)
        .radius(8.0)
        .fill(pal.t.control_off)
        .color(pal.t.text);
    if multi {
        // Center the empty two-row prompt; keep the full writing area
        // available to the draft, including wrapped and pasted text.
        input = input.py(if rows == 2 && edit.text.is_empty() {
            19.
        } else {
            8.
        });
    } else {
        input = input.single_line().py(9.);
    }
    if s(el, "type") == "password" {
        input = input.secure();
    }
    if !placeholder.is_empty() {
        input = input.placeholder(placeholder, pal.t.text_secondary);
    }
    let fk2 = fkey.clone();
    let nm2 = name.clone();
    let cmp2 = comp.clone();
    let seed2 = seed.clone();
    let form2 = form.clone();
    let fk3 = fk2.clone();
    let bind = bind_of(vp, key, el);
    let input = input
        .on_edit(move |st: &mut S| {
            st.openui()
                .edits
                .entry(fk3.clone())
                .or_insert_with(|| TextEdit::new(seed2.clone()))
        })
        .on_input_change(move |st: &mut S, _tx: &mut rune::Tx| {
            st.openui()
                .on_field_typed(form2.as_deref(), &cmp2, &nm2, &fk2, bind.as_deref());
        });
    field_shell(pal, ui, el, &fkey.clone(), input)
}

fn current_value(ui: &crate::OpenUiState, form: Option<&str>, el: &Element) -> Value {
    ui.controller.field_value(form, &s(el, "name"))
}

/// Real calendar field: the Rune kit month grid (keyboard roving
/// focus, month/year navigation, range two-pick) bound to retained
/// per-instance [`rune_kit::DatePickerState`]. Single mode writes an
/// ISO `YYYY-MM-DD` string; range mode writes `{start, end}` (and
/// reads all three documented forms). See `date_picker_state_for_value`.
fn render_date_picker<S: HostState + 'static>(
    pal: &Palette,
    ui: &crate::OpenUiState,
    el: &Element,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let fkey = draft_key_of(vp, key, vp.form.as_deref(), el);
    let name = s(el, "name");
    let form = vp.form.clone();
    let range_mode =
        inst_for(vp, key).is_some_and(|i| i.range_mode) || s(el, "mode").contains("range");
    let local_state;
    let state_ref: &rune_kit::DatePickerState = match ui.date_pickers.get(&fkey) {
        Some(st) => st,
        None => {
            // Not yet seeded by a sync (first frame): build view state
            // from the runtime value; on_edit seeds the retained copy.
            let v = match inst_for(vp, key) {
                Some(inst) => ui.controller.field_value_for(inst),
                None => current_value(ui, form.as_deref(), el),
            };
            local_state = crate::date_picker_state_for_value(&v, range_mode);
            &local_state
        }
    };
    let selected_text = if range_mode {
        state_ref
            .selected_range()
            .map(|r| format!("{} .. {}", r.start, r.end))
            .unwrap_or_default()
    } else {
        state_ref
            .selected()
            .map(|d| d.to_string())
            .unwrap_or_default()
    };
    let fk = fkey.clone();
    let nm = name.clone();
    let form_c = form.clone();
    let bind = bind_of(vp, key, el);
    let bind_c = bind.clone();
    let mut picker = rune_kit::DatePicker::new(state_ref)
        .key(key.to_string())
        .on_edit(move |st: &mut S| {
            st.openui()
                .date_pickers
                .entry(fk.clone())
                .or_insert_with(|| rune_kit::DatePickerState::new(None))
        });
    if range_mode {
        let nm2 = nm.clone();
        let fk2 = fkey.clone();
        picker = picker.on_select_range(move |st: &mut S, r: rune_kit::DateRange| {
            let mut m = openui_lang::Map::new();
            m.insert("start".into(), Value::Str(r.start.to_string()));
            m.insert("end".into(), Value::Str(r.end.to_string()));
            st.openui().on_field_chosen(
                form_c.as_deref(),
                "DatePicker",
                &nm2,
                &fk2,
                Value::Map(m),
                bind_c.as_deref(),
            );
        });
    } else {
        let nm2 = nm.clone();
        let fk2 = fkey.clone();
        picker = picker.on_select(move |st: &mut S, d: rune_kit::DateValue| {
            st.openui().on_field_chosen(
                form_c.as_deref(),
                "DatePicker",
                &nm2,
                &fk2,
                Value::Str(d.to_string()),
                bind_c.as_deref(),
            );
        });
    }
    let calendar = picker.build(&pal.kit);
    let mut body = col()
        .key(format!("{key}/body"))
        .w_full()
        .gap(6.0)
        .child(calendar);
    if !selected_text.is_empty() {
        let fk3 = fkey.clone();
        let nm3 = name.clone();
        let form3 = form.clone();
        let bind3 = bind.clone();
        let clear = rune_el()
            .key(format!("{key}/clear"))
            .role("button")
            .label("Clear date")
            .focusable(true)
            .px(8.0)
            .py(3.0)
            .radius(6.0)
            .fill(pal.t.control_off)
            .on_press(move |st: &mut S| {
                st.openui().on_field_chosen(
                    form3.as_deref(),
                    "DatePicker",
                    &nm3,
                    &fk3,
                    Value::Null,
                    bind3.as_deref(),
                );
            })
            .child(inline_txt(pal, "Clear", type_::LABEL, pal.t.text));
        body = body.child(
            row()
                .key(format!("{key}/value-row"))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    inline_txt(pal, selected_text, type_::LABEL, pal.t.text)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                )
                .child(clear),
        );
    }
    field_shell(pal, ui, el, &fkey, body)
}

// Use the same native indicator for ordinary selects and editable cells.
// Keep it at the trailing edge rather than appending a literal v to the value.
fn select_face(pal: &Palette, name: String, expanded: bool) -> El {
    let glyph = if expanded {
        "chevron-up"
    } else {
        "chevron-down"
    };
    row()
        .w_full()
        .gap(4.)
        .center_y()
        .child(
            text(name)
                .font(type_::BODY)
                .color(pal.t.text)
                .min_w(0.)
                .grow(1.)
                .shrink(),
        )
        .child(crate::icons::icon_el(glyph, 15., pal.t.text_secondary).expect("bundled chevron"))
}

fn render_select<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let fkey = draft_key_of(vp, key, vp.form.as_deref(), el);
    let bind = bind_of(vp, key, el);
    let name = s(el, "name");
    let cur = match current_value(ui, vp.form.as_deref(), el) {
        Value::Str(v) => v,
        Value::Null => s(el, "value"),
        other => value_display(&other),
    };
    let items: Vec<(String, String)> = elems(el, "items")
        .iter()
        .map(|i| {
            let v = s(i, "value");
            let l = s(i, "label");
            (v.clone(), if l.is_empty() { v } else { l })
        })
        .collect();
    let cur_label = items
        .iter()
        .find(|(v, _)| *v == cur)
        .map(|(_, l)| l.clone())
        .unwrap_or_else(|| cur.clone());
    let placeholder = s(el, "placeholder");
    let shown = if cur_label.is_empty() && !placeholder.is_empty() {
        placeholder
    } else {
        cur_label
    };
    let mut c = col().key(format!("{key}/shell")).w_full().gap(4.0);
    let toggle_key = fkey.clone();
    let trigger_h = match s(el, "size").as_str() {
        "sm" | "small" => 28.0,
        "lg" | "large" => 44.0,
        _ => 36.0,
    };
    let btn = rune_el()
        .key(format!("{key}/trigger"))
        .role("button")
        .label(format!("Select {name}"))
        .focusable(true)
        .w_full()
        .h(trigger_h)
        .px(10.0)
        .center_y()
        .radius(8.0)
        .fill(pal.t.control_off)
        .on_press(move |st: &mut S| {
            let u = st.openui();
            if !u.open_selects.remove(&toggle_key) {
                u.open_selects.insert(toggle_key.clone());
            }
        })
        .child(select_face(pal, shown, ui.open_selects.contains(&fkey)));
    c = c.child(btn);
    if ui.open_selects.contains(&fkey) {
        for (i, (v, l)) in items.iter().enumerate() {
            let vv = v.clone();
            let nm = name.clone();
            let fk = fkey.clone();
            let fm = vp.form.clone();
            let bd = bind.clone();
            let opt = rune_el()
                .key(format!("{key}/option#{i}"))
                .role("button")
                .label(l.clone())
                .focusable(true)
                .w_full()
                .px(10.0)
                .py(6.0)
                .radius(6.0)
                .fill(if *v == cur {
                    pal.accent(0).alpha(0.25)
                } else {
                    Color::TRANSPARENT
                })
                .on_press(move |st: &mut S| {
                    st.openui().on_field_chosen(
                        fm.as_deref(),
                        "Select",
                        &nm,
                        &fk,
                        Value::Str(vv.clone()),
                        bd.as_deref(),
                    );
                    st.openui().open_selects.remove(&fk);
                })
                .child(txt(pal, l.clone(), type_::BODY, pal.t.text));
            c = c.child(opt);
        }
    }
    if let Some(err) = ui.field_errors.get(&fkey) {
        c = c.child(txt(pal, err.clone(), type_::LABEL, pal.accent(2)));
    }
    c
}

fn render_slider<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let fkey = draft_key_of(vp, key, vp.form.as_deref(), el);
    let bind = bind_of(vp, key, el);
    let name = s(el, "name");
    let label = {
        let l = s(el, "label");
        if l.is_empty() { name.clone() } else { l }
    };
    let min = num(el, "min");
    let max = num(el, "max").max(min + 1.0);
    let step = num(el, "step");
    let vals: Vec<f64> = {
        let cur = current_value(ui, vp.form.as_deref(), el);
        let from_cur = nums(&cur);
        if from_cur.is_empty() {
            match el.props.get("defaultValue") {
                Some(v) => nums(v),
                None => Vec::new(),
            }
        } else {
            from_cur
        }
    };
    let form = vp.form.clone();
    let mut c = col().key(format!("{key}/shell")).w_full().gap(4.0);
    let is_range = s(el, "variant") == "range" || vals.len() >= 2;
    if is_range {
        let lo = vals.first().copied().unwrap_or(min).clamp(min, max);
        let hi = vals.get(1).copied().unwrap_or(max).clamp(min, max).max(lo);
        let nm = name.clone();
        let fk = fkey.clone();
        let fm = form.clone();
        let bd = bind.clone();
        let slider = RangeSlider::new(key.to_string(), lo as f32, hi as f32)
            .range(min as f32..=max as f32)
            .step(step as f32)
            .label(label)
            .fill()
            .low_value_text(value_display(&Value::Num(lo)))
            .high_value_text(value_display(&Value::Num(hi)))
            .on_change(
                move |st: &mut S, handle: RangeHandle, v: f32, _done: bool| {
                    let pair = match handle {
                        RangeHandle::Low => (v as f64, hi),
                        RangeHandle::High => (lo, v as f64),
                    };
                    st.openui().on_field_chosen(
                        fm.as_deref(),
                        "Slider",
                        &nm,
                        &fk,
                        Value::List(vec![Value::Num(pair.0), Value::Num(pair.1)]),
                        bd.as_deref(),
                    );
                },
            )
            .build(&pal.kit);
        c = c.child(slider);
    } else {
        let cur = vals.first().copied().unwrap_or(min).clamp(min, max);
        let nm = name.clone();
        let fk = fkey.clone();
        let fm = form.clone();
        let bd = bind.clone();
        let slider = KitSlider::new(key.to_string(), cur as f32)
            .range(min as f32..=max as f32)
            .step(step as f32)
            .label(label)
            .fill()
            .value_text(value_display(&Value::Num(cur)))
            .on_change(move |st: &mut S, v: f32, _done: bool| {
                st.openui().on_field_chosen(
                    fm.as_deref(),
                    "Slider",
                    &nm,
                    &fk,
                    Value::List(vec![Value::Num(v as f64)]),
                    bd.as_deref(),
                );
            })
            .build(&pal.kit);
        c = c.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(slider.grow(1.0))
                .child(
                    text(value_display(&Value::Num(cur)))
                        .font(type_::LABEL)
                        .color(pal.t.text),
                ),
        );
    }
    if let Some(err) = ui.field_errors.get(&fkey) {
        c = c.child(txt(pal, err.clone(), type_::LABEL, pal.accent(2)));
    }
    c
}

fn bool_map(v: &Value) -> Vec<(String, bool)> {
    match v {
        Value::Map(m) => m
            .iter()
            .map(|(k, val)| (k.clone(), matches!(val, Value::Bool(true))))
            .collect(),
        _ => Vec::new(),
    }
}

fn render_check_group<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let fkey = draft_key_of(vp, key, vp.form.as_deref(), el);
    let bind = bind_of(vp, key, el);
    let name = s(el, "name");
    let cur = bool_map(&current_value(ui, vp.form.as_deref(), el));
    let mut c = col().key(format!("{key}/shell")).w_full().gap(4.0);
    for (i, item) in elems(el, "items").into_iter().enumerate() {
        let iname = s(item, "name");
        let checked = cur
            .iter()
            .find(|(k, _)| *k == iname)
            .map(|(_, b)| *b)
            .unwrap_or_else(|| truthy(item, "defaultChecked"));
        let lbl = s(item, "label");
        let mark = if checked { "square-check" } else { "square" };
        let ink = if checked {
            pal.kit.c.bg_icon_button_contrast
        } else {
            pal.t.text_secondary
        };
        let nm = name.clone();
        let fk = fkey.clone();
        let fm = vp.form.clone();
        let in2 = iname.clone();
        let now = !checked;
        let cur2 = cur.clone();
        let bd = bind.clone();
        let row_el = row()
            .center_y()
            .gap(8.)
            .key(format!("{key}/item#{i}"))
            .role("checkbox")
            .checked(checked)
            .label(lbl.clone())
            .focusable(true)
            .w_full()
            .py(4.0)
            .on_press(move |st: &mut S| {
                let mut m = openui_lang::Map::new();
                let mut found = false;
                for (k, b) in &cur2 {
                    if *k == in2 {
                        m.insert(k.clone(), Value::Bool(now));
                        found = true;
                    } else {
                        m.insert(k.clone(), Value::Bool(*b));
                    }
                }
                if !found {
                    m.insert(in2.clone(), Value::Bool(now));
                }
                st.openui().on_field_chosen(
                    fm.as_deref(),
                    "CheckBoxGroup",
                    &nm,
                    &fk,
                    Value::Map(m),
                    bd.as_deref(),
                );
            })
            .child(crate::icons::icon_el(mark, 19., ink).expect("bundled checkbox"))
            .child(
                inline_txt(pal, lbl, type_::BODY, pal.t.text)
                    .grow(1.)
                    .shrink()
                    .min_w(0.),
            );
        c = c.child(row_el);
        if !s(item, "description").is_empty() {
            c = c.child(muted(pal, s(item, "description")));
        }
    }
    if let Some(err) = ui.field_errors.get(&fkey) {
        c = c.child(txt(pal, err.clone(), type_::LABEL, pal.accent(2)));
    }
    c
}

fn render_radio_group<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let fkey = draft_key_of(vp, key, vp.form.as_deref(), el);
    let bind = bind_of(vp, key, el);
    let name = s(el, "name");
    let cur = match current_value(ui, vp.form.as_deref(), el) {
        Value::Str(v) => v,
        _ => s(el, "defaultValue"),
    };
    let mut c = col().key(format!("{key}/shell")).w_full().gap(4.0);
    for (i, item) in elems(el, "items").into_iter().enumerate() {
        let v = s(item, "value");
        let selected = v == cur;
        let lbl = format!(
            "{} {}",
            if selected { "(x)" } else { "( )" },
            s(item, "label")
        );
        let nm = name.clone();
        let fk = fkey.clone();
        let fm = vp.form.clone();
        let vv = v.clone();
        let bd = bind.clone();
        let row_el = rune_el()
            .key(format!("{key}/item#{i}"))
            .role("radio")
            .checked(selected)
            .label(lbl.clone())
            .focusable(true)
            .w_full()
            .py(4.0)
            .on_press(move |st: &mut S| {
                st.openui().on_field_chosen(
                    fm.as_deref(),
                    "RadioGroup",
                    &nm,
                    &fk,
                    Value::Str(vv.clone()),
                    bd.as_deref(),
                );
            })
            .child(txt(pal, lbl, type_::BODY, pal.t.text));
        c = c.child(row_el);
        if !s(item, "description").is_empty() {
            c = c.child(muted(pal, s(item, "description")));
        }
    }
    if let Some(err) = ui.field_errors.get(&fkey) {
        c = c.child(txt(pal, err.clone(), type_::LABEL, pal.accent(2)));
    }
    c
}

/// SwitchGroup `variant` → (track width, track height, knob) in px.
fn switch_dims(variant: &str) -> (f32, f32, f32) {
    match variant {
        "xs" | "sm" | "s" | "small" => (30.0, 18.0, 14.0),
        "lg" | "l" | "large" => (46.0, 26.0, 22.0),
        "xl" => (54.0, 30.0, 26.0),
        _ => (38.0, 22.0, 18.0),
    }
}

fn render_switch_group<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let fkey = draft_key_of(vp, key, vp.form.as_deref(), el);
    let bind = bind_of(vp, key, el);
    let name = s(el, "name");
    let cur = bool_map(&current_value(ui, vp.form.as_deref(), el));
    let mut c = col().key(format!("{key}/shell")).w_full().gap(4.0);
    for (i, item) in elems(el, "items").into_iter().enumerate() {
        let iname = s(item, "name");
        let checked = cur
            .iter()
            .find(|(k, _)| *k == iname)
            .map(|(_, b)| *b)
            .unwrap_or_else(|| truthy(item, "defaultChecked"));
        let mut r = row()
            .key(format!("{key}/item#{i}"))
            .w_full()
            .gap(8.0)
            .center_y();
        let nm = name.clone();
        let fk = fkey.clone();
        let fm = vp.form.clone();
        let in2 = iname.clone();
        let now = !checked;
        let cur2 = cur.clone();
        let bd = bind.clone();
        // `variant` selects the track size (sm/lg/xl tokens; unset is
        // the historical 38x22 track).
        let (track_w, track_h, knob) = switch_dims(&s(el, "variant"));
        let knob_x = if checked { track_w - knob - 2.0 } else { 2.0 };
        let knob_y = (track_h - knob) / 2.0;
        let sw = rune_el()
            .key(format!("{key}/switch#{i}"))
            .role("switch")
            .label(s(item, "label"))
            .checked(checked)
            .focusable(true)
            .size(track_w, track_h)
            .radius(track_h / 2.0)
            .fill(if checked {
                pal.accent(0)
            } else {
                pal.t.control_off
            })
            .on_press(move |st: &mut S| {
                let mut m = openui_lang::Map::new();
                let mut found = false;
                for (k, b) in &cur2 {
                    if *k == in2 {
                        m.insert(k.clone(), Value::Bool(now));
                        found = true;
                    } else {
                        m.insert(k.clone(), Value::Bool(*b));
                    }
                }
                if !found {
                    m.insert(in2.clone(), Value::Bool(now));
                }
                st.openui().on_field_chosen(
                    fm.as_deref(),
                    "SwitchGroup",
                    &nm,
                    &fk,
                    Value::Map(m),
                    bd.as_deref(),
                );
            })
            .child(
                rune_el()
                    .key(format!("{key}/knob#{i}"))
                    .size(knob, knob)
                    .radius(knob / 2.0)
                    .fill(pal.t.knob)
                    .absolute(knob_x, knob_y),
            );
        r = r.child(sw).child(
            inline_txt(pal, s(item, "label"), type_::BODY, pal.t.text)
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        );
        c = c.child(r);
        if !s(item, "description").is_empty() {
            c = c.child(muted(pal, s(item, "description")));
        }
    }
    c
}

fn render_chips<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
    cards: bool,
) -> El {
    let fkey = draft_key_of(vp, key, vp.form.as_deref(), el);
    let bind = bind_of(vp, key, el);
    let name = s(el, "name");
    let multi = s(el, "type") == "multiple" || (!cards && s(el, "type").is_empty());
    let cur = current_value(ui, vp.form.as_deref(), el);
    let cur_strs: Vec<String> = match &cur {
        Value::Str(v) => vec![v.clone()],
        Value::List(l) => l.iter().map(value_display).collect(),
        _ => match el.props.get("defaultValue") {
            Some(Value::Str(v)) => vec![v.clone()],
            Some(Value::List(l)) => l.iter().map(value_display).collect(),
            _ => Vec::new(),
        },
    };
    let mut wrap = row().key(format!("{key}/shell")).w_full().gap(6.0);
    let mut colwrap = col().key(format!("{key}/shell")).w_full().gap(6.0);
    for (i, item) in elems(el, "items").into_iter().enumerate() {
        let v = s(item, "value");
        let selected = cur_strs.contains(&v);
        let title = if cards {
            s(item, "title")
        } else {
            let l = s(item, "label");
            if l.is_empty() { v.clone() } else { l }
        };
        let disabled = truthy(item, "disabled");
        let nm = name.clone();
        let fk = fkey.clone();
        let fm = vp.form.clone();
        let bd = bind.clone();
        let vv = v.clone();
        let cur2 = cur_strs.clone();
        let press = move |st: &mut S| {
            let val = if multi {
                let mut list: Vec<Value> = cur2.iter().map(|x| Value::Str(x.clone())).collect();
                if let Some(pos) = cur2.iter().position(|x| *x == vv) {
                    list.remove(pos);
                } else {
                    list.push(Value::Str(vv.clone()));
                }
                Value::List(list)
            } else {
                Value::Str(vv.clone())
            };
            st.openui().on_field_chosen(
                fm.as_deref(),
                if cards { "OptionCards" } else { "Chips" },
                &nm,
                &fk,
                val,
                bd.as_deref(),
            );
        };
        if cards {
            let mut cc = col()
                .key(format!("{key}/item#{i}"))
                .role("button")
                .label(title.clone())
                .focusable(!disabled)
                .padding(10.0)
                .gap(2.0)
                .radius(10.0)
                .fill(if selected {
                    pal.accent(0).alpha(0.25)
                } else {
                    pal.t.card
                })
                .child(txt(
                    pal,
                    title,
                    type_::LABEL,
                    if disabled {
                        pal.t.text_secondary
                    } else {
                        pal.t.text
                    },
                ));
            if !disabled {
                cc = cc.on_press(press);
            }
            if !s(item, "subtitle").is_empty() {
                cc = cc.child(muted(pal, s(item, "subtitle")));
            }
            colwrap = colwrap.child(cc);
        } else {
            let fg = if selected && !disabled {
                Color::WHITE
            } else {
                pal.t.text_secondary
            };
            let mut chip_inner = row()
                .key(format!("{key}/item#{i}/inner"))
                .gap(5.0)
                .center_y();
            let chip_icon = icon_name_prop(item);
            if !chip_icon.is_empty() {
                chip_inner = chip_inner.child(glyph_or_note(
                    ui,
                    pal,
                    &chip_icon,
                    14.0,
                    fg,
                    &format!("{key}/item#{i}/icon"),
                ));
            }
            chip_inner = chip_inner.child(txt(pal, title.clone(), type_::LABEL, fg));
            let mut chip = rune_el()
                .key(format!("{key}/item#{i}"))
                .role("button")
                .label(title.clone())
                .focusable(!disabled)
                .px(10.0)
                .py(5.0)
                .radius(999.0)
                .fill(if selected && !disabled {
                    pal.accent(0)
                } else {
                    pal.t.control_off
                })
                .child(chip_inner);
            if !disabled {
                chip = chip.on_press(press);
            }
            wrap = wrap.child(chip);
        }
    }
    if cards { colwrap } else { wrap }
}

fn render_tabs<S: HostState + 'static>(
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

fn render_carousel<S: HostState + 'static>(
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
                        collect_elems_value(kid, &mut v);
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

fn render_modal<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let placeholder = rune_el().key(key.to_string()).size(1.0, 1.0);
    if !resolved_truthy(ui, el, "open") {
        return placeholder;
    }
    let kids = children(el);
    let kkeys = sibling_keys(key, &kids);
    let dlg_width = match s(el, "size").as_str() {
        "sm" | "small" => 360.0,
        "lg" | "large" => 640.0,
        _ => 480.0,
    };
    let mut dlg = Dialog::new(key.to_string(), s(el, "title"))
        .open(true)
        .fit()
        .click_outside(true)
        .width(dlg_width);
    // Backdrop click, Escape and the close button all funnel into
    // on_close, which writes the open $binding false (when bound).
    let bind = bind_name(el, "open");
    dlg = dlg.on_close(move |st: &mut S| {
        let u = st.openui();
        if let Some(b) = &bind {
            u.controller.write(b, Value::Bool(false));
        }
        u.sync_edits_after_action();
    });
    // A bounded-width wrapper keeps wrapped text inside the panel
    // (the fit dialog otherwise sizes to unwrapped intrinsic width).
    let mut body = col()
        .key(format!("{key}/body"))
        .w((dlg_width - 48.0).max(160.0))
        .gap(10.0);
    for (i, kid) in kids.into_iter().enumerate() {
        body = body.child(render_named::<S>(kid, pal, ui, &kkeys[i], i, vp));
    }
    dlg = dlg.child(body);
    let mut layer = vp.layer.borrow_mut();
    dlg.build(&pal.kit, &mut layer);
    placeholder
}

/// Canonical scoped keys for the element values in one Table column's
/// `data` list, parallel to the top-level items (`None` for scalars).
/// Mirrors the walk in lib.rs: elements are collected through nested
/// lists, then keyed by flattened position under the column's key.
fn data_elem_keys(col_key: &str, data: &[Value]) -> Vec<Option<String>> {
    fn collect<'a>(items: &'a [Value], out: &mut Vec<&'a Element>) {
        for it in items {
            match it {
                Value::Element(e) => out.push(e.as_ref()),
                Value::List(l) => collect(l, out),
                _ => {}
            }
        }
    }
    let mut elems: Vec<&Element> = Vec::new();
    collect(data, &mut elems);
    let flat = sibling_keys(col_key, &elems);
    let mut next = 0usize;
    let mut out: Vec<Option<String>> = Vec::with_capacity(data.len());
    for item in data {
        match item {
            Value::Element(_) => {
                out.push(flat.get(next).cloned());
                next += 1;
            }
            Value::List(_) => {
                let mut inner: Vec<&Element> = Vec::new();
                if let Value::List(l) = item {
                    collect(l, &mut inner);
                }
                next += inner.len();
                out.push(None);
            }
            _ => out.push(None),
        }
    }
    out
}

fn cell_el<S: HostState + 'static>(
    pal: &Palette,
    ui: &crate::OpenUiState,
    v: &Value,
    key: &str,
    vp: &mut Viewport,
) -> El {
    match v {
        Value::Element(e) => render_named::<S>(e, pal, ui, key, 0, vp),
        Value::Null => txt(pal, "", type_::BODY, pal.t.text).key(key.to_string()),
        other => txt(pal, value_display(other), type_::BODY, pal.t.text).key(key.to_string()),
    }
}

/// Column types whose cells right-align and get numeric formatting.
fn is_numeric_col_type(ty: &str) -> bool {
    matches!(ty, "number" | "currency" | "percent")
}

/// Insert thousands separators into a digit string (no sign/dot).
fn group_digits(digits: &str) -> String {
    let bytes = digits.as_bytes();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(*b as char);
    }
    out
}

/// Format a finite number with thousands grouping and at most
/// `max_dec` decimals (trailing zeros trimmed). Non-finite values
/// fall back to the plain display.
fn fmt_grouped(v: f64, max_dec: usize) -> String {
    if !v.is_finite() {
        return value_display(&Value::Num(v));
    }
    let raw = format!("{v:.max_dec$}");
    let (sign, raw) = match raw.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", raw.as_str()),
    };
    let (int, frac) = match raw.split_once('.') {
        Some((i, f)) => (i, f.trim_end_matches('0')),
        None => (raw, ""),
    };
    let mut s = format!("{sign}{}", group_digits(int));
    if !frac.is_empty() {
        s.push('.');
        s.push_str(frac);
    }
    s
}

/// Display formatting for a scalar Table cell by `Col.type`:
/// - `number`: grouped, up to 2 decimals trimmed (`1,234.5`)
/// - `currency`: `$` + grouped, 2 decimals (`$1,234.50`; sign first)
/// - `percent`: fraction ×100, grouped, up to 1 decimal + `%`
///   (`0.25` → `25%`)
/// - `date`: ISO timestamps trimmed to the `YYYY-MM-DD` date part;
///   anything else passes through unchanged
/// - other/unset: the plain [`value_display`] text
///
/// Non-numeric values in numeric columns pass through undoctored
/// (never a fabricated number), and element cells never reach here.
fn format_typed_value(ty: &str, v: &Value) -> String {
    let numeric = match v {
        Value::Num(n) => Some(*n),
        Value::Str(t) => t.parse::<f64>().ok(),
        _ => None,
    };
    match ty {
        "number" => numeric.map_or_else(|| value_display(v), |n| fmt_grouped(n, 2)),
        "currency" => numeric.map_or_else(
            || value_display(v),
            |n| {
                // Exactly two decimals (no trimming), grouped, with
                // the sign before the dollar prefix.
                let raw = format!("{n:.2}");
                let (sign, raw) = match raw.strip_prefix('-') {
                    Some(rest) => ("-", rest),
                    None => ("", raw.as_str()),
                };
                let (int, frac) = raw.split_once('.').unwrap_or((raw, "00"));
                format!("{sign}${}.{}", group_digits(int), frac)
            },
        ),
        "percent" => numeric.map_or_else(
            || value_display(v),
            |n| format!("{}%", fmt_grouped(n * 100.0, 1)),
        ),
        "date" => {
            let text = value_display(v);
            let head: String = text.chars().take(10).collect();
            if head.len() == 10
                && crate::is_valid_iso_date(&head)
                && (text.len() == 10
                    || text
                        .as_bytes()
                        .get(10)
                        .is_some_and(|b| *b == b'T' || *b == b' '))
            {
                head
            } else {
                text
            }
        }
        _ => value_display(v),
    }
}

#[allow(clippy::needless_range_loop)]
fn render_table<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let cols = elems(el, "columns");
    let mut c = col().key(key.to_string()).role("table").w_full().gap(0.0);
    // Header row (numeric-typed columns right-align with their cells)
    let mut hr = row().w_full().gap(8.0).py(6.0);
    for (i, coldef) in cols.iter().enumerate() {
        let label_el = if is_numeric_col_type(&s(coldef, "type")) {
            row()
                .key(format!("{key}/h#{i}/in"))
                .w_full()
                .justify_end()
                .child(
                    text(s(coldef, "label"))
                        .font(type_::LABEL)
                        .color(pal.t.text_secondary),
                )
        } else {
            txt(pal, s(coldef, "label"), type_::LABEL, pal.t.text_secondary)
                .key(format!("{key}/h#{i}/in"))
        };
        hr = hr.child(
            col()
                .key(format!("{key}/h#{i}"))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(label_el),
        );
    }
    c = c
        .child(hr)
        .child(rune_el().w_full().h(1.0).fill(pal.t.separator));
    let datas: Vec<Vec<Value>> = cols
        .iter()
        .map(|cd| match cd.props.get("data") {
            Some(Value::List(l)) => l.clone(),
            _ => Vec::new(),
        })
        .collect();
    // Canonical-walk parity for element cells: the walk keys a Col's
    // data elements under the Col's own scoped key, by flattened
    // element position. Mirror that here so inputs inside cells use
    // their canonical instance draft (Focus/shape stay per cell).
    let col_keys = sibling_keys(key, &cols);
    let cell_keys: Vec<Vec<Option<String>>> = datas
        .iter()
        .enumerate()
        .map(|(ci, data)| data_elem_keys(&col_keys[ci], data))
        .collect();
    let rows = datas.iter().map(|d| d.len()).max().unwrap_or(0);
    for ri in 0..rows {
        let mut r = row()
            .key(format!("{key}/row#{ri}"))
            .w_full()
            .gap(8.0)
            .py(5.0);
        for (ci, data) in datas.iter().enumerate() {
            let cell_key = cell_keys[ci]
                .get(ri)
                .cloned()
                .flatten()
                .unwrap_or_else(|| format!("{key}/row#{ri}/cell#{ci}"));
            if let Some(v) = data.get(ri) {
                let col_type = s(cols[ci], "type");
                let numeric = is_numeric_col_type(&col_type) && !matches!(v, Value::Element(_));
                if numeric {
                    r = r.child(
                        row()
                            .key(format!("{cell_key}/w"))
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .justify_end()
                            .child(
                                text(format_typed_value(&col_type, v))
                                    .font(type_::BODY)
                                    .color(pal.t.text),
                            ),
                    );
                } else if matches!(v, Value::Element(_)) {
                    r = r.child(
                        col()
                            .key(format!("{cell_key}/w"))
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .child(cell_el::<S>(pal, ui, v, &cell_key, vp)),
                    );
                } else {
                    // Scalar cell in a non-numeric column: apply the
                    // column's display formatting (date trimming) or
                    // the plain display value.
                    r = r.child(
                        col()
                            .key(format!("{cell_key}/w"))
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .child(txt(
                                pal,
                                format_typed_value(&col_type, v),
                                type_::BODY,
                                pal.t.text,
                            )),
                    );
                }
            }
        }
        c = c.child(r);
        if ri + 1 < rows {
            c = c.child(rune_el().w_full().h(1.0).fill(pal.t.separator));
        }
    }
    if rows == 0 {
        c = c.child(muted(pal, "No rows").key(format!("{key}/empty")));
    }
    c
}

/// Declared options of one EditableTable column as `(value,
/// label)` pairs. The pinned schema declares no options shape for
/// columns, so reading is liberal and documented: an `options` (or
/// `items`, mirroring `Select`) list on the column map/element whose
/// entries are scalars (value = label = display), maps with
/// `value`/`label`, or elements carrying `value`/`label` props
/// (SelectItem-shaped). Anything else yields no options, and a
/// `select` column without options edits as plain text.
fn column_options(c: &Value) -> Vec<(String, String)> {
    let raw = match c {
        Value::Map(m) => m.get("options").or_else(|| m.get("items")),
        Value::Element(e) => e.props.get("options").or_else(|| e.props.get("items")),
        _ => None,
    };
    let Some(Value::List(items)) = raw else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for it in items {
        match it {
            Value::Map(m) => {
                let v = m.get("value").map(value_display).unwrap_or_default();
                let l = m
                    .get("label")
                    .map(value_display)
                    .unwrap_or_else(|| v.clone());
                if !v.is_empty() || !l.is_empty() {
                    out.push((v, l));
                }
            }
            Value::Element(e) => {
                let v = s(e, "value");
                let l = s(e, "label");
                let l = if l.is_empty() { v.clone() } else { l };
                if !v.is_empty() || !l.is_empty() {
                    out.push((v, l));
                }
            }
            other => {
                let v = value_display(other);
                if !v.is_empty() {
                    out.push((v.clone(), v));
                }
            }
        }
    }
    out
}

fn render_editable_table<S: HostState + 'static>(
    pal: &Palette,
    ui: &crate::OpenUiState,
    el: &Element,
    key: &str,
    vp: &mut Viewport,
) -> El {
    // Real write-back grid: cell drafts are retained per (table, row
    // id, column), and every edit writes the full rows value into the
    // runtime field store, so validation and submission payloads
    // carry user edits (see OpenUiState::on_table_cell_edited).
    let name = s(el, "name");
    let form = vp.form.clone();
    // Column definitions: maps or elements with header/label + type.
    let mut headers: Vec<String> = Vec::new();
    let mut col_types: Vec<String> = Vec::new();
    let mut col_options: Vec<Vec<(String, String)>> = Vec::new();
    if let Some(Value::List(cols)) = el.props.get("columns") {
        for c in cols {
            let (h, t) = match c {
                Value::Map(m) => (
                    m.get("header")
                        .or_else(|| m.get("label"))
                        .map(value_display)
                        .unwrap_or_default(),
                    m.get("type").map(value_display).unwrap_or_default(),
                ),
                Value::Element(e) => {
                    let h = s(e, "header");
                    let h = if h.is_empty() { s(e, "label") } else { h };
                    (h, s(e, "type"))
                }
                _ => (String::new(), String::new()),
            };
            headers.push(h);
            col_types.push(t);
            col_options.push(column_options(c));
        }
    }
    let rows: Vec<(String, Vec<Value>)> = match inst_for(vp, key) {
        Some(inst) => ui.controller.editable_table_rows(inst),
        None => match el.props.get("data") {
            Some(v) => crate::parse_rows_value(v),
            None => Vec::new(),
        },
    };
    let draft_key = inst_for(vp, key)
        .map(|i| i.draft_key.clone())
        .unwrap_or_else(|| key.to_string());
    // Column shares follow content: long-text (string) columns get
    // up to ~3.5x a short column's share, so prose cells stay
    // readable instead of clipping mid-sentence in an equal third.
    // Recomputed per render from current cell values/drafts.
    let col_weights: Vec<f32> = (0..headers.len())
        .map(|ci| {
            let ty = col_types.get(ci).map(String::as_str).unwrap_or("");
            if ty.eq_ignore_ascii_case("select")
                || ty.eq_ignore_ascii_case("number")
                || ty.eq_ignore_ascii_case("date")
            {
                return 1.0;
            }
            let max_len = rows
                .iter()
                .filter_map(|(_, vals)| vals.get(ci))
                .map(|v| value_display(v).chars().count())
                .max()
                .unwrap_or(0);
            ((max_len as f32) / 28.0).clamp(1.0, 3.5)
        })
        .collect();
    let mut c = col()
        .key(key.to_string())
        .role("table")
        .label(name.clone())
        .w_full()
        .gap(4.0);
    let mut hr = row().w_full().gap(8.0);
    for (i, h) in headers.iter().enumerate() {
        hr = hr.child(
            col()
                .key(format!("{key}/h#{i}"))
                .grow(col_weights.get(i).copied().unwrap_or(1.0))
                .shrink()
                .min_w(0.0)
                .child(txt(pal, h.clone(), type_::LABEL, pal.t.text_secondary)),
        );
    }
    c = c.child(hr);
    for (ri, (rid, vals)) in rows.iter().enumerate() {
        let mut r = row().key(format!("{key}/row#{rid}")).w_full().gap(8.0);
        for (ci, v) in vals.iter().enumerate() {
            let cellkey = format!("{key}/{rid}/{ci}");
            let seed = value_display(v);
            let fallback = TextEdit::new(seed.clone());
            let edit = ui.edits.get(&cellkey).unwrap_or(&fallback);
            let col_type = col_types.get(ci).cloned().unwrap_or_default();
            let fk = cellkey.clone();
            let fk2 = cellkey.clone();
            let tk = draft_key.clone();
            let nm = name.clone();
            let form_c = form.clone();
            let rid_c = rid.clone();
            let seed2 = seed.clone();
            let col_type2 = col_type.clone();
            // String cells are multiline editors: long prose wraps
            // and the box grows with estimated lines (capped), so
            // the whole value is inspectable/editable in place
            // instead of scrolling sideways under the caret.
            // Number/date cells stay single-line.
            let is_text_col = !(col_type.eq_ignore_ascii_case("number")
                || col_type.eq_ignore_ascii_case("date")
                || col_type.eq_ignore_ascii_case("select"));
            let est_lines = if is_text_col {
                edit.text
                    .split('\n')
                    .map(|l| ((l.chars().count() as f32) / 30.0).ceil().max(1.0) as usize)
                    .sum::<usize>()
                    .clamp(1, 6)
            } else {
                1
            };
            // One vertical rhythm for every cell kind: BODY text
            // lays out at a 16pt line pitch (measured caret height
            // and line pitch agree), so a single-line cell is
            // 16 + 2*8 = 32pt tall with 8pt vertical padding and
            // the caret sits centered, matching the select trigger.
            // Padding insets the text_input's own glyphs (the
            // standalone Input field does the same with .py(9));
            // centering the element in its row would not move
            // glyphs inside a fixed-height box. Multiline cells
            // stay top-aligned multi-line editors: same 8pt inset,
            // height grows per estimated line so the last line
            // keeps its bottom padding instead of clipping.
            const CELL_H: f32 = 32.0;
            const CELL_PAD_Y: f32 = 8.0;
            const CELL_LINE: f32 = 16.0;
            let mut inp = text_input(edit, type_::BODY)
                .key(cellkey.clone())
                .label(format!("{rid} column {ci}"))
                .role("textbox")
                .grow(col_weights.get(ci).copied().unwrap_or(1.0))
                .shrink()
                .min_w(0.0)
                .h(if is_text_col {
                    (est_lines as f32 * CELL_LINE + 2.0 * CELL_PAD_Y).max(CELL_H)
                } else {
                    CELL_H
                })
                .py(CELL_PAD_Y)
                .px(6.0)
                .radius(6.0)
                .fill(pal.t.control_off)
                .color(pal.t.text)
                .on_edit(move |st: &mut S| {
                    st.openui()
                        .edits
                        .entry(fk.clone())
                        .or_insert_with(|| TextEdit::new(seed2.clone()))
                })
                .on_input_change(move |st: &mut S, _tx: &mut rune::Tx| {
                    let text = st
                        .openui()
                        .edits
                        .get(&fk2)
                        .map(|e| e.text.clone())
                        .unwrap_or_default();
                    st.openui().on_table_cell_edited_typed(
                        form_c.as_deref(),
                        &nm,
                        &tk,
                        &fk2,
                        &rid_c,
                        ci,
                        &text,
                        &col_type2,
                    );
                });
            if !is_text_col {
                inp = inp.single_line();
            }
            let _ = ri;
            let options = col_options.get(ci).cloned().unwrap_or_default();
            if col_type.eq_ignore_ascii_case("select") && !options.is_empty() {
                // Native select cell editor (mirrors `Select`): a
                // trigger showing the current label toggles the
                // option list; choosing one writes the value back
                // through the same typed table write path as text
                // edits, so bound runtime state and submissions
                // carry it.
                let cur = edit.text.clone();
                let cur_label = options
                    .iter()
                    .find(|(v, _)| *v == cur)
                    .map(|(_, l)| l.clone())
                    .unwrap_or_else(|| cur.clone());
                let mut shell = col()
                    .key(format!("{cellkey}/shell"))
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0);
                let tk2 = cellkey.clone();
                let trigger = rune_el()
                    .key(format!("{cellkey}/trigger"))
                    .role("button")
                    .label(format!("{rid} column {ci} select"))
                    .focusable(true)
                    .w_full()
                    .h(CELL_H)
                    .px(8.0)
                    .center_y()
                    .radius(6.0)
                    .fill(pal.t.control_off)
                    .on_press(move |st: &mut S| {
                        let u = st.openui();
                        if !u.open_selects.remove(&tk2) {
                            u.open_selects.insert(tk2.clone());
                        }
                    })
                    .child(select_face(
                        pal,
                        cur_label,
                        ui.open_selects.contains(&cellkey),
                    ));
                shell = shell.child(trigger);
                if ui.open_selects.contains(&cellkey) {
                    for (oi, (v, l)) in options.iter().enumerate() {
                        let vv = v.clone();
                        let fk3 = cellkey.clone();
                        let tk3 = draft_key.clone();
                        let nm3 = name.clone();
                        let fm3 = form.clone();
                        let rid3 = rid.clone();
                        let ct3 = col_type.clone();
                        let opt = rune_el()
                            .key(format!("{cellkey}/option#{oi}"))
                            .role("button")
                            .label(l.clone())
                            .focusable(true)
                            .w_full()
                            .px(8.0)
                            .py(5.0)
                            .radius(6.0)
                            .fill(if *v == cur {
                                pal.accent(0).alpha(0.25)
                            } else {
                                Color::TRANSPARENT
                            })
                            .on_press(move |st: &mut S| {
                                st.openui()
                                    .edits
                                    .insert(fk3.clone(), TextEdit::new(vv.clone()));
                                st.openui().on_table_cell_edited_typed(
                                    fm3.as_deref(),
                                    &nm3,
                                    &tk3,
                                    &fk3,
                                    &rid3,
                                    ci,
                                    &vv,
                                    &ct3,
                                );
                                st.openui().open_selects.remove(&fk3);
                            })
                            .child(txt(pal, l.clone(), type_::BODY, pal.t.text));
                        shell = shell.child(opt);
                    }
                }
                r = r.child(shell);
            } else {
                r = r.child(inp);
            }
        }
        c = c.child(r);
    }
    if let Some(err) = ui.field_errors.get(&draft_key) {
        c = c.child(txt(pal, err.clone(), type_::LABEL, pal.accent(2)));
    }
    c
}

fn render_card_block<S: HostState + 'static>(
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
                    .role("button")
                    .label(format!("{} card", el.name))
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
fn card_wrap_enabled(el: &Element) -> bool {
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

// ---------- Charts (native Rune canvas shapes) ----------

fn series_list(el: &Element) -> Vec<(String, Vec<f64>)> {
    let mut out = Vec::new();
    if let Some(Value::List(list)) = el.props.get("series") {
        for it in list {
            match it {
                Value::Element(e) => out.push((
                    s(e, "category"),
                    nums(&e.props.get("values").cloned().unwrap_or(Value::Null)),
                )),
                Value::Map(m) => {
                    let c = m.get("category").map(value_display).unwrap_or_default();
                    let v = m.get("values").map(nums).unwrap_or_default();
                    out.push((c, v));
                }
                _ => {}
            }
        }
    }
    out
}

fn labels_of(el: &Element) -> Vec<String> {
    match el.props.get("labels") {
        Some(Value::List(l)) => l.iter().map(value_display).collect(),
        _ => Vec::new(),
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Vec<[f32; 2]> {
    vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
}

fn legend_row(pal: &Palette, key: &str, names: &[String]) -> El {
    let mut r = row()
        .key(format!("{key}/legend"))
        .w_full()
        .gap(10.0)
        .flex_wrap();
    for (i, n) in names.iter().enumerate() {
        let dot = rune_el()
            .key(format!("{key}/dot#{i}"))
            .size(8.0, 8.0)
            .radius(4.0)
            .fill(pal.accent(i));
        r = r.child(row().gap(4.0).center_y().child(dot).child(inline_txt(
            pal,
            n.clone(),
            type_::LABEL,
            pal.t.text_secondary,
        )));
    }
    r
}

fn labels_row(pal: &Palette, key: &str, labels: &[String]) -> El {
    // One equal slot per category, matching the canvas groups above
    // (both are `w_full` in the same column), so each label sits under
    // its bar group instead of bunching at the left edge.
    let mut r = row().key(format!("{key}/labels")).w_full().gap(4.0);
    for (i, l) in labels.iter().enumerate() {
        r = r.child(
            col()
                .key(format!("{key}/lx#{i}"))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(l.clone())
                        .font(type_::MONO_CAPTION)
                        .color(pal.t.text_secondary)
                        .w_full(),
                ),
        );
    }
    r
}

/// Pie appearance tokens (the pinned schema types `appearance` as a
/// free string with no enum, so reading is liberal and documented):
/// `donut`/`ring` (in either `variant` or `appearance`) renders the
/// center hole; `border`/`outline`/`stroke`/`segment` draws
/// background-colored separators between slices; `shadow`/
/// `elevated` draws an offset translucent shadow pie beneath.
/// `circular`/`flat` and every other value render the default
/// slices.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PieAppearance {
    donut: bool,
    separators: bool,
    shadow: bool,
}

fn pie_appearance(variant: &str, appearance: &str) -> PieAppearance {
    let v = variant.to_lowercase();
    let a = appearance.to_lowercase();
    PieAppearance {
        donut: v.contains("donut") || a.contains("donut") || a.contains("ring"),
        separators: a.contains("border")
            || a.contains("outline")
            || a.contains("stroke")
            || a.contains("segment"),
        shadow: a.contains("shadow") || a.contains("elevat"),
    }
}

fn tick_fmt(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v:.1}")
    }
}

/// Catmull-Rom smoothing sampled into a polyline (for smooth chart
/// variants). Endpoints are duplicated to anchor the curve.
fn smooth_polyline(pts: &[[f32; 2]]) -> Vec<[f32; 2]> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut out = Vec::new();
    let get = |i: i64| -> [f32; 2] {
        let i = i.clamp(0, pts.len() as i64 - 1) as usize;
        pts[i]
    };
    for seg in 0..pts.len() - 1 {
        let p0 = get(seg as i64 - 1);
        let p1 = get(seg as i64);
        let p2 = get(seg as i64 + 1);
        let p3 = get(seg as i64 + 2);
        for k in 0..8 {
            let t = k as f32 / 8.0;
            let t2 = t * t;
            let t3 = t2 * t;
            let cr = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * ((2.0 * b)
                    + (-a + c) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
                    + (-a + 3.0 * b - 3.0 * c + d) * t3)
            };
            out.push([
                cr(p0[0], p1[0], p2[0], p3[0]),
                cr(p0[1], p1[1], p2[1], p3[1]),
            ]);
        }
    }
    if let Some(&last) = pts.last() {
        out.push(last);
    }
    out
}

/// Radar plot: the square canvas centered in a padded box, with
/// one axis label placed just outside each vertex (first label at
/// the top, matching the polygon geometry). Label boxes are
/// anchored outward from their vertex (right-side labels start at
/// the vertex, left-side labels end at it, top/bottom labels are
/// centered on it) and clamped inside the plot box.
fn radar_vertex_plot(pal: &Palette, key: &str, canvas_el: El, labels: &[String], side: f32) -> El {
    let pad = 30.0;
    let total = side + pad * 2.0;
    let n = labels.len().max(3);
    let (cx, cy, r) = (pad + side / 2.0, pad + side / 2.0, side / 2.0 - 6.0);
    let mut plot = rune_el()
        .key(format!("{key}/radar-plot"))
        .size(total, total)
        .child(canvas_el.absolute(pad, pad));
    let (bw, bh) = (76.0f32, 16.0f32);
    for (i, l) in labels.iter().enumerate() {
        let t = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / n as f32;
        let (cos, sin) = (t.cos(), t.sin());
        let vx = cx + (r + 8.0) * cos;
        let vy = cy + (r + 8.0) * sin;
        let x = if cos > 0.35 {
            vx
        } else if cos < -0.35 {
            vx - bw
        } else {
            vx - bw / 2.0
        };
        let y = if sin > 0.35 {
            vy
        } else if sin < -0.35 {
            vy - bh
        } else {
            vy - bh / 2.0
        };
        plot = plot.child(
            text(l.clone())
                .key(format!("{key}/vertex#{i}"))
                .font(type_::MONO_CAPTION)
                .color(pal.t.text_secondary)
                .w(bw)
                .absolute(
                    x.clamp(0.0, (total - bw).max(0.0)),
                    y.clamp(0.0, (total - bh).max(0.0)),
                ),
        );
    }
    row()
        .key(format!("{key}/radar-wrap"))
        .w_full()
        .justify_center()
        .child(plot)
}

fn render_chart(pal: &Palette, el: &Element, key: &str) -> El {
    let w = 520.0f32;
    let h = num(el, "height") as f32;
    let h = if h >= 60.0 { h.min(320.0) } else { 180.0 };
    let labels = labels_of(el);
    let series = series_list(el);
    let mut shape = Shape::new();
    let mut legend_names: Vec<String> = Vec::new();
    let mut axis_max_y = 1.0f64;
    let mut axis_max_x = 1.0f64;
    // Logical view-box size; RadarChart draws in a square space so
    // its vertices/labels stay circular at any canvas width.
    let mut vb_w = w;
    let mut vb_h = h;
    match el.name.as_str() {
        "BarChart" | "LineChart" | "AreaChart" => {
            let maxv = series
                .iter()
                .flat_map(|(_, v)| v.iter().copied())
                .fold(0.0f64, f64::max)
                .max(1.0);
            axis_max_y = maxv;
            let n = labels
                .len()
                .max(series.first().map(|(_, v)| v.len()).unwrap_or(0))
                .max(1);
            let stacked = s(el, "variant").contains("stack");
            let smooth = {
                let v = s(el, "variant");
                v.contains("smooth") || v.contains("curve")
            };
            let stack_max = if stacked {
                (0..n)
                    .map(|i| {
                        series
                            .iter()
                            .map(|(_, vals)| vals.get(i).copied().unwrap_or(0.0))
                            .sum::<f64>()
                    })
                    .fold(0.0f64, f64::max)
                    .max(1.0)
            } else {
                maxv
            };
            if stacked {
                axis_max_y = stack_max;
            }
            for (si, (name, vals)) in series.iter().enumerate() {
                legend_names.push(name.clone());
                let col = pal.accent(si);
                let bw = w / n as f32;
                if el.name == "BarChart" {
                    if stacked {
                        let gw = (bw * 0.6).max(2.0);
                        for i in 0..n {
                            let base: f64 = series[..si]
                                .iter()
                                .map(|(_, pv)| pv.get(i).copied().unwrap_or(0.0))
                                .sum();
                            let v = vals.get(i).copied().unwrap_or(0.0);
                            let y1 = (base + v) / stack_max;
                            let y0 = base / stack_max;
                            let bw2 = gw;
                            let x = i as f32 * bw + (bw - bw2) / 2.0;
                            let top = h - (y1 as f32 * (h - 16.0));
                            let bot = h - (y0 as f32 * (h - 16.0));
                            shape = shape.fill(rect(x, top, bw2 - 2.0, (bot - top).max(1.0)), col);
                        }
                    } else {
                        let gw = bw / (series.len() as f32 + 1.0);
                        for (i, v) in vals.iter().enumerate() {
                            let bh = (*v / maxv) as f32 * (h - 16.0);
                            let x = i as f32 * bw + si as f32 * gw + 2.0;
                            shape = shape.fill(rect(x, h - bh, gw - 2.0, bh), col);
                        }
                    }
                } else {
                    let pts: Vec<[f32; 2]> = vals
                        .iter()
                        .enumerate()
                        .map(|(i, v)| {
                            let x = if n > 1 {
                                (i as f32 + 0.5) * bw
                            } else {
                                bw / 2.0
                            };
                            [x, h - (*v / maxv) as f32 * (h - 16.0)]
                        })
                        .collect();
                    let draw_pts = if smooth {
                        smooth_polyline(&pts)
                    } else {
                        pts.clone()
                    };
                    if el.name == "AreaChart"
                        && draw_pts.len() > 1
                        && let (Some(first), Some(last)) = (draw_pts.first(), draw_pts.last())
                    {
                        let mut poly = draw_pts.clone();
                        poly.push([last[0], h]);
                        poly.push([first[0], h]);
                        shape = shape.fill(poly, col.alpha(0.35));
                    }
                    if draw_pts.len() > 1 {
                        shape = shape.stroke(draw_pts.clone(), 2.0, col);
                    }
                    for p in &pts {
                        shape = shape.line(*p, [p[0] + 0.1, p[1]], 4.0, rune::LineCap::Round, col);
                    }
                }
            }
            // baseline
            shape = shape.line(
                [0.0, h - 0.5],
                [w, h - 0.5],
                1.0,
                rune::LineCap::Butt,
                pal.t.separator,
            );
        }
        "HorizontalBarChart" => {
            let maxv = series
                .iter()
                .flat_map(|(_, v)| v.iter().copied())
                .fold(0.0f64, f64::max)
                .max(1.0);
            axis_max_x = maxv;
            let n = labels.len().max(1);
            legend_names = series.iter().map(|(n, _)| n.clone()).collect();
            let stacked = s(el, "variant").contains("stack");
            let stack_max = if stacked {
                (0..n)
                    .map(|i| {
                        series
                            .iter()
                            .map(|(_, vals)| vals.get(i).copied().unwrap_or(0.0))
                            .sum::<f64>()
                    })
                    .fold(0.0f64, f64::max)
                    .max(1.0)
            } else {
                maxv
            };
            if stacked {
                axis_max_x = stack_max;
            }
            for (si, (_, vals)) in series.iter().enumerate() {
                let bh = h / (n as f32 * (series.len() as f32).max(1.0) + 1.0);
                for (i, v) in vals.iter().enumerate() {
                    if stacked {
                        let base: f64 = series[..si]
                            .iter()
                            .map(|(_, pv)| pv.get(i).copied().unwrap_or(0.0))
                            .sum();
                        let x0 = (base / stack_max) as f32 * (w - 8.0);
                        let bw2 = (v / stack_max) as f32 * (w - 8.0);
                        let y = i as f32 * bh * (series.len() as f32) + 2.0;
                        shape = shape.fill(
                            rect(x0, y, bw2.max(1.0), bh * (series.len() as f32) - 2.0),
                            pal.accent(si),
                        );
                    } else {
                        let bw2 = (*v / maxv) as f32 * (w - 8.0);
                        let y = i as f32 * bh * (series.len() as f32) + si as f32 * bh + 2.0;
                        shape = shape.fill(rect(0.0, y, bw2, bh - 2.0), pal.accent(si));
                    }
                }
            }
        }
        "PieChart" | "RadialChart" => {
            // Square logical space (side = chart height), like radar:
            // a wide logical view box stretched over a full-width
            // canvas would render the pie as an ellipse in wide panes.
            vb_w = h;
            vb_h = h;
            // PieChart `values` may carry Slice elements (the pinned
            // schema types values as an unitemized array): each
            // Slice contributes its category/value, and the labels
            // prop is only a fallback when no slices are present.
            let raw_values = el.props.get("values").cloned().unwrap_or(Value::Null);
            let slices: Vec<&Element> = match &raw_values {
                Value::List(items) => items
                    .iter()
                    .filter_map(|i| match i {
                        Value::Element(e) if e.name == "Slice" => Some(e.as_ref()),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            let use_slices = el.name == "PieChart" && !slices.is_empty();
            let vals: Vec<f64> = if use_slices {
                slices
                    .iter()
                    .map(|e| match e.props.get("value") {
                        Some(Value::Num(n)) => *n,
                        other => value_display(&other.cloned().unwrap_or(Value::Null))
                            .parse()
                            .unwrap_or(0.0),
                    })
                    .collect()
            } else {
                nums(&raw_values)
            };
            let pie_labels: Vec<String> = if use_slices {
                slices.iter().map(|e| s(e, "category")).collect()
            } else {
                labels.clone()
            };
            legend_names = pie_labels
                .iter()
                .zip(vals.iter())
                .map(|(l, v)| format!("{l} · {}", tick_fmt(*v)))
                .collect();
            if legend_names.is_empty() {
                legend_names = pie_labels.clone();
            }
            let total: f64 = vals.iter().sum();
            if el.name == "PieChart" {
                let appearance = pie_appearance(&s(el, "variant"), &s(el, "appearance"));
                let donut = appearance.donut;
                let (mut a, cx, cy, r) = (
                    -std::f32::consts::FRAC_PI_2,
                    h / 2.0,
                    h / 2.0,
                    h / 2.0 - 4.0,
                );
                // Slice polygons + boundary angles first, so the
                // shadow/separator appearance passes can reuse them.
                let steps = 24usize;
                let mut polys: Vec<Vec<[f32; 2]>> = Vec::new();
                let mut bounds: Vec<f32> = Vec::new();
                for v in vals.iter() {
                    let sweep = (std::f32::consts::TAU * (v / total.max(1.0)) as f32)
                        .min(std::f32::consts::TAU);
                    let mut poly = vec![[cx, cy]];
                    for k in 0..=steps {
                        let t = a + sweep * k as f32 / steps as f32;
                        poly.push([cx + r * t.cos(), cy + r * t.sin()]);
                    }
                    polys.push(poly);
                    bounds.push(a);
                    a += sweep;
                }
                if appearance.shadow && total > 0.0 {
                    for poly in &polys {
                        let shifted: Vec<[f32; 2]> =
                            poly.iter().map(|[x, y]| [x + 4.0, y + 5.0]).collect();
                        shape = shape.fill(shifted, pal.t.text_secondary.alpha(0.3));
                    }
                }
                for (i, poly) in polys.iter().enumerate() {
                    shape = shape.fill(poly.clone(), pal.accent(i));
                }
                if appearance.separators && total > 0.0 {
                    for t in &bounds {
                        let inner_r = if donut { r * 0.55 } else { 0.0 };
                        shape = shape.line(
                            [cx + inner_r * t.cos(), cy + inner_r * t.sin()],
                            [cx + r * t.cos(), cy + r * t.sin()],
                            2.0,
                            rune::LineCap::Butt,
                            pal.t.bg,
                        );
                    }
                }
                if donut && total > 0.0 {
                    let inner: Vec<[f32; 2]> = (0..=24)
                        .map(|k| {
                            let t = std::f32::consts::TAU * k as f32 / 24.0;
                            [cx + r * 0.55 * t.cos(), cy + r * 0.55 * t.sin()]
                        })
                        .collect();
                    shape = shape.fill(inner, pal.t.bg);
                }
            } else {
                let maxv = vals.iter().copied().fold(0.0f64, f64::max).max(1.0);
                let (cx, cy, r) = (h / 2.0, h / 2.0, h / 2.0 - 4.0);
                for (i, v) in vals.iter().enumerate() {
                    let t = -std::f32::consts::FRAC_PI_2
                        + std::f32::consts::TAU * i as f32 / vals.len().max(1) as f32;
                    let len = (*v / maxv) as f32 * r;
                    shape = shape.line(
                        [cx, cy],
                        [cx + len * t.cos(), cy + len * t.sin()],
                        6.0,
                        rune::LineCap::Round,
                        pal.accent(i),
                    );
                }
            }
        }
        "SingleStackedBarChart" => {
            let vals = nums(&el.props.get("values").cloned().unwrap_or(Value::Null));
            legend_names = labels
                .iter()
                .zip(vals.iter())
                .map(|(l, v)| format!("{l} · {}", tick_fmt(*v)))
                .collect();
            if legend_names.is_empty() {
                legend_names = labels.clone();
            }
            let total: f64 = vals.iter().sum::<f64>().max(1.0);
            let mut x = 0.0f32;
            for (i, v) in vals.iter().enumerate() {
                let bw2 = (*v / total) as f32 * w;
                shape = shape.fill(rect(x, h * 0.35, bw2.max(1.0), h * 0.3), pal.accent(i));
                x += bw2;
            }
        }
        "RadarChart" => {
            let maxv = series
                .iter()
                .flat_map(|(_, v)| v.iter().copied())
                .fold(0.0f64, f64::max)
                .max(1.0);
            let n = labels.len().max(3);
            // Square logical space (side = chart height): the
            // canvas element is sized side×side and vertex labels
            // are positioned absolutely around it.
            vb_w = h;
            vb_h = h;
            let (cx, cy, r) = (h / 2.0, h / 2.0, h / 2.0 - 6.0);
            for ring in 1..=3 {
                let pts: Vec<[f32; 2]> = (0..n)
                    .map(|i| {
                        let t = -std::f32::consts::FRAC_PI_2
                            + std::f32::consts::TAU * i as f32 / n as f32;
                        let rr = r * ring as f32 / 3.0;
                        [cx + rr * t.cos(), cy + rr * t.sin()]
                    })
                    .collect();
                let mut closed = pts.clone();
                closed.push(pts[0]);
                shape = shape.stroke(closed, 1.0, pal.t.separator);
            }
            for (si, (name, vals)) in series.iter().enumerate() {
                legend_names.push(name.clone());
                let pts: Vec<[f32; 2]> = vals
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        let t = -std::f32::consts::FRAC_PI_2
                            + std::f32::consts::TAU * i as f32 / n as f32;
                        let rr = (*v / maxv) as f32 * r;
                        [cx + rr * t.cos(), cy + rr * t.sin()]
                    })
                    .collect();
                if pts.len() > 2 {
                    let mut closed = pts.clone();
                    closed.push(pts[0]);
                    shape = shape.stroke(closed, 2.0, pal.accent(si));
                }
            }
        }
        "ScatterChart" => {
            let mut datasets: Vec<(String, Vec<(f64, f64)>)> = Vec::new();
            if let Some(Value::List(list)) = el.props.get("datasets") {
                for it in list {
                    if let Value::Element(e) = it {
                        let mut pts = Vec::new();
                        if let Some(Value::List(pl)) = e.props.get("points") {
                            for p in pl {
                                if let Value::Element(pe) = p {
                                    pts.push((num(pe, "x"), num(pe, "y")));
                                } else if let Value::Map(m) = p {
                                    pts.push((
                                        m.get("x")
                                            .and_then(|v| {
                                                if let Value::Num(n) = v {
                                                    Some(*n)
                                                } else {
                                                    None
                                                }
                                            })
                                            .unwrap_or(0.0),
                                        m.get("y")
                                            .and_then(|v| {
                                                if let Value::Num(n) = v {
                                                    Some(*n)
                                                } else {
                                                    None
                                                }
                                            })
                                            .unwrap_or(0.0),
                                    ));
                                }
                            }
                        }
                        datasets.push((s(e, "name"), pts));
                    }
                }
            }
            let maxx = datasets
                .iter()
                .flat_map(|(_, p)| p.iter().map(|x| x.0))
                .fold(0.0f64, f64::max)
                .max(1.0);
            let maxy = datasets
                .iter()
                .flat_map(|(_, p)| p.iter().map(|x| x.1))
                .fold(0.0f64, f64::max)
                .max(1.0);
            axis_max_x = maxx;
            axis_max_y = maxy;
            for (si, (name, pts)) in datasets.iter().enumerate() {
                legend_names.push(name.clone());
                for (x, y) in pts {
                    let px = (*x / maxx) as f32 * (w - 12.0) + 6.0;
                    let py = h - ((*y / maxy) as f32 * (h - 12.0) + 6.0);
                    shape = shape.line(
                        [px, py],
                        [px + 0.1, py],
                        5.0,
                        rune::LineCap::Round,
                        pal.accent(si),
                    );
                }
            }
        }
        _ => {}
    }
    shape = shape.view_box(vb_w, vb_h);
    let mut c = col()
        .key(key.to_string())
        .role("img")
        .label(format!("{} chart", el.name))
        .w_full()
        .gap(6.0);
    let canvas_el = if matches!(el.name.as_str(), "RadarChart" | "PieChart" | "RadialChart") {
        canvas(shape).key(format!("{key}/canvas")).size(h, h)
    } else {
        canvas(shape).key(format!("{key}/canvas")).w_full().h(h)
    };
    // Numeric axes: y ticks (max/mid/0) beside cartesian canvases, x
    // ticks under horizontal/scatter canvases, category labels beside
    // horizontal bars. Units come from xLabel/yLabel in the caption.
    let y_ticks = |pal: &Palette, key: &str, maxv: f64, h: f32| -> El {
        col()
            .key(format!("{key}/yticks"))
            .w(56.0)
            .h(h)
            .shrink()
            .justify_between()
            .child(txt(
                pal,
                tick_fmt(maxv),
                type_::MONO_CAPTION,
                pal.t.text_secondary,
            ))
            .child(txt(
                pal,
                tick_fmt(maxv / 2.0),
                type_::MONO_CAPTION,
                pal.t.text_secondary,
            ))
            .child(txt(
                pal,
                tick_fmt(0.0),
                type_::MONO_CAPTION,
                pal.t.text_secondary,
            ))
    };
    match el.name.as_str() {
        "BarChart" | "LineChart" | "AreaChart" => {
            let mut inner = col()
                .key(format!("{key}/plot"))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(4.0)
                .child(canvas_el);
            if !labels.is_empty() {
                inner = inner.child(labels_row(pal, key, &labels));
            }
            c = c.child(
                row()
                    .key(format!("{key}/axes"))
                    .w_full()
                    .gap(6.0)
                    .child(y_ticks(pal, key, axis_max_y, h))
                    .child(inner),
            );
        }
        "HorizontalBarChart" => {
            let mut label_col = col()
                .key(format!("{key}/catlabels"))
                .w(110.0)
                .h(h)
                .shrink()
                .gap(0.0);
            for (i, l) in labels.iter().enumerate() {
                label_col = label_col.child(
                    col()
                        .key(format!("{key}/cat#{i}"))
                        .grow(1.0)
                        .shrink()
                        .min_h(0.0)
                        .justify_center()
                        .child(txt(
                            pal,
                            l.clone(),
                            type_::MONO_CAPTION,
                            pal.t.text_secondary,
                        )),
                );
            }
            let x_ticks = row()
                .key(format!("{key}/xticks"))
                .w_full()
                .gap(4.0)
                .child(col().w(110.0).shrink())
                .child(
                    row()
                        .grow(1.0)
                        .child(
                            txt(
                                pal,
                                tick_fmt(0.0),
                                type_::MONO_CAPTION,
                                pal.t.text_secondary,
                            )
                            .grow(1.0),
                        )
                        .child(
                            txt(
                                pal,
                                tick_fmt(axis_max_x / 2.0),
                                type_::MONO_CAPTION,
                                pal.t.text_secondary,
                            )
                            .grow(1.0),
                        )
                        .child(
                            txt(
                                pal,
                                tick_fmt(axis_max_x),
                                type_::MONO_CAPTION,
                                pal.t.text_secondary,
                            )
                            .grow(1.0),
                        ),
                );
            c = c.child(
                row()
                    .key(format!("{key}/axes"))
                    .w_full()
                    .gap(6.0)
                    .child(label_col)
                    .child(canvas_el.grow(1.0)),
            );
            c = c.child(x_ticks);
        }
        "ScatterChart" => {
            let mut inner = col()
                .key(format!("{key}/plot"))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(4.0)
                .child(canvas_el);
            inner = inner.child(
                row()
                    .key(format!("{key}/xticks"))
                    .w_full()
                    .gap(4.0)
                    .child(
                        txt(
                            pal,
                            tick_fmt(0.0),
                            type_::MONO_CAPTION,
                            pal.t.text_secondary,
                        )
                        .grow(1.0),
                    )
                    .child(
                        txt(
                            pal,
                            tick_fmt(axis_max_x / 2.0),
                            type_::MONO_CAPTION,
                            pal.t.text_secondary,
                        )
                        .grow(1.0),
                    )
                    .child(
                        txt(
                            pal,
                            tick_fmt(axis_max_x),
                            type_::MONO_CAPTION,
                            pal.t.text_secondary,
                        )
                        .grow(1.0),
                    ),
            );
            c = c.child(
                row()
                    .key(format!("{key}/axes"))
                    .w_full()
                    .gap(6.0)
                    .child(y_ticks(pal, key, axis_max_y, h))
                    .child(inner),
            );
        }
        _ => {
            if el.name == "RadarChart" {
                // Axis labels positioned at their vertices (the
                // canvas `Shape` API has no text op, so labels are
                // absolutely-positioned text elements around the
                // square canvas, centered as a group).
                c = c.child(radar_vertex_plot(pal, key, canvas_el, &labels, h));
            } else if matches!(el.name.as_str(), "PieChart" | "RadialChart") {
                // Square plot centered in the pane width: the canvas
                // element is exactly the view-box size, so the pie
                // stays a circle at any pane width.
                let plot = rune_el()
                    .key(format!("{key}/pie-plot"))
                    .size(h, h)
                    .child(canvas_el);
                c = c.child(
                    row()
                        .key(format!("{key}/pie-wrap"))
                        .w_full()
                        .justify_center()
                        .child(plot),
                );
            } else {
                c = c.child(canvas_el);
            }
        }
    }
    if !legend_names.is_empty() {
        c = c.child(legend_row(pal, key, &legend_names));
    }
    if !s(el, "xLabel").is_empty() || !s(el, "yLabel").is_empty() {
        c = c.child(muted(
            pal,
            format!("{} · {}", s(el, "yLabel"), s(el, "xLabel")),
        ));
    }
    c
}

#[cfg(test)]
mod tests {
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
