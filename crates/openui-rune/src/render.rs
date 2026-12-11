//! Element -> Rune tree rendering.
//!
//! Every node gets a stable scoped key (`parent/Name@statement-or-index`)
//! so Rune retains identity (focus, caret, scroll) across streaming
//! commits. Handlers close over owned labels/plans/field keys and talk to
//! the [`crate::Controller`]; model output itself gets no host powers
//! beyond the runtime's effect list (fetches/events are host-mediated).

use openui_lang::{Element, Plan, Value};
use rune::tok::{self, type_};
use rune::{Color, El, Shape, TextEdit, canvas, col, el as rune_el, row, text, text_input};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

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
pub fn render_root<S: HostState + 'static>(state: &S, dark: bool) -> El {
    let pal = Palette::new(dark);
    let ui = state.openui_ref();
    match ui.controller.tree() {
        Some(root) => {
            let mut vp = Viewport { form: None };
            render_node::<S>(root, &pal, ui, "root", &mut vp)
        }
        None => rune_el().size(1.0, 1.0),
    }
}

#[derive(Clone)]
struct Viewport {
    form: Option<String>,
}

/// Stable scoped key for a node: statement identity when the runtime kept
/// it (survives reordering), else its index among siblings.
fn node_key(prefix: &str, el: &Element, index: usize) -> String {
    match &el.statement {
        Some(st) => format!("{prefix}/{}@{st}", el.name),
        None => format!("{prefix}/{}#{index}", el.name),
    }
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
    kids.iter()
        .enumerate()
        .map(|(i, k)| {
            let key = node_key(prefix, k, i);
            render_named::<S>(k, pal, ui, &key, i, vp)
        })
        .collect()
}

fn stack(kids: Vec<El>, direction_row: bool, gap: f32, key: &str) -> El {
    let mut base = if direction_row { row() } else { col() };
    base = base.key(key.to_string()).gap(gap).w_full();
    for k in kids {
        base = base.child(k);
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

/// Validate the enclosing form (when any) and either record errors or run
/// the action and record the validated submission payload.
fn submit(ui: &mut crate::OpenUiState, form: Option<&str>, label: &str, plan: Option<&Plan>) {
    if let Some(f) = form {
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
            let _ = comp;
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
    ui.sync_edits();
}

fn kit_button<S: HostState + 'static>(
    pal: &Palette,
    label: String,
    variant: &str,
    destructive: bool,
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
        .control_size(ControlSize::Regular)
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

fn render_named<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    _index: usize,
    vp: &mut Viewport,
) -> El {
    match el.name.as_str() {
        "Stack" => {
            let kids = render_children::<S>(&children(el), pal, ui, key, vp);
            stack(kids, s(el, "direction") == "row", gap_of(el), key)
        }
        "Card" => {
            let kids = render_children::<S>(&children(el), pal, ui, key, vp);
            let mut c = col()
                .key(key.to_string())
                .w_full()
                .padding(16.0)
                .gap(12.0)
                .radius(12.0);
            c = c.fill(if s(el, "variant") == "clear" {
                Color::TRANSPARENT
            } else {
                pal.t.card
            });
            for k in kids {
                c = c.child(k);
            }
            c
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
            txt(pal, s(el, "text"), style, pal.t.text).key(key.to_string())
        }
        "Text" | "BoldText" => {
            let big = s(el, "size") == "lg";
            let style = rune::TextStyle::new(
                if big { 17.0 } else { 13.5 },
                if el.name == "BoldText" { 650.0 } else { 400.0 },
            );
            let mut c = col().key(key.to_string()).w_full().gap(1.0).child(txt(
                pal,
                s(el, "value"),
                style,
                pal.t.text,
            ));
            if !s(el, "subtext").is_empty() {
                c = c.child(muted(pal, s(el, "subtext")));
            }
            c
        }
        "MarkDownRenderer" => {
            txt(pal, s(el, "textMarkdown"), type_::BODY, pal.t.text).key(key.to_string())
        }
        "Label" => txt(pal, s(el, "text"), type_::LABEL, pal.t.text).key(key.to_string()),
        "Separator" => rune_el()
            .key(key.to_string())
            .w_full()
            .h(1.0)
            .fill(pal.t.separator),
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
            rune_el()
                .key(key.to_string())
                .role("status")
                .label(s(el, "text"))
                .px(8.0)
                .py(3.0)
                .radius(999.0)
                .fill(acc.alpha(0.25))
                .child(txt(pal, s(el, "text"), type_::LABEL, pal.t.text))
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
        "Icon" => rune_el()
            .key(key.to_string())
            .role("img")
            .label(s(el, "name"))
            .px(6.0)
            .py(2.0)
            .radius(6.0)
            .fill(pal.t.control_off)
            .child(txt(
                pal,
                format!("* {}", s(el, "name")),
                type_::MONO_CAPTION,
                pal.t.text_secondary,
            )),
        "IconText" => {
            let mut r = row().key(key.to_string()).w_full().gap(8.0).center_y();
            if let Some(icon) = prop_elem(el, "icon") {
                r = r.child(txt(
                    pal,
                    format!("* {}", s(icon, "name")),
                    type_::MONO_CAPTION,
                    pal.accent(0),
                ));
            }
            let mut c = col().gap(1.0);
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
            let mut r = row()
                .key(key.to_string())
                .w_full()
                .gap(8.0)
                .center_y()
                .child(txt(
                    pal,
                    s(el, "value"),
                    rune::TextStyle::new(16.0, 650.0),
                    pal.t.text,
                ));
            if el.name == "MetricIndicatorWithStrikethrough" && !s(el, "previousValue").is_empty() {
                r = r.child(muted(pal, s(el, "previousValue")));
            }
            if !s(el, "subtext").is_empty() {
                r = r.child(muted(pal, s(el, "subtext")));
            }
            r
        }
        "Image" | "ImageBlock" | "ImageText" | "ImageTextLarge" => render_image_like(pal, el, key),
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
                        .child(txt(pal, format!("{}", i + 1), type_::LABEL, Color::WHITE)),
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
        "StepsItem" => txt(
            pal,
            format!("{} — {}", s(el, "title"), s(el, "details")),
            type_::BODY,
            pal.t.text,
        )
        .key(key.to_string()),
        _ => render_rest::<S>(el, pal, ui, key, vp),
    }
}

fn token_mono() -> rune::TextStyle {
    type_::BODY.mono()
}

fn render_image_like(pal: &Palette, el: &Element, key: &str) -> El {
    let src = s(el, "src");
    let alt = s(el, "alt");
    let label = if !alt.is_empty() { alt } else { src.clone() };
    let mut c = col()
        .key(key.to_string())
        .role("img")
        .label(label.clone())
        .w_full()
        .h(72.0)
        .padding(10.0)
        .radius(10.0)
        .fill(pal.t.control_off);
    c = c.child(txt(
        pal,
        format!(
            "Image placeholder (not fetched): {}",
            if label.is_empty() { src } else { label }
        ),
        type_::LABEL,
        pal.t.text_secondary,
    ));
    if !s(el, "title").is_empty() {
        c = c.child(txt(pal, s(el, "title"), type_::LABEL, pal.t.text));
    }
    if !s(el, "subtitle").is_empty() {
        c = c.child(muted(pal, s(el, "subtitle")));
    }
    c
}

fn render_entity_list(
    el: &Element,
    pal: &Palette,
    _ui: &crate::OpenUiState,
    key: &str,
    _vp: &mut Viewport,
) -> El {
    let mut c = col().key(key.to_string()).w_full().gap(6.0);
    let row_of = |c: El, idx: usize, left: &str, right: &str| -> El {
        let r = row()
            .key(format!("{key}/row#{idx}"))
            .w_full()
            .gap(12.0)
            .child(txt(
                pal,
                left.to_string(),
                type_::BODY,
                pal.t.text_secondary,
            ))
            .child(txt(pal, right.to_string(), type_::LABEL, pal.t.text));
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

fn render_list_item<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    _ui: &crate::OpenUiState,
    key: &str,
    _vp: &mut Viewport,
) -> El {
    let mut c = col().key(key.to_string()).w_full().gap(1.0).child(txt(
        pal,
        s(el, "title"),
        type_::LABEL,
        pal.t.text,
    ));
    if !s(el, "subtitle").is_empty() {
        c = c.child(muted(pal, s(el, "subtitle")));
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
    let mut c = col().key(key.to_string()).w_full().gap(8.0);
    let numbered = s(el, "variant") != "image";
    for (i, item) in elems(el, "items").into_iter().enumerate() {
        let ikey = node_key(key, item, i);
        let inner = render_named::<S>(item, pal, ui, &ikey, i, vp);
        if numbered {
            let r = row()
                .w_full()
                .gap(8.0)
                .child(txt(pal, format!("{}.", i + 1), type_::LABEL, pal.accent(0)))
                .child(inner);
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
            for (i, f) in elems(el, "fields").into_iter().enumerate() {
                let fk = node_key(key, f, i);
                c = c.child(render_named::<S>(f, pal, ui, &fk, i, vp));
            }
            // Fields may also arrive as `children` in older programs.
            if elems(el, "fields").is_empty() {
                for (i, f) in children(el).into_iter().enumerate() {
                    let fk = node_key(key, f, i);
                    c = c.child(render_named::<S>(f, pal, ui, &fk, i, vp));
                }
            }
            if let Some(b) = prop_elem(el, "buttons") {
                let bk = node_key(key, b, 0);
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
                let ik = node_key(key, input, 0);
                c = c.child(render_named::<S>(input, pal, ui, &ik, 0, vp));
            }
            if !s(el, "hint").is_empty() {
                c = c.child(muted(pal, s(el, "hint")));
            }
            c
        }
        "Input" | "TextArea" | "DatePicker" => render_text_field::<S>(el, pal, ui, key, vp),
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
            r = r.key(key.to_string()).w_full().gap(8.0);
            for (i, b) in elems(el, "buttons").into_iter().enumerate() {
                let bk = node_key(key, b, i);
                r = r.child(render_named::<S>(b, pal, ui, &bk, i, vp));
            }
            r
        }
        "IconButton" => {
            let icon_name = prop_elem(el, "icon")
                .map(|i| s(i, "name"))
                .unwrap_or_default();
            let lbl = if icon_name.is_empty() {
                s(el, "name")
            } else {
                icon_name
            };
            kit_button::<S>(
                pal,
                format!("* {lbl}"),
                &s(el, "variant"),
                false,
                key,
                vp.form.clone(),
                plan_of(el),
            )
        }
        "Tabs" => render_tabs::<S>(el, pal, ui, key, vp),
        "Accordion" => {
            let mut c = col().key(key.to_string()).w_full().gap(6.0);
            for (i, item) in elems(el, "items").into_iter().enumerate() {
                let ikey = node_key(key, item, i);
                let val = s(item, "value");
                let open_key = format!("{key}/{val}");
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
                    for (j, kid) in elems(item, "content").into_iter().enumerate() {
                        let kk = node_key(&ikey, kid, j);
                        cc = cc.child(render_named::<S>(kid, pal, ui, &kk, j, vp));
                    }
                }
                c = c.child(cc);
            }
            c
        }
        "Carousel" => {
            let mut r = row().key(key.to_string()).w_full().gap(10.0);
            if let Some(Value::List(groups)) = el.props.get("children") {
                for (i, g) in groups.iter().enumerate() {
                    if let Value::List(kids) = g {
                        let mut gc = col().key(format!("{key}/page#{i}")).gap(8.0);
                        for (j, kid) in kids.iter().enumerate() {
                            if let Value::Element(e) = kid {
                                let kk = node_key(&format!("{key}/page#{i}"), e, j);
                                gc = gc.child(render_named::<S>(e, pal, ui, &kk, j, vp));
                            }
                        }
                        r = r.child(gc);
                    }
                }
            }
            r
        }
        "Modal" => render_modal::<S>(el, pal, ui, key, vp),
        "Table" => render_table::<S>(el, pal, ui, key, vp),
        "EditableTable" => render_editable_table::<S>(el, pal, ui, key, vp),
        "ImageGallery" => {
            let mut c = col().key(key.to_string()).w_full().gap(6.0);
            if let Some(Value::List(imgs)) = el.props.get("images") {
                for (i, im) in imgs.iter().enumerate() {
                    let label = match im {
                        Value::Map(m) => m.get("alt").map(value_display).unwrap_or_default(),
                        Value::Element(e) => s(e, "alt"),
                        other => value_display(other),
                    };
                    c = c.child(
                        rune_el()
                            .key(format!("{key}/img#{i}"))
                            .role("img")
                            .label(label.clone())
                            .w_full()
                            .h(48.0)
                            .padding(8.0)
                            .radius(8.0)
                            .fill(pal.t.control_off)
                            .child(txt(
                                pal,
                                format!("Image (not fetched): {label}"),
                                type_::LABEL,
                                pal.t.text_secondary,
                            )),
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
        "SnippetCardItem" | "OverviewCardItem" | "ContextCardItem" | "CompositeCardItem"
        | "VisualCardItem" => render_card_item::<S>(el, pal, ui, key, vp),
        "Series" | "ScatterSeries" | "Point" | "Slice" | "SelectItem" | "ChipItem"
        | "OptionCard" | "CheckBoxItem" | "RadioItem" | "SwitchItem" | "TabItem"
        | "AccordionItem" => {
            // Virtual building blocks: their parents render them. Standalone,
            // show their identifying text instead of pretending otherwise.
            let label = ["value", "title", "label", "name", "category", "trigger"]
                .iter()
                .map(|p| s(el, p))
                .find(|v| !v.is_empty())
                .unwrap_or_default();
            txt(pal, label, type_::BODY, pal.t.text_secondary).key(key.to_string())
        }
        _ => diagnostic(pal, el, key),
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
    let fkey = field_key(vp.form.as_deref(), el);
    let name = s(el, "name");
    let placeholder = s(el, "placeholder");
    let seed = ui.controller.field_text(&fkey);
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
    if !multi {
        input = input.single_line();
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
    let input = input
        .on_edit(move |st: &mut S| {
            st.openui()
                .edits
                .entry(fk3.clone())
                .or_insert_with(|| TextEdit::new(seed2.clone()))
        })
        .on_input_change(move |st: &mut S, _tx: &mut rune::Tx| {
            st.openui()
                .on_field_typed(form2.as_deref(), &cmp2, &nm2, &fk2);
        });
    field_shell(pal, ui, el, &fkey.clone(), input)
}

fn current_value(ui: &crate::OpenUiState, form: Option<&str>, el: &Element) -> Value {
    ui.controller.field_value(form, &s(el, "name"))
}

fn render_select<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let fkey = field_key(vp.form.as_deref(), el);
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
    let btn = rune_el()
        .key(format!("{key}/trigger"))
        .role("button")
        .label(format!("Select {name}"))
        .focusable(true)
        .w_full()
        .h(36.0)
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
        .child(txt(pal, format!("{shown}  v"), type_::BODY, pal.t.text));
    c = c.child(btn);
    if ui.open_selects.contains(&fkey) {
        for (i, (v, l)) in items.iter().enumerate() {
            let vv = v.clone();
            let nm = name.clone();
            let fk = fkey.clone();
            let fm = vp.form.clone();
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
    let fkey = field_key(vp.form.as_deref(), el);
    let name = s(el, "name");
    let min = num(el, "min");
    let max = num(el, "max").max(min + 1.0);
    let step = {
        let st = num(el, "step");
        if st > 0.0 { st } else { 1.0 }
    };
    let cur = match current_value(ui, vp.form.as_deref(), el) {
        Value::List(l) => l
            .first()
            .and_then(|v| match v {
                Value::Num(n) => Some(*n),
                other => value_display(other).parse().ok(),
            })
            .unwrap_or(min),
        Value::Num(n) => n,
        _ => el
            .props
            .get("defaultValue")
            .and_then(|v| nums(v).first().copied())
            .unwrap_or(min),
    };
    let frac = ((cur - min) / (max - min)).clamp(0.0, 1.0);
    let mut c = col().key(format!("{key}/shell")).w_full().gap(4.0);
    let mut r = row().w_full().gap(8.0).center_y();
    for (delta, glyph) in [(-step, "−"), (step, "+")] {
        let nm = name.clone();
        let fk = fkey.clone();
        let fm = vp.form.clone();
        let nv = (cur + delta).clamp(min, max);
        let b = rune_el()
            .key(format!("{key}/step{delta}"))
            .role("button")
            .label(format!("Slider {glyph}"))
            .focusable(true)
            .size(28.0, 28.0)
            .center()
            .radius(8.0)
            .fill(pal.t.control_off)
            .on_press(move |st: &mut S| {
                st.openui().on_field_chosen(
                    fm.as_deref(),
                    "Slider",
                    &nm,
                    &fk,
                    Value::List(vec![Value::Num(nv)]),
                );
            })
            .child(txt(pal, glyph, type_::BODY, pal.t.text));
        r = r.child(b);
    }
    let track = rune_el()
        .key(format!("{key}/track"))
        .w_full()
        .h(6.0)
        .radius(3.0)
        .fill(pal.t.control_off)
        .child(rune_el().w_full().h(6.0).radius(3.0).fill(pal.accent(0)));
    let _ = track;
    r = r.child(
        rune_el()
            .key(format!("{key}/bar"))
            .grow(1.0)
            .h(6.0)
            .radius(3.0)
            .fill(pal.t.control_off)
            .child(
                rune_el()
                    .size(((frac * 160.0).max(6.0)) as f32, 6.0)
                    .radius(3.0)
                    .fill(pal.accent(0)),
            ),
    );
    r = r.child(txt(
        pal,
        value_display(&Value::Num(cur)),
        type_::LABEL,
        pal.t.text,
    ));
    c = c.child(r);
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
    let fkey = field_key(vp.form.as_deref(), el);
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
        let lbl = format!(
            "{} {}",
            if checked { "[x]" } else { "[ ]" },
            s(item, "label")
        );
        let nm = name.clone();
        let fk = fkey.clone();
        let fm = vp.form.clone();
        let in2 = iname.clone();
        let now = !checked;
        let cur2 = cur.clone();
        let row_el = rune_el()
            .key(format!("{key}/item#{i}"))
            .role("button")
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

fn render_radio_group<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let fkey = field_key(vp.form.as_deref(), el);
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
        let row_el = rune_el()
            .key(format!("{key}/item#{i}"))
            .role("button")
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

fn render_switch_group<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let fkey = field_key(vp.form.as_deref(), el);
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
        let knob_x = if checked { 18.0 } else { 2.0 };
        let sw = rune_el()
            .role("switch")
            .label(s(item, "label"))
            .checked(checked)
            .focusable(true)
            .size(38.0, 22.0)
            .radius(11.0)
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
                st.openui()
                    .on_field_chosen(fm.as_deref(), "SwitchGroup", &nm, &fk, Value::Map(m));
            })
            .child(
                rune_el()
                    .size(18.0, 18.0)
                    .radius(9.0)
                    .fill(pal.t.knob)
                    .absolute(knob_x, 2.0),
            );
        r = r
            .child(sw)
            .child(txt(pal, s(item, "label"), type_::BODY, pal.t.text));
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
    let fkey = field_key(vp.form.as_deref(), el);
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
        let nm = name.clone();
        let fk = fkey.clone();
        let fm = vp.form.clone();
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
            );
        };
        if cards {
            let mut cc = col()
                .key(format!("{key}/item#{i}"))
                .role("button")
                .label(title.clone())
                .focusable(true)
                .padding(10.0)
                .gap(2.0)
                .radius(10.0)
                .fill(if selected {
                    pal.accent(0).alpha(0.25)
                } else {
                    pal.t.card
                })
                .on_press(press)
                .child(txt(pal, title, type_::LABEL, pal.t.text));
            if !s(item, "subtitle").is_empty() {
                cc = cc.child(muted(pal, s(item, "subtitle")));
            }
            colwrap = colwrap.child(cc);
        } else {
            let chip = rune_el()
                .key(format!("{key}/item#{i}"))
                .role("button")
                .label(title.clone())
                .focusable(true)
                .px(10.0)
                .py(5.0)
                .radius(999.0)
                .fill(if selected {
                    pal.accent(0)
                } else {
                    pal.t.control_off
                })
                .on_press(press)
                .child(txt(
                    pal,
                    title,
                    type_::LABEL,
                    if selected { Color::WHITE } else { pal.t.text },
                ));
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
                pal.accent(0)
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
                if is_active { Color::WHITE } else { pal.t.text },
            ));
        bar = bar.child(tab);
    }
    c = c.child(bar);
    for (i, item) in items.iter().enumerate() {
        if s(item, "value") == active {
            let ikey = node_key(key, item, i);
            let mut pane = col().key(format!("{ikey}/pane")).w_full().gap(8.0);
            for (j, kid) in elems(item, "content").into_iter().enumerate() {
                let kk = node_key(&ikey, kid, j);
                pane = pane.child(render_named::<S>(kid, pal, ui, &kk, j, vp));
            }
            c = c.child(pane);
        }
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
    let open = resolved_truthy(ui, el, "open");
    if !open {
        return rune_el().key(key.to_string()).size(1.0, 1.0);
    }
    let mut c = col()
        .key(key.to_string())
        .role("dialog")
        .label(s(el, "title"))
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .radius(12.0)
        .fill(pal.t.card);
    let mut head = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(heading(pal, s(el, "title")));
    if let Some(bind) = bind_name(el, "open") {
        head = head.child(
            rune_el()
                .key(format!("{key}/close"))
                .role("button")
                .label("Close dialog")
                .focusable(true)
                .px(10.0)
                .py(5.0)
                .radius(8.0)
                .fill(pal.t.control_off)
                .on_press(move |st: &mut S| {
                    let b = bind.clone();
                    st.openui().controller.write(&b, Value::Bool(false));
                    st.openui().sync_edits();
                })
                .child(txt(pal, "x Close", type_::LABEL, pal.t.text)),
        );
    }
    c = c.child(head);
    for (i, kid) in children(el).into_iter().enumerate() {
        let kk = node_key(key, kid, i);
        c = c.child(render_named::<S>(kid, pal, ui, &kk, i, vp));
    }
    c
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

fn render_table<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let cols = elems(el, "columns");
    let mut c = col().key(key.to_string()).role("table").w_full().gap(0.0);
    // Header row
    let mut hr = row().w_full().gap(8.0).py(6.0);
    for (i, coldef) in cols.iter().enumerate() {
        hr = hr.child(
            col()
                .key(format!("{key}/h#{i}"))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(txt(
                    pal,
                    s(coldef, "label"),
                    type_::LABEL,
                    pal.t.text_secondary,
                )),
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
    let rows = datas.iter().map(|d| d.len()).max().unwrap_or(0);
    for ri in 0..rows {
        let mut r = row()
            .key(format!("{key}/row#{ri}"))
            .w_full()
            .gap(8.0)
            .py(5.0);
        for (ci, data) in datas.iter().enumerate() {
            let cell_key = format!("{key}/row#{ri}/cell#{ci}");
            if let Some(v) = data.get(ri) {
                r = r.child(
                    col()
                        .key(format!("{cell_key}/w"))
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .child(cell_el::<S>(pal, ui, v, &cell_key, vp)),
                );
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

fn render_editable_table<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    // Partial: real grid with editable text cells retained in drafts;
    // column-type editors (select/date/url) are not yet differentiated.
    let headers: Vec<String> = match el.props.get("columns") {
        Some(Value::List(cols)) => cols
            .iter()
            .map(|c| match c {
                Value::Map(m) => m.get("header").map(value_display).unwrap_or_default(),
                Value::Element(e) => s(e, "header"),
                _ => String::new(),
            })
            .collect(),
        _ => Vec::new(),
    };
    let name = s(el, "name");
    let mut c = col()
        .key(key.to_string())
        .role("table")
        .label(name.clone())
        .w_full()
        .gap(4.0);
    let mut hr = row().w_full().gap(8.0);
    for (i, h) in headers.iter().enumerate() {
        hr = hr.child(
            txt(pal, h.clone(), type_::LABEL, pal.t.text_secondary).key(format!("{key}/h#{i}")),
        );
    }
    c = c.child(hr);
    if let Some(Value::List(rows)) = el.props.get("data") {
        for (ri, rowv) in rows.iter().enumerate() {
            let (rid, vals) = match rowv {
                Value::Map(m) => (
                    m.get("id")
                        .map(value_display)
                        .unwrap_or_else(|| ri.to_string()),
                    match m.get("values") {
                        Some(Value::List(l)) => l.clone(),
                        _ => Vec::new(),
                    },
                ),
                other => (ri.to_string(), vec![other.clone()]),
            };
            let mut r = row().key(format!("{key}/row#{ri}")).w_full().gap(8.0);
            for (ci, v) in vals.iter().enumerate() {
                let cellkey = format!("{key}/{rid}/{ci}");
                let seed = value_display(v);
                let fallback = TextEdit::new(seed.clone());
                let edit = ui.edits.get(&cellkey).unwrap_or(&fallback);
                let fk = cellkey.clone();
                let seed2 = seed.clone();
                let inp = text_input(edit, type_::BODY)
                    .key(format!("{key}/cell#{ri}-{ci}"))
                    .label(format!("{rid} column {ci}"))
                    .role("textbox")
                    .single_line()
                    .w_full()
                    .h(30.0)
                    .px(6.0)
                    .radius(6.0)
                    .fill(pal.t.control_off)
                    .color(pal.t.text)
                    .on_edit(move |st: &mut S| {
                        st.openui()
                            .edits
                            .entry(fk.clone())
                            .or_insert_with(|| TextEdit::new(seed2.clone()))
                    });
                r = r.child(inp);
            }
            c = c.child(r);
        }
    }
    let _ = vp;
    c
}

fn render_card_block<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let mut c = col().key(key.to_string()).w_full().gap(10.0);
    for (i, item) in elems(el, "items").into_iter().enumerate() {
        let ikey = node_key(key, item, i);
        c = c.child(render_named::<S>(item, pal, ui, &ikey, i, vp));
    }
    c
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
            if let Some(lhs) = prop_elem(el, "lhs") {
                c = render_one(c, lhs, &format!("{key}/lhs"), vp);
            }
            if let Some(rhs) = prop_elem(el, "rhs") {
                c = render_one(c, rhs, &format!("{key}/rhs"), vp);
            }
        }
        "OverviewCardItem" => {
            if let Some(top) = prop_elem(el, "top") {
                c = render_one(c, top, &format!("{key}/top"), vp);
            }
            if let Some(bottom) = prop_elem(el, "bottom") {
                c = render_one(c, bottom, &format!("{key}/bottom"), vp);
            }
        }
        "ContextCardItem" => {
            if !s(el, "title").is_empty() {
                c = c.child(heading(pal, s(el, "title")));
            }
            if !s(el, "body").is_empty() {
                c = c.child(body(pal, s(el, "body")));
            }
        }
        "VisualCardItem" => {
            if let Some(b) = prop_elem(el, "body") {
                c = render_one(c, b, &format!("{key}/body"), vp);
            }
            if let Some(t) = prop_elem(el, "tag") {
                c = render_one(c, t, &format!("{key}/tag"), vp);
            }
        }
        "CompositeCardItem" => {
            if let Some(h) = prop_elem(el, "header") {
                c = render_one(c, h, &format!("{key}/header"), vp);
            }
            for (i, kid) in elems(el, "body").into_iter().enumerate() {
                let kk = node_key(key, kid, i);
                c = c.child(render_named::<S>(kid, pal, ui, &kk, i, vp));
            }
            if let Some(Value::Map(footer)) = el.props.get("footer") {
                let mut fr = row().w_full().gap(8.0).center_y();
                if let Some(price) = footer.get("price")
                    && let Value::Element(pe) = price
                {
                    fr = fr.child(render_named::<S>(
                        pe,
                        pal,
                        ui,
                        &format!("{key}/price"),
                        0,
                        vp,
                    ));
                }
                if let Some(Value::Element(be)) = footer.get("button") {
                    fr = fr.child(render_named::<S>(
                        be,
                        pal,
                        ui,
                        &format!("{key}/button"),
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
    let mut r = row().key(format!("{key}/legend")).w_full().gap(10.0);
    for (i, n) in names.iter().enumerate() {
        let dot = rune_el()
            .key(format!("{key}/dot#{i}"))
            .size(8.0, 8.0)
            .radius(4.0)
            .fill(pal.accent(i));
        r = r.child(row().gap(4.0).center_y().child(dot).child(txt(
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

fn render_chart(pal: &Palette, el: &Element, key: &str) -> El {
    let w = 520.0f32;
    let h = num(el, "height") as f32;
    let h = if h >= 60.0 { h.min(320.0) } else { 180.0 };
    let labels = labels_of(el);
    let series = series_list(el);
    let mut shape = Shape::new();
    let mut legend_names: Vec<String> = Vec::new();
    match el.name.as_str() {
        "BarChart" | "LineChart" | "AreaChart" => {
            let maxv = series
                .iter()
                .flat_map(|(_, v)| v.iter().copied())
                .fold(0.0f64, f64::max)
                .max(1.0);
            let n = labels
                .len()
                .max(series.first().map(|(_, v)| v.len()).unwrap_or(0))
                .max(1);
            for (si, (name, vals)) in series.iter().enumerate() {
                legend_names.push(name.clone());
                let col = pal.accent(si);
                let bw = w / n as f32;
                if el.name == "BarChart" {
                    let gw = bw / (series.len() as f32 + 1.0);
                    for (i, v) in vals.iter().enumerate() {
                        let bh = (*v / maxv) as f32 * (h - 16.0);
                        let x = i as f32 * bw + si as f32 * gw + 2.0;
                        shape = shape.fill(rect(x, h - bh, gw - 2.0, bh), col);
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
                    if el.name == "AreaChart" && pts.len() > 1 {
                        let mut poly = pts.clone();
                        poly.push([pts.last().unwrap()[0], h]);
                        poly.push([pts[0][0], h]);
                        shape = shape.fill(poly, col.alpha(0.35));
                    }
                    if pts.len() > 1 {
                        shape = shape.stroke(pts.clone(), 2.0, col);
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
            let n = labels.len().max(1);
            legend_names = series.iter().map(|(n, _)| n.clone()).collect();
            for (si, (_, vals)) in series.iter().enumerate() {
                let bh = h / (n as f32 * (series.len() as f32).max(1.0) + 1.0);
                for (i, v) in vals.iter().enumerate() {
                    let bw2 = (*v / maxv) as f32 * (w - 8.0);
                    let y = i as f32 * bh * (series.len() as f32) + si as f32 * bh + 2.0;
                    shape = shape.fill(rect(0.0, y, bw2, bh - 2.0), pal.accent(si));
                }
            }
        }
        "PieChart" | "RadialChart" => {
            let vals = nums(&el.props.get("values").cloned().unwrap_or(Value::Null));
            legend_names = labels.clone();
            let total: f64 = vals.iter().sum();
            if el.name == "PieChart" {
                let donut = s(el, "variant") == "donut";
                let (mut a, cx, cy, r) = (
                    -std::f32::consts::FRAC_PI_2,
                    w / 2.0,
                    h / 2.0,
                    (h / 2.0 - 4.0).min(w / 2.0),
                );
                for (i, v) in vals.iter().enumerate() {
                    let sweep = (std::f32::consts::TAU * (v / total.max(1.0)) as f32)
                        .min(std::f32::consts::TAU);
                    let steps = 24usize;
                    let mut poly = vec![[cx, cy]];
                    for k in 0..=steps {
                        let t = a + sweep * k as f32 / steps as f32;
                        poly.push([cx + r * t.cos(), cy + r * t.sin()]);
                    }
                    shape = shape.fill(poly, pal.accent(i));
                    a += sweep;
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
                let (cx, cy, r) = (w / 2.0, h / 2.0, h / 2.0 - 4.0);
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
            legend_names = labels.clone();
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
            let (cx, cy, r) = (w / 2.0, h / 2.0, h / 2.0 - 6.0);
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
    shape = shape.view_box(w, h);
    let mut c = col()
        .key(key.to_string())
        .role("img")
        .label(format!("{} chart", el.name))
        .w_full()
        .gap(6.0);
    c = c.child(canvas(shape).key(format!("{key}/canvas")).w_full().h(h));
    if !labels.is_empty()
        && matches!(
            el.name.as_str(),
            "BarChart" | "LineChart" | "AreaChart" | "HorizontalBarChart"
        )
    {
        c = c.child(labels_row(pal, key, &labels));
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
