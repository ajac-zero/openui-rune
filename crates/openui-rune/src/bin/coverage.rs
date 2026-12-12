//! Print the generated README support-matrix block plus the gallery
//! scene component list (see `registry::coverage_markdown_with_scenes`
//! and `registry::gallery_markdown`), or splice them into the README:
//!
//! ```sh
//! cargo run -q -p openui-rune --bin coverage                  # print
//! cargo run -q -p openui-rune --bin coverage -- --readme README.md
//! ```
//!
//! Run the `--readme` form after any classification change in
//! `registry.rs` or any demo program change in `travel-workbench`.
//! A registry test fails if the blocks go stale. Scene sources are
//! read from the sibling demo crate (relative to this crate's
//! manifest dir), never hand-copied.

fn demo_scenes() -> Vec<(String, String)> {
    let base = format!(
        "{}/../../crates/travel-workbench/src",
        env!("CARGO_MANIFEST_DIR")
    );
    [
        ("T", format!("{base}/program.rs")),
        ("A", format!("{base}/analyst_program.rs")),
        ("G", format!("{base}/gallery_program.rs")),
        ("C", format!("{base}/contract_program.rs")),
        ("R", format!("{base}/refund_program.rs")),
    ]
    .into_iter()
    .map(|(tag, path)| {
        let src = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read demo source {path}: {e}"));
        (tag.to_string(), src)
    })
    .collect()
}

fn main() {
    let owned = demo_scenes();
    let scenes: Vec<(&str, &str)> = owned
        .iter()
        .map(|(t, s)| (t.as_str(), s.as_str()))
        .collect();
    let block = openui_rune::registry::coverage_markdown_with_scenes(&scenes);
    let gallery = openui_rune::registry::gallery_markdown(&owned[2].1);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--readme" {
            let path = args
                .get(i + 1)
                .expect("--readme needs a path (run from the repo root)");
            splice(
                path,
                "<!-- coverage:generated:start -->",
                "<!-- coverage:generated:end -->",
                &block,
            );
            splice(
                path,
                "<!-- gallery:generated:start -->",
                "<!-- gallery:generated:end -->",
                &gallery,
            );
            return;
        }
        i += 1;
    }
    print!("{block}\n{gallery}");
}

fn splice(path: &str, start: &str, end: &str, block: &str) {
    let readme = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    let (head, rest) = readme
        .split_once(start)
        .unwrap_or_else(|| panic!("{path}: missing {start} marker"));
    let (_, tail) = rest
        .split_once(end)
        .unwrap_or_else(|| panic!("{path}: missing {end} marker"));
    let out = format!("{head}{start}\n{}\n{end}{tail}", block.trim_end());
    std::fs::write(path, out).unwrap_or_else(|e| panic!("write {path}: {e}"));
    eprintln!("block spliced into {path}");
}
