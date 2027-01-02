use super::*;

fn self_navigation<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.set_script_resource_loader(Box::new(Pages));
    rt.set_window_policy(|_| WindowAnswer::Open);
    rt.eval("var answer, child = open('https://other.test/continue');onmessage = e=>answer = [e.source===child,e.origin,e.data].join(' ')").unwrap();
    rt.run_event_loop(250).unwrap();
    check(
        &mut rt,
        "answer === 'true https://third.test third' && !child.closed",
    );
    assert_eq!(rt.remote_agent_count(), 1);
    rt.eval("child.postMessage('go', '*')").unwrap();
    rt.run_event_loop(250).unwrap();
    check(
        &mut rt,
        "child.document.title === 'back' && child.opener === window",
    );
    assert_eq!(rt.remote_agent_count(), 0);
}
engines!(self_navigation);

struct FramePages;

impl script_runtime_api::ScriptResourceLoader for FramePages {
    fn load(&self, address: &str) -> Option<String> {
        (address == "https://other.test/tree").then(|| r#"<!doctype html><body><script>
        var f = document.createElement('iframe'); f.name='inner'; document.body.appendChild(f);
        var nested = f.contentDocument.createElement('iframe');
        nested.name='nested'; f.contentDocument.body.appendChild(nested);
        f.contentWindow.eval("onmessage = e => e.source.postMessage(e.data+1, '*')");
        opener.postMessage(opener.length === 1 && opener[0] === opener.left && opener.left.parent === opener, '*');
        onmessage = () => { f.contentWindow.name = 'newName'; };
        </script>"#.into())
    }
}
fn mirrors<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.set_script_resource_loader(Box::new(FramePages));
    rt.set_window_policy(|_| WindowAnswer::Open);
    rt.eval("var leftSide=document.createElement('iframe');leftSide.name='left';document.body.appendChild(leftSide);var ok, other=open('https://other.test/tree');onmessage=e=>ok=e.data").unwrap();
    rt.run_event_loop(200).unwrap();
    check(&mut rt, "ok && other.length===1");
    check(
        &mut rt,
        "var inner=other[0]; inner===other.inner && inner.parent===other && inner.top===other && inner.frames===inner && !inner.closed",
    );
    check(
        &mut rt,
        "inner.length===1 && inner[0]===inner.nested && inner.nested.parent===inner && inner.nested.top===other",
    );
    check(
        &mut rt,
        "var reason;try{inner.document}catch(e){reason=e.name}reason==='SecurityError'",
    );
    rt.eval("var got=[];onmessage=e=>got.push(e.source===inner && e.data); inner.postMessage(39,'https://wrong.test');inner.postMessage(41,'https://other.test')").unwrap();
    rt.run_event_loop(120).unwrap();
    check(&mut rt, "got.join() === '42'");
    rt.eval("other.postMessage(1, '*')").unwrap();
    rt.run_event_loop(100).unwrap();
    check(&mut rt, "inner===other.newName");
    rt.eval("var nested = inner.nested; other.close()").unwrap();
    rt.run_event_loop(100).unwrap();
    check(
        &mut rt,
        "other.closed && inner.closed && nested.closed && inner.length === 0 && nested.top === null",
    );
}
engines!(mirrors);

struct Delayed;
impl script_runtime_api::ScriptResourceLoader for Delayed {
    fn load(&self, address: &str) -> Option<String> {
        (address == "https://other.test/timer").then(|| {
            r#"<script>
            requestAnimationFrame(()=>opener.postMessage('paint','*'));
            setTimeout(()=>opener.postMessage('later','*'),10000);
        </script>"#
                .into()
        })
    }
}

fn wakeups<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.set_script_resource_loader(Box::new(Delayed));
    rt.set_window_policy(|_| WindowAnswer::Open);
    rt.eval(
        "var events = [];onmessage=e=>events.push(e.data);var c = open('https://other.test/timer')",
    )
    .unwrap();
    rt.run_timers(50, 10.).unwrap();
    check(&mut rt, "events.length === 0");
    assert!(rt.has_animation_frame_callbacks().unwrap());
    rt.run_animation_frame_callbacks(16.).unwrap();
    rt.run_timers(50, 17.).unwrap();
    check(&mut rt, "events.join() === 'paint'");
    assert!(
        rt.next_timer_delay()
            .unwrap()
            .is_some_and(|delay| delay > 0.)
    );
    let after_deadline = rt.timer_time_ms() + 15_000.;
    rt.run_timers(50, after_deadline).unwrap();
    check(&mut rt, "events.join() === 'paint,later'");
}
engines!(wakeups);

struct DelayedRequests(Rc<RefCell<Vec<(u64, String)>>>);
impl script_runtime_api::FetchHandler for DelayedRequests {
    fn start(
        &self,
        id: u64,
        request: script_runtime_api::FetchRequest,
    ) -> Option<script_runtime_api::FetchOutcome> {
        self.0.borrow_mut().push((id, request.url));
        None
    }
    fn fetch_document(
        &self,
        request: script_runtime_api::FetchRequest,
    ) -> Option<script_runtime_api::DocumentAnswer> {
        let body = r#"<!doctype html><script>
            localStorage.setItem('status', opener===null?'disowned':'wrong');
            fetch('/guest').then(r=>r.text()).then(text=>localStorage.setItem('status',text));
        </script>"#;
        Some(script_runtime_api::DocumentAnswer {
            outcome: reply(request.url, body),
            referrer: None,
        })
    }
}
fn reply(url: String, body: &str) -> script_runtime_api::FetchOutcome {
    script_runtime_api::FetchOutcome {
        network_error: false,
        status: 200,
        status_text: "OK".into(),
        response_type: "basic".into(),
        url,
        redirected: false,
        headers: vec![("Content-Type".into(), "text/html".into())],
        body: body.as_bytes().to_vec(),
    }
}

fn independent_requests<E: ScriptEngine>() {
    let mut rt = runtime::<E>();
    rt.set_window_policy(|_| WindowAnswer::Open);
    let requests = Rc::new(RefCell::new(Vec::new()));
    rt.set_fetch_handler(Box::new(DelayedRequests(requests.clone())));
    rt.eval("var heard=[],result=''; onstorage=e=>heard.push(e.newValue); open('/window','_blank','noopener'); fetch('/parent').then(r=>r.text()).then(t=>result=t)").unwrap();
    rt.run_timers(50, 10.).unwrap();
    rt.run_timers(50, 20.).unwrap();
    check(&mut rt, "heard.join()==='disowned'");
    let requests = requests.borrow().clone();
    assert_eq!(requests.len(), 2);
    assert_ne!(requests[0].0, requests[1].0);
    assert_eq!(rt.pending_fetches(), 2);
    for (id, url) in requests.into_iter().rev() {
        let text = if url.ends_with("/guest") {
            "child"
        } else {
            "main"
        };
        rt.settle_fetch(id, reply(url, text)).unwrap();
    }
    rt.run_timers(50, 30.).unwrap();
    rt.run_timers(50, 40.).unwrap();
    check(
        &mut rt,
        "result==='main' && heard.join()==='disowned,child'",
    );
    assert_eq!(rt.pending_fetches(), 0);
}
engines!(independent_requests);
