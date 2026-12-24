//! Tells a change from a test that varies: a test that differs from its record runs again.

use serde_json::Value;

use super::*;

/// The key that lists a test's outcomes, where there is more than one.
pub(crate) const VARIES: &str = "varies";

/// How many times a test runs, at most, when it differs from its record.
pub(crate) const RUNS: usize = 5;

/// What a file expects of a test: one outcome, or each one seen of a test that varies.
#[derive(Debug)]
pub(crate) struct Expected {
    pub(crate) outcomes: Vec<ExpectedRecord>,
    /// The outcomes as the file has them, for a file that is written from this one.
    written: Vec<Value>,
}

impl Expected {
    /// Reads `{"varies": [outcome, outcome, ...]}`, or one outcome.
    pub(crate) fn read(
        name: &str,
        value: &Value,
        outcome: impl Fn(&Value) -> Result<ExpectedRecord, String>,
    ) -> Result<Expected, String> {
        let written = match value.get(VARIES) {
            None => vec![value.clone()],
            Some(Value::Array(outcomes)) if outcomes.len() > 1 && value.get("status").is_none() => {
                outcomes.clone()
            },
            Some(_) => {
                return Err(format!(
                    "expectation for {name} must list two outcomes or more in `{VARIES}`, and no \
                     `status` beside it"
                ));
            },
        };
        let outcomes = written.iter().map(outcome).collect::<Result<_, _>>()?;
        Ok(Expected { outcomes, written })
    }

    pub(crate) fn varies(&self) -> bool {
        self.outcomes.len() > 1
    }

    fn fits(&self, actual: &ActualRecord) -> bool {
        self.outcomes.iter().any(|outcome| outcome.matches(actual))
    }

    /// Whether a run agrees with the record. A test that varied in the run agrees when any of its
    /// outcomes does: it is then neither a pass nor a failure.
    pub(crate) fn matches(&self, actual: &ActualRecord) -> bool {
        self.fits(actual) || actual.others.iter().any(|other| self.fits(other))
    }

    pub(crate) fn describe(&self) -> String {
        let outcomes: Vec<_> = self.outcomes.iter().map(ExpectedRecord::describe).collect();
        outcomes.join(" or ")
    }

    pub(crate) fn mismatch(&self, actual: &ActualRecord) -> String {
        match &self.outcomes[..] {
            [outcome] if actual.others.is_empty() => outcome.mismatch(actual),
            _ => format!("expected {}, got {}", self.describe(), seen(actual)),
        }
    }
}

/// Every outcome that a test gave in this run.
pub(crate) fn seen(actual: &ActualRecord) -> String {
    let outcomes = std::iter::once(actual).chain(&actual.others);
    let shown: Vec<_> = outcomes
        .map(|outcome| ActualRecordDisplay(outcome).to_string())
        .collect();
    shown.join(" or ")
}

impl ActualRecord {
    pub(crate) fn varies(&self) -> bool {
        !self.others.is_empty()
    }

    fn same(&self, other: &ActualRecord) -> bool {
        let named = |record: &ActualRecord| {
            record
                .subtest_results
                .as_deref()
                .map(normalized_actual_subtests)
        };
        self.status == other.status
            && self.reason == other.reason
            && self.subtests == other.subtests
            && named(self) == named(other)
    }

    fn add(&mut self, other: ActualRecord) {
        if !self.same(&other) && !self.others.iter().any(|known| known.same(&other)) {
            self.others.push(other);
        }
    }
}

/// The value that a file has for a test: its outcome, or each one seen. `recorded` adds the
/// outcomes that the file before it knew, if the test still varies.
pub(crate) fn written(
    actual: &ActualRecord,
    recorded: Option<&Expected>,
    outcome: impl Fn(&ActualRecord) -> Value,
) -> Value {
    if !actual.varies() {
        return outcome(actual);
    }
    let mut outcomes: Vec<_> = std::iter::once(actual)
        .chain(&actual.others)
        .map(outcome)
        .collect();
    for known in recorded
        .filter(|recorded| recorded.varies())
        .iter()
        .flat_map(|r| &r.written)
    {
        if !outcomes.contains(known) {
            outcomes.push(known.clone());
        }
    }
    // The order that they came in is chance too.
    outcomes.sort_by_key(Value::to_string);
    serde_json::json!({ VARIES: outcomes })
}

/// Counts a test's subtests as [`subtests`] does, whether it varies or not.
pub(crate) fn counted(actual: &ActualRecord) -> Option<(usize, usize, usize)> {
    if !actual.varies() {
        return actual.subtests.map(|(passed, total)| (passed, 0, total));
    }
    let outcomes: Vec<_> = std::iter::once(actual)
        .chain(&actual.others)
        .map(|outcome| outcome_value(outcome, ExpectationPolicy::Exact))
        .collect();
    subtests(&outcomes)
}

/// Counts the subtests of a test that varies: passed in every outcome, varying, and all.
pub(crate) fn subtests(outcomes: &[Value]) -> Option<(usize, usize, usize)> {
    let statuses = |outcome: &Value| {
        let mut named = BTreeMap::<String, Vec<String>>::new();
        for subtest in outcome
            .get("subtests")
            .and_then(|list| list.as_array())
            .into_iter()
            .flatten()
        {
            let text = |key| {
                subtest
                    .get(key)
                    .and_then(|value| value.as_str())
                    .unwrap_or_default()
            };
            named
                .entry(text("name").to_string())
                .or_default()
                .push(text("status").to_string());
        }
        named.values_mut().for_each(|statuses| statuses.sort());
        named
    };
    let outcomes: Vec<_> = outcomes.iter().map(statuses).collect();
    let names: BTreeSet<_> = outcomes.iter().flat_map(BTreeMap::keys).collect();
    let (mut passed, mut varying, mut total) = (0, 0, 0);
    for name in &names {
        let each: Vec<_> = outcomes.iter().map(|named| named.get(*name)).collect();
        let most = each
            .iter()
            .flatten()
            .map(|statuses| statuses.len())
            .max()
            .unwrap_or(0);
        total += most;
        match each[0] {
            Some(first) if each.iter().all(|statuses| *statuses == Some(first)) => {
                passed += first.iter().filter(|status| *status == "pass").count();
            },
            _ => varying += most,
        }
    }
    (!names.is_empty()).then_some((passed, varying, total))
}

/// The file that a run is compared with: `--expectations`, or the one that it is about to replace.
pub(crate) fn recorded(args: &Args) -> Option<Expectations> {
    if let Some(path) = &args.expectations {
        // `finish_expectations` reports a file that cannot be read or is about other tests.
        let same_tests = |file: &Expectations| match (&file.suite, &args.suite) {
            (Some(recorded), Some(ran)) => recorded.tree == ran.tree,
            _ => true,
        };
        return load_expectations(path).ok().filter(same_tests);
    }
    let replaced = args.write_expectations.as_deref()?;
    Path::new(replaced)
        .is_file()
        .then(|| load_expectations(replaced).ok())?
}

/// Runs each test that differs from its record again, until it ran `args.runs` times, and keeps
/// every outcome. Before a file is written, tests that it has as varying run again too, so one that
/// has settled gets a plain record.
pub(crate) fn settle(
    args: &Args,
    tests: &[TestCase],
    actuals: &mut [ActualRecord],
    run: impl FnMut(&[TestCase]) -> Vec<ActualRecord>,
) {
    let Some(recorded) = recorded(args) else {
        return;
    };
    let doubtful = doubtful(&recorded, args.write_expectations.is_some(), actuals);
    if args.runs < 2 || doubtful.is_empty() {
        return;
    }
    let count = doubtful.len();
    println!("\n{count} tests differ from their record or are known to vary, running them again");
    run_again(&doubtful, args.runs - 1, tests, actuals, run);
    let varying: Vec<_> = actuals.iter().filter(|actual| actual.varies()).collect();
    println!(
        "{} of them vary, and count as neither pass nor fail",
        varying.len()
    );
    for actual in varying {
        println!("VARIES {}: {}", actual.test, seen(actual));
    }
}

/// Where the tests are that need more runs.
fn doubtful(recorded: &Expectations, writes: bool, actuals: &[ActualRecord]) -> Vec<usize> {
    let needs_more = |actual: &ActualRecord| {
        let expected = recorded.tests.get(&actual.test);
        expected.is_some_and(|known| !known.matches(actual) || (writes && known.varies()))
    };
    let places = actuals.iter().enumerate();
    places
        .filter(|(_, actual)| needs_more(actual))
        .map(|(place, _)| place)
        .collect()
}

fn run_again(
    places: &[usize],
    times: usize,
    tests: &[TestCase],
    actuals: &mut [ActualRecord],
    mut run: impl FnMut(&[TestCase]) -> Vec<ActualRecord>,
) {
    let again: Vec<TestCase> = places.iter().map(|place| tests[*place].clone()).collect();
    for _ in 0..times {
        for (place, other) in places.iter().zip(run(&again)) {
            assert_eq!(actuals[*place].test, other.test, "tests run in order");
            actuals[*place].add(other);
        }
    }
}

#[cfg(test)]
mod tests;
