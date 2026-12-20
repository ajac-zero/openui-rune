<div align="center">

# openui-rune

**Native Rust + GPU-accelerated renderer for streaming [OpenUI Lang](https://github.com/thesysdev/openui) on [Rune](https://github.com/anomalyco/rune).**

[![CI](https://github.com/ajac-zero/openui-rune/actions/workflows/ci.yml/badge.svg)](https://github.com/ajac-zero/openui-rune/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/ajac-zero/openui-rune)](https://github.com/ajac-zero/openui-rune/releases/latest)
[![Live Demo](https://img.shields.io/badge/demo-WebAssembly-654ff0)](https://ajac-zero.github.io/openui-rune/)
[![OpenUI Catalog](https://img.shields.io/badge/OpenUI_catalog-82%2F82-2ea44f)](crates/openui-rune/src/registry.rs)
[![unsafe forbidden](https://img.shields.io/badge/unsafe-forbidden-success.svg)](https://github.com/rust-secure-code/safety-dance/)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

[**Live WASM Demo**](https://ajac-zero.github.io/openui-rune/) · [**Releases**](https://github.com/ajac-zero/openui-rune/releases/latest) · [**Quick Start**](#quick-start) · [**Architecture**](#architecture) · [**Third-Party Notices**](THIRD_PARTY.md)

</div>

<p align="center">
  <img src="assets/side-a.jpg" alt="Side A, the native record-sleeve studio rendered in openui-rune" width="100%">
  <br>
  <em>Side A: a native record-sleeve studio rendered live from streamed OpenUI Lang with zero JS or WebView.</em>
</p>

## Why `openui-rune`?

Most generative UI runtimes ship a React bundle inside a WebView and re-mount component trees as tokens arrive. `openui-rune` parses, evaluates, and renders streaming OpenUI Lang directly into native GPU-accelerated [Rune](https://github.com/anomalyco/rune) elements in pure Rust.

Every form control, chart, table, and layout element becomes interactive the moment its statement lands. User edits live in host-owned `rune::TextEdit` drafts keyed by stable field identity, so incoming chunks and incremental model patches never clobber typing, carets, or focus.

| Capability | What you get |
|---|---|
| **Streaming-first runtime** | Incremental Rust parser and evaluator. Interactive before the stream finishes. |
| **Complete 82/82 catalog** | 63 native Rune renderers + 19 parent-handled child components, verified against `library.json`. |
| **Focus-safe live editing** | `OpenUiState` isolates user drafts from model state so mid-stream typing survives patches. |
| **Native + WebAssembly** | One Rust codebase runs natively on macOS, Linux, and Windows, and compiles to WebGL2 WASM. |
| **Extensible per view** | Register custom native Rune components, host functions (`register_function`), and deferred tools. |
| **Safe by default** | `#![forbid(unsafe_code)]`, bounded HTTP/SSE transport, host-allowlisted URLs, off-thread image/SVG decoding. |

## Quick start

### 1. Add dependencies

`openui-rune` is reserved on [crates.io](https://crates.io/crates/openui-rune) and will publish full releases there once `anomalyco/rune` ships on crates.io. Until then, depend on the git repository alongside the pinned Rune rev (and the five `[patch.crates-io]` entries Cargo requires from Rune's workspace):

```toml
[dependencies]
openui-rune = { git = "https://github.com/ajac-zero/openui-rune" }
rune = { git = "https://github.com/anomalyco/rune", rev = "f87a4cbd047cde3236153e33b93d801495948cd1" }
rune-kit = { git = "https://github.com/anomalyco/rune", rev = "f87a4cbd047cde3236153e33b93d801495948cd1", default-features = false, features = ["markdown"] }
```

<details>
<summary>Required <code>[patch.crates-io]</code> block (copy into your workspace root <code>Cargo.toml</code>)</summary>

```toml
[patch.crates-io]
wgpu = { git = "https://github.com/anomalyco/rune", rev = "f87a4cbd047cde3236153e33b93d801495948cd1" }
wgpu-hal = { git = "https://github.com/anomalyco/rune", rev = "f87a4cbd047cde3236153e33b93d801495948cd1" }
naga = { git = "https://github.com/anomalyco/rune", rev = "f87a4cbd047cde3236153e33b93d801495948cd1" }
winit = { git = "https://github.com/anomalyco/rune", rev = "f87a4cbd047cde3236153e33b93d801495948cd1" }
parley_engine = { git = "https://github.com/anomalyco/rune", rev = "f87a4cbd047cde3236153e33b93d801495948cd1" }
```

</details>

### 2. Stream and render in a Rune view

Embed `OpenUiState` in your app state, implement `HostState`, feed OpenUI Lang chunks as they arrive, and render directly into your Rune element tree:

```rust
use openui_rune::{HostState, OpenUiState, render::render};

struct App {
    ui: OpenUiState,
}

impl HostState for App {
    fn openui(&mut self) -> &mut OpenUiState { &mut self.ui }
    fn openui_ref(&self) -> &OpenUiState { &self.ui }
}

// Feed streamed OpenUI Lang chunks as they arrive from an LLM or SSE endpoint
app.ui.controller.push_chunk(chunk, is_last);
app.ui.sync_edits();

// Render into a keyed Rune element tree + overlay layer (modals, selects)
let (body, overlays) = render(&app, dark, width);
let root = rune_kit::root(body, overlays);
```

### 3. Add a custom native component

Extend the stock `LIBRARY_JSON` schema with your component's positional props, build a `Controller::with_library(lib)`, and pass a leaf renderer to `render_with`:

```rust
use openui_rune::render::{Palette, render_with};

let (body, overlays) = render_with(
    &app,
    width,
    &palette,
    &|node, key| match node.name.as_str() {
        "RecordSleeve" => Some(render_sleeve(&app, node, key)),
        _ => None,
    },
);
```

Stock components keep precedence, and returning `None` falls back to the standard unknown-component diagnostic. See [`crates/travel-workbench/src/studio/mod.rs`](crates/travel-workbench/src/studio/mod.rs) for a complete end-to-end example.

### 4. Generate a system prompt for your model

`openui_rune::prompt::generate_system_prompt` emits a schema-accurate OpenUI Lang system prompt directly from your active `Library` (including any custom components and host tools):

```rust
use openui_rune::prompt::{PromptOptions, generate_system_prompt};

let system_prompt = generate_system_prompt(app.ui.controller.library(), &PromptOptions::default());
```

### Host tools, transport, and safety

- **Deferred tools (spec §6.2 to §6.4)**: `Controller::resolve_pending` and generation-fenced `Controller::complete_fetch` handle async queries and mutations without blocking the UI thread.
- **Custom functions (spec §3.6)**: `Controller::register_function` binds synchronous host functions with schema validation.
- **Problem reporting (spec §8.3)**: `Controller::reportable_problems` filters transient mid-stream forward references, and `take_problem_report` emits only on change.
- **HTTP/SSE streaming**: `openui_rune::transport::start_stream` runs bounded raw or SSE streams on a worker thread with incremental UTF-8 decoding and generation fencing.
- **Media and URL policy**: `Policy` enforces allowlisted HTTPS hosts for `@OpenUrl`, Markdown links (reported to the host, never auto-opened), and off-thread image/SVG decoding.

## Architecture

```text
model chunks -> openui-lang Stream -> Runtime (state, forms, queries, actions)
                     | effects: Fetch -> host tools, Event -> host allowlist
                     v evaluated Element tree
             openui-rune::render -> keyed Rune El tree + overlays
                     ^
       OpenUiState: retained TextEdit drafts, tabs, modals, field errors
```

| Crate | Purpose |
|---|---|
| [`crates/openui-rune`](crates/openui-rune) | Reusable renderer library (`Controller`, `OpenUiState`, `render`, `transport`, `assets`, `icons`, `prompt`, `validate`, `registry`). |
| [`crates/openui-lang`](crates/openui-lang) | Vendored MIT OpenUI Lang parser, streaming parser, evaluator, and runtime (see [THIRD_PARTY.md](THIRD_PARTY.md)). |
| [`crates/travel-workbench`](crates/travel-workbench) | Native & WebAssembly demo app, localhost HTTP/SSE `fixture_server`, and `openui-replay` CLI. |

## Development & testing

Requires Rust **1.100.0** (pinned in `rust-toolchain.toml`):

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace
```

## License

MIT. Independent Rust/Rune implementation for [Burn the Chat](https://www.burnthechat.com), not affiliated with Thesys or Anomaly. See [THIRD_PARTY.md](THIRD_PARTY.md) for upstream pins and licenses.
