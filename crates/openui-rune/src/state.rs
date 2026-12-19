//! Host-owned UI draft state, focus/disclosure maps, and edit reconciliation.

use std::collections::{HashMap, HashSet};

use openui_lang::Value;
use rune::TextEdit;

use crate::fields::{parse_rows_value, rows_to_value, value_display};
use crate::{Controller, FieldInstance};

/// Everything a host app keeps next to its own state: the controller plus
/// retained per-field drafts and disclosure state, all keyed by stable keys.
///
/// # Examples
///
/// Stream a form, seed retained drafts with [`OpenUiState::sync_edits`],
/// and keep user edits intact across later streaming chunks:
///
/// ```
/// use openui_rune::OpenUiState;
///
/// let mut ui = OpenUiState::new();
/// ui.controller.push_chunk(
///     "$name = \"Ada\"\n\
///      root = Stack([Form(\"profile\", btns, [field]), note])\n\
///      btns = Buttons([Button(\"Save\", Action([@ToAssistant(\"save\")]), \"primary\")])\n\
///      field = FormControl(\"Name\", Input(\"name\", \"Your name\", null, null, $name))\n",
///     false,
/// );
/// ui.sync_edits();
///
/// let key = ui.edits.keys().next().unwrap().clone();
/// assert_eq!(ui.edits[&key].text, "Ada");
/// ui.edits.get_mut(&key).unwrap().replace_text("Grace");
/// ui.on_field_typed(Some("profile"), "Input", "name", &key, Some("$name"));
///
/// ui.controller.push_chunk(
///     "note = TextContent(\"Streaming complete\", \"small\")\n",
///     true,
/// );
/// ui.sync_edits();
///
/// assert_eq!(ui.edits[&key].text, "Grace");
/// assert!(ui.controller.reportable_problems().is_empty());
/// assert_eq!(ui.controller.tree().unwrap().name, "Stack");
/// ```
#[derive(Default)]
pub struct OpenUiState {
    /// Streaming OpenUI Lang parser, runtime, policy, and asset store.
    pub controller: Controller,
    /// Retained text drafts, keyed by stable field key. The draft (its text,
    /// caret, anchor, undo) is the source of truth while the user is typing.
    pub edits: HashMap<String, TextEdit>,
    /// Active tab value per `Tabs` key.
    pub tabs: HashMap<String, String>,
    /// Expanded accordion item values per `Accordion` key.
    pub accordion_open: HashSet<String>,
    /// Validation messages per field key, shown under the field.
    pub field_errors: HashMap<String, String>,
    /// Latest submitted form payloads (validated), as JSON, for the host.
    pub submissions: Vec<serde_json::Value>,
    /// Focused field key, set from input focus callbacks when available.
    pub focused_field: Option<String>,
    /// Select dropdowns currently expanded (by stable field key).
    pub open_selects: HashSet<String>,
    /// Active page index per `Carousel` scoped key.
    pub carousel: HashMap<String, usize>,
    /// Fields the user has typed into since seeding (draft wins over
    /// runtime). Host-state owned (not `Controller`) so markers survive
    /// staged-controller adoption during network document swaps.
    pub edited_fields: HashSet<String>,
    /// Last draft text seeded from the runtime, per field key.
    pub seeded_fields: HashMap<String, String>,
    /// Last declared-rows signature seeded per `EditableTable` instance
    /// (separate from `seeded_fields`, which the generic draft loop
    /// owns). A changed signature means a model edit re-declared the
    /// table's `data` and the runtime field must be re-seeded.
    pub table_signatures: HashMap<String, String>,
    /// Retained calendar state per `DatePicker` field instance (draft
    /// key): visible month, roving focus, range anchor. Seeded and
    /// reconciled in `sync_edits` alongside text drafts.
    pub date_pickers: HashMap<String, rune_kit::DatePickerState>,
}

impl std::fmt::Debug for OpenUiState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenUiState")
            .field("controller", &self.controller)
            .field("edits_count", &self.edits.len())
            .field("tabs", &self.tabs)
            .field("accordion_open", &self.accordion_open)
            .field("field_errors", &self.field_errors)
            .field("submissions_count", &self.submissions.len())
            .field("focused_field", &self.focused_field)
            .field("open_selects", &self.open_selects)
            .field("carousel", &self.carousel)
            .field("edited_fields", &self.edited_fields)
            .field("date_pickers_count", &self.date_pickers.len())
            .finish_non_exhaustive()
    }
}

impl OpenUiState {
    /// Creates an empty [`OpenUiState`] with a default [`Controller`].
    pub fn new() -> OpenUiState {
        OpenUiState::default()
    }

    /// Reconcile retained drafts with runtime values after a streaming
    /// commit (model-originated change). Rules (tested in
    /// `tests/streaming.rs`):
    /// - a field the user edited keeps its draft verbatim (text + caret);
    /// - a field the user has not edited follows the runtime value when it
    ///   changed (model re-send / incremental edit), via `replace_text`,
    ///   which keeps the edit buffer's identity and clamps the caret;
    /// - a new field is seeded from its runtime/default value.
    pub fn sync_edits(&mut self) {
        self.sync_edits_mode(&SyncMode::Model);
    }

    /// Reconcile after an explicit user action (`@Set`/`@Reset`/button
    /// plan) ran through the runtime. An intentional reset or set must
    /// win over a retained draft: fields whose runtime value diverged
    /// from the last seeded text have their drafts replaced and their
    /// user-edited marker cleared. Fields the action did not change are
    /// untouched, so typing in one field survives actions on others.
    pub fn sync_edits_after_action(&mut self) {
        self.sync_edits_mode(&SyncMode::AfterAction);
    }

    /// Reconcile after a user-originated field write (typing or choosing
    /// in some instance). Instances sharing the origin's `$binding`, or
    /// the same canonical `(form, name)` slot, must converge on the new
    /// value even when already dirty — dirty suppression is only for
    /// model-originated changes, never for sibling user writes. Caret
    /// and selection stay per instance (`replace_text` clamps, it does
    /// not reset position), and dirty markers are kept.
    fn sync_edits_after_user_write(&mut self, bind: Option<&str>, form: Option<&str>, name: &str) {
        self.sync_edits_mode(&SyncMode::UserWrite {
            bind: bind.map(str::to_string),
            form: form.map(str::to_string),
            name: name.to_string(),
        });
    }

    /// Reconcile one `DatePicker`'s calendar state with its runtime
    /// value. Dirty fields keep the user's calendar (model edits do
    /// not clobber); pristine fields follow runtime/bind changes.
    fn sync_date_picker(&mut self, inst: &FieldInstance, mode: &SyncMode) {
        let key = inst.draft_key.clone();
        let dirty = self.edited_fields.contains(&key);
        if dirty && matches!(mode, SyncMode::Model) {
            let value = self.controller.field_value_for(inst);
            self.date_pickers
                .entry(key)
                .or_insert_with(|| date_picker_state_for_value(&value, inst.range_mode));
            return;
        }
        let value = self.controller.field_value_for(inst);
        let want = date_picker_state_for_value(&value, inst.range_mode);
        match self.date_pickers.get_mut(&key) {
            None => {
                self.date_pickers.insert(key, want);
            }
            Some(cur) => {
                let differs = if inst.range_mode {
                    cur.selected_range() != want.selected_range()
                } else {
                    cur.selected() != want.selected()
                };
                if differs {
                    if inst.range_mode {
                        cur.set_selected_range(want.selected_range());
                    } else {
                        cur.set_selected(want.selected());
                    }
                    // Keep the visible month aligned with the value.
                    if let Some(d) = want
                        .selected()
                        .or_else(|| want.selected_range().map(|r| r.start))
                    {
                        cur.set_view_month(d.year(), d.month());
                    }
                }
                if matches!(mode, SyncMode::AfterAction) {
                    self.edited_fields.remove(&key);
                }
            }
        }
    }

    /// Seed/sync one `EditableTable`.
    ///
    /// Model-originated sync: the declared `data` rows are the model
    /// source — when their signature changes, the runtime field is
    /// re-seeded with declared rows overlaid by dirty cell drafts, so
    /// pristine cells follow model edits (including clearing to an
    /// explicit empty list) while edited cells keep their text.
    ///
    /// User-write / after-action sync: the canonical runtime field is
    /// the source of truth, so every instance sharing the same
    /// `(form, name)` converges on the latest written rows — including
    /// already-dirty sibling editors, whose drafts are replaced with
    /// the converged value (caret survives via `replace_text`).
    fn sync_editable_table(&mut self, inst: &FieldInstance, mode: &SyncMode) {
        let model_mode = matches!(mode, SyncMode::Model);
        let declared = inst.table_rows.clone();
        if model_mode {
            let sig = rows_to_value(&declared).to_json().to_string();
            let sig_changed = self.table_signatures.get(&inst.draft_key) != Some(&sig);
            if sig_changed {
                let mut merged = declared.clone();
                for (rid, vals) in merged.iter_mut() {
                    for (ci, cell) in vals.iter_mut().enumerate() {
                        let cellkey = format!("{}/{rid}/{ci}", inst.scoped_key);
                        if self.edited_fields.contains(&cellkey)
                            && let Some(edit) = self.edits.get(&cellkey)
                        {
                            let numeric =
                                inst.table_col_types.get(ci).is_some_and(|t| t == "number")
                                    || matches!(cell, Value::Num(_));
                            *cell = if numeric && let Ok(n) = edit.text.parse::<f64>() {
                                Value::Num(n)
                            } else {
                                Value::Str(edit.text.clone())
                            };
                        }
                    }
                }
                let merged_value = rows_to_value(&merged);
                let current = self
                    .controller
                    .field_value(inst.form.as_deref(), &inst.name);
                if current != merged_value {
                    self.controller.set_field(
                        inst.form.as_deref(),
                        "EditableTable",
                        &inst.name,
                        merged_value,
                    );
                }
                self.table_signatures.insert(inst.draft_key.clone(), sig);
            }
        }
        // Effective rows always come from the canonical runtime field
        // once it holds a list (the model-mode merge above just wrote
        // declared+dirty-overlay there); declaration is only the
        // fallback for a still-unset field. This is what makes
        // same-(form,name) siblings converge even when their declared
        // data diverges after an edit to one statement.
        let runtime_value = self.controller.field_value_for(inst);
        let effective = match runtime_value {
            Value::List(_) => parse_rows_value(&runtime_value),
            _ => declared.clone(),
        };
        let mut valid_cells: HashSet<String> = HashSet::new();
        for (rid, vals) in &effective {
            for (ci, v) in vals.iter().enumerate() {
                let cellkey = format!("{}/{rid}/{ci}", inst.scoped_key);
                valid_cells.insert(cellkey.clone());
                let cell_dirty = self.edited_fields.contains(&cellkey);
                if cell_dirty && model_mode {
                    continue;
                }
                let text = value_display(v);
                match self.edits.get_mut(&cellkey) {
                    None => {
                        self.edits
                            .insert(cellkey.clone(), TextEdit::new(text.clone()));
                        self.seeded_fields.insert(cellkey, text);
                    }
                    Some(edit) => {
                        if self.seeded_fields.get(&cellkey) != Some(&text) {
                            edit.replace_text(text.clone());
                            self.seeded_fields.insert(cellkey.clone(), text);
                            if matches!(mode, SyncMode::AfterAction) {
                                self.edited_fields.remove(&cellkey);
                            }
                        }
                    }
                }
            }
        }
        // Rows removed by a model edit (or cleared to empty) lose
        // their drafts/markers instead of leaking stale cell state.
        let prefix = format!("{}/", inst.scoped_key);
        self.edits
            .retain(|k, _| !k.starts_with(&prefix) || valid_cells.contains(k));
        self.edited_fields
            .retain(|k| !k.starts_with(&prefix) || valid_cells.contains(k));
        self.seeded_fields
            .retain(|k, _| !k.starts_with(&prefix) || valid_cells.contains(k));
    }

    fn sync_edits_mode(&mut self, mode: &SyncMode) {
        let instances = self.controller.field_instances();
        for inst in &instances {
            if inst.component == "DatePicker" {
                self.sync_date_picker(inst, mode);
            }
            if inst.component == "EditableTable" {
                self.sync_editable_table(inst, mode);
            }
        }
        for inst in &instances {
            if inst.component == "EditableTable" {
                continue;
            }
            let key = inst.draft_key.clone();
            let runtime_text = self.controller.field_text_for(inst);
            if self.edited_fields.contains(&key) {
                let skip = match mode {
                    SyncMode::Model => true,
                    SyncMode::AfterAction => false,
                    SyncMode::UserWrite { bind, form, name } => {
                        let same_bind = bind.is_some() && inst.bind.as_deref() == bind.as_deref();
                        let same_slot =
                            inst.form.as_deref() == form.as_deref() && &inst.name == name;
                        !(same_bind || same_slot)
                    }
                };
                if skip {
                    continue;
                }
            }
            match self.edits.get_mut(&key) {
                None => {
                    self.edits
                        .insert(key.clone(), TextEdit::new(runtime_text.clone()));
                    self.seeded_fields.insert(key, runtime_text);
                }
                Some(edit) => {
                    if self.seeded_fields.get(&key) != Some(&runtime_text) {
                        edit.replace_text(runtime_text.clone());
                        self.seeded_fields.insert(key.clone(), runtime_text);
                        if matches!(mode, SyncMode::AfterAction) {
                            self.edited_fields.remove(&key);
                        }
                    }
                }
            }
        }
    }

    /// Called from a field's input-change callback: record the draft as
    /// user-edited, push it to the runtime store (and to its `$binding`
    /// variable when the control is two-way bound, so other readers of
    /// the same binding stay in sync), and clear its error.
    pub fn on_field_typed(
        &mut self,
        form: Option<&str>,
        component: &str,
        name: &str,
        key: &str,
        bind: Option<&str>,
    ) {
        let text = self
            .edits
            .get(key)
            .map(|e| e.text.clone())
            .unwrap_or_default();
        self.edited_fields.insert(key.to_string());
        self.seeded_fields.insert(key.to_string(), text.clone());
        self.controller
            .set_field(form, component, name, Value::Str(text.clone()));
        if let Some(b) = bind {
            self.controller.write(b, Value::Str(text));
        }
        self.field_errors.remove(key);
        self.sync_edits_after_user_write(bind, form, name);
    }

    /// Set a non-text field (select/switch/checkbox/radio/slider/chips)
    /// through the runtime store, marking it user-edited so streaming
    /// commits cannot revert the choice. When bound, the `$binding`
    /// variable is written too (shared-binding semantics: every instance
    /// of the same binding reflects the choice; per-instance drafts keep
    /// their own caret/focus).
    pub fn on_field_chosen(
        &mut self,
        form: Option<&str>,
        component: &str,
        name: &str,
        key: &str,
        value: Value,
        bind: Option<&str>,
    ) {
        self.edited_fields.insert(key.to_string());
        self.controller
            .set_field(form, component, name, value.clone());
        if let Some(b) = bind {
            self.controller.write(b, value);
        }
        if let Some(inst) = self
            .controller
            .field_instances()
            .into_iter()
            .find(|i| i.draft_key == key)
        {
            let seeded = self.controller.field_text_for(&inst);
            self.seeded_fields.insert(key.to_string(), seeded);
        }
        self.field_errors.remove(key);
        self.sync_edits_after_user_write(bind, form, name);
    }

    /// Record one `EditableTable` cell edit: mark the cell (and table)
    /// user-edited, write the whole rows value back into the runtime
    /// field store (so validation/submission payloads carry edits),
    /// and converge sibling instances of the same table field.
    /// `numeric` columns parse to numbers; use
    /// [`Self::on_table_cell_edited_typed`] for date and select columns.
    #[allow(clippy::too_many_arguments)]
    pub fn on_table_cell_edited(
        &mut self,
        form: Option<&str>,
        table_name: &str,
        table_key: &str,
        cellkey: &str,
        rid: &str,
        ci: usize,
        text: &str,
        numeric: bool,
    ) {
        self.on_table_cell_edited_typed(
            form,
            table_name,
            table_key,
            cellkey,
            rid,
            ci,
            text,
            if numeric { "number" } else { "string" },
        );
    }

    /// Typed variant of [`Self::on_table_cell_edited`]: `number`
    /// columns parse to `Value::Num`, `date` columns must be a valid
    /// ISO `YYYY-MM-DD` date (invalid text stays a string cell and
    /// records a field error, so submission is blocked downstream by
    /// the same gate that catches invalid numbers). `select`
    /// columns write plain string cells through the native dropdown
    /// editor; a value outside the column's declared options also
    /// records a field error. Other column types are plain text.
    #[allow(clippy::too_many_arguments)]
    pub fn on_table_cell_edited_typed(
        &mut self,
        form: Option<&str>,
        table_name: &str,
        table_key: &str,
        cellkey: &str,
        rid: &str,
        ci: usize,
        text: &str,
        col_type: &str,
    ) {
        self.edited_fields.insert(cellkey.to_string());
        self.edited_fields.insert(table_key.to_string());
        self.seeded_fields
            .insert(cellkey.to_string(), text.to_string());
        let Some(inst) = self
            .controller
            .field_instances()
            .into_iter()
            .find(|i| i.draft_key == table_key)
        else {
            return;
        };
        let mut rows = self.controller.editable_table_rows(&inst);
        let value = if col_type == "number"
            && let Ok(n) = text.parse::<f64>()
        {
            Value::Num(n)
        } else {
            Value::Str(text.to_string())
        };
        for (row_id, vals) in rows.iter_mut() {
            if row_id == rid
                && let Some(cell) = vals.get_mut(ci)
            {
                *cell = value.clone();
            }
        }
        self.controller
            .set_field(form, "EditableTable", table_name, rows_to_value(&rows));
        // Recompute the table error from the written rows so fixing one
        // cell never hides another cell's invalid value.
        let mut error: Option<String> = None;
        for (row_id, vals) in &rows {
            for (cell_ci, cell) in vals.iter().enumerate() {
                let ty = inst.table_col_types.get(cell_ci).map_or("", |t| t.as_str());
                let opts: &[String] = inst
                    .table_col_options
                    .get(cell_ci)
                    .map_or(&[], |v| v.as_slice());
                let invalid = match (ty, cell) {
                    ("number", Value::Str(t)) => t.parse::<f64>().is_err(),
                    ("date", Value::Str(t)) => !is_valid_iso_date(t),
                    ("date", _) => true,
                    _ if ty.eq_ignore_ascii_case("select") && !opts.is_empty() => {
                        !opts.iter().any(|o| o == &value_display(cell))
                    }
                    _ => false,
                };
                if invalid {
                    error = Some(if ty == "date" {
                        format!("row {row_id} column {cell_ci} must be a date (YYYY-MM-DD)")
                    } else if ty.eq_ignore_ascii_case("select") {
                        format!("row {row_id} column {cell_ci} must be one of the declared options")
                    } else {
                        format!("row {row_id} column {cell_ci} must be a number")
                    });
                    break;
                }
            }
            if error.is_some() {
                break;
            }
        }
        match error {
            Some(msg) => {
                self.field_errors.insert(table_key.to_string(), msg);
            }
            None => {
                self.field_errors.remove(table_key);
            }
        }
        self.sync_edits_after_user_write(inst.bind.as_deref(), form, table_name);
    }
}

/// Strict `YYYY-MM-DD` calendar validation (month/day ranges with the
/// proleptic leap-year rule). Year must be exactly four digits.
pub(crate) fn is_valid_iso_date(text: &str) -> bool {
    let mut parts = text.split('-');
    let (Some(y), Some(m), Some(d), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if y.len() != 4 || m.len() != 2 || d.len() != 2 {
        return false;
    }
    let (Ok(y), Ok(m), Ok(d)) = (y.parse::<u32>(), m.parse::<u32>(), d.parse::<u32>()) else {
        return false;
    };
    if !(1..=12).contains(&m) {
        return false;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let dim = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if leap {
                29
            } else {
                28
            }
        }
    };
    (1..=dim).contains(&d)
}

enum SyncMode {
    Model,
    AfterAction,
    UserWrite {
        bind: Option<String>,
        form: Option<String>,
        name: String,
    },
}

/// Implemented by host app state that embeds [`OpenUiState`].
pub trait HostState {
    /// Returns a mutable reference to the embedded [`OpenUiState`].
    fn openui(&mut self) -> &mut OpenUiState;
    /// Returns a shared reference to the embedded [`OpenUiState`].
    fn openui_ref(&self) -> &OpenUiState;
}

impl HostState for OpenUiState {
    fn openui(&mut self) -> &mut OpenUiState {
        self
    }
    fn openui_ref(&self) -> &OpenUiState {
        self
    }
}

/// Build calendar state from a runtime value. Accepted shapes:
/// single: `"YYYY-MM-DD"` string; range: `"start..end"` string,
/// `{start, end}` map, or `[start, end]` list. (Documented mapping:
/// the pinned schema types `value` as a string and gives no range
/// enum, so range reads are liberal and writes use the map form.)
pub(crate) fn date_picker_state_for_value(
    v: &Value,
    range_mode: bool,
) -> rune_kit::DatePickerState {
    use rune_kit::{DateRange, DateValue};
    let parse = |x: &Value| match x {
        Value::Str(s) => DateValue::parse(s),
        _ => None,
    };
    if range_mode {
        let range = match v {
            Value::Map(m) => match (m.get("start"), m.get("end")) {
                (Some(a), Some(b)) => match (parse(a), parse(b)) {
                    (Some(start), Some(end)) => Some(DateRange { start, end }),
                    _ => None,
                },
                _ => None,
            },
            Value::List(l) if l.len() == 2 => match (parse(&l[0]), parse(&l[1])) {
                (Some(start), Some(end)) => Some(DateRange { start, end }),
                _ => None,
            },
            Value::Str(s) => s.split_once("..").and_then(|(a, b)| {
                match (DateValue::parse(a), DateValue::parse(b)) {
                    (Some(start), Some(end)) => Some(DateRange { start, end }),
                    _ => None,
                }
            }),
            _ => None,
        };
        return rune_kit::DatePickerState::new_range(range.map(DateRange::normalized));
    }
    let selected = match v {
        Value::Str(s) => DateValue::parse(s),
        _ => None,
    };
    rune_kit::DatePickerState::new(selected)
}
