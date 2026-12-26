use std::rc::Rc;
use std::time::{Duration, Instant};

use genet_host_api::Destination;
use script_engine_api::ScriptEngine;
use script_runtime_api::{Runtime, WorkerPolicy};

use super::network::{Network, log, read};

const START: &str = "
  function start(url, options) {
    var worker = new Worker(url, options);
    worker.onmessage = function(event) { log.push(event.data); };
    worker.onerror = function(event) {
      event.preventDefault();
      log.push(event.constructor === Event ? 'failed' : 'uncaught ' + event.message);
    };
    return worker;
  }";

pub fn allow<E: ScriptEngine>(rt: &mut Runtime<E>, resource_timeout: Duration) {
    rt.set_worker_policy(WorkerPolicy::TrustedCooperative {
        resource_timeout,
        shutdown_grace: Duration::from_millis(500),
    });
    rt.eval(START).expect("page script");
}

pub fn page<E: ScriptEngine>(net: &Rc<Network>) -> Runtime<E> {
    let mut rt = net.page::<E>();
    allow(&mut rt, Duration::from_secs(60));
    rt
}

pub fn until<E: ScriptEngine>(rt: &mut Runtime<E>, done: impl Fn(&mut Runtime<E>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done(rt) {
        assert!(Instant::now() < deadline, "waited too long: {}", log(rt));
        turn(rt);
    }
}

pub fn turn<E: ScriptEngine>(rt: &mut Runtime<E>) {
    rt.pump_workers();
    rt.run_event_loop(50).expect("tasks");
    std::thread::sleep(Duration::from_millis(1));
}

pub fn answers<E: ScriptEngine>(rt: &mut Runtime<E>, count: usize) -> String {
    let enough = format!("String(log.length >= {count})");
    until(rt, |rt| read(rt, &enough) == "true");
    log(rt)
}

pub fn quiet<E: ScriptEngine>(rt: &mut Runtime<E>) -> String {
    for _ in 0..20 {
        turn(rt);
    }
    log(rt)
}

pub fn ask<E: ScriptEngine>(net: &Network, rt: &mut Runtime<E>, url: &str) {
    until(rt, |_| net.requested().iter().any(|asked| asked == url));
}

pub fn details(net: &Network, url: &str) -> String {
    let request = net.request(url);
    let destination = match request.destination {
        Destination::Empty => String::new(),
        stated => format!("{stated:?}").to_lowercase(),
    };
    [
        request.mode,
        request.credentials,
        destination,
        request.referrer,
        request.origin,
    ]
    .join(" ")
}
