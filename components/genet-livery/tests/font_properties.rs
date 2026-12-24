use genet_livery::{Device, InteractionStates, LiveryDocument, StyleSet, resolve_styles};
use genet_static_dom::StaticDocument;
use layout_dom_api::LayoutDom;
use paint_list_api::{PaintCmd, PaintList};

const AHEM: &[u8] = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf");
const FEATURES: &[u8] = include_bytes!(
    "../../../tests/fixtures/wpt/tests/css/css-fonts/support/fonts/FontWithFancyFeatures.otf"
);
const LIBERTINE: &[u8] = include_bytes!(
    "../../../tests/fixtures/wpt/tests/css/css-fonts/support/fonts/LinLibertine_Re-4.7.5.woff"
);
const VARIABLE: &[u8] = include_bytes!(
    "../../../tests/fixtures/wpt/tests/css/css-fonts/support/fonts/RobotoExtremo-VF.subset.ttf"
);
const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz\u{bf}";

struct Line {
    glyphs: Vec<u32>,
    width: f32,
}

fn lines<S: AsRef<str>>(faces: &str, text: &str, styles: &[S]) -> Vec<Line> {
    let mut css = format!(
        "{faces} p {{ display: inline-block; position: absolute; left: 0; margin: 0; \
         white-space: nowrap; font: 20px face }} "
    );
    let mut body = String::new();
    for (index, style) in styles.iter().enumerate() {
        let (class, color) = (format!("p{index}"), index + 1);
        css.push_str(&format!(
            ".{class} {{ color: rgb({color}, 0, 0); {} }} ",
            style.as_ref()
        ));
        body.push_str(&format!("<p class={class}>{text}</p>"));
    }
    let mut page = LiveryDocument::new(
        StaticDocument::parse(&format!("<!DOCTYPE html><body>{body}</body>")),
        StyleSet::cambium(&[&css]),
        Device::screen(2000.0, 200.0),
    );
    for (url, bytes) in [
        ("ahem.ttf", AHEM),
        ("features.otf", FEATURES),
        ("libertine.woff", LIBERTINE),
        ("variable.ttf", VARIABLE),
    ] {
        page.set_font_resource(url, bytes.to_vec());
    }
    let frame = page.frame(2000, 200).expect("frame");
    (0..styles.len())
        .map(|index| {
            let glyphs = frame
                .commands()
                .iter()
                .filter_map(|command| match command {
                    PaintCmd::DrawText(run)
                        if (run.color.r * 255.0).round() == (index + 1) as f32 =>
                    {
                        Some(&run.glyphs)
                    },
                    _ => None,
                })
                .flatten()
                .map(|glyph| glyph.index)
                .collect();
            let dom = page.dom();
            let node = dom
                .first_with_class(dom.document(), &format!("p{index}"))
                .expect("paragraph");
            Line {
                glyphs,
                width: page.fragment_rect(node).expect("fragment")[2],
            }
        })
        .collect()
}

#[test]
fn each_variant_is_the_feature_it_names() {
    let pairs = [
        ("font-variant-caps: small-caps", "'smcp'"),
        ("font-variant-caps: all-small-caps", "'smcp', 'c2sc'"),
        ("font-variant-caps: petite-caps", "'pcap'"),
        ("font-variant-caps: all-petite-caps", "'pcap', 'c2pc'"),
        ("font-variant-caps: unicase", "'unic'"),
        ("font-variant-caps: titling-caps", "'titl'"),
        ("font-variant-position: sub", "'subs'"),
        ("font-variant-position: super", "'sups'"),
        ("font-variant-alternates: historical-forms", "'hist'"),
        (
            "font-variant-numeric: lining-nums ordinal",
            "'lnum', 'ordn'",
        ),
        (
            "font-variant-numeric: oldstyle-nums slashed-zero",
            "'onum', 'zero'",
        ),
        (
            "font-variant-numeric: proportional-nums diagonal-fractions",
            "'pnum', 'frac'",
        ),
        (
            "font-variant-numeric: tabular-nums stacked-fractions",
            "'tnum', 'afrc'",
        ),
        (
            "font-variant-east-asian: jis78 full-width",
            "'jp78', 'fwid'",
        ),
        (
            "font-variant-east-asian: jis83 proportional-width",
            "'jp83', 'pwid'",
        ),
        ("font-variant-east-asian: jis90 ruby", "'jp90', 'ruby'"),
        ("font-variant-east-asian: jis04", "'jp04'"),
        ("font-variant-east-asian: simplified", "'smpl'"),
        ("font-variant-east-asian: traditional", "'trad'"),
        ("font-variant-ligatures: discretionary-ligatures", "'dlig'"),
        ("font-variant-ligatures: historical-ligatures", "'hlig'"),
        (
            "font-variant-ligatures: no-common-ligatures",
            "'liga' off, 'clig' off",
        ),
        ("font-variant-ligatures: no-contextual", "'calt' off"),
        ("font-variant: none", "'liga' off, 'clig' off, 'calt' off"),
        (
            "font-variant: super small-caps ruby",
            "'sups', 'smcp', 'ruby'",
        ),
        ("font-kerning: none", "'kern' off"),
    ];
    let mut styles = vec![String::new()];
    for (named, set) in pairs {
        styles.push(named.to_owned());
        styles.push(format!("font-feature-settings: {set}"));
    }
    let lines = lines(
        "@font-face { font-family: face; src: url(features.otf) }",
        LETTERS,
        &styles,
    );
    assert_eq!(lines[0].glyphs.len(), LETTERS.chars().count());
    for (index, (named, _)) in pairs.iter().enumerate() {
        assert_eq!(
            lines[1 + 2 * index].glyphs,
            lines[2 + 2 * index].glyphs,
            "{named}"
        );
        assert_ne!(lines[1 + 2 * index].glyphs, lines[0].glyphs, "{named}");
    }
}

#[test]
fn kerning_follows_the_direction_of_the_run() {
    let upright = "writing-mode: vertical-rl; text-orientation: upright;";
    let sideways = "writing-mode: vertical-rl; text-orientation: sideways;";
    let lines = lines(
        "@font-face { font-family: face; src: url(features.otf) }",
        "\u{bf}\u{c0}",
        &[
            "font-kerning: normal".to_owned(),
            "font-kerning: none".to_owned(),
            format!("{upright} font-kerning: normal"),
            format!("{upright} font-kerning: none"),
            format!("{sideways} font-kerning: normal"),
            format!("{upright} font-kerning: none; font-feature-settings: 'vkrn'"),
        ],
    );
    let glyphs = lines.iter().map(|line| &line.glyphs[..]);
    let expected: [&[u32]; 6] = [&[1, 61], &[60, 61], &[60, 1], &[60, 61], &[1, 61], &[60, 1]];
    assert!(
        glyphs.clone().eq(expected),
        "{:?}",
        glyphs.collect::<Vec<_>>()
    );
}

#[test]
fn settings_follow_the_order_of_precedence() {
    let lines = lines(
        "@font-face { font-family: face; src: url(features.otf); \
                      font-feature-settings: 'smcp', 'liga' off }",
        LETTERS,
        &[
            "",
            "font-variant-caps: normal; font-variant-ligatures: normal",
            "font-variant-ligatures: common-ligatures",
            "font-feature-settings: 'liga'",
            "font-variant-ligatures: common-ligatures; font-feature-settings: 'liga' off",
            "font-variant-ligatures: common-ligatures; font-feature-settings: 'smcp' off",
            "font-feature-settings: 'smcp' off, 'liga', 'clig'",
        ],
    );
    let same = |left: usize, right: usize| lines[left].glyphs == lines[right].glyphs;
    assert!(same(0, 1), "normal changes nothing");
    assert!(same(2, 3), "a variant overrides the face");
    assert!(!same(0, 2));
    assert!(same(0, 4), "a low-level setting overrides the variant");
    assert!(same(5, 6));
}

#[test]
fn a_language_system_chooses_the_ligatures() {
    let faces = "@font-face { font-family: face; src: url(libertine.woff) } \
                 @font-face { font-family: turkish; src: url(libertine.woff); \
                              font-language-override: 'TRK' }";
    let lines = lines(
        faces,
        "fi",
        &[
            "",
            "font-language-override: 'TRK'",
            "font-language-override: 'trk'",
            "font-family: turkish",
            "font-family: turkish; font-language-override: 'DEU'",
        ],
    );
    let glyphs = lines
        .iter()
        .map(|line| line.glyphs.len())
        .collect::<Vec<_>>();
    assert_eq!(glyphs, [1, 2, 1, 2, 1]);
}

#[test]
fn traits_and_settings_set_the_axes() {
    let faces = "@font-face { font-family: face; src: url(variable.ttf); \
                              font-weight: 100 900; font-width: 75% 125% } \
                 @font-face { font-family: narrow; src: url(variable.ttf); \
                              font-weight: 100 500 }";
    let lines = lines(
        faces,
        "exexex",
        &[
            "",
            "font-weight: 900",
            "font-variation-settings: 'wght' 900",
            "font-width: 75%",
            "font-variation-settings: 'wdth' 75",
            "font-weight: 900; font-variation-settings: 'wght' 400",
            "font-family: narrow; font-weight: 900",
            "font-variation-settings: 'wght' 500",
            "font-size: 100px",
            "font-size: 100px; font-variation-settings: 'opsz' 100",
            "font-size: 100px; font-optical-sizing: none",
            "font-size: 100px; font-variation-settings: 'opsz' 12",
        ],
    );
    let width = |index: usize| lines[index].width;
    let same = |left: usize, right: usize| (width(left) - width(right)).abs() < 0.1;
    assert!(
        same(1, 2) && !same(0, 1),
        "weight: {} {}",
        width(0),
        width(1)
    );
    assert!(
        same(3, 4) && !same(0, 3),
        "width: {} {}",
        width(0),
        width(3)
    );
    assert!(same(0, 5), "settings win over the weight");
    assert!(same(6, 7) && !same(0, 6), "the face limits the weight");
    assert!(same(8, 9) && same(10, 11) && !same(8, 10), "optical size");
}

#[test]
fn width_and_synthesis_choose_the_face() {
    let faces = "@font-face { font-family: widths; src: url(ahem.ttf); font-width: 75% } \
                 @font-face { font-family: widths; src: url(libertine.woff); font-width: 125% } \
                 @font-face { font-family: slants; src: url(ahem.ttf); font-style: oblique } \
                 @font-face { font-family: slants; src: url(libertine.woff) }";
    let lines = lines(
        faces,
        "iiii",
        &[
            "font-family: widths; font-width: condensed",
            "font-family: widths; font-stretch: expanded",
            "font-family: slants; font-style: italic",
            "font-family: slants; font-style: italic; font-synthesis: oblique-only",
            "font-family: slants; font-style: italic; font-synthesis: none",
        ],
    );
    let ahem = lines
        .iter()
        .map(|line| line.width == 80.0)
        .collect::<Vec<_>>();
    assert_eq!(ahem, [true, false, true, false, true]);
}

#[test]
fn a_span_can_go_back_to_normal() {
    let spaced = lines(
        "@font-face { font-family: face; src: url(ahem.ttf) } \
         b { letter-spacing: normal; word-spacing: normal; font-weight: inherit }",
        "aa<b>aa</b>",
        &["", "letter-spacing: 10px"],
    );
    assert_eq!(spaced[0].width, 80.0);
    assert_eq!(spaced[1].width, 100.0);

    let features = lines(
        "@font-face { font-family: face; src: url(features.otf) } \
         b { font-feature-settings: normal; font-weight: inherit }",
        "J<b>J</b>J",
        &["", "font-feature-settings: 'smcp'"],
    );
    assert_eq!(features[0].glyphs, [10, 10, 10]);
    assert_eq!(features[1].glyphs, [1, 10, 1]);
}

#[test]
fn font_values_compute_against_the_parent() {
    let dom = StaticDocument::parse(
        "<!DOCTYPE html><body><div class=outer><p class=bolder></p><p class=lighter></p>\
         <p class=plain></p><p class=short></p></div></body>",
    );
    let css = ".outer { font: 40px/2 serif; font-weight: 800; font-stretch: condensed } \
               .outer::before { content: 'x'; font-size: 50%; font-weight: lighter } \
               .bolder { font-weight: bolder; font-size: larger } \
               .lighter { font-weight: lighter; font-size: calc(10px + 0.5em) } \
               .short { font: italic small-caps bold 20%/1.2 Menu }";
    let styles = resolve_styles(
        &dom,
        &StyleSet::cambium(&[css]),
        &Device::screen(800.0, 600.0),
        &InteractionStates::default(),
    );
    let read = |class: &str, property: &str| {
        let node = dom.first_with_class(dom.document(), class).expect(class);
        styles.computed_style(node, property).expect(property)
    };
    assert_eq!(read("bolder", "font-weight"), "900");
    assert_eq!(read("bolder", "font-size"), "48px");
    assert_eq!(read("lighter", "font-weight"), "700");
    assert_eq!(read("lighter", "font-size"), "30px");
    assert_eq!(read("plain", "font-weight"), "800");
    assert_eq!(read("plain", "font-width"), "75%");
    assert_eq!(read("plain", "font-stretch"), "75%");
    assert_eq!(read("plain", "font"), "800 condensed 40px / 80px serif");
    assert_eq!(
        read("short", "font"),
        "italic small-caps 700 8px / 9.6px Menu"
    );
    assert_eq!(read("short", "font-variant"), "small-caps");
    assert_eq!(
        read("short", "font-synthesis"),
        "weight style small-caps position"
    );
}
