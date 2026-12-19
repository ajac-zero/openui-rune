# openui-rune

A native Rust renderer for streaming [OpenUI Lang](https://github.com/thesysdev/openui) on [Rune](https://github.com/anomalyco/rune).

Every form control, chart, table, and layout element becomes interactive the moment its statement arrives. User edits live in host-owned drafts keyed by stable field identity, so streaming chunks and incremental model patches never clobber typing or focus.

[Live WASM Demo](https://ajac-zero.github.io/openui-rune/) | [Third-Party Notices](THIRD_PARTY.md)

![Side A, the native record-sleeve studio](assets/side-a.jpg)

## Highlights

- **Streaming Rust runtime**: Parses, evaluates, and renders partial OpenUI Lang programs incrementally in Rust with zero JS or WebView.
- **Full 82-component stock catalog**: 63 native Rune renderers plus 19 parent-handled child components, verified against the pinned `library.json` schema.
- **Focus-safe live editing**: `OpenUiState` keeps `rune::TextEdit` drafts separate from model values so mid-stream typing, carets, and selection survive incoming chunks and patches.
- **Extensible by design**: Register custom native Rune components per view, custom host functions (`register_function`), and custom actions without global state.
- **Safe by default**: `#![forbid(unsafe_code)]`, bounded source/chunk/event limits, host-allowlisted URLs and image fetching, off-thread raster/SVG decoding, and bounded HTTP/SSE transport.

## Quick start

`anomalyco/rune` is currently pre-release on git, so add `openui-rune` along with Rune's required `[patch.crates-io]` entries (see this repo's root [`Cargo.toml`](Cargo.toml)):

```toml
[dependencies]
openui-rune = { git = "https://github.com/ajac-zero/openui-rune" }
rune = { git = "https://github.com/anomalyco/rune", rev = "f87a4cbd047cde3236153e33b93d801495948cd1" }
rune-kit = { git = "https://github.com/anomalyco/rune", rev = "f87a4cbd047cde3236153e33b93d801495948cd1", default-features = false, features = ["markdown"] }
```

### Embed in a Rune view

```rust
use openui_rune::{OpenUiState, render::render_root_layered_with_width};

// 1. Feed streamed OpenUI Lang chunks as they arrive
state.ui.controller.push_chunk(chunk);
state.ui.sync_edits();

// 2. Render into a Rune element tree + overlay layer (modals, selects)
let (body, overlays) = render_root_layered_with_width(&state, width);
let root = rune_kit::root(body, overlays);
```

### Add a custom native component

Extend the stock `LIBRARY_JSON` schema with your component's positional props, build a `Controller::with_library(lib)`, and pass a leaf renderer to `render_with`:

```rust
use openui_rune::render::{Palette, render_with};

let (body, overlays) = render_with(
    &state,
    width,
    &palette,
    &|node, key| match node.name.as_str() {
        "RecordSleeve" => Some(render_sleeve(&state, node, key)),
        _ => None,
    },
);
```

Stock components keep precedence, and returning `None` falls back to the standard unknown-component diagnostic. See [`crates/travel-workbench/src/studio/mod.rs`](crates/travel-workbench/src/studio/mod.rs) for a complete example.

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
             openui-rune::render -> keyed Rune El tree
                     ^
       OpenUiState: retained TextEdit drafts, tabs, modals, field errors
```

- `crates/openui-rune`: Reusable renderer library (`Controller`, `OpenUiState`, `render`, `transport`, `assets`, `icons`, `prompt`, `validate`, `registry`).
- `crates/openui-lang`: Vendored MIT OpenUI Lang parser, streaming parser, evaluator, and runtime (see [THIRD_PARTY.md](THIRD_PARTY.md)).
- `crates/travel-workbench`: Native showcase app (Side A record studio, Incident Desk, Travel plan, Gallery), localhost HTTP/SSE `fixture_server`, and `openui-replay` CLI.

## Showcase app

Requires Rust **1.100.0** (pinned in `rust-toolchain.toml`):

```sh
rustup toolchain install 1.100.0 --profile minimal
cargo run --locked --release -p travel-workbench --bin travel-workbench
```

All scenes replay real OpenUI Lang locally with no API keys or server required. To test live HTTP/SSE streaming against the local fixture server:

```sh
cargo run -p travel-workbench --bin fixture_server -- --port 18765
cargo run -p travel-workbench --bin travel-workbench -- --url http://127.0.0.1:18765/studio/sse
```

| Key | Action |
|---|---|
| `0` to `5` | Switch scene: Side A, Triage, Refund, Vendor SLA, Travel, Gallery |
| `Space` / `->` | Pause or resume replay, or step one chunk (when no text field has focus) |
| `s` / `r` | Toggle source inspector / restart current scene |

To bundle a standalone macOS `.app` (ad-hoc signed): `scripts/package-macos.sh` writes `dist/OpenUIRune.app`.

## Gallery scene

Press `5` (or pass `--program gallery`) for a single-page tour of the stock component catalog, including allowlisted vs. blocked Markdown links, `EditableTable` with select writeback, every chart type, embedded PNG/SVG media, and Lucide icons.

<details>
<summary>Components exercised by the Gallery scene (generated)</summary>

<!-- gallery:generated:start -->
Components exercised by the gallery scene (generated from `gallery_program.rs`): Card, CardHeader, TextContent, MarkDownRenderer, Callout, TextCallout, Image, ImageBlock, ImageGallery, CodeBlock, InlineHeader, EditableTable, LineChart, AreaChart, RadarChart, HorizontalBarChart, Series, PieChart, RadialChart, SingleStackedBarChart, Slice, ScatterChart, ScatterSeries, Point, Form, Label, TextArea, DatePicker, RadioGroup, RadioItem, ChipItem, Chips, OptionCard, OptionCards, Button, Buttons, IconButton, Stack, Tabs, TabItem, Accordion, AccordionItem, Steps, StepsItem, Carousel, Separator, TagBlock, Tag, Icon, EntityList, ListBlock, ListItem, Text, BoldText, IconText, ImageText, ImageTextLarge, SnippetCardItem, SnippetCardBlock, OverviewCardItem, OverviewCardBlock, ContextCardItem, ContextCardBlock, CompositeCardItem, CompositeCardBlock, VisualCardItem, VisualCardBlock, Modal.
<!-- gallery:generated:end -->

</details>

## Component coverage

All 82 upstream `openuiLibrary.tsx` component names are audited in [`crates/openui-rune/src/registry.rs`](crates/openui-rune/src/registry.rs) (63 Native, 19 Via parent, 0 Partial, 0 Diagnostic). Regenerate the matrix with `cargo run -q -p openui-rune --bin coverage -- --readme README.md`.

<details>
<summary>Full 82-component support matrix (generated)</summary>

<!-- coverage:generated:start -->
| Class | Count | Components |
|---|---|---|
| Native | 63 | Card(T/A/G/C/R/S), CardHeader(T/G), TextContent(T/A/G/C/R/S), MarkDownRenderer(G), Callout(T/A/G/C/R), TextCallout(G), Image(G), ImageBlock(G), ImageGallery(T/G), CodeBlock(G), InlineHeader(G), Table(T/A), EditableTable(G/C), BarChart(T/A), LineChart(G), AreaChart(G), RadarChart(G), HorizontalBarChart(G), PieChart(G), RadialChart(G), SingleStackedBarChart(G), ScatterChart(G), Form(T/A/G/C), FormControl(T/A/C/R/S), Label(G), Input(T/A/C/S), TextArea(G), Select(T/A/C/R), DatePicker(G), Slider(T/A/S), CheckBoxGroup(T/C), RadioGroup(G), SwitchGroup(T/R), Chips(G), OptionCards(G), Button(T/A/G/C/R/S), Buttons(T/A/G/C/R/S), IconButton(G), Stack(T/A/G/C/R/S), Tabs(A/G/C), Accordion(G/C), Steps(G), Carousel(G), Separator(G), TagBlock(G), Tag(G/C), Icon(G/C), EntityList(G), ListBlock(G), ListItem(G), Text(G), BoldText(G), IconText(G), ImageText(G), ImageTextLarge(G), MetricIndicatorInline(A), MetricIndicatorWithStrikethrough(A), SnippetCardBlock(G), OverviewCardBlock(G), ContextCardBlock(G), CompositeCardBlock(G), VisualCardBlock(G), Modal(T/G) |
| Partial | 0 | — none |
| Diagnostic | 0 | — none |
| Via parent | 19 | Col(T/A), Series(T/A/G), Slice(G), ScatterSeries(G), Point(G), SelectItem(T/A/C/R), CheckBoxItem(T/C), RadioItem(G), SwitchItem(T/R), ChipItem(G), OptionCard(G), TabItem(A/G/C), AccordionItem(G/C), StepsItem(G), SnippetCardItem(G), OverviewCardItem(G), ContextCardItem(G), CompositeCardItem(G), VisualCardItem(G) |

Scene suffixes (generated from demo sources): (S) Side A, (A) Analyst, (R) Refund, (C) Contract, (G) Gallery, (T) Travel. No suffix means no example uses this component. Host extensions are not counted in the stock catalog.

Partial gaps (verbatim from `registry.rs` notes):
<!-- coverage:generated:end -->

</details>

## Testing

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps -p openui-rune
```

## License

MIT. Independent Rust/Rune implementation for [Burn the Chat](https://www.burnthechat.com), not affiliated with Thesys or Anomaly. See [THIRD_PARTY.md](THIRD_PARTY.md) for upstream pins and licenses.
