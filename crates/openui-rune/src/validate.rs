//! LibrarySpec validation (spec/prompt.md §2/§3).
//!
//! `Library::from_text` (vendored runtime) parses a LibrarySpec
//! without policing its definition rules. This module is the checked
//! entrypoint for hosts that want them enforced on load. Error
//! strings carry the upstream validator's codes
//! (`validateChatLibrary`, lang-core at thesysdev/openui@d347e54):
//! `invalid-shape`, `root-not-found`, `unresolved-ref`,
//! `unknown-group-component`, `invalid-required` — plus §3.1 name
//! rules the upstream *definition-time* API enforces
//! (`defineComponent`/`defineFunction`/`defineAction`):
//!
//! - component names start uppercase and match the identifier rule;
//!   custom function/action names likewise (§3.1);
//! - no component named `Query`, `Mutation`, or `Action`, and no
//!   built-in name used for a component, function, or action (§3.1,
//!   language.md §1.3);
//! - a name is used by at most one kind (component/function/action).
//!
//! Required-before-optional ordering (§3.1) is reported separately by
//! [`param_order_warnings`], not as an error: upstream's structural
//! validator does not check it, and upstream's own catalog violates
//! it (e.g. `SwitchItem(label?, description?, name, …)`), so treating
//! it as fatal would reject the authoritative library.
//!
//! Scope rationale (extend/toSpec): `library.extend()` and
//! `library.toSpec()`/`toJSONSchema()` (prompt.md §2.7/§2.8) are
//! TypeScript *authoring* APIs that build a LibrarySpec from zod
//! definitions. This crate is a client/renderer: its input is the
//! finished LibrarySpec document (§2.7's output), and §3's rules are
//! the requirements on that document. Authoring a spec is out of
//! scope here; validating the authored document is in scope.

use openui_lang::library::{Kind, Library, Param, is_builtin, is_reserved};
use openui_lang::ordered::OJ;

fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_uppercase_name(name: &str) -> bool {
    is_identifier(name) && name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
}

fn collect_ref_issues(node: &OJ, path: &str, def_names: &[String], errors: &mut Vec<String>) {
    match node {
        OJ::List(items) => {
            for (i, item) in items.iter().enumerate() {
                collect_ref_issues(item, &format!("{path}/{i}"), def_names, errors);
            }
        }
        OJ::Obj(map) => {
            if let Some(OJ::Str(r)) = map.get("$ref") {
                let ok = r
                    .strip_prefix("#/$defs/")
                    .is_some_and(|n| def_names.iter().any(|d| d == n));
                if !ok {
                    errors.push(format!(
                        "unresolved-ref: Unresolvable $ref \"{r}\" at {path} — refs must be \"#/$defs/<name>\" pointing at a component in $defs."
                    ));
                }
            }
            for (k, v) in map {
                if k != "$ref" {
                    collect_ref_issues(v, &format!("{path}/{k}"), def_names, errors);
                }
            }
        }
        _ => {}
    }
}

/// §3.1 ordering warnings (see module docs for why these are not errors).
pub fn param_order_warnings(lib: &Library) -> Vec<String> {
    fn check(kind: &str, name: &str, params: &[Param], out: &mut Vec<String>) {
        let mut seen_optional = false;
        for p in params {
            let optional = !p.required || p.default.is_some();
            if optional {
                seen_optional = true;
            } else if seen_optional {
                out.push(format!(
                    "{kind} {name}: required param \"{}\" comes after an optional param (§3.1 ordering guidance)",
                    p.name
                ));
                return;
            }
        }
    }
    let mut out = Vec::new();
    for (name, comp) in &lib.components {
        check("component", name, &comp.params, &mut out);
    }
    for (name, call) in &lib.calls {
        if !call.builtin {
            let kind = match call.kind {
                Kind::Function => "function",
                Kind::Action => "action",
            };
            check(kind, name, &call.params, &mut out);
        }
    }
    out
}

fn validate_root(spec: &OJ, def_names: &[String], errors: &mut Vec<String>) {
    // Raw root shape (upstream validateChatLibrary): the compiled
    // `Library.root` silently normalizes a non-string root to None,
    // so check `lib.spec` directly — `root: 123` must not pass.
    match spec.get("root") {
        Some(OJ::Str(root)) if !root.is_empty() => {
            if !def_names.contains(root) {
                errors.push(format!(
                    "root-not-found: Root component \"{root}\" was not found in schema.$defs. Available components: {}.",
                    def_names.join(", ")
                ));
            }
        }
        Some(_) => {
            errors.push(
                "invalid-shape: chatLibrary.root, when present, must be a non-empty string.".into(),
            );
        }
        None => {}
    }
}

fn validate_defs(
    defs: &indexmap::IndexMap<String, OJ>,
    def_names: &[String],
    errors: &mut Vec<String>,
) {
    let empty = indexmap::IndexMap::new();
    for (name, def) in defs {
        let def_path = format!("$defs/{name}");
        if def.as_object().is_none() {
            errors.push(format!(
                "invalid-shape: {def_path} must be an object component schema."
            ));
            continue;
        }
        // Upstream checks `required` against properties (empty when
        // absent, e.g. a data shape naming required fields).
        let prop_map = match def.get("properties") {
            None => &empty,
            Some(props) => match props.as_object() {
                Some(m) => m,
                None => {
                    errors.push(format!(
                        "invalid-shape: {def_path}/properties must be an object."
                    ));
                    &empty
                }
            },
        };
        validate_def_required(def, &def_path, prop_map, errors);
        // Refs anywhere in the def (not only properties): a bad $ref in
        // items/additionalProperties/a sibling key is still unresolved.
        collect_ref_issues(def, &def_path, def_names, errors);
    }
}

fn validate_def_required(
    def: &OJ,
    def_path: &str,
    prop_map: &indexmap::IndexMap<String, OJ>,
    errors: &mut Vec<String>,
) {
    let Some(required) = def.get("required") else {
        return;
    };
    match required.as_array() {
        Some(items) if items.iter().all(|i| i.as_str().is_some()) => {
            for r in items.iter().filter_map(OJ::as_str) {
                if !prop_map.contains_key(r) {
                    errors.push(format!(
                        "invalid-required: {def_path} lists required property \"{r}\" that is not in properties."
                    ));
                }
            }
        }
        _ => errors.push(format!(
            "invalid-required: {def_path}/required must be an array of property names."
        )),
    }
}

fn validate_component_groups(spec: &OJ, def_names: &[String], errors: &mut Vec<String>) {
    // Raw group shapes (upstream validateChatLibrary): a non-array
    // `componentGroups` must not be silently ignored.
    const SHAPE_ERR: &str = "invalid-shape: Each componentGroups entry must be {name: string, components: string[], notes?: string[]}.";
    match spec.get("componentGroups") {
        None => {}
        Some(OJ::List(groups)) => {
            for g in groups {
                let Some(gmap) = g.as_object() else {
                    errors.push(SHAPE_ERR.into());
                    continue;
                };
                let gname = gmap.get("name").and_then(OJ::as_str);
                let members = gmap.get("components").and_then(OJ::as_array);
                let notes_ok = match gmap.get("notes") {
                    None => true,
                    Some(OJ::List(notes)) => notes.iter().all(|n| n.as_str().is_some()),
                    Some(_) => false,
                };
                let (Some(gname), Some(members)) = (gname, members) else {
                    errors.push(SHAPE_ERR.into());
                    continue;
                };
                if !notes_ok {
                    errors.push(SHAPE_ERR.into());
                    continue;
                }
                for m in members {
                    match m.as_str() {
                        Some(name) if def_names.iter().any(|d| d == name) => {}
                        other => errors.push(format!(
                            "unknown-group-component: Component group \"{}\" references unknown component \"{}\".",
                            gname,
                            other.map(str::to_string).unwrap_or_else(|| m.to_json().to_string())
                        )),
                    }
                }
            }
        }
        Some(_) => {
            errors.push(
                "invalid-shape: Each componentGroups entry must be {name: string, components: string[], notes?: string[]} (componentGroups must be an array).".into(),
            );
        }
    }
}

fn raw_schema_names(schema: &OJ, key: &str, errors: &mut Vec<String>) -> Vec<String> {
    match schema.get(key) {
        None => Vec::new(),
        Some(v) => match v.as_object() {
            Some(map) => map.keys().cloned().collect(),
            None => {
                errors.push(format!(
                    "invalid-shape: schema.{key} must be an object keyed by name."
                ));
                Vec::new()
            }
        },
    }
}

/// §3.1 name rules (definition-time in upstream tooling), checked on
/// the raw schema maps. Compiled `lib.calls` cannot detect a name
/// declared as both function and action (the later insert overwrites
/// the earlier), so intersections come from the spec.
fn validate_symbol_names(
    component_names: &[String],
    function_names: &[String],
    action_names: &[String],
    errors: &mut Vec<String>,
) {
    for name in component_names {
        if !is_uppercase_name(name) {
            errors.push(format!("invalid-name: component \"{name}\" must start with an uppercase letter and match the identifier rule (§3.1)"));
        }
        if is_reserved(name) || name == "Action" {
            errors.push(format!(
                "invalid-name: component \"{name}\" uses a reserved call form (§3.1)"
            ));
        }
        if is_builtin(name) {
            errors.push(format!(
                "invalid-name: component \"{name}\" uses a built-in name (§3.1)"
            ));
        }
    }
    for (kind, names) in [("function", function_names), ("action", action_names)] {
        for name in names {
            if !is_uppercase_name(name) {
                errors.push(format!("invalid-name: {kind} \"{name}\" must start with an uppercase letter and match the identifier rule (§3.1)"));
            }
            if is_reserved(name) || is_builtin(name) {
                errors.push(format!(
                    "invalid-name: {kind} \"{name}\" uses a reserved or built-in name (§3.1)"
                ));
            }
            if component_names.contains(name) {
                errors.push(format!(
                    "duplicate-name: {kind} \"{name}\" duplicates a component name"
                ));
            }
        }
    }
    for name in function_names {
        if action_names.contains(name) {
            errors.push(format!(
                "duplicate-name: \"{name}\" is declared as both a function and an action"
            ));
        }
    }
}

/// Function/action entry shapes and `$ref` targets inside them
/// (params/returns are schema too; a bad `$ref` there is unresolved
/// like anywhere).
fn validate_call_entries(
    schema: &OJ,
    function_names: &[String],
    action_names: &[String],
    def_names: &[String],
    errors: &mut Vec<String>,
) {
    for (section, names) in [("functions", function_names), ("actions", action_names)] {
        let Some(map) = schema.get(section).and_then(OJ::as_object) else {
            continue;
        };
        for name in names {
            let Some(entry) = map.get(name) else { continue };
            if entry.as_object().is_none() {
                errors.push(format!(
                    "invalid-shape: schema.{section}.{name} must be an object."
                ));
                continue;
            }
            if let Some(params) = entry.get("params")
                && params.as_object().is_none()
            {
                errors.push(format!(
                    "invalid-shape: schema.{section}.{name}.params must be an object schema."
                ));
            }
            collect_ref_issues(
                entry,
                &format!("schema.{section}.{name}"),
                def_names,
                errors,
            );
        }
    }
}

/// Validates a compiled [`Library`] against prompt.md §2/§3 (upstream
/// `validateChatLibrary` codes plus §3.1 name rules). Empty = valid.
pub fn validate_library(lib: &Library) -> Vec<String> {
    let mut errors = Vec::new();
    let schema = lib.spec.get("schema").unwrap_or(&lib.spec);
    let Some(defs) = schema.get("$defs").and_then(OJ::as_object) else {
        return vec![
            "invalid-shape: chatLibrary.schema must be an object with a $defs map of component schemas.".into(),
        ];
    };
    if defs.is_empty() {
        return vec![
            "invalid-shape: chatLibrary.schema.$defs must be a non-empty object keyed by component name.".into(),
        ];
    }
    let def_names: Vec<String> = defs.keys().cloned().collect();

    validate_root(&lib.spec, &def_names, &mut errors);
    validate_defs(defs, &def_names, &mut errors);
    validate_component_groups(&lib.spec, &def_names, &mut errors);

    let component_names = {
        let from_props = raw_schema_names(schema, "properties", &mut errors);
        if from_props.is_empty() && schema.get("properties").is_none() {
            lib.components.keys().cloned().collect()
        } else {
            from_props
        }
    };
    let function_names = raw_schema_names(schema, "functions", &mut errors);
    let action_names = raw_schema_names(schema, "actions", &mut errors);

    validate_symbol_names(
        &component_names,
        &function_names,
        &action_names,
        &mut errors,
    );
    validate_call_entries(
        schema,
        &function_names,
        &action_names,
        &def_names,
        &mut errors,
    );

    errors
}

/// Checked LibrarySpec loading: parse (§2), then validate (§3).
/// `Library::from_text` alone keeps its legacy unchecked behaviour
/// for hosts that do not opt in.
///
/// # Errors
///
/// Returns `Err(errors)` if `text` fails to parse as a LibrarySpec JSON
/// document (yielding an `invalid-shape` error) or if [`validate_library`]
/// reports any `prompt.md` §3 validation violations.
pub fn library_from_text_checked(text: &str) -> Result<Library, Vec<String>> {
    let lib = Library::from_text(text)
        .map_err(|e| vec![format!("invalid-shape: LibrarySpec does not parse: {e}")])?;
    let errors = validate_library(&lib);
    if errors.is_empty() {
        Ok(lib)
    } else {
        Err(errors)
    }
}
