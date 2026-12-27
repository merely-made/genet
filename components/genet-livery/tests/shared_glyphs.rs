use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_static_dom::StaticDocument;
use layout_dom_api::LayoutDom;
use paint_list_api::{PaintCmd, PaintList};

const ARABIC: &[u8] =
    include_bytes!("../../../tests/fixtures/wpt/tests/fonts/noto/NotoNaskhArabic-regular.woff2");
const DEVANAGARI: &[u8] =
    include_bytes!("../../../tests/fixtures/wpt/tests/fonts/noto/NotoSansDevanagari-Regular.ttf");
const LATO: &[u8] = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/Lato-Medium-Liga.ttf");

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

type Drawn = ([f32; 4], u32, i32);

fn page(css: &str, body: &str) -> LiveryDocument<StaticDocument> {
    let sheet = format!(
        "@font-face {{ font-family: arabic; src: url(arabic.woff2) }} \
         @font-face {{ font-family: devanagari; src: url(devanagari.ttf) }} \
         @font-face {{ font-family: lato; src: url(lato.ttf) }} \
         html, body, p {{ margin: 0 }} p {{ font-size: 60px }} {css}"
    );
    let mut page = LiveryDocument::new(
        StaticDocument::parse(&format!("<!DOCTYPE html><body>{body}</body>")),
        StyleSet::cambium(&[&sheet]),
        Device::screen(800.0, 600.0),
    );
    page.set_font_resource("arabic.woff2", ARABIC.to_vec());
    page.set_font_resource("devanagari.ttf", DEVANAGARI.to_vec());
    page.set_font_resource("lato.ttf", LATO.to_vec());
    page
}

fn glyphs(css: &str, body: &str) -> Vec<Drawn> {
    let list = page(css, body).frame(800, 600).expect("frame");
    let mut drawn = Vec::new();
    for command in list.commands() {
        if let PaintCmd::DrawText(run) = command {
            let color = [run.color.r, run.color.g, run.color.b, run.color.a];
            let place = |x: f32| (x * 4.0).round() as i32;
            drawn.extend(
                run.glyphs
                    .iter()
                    .map(|glyph| (color, glyph.index, place(glyph.point.x))),
            );
        }
    }
    drawn.sort_by_key(|(_, _, x)| *x);
    drawn
}

fn width(css: &str, text: &str) -> f32 {
    let css = format!("b {{ font-weight: 400; {css} }}");
    let mut page = page(&css, &format!("<p><b class=t>{text}</b></p>"));
    page.frame(800, 600).expect("frame");
    let dom = page.dom();
    let node = dom.first_with_class(dom.document(), "t").expect("the text");
    page.fragment_rect(node).expect("a box")[2]
}

#[test]
fn a_letter_keeps_its_color_and_place_beside_joiners() {
    let css = "p { font-family: arabic; direction: rtl } .c { color: #ff0000 }";
    let joined = glyphs(css, "<p>\u{639}<span class=c>\u{639}</span>\u{639}</p>");
    let written =
        "<p>\u{639}\u{200d}<span class=c>\u{200d}\u{639}\u{200d}</span>\u{200d}\u{639}</p>";
    let red = |drawn: &[Drawn]| {
        let drawn = drawn.iter().map(|(color, ..)| *color == RED);
        drawn.collect::<Vec<_>>()
    };
    assert_eq!(red(&joined), [false, true, false]);
    let mut written = glyphs(css, written);
    written.retain(|(_, glyph, _)| joined.iter().any(|(_, letter, _)| letter == glyph));
    assert_eq!(written, joined);
}

#[test]
fn letter_spacing_counts_once_for_a_letter_and_what_belongs_to_it() {
    for (font, text, letters) in [
        ("lato", "e\u{301}e\u{301}", 2.0),
        ("lato", "ab", 2.0),
        ("devanagari", "\u{915}\u{93f}\u{915}", 2.0),
        ("arabic", "\u{639}\u{64e}\u{639}", 2.0),
    ] {
        let plain = width(&format!("font-family: {font}"), text);
        let spaced = width(&format!("font-family: {font}; letter-spacing: 10px"), text);
        assert!(
            (spaced - plain - 10.0 * letters).abs() < 0.1,
            "{font} {text}: {plain} and {spaced}"
        );
    }
}

#[test]
fn the_letters_of_a_ligature_share_its_width() {
    let css = "p { font-family: lato } .c { background: #ff0000 }";
    let list = page(css, "<p>f<span class=c>i</span></p>").frame(800, 600);
    let list = list.expect("frame");
    let area = list.commands().iter().find_map(|command| match command {
        PaintCmd::DrawRect(rect) => Some(rect.placement.bounds),
        _ => None,
    });
    let area = area.expect("a background");
    let whole = width("font-family: lato", "fi");
    assert!(
        (area.min.x - whole / 2.0).abs() < 0.6,
        "{area:?} in {whole}"
    );
    assert!((area.max.x - whole).abs() < 0.6, "{area:?} in {whole}");
}

#[test]
fn a_bidi_control_does_not_widen_the_gap_between_justified_ideographs() {
    let css = "p { width: 500px; text-align: justify; text-align-last: justify }";
    let drawn = glyphs(
        css,
        "<p>\u{4e00}\u{2066}\u{4e00}\u{4e00}\u{2069}\u{4e00}\u{4e00}</p>",
    );
    let places = drawn.iter().map(|(_, _, x)| *x).collect::<Vec<_>>();
    let gaps = places.windows(2).map(|pair| pair[1] - pair[0]);
    let gaps = gaps.filter(|gap| *gap > 0).collect::<Vec<_>>();
    assert_eq!(gaps.len(), 4);
    assert!(
        gaps.iter().all(|gap| gap.abs_diff(gaps[0]) <= 1),
        "{gaps:?}"
    );
}
