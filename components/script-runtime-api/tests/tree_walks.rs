//! `TreeWalker` and `NodeIterator`.

use script_engine_api::ScriptEngine;
use script_runtime_api::Runtime;

const SETUP: &str = "
    var top_ = document.createElement('main');
    top_.innerHTML = '<a><b>1</b><i><u></u></i></a>2<p><q></q><s></s></p>';
    document.body.appendChild(top_);
    function name(node) { return node === null ? '-' : node.nodeType === 3 ? node.data : node.localName; }
    function find(what) { return top_.querySelector(what); }
    function trial(run) { try { return String(run()); } catch (error) { return error.name; } }
    function all(walker, step, from) {
      if (from) walker.currentNode = from;
      var seen = [], node;
      while ((node = walker[step]())) seen.push(name(node));
      return seen.join('');
    }";

fn check<E: ScriptEngine>(cases: &[(&str, &str)]) {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.eval("document.appendChild(document.createElement('html')).appendChild(document.createElement('body'));")
        .expect("document");
    rt.eval(SETUP).expect("setup");
    for (source, wanted) in cases {
        let value = rt.eval(source).expect(source);
        assert_eq!(
            rt.value_to_string(&value).expect("text"),
            *wanted,
            "{source}"
        );
    }
}

fn walkers_go_every_way<E: ScriptEngine>() {
    check::<E>(&[
        (
            "var w = document.createTreeWalker(top_); all(w, 'nextNode')",
            "ab1iu2pqs",
        ),
        ("all(w, 'previousNode')", "qp2ui1bamain"),
        ("name(w.previousNode())", "-"),
        (
            "var e = document.createTreeWalker(top_, NodeFilter.SHOW_ELEMENT); all(e, 'nextNode')",
            "abiupqs",
        ),
        ("all(e, 'previousNode')", "qpuibamain"),
        ("all(e, 'nextSibling', find('a'))", "p"),
        ("all(e, 'previousSibling', find('s'))", "q"),
        ("name(e.firstChild()) + name(e.lastChild())", "--"),
        ("all(e, 'firstChild', top_)", "ab"),
        ("all(e, 'lastChild', top_)", "ps"),
        ("all(e, 'parentNode', find('u'))", "iamain"),
        ("name(e.parentNode())", "-"),
        (
            "e.whatToShow + '|' + document.createTreeWalker(top_).whatToShow",
            "1|4294967295",
        ),
        (
            "e.root === top_ && e.filter === null && String(e)",
            "[object TreeWalker]",
        ),
    ]);
}

fn filters_skip_or_reject<E: ScriptEngine>() {
    check::<E>(&[
        (
            "var no = answer => ({ acceptNode: node => node.localName === 'a' ? answer : 1 });
          all(document.createTreeWalker(top_, 1, no(NodeFilter.FILTER_SKIP)), 'nextNode')",
            "biupqs",
        ),
        (
            "all(document.createTreeWalker(top_, 1, no(NodeFilter.FILTER_REJECT)), 'nextNode')",
            "pqs",
        ),
        (
            "all(document.createTreeWalker(top_, 1, no(3)), 'firstChild')",
            "b",
        ),
        (
            "var back = document.createTreeWalker(top_, 1, no(2)); all(back, 'previousNode', find('s'))",
            "qpmain",
        ),
        (
            "all(document.createNodeIterator(top_, 1, no(2)), 'nextNode')",
            "mainbiupqs",
        ),
        (
            "trial(() => { var w = document.createTreeWalker(top_, 1, () => w.nextNode()); w.nextNode(); })",
            "InvalidStateError",
        ),
        (
            "trial(() => document.createTreeWalker(top_, 1, {}).nextNode())",
            "TypeError",
        ),
        (
            "trial(() => document.createTreeWalker(top_, 1, () => { throw new RangeError(); }).nextNode())",
            "RangeError",
        ),
        ("trial(() => document.createTreeWalker())", "TypeError"),
        ("trial(() => document.createTreeWalker({}))", "TypeError"),
        (
            "trial(() => document.createTreeWalker(top_, 1, 7))",
            "TypeError",
        ),
        ("trial(() => new TreeWalker())", "TypeError"),
        ("trial(() => new NodeFilter())", "TypeError"),
        (
            "trial(() => { document.createTreeWalker(top_).currentNode = null; })",
            "TypeError",
        ),
    ]);
}

fn iterators_step_aside_when_their_node_goes<E: ScriptEngine>() {
    check::<E>(&[
        ("var i = document.createNodeIterator(top_); function at() { return name(i.referenceNode) + i.pointerBeforeReferenceNode; }
          all(i, 'nextNode') + at()", "mainab1iu2pqssfalse"),
        ("name(i.previousNode()) + at()", "sstrue"),
        ("find('s').remove(); at()", "qfalse"),
        ("name(i.previousNode()) + name(i.previousNode()) + at()", "qpptrue"),
        ("find('p').remove(); at()", "2false"),
        ("name(i.previousNode()) + name(i.previousNode()) + at()", "2uutrue"),
        ("find('a').remove(); at()", "2true"),
        ("top_.replaceChildren('x'); at()", "mainfalse"),
        ("top_.innerHTML = '<a><b></b></a>'; name(i.nextNode()) + name(i.nextNode()) + at()", "abbfalse"),
        ("find('a').textContent = 'y'; at()", "afalse"),
        ("top_.appendChild(find('a')); at()", "mainfalse"),
        ("top_.remove(); at()", "mainfalse"),
        ("i.detach(); name(i.nextNode())", "a"),
        ("trial(() => new NodeIterator())", "TypeError"),
    ]);
}

fn iterator_follows_removal_in_same_origin_frame<E: ScriptEngine>() {
    let mut rt = Runtime::<E>::new().expect("runtime");
    rt.set_base_url("https://iterator.test/page").unwrap();
    rt.parse_document_interleaved("<body></body>", &script_runtime_api::NoScriptLoader);
    rt.eval(
        r#"
        var frame = document.createElement('iframe');
        frame.srcdoc = '<body><b></b><i></i></body>';
        document.body.appendChild(frame);
    "#,
    )
    .expect("insert frame");
    rt.run_event_loop(100).expect("load frame");
    let result = rt
        .eval(
            r#"
        var child = frame.contentDocument;
        var iterator = document.createNodeIterator(child.body);
        var body = iterator.nextNode();
        var previous = iterator.nextNode();
        var removed = iterator.nextNode();
        frame.contentWindow.eval("document.querySelector('i').remove()");
        body === child.body && removed.localName === 'i' &&
            iterator.referenceNode === previous && !iterator.pointerBeforeReferenceNode
    "#,
        )
        .expect("remove in child");
    assert_eq!(rt.value_to_string(&result).unwrap(), "true");
}

macro_rules! on_both_engines {
    ($($name:ident),* $(,)?) => {
        mod boa {
            $(#[test] fn $name() { super::$name::<script_engine_boa::BoaEngine>(); })*
        }
        #[cfg(target_pointer_width = "64")]
        mod nova {
            $(#[test] fn $name() { super::$name::<script_engine_nova::NovaEngine>(); })*
        }
    };
}

on_both_engines!(
    walkers_go_every_way,
    filters_skip_or_reject,
    iterators_step_aside_when_their_node_goes,
    iterator_follows_removal_in_same_origin_frame,
);
