//! Travel's host leaf: the evaluated gallery is the index; no local copy
//! of the route, clocks, image URLs or alternate stops.
use crate::{
    Controller, State,
    showcase::{extended, hex, label, mono, skin},
};
use openui_lang::{Element, Library, Value};
use openui_rune::{
    assets::AssetView,
    render::{Palette, render_with},
};
use rune::{Color, El, Pixels, Spring, SurfaceFit, TextStyle, Transition, col, el, row, text};
use std::sync::{Arc, LazyLock};

pub fn controller() -> Controller {
    static LIB: LazyLock<Arc<Library>> =
        LazyLock::new(|| extended(&[("TravelJournal", include_str!("journal.json"))]));
    let mut c = Controller::with_library(LIB.clone());

    macro_rules! photo {
        ($name:literal) => {
            c.register_image(
                concat!("asset:kyoto/", $name),
                include_bytes!(concat!("../../../assets/kyoto/", $name, ".jpg")),
            );
        };
    }
    photo!("inari");
    photo!("bamboo");
    photo!("gold");
    photo!("market");
    photo!("lanterns");

    c
}

pub fn render(s: &State, w: f32, dark: bool) -> (El, Vec<El>) {
    let pal = if dark {
        skin(hex(0xff966e))
    } else {
        Palette::new(false)
    };
    render_with(s, w, &pal, &|node, key| {
        (node.name == "TravelJournal").then(|| journal(s, node, key, w))
    })
}

fn string(v: Option<&Value>) -> &str {
    match v {
        Some(Value::Str(t)) => t,
        _ => "",
    }
}
fn field<'a>(day: &'a Value, name: &str) -> &'a str {
    match day {
        Value::Map(m) => string(m.get(name)),
        _ => "",
    }
}
fn print(s: impl Into<String>, sz: f32, c: Color) -> El {
    text(s.into()).font(mono(sz)).color(c)
}
fn display(s: &str, sz: f32, c: Color) -> El {
    text(s.to_owned())
        .font(
            TextStyle::new(sz, 600.)
                .family(rune::tok::Family::Named("Baskerville, Georgia"))
                .tracking(-sz * 0.035),
        )
        .color(c)
}
fn photo(s: &State, day: &Value) -> El {
    let alt = field(day, "alt");
    let src = field(day, "src");
    let image = el().role("img").label(alt.to_owned());
    if src.is_empty() {
        return image.fill(hex(0x282522));
    }
    match s.ui.controller.asset_view(src) {
        AssetView::Ready(img) => image.pixels_fit(img.pixels(), SurfaceFit::Fill),
        AssetView::Loading => image.fill(hex(0x342b26)),
        _ => image
            .fill(hex(0x282522))
            .label(format!("Photo unavailable: {alt}")),
    }
}

// The same lightweight shading layer keeps lettering legible over all five photos.
fn shade() -> El {
    static FADE: LazyLock<Pixels> = LazyLock::new(|| {
        let mut rgba = Vec::new();
        for i in 0..256 {
            rgba.extend_from_slice(&[14, 10, 8, (210. * (i as f32 / 255.).powi(3)) as u8]);
        }
        Pixels::from_rgba(1, 256, rgba)
    });
    el().pixels(&FADE).absolute(0., 0.).w_full().h_full()
}

fn cover(s: &State, day: &Value, node: &Element, key: &str, compact: bool, index: usize) -> El {
    let milk = hex(0xfff6df);
    let size = if compact { 60. } else { 92. };
    let mut art = col()
        .key(format!("{key}/cover"))
        .clip_rounded(14.)
        .radius(14.)
        .child(
            photo(s, day)
                .key(format!("{key}/hero/{index}"))
                .absolute(0., 0.)
                .w_full()
                .h_full()
                .transition(Transition::opacity()),
        )
        .child(shade())
        .child(
            col()
                .grow(1.)
                .justify_end()
                .items_start()
                .padding(if compact { 18. } else { 28. })
                .child(display(string(node.props.get("city")), size, milk))
                .child(print(
                    string(node.props.get("edition")),
                    if compact { 10. } else { 12. },
                    milk,
                )),
        );
    art = if compact {
        art.w_full().h(188.)
    } else {
        art.w(0.).grow(1.).min_h(354.)
    };
    art
}

fn timeline(line: &str, tint: Color, last: bool) -> El {
    let (time, what) = line.split_once("  ").unwrap_or(("", line));
    let mut mark = el().w(12.).h(14.);
    if !last {
        mark = mark.child(el().w(1.).h(34.).absolute(5., 6.).fill(tint.alpha(0.45)));
    }
    row()
        .w_full()
        .min_h(34.)
        .gap(10.)
        .items_start()
        .child(print(time, 12., tint).w(46.))
        .child(mark.child(el().size(9., 9.).radius(5.).absolute(1., 3.).fill(tint)))
        .child(
            label(what, 14., 560., hex(0x24231e))
                .grow(1.)
                .shrink()
                .min_w(0.)
                .wrap(),
        )
}

// A carved station mark, printed in the day's ink on the ticket.
fn carve(motif: usize) -> Pixels {
    let mut bytes = Vec::new();
    for i in 0..192 * 192 {
        let x = (i % 192) as f32 / 2. - 48.;
        let y = (i / 192) as f32 / 2. - 48.;
        let r = x.hypot(y);
        let a = x.abs();
        let ring = (41.5..44.).contains(&r) || (37.5..38.5).contains(&r);
        let roof = (-20.0..-14.5).contains(&(y + x * x * 0.005)) && a < 29.;
        let gates = ((a - 16. - y * 0.08).abs() < 2.5 && (-16.0..24.).contains(&y))
            || (a < 25. && (-8.0..-4.).contains(&y))
            || (a < 2. && (-17.0..-6.).contains(&y));
        let sun = (x + 3.).hypot(y - 6.) < 7.;
        let water = y > 16. && y < 31. && (y + 2. * (x * 0.28).sin()).rem_euclid(5.) < 1.6;
        let mark = match motif {
            // Bamboo stems, joints and paired leaves.
            1 => {
                let stalk = |u: f32, v: f32| u.abs() < 2.6 && v.rem_euclid(15.) > 1.3;
                let leaf = |u: f32, v: f32| (u / 9.).powi(2) + (v / 2.6).powi(2) < 1.;
                stalk(x + 0.17 * y + 10., y)
                    || stalk(x - 0.13 * y - 8., y + 5.)
                    || leaf(x + 18., y + 9. - (x + 18.) * 0.65)
                    || leaf(x - 1., y + 14. + (x - 1.) * 0.8)
                    || leaf(x - 18., y - 1. + (x - 18.) * 0.57)
                    || leaf(x + 3., y - 11. + (x + 3.) * 0.96)
            }
            // Tiered roof reflected in the pond.
            2 => {
                let tier = |u: f32, b: f32| {
                    (u.abs() < 11. && a < b && u < 0. && u > 0.33 * a - 10.)
                        || ((0.0..5.).contains(&u) && a < b * 0.65 && a.rem_euclid(6.) < 2.5)
                };
                tier(y + 12., 16.)
                    || tier(y, 21.)
                    || tier(y - 12., 26.)
                    || water
                    || (a < 1.8 && (-29.0..-19.).contains(&y))
            }
            // A bowl with steam and a foot.
            3 => {
                (y > 1. && y < 21. && x * x + (y + 6.).powi(2) < 720.)
                    || (a < 12. && (21.0..25.).contains(&y))
                    || (a < 27. && (-4.0..-1.).contains(&y))
                    || ((-25.0..-8.).contains(&y)
                        && a < 15.
                        && (x + 1.6 * (y * 0.5).sin() + 1.5).rem_euclid(10.) < 3.)
            }
            // Folded paper lantern.
            4 => {
                ((x / 19.).powi(2) + (y / 26.).powi(2) < 1.
                    && (y + 0.006 * x * x).rem_euclid(5.) < 3.5)
                    || (a < 12. && (21.0..26.).contains(&y.abs()))
                    || (a < 2. && y.abs() > 24.)
            }
            _ => roof || gates || sun || water,
        };
        let ink = ring || (r < 34. && mark);
        let grain = (i as u32).wrapping_mul(2654435761) >> 24;
        bytes.extend_from_slice(&[
            255,
            255,
            255,
            if ink && grain > 13 {
                (172 + grain / 3).min(255) as u8
            } else {
                0
            },
        ]);
    }
    Pixels::from_rgba(192, 192, bytes)
}

fn stamp(color: Color, active: bool, key: &str, index: usize, side: f32) -> El {
    static PRINTS: [std::sync::OnceLock<Pixels>; 5] = [const { std::sync::OnceLock::new() }; 5];
    let block = PRINTS[index % 5].get_or_init(|| carve(index % 5));
    el().key(format!("{key}/stamp"))
        .size(side, side)
        .pixels(block)
        .pixels_tint(color)
        .motion(Spring::new(0.4, 0.16))
        .rotate(if active { 0.16 } else { -0.18 })
        .scale(if active { 1.08 } else { 1. })
}

fn ink(index: usize) -> Color {
    hex([0xb43820, 0x286446, 0x88560a, 0x894459, 0x374f7a][index % 5])
}
fn ticket(s: &State, key: &str, day: &Value, i: usize, width: f32) -> El {
    let tint = ink(i);
    let paper = hex(0xfff2d9);
    let small = width < 405.;
    let (start, note) = match day {
        Value::Map(m) => match m.get("start") {
            Some(Value::Element(h)) => (
                string(h.props.get("title")),
                string(h.props.get("subtitle")),
            ),
            _ => ("", ""),
        },
        _ => ("", ""),
    };
    let option = field(day, "option");
    let id = format!("{key}/route#{i}");
    let detour = s.ui.carousel.get(&id) == Some(&1);
    let mut choice = row().gap(6.).w_full();
    for (n, title) in ["Easy route", option].iter().enumerate() {
        let picked = usize::from(detour) == n;
        let bind = id.clone();
        choice = choice.child(
            row()
                .key(format!("{id}/{n}"))
                .role("button")
                .focusable(true)
                .label(title.to_string())
                .focus_selected(picked)
                .grow(1.)
                .w(0.)
                .min_h(38.)
                .radius(8.)
                .center()
                .fill(if picked { tint } else { tint.alpha(0.09) })
                .hover_fill(if picked { tint } else { tint.alpha(0.17) })
                .on_press(move |s: &mut State| {
                    s.ui.carousel.insert(bind.clone(), n);
                })
                .child(
                    label(
                        *title,
                        if small { 12. } else { 14. },
                        650.,
                        if picked { paper } else { tint },
                    )
                    .wrap(),
                ),
        );
    }
    let pad = if small { 14. } else { 20. };
    let top = row().w_full().center_y().child(
        col()
            .grow(1.)
            .min_w(0.)
            .gap(5.)
            .child(
                print(
                    format!("DAY  {:02}   /   {}", i + 1, field(day, "caption")),
                    11.,
                    tint,
                )
                .wrap(),
            )
            .child(
                display(
                    field(day, "title"),
                    if small { 26. } else { 36. },
                    hex(0x231e19),
                )
                .wrap(),
            ),
    );
    let top = if width < 338. {
        top
    } else {
        top.child(stamp(tint, detour, key, i, if small { 56. } else { 70. }))
    };
    let mut sheet = col()
        .key(format!("{key}/slip"))
        .padding(pad)
        .radius(14.)
        .fill(paper)
        .gap(8.)
        .child(top)
        .child(el().h(1.).w_full().fill(tint.alpha(0.34)))
        .child(label(note, 15., 440., hex(0x494036)).w_full().wrap())
        .child(el().grow(1.))
        .child(
            col()
                .w_full()
                .child(timeline(start, tint, false))
                .child(timeline(field(day, "middle"), tint, false))
                .child(timeline(
                    field(day, if detour { "detour" } else { "easy" }),
                    tint,
                    true,
                )),
        );
    if !option.is_empty() {
        sheet = sheet.child(choice);
    }
    sheet
}

fn journal(s: &State, node: &Element, key: &str, width: f32) -> El {
    let images = match node.props.get("album") {
        Some(Value::Element(g)) => match g.props.get("images") {
            Some(Value::List(v)) => v.as_slice(),
            _ => &[],
        },
        _ => &[],
    };
    let days = &images[..images.len().min(6)];
    let compact = width < 790.;
    let current =
        s.ui.carousel
            .get(key)
            .copied()
            .unwrap_or(0)
            .min(days.len().saturating_sub(1));
    let day = days.get(current).unwrap_or(&Value::Null);
    let art = cover(s, day, node, key, compact, current);
    if field(day, "title").is_empty() {
        return col().key(key.to_string()).w_full().child(if compact {
            art
        } else {
            row().w_full().child(art)
        });
    }
    let mut strip = row().w_full().gap(if compact { 6. } else { 12. });
    for (i, d) in days.iter().enumerate() {
        let selected = i == current;
        let title = field(d, "title");
        let id = key.to_string();
        let frame = if selected {
            hex(0xffedd0)
        } else {
            hex(0x272728)
        };
        let fg = if selected {
            hex(0x241d17)
        } else {
            hex(0xfff6ed)
        };
        let mut tab = col()
            .key(format!("{key}/pick#{i}"))
            .role("button")
            .focusable(true)
            .focus_selected(selected)
            .label(format!("Show day {}: {title}", i + 1))
            .grow(1.)
            .w(0.)
            .min_w(0.)
            .padding(3.)
            .gap(5.)
            .radius(10.)
            .fill(frame)
            .hover_fill(if selected { frame } else { hex(0x47423f) })
            .child(
                photo(s, d)
                    .w_full()
                    .h(if compact { 44. } else { 72. })
                    .radius(8.),
            );
        let mut caption = row().center_y().gap(8.).h(23.).px(5.).w_full().child(print(
            format!("{:02}", i + 1),
            11.,
            if selected { ink(i) } else { hex(0xbcb7ae) },
        ));
        if !compact {
            caption = caption.child(label(title, 13., 620., fg).wrap());
        } else {
            caption = caption.justify_center();
        }
        if !title.is_empty() {
            tab = tab.on_press(move |s: &mut State| {
                s.ui.carousel.insert(id.clone(), i);
            });
        }
        strip = strip.child(tab.child(caption));
    }
    let sheet_width = (width * 0.38).clamp(384., 510.);
    let sheet = ticket(
        s,
        key,
        day,
        current,
        if compact { width } else { sheet_width },
    );
    let book = col().key(key.to_owned()).w_full().gap(12.);
    if compact {
        book.child(art).child(strip).child(sheet.w_full())
    } else {
        book.child(
            row()
                .w_full()
                .items_stretch()
                .gap(12.)
                .child(art)
                .child(sheet.w(sheet_width)),
        )
        .child(strip)
    }
}
