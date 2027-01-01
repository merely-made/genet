use super::*;
use script_runtime_api::FetchRequest;

struct Pending;

impl FetchHandler for Pending {
    fn start(&self, _: u64, _: FetchRequest) -> Option<FetchOutcome> {
        None
    }

    fn fetch(&self, _: FetchRequest) -> FetchOutcome {
        FetchOutcome::network_error()
    }
}

impl CompletionSource for Pending {
    fn drain(&self, _: &mut dyn FnMut(FetchCompletion)) -> usize {
        panic!("cannot drain after the deadline")
    }

    fn wait(&self, _: Duration, _: &mut dyn FnMut(FetchCompletion)) -> usize {
        panic!("cannot wait after the deadline")
    }
}

fn check<E: ScriptEngine>(served: bool) {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_base_url("https://example.test/").unwrap();
    rt.set_fetch_handler(Box::new(Pending));
    let render = RenderSession::new(&mut rt, StyleRoute::Livery, None).unwrap();
    rt.begin_testharness(
        &tests::real_testharness_source(),
        r#"
        test(() => assert_true(true), "early pass");
        test(() => assert_unreached("test timed out"), "early failure");
        const caught = async_test("cancellation handled");
        const rejected = async_test("cancellation failed");
        fetch("/pending").catch(err => {
            caught.done();
            rejected.step(() => assert_unreached(String(err)));
        });
        "#,
    )
    .unwrap();
    rt.run_microtasks();
    assert_eq!(rt.pending_fetches(), 1);
    let before = rt.results();
    assert_eq!(before.len(), 2);
    assert!(before[0].passed());
    assert!(!before[1].passed());

    let outcome = if served {
        drive_wall(&mut rt, &render, &Pending, Duration::ZERO)
    } else {
        drive_virtual(&mut rt, &render, Duration::ZERO)
    };
    assert_eq!(rt.pending_fetches(), 0);
    assert_eq!(rt.results().len(), 4);
    let HarnessOutcome::Stopped {
        results, reason, ..
    } = outcome
    else {
        panic!("cancellation must not complete the file");
    };
    assert_eq!(reason, "drive-deadline");
    assert_eq!(results, before);
}

#[test]
fn virtual_deadline_preserves_only_pre_cancel_results() {
    check::<script_engine_boa::BoaEngine>(false);
    check::<script_engine_nova::NovaEngine>(false);
}

#[test]
fn served_deadline_preserves_only_pre_cancel_results() {
    check::<script_engine_boa::BoaEngine>(true);
    check::<script_engine_nova::NovaEngine>(true);
}
