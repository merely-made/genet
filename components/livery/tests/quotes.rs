//! Quotation marks: the `quotes` property, and the parts of `content` that ask for them.

use livery::values::{Content, ContentItem, Quote, Quotes};

fn quotes(source: &str) -> Quotes {
    source.parse().unwrap()
}

fn nested(quotes: &Quotes, language: &str) -> String {
    let mut depth = 0;
    [
        Quote::Open,
        Quote::Open,
        Quote::Open,
        Quote::Close,
        Quote::Close,
        Quote::Close,
    ]
    .map(|quote| quote.step(&mut depth, quotes, || language))
    .concat()
}

#[test]
fn quotes_are_read_and_written() {
    for source in ["auto", "none", r#""<" ">""#, r#""\"" "'" "" "b""#] {
        assert_eq!(quotes(source).to_string(), source);
    }
    for source in [
        "",
        "'a'",
        "'a' 'b' 'c'",
        "auto none",
        "'a' 'b' none",
        "none 'a' 'b'",
        "a b",
    ] {
        assert!(source.parse::<Quotes>().is_err(), "{source}");
    }
}

#[test]
fn the_innermost_pair_serves_everything_deeper() {
    assert_eq!(nested(&quotes("'1' '2' '3' '4'"), ""), "133442");
    assert_eq!(nested(&quotes("none"), ""), "");
}

#[test]
fn marks_follow_the_language() {
    let auto = |language| nested(&Quotes::Auto, language).chars().collect::<Vec<_>>();
    let english = [
        '\u{201c}', '\u{2018}', '\u{2018}', '\u{2019}', '\u{2019}', '\u{201d}',
    ];
    for language in ["", "en", "en-GB", "zz", "zh", "zh-CN", "x-de"] {
        assert_eq!(auto(language), english, "{language}");
    }
    let japanese = [
        '\u{300c}', '\u{300e}', '\u{300e}', '\u{300f}', '\u{300f}', '\u{300d}',
    ];
    for language in ["ja", "JA-jp", "zh-TW", "zh-Hant", "zh-hant-hk"] {
        assert_eq!(auto(language), japanese, "{language}");
    }
    assert_eq!(auto("DE-LATN-DE")[0], '\u{201e}');
    assert_eq!(auto("fr")[1], '\u{ab}');
    assert_eq!(auto("fr-CH")[1], '\u{2039}');
}

#[test]
fn a_mark_that_nothing_opened_is_not_shown() {
    let pair = quotes("'<' '>'");
    let mut depth = 0;
    let mut step = |quote: Quote| quote.step(&mut depth, &pair, || "").to_owned();
    assert_eq!(step(Quote::Close), "");
    assert_eq!(step(Quote::NoClose), "");
    assert_eq!(step(Quote::NoOpen), "");
    assert_eq!(step(Quote::Close), ">");
    assert_eq!(step(Quote::Open), "<");
}

#[test]
fn content_takes_quotes_and_words_to_say_instead() {
    for source in [
        "open-quote",
        r#"no-open-quote "a" close-quote"#,
        r#"no-close-quote / "said""#,
        r#""a" "b" / attr(title) "c""#,
        r#"url("x") / counter(n)"#,
    ] {
        assert_eq!(source.parse::<Content>().unwrap().to_string(), source);
    }
    for source in [
        "open-quote none",
        "normal / 'a'",
        "/ 'a'",
        "'a' /",
        "'a' / open-quote",
        "'a' / url(x)",
        "'a' / 'b' / 'c'",
        "quote",
    ] {
        assert!(source.parse::<Content>().is_err(), "{source}");
    }
}

#[test]
fn what_is_said_differs_from_what_is_shown() {
    let spoken = |source: &str| {
        let content: Content = source.parse().unwrap();
        content.spoken(|name| (name == "title").then(|| "star".to_owned()))
    };
    assert_eq!(spoken("'*'"), None);
    assert_eq!(spoken("'*' / ''").as_deref(), Some(""));
    assert_eq!(spoken("'*' / 'a ' attr(title)").as_deref(), Some("a star"));
    assert_eq!(spoken("'*' / counter(n)"), None);
    let content: Content = "'*' / open".parse().unwrap_or(Content::None);
    assert!(content.shown().is_empty());
    let content: Content = "'*' open-quote / 'x'".parse().unwrap();
    assert!(matches!(
        content.shown(),
        [ContentItem::Text(_), ContentItem::Quote(Quote::Open)]
    ));
}
