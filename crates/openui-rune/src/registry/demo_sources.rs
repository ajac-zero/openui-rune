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
        ("A".into(), source("analyst_program.rs")),
        ("G".into(), source("gallery_program.rs")),
        ("C".into(), source("contract_program.rs")),
        ("R".into(), source("refund_program.rs")),
        (
            "S".into(),
            source("studio/side-a.oui") + "\n" + &source("studio/press.oui"),
        ),
        ("F".into(), source("functions_program.rs")),
    ]
}
