use livery::cascade::Origin;
use livery::stylesheet::{RuleEdit, RuleMutationError, Stylesheet};

fn fields(line: &str) -> Vec<String> {
    line.split('\t')
        .map(|field| {
            let mut text = String::new();
            let mut letters = field.chars();
            while let Some(letter) = letters.next() {
                text.push(match (letter, letter == '\\') {
                    (_, true) => match letters.next() {
                        Some('n') => '\n',
                        Some('t') => '\t',
                        other => other.unwrap(),
                    },
                    (letter, false) => letter,
                });
            }
            text
        })
        .collect()
}

fn sheet(text: &str) -> Stylesheet {
    Stylesheet::parse(text, Origin::Author)
}

fn texts(sheet: &Stylesheet) -> Vec<String> {
    let rules = sheet.items().iter();
    rules.map(|rule| rule.cssom_rule().css_text()).collect()
}

fn text(sheet: &Stylesheet) -> String {
    texts(sheet).into_iter().next().unwrap_or_default()
}

fn report(wrong: &[String]) {
    assert!(
        wrong.is_empty(),
        "{} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn keyframes_change_as_in_chromium() {
    const FROM: &str = "@keyframes a { from { top: 0 } }";
    const SEVERAL: &str = "@keyframes a { from { top: 0 } 50%, 25% { top: 5px } to { top: 1px } \
                           50%, 25% { left: 5px } 100% { left: 3px } }";
    let mut wrong = Vec::new();
    for line in include_str!("fixtures/keyframes.txt").lines() {
        let fields = fields(line);
        let [action, given, expected] = fields.as_slice() else {
            panic!("{line}");
        };
        let edited = |path: &[usize], edit| {
            let mut sheet = sheet(FROM);
            (sheet.edit_rule(path, edit), text(&sheet))
        };
        let answer = match action.as_str() {
            "rule" => text(&sheet(given)),
            "find" => {
                let sheet = sheet(SEVERAL);
                let rule = sheet.items()[0].cssom_rule();
                rule.find_keyframe(given)
                    .map(|place| rule.child(place).unwrap().css_text())
                    .unwrap_or_default()
            },
            "delete" => {
                let mut sheet = sheet(SEVERAL);
                if let Some(place) = sheet.items()[0].cssom_rule().find_keyframe(given) {
                    sheet.delete_rule_in(&[0], place).unwrap();
                }
                text(&sheet)
            },
            "append" => edited(&[0], RuleEdit::AppendKeyframe(given)).1,
            "name" => edited(&[0], RuleEdit::Name(given)).1,
            "style" => edited(&[0, 0], RuleEdit::Declarations(given)).1,
            "key" => match edited(&[0, 0], RuleEdit::Key(given)) {
                (true, text) => text,
                (false, _) => "SyntaxError".to_owned(),
            },
            _ => panic!("{line}"),
        };
        if answer != *expected {
            wrong.push(format!("{action} {given:?}\n  {answer:?}\n  {expected:?}"));
        }
    }
    report(&wrong);
}

#[test]
fn counter_styles_change_as_in_chromium() {
    let mut wrong = Vec::new();
    for line in include_str!("fixtures/counter_style_rules.txt").lines() {
        let fields = fields(line);
        let (answer, expected) = match fields.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            ["rule", rule, expected] => (text(&sheet(rule)), expected.to_owned()),
            ["set", rule, name, value, expected] => {
                let mut sheet = sheet(rule);
                let edit = match name {
                    "name" => RuleEdit::Name(value),
                    name => RuleEdit::CounterDescriptor { name, value },
                };
                let before = text(&sheet);
                let changed = sheet.edit_rule(&[0], edit);
                assert!(changed || text(&sheet) == before, "{line}");
                (text(&sheet), expected.to_owned())
            },
            _ => panic!("{line}"),
        };
        if answer != expected {
            wrong.push(format!("{line}\n  {answer:?}\n  {expected:?}"));
        }
    }
    report(&wrong);
}

#[test]
fn frames_have_their_offsets_and_descriptors_their_texts() {
    let sheet = sheet(
        "@keyframes a { 75%, to { top: 3px } 10% { top: 1px } 75% { top: 2px } }
         @counter-style b { system: cyclic; symbols: x; prefix: '(' }",
    );
    let steps: Vec<_> = sheet.keyframes()[0]
        .rule()
        .steps()
        .into_iter()
        .map(|(offset, frame)| (offset, frame.declaration_text()))
        .collect();
    assert_eq!(
        steps,
        [
            (0.1, "top: 1px"),
            (0.75, "top: 3px"),
            (0.75, "top: 2px"),
            (1.0, "top: 3px"),
        ]
    );
    let rule = sheet.items()[0].cssom_rule();
    assert_eq!(rule.child_count(), 3);
    assert_eq!(
        rule.at(&[0]).unwrap().key_text().as_deref(),
        Some("75%, 100%")
    );
    assert!(rule.at(&[3]).is_none() && rule.at(&[0, 0]).is_none());
    let rule = sheet.items()[1].cssom_rule();
    assert_eq!(rule.name().as_deref(), Some("b"));
    assert_eq!(rule.counter_descriptor("prefix"), Some("\"(\""));
    assert_eq!(rule.counter_descriptor("suffix"), None);
}

/// Where the rule stood, what it says afterwards, an edit and what that makes of it.
#[test]
fn a_rule_taken_out_stays_what_it_was() {
    let text = "p { color: red; & b { top: 1px; i { left: 2px } } }
        @media print { @layer a { q { color: blue } } u { color: green } }
        @keyframes k { from { top: 0px } to { top: 9px } }
        @supports (color: red) { @container n (width > 1px) { s { top: 3px } } }
        @font-face { font-family: f; src: url(a) }";
    for (group, index, taken, edit, edited) in [
        (
            &[0][..],
            0,
            "& b {\n  top: 1px;\n  & i { left: 2px; }\n}",
            RuleEdit::Selector("> u"),
            "& > u {\n  top: 1px;\n  & i { left: 2px; }\n}",
        ),
        (
            &[0, 0],
            0,
            "& i { left: 2px; }",
            RuleEdit::Declarations("left: 5px"),
            "& i { left: 5px; }",
        ),
        (
            &[1, 0],
            0,
            "q { color: blue; }",
            RuleEdit::Selector("a, b"),
            "a, b { color: blue; }",
        ),
        (
            &[2],
            1,
            "100% { top: 9px; }",
            RuleEdit::Key("50%, from"),
            "50%, 0% { top: 9px; }",
        ),
        (
            &[3],
            0,
            "@container n (width > 1px) {\n  s { top: 3px; }\n}",
            RuleEdit::Name("m"),
            "@container n (width > 1px) {\n  s { top: 3px; }\n}",
        ),
        (
            &[],
            1,
            "@media print {\n  @layer a {\n  q { color: blue; }\n}\n  u { color: green; }\n}",
            RuleEdit::Media("screen"),
            "@media screen {\n  @layer a {\n  q { color: blue; }\n}\n  u { color: green; }\n}",
        ),
    ] {
        let mut left = sheet(text);
        let mut other = left.clone();
        let mut alone = left.take_rule_in(group, index).unwrap();
        let place = vec![0; group.len() + 1];
        let text = |sheet: &Stylesheet| {
            let rule = sheet.items()[0].cssom_rule().at(&place[1..]);
            rule.map(|rule| rule.css_text())
        };
        assert_eq!(text(&alone).as_deref(), Some(taken));
        assert_eq!(alone.items().len(), 1);
        alone.edit_rule(&place, edit);
        assert_eq!(text(&alone).as_deref(), Some(edited));

        other.delete_rule_in(group, index).unwrap();
        assert_eq!(texts(&left), texts(&other));
        assert_eq!(left.rules().len(), other.rules().len());
        assert_eq!(
            left.take_rule_in(group, 9).unwrap_err(),
            RuleMutationError::IndexSize
        );
    }
}
