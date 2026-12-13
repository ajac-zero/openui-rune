//! Keyless localhost fixture server for the network demo and tests.
//!
//! Serves the real demo OpenUI program (the same `program.rs` the
//! in-window replay streams) over delayed raw and SSE HTTP chunks, an
//! incremental edit, and a small PNG photo for Image components.
//! Loopback only; no external network, no credentials, no model.
//!
//! Routes:
//! - /studio/raw, /studio/sse — Side A (with patch over SSE).
//! - `GET /raw`       chunked raw UTF-8 program (one chunk boundary is
//!   deliberately inside a multibyte character).
//! - `GET /sse`       SSE JSON-envelope deltas, heartbeat comments,
//!   then an `edit` event, then `done`.
//! - `GET /analyst/raw`, `/analyst/sse`, `/contract/raw`,
//!   `/contract/sse`, `/refund/raw`, `/refund/sse` — the three
//!   headline use-case programs in the same shapes. `/ops/raw` and
//!   `/ops/sse` remain as aliases of the analyst program (the former
//!   ops dashboard scene was superseded by Analyst).
//! - `GET /gallery/raw`, `/gallery/sse`  the gallery program in the
//!   same shapes (for `--program gallery` network streaming); only
//!   `/gallery/sse` swaps the embedded media URIs for loopback URLs.
//! - `GET /vec.svg`   a small inline SVG (shapes only) for Image.
//! - `GET /sse-lines` SSE named events with CRLF and multi-line data.
//! - `GET /img.png`   the fixture photo (`fixtures/test-photo.png`).
//! - `GET /img-redirect` 302 to `/img.png`.
//! - `GET /fail`      HTTP 500.
//! - `GET /drop`      SSE stream that closes without `done`.
//! - `GET /partial-sse` one unfinished-statement delta, then EOF.
//! - `GET /raw-partial` raw unfinished statement, then EOF.
//! - `GET /final`     named final event with the whole program, EOF.
//! - `GET /final-null` named final event `root = null`, EOF.
//! - `GET /final-malformed` named final `root = @@@`, EOF.
//! - `GET /raw-malformed` raw `root = @@@`, EOF.
//!
//! Prints `fixture-server listening on 127.0.0.1:<port>` on startup.
//! `--port N` pins the port (default: ephemeral).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

mod gallery_program {
    include!("../gallery_program.rs");
}

mod analyst_program {
    include!("../analyst_program.rs");
}

mod contract_program {
    include!("../contract_program.rs");
}

mod refund_program {
    include!("../refund_program.rs");
}

mod program {
    include!("../program.rs");
}

const PHOTO: &[u8] = include_bytes!("../../fixtures/test-photo.png");

const VECTOR: &[u8] = b"<svg xmlns='http://www.w3.org/2000/svg' width='120' height='80'><rect width='120' height='80' fill='#1e78c8'/><circle cx='60' cy='40' r='24' fill='#f2a900'/></svg>";

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut port: u16 = 0;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--port" if i + 1 < args.len() => {
                port = args[i + 1].parse().expect("--port <number>");
                i += 2;
            }
            other => panic!("unknown arg {other}"),
        }
    }
    let listener = TcpListener::bind(("127.0.0.1", port)).expect("bind loopback");
    let actual = listener.local_addr().expect("local addr");
    println!("fixture-server listening on {actual}");
    use std::io::Write as _;
    let _ = std::io::stdout().flush();
    for stream in listener.incoming() {
        match stream {
            Ok(s) => {
                thread::spawn(move || handle(s));
            }
            Err(_) => continue,
        }
    }
}

fn read_request(stream: &mut TcpStream) -> Option<String> {
    let mut buf = [0u8; 4096];
    let mut text = String::new();
    loop {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => return None,
            Ok(n) => {
                text.push_str(&String::from_utf8_lossy(&buf[..n]));
                if text.contains("\r\n\r\n") || text.contains("\n\n") {
                    return Some(text);
                }
                if text.len() > 4096 {
                    return Some(text);
                }
            }
        }
    }
}

fn handle(mut stream: TcpStream) {
    let _ = stream.set_nodelay(true);
    let Some(req) = read_request(&mut stream) else {
        return;
    };
    let path = req
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .split('?')
        .next()
        .unwrap_or("/")
        .to_string();
    match path.as_str() {
        "/raw" => serve_raw(&mut stream, program::PROGRAM),
        "/studio/raw" => serve_raw(&mut stream, include_str!("../studio/side-a.oui")),
        // Use small deltas on the short studio program so typing
        // during a real loopback stream is practical.
        "/studio/sse" => serve_sse_events(
            &mut stream,
            sse_chunks(
                include_str!("../studio/side-a.oui"),
                include_str!("../studio/press.oui"),
                36,
            ),
        ),
        "/analyst/raw" => serve_raw(&mut stream, analyst_program::ANALYST_PROGRAM),
        "/contract/raw" => serve_raw(&mut stream, contract_program::CONTRACT_PROGRAM),
        "/refund/raw" => serve_raw(&mut stream, refund_program::REFUND_PROGRAM),
        // Legacy alias: the former ops dashboard is now Analyst.
        "/ops/raw" => serve_raw(&mut stream, analyst_program::ANALYST_PROGRAM),
        "/gallery/raw" => serve_raw(&mut stream, gallery_program::GALLERY_PROGRAM),
        "/sse" => serve_sse(&mut stream),
        "/analyst/sse" => serve_sse_program(
            &mut stream,
            analyst_program::ANALYST_PROGRAM,
            analyst_program::ANALYST_EDIT_PATCH,
        ),
        "/contract/sse" => serve_sse_program(
            &mut stream,
            contract_program::CONTRACT_PROGRAM,
            contract_program::CONTRACT_EDIT_PATCH,
        ),
        "/refund/sse" => serve_sse_program(
            &mut stream,
            refund_program::REFUND_PROGRAM,
            refund_program::REFUND_EDIT_PATCH,
        ),
        "/ops/sse" => serve_sse_program(
            &mut stream,
            analyst_program::ANALYST_PROGRAM,
            analyst_program::ANALYST_EDIT_PATCH,
        ),
        "/gallery/sse" => serve_sse_gallery(&mut stream),
        "/sse-lines" => serve_sse_lines(&mut stream),
        "/sse-garbled" => serve_sse_garbled(&mut stream),
        "/img.png" => {
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                PHOTO.len()
            );
            let _ = stream.write_all(PHOTO);
        }
        "/vec.svg" => {
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: image/svg+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                VECTOR.len()
            );
            let _ = stream.write_all(VECTOR);
        }
        "/img-redirect" => {
            let _ = write!(
                stream,
                "HTTP/1.1 302 Found\r\nLocation: /img.png\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
        }
        "/fail" => {
            let _ = write!(
                stream,
                "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 9\r\nConnection: close\r\n\r\nfixture boom"
            );
        }
        "/partial-sse" => {
            // One delta carrying an unfinished statement (no root),
            // then clean HTTP EOF with no done/final: adoption must
            // never happen and the prior UI must stay untouched.
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
            );
            let ev = "data: {\"type\":\"delta\",\"text\":\"$partial = \\\"unfinished\"}\n\n";
            let _ = chunk(&mut stream, ev.as_bytes());
            let _ = stream.flush();
            let _ = write!(stream, "0\r\n\r\n");
        }
        "/raw-partial" => {
            // Raw EOF after an unfinished statement: same adoption
            // guarantee, ending via the raw Done path instead.
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
            );
            let _ = chunk(&mut stream, b"$partial = \"unfinished");
            let _ = stream.flush();
            let _ = write!(stream, "0\r\n\r\n");
        }
        "/final" => {
            // Named final event carrying the whole program (multi-line
            // data:), then EOF with no done: final alone is terminal.
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
            );
            let mut ev = String::from("event: final\n");
            for line in program::PROGRAM.lines() {
                ev.push_str(&format!("data: {line}\n"));
            }
            ev.push('\n');
            let _ = chunk(&mut stream, ev.as_bytes());
            let _ = stream.flush();
            let _ = write!(stream, "0\r\n\r\n");
        }
        "/final-null" => {
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
            );
            let _ = chunk(&mut stream, b"event: final\ndata: root = null\n\n");
            let _ = stream.flush();
            let _ = write!(stream, "0\r\n\r\n");
        }
        "/final-malformed" => {
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
            );
            let _ = chunk(&mut stream, b"event: final\ndata: root = @@@\n\n");
            let _ = stream.flush();
            let _ = write!(stream, "0\r\n\r\n");
        }
        "/raw-malformed" => {
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
            );
            let _ = chunk(&mut stream, b"root = @@@\n");
            let _ = stream.flush();
            let _ = write!(stream, "0\r\n\r\n");
        }
        "/drop" => {
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
            );
            let ev = "event: delta\ndata: partial-line-that-never-completes";
            let _ = chunk(&mut stream, ev.as_bytes());
            let _ = stream.flush();
            // Clean EOF at the HTTP layer but no SSE done/final event:
            // the client must report this as a failure, not completion.
            let _ = write!(stream, "0\r\n\r\n");
        }
        _ => {
            let _ = write!(
                stream,
                "HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot found"
            );
        }
    }
}

fn chunk(stream: &mut TcpStream, data: &[u8]) -> std::io::Result<()> {
    write!(stream, "{:X}\r\n", data.len())?;
    stream.write_all(data)?;
    write!(stream, "\r\n")?;
    stream.flush()
}

fn serve_raw(stream: &mut TcpStream, source: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
    );
    let bytes = source.as_bytes();
    // Deliberate split inside the first multibyte '·' (2-byte UTF-8).
    let mb = bytes
        .iter()
        .position(|b| *b == 0xC2)
        .map(|i| i + 1)
        .unwrap_or(700);
    let mut bounds: Vec<usize> = vec![0];
    let mut at = 0usize;
    while at < bytes.len() {
        at = (at + 700).min(bytes.len());
        bounds.push(at);
    }
    if !bounds.contains(&mb) {
        bounds.push(mb);
        bounds.sort_unstable();
    }
    for w in bounds.windows(2) {
        let part = &bytes[w[0]..w[1]];
        if chunk(stream, part).is_err() {
            return;
        }
        thread::sleep(Duration::from_millis(90));
    }
    let _ = write!(stream, "0\r\n\r\n");
}

fn sse_events_for(src: &str, edit_patch: &str) -> Vec<String> {
    sse_chunks(src, edit_patch, 900)
}

fn sse_chunks(src: &str, edit_patch: &str, chunk_size: usize) -> Vec<String> {
    assert!(chunk_size >= 4);
    // 1) JSON-envelope deltas carrying the full program in pieces,
    // 2) a heartbeat comment, 3) an edit event, 4) named done.
    let mut evs = Vec::new();
    let mut at = 0;
    while at < src.len() {
        let mut end = (at + chunk_size).min(src.len());
        while !src.is_char_boundary(end) {
            end -= 1;
        }
        let piece = src[at..end].to_string();
        evs.push(format!(
            "data: {}\n\n",
            serde_json::json!({"type": "delta", "text": piece})
        ));
        at = end;
    }
    evs.push(": heartbeat\n\n".to_string());
    let mut edit_ev = String::from("event: edit\n");
    for line in edit_patch.trim_end().lines() {
        edit_ev.push_str(&format!("data: {line}\n"));
    }
    edit_ev.push('\n');
    evs.push(edit_ev);
    evs.push("event: done\ndata: \n\n".to_string());
    evs
}

fn sse_events() -> Vec<String> {
    sse_events_for(program::PROGRAM, program::EDIT_PATCH)
}

fn serve_sse_events(stream: &mut TcpStream, evs: Vec<String>) {
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
    );
    for ev in evs {
        if chunk(stream, ev.as_bytes()).is_err() {
            return;
        }
        thread::sleep(Duration::from_millis(80));
    }
    let _ = write!(stream, "0\r\n\r\n");
}

fn serve_sse(stream: &mut TcpStream) {
    serve_sse_events(stream, sse_events());
}

/// The gallery program over the same SSE envelope shape as `/sse`.
/// This route alone serves the fixture-URL variant (embedded media
/// swapped for loopback URLs); `/gallery/raw` and the in-app replay
/// stream the embedded-data-URI program, which needs no server.
fn serve_sse_gallery(stream: &mut TcpStream) {
    serve_sse_events(
        stream,
        sse_events_for(
            &gallery_program::gallery_fixture_url_program(),
            gallery_program::GALLERY_EDIT_PATCH,
        ),
    );
}

/// A demo program over the same SSE envelope shape as `/sse`.
fn serve_sse_program(stream: &mut TcpStream, src: &str, edit_patch: &str) {
    serve_sse_events(stream, sse_events_for(src, edit_patch));
}

/// SSE hostile to the framing: junk events interleaved with the real
/// ones (comment, unknown named event, truncated/malformed JSON
/// envelope, envelope of unknown type, empty event), written in tiny
/// TCP chunks that split lines and multi-byte characters.
fn serve_sse_garbled(stream: &mut TcpStream) {
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
    );
    let mut wire = String::new();
    let junk = [
        ": keep-alive\n\n",
        "event: ping\ndata: {\"x\":1}\n\n",
        "data: {\"type\":\"delta\",\"text\":\"truncated envelope\n\n",
        "data: {\"type\":\"telemetry\",\"text\":\"not source\"}\n\n",
        "data:\n\n",
        "retry: 1000\n\n",
    ];
    for (i, ev) in sse_events().into_iter().enumerate() {
        wire.push_str(junk[i % junk.len()]);
        wire.push_str(&ev);
    }
    let bytes = wire.as_bytes();
    for piece in bytes.chunks(13) {
        if chunk(stream, piece).is_err() {
            return;
        }
        thread::sleep(Duration::from_millis(2));
    }
    let _ = write!(stream, "0\r\n\r\n");
}

fn serve_sse_lines(stream: &mut TcpStream) {
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n"
    );
    let src = program::PROGRAM;
    let mut at = 0;
    while at < src.len() {
        let mut end = (at + 800).min(src.len());
        while !src.is_char_boundary(end) {
            end -= 1;
        }
        let piece = &src[at..end];
        // Multi-line data with CRLF endings; each piece's newlines are
        // encoded as separate data: lines, rejoined with \n by parser.
        let mut ev = String::from("event: delta\r\n");
        for line in piece.split('\n') {
            ev.push_str("data: ");
            ev.push_str(line);
            ev.push_str("\r\n");
        }
        ev.push_str("\r\n");
        if chunk(stream, ev.as_bytes()).is_err() {
            return;
        }
        thread::sleep(Duration::from_millis(70));
        at = end;
    }
    let _ = chunk(stream, b"event: done\r\ndata: \r\n\r\n");
    let _ = write!(stream, "0\r\n\r\n");
}
