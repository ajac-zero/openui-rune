//! Native Rune canvas charts (bar, line, area, pie, radial, radar, scatter).

use openui_lang::{Element, Value};
use rune::tok::type_;
use rune::{El, Shape, canvas, col, el as rune_el, row, text};

use super::palette::{inline_txt, muted, txt};
use super::{Palette, num, nums, s};
use crate::value_display;

fn series_list(el: &Element) -> Vec<(String, Vec<f64>)> {
    let mut out = Vec::new();
    if let Some(Value::List(list)) = el.props.get("series") {
        for it in list {
            match it {
                Value::Element(e) => out.push((
                    s(e, "category"),
                    nums(&e.props.get("values").cloned().unwrap_or(Value::Null)),
                )),
                Value::Map(m) => {
                    let c = m.get("category").map(value_display).unwrap_or_default();
                    let v = m.get("values").map(nums).unwrap_or_default();
                    out.push((c, v));
                }
                _ => {}
            }
        }
    }
    out
}

fn labels_of(el: &Element) -> Vec<String> {
    match el.props.get("labels") {
        Some(Value::List(l)) => l.iter().map(value_display).collect(),
        _ => Vec::new(),
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Vec<[f32; 2]> {
    vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
}

fn legend_row(pal: &Palette, key: &str, names: &[String]) -> El {
    let mut r = row()
        .key(format!("{key}/legend"))
        .w_full()
        .gap(10.0)
        .flex_wrap();
    for (i, n) in names.iter().enumerate() {
        let dot = rune_el()
            .key(format!("{key}/dot#{i}"))
            .size(8.0, 8.0)
            .radius(4.0)
            .fill(pal.accent(i));
        r = r.child(row().gap(4.0).center_y().child(dot).child(inline_txt(
            pal,
            n.clone(),
            type_::LABEL,
            pal.t.text_secondary,
        )));
    }
    r
}

fn labels_row(pal: &Palette, key: &str, labels: &[String]) -> El {
    // One equal slot per category, matching the canvas groups above
    // (both are `w_full` in the same column), so each label sits under
    // its bar group instead of bunching at the left edge.
    let mut r = row().key(format!("{key}/labels")).w_full().gap(4.0);
    for (i, l) in labels.iter().enumerate() {
        r = r.child(
            col()
                .key(format!("{key}/lx#{i}"))
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(l.clone())
                        .font(type_::MONO_CAPTION)
                        .color(pal.t.text_secondary)
                        .w_full(),
                ),
        );
    }
    r
}

/// Pie appearance tokens (the pinned schema types `appearance` as a
/// free string with no enum, so reading is liberal and documented):
/// `donut`/`ring` (in either `variant` or `appearance`) renders the
/// center hole; `border`/`outline`/`stroke`/`segment` draws
/// background-colored separators between slices; `shadow`/
/// `elevated` draws an offset translucent shadow pie beneath.
/// `circular`/`flat` and every other value render the default
/// slices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PieAppearance {
    pub(super) donut: bool,
    pub(super) separators: bool,
    pub(super) shadow: bool,
}

pub(super) fn pie_appearance(variant: &str, appearance: &str) -> PieAppearance {
    let v = variant.to_lowercase();
    let a = appearance.to_lowercase();
    PieAppearance {
        donut: v.contains("donut") || a.contains("donut") || a.contains("ring"),
        separators: a.contains("border")
            || a.contains("outline")
            || a.contains("stroke")
            || a.contains("segment"),
        shadow: a.contains("shadow") || a.contains("elevat"),
    }
}

fn tick_fmt(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v:.1}")
    }
}

/// Catmull-Rom smoothing sampled into a polyline (for smooth chart
/// variants). Endpoints are duplicated to anchor the curve.
fn smooth_polyline(pts: &[[f32; 2]]) -> Vec<[f32; 2]> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut out = Vec::new();
    let get = |i: i64| -> [f32; 2] {
        let i = i.clamp(0, pts.len() as i64 - 1) as usize;
        pts[i]
    };
    for seg in 0..pts.len() - 1 {
        let p0 = get(seg as i64 - 1);
        let p1 = get(seg as i64);
        let p2 = get(seg as i64 + 1);
        let p3 = get(seg as i64 + 2);
        for k in 0..8 {
            let t = k as f32 / 8.0;
            let t2 = t * t;
            let t3 = t2 * t;
            let cr = |a: f32, b: f32, c: f32, d: f32| {
                0.5 * ((2.0 * b)
                    + (-a + c) * t
                    + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
                    + (-a + 3.0 * b - 3.0 * c + d) * t3)
            };
            out.push([
                cr(p0[0], p1[0], p2[0], p3[0]),
                cr(p0[1], p1[1], p2[1], p3[1]),
            ]);
        }
    }
    if let Some(&last) = pts.last() {
        out.push(last);
    }
    out
}

/// Radar plot: the square canvas centered in a padded box, with
/// one axis label placed just outside each vertex (first label at
/// the top, matching the polygon geometry). Label boxes are
/// anchored outward from their vertex (right-side labels start at
/// the vertex, left-side labels end at it, top/bottom labels are
/// centered on it) and clamped inside the plot box.
fn radar_vertex_plot(pal: &Palette, key: &str, canvas_el: El, labels: &[String], side: f32) -> El {
    let pad = 30.0;
    let total = side + pad * 2.0;
    let n = labels.len().max(3);
    let (cx, cy, r) = (pad + side / 2.0, pad + side / 2.0, side / 2.0 - 6.0);
    let mut plot = rune_el()
        .key(format!("{key}/radar-plot"))
        .size(total, total)
        .child(canvas_el.absolute(pad, pad));
    let (bw, bh) = (76.0f32, 16.0f32);
    for (i, l) in labels.iter().enumerate() {
        let t = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / n as f32;
        let (cos, sin) = (t.cos(), t.sin());
        let vx = cx + (r + 8.0) * cos;
        let vy = cy + (r + 8.0) * sin;
        let x = if cos > 0.35 {
            vx
        } else if cos < -0.35 {
            vx - bw
        } else {
            vx - bw / 2.0
        };
        let y = if sin > 0.35 {
            vy
        } else if sin < -0.35 {
            vy - bh
        } else {
            vy - bh / 2.0
        };
        plot = plot.child(
            text(l.clone())
                .key(format!("{key}/vertex#{i}"))
                .font(type_::MONO_CAPTION)
                .color(pal.t.text_secondary)
                .w(bw)
                .absolute(
                    x.clamp(0.0, (total - bw).max(0.0)),
                    y.clamp(0.0, (total - bh).max(0.0)),
                ),
        );
    }
    row()
        .key(format!("{key}/radar-wrap"))
        .w_full()
        .justify_center()
        .child(plot)
}

struct ChartPlot {
    shape: Shape,
    vb_w: f32,
    vb_h: f32,
    legend_names: Vec<String>,
    axis_max_x: f64,
    axis_max_y: f64,
}

impl ChartPlot {
    fn new(w: f32, h: f32) -> Self {
        Self {
            shape: Shape::new(),
            vb_w: w,
            vb_h: h,
            legend_names: Vec::new(),
            axis_max_x: 1.0,
            axis_max_y: 1.0,
        }
    }
}

fn series_max(series: &[(String, Vec<f64>)]) -> f64 {
    series
        .iter()
        .flat_map(|(_, v)| v.iter().copied())
        .fold(0.0f64, f64::max)
        .max(1.0)
}

fn stacked_series_max(series: &[(String, Vec<f64>)], n: usize) -> f64 {
    (0..n)
        .map(|i| {
            series
                .iter()
                .map(|(_, vals)| vals.get(i).copied().unwrap_or(0.0))
                .sum::<f64>()
        })
        .fold(0.0f64, f64::max)
        .max(1.0)
}

fn with_baseline(shape: Shape, pal: &Palette, w: f32, h: f32) -> Shape {
    shape.line(
        [0.0, h - 0.5],
        [w, h - 0.5],
        1.0,
        rune::LineCap::Butt,
        pal.t.separator,
    )
}

fn value_legend_names(labels: &[String], vals: &[f64]) -> Vec<String> {
    let names: Vec<String> = labels
        .iter()
        .zip(vals.iter())
        .map(|(l, v)| format!("{l} · {}", tick_fmt(*v)))
        .collect();
    if names.is_empty() {
        labels.to_vec()
    } else {
        names
    }
}

fn build_bar_chart(
    pal: &Palette,
    el: &Element,
    labels: &[String],
    series: &[(String, Vec<f64>)],
    w: f32,
    h: f32,
) -> ChartPlot {
    let mut plot = ChartPlot::new(w, h);
    let maxv = series_max(series);
    let n = labels
        .len()
        .max(series.first().map(|(_, v)| v.len()).unwrap_or(0))
        .max(1);
    let stacked = s(el, "variant").contains("stack");
    let stack_max = if stacked {
        stacked_series_max(series, n)
    } else {
        maxv
    };
    plot.axis_max_y = if stacked { stack_max } else { maxv };
    let bw = w / n as f32;
    for (si, (name, vals)) in series.iter().enumerate() {
        plot.legend_names.push(name.clone());
        let col = pal.accent(si);
        if stacked {
            let gw = (bw * 0.6).max(2.0);
            for i in 0..n {
                let base: f64 = series[..si]
                    .iter()
                    .map(|(_, pv)| pv.get(i).copied().unwrap_or(0.0))
                    .sum();
                let v = vals.get(i).copied().unwrap_or(0.0);
                let y1 = (base + v) / stack_max;
                let y0 = base / stack_max;
                let x = i as f32 * bw + (bw - gw) / 2.0;
                let top = h - (y1 as f32 * (h - 16.0));
                let bot = h - (y0 as f32 * (h - 16.0));
                plot.shape = plot
                    .shape
                    .fill(rect(x, top, gw - 2.0, (bot - top).max(1.0)), col);
            }
        } else {
            let gw = bw / (series.len() as f32 + 1.0);
            for (i, v) in vals.iter().enumerate() {
                let bh = (*v / maxv) as f32 * (h - 16.0);
                let x = i as f32 * bw + si as f32 * gw + 2.0;
                plot.shape = plot.shape.fill(rect(x, h - bh, gw - 2.0, bh), col);
            }
        }
    }
    plot.shape = with_baseline(plot.shape, pal, w, h);
    plot
}

fn build_line_area_chart(
    pal: &Palette,
    el: &Element,
    labels: &[String],
    series: &[(String, Vec<f64>)],
    w: f32,
    h: f32,
) -> ChartPlot {
    let mut plot = ChartPlot::new(w, h);
    let maxv = series_max(series);
    let n = labels
        .len()
        .max(series.first().map(|(_, v)| v.len()).unwrap_or(0))
        .max(1);
    let variant = s(el, "variant");
    let stacked = variant.contains("stack");
    let smooth = variant.contains("smooth") || variant.contains("curve");
    plot.axis_max_y = if stacked {
        stacked_series_max(series, n)
    } else {
        maxv
    };
    let bw = w / n as f32;
    let is_area = el.name == "AreaChart";
    for (si, (name, vals)) in series.iter().enumerate() {
        plot.legend_names.push(name.clone());
        let col = pal.accent(si);
        let pts: Vec<[f32; 2]> = vals
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let x = if n > 1 {
                    (i as f32 + 0.5) * bw
                } else {
                    bw / 2.0
                };
                [x, h - (*v / maxv) as f32 * (h - 16.0)]
            })
            .collect();
        let draw_pts = if smooth {
            smooth_polyline(&pts)
        } else {
            pts.clone()
        };
        if is_area
            && draw_pts.len() > 1
            && let (Some(first), Some(last)) = (draw_pts.first(), draw_pts.last())
        {
            let mut poly = draw_pts.clone();
            poly.push([last[0], h]);
            poly.push([first[0], h]);
            plot.shape = plot.shape.fill(poly, col.alpha(0.35));
        }
        if draw_pts.len() > 1 {
            plot.shape = plot.shape.stroke(draw_pts.clone(), 2.0, col);
        }
        for p in &pts {
            plot.shape = plot
                .shape
                .line(*p, [p[0] + 0.1, p[1]], 4.0, rune::LineCap::Round, col);
        }
    }
    plot.shape = with_baseline(plot.shape, pal, w, h);
    plot
}

fn build_horizontal_bar_chart(
    pal: &Palette,
    el: &Element,
    labels: &[String],
    series: &[(String, Vec<f64>)],
    w: f32,
    h: f32,
) -> ChartPlot {
    let mut plot = ChartPlot::new(w, h);
    let maxv = series_max(series);
    let n = labels.len().max(1);
    plot.legend_names = series.iter().map(|(name, _)| name.clone()).collect();
    let stacked = s(el, "variant").contains("stack");
    let stack_max = if stacked {
        stacked_series_max(series, n)
    } else {
        maxv
    };
    plot.axis_max_x = if stacked { stack_max } else { maxv };
    let series_count = (series.len() as f32).max(1.0);
    let bh = h / (n as f32 * series_count + 1.0);
    for (si, (_, vals)) in series.iter().enumerate() {
        for (i, v) in vals.iter().enumerate() {
            if stacked {
                let base: f64 = series[..si]
                    .iter()
                    .map(|(_, pv)| pv.get(i).copied().unwrap_or(0.0))
                    .sum();
                let x0 = (base / stack_max) as f32 * (w - 8.0);
                let bw2 = (v / stack_max) as f32 * (w - 8.0);
                let y = i as f32 * bh * (series.len() as f32) + 2.0;
                plot.shape = plot.shape.fill(
                    rect(x0, y, bw2.max(1.0), bh * (series.len() as f32) - 2.0),
                    pal.accent(si),
                );
            } else {
                let bw2 = (*v / maxv) as f32 * (w - 8.0);
                let y = i as f32 * bh * (series.len() as f32) + si as f32 * bh + 2.0;
                plot.shape = plot.shape.fill(rect(0.0, y, bw2, bh - 2.0), pal.accent(si));
            }
        }
    }
    plot
}

fn pie_radial_data(el: &Element, labels: &[String]) -> (Vec<String>, Vec<f64>) {
    // PieChart `values` may carry Slice elements (the pinned schema types
    // values as an unitemized array): each Slice contributes its
    // category/value, and the labels prop is only a fallback when no
    // slices are present.
    let raw_values = el.props.get("values").cloned().unwrap_or(Value::Null);
    let slices: Vec<&Element> = match &raw_values {
        Value::List(items) => items
            .iter()
            .filter_map(|i| match i {
                Value::Element(e) if e.name == "Slice" => Some(e.as_ref()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    if el.name == "PieChart" && !slices.is_empty() {
        let vals = slices
            .iter()
            .map(|e| match e.props.get("value") {
                Some(Value::Num(n)) => *n,
                other => value_display(&other.cloned().unwrap_or(Value::Null))
                    .parse()
                    .unwrap_or(0.0),
            })
            .collect();
        let pie_labels = slices.iter().map(|e| s(e, "category")).collect();
        (pie_labels, vals)
    } else {
        (labels.to_vec(), nums(&raw_values))
    }
}

fn draw_pie_slices(pal: &Palette, el: &Element, vals: &[f64], h: f32) -> Shape {
    let mut shape = Shape::new();
    let total: f64 = vals.iter().sum();
    let appearance = pie_appearance(&s(el, "variant"), &s(el, "appearance"));
    let donut = appearance.donut;
    let (mut a, cx, cy, r) = (
        -std::f32::consts::FRAC_PI_2,
        h / 2.0,
        h / 2.0,
        h / 2.0 - 4.0,
    );
    // Slice polygons + boundary angles first, so the shadow/separator
    // appearance passes can reuse them.
    let steps = 24usize;
    let mut polys: Vec<Vec<[f32; 2]>> = Vec::new();
    let mut bounds: Vec<f32> = Vec::new();
    for v in vals {
        let sweep =
            (std::f32::consts::TAU * (v / total.max(1.0)) as f32).min(std::f32::consts::TAU);
        let mut poly = vec![[cx, cy]];
        for k in 0..=steps {
            let t = a + sweep * k as f32 / steps as f32;
            poly.push([cx + r * t.cos(), cy + r * t.sin()]);
        }
        polys.push(poly);
        bounds.push(a);
        a += sweep;
    }
    if appearance.shadow && total > 0.0 {
        for poly in &polys {
            let shifted: Vec<[f32; 2]> = poly.iter().map(|[x, y]| [x + 4.0, y + 5.0]).collect();
            shape = shape.fill(shifted, pal.t.text_secondary.alpha(0.3));
        }
    }
    for (i, poly) in polys.iter().enumerate() {
        shape = shape.fill(poly.clone(), pal.accent(i));
    }
    if appearance.separators && total > 0.0 {
        for t in &bounds {
            let inner_r = if donut { r * 0.55 } else { 0.0 };
            shape = shape.line(
                [cx + inner_r * t.cos(), cy + inner_r * t.sin()],
                [cx + r * t.cos(), cy + r * t.sin()],
                2.0,
                rune::LineCap::Butt,
                pal.t.bg,
            );
        }
    }
    if donut && total > 0.0 {
        let inner: Vec<[f32; 2]> = (0..=24)
            .map(|k| {
                let t = std::f32::consts::TAU * k as f32 / 24.0;
                [cx + r * 0.55 * t.cos(), cy + r * 0.55 * t.sin()]
            })
            .collect();
        shape = shape.fill(inner, pal.t.bg);
    }
    shape
}

fn draw_radial_spokes(pal: &Palette, vals: &[f64], h: f32) -> Shape {
    let mut shape = Shape::new();
    let maxv = vals.iter().copied().fold(0.0f64, f64::max).max(1.0);
    let (cx, cy, r) = (h / 2.0, h / 2.0, h / 2.0 - 4.0);
    for (i, v) in vals.iter().enumerate() {
        let t = -std::f32::consts::FRAC_PI_2
            + std::f32::consts::TAU * i as f32 / vals.len().max(1) as f32;
        let len = (*v / maxv) as f32 * r;
        shape = shape.line(
            [cx, cy],
            [cx + len * t.cos(), cy + len * t.sin()],
            6.0,
            rune::LineCap::Round,
            pal.accent(i),
        );
    }
    shape
}

fn build_pie_radial_chart(pal: &Palette, el: &Element, labels: &[String], h: f32) -> ChartPlot {
    // Square logical space (side = chart height), like radar: a wide
    // logical view box stretched over a full-width canvas would render
    // the pie as an ellipse in wide panes.
    let mut plot = ChartPlot::new(h, h);
    let (pie_labels, vals) = pie_radial_data(el, labels);
    plot.legend_names = value_legend_names(&pie_labels, &vals);
    plot.shape = if el.name == "PieChart" {
        draw_pie_slices(pal, el, &vals, h)
    } else {
        draw_radial_spokes(pal, &vals, h)
    };
    plot
}

fn build_single_stacked_bar_chart(
    pal: &Palette,
    el: &Element,
    labels: &[String],
    w: f32,
    h: f32,
) -> ChartPlot {
    let mut plot = ChartPlot::new(w, h);
    let vals = nums(&el.props.get("values").cloned().unwrap_or(Value::Null));
    plot.legend_names = value_legend_names(labels, &vals);
    let total: f64 = vals.iter().sum::<f64>().max(1.0);
    let mut x = 0.0f32;
    for (i, v) in vals.iter().enumerate() {
        let bw2 = (*v / total) as f32 * w;
        plot.shape = plot
            .shape
            .fill(rect(x, h * 0.35, bw2.max(1.0), h * 0.3), pal.accent(i));
        x += bw2;
    }
    plot
}

fn build_radar_chart(
    pal: &Palette,
    labels: &[String],
    series: &[(String, Vec<f64>)],
    h: f32,
) -> ChartPlot {
    // Square logical space (side = chart height): the canvas element is
    // sized side×side and vertex labels are positioned absolutely around it.
    let mut plot = ChartPlot::new(h, h);
    let maxv = series_max(series);
    let n = labels.len().max(3);
    let (cx, cy, r) = (h / 2.0, h / 2.0, h / 2.0 - 6.0);
    for ring in 1..=3 {
        let pts: Vec<[f32; 2]> = (0..n)
            .map(|i| {
                let t = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / n as f32;
                let rr = r * ring as f32 / 3.0;
                [cx + rr * t.cos(), cy + rr * t.sin()]
            })
            .collect();
        let mut closed = pts.clone();
        closed.push(pts[0]);
        plot.shape = plot.shape.stroke(closed, 1.0, pal.t.separator);
    }
    for (si, (name, vals)) in series.iter().enumerate() {
        plot.legend_names.push(name.clone());
        let pts: Vec<[f32; 2]> = vals
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let t = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / n as f32;
                let rr = (*v / maxv) as f32 * r;
                [cx + rr * t.cos(), cy + rr * t.sin()]
            })
            .collect();
        if pts.len() > 2 {
            let mut closed = pts.clone();
            closed.push(pts[0]);
            plot.shape = plot.shape.stroke(closed, 2.0, pal.accent(si));
        }
    }
    plot
}

fn scatter_datasets(el: &Element) -> Vec<(String, Vec<(f64, f64)>)> {
    let mut datasets = Vec::new();
    let Some(Value::List(list)) = el.props.get("datasets") else {
        return datasets;
    };
    for it in list {
        let Value::Element(e) = it else {
            continue;
        };
        let mut pts = Vec::new();
        if let Some(Value::List(pl)) = e.props.get("points") {
            for p in pl {
                if let Value::Element(pe) = p {
                    pts.push((num(pe, "x"), num(pe, "y")));
                } else if let Value::Map(m) = p {
                    let coord = |k: &str| {
                        m.get(k)
                            .and_then(|v| match v {
                                Value::Num(n) => Some(*n),
                                _ => None,
                            })
                            .unwrap_or(0.0)
                    };
                    pts.push((coord("x"), coord("y")));
                }
            }
        }
        datasets.push((s(e, "name"), pts));
    }
    datasets
}

fn build_scatter_chart(pal: &Palette, el: &Element, w: f32, h: f32) -> ChartPlot {
    let mut plot = ChartPlot::new(w, h);
    let datasets = scatter_datasets(el);
    let maxx = datasets
        .iter()
        .flat_map(|(_, p)| p.iter().map(|x| x.0))
        .fold(0.0f64, f64::max)
        .max(1.0);
    let maxy = datasets
        .iter()
        .flat_map(|(_, p)| p.iter().map(|x| x.1))
        .fold(0.0f64, f64::max)
        .max(1.0);
    plot.axis_max_x = maxx;
    plot.axis_max_y = maxy;
    for (si, (name, pts)) in datasets.iter().enumerate() {
        plot.legend_names.push(name.clone());
        for (x, y) in pts {
            let px = (*x / maxx) as f32 * (w - 12.0) + 6.0;
            let py = h - ((*y / maxy) as f32 * (h - 12.0) + 6.0);
            plot.shape = plot.shape.line(
                [px, py],
                [px + 0.1, py],
                5.0,
                rune::LineCap::Round,
                pal.accent(si),
            );
        }
    }
    plot
}

fn y_ticks_col(pal: &Palette, key: &str, maxv: f64, h: f32) -> El {
    col()
        .key(format!("{key}/yticks"))
        .w(56.0)
        .h(h)
        .shrink()
        .justify_between()
        .child(txt(
            pal,
            tick_fmt(maxv),
            type_::MONO_CAPTION,
            pal.t.text_secondary,
        ))
        .child(txt(
            pal,
            tick_fmt(maxv / 2.0),
            type_::MONO_CAPTION,
            pal.t.text_secondary,
        ))
        .child(txt(
            pal,
            tick_fmt(0.0),
            type_::MONO_CAPTION,
            pal.t.text_secondary,
        ))
}

fn x_tick_label(pal: &Palette, v: f64) -> El {
    txt(pal, tick_fmt(v), type_::MONO_CAPTION, pal.t.text_secondary).grow(1.0)
}

fn cartesian_axes(
    pal: &Palette,
    key: &str,
    canvas_el: El,
    labels: &[String],
    axis_max_y: f64,
    h: f32,
) -> El {
    let mut inner = col()
        .key(format!("{key}/plot"))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(4.0)
        .child(canvas_el);
    if !labels.is_empty() {
        inner = inner.child(labels_row(pal, key, labels));
    }
    row()
        .key(format!("{key}/axes"))
        .w_full()
        .gap(6.0)
        .child(y_ticks_col(pal, key, axis_max_y, h))
        .child(inner)
}

fn horizontal_bar_axes(
    pal: &Palette,
    key: &str,
    canvas_el: El,
    labels: &[String],
    axis_max_x: f64,
    h: f32,
) -> (El, El) {
    let mut label_col = col()
        .key(format!("{key}/catlabels"))
        .w(110.0)
        .h(h)
        .shrink()
        .gap(0.0);
    for (i, l) in labels.iter().enumerate() {
        label_col = label_col.child(
            col()
                .key(format!("{key}/cat#{i}"))
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .justify_center()
                .child(txt(
                    pal,
                    l.clone(),
                    type_::MONO_CAPTION,
                    pal.t.text_secondary,
                )),
        );
    }
    let axes = row()
        .key(format!("{key}/axes"))
        .w_full()
        .gap(6.0)
        .child(label_col)
        .child(canvas_el.grow(1.0));
    let x_ticks = row()
        .key(format!("{key}/xticks"))
        .w_full()
        .gap(4.0)
        .child(col().w(110.0).shrink())
        .child(
            row()
                .grow(1.0)
                .child(x_tick_label(pal, 0.0))
                .child(x_tick_label(pal, axis_max_x / 2.0))
                .child(x_tick_label(pal, axis_max_x)),
        );
    (axes, x_ticks)
}

fn scatter_axes(
    pal: &Palette,
    key: &str,
    canvas_el: El,
    axis_max_x: f64,
    axis_max_y: f64,
    h: f32,
) -> El {
    let inner = col()
        .key(format!("{key}/plot"))
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(4.0)
        .child(canvas_el)
        .child(
            row()
                .key(format!("{key}/xticks"))
                .w_full()
                .gap(4.0)
                .child(x_tick_label(pal, 0.0))
                .child(x_tick_label(pal, axis_max_x / 2.0))
                .child(x_tick_label(pal, axis_max_x)),
        );
    row()
        .key(format!("{key}/axes"))
        .w_full()
        .gap(6.0)
        .child(y_ticks_col(pal, key, axis_max_y, h))
        .child(inner)
}

fn pie_plot_wrap(key: &str, canvas_el: El, h: f32) -> El {
    // Square plot centered in the pane width: the canvas element is
    // exactly the view-box size, so the pie stays a circle at any pane width.
    let plot = rune_el()
        .key(format!("{key}/pie-plot"))
        .size(h, h)
        .child(canvas_el);
    row()
        .key(format!("{key}/pie-wrap"))
        .w_full()
        .justify_center()
        .child(plot)
}

fn append_legend_and_caption(
    mut container: El,
    pal: &Palette,
    el: &Element,
    key: &str,
    legend_names: &[String],
) -> El {
    if !legend_names.is_empty() {
        container = container.child(legend_row(pal, key, legend_names));
    }
    if !s(el, "xLabel").is_empty() || !s(el, "yLabel").is_empty() {
        container = container.child(muted(
            pal,
            format!("{} · {}", s(el, "yLabel"), s(el, "xLabel")),
        ));
    }
    container
}

pub(super) fn render_chart(pal: &Palette, el: &Element, key: &str) -> El {
    let w = 520.0f32;
    let h = num(el, "height") as f32;
    let h = if h >= 60.0 { h.min(320.0) } else { 180.0 };
    let labels = labels_of(el);
    let series = series_list(el);

    let plot = match el.name.as_str() {
        "BarChart" => build_bar_chart(pal, el, &labels, &series, w, h),
        "LineChart" | "AreaChart" => build_line_area_chart(pal, el, &labels, &series, w, h),
        "HorizontalBarChart" => build_horizontal_bar_chart(pal, el, &labels, &series, w, h),
        "PieChart" | "RadialChart" => build_pie_radial_chart(pal, el, &labels, h),
        "SingleStackedBarChart" => build_single_stacked_bar_chart(pal, el, &labels, w, h),
        "RadarChart" => build_radar_chart(pal, &labels, &series, h),
        "ScatterChart" => build_scatter_chart(pal, el, w, h),
        _ => ChartPlot::new(w, h),
    };

    let shape = plot.shape.view_box(plot.vb_w, plot.vb_h);
    let canvas_el = if matches!(el.name.as_str(), "RadarChart" | "PieChart" | "RadialChart") {
        canvas(shape).key(format!("{key}/canvas")).size(h, h)
    } else {
        canvas(shape).key(format!("{key}/canvas")).w_full().h(h)
    };

    let mut c = col()
        .key(key.to_string())
        .role("img")
        .label(format!("{} chart", el.name))
        .w_full()
        .gap(6.0);

    // Numeric axes: y ticks (max/mid/0) beside cartesian canvases, x
    // ticks under horizontal/scatter canvases, category labels beside
    // horizontal bars. Units come from xLabel/yLabel in the caption.
    match el.name.as_str() {
        "BarChart" | "LineChart" | "AreaChart" => {
            c = c.child(cartesian_axes(
                pal,
                key,
                canvas_el,
                &labels,
                plot.axis_max_y,
                h,
            ));
        }
        "HorizontalBarChart" => {
            let (axes, x_ticks) =
                horizontal_bar_axes(pal, key, canvas_el, &labels, plot.axis_max_x, h);
            c = c.child(axes).child(x_ticks);
        }
        "ScatterChart" => {
            c = c.child(scatter_axes(
                pal,
                key,
                canvas_el,
                plot.axis_max_x,
                plot.axis_max_y,
                h,
            ));
        }
        "RadarChart" => {
            // Axis labels positioned at their vertices (the canvas `Shape`
            // API has no text op, so labels are absolutely-positioned text
            // elements around the square canvas, centered as a group).
            c = c.child(radar_vertex_plot(pal, key, canvas_el, &labels, h));
        }
        "PieChart" | "RadialChart" => {
            c = c.child(pie_plot_wrap(key, canvas_el, h));
        }
        _ => {
            c = c.child(canvas_el);
        }
    }

    append_legend_and_caption(c, pal, el, key, &plot.legend_names)
}
