//! Deterministic system-prompt generation from a LibrarySpec
//! (spec/prompt.md §4–§5). The prompt is a pure function of the library
//! and [`PromptOptions`]: the same inputs give byte-identical output on
//! every platform (§4.1). Section order follows §4.4; the prompt teaches
//! only what the options enable (§1: it MUST NOT teach features the
//! target client does not support).

use openui_lang::library::{Kind, Library};
use serde_json::Value as J;

/// One host tool the model may use through `Query`/`Mutation` (§4.2).
#[derive(Clone, Debug, Default)]
pub struct ToolSpec {
    pub name: String,
    pub description: Option<String>,
    pub input_schema: Option<J>,
    pub output_schema: Option<J>,
}

/// Prompt generation options (§4.2). `None` booleans take the §4.2
/// defaults: `toolCalls` on when tools are given, `bindings` on when
/// tool calls are on, built-in functions listed when either is on.
#[derive(Clone, Debug, Default)]
pub struct PromptOptions {
    pub preamble: Option<String>,
    pub tool_calls: Option<bool>,
    pub bindings: Option<bool>,
    pub builtin_functions: bool,
    pub edit_mode: bool,
    pub inline_mode: bool,
    pub tools: Vec<ToolSpec>,
    pub examples: Vec<String>,
    pub additional_rules: Vec<String>,
}

impl PromptOptions {
    fn tool_calls_on(&self) -> bool {
        self.tool_calls.unwrap_or(!self.tools.is_empty())
    }
    fn bindings_on(&self) -> bool {
        self.bindings.unwrap_or(self.tool_calls_on())
    }
    fn builtins_on(&self) -> bool {
        self.builtin_functions || self.tool_calls_on() || self.bindings_on()
    }
}

const PREAMBLE: &str = "You are an AI assistant that responds using openui-lang, a declarative UI language. Your ENTIRE response must be valid openui-lang code — no markdown, no explanations, just openui-lang.";

fn type_str(schema: &J) -> String {
    match schema.get("type").and_then(J::as_str) {
        Some("string") => match schema.get("enum").and_then(J::as_array) {
            Some(vals) => vals
                .iter()
                .filter_map(J::as_str)
                .map(|v| format!("\"{v}\""))
                .collect::<Vec<_>>()
                .join(" | "),
            None => "string".into(),
        },
        Some("number" | "integer") => "number".into(),
        Some("boolean") => "boolean".into(),
        Some("array") => match schema.get("items") {
            Some(items) => format!("{}[]", type_str(items)),
            None => "any[]".into(),
        },
        Some("object") => match schema.get("properties").and_then(J::as_object) {
            Some(props) if !props.is_empty() => {
                let required: Vec<&str> = schema
                    .get("required")
                    .and_then(J::as_array)
                    .map(|r| r.iter().filter_map(J::as_str).collect())
                    .unwrap_or_default();
                let fields: Vec<String> = props
                    .iter()
                    .map(|(k, v)| {
                        let opt = if required.contains(&k.as_str()) {
                            ""
                        } else {
                            "?"
                        };
                        format!("{k}{opt}: {}", type_str(v))
                    })
                    .collect();
                format!("{{{}}}", fields.join(", "))
            }
            _ => "object".into(),
        },
        _ => match schema.get("enum").and_then(J::as_array) {
            Some(vals) if !vals.is_empty() => vals
                .iter()
                .filter_map(J::as_str)
                .map(|v| format!("\"{v}\""))
                .collect::<Vec<_>>()
                .join(" | "),
            _ => "any".into(),
        },
    }
}

/// One `Name(p: type, q?: type) → ret` line rebuilt from schema params
/// (prompt.md §5.1), used when the spec carries no signature (§2.4).
fn rebuilt_signature(name: &str, def: &openui_lang::library::CallDef, is_action: bool) -> String {
    let params: Vec<String> = def
        .params
        .iter()
        .map(|p| {
            let t = p
                .schema
                .as_ref()
                .map(type_str)
                .unwrap_or_else(|| "any".into());
            let bind = if p.bindable {
                format!("$binding<{t}>")
            } else {
                t
            };
            let opt = if p.required { "" } else { "?" };
            format!("{}{opt}: {bind}", p.name)
        })
        .collect();
    let mut line = format!("{name}({})", params.join(", "));
    if !is_action && let Some(ret) = &def.returns {
        line.push_str(&format!(" → {}", type_str(ret)));
    }
    line
}

fn syntax_rules(root_name: &str, bindings: bool, expressions: bool) -> String {
    let mut lines = vec![
        "## Syntax Rules".to_string(),
        String::new(),
        "1. Each statement is on its own line: `identifier = Expression`".into(),
        format!("2. `root` is the entry point — every program must define `root = {root_name}(...)`"),
        "3. Expressions are: strings (\"...\"), numbers, booleans (true/false), null, arrays ([...]), objects ({...}), or component calls TypeName(arg1, arg2, ...)".into(),
        "4. Use references for readability: define `name = ...` on one line, then use `name` later".into(),
        "5. EVERY variable (except root) MUST be referenced by at least one other variable. Unreferenced variables are silently dropped and will NOT render.".into(),
        "6. Arguments are POSITIONAL (order matters, not names). Colon syntax is NOT supported.".into(),
        "7. Optional arguments can be omitted from the end".into(),
    ];
    let mut n = 8;
    if bindings {
        lines.push(format!(
            "{n}. Declare mutable state with `$varName = defaultValue`. Components marked with `$binding` can read/write these. Undeclared $variables are auto-created with null default."
        ));
        n += 1;
    }
    if expressions {
        for rule in [
            "String concatenation: `\"text\" + $var + \"more\"`",
            "Dot member access: `query.field` reads a field; on arrays it extracts that field from every element",
            "Index access: `arr[0]`, `data[index]`",
            "Arithmetic operators: +, -, *, /, % (work on numbers; + is string concat when either side is a string)",
            "Comparison: ==, !=, >, <, >=, <=",
            "Logical: &&, ||, ! (prefix)",
            "Ternary: `condition ? valueIfTrue : valueIfFalse`",
            "Parentheses for grouping: `(a + b) * c`",
        ] {
            lines.push(format!("{n}. {rule}"));
            n += 1;
        }
    }
    lines.push("- Strings use double quotes with backslash escaping".into());
    lines.join("\n")
}

fn builtin_function_lines() -> Vec<String> {
    // §3.4 signatures, in spec order (name, params, returns).
    let defs: [(&str, &str, &str); 14] = [
        ("Count", "array: any[]", "number"),
        ("First", "array: any[]", "any"),
        ("Last", "array: any[]", "any"),
        ("Sum", "numbers: any[]", "number"),
        ("Avg", "numbers: any[]", "number"),
        ("Min", "numbers: any[]", "number"),
        ("Max", "numbers: any[]", "number"),
        (
            "Filter",
            "array: any[], field?: string, operator?: string, value?: any",
            "any[]",
        ),
        (
            "Sort",
            "array: any[], field?: string, direction?: string",
            "any[]",
        ),
        (
            "Round",
            "number: number | number[], decimals?: number",
            "number | number[]",
        ),
        ("Abs", "number: number | number[]", "number | number[]"),
        ("Floor", "number: number | number[]", "number | number[]"),
        ("Ceil", "number: number | number[]", "number | number[]"),
        (
            "Each",
            "array: any[], varName: string, template: any",
            "any[]",
        ),
    ];
    defs.iter()
        .map(|(n, p, r)| format!("@{n}({p}) → {r}"))
        .collect()
}

fn custom_call_lines(lib: &Library, kind: Kind) -> Vec<String> {
    lib.calls
        .iter()
        .filter(|(_, d)| !d.builtin && d.kind == kind)
        .map(|(name, d)| {
            let spec_sig = lib.spec.get(match kind {
                Kind::Function => "functions",
                Kind::Action => "actions",
            });
            let sig = spec_sig
                .and_then(|f| f.get(name.as_str()))
                .and_then(|f| f.get("signature"))
                .and_then(|s| s.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| rebuilt_signature(name, d, kind == Kind::Action));
            let desc = spec_sig
                .and_then(|f| f.get(name.as_str()))
                .and_then(|f| f.get("description"))
                .and_then(|s| s.as_str());
            match desc {
                Some(desc) if !desc.is_empty() => format!("@{sig} — {desc}"),
                _ => format!("@{sig}"),
            }
        })
        .collect()
}

fn component_lines(lib: &Library) -> Vec<String> {
    // §4.4: components in library order; componentGroups split into
    // titled sections, the rest under "Other" when groups exist.
    let groups: Vec<J> = lib
        .spec
        .get("componentGroups")
        .and_then(|g| g.as_array())
        .map(|a| a.iter().map(|o| o.to_json()).collect())
        .unwrap_or_default();
    let line = |name: &str, comp: &openui_lang::library::Component| -> String {
        let sig = if comp.signature.is_empty() {
            // Rebuild from schema params (§2.4).
            let params: Vec<String> = comp
                .params
                .iter()
                .map(|p| {
                    format!(
                        "{}{}: {}",
                        p.name,
                        if p.required { "" } else { "?" },
                        p.schema
                            .as_ref()
                            .map(type_str)
                            .unwrap_or_else(|| "any".into())
                    )
                })
                .collect();
            format!("{}({})", name, params.join(", "))
        } else {
            comp.signature.clone()
        };
        if comp.description.is_empty() {
            sig
        } else {
            format!("{sig} — {}", comp.description)
        }
    };
    let mut out = vec!["## Component Signatures".to_string()];
    if groups.is_empty() {
        for (name, comp) in &lib.components {
            out.push(line(name, comp));
        }
        return out;
    }
    let mut grouped: Vec<&str> = Vec::new();
    for g in &groups {
        let gname = g.get("name").and_then(J::as_str).unwrap_or("");
        out.push(String::new());
        out.push(format!("### {gname}"));
        if let Some(notes) = g.get("notes").and_then(J::as_array) {
            for note in notes.iter().filter_map(J::as_str) {
                out.push(note.to_string());
            }
        }
        if let Some(members) = g.get("components").and_then(J::as_array) {
            for m in members.iter().filter_map(J::as_str) {
                grouped.push(m);
                if let Some(comp) = lib.components.get(m) {
                    out.push(line(m, comp));
                }
            }
        }
    }
    let rest: Vec<(&String, &openui_lang::library::Component)> = lib
        .components
        .iter()
        .filter(|(name, _)| !grouped.contains(&name.as_str()))
        .collect();
    if !rest.is_empty() {
        out.push(String::new());
        out.push("### Other".into());
        for (name, comp) in rest {
            out.push(line(name, comp));
        }
    }
    out
}

fn tools_section(tools: &[ToolSpec]) -> String {
    let mut lines = vec!["## Available Tools".to_string(), String::new()];
    for t in tools {
        match (&t.description, &t.input_schema, &t.output_schema) {
            (Some(d), Some(i), Some(o)) => {
                lines.push(format!("### {}", t.name));
                lines.push(d.clone());
                lines.push(format!("Input schema: {}", compact(i)));
                lines.push(format!("Output schema: {}", compact(o)));
            }
            _ => lines.push(format!("- `{}`", t.name)),
        }
    }
    lines.join("\n")
}

fn compact(v: &J) -> String {
    v.to_string()
}

fn default_for_schema(schema: &J) -> J {
    match schema.get("type").and_then(J::as_str) {
        Some("string") => J::String(String::new()),
        Some("number" | "integer") => J::from(0),
        Some("boolean") => J::Bool(false),
        Some("array") => J::Array(Vec::new()),
        Some("object") => match schema.get("properties").and_then(J::as_object) {
            Some(props) => J::Object(
                props
                    .iter()
                    .map(|(k, v)| (k.clone(), default_for_schema(v)))
                    .collect(),
            ),
            None => J::Object(Default::default()),
        },
        _ => J::Null,
    }
}

/// Generates the system prompt for `lib` under `opts` (prompt.md §4).
/// Deterministic: same library + options give byte-identical text.
pub fn generate_system_prompt(lib: &Library, opts: &PromptOptions) -> String {
    let tool_calls = opts.tool_calls_on();
    let bindings = opts.bindings_on();
    let root_name = lib.root.clone().unwrap_or_else(|| "Stack".into());
    let mut parts: Vec<String> = Vec::new();

    if let Some(preamble) = &opts.preamble {
        parts.push(preamble.clone());
    } else {
        parts.push(PREAMBLE.into());
    }
    parts.push(syntax_rules(&root_name, bindings, tool_calls || bindings));
    parts.push(component_lines(lib).join("\n"));

    let customs = custom_call_lines(lib, Kind::Function);
    if opts.builtins_on() || !customs.is_empty() {
        let mut lines: Vec<String> = Vec::new();
        if opts.builtins_on() {
            lines.extend(builtin_function_lines());
        }
        // Custom functions print whenever the library has any (§4.2),
        // next to the built-ins.
        lines.extend(customs);
        parts.push(format!(
            "## Built-in Functions\n\nData functions prefixed with `@` to distinguish from components. These are the ONLY functions available — do NOT invent new ones.\nUse @-prefixed built-in functions (@Count, @Sum, @Avg, @Min, @Max, @Round) on {}.\n\n{}",
            if tool_calls { "Query results" } else { "data" },
            lines.join("\n")
        ));
    }

    if tool_calls {
        parts.push("## Query — Live Data Fetching\n\nFetch data from available tools. Returns defaults instantly, swaps in real data when it arrives.\n\n```\nmetrics = Query(\"tool_name\", {arg1: value, arg2: $binding}, {defaultField: 0, defaultData: []}, refreshInterval?)\n```\n\n- First arg: tool name (string)\n- Second arg: arguments object (may reference $bindings — re-fetches automatically on change)\n- Third arg: default data (rendered immediately before fetch resolves)\n- Fourth arg (optional): refresh interval in seconds (e.g. 30 for auto-refresh every 30s)\n- Use dot access on results: metrics.totalEvents, metrics.data.day (array pluck)\n- Query results must use regular identifiers: `metrics = Query(...)`, NOT `$metrics = Query(...)`\n- Manual refresh: `Button(\"Refresh\", Action([@Run(query1), @Run(query2)]), \"secondary\")` — re-fetches the listed queries".into());
        parts.push("## Mutation — Write Operations\n\nExecute state-changing tool calls (create, update, delete). Unlike Query (auto-fetches on render), Mutation fires only on button click via Action.\n\n```\nresult = Mutation(\"tool_name\", {arg1: $binding, arg2: \"value\"})\n```\n\n- First arg: tool name (string)\n- Second arg: arguments object (evaluated with current $binding values at click time)\n- result.status: \"idle\" | \"loading\" | \"success\" | \"error\"\n- result.data: tool response on success\n- result.error: error message on failure\n- Mutation results use regular identifiers: `result = Mutation(...)`, NOT `$result`".into());
    }

    // Action steps: built-ins gated by capability, custom actions listed
    // with them (§2.5, §4.2).
    let mut steps: Vec<String> = Vec::new();
    if tool_calls {
        steps.push(step_line("Run", "ref: Query | Mutation"));
    }
    steps.push(step_line("ToAssistant", "message: string, context?: any"));
    steps.push(step_line("OpenUrl", "url: string"));
    if bindings {
        steps.push(step_line("Set", "variable: $binding, value: any"));
        steps.push(step_line("Reset", "variable: $binding[]"));
    }
    steps.extend(custom_call_lines(lib, Kind::Action));
    {
        parts.push(format!(
            "## Action — Button Behavior\n\nAn action wires a button click to operations. Pass one @-prefixed step bare, e.g. Button(\"Ask\", @ToAssistant(\"Tell me more\")). Put several steps in Action([...]). Steps execute in order.\nButtons without an action automatically send their label to the assistant (equivalent to @ToAssistant(label)).\n\nAvailable steps:\n{}",
            steps.join("\n")
        ));
    }

    if tool_calls && !opts.tools.is_empty() {
        parts.push(tools_section(&opts.tools));
        // Default-values hint per tool output schema, so the model writes
        // Query defaults that match the real shape.
        let mut hints: Vec<String> = Vec::new();
        for t in &opts.tools {
            if let Some(out) = &t.output_schema {
                hints.push(format!("{} default: {}", t.name, default_for_schema(out)));
            }
        }
        if !hints.is_empty() {
            parts.push(format!(
                "### Default values for Query results\n\n{}",
                hints.join("\n")
            ));
        }
    }

    parts.push(format!(
        "## Hoisting & Streaming (CRITICAL)\n\nopenui-lang supports hoisting: a reference can be used BEFORE it is defined. The parser resolves all references after the full input is parsed.\n\nDuring streaming, the output is re-parsed on every chunk. Undefined references are temporarily unresolved and appear once their definitions stream in.\n\n**Recommended statement order for optimal streaming:**\n1. `root = {root_name}(...)` — UI shell appears immediately\n2. Component definitions — fill in with data already available\n3. Data values — leaf content last\n\nAlways write the root statement first so the UI shell appears immediately."
    ));

    if opts.edit_mode {
        parts.push("## Edit Mode\n\nThe runtime merges by statement name: same name = replace, new name = append.\nOutput ONLY statements that changed or are new. Everything else is kept automatically.\n\n### Delete\nTop-level `name = null` deletes a statement. To remove a component, re-declare its parent without it.\n\n### Rules\n- Reuse existing statement names exactly — do not rename\n- Do NOT re-emit unchanged statements — the runtime keeps them\n- NEVER output the entire program as a patch. Only output what actually changes".into());
    }
    if opts.inline_mode {
        parts.push("## Inline Mode\n\nYou are in inline mode. Wrap openui-lang code in triple-backtick fences when the user wants to CREATE or CHANGE the UI. When the user asks a QUESTION, respond with plain text only — NO code. The parser extracts code from fences automatically. Text outside fences is shown as chat.".into());
    }
    if !opts.examples.is_empty() {
        parts.push(format!("## Examples\n\n{}", opts.examples.join("\n\n")));
    }
    if !opts.additional_rules.is_empty() {
        parts.push(format!(
            "## Additional Rules\n\n{}",
            opts.additional_rules.join("\n")
        ));
    }

    // §4.1: deterministic join — no timestamps, no map-order surprises
    // (Library preserves spec key order throughout).
    parts.join("\n\n")
}

fn step_line(name: &str, params: &str) -> String {
    format!("@{name}({params})")
}

/// [`generate_system_prompt`] from LibrarySpec JSON text.
pub fn generate_system_prompt_for_spec(
    spec: &str,
    opts: &PromptOptions,
) -> Result<String, serde_json::Error> {
    let lib = Library::from_text(spec)?;
    Ok(generate_system_prompt(&lib, opts))
}
