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

    if let Some(root) = &lib.root {
        if root.is_empty() {
            errors.push(
                "invalid-shape: chatLibrary.root, when present, must be a non-empty string.".into(),
            );
        } else if !def_names.contains(root) {
            errors.push(format!(
                "root-not-found: Root component \"{root}\" was not found in schema.$defs. Available components: {}.",
                def_names.join(", ")
            ));
        }
    }

    for (name, def) in defs {
        let def_path = format!("$defs/{name}");
        let Some(props) = def.get("properties") else {
            // A $defs entry without properties (a data shape) is fine.
            if def.as_object().is_none() {
                errors.push(format!(
                    "invalid-shape: {def_path} must be an object component schema."
                ));
            }
            continue;
        };
        let Some(prop_map) = props.as_object() else {
            errors.push(format!(
                "invalid-shape: {def_path}/properties must be an object."
            ));
            continue;
        };
        if let Some(required) = def.get("required") {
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
        collect_ref_issues(
            props,
            &format!("{def_path}/properties"),
            &def_names,
            &mut errors,
        );
    }

    if let Some(groups) = lib.spec.get("componentGroups").and_then(OJ::as_array) {
        for g in groups {
            let gname = g.get("name").and_then(OJ::as_str).unwrap_or("");
            match g.get("components").and_then(OJ::as_array) {
                Some(members) => {
                    for m in members {
                        match m.as_str() {
                            Some(name) if def_names.iter().any(|d| d == name) => {}
                            other => errors.push(format!(
                                "unknown-group-component: Component group \"{gname}\" references unknown component \"{}\".",
                                other.unwrap_or_default()
                            )),
                        }
                    }
                }
                None => errors.push(
                    "invalid-shape: Each componentGroups entry must be {name: string, components: string[], notes?: string[]}.".into(),
                ),
            }
        }
    }

    // §3.1 name rules (definition-time in upstream tooling).
    for (name, _) in &lib.components {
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
    for (name, call) in &lib.calls {
        if call.builtin {
            continue;
        }
        let kind = match call.kind {
            Kind::Function => "function",
            Kind::Action => "action",
        };
        if !is_uppercase_name(name) {
            errors.push(format!("invalid-name: {kind} \"{name}\" must start with an uppercase letter and match the identifier rule (§3.1)"));
        }
        if is_reserved(name) || is_builtin(name) {
            errors.push(format!(
                "invalid-name: {kind} \"{name}\" uses a reserved or built-in name (§3.1)"
            ));
        }
        if lib.components.contains_key(name) {
            errors.push(format!(
                "duplicate-name: {kind} \"{name}\" duplicates a component name"
            ));
        }
        let other = match call.kind {
            Kind::Function => lib.action(name).is_some(),
            Kind::Action => lib.function(name).is_some(),
        };
        if other {
            errors.push(format!(
                "duplicate-name: {kind} \"{name}\" duplicates the other call kind's name"
            ));
        }
    }

    errors
}

/// Checked LibrarySpec loading: parse (§2), then validate (§3).
/// `Library::from_text` alone keeps its legacy unchecked behaviour
/// for hosts that do not opt in.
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
