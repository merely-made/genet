use super::super::sample::styled;
use super::*;

const COLLAPSE: &str = "white-space: normal";

fn appended(css: &str, sources: &[(&str, Before)]) -> String {
    let style = styled(&ComputedValues::default(), css);
    let mut text = String::new();
    for (source, before) in sources {
        append_inline_text(&mut text, source, &style, *before);
    }
    text
}

#[test]
fn spaces_collapse_with_what_comes_before_them() {
    assert_eq!(
        appended(COLLAPSE, &[("  a \n\t b ", Before::Nothing)]),
        "a b "
    );
    assert_eq!(appended(COLLAPSE, &[(" a", Before::Content('x'))]), " a");
    assert_eq!(
        appended(
            COLLAPSE,
            &[("12", Before::Nothing), ("34", Before::Content('2'))]
        ),
        "1234"
    );
    assert_eq!(
        appended(
            "white-space: pre-line",
            &[(" a \n b", Before::Content('x'))]
        ),
        " a\nb"
    );
    assert_eq!(
        appended(
            "white-space-collapse: discard",
            &[(" a b ", Before::Nothing)]
        ),
        "ab"
    );
}

#[test]
fn preserved_white_space_stays_as_it_is() {
    assert_eq!(
        appended("white-space: pre", &[(" a\t\n b", Before::Nothing)]),
        " a\t\n b"
    );
    assert_eq!(
        appended("white-space: pre", &[("a\rb", Before::Nothing)]),
        "a b"
    );
    assert_eq!(
        appended(
            "white-space-collapse: preserve-spaces",
            &[(" a\t\n b", Before::Nothing)]
        ),
        " a   b"
    );
}

#[test]
fn a_bidi_control_does_not_keep_a_space_alive() {
    assert_eq!(
        appended(COLLAPSE, &[(" \u{202e} a", Before::Nothing)]),
        "\u{202e}a"
    );
    assert_eq!(
        appended(COLLAPSE, &[("a \u{202e} b", Before::Nothing)]),
        "a \u{202e}b"
    );
}

#[test]
fn what_comes_before_is_a_box_a_letter_or_nothing() {
    let style = |css| styled(&ComputedValues::default(), css);
    let span = |range, css, kind| SourceSpan {
        first_letter: false,
        kind,
        source: Some(0_u8),
        owners: Vec::new(),
        style: style(css),
        range,
    };
    let before = |text: &str, css, last_box| {
        let spans = [span(0..text.len(), css, SpanKind::Text)];
        content_before(text, &spans, last_box)
    };
    assert_eq!(content_before::<u8>("", &[], None), Before::Nothing);
    assert_eq!(content_before::<u8>("", &[], Some(0)), Before::Content(BOX));
    assert_eq!(before("a", COLLAPSE, None), Before::Content('a'));
    assert_eq!(before("a", COLLAPSE, Some(0)), Before::Content('a'));
    assert_eq!(
        before("a ", COLLAPSE, None),
        Before::Space(TextWrapMode::Wrap)
    );
    assert_eq!(
        before("a ", "white-space: nowrap", None),
        Before::Space(TextWrapMode::Nowrap)
    );
    assert_eq!(before("a ", "white-space: pre", None), Before::Content(' '));
    assert_eq!(before("a ", COLLAPSE, Some(2)), Before::Content(BOX));
    assert_eq!(before("a\n", "white-space: pre", None), Before::Nothing);
    let with_wbr = [
        span(0..2, COLLAPSE, SpanKind::Text),
        span(2..5, COLLAPSE, SpanKind::Opportunity(0)),
    ];
    assert_eq!(
        content_before("a \u{200b}", &with_wbr, None),
        Before::Space(TextWrapMode::Wrap)
    );
}

#[test]
fn soft_hyphens_go_only_without_hyphenation() {
    assert_eq!(
        appended("hyphens: none", &[("a\u{ad}b", Before::Nothing)]),
        "ab"
    );
    assert_eq!(
        appended("hyphens: manual", &[("a\u{ad}b", Before::Nothing)]),
        "a\u{ad}b"
    );
}

#[test]
fn a_text_starts_with_a_space_that_can_collapse() {
    let starts = |source, collapse| starts_with_a_collapsible_space(source, collapse);
    assert!(starts(" a", WhiteSpaceCollapse::Collapse));
    assert!(starts("\n", WhiteSpaceCollapse::PreserveBreaks));
    assert!(!starts("a ", WhiteSpaceCollapse::Collapse));
    assert!(!starts("", WhiteSpaceCollapse::Collapse));
    assert!(!starts(" a", WhiteSpaceCollapse::Preserve));
}
