use livery::{
    cascade::{CascadeLayer, Origin},
    media::Device,
    stylesheet::{CssRule, ImportRule, RuleMutationError, Stylesheet, leading_imports},
};

/// A sheet to a line, then its rules as Chrome shows them.
const SHEETS: &str = include_str!("fixtures/import_rules.txt");

fn sheet(source: &str) -> Stylesheet {
    Stylesheet::parse(source, Origin::Author)
}

fn described(import: &ImportRule) -> String {
    let media = import.media().to_string();
    let layer = import.layer().map(|layer| {
        layer
            .name()
            .map_or(String::new(), |name| format!(" {name}"))
    });
    let supports = import.supports_text();
    let parts: Vec<_> = [
        (!media.is_empty()).then(|| format!("media {media}")),
        layer.map(|name| format!("layer{name}")),
        supports.map(|text| format!("supports {text}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    format!("{import} <{}>", parts.join("; "))
}

fn texts(sheet: &Stylesheet) -> Vec<String> {
    let text = |rule: &CssRule| match rule {
        CssRule::Import(import) => described(import),
        rule => {
            let text = rule.cssom_rule().css_text();
            text.split_whitespace().collect::<Vec<_>>().join(" ")
        },
    };
    sheet.items().iter().map(text).collect()
}

#[test]
fn imports_are_read_like_in_a_browser() {
    let mut failures = Vec::new();
    for line in SHEETS.lines() {
        let (source, expected) = line.split_once('\t').expect("a sheet and its rules");
        let sheet = sheet(source);
        let found = texts(&sheet).join(" | ");
        if found != expected {
            failures.push(format!("{source}\n  {found}\n  {expected}"));
        }
        let numbers = sheet.imports().map(|(_, import)| import.number());
        assert!(numbers.eq((0..).map(Some).take(sheet.imports().count())));
        let imports: Vec<_> = sheet.imports().map(|(_, import)| import.clone()).collect();
        assert_eq!(leading_imports(source).0, imports, "{source}");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(
        sheet("@import \"a\nb.css\"; p {}")
            .imports()
            .next()
            .is_none()
    );
}

#[test]
fn a_sheet_is_read_up_to_its_first_other_rule() {
    let names = |source: &str| -> Vec<String> {
        let (imports, _) = leading_imports(source);
        imports
            .iter()
            .map(|import| import.url().to_owned())
            .collect()
    };
    assert_eq!(
        names("/* @import 'no'; */ @import/**/'a' /**/ layer/**/(b) /* c */; a{} @import 'c';"),
        ["a"]
    );
    assert_eq!(names("@page { margin: 0 } @import 'a';"), [""; 0]);
    assert_eq!(
        names("@import 'a'; @namespace svg 'b'; @import 'c';"),
        ["a"]
    );
    assert_eq!(names("@unknown a { @import 'a'; } @import 'b'"), ["b"]);
    assert_eq!(
        names(&format!("@import 'a'; {}", "a{".repeat(100_000))),
        ["a"]
    );
    for (source, is_late) in [
        ("@import 'a'; p {} @import 'b';", true),
        ("@import 'a'; @layer b; @import 'b';", true),
        ("@layer a; @foo {} @import 'a'", false),
        ("@import 'a'; p { @import 'b'; } /* @import 'c'; */", false),
        ("p {}", false),
        ("", false),
    ] {
        assert_eq!(leading_imports(source).1, is_late, "{source}");
    }
}

#[test]
fn an_import_declares_its_layer() {
    let sheet = sheet(
        "@layer c; @import 'a' layer(a.b) (min-width: 500px); @import 'b' layer; \
         @import 'c' layer(d) supports(color: 1); @layer e { p {} } @layer c { q {} }",
    );
    let wide = Device::screen(800.0, 600.0);
    let narrow = Device::screen(400.0, 600.0);
    let layers: Vec<_> = sheet
        .layers()
        .iter()
        .map(|layer| {
            let name = layer.name().map(ToString::to_string).unwrap_or_default();
            let holds = [&wide, &narrow].map(|device| layer.conditions().hold_for_names(device));
            (layer.item(), name, holds)
        })
        .collect();
    let expected = [
        (0, "c", [true, true]),
        (1, "a.b", [true, false]),
        (2, "", [true, true]),
        (4, "e", [true, true]),
        (5, "c", [true, true]),
    ];
    assert_eq!(
        layers,
        expected.map(|(item, name, holds)| (item, name.to_owned(), holds))
    );
    let places: Vec<_> = sheet.rules().iter().map(|rule| rule.layer()).collect();
    assert_eq!(places, [CascadeLayer::Layer(4), CascadeLayer::Layer(0)]);
}

#[test]
fn imports_are_inserted_where_they_may_stand() {
    let mut sheet = Stylesheet::default();
    let hierarchy = Err(RuleMutationError::Hierarchy);
    for (rule, index, expected) in [
        ("@import 'a';", 0, Ok("Ia")),
        ("p {}", 0, hierarchy.clone()),
        ("p {}", 1, Ok("Ia p")),
        ("@layer a;", 0, Ok("L Ia p")),
        ("@layer b {}", 0, hierarchy.clone()),
        ("@import 'b';", 0, hierarchy.clone()),
        ("@import 'c';", 3, hierarchy.clone()),
        ("@import 'd';", 4, Err(RuleMutationError::IndexSize)),
        ("@import 'e'", 2, Ok("L Ia Ie p")),
        ("@layer z;", 2, hierarchy.clone()),
        ("@layer z;", 4, Ok("L Ia Ie p L")),
        ("@import 'f';", 5, hierarchy.clone()),
        ("@media all {}", 1, hierarchy),
        ("@import 'g';", 1, Ok("L Ig Ia Ie p L")),
    ] {
        let before = shape(&sheet);
        match (sheet.insert_rule(rule, index), expected) {
            (Ok(place), Ok(expected)) => {
                assert_eq!((place, shape(&sheet).as_str()), (index, expected), "{rule}");
            },
            (found, expected) => {
                assert_eq!(found.err(), expected.err(), "{rule} at {index}");
                assert_eq!(shape(&sheet), before);
            },
        }
    }
    assert!(sheet.imports().all(|(_, import)| import.number().is_none()));
    assert!(matches!(
        sheet.insert_rule("@import a;", 0),
        Err(RuleMutationError::Syntax(_))
    ));
    sheet.delete_rule(1).expect("the import at 1");
    assert_eq!(shape(&sheet), "L Ia Ie p L");
}

fn shape(sheet: &Stylesheet) -> String {
    let word = |rule: &CssRule| match rule {
        CssRule::Import(import) => format!("I{}", import.url()),
        CssRule::LayerStatement(_) => "L".to_owned(),
        rule => rule
            .cssom_rule()
            .selector_text()
            .unwrap_or_default()
            .to_owned(),
    };
    sheet.items().iter().map(word).collect::<Vec<_>>().join(" ")
}

#[test]
fn deleted_imports_leave_the_numbers_of_the_others() {
    let mut sheet = sheet("@import 'a'; @import 'b'; @import 'c'; p {}");
    sheet.delete_rule(1).expect("the import of b");
    sheet
        .insert_rule("@import 'd';", 1)
        .expect("another import");
    let numbers: Vec<_> = sheet
        .imports()
        .map(|(item, import)| (item, import.url(), import.number()))
        .collect();
    assert_eq!(
        numbers,
        [(0, "a", Some(0)), (1, "d", None), (2, "c", Some(2))]
    );
}

#[test]
fn the_options_of_an_address_are_kept() {
    let import = |source: &str| {
        sheet(source)
            .imports()
            .next()
            .map(|(_, import)| import.clone())
    };
    let options = "url(\"a.css\" Referrer-Policy(Origin) integrity('sha384-a\"b') \
                   cross-origin(anonymous) )";
    let read = import(&format!("@import {options} print;")).expect("an import with options");
    let expected = "cross-origin(anonymous) integrity(\"sha384-a\\\"b\") referrer-policy(origin)";
    assert_eq!(read.request_options(), expected);
    assert_eq!(read.media().to_string(), "print");
    assert_eq!(
        read.to_string(),
        format!("@import url(\"a.css\" {expected}) print;")
    );
    for refused in [
        "url(\"a.css\" x)",
        "url(\"a.css\" x(y))",
        "url(\"a.css\" cross-origin(anonymous) cross-origin(anonymous))",
        "url(\"a.css\" cross-origin(everyone))",
        "url(\"a.css\" integrity(sha384-a))",
    ] {
        assert!(
            import(&format!("@import {refused};")).is_none(),
            "{refused}"
        );
    }
}
