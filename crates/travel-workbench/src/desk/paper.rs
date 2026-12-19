//! Native documents. All changing inputs come from evaluated OpenUI props:
//! the receipt reads a mutation result, the seal a validated action.
//! Neither leaf can perform the underlying action.
use super::{LILAC, MINT, code, hex, icon, label, number};
use crate::{Mode, State};
use openui_lang::{Element, Value};
use rune::Tx;
use rune::{Color, El, Shape, Spring, canvas, col, el, row};
use std::f32::consts::TAU;
use std::fmt::Write as _;

fn string<'a>(e: &'a Element, k: &str) -> &'a str {
    match e.props.get(k) {
        Some(Value::Str(v)) => v,
        _ => "",
    }
}
fn yes(e: &Element, k: &str) -> bool {
    matches!(e.props.get(k), Some(Value::Bool(true)))
}
fn line(s: &str, cap: usize) -> String {
    let mut it = s.chars().filter(|ch| !ch.is_control());
    let mut word: String = it.by_ref().take(cap).collect();
    if it.next().is_some() {
        word.push('…')
    }
    word
}
fn dollars(cents: usize) -> String {
    format!("${}.{:02}", cents / 100, cents % 100)
}

fn edge(up: bool, ink: Color) -> El {
    let mut shape = Shape::new().view_box(480., 8.);
    let (a, b) = if up { (8., 0.) } else { (0., 8.) };
    for i in 0..40 {
        let x = 12. * i as f32;
        shape = shape.fill([[x, a], [x + 6., b], [x + 12., a]], ink);
    }
    canvas(shape).w_full().h(7.)
}

fn strip(key: &str, source: &str, ink: Color) -> El {
    // A decorative strip derived from the reference, not a payment code.
    let mut marks = Shape::new();
    let mut x = 0.;
    for byte in source.bytes().take(24) {
        for shift in [0, 2, 4, 6] {
            let stroke = 1. + ((byte >> shift) & 3) as f32;
            marks = marks.rect([x, 0., stroke, 30.], ink);
            x += stroke + 1. + ((byte >> shift) & 1) as f32;
        }
    }
    canvas(marks.view_box(x.max(1.), 30.))
        .key(format!("{key}/strip"))
        .w(164.)
        .h(30.)
}

fn stamp(word: &str, shade: Color, posted: bool, key: &str) -> El {
    el().key(format!("{key}/stamp"))
        .motion(Spring::new(0.44, 0.12))
        .fill(shade)
        .radius(6.)
        .padding(2.)
        .rotate(if posted { -0.14 } else { -0.04 })
        .scale(if posted { 1. } else { 0.88 })
        .child(
            el().fill(hex(0xf6f1e4)).radius(4.).padding(3.).child(
                el().px(12.)
                    .py(6.)
                    .radius(2.)
                    .fill(shade.alpha(0.10))
                    .child(code(word, 15., shade)),
            ),
        )
}

pub(super) fn receipt(node: &Element, key: &str, width: f32) -> El {
    let cents = number(node.props.get("cents"));
    let order = line(string(node, "order"), 10);
    let status = string(node, "status");
    let id = line(string(node, "receipt"), 18);
    let ok = status == "success" && !id.is_empty();
    let (word, tint) = match status {
        "error" => ("TIMEOUT", hex(0xbc3f29)),
        "loading" => ("PENDING", hex(0x865722)),
        _ if ok => ("REFUNDED", hex(0x04745e)),
        _ => ("DUE", hex(0xad491f)),
    };
    let reason = match string(node, "reason") {
        "duplicate-charge" => "Duplicate charge",
        "customer-cancelled" => "Cancellation",
        _ => "Other",
    };
    let bg = hex(0xf6f1e4);
    let ink = hex(0x20201c);
    let quiet = hex(0x636059);
    let compact = width < 440.;
    let meta = |left: &str, right: &str, c: Color| {
        row()
            .w_full()
            .center_y()
            .gap(10.)
            .child(label(left, 14., 540., ink).min_w(0.).grow(1.).wrap())
            .child(code(right, 13., c))
    };
    let divider = || {
        let mut rule = Shape::new().view_box(440., 2.);
        for i in 0..55 {
            rule = rule.rect([i as f32 * 8., 0., 4., 1.], ink.alpha(0.42));
        }
        canvas(rule).w_full().h(2.)
    };
    let head = row()
        .center_y()
        .gap(8.)
        .w_full()
        .child(icon("wind", 22., ink))
        .child(label("Northwind", 19., 750., ink))
        .child(el().grow(1.))
        .child(code(format!("#{order}"), 14., ink));
    let mut mark = row()
        .center_y()
        .w_full()
        .gap(8.)
        .child(label(
            dollars(cents),
            if compact { 32. } else { 46. },
            750.,
            ink,
        ))
        .child(el().grow(1.));
    if width >= 335. {
        mark = mark.child(stamp(word, tint, ok, key));
    }
    let reference = if ok { id } else { format!("NW-{order}-02") };
    let mut base = row().w_full().gap(10.).center_y().child(
        col()
            .gap(5.)
            .child(code(if ok { "RECEIPT" } else { "CAPTURE" }, 10., quiet))
            .child(code(&reference, 12., ink)),
    );
    if !compact {
        base = base
            .child(el().grow(1.))
            .child(strip(key, &format!("{order}-{reference}"), ink));
    }
    let credit = if ok {
        format!("−{}", dollars(cents))
    } else {
        "—".to_string()
    };
    let body = col()
        .w_full()
        .fill(bg)
        .px(if compact { 20. } else { 30. })
        .py(24.)
        .gap(17.)
        .child(head)
        .child(divider())
        .child(
            col()
                .w_full()
                .gap(5.)
                .child(code(
                    if ok {
                        "RETURNED  /  USD"
                    } else {
                        "REFUND DUE  /  USD"
                    },
                    11.,
                    quiet,
                ))
                .child(mark),
        )
        .child(
            col()
                .w_full()
                .gap(12.)
                .child(meta("14:14   Original payment", &dollars(cents), ink))
                .child(meta("14:15   Retry", &dollars(cents), ink))
                .child(meta(reason, &credit, tint)),
        )
        .child(divider())
        .child(meta(
            "Net charged",
            &dollars(if ok { cents } else { cents * 2 }),
            ink,
        ))
        .child(
            row()
                .gap(7.)
                .center_y()
                .child(icon(
                    if yes(node, "matched") {
                        "circle-check"
                    } else {
                        "clock"
                    },
                    15.,
                    quiet,
                ))
                .child(label(
                    if yes(node, "matched") {
                        "Statement matched"
                    } else {
                        "Checking statement"
                    },
                    13.,
                    560.,
                    quiet,
                )),
        )
        .child(divider())
        .child(base);
    col()
        .w_full()
        .items_center()
        .label(format!("Status: {status}"))
        .role("group")
        .child(
            col()
                .w(width.min(490.))
                .child(edge(true, bg))
                .child(body)
                .child(edge(false, bg)),
        )
}

// The fine lines on the embossed seal have fixed geometry. Rasterize
// their coverage once, then tint and animate one Retina-resolution layer.
// Stroking each petal per frame would retessellate thousands of edges
// on every keystroke in the reviewer field.
fn engraving() -> rune::Pixels {
    const N: usize = 384;
    let mut pixels = vec![0u8; 4 * N * N];
    let phases: Vec<_> = (0..14)
        .map(|j| {
            let t = j as f32 / 14.;
            let (sin, cos) = (t * TAU).sin_cos();
            (52. + 14. * t, sin, cos)
        })
        .collect();
    for (i, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let coord = |v: usize| (v as f32 + 0.5) * 160. / N as f32 - 80.;
        let (x, y) = (coord(i % N), coord(i / N));
        let r = (x * x + y * y).sqrt();
        if !(33.0..78.0).contains(&r) {
            continue;
        }
        let mut coverage = 0_f32;
        for circle in [34., 39., 77.] {
            coverage = coverage.max((1.55 - 2. * (r - circle).abs()).clamp(0., 1.) * 0.82);
        }
        if (42.0..76.0).contains(&r) {
            let (sin, cos) = (18. * y.atan2(x)).sin_cos();
            for &(mid, sp, cp) in &phases {
                let radial = r - mid - 9. * (cos * cp - sin * sp);
                let slope = 162. * (sin * cp + cos * sp) / r;
                let distance = radial.abs() / (1. + slope * slope).sqrt();
                coverage += (1. - coverage) * 0.64 * (1.25 - 2. * distance).clamp(0., 1.);
            }
        }
        pixel.copy_from_slice(&[255, 255, 255, (255. * coverage).round() as u8]);
    }
    rune::Pixels::from_rgba(N as u32, N as u32, pixels)
}
fn seal(active: bool, ink: Color, key: &str, side: f32) -> El {
    static PRINT: std::sync::LazyLock<rune::Pixels> = std::sync::LazyLock::new(engraving);
    el().size(side, side)
        .items_center()
        .justify_center()
        .child(
            el().pixels(&PRINT)
                .pixels_tint(ink)
                .size(side, side)
                .absolute(0., 0.)
                .key(format!("{key}/seal"))
                .motion(Spring::new(0.6, 0.07))
                .rotate(if active { 0.61 } else { 0. })
                .scale(if active { 1. } else { 0.93 }),
        )
        .child(icon(
            if active { "check" } else { "scale" },
            side * 0.26,
            ink,
        ))
}

pub(super) fn review(node: &Element, key: &str, width: f32, s: &State) -> El {
    let signed = yes(node, "signed");
    let ready = yes(node, "attested");
    let ink = if signed { hex(MINT) } else { hex(LILAC) };
    let compact = width < 455.;
    let state = if signed {
        "SIGNED"
    } else if ready {
        "ATTESTED"
    } else {
        "DRAFT"
    };
    let name = string(node, "name").trim();
    let by = if name.is_empty() {
        "Awaiting reviewer".into()
    } else {
        line(name, 26)
    };
    let verdict = match string(node, "decision") {
        "reject" => "Reject",
        "approve" => "Approve as-is",
        _ => "Request changes",
    };
    let fg = hex(0xf7f5fb);
    let info = col()
        .gap(8.)
        .grow(1.)
        .min_w(0.)
        .child(code(format!("REVIEW   /   {state}"), 11., ink))
        .child(
            label(
                line(string(node, "vendor"), 48),
                if compact { 18. } else { 22. },
                680.,
                fg,
            )
            .w_full()
            .wrap_anywhere(),
        )
        .child(
            label("Master processing agreement", 13., 520., hex(0xc3c0d0))
                .w_full()
                .wrap(),
        );
    let size = if compact { 88. } else { 124. };
    let mut header = row().center_y().w_full().gap(8.).child(info);
    if width > 310. {
        header = header.child(seal(signed, ink, key, size));
    }
    let proof = col()
        .w_full()
        .radius(14.)
        .px(if compact { 17. } else { 24. })
        .py(17.)
        .gap(12.)
        .fill(if signed { hex(0x17332f) } else { hex(0x29233c) })
        .child(header)
        .child(el().h(1.).w_full().fill(ink.alpha(0.26)))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(14.)
                .child(label(verdict, if compact { 14. } else { 16. }, 680., ink))
                .child(el().grow(1.))
                .child(label(by, 14., 560., fg).min_w(0.).shrink().wrap_anywhere()),
        );
    if !signed {
        return proof;
    }
    // The editable table is no longer mounted. Use the user's actual
    // field, falling back to Query rows only if it was never edited.
    let field = s.ui.controller.field_value(None, "redlines");
    let rows = if matches!(field, Value::List(_)) {
        &field
    } else {
        node.props.get("rows").unwrap_or(&Value::Null)
    };
    let mut summary = format!(
        "INC-2048 · {} · simulated review\nReviewer: {name}\nDecision: {verdict}\n",
        string(node, "vendor")
    );
    let mut entries = col().gap(12.).w_full();
    if let Value::List(items) = rows {
        for row in items.iter().take(3) {
            let Value::Map(m) = row else {
                continue;
            };
            let Some(Value::List(cells)) = m.get("values") else {
                continue;
            };
            let [Value::Str(clause), Value::Str(risk), Value::Str(edit)] = cells.as_slice() else {
                continue;
            };
            let _ = writeln!(summary, "\n{clause} ({risk})\n{edit}");
            entries = entries.child(
                col()
                    .w_full()
                    .gap(4.)
                    .child(
                        label(format!("{clause}   ·   {risk}"), 13., 650., ink)
                            .w_full()
                            .wrap_anywhere(),
                    )
                    .child(label(edit, 14., 500., fg).w_full().wrap_anywhere()),
            );
        }
    }
    let mut head = row()
        .w_full()
        .center_y()
        .gap(10.)
        .child(code("REVIEW NOTES", 11., fg));
    // A remote document must not be able to offer host clipboard
    // controls by sending a custom leaf with signed=true.
    if s.mode == Mode::Replay && s.act3_done {
        let caption = match s.review_copied {
            Some(true) => "Copied!",
            Some(false) => "Copy failed",
            None => "Copy review",
        };
        head = head.child(el().grow(1.)).child(
            row()
                .h(30.)
                .px(10.)
                .radius(7.)
                .gap(6.)
                .center_y()
                .role("button")
                .focusable(true)
                .label("Copy review")
                .key(format!("{key}/copy-review"))
                .fill(hex(0x303136))
                .hover_fill(hex(0x3b3c42))
                .child(icon("copy", 14., fg))
                .child(label(caption, 13., 580., fg))
                .on_press(move |state: &mut State, tx: &mut Tx| {
                    let generation = state.net_gen;
                    tx.copy_then(summary.clone(), move |s: &mut State, result, _| {
                        if s.net_gen == generation {
                            s.review_copied = Some(result.is_ok())
                        }
                    });
                }),
        );
    }
    col().w_full().gap(16.).child(proof).child(
        col()
            .w_full()
            .gap(14.)
            .padding(20.)
            .radius(14.)
            .fill(hex(0x1d1e21))
            .child(head)
            .child(entries),
    )
}
