// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use genet_livery::{Device, InteractionStates, StyleSet, emit_paint_list, layout, resolve_styles};
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LocalName, Namespace};
use livery::values::{AspectRatio, Length, LengthPercentage, Size};
use paint_list_api::{DeviceIntSize, PaintCmd, PaintList};

#[test]
fn html_image_dimensions_reach_paint_through_computed_css() {
    use base64::Engine as _;

    let image = image::RgbaImage::from_pixel(2, 3, image::Rgba([0, 0, 255, 255]));
    let mut png = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encode test PNG");
    let data_uri = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    );
    let document = StaticDocument::parse(&format!(
        r#"<html><body><img src="{data_uri}" width="20" height="96"></body></html>"#
    ));
    let styles = resolve_styles(
        &document,
        &StyleSet::cambium(&["body { margin: 0; }"]),
        &Device::screen(320.0, 240.0),
        &InteractionStates::default(),
    );
    let image_node = document
        .dom_children(document.document())
        .flat_map(|html| document.dom_children(html))
        .flat_map(|body| document.dom_children(body))
        .find(|node| {
            document
                .element_name(*node)
                .is_some_and(|name| name.local.as_str() == "img")
        })
        .expect("image node");
    let computed = styles.get(image_node).expect("computed image style");
    assert_eq!(
        computed.width,
        Size::Value(LengthPercentage::Length(Length::px(20.0)))
    );
    assert_eq!(
        computed.height,
        Size::Value(LengthPercentage::Length(Length::px(96.0)))
    );
    assert_eq!(
        computed.aspect_ratio,
        AspectRatio::AutoRatio {
            width: 20.0,
            height: 96.0,
        }
    );
    let fragments = layout(&document, &styles, 320.0, 240.0).expect("layout image");
    let list = emit_paint_list(
        &document,
        &styles,
        &fragments,
        DeviceIntSize::new(320, 240),
        1,
    );
    let PaintCmd::DrawImage(image) = list
        .commands()
        .iter()
        .find(|command| matches!(command, PaintCmd::DrawImage(_)))
        .expect("replaced image paints")
    else {
        unreachable!();
    };
    assert_eq!(image.placement.bounds.size().width, 20.0);
    assert_eq!(image.placement.bounds.size().height, 96.0);
}

#[test]
fn authored_auto_axis_uses_the_decoded_natural_ratio_not_the_attribute_ratio() {
    use base64::Engine as _;

    let image = image::RgbaImage::from_pixel(2, 3, image::Rgba([0, 0, 255, 255]));
    let mut png = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encode test PNG");
    let data_uri = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    );
    let document = StaticDocument::parse(&format!(
        r#"<html><body><img id="image" src="{data_uri}" width="20" height="96"></body></html>"#
    ));
    let styles = resolve_styles(
        &document,
        &StyleSet::cambium(&["body { margin: 0; } #image { width: 40px; height: auto; }"]),
        &Device::screen(320.0, 240.0),
        &InteractionStates::default(),
    );
    let image_node = document
        .dom_children(document.document())
        .flat_map(|html| document.dom_children(html))
        .flat_map(|body| document.dom_children(body))
        .find(|node| {
            document.attribute(*node, &Namespace::from(""), &LocalName::from("id")) == Some("image")
        })
        .expect("image node");
    let computed = styles.get(image_node).expect("computed image style");
    assert_eq!(
        computed.width,
        Size::Value(LengthPercentage::Length(Length::px(40.0)))
    );
    assert_eq!(computed.height, Size::Auto);
    assert_eq!(
        computed.aspect_ratio,
        AspectRatio::AutoRatio {
            width: 20.0,
            height: 96.0,
        },
        "the hint remains visible in computed CSS"
    );

    let fragments = layout(&document, &styles, 320.0, 240.0).expect("layout image");
    let fragment = fragments
        .get(image_node)
        .expect("image fragment")
        .physical_rect();
    assert_eq!(fragment.width, 40.0);
    assert_eq!(fragment.height, 60.0);
}

#[test]
fn padded_image_paints_its_content_box() {
    let (fragment, image) = padded_image_rects("img { float: right; padding-left: 16px; }");
    assert_eq!(fragment, (204.0, 0.0, 116.0, 100.0));
    assert_eq!(image, (220.0, 0.0, 100.0, 100.0));
}

#[test]
fn percentage_padding_on_an_image_resolves_against_its_container() {
    // 10% of the 320px body, not of the image's own border box.
    let (fragment, image) = padded_image_rects("img { float: right; padding-left: 10%; }");
    assert_eq!(fragment, (188.0, 0.0, 132.0, 100.0));
    assert_eq!(image, (220.0, 0.0, 100.0, 100.0));
}

#[test]
fn percentage_padding_in_a_vertical_flow_resolves_against_its_height() {
    // The body's inline size is the 240px viewport height: 10% is 24px.
    let (fragment, image) = padded_image_rects(
        "body { writing-mode: vertical-lr; } img { display: block; padding-top: 10%; }",
    );
    assert_eq!(fragment, (0.0, 0.0, 100.0, 124.0));
    assert_eq!(image, (0.0, 24.0, 100.0, 100.0));
}

type Rect = (f32, f32, f32, f32);

fn padded_image_rects(css: &str) -> (Rect, Rect) {
    use base64::Engine as _;

    let image = image::RgbaImage::from_pixel(2, 2, image::Rgba([0, 0, 255, 255]));
    let mut png = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("encode test PNG");
    let data_uri = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    );
    let document = StaticDocument::parse(&format!(
        r#"<html><body><img src="{data_uri}" width="100" height="100"></body></html>"#
    ));
    let rule = format!("body {{ margin: 0; }} {css}");
    let styles = resolve_styles(
        &document,
        &StyleSet::cambium(&[rule.as_str()]),
        &Device::screen(320.0, 240.0),
        &InteractionStates::default(),
    );
    let fragments = layout(&document, &styles, 320.0, 240.0).expect("layout image");
    let img = document
        .dom_children(document.document())
        .flat_map(|html| document.dom_children(html))
        .flat_map(|body| document.dom_children(body))
        .find(|node| {
            document
                .element_name(*node)
                .is_some_and(|name| name.local.as_str() == "img")
        })
        .expect("image node");
    let rect = fragments.get(img).expect("image fragment");
    let list = emit_paint_list(
        &document,
        &styles,
        &fragments,
        DeviceIntSize::new(320, 240),
        1,
    );
    let PaintCmd::DrawImage(image) = list
        .commands()
        .iter()
        .find(|command| matches!(command, PaintCmd::DrawImage(_)))
        .expect("replaced image paints")
    else {
        unreachable!();
    };
    let bounds = image.placement.bounds;
    (
        (rect.x, rect.y, rect.width, rect.height),
        (
            bounds.min.x,
            bounds.min.y,
            bounds.size().width,
            bounds.size().height,
        ),
    )
}
