//! Component support registry: the honest denominator.
//!
//! The catalog has 82 registered names (derived from the pinned upstream
//! `openuiLibrary.tsx` at the rev in THIRD_PARTY.md; the three
//! `*Condensed` chart registrations resolve to `BarChart`/`LineChart`/
//! `AreaChart`). Every name is classified exactly once in [`INFO`]:
//!
//! - [`Support::Native`] — drawn natively in Rune with real behavior, and
//!   every schema prop of the component is in its supported-props list
//!   (enforced by a test against `library.json`). This is an
//!   implemented-handler classification, not a claim of strict visual
//!   parity with the upstream React components.
//! - [`Support::Partial`] — rendered natively, with named missing aspects.
//! - [`Support::Diagnostic`] — not rendered as the real component. An
//!   explicit diagnostic panel is shown; never counted as support.
//! - [`Support::ViaParent`] — data-only child consumed by its parent
//!   (`Series`, `SelectItem`, card items, …). Assessed through the
//!   parent; standalone use renders a diagnostic note.

/// Implementation classification for a stock OpenUI catalog component.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    /// Rendered natively in Rune with all schema props handled.
    Native,
    /// Rendered natively with documented partial gaps.
    Partial,
    /// Not implemented natively; renders an explicit diagnostic panel.
    Diagnostic,
    /// Data-only child component consumed and rendered by its parent component.
    ViaParent,
}

/// One catalog entry: classification, the schema props with real
/// behavior, and a short note on gaps or evidence.
#[derive(Debug)]
pub struct ComponentInfo {
    /// Stock OpenUI component name as declared in `library.json`.
    pub name: &'static str,
    /// Current renderer support classification for this component.
    pub support: Support,
    /// Schema prop names handled by the renderer (or parent component).
    pub props: &'static [&'static str],
    /// Short audit note summarizing behavior, evidence, or gaps.
    pub notes: &'static str,
}

use std::fmt::Write as _;

use Support::*;

/// Audited support entries covering all 82 stock catalog components exactly once.
pub const INFO: &[ComponentInfo] = &[
    ComponentInfo {
        name: "Stack",
        support: Native,
        props: &["children", "direction", "gap", "align", "justify", "wrap"],
        notes: "flex layout via Rune align/justify/wrap",
    },
    ComponentInfo {
        name: "Card",
        support: Native,
        props: &[
            "children",
            "variant",
            "direction",
            "gap",
            "align",
            "justify",
            "wrap",
        ],
        notes: "variant clear/card; layout props as Stack",
    },
    ComponentInfo {
        name: "CardHeader",
        support: Native,
        props: &["title", "subtitle"],
        notes: "",
    },
    ComponentInfo {
        name: "TextContent",
        support: Native,
        props: &["text", "size"],
        notes: "size variants small/default/large ± heavy",
    },
    ComponentInfo {
        name: "MarkDownRenderer",
        support: Native,
        props: &["textMarkdown", "variant"],
        notes: "parsed and rendered by the Rune kit Markdown widget; variant compact/small/large sets the body text size (other variants use the kit default); links are clickable and recorded through the host URL allowlist (OpenUrlAllowed/OpenUrlBlocked) — never auto-opened, and the kit browser context menu is disabled",
    },
    ComponentInfo {
        name: "Callout",
        support: Native,
        props: &["variant", "title", "description", "visible"],
        notes: "visible gates rendering via its $binding",
    },
    ComponentInfo {
        name: "TextCallout",
        support: Native,
        props: &["variant", "title", "description"],
        notes: "",
    },
    ComponentInfo {
        name: "Image",
        support: Native,
        props: &["alt", "src"],
        notes: "raster (PNG/JPEG/GIF/WebP/BMP) and SVG pixels fetched and decoded off-thread under host policy (https host allowlist, loopback http when the host opts in, or embedded data: URIs under the same caps); loading/blocked/failed panels keep alt text; SVG via resvg/usvg — shapes, gradients and embedded raster render, SVG text elements do not (no font stack loaded)",
    },
    ComponentInfo {
        name: "ImageBlock",
        support: Native,
        props: &["src", "alt"],
        notes: "raster (PNG/JPEG/GIF/WebP/BMP) and SVG pixels fetched and decoded off-thread under host policy (https host allowlist, loopback http when the host opts in, or embedded data: URIs under the same caps); loading/blocked/failed panels keep alt text; SVG via resvg/usvg — shapes, gradients and embedded raster render, SVG text elements do not (no font stack loaded)",
    },
    ComponentInfo {
        name: "ImageGallery",
        support: Native,
        props: &["images"],
        notes: "raster (PNG/JPEG/GIF/WebP/BMP) and SVG pixels fetched and decoded off-thread under host policy (https host allowlist, loopback http when the host opts in, or embedded data: URIs under the same caps); loading/blocked/failed panels keep alt text; SVG via resvg/usvg — shapes, gradients and embedded raster render, SVG text elements do not (no font stack loaded); wrapping thumbnails or a selectable preview for up to six captioned images",
    },
    ComponentInfo {
        name: "CodeBlock",
        support: Native,
        props: &["language", "codeString"],
        notes: "",
    },
    ComponentInfo {
        name: "InlineHeader",
        support: Native,
        props: &["heading", "description"],
        notes: "",
    },
    ComponentInfo {
        name: "Table",
        support: Native,
        props: &["columns"],
        notes: "header + data rows; Col.type number/currency/percent right-align with grouped formatting (currency $ with 2 decimals, percent formats a fraction as ×100), date trims ISO timestamps to YYYY-MM-DD; non-numeric scalar values pass through unformatted",
    },
    ComponentInfo {
        name: "Col",
        support: ViaParent,
        props: &[],
        notes: "label+data consumed by Table",
    },
    ComponentInfo {
        name: "EditableTable",
        support: Native,
        props: &["name", "columns", "data"],
        notes: "cell edits write the full rows value back into runtime form state (submissions carry them); same-(form,name) instances converge on canonical runtime rows; row-id-keyed drafts survive model edits per dirty-cell policy; type=number columns parse and validate numeric input and type=date columns validate ISO YYYY-MM-DD (invalid cells show a field error and block submission); type=select columns with declared options (an options/items list of scalars or value/label maps or elements — the pinned schema declares no options shape) render a native dropdown cell editor whose choice writes back the same way, and a value outside the declared options records a field error; select columns without declared options edit as plain text",
    },
    ComponentInfo {
        name: "BarChart",
        support: Native,
        props: &["labels", "series", "variant", "xLabel", "yLabel", "height"],
        notes: "grouped and stacked variants; numeric y-axis ticks with yLabel units",
    },
    ComponentInfo {
        name: "LineChart",
        support: Native,
        props: &["labels", "series", "variant", "xLabel", "yLabel", "height"],
        notes: "variant linear/smooth; numeric y-axis ticks",
    },
    ComponentInfo {
        name: "AreaChart",
        support: Native,
        props: &["labels", "series", "variant", "xLabel", "yLabel", "height"],
        notes: "variant linear/smooth; numeric y-axis ticks",
    },
    ComponentInfo {
        name: "RadarChart",
        support: Native,
        props: &["labels", "series"],
        notes: "rings + series polygons in a square plot; axis labels positioned at their vertices (first label at the top), clamped inside the plot box",
    },
    ComponentInfo {
        name: "HorizontalBarChart",
        support: Native,
        props: &["labels", "series", "variant", "xLabel", "yLabel"],
        notes: "category labels beside bars; grouped/stacked variants",
    },
    ComponentInfo {
        name: "Series",
        support: ViaParent,
        props: &[],
        notes: "category+values consumed by chart parents",
    },
    ComponentInfo {
        name: "PieChart",
        support: Native,
        props: &["labels", "values", "variant", "appearance"],
        notes: "variant=donut or appearance containing donut/ring renders a center hole; appearance containing border/outline/stroke/segment draws slice separators; appearance containing shadow/elevated draws an offset shadow pie; any other appearance value renders the default slices (the pinned schema types appearance as a free string with no enum)",
    },
    ComponentInfo {
        name: "RadialChart",
        support: Native,
        props: &["labels", "values"],
        notes: "spokes sized by value relative to the maximum, round caps; legend shows label with value",
    },
    ComponentInfo {
        name: "SingleStackedBarChart",
        support: Native,
        props: &["labels", "values"],
        notes: "legend shows label + value",
    },
    ComponentInfo {
        name: "Slice",
        support: ViaParent,
        props: &[],
        notes: "category+value consumed by PieChart when `values` holds Slice elements (the pinned schema types `values` as an unitemized array); numeric values keep the labels/values path",
    },
    ComponentInfo {
        name: "ScatterChart",
        support: Native,
        props: &["datasets", "xLabel", "yLabel"],
        notes: "points from ScatterSeries; numeric x/y ticks",
    },
    ComponentInfo {
        name: "ScatterSeries",
        support: ViaParent,
        props: &[],
        notes: "name+points consumed by ScatterChart",
    },
    ComponentInfo {
        name: "Point",
        support: ViaParent,
        props: &[],
        notes: "x/y consumed by ScatterSeries points",
    },
    ComponentInfo {
        name: "Form",
        support: Native,
        props: &["name", "buttons", "fields"],
        notes: "fields scope drafts and validation",
    },
    ComponentInfo {
        name: "FormControl",
        support: Native,
        props: &["label", "input", "hint"],
        notes: "",
    },
    ComponentInfo {
        name: "Label",
        support: Native,
        props: &["text"],
        notes: "",
    },
    ComponentInfo {
        name: "Input",
        support: Native,
        props: &["name", "placeholder", "type", "rules", "value"],
        notes: "type=password masks input; other types are single-line text",
    },
    ComponentInfo {
        name: "TextArea",
        support: Native,
        props: &["name", "placeholder", "rows", "rules", "value"],
        notes: "",
    },
    ComponentInfo {
        name: "Select",
        support: Native,
        props: &["name", "items", "placeholder", "rules", "value", "size"],
        notes: "inline expanding option list (not a floating popup); size sets trigger height",
    },
    ComponentInfo {
        name: "SelectItem",
        support: ViaParent,
        props: &[],
        notes: "value+label consumed by Select",
    },
    ComponentInfo {
        name: "DatePicker",
        support: Native,
        props: &["name", "mode", "rules", "value"],
        notes: "Rune kit calendar (mouse + keyboard grid navigation, retained per instance); single writes YYYY-MM-DD, range writes {start,end} and also reads start..end / [start,end] forms (pinned schema gives no range enum)",
    },
    ComponentInfo {
        name: "Slider",
        support: Native,
        props: &[
            "name",
            "variant",
            "min",
            "max",
            "step",
            "defaultValue",
            "label",
            "rules",
            "value",
        ],
        notes: "Rune kit slider/range: pointer drag, keyboard stepping, assistive increment/decrement/set-value",
    },
    ComponentInfo {
        name: "CheckBoxGroup",
        support: Native,
        props: &["name", "items", "rules", "value"],
        notes: "",
    },
    ComponentInfo {
        name: "CheckBoxItem",
        support: ViaParent,
        props: &[],
        notes: "label/description/name/defaultChecked consumed by CheckBoxGroup",
    },
    ComponentInfo {
        name: "RadioGroup",
        support: Native,
        props: &["name", "items", "defaultValue", "rules", "value"],
        notes: "",
    },
    ComponentInfo {
        name: "RadioItem",
        support: ViaParent,
        props: &[],
        notes: "label/description/value consumed by RadioGroup",
    },
    ComponentInfo {
        name: "SwitchGroup",
        support: Native,
        props: &["name", "items", "variant", "value"],
        notes: "variant sm/lg/xl selects the switch track size; unset uses the default track",
    },
    ComponentInfo {
        name: "SwitchItem",
        support: ViaParent,
        props: &[],
        notes: "label/description/name/defaultChecked consumed by SwitchGroup",
    },
    ComponentInfo {
        name: "Chips",
        support: Native,
        props: &["name", "type", "items", "rules", "defaultValue"],
        notes: "type single/multiple; disabled items honoured",
    },
    ComponentInfo {
        name: "ChipItem",
        support: ViaParent,
        props: &[],
        notes: "value/label/icon/disabled consumed by Chips; icon rendered as a lucide glyph",
    },
    ComponentInfo {
        name: "OptionCards",
        support: Native,
        props: &["name", "type", "items", "rules", "defaultValue"],
        notes: "type single/multiple; disabled items honoured",
    },
    ComponentInfo {
        name: "OptionCard",
        support: ViaParent,
        props: &[],
        notes: "value/title/subtitle/disabled consumed by OptionCards",
    },
    ComponentInfo {
        name: "Button",
        support: Native,
        props: &["label", "action", "variant", "type", "size"],
        notes: "type=primary/destructive styling via variant+type; size maps to kit ControlSize",
    },
    ComponentInfo {
        name: "Buttons",
        support: Native,
        props: &["buttons", "direction"],
        notes: "",
    },
    ComponentInfo {
        name: "IconButton",
        support: Native,
        props: &["name", "icon", "action", "variant", "size", "shape"],
        notes: "native lucide glyph button; shape circle/square/rounded (and any other value) sets the corner radius; unknown icon falls back to a labelled text button naming the icon",
    },
    ComponentInfo {
        name: "Tabs",
        support: Native,
        props: &["items"],
        notes: "one pane at a time; active tab retained per scoped key",
    },
    ComponentInfo {
        name: "TabItem",
        support: ViaParent,
        props: &[],
        notes: "value/trigger/content consumed by Tabs",
    },
    ComponentInfo {
        name: "Accordion",
        support: Native,
        props: &["items"],
        notes: "expand/collapse retained per scoped key",
    },
    ComponentInfo {
        name: "AccordionItem",
        support: ViaParent,
        props: &[],
        notes: "value/trigger/content consumed by Accordion",
    },
    ComponentInfo {
        name: "Steps",
        support: Native,
        props: &["items"],
        notes: "",
    },
    ComponentInfo {
        name: "StepsItem",
        support: ViaParent,
        props: &[],
        notes: "title/details consumed by Steps",
    },
    ComponentInfo {
        name: "Carousel",
        support: Native,
        props: &["children", "variant"],
        notes: "one page at a time with prev/next and numbered dot indicators, page retained per scoped key; variant keywords arrow/dot select which controls show (both by default)",
    },
    ComponentInfo {
        name: "Separator",
        support: Native,
        props: &["orientation", "decorative"],
        notes: "horizontal/vertical",
    },
    ComponentInfo {
        name: "TagBlock",
        support: Native,
        props: &["tags", "size"],
        notes: "",
    },
    ComponentInfo {
        name: "Tag",
        support: Native,
        props: &["text", "icon", "size", "variant"],
        notes: "lucide glyph before text; unknown icon shows a labelled diagnostic note",
    },
    ComponentInfo {
        name: "Icon",
        support: Native,
        props: &["name", "category"],
        notes: "pinned lucide glyphs rendered natively; category accepted (lucide is the only bundled set); unknown name shows a diagnostic panel",
    },
    ComponentInfo {
        name: "EntityList",
        support: Native,
        props: &["rows", "size", "header", "footer"],
        notes: "",
    },
    ComponentInfo {
        name: "ListBlock",
        support: Native,
        props: &["items", "variant", "size"],
        notes: "default variant numbers items; variant=image shows each item's thumbnail (ListItem image) without numbers; size sm/md/lg/xl sets the item gap and marker text size",
    },
    ComponentInfo {
        name: "ListItem",
        support: Native,
        props: &["title", "subtitle", "image", "actionLabel", "action"],
        notes: "image thumbnail loaded and decoded (raster or SVG) under the same host policy as Image (embedded data: URIs included); blocked/failed thumbs show an honest panel; an action without an actionLabel makes the whole item the press target with a chevron affordance",
    },
    ComponentInfo {
        name: "Text",
        support: Native,
        props: &["variant", "value", "subtext", "subtextVariant", "size"],
        notes: "",
    },
    ComponentInfo {
        name: "BoldText",
        support: Native,
        props: &["variant", "value", "subtext", "subtextVariant", "size"],
        notes: "",
    },
    ComponentInfo {
        name: "IconText",
        support: Native,
        props: &[
            "icon",
            "iconVariant",
            "iconSize",
            "title",
            "subtitle",
            "bold",
            "layout",
        ],
        notes: "lucide glyph rendered; iconVariant muted/success/danger/warning map to palette colors (anything else uses the primary accent); iconSize and layout (row/column) applied",
    },
    ComponentInfo {
        name: "MetricIndicatorInline",
        support: Native,
        props: &["value", "subtext", "trend"],
        notes: "trend arrow + color; direction read from the trend object the schema declares",
    },
    ComponentInfo {
        name: "MetricIndicatorWithStrikethrough",
        support: Native,
        props: &["value", "subtext", "previousValue", "trend"],
        notes: "trend arrow + color; direction read from the trend object the schema declares",
    },
    ComponentInfo {
        name: "ImageText",
        support: Native,
        props: &[
            "src",
            "alt",
            "title",
            "subtitle",
            "bold",
            "layout",
            "imageSize",
        ],
        notes: "raster (PNG/JPEG/GIF/WebP/BMP) and SVG pixels fetched and decoded off-thread under host policy (https host allowlist, loopback http when the host opts in, or embedded data: URIs under the same caps); loading/blocked/failed panels keep alt text; SVG via resvg/usvg — shapes, gradients and embedded raster render, SVG text elements do not (no font stack loaded); layout row/column and imageSize applied",
    },
    ComponentInfo {
        name: "ImageTextLarge",
        support: Native,
        props: &["src", "alt", "title", "subtitle", "bold"],
        notes: "raster (PNG/JPEG/GIF/WebP/BMP) and SVG pixels fetched and decoded off-thread under host policy (https host allowlist, loopback http when the host opts in, or embedded data: URIs under the same caps); loading/blocked/failed panels keep alt text; SVG via resvg/usvg — shapes, gradients and embedded raster render, SVG text elements do not (no font stack loaded); large contained image above title/subtitle",
    },
    ComponentInfo {
        name: "SnippetCardBlock",
        support: Native,
        props: &["items", "layout", "responsive", "action", "gap"],
        notes: "layout row wraps items unless responsive is false; gap spacing; a block action plan runs on card press through the same gated submit path as buttons (nested card buttons keep their own handlers)",
    },
    ComponentInfo {
        name: "SnippetCardItem",
        support: ViaParent,
        props: &[],
        notes: "lhs/rhs consumed by SnippetCardBlock",
    },
    ComponentInfo {
        name: "OverviewCardBlock",
        support: Native,
        props: &["items", "layout", "responsive", "action", "gap"],
        notes: "layout row wraps items unless responsive is false; gap spacing; a block action plan runs on card press through the same gated submit path as buttons (nested card buttons keep their own handlers)",
    },
    ComponentInfo {
        name: "OverviewCardItem",
        support: ViaParent,
        props: &[],
        notes: "top/bottom consumed by OverviewCardBlock",
    },
    ComponentInfo {
        name: "ContextCardBlock",
        support: Native,
        props: &["items", "layout", "responsive", "action", "gap"],
        notes: "layout row wraps items unless responsive is false; gap spacing; a block action plan runs on card press through the same gated submit path as buttons (nested card buttons keep their own handlers)",
    },
    ComponentInfo {
        name: "ContextCardItem",
        support: ViaParent,
        props: &[],
        notes: "title/body consumed by ContextCardBlock; bgColor applied; bgImageSrc loaded under host image policy",
    },
    ComponentInfo {
        name: "CompositeCardBlock",
        support: Native,
        props: &["items", "layout", "responsive", "action", "gap"],
        notes: "layout row wraps items unless responsive is false; gap spacing; a block action plan runs on card press through the same gated submit path as buttons (nested card buttons keep their own handlers)",
    },
    ComponentInfo {
        name: "CompositeCardItem",
        support: ViaParent,
        props: &[],
        notes: "header/body/footer consumed by CompositeCardBlock",
    },
    ComponentInfo {
        name: "VisualCardBlock",
        support: Native,
        props: &["items", "layout", "responsive", "action", "gap"],
        notes: "layout row wraps items unless responsive is false; gap spacing; a block action plan runs on card press through the same gated submit path as buttons (nested card buttons keep their own handlers)",
    },
    ComponentInfo {
        name: "VisualCardItem",
        support: ViaParent,
        props: &[],
        notes: "body/tag consumed by VisualCardBlock; bgImageSrc loaded under host image policy",
    },
    ComponentInfo {
        name: "Modal",
        support: Native,
        props: &["title", "open", "children", "size"],
        notes: "Rune kit Dialog overlay: backdrop click, Escape and focus trap/restore drive the open $binding",
    },
];

/// All 82 catalog names, in `openuiLibrary.tsx` registration order.
pub const CATALOG: &[&str] = &[
    "Card",
    "CardHeader",
    "TextContent",
    "MarkDownRenderer",
    "Callout",
    "TextCallout",
    "Image",
    "ImageBlock",
    "ImageGallery",
    "CodeBlock",
    "InlineHeader",
    "Table",
    "Col",
    "EditableTable",
    "BarChart",
    "LineChart",
    "AreaChart",
    "RadarChart",
    "HorizontalBarChart",
    "Series",
    "PieChart",
    "RadialChart",
    "SingleStackedBarChart",
    "Slice",
    "ScatterChart",
    "ScatterSeries",
    "Point",
    "Form",
    "FormControl",
    "Label",
    "Input",
    "TextArea",
    "Select",
    "SelectItem",
    "DatePicker",
    "Slider",
    "CheckBoxGroup",
    "CheckBoxItem",
    "RadioGroup",
    "RadioItem",
    "SwitchGroup",
    "SwitchItem",
    "ChipItem",
    "Chips",
    "OptionCard",
    "OptionCards",
    "Button",
    "Buttons",
    "IconButton",
    "Stack",
    "Tabs",
    "TabItem",
    "Accordion",
    "AccordionItem",
    "Steps",
    "StepsItem",
    "Carousel",
    "Separator",
    "TagBlock",
    "Tag",
    "Icon",
    "EntityList",
    "ListBlock",
    "ListItem",
    "Text",
    "BoldText",
    "IconText",
    "ImageText",
    "ImageTextLarge",
    "MetricIndicatorInline",
    "MetricIndicatorWithStrikethrough",
    "SnippetCardItem",
    "SnippetCardBlock",
    "OverviewCardItem",
    "OverviewCardBlock",
    "ContextCardItem",
    "ContextCardBlock",
    "CompositeCardItem",
    "CompositeCardBlock",
    "VisualCardItem",
    "VisualCardBlock",
    "Modal",
];

/// Catalog components a demo-program source uses, as `Name(`
/// occurrences at a word boundary (so `Text(` does not match inside
/// `IconText(`). Purely textual, generated, never hand-written: the
/// `coverage` binary and the README tests derive the demo-scene
/// marks from the actual program sources with this function.
pub fn components_used_in(source: &str) -> Vec<&'static str> {
    CATALOG
        .iter()
        .copied()
        .filter(|name| {
            let needle = format!("{name}(");
            source.match_indices(&needle).any(|(at, _)| {
                at == 0
                    || !source[..at]
                        .chars()
                        .next_back()
                        .is_some_and(|c| c.is_alphanumeric() || c == '_')
            })
        })
        .collect()
}

/// The README "Gallery scene" component list, generated from the
/// gallery program source with [`components_used_in`]. A test in
/// `travel-workbench` fails if the scene stops using a component
/// this block claims (or starts using one it does not claim).
#[doc(hidden)]
pub fn gallery_markdown(source: &str) -> String {
    let used = components_used_in(source);
    format!(
        "Components exercised by the gallery scene (generated from `gallery_program.rs`): {}.\n",
        used.join(", ")
    )
}

/// The README support-matrix block, generated from [`INFO`] + [`CATALOG`]
/// so the published table can never drift from the audited code. The
/// `coverage` binary prints exactly this; a test requires the README to
/// contain it verbatim between its generated markers. Edit [`INFO`]
/// notes/classifications, then regenerate — never hand-edit the block.
///
/// `scenes` are `(tag, source)` pairs for the bundled demo programs
/// (for example S for Side A). Component suffixes list the scenes using them.
#[doc(hidden)]
pub fn coverage_markdown_with_scenes(scenes: &[(&str, &str)]) -> String {
    fn cell_names(support: Support, scenes: &[(&str, &str)]) -> String {
        let scene_of: Vec<Vec<&str>> = CATALOG
            .iter()
            .map(|name| {
                scenes
                    .iter()
                    .filter(|(_, src)| components_used_in(src).contains(name))
                    .map(|(tag, _)| *tag)
                    .collect()
            })
            .collect();
        let names: Vec<String> = CATALOG
            .iter()
            .enumerate()
            .filter(|(_, n)| info(n).is_some_and(|i| i.support == support))
            .map(|(i, n)| {
                if scene_of[i].is_empty() {
                    (*n).to_string()
                } else {
                    format!("{}({})", n, scene_of[i].join("/"))
                }
            })
            .collect();
        if names.is_empty() {
            "— none".to_string()
        } else {
            names.join(", ")
        }
    }
    let count = |support: Support| {
        CATALOG
            .iter()
            .filter(|n| info(n).is_some_and(|i| i.support == support))
            .count()
    };
    let mut out = String::new();
    out.push_str("| Class | Count | Components |\n");
    out.push_str("|---|---|---|\n");
    for (label, support) in [
        ("Native", Support::Native),
        ("Partial", Support::Partial),
        ("Diagnostic", Support::Diagnostic),
        ("Via parent", Support::ViaParent),
    ] {
        let _ = writeln!(
            out,
            "| {label} | {} | {} |",
            count(support),
            cell_names(support, scenes)
        );
    }
    if !scenes.is_empty() {
        out.push_str(
            "\nScene suffixes (generated from demo sources): (S) Side A, (A) Analyst, (R) Refund, (C) Contract, (G) Gallery, (T) Travel. No suffix means no example uses this component. Host extensions are not counted in the stock catalog.\n",
        );
    }
    out.push_str("\nPartial gaps (verbatim from `registry.rs` notes):\n\n");
    for name in CATALOG {
        let i = info(name).expect("catalog covered by INFO");
        if i.support == Support::Partial {
            let _ = writeln!(out, "- {name}: {}", i.notes.replace('|', "\\|"));
        }
    }
    out
}

/// Renders the stock support-matrix Markdown table with no demo scene suffixes.
pub fn coverage_markdown() -> String {
    coverage_markdown_with_scenes(&[])
}

/// Looks up the audited [`ComponentInfo`] for `name`, if it is in the stock catalog.
pub fn info(name: &str) -> Option<&'static ComponentInfo> {
    INFO.iter().find(|i| i.name == name)
}

/// Returns the [`Support`] level for `name`, defaulting to [`Support::Diagnostic`]
/// for unknown components.
pub fn support(name: &str) -> Support {
    info(name).map_or(Support::Diagnostic, |i| i.support)
}

/// Returns `true` when `name` is one of the 82 stock catalog components.
pub fn in_catalog(name: &str) -> bool {
    CATALOG.contains(&name)
}

/// Bindable input components whose value the user can edit (draft-keyed).
pub fn is_field(name: &str) -> bool {
    matches!(
        name,
        "Input"
            | "TextArea"
            | "Select"
            | "DatePicker"
            | "Slider"
            | "CheckBoxGroup"
            | "RadioGroup"
            | "SwitchGroup"
            | "Chips"
            | "OptionCards"
            | "EditableTable"
    )
}

#[cfg(test)]
mod demo_sources;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_is_82_and_classified_once() {
        assert_eq!(CATALOG.len(), 82);
        assert_eq!(INFO.len(), 82);
        let catalog: HashSet<&str> = CATALOG.iter().copied().collect();
        assert_eq!(catalog.len(), 82, "duplicate catalog name");
        let infos: HashSet<&str> = INFO.iter().map(|i| i.name).collect();
        assert_eq!(infos.len(), 82, "duplicate INFO entry");
        assert_eq!(catalog, infos, "INFO must cover exactly the catalog");
    }

    /// The README support matrix must be the generated block, byte for
    /// byte, between its markers — regenerate with
    /// `cargo run -p openui-rune --bin coverage` after classification
    /// changes. This keeps the published counts honest by construction.
    #[test]
    fn readme_coverage_block_matches_generated() {
        let readme_path = format!("{}/../../README.md", env!("CARGO_MANIFEST_DIR"));
        let readme = std::fs::read_to_string(&readme_path)
            .unwrap_or_else(|e| panic!("read {readme_path}: {e}"))
            .replace("\r\n", "\n");
        let start = "<!-- coverage:generated:start -->";
        let end = "<!-- coverage:generated:end -->";
        let block = readme
            .split_once(start)
            .and_then(|(_, rest)| rest.split_once(end).map(|(b, _)| b))
            .unwrap_or_else(|| panic!("README missing coverage markers:\n{readme_path}"));
        let owned = super::demo_sources::read();
        let scenes: Vec<(&str, &str)> = owned
            .iter()
            .map(|(t, s)| (t.as_str(), s.as_str()))
            .collect();
        assert_eq!(
            block.trim(),
            coverage_markdown_with_scenes(&scenes).trim(),
            "README coverage block is stale; regenerate with \
             `cargo run -q -p openui-rune --bin coverage` and splice \
             between the coverage markers"
        );
        // The gallery component list is generated the same way.
        let gstart = "<!-- gallery:generated:start -->";
        let gend = "<!-- gallery:generated:end -->";
        let gblock = readme
            .split_once(gstart)
            .and_then(|(_, rest)| rest.split_once(gend).map(|(b, _)| b))
            .unwrap_or_else(|| panic!("README missing gallery markers:\n{readme_path}"));
        let gallery_src = &owned[2].1;
        assert_eq!(
            gblock.trim(),
            gallery_markdown(gallery_src).trim(),
            "README gallery block is stale; regenerate with \
             `cargo run -q -p openui-rune --bin coverage -- --readme README.md`"
        );
    }

    #[test]
    fn diagnostic_set_is_empty() {
        let diag: HashSet<&str> = INFO
            .iter()
            .filter(|i| i.support == Support::Diagnostic)
            .map(|i| i.name)
            .collect();
        let expected: HashSet<&str> = HashSet::new();
        assert_eq!(diag, expected);
    }

    /// Deterministic catalog/prop-derived audit: supported props must be
    /// real schema props of the pinned library, and a Native claim must
    /// cover every schema prop. Partial/ViaParent must name their gaps.
    #[test]
    fn supported_props_match_pinned_schema() {
        let lib: serde_json::Value =
            serde_json::from_str(crate::LIBRARY_JSON).expect("library.json parses");
        let defs = lib["schema"]["$defs"]
            .as_object()
            .expect("schema $defs present");
        for entry in INFO {
            let schema = defs
                .get(entry.name)
                .unwrap_or_else(|| panic!("{} missing from library.json schema", entry.name));
            let schema_props: HashSet<&str> = schema["properties"]
                .as_object()
                .expect("properties object")
                .keys()
                .map(|k| k.as_str())
                .collect();
            for p in entry.props {
                assert!(
                    schema_props.contains(p),
                    "{}: supported prop {p} is not in the pinned schema",
                    entry.name
                );
            }
            match entry.support {
                Support::Native => {
                    let supported: HashSet<&str> = entry.props.iter().copied().collect();
                    assert_eq!(
                        supported,
                        schema_props,
                        "{}: Native must support every schema prop (missing: {:?})",
                        entry.name,
                        schema_props.difference(&supported).collect::<Vec<_>>()
                    );
                }
                Support::Partial => {
                    assert!(
                        !entry.notes.is_empty(),
                        "{}: Partial must name its gaps",
                        entry.name
                    );
                }
                Support::Diagnostic | Support::ViaParent => {
                    assert!(
                        entry.props.is_empty(),
                        "{}: {:?} must not claim supported props",
                        entry.name,
                        entry.support
                    );
                }
            }
        }
    }
}
