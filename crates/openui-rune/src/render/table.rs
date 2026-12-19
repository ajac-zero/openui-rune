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

#[allow(clippy::needless_range_loop)]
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
