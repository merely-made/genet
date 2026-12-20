use genet_livery::{Device, InteractionStates, StyleSet, emit_paint_list, layout, resolve_styles};
use genet_static_dom::StaticDocument;
use paint_list_api::{ClipKind, DeviceIntSize, PaintCmd, PaintList};

fn clip_rects(css: &str) -> Vec<(f32, f32, f32, f32)> {
    let document = StaticDocument::parse(r#"<html><body><a class="skip">Skip</a></body></html>"#);
    let styles = resolve_styles(
        &document,
        &StyleSet::cambium(&[css]),
        &Device::screen(320.0, 240.0),
        &InteractionStates::default(),
    );
    let fragments = layout(&document, &styles, 320.0, 240.0).unwrap();
    let list = emit_paint_list(
        &document,
        &styles,
        &fragments,
        DeviceIntSize::new(320, 240),
        1,
    );
    list.commands()
        .iter()
        .filter_map(|command| match command {
            PaintCmd::PushClip(spec) => match &spec.kind {
                ClipKind::Rect(rect) => Some((rect.min.x, rect.min.y, rect.max.x, rect.max.y)),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

const BOX: &str = "html, body { margin: 0; padding: 0; } .skip { display: block; top: 12px; \
    left: 12px; width: 50px; height: 20px; background-color: #ff0000;";

#[test]
fn clip_rect_scopes_an_absolutely_positioned_box() {
    let css = format!("{BOX} position: absolute; clip: rect(5px, 30px, 15px, 10px); }}");
    assert_eq!(clip_rects(&css), vec![(22.0, 17.0, 42.0, 27.0)]);
}

#[test]
fn visually_hidden_clip_is_an_empty_rectangle() {
    let css = format!("{BOX} position: fixed; clip: rect(0, 0, 0, 0); }}");
    assert_eq!(clip_rects(&css), vec![(12.0, 12.0, 12.0, 12.0)]);
}

#[test]
fn clip_does_not_apply_to_other_boxes() {
    for position in ["static", "relative"] {
        let css = format!("{BOX} position: {position}; clip: rect(0, 0, 0, 0); }}");
        assert_eq!(clip_rects(&css), vec![], "position: {position}");
    }
    let css = format!("{BOX} position: absolute; clip: auto; }}");
    assert_eq!(clip_rects(&css), vec![]);
}
