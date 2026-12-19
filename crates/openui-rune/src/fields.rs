//! Scoped field discovery, value formatting, and table row serialization.

use std::collections::HashMap;

use openui_lang::{Element, Value};

use crate::{Controller, registry};

/// One bindable field occurrence in the current tree, with its stable
/// scoped identity. Identity rules, shared with the renderer:
///
/// - `scoped_key` is the renderer's node-key path (`root/...`): a shared
///   statement reference keeps its statement name plus an occurrence
///   ordinal among same-statement siblings, so repeated references are
///   distinct instances and distinct statements survive reordering.
/// - `draft_key` IS the canonical scoped instance key (same string).
///   It is structural identity, never a global tree-order ordinal:
///   reordering distinct statements, inserting a new distinct field
///   before an existing one, or removing and reinserting it keeps the
///   same draft owner. Truly indistinguishable repeated references to
///   one statement use their occurrence ordinal among same-statement
///   siblings (upstream supplies no per-item key), so swapping two
///   identical references swaps their local editors — a documented
///   limit, not arbitrary-list-reorder identity. Editor/caret/focus
///   state is per instance (draft key); the runtime value slot stays
///   canonical per (form, name) plus the `$binding` variable when
///   bound — instances sharing a `$binding` intentionally share the
///   value, never the caret.
#[derive(Clone, Debug)]
pub struct FieldInstance {
    /// Structural renderer node-key path (for example `root/Form@f#0/Input@a#0`).
    pub scoped_key: String,
    /// Name of the enclosing `Form`, or `None` for top-level fields.
    pub form: Option<String>,
    /// Field `name` prop declared in OpenUI Lang.
    pub name: String,
    /// OpenUI component name (for example `"Input"`, `"Select"`, `"EditableTable"`).
    pub component: String,
    /// Canonical key used to retain per-instance drafts in [`crate::OpenUiState`].
    pub draft_key: String,
    /// `$binding` variable name when the control's value prop is a bind.
    pub bind: Option<String>,
    /// Structured validation rules declared on the field, or [`Value::Null`].
    pub rules: Value,
    /// Declared `defaultValue` prop, when present.
    pub default: Option<Value>,
    /// `DatePicker` only: `mode` prop selects range selection.
    pub range_mode: bool,
    /// `EditableTable` only: declared rows as `(row_id, cell_values)`,
    /// parsed from the `data` prop at walk time.
    pub table_rows: Vec<(String, Vec<Value>)>,
    /// `EditableTable` only: per-column editor type strings from the
    /// `columns` declarations (`"number"`, `"string"`, ...).
    pub table_col_types: Vec<String>,
    /// `EditableTable` only: per-column declared option values for
    /// `select` columns (empty when the column declares none).
    pub table_col_options: Vec<Vec<String>>,
}

impl Controller {
    /// Every bindable field occurrence in the current tree, in canonical
    /// (props DFS) order. This is the single source both draft sync and
    /// the renderer subscribe to.
    pub fn field_instances(&self) -> Vec<FieldInstance> {
        let mut out = Vec::new();
        if let Some(root) = self.tree() {
            walk_fields(root, "root", None, &mut out);
        }
        out
    }

    /// Stable draft keys for every bindable input in the current tree.
    pub fn collect_field_keys(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .field_instances()
            .into_iter()
            .map(|i| i.draft_key)
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Display text of a draft key's current runtime value.
    pub fn field_text(&self, key: &str) -> String {
        if let Some(inst) = self
            .field_instances()
            .into_iter()
            .find(|i| i.draft_key == key)
        {
            return self.field_text_for(&inst);
        }
        let (form, name) = match key.split_once('/') {
            Some((f, n)) => (Some(f), n),
            None => (None, key),
        };
        let v = self.field_value(form, name);
        let v = if matches!(v, Value::Null) {
            self.bound_value(form, name).unwrap_or(v)
        } else {
            v
        };
        match v {
            Value::Str(s) => s,
            Value::Null => String::new(),
            other => value_display(&other),
        }
    }

    /// Display text of one field instance's current value: its `$binding`
    /// variable when bound, else the (form, name) store slot, else its
    /// declared default.
    pub fn field_text_for(&self, inst: &FieldInstance) -> String {
        let v = self.field_value_for(inst);
        match v {
            Value::Str(s) => s,
            Value::Null => String::new(),
            other => value_display(&other),
        }
    }

    /// Runtime value of a field instance (binding first, then the
    /// `(form, name)` slot, then declared default).
    pub fn field_value_for(&self, inst: &FieldInstance) -> Value {
        let v = match &inst.bind {
            Some(b) => {
                let v = self.state_value(b);
                if matches!(v, Value::Null) {
                    self.field_value(inst.form.as_deref(), &inst.name)
                } else {
                    v
                }
            }
            None => self.field_value(inst.form.as_deref(), &inst.name),
        };
        match (v, &inst.default) {
            (Value::Null, Some(d)) => d.clone(),
            (v, _) => v,
        }
    }

    /// Effective `EditableTable` rows: an explicit runtime list (even
    /// empty — a cleared table) wins over the declared `data`; only
    /// an unset/null runtime value falls back to the declaration.
    pub fn editable_table_rows(&self, inst: &FieldInstance) -> Vec<(String, Vec<Value>)> {
        let value = self.field_value_for(inst);
        match value {
            Value::List(_) => parse_rows_value(&value),
            _ => inst.table_rows.clone(),
        }
    }

    /// Value of a field's `$binding` target (its declared default), used to
    /// seed form drafts before the user has typed (upstream seeds the same
    /// way via `useStateField(name, value)`).
    pub(crate) fn bound_value(&self, form: Option<&str>, name: &str) -> Option<Value> {
        fn find(
            el: &Element,
            form: Option<&str>,
            want_form: Option<&str>,
            name: &str,
            c: &Controller,
        ) -> Option<Value> {
            let my = if el.name == "Form" {
                el.props
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(str::to_string)
            } else {
                form.map(str::to_string)
            };
            if my.as_deref() == want_form
                && registry::is_field(&el.name)
                && el.props.get("name").and_then(|v| v.as_str()) == Some(name)
            {
                if let Some(Value::Bind(b)) = el.props.get("value") {
                    return Some(c.state_value(b));
                }
                if let Some(v) = el.props.get("defaultValue") {
                    return Some(v.clone());
                }
            }
            for v in el.props.values() {
                let r = match v {
                    Value::Element(e) => find(e, my.as_deref(), want_form, name, c),
                    Value::List(l) => l.iter().find_map(|x| match x {
                        Value::Element(e) => find(e, my.as_deref(), want_form, name, c),
                        _ => None,
                    }),
                    _ => None,
                };
                if r.is_some() {
                    return r;
                }
            }
            None
        }
        self.tree().and_then(|r| find(r, None, form, name, self))
    }
}

/// Scoped-key segment for one element among siblings: statement identity
/// plus occurrence ordinal when the runtime kept a statement, else the
/// sibling index. Mirrors `render::sibling_keys` exactly.
fn segment(el: &Element, index: usize, occ: usize) -> String {
    match &el.statement {
        Some(st) => format!("{}@{st}#{occ}", el.name),
        None => format!("{}#{index}", el.name),
    }
}

/// Option values declared on one `EditableTable` column (`options`
/// or `items`; scalar entries are their own value, map/element
/// entries carry `value`). Mirrors the renderer's
/// `column_options`; the schema declares no options shape, so
/// reading is liberal.
fn table_column_option_values(c: &Value) -> Vec<String> {
    let raw = match c {
        Value::Map(m) => m.get("options").or_else(|| m.get("items")),
        Value::Element(e) => e.props.get("options").or_else(|| e.props.get("items")),
        _ => None,
    };
    let Some(Value::List(items)) = raw else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|it| match it {
            Value::Map(m) => m.get("value").map(value_display),
            Value::Element(e) => {
                let v = value_display(e.props.get("value").unwrap_or(&Value::Null));
                if v.is_empty() { None } else { Some(v) }
            }
            other => {
                let v = value_display(other);
                if v.is_empty() { None } else { Some(v) }
            }
        })
        .collect()
}

fn walk_fields(el: &Element, scoped: &str, form: Option<&str>, out: &mut Vec<FieldInstance>) {
    let my_form = if el.name == "Form" {
        match el.props.get("name") {
            Some(Value::Str(n)) => Some(n.clone()),
            _ => form.map(str::to_string),
        }
    } else {
        form.map(str::to_string)
    };
    if registry::is_field(&el.name)
        && let Some(Value::Str(name)) = el.props.get("name")
    {
        out.push(FieldInstance {
            scoped_key: scoped.to_string(),
            form: my_form.clone(),
            name: name.clone(),
            component: el.name.clone(),
            draft_key: scoped.to_string(),
            bind: match el.props.get("value") {
                Some(Value::Bind(b)) => Some(b.clone()),
                _ => None,
            },
            rules: el.props.get("rules").cloned().unwrap_or(Value::Null),
            default: el.props.get("defaultValue").cloned(),
            range_mode: matches!(el.props.get("mode"), Some(v) if value_display(v).contains("range")),
            table_rows: match el.props.get("data") {
                Some(v) => parse_rows_value(v),
                None => Vec::new(),
            },
            table_col_types: match el.props.get("columns") {
                Some(Value::List(cols)) => cols
                    .iter()
                    .map(|c| match c {
                        Value::Map(m) => m
                            .get("type")
                            .map(value_display)
                            .unwrap_or_default(),
                        Value::Element(e) => value_display(
                            e.props.get("type").unwrap_or(&Value::Null),
                        ),
                        _ => String::new(),
                    })
                    .collect(),
                _ => Vec::new(),
            },
            table_col_options: match el.props.get("columns") {
                Some(Value::List(cols)) => {
                    cols.iter().map(table_column_option_values).collect()
                }
                _ => Vec::new(),
            },
        });
    }
    for v in el.props.values() {
        walk_value(v, scoped, my_form.as_deref(), out);
    }
}

fn walk_value(v: &Value, prefix: &str, form: Option<&str>, out: &mut Vec<FieldInstance>) {
    match v {
        Value::Element(e) => {
            let seg = segment(e, 0, 0);
            walk_fields(e, &format!("{prefix}/{seg}"), form, out);
        }
        Value::List(items) => {
            let mut elems: Vec<&Element> = Vec::new();
            collect_elem_refs(items, &mut elems);
            let mut occs: HashMap<String, usize> = HashMap::new();
            for (i, e) in elems.iter().enumerate() {
                let occ = {
                    let c = occs
                        .entry(format!(
                            "{}@{}",
                            e.name,
                            e.statement.clone().unwrap_or_default()
                        ))
                        .or_insert(0);
                    let o = *c;
                    *c += 1;
                    o
                };
                let seg = segment(e, i, occ);
                walk_fields(e, &format!("{prefix}/{seg}"), form, out);
            }
        }
        Value::Map(m) => {
            for mv in m.values() {
                walk_value(mv, prefix, form, out);
            }
        }
        _ => {}
    }
}

fn collect_elem_refs<'a>(items: &'a [Value], out: &mut Vec<&'a Element>) {
    for it in items {
        match it {
            Value::Element(e) => out.push(e.as_ref()),
            Value::List(l) => collect_elem_refs(l, out),
            _ => {}
        }
    }
}

/// Parse `EditableTable` `data` (or a runtime field value) into
/// `(row_id, cell_values)`. Rows are maps `{id?, values}` or scalars.
pub(crate) fn parse_rows_value(v: &Value) -> Vec<(String, Vec<Value>)> {
    let Value::List(items) = v else {
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .map(|(i, row)| match row {
            Value::Map(m) => {
                let rid = m
                    .get("id")
                    .map(value_display)
                    .unwrap_or_else(|| i.to_string());
                let vals = match m.get("values") {
                    Some(Value::List(l)) => l.clone(),
                    _ => Vec::new(),
                };
                (rid, vals)
            }
            other => (i.to_string(), vec![other.clone()]),
        })
        .collect()
}

pub(crate) fn rows_to_value(rows: &[(String, Vec<Value>)]) -> Value {
    Value::List(
        rows.iter()
            .map(|(rid, vals)| {
                let mut m = openui_lang::Map::new();
                m.insert("id".into(), Value::Str(rid.clone()));
                m.insert("values".into(), Value::List(vals.clone()));
                Value::Map(m)
            })
            .collect(),
    )
}

/// Human display form of a scalar runtime value.
pub(crate) fn value_display(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Num(n) => {
            if n.fract() == 0.0 && n.abs() < 1e15 {
                format!("{}", *n as i64)
            } else {
                format!("{n}")
            }
        }
        Value::Str(s) => s.clone(),
        other => other.to_json().to_string(),
    }
}
