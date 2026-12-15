//! The same untransformed print for the live sleeve and the clipboard.
//! Export from a snapshot of the evaluated properties at click time: no
//! dependence on animation scale, window size, screen DPI or later edits.
#[cfg(not(target_arch = "wasm32"))]
use super::{State, label};
use super::{hex, icon, mono};
#[cfg(not(target_arch = "wasm32"))]
use rune::task::{Reply, spawn_reply};
#[cfg(not(target_arch = "wasm32"))]
use rune::{ClipboardImage, Env, Runtime};
use rune::{El, Pixels, TextStyle, Tx, col, el, row, text};
#[cfg(not(target_arch = "wasm32"))]
use std::time::{Duration, Instant};

#[derive(Clone)]
pub(super) struct Cover {
    pub pixels: Pixels,
    pub title: String,
    pub artist: String,
}

// Render text as native, resolution-independent companions to the print.
// A bounded single-line treatment keeps unwieldy input off the artwork.
fn lettering(raw: &str, max: usize, side: f32, max_size: f32, track: f32) -> El {
    let mut name: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(max + 1)
        .collect();
    if name.chars().count() > max {
        name.pop();
        name.push('…');
    }
    name = name.to_uppercase();
    let units: f32 = name
        .chars()
        .map(|c| {
            let advance = match c {
                'I' | ' ' | '.' | '!' | '1' => 0.38,
                'W' | 'M' | '@' => 1.04,
                c if c.is_ascii() => 0.75,
                _ => 1.1,
            };
            advance + track
        })
        .sum();
    let size = side * max_size.min(0.88 / units.max(1.));
    text(name)
        .font(TextStyle::new(size, 780.).tracking(size * track))
        .color(hex(0xffefce))
        .w(side * 0.91)
}

impl Cover {
    pub fn view(&self, key: &str, side: f32) -> El {
        let paper = hex(0xffefce);
        let small = mono(side * 0.021);
        let title = &self.title;
        let artist = &self.artist;
        let mut stripes = row().gap(side * 0.002).center_y();
        for width in [1, 3, 1, 2, 1, 4, 2, 1, 2, 1, 1, 3, 1, 2, 2, 1] {
            stripes = stripes.child(
                el().w(side * 0.002 * width as f32)
                    .h(side * 0.033)
                    .fill(paper),
            );
        }
        col()
            .key(key.to_owned())
            .size(side, side)
            .pixels(&self.pixels)
            .child(lettering(title, 28, side, 0.146, -0.035).absolute(side * 0.047, side * 0.032))
            .child(lettering(artist, 36, side, 0.025, 0.28).absolute(side * 0.055, side * 0.205))
            .child(
                row()
                    .absolute(side * 0.055, side * 0.912)
                    .w(side * 0.89)
                    .center_y()
                    .gap(side * 0.015)
                    .child(icon("orbit", side * 0.043, paper))
                    .child(text("RN—001   /   STEREO").font(small).color(paper))
                    .child(el().grow(1.))
                    .child(text("33⅓").font(small).color(paper))
                    .child(stripes),
            )
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn export(self) -> Option<ClipboardImage> {
        // Render only this element on a worker. The preview's raster
        // is shared; just the lettering and marks are laid out afresh.
        let (w, h) = self.pixels.size();
        let mut rt = Runtime::new(
            self,
            |c, _| c.view("print", c.pixels.size().0 as f32),
            (w as f32, h as f32),
            Env::new(true, 1.),
        );
        rt.frame(0.);
        rt.capture_subtree_pixels("print")
            .ok()?
            .with_rgba(ClipboardImage::from_rgba)?
    }
}

#[derive(Default)]
pub(super) struct Export {
    pub wake: Option<rune::Waker>,
    #[cfg(not(target_arch = "wasm32"))]
    pending: Option<Reply<Option<ClipboardImage>>>,
    #[cfg(not(target_arch = "wasm32"))]
    notice: Option<(&'static str, Instant)>,
}

impl Export {
    pub fn cancel(&mut self) {
        // Drop the reply so stale work cannot overwrite the clipboard.
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.pending = None;
            self.notice = None;
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn notice(&mut self, message: &'static str, tx: &mut Tx) {
        let duration = Duration::from_secs(2);
        self.notice = Some((message, Instant::now() + duration));
        tx.wake_after(duration);
    }

    #[cfg(target_arch = "wasm32")]
    pub fn poll(&mut self, _generation: u64, _tx: &mut Tx) -> bool {
        false
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn poll(&mut self, generation: u64, tx: &mut Tx) -> bool {
        let Some(result) = self.pending.as_mut().and_then(Reply::take) else {
            return self
                .notice
                .take_if(|(_, end)| Instant::now() >= *end)
                .is_some();
        };
        self.pending = None;
        if let Ok(Some(image)) = result {
            let content = rune::ClipboardContent::default().with_image(image);
            tx.copy_rich_then(content, move |s: &mut State, written, tx| {
                if s.net_gen == generation {
                    s.studio.export.notice(
                        if written.is_ok() {
                            "Copied!"
                        } else {
                            "Copy failed"
                        },
                        tx,
                    );
                }
            });
        } else {
            self.notice("Capture failed", tx);
        }
        true
    }

    #[cfg(target_arch = "wasm32")]
    pub fn button(&self, _cover: Cover, _compact: bool) -> El {
        el()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn button(&self, cover: Cover, compact: bool) -> El {
        let caption = if self.pending.is_some() {
            "Copying…"
        } else {
            self.notice.map_or("Copy cover", |(message, _)| message)
        };
        let mut button = row()
            .key("copy-cover")
            .role("button")
            .label(caption)
            .focusable(true)
            .center_y()
            .h(30.)
            .gap(7.)
            .px(10.)
            .radius(7.)
            .fill(hex(0x242529))
            .hover_fill(hex(0x333439))
            .child(icon("copy", 15., hex(0xe1e2e6)))
            .on_press(move |state: &mut State, tx: &mut Tx| {
                let export = &mut state.studio.export;
                if export.pending.is_some() {
                    return;
                }
                let print = cover.clone();
                export.notice = None;
                match spawn_reply("Side A print", export.wake.clone(), move || print.export()) {
                    Ok(work) => export.pending = Some(work),
                    Err(_) => export.notice("Capture failed", tx),
                }
            });
        if !compact || self.notice.is_some() {
            button = button.child(label(caption, 13., 530., hex(0xe1e2e6)));
        }
        button
    }
}
