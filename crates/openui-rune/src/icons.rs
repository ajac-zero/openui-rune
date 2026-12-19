//! Pinned Lucide icons rendered as native Rune SVG glyphs.
//!
//! Source data: `lucide-static` 0.469.0 icon nodes (ISC License, see
//! `lucide-LICENSE.txt`), generated into `lucide_bodies.txt` (one full
//! `<svg>` document per line) plus `lucide_index.rs` (name, byte
//! offset, byte length into the bodies blob, in sorted-name order).
//!
//! Lookup normalizes the model-supplied name (PascalCase, kebab-case,
//! snake_case and spaces all resolve to the canonical kebab name),
//! validates the pinned body through Rune's restricted-SVG admission,
//! and caches the resulting [`OwnedIcon`] so identity is stable across
//! frames. Unknown names return `None`; the renderer shows an honest
//! diagnostic instead of a text chip masquerading as a glyph.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use rune::{Color, El, OwnedIcon};

mod index {
    include!("lucide_index.rs");
}
use index::LUCIDE_INDEX;

const BODIES: &str = include_str!("lucide_bodies.txt");

/// Normalize an icon name to Lucide's canonical kebab-case form:
/// `ArrowRight`, `arrow_right` and `arrow right` all become
/// `arrow-right`.
pub fn normalize(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut prev_lower_or_digit = false;
    for ch in name.chars() {
        if ch.is_ascii_uppercase() {
            if prev_lower_or_digit {
                out.push('-');
            }
            out.extend(ch.to_lowercase());
            prev_lower_or_digit = false;
        } else if ch.is_ascii_lowercase() || ch.is_ascii_digit() {
            out.push(ch);
            prev_lower_or_digit = true;
        } else {
            // Separators (`-`, `_`, space, `.`) collapse to one dash.
            if !out.is_empty() && !out.ends_with('-') {
                out.push('-');
            }
            prev_lower_or_digit = false;
        }
    }
    out.trim_matches('-').to_string()
}

fn body_for(canonical: &str) -> Option<&'static str> {
    let pos = LUCIDE_INDEX.partition_point(|(n, _, _)| *n < canonical);
    let (name, off, len) = *LUCIDE_INDEX.get(pos)?;
    if name != canonical {
        return None;
    }
    let bytes = BODIES.as_bytes();
    let slice = bytes.get(off as usize..(off + len) as usize)?;
    std::str::from_utf8(slice).ok()
}

fn cache() -> &'static Mutex<HashMap<String, Option<OwnedIcon>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<OwnedIcon>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The pinned Lucide glyph for a model-supplied icon name, or `None`
/// when the (normalized) name is not in the catalog or its body fails
/// Rune's restricted-SVG admission.
///
/// # Panics
///
/// Panics if the internal icon cache mutex is poisoned.
pub fn lucide(name: &str) -> Option<OwnedIcon> {
    let canonical = normalize(name);
    if canonical.is_empty() {
        return None;
    }
    let mut guard = cache().lock().expect("icon cache lock");
    match guard.get(&canonical) {
        Some(icon) => icon.clone(),
        None => {
            let icon = body_for(&canonical)
                .and_then(|body| OwnedIcon::from_restricted_svg(canonical.clone(), body).ok());
            guard.insert(canonical, icon.clone());
            icon
        }
    }
}

/// A native icon element tinted `color`, or `None` for unknown names.
pub fn icon_el(name: &str, size: f32, color: Color) -> Option<El> {
    let owned = lucide(name)?;
    Some(rune::icon(owned, size).color(color))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalization_resolves_common_forms() {
        assert_eq!(normalize("arrow-right"), "arrow-right");
        assert_eq!(normalize("ArrowRight"), "arrow-right");
        assert_eq!(normalize("arrow_right"), "arrow-right");
        assert_eq!(normalize("Arrow Right"), "arrow-right");
        assert_eq!(normalize("Plane"), "plane");
        assert_eq!(normalize("a-arrow-up"), "a-arrow-up");
        assert_eq!(normalize("ALarmClock"), "alarm-clock");
    }

    #[test]
    fn known_icons_resolve_and_unknown_do_not() {
        for name in [
            "plane",
            "Plane",
            "arrow-right",
            "ArrowRight",
            "heart",
            "star",
        ] {
            assert!(lucide(name).is_some(), "{name} should resolve");
        }
        assert!(lucide("definitely-not-a-lucide-icon").is_none());
        assert!(lucide("").is_none());
        // Cached identity is stable across calls (same OwnedIcon id).
        let a = lucide("plane").unwrap();
        let b = lucide("Plane").unwrap();
        assert_eq!(a.id(), b.id(), "cached icon identity must be stable");
    }

    #[test]
    fn most_of_catalog_admits_through_restricted_svg() {
        // The pinned bodies are trusted build-time data, but admission
        // is still the gate we render through; require near-total
        // coverage so a catalog regression is loud, not silent.
        let mut admitted = 0usize;
        for (name, off, len) in LUCIDE_INDEX {
            let body = &BODIES.as_bytes()[*off as usize..(*off + *len) as usize];
            let body = std::str::from_utf8(body).expect("body utf8");
            assert!(body.starts_with("<svg"), "{name} body shape");
            if OwnedIcon::from_restricted_svg(*name, body).is_ok() {
                admitted += 1;
            }
        }
        let total = LUCIDE_INDEX.len();
        assert!(
            admitted * 100 >= total * 99,
            "only {admitted}/{total} lucide bodies admitted"
        );
    }
}
