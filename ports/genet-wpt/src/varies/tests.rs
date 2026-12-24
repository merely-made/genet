use serde_json::json;

use super::*;

fn test(name: &str) -> TestCase {
    TestCase::single(PathBuf::from(name), name.to_string())
}

fn ran(name: &str, status: &'static str) -> ActualRecord {
    ActualRecord::new(&test(name), status)
}

fn expected(value: Value) -> Result<Expected, String> {
    Expected::read("a.html", &value, |outcome| {
        Ok(ExpectedRecord {
            status: outcome.as_str().ok_or("a status")?.to_string(),
            reason: None,
            subtests: None,
            subtest_results: None,
        })
    })
}

fn record(entries: &[(&str, Value)]) -> Expectations {
    let read = |(name, value): &(&str, Value)| (name.to_string(), expected(value.clone()).unwrap());
    Expectations {
        renderer: None,
        policy: ExpectationPolicy::Exact,
        suite: None,
        tests: entries.iter().map(read).collect(),
    }
}

fn status(actual: &ActualRecord) -> Value {
    actual.status.into()
}

#[test]
fn a_varying_record_takes_any_of_its_outcomes() {
    let varies = expected(json!({"varies": ["pass", "fail"]})).unwrap();
    assert!(varies.matches(&ran("a.html", "pass")));
    assert!(varies.matches(&ran("a.html", "fail")));
    assert!(!varies.matches(&ran("a.html", "error")));
    assert_eq!(
        varies.mismatch(&ran("a.html", "error")),
        "expected pass or fail, got error"
    );
    for wrong in [json!({"varies": ["pass"]}), json!({"varies": "pass"})] {
        assert!(
            expected(wrong)
                .unwrap_err()
                .contains("two outcomes or more")
        );
    }
}

#[test]
fn only_surprises_run_again() {
    let recorded = record(&[
        ("a.html", json!("pass")),
        ("b.html", json!("pass")),
        ("c.html", json!({"varies": ["fail", "pass"]})),
    ]);
    let actuals = [
        ran("a.html", "pass"),
        ran("b.html", "fail"),
        ran("c.html", "pass"),
        ran("new.html", "fail"),
    ];
    assert_eq!(doubtful(&recorded, false, &actuals), [1]);
    assert_eq!(doubtful(&recorded, true, &actuals), [1, 2]);
}

#[test]
fn a_test_that_varies_keeps_each_outcome_once() {
    let tests = [test("a.html"), test("b.html"), test("c.html")];
    let mut actuals = [
        ran("a.html", "pass"),
        ran("b.html", "fail"),
        ran("c.html", "fail"),
    ];
    let mut outcomes = ["fail", "pass", "error", "pass"].into_iter();
    run_again(&[1, 2], 4, &tests, &mut actuals, |again| {
        assert_eq!(again.len(), 2);
        vec![
            ran("b.html", outcomes.next().unwrap()),
            ran("c.html", "fail"),
        ]
    });
    assert_eq!(
        actuals.each_ref().map(ActualRecord::varies),
        [false, true, false]
    );
    assert_eq!(seen(&actuals[1]), "fail or pass or error");

    // The record was a pass, one run agreed with it, and the change is no failure.
    let recorded = record(&[("b.html", json!("pass")), ("c.html", json!("pass"))]);
    assert!(recorded.tests["b.html"].matches(&actuals[1]));
    assert!(!recorded.tests["c.html"].matches(&actuals[2]));
}

#[test]
fn a_file_keeps_known_outcomes_until_a_test_settles() {
    let known = expected(json!({"varies": ["error", "pass"]})).unwrap();
    let steady = ran("a.html", "pass");
    assert_eq!(written(&steady, Some(&known), status), json!("pass"));
    let mut varying = steady;
    varying.add(ran("a.html", "fail"));
    assert_eq!(
        written(&varying, None, status),
        json!({"varies": ["fail", "pass"]})
    );
    let all = json!({"varies": ["error", "fail", "pass"]});
    assert_eq!(written(&varying, Some(&known), status), all);
    let was_steady = expected(json!("error")).unwrap();
    assert_eq!(
        written(&varying, Some(&was_steady), status),
        json!({"varies": ["fail", "pass"]})
    );
}

#[test]
fn subtests_that_vary_are_not_passes() {
    let outcome = |second: &str| {
        json!({"subtests": [
            {"name": "first", "status": "pass"},
            {"name": "second", "status": second},
            {"name": "third", "status": "fail"},
        ]})
    };
    assert_eq!(
        subtests(&[outcome("pass"), outcome("fail")]),
        Some((1, 1, 3))
    );
    assert_eq!(
        subtests(&[outcome("pass"), json!("error")]),
        Some((0, 3, 3))
    );
    assert_eq!(subtests(&[json!("pass"), json!("fail")]), None);
}

#[test]
fn a_test_killed_once_has_all_its_subtests_varying() {
    let mut actual = ran("a.html", "error");
    let subtest = |name: &str| ActualSubtest {
        name: name.to_string(),
        status: "pass".to_string(),
    };
    let mut finished = ran("a.html", "pass");
    finished.subtests = Some((2, 2));
    finished.subtest_results = Some(vec![subtest("first"), subtest("second")]);
    assert_eq!(counted(&finished), Some((2, 0, 2)));
    actual.add(finished);
    assert_eq!(counted(&actual), Some((0, 2, 2)));
}
