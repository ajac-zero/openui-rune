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
        let bin = locate_fixture_server();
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

/// Locate the travel-workbench `fixture_server` binary without
/// assuming a plain `target/debug` layout: CARGO_BIN_EXE when cargo
/// provides it, else walk up from this test binary (deps/ and
/// build/<pkg>/<hash>/ layouts both reach the profile dir), else
/// build it on demand in the same package graph (workspace builds
/// already produce it; isolated `-p openui-rune` runs self-heal).
fn locate_fixture_server() -> std::path::PathBuf {
    use std::path::PathBuf;
    if let Some(p) = option_env!("CARGO_BIN_EXE_fixture_server") {
        let p = PathBuf::from(p);
        if p.exists() {
            return p;
        }
    }
    let bin = format!("fixture_server{}", std::env::consts::EXE_SUFFIX);
    let exe = std::env::current_exe().expect("test exe");
    for anc in exe.ancestors() {
        let cand = anc.join(&bin);
        if cand.exists() {
            return cand;
        }
    }
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let status = Command::new(&cargo)
        .args(["build", "-p", "travel-workbench", "--bin", "fixture_server"])
        .status()
        .expect("build fixture_server on demand");
    assert!(status.success(), "fixture_server build failed");
    let mut root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    root.pop();
    root.pop();
    let debug = root.join("target").join("debug").join(&bin);
    assert!(
        debug.exists(),
        "fixture_server missing at {debug:?} after build"
    );
    debug
}

fn collect_until_terminal(handle: &mut TransportHandle, timeout: Duration) -> Vec<TransportEvent> {
    let deadline = Instant::now() + timeout;
    let mut out = Vec::new();
    loop {
        let evs = handle.poll();
        for ev in &evs {
            let terminal = matches!(
                ev,
                TransportEvent::Final(_) | TransportEvent::Done | TransportEvent::Failed(_)
            );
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
        matches!(edits[0], TransportEvent::Edit(src) if src.trim_start().starts_with("stopTwo = CardHeader(") && src.contains("07:00 instead of 08:00")),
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

/// One-shot loopback responder: `handler(path, stream)` writes the raw
/// HTTP response. Returns (port, accept counter).
fn spawn_responder<F>(handler: F) -> (u16, std::sync::Arc<std::sync::atomic::AtomicUsize>)
where
    F: Fn(&str, &mut std::net::TcpStream) + Send + 'static,
{
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("bind responder");
    let port = listener.local_addr().expect("addr").port();
    let accepts = std::sync::Arc::new(AtomicUsize::new(0));
    let counter = accepts.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            counter.fetch_add(1, Ordering::SeqCst);
            let mut buf = vec![0u8; 8192];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
            handler(&path, &mut stream);
            let _ = stream.flush();
        }
    });
    (port, accepts)
}

fn http_response(content_type: &str, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

#[test]
fn final_only_named_sse_completes_cleanly() {
    use std::io::Write as _;
    let (port, _) = spawn_responder(|_path, stream| {
        let body = "event: final\ndata: root = Text(\"done\")\n\n";
        let _ = stream.write_all(&http_response("text/event-stream", body));
    });
    let url = format!("http://127.0.0.1:{port}/sse");
    let mut h = start_stream(StreamConfig::new(url, StreamFormat::Sse), 1);
    let events = collect_until_terminal(&mut h, Duration::from_secs(10));
    assert_eq!(
        events,
        vec![TransportEvent::Final("root = Text(\"done\")".to_string())],
        "final-only stream: exactly one terminal Final, no Failed"
    );
    // Exactly one terminal: nothing further arrives afterwards.
    std::thread::sleep(Duration::from_millis(200));
    assert!(h.poll().is_empty(), "no events after terminal final");
}

#[test]
fn final_only_json_envelope_completes_cleanly() {
    use std::io::Write as _;
    let (port, _) = spawn_responder(|_path, stream| {
        let body = "data: {\"type\":\"final\",\"text\":\"root = Text(\\\"json\\\")\"}\n\n";
        let _ = stream.write_all(&http_response("text/event-stream", body));
    });
    let url = format!("http://127.0.0.1:{port}/sse");
    let mut h = start_stream(StreamConfig::new(url, StreamFormat::Sse), 1);
    let events = collect_until_terminal(&mut h, Duration::from_secs(10));
    assert_eq!(
        events,
        vec![TransportEvent::Final("root = Text(\"json\")".to_string())]
    );
}

#[test]
fn final_ignores_trailing_events_and_split_framing() {
    use std::io::Write as _;
    // Trailing delta+done after final in the same body: worker stops
    // at final; only [Final] is delivered, exactly one terminal.
    let (port, _) = spawn_responder(|_path, stream| {
        let body = "event: final\ndata: root = Text(\"first\")\n\nevent: delta\ndata: trailing\n\nevent: done\ndata: \n\n";
        let _ = stream.write_all(&http_response("text/event-stream", body));
    });
    let url = format!("http://127.0.0.1:{port}/sse");
    let mut h = start_stream(StreamConfig::new(url, StreamFormat::Sse), 1);
    let events = collect_until_terminal(&mut h, Duration::from_secs(10));
    assert_eq!(
        events,
        vec![TransportEvent::Final("root = Text(\"first\")".to_string())],
        "trailing events after final are not delivered"
    );
    // Framing split across TCP writes mid-event-name.
    let (port2, _) = spawn_responder(|_path, stream| {
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
        );
        let part1 = b"event: f";
        let _ = write!(stream, "{:X}\r\n", part1.len());
        let _ = stream.write_all(part1);
        let _ = write!(stream, "\r\n");
        let _ = stream.flush();
        std::thread::sleep(Duration::from_millis(60));
        let part2 = b"inal\ndata: root = Text(\"split\")\n\n";
        let _ = write!(stream, "{:X}\r\n", part2.len());
        let _ = stream.write_all(part2);
        let _ = write!(stream, "\r\n0\r\n\r\n");
        let _ = stream.flush();
    });
    let url2 = format!("http://127.0.0.1:{port2}/sse");
    let mut h2 = start_stream(StreamConfig::new(url2, StreamFormat::Sse), 1);
    let events2 = collect_until_terminal(&mut h2, Duration::from_secs(10));
    assert!(
        matches!(events2.last(), Some(TransportEvent::Final(t)) if t.contains("split")),
        "split final framing completes: {events2:?}"
    );
    assert!(
        !events2
            .iter()
            .any(|e| matches!(e, TransportEvent::Failed(_))),
        "no failure after split final: {events2:?}"
    );
}

#[test]
fn invalid_and_credential_urls_fail_closed_without_connecting() {
    use std::sync::atomic::Ordering;
    let (port, accepts) = spawn_responder(|_path, stream| {
        use std::io::Write as _;
        let _ = stream.write_all(&http_response(
            "text/event-stream",
            "event: done\ndata: \n\n",
        ));
    });
    // Credentials in URL: refused before any connection, canary-free error.
    let url = format!("http://canary-user:canary-secret@127.0.0.1:{port}/sse");
    let mut h = start_stream(StreamConfig::new(url, StreamFormat::Sse), 1);
    let events = collect_until_terminal(&mut h, Duration::from_secs(10));
    match &events[..] {
        [TransportEvent::Failed(msg)] => {
            assert!(!msg.contains("canary"), "canary leaked in error: {msg}");
        }
        other => panic!("expected single Failed, got {other:?}"),
    }
    // Invalid URL with canary text: refused, canary-free error.
    let mut h2 = start_stream(
        StreamConfig::new("%%%CANARY_INVALID_URL", StreamFormat::Sse),
        2,
    );
    let events2 = collect_until_terminal(&mut h2, Duration::from_secs(10));
    match &events2[..] {
        [TransportEvent::Failed(msg)] => {
            assert!(!msg.contains("CANARY"), "canary leaked in error: {msg}");
        }
        other => panic!("expected single Failed, got {other:?}"),
    }
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        accepts.load(Ordering::SeqCst),
        0,
        "no connection was ever made for refused URLs"
    );
}

#[test]
fn relative_redirect_forms_resolve() {
    use std::io::Write as _;
    let (port, _) = spawn_responder(|path, stream| {
        let resp: Vec<u8> = match path {
            "/a/b" => b"HTTP/1.1 302 Found\r\nLocation: next\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
            "/a/next" => http_response("text/plain", "relative-ok"),
            "/q" => b"HTTP/1.1 302 Found\r\nLocation: ?x=1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
            p if p.starts_with("/q?") => http_response("text/plain", "query-ok"),
            "/deep/page" => b"HTTP/1.1 302 Found\r\nLocation: ../other\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
            "/other" => http_response("text/plain", "dotdot-ok"),
            _ => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
        };
        let _ = stream.write_all(&resp);
    });
    for (start, expect) in [
        ("a/b", "relative-ok"),
        ("q", "query-ok"),
        ("deep/page", "dotdot-ok"),
    ] {
        let url = format!("http://127.0.0.1:{port}/{start}");
        let mut h = start_stream(StreamConfig::new(url, StreamFormat::Raw), 1);
        let events = collect_until_terminal(&mut h, Duration::from_secs(10));
        assert!(
            matches!(events.last(), Some(TransportEvent::Done)),
            "{start}: {events:?}"
        );
        assert_eq!(joined_text(&events), expect, "{start} redirect form");
    }
}

#[test]
fn garbled_sse_junk_and_tiny_splits_still_reassemble_exactly() {
    let server = ServerGuard::start();
    let mut clean = start_stream(StreamConfig::new(server.url("sse"), StreamFormat::Sse), 1);
    let clean_events = collect_until_terminal(&mut clean, Duration::from_secs(30));
    let mut h = start_stream(
        StreamConfig::new(server.url("sse-garbled"), StreamFormat::Sse),
        2,
    );
    let events = collect_until_terminal(&mut h, Duration::from_secs(30));
    assert!(
        matches!(events.last(), Some(TransportEvent::Done)),
        "garbled stream still ends cleanly: {:?}",
        events.last()
    );
    let text = joined_text(&events);
    assert_eq!(
        text,
        joined_text(&clean_events),
        "junk events (comments, unknown events, truncated/unknown-type envelopes) \
         contributed nothing and 13-byte TCP splits lost nothing"
    );
    assert!(!text.contains("truncated envelope") && !text.contains("not source"));
    assert!(!text.contains('\u{FFFD}'));
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, TransportEvent::Edit(_)))
            .count(),
        1
    );
}
