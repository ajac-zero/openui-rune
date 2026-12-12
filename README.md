# openui-rune

A reusable, Rune-native renderer for streaming [OpenUI Lang](https://github.com/thesysdev/openui),
plus three bundled demo scenes (a Kyoto travel plan, a production
ops dashboard and a component gallery) streamed through the same paths. AI answers with a native interface, not a wall of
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
- A **Travel plan / Ops dashboard / Gallery** toggle (or keys `1` / `2` / `3`):
  the second scene is a service-health dashboard — metric indicators,
  latency/error charts in tabs, a typed incidents table, an editable
  service fleet and an alert-preferences form; the third is a component
  gallery (see [Gallery scene](#gallery-scene)) — both streamed through
  the identical replay/SSE machinery. `r` restarts the current scene;
  `Space`/`→` pause/step.

The replay is deterministic and keyless: no model API, no network. The
`trip_data` query is answered by a fixed host tool in the demo (the ops
scene's `ops_metrics` query likewise). First launch always opens on the
travel replay, hands-off, with no docs needed. A header
endpoint field plus **Connect / Stop** switches the same window to real
HTTP streaming (see below); the status line always says which mode is
live — deterministic replay is never dressed up as a live model.

## Run it in 30 seconds (macOS)

With Rust 1.100.0 available (see Prerequisites; the repo pin selects
it automatically inside this directory):

```sh
cargo run -p travel-workbench --bin travel-workbench
```

That opens a window on the travel-plan replay, hands-off and
keyless: no API keys, no network, nothing to configure. Or build
the app bundle the way the playtest does:
`scripts/package-macos.sh` writes `dist/TravelWorkbench.app`
(ad-hoc signed, not notarized — first launch is right-click → Open).

## Scenes and keyboard

- **Travel plan / Ops dashboard / Gallery** header buttons (the live
  scene carries a ✓) or keys **1** / **2** / **3** switch scene and
  restart its replay; **r** restarts the current scene.
- **Space** pauses/resumes the replay and **→** steps one chunk
  while it streams — except when a text field has focus, where
  Space types a space and `1`/`2`/`3`/`r` type too.

## Gallery scene

The third scene (**Gallery** button, key `3`, or
`--program gallery`) is a deterministic, keyless component tour
streamed through the same replay/SSE paths as travel and ops
(fixture routes `/gallery/raw` and `/gallery/sse`, with the same
incremental-edit ending). It groups, in titled scrollable sections:

- **Markdown links**: an allowlisted `burnthechat.com` link and a
  blocked `example.com` link. Clicking either records a host event
  in the footer (allowed hosts are reported, never auto-opened;
  non-allowlisted hosts are reported as blocked) — the renderer
  itself never opens a URL.
- **Editable table + list**: an `EditableTable` with a `select`
  column whose choice writes back to state (Save shows the validated
  payload, tiers included, in the footer), beside a `ListItem` with
  an unlabeled whole-item action that reveals a callout.
- **Charts**: a `RadarChart` with vertex labels, a plain `PieChart`
  and a donut `PieChart`, plus area, horizontal-bar, scatter, radial
  and single-stacked charts one tab at a time.
- **Media**: an embedded PNG (`Image`, `ImageText`) and an embedded
  SVG (`ImageBlock`) as `data:` URIs, so they render with no server
  running, plus Lucide `Icon` glyphs and one small deliberate
  failed-image demo. Only the `/gallery/sse` fixture variant swaps
  the embedded URIs for loopback URLs (`/img.png`, `/vec.svg`).
- **The rest of the registry in one page**: radio group, chips,
  option cards, text area, icon button, tabs, accordion, carousel,
  steps, modal, tags, callout variants, code block, headings, text
  components, separator and card blocks.

<!-- gallery:generated:start -->
Components exercised by the gallery scene (generated from `gallery_program.rs`): Card, CardHeader, TextContent, MarkDownRenderer, Callout, TextCallout, Image, ImageBlock, CodeBlock, InlineHeader, EditableTable, AreaChart, RadarChart, HorizontalBarChart, Series, PieChart, RadialChart, SingleStackedBarChart, ScatterChart, ScatterSeries, Point, Form, Label, TextArea, RadioGroup, RadioItem, ChipItem, Chips, OptionCard, OptionCards, Button, Buttons, IconButton, Stack, Tabs, TabItem, Accordion, AccordionItem, Steps, StepsItem, Carousel, Separator, TagBlock, Tag, Icon, ListBlock, ListItem, Text, BoldText, IconText, ImageText, SnippetCardItem, SnippetCardBlock, ContextCardItem, ContextCardBlock, Modal.
<!-- gallery:generated:end -->

## Prerequisites

- Rust **1.100.0, pinned** in `rust-toolchain.toml` at the repo root.
  Locked dependencies demand newer rustc than older stables provide
  (e.g. `parlance 0.1.2` via parley requires rustc 1.96), and this
  workspace is developed/gate-tested on 1.100.x. Install the exact
  project toolchain once (minimal profile; this never changes your
  rustup default):
  ```sh
  rustup toolchain install 1.100.0 --profile minimal
  ```
  With the pin in place, `cargo`/`rustc` inside the repo select
  1.100.0 automatically (rustup installs it minimal-profile on first
  use if missing — deliberate project-pin behavior). The read-only
  `scripts/preflight-macos.sh` probes with `RUSTUP_AUTO_INSTALL=0` so
  checking never downloads anything, and rejects older actives (such
  as a 1.86/1.95 default) by name.
- Linux windowed runs need the usual Rune runtime libraries
  (`libxkbcommon0`, `libwayland-client0`, mesa Vulkan for GPU windows) per
  Rune's own README. Headless `--snap` needs a Vulkan adapter; with no GPU
  present, any SwiftShader/lavapipe ICD works, e.g.:

  ```sh
  VK_ICD_FILENAMES=/path/to/vk_swiftshader_icd.json LD_LIBRARY_PATH=/path/to/swiftshader-dir \
    cargo run -p travel-workbench --bin travel-workbench -- --scene complete --snap evidence/complete.png
  ```

  Without a Vulkan ICD, `--snap`/`--tree` exit with Rune's "no GPU
  adapter" error (the headless Runtime tests still run and assert
  rendered bounds/labels without any GPU). Physical-GPU and macOS proof
  are not claimed from Linux software rendering.

## Run

```sh
cargo run -p travel-workbench --bin travel-workbench          # windowed demo (auto-starts the travel replay)
cargo run -p travel-workbench --bin travel-workbench -- --program ops        # ops dashboard scene instead
cargo run -p travel-workbench --bin travel-workbench -- --program gallery    # component gallery scene instead
cargo run -p travel-workbench --bin travel-workbench -- --scene start     # intro + Play button only
cargo run -p travel-workbench --bin travel-workbench -- --scene streaming # held mid-stream state
cargo run -p travel-workbench --bin travel-workbench -- --scene complete  # finished stream + query data
cargo run -p travel-workbench --bin travel-workbench -- --scene edited    # + incremental model edit
cargo run -p travel-workbench --bin travel-workbench -- --scene ops-edited --snap /tmp/ops.png  # ops, after its model edit
cargo run -p travel-workbench --bin travel-workbench -- --theme light --scene complete --snap /tmp/shot.png
```

Capture-only scenes for the ops program: `ops-streaming`, `ops-complete`,
`ops-edited`; for the gallery program: `gallery-streaming`,
`gallery-complete`, `gallery-edited`. In the window, narrow (<900px) windows stack the source
pane below the generated UI instead of beside it (headless bounds test
at 1240px vs 700px).

Headless evidence (SwiftShader Vulkan, Linux): `--snap` PNGs and `--tree`
JSON under `evidence/` in this repo were captured from the scenes above.

Keyless CLI replay of any OpenUI file through the same runtime/renderer tree:

```sh
cargo run -p travel-workbench --bin openui-replay -- my.oui --chunk 64 --edit edit.oui
```

## Real HTTP/SSE streaming (localhost fixture, no model)

Two commands: start the keyless fixture server (serves the demo program
in delayed raw/SSE chunks, an edit, and a PNG photo), then connect the
windowed demo to it.

```sh
cargo run -p travel-workbench --bin fixture_server -- --port 18765
cargo run -p travel-workbench --bin travel-workbench -- --url http://127.0.0.1:18765/sse
cargo run -p travel-workbench --bin travel-workbench -- --program ops --url http://127.0.0.1:18765/ops/sse
```

`--url` (or `OPENUI_STREAM_URL`, or typing in the header field and
pressing Connect) selects the endpoint; model output never chooses URLs.
Routes: `/raw` chunked UTF-8, `/sse` JSON-envelope deltas + heartbeat +
edit + done, `/ops/raw` and `/ops/sse` (the ops program, same shapes),
`/gallery/raw` and `/gallery/sse` (the gallery program, same shapes),
`/vec.svg` (inline SVG shapes),
`/sse-lines` named events with CRLF/multi-line data,
`/img.png`, `/img-redirect`, `/fail` (HTTP 500), `/drop` (SSE EOF with
no `done`). This is **real transport of synthetic source, not a live
model**; the UI labels it "network" honestly.

Wire format (host-configured, GET only):

- **raw**: the response body is the OpenUI source as UTF-8, streamed;
  clean EOF ends the document.
- **SSE**: `text/event-stream`. Events: `delta` (default `data:` lines
  carry source text; a `{"type":"delta","text":…}` JSON envelope is also
  accepted), `final` (complete replacement document), `edit`
  (incremental patch), `done` (explicit end), `error` (server message).
  Comments/heartbeats are ignored. EOF without `done`/`final` is a
  failure, never silent completion.

Transport rules: worker thread for network/UTF-8/SSE framing (parsing
runs on the UI thread, coalesced to one push per poll batch),
incremental UTF-8 across byte boundaries, bounded 4 MiB / 64-event
buffering, manual redirects (max 3, `Url::join` resolution, https
downgrades and credential-bearing URLs refused, auth dropped
cross-origin), optional `OPENUI_STREAM_AUTH` bearer from the local
environment only (never shown; error strings carry status/origin only,
never URLs or dependency error text), generation fencing so a
cancelled/restarted stream can never mutate the current document, and
no automatic replay of requests. New documents stage invisibly and
adopt atomically at their first usable tree, so a failed connect
leaves the previous UI (and typed drafts) fully usable with the error
shown; clean EOF/`done` finishes the controller and resolves deferred
queries. Destinations are name-validated per hop — no DNS-pinning or
rebinding guarantee is claimed for allowlisted hosts.

## Test

```sh
cargo test            # conformance (59 vendored upstream fixture cases; the test counts and asserts them),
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
Reset-while-invalid regressions through the same headless Runtime, plus
canonical-walk parity for fields inside Carousel/Tabs/Modal/Accordion/
Table cells, Lucide glyph rendering with unknown-icon diagnostics,
loopback image loading (pixels/redirect/blocked/404/SVG-decoded),
DatePicker single+range selection with dirty/pristine model-edit
policy, EditableTable runtime write-back into submissions (including
ISO-date column validation and select-column dropdown writeback),
Markdown-link clicks through the host URL allowlist (never
auto-opened), ListItem actions without a label, RadarChart vertex
labels and PieChart appearance tokens, typed Table formatting, card-block press
actions, and a windowed-path network test (typing during `/raw`
transport on the real Runtime, cancel fencing, `/fail` keeps prior UI).
Demo-level tests add all three scenes' hands-off replays, the ops and
gallery programs over SSE, mid-stream `1`/`2`/`3`/`r` scene shortcuts
(with the focused-field typing guard), gallery link/table/list
interactions, generated README-claim checks, and the narrow-window
stacked layout.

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
  and the `openui-replay` CLI. All three demo scenes are 100% OpenUI Lang
  (`src/program.rs` travel, `src/ops_program.rs` ops,
  `src/gallery_program.rs` gallery) streamed through the same
  replay/SSE paths; there is no hand-built parallel dashboard.
- `transport` — host-configured HTTP streaming (`StreamConfig`,
  worker thread, bounded channels, generation fencing); hosts pump it
  and feed `Controller::{push_chunk,set_source,apply_edit}`.
- `assets` — host-policy image fetching/decoding on a bounded worker
  pool with a URL cache; the renderer reads `Controller::asset_view`.
- `icons` — pinned Lucide catalog (normalized lookup, restricted-SVG
  admission, cached `OwnedIcon` identity).

Security: model output is untrusted. The runtime is effect-based (no
eval/shell/network by itself); fetches only run through the host's tool
function, `@OpenUrl` and clicked Markdown links are emitted only for
allowlisted https hosts (default: burnthechat.com) and are never
opened by this crate, image URLs fetch only under the host image
policy above, and source/chunk/event/image counts are bounded in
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

The table and gap list below are **generated from `registry.rs`** — run
`cargo run -q -p openui-rune --bin coverage -- --readme README.md` after any
classification change; a registry test fails when the block is stale.

<!-- coverage:generated:start -->
| Class | Count | Components |
|---|---|---|
| Native | 63 | Card(T/O/G), CardHeader(T/O/G), TextContent(T/O/G), MarkDownRenderer(G), Callout(T/O/G), TextCallout(G), Image(G), ImageBlock(G), ImageGallery, CodeBlock(G), InlineHeader(G), Table(T/O), EditableTable(O/G), BarChart(T/O), LineChart(O), AreaChart(G), RadarChart(G), HorizontalBarChart(G), PieChart(G), RadialChart(G), SingleStackedBarChart(G), ScatterChart(G), Form(T/O/G), FormControl(T/O), Label(G), Input(T/O), TextArea(G), Select(T/O), DatePicker(O), Slider(T/O), CheckBoxGroup(T/O), RadioGroup(G), SwitchGroup(T/O), Chips(G), OptionCards(G), Button(T/O/G), Buttons(T/O/G), IconButton(G), Stack(T/O/G), Tabs(O/G), Accordion(O/G), Steps(G), Carousel(G), Separator(G), TagBlock(O/G), Tag(O/G), Icon(O/G), EntityList, ListBlock(G), ListItem(G), Text(G), BoldText(G), IconText(O/G), ImageText(G), ImageTextLarge, MetricIndicatorInline(O), MetricIndicatorWithStrikethrough(O), SnippetCardBlock(G), OverviewCardBlock, ContextCardBlock(G), CompositeCardBlock, VisualCardBlock, Modal(T/G) |
| Partial | 0 | — none |
| Diagnostic | 0 | — none |
| Via parent | 19 | Col(T/O), Series(T/O/G), Slice, ScatterSeries(G), Point(G), SelectItem(T/O), CheckBoxItem(T/O), RadioItem(G), SwitchItem(T/O), ChipItem(G), OptionCard(G), TabItem(O/G), AccordionItem(O/G), StepsItem(G), SnippetCardItem(G), OverviewCardItem, ContextCardItem(G), CompositeCardItem, VisualCardItem |

Scene suffixes (generated by scanning the demo program sources): (T) travel scene, (O) ops scene, (G) gallery scene. No suffix means the component appears in no demo scene.

Partial gaps (verbatim from `registry.rs` notes):
<!-- coverage:generated:end -->

Synthesized containers (Carousel pages, Tabs panes, Modal layer, Table
element cells, card-item slots) key their children with the same
canonical walk `Controller::field_instances` uses, so inputs nested in
them keep one draft identity through paging, tab switches, modal
open/close and model edits (covered by native tests).

Images and icons: image components load real raster pixels (PNG/JPEG/
GIF/WebP/BMP) off-thread under host policy — `Policy::image_hosts`
(https, exact hosts) or loopback http only when the host opts in
(`allow_loopback_images`, as the demo does for its fixture). Embedded
`data:` image URIs (fixed mediatype list, base64 only) fetch nothing
and decode under the same caps, so bundled/demo media works offline.
No
credentials are ever sent, `file://` and credential-bearing or
malformed URLs are refused (fail closed), redirects are re-validated
with `Url::join` and https downgrades refused, and downloads/decodes
are capped (4 MiB, 8192px, 1024px thumbnail; decoded cache capped at
16 entries / 32 MiB with tombstone eviction, at most 32 referenced
URLs per document, queued stale-generation jobs dropped before
fetching). Destination checks are name-based per hop — no
DNS-rebinding safety is claimed. SVG sources are rasterized with
resvg/usvg under the same caps (shapes, gradients and embedded raster
render; SVG `<text>` elements do not — no font stack is loaded, the
same feature set Rune's own image crate uses). Icons are pinned Lucide glyphs (lucide-static
0.469.0, ISC) rendered natively; unknown names show a diagnostic.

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

Language/runtime conformance is the pinned runtime's (59 vendored
fixture cases, counted and asserted in `tests/conformance.rs` and
green here) and is separate from the component classes above.

## macOS playtest packaging (prepared, not yet run on a Mac)

These scripts were prepared and fixture-tested on Linux (including the
toolchain version gate in `scripts/preflight-test.sh`); the actual
macOS build and windowed playtest run on the Mac itself. Linux work
here makes no macOS binary claim. `xcrun metal` is not required for
the app build — Rune embeds committed `.metallib` files (its build
script only warns when they are stale); the offline Metal compiler
is only needed to regenerate Rune shader libraries.

```sh
scripts/preflight-macos.sh    # read-only prerequisite report (pinned-toolchain gate included)
scripts/package-macos.sh      # builds (locked), bundles .app, ad-hoc signs
```

`package-macos.sh` refuses to run off macOS, targets the host arch by
default (`--arch arm64|x86_64`), stages `dist/TravelWorkbench.app`
with the offline demo program, notices and fixture photo, and mirrors
the Info.plist shape Rune's own `scripts/mac-app` writes
(LSMinimumSystemVersion 13.0). The bundle is ad-hoc signed, **not**
notarized (no credentials, no paid services): first launch needs
right-click → Open or `xattr -dr com.apple.quarantine`. Actual
macOS windowed/GPU acceptance remains pending real Mac execution.

## Limitations / not yet

- No live model endpoint is bundled (any host-configured OpenAI-style
  SSE endpoint that speaks the documented envelope can be used via
  `--url`); prompt generation and `dataSources` are upstream runtime gaps.
- No component is classified Partial in the generated matrix above.
  Two honest caveats sit behind that: EditableTable `select` options
  and PieChart `appearance` values are not defined by the pinned
  schema (no options shape / no enum), so both are read liberally
  from documented shapes and tokens — see their registry notes; and
  Markdown links never auto-open (a click is recorded for the host
  through the URL allowlist). SVG `<text>` does not render (see above).
- Linux software-Vulkan (SwiftShader) captures only; macOS/Windows/GPU
  windows not verified from this environment.

### Wake-ups, hands-off streaming, and pause/step

Rune runs the app's `poll` hook only on frames, and an idle window
produces no frames, so every timer- or thread-driven state change must
ask the shell for a wake. The demo does this with `Tx::wake_after` from
`poll` (replay timer, live network transport at a 30 ms cadence, image
fetches in flight); when nothing is pending it asks for nothing and the
process sleeps. Before this was added, a packaged macOS build showed 0%
and then advanced only when OS events arrived (reported on an M1 Mac).
Regression tests drive a headless `Runtime` **only by its own
`next_wake()` deadlines, with no input events**:
`replay_completes_hands_off_without_any_input`,
`replay_progress_is_incremental_hands_off`,
`network_stream_completes_hands_off` and
`sse_reconnect_after_drop_and_garbled_stream_complete_hands_off`
(without the `wake_after` call all of them fail). Not proven: behaviour of
the real macOS event loop itself; the headless runtime models the wake
contract, it is not the Cocoa loop.

The same tests pin the other side of the contract — steady-state CPU:
at rest (`Done`/`Idle`/paused, nothing loading) `poll` schedules **no**
wake, every scheduled delay is floored at 30 ms (never zero), and a
paused stream does not poll for images either
(`next_poll_in_is_none_at_rest_and_floored_while_streaming`,
`done_and_idle_steady_states_schedule_no_wake`). A release build once
spun a core with the screen locked; pinned Rune paces covered windows
internally (timer floor, stall bound, occluded backoff), and with no
app wake pending at steady state the loop has nothing to turn on —
locked-vs-unlocked CPU on a real Mac is still the deciding check.

While the replay streams, **Space** pauses/resumes it, **→** steps one
chunk, **`1`/`2`/`3`** switch scene (travel/ops/gallery) and **`r`** restarts the
current replay (also header buttons) — only for keys the focused control
does not handle: typing Space into a text field still types a space
(`space_types_in_focused_field_and_only_pauses_when_unfocused`).
Stepping onto the final chunk hands over to the timed model edit. The
half-built native form stays fully usable while paused
(`space_pauses_steps_and_resumes_stream_midstream`).
`midstream_form_state_survives_stream_edit_and_resend` toggles a
checkbox, moves the slider and types while the stream is still arriving,
then checks values and focus survive stream end, the model edit and a
full re-send of the same form. The fixture server also has
`/sse-garbled` (junk events, truncated envelopes, 13-byte TCP splits);
malformed `{"type"…` envelopes are ignored rather than appended to the
source. `evidence/streaming-paused.png` (Linux SwiftShader capture of
the held mid-stream scene) shows the Resume button and paused status
line; the other `evidence/*.png` files predate the pause button.
