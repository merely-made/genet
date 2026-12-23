use genet_static_dom::{StaticDocument, StaticNodeId, StaticNodeKind};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

const DEPTH: usize = 200_000;

fn on_a_small_stack(check: impl FnOnce() + Send + 'static) {
    let (done, finished) = channel();
    let thread = std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(move || {
            check();
            done.send(()).ok();
        })
        .expect("test thread");
    if finished.recv_timeout(Duration::from_secs(60)) == Err(RecvTimeoutError::Timeout) {
        panic!("a deeply nested page did not parse within a minute");
    }
    thread.join().expect("the checks pass");
}

fn name(document: &StaticDocument, id: StaticNodeId) -> &str {
    match document.node(id).kind() {
        StaticNodeKind::Element { name, .. } => name.local.as_str(),
        StaticNodeKind::Text(text) => text,
        _ => "",
    }
}

fn names(document: &StaticDocument, parent: StaticNodeId) -> Vec<&str> {
    let children = document.node(parent).children();
    children.iter().map(|child| name(document, *child)).collect()
}

fn child(document: &StaticDocument, parent: StaticNodeId, wanted: &str) -> StaticNodeId {
    let children = document.node(parent).children();
    let found = children.iter().find(|child| name(document, **child) == wanted);
    *found.unwrap_or_else(|| panic!("no {wanted} in {:?}", names(document, parent)))
}

fn innermost_div(document: &StaticDocument) -> StaticNodeId {
    let html = document.document_element().expect("html");
    let body = child(document, html, "body");
    (0..DEPTH).fold(body, |node, _| child(document, node, "div"))
}

#[test]
fn a_page_nested_two_hundred_thousand_deep_keeps_its_tree() {
    on_a_small_stack(|| {
        let document = StaticDocument::parse(&format!(
            "{}<p>one<div>two</div><button><p>three<button>four</button></button>",
            "<div>".repeat(DEPTH)
        ));
        let innermost = innermost_div(&document);
        assert_eq!(names(&document, innermost), ["p", "div", "button", "button"]);
        let button = child(&document, innermost, "button");
        assert_eq!(names(&document, button), ["p"]);
    });
}

#[test]
fn shadow_roots_are_found_around_and_inside_deep_nesting() {
    on_a_small_stack(|| {
        let nest = "<div>".repeat(DEPTH);
        let document = StaticDocument::parse(&format!(
            "<section><template shadowrootmode=open>{nest}<slot></slot></template><b>light</b></section>\
             {nest}<article><template shadowrootmode=open><slot></slot></template><i>deep</i></article>"
        ));
        let roots = document.shadow_root_ids();
        let hosts: Vec<_> = roots
            .iter()
            .map(|root| document.shadow_host_of(*root).expect("host"))
            .collect();
        let host_names: Vec<_> = hosts.iter().map(|host| name(&document, *host)).collect();
        assert_eq!(host_names, ["section", "article"]);
        for host in hosts {
            let light = document.node(host).children()[0];
            let slot = document.assigned_slot_of(light).expect("slotted");
            assert_eq!(name(&document, slot), "slot");
        }
        assert_eq!(names(&document, innermost_div(&document)), ["article"]);
    });
}
