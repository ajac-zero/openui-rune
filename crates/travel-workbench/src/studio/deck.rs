//! The transport plays code, not sound. Seeking changes how much of
//! the *real* program is present; no pre-rendered frames are involved.
use super::{El, Mode, PROGRAM, Phase, State, el, hex, row};
use crate::next_boundary;
use rune::{Color, Tx};

// Only the keyless local Studio program is seekable. Never replay an
// external stream or a scene with host tools/side effects. A backwards
// seek reuses the same controller so dirty $bindings survive even when
// their inputs temporarily leave the tree.
fn seek(s: &mut State, fraction: f32) {
    if s.mode != Mode::Replay || s.scene != super::DemoScene::Studio {
        return;
    }
    let target = (fraction.clamp(0., 1.) * PROGRAM.len() as f32).round() as usize;
    let mut end = 0;
    while end < target {
        end = next_boundary(PROGRAM, end);
    }
    if end < s.sent || s.edit_applied {
        s.ui.controller
            .set_source(&PROGRAM[..end], end == PROGRAM.len());
        s.ui.sync_edits();
        s.sent = end;
        s.edit_applied = false;
    } else {
        super::push_up_to(s, end);
    }
    // At 100%, hand over to the same delayed patch as stepping to the end.
    s.phase = if end == PROGRAM.len() {
        Phase::Streaming
    } else {
        Phase::Held
    };
    s.next_at = 0.;
}

pub(super) fn waveform(s: &State, w: f32, accent: Color) -> El {
    let local = s.mode == Mode::Replay;
    let sample = if local {
        PROGRAM
    } else {
        s.ui.controller.source()
    };
    let count = (w / 7.5).clamp(18., 158.) as usize;
    // Fixed height, no grow: inside the Source inspector a growing
    // seek row would steal vertical space from the code viewport.
    let mut trace = row()
        .key("byte-trace")
        .w_full()
        .min_w(0.)
        .h(34.)
        .center_y()
        .gap(2.);
    for i in 0..count {
        let lo = i * sample.len() / count;
        let hi = (i + 1) * sample.len() / count;
        let amp = sample.as_bytes()[lo..hi]
            .iter()
            .filter(|b| !b.is_ascii_alphanumeric())
            .count() as f32;
        let lit = if local {
            lo < s.sent
        } else {
            !sample.is_empty()
        };
        let height = if hi == lo {
            4.
        } else {
            4. + (amp * 36. / (hi - lo) as f32).min(27.)
        };
        trace = trace.child(el().grow(1.).h(height).radius(1.7).fill(if lit {
            accent
        } else {
            hex(0x41434b)
        }));
    }
    if local {
        trace = trace.label("Drag to seek through OpenUI source").on_drag(
            |s: &mut State, d: &mut rune::Drag, _: &mut Tx| {
                if d.w > 0. && !d.cancelled() {
                    seek(s, d.x / d.w);
                }
            },
        );
    }
    trace
}
