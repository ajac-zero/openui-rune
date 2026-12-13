# openui-rune

A reusable, Rune-native renderer for streaming [OpenUI Lang](https://github.com/thesysdev/openui),
plus six bundled demo scenes streamed through the same paths: three
headline use cases (an analyst answering “Why did checkout latency
spike?”, a pedantic reviewer on a fictional vendor contract, and an
operator refunding order #4821 through a real `@Run` mutation), the
component Gallery showcase, the retained Kyoto travel plan, and a
small host-functions example (key `6`) exercising custom library
functions registered by the app.
AI answers with a native interface, not a wall of text: model output
streams in as OpenUI source, is parsed/evaluated by a pinned Rust
runtime, and is drawn as a real Rune element tree you can type into,
tab through and submit — while the stream is still arriving.

This is an independent Rust/Rune implementation for
[Burn the Chat](https://www.burnthechat.com). It is not affiliated with Thesys or
Anomaly. Third-party pins and licences: [THIRD_PARTY.md](THIRD_PARTY.md).

## What you see on first launch

- The generated native UI fills the window: the Analyst scene's KPI
  cards, latency-versus-budget chart, incident/deploy tables, an
  actionable conclusion, and editable alert thresholds at the bottom.
  The header carries the short scene prompt (“Why did checkout
  latency spike?”), one compact replay badge, and the status line
  says exactly what is happening; details live behind the Help
  toggle instead of permanent tutorial text.
- The OpenUI source pane is **collapsed by default** — the generated
  UI is the product, centered in a bounded reading column on wide
  windows. Press **Source** (or `s`) any time to open the exact
  source received so far, byte count included, as technical proof;
  press it again to hide it.
- One **Play / Replay** button, an unmistakable streaming status line
  (`● Streaming… 42% — try typing in the form now`), and after the
  stream a host-tool query answer followed by an incremental
  follow-up edit that refines the conclusion without wiping your
  threshold edits.
- Scene buttons (or keys `1`–`6`): **Analyst** (`1`), **Contract
  review** (`2`), **Refund operator** (`3`), **Gallery** (`4`,
  developer showcase), **Travel plan** (`5`), **Host functions**
  (`6`, custom `@functions` registered by the host). Each headline scene is
  a prompt → useful answer → your interaction → incremental update
  arc (see [Headline scenes](#headline-scenes)); `r` restarts the
  current scene and `Space`/`→` pause/step the stream.
- The footer names the active scene's primary action, shows the last
  host event or validated submission, and counts **reportable**
  runtime problems (0 throughout a healthy stream — see
  [Problem reporting](#problem-reporting-spec-83)); **Problem
  details** expands the list on demand.

The replay is deterministic and keyless: no model API, no network.
Each scene's query (`checkout_metrics`, `contract_review`,
`trip_data`) is answered by a fixed host tool in the demo, and the
refund scene's `issue_refund` mutation is answered by the host after
a short delay so its `loading` state visibly renders. First launch
always opens on the Analyst replay, hands-off, with no docs needed.
A header endpoint field (under **Network**) plus **Connect / Stop**
switches the same window to real HTTP streaming (see below); the
status line always says which mode is live — deterministic replay is
never dressed up as a live model.

## Headline scenes

### Analyst — “Why did checkout latency spike?” (key `1`)

A hedged diagnosis up top (latency peaked at 231 ms at 14:35, one
window after the 14:32 deploy — timing consistent with a deploy
effect, not proof; the 14:15 error-rate peak predates the deploy and
is a separate thread), KPI cards (peak p95 and error rate both carry
negative sentiment, so worsening values never signal green), a
latency chart plotted against the flat 250 ms budget line (plus an
errors-by-service tab), incident and deploy tables, and a conclusion
callout separating the two evidence threads. The thresholds card
at the bottom is a validated form (latency slider, email, severity)
— edit it, then watch the follow-up incremental edit refine the
conclusion (“Refined conclusion: … synchronous fraud check …”)
without overwriting a single value you set.

### Contract review — “Review this vendor contract.” (key `2`)

A pedantic review of the **fictional** Northwind Analytics LLP
contract (synthetic clauses, invented for this demo — the scene says
so on screen; **not legal advice**). A clause accordion carries
severity tags (liability high, auto-renewal and data-processing
medium), an editable redline table (clause, severity select, proposed
redline text — your wording writes back to state) holds the proposed
fixes, and a validated sign-off form (reviewer name, decision,
attestation checkbox) records the verdict. The follow-up edit
self-corrects one finding (§7 downgraded to low) and fixes the
verdict note, again without touching your redline or sign-off edits.
There is deliberately no malformed-content error noise in this flow.

### Refund operator — “Refund order #4821.” (key `3`)

A simulated operator action, locally only — no real refunds, no
external network. The order card states why USD 84.50 is due; the
action card shows live mutation status. Nothing runs on load:
pressing **Approve refund** runs `@Run(refund)` (spec §6.2), the
host holds the fetch briefly so `loading` visibly renders, then the
simulated gateway answers — success shows receipt RF-4821-001 and
the plan's confirmation reaches the host footer. Flip the on-screen
**Simulate failure** demo switch and approve again to drive the
failure path: the error (with the tool's message) renders, the
confirmation is *not* sent (a failed mutation stops the rest of the
action plan, §6.3), and pressing Approve again retries.

## Run it in 30 seconds (macOS)

With Rust 1.100.0 available (see Prerequisites; the repo pin selects
it automatically inside this directory):

```sh
cargo run -p travel-workbench --bin travel-workbench
```

That opens a window on the Analyst replay, hands-off and
keyless: no API keys, no network, nothing to configure. Or build
the app bundle the way the playtest does:
`scripts/package-macos.sh` writes `dist/TravelWorkbench.app`
(ad-hoc signed, not notarized — first launch is right-click → Open).

## Scenes and keyboard

- **Analyst / Contract review / Refund operator / Gallery / Travel
  plan** header buttons (the live scene carries a ✓) or keys
  **1** / **2** / **3** / **4** / **5** switch scene and restart its
  replay; **r** restarts the current scene; **s** toggles the
  (collapsed-by-default) source pane.
- **Space** pauses/resumes the replay and **→** steps one chunk
  while it streams — except when a text field has focus, where
  Space types a space and `1`–`5`/`s`/`r` type too.

## Gallery scene

The fourth scene (**Gallery** button, key `4`, or
`--program gallery`) is a secondary, deterministic, keyless component tour
streamed through the same replay/SSE paths as the other scenes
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
cargo run -p travel-workbench --bin travel-workbench          # windowed demo (auto-starts the Analyst replay)
cargo run -p travel-workbench --bin travel-workbench -- --program contract   # contract-review scene instead
cargo run -p travel-workbench --bin travel-workbench -- --program refund     # refund-operator scene instead
cargo run -p travel-workbench --bin travel-workbench -- --program gallery    # component gallery scene instead
cargo run -p travel-workbench --bin travel-workbench -- --program travel     # Kyoto travel scene instead
cargo run -p travel-workbench --bin travel-workbench -- --scene start     # intro + Play button only
cargo run -p travel-workbench --bin travel-workbench -- --scene streaming # held mid-stream state
cargo run -p travel-workbench --bin travel-workbench -- --scene complete  # finished stream + query data
cargo run -p travel-workbench --bin travel-workbench -- --scene edited    # + incremental model edit
cargo run -p travel-workbench --bin travel-workbench -- --scene analyst-edited --snap /tmp/analyst.png  # analyst, after its model edit
cargo run -p travel-workbench --bin travel-workbench -- --theme light --scene complete --snap /tmp/shot.png
```

Capture-only scenes for the headline programs: `analyst-streaming`,
`analyst-complete`, `analyst-edited`, `contract-streaming`,
`contract-complete`, `contract-edited`, `refund-streaming`,
`refund-complete`, `refund-edited` (the legacy `ops-*` names remain
as aliases of the analyst scenes); for the gallery program:
`gallery-streaming`, `gallery-complete`, `gallery-edited`. In the
window, narrow (<900px) windows stack the source pane below the
generated UI instead of beside it when the pane is open (headless
bounds test at 1240px vs 700px); collapsed, the generated UI simply
takes the full width at every size.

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
cargo run -p travel-workbench --bin travel-workbench -- --program analyst --url http://127.0.0.1:18765/analyst/sse
```

`--url` (or `OPENUI_STREAM_URL`, or typing in the header field and
pressing Connect) selects the endpoint; model output never chooses URLs.
Routes: `/raw` chunked UTF-8, `/sse` JSON-envelope deltas + heartbeat +
edit + done, `/analyst/raw` and `/analyst/sse`, `/contract/raw` and
`/contract/sse`, `/refund/raw` and `/refund/sse` (the three headline
programs, same shapes; `/ops/raw` and `/ops/sse` remain as aliases of
the analyst program),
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
cargo test            # conformance (exact upstream corpus at d347e54: 59 level-1 + 12 interaction cases, counted and asserted; plus the 1.1 supplement),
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
Demo-level tests add all five scenes' hands-off replays, the analyst
and gallery programs over SSE, mid-stream `1`–`5`/`s`/`r` scene
shortcuts (with the focused-field typing guard), gallery
link/table/list interactions, generated README-claim checks, and the
narrow-window stacked layout. `tests/host_runtime.rs` pins the
host-integration contract: mutations never run on load, `loading`
renders until the host completes a deferred fetch, a failed mutation
stops the rest of the action plan and can be retried,
`tool-not-found` hints list the host's *available* tools,
stale-generation completions are refused, custom library actions
reach the host as events, and the §8.3 problem report emits only on
change (with an empty list on recovery). A scene-stream regression
streams every bundled program in replay-size chunks asserting zero
reportable problems at every step (see below).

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
  and the `openui-replay` CLI. All five demo scenes are 100% OpenUI Lang
  (`src/analyst_program.rs`, `src/contract_program.rs`,
  `src/refund_program.rs`, `src/gallery_program.rs`, `src/program.rs`
  travel) streamed through the same replay/SSE paths; there is no
  hand-built parallel dashboard.

### Host fetch completion (spec §6.2–§6.4)

`Controller` queues every runtime `Effect::Fetch` (queries *and*
mutations, in issue order, bounded) instead of forcing an immediate
answer. A host completes them when it can:

- [`Controller::resolve_pending`]: synchronous pass — the handler
  sees each full `Effect::Fetch` (tool, args, `mutation` flag,
  statement) and returns a [`FetchOutcome`] (`Value` / `NotFound` /
  `Failed(msg)`), or `None` to defer. Deferred fetches stay pending
  and stop the pass (FIFO): a mutation meanwhile reads `loading` in
  the tree, which is how progress visibly renders.
- [`Controller::complete_fetch`]: complete one fetch later (async
  host, timer, worker thread). It is generation-fenced across
  `restart()` (a fresh runtime, ids reset) — a completion carrying
  an older generation, or an unknown / already-completed id, is
  refused (`false`, no state change).
- **Survival across edits and re-sends**: `apply_edit`/`set_source`
  retain the runtime, and fetches still live in it survive — an
  unchanged query keeps its in-flight id (no reissue, no duplicate)
  and an in-flight mutation keeps its waiting action plan, so an
  unrelated model edit or an equivalent full re-send never strands
  a deferred completion. A query whose tool/args changed is
  reissued under a new id and the old answer is discarded by the
  runtime (stale arguments, spec section 6.1); fetches whose
  statement was deleted are pruned. Only `restart()` clears the
  queue wholesale.
- **Bounded overflow**: at most `MAX_PENDING_FETCHES` (64) fetches
  await completion. A fetch beyond the bound fails explicitly and
  immediately with a `tool-error` delivery (queries keep defaults
  and report it; mutations land in `error` and stop their plan) —
  never a silent drop that would strand `loading` forever.
- `NotFound` delivers spec §6.4's `tool-not-found` with the hint
  listing the host's **available** tool names (passed to the
  completion call), never the requested name. `Failed` delivers
  `tool-error` with the host's message; on a mutation it also lands
  in the result's `error` field and stops any waiting action plan.
- [`Controller::resolve_fetches`] is retained as the easy replay
  path (`FnMut(tool, args) -> Option<Value>`); its legacy signature
  cannot name available tools, so its `tool-not-found` hint lists
  none — prefer `resolve_pending` when the hint matters. (It
  previously listed the *requested* name; that was wrong per §6.4.)

Custom library actions (`@Name(args)` from a host LibrarySpec) reach
the host as `HostEvent::Custom` with params by name (spec §6.3), via
[`Controller::with_library`] for host-supplied libraries.

Custom library *functions* (spec §3.6) run on the host through
[`Controller::register_function`]: the host supplies a pure,
synchronous implementation per declared function name; the runtime
checks arguments against the library schema before dispatch (parse-time
codes for literals, `runtime-error` for runtime failures), built-in /
reserved / component / action names and non-uppercase-identifier names
(prompt.md §3.1) are refused at registration, and a
throwing or unregistered function evaluates to null with a
`runtime-error` attributed to the prop being evaluated. Registrations
are per-controller and survive `restart`. The vendored runtime carries
one local patch for this (see THIRD_PARTY.md); the Host functions demo
scene (key `6`) is a working keyless example.

Prompt generation and data provenance are host APIs in this crate:
[`prompt::generate_system_prompt`] builds the deterministic system
prompt from a LibrarySpec (spec/prompt.md §4/§5), and
[`Controller::data_sources`] reports per-component/prop provenance
(queries, `via` statements with formulas, `$variables`).

### Problem reporting (spec §8.3)

`Controller::problems()` remains the raw runtime list. Two reporting
APIs implement §8.3 on top of it:

- [`Controller::reportable_problems`]: the list a host should show.
  While streaming it withholds only provably transient classes —
  `no-root` (§2.2: a missing entry is not an error while streaming;
  §8.2 waits for stream end) and `missing-required`/`null-required`
  on statements that (transitively) reference a still-unresolved
  name (§2.3: unresolved references are parse metadata, and clients
  SHOULD NOT report required-prop errors caused only by them) or the
  trailing in-progress statement. Everything else — scalar
  `type-mismatch`, unknown components, tool errors, runtime errors,
  and every problem once finished — reports verbatim. This replaced
  a footer counter that showed 1–2 transient "problems" mid-stream
  (forward references to not-yet-arrived statements) before settling
  at 0; a regression streams every bundled scene chunk-by-chunk
  asserting the reportable list stays empty throughout, while a
  genuine-error test proves real errors still surface.
- [`Controller::take_problem_report`]: spec §8.3 change-only
  emission — `Some(list)` only when the reportable list changed
  since the last call (an empty list signals recovery), `None` when
  unchanged, so hosts never re-emit an identical list. The demo
  footer counts reportable problems and expands the full list only
  on demand (**Problem details**).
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
| Native | 63 | Card(T/A/G/C/R), CardHeader(T/A/G/C/R), TextContent(T/A/G/C/R), MarkDownRenderer(G), Callout(T/A/G/C/R), TextCallout(G), Image(G), ImageBlock(G), ImageGallery, CodeBlock(G), InlineHeader(G), Table(T/A/R), EditableTable(G/C), BarChart(T/A), LineChart(A), AreaChart(G), RadarChart(G), HorizontalBarChart(G), PieChart(G), RadialChart(G), SingleStackedBarChart(G), ScatterChart(G), Form(T/A/G/C), FormControl(T/A/C/R), Label(G), Input(T/A/C), TextArea(G), Select(T/A/C/R), DatePicker, Slider(T/A), CheckBoxGroup(T/C), RadioGroup(G), SwitchGroup(T/R), Chips(G), OptionCards(G), Button(T/A/G/C/R), Buttons(T/A/G/C/R), IconButton(G), Stack(T/A/G/C/R), Tabs(A/G), Accordion(G/C), Steps(G), Carousel(G), Separator(G), TagBlock(A/G), Tag(A/G/C/R), Icon(A/G/C/R), EntityList, ListBlock(G), ListItem(G), Text(G), BoldText(G), IconText(G), ImageText(G), ImageTextLarge, MetricIndicatorInline(A), MetricIndicatorWithStrikethrough(A), SnippetCardBlock(G), OverviewCardBlock, ContextCardBlock(G), CompositeCardBlock, VisualCardBlock, Modal(T/G) |
| Partial | 0 | — none |
| Diagnostic | 0 | — none |
| Via parent | 19 | Col(T/A/R), Series(T/A/G), Slice, ScatterSeries(G), Point(G), SelectItem(T/A/C/R), CheckBoxItem(T/C), RadioItem(G), SwitchItem(T/R), ChipItem(G), OptionCard(G), TabItem(A/G), AccordionItem(G/C), StepsItem(G), SnippetCardItem(G), OverviewCardItem, ContextCardItem(G), CompositeCardItem, VisualCardItem |

Scene suffixes (generated by scanning the demo program sources): (A) analyst scene, (C) contract scene, (R) refund scene, (G) gallery scene, (T) travel scene. No suffix means the component appears in no demo scene.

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

Language/runtime conformance is the vendored runtime's: the exact
upstream fixture corpus at thesysdev/openui@d347e54 (59 level-1 cases
— 58 program + 1 validation — plus 12 level-2 interaction cases,
counted and asserted in `tests/conformance.rs` /
`tests/interactions.rs`, no case skipped), supplemented by
`tests/spec_1_1.rs` for the 1.1 additions the 1.0 fixtures do not
cover (fence extraction, list maths, expression defaults, query
cycles/order, named prop types). Language conformance is separate
from the component classes above.

## macOS packaging

These scripts were prepared and fixture-tested on Linux (including the
toolchain version gate in `scripts/preflight-test.sh`). For this
round they were also run end-to-end on an M1 Mac: the locked release
build, `.app` bundling and ad-hoc signing succeed, and the packaged
binary renders the scenes offscreen (`--snap`). An interactive
windowed session on that Mac is still the deciding check for the
Cocoa event loop itself (the headless Runtime models the wake
contract; it is not the Cocoa loop). `xcrun metal` is not required for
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
right-click → Open or `xattr -dr com.apple.quarantine`.

## Limitations / not yet

- No live model endpoint is bundled (any host-configured OpenAI-style
  SSE endpoint that speaks the documented envelope can be used via
  `--url`).
- Prompt generation (`prompt::generate_system_prompt`) is a faithful
  port of upstream `generatePrompt` at d347e54: byte-parity is
  golden-tested for representative cases (`tests/fixtures/prompt/`,
  generated by running the TS reference). Three deliberate
  spec-required deviations: signatures are rebuilt from the schema
  (§2.4) instead of trusting spec strings; `$binding<…>` is stripped
  when bindings are off (§1); and the inline-mode preamble drops the
  code-only claim that contradicts the inline section. `data_sources`
  provenance ids are positions in the current parse, matching the
  reference semantics.
- LibrarySpec authoring (`extend`/`toSpec`, prompt.md §2.7/§2.8) is
  upstream TS tooling and out of scope for this renderer client;
  the checked document validator is
  `validate::library_from_text_checked` /
  `Controller::with_library_checked` (prompt.md §3, upstream
  `validateChatLibrary` codes). Required-before-optional ordering is
  reported as warnings only (`validate::param_order_warnings`):
  upstream's own catalog violates it (e.g. `SwitchItem`).
- The Host functions scene is replay-only: it registers its functions
  on the replay controller, so a network-fed document using the same
  custom functions needs the host to build its controller with
  `Controller::with_library` + `register_function` itself (the
  fixture server has no route for this scene).
- The legacy `Controller::resolve_fetches` signature cannot name the
  host's available tools, so its `tool-not-found` hint is empty;
  `resolve_pending`/`complete_fetch` carry the real list.
- No component is classified Partial in the generated matrix above.
  Two honest caveats sit behind that: EditableTable `select` options
  and PieChart `appearance` values are not defined by the pinned
  schema (no options shape / no enum), so both are read liberally
  from documented shapes and tokens — see their registry notes; and
  Markdown links never auto-open (a click is recorded for the host
  through the URL allowlist). SVG `<text>` does not render (see above).
- macOS/Windows/GPU windows: exercised on an M1 Mac for this round
  (packaged build + headless `--snap` captures); other platforms
  rely on the headless Runtime tests.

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
chunk, **`1`-`6`** switch scene (analyst/contract/refund/gallery/travel/functions), **`s`** toggles the source pane, and **`r`** restarts the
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
