use livery::{
    cascade::Origin,
    stylesheet::{RuleEdit, RuleMutationError, Stylesheet},
};

fn flat(source: &str) -> Vec<(String, String)> {
    Stylesheet::parse(source, Origin::Author)
        .rules()
        .iter()
        .map(|rule| {
            (
                rule.selector_text().to_owned(),
                rule.declaration_text().trim().to_owned(),
            )
        })
        .collect()
}

fn texts(rules: &[(String, String)]) -> Vec<(&str, &str)> {
    rules
        .iter()
        .map(|(selector, declarations)| (selector.as_str(), declarations.as_str()))
        .collect()
}

#[test]
fn nested_rules_follow_their_parent_in_source_order() {
    let rules = flat(
        ".a { color: red; & .b { color: blue; } top: 1px; \
         @media screen { left: 2px; > .c { color: green; } } }",
    );
    let selectors = texts(&rules).iter().map(|rule| rule.0).collect::<Vec<_>>();
    assert_eq!(selectors.first(), Some(&".a"));
    assert!(selectors.contains(&"& .b"), "{selectors:?}");
    assert!(selectors.contains(&"& > .c"), "{selectors:?}");
    assert_eq!(rules.len(), 5, "{rules:?}");
}

#[test]
fn declarations_that_end_in_a_function_survive_a_following_rule() {
    for declaration in [
        "transform: rotate(1deg) skewX(45deg)",
        "color: var(--ink)",
        "width: calc(1px + 2px)",
        "background-image: linear-gradient(red, blue)",
    ] {
        for source in [
            format!(".a {{ {declaration} }}"),
            format!(".a {{ {declaration}; }}"),
            format!(".a {{ {declaration}; & b {{ {declaration}; }} }}"),
        ] {
            for (_, text) in flat(&source) {
                assert_eq!(text.trim_end_matches(';').trim(), declaration, "{source}");
            }
        }
    }
}

#[test]
fn an_invalid_nested_rule_leaves_its_neighbours_alone() {
    let rules = flat(".a { color: red; !bad { top: 0; } .b { color: blue; } left: 0; } .c { top: 1px; }");
    let selectors = texts(&rules).iter().map(|rule| rule.0).collect::<Vec<_>>();
    assert!(!selectors.iter().any(|selector| selector.contains("bad")));
    assert!(selectors.contains(&"& .b"), "{selectors:?}");
    assert!(selectors.contains(&".c"), "{selectors:?}");
}

#[test]
fn nested_mutation_reports_the_standard_errors() {
    let mut sheet = Stylesheet::parse(".a { & b { color: red; } }", Origin::Author);
    let generation = sheet.generation();
    assert!(matches!(
        sheet.insert_rule_in(&[0], "@import 'a.css';", 0),
        Err(RuleMutationError::Hierarchy)
    ));
    assert!(matches!(
        sheet.insert_rule_in(&[0], "& i { color: red; }", 5),
        Err(RuleMutationError::IndexSize)
    ));
    assert_eq!(sheet.generation(), generation);
    assert_eq!(sheet.insert_rule_in(&[0], "& i { color: red; }", 1), Ok(1));
    assert!(sheet.edit_rule(&[0, 1], RuleEdit::Selector("& u")));
    assert_eq!(sheet.rules().len(), 3);
    assert_eq!(sheet.delete_rule_in(&[0], 0), Ok(()));
    assert!(sheet.rules().iter().any(|rule| rule.selector_text() == "& u"));
}

#[test]
fn a_stray_semicolon_in_a_top_level_group_drops_the_next_rule() {
    for group in ["@media all", "@container (width > 1px)"] {
        let sheet = Stylesheet::parse(
            &format!("{group} {{ a {{ color: red }}; b {{ color: blue }} c {{ color: green }} }}"),
            Origin::Author,
        );
        assert_eq!(sheet.rules().len(), 2, "{group}");
    }
}

#[test]
fn nested_rules_need_no_whitespace_between_them() {
    let rules = flat(".test{span{color:red}span{color:green}}\n\n/* text, here */\n");
    assert_eq!(
        texts(&rules)[1..],
        [("& span", "color:red"), ("& span", "color:green")]
    );
}
