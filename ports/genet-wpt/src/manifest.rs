use std::path::Path;

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestKind {
    Testharness,
    Reftest,
    PrintReftest,
    Crashtest,
    Manual,
    Visual,
    Wdspec,
    Aamtest,
    Test262,
    ConformanceChecker,
}

impl TestKind {
    const BUCKETS: [(Self, &'static str); 10] = [
        (Self::Testharness, "testharness"),
        (Self::Reftest, "reftest"),
        (Self::PrintReftest, "print-reftest"),
        (Self::Crashtest, "crashtest"),
        (Self::Visual, "visual"),
        (Self::Wdspec, "wdspec"),
        (Self::Manual, "manual"),
        (Self::Aamtest, "aamtest"),
        (Self::Test262, "test262"),
        (Self::ConformanceChecker, "conformancechecker"),
    ];

    fn is_reftest(self) -> bool {
        matches!(self, TestKind::Reftest | TestKind::PrintReftest)
    }

    pub fn label(self) -> &'static str {
        match self {
            TestKind::Testharness => "testharness",
            TestKind::Reftest => "reftest",
            TestKind::PrintReftest => "print-ref",
            TestKind::Crashtest => "crashtest",
            TestKind::Manual => "manual",
            TestKind::Visual => "visual",
            TestKind::Wdspec => "wdspec",
            TestKind::Aamtest => "aamtest",
            TestKind::Test262 => "test262",
            TestKind::ConformanceChecker => "conformancechecker",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefMatch {
    Equal,
    NotEqual,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    pub url: String,
    pub relation: RefMatch,
    pub fuzzy: Option<super::FuzzyRange>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ManifestTest {
    pub source_path: String,
    pub url: String,
    pub kind: TestKind,
    pub refs: Vec<Reference>,
    pub long_timeout: bool,
}

impl ManifestTest {
    pub fn is_unhostable_variant(&self) -> bool {
        [".sharedworker", ".serviceworker", ".shadowrealm-"]
            .iter()
            .any(|part| self.url.contains(part))
    }

    pub fn is_dedicated_worker(&self) -> bool {
        !self.is_unhostable_variant()
            && [".worker.", ".worker?", ".worker-module."]
                .iter()
                .any(|part| self.url.contains(part))
    }
}

pub struct Manifest {
    items: Value,
    url_base: String,
}

impl Manifest {
    pub fn load(path: &Path) -> std::io::Result<Manifest> {
        let file = std::fs::File::open(path)?;
        let root: Value = serde_json::from_reader(std::io::BufReader::new(file))
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        Manifest::from_value(root)
    }

    fn from_value(root: Value) -> std::io::Result<Manifest> {
        let version = root.get("version").and_then(Value::as_u64).ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "manifest has no numeric version",
            )
        })?;
        if !matches!(version, 8 | 9) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("unsupported WPT manifest version {version}; expected 8 or 9"),
            ));
        }
        let url_base = root
            .get("url_base")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "manifest has no string url_base",
                )
            })?
            .to_string();
        let items = root
            .get("items")
            .cloned()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "no items"))?;
        if !items.is_object() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "manifest items is not an object",
            ));
        }
        let manifest = Manifest { items, url_base };
        manifest.validate()?;
        Ok(manifest)
    }

    fn validate(&self) -> std::io::Result<()> {
        for (kind, key) in TestKind::BUCKETS {
            if let Some(tree) = self.items.get(key) {
                self.validate_node(tree, kind, &mut String::new())?;
            }
        }
        Ok(())
    }

    fn validate_node(
        &self,
        node: &Value,
        kind: TestKind,
        prefix: &mut String,
    ) -> std::io::Result<()> {
        match node {
            Value::Object(map) => {
                for (component, child) in map {
                    let restore = prefix.len();
                    if !prefix.is_empty() {
                        prefix.push('/');
                    }
                    prefix.push_str(component);
                    self.validate_node(child, kind, prefix)?;
                    prefix.truncate(restore);
                }
                Ok(())
            },
            Value::Array(leaf) => {
                if leaf.is_empty() || !matches!(leaf.first(), Some(Value::String(_) | Value::Null))
                {
                    return Err(invalid_manifest(
                        kind,
                        prefix,
                        "leaf lacks a string or null source hash",
                    ));
                }
                if leaf.len() == 1 {
                    return Err(invalid_manifest(kind, prefix, "leaf has no test variants"));
                }
                for (index, variant) in leaf.iter().enumerate().skip(1) {
                    let Some(fields) = variant.as_array() else {
                        return Err(invalid_manifest(
                            kind,
                            prefix,
                            &format!("variant {index} is not an array"),
                        ));
                    };
                    let expected_fields = if kind.is_reftest() { 3 } else { 2 };
                    if fields.len() != expected_fields {
                        return Err(invalid_manifest(
                            kind,
                            prefix,
                            &format!(
                                "variant {index} has {} fields, expected {expected_fields}",
                                fields.len()
                            ),
                        ));
                    }
                    if !matches!(fields.first(), Some(Value::String(_) | Value::Null)) {
                        return Err(invalid_manifest(
                            kind,
                            prefix,
                            &format!("variant {index} lacks a string or null URL"),
                        ));
                    }
                    if kind.is_reftest() {
                        let Some(refs) = fields.get(1).and_then(Value::as_array) else {
                            return Err(invalid_manifest(
                                kind,
                                prefix,
                                &format!("variant {index} lacks a reference list"),
                            ));
                        };
                        for reference in refs {
                            let Some(pair) = reference.as_array() else {
                                return Err(invalid_manifest(
                                    kind,
                                    prefix,
                                    &format!("variant {index} has a malformed reference"),
                                ));
                            };
                            if pair.len() != 2
                                || pair.first().and_then(Value::as_str).is_none()
                                || !matches!(pair.get(1).and_then(Value::as_str), Some("==" | "!="))
                            {
                                return Err(invalid_manifest(
                                    kind,
                                    prefix,
                                    &format!("variant {index} has a malformed reference"),
                                ));
                            }
                        }
                    }
                    if fields.last().and_then(Value::as_object).is_none() {
                        return Err(invalid_manifest(
                            kind,
                            prefix,
                            &format!("variant {index} lacks an extras object"),
                        ));
                    }
                    if self.parse_variant(variant, kind, prefix).is_none() {
                        return Err(invalid_manifest(
                            kind,
                            prefix,
                            &format!("variant {index} has an unsupported shape"),
                        ));
                    }
                }
                Ok(())
            },
            _ => Err(invalid_manifest(
                kind,
                prefix,
                "tree node is neither a directory object nor a test leaf",
            )),
        }
    }

    pub fn tests(&self) -> Vec<ManifestTest> {
        let mut out = Vec::new();
        for (kind, key) in TestKind::BUCKETS {
            if let Some(tree) = self.items.get(key) {
                self.walk(tree, kind, &mut String::new(), &mut out);
            }
        }
        out
    }

    pub fn tests_under(&self, subset: &str) -> Vec<ManifestTest> {
        let subset = subset.trim_matches('/');
        if subset.is_empty() {
            return self.tests();
        }
        let (path_query, fragment) = subset.split_once('#').unwrap_or((subset, ""));
        let (path, query) = path_query.split_once('?').unwrap_or((path_query, ""));
        let prefixed = format!("{}{path}", self.url_base.trim_start_matches('/'));
        let in_scope = |candidate: &str| {
            let candidate = candidate.trim_start_matches('/');
            candidate
                .strip_prefix(&prefixed)
                .or_else(|| candidate.strip_prefix(path))
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        self.tests()
            .into_iter()
            .filter(|t| {
                let (path_query, test_fragment) = t.url.split_once('#').unwrap_or((&t.url, ""));
                let (test_path, test_query) =
                    path_query.split_once('?').unwrap_or((path_query, ""));
                (in_scope(test_path) || in_scope(&t.source_path))
                    && (query.is_empty() || query == test_query)
                    && (fragment.is_empty() || fragment == test_fragment)
            })
            .collect()
    }

    fn walk(&self, node: &Value, kind: TestKind, prefix: &mut String, out: &mut Vec<ManifestTest>) {
        match node {
            Value::Object(map) => {
                for (component, child) in map {
                    let restore = prefix.len();
                    if !prefix.is_empty() {
                        prefix.push('/');
                    }
                    prefix.push_str(component);
                    self.walk(child, kind, prefix, out);
                    prefix.truncate(restore);
                }
            },
            Value::Array(leaf) => {
                for variant in leaf.iter().skip(1) {
                    if let Some(test) = self.parse_variant(variant, kind, prefix) {
                        out.push(test);
                    }
                }
            },
            _ => {},
        }
    }

    fn parse_variant(&self, variant: &Value, kind: TestKind, prefix: &str) -> Option<ManifestTest> {
        let arr = variant.as_array()?;
        let url = match arr.first() {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Null) | None => format!("{}{}", self.url_base, prefix),
            _ => return None,
        };
        let (refs, extras) = if kind.is_reftest() {
            (parse_refs(arr.get(1)), arr.get(2))
        } else {
            (Vec::new(), arr.get(1))
        };
        let long_timeout = extras
            .and_then(|e| e.get("timeout"))
            .and_then(Value::as_str)
            == Some("long");
        let fuzzy = extras.and_then(|extras| extras.get("fuzzy"));
        let refs = refs
            .into_iter()
            .map(|reference| {
                let ranges = fuzzy.and_then(|value| parse_fuzzy(value, &url, Some(&reference)));
                Reference {
                    url: reference.0,
                    relation: reference.1,
                    fuzzy: super::manifest_fuzzy_range(ranges),
                }
            })
            .collect();
        Some(ManifestTest {
            source_path: prefix.to_string(),
            url,
            kind,
            refs,
            long_timeout,
        })
    }
}

fn invalid_manifest(kind: TestKind, path: &str, detail: &str) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        format!(
            "malformed {} manifest entry `{}`: {detail}",
            kind.label(),
            if path.is_empty() { "<root>" } else { path }
        ),
    )
}

fn parse_refs(value: Option<&Value>) -> Vec<(String, RefMatch)> {
    let Some(Value::Array(list)) = value else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|pair| {
            let p = pair.as_array()?;
            let url = p.first()?.as_str()?.to_string();
            let cmp = match p.get(1).and_then(Value::as_str) {
                Some("!=") => RefMatch::NotEqual,
                _ => RefMatch::Equal,
            };
            Some((url, cmp))
        })
        .collect()
}

fn parse_fuzzy(
    value: &Value,
    test_url: &str,
    reference: Option<&(String, RefMatch)>,
) -> Option<((u32, u32), (u32, u32))> {
    fn range_pair(v: &Value) -> Option<((u32, u32), (u32, u32))> {
        let a = v.as_array()?;
        let diff = a.first()?.as_array()?;
        let total = a.get(1)?.as_array()?;
        let n = |x: Option<&Value>| x.and_then(Value::as_u64).map(|v| v as u32);
        Some((
            (n(diff.first())?, n(diff.get(1))?),
            (n(total.first())?, n(total.get(1))?),
        ))
    }
    let list = value.as_array()?;
    let mut unkeyed = None;
    let mut reference_only = None;
    let mut exact = None;
    for entry in list {
        if let Some(range) = range_pair(entry) {
            unkeyed.get_or_insert(range);
            continue;
        }
        let keyed = entry.as_array()?;
        let key = keyed.first()?;
        let range = range_pair(keyed.get(1)?)?;
        match key {
            Value::String(ref_url)
                if reference.is_some_and(|(selected, _)| same_url(ref_url, selected)) =>
            {
                reference_only.get_or_insert(range);
            },
            Value::Array(parts) if parts.len() == 3 => {
                let keyed_test = parts.first()?.as_str()?;
                let keyed_ref = parts.get(1)?.as_str()?;
                let keyed_relation = parts.get(2)?.as_str()?;
                if same_url(keyed_test, test_url)
                    && reference.is_some_and(|(selected_ref, selected_relation)| {
                        same_url(keyed_ref, selected_ref)
                            && keyed_relation
                                == match selected_relation {
                                    RefMatch::Equal => "==",
                                    RefMatch::NotEqual => "!=",
                                }
                    })
                {
                    exact.get_or_insert(range);
                }
            },
            Value::Null => {
                unkeyed.get_or_insert(range);
            },
            _ => {},
        }
    }
    exact.or(reference_only).or(unkeyed)
}

fn same_url(a: &str, b: &str) -> bool {
    a.trim_start_matches('/') == b.trim_start_matches('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_and_generated_url_select_the_authored_variants() {
        let manifest = Manifest {
            url_base: "/".into(),
            items: serde_json::json!({"testharness": {"sample.window.js": ["sha",
                ["sample.window.html?1-1", {}], ["sample.window.html?2-2#ref", {}]
            ]}}),
        };
        assert_eq!(manifest.tests_under("sample.window.html").len(), 2);
        for selector in ["sample.window.js?1-1", "sample.window.html?1-1"] {
            let tests = manifest.tests_under(selector);
            assert_eq!(tests.len(), 1);
            assert_eq!(tests[0].url, "sample.window.html?1-1");
        }
        assert_eq!(manifest.tests_under("sample.window.js#ref").len(), 1);
        assert!(manifest.tests_under("sample.window.js?1-1#ref").is_empty());
    }

    fn fixture() -> Manifest {
        let json = serde_json::json!({
            "version": 9,
            "url_base": "/",
            "items": {
                "testharness": {
                    "FileAPI": {
                        "Blob": {
                            "size.html": ["hash", [serde_json::Value::Null, {}]],
                            "x.any.js": [
                                "hash",
                                ["/FileAPI/Blob/x.any.html", { "timeout": "long" }],
                                ["/FileAPI/Blob/x.any.worker.html", {}],
                                ["/FileAPI/Blob/x.any.worker-module.html", {}],
                                ["/FileAPI/Blob/x.any.sharedworker-module.html", {}]
                            ],
                            "y.any.js": [
                                "hash",
                                ["FileAPI/Blob/y.any.html", {}]
                            ]
                        }
                    }
                },
                "reftest": {
                    "css": {
                        "ref.html": [
                            "hash",
                            ["/css/ref.html", [["/css/ref-ref.html", "=="]], { "fuzzy": [[[0, 2], [0, 40]]] }]
                        ]
                    }
                }
            }
        });
        Manifest::from_value(json).expect("fixture parses")
    }

    #[test]
    fn enumerates_testharness_variants_and_paths() {
        let tests = fixture().tests();
        let size = tests
            .iter()
            .find(|t| t.url == "/FileAPI/Blob/size.html")
            .expect("size.html");
        assert_eq!(size.kind, TestKind::Testharness);
        assert!(!size.long_timeout);
        assert!(
            tests
                .iter()
                .any(|t| t.url == "/FileAPI/Blob/x.any.html" && t.long_timeout)
        );
        for (variant, is_dedicated) in [
            ("worker", true),
            ("worker-module", true),
            ("sharedworker-module", false),
        ] {
            let url = format!("/FileAPI/Blob/x.any.{variant}.html");
            let worker = tests.iter().find(|t| t.url == url).expect("worker variant");
            assert_eq!(worker.is_dedicated_worker(), is_dedicated, "{url}");
            assert_eq!(worker.is_unhostable_variant(), !is_dedicated, "{url}");
        }
        assert!(
            fixture()
                .tests_under("FileAPI/Blob")
                .iter()
                .any(|t| t.url == "FileAPI/Blob/y.any.html")
        );
        assert!(
            fixture()
                .tests_under("FileAPI/Blob/x.any.js")
                .iter()
                .any(|t| t.url == "/FileAPI/Blob/x.any.html")
        );
    }

    #[test]
    fn parses_reftest_refs_and_fuzzy() {
        let tests = fixture().tests();
        let r = tests
            .iter()
            .find(|t| t.url == "/css/ref.html")
            .expect("reftest");
        assert_eq!(r.kind, TestKind::Reftest);
        assert_eq!(
            r.refs,
            vec![Reference {
                url: "/css/ref-ref.html".into(),
                relation: RefMatch::Equal,
                fuzzy: Some(((0, 2), (0, 40))),
            }]
        );
    }

    #[test]
    fn selects_exact_fuzzy_metadata_for_the_chosen_reference() {
        let value = serde_json::json!([
            [[0, 1], [0, 2]],
            ["/css/ref.html", [[1, 2], [3, 4]]],
            [
                ["/css/test.html", "/css/ref.html", "=="],
                [[2, 3], [10, 15]]
            ],
            [
                ["/css/test.html", "/css/other.html", "=="],
                [[9, 9], [9, 9]]
            ]
        ]);
        assert_eq!(
            parse_fuzzy(
                &value,
                "/css/test.html",
                Some(&("/css/ref.html".to_string(), RefMatch::Equal))
            ),
            Some(((2, 3), (10, 15)))
        );
    }

    #[test]
    fn rejects_unknown_manifest_versions() {
        let error = Manifest::from_value(serde_json::json!({
            "version": 10,
            "url_base": "/",
            "items": {}
        }))
        .err()
        .expect("an unknown shape cannot define the denominator");
        assert!(
            error
                .to_string()
                .contains("unsupported WPT manifest version")
        );
    }

    #[test]
    fn rejects_malformed_variants_in_supported_buckets() {
        let error = Manifest::from_value(serde_json::json!({
            "version": 9,
            "url_base": "/",
            "items": {
                "testharness": {
                    "css": {
                        "broken.html": ["hash", 42]
                    }
                }
            }
        }))
        .err()
        .expect("a silently dropped variant would shrink the denominator");
        assert!(error.to_string().contains("variant 1"));
    }

    #[test]
    #[ignore = "loads the real ~39MB MANIFEST.json"]
    fn real_manifest_enumerates_sanely() {
        let path = genet_web_tests::suite_root()
            .unwrap_or_else(|error| panic!("{error}"))
            .join("meta/MANIFEST.json");
        let m = Manifest::load(&path).expect("load real manifest");
        let tests = m.tests();
        assert!(
            tests.len() > 10_000,
            "expected a large corpus, got {}",
            tests.len()
        );
        assert!(
            tests.iter().any(|t| t.kind == TestKind::Testharness),
            "has testharness tests",
        );
        assert!(
            tests
                .iter()
                .any(|t| t.kind == TestKind::Reftest && !t.refs.is_empty()),
            "reftests carry refs"
        );
    }
}
