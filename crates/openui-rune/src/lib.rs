//! `openui-rune`: a reusable Rune-native renderer for streaming OpenUI Lang.
//!
//! Pipeline: [`Controller`] owns the pinned `openui-lang` runtime
//! ([`openui_lang::Stream`] -> [`openui_lang::runtime::Runtime`]);
//! [`render::render`] (and [`render::render_with`]) turns the evaluated
//! element tree into a keyed Rune [`rune::El`] tree plus overlay layer. Host
//! state is kept separate from model/runtime values: user text edits live in
//! retained [`rune::TextEdit`] drafts keyed by stable field keys, so a
//! streaming commit never clobbers typing or focus (see
//! [`OpenUiState::sync_edits`]).

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![deny(missing_debug_implementations)]
#![deny(unreachable_pub)]

pub mod assets;
pub mod datasources;
pub mod icons;
pub mod prompt;
pub mod registry;
pub mod render;
pub mod transport;
pub mod validate;

mod controller;
mod fields;
mod policy;
mod state;

pub use controller::{
    Controller, FetchOutcome, HostEvent, LIBRARY_JSON, MAX_CHUNKS, MAX_EVENTS, MAX_PENDING_FETCHES,
    MAX_SOURCE_BYTES,
};
pub use fields::FieldInstance;
pub use policy::Policy;
pub use state::{HostState, OpenUiState};

pub(crate) use fields::{parse_rows_value, value_display};
pub(crate) use state::{date_picker_state_for_value, is_valid_iso_date};
