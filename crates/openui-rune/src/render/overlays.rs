//! Overlay-layer components (modals and dialogs mounted at the host root).

use openui_lang::{Element, Value};
use rune::{El, col, el as rune_el};
use rune_kit::Dialog;

use super::{
    Palette, Viewport, bind_name, children, render_named, resolved_truthy, s, sibling_keys,
};
use crate::HostState;

pub(super) fn render_modal<S: HostState + 'static>(
    el: &Element,
    pal: &Palette,
    ui: &crate::OpenUiState,
    key: &str,
    vp: &mut Viewport,
) -> El {
    let placeholder = rune_el().key(key.to_string()).size(1.0, 1.0);
    if !resolved_truthy(ui, el, "open") {
        return placeholder;
    }
    let kids = children(el);
    let kkeys = sibling_keys(key, &kids);
    let dlg_width = match s(el, "size").as_str() {
        "sm" | "small" => 360.0,
        "lg" | "large" => 640.0,
        _ => 480.0,
    };
    let mut dlg = Dialog::new(key.to_string(), s(el, "title"))
        .open(true)
        .fit()
        .click_outside(true)
        .width(dlg_width);
    // Backdrop click, Escape and the close button all funnel into
    // on_close, which writes the open $binding false (when bound).
    let bind = bind_name(el, "open");
    dlg = dlg.on_close(move |st: &mut S| {
        let u = st.openui();
        if let Some(b) = &bind {
            u.controller.write(b, Value::Bool(false));
        }
        u.sync_edits_after_action();
    });
    // A bounded-width wrapper keeps wrapped text inside the panel
    // (the fit dialog otherwise sizes to unwrapped intrinsic width).
    let mut body = col()
        .key(format!("{key}/body"))
        .w((dlg_width - 48.0).max(160.0))
        .gap(10.0);
    for (i, kid) in kids.into_iter().enumerate() {
        body = body.child(render_named::<S>(kid, pal, ui, &kkeys[i], i, vp));
    }
    dlg = dlg.child(body);
    let mut layer = vp.layer.borrow_mut();
    dlg.build(&pal.kit, &mut layer);
    placeholder
}
