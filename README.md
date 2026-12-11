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
character; `headless_midstream_typing_survives_stream_and_edit` (at a normal
1240x820 window, scrolling with real wheel events) types mid-stream, then
finishes the stream and applies a model edit, asserting the Runtime's
**presented focus key**, draft text and caret survive, typing continues with
no re-click, mid-text caret insertion works, and Tab routes to the next
field; `headless_validation_gate_select_and_modal` proves an invalid email
blocks Save, a valid submit records a payload and shows the success callout,
and Select/Modal (Escape and Close) really change runtime state.
`tests/native.rs` adds repeated-statement instance identity, reorder focus
retention, slider drag/keyboard, modal backdrop/trap, carousel paging, and
Reset-while-invalid regressions through the same headless Runtime.

## Architecture

```
model chunks ─► openui-lang Stream ─► Runtime (state/forms/queries/actions)
                     │ effects: Fetch→host tool, Event→host (allowlist), Redraw
                     ▼ evaluated Element tree (last good kept only for incomplete/malformed chunks)
              openui-rune render.rs ─► keyed Rune El tree
                     ▲
        OpenUiState: TextEdit drafts per stable field key, tabs, accordion,
        select-open, field errors, submissions (never clobbered by commits)
```

- `crates/openui-rune` — reusable library: `Controller` (stream/runtime
  bridge, bounds, fetch/event policy), `OpenUiState` (retained drafts and
  the sync rule: user-edited drafts win verbatim against model edits;
  untouched fields follow runtime values via `replace_text`; explicit
  user actions (`@Set`/`@Reset`) resync drafts after they run), `render`
  (82-component registry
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
pinned rev (aliases resolved). Classes are per component and audited in
`crates/openui-rune/src/registry.rs` (`INFO`), where a test checks every
listed supported prop against the pinned `library.json` schema and requires
Native components to support **all** of their schema props. "Native" means
an implemented handler with real Rune-native behavior for those props — it
is not a claim of strict visual parity with the upstream React components,
and no blanket coverage percentage is claimed. Unknown names render an
explicit diagnostic and count as unsupported.

| Class | Count | Components (supported props / gaps) |
|---|---|---|
| Native | 38 | Stack, Card (all layout props incl. align/justify/wrap), CardHeader, TextContent, Callout, TextCallout, CodeBlock, InlineHeader, BarChart (grouped/stacked, y ticks), LineChart, AreaChart (linear/smooth, y ticks), HorizontalBarChart (category labels, x ticks), SingleStackedBarChart, ScatterChart (x/y ticks), Form, FormControl, Label, Input (password masks), TextArea, Select (inline list; size), Slider (kit drag/keyboard/range), CheckBoxGroup, RadioGroup, Chips, OptionCards (disabled honoured), Button (size), Buttons, Tabs, Accordion, Steps, Separator (orientation), TagBlock, EntityList, Text, BoldText, MetricIndicatorInline, MetricIndicatorWithStrikethrough (trend), Modal (kit Dialog: backdrop, Escape, focus trap/restore) |
| Partial | 19 | MarkDownRenderer (kit-parsed; variant ignored, links inert), Table (Col.type formatting not applied), EditableTable (draft-only cells; no write-back), PieChart (appearance ignored), RadialChart (variant/appearance ignored), RadarChart (no axis labels), DatePicker (text field; no calendar), SwitchGroup (variant ignored), IconButton (icon name text, no glyphs; shape ignored), Carousel (real paging; variant presentation approximated), Tag (icon glyph missing), ListBlock (image variant: no pixels), ListItem (image prop unrendered), IconText (icon glyph missing), Snippet/Overview/Context/Composite/Visual CardBlocks (responsive/action ignored; item gaps assessed via blocks) |
| Diagnostic | 6 | Image, ImageBlock, ImageGallery, ImageText, ImageTextLarge, Icon — no pixels/glyphs are loaded; labelled diagnostic panels only, never counted as support |
| Via parent | 19 | Col (Table), Series, Slice, ScatterSeries, Point (charts), SelectItem (Select), CheckBoxItem, RadioItem, SwitchItem, ChipItem, OptionCard, TabItem, AccordionItem, StepsItem, SnippetCardItem, OverviewCardItem, ContextCardItem, CompositeCardItem, VisualCardItem — data-only children assessed through their parents; standalone use renders a diagnostic note |

Field identity: draft/caret/focus state is owned by the canonical scoped
instance key (`Controller::field_instances` — scope path + statement +
occurrence), never by a global tree-order ordinal, so reordering distinct
instances, inserting a new distinct field before an existing one, or
removing and reinserting a field keeps draft ownership. Truly
indistinguishable repeated references to one statement use their occurrence
ordinal (upstream supplies no per-item key); swapping two identical
references swaps their local editors — a documented limit. The runtime
value slot stays canonical per (form, name) plus the `$binding` variable
when bound: instances sharing a `$binding` share the value (user writes in
one instance converge in all of them, dirty or not) but never the caret,
and distinct bindings never exchange drafts. Validation gates only submitting
actions (plans containing `@ToAssistant`, or a bare in-form button);
auxiliary `@Set`/`@Reset` actions always run and record no submission.

Language/runtime conformance is the pinned runtime's (59 program + 12
interaction fixture cases, vendored and green here) and is separate from
the component classes above.

## Limitations / not yet

- No live model/HTTP input in this milestone (replay is labelled as such);
  prompt generation and `dataSources` are upstream runtime gaps.
- No remote images (image components are diagnostic panels), no lucide
  glyph rendering; markdown is parsed by the Rune kit widget with links
  inert.
- Linux software-Vulkan (SwiftShader) captures only; macOS/Windows/GPU
  windows not verified from this environment.
