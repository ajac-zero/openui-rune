// Keyless native example for custom library functions (spec §3.6):
// the host app extends the bundled LibrarySpec with two pure,
// synchronous functions and registers their implementations on the
// controller. The model-facing program calls them like built-ins;
// typing in the bound Input re-evaluates `@WordCount` live. This
// example is a test fixture, not a navigable scene.

use std::sync::Arc;

use openui_lang::{Library, Value};

/// The scene's LibrarySpec: bundled catalog plus `Percent` and
/// `WordCount` declarations. String-injected to preserve key order
/// (positional argument order, prompt.md §2.3).
pub fn library_json() -> String {
    openui_rune::LIBRARY_JSON.replacen(
        "\"functions\": {}",
        "\"functions\": {\"Percent\": {\"description\": \"Format part / total as a percentage string\", \"params\": {\"type\": \"object\", \"properties\": {\"part\": {\"type\": \"number\"}, \"total\": {\"type\": \"number\"}}, \"required\": [\"part\", \"total\"]}, \"returns\": {\"type\": \"string\"}}, \"WordCount\": {\"description\": \"Count whitespace-separated words in text\", \"params\": {\"type\": \"object\", \"properties\": {\"text\": {\"type\": \"string\"}}, \"required\": [\"text\"]}, \"returns\": {\"type\": \"number\"}}}",
        1,
    )
}

/// Registers the host implementations on `c` (spec §3.6: pure and
/// synchronous; checked arguments keyed by param name).
pub fn register_host_functions(c: &mut openui_rune::Controller) {
    c.register_function("Percent", |args| {
        let num = |k: &str| match args.get(k) {
            Some(Value::Num(n)) => *n,
            _ => 0.0,
        };
        let (part, total) = (num("part"), num("total"));
        let pct = if total == 0.0 {
            0.0
        } else {
            part / total * 100.0
        };
        Ok(Value::Str(format!("{pct:.1}%")))
    })
    .expect("Percent is declared in the scene library");
    c.register_function("WordCount", |args| {
        let text = match args.get("text") {
            Some(Value::Str(s)) => s.as_str(),
            _ => "",
        };
        Ok(Value::Num(text.split_whitespace().count() as f64))
    })
    .expect("WordCount is declared in the scene library");
}

/// A controller for this scene: extended library + registrations.
pub fn controller() -> openui_rune::Controller {
    let lib = Arc::new(Library::from_text(&library_json()).expect("scene library parses"));
    let mut c = openui_rune::Controller::with_library(lib);
    register_host_functions(&mut c);
    c
}

/// Test program exercising host functions.
pub const FUNCTIONS_PROGRAM: &str = r#"
$sentence = "OpenUI functions run on the host"
$done = 3
$total = 4
root = Stack([card], "column", "m")
card = Card([title, pct, words, editor, scores])
title = CardHeader("Host functions · spec §3.6", "Custom pure functions registered by this app — edit the sentence and the word count follows")
pct = TextContent("Completion: " + @Percent($done, $total), "default")
words = TextContent("Words in the sentence below: " + @WordCount($sentence), "default")
editor = Input("sentence", "Type a sentence…", "text", null, $sentence)
scores = TextContent("Rounded scores total: " + @Round(@Sum(@Round([87.26, 92.55], 1)), 1), "default")
"#;

/// Incremental edit for the functions scene: progress completes.
pub const FUNCTIONS_EDIT_PATCH: &str = r#"
$done = 4
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_and_word_count_evaluate_through_the_controller() {
        let mut c = controller();
        c.set_source(FUNCTIONS_PROGRAM, true);
        assert!(
            c.problems()
                .iter()
                .filter(|p| !p.warning)
                .all(|p| p.code != "runtime-error"),
            "{:?}",
            c.problems()
        );
        let json = format!("{:?}", c.tree().expect("tree"));
        assert!(json.contains("75.0%"), "{json}");
        assert!(
            json.contains("below: 6"),
            "word count of the default sentence: {json}"
        );
        assert!(json.contains("179.9"), "list maths over @Round: {json}");
        c.apply_edit(FUNCTIONS_EDIT_PATCH);
        assert!(format!("{:?}", c.tree()).contains("100.0%"));
    }
}
