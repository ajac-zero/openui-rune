//! Shared by the README generator and its consistency test, never linked
//! into the renderer. Scan both the initial program and follow-up edits.
pub fn read() -> Vec<(String, String)> {
    let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../travel-workbench/src");
    let source = |name: &str| {
        std::fs::read_to_string(base.join(name))
            .unwrap_or_else(|e| panic!("read demo source {name}: {e}"))
    };
    vec![
        ("T".into(), source("program.rs")),
        (
            "A".into(),
            [source("desk/triage.oui"), source("desk/triage-edit.oui")].join("\n"),
        ),
        ("G".into(), source("gallery_program.rs")),
        (
            "C".into(),
            [
                source("desk/contract.oui"),
                source("desk/contract-edit.oui"),
            ]
            .join("\n"),
        ),
        (
            "R".into(),
            [source("desk/refund.oui"), source("desk/refund-edit.oui")].join("\n"),
        ),
        (
            "S".into(),
            source("studio/side-a.oui") + "\n" + &source("studio/press.oui"),
        ),
        ("F".into(), source("functions_program.rs")),
    ]
}
