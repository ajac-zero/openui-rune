use super::*;
use rune::{Env, Runtime};

mod clarity;
mod gallery;
mod incident_desk;
mod network;
mod replay;
mod side_a;
mod stream_motion;

fn travel_ui() -> OpenUiState {
    OpenUiState {
        controller: journal::controller(),
        ..OpenUiState::new()
    }
}

fn find_key(node: &rune::rune_json::Value, frag: &str) -> Option<String> {
    if let Some(k) = node.get("key").and_then(|v| v.as_str())
        && k.contains(frag)
    {
        return Some(k.to_string());
    }
    node.get("children")?
        .as_array()?
        .iter()
        .find_map(|c| find_key(c, frag))
}
/// True when some tree node carries a label matching `pred`. Needed
/// because the source pane's text always contains the program's
/// strings; only an exact node label proves the widget itself shows.
fn has_label(rt: &Runtime<State>, pred: impl Fn(&str) -> bool) -> bool {
    fn walk(node: &rune::rune_json::Value, pred: &dyn Fn(&str) -> bool) -> bool {
        if let Some(name) = node.get("name").and_then(|v| v.as_str())
            && pred(name)
        {
            return true;
        }
        node.get("children")
            .and_then(|c| c.as_array())
            .is_some_and(|cs| cs.iter().any(|c| walk(c, pred)))
    }
    walk(&rt.accessibility_json(), &pred)
}
/// Text actually rendered inside the task-hint node (the
/// user-visible guidance line in the scene body), as opposed
/// to controller state. Empty when the scene shows no hint.
fn hint_text(rt: &Runtime<State>) -> String {
    fn names(node: &rune::rune_json::Value, out: &mut String) {
        if let Some(n) = node.get("name").and_then(|v| v.as_str()) {
            out.push_str(n);
            out.push(' ');
        }
        if let Some(cs) = node.get("children").and_then(|c| c.as_array()) {
            for c in cs {
                names(c, out);
            }
        }
    }
    let tree = rt.accessibility_json();
    let Some(node) = find_by_key(&tree, "task-hint") else {
        return String::new();
    };
    let mut text = String::new();
    names(node, &mut text);
    text
}
fn tap(rt: &mut Runtime<State>, frag: &str) {
    let a11y = rt.accessibility_json();
    let key = find_key(&a11y, frag).unwrap_or_else(|| panic!("key {frag} in tree"));
    let (x, y) = rt.find(&key).unwrap_or_else(|| panic!("rect {frag}"));
    rt.pointer_down(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}
fn type_text(rt: &mut Runtime<State>, text: &str) {
    for ch in text.chars() {
        rt.key(rune::KeyEvent::from(rune::Key::Text(ch.to_string())));
        rt.frame(1.0 / 60.0);
    }
}
fn press(rt: &mut Runtime<State>, key: rune::Key) {
    rt.key(rune::KeyEvent::from(key));
    rt.frame(1.0 / 60.0);
}
fn focused(rt: &Runtime<State>) -> String {
    rt.presented_focus_key().unwrap_or("").to_string()
}
fn draft_of(rt: &Runtime<State>, field: &str) -> String {
    rt.state
        .ui
        .controller
        .field_instances()
        .into_iter()
        .find(|i| i.name == field)
        .unwrap_or_else(|| panic!("draft for field {field}"))
        .draft_key
}
/// Wheel the generated pane until `frag` is inside the normal
/// 1240x820 window, using real wheel events on the scroll pane.
/// Wheel sign is probed from actual element movement first.
fn scroll_to(rt: &mut Runtime<State>, frag: &str) {
    let y_of = |rt: &Runtime<State>| -> f32 {
        let a11y = rt.accessibility_json();
        let key = find_key(&a11y, frag).unwrap_or_else(|| panic!("key {frag} in tree"));
        rt.find(&key).unwrap_or_else(|| panic!("rect {frag}")).1
    };
    // Probe: which dy sign moves the element up-screen?
    let y0 = y_of(rt);
    rt.wheel(500.0, 400.0, 300.0);
    rt.frame(1.0 / 60.0);
    let dy_up = if y_of(rt) < y0 { 300.0 } else { -300.0 };
    for _ in 0..80 {
        let y = y_of(rt);
        // The pane ends at y=808. Leave 48px for the lower half
        // of the control; the last button cannot scroll past y=740.
        if (150.0..760.0).contains(&y) {
            return;
        }
        let dy = if y >= 760.0 { dy_up } else { -dy_up };
        rt.wheel(500.0, 400.0, dy);
        rt.frame(1.0 / 60.0);
    }
    panic!(
        "could not scroll {frag} into the 820px window (last y={})",
        y_of(rt)
    );
}
// Conditional OpenUI expressions yield anonymous descendants. Exercise
// their actual buttons by accessible name, not positional widget paths.
fn action_key(rt: &Runtime<State>, name: &str) -> String {
    let tree = rt.accessibility_json();
    let button = find_by_name(&tree, &|v| v == name).unwrap_or_else(|| panic!("action {name}"));
    assert_eq!(button["role"], "button", "{name} must be a button");
    button["key"].as_str().expect("button key").to_owned()
}
fn tap_action(rt: &mut Runtime<State>, name: &str) {
    let key = action_key(rt, name);
    tap_scrolled(rt, &key);
}
fn tap_scrolled(rt: &mut Runtime<State>, frag: &str) {
    scroll_to(rt, frag);
    tap(rt, frag);
}

/// Advance by requested wakes only, then finish any display frames
/// still in flight. The last poll may have started a transition:
/// next_wake() alone does not mean the window is at rest.
fn run_hands_off(rt: &mut Runtime<State>, max_frames: usize) -> usize {
    let mut frames = 0;
    while frames < max_frames {
        let dt = match rt.next_wake() {
            Some(wait) => wait.as_secs_f64(),
            None if rt.animating() => 1. / 60.,
            None => break,
        };
        rt.frame(dt);
        frames += 1;
    }
    frames
}

fn replay_runtime() -> Runtime<State> {
    let mut s = init();
    // Most interaction tests drive the travel program.
    s.scene = DemoScene::Travel;
    restart(&mut s);
    s.next_at = 0.4;
    assert_eq!(s.phase, Phase::Streaming);
    let mut rt = Runtime::new(
        s,
        view,
        (1240.0, 820.0),
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    // Same hook the shell installs from AppSpec.poll.
    rt.poll = Some(poll);
    rt
}

/// Spawn the loopback fixture server (`--port 0`) and return its
/// base URL and child handle. The binary sits next to the test
/// binary's debug dir; it is built incrementally on demand so a
/// stale sibling from an earlier build is never reused.
fn spawn_fixture() -> (String, std::process::Child) {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    // Locate the sibling fixture binary without assuming a plain
    // target/debug layout: CARGO_BIN_EXE when cargo provides it,
    // else walk up from this test binary, else build on demand.
    // (A plain `cargo test -p travel-workbench` from a clean
    // target does not leave target/debug/fixture_server behind.)
    fn find_fixture() -> Option<std::path::PathBuf> {
        if let Some(p) = option_env!("CARGO_BIN_EXE_fixture_server") {
            let p = std::path::PathBuf::from(p);
            if p.exists() {
                return Some(p);
            }
        }
        let bin = format!("fixture_server{}", std::env::consts::EXE_SUFFIX);
        let exe = std::env::current_exe().expect("test exe");
        for anc in exe.ancestors() {
            let cand = anc.join(&bin);
            if cand.exists() {
                return Some(cand);
            }
        }
        let mut root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        root.pop();
        root.pop();
        let debug = root.join("target").join("debug").join(&bin);
        if debug.exists() {
            return Some(debug);
        }
        None
    }
    // Always run the (incremental) build first: a sibling
    // binary left in target/ by an earlier build may be stale
    // relative to the fixture sources, and reusing it makes
    // network tests hunt ghosts. When nothing changed this is
    // a cargo no-op; when sources moved it rebuilds in place.
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let status = Command::new(&cargo)
        .args(["build", "-p", "travel-workbench", "--bin", "fixture_server"])
        .status()
        .expect("build fixture_server on demand");
    assert!(status.success(), "fixture_server build failed");
    let server = find_fixture();
    let server = server.unwrap_or_else(|| {
        panic!(
            "fixture_server binary not found and build did not place it;                  run `cargo build -p travel-workbench --bin fixture_server` first"
        )
    });
    let mut child = Command::new(server)
        .arg("--port")
        .arg("0")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn fixture server");
    let stdout = child.stdout.take().expect("server stdout");
    let mut line = String::new();
    BufReader::new(stdout)
        .read_line(&mut line)
        .expect("read listening line");
    let port = line
        .trim()
        .rsplit(':')
        .next()
        .expect("port in listening line")
        .to_string();
    (format!("http://127.0.0.1:{port}"), child)
}

/// Pump transport events (the headless Runtime does not run the
/// windowed poll callback) until `pred` holds or the real-time
/// budget runs out. Returns the final predicate value.
fn pump_until(
    rt: &mut Runtime<State>,
    pred: impl Fn(&State) -> bool,
    budget: std::time::Duration,
) -> bool {
    let start = std::time::Instant::now();
    loop {
        rt.update(|st: &mut State, _: &mut Tx| {
            pump_network(st);
        });
        rt.frame(1.0 / 60.0);
        if pred(&rt.state) {
            return true;
        }
        if start.elapsed() >= budget {
            return pred(&rt.state);
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

fn complete_runtime(scene: DemoScene, size: (f32, f32)) -> Runtime<State> {
    let mut s = init();
    switch_scene(&mut s, scene);
    s.source_open = true;
    let total = s.source().len();
    push_up_to(&mut s, total);
    s.phase = Phase::Done;
    let mut rt = Runtime::new(
        s,
        view,
        size,
        Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    rt.frame(0.0);
    rt
}

fn node_bounds(node: &rune::rune_json::Value) -> Option<[f64; 4]> {
    node.get("bounds")?.as_array().and_then(|a| {
        let v: Vec<f64> = a.iter().filter_map(|x| x.as_f64()).collect();
        if v.len() == 4 {
            Some([v[0], v[1], v[2], v[3]])
        } else {
            None
        }
    })
}

fn find_by_key<'a>(
    node: &'a rune::rune_json::Value,
    key: &str,
) -> Option<&'a rune::rune_json::Value> {
    if node.get("key").and_then(|v| v.as_str()) == Some(key) {
        return Some(node);
    }
    node.get("children")?
        .as_array()?
        .iter()
        .find_map(|c| find_by_key(c, key))
}

fn bounds_by_key(root: &rune::rune_json::Value, key: &str) -> [f64; 4] {
    let node = find_by_key(root, key).unwrap_or_else(|| panic!("a11y node with key {key}"));
    node_bounds(node).unwrap_or_else(|| panic!("bounds for {key}"))
}

fn find_by_name<'a>(
    node: &'a rune::rune_json::Value,
    pred: &dyn Fn(&str) -> bool,
) -> Option<&'a rune::rune_json::Value> {
    if let Some(name) = node.get("name").and_then(|v| v.as_str())
        && pred(name)
    {
        return Some(node);
    }
    node.get("children")?
        .as_array()?
        .iter()
        .find_map(|c| find_by_name(c, pred))
}

fn draft_of_state(s: &State, field: &str) -> String {
    s.ui.controller
        .field_instances()
        .into_iter()
        .find(|i| i.name == field)
        .unwrap_or_else(|| panic!("draft for field {field}"))
        .draft_key
}
