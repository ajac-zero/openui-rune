# openui-rune

A reusable, Rune-native renderer for streaming [OpenUI Lang](https://github.com/thesysdev/openui),
plus a travel-planning workbench demo. AI answers with a native interface, not a wall of
text: model output streams in as OpenUI source, is parsed/evaluated by a pinned Rust
runtime, and is drawn as a real Rune element tree you can type into, tab through and
submit — while the stream is still arriving.

This is an independent Rust/Rune implementation for
[Burn the Chat](https://www.burnthechat.com). It is not affiliated with Thesys or
Anomaly. Third-party pins and licences: [THIRD_PARTY.md](THIRD_PARTY.md).

## What you see on first launch

- Left: the generated native UI (itinerary cards, a budget bar chart, a hotel
  comparison table, an editable preferences form).
- Right: the exact OpenUI source received so far, byte count included.
- One **Play / Replay** button, an unmistakable streaming status line
  (`● Streaming… 42% — try typing in the form now`), and after the stream a
  host-tool query answer followed by an incremental model-style edit.

The replay is deterministic and keyless: no model API, no network. The
`trip_data` query is answered by a fixed host tool in the demo.

## Prerequisites

- Rust (stable, edition 2024) — see `rust-toolchain` expectations in the
  pinned Rune rev: any recent stable works (developed with rustc 1.100).
- Linux windowed runs need the usual Rune runtime libraries
  (`libxkbcommon0`, `libwayland-client0`, mesa Vulkan for GPU windows) per
  Rune's own README. Headless `--snap` needs a Vulkan adapter; with no GPU
  present, any SwiftShader/lavapipe ICD works, e.g.:

  ```sh
  VK_ICD_FILENAMES=/path/to/vk_swiftshader_icd.json LD_LIBRARY_PATH=/path/to/swiftshader-dir \
    cargo run -p travel-workbench -- --scene complete --snap evidence/complete.png
  ```

  Without a Vulkan ICD, `--snap` exits with Rune's "no GPU adapter" error;
  `--tree` captures and all tests still work. Physical-GPU and macOS proof
  are not claimed from Linux software rendering.

## Run

```sh
cargo run -p travel-workbench            # windowed demo (auto-starts the replay)
cargo run -p travel-workbench -- --scene start     # intro + Play button only
cargo run -p travel-workbench -- --scene streaming # held mid-stream state
cargo run -p travel-workbench -- --scene complete  # finished stream + query data
cargo run -p travel-workbench -- --scene edited    # + incremental model edit
cargo run -p travel-workbench -- --theme light --scene complete --snap /tmp/shot.png
```

Headless evidence (SwiftShader Vulkan, Linux): `--snap` PNGs and `--tree`
JSON under `evidence/` in this repo were captured from the scenes above.

Keyless CLI replay of any OpenUI file through the same runtime/renderer tree:

```sh
cargo run -p travel-workbench --bin openui-replay -- my.oui --chunk 64 --edit edit.oui
```

## Test

```sh
cargo test            # conformance (59 program + 12 interaction, vendored upstream fixtures),
                      # streaming splits, controller edit/validation, headless Rune interaction
cargo fmt --check
cargo clippy --workspace --all-targets
```

Highlights: `any_split_equals_whole` cuts every fixture program at every
character; `headless_midstream_typing_survives_stream_and_edit` clicks the
name field with Rune's headless Runtime, types mid-stream, then finishes the
stream and applies a model edit, asserting draft text **and caret** survive;
`headless_validation_gate_select_and_modal` proves an invalid email blocks
Save, a valid submit records a payload and shows the success callout, and
Select/Modal interactions really change runtime state.

## Architecture

```
model chunks ─► openui-lang Stream ─► Runtime (state/forms/queries/actions)
                     │ effects: Fetch→host tool, Event→host (allowlist), Redraw
                     ▼ evaluated Element tree (retained last non-empty)
              openui-rune render.rs ─► keyed Rune El tree
                     ▲
        OpenUiState: TextEdit drafts per stable field key, tabs, accordion,
        select-open, field errors, submissions (never clobbered by commits)
```

- `crates/openui-rune` — reusable library: `Controller` (stream/runtime
  bridge, bounds, fetch/event policy), `OpenUiState` (retained drafts and
  the sync rule: user-edited drafts win verbatim; untouched fields follow
  runtime values via `replace_text`), `render` (82-component registry
  dispatch to native Rune widgets, canvas charts, table, forms wired to
  `Runtime::set_field`/`act`), `registry` (honest support classification).
- `crates/travel-workbench` — demo app (host chrome + replay clock + scenes)
  and the `openui-replay` CLI. The demo UI itself is 100% OpenUI Lang in
  `src/program.rs`; there is no hand-built parallel dashboard.
- Later real HTTP/SSE input just calls `Controller::push_chunk` from a
  network task; the renderer and edit policy do not change.

Security: model output is untrusted. The runtime is effect-based (no
eval/shell/network by itself); fetches only run through the host's tool
function, `@OpenUrl` is emitted only for allowlisted https hosts
(default: burnthechat.com), and source/chunk/event counts are bounded in
`Controller`.

## Support matrix

Denominator: the 82 names registered by upstream `openuiLibrary.tsx` at the
pinned rev (aliases resolved). "Native" = drawn natively in Rune with real
behavior for its props. Unknown names render an explicit diagnostic and are
never counted.

| Class | Count | Components |
|---|---|---|
| Native | 72 | Stack, Card, CardHeader, TextContent, Callout, TextCallout, CodeBlock, InlineHeader, Table, Col, BarChart, LineChart, AreaChart, HorizontalBarChart, Series, PieChart, RadialChart, SingleStackedBarChart, Slice, ScatterChart, ScatterSeries, Point, Form, FormControl, Label, Input, TextArea, Select, SelectItem, Slider, CheckBoxGroup, CheckBoxItem, RadioGroup, RadioItem, SwitchGroup, SwitchItem, Chips, ChipItem, OptionCards, OptionCard, Button, Buttons, IconButton, Tabs, TabItem, Accordion, AccordionItem, Steps, StepsItem, Carousel, Separator, TagBlock, Tag, EntityList, ListBlock, ListItem, Text, BoldText, IconText, MetricIndicatorInline, MetricIndicatorWithStrikethrough, SnippetCardBlock/Item, OverviewCardBlock/Item, ContextCardBlock/Item, CompositeCardBlock/Item, VisualCardBlock/Item, Modal |
| Partial | 10 | MarkDownRenderer (wrapped plain text; markdown syntax not parsed), EditableTable (editable text-cell grid; no per-type editors), RadarChart (rings + series polygons; no per-axis labels), DatePicker (text field, no calendar), Icon (kebab-name chip, no lucide glyphs), Image/ImageBlock/ImageGallery/ImageText/ImageTextLarge (labelled placeholders; remote images never fetched) |
| Diagnostic (fallback label) | 0 | — unknown components outside the catalog render an alert diagnostic and count as unsupported |

Interaction notes: Select is an inline expanding list (not a floating
popup); Slider steps with −/+ buttons over a proportional track; Modal
renders in-flow as a dialog panel whose ✕ writes the `$binding` false;
Tabs/Accordion keep retained state per stable key. Language/runtime
conformance is the pinned runtime's (59 program + 12 interaction fixture
cases, vendored and green here); that is separate from the 72/82 native
component count above, and neither is claimed as strict visual parity with
upstream React.

## Limitations / not yet

- No live model/HTTP input in this milestone (replay is labelled as such);
  prompt generation and `dataSources` are upstream runtime gaps.
- No remote images, no lucide glyph rendering, no markdown parsing.
- Linux software-Vulkan (SwiftShader) captures only; macOS/Windows/GPU
  windows not verified from this environment.
