use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

const SCRIPT: &str = r#"
    globalThis.order = [];
    globalThis.errors = [];
    addEventListener('error', function (e) { errors.push(String(e.message)); });
    function recurse() { return recurse() + 1; }
    Promise.resolve().then(function () { order.push('a'); });
    var lost = Promise.resolve().then(recurse);
    Promise.resolve().then(function () { order.push('c'); });
    Promise.resolve().then(function () { order.push('d'); });
    lost.catch(function (e) { order.push(e.name); });
"#;

fn a_runaway_job_leaves_the_other_jobs_alone<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval(SCRIPT).expect("script");
    rt.run_microtasks();
    rt.eval("console.log(order.join()); console.log(errors.join(' / '));")
        .expect("report");
    let console = rt.host().borrow().console.clone();
    assert_eq!(console, ["a,c,d,RangeError", ""]);
}

#[test]
fn a_runaway_job_leaves_the_other_jobs_alone_on_boa() {
    a_runaway_job_leaves_the_other_jobs_alone::<script_engine_boa::BoaEngine>();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_runaway_job_leaves_the_other_jobs_alone_on_nova() {
    a_runaway_job_leaves_the_other_jobs_alone::<script_engine_nova::NovaEngine>();
}
