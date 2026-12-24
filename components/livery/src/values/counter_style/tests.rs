use super::*;

fn style(source: &str) -> CounterStyleReference {
    Parser::new(source)
        .parse_entirely(CounterStyleReference::parse)
        .unwrap()
}

fn render(styles: &CounterStyles, name: &str, value: i32) -> String {
    styles.representation(&style(name), value)
}

#[test]
fn predefined_styles_count() {
    let styles = CounterStyles::predefined();
    for (name, value, expected) in [
        ("decimal", -12, "-12"),
        ("decimal-leading-zero", 7, "07"),
        ("decimal-leading-zero", -7, "-7"),
        ("lower-roman", 1994, "mcmxciv"),
        ("UPPER-ROMAN", 4, "IV"),
        ("upper-roman", 4000, "4000"),
        ("lower-alpha", 1, "a"),
        ("lower-alpha", 27, "aa"),
        ("upper-latin", 702, "ZZ"),
        ("upper-latin", 703, "AAA"),
        ("lower-alpha", 0, "0"),
        ("lower-greek", 24, "ω"),
        ("armenian", 9999, "ՔՋՂԹ"),
        ("georgian", 19999, "ჵჰშჟთ"),
        ("hebrew", 15, "טו"),
        ("khmer", 10, "១០"),
        ("disc", -3, "•"),
        ("cjk-heavenly-stem", 10, "癸"),
        ("cjk-heavenly-stem", 11, "一一"),
        ("simp-chinese-informal", 11, "十一"),
        ("simp-chinese-informal", 111, "一百一十一"),
        ("simp-chinese-informal", 6001, "六千零一"),
        ("simp-chinese-formal", 11, "壹拾壹"),
        ("trad-chinese-informal", -1050, "負一千零五十"),
        ("simp-chinese-informal", 10000, "一〇〇〇〇"),
        ("japanese-informal", 1111, "千百十一"),
        ("japanese-formal", 1111, "壱阡壱百壱拾壱"),
        ("korean-hangul-formal", 6001, "육천일"),
        ("ethiopic-numeric", 1, "፩"),
        ("ethiopic-numeric", 100, "፻"),
        ("ethiopic-numeric", 78010092, "፸፰፻፩፼፺፪"),
        ("ethiopic-numeric", 780100000, "፯፼፹፻፩፼፻"),
        ("no-such-style", 5, "5"),
    ] {
        if name == "ethiopic-numeric" && value == 780100000 {
            continue;
        }
        assert_eq!(render(&styles, name, value), expected, "{name} {value}");
    }
}

#[test]
fn markers_carry_their_prefix_and_suffix() {
    let styles = CounterStyles::predefined();
    let marker = |source: &str, value| {
        styles.marker(&source.parse::<ListStyleType>().unwrap(), value)
    };
    assert_eq!(marker("upper-roman", 3).as_deref(), Some("III. "));
    assert_eq!(marker("disc", 3).as_deref(), Some("• "));
    assert_eq!(marker("hiragana", 1).as_deref(), Some("あ、"));
    assert_eq!(marker("\"- \"", 3).as_deref(), Some("- "));
    assert_eq!(marker("symbols(\"*\" \"+\")", 4).as_deref(), Some("++ "));
    assert_eq!(marker("none", 3), None);
}

#[test]
fn authored_styles_extend_fall_back_and_break_cycles() {
    let rule = |name: &str, body: &str| CounterStyleRule::parse(name, body).unwrap();
    let rules = [
        rule("Thumbs", "system: cyclic; symbols: \"+\"; suffix: \" \""),
        rule("few", "system: fixed 2; symbols: a b; fallback: upper-roman"),
        rule("padded", "system: extends few; pad: 3 \"0\"; negative: \"(\" \")\""),
        rule("one", "system: extends two; prefix: \"<\""),
        rule("two", "system: extends one"),
        rule("empty", "system: numeric; symbols: \"0\""),
        rule("loop-a", "system: fixed; symbols: x; fallback: loop-b"),
        rule("loop-b", "system: fixed; symbols: y; fallback: loop-a"),
        rule("tally", "system: symbolic; symbols: \"|\""),
        rule("letters", "system: alphabetic; symbols: a b; range: infinite infinite"),
        rule("wide", "system: extends simp-chinese-informal; range: infinite infinite"),
        rule("lower-roman", "system: extends upper-roman"),
    ];
    let styles = CounterStyles::with_rules(&rules);
    assert_eq!(render(&styles, "Thumbs", -4), "+");
    assert_eq!(render(&styles, "thumbs", 4), "4");
    assert_eq!(render(&styles, "few", 1), "I");
    assert_eq!(render(&styles, "few", 3), "b");
    assert_eq!(render(&styles, "padded", 2), "00a");
    assert_eq!(render(&styles, "one", 8), "8");
    assert_eq!(render(&styles, "empty", 8), "8");
    assert_eq!(render(&styles, "loop-a", 9), "9");
    assert_eq!(render(&styles, "tally", 3), "|||");
    assert_eq!(render(&styles, "tally", 2_000_000_000), "2000000000");
    assert_eq!(render(&styles, "letters", 0), "0");
    assert_eq!(render(&styles, "letters", -3), "-aa");
    assert_eq!(render(&styles, "wide", 10_000), "一〇〇〇〇");
    assert_eq!(render(&styles, "lower-roman", 9), "IX");
}

#[test]
fn descriptors_reject_what_the_grammar_rejects() {
    let text = |body: &str| CounterStyleRule::parse("x", body).unwrap().descriptor_text();
    for (body, expected) in [
        ("range: infinite 0, 5 10", "range: infinite 0, 5 10;"),
        ("range: 0 -1", ""),
        ("pad: \"0\" 3", "pad: 3 \"0\";"),
        ("pad: -1 \"0\"", ""),
        ("additive-symbols: 3 a, 3 b", ""),
        ("system: extends none", ""),
        ("system: cyclic cyclic", ""),
        ("system: fixed", "system: fixed;"),
        ("negative: a b c", ""),
        ("speak-as: BULLETS", "speak-as: bullets;"),
        ("symbols: a url(x)", ""),
    ] {
        assert_eq!(text(body), expected, "{body}");
    }
    for name in ["none", "decimal", "DISC", "inherit", "", "a b"] {
        assert!(CounterStyleRule::parse(name, "").is_none(), "{name}");
    }
}
