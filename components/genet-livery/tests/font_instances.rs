use genet_livery::{Device, LiveryDocument, LiveryPaintList, StyleSet};
use genet_static_dom::StaticDocument;
use paint_list_api::{FontResource, PaintCmd, PaintList, TextRunItem};

const VARIABLE: &[u8] = include_bytes!(
    "../../../tests/fixtures/wpt/tests/css/css-fonts/support/fonts/RobotoExtremo-VF.subset.ttf"
);
const LATO: &[u8] = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/Lato-Medium.ttf");

fn page(face: &str, css: &str, body: &str) -> LiveryPaintList {
    let sheet = format!(
        "@font-face {{ font-family: face; {face} }} \
         html, body, p {{ margin: 0; font: 32px face; }} {css}"
    );
    let mut page = LiveryDocument::new(
        StaticDocument::parse(&format!("<!DOCTYPE html><body>{body}</body>")),
        StyleSet::cambium(&[&sheet]),
        Device::screen(400.0, 200.0),
    );
    page.set_font_resource("variable.ttf", VARIABLE.to_vec());
    page.set_font_resource("lato.ttf", LATO.to_vec());
    page.frame(400, 200).expect("frame")
}

fn runs(list: &LiveryPaintList) -> Vec<(&TextRunItem, &FontResource)> {
    let font = |run: &TextRunItem| {
        let mut fonts = list.fonts().iter();
        fonts.find(|font| font.key == run.font_instance)
    };
    (list.commands().iter())
        .filter_map(|command| match command {
            PaintCmd::DrawText(run) => Some((run, font(run).expect("the list holds the font"))),
            _ => None,
        })
        .collect()
}

#[test]
fn every_weight_of_a_variable_font_is_drawn_as_itself() {
    let face = "src: url(variable.ttf); font-weight: 100 900;";
    let list = page(
        face,
        ".b { font-weight: 900 } .c { font-variation-settings: 'wght' 650 }",
        "<p>ex<span class=b>ex</span><span class=c>ex</span><span class=b>ex</span></p>",
    );
    let drawn = runs(&list);
    let weight = |font: &FontResource| {
        let mut axes = font.axes.iter();
        axes.find(|(tag, _)| tag == b"wght")
            .map(|(_, value)| *value)
    };
    let weights = drawn.iter().map(|(_, font)| weight(font));
    assert_eq!(
        weights.collect::<Vec<_>>(),
        [None, Some(900.0), Some(650.0), Some(900.0)]
    );
    assert_eq!(drawn[1].1.key, drawn[3].1.key);
    assert_eq!(list.fonts().len(), 3);
    for font in list.fonts() {
        assert!(std::sync::Arc::ptr_eq(&font.data, &list.fonts()[0].data));
    }
}

#[test]
fn a_font_without_axes_has_none() {
    let list = page("src: url(lato.ttf);", "", "<p>ab</p>");
    let drawn = runs(&list);
    assert_eq!(drawn.len(), 1);
    assert!(drawn[0].1.axes.is_empty());
}

#[test]
fn a_family_without_a_bold_face_gets_thicker_letters() {
    let list = page(
        "src: url(lato.ttf);",
        ".b { font-weight: 700 }",
        "<p class=b>ab</p>",
    );
    let drawn = runs(&list);
    let [(again, _), (letters, _)] = &drawn[..] else {
        panic!("two strikes, not {}", drawn.len());
    };
    let moved = again.glyphs[0].point.x - letters.glyphs[0].point.x;
    assert!((moved - 1.25).abs() < 0.01, "{moved}");

    let plain = page(
        "src: url(lato.ttf);",
        ".b { font-weight: 700; font-synthesis: none }",
        "<p class=b>ab</p>",
    );
    assert_eq!(runs(&plain).len(), 1);
}

#[test]
fn a_family_without_an_italic_face_leans() {
    let list = page(
        "src: url(lato.ttf);",
        ".i { font-style: italic }",
        "<p class=i>ab</p>",
    );
    let lean = list.commands().iter().find_map(|command| match command {
        PaintCmd::PushTransform(spec) => Some(spec.transform),
        _ => None,
    });
    let lean = lean.expect("the letters are drawn leaning");
    let baseline = runs(&list)[0].0.glyphs[0].point.y;
    let across = |y: f32| y * lean.m21 + lean.m41;
    assert!(across(baseline).abs() < 0.01);
    assert!(across(baseline - 10.0) > 2.0);
}
