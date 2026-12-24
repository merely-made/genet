use super::*;

const BASE: &str = "https://map.test/app/index.html";

fn base() -> Url {
    Url::parse(BASE).unwrap()
}

fn parse(text: &str) -> (Result<ImportMap, MapError>, Vec<String>) {
    let mut warnings = Vec::new();
    let map = ImportMap::parse(text, &base(), &mut Warnings(&mut warnings));
    (map, warnings)
}

fn map(text: &str) -> ImportMap {
    let (map, warnings) = parse(text);
    assert_eq!(warnings, Vec::<String>::new());
    map.unwrap()
}

fn resolve(map: &ImportMap, specifier: &str) -> String {
    resolve_from(map, specifier, BASE)
}

fn resolve_from(map: &ImportMap, specifier: &str, base: &str) -> String {
    let base = Url::parse(base).unwrap();
    let mut resolved = ResolvedSpecifiers::default();
    match map.resolve(specifier, &base, &mut resolved) {
        Ok(url) => url.into(),
        Err(reason) => {
            assert!(resolved.0.is_empty());
            assert!(reason.contains(specifier), "{reason}");
            "refused".to_owned()
        },
    }
}

#[test]
fn a_map_must_be_an_object_of_objects() {
    for text in ["", "{", "{ \"imports\": }", "{ 'imports': {} }", "{},"] {
        assert!(matches!(parse(text).0, Err(MapError::Syntax(_))), "{text}");
    }
    for text in [
        "null",
        "1",
        "[]",
        "\"text\"",
        "{ \"imports\": [] }",
        "{ \"imports\": null }",
        "{ \"scopes\": \"text\" }",
        "{ \"scopes\": { \"/a/\": [] } }",
        "{ \"integrity\": 1 }",
    ] {
        assert!(matches!(parse(text).0, Err(MapError::Type(_))), "{text}");
    }
    assert_eq!(map("{}"), ImportMap::default());
}

#[test]
fn unusable_entries_block_their_key_and_are_reported() {
    let (map, warnings) = parse(
        r#"{
            "imports": {
                "": "/empty.js",
                "bare": "bare",
                "number": 1,
                "folder/": "/folder",
                "lib/": "/lib/",
                "lib/old/": null,
                "fine": "./fine.js",
                "/fine.js": "https://other.test/fine.js"
            },
            "scopes": { "https://[broken/": { "a": "/a.js" } },
            "integrity": { "bare": "sha256-a", "/a.js": 1, "/b.js": "sha256-b" },
            "unknown": 1
        }"#,
    );
    let map = map.unwrap();
    assert_eq!(warnings.len(), 9, "{warnings:?}");
    assert_eq!(resolve(&map, "fine"), "https://map.test/app/fine.js");
    assert_eq!(resolve(&map, "lib/new.js"), "https://map.test/lib/new.js");
    assert_eq!(resolve(&map, "/fine.js"), "https://other.test/fine.js");
    assert_eq!(
        resolve(&map, "https://map.test/fine.js"),
        "https://other.test/fine.js"
    );
    for blocked in [
        "",
        "bare",
        "number",
        "folder/",
        "folder/a.js",
        "lib/old/a.js",
        "unknown",
    ] {
        assert_eq!(resolve(&map, blocked), "refused", "{blocked}");
    }
    assert_eq!(map.scopes, []);
    let integrity = |url| map.integrity(&Url::parse(url).unwrap()).to_owned();
    assert_eq!(integrity("https://map.test/b.js"), "sha256-b");
    assert_eq!(integrity("https://map.test/a.js"), "");
}

#[test]
fn the_most_specific_key_wins() {
    let map = map(r#"{
            "imports": {
                "a": "/a.js",
                "a/": "/folder/",
                "a/b/": "/deeper/",
                "a/b/c.js": "/exact.js",
                "/local/": "/mapped/",
                "data:text/": "/data/"
            }
        }"#);
    for (specifier, url) in [
        ("a", "https://map.test/a.js"),
        ("a/", "https://map.test/folder/"),
        ("a/x/y.js", "https://map.test/folder/x/y.js"),
        ("a/b/x.js", "https://map.test/deeper/x.js"),
        ("a/b/c.js", "https://map.test/exact.js"),
        ("/local/x.js", "https://map.test/mapped/x.js"),
        ("../local/x.js", "https://map.test/mapped/x.js"),
        ("/other/x.js", "https://map.test/other/x.js"),
        ("data:text/x", "data:text/x"),
        ("data:text/", "https://map.test/data/"),
        ("a/../../x.js", "refused"),
        ("a/https://elsewhere.test/x.js", "refused"),
        ("b", "refused"),
    ] {
        assert_eq!(resolve(&map, specifier), url, "{specifier}");
    }
}

#[test]
fn scopes_apply_to_their_base_and_fall_back() {
    let map = map(r#"{
            "imports": { "a": "/a.js", "b": "/b.js" },
            "scopes": {
                "/scope/": { "a": "/scoped-a.js" },
                "/scope/deep/": { "a": "/deep-a.js", "/x.js": "/deep-x.js" },
                "/scope/one.js": { "a": "/one-a.js" }
            }
        }"#);
    for (from, specifier, url) in [
        ("/scope/x.js", "a", "/scoped-a.js"),
        ("/scope/deep/x.js", "a", "/deep-a.js"),
        ("/scope/deep/x.js", "b", "/b.js"),
        ("/scope/deep/x.js", "/x.js", "/deep-x.js"),
        ("/scope/one.js", "a", "/one-a.js"),
        ("/scope/one.jsx", "a", "/scoped-a.js"),
        ("/scope", "a", "/a.js"),
    ] {
        let from = format!("https://map.test{from}");
        assert_eq!(
            resolve_from(&map, specifier, &from),
            format!("https://map.test{url}"),
            "{specifier} from {from}"
        );
    }
    assert_eq!(resolve_from(&map, "./x.js", "data:text/plain,"), "refused");
}

#[test]
fn keys_are_ordered_by_code_units() {
    let map = map(r#"{ "imports": { "\uFFFD": "/a.js", "\uD83D\uDE00": "/b.js", "z": "/c.js" } }"#);
    let keys: Vec<_> = map.imports.0.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(keys, ["\u{fffd}", "\u{1f600}", "z"]);
}

#[test]
fn a_later_map_adds_rules_without_changing_resolved_ones() {
    let mut first = map(r#"{
            "imports": { "a": "/a-1.js", "shared": "/shared-1.js" },
            "scopes": { "/scope/": { "a": "/scoped-1.js" } },
            "integrity": { "/a-1.js": "sha256-1" }
        }"#);
    let mut resolved = ResolvedSpecifiers::default();
    for (specifier, from) in [
        ("shared", BASE),
        ("https://map.test/app/lib/x.js", BASE),
        ("lib/inner.js", "https://map.test/scope/x.js"),
    ] {
        let from = Url::parse(from).unwrap();
        let _ = first.resolve(specifier, &from, &mut resolved);
    }
    resolved.0.insert(ResolvedSpecifier {
        base: "https://map.test/scope/x.js".to_owned(),
        specifier: "lib/inner.js".to_owned(),
        takes_prefixes: true,
    });
    let second = map(r#"{
            "imports": {
                "a": "/a-2.js",
                "b": "/b-2.js",
                "shared": "/shared-2.js",
                "shared/deep": "/deep-2.js",
                "./lib/x.js": "/x-2.js",
                "./lib/": "/lib-2/"
            },
            "scopes": {
                "/scope/": { "a": "/scoped-2.js", "b": "/b-scoped.js", "lib/": "/lib-2/" },
                "/other/": { "lib/": "/lib-other/" }
            },
            "integrity": { "/a-1.js": "sha256-2", "/b-2.js": "sha256-2" }
        }"#);
    let mut warnings = Vec::new();
    first.merge(second, &resolved, &mut Warnings(&mut warnings));
    assert_eq!(warnings.len(), 6, "{warnings:?}");
    for (from, specifier, url) in [
        ("/", "a", "/a-1.js"),
        ("/", "b", "/b-2.js"),
        ("/", "shared", "/shared-1.js"),
        ("/", "shared/deep", "/deep-2.js"),
        ("/", "/app/lib/x.js", "/app/lib/x.js"),
        ("/scope/", "a", "/scoped-1.js"),
        ("/scope/", "b", "/b-scoped.js"),
        ("/other/", "lib/x.js", "/lib-other/x.js"),
    ] {
        let from = format!("https://map.test{from}");
        assert_eq!(
            resolve_from(&first, specifier, &from),
            format!("https://map.test{url}"),
            "{specifier} from {from}"
        );
    }
    let from = "https://map.test/scope/x.js";
    assert_eq!(resolve_from(&first, "lib/x.js", from), "refused");
    assert_eq!(first.integrity["https://map.test/a-1.js"], "sha256-1");
    assert_eq!(first.integrity["https://map.test/b-2.js"], "sha256-2");
}
