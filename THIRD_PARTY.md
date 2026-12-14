# Third-party sources and pins

## Rune (UI framework) — pinned git dependency

- Repo: https://github.com/anomalyco/rune, branch `dev`, rev
  `51207a2c311247898ce196c3492020029b8d1096` (2026-12-12).
- Used via workspace `[patch.crates-io]` entries (`wgpu-hal`, `naga`,
  `winit`, `sctk-adwaita`, `parley_engine`) on the same git URL/rev, exactly
  as Rune's README and `scripts/check_rune_pins.py` require. `Cargo.lock`
  is committed.
- License: MIT (see upstream repo).

## OpenUI Lang runtime — vendored wenod/openui-lang (MIT) + one patch

- Source: https://github.com/wenod/openui-lang, rev
  `ae21983c2754a44d7ef02f576227cadeedf58559` (`0.1.1`), MIT (see
  `crates/openui-lang/LICENSE`), vendored at `crates/openui-lang/` as a
  path dependency (its `tests/`/`examples/` are not copied; this repo's
  harnesses cover the same corpus). It is a Rust port of Thesys'
  `@openuidev/lang-core` (MIT, Copyright Thesys Inc.; upstream licence
  in `crates/openui-lang/LICENSE-openui`). Files are `cargo fmt`-clean.
- **One local patch** (`crates/openui-lang/src/runtime.rs`, marked
  "Vendored patch (openui-rune)"): `Runtime::register_function` /
  `unregister_function` / `has_function` expose the evaluator's
  `Host::function` hook (spec §3.6) through the runtime's `Page` host,
  with spec §1.3/§3.6 name protection (built-in, reserved, component,
  action, undeclared, and non-uppercase-identifier names refused).
  Everything else is verbatim
  upstream: the evaluator already checked arguments against the schema
  before dispatch and reported throws as attributed `runtime-error`.
  Vendoring (rather than a git fork) keeps the build locked and offline
  and the patch auditable in-tree.
- The fixtures and harness are vendored under
  `crates/openui-rune/tests/fixtures/` + `conformance.rs`/
  `interactions.rs` (see file headers) and pass here against the exact
  upstream corpus at thesysdev/openui@d347e54: 59 level-1 cases
  (58 program + 1 validation, streamed and whole) plus 12 interaction
  cases, counted and asserted (no case skipped). `tests/spec_1_1.rs`
  supplements the 1.0 fixtures for the 1.1 additions (fences, list
  maths, expression defaults, query order/cycles, named prop types).
- Prompt generation (prompt.md §4/§5) and `dataSources` provenance are
  implemented in this repo (`crates/openui-rune/src/prompt.rs`,
  `datasources.rs`) rather than in the runtime. The runtime is UI-free,
  synchronous, and effect-based; model output is untrusted and bounded
  (nesting/size/evaluation limits upstream, plus our source bound).

## OpenUI upstream catalog — thesysdev/openui

- Repo: https://github.com/thesysdev/openui, rev
  `d347e541969ff2757e9f699977e5177bbfa3eb97`.
- `crates/openui-rune/library.json` (82 components) was derived by reading
  `spec/language.md` and every `schema.ts` behind the 82 registrations in
  `packages/react-ui/src/genui-lib/openuiLibrary.tsx` at that rev.
  Registration aliases resolve by their `defineComponent` names:
  `BarChartCondensed → BarChart`, `LineChartCondensed → LineChart`,
  `AreaChartCondensed → AreaChart`. Positional param order follows the
  zod schema order; `reactive(...)` props become `$binding<…>` in
  signatures. Element-valued props are typed `{}` (any) in the JSON
  schema because the runtime binds positionally and the renderer
  dispatches on the evaluated element tree.
- Fixture licence: `crates/openui-rune/tests/fixtures/openui-1.0/LICENSE`
  (MIT, Thesys).

## SVG image decoding — resvg/usvg (pinned via Rune)

- `crates/openui-rune` depends on `resvg 0.50` (Apache-2.0 OR MIT) with
  `default-features = false`, the same pin and feature set Rune's own
  `rune-image` crate uses. It was already in `Cargo.lock` transitively
  through Rune; the direct dependency introduces no new crates.
  SVG `<text>` elements do not render (no font stack is loaded);
  external resources referenced from inside an SVG are never fetched.

## Rune kit markdown feature

- The workspace `rune-kit` dependency enables its `markdown` feature
  (same pinned Rune rev), which pulls `pulldown-cmark` (MIT/Apache-2.0)
  into `Cargo.lock` for the kit Markdown widget used by
  `MarkDownRenderer`. Link activation is not wired to any host
  navigation.

## Demo fixture photo

- `crates/travel-workbench/fixtures/test-photo.png` (610 bytes) is a
  small PNG generated deterministically in this repository for the
  localhost image fixture/tests. It is project content, not a
  third-party photograph; no external attribution applies beyond this
  note, which travels with the packaged app.

## Rune forks

The five `[patch.crates-io]` entries point at the same Rune git rev
(their vendored forks live inside the Rune repo). No other patches.

## Kyoto travel photography

These five photographs are embedded in the Travel demo, not covered by the
code license. Each was cropped, resized and JPEG-compressed; each derivative
retains the license linked beside it. Originals via Wikimedia Commons:

- [inari.jpg](https://commons.wikimedia.org/wiki/File:Fushimi-Inari-Shrine-Senbon-Torii-2018-Luka-Peternel.jpg) — Luka Peternel, [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).
- [bamboo.jpg](https://commons.wikimedia.org/wiki/File:2021_Sagano_Bamboo_forest_in_Arashiyama%2C_Kyoto%2C_Japan.jpg) — Naokijp, [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).
- [gold.jpg](https://commons.wikimedia.org/wiki/File:Kinkakuji_%28Golden_Pavilion%29%2C_Kyoto%2C_Japan_-_34036736784.jpg) — Ray in Manila, [CC BY 2.0](https://creativecommons.org/licenses/by/2.0/).
- [market.jpg](https://commons.wikimedia.org/wiki/File:Tsukemono_shop_by_Gavin_Anderson_in_Nishiki_Ichiba%2C_Kyoto.jpg) — Gavin Anderson, [CC BY-SA 2.0](https://creativecommons.org/licenses/by-sa/2.0/).
- [lanterns.jpg](https://commons.wikimedia.org/wiki/File:Streets_of_Kyoto_%2852411757065%29.jpg) — Sergiy Galyonkin, [CC BY-SA 2.0](https://creativecommons.org/licenses/by-sa/2.0/).
