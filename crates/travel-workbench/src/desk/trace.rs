//! A scope for a uniformly sampled time series. Draw the query's real
//! points without inventing noise or overshooting the peak. Dragging
//! only reads samples. The threshold is an ordinary OpenUI slider.
use super::{AMBER, MINT, State, code, hex, icon, label, number};
use openui_lang::{Element, Value};
use rune::{Drag, El, LineCap, Shape, Tx, canvas, col, el, row};

struct Series {
    values: Vec<usize>,
    first: usize,
    step: usize,
    limit: usize,
    peak: usize,
}
impl Series {
    fn read(node: &Element) -> Option<Self> {
        let props = &node.props;
        let Value::List(v) = props.get("samples")? else {
            return None;
        };
        let Value::List(slider) = props.get("threshold")? else {
            return None;
        };
        if v.len() < 2 || v.len() > 1440 || slider.is_empty() {
            return None;
        }
        let values: Vec<_> = v.iter().map(|v| number(Some(v))).collect();
        let peak = values.iter().enumerate().max_by_key(|(_, y)| *y)?.0;
        Some(Self {
            values,
            peak,
            first: number(props.get("startMinute")),
            step: number(props.get("step")).max(1),
            limit: number(slider.first()),
        })
    }
    fn time(&self, i: usize) -> String {
        let t = (self.first + self.step * i) % 1440;
        format!("{:02}:{:02}", t / 60, t % 60)
    }
    fn inspect(&self, f: Option<f32>) -> usize {
        f.map(|v| (v.clamp(0., 1.) * (self.values.len() - 1) as f32).round() as usize)
            .unwrap_or(self.peak)
    }
    fn plot(&self, w: f32, h: f32, selected: usize) -> Shape {
        let amber = hex(AMBER);
        let hot = hex(0xff7266);
        let grid = hex(0x383940);
        let min = self
            .values
            .iter()
            .copied()
            .min()
            .unwrap_or(0)
            .min(self.limit)
            .saturating_sub(16);
        let max = self.values[self.peak].max(self.limit) + 10;
        let y = |v: usize| h - 4. - (v - min) as f32 / (max - min) as f32 * (h - 8.);
        let limit = y(self.limit);
        let dx = w / (self.values.len() - 1) as f32;
        let mut plot = Shape::new().view_box(w, h);
        for i in 0..=10 {
            let x = w * i as f32 / 10.;
            plot = plot.line([x, 0.], [x, h], 0.75, LineCap::Butt, grid.alpha(0.67));
        }
        for i in 0..=5 {
            let y = h * i as f32 / 5.;
            plot = plot.line([0., y], [w, y], 0.75, LineCap::Butt, grid);
        }
        let points: Vec<[f32; 2]> = self
            .values
            .iter()
            .enumerate()
            .map(|(i, &v)| [dx * i as f32, y(v)])
            .collect();
        // Layered area paths avoid mesh seams at Retina scale.
        for i in 0..12 {
            let fade = i as f32 / 12.;
            let mut path = points.clone();
            path.extend(points.iter().rev().map(|&[x, y]| [x, h + (y - h) * fade]));
            plot = plot.fill(path, amber.alpha(0.035));
        }
        let rule = hex(0x85dfd3);
        for i in (0..w as usize).step_by(9) {
            let x = i as f32;
            plot = plot.line(
                [x, limit],
                [(x + 5.).min(w), limit],
                1.4,
                LineCap::Butt,
                rule,
            );
        }
        for (width, alpha) in [(13., 0.04), (7., 0.12), (2.6, 1.)] {
            plot = plot.stroke(points.clone(), width, amber.alpha(alpha));
        }
        for &p in &points {
            if p[1] < limit {
                plot = plot.line(p, [p[0] + 0.1, p[1]], 6., LineCap::Round, hot);
            }
        }
        let p = points[selected];
        let color = if p[1] < limit { hot } else { amber };
        plot = plot.line(
            [p[0], 0.],
            [p[0], h],
            1.,
            LineCap::Round,
            hex(0xf1f1ed).alpha(0.65),
        );
        for (r, col) in [
            (27., color.alpha(0.16)),
            (15., color.alpha(0.35)),
            (10., hex(0xfffaf1)),
            (6., color),
        ] {
            plot = plot.line(p, [p[0] + 0.1, p[1]], r, LineCap::Round, col);
        }
        plot
    }
}

pub(super) fn view(node: &Element, key: &str, probe: Option<f32>, width: f32, short: bool) -> El {
    let Some(series) = Series::read(node) else {
        return label("Waiting for samples…", 14., 500., hex(0xbabec4));
    };
    let n = series.values.len();
    let selected = series.inspect(probe);
    let value = series.values[selected];
    let count = series.values.iter().filter(|v| **v > series.limit).count();
    let amber = hex(AMBER);
    let quiet = hex(0xb8b8c1);
    let axis = hex(0xaaaab4);
    let compact = width < 430.;
    let padding = if compact { 16. } else { 22. };
    let h = if short { 127. } else { 178. };
    let color = if count == 0 { hex(MINT) } else { hex(0xff8178) };
    let mut times = row().w_full().center_y();
    let ticks = if compact { 2 } else { 5 };
    for i in 0..=ticks {
        if i > 0 {
            times = times.child(el().grow(1.));
        }
        let index = (i * (n - 1) + ticks / 2) / ticks;
        times = times.child(code(
            series.time(index),
            10.,
            if selected == index { amber } else { axis },
        ));
    }
    let caption = if selected == series.peak {
        "PEAK"
    } else {
        "SAMPLE"
    };
    let readout = row()
        .w_full()
        .gap(12.)
        .center_y()
        .child(label(
            format!("{value} ms"),
            if compact { 33. } else { 42. },
            730.,
            hex(0xfff9ec),
        ))
        .child(col().gap(4.).child(code(caption, 10., amber)).child(code(
            format!("{} UTC", series.time(selected)),
            11.,
            quiet,
        )));
    let mut top = row()
        .center_y()
        .w_full()
        .gap(8.)
        .child(icon("activity", 17., amber))
        .child(code("CHECKOUT  /  P95", 11., quiet))
        .child(el().grow(1.));
    if !compact || probe.is_some() {
        top = top.child(if probe.is_some() {
            row()
                .center_y()
                .px(8.)
                .h(22.)
                .radius(6.)
                .fill(hex(0x363538))
                .hover_fill(hex(0x47474a))
                .role("button")
                .focusable(true)
                .label("Return to peak")
                .key(format!("{key}/peak"))
                .on_press(|s: &mut State| s.probe = None)
                .child(label("Show peak", 12., 560., amber))
        } else {
            label("Drag to inspect", 12., 510., quiet).h(22.)
        });
    }
    let chart = canvas(series.plot((width - 2. * padding).max(80.), h, selected))
        .key(format!("{key}/scope"))
        .role("img")
        .label(format!(
            "{} ms at {} UTC; {count} of {n} samples above {} ms",
            value,
            series.time(selected),
            series.limit
        ))
        .w_full()
        .h(h)
        .on_drag(|s: &mut State, d: &mut Drag, _: &mut Tx| {
            if d.w > 0. && !d.cancelled() {
                s.probe = Some((d.x / d.w).clamp(0., 1.));
            }
        });
    let rule = row()
        .w_full()
        .gap(8.)
        .center_y()
        .child(el().w(13.).h(2.).fill(hex(0x85dfd3)))
        .child(label(
            format!("Alert at {} ms", series.limit),
            13.,
            550.,
            quiet,
        ))
        .child(el().grow(1.))
        .child(label(format!("{count} of {n} above"), 13., 620., color));
    col()
        .w_full()
        .padding(padding)
        .gap(if short { 7. } else { 10. })
        .radius(14.)
        .fill(hex(0x1d1e21))
        .child(top)
        .child(readout)
        .child(chart)
        .child(times)
        .child(rule)
}
