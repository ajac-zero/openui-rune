//! Form containers, interactive input controls, validation, and action buttons.

use openui_lang::{Element, Plan, Value};
use rune::tok::type_;
use rune::{Color, El, TextEdit, col, el as rune_el, row, text, text_input};
use rune_kit::{Button, ButtonVariant, ControlSize, RangeHandle, RangeSlider, Slider as KitSlider};

use super::palette::{control_size_of, glyph_or_note, icon_name_prop, inline_txt, muted, txt};
use super::{
    Palette, Viewport, bind_name, children, elems, node_key, num, nums, plan_of, prop_elem,
    render_named, s, sibling_keys, truthy,
};
use crate::{FieldInstance, HostState, value_display};

pub(super) fn field_key(form: Option<&str>, el: &Element) -> String {
    let name = s(el, "name");
    match form {
        Some(f) => format!("{f}/{name}"),
        None => name,
    }
}

/// The canonical field instance for a scoped node key, when the walk
/// found one (fields under renderer-synthesized keys such as Carousel
/// pages fall back to their scoped key as draft identity).
pub(super) fn inst_for<'a>(vp: &'a Viewport, key: &str) -> Option<&'a FieldInstance> {
    vp.fields.get(key)
}

/// Draft identity for the field rendered at `key`: its canonical
/// instance draft key (the scoped key itself). Synthesized containers
/// (Carousel pages, Tabs panes, Modal layer, Table cells, card-item
/// slots) key their children exactly as the canonical walk does, so
/// this normally finds the instance; the scoped key remains as a
/// safety-net fallback, still instance-unique.
pub(super) fn draft_key_of(vp: &Viewport, key: &str, _form: Option<&str>, _el: &Element) -> String {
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
pub(super) fn submit(
    ui: &mut crate::OpenUiState,
    form: Option<&str>,
    label: &str,
    plan: Option<&Plan>,
) {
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

pub(super) struct ButtonSpec<'a> {
    pub(super) label: String,
    pub(super) variant: &'a str,
    pub(super) destructive: bool,
    pub(super) size: ControlSize,
    pub(super) key: &'a str,
    pub(super) form: Option<String>,
    pub(super) plan: Option<Plan>,
}

pub(super) fn kit_button<S: HostState + 'static>(pal: &Palette, spec: ButtonSpec<'_>) -> El {
    let v = if spec.destructive {
        ButtonVariant::Danger
    } else {
        match spec.variant {
            "primary" => ButtonVariant::Submit,
            "tertiary" | "ghost" => ButtonVariant::Ghost,
            _ => ButtonVariant::Neutral,
        }
    };
    let lbl = spec.label.clone();
    let form = spec.form;
    let plan = spec.plan;
    Button::new(spec.label)
        .variant(v)
        .control_size(spec.size)
        .on_press(move |st: &mut S| {
            submit(st.openui(), form.as_deref(), &lbl, plan.as_ref());
        })
        .build(&pal.kit)
        .key(spec.key.to_string())
}

pub(super) fn render_form<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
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

pub(super) fn render_form_control<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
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

pub(super) fn render_button<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    key: &str,
    vp: &Viewport,
) -> El {
    let variant = s(el, "variant");
    kit_button::<S>(
        pal,
        ButtonSpec {
            label: s(el, "label"),
            variant: &variant,
            destructive: s(el, "type") == "destructive",
            size: control_size_of(el),
            key,
            form: vp.form.clone(),
            plan: plan_of(el),
        },
    )
}

pub(super) fn render_icon_button<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    key: &str,
    vp: &Viewport,
) -> El {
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
            ButtonSpec {
                label: if icon_name.is_empty() {
                    name
                } else {
                    format!("[unknown icon: {icon_name}]")
                },
                variant: &variant,
                destructive: false,
                size: control_size_of(el),
                key,
                form: vp.form.clone(),
                plan: plan_of(el),
            },
        ),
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

pub(super) fn render_text_field<S: HostState + 'static>(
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
pub(super) fn render_date_picker<S: HostState + 'static>(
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
pub(super) fn select_face(pal: &Palette, name: String, expanded: bool) -> El {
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

pub(super) fn render_select<S: HostState + 'static>(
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
        .append_control_description(&shown)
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

pub(super) fn render_slider<S: HostState + 'static>(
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

pub(super) fn render_check_group<S: HostState + 'static>(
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

pub(super) fn render_radio_group<S: HostState + 'static>(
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
pub(super) fn switch_dims(variant: &str) -> (f32, f32, f32) {
    match variant {
        "xs" | "sm" | "s" | "small" => (30.0, 18.0, 14.0),
        "lg" | "l" | "large" => (46.0, 26.0, 22.0),
        "xl" => (54.0, 30.0, 26.0),
        _ => (38.0, 22.0, 18.0),
    }
}

pub(super) fn render_switch_group<S: HostState + 'static>(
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

pub(super) fn render_chips<S: HostState + 'static>(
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
                cc = cc
                    .append_control_description(s(item, "subtitle"))
                    .child(muted(pal, s(item, "subtitle")));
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
