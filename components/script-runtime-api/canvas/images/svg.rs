// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Static SVG image sources. The caller owns fetch, MIME and origin checks.

use super::{Arc, SurfacePixmap, admissible, premultiplied_pixmap};
use resvg::{tiny_skia, usvg};
use usvg::roxmltree;

pub(super) fn decode(bytes: &[u8]) -> Option<Arc<SurfacePixmap>> {
    // Accept SVG 1.1 doctype declarations without an external entity resolver.
    let xml = roxmltree::Document::parse_with_options(
        std::str::from_utf8(bytes).ok()?,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            ..Default::default()
        },
    )
    .ok()?;
    if !xml
        .root_element()
        .has_tag_name(("http://www.w3.org/2000/svg", "svg"))
    {
        return None;
    }
    // usvg's default resolver can open local files. Image documents must
    // neither perform additional I/O nor recursively decode nested images.
    let options = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_string: Box::new(|_, _| None),
            resolve_data: Box::new(|_, _, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_xmltree(&xml, &options).ok()?;
    let size = tree.size().to_int_size();
    let (w, h) = (size.width(), size.height());
    if !admissible(w, h) {
        return None;
    }
    let (width, height) = (u16::try_from(w).ok()?, u16::try_from(h).ok()?);
    let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
    let scale = tiny_skia::Transform::from_scale(
        w as f32 / tree.size().width(),
        h as f32 / tree.size().height(),
    );
    resvg::render(&tree, scale, &mut pixmap.as_mut());
    // tiny-skia already stores premultiplied RGBA.
    premultiplied_pixmap(pixmap.take(), width, height)
        .ok()
        .map(Arc::new)
}

#[cfg(test)]
mod tests {
    use super::super::decode;

    #[test]
    fn svg_is_mime_gated_and_retains_premultiplied_coverage() {
        let source = br#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="1">
          <rect transform="translate(1)" width="1" height="1" fill="red" opacity="0.5"/>
          <image href="other.svg" width="1" height="1"/>
        </svg>"#;
        assert!(decode(source, "text/plain").is_none());
        let image = decode(source, "IMAGE/SVG+XML; charset=utf-8").unwrap();
        assert_eq!(image.data_as_u8_slice(), &[0, 0, 0, 0, 128, 0, 0, 128]);
    }

    #[test]
    fn invalid_or_oversize_svg_is_not_a_bitmap() {
        for source in [
            "<svg",
            "<svg/>",
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="5000" height="5000"/>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="65536" height="1"/>"#,
        ] {
            assert!(decode(source.as_bytes(), "image/svg+xml").is_none());
        }
    }
}
