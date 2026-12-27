//! Read-only `Table` and interactive `EditableTable` renderers.

use openui_lang::{Element, Value};
use rune::tok::type_;
use rune::{Color, El, TextEdit, col, el as rune_el, row, text, text_input};

use super::forms::{inst_for, select_face};
use super::palette::{muted, txt};
use super::{Palette, Viewport, elems, render_named, s, sibling_keys};
use crate::{HostState, value_display};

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
pub(super) fn format_typed_value(ty: &str, v: &Value) -> String {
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

pub(super) fn render_table<S: HostState + 'static>(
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
pub(super) fn column_options(c: &Value) -> Vec<(String, String)> {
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

/// Single-line cell height, vertical padding, and body line pitch for
/// `EditableTable` editors. BODY text lays out at a 16pt line pitch, so
/// single-line cells are `16 + 2 * 8 = 32pt` tall and match select triggers.
const EDITABLE_CELL_H: f32 = 32.0;
const EDITABLE_CELL_PAD_Y: f32 = 8.0;
const EDITABLE_CELL_LINE: f32 = 16.0;

struct EditableColumn {
    header: String,
    col_type: String,
    options: Vec<(String, String)>,
}

struct EditableTableCtx<'a> {
    pal: &'a Palette,
    ui: &'a crate::OpenUiState,
    key: &'a str,
    name: &'a str,
    draft_key: &'a str,
    form: Option<&'a str>,
}

fn parse_editable_columns(el: &Element) -> Vec<EditableColumn> {
    let Some(Value::List(cols)) = el.props.get("columns") else {
        return Vec::new();
    };
    cols.iter()
        .map(|c| {
            let (header, col_type) = match c {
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
            EditableColumn {
                header,
                col_type,
                options: column_options(c),
            }
        })
        .collect()
}

/// Column shares follow content: long-text (string) columns get up to
/// ~3.5x a short column's share, so prose cells stay readable instead
/// of clipping mid-sentence in an equal third.
fn editable_col_weights(cols: &[EditableColumn], rows: &[(String, Vec<Value>)]) -> Vec<f32> {
    cols.iter()
        .enumerate()
        .map(|(ci, col)| {
            let ty = col.col_type.as_str();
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
        .collect()
}

fn render_editable_header(
    pal: &Palette,
    key: &str,
    cols: &[EditableColumn],
    weights: &[f32],
) -> El {
    let mut hr = row().w_full().gap(8.0);
    for (i, col_def) in cols.iter().enumerate() {
        hr = hr.child(
            col()
                .key(format!("{key}/h#{i}"))
                .grow(weights.get(i).copied().unwrap_or(1.0))
                .shrink()
                .min_w(0.0)
                .child(txt(
                    pal,
                    col_def.header.clone(),
                    type_::LABEL,
                    pal.t.text_secondary,
                )),
        );
    }
    hr
}

struct EditableCellRef<'a> {
    rid: &'a str,
    ci: usize,
    cellkey: &'a str,
    col_type: &'a str,
}

fn render_editable_text_cell<S: HostState + 'static>(
    ctx: &EditableTableCtx<'_>,
    cell: &EditableCellRef<'_>,
    seed: String,
    edit: &TextEdit,
    weight: f32,
) -> El {
    let fk = cell.cellkey.to_string();
    let fk2 = cell.cellkey.to_string();
    let tk = ctx.draft_key.to_string();
    let nm = ctx.name.to_string();
    let form_c = ctx.form.map(str::to_string);
    let rid_c = cell.rid.to_string();
    let ci = cell.ci;
    let col_type2 = cell.col_type.to_string();
    // String cells are multiline editors: long prose wraps and the box
    // grows with estimated lines (capped), so the whole value is
    // inspectable/editable in place instead of scrolling sideways under
    // the caret. Number/date cells stay single-line.
    let is_text_col = !(cell.col_type.eq_ignore_ascii_case("number")
        || cell.col_type.eq_ignore_ascii_case("date")
        || cell.col_type.eq_ignore_ascii_case("select"));
    let est_lines = if is_text_col {
        edit.text
            .split('\n')
            .map(|l| ((l.chars().count() as f32) / 30.0).ceil().max(1.0) as usize)
            .sum::<usize>()
            .clamp(1, 6)
    } else {
        1
    };
    let cell_h = if is_text_col {
        (est_lines as f32 * EDITABLE_CELL_LINE + 2.0 * EDITABLE_CELL_PAD_Y).max(EDITABLE_CELL_H)
    } else {
        EDITABLE_CELL_H
    };
    let mut inp = text_input(edit, type_::BODY)
        .key(cell.cellkey.to_string())
        .label(format!("{} column {ci}", cell.rid))
        .role("textbox")
        .grow(weight)
        .shrink()
        .min_w(0.0)
        .h(cell_h)
        .py(EDITABLE_CELL_PAD_Y)
        .px(6.0)
        .radius(6.0)
        .fill(ctx.pal.t.control_off)
        .color(ctx.pal.t.text)
        .on_edit(move |st: &mut S| {
            st.openui()
                .edits
                .entry(fk.clone())
                .or_insert_with(|| TextEdit::new(seed.clone()))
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
    inp
}

fn render_editable_select_cell<S: HostState + 'static>(
    ctx: &EditableTableCtx<'_>,
    cell: &EditableCellRef<'_>,
    cur: &str,
    options: &[(String, String)],
) -> El {
    // Native select cell editor (mirrors `Select`): a trigger showing
    // the current label toggles the option list; choosing one writes
    // the value back through the same typed table write path as text
    // edits, so bound runtime state and submissions carry it.
    let cur_label = options
        .iter()
        .find(|(v, _)| v == cur)
        .map(|(_, l)| l.clone())
        .unwrap_or_else(|| cur.to_string());
    let mut shell = col()
        .key(format!("{}/shell", cell.cellkey))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(2.0);
    let tk2 = cell.cellkey.to_string();
    let is_open = ctx.ui.open_selects.contains(cell.cellkey);
    let ci = cell.ci;
    let trigger = rune_el()
        .key(format!("{}/trigger", cell.cellkey))
        .role("button")
        .label(format!("{} column {ci} select", cell.rid))
        .append_control_description(&cur_label)
        .focusable(true)
        .w_full()
        .h(EDITABLE_CELL_H)
        .px(8.0)
        .center_y()
        .radius(6.0)
        .fill(ctx.pal.t.control_off)
        .on_press(move |st: &mut S| {
            let u = st.openui();
            if !u.open_selects.remove(&tk2) {
                u.open_selects.insert(tk2.clone());
            }
        })
        .child(select_face(ctx.pal, cur_label, is_open));
    shell = shell.child(trigger);
    if is_open {
        for (oi, (v, l)) in options.iter().enumerate() {
            let vv = v.clone();
            let fk3 = cell.cellkey.to_string();
            let tk3 = ctx.draft_key.to_string();
            let nm3 = ctx.name.to_string();
            let fm3 = ctx.form.map(str::to_string);
            let rid3 = cell.rid.to_string();
            let ct3 = cell.col_type.to_string();
            let opt = rune_el()
                .key(format!("{}/option#{oi}", cell.cellkey))
                .role("button")
                .label(l.clone())
                .focusable(true)
                .w_full()
                .px(8.0)
                .py(5.0)
                .radius(6.0)
                .fill(if v == cur {
                    ctx.pal.accent(0).alpha(0.25)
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
                .child(txt(ctx.pal, l.clone(), type_::BODY, ctx.pal.t.text));
            shell = shell.child(opt);
        }
    }
    shell
}

fn render_editable_row<S: HostState + 'static>(
    ctx: &EditableTableCtx<'_>,
    cols: &[EditableColumn],
    weights: &[f32],
    rid: &str,
    vals: &[Value],
) -> El {
    let mut r = row()
        .key(format!("{}/row#{rid}", ctx.key))
        .w_full()
        .gap(8.0);
    for (ci, v) in vals.iter().enumerate() {
        let cellkey = format!("{}/{rid}/{ci}", ctx.key);
        let seed = value_display(v);
        let fallback = TextEdit::new(seed.clone());
        let edit = ctx.ui.edits.get(&cellkey).unwrap_or(&fallback);
        let col_type = cols.get(ci).map(|c| c.col_type.as_str()).unwrap_or("");
        let options = cols.get(ci).map(|c| c.options.as_slice()).unwrap_or(&[]);
        let cell_ref = EditableCellRef {
            rid,
            ci,
            cellkey: &cellkey,
            col_type,
        };
        let cell = if col_type.eq_ignore_ascii_case("select") && !options.is_empty() {
            render_editable_select_cell::<S>(ctx, &cell_ref, &edit.text, options)
        } else {
            let weight = weights.get(ci).copied().unwrap_or(1.0);
            render_editable_text_cell::<S>(ctx, &cell_ref, seed, edit, weight)
        };
        r = r.child(cell);
    }
    r
}

fn render_editable_footer(pal: &Palette, ui: &crate::OpenUiState, draft_key: &str) -> Option<El> {
    ui.field_errors
        .get(draft_key)
        .map(|err| txt(pal, err.clone(), type_::LABEL, pal.accent(2)))
}

pub(super) fn render_editable_table<S: HostState + 'static>(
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
    let cols = parse_editable_columns(el);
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
    let weights = editable_col_weights(&cols, &rows);
    let ctx = EditableTableCtx {
        pal,
        ui,
        key,
        name: &name,
        draft_key: &draft_key,
        form: form.as_deref(),
    };
    let mut c = col()
        .key(key.to_string())
        .role("table")
        .label(name.clone())
        .w_full()
        .gap(4.0)
        .child(render_editable_header(pal, key, &cols, &weights));
    for (rid, vals) in &rows {
        c = c.child(render_editable_row::<S>(&ctx, &cols, &weights, rid, vals));
    }
    if let Some(footer) = render_editable_footer(pal, ui, &draft_key) {
        c = c.child(footer);
    }
    c
}
