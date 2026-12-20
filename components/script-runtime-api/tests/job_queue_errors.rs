use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

const SCRIPT: &str = r#"
    globalThis.order = [];
    globalThis.errors = [];
    addEventListener('error', function (e) { errors.push(String(e.message)); });
    function recurse() { return recurse() + 1; }
    Promise.resolve().then(function () { order.push('a'); });
    Promise.resolve().then(recurse);
    Promise.resolve().then(function () { order.push('c'); });
    Promise.resolve().then(function () { order.push('d'); });
"#;

fn run<E: ScriptEngine>() -> (String, String) {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(SCRIPT).expect("script");
    rt.run_microtasks();
    rt.eval("console.log(order.join()); console.log(errors.join(' / '));")
        .expect("report");
    let console = rt.host().borrow().console.clone();
    let tail = console.len().saturating_sub(2);
    (console[tail].clone(), console[tail + 1].clone())
}

#[test]
fn uncatchable_job_error_keeps_the_other_jobs_and_is_reported_on_boa() {
    let (order, errors) = run::<script_engine_boa::BoaEngine>();
    assert_eq!(order, "a,c,d", "jobs queued after the failing one must still run");
    assert!(
        errors.contains("Job queue error"),
        "the lost-to-a-limit job must surface as a window error, got {errors:?}"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn runaway_recursion_job_leaves_the_other_jobs_alone_on_nova() {
    let (order, errors) = run::<script_engine_nova::NovaEngine>();
    assert_eq!(order, "a,c,d");
    assert!(!errors.contains("Job queue error"), "got {errors:?}");
}
