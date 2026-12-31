//! Elements that a page's script builds while the parser waits for them.
use std::cell::RefCell;
use std::rc::Rc;

use super::*;
use crate::CustomElementState;

struct CellAccess(Rc<RefCell<ScriptedDom>>);

impl DomAccess for CellAccess {
    fn with<R>(&self, f: impl FnOnce(&mut ScriptedDom) -> R) -> R {
        f(&mut self.0.borrow_mut())
    }
}

struct Page {
    dom: Rc<RefCell<ScriptedDom>>,
    parser: HtmlDocumentParser<CellAccess>,
    policy: Rc<ParserPolicy>,
}

fn page(source: &str, defined: &[&str]) -> Page {
    let dom = Rc::new(RefCell::new(ScriptedDom::new()));
    let policy = Rc::new(ParserPolicy::new());
    policy.set_definitions(
        defined
            .iter()
            .map(|&name| (ElementRegistry::Global, name.to_owned(), false)),
    );
    let parser = HtmlDocumentParser::new(CellAccess(dom.clone()), policy.clone());
    parser.push_source(source);
    Page {
        dom,
        parser,
        policy,
    }
}

impl Page {
    fn tree(&self) -> String {
        let dom = self.dom.borrow();
        let mut out = String::new();
        write(&dom, dom.document(), &mut out);
        out
    }

    fn finish(&self, build: impl Fn(&mut ScriptedDom, NodeId) -> NodeId) -> Vec<String> {
        let mut before = Vec::new();
        while self.parser.resume() == ParsePause::Created {
            while let Some(handle) = self.policy.next_creation() {
                before.push(self.tree());
                let dom = &mut *self.dom.borrow_mut();
                assert_eq!(dom.parent(handle), None);
                assert_eq!(dom.attributes(handle).count(), 0);
                let made = build(dom, handle);
                self.policy.settle_creation(dom, made);
                self.policy.insert_creation(dom);
            }
        }
        before
    }
}

fn write(dom: &ScriptedDom, id: NodeId, out: &mut String) {
    for child in dom.dom_children(id) {
        match dom.element_name(child) {
            Some(name) if matches!(&*name.local, "html" | "head" | "body") => {
                write(dom, child, out);
            },
            Some(name) => {
                out.push_str(&name.local);
                for attribute in dom.attributes(child) {
                    out.push('.');
                    out.push_str(attribute.value);
                }
                out.push('(');
                write(dom, child, out);
                out.push(')');
            },
            None => out.push_str(dom.text(child).unwrap_or_default()),
        }
    }
}

fn copy(dom: &mut ScriptedDom, handle: NodeId) -> NodeId {
    let name = dom.element_name(handle).expect("an element").clone();
    dom.create_element(name)
}

#[test]
fn an_element_is_built_before_it_gets_attributes_and_a_place() {
    let page = page("<p>a<x-a id=one>b<x-a id=two>c</x-a>d</x-a>e", &["x-a"]);
    let seen = page.finish(copy);
    assert_eq!(seen, ["p(a)", "p(ax-a.one(b))"]);
    assert_eq!(page.tree(), "p(ax-a.one(bx-a.two(c)d)e)");
}

#[test]
fn other_names_and_template_contents_do_not_wait() {
    let page = page(
        "<x-b id=b></x-b><template><x-a id=t></x-a></template><x-a id=a>",
        &["x-a"],
    );
    let seen = page.finish(|_, handle| handle);
    assert_eq!(seen, ["x-b.b()template()"]);
    let dom = page.dom.borrow();
    let body = dom.dom_children(dom.document()).last().expect("html");
    let body = dom.dom_children(body).last().expect("body");
    let head = dom.dom_children(body).nth(1).expect("template");
    let contents = dom.template_contents_of(head).expect("contents");
    let mut inside = String::new();
    write(&dom, contents, &mut inside);
    assert_eq!(inside, "x-a.t()");
}

#[test]
fn a_misplaced_element_goes_before_its_table() {
    let page = page("<table><x-a id=a>text</x-a><tr><td>cell</table>", &["x-a"]);
    page.finish(copy);
    assert_eq!(page.tree(), "x-a.a(text)table(tbody(tr(td(cell))))");
}

#[test]
fn repeated_formatting_elements_wait_one_after_the_other() {
    let page = page("<p><b is=x-b><i is=x-i>one<p>two", &["x-b", "x-i"]);
    let seen = page.finish(|_, handle| handle);
    assert_eq!(seen.len(), 4);
    assert_eq!(page.tree(), "p(b.x-b(i.x-i(one)))p(b.x-b(i.x-i(two)))");
}

#[test]
fn a_name_is_known_from_the_is_value_too() {
    let page = page("<button is=x-b id=b>go</button>", &["x-b"]);
    let handle = {
        assert_eq!(page.parser.resume(), ParsePause::Created);
        page.policy.next_creation().expect("the button waits")
    };
    let dom = page.dom.borrow();
    assert_eq!(dom.is_value(handle), Some("x-b"));
    assert_eq!(
        dom.custom_element_state(handle),
        CustomElementState::Undefined
    );
}
