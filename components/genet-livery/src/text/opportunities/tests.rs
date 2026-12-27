use super::super::sample::Sample;
use super::Opportunity;

fn mark(opportunity: Opportunity) -> Option<char> {
    match opportunity {
        Opportunity::None => None,
        Opportunity::BreakWord => Some('~'),
        Opportunity::Anywhere => Some('^'),
        Opportunity::Regular => Some('|'),
        Opportunity::Forced => Some('!'),
    }
}

#[track_caller]
fn check(root: &str, elements: &[&str], expected: &str) {
    let content = expected.replace(['~', '^', '|', '!'], "");
    let facts = Sample::new(root, elements, &content).facts();
    let found = Sample::with_marks(
        &content,
        |index| mark(facts.before[index]),
        |atomic| mark(facts.before_atomics[atomic]),
    );
    assert_eq!(found, expected, "{root} {elements:?}");
}

const NOWRAP: &str = "white-space: nowrap";
const ANYWHERE: &str = "line-break: anywhere";
const EMERGENCY: &str = "overflow-wrap: anywhere";

#[test]
fn letters_and_spaces_follow_the_line_breaking_classes() {
    check("", &[], "é |x");
    check("", &[], "XX\u{3000}|XX");
    check("", &[], "a |\u{a0}b");
    check("white-space: pre-wrap", &[], "a\t|b");
    for glue in ['\u{a0}', '\u{2060}', '\u{200d}'] {
        check("", &[], &format!("a{glue}b"));
    }
    check(ANYWHERE, &[], "a|\u{a0}|b");
    check(EMERGENCY, &[], "a^\u{a0}^b");
}

#[test]
fn ideographs_break_everywhere_unless_words_are_kept() {
    check("", &[], "中|文|中|文");
    check("word-break: keep-all", &[], "中文中文");
}

#[test]
fn scripts_that_need_a_dictionary_break_between_their_letters() {
    check("", &[], "\u{1780}|\u{1781}");
    check("", &[], "\u{e01}|\u{e02}");
    check("", &[], "\u{1780}\u{301}|\u{1781}");
    check(
        "word-break: manual",
        &[],
        "\u{e01}\u{e02}\u{200b}|\u{e01} |\u{e02}|中|文",
    );
}

#[test]
fn hangul_breaks_like_latin_when_its_words_are_kept() {
    check("", &[], "한|국|어 |a|中|文");
    check("word-break: keep-hangul", &[], "한국어 |a|中|文");
}

#[test]
fn a_long_word_breaks_only_where_its_style_allows_it() {
    check("", &[], "MMMM");
    check("overflow-wrap: break-word", &[], "M~M~M~M");
    check(EMERGENCY, &[], "M^M^M^M");
    check("word-break: break-word", &[], "M^M^M^M");
    check("word-break: break-all", &[], "M|M|M|M");
    check(EMERGENCY, &[], "e\u{301}^e\u{301}");
    check("", &[EMERGENCY], "MM{M^M}MM");
}

#[test]
fn soft_hyphens_offer_a_break_after_them() {
    check("", &[], "ex\u{ad}|am\u{ad}|ple");
    check(NOWRAP, &[], "ex\u{ad}am\u{ad}ple");
}

#[test]
fn preserved_spaces_break_after_the_last_one_or_after_each() {
    check("white-space: pre-wrap", &[], "a  |b");
    check("white-space: break-spaces", &[], "a | |b");
    check("white-space: pre", &[], "a  b");
    for (space, after) in [
        ('\u{2003}', "|"),
        ('\u{3000}', "|"),
        ('\u{2007}', ""),
        ('\u{202f}', ""),
    ] {
        check(
            "white-space: break-spaces",
            &[],
            &format!("中{space}{after}文"),
        );
    }
}

#[test]
fn a_joiner_after_a_space_begins_the_next_word() {
    for joiner in ['\u{200c}', '\u{200d}', '\u{301}', '\u{2067}'] {
        check("", &[], &format!("a{joiner} |{joiner}b"));
        check("", &[], &format!("({joiner}b"));
    }
    check("", &[], "中 |\u{200d}文");
    check("", &[], "中 |\u{301}|文");
}

#[test]
fn forced_breaks_ignore_wrapping_and_stay_with_what_they_follow() {
    check(
        "white-space: pre-line; overflow-wrap: anywhere",
        &[],
        "a^b\n!c",
    );
    check(
        "white-space: pre-line; line-break: anywhere",
        &[],
        "a|b\n!c",
    );
    check("white-space: pre-line", &[], "a |#\n!b");
    check("", &[], "#\u{b}!b");
    check("white-space: pre-line", &[], "ab\n!cd");
    check(
        "white-space: pre-line; text-wrap-mode: nowrap",
        &[],
        "one\n!two",
    );
    check("white-space: pre", &[], "a\n!\n!b\n!");
    for control in ['\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'] {
        check(NOWRAP, &[], &format!("a{control}!b"));
    }
}

#[test]
fn an_authored_opportunity_ignores_wrapping() {
    check(NOWRAP, &[], "aa%|bb");
    check("", &[NOWRAP], "{aa%|bb}");
}

#[test]
fn the_nearest_common_owner_decides_between_two_elements() {
    const WRAP: &str = "text-wrap-mode: wrap";
    check(NOWRAP, &[WRAP, WRAP], "{中}{文}");
    check("", &[NOWRAP, NOWRAP], "{中}{|文}");
    check("", &[NOWRAP, ""], "{aaaa bbbb cccc} {|eeee |ffff}");
}

#[test]
fn a_space_that_disappears_decides_with_its_own_style() {
    check("", &[NOWRAP], "a{ }b");
    check("", &[""], "a{ }|b");
    check(NOWRAP, &["text-wrap-mode: wrap"], "a{ }|b");
}

#[test]
fn a_collapsed_space_keeps_the_opportunity_of_its_own_style() {
    check("", &[NOWRAP], "{a }_|b");
    check("", &[NOWRAP], "{a }_|#");
    check("", &[NOWRAP, NOWRAP], "{a }_{_|b}");
    check(NOWRAP, &["text-wrap-mode: wrap"], "a {_}|b");
    check(NOWRAP, &[], "a _b");
    check("", &[NOWRAP], "{a }_\u{3000}|b");
    check("white-space: pre-line", &[NOWRAP], "{a }_\n!b");
}

#[test]
fn an_atomic_box_breaks_on_both_sides_except_beside_glue() {
    check("", &[], "a)|#|(a");
    check("", &[], "a\u{a0}|#|\u{a0}a");
    check("", &[], "\u{2007}#\u{2007}");
    for glue in ['\u{2060}', '\u{200d}'] {
        let glued = format!("{glue}#{glue}");
        check("", &[], &glued);
        check(ANYWHERE, &[], &glued.replace('#', "|#|"));
        check(EMERGENCY, &[], &glued.replace('#', "^#^"));
        check(&format!("{ANYWHERE}; {NOWRAP}"), &[], &glued);
    }
    check("", &[], "a\u{2007}#|#|b");
}

#[test]
fn an_atomic_box_goes_by_the_common_owner_of_its_neighbours() {
    check("", &["", NOWRAP, NOWRAP], "{{a}|#{|b}}");
    check("", &[NOWRAP, "", ""], "{{a}#{b}}");
    check("", &[""], "{#|#}");
    check("", &[NOWRAP], "{#a)#}");
    check(
        "",
        &["", "white-space: pre", "white-space: pre"],
        "{{X}{|#}}",
    );
    check(
        "",
        &["", "white-space: pre", "white-space: pre"],
        "{{#}{|X}}",
    );
    check("", &[NOWRAP, "", ""], "{{X}{#}}");
    check("", &[NOWRAP], "aa {|cc # dd} |ee");
    check("", &[""], "aa {|cc |# |dd} |ee");
}
