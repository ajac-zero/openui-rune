//! Component support registry: the honest denominator.
//!
//! The catalog has 82 registered names (derived from the pinned upstream
//! `openuiLibrary.tsx`; the three `*Condensed` chart registrations resolve
//! to `BarChart`/`LineChart`/`AreaChart`). Each name is classified exactly
//! once. Only [`Support::Native`] counts as supported; a generic fallback
//! label is a [`Support::Diagnostic`], never support.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    /// Rendered natively in Rune with real behavior for its props.
    Native,
    /// Rendered, but a named subset of behavior (see notes in README matrix).
    Partial,
    /// Not rendered as the real component: an honest diagnostic placeholder
    /// naming the component is shown instead.
    Diagnostic,
}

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

/// Names the renderer draws with real native behavior.
const NATIVE: &[&str] = &[
    "Card",
    "CardHeader",
    "TextContent",
    "Callout",
    "TextCallout",
    "CodeBlock",
    "InlineHeader",
    "Table",
    "Col",
    "BarChart",
    "LineChart",
    "AreaChart",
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
    "Slider",
    "CheckBoxGroup",
    "CheckBoxItem",
    "RadioGroup",
    "RadioItem",
    "SwitchGroup",
    "SwitchItem",
    "Chips",
    "ChipItem",
    "OptionCards",
    "OptionCard",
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
    "EntityList",
    "ListBlock",
    "ListItem",
    "Text",
    "BoldText",
    "IconText",
    "MetricIndicatorInline",
    "MetricIndicatorWithStrikethrough",
    "SnippetCardBlock",
    "SnippetCardItem",
    "OverviewCardBlock",
    "OverviewCardItem",
    "ContextCardBlock",
    "ContextCardItem",
    "CompositeCardBlock",
    "CompositeCardItem",
    "VisualCardBlock",
    "VisualCardItem",
    "Modal",
];

/// Rendered with a named subset (details in the README support matrix).
const PARTIAL: &[&str] = &[
    "MarkDownRenderer", // plain wrapped text; markdown syntax is not parsed
    "EditableTable",    // grid with editable text cells; no column-type editors
    "RadarChart",       // polygon outline; no axis labels beyond series legend
    "DatePicker",       // text field (YYYY-MM-DD); no calendar picker
    "Icon",             // kebab-name chip; no lucide glyph rendering
    "Image",            // labelled placeholder; remote images are not fetched
    "ImageBlock",
    "ImageGallery",
    "ImageText",
    "ImageTextLarge",
];

pub fn support(name: &str) -> Support {
    if NATIVE.contains(&name) {
        Support::Native
    } else if PARTIAL.contains(&name) {
        Support::Partial
    } else {
        Support::Diagnostic
    }
}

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
mod tests {
    use super::*;

    #[test]
    fn catalog_is_82_and_classified_once() {
        assert_eq!(CATALOG.len(), 82);
        let mut seen = std::collections::HashSet::new();
        for n in CATALOG {
            assert!(seen.insert(*n), "duplicate {n}");
        }
        assert_eq!(NATIVE.len() + PARTIAL.len(), 82);
        for n in CATALOG {
            assert_ne!(support(n), Support::Diagnostic, "{n} unclassified");
        }
    }
}
