use super::super::sample::{Sample, styled};
use super::*;

fn stretches(css: &str) -> usize {
    Sample::new("", &[css], "ab{cd}ef")
        .shape_input()
        .styles
        .len()
}

#[test]
fn only_what_changes_the_glyphs_starts_a_new_stretch() {
    for css in [
        "color: red",
        "white-space: nowrap",
        "white-space: break-spaces",
        "line-break: anywhere",
        "word-break: break-all",
        "overflow-wrap: anywhere",
        "tab-size: 3",
        "line-height: 3",
        "vertical-align: top",
        "direction: rtl",
    ] {
        assert_eq!(stretches(css), 1, "{css}");
    }
    for css in [
        "font-size: 20px",
        "font-family: other",
        "font-weight: 700",
        "font-style: italic",
        "font-width: 75%",
        "font-kerning: none",
        "font-synthesis: none",
        "font-optical-sizing: none",
        "font-variant-ligatures: none",
        "font-feature-settings: 'smcp'",
        "font-variation-settings: 'wght' 300",
        "font-language-override: 'TRK'",
        "letter-spacing: 1px",
        "word-spacing: 1px",
    ] {
        assert_eq!(stretches(css), 3, "{css}");
    }
}

#[test]
fn an_empty_text_and_cuts_at_its_ends_need_nothing() {
    let style = styled(&ComputedValues::default(), "font-size: 20px");
    let empty = ShapeInput::of::<u8>("", &[], std::iter::once(0), &style);
    assert_eq!((empty.styles.len(), empty.cuts.len()), (1, 0));
    let text = ShapeInput::of::<u8>("abc", &[], [0, 1, 1, 3].into_iter(), &style);
    assert_eq!(text.cuts, [1]);
}

#[test]
fn a_mark_joins_the_space_before_it_only_where_no_line_can_end() {
    let cuts = |root, text| Sample::new(root, &[], text).shape_input().cuts;
    for joined in ["ab c", "a\u{301}b", "a\u{200d}b", "a b\u{301}"] {
        assert_eq!(cuts("", joined), [0usize; 0], "{joined:?}");
    }
    for apart in ["a \u{301}b", "a \u{200d}b", "a \u{200d}\u{301}b"] {
        assert_eq!(cuts("", apart), [2], "{apart:?}");
        assert_eq!(cuts("white-space: nowrap", apart), [0usize; 0], "{apart:?}");
    }
    let nowrap = "white-space: nowrap";
    for (text, expected) in [("a{ }\u{301}b", vec![]), ("a {\u{301}}b", vec![2])] {
        let input = Sample::new("", &[nowrap], text).shape_input();
        assert_eq!(input.cuts, expected, "{text:?}");
    }
}

#[test]
fn every_part_of_the_input_tells_two_inputs_apart() {
    let input = |root: &str, content: &str| Sample::new(root, &[], content).shape_input();
    let base = input("", "abc");
    assert_eq!(base, input("color: red; white-space: pre", "abc"));
    for other in [
        input("", "abd"),
        input("", "a#bc"),
        input("direction: rtl", "abc"),
        input("font-size: 17px", "abc"),
        input("writing-mode: vertical-rl", "abc"),
    ] {
        assert_ne!(base, other);
    }
}
