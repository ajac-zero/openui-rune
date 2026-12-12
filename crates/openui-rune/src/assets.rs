//! Bounded, off-thread image loading for model-referenced images.
//!
//! Model output never fetches by itself: the [`crate::Controller`]
//! scans the evaluated tree for image sources, checks each against the
//! host [`crate::Policy`], and enqueues allowed ones on a small worker
//! pool. Results land in a bounded cache keyed by URL (entry and byte
//! caps with tombstone eviction); the renderer shows loading /
//! blocked / failed states honestly instead of blank boxes. Fetches
//! are GET-only with manual bounded redirects (every hop re-validated
//! against policy), no credentials are ever sent, and decode runs on
//! the worker with byte/dimension caps. Queued jobs from a superseded
//! document generation are dropped before fetching; a fetch already
//! in flight runs to its bounded timeout/size end.
//!
//! Destination policy is name-based (host allowlist / loopback opt-in)
//! and re-validated per redirect hop. It is **not** DNS pinning: no
//! protection against DNS rebinding to private addresses is claimed
//! for allowlisted https hosts — hosts that need address-level
//! guarantees must front fetches with their own resolving proxy.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openui_lang::{Element, Value};
use rune::Pixels;

use crate::Policy;

pub const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_IMAGE_DIMENSION: u32 = 8192;
pub const MAX_DECODED_PIXELS: u64 = 16_777_216;
pub const MAX_THUMB_DIMENSION: u32 = 1024;
const MAX_REDIRECTS: usize = 3;
const MAX_IN_FLIGHT: usize = 8;
const WORKERS: usize = 2;
/// Hard caps on the decoded cache: at most this many ready images and
/// this many decoded RGBA bytes. Overflow evicts oldest-first into a
/// Failed tombstone (visible diagnostic, no reload thrash).
pub const MAX_CACHE_ENTRIES: usize = 16;
pub const MAX_CACHE_BYTES: usize = 32 * 1024 * 1024;
/// Cap on distinct image URLs one document may reference.
pub const MAX_REFERENCED_URLS: usize = 32;

/// A decoded raster image, capped in size for the cache.
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pixels: Pixels,
}

impl DecodedImage {
    /// Rune pixel buffer for painting (cheap Arc clone inside).
    pub fn pixels(&self) -> &Pixels {
        &self.pixels
    }
}

/// Renderer-facing snapshot of one image URL.
pub enum AssetView {
    /// Fetch/decode queued or in flight.
    Loading,
    /// Ready pixels.
    Ready(Arc<DecodedImage>),
    /// Fetch or decode failed (message is secret-free).
    Failed(String),
    /// Host policy refused the URL (message is secret-free).
    Blocked(String),
}

type AssetResult = (u64, String, Result<Arc<DecodedImage>, String>);

#[derive(Clone)]
enum AssetState {
    Loading,
    Ready(Arc<DecodedImage>),
    Failed(String),
}

struct Job {
    epoch: u64,
    url: String,
    policy: Policy,
}

pub(crate) struct AssetStore {
    states: HashMap<String, AssetState>,
    /// Ready URLs in insertion order (eviction priority).
    ready_order: Vec<String>,
    needed: Vec<String>,
    epoch: u64,
    current_epoch: Arc<std::sync::atomic::AtomicU64>,
    jobs_tx: Option<std::sync::mpsc::SyncSender<Job>>,
    results_rx: Option<std::sync::mpsc::Receiver<AssetResult>>,
    shutdown: Arc<AtomicBool>,
}

impl Default for AssetStore {
    fn default() -> Self {
        AssetStore {
            states: HashMap::new(),
            ready_order: Vec::new(),
            needed: Vec::new(),
            epoch: 0,
            current_epoch: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            jobs_tx: None,
            results_rx: None,
            shutdown: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl AssetStore {
    /// URLs referenced by the most recently observed tree.
    pub fn needed(&self) -> &[String] {
        &self.needed
    }

    /// Drop cached/in-flight state (new document generation). Workers
    /// keep running; their stale-epoch results are fenced on pump.
    pub fn clear(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.current_epoch
            .store(self.epoch, std::sync::atomic::Ordering::SeqCst);
        self.states.clear();
        self.ready_order.clear();
        self.needed.clear();
    }

    fn ensure_workers(&mut self) {
        if self.jobs_tx.is_some() {
            return;
        }
        let (job_tx, job_rx) = std::sync::mpsc::sync_channel::<Job>(32);
        let (res_tx, res_rx) = std::sync::mpsc::sync_channel(32);
        let job_rx = Arc::new(Mutex::new(job_rx));
        let shutdown = self.shutdown.clone();
        let current_epoch = self.current_epoch.clone();
        for _ in 0..WORKERS {
            let job_rx = job_rx.clone();
            let res_tx = res_tx.clone();
            let shutdown = shutdown.clone();
            let current_epoch = current_epoch.clone();
            std::thread::spawn(move || {
                loop {
                    let job = {
                        let guard = job_rx.lock().expect("job lock");
                        guard.recv()
                    };
                    let Ok(job) = job else { return };
                    if shutdown.load(Ordering::SeqCst) {
                        return;
                    }
                    // Drop queued work from a superseded generation
                    // before any network traffic happens.
                    if job.epoch != current_epoch.load(Ordering::SeqCst) {
                        continue;
                    }
                    let result = fetch_and_decode(&job.url, &job.policy);
                    let _ = res_tx.send((job.epoch, job.url, result));
                }
            });
        }
        self.jobs_tx = Some(job_tx);
        self.results_rx = Some(res_rx);
    }

    /// Observe the current tree's image needs under `policy`: enqueue
    /// newly seen allowed URLs (bounded), evict state for URLs no
    /// longer referenced so the cache cannot grow without bound.
    pub fn observe(&mut self, policy: &Policy, needed: &[String]) {
        self.needed = needed.to_vec();
        let needed_set: HashSet<&str> = needed.iter().map(String::as_str).collect();
        self.states
            .retain(|url, _| needed_set.contains(url.as_str()));
        let mut in_flight = self
            .states
            .values()
            .filter(|s| matches!(s, AssetState::Loading))
            .count();
        for (idx, url) in needed.iter().enumerate() {
            if idx >= MAX_REFERENCED_URLS && !self.states.contains_key(url) {
                self.states.insert(
                    url.clone(),
                    AssetState::Failed(format!(
                        "too many images in document (limit {MAX_REFERENCED_URLS})"
                    )),
                );
                continue;
            }
            if self.states.contains_key(url) {
                continue;
            }
            if policy.image_url_error(url).is_some() {
                // Blocked is computed at view time; nothing to enqueue.
                continue;
            }
            if in_flight >= MAX_IN_FLIGHT {
                // Defer: a later observe (next commit/pump) retries.
                continue;
            }
            self.ensure_workers();
            let job = Job {
                epoch: self.epoch,
                url: url.clone(),
                policy: policy.clone(),
            };
            if let Some(tx) = &self.jobs_tx
                && tx.try_send(job).is_ok()
            {
                self.states.insert(url.clone(), AssetState::Loading);
                in_flight += 1;
            }
        }
    }

    /// True while any image fetch is still in flight, so a host with no
    /// other work can keep scheduling polls until it lands.
    pub fn loading(&self) -> bool {
        // Only fetches the current tree still needs count: a Loading
        // entry for a URL nothing references any more is pruned by
        // the next `observe`, and must not keep a host polling.
        self.states
            .iter()
            .any(|(url, s)| matches!(s, AssetState::Loading) && self.needed.contains(url))
    }

    /// Drain finished worker results into the cache (non-blocking).
    /// Returns true when any state changed (hosts use this to
    /// invalidate the window even when no stream events arrived).
    pub fn pump(&mut self) -> bool {
        let Some(rx) = &self.results_rx else {
            return false;
        };
        let mut changed = false;
        while let Ok((epoch, url, result)) = rx.try_recv() {
            if epoch != self.epoch {
                continue;
            }
            if !self.needed.iter().any(|n| n == &url) {
                continue;
            }
            let state = match result {
                Ok(img) => {
                    if !self.ready_order.iter().any(|u| u == &url) {
                        self.ready_order.push(url.clone());
                    }
                    AssetState::Ready(img)
                }
                Err(msg) => AssetState::Failed(msg),
            };
            self.states.insert(url, state);
            changed = true;
        }
        if changed {
            self.enforce_cache_bounds();
        }
        changed
    }

    /// Evict oldest Ready entries (to Failed tombstones) until entry
    /// and decoded-byte caps hold.
    fn enforce_cache_bounds(&mut self) {
        loop {
            let mut count = 0usize;
            let mut bytes = 0usize;
            for st in self.states.values() {
                if let AssetState::Ready(img) = st {
                    count += 1;
                    bytes += (img.width as usize) * (img.height as usize) * 4;
                }
            }
            if count <= MAX_CACHE_ENTRIES && bytes <= MAX_CACHE_BYTES {
                break;
            }
            let Some(victim) = self.ready_order.first().cloned() else {
                break;
            };
            self.ready_order.remove(0);
            if matches!(self.states.get(&victim), Some(AssetState::Ready(_))) {
                self.states.insert(
                    victim,
                    AssetState::Failed("image cache limit reached".to_string()),
                );
            }
        }
    }

    pub fn view(&self, policy: &Policy, url: &str) -> AssetView {
        if let Some(msg) = policy.image_url_error(url) {
            return AssetView::Blocked(msg);
        }
        match self.states.get(url) {
            Some(AssetState::Ready(img)) => AssetView::Ready(img.clone()),
            Some(AssetState::Failed(msg)) => AssetView::Failed(msg.clone()),
            _ => AssetView::Loading,
        }
    }
}

/// Every image URL referenced by the tree, in first-seen order:
/// `src`/`bgImageSrc` string props, `images` lists, and `image`
/// maps/elements carrying a `src`. Policy decides what may fetch.
pub fn collect_image_srcs(root: &Element) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    collect_into(root, &mut out);
    out
}

fn push_src(out: &mut Vec<String>, v: &Value) {
    if let Value::Str(s) = v
        && !s.is_empty()
        && !out.iter().any(|x| x == s)
    {
        out.push(s.clone());
    }
}

fn collect_into(el: &Element, out: &mut Vec<String>) {
    for (k, v) in &el.props {
        match (k.as_str(), v) {
            ("src" | "bgImageSrc", Value::Str(_)) => push_src(out, v),
            ("images", Value::List(items)) => {
                for it in items {
                    match it {
                        Value::Str(_) => push_src(out, it),
                        Value::Element(e) => {
                            if let Some(src) = e.props.get("src") {
                                push_src(out, src);
                            }
                        }
                        Value::Map(m) => {
                            if let Some(src) = m.get("src") {
                                push_src(out, src);
                            }
                        }
                        _ => {}
                    }
                }
            }
            ("image", Value::Map(m)) => {
                if let Some(src) = m.get("src") {
                    push_src(out, src);
                }
            }
            ("image", Value::Element(e)) => {
                if let Some(src) = e.props.get("src") {
                    push_src(out, src);
                }
            }
            ("image", Value::Str(_)) => push_src(out, v),
            _ => {}
        }
    }
    for v in el.props.values() {
        walk_value(v, out);
    }
}

fn walk_value(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Element(e) => collect_into(e, out),
        Value::List(items) => {
            for it in items {
                walk_value(it, out);
            }
        }
        Value::Map(m) => {
            for mv in m.values() {
                walk_value(mv, out);
            }
        }
        _ => {}
    }
}

/// Resolve a redirect Location against the current URL with the
/// standard URL algorithm (relative paths, `?query`, `../` all work),
/// then re-validate scheme, credentials, and host policy for the hop.
fn resolve_redirect(base: &url::Url, location: &str, policy: &Policy) -> Result<url::Url, String> {
    let next = base
        .join(location)
        .map_err(|_| "invalid redirect Location".to_string())?;
    if base.scheme() == "https" && next.scheme() == "http" {
        return Err("redirect downgraded https to http".to_string());
    }
    if let Some(msg) = policy.image_url_error(next.as_str()) {
        return Err(format!("redirect blocked: {msg}"));
    }
    Ok(next)
}

/// GET one image (manual bounded redirects, each hop re-validated,
/// no credentials), then decode. Runs on a worker thread.
fn fetch_and_decode(url: &str, policy: &Policy) -> Result<Arc<DecodedImage>, String> {
    if let Some(msg) = policy.image_url_error(url) {
        return Err(format!("blocked: {msg}"));
    }
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(5))
        .timeout_read(Duration::from_secs(10))
        .redirects(0)
        .max_idle_connections(0)
        .build();
    let mut current = url::Url::parse(url).map_err(|_| "invalid image URL".to_string())?;
    let mut hops = 0usize;
    let resp = loop {
        // Secret-free errors: never the dependency Display text, which
        // can embed the full request URL.
        let resp = match agent.get(current.as_str()).set("Accept", "image/*").call() {
            Ok(r) => r,
            Err(ureq::Error::Status(code, _)) => {
                return Err(format!("HTTP {code}"));
            }
            Err(_) => return Err("request failed".to_string()),
        };
        let status = resp.status();
        if (300..400).contains(&status) {
            if hops >= MAX_REDIRECTS {
                return Err("too many redirects".to_string());
            }
            hops += 1;
            let Some(location) = resp.header("Location").map(str::to_string) else {
                return Err(format!("HTTP {status} without Location"));
            };
            current = resolve_redirect(&current, &location, policy)?;
            continue;
        }
        if !(200..300).contains(&status) {
            return Err(format!("HTTP {status}"));
        }
        break resp;
    };
    if let Some(ct) = resp.header("Content-Type") {
        let ct = ct.trim().to_ascii_lowercase();
        if !ct.starts_with("image/") {
            return Err(format!("unsupported content type: {ct}"));
        }
        if ct.starts_with("image/svg") {
            return Err("SVG images are not decoded; provide a raster image".to_string());
        }
    }
    let mut bytes = Vec::new();
    use std::io::Read as _;
    resp.into_reader()
        .take((MAX_IMAGE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("read failed ({:?})", e.kind()))?;
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err("image exceeds size limit".to_string());
    }
    decode_image(&bytes)
}

/// Decode raster bytes with dimension/allocation caps and a
/// thumbnail ceiling so one model image cannot exhaust memory.
fn decode_image(bytes: &[u8]) -> Result<Arc<DecodedImage>, String> {
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| format!("unrecognized image: {e}"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIMENSION);
    limits.max_image_height = Some(MAX_IMAGE_DIMENSION);
    limits.max_alloc = Some(64 * 1024 * 1024);
    let mut reader = reader;
    reader.limits(limits);
    let img = reader.decode().map_err(|e| format!("decode failed: {e}"))?;
    let (w, h) = (img.width(), img.height());
    if u64::from(w) * u64::from(h) > MAX_DECODED_PIXELS {
        return Err("image dimensions exceed limit".to_string());
    }
    let img = if w.max(h) > MAX_THUMB_DIMENSION {
        img.thumbnail(MAX_THUMB_DIMENSION, MAX_THUMB_DIMENSION)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let (width, height) = (rgba.width(), rgba.height());
    let pixels = Pixels::from_rgba(width, height, rgba.into_raw());
    Ok(Arc::new(DecodedImage {
        width,
        height,
        pixels,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> Policy {
        Policy {
            allow_loopback_images: true,
            ..Policy::default()
        }
    }

    #[test]
    fn policy_gates_schemes_hosts_and_credentials() {
        let p = policy();
        assert!(p.image_url_error("http://127.0.0.1:9/x.png").is_none());
        assert!(p.image_url_error("http://localhost/x.png").is_none());
        assert!(p.image_url_error("https://example.com/x.png").is_some());
        assert!(p.image_url_error("file:///etc/passwd").is_some());
        assert!(
            p.image_url_error("http://127.0.0.1@evil.example/x.png")
                .is_some()
        );
        // Malformed URLs fail closed (canary regression).
        for bad in [
            "%%%CANARY_INVALID_URL",
            "http://",
            "://missing-scheme",
            "http://[::1",
            "",
        ] {
            assert!(p.image_url_error(bad).is_some(), "{bad:?} must be refused");
        }
        let mut p2 = Policy::default();
        assert!(p2.image_url_error("http://127.0.0.1/x.png").is_some());
        p2.image_hosts.push("cdn.example".into());
        assert!(p2.image_url_error("https://cdn.example/x.png").is_none());
        assert!(
            p2.image_url_error("https://sub.cdn.example/x.png")
                .is_some()
        );
    }

    #[test]
    fn cache_bounds_evict_oldest_to_tombstones() {
        fn img(w: u32, h: u32) -> Arc<DecodedImage> {
            Arc::new(DecodedImage {
                width: w,
                height: h,
                pixels: Pixels::from_rgba(w, h, vec![0u8; (w * h * 4) as usize]),
            })
        }
        // Entry cap: 17 ready -> oldest evicted to a Failed tombstone.
        let mut store = AssetStore::default();
        for i in 0..17 {
            let url = format!("http://127.0.0.1/{i}.png");
            store.ready_order.push(url.clone());
            store.states.insert(url, AssetState::Ready(img(1, 1)));
        }
        store.enforce_cache_bounds();
        let ready = store
            .states
            .values()
            .filter(|s| matches!(s, AssetState::Ready(_)))
            .count();
        assert_eq!(ready, MAX_CACHE_ENTRIES);
        assert!(matches!(
            store.states.get("http://127.0.0.1/0.png"),
            Some(AssetState::Failed(m)) if m.contains("cache limit")
        ));
        // Byte cap: 9 x 1024x1024 (4 MiB each) -> at most 32 MiB ready.
        let mut store = AssetStore::default();
        for i in 0..9 {
            let url = format!("http://127.0.0.1/big{i}.png");
            store.ready_order.push(url.clone());
            store.states.insert(url, AssetState::Ready(img(1024, 1024)));
        }
        store.enforce_cache_bounds();
        let bytes: usize = store
            .states
            .values()
            .map(|s| match s {
                AssetState::Ready(im) => (im.width * im.height * 4) as usize,
                _ => 0,
            })
            .sum();
        assert!(bytes <= MAX_CACHE_BYTES, "bytes {bytes} over cap");
        assert_eq!(bytes, 8 * 1024 * 1024 * 4);
    }

    #[test]
    fn decode_caps_and_formats() {
        // Encode a tiny PNG with the same crate we decode with.
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(3, 2, image::Rgba([200, 30, 30, 255]))
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .expect("encode png");
        let img = decode_image(&png).expect("png decodes");
        assert_eq!((img.width, img.height), (3, 2));
        assert!(decode_image(b"<svg xmlns='http://www.w3.org/2000/svg'></svg>").is_err());
        assert!(decode_image(b"not an image").is_err());
    }
}
