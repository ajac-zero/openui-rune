//! Network streaming, connection lifecycle, and atomic staged-document
//! adoption for `travel-workbench`.

use openui_rune::transport::{StreamConfig, StreamFormat, TransportEvent, start_stream};
use rune::tok::{self, type_};
use rune::{El, Tx, col, el, row, text, text_input};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::{Mode, State, resolve, scene_controller};

/// Host-selected stream endpoint format: explicit env override wins,
/// else a `/raw` path selects raw and everything else SSE.
pub(crate) fn endpoint_format(url: &str) -> StreamFormat {
    match std::env::var("OPENUI_STREAM_FORMAT").as_deref() {
        Ok("raw") => StreamFormat::Raw,
        Ok("sse") => StreamFormat::Sse,
        _ => {
            if url.contains("/raw") {
                StreamFormat::Raw
            } else {
                StreamFormat::Sse
            }
        }
    }
}

/// Start (or restart) a network stream from the endpoint field. The
/// previous document stays visible until the first bytes of the new
/// response arrive (pending restart), so a failed connect never blanks
/// usable UI. Any credential comes from the host's local environment
/// (`OPENUI_STREAM_AUTH`) and is never displayed.
pub(crate) fn connect(state: &mut State) {
    state.prompt_words = None;
    if let Some(h) = state.transport.take() {
        h.cancel();
    }
    state.studio.cancel_copy();
    state.net_gen += 1;
    let url = state.endpoint.text.trim().to_string();
    let format = endpoint_format(&url);
    state.net_format_label = match format {
        StreamFormat::Raw => "raw".to_string(),
        StreamFormat::Sse => "SSE".to_string(),
    };
    state.net_origin = StreamConfig::origin_of(&url).unwrap_or_else(|| "invalid URL".to_string());
    let mut cfg = StreamConfig::new(url, format);
    if let Ok(auth) = std::env::var("OPENUI_STREAM_AUTH")
        && !auth.is_empty()
    {
        cfg.authorization = Some(auth);
    }
    let staged = scene_controller(state.scene, state.ui.controller.policy().clone());
    state.staged = Some(staged);
    state.transport = Some(start_stream(cfg, state.net_gen));
    state.mode = Mode::Network;
    state.net_error = None;
    state.net_done = false;
    state.net_incomplete = false;
    state.net_prior_retained = true;
}

pub(crate) fn stop_network(state: &mut State) {
    if let Some(h) = state.transport.take() {
        h.cancel();
    }
    state.studio.cancel_copy();
    state.net_gen += 1;
    state.staged = None;
    state.net_error = Some("cancelled by user".to_string());
    state.net_done = false;
}

/// Transfer canonical user values from the old controller into its
/// replacement, for every field the user has edited and whose
/// identity (binding, or form+name+component) still exists in the new
/// document. Values move as typed `Value`s (select strings, switch
/// lists, slider numbers, date maps, table rows), never as stringified
/// drafts, and nothing emits host actions. Pristine fields are left
/// to follow the new document. Must run BEFORE sync/queries so
/// dependent UI and submissions agree with the visible drafts.
fn transplant_user_values(
    old: &openui_rune::Controller,
    new: &mut openui_rune::Controller,
    edited: &std::collections::HashSet<String>,
) {
    let new_instances = new.field_instances();
    let mut done_binds = std::collections::HashSet::new();
    for inst in old.field_instances() {
        if !edited.contains(&inst.draft_key) {
            continue;
        }
        if let Some(bind) = &inst.bind {
            if done_binds.insert(bind.clone())
                && new_instances
                    .iter()
                    .any(|n| n.bind.as_deref() == Some(bind.as_str()))
            {
                new.write(bind, old.state_value(bind));
            }
        } else if new_instances.iter().any(|n| {
            n.form == inst.form
                && n.name == inst.name
                && n.component == inst.component
                && n.bind.is_none()
        }) {
            new.set_field(
                inst.form.as_deref(),
                &inst.component,
                &inst.name,
                old.field_value(inst.form.as_deref(), &inst.name),
            );
        }
    }
}

/// Whether a controller may replace the visible document: it has a
/// usable tree, or it finished cleanly with an intentional empty
/// (null/rootless) document. Incomplete/malformed no-root parses are
/// never acceptable adoption targets.
pub(crate) fn adoption_acceptable(c: &openui_rune::Controller, finished: bool) -> bool {
    // Clean-empty is parser-derived (`finished_clean_empty`): the
    // tolerant parser drops malformed statements silently, so
    // `!parse_incomplete` alone would accept `root = @@@` as an
    // intentional empty document and wipe the prior UI.
    c.tree().is_some() || (finished && c.finished_clean_empty())
}

/// Swap the staged controller into view if it has produced a usable
/// tree. Returns true when adoption happened.
fn adopt_staged(state: &mut State) -> bool {
    let ready = state.staged.as_ref().is_some_and(|c| c.tree().is_some());
    if ready {
        let mut staged = state.staged.take().expect("staged present");
        transplant_user_values(&state.ui.controller, &mut staged, &state.ui.edited_fields);
        state.ui.controller = staged;
        state.net_incomplete = false;
        state.net_prior_retained = false;
        true
    } else {
        false
    }
}

/// Feed one text segment: into the staged controller while a new
/// document is connecting (adopting atomically at the first usable
/// tree), otherwise straight into the visible controller. Consecutive
/// transport Text events are coalesced by the caller into one segment
/// per poll, so parse/eval work on the UI thread is bounded to one
/// push per frame-batch (network/UTF-8 assembly stays off-thread).
pub(crate) fn feed_text(state: &mut State, text: &str) {
    let mut live = state.staged.is_none();
    if let Some(staged) = &mut state.staged {
        staged.push_chunk(text, false);
    } else {
        state.ui.controller.push_chunk(text, false);
    }
    if state.staged.is_some() && adopt_staged(state) {
        live = true;
    }
    if live {
        state.ui.sync_edits();
        resolve(state);
    }
}

fn feed_edit(state: &mut State, patch: &str) {
    let mut live = state.staged.is_none();
    if let Some(staged) = &mut state.staged {
        staged.apply_edit(patch);
    } else {
        state.ui.controller.apply_edit(patch);
    }
    if state.staged.is_some() && adopt_staged(state) {
        live = true;
    }
    if live {
        state.ui.sync_edits();
        resolve(state);
    }
}

/// Finish the current document at a clean transport end (raw EOF or
/// SSE `done`): the controller is marked finished, deferred host
/// queries resolve, and dirty drafts/caret survive via sync. If the
/// staged document never became usable, the prior UI is retained and
/// the end is reported as an error, never as accepted source. A
/// finished-but-incomplete adopted document sets `net_incomplete`.
pub(crate) fn finish_document(state: &mut State) {
    if let Some(mut staged) = state.staged.take() {
        staged.push_chunk("", true);
        if adoption_acceptable(&staged, true) {
            state.net_incomplete = staged.parse_incomplete();
            transplant_user_values(&state.ui.controller, &mut staged, &state.ui.edited_fields);
            state.ui.controller = staged;
            state.net_prior_retained = false;
        } else {
            state.net_incomplete = true;
            state.net_prior_retained = true;
            state.net_error = Some(
                "stream ended before a usable document arrived — previous UI retained".to_string(),
            );
            return;
        }
    } else {
        if !state.ui.controller.finished() {
            state.ui.controller.push_chunk("", true);
        }
        state.net_incomplete = state.ui.controller.parse_incomplete();
    }
    state.ui.sync_edits();
    resolve(state);
}

/// Adopt a complete final document (network `final` event or a model
/// re-send): subject to the adoption policy, user-edited values are
/// transplanted into it so typing/sliders/checkboxes survive.
pub(crate) fn apply_final(state: &mut State, t: &str) {
    let mut fresh = scene_controller(state.scene, state.ui.controller.policy().clone());
    fresh.set_source(t, true);
    state.staged = None;
    if adoption_acceptable(&fresh, true) {
        transplant_user_values(&state.ui.controller, &mut fresh, &state.ui.edited_fields);
        state.net_incomplete = fresh.parse_incomplete();
        state.ui.controller = fresh;
        state.net_prior_retained = false;
        state.ui.sync_edits();
        resolve(state);
    } else {
        state.net_incomplete = true;
        state.net_prior_retained = true;
        state.net_error =
            Some("final document was malformed or incomplete — previous UI retained".to_string());
    }
}

/// Drain transport events into the controller. Returns true when UI
/// state changed. Generation fencing lives in the handle: after a
/// restart/stop, stale events are dropped by generation mismatch.
pub(crate) fn pump_network(state: &mut State) -> bool {
    let Some(handle) = state.transport.as_mut() else {
        return false;
    };
    let events = handle.poll();
    if events.is_empty() {
        return false;
    }
    let mut changed = false;
    let mut terminal = false;
    let mut text_buf = String::new();
    for ev in events {
        match ev {
            TransportEvent::Text(t) => {
                text_buf.push_str(&t);
                changed = true;
            }
            TransportEvent::Edit(patch) => {
                if !text_buf.is_empty() {
                    feed_text(state, &text_buf);
                    text_buf.clear();
                }
                feed_edit(state, &patch);
                changed = true;
            }
            TransportEvent::Final(t) => {
                // A final document supersedes everything staged or
                // buffered — subject to the same adoption policy as
                // staged streams: usable tree, or clean intentional
                // empty. A malformed/incomplete final never replaces
                // the visible document; the prior UI is retained and
                // the rejection is reported. Accepted finals adopt
                // atomically, fully finished, with user values
                // transplanted before sync/queries.
                text_buf.clear();
                apply_final(state, &t);
                state.net_done = true;
                terminal = true;
                changed = true;
            }
            TransportEvent::Done => {
                if !text_buf.is_empty() {
                    feed_text(state, &text_buf);
                    text_buf.clear();
                }
                finish_document(state);
                state.net_done = true;
                terminal = true;
                changed = true;
            }
            TransportEvent::Failed(m) => {
                text_buf.clear();
                // Discard an unadopted staged document: the prior UI
                // (and typed drafts in it) stay exactly as they were.
                // An adopted partial doc stays visible and usable;
                // the error line reports the truncation honestly.
                let discarded = state.staged.take().is_some();
                state.net_prior_retained = discarded;
                if !discarded && !state.ui.controller.finished() {
                    state.net_incomplete = true;
                }
                state.net_error = Some(m);
                terminal = true;
                changed = true;
            }
        }
    }
    if !text_buf.is_empty() {
        feed_text(state, &text_buf);
    }
    if terminal {
        state.transport = None;
    }
    changed
}

pub(crate) fn net_row(state: &State, kit: &Kit, dark: bool) -> El {
    let active = state.transport.is_some();
    let (label, variant) = if active {
        ("Stop", ButtonVariant::Danger)
    } else {
        ("Connect", ButtonVariant::Neutral)
    };
    let btn = Button::new(label)
        .variant(variant)
        .control_size(ControlSize::Regular)
        .on_press(|s: &mut State, _tx: &mut Tx| {
            if s.transport.is_some() {
                stop_network(s);
            } else {
                connect(s);
            }
            s.mode = Mode::Network;
        })
        .build(kit)
        .key("net-toggle");
    let theme = tok::theme(dark);
    let input = text_input(&state.endpoint, type_::BODY)
        .key("endpoint-input")
        .label("Stream endpoint URL")
        .role("textbox")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .h(36.0)
        .py(9.)
        .px(10.0)
        .fill(theme.control_off)
        .color(theme.text)
        .on_edit(|s: &mut State| &mut s.endpoint);
    // Stacked for the inspector's narrow widths: a horizontal row
    // let the endpoint text run under the format label and button.
    col().key("net-row").w_full().gap(6.0).child(input).child(
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                text(state.net_format_label.clone())
                    .font(type_::LABEL)
                    .color(tok::theme(dark).text_secondary),
            )
            .child(el().grow(1.0))
            .child(btn),
    )
}
