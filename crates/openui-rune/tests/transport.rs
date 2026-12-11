//! Transport integration tests against the real localhost fixture
//! server (travel-workbench `fixture_server` bin): delayed raw/SSE
//! chunks over actual TCP, incremental UTF-8, edit events, failure
//! reporting, and generation fencing. Synthetic source, real transport.

use openui_rune::transport::{
    StreamConfig, StreamFormat, TransportEvent, TransportHandle, start_stream,
};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct ServerGuard {
    child: Option<Child>,
    port: u16,
}

impl ServerGuard {
    fn start() -> ServerGuard {
        let mut root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        root.pop();
        root.pop();
        let bin = root.join("target/debug/fixture_server");
        let mut child = Command::new(bin)
            .arg("--port")
            .arg("0")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn fixture_server (build the workspace bins first)");
        let stdout = child.stdout.take().expect("server stdout");
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        reader.read_line(&mut line).expect("server banner");
        let port: u16 = line
            .rsplit(':')
            .next()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or_else(|| panic!("bad server banner: {line:?}"));
        ServerGuard {
            child: Some(child),
            port,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}/{path}", self.port)
    }
}

impl Drop for ServerGuard {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn collect_until_terminal(handle: &mut TransportHandle, timeout: Duration) -> Vec<TransportEvent> {
    let deadline = Instant::now() + timeout;
    let mut out = Vec::new();
    loop {
        let evs = handle.poll();
        for ev in &evs {
            let terminal = matches!(ev, TransportEvent::Done | TransportEvent::Failed(_));
            out.push(ev.clone());
            if terminal {
                return out;
            }
        }
        if Instant::now() > deadline {
            panic!(
                "timed out collecting stream events; got {} events: {:?}",
                out.len(),
                &out[..out.len().min(3)]
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn joined_text(events: &[TransportEvent]) -> String {
    let mut s = String::new();
    for ev in events {
        match ev {
            TransportEvent::Text(t) | TransportEvent::Final(t) => s.push_str(t),
            _ => {}
        }
    }
    s
}

#[test]
fn raw_stream_assembles_program_with_multibyte_intact() {
    let server = ServerGuard::start();
    let mut h = start_stream(StreamConfig::new(server.url("raw"), StreamFormat::Raw), 1);
    let events = collect_until_terminal(&mut h, Duration::from_secs(30));
    assert!(
        matches!(events.last(), Some(TransportEvent::Done)),
        "raw EOF completes: {:?}",
        events.last()
    );
    let text = joined_text(&events);
    assert!(
        text.contains("$name = \"Alex\""),
        "program start: {}",
        &text[..80.min(text.len())]
    );
    assert!(text.contains("modalCloseBtn"), "program end present");
    assert!(text.contains("·"), "multibyte middot decoded intact");
    assert!(!text.contains('\u{FFFD}'), "no replacement chars: {text:?}");
}

#[test]
fn sse_envelope_stream_with_edit_and_done() {
    let server = ServerGuard::start();
    let mut h = start_stream(StreamConfig::new(server.url("sse"), StreamFormat::Sse), 1);
    let events = collect_until_terminal(&mut h, Duration::from_secs(30));
    assert!(
        matches!(events.last(), Some(TransportEvent::Done)),
        "{:?}",
        events.last()
    );
    let text = joined_text(&events);
    assert!(text.contains("$name = \"Alex\""));
    assert!(text.contains("modalCloseBtn"));
    let edits: Vec<&TransportEvent> = events
        .iter()
        .filter(|e| matches!(e, TransportEvent::Edit(_)))
        .collect();
    assert_eq!(edits.len(), 1, "one edit event: {events:?}");
    assert!(
        format!("{:?}", edits[0]).contains("Model edit applied"),
        "edit payload: {:?}",
        edits[0]
    );
}

#[test]
fn sse_named_crlf_multiline_data() {
    let server = ServerGuard::start();
    let mut h = start_stream(
        StreamConfig::new(server.url("sse-lines"), StreamFormat::Sse),
        1,
    );
    let events = collect_until_terminal(&mut h, Duration::from_secs(30));
    assert!(
        matches!(events.last(), Some(TransportEvent::Done)),
        "{:?}",
        events.last()
    );
    let text = joined_text(&events);
    assert!(
        text.contains("\nroot = Stack(["),
        "newlines rejoined: {}",
        &text[..120.min(text.len())]
    );
    assert!(text.contains("modalCloseBtn"));
}

#[test]
fn http_error_and_midstream_drop_are_failures_not_silent() {
    let server = ServerGuard::start();
    let mut h = start_stream(StreamConfig::new(server.url("fail"), StreamFormat::Sse), 1);
    let events = collect_until_terminal(&mut h, Duration::from_secs(15));
    assert!(
        matches!(&events[..], [TransportEvent::Failed(m)] if m.contains("HTTP 500")),
        "500 reported: {events:?}"
    );
    let mut h = start_stream(StreamConfig::new(server.url("drop"), StreamFormat::Sse), 2);
    let events = collect_until_terminal(&mut h, Duration::from_secs(15));
    assert!(
        matches!(events.last(), Some(TransportEvent::Failed(m)) if m.contains("closed before")),
        "drop without done is failure: {events:?}"
    );
}

#[test]
fn cancel_and_new_generation_fence_stale_events() {
    let server = ServerGuard::start();
    // Generation 1: slow raw stream, cancelled mid-flight.
    let mut h1 = start_stream(StreamConfig::new(server.url("raw"), StreamFormat::Raw), 1);
    std::thread::sleep(Duration::from_millis(300));
    let _before = h1.poll();
    h1.cancel();
    // Generation 2: fresh SSE stream. The host pattern keeps only the
    // current generation's events; h1's late events must never be
    // applied to the new document.
    let mut h2 = start_stream(
        StreamConfig::new(server.url("sse-lines"), StreamFormat::Sse),
        2,
    );
    assert_eq!(h2.generation(), 2);
    let events2 = collect_until_terminal(&mut h2, Duration::from_secs(30));
    assert!(matches!(events2.last(), Some(TransportEvent::Done)));
    let text2 = joined_text(&events2);
    assert!(text2.contains("$name = \"Alex\""), "gen2 document complete");
    assert!(text2.contains("modalCloseBtn"));
    // Gen1 is cancelled; draining it must terminate promptly (worker
    // checks the flag between reads) and never resurrect the stream.
    h1.cancel();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let evs = h1.poll();
        if evs
            .iter()
            .any(|e| matches!(e, TransportEvent::Done | TransportEvent::Failed(_)))
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "cancelled worker did not go quiet"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}
