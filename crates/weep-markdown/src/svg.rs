//! What the preview checks of an SVG file before it draws one.
//!
//! An SVG may name other files (`<image href="/somewhere/else.png">`, a
//! `url(other.svg#x)` fill, a CSS `@import`), which the renderer would read
//! from the disk. The preview draws an SVG only when [`self_contained`]
//! says it names nothing outside itself; [`size`] is its intrinsic size.

use crate::html::{tokenize, Tok};

/// Whether `svg` refers to nothing outside itself: every `href` and
/// `url(...)` is a `#fragment` or an embedded raster image (`data:image/png`
/// and its kin; an embedded SVG could name files in turn), and there is no
/// `@import` and no entity declaration. Read on the raw text, comments and
/// style sheets included, so it errs on the side of refusing.
pub fn self_contained(svg: &str) -> bool {
    let lower = svg.to_ascii_lowercase();
    if lower.contains("@import") || lower.contains("<!entity") {
        return false;
    }
    let local = |value: &str| {
        let v = value.trim_start_matches(|c: char| c.is_whitespace() || c == '"' || c == '\'');
        v.is_empty()
            || v.starts_with('#')
            || ["png", "jpeg", "jpg", "gif", "webp"]
                .iter()
                .any(|f| v.starts_with(&format!("data:image/{f}")))
    };
    for (at, _) in lower.match_indices("url(") {
        if !local(&lower[at + 4..]) {
            return false;
        }
    }
    for (at, _) in lower.match_indices("href") {
        let rest = lower[at + 4..].trim_start();
        let Some(value) = rest.strip_prefix('=') else {
            continue;
        };
        if !local(value) {
            return false;
        }
    }
    true
}

/// The size an SVG asks for, in CSS pixels: its root's `width` and
/// `height` (pixels or unitless), else its `viewBox`'s, one from the other
/// by the `viewBox`'s ratio when only one is given.
pub fn size(svg: &str) -> Option<(f32, f32)> {
    let root = tokenize(svg)
        .into_iter()
        .map(|(t, _)| t)
        .find(|t| matches!(t, Tok::Start { name, .. } if name == "svg"))?;
    let Tok::Start { attrs, .. } = &root else {
        return None;
    };
    let attr = |k: &str| attrs.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str());
    let px = |v: Option<&str>| {
        let v = v?.trim();
        let n: f32 = v.strip_suffix("px").unwrap_or(v).trim().parse().ok()?;
        (n.is_finite() && n > 0.).then_some(n)
    };
    let view = attr("viewbox").and_then(|v| {
        let n: Vec<f32> = v
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse().ok())
            .collect();
        (n.len() == 4 && n[2] > 0. && n[3] > 0.).then(|| (n[2], n[3]))
    });
    match (px(attr("width")), px(attr("height")), view) {
        (Some(w), Some(h), _) => Some((w, h)),
        (Some(w), None, Some((vw, vh))) => Some((w, w * vh / vw)),
        (None, Some(h), Some((vw, vh))) => Some((h * vw / vh, h)),
        (_, _, view) => view,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_svgs_that_name_nothing_outside() {
        let ok = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">
            <linearGradient id="g"/><path style="fill:url(#g)"/><use xlink:href="#g"/>
            <image href="data:image/png;base64,AAAA"/></svg>"##;
        assert!(self_contained(ok));
        for bad in [
            r#"<svg><image href="/etc/x.png"/></svg>"#,
            r#"<svg><image xlink:href = 'other.svg'/></svg>"#,
            r#"<svg><image href=../x.png /></svg>"#,
            r#"<svg><path fill="url(other.svg#g)"/></svg>"#,
            r#"<svg><style>@import "x.css";</style></svg>"#,
            r#"<svg><image href="data:image/svg+xml;base64,AA"/></svg>"#,
            r#"<!DOCTYPE svg [<!ENTITY x SYSTEM "file:///etc/passwd">]><svg/>"#,
        ] {
            assert!(!self_contained(bad), "{bad}");
        }
        // The README's own mark.
        let mark = include_str!("../../../docs/img/marks/weep.svg");
        assert!(self_contained(mark));
        assert_eq!(size(mark), Some((128., 128.)));
    }

    #[test]
    fn sizes() {
        assert_eq!(size(r#"<svg width="20" height="10px"/>"#), Some((20., 10.)));
        assert_eq!(
            size(r#"<svg width="40" viewBox="0 0 20 10"/>"#),
            Some((40., 20.))
        );
        assert_eq!(
            size(r#"<svg height="5" viewBox="0,0,20,10"/>"#),
            Some((10., 5.))
        );
        assert_eq!(
            size(r#"<svg width="100%" viewBox="0 0 8 6"/>"#),
            Some((8., 6.))
        );
        assert_eq!(size("<svg/>"), None);
        assert_eq!(size("not svg"), None);
    }
}
