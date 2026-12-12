//! Print the generated README support-matrix block (see
//! `registry::coverage_markdown`), or splice it into the README:
//!
//! ```sh
//! cargo run -q -p openui-rune --bin coverage                  # print
//! cargo run -q -p openui-rune --bin coverage -- --readme README.md
//! ```
//!
//! Run the `--readme` form after any classification change in
//! `registry.rs`. A registry test fails if the block goes stale.

fn main() {
    let block = openui_rune::registry::coverage_markdown();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--readme" {
            let path = args
                .get(i + 1)
                .expect("--readme needs a path (run from the repo root)");
            splice(path, &block);
            return;
        }
        i += 1;
    }
    print!("{block}");
}

fn splice(path: &str, block: &str) {
    let start = "<!-- coverage:generated:start -->";
    let end = "<!-- coverage:generated:end -->";
    let readme = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("read {path}: {e}"));
    let (head, rest) = readme
        .split_once(start)
        .unwrap_or_else(|| panic!("{path}: missing {start} marker"));
    let (_, tail) = rest
        .split_once(end)
        .unwrap_or_else(|| panic!("{path}: missing {end} marker"));
    let out = format!("{head}{start}\n{}\n{end}{tail}", block.trim_end());
    std::fs::write(path, out).unwrap_or_else(|e| panic!("write {path}: {e}"));
    eprintln!("coverage block spliced into {path}");
}
