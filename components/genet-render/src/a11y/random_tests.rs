//! Pages and changes picked at random. Each page is read piece by piece and as a whole, and
//! nobody who goes through it misses a word or hears one twice.
use std::ops::Range;

use document_session_api::{DocumentA11yNode, DocumentA11yRole as Role};
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, LayoutDomMut, NodeKind};

use super::A11yUpdate;
use super::attributes::{attr as read_attr, flat, tag as read_tag};
use super::batch::Refusal;
use super::table_fixture::attr;
use super::test_host::Host;
use super::test_page::page;

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % sides
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.roll(from.len())]
    }
}

const TAGS: &[&str] = &[
    "div", "div", "div", "div", "div", "span", "span", "span", "p", "ul", "li", "button", "h2", "a",
];
const ROLES: &[&str] = &[
    "",
    "",
    "",
    "",
    "listbox",
    "option",
    "option",
    "tree",
    "treeitem",
    "treeitem",
    "group",
    "radiogroup",
    "radio",
    "tablist",
    "tab",
    "menu",
    "menuitem",
    "menuitemcheckbox",
    "separator",
    "combobox",
    "dialog",
    "treegrid",
    "row",
    "gridcell",
    "slider",
    "status",
    "list",
    "listitem",
    "feed",
    "article",
    "none",
];
const ATTRIBUTES: &[(&str, &[&str])] = &[
    ("role", ROLES),
    (
        "style",
        &[
            "",
            "display:none",
            "display:inline-block",
            "display:block",
            "display:contents",
        ],
    ),
    ("style", &["", "visibility:hidden", "visibility:visible"]),
    ("tabindex", &["0", "-1", "x"]),
    ("aria-label", &["", "Other"]),
    ("title", &["Tip"]),
    ("aria-disabled", &["true", "false"]),
    ("aria-readonly", &["true", "false"]),
    ("aria-level", &["1", "2", "3", "0"]),
    ("aria-posinset", &["1", "4", "-7"]),
    ("aria-setsize", &["3", "-1"]),
    ("aria-rowcount", &["12"]),
    ("aria-expanded", &["true", "false"]),
    ("aria-selected", &["true", "false"]),
    ("aria-checked", &["true", "false", "mixed"]),
    ("aria-invalid", &["true", "false", "yes", ""]),
    ("aria-current", &["page", "false"]),
    ("aria-valuenow", &["7", "700", "x"]),
    ("aria-valuetext", &["Seven"]),
    ("aria-live", &["polite", "off"]),
    ("aria-hidden", &["true", "false"]),
    ("lang", &["fr", ""]),
];
/// What HTML says about its elements.
const HTML: &[(&str, &[&str])] = &[
    (
        "type",
        &[
            "checkbox", "radio", "range", "number", "password", "submit", "date", "hidden",
            "search", "text",
        ],
    ),
    ("value", &["", "5", "Five", "2026-12-24"]),
    ("name", &["", "a", "a", "b"]),
    ("alt", &["", "Picture"]),
    ("size", &["1", "3"]),
    ("max", &["3", "10"]),
    ("placeholder", &["Hint"]),
    ("label", &["Label"]),
    ("contenteditable", &["", "false"]),
    ("draggable", &["true", "false"]),
    ("aria-description", &["More"]),
    ("checked", &[""]),
    ("disabled", &[""]),
    ("hidden", &[""]),
    ("inert", &[""]),
    ("multiple", &[""]),
    ("open", &[""]),
    ("readonly", &[""]),
    ("required", &[""]),
    ("selected", &[""]),
];
/// Pieces of HTML that belong together. `@` stands for an id and more, `~` for a word and `*` for
/// anything.
const PIECES: &[&str] = &[
    "<details@><summary@>~</summary>*</details>",
    "<fieldset@><legend@>~*</legend>*<input@></fieldset>",
    "<fieldset@ disabled><legend@>*<input@></legend><input@></fieldset>",
    "<figure@><img@><figcaption@>~</figcaption></figure>",
    "<select@><option@>~</option><option@ selected>~</option></select>",
    "<select@ size=3><optgroup@ label=Group><option@>~</option></optgroup><hr@></select>",
    "<input@ type=radio name=a><input@ type=radio name=a required><input@ type=radio name=b>",
    "<form@><input@ type=radio name=a>*</form>",
    "<label@>~<input@ type=checkbox></label>",
    "<label@ for=e2>~</label>",
    "<input@ list=e4><datalist@><option@>~</option></datalist>",
    "<ul@><li@>~</li><li@>*</li></ul>",
    "<dl@><dt@>~</dt><dd@>~*</dd></dl>",
    "<p@>~<em@>~</em>~<br@>~<strong@>~</strong></p>",
    "<p@><mark@>~</mark></p>",
    "<section@><header@>~</header>*<footer@>~</footer></section>",
    "<main@><aside@>*</aside></main><header@>~</header>",
    "<article@><h2@>~</h2><nav@>*</nav><section@>*</section></article>",
    "<progress@>~</progress><meter@ value=2 max=5>~</meter>",
    "<output@>~</output><textarea@>~</textarea><time@>~</time>",
    "<blockquote@>~</blockquote><address@>~</address><hr@><img@ alt=''>",
];
const NAMES_OTHERS: &[&str] = &[
    "for",
    "list",
    "aria-labelledby",
    "aria-describedby",
    "aria-controls",
    "aria-activedescendant",
    "aria-details",
    "aria-flowto",
    "aria-errormessage",
];

struct Maker {
    dice: Dice,
    elements: usize,
    words: usize,
}

impl Maker {
    fn word(&mut self) -> String {
        self.words += 1;
        let after = if self.dice.roll(3) == 0 { " " } else { "" };
        format!("w{}.{after}", self.words)
    }

    fn id(&mut self) -> String {
        format!("e{}", self.dice.roll(self.elements.max(1)) + 1)
    }

    fn change(&mut self) -> (&'static str, String) {
        if self.dice.roll(4) == 0 {
            let name = self.dice.pick(NAMES_OTHERS);
            let ids = format!("{} {}", self.id(), self.id());
            return (name, ids);
        }
        let attributes = [ATTRIBUTES, HTML][self.dice.roll(2)];
        let (name, values) = self.dice.pick(attributes);
        (name, (*self.dice.pick(values)).to_owned())
    }

    fn piece(&mut self, depth: usize) -> String {
        let mut out = String::new();
        for letter in self.dice.pick(PIECES).chars() {
            match letter {
                '@' => {
                    self.elements += 1;
                    out += &format!(" id=e{}", self.elements);
                    if self.dice.roll(6) == 0 {
                        let (name, value) = self.change();
                        out += &format!(" {name}='{value}'");
                    }
                },
                '~' => out += &self.word(),
                '*' if depth > 0 => out += &self.html(depth - 1),
                '*' => {},
                letter => out.push(letter),
            }
        }
        out
    }

    fn html(&mut self, depth: usize) -> String {
        if self.dice.roll(3) == 0 {
            return self.piece(depth);
        }
        self.elements += 1;
        let tag = *self.dice.pick(TAGS);
        let mut open = format!("<{tag} id=e{}", self.elements);
        if tag == "a" {
            open += " href=x";
        }
        let role = *self.dice.pick(ROLES);
        if !role.is_empty() {
            open += &format!(" role={role}");
        }
        if self.dice.roll(3) == 0 {
            let (name, value) = self.change();
            if name != "role" {
                open += &format!(" {name}='{value}'");
            }
        }
        let mut inside = String::new();
        for _ in 0..self.dice.roll(4) {
            match self.dice.roll(3) {
                0 if depth > 0 => inside += &self.html(depth - 1),
                1 => inside += &self.word(),
                _ if depth > 0 => inside += &self.html(depth - 1),
                _ => inside += " ",
            }
        }
        format!("{open}>{inside}</{tag}>")
    }
}

fn below(dom: &ScriptedDom, node: NodeId, out: &mut Vec<NodeId>) {
    for child in dom.dom_children(node) {
        out.push(child);
        below(dom, child, out);
    }
}

fn parts(dom: &ScriptedDom, text: bool) -> Vec<NodeId> {
    let mut all = Vec::new();
    let body = dom.first_tag(dom.document(), "body").expect("body");
    below(dom, body, &mut all);
    all.retain(|node| dom.kind(*node).is_text() == text);
    all
}

fn div(dom: &mut ScriptedDom) -> NodeId {
    dom.create_element(layout_dom_api::QualName::new(
        None,
        layout_dom_api::Namespace::from("http://www.w3.org/1999/xhtml"),
        "div".into(),
    ))
}

fn is_in(dom: &ScriptedDom, node: NodeId, outer: NodeId) -> bool {
    std::iter::successors(Some(node), |node| dom.parent(*node)).any(|node| node == outer)
}

/// What someone does who fills in a form.
fn fill_in(maker: &mut Maker, dom: &mut ScriptedDom, control: NodeId) {
    let on = maker.dice.roll(2) == 0;
    dom.begin_form_control_user_edit(control);
    match maker.dice.roll(3) {
        0 => {
            let _ = dom.set_form_control_value(control, maker.dice.pick(&["", "5", "Five"]));
        },
        1 => dom.set_input_indeterminate(control, on),
        _ => {
            dom.set_form_control_checked(control, on);
            dom.set_option_selected(control, on, true);
        },
    }
    dom.commit_form_control_user_edit(control);
}

fn edit(maker: &mut Maker, dom: &mut ScriptedDom) {
    let elements = parts(dom, false);
    let Some(node) = (!elements.is_empty()).then(|| *maker.dice.pick(&elements)) else {
        return;
    };
    match maker.dice.roll(16) {
        14 => {
            let html = maker.html(1);
            dom.set_inner_html(node, &html);
        },
        15 => {
            let children: Vec<_> = dom.dom_children(node).collect();
            let word = maker.word();
            dom.set_dom_text_content(node, word.as_str().into());
            if let Some(kept) = children.first() {
                let to = *maker.dice.pick(&parts(dom, false));
                dom.append_child(to, *kept);
            }
            if maker.dice.roll(3) == 0 {
                dom.remove(node);
            }
        },
        12 | 13 => {
            let mut controls = elements;
            controls.retain(|node| {
                matches!(
                    read_tag(dom, *node),
                    Some("input" | "option" | "textarea" | "select")
                )
            });
            if !controls.is_empty() {
                let control = *maker.dice.pick(&controls);
                fill_in(maker, dom, control);
            }
        },
        0 => dom.remove(node),
        1 => {
            let before: Vec<_> = dom.dom_children(node).collect();
            let place = (!before.is_empty()).then(|| *maker.dice.pick(&before));
            let word = maker.word();
            let text = dom.create_text(&word);
            dom.insert_before(node, text, place);
        },
        2 => {
            let texts = parts(dom, true);
            if !texts.is_empty() {
                let text = *maker.dice.pick(&texts);
                let word = maker.word();
                dom.set_text(text, &word);
            }
        },
        3 => {
            let html = maker.html(1);
            let holder = div(dom);
            dom.append_child(node, holder);
            dom.set_inner_html(holder, &html);
        },
        4 => {
            let name = maker.change().0;
            dom.remove_attribute(node, attr(name));
        },
        5 => {
            let around = div(dom);
            dom.set_attribute(around, attr("role"), maker.dice.pick(ROLES));
            let parent = dom.parent(node).expect("in the body");
            dom.insert_before(parent, around, Some(node));
            dom.append_child(around, node);
        },
        6 => {
            let to = *maker.dice.pick(&elements);
            if !is_in(dom, to, node) {
                dom.append_child(to, node);
            }
        },
        _ => {
            let (name, value) = maker.change();
            dom.set_attribute(node, attr(name), &value);
        },
    }
}

fn says(node: &DocumentA11yNode, word: &str) -> bool {
    node.role != Role::Unknown && node.name.as_deref().is_some_and(|name| name.contains(word))
}

/// Whether someone else speaks for what is in a node.
fn speaks_for_it(node: &DocumentA11yNode) -> bool {
    node.role == Role::Label
        || matches!(
            node.role,
            Role::Button
                | Role::CheckBox
                | Role::ComboBox
                | Role::Image
                | Role::Link
                | Role::ListBoxOption
                | Role::MenuItem
                | Role::MenuItemCheckBox
                | Role::Meter
                | Role::ProgressIndicator
                | Role::RadioButton
                | Role::SearchBox
                | Role::Slider
                | Role::SpinButton
                | Role::Splitter
                | Role::Tab
                | Role::TextField
        )
}

/// Whether a node is called something that is also read for itself.
fn is_named_by_a_part(host: &Host, element: NodeId, node: &DocumentA11yNode) -> bool {
    matches!(node.role, Role::Article | Role::Dialog | Role::Group)
        || read_tag(&host.dom, element) == Some("fieldset")
}

/// Whether an element is called what another says, or the other way round.
fn takes_part_in_a_name(host: &Host, element: NodeId) -> bool {
    let named_by = |node| read_attr(&host.dom, node, "aria-labelledby");
    let id = read_attr(&host.dom, element, "id");
    let is_it = |ids: &str| ids.split(' ').any(|named| Some(named) == id);
    named_by(element).is_some()
        || parts(&host.dom, false)
            .into_iter()
            .any(|node| named_by(node).is_some_and(is_it))
}

fn check_words(host: &Host) {
    for text in parts(&host.dom, true) {
        let word = flat(host.dom.text(text).expect("text"));
        if word.is_empty() {
            continue;
        }
        let (mut around, mut hidden) = (Vec::new(), false);
        let mut at = host.dom.parent(text);
        while let Some(element) = at.filter(|at| host.dom.kind(*at) == NodeKind::Element) {
            hidden |= read_attr(&host.dom, element, "aria-hidden") == Some("true")
                || read_attr(&host.dom, element, "inert").is_some();
            let id = super::neutral_node_id(&host.dom, element);
            around.extend(host.session.node(id).map(|node| (element, node)));
            at = host.dom.parent(element);
        }
        let own = host.session.node(super::neutral_node_id(&host.dom, text));
        let lines = around
            .iter()
            .filter(|(_, node)| node.role == Role::Label && says(node, &word));
        let by_itself = usize::from(own.is_some()) + lines.count();
        let state = || {
            let around = around
                .iter()
                .map(|(_, node)| (node.role, node.name.as_deref()));
            let around: Vec<_> = around.collect();
            format!("{word} in {around:?}\n{}", host.html())
        };
        assert!(by_itself <= 1, "read twice: {}", state());
        let said = |element: NodeId, name| read_attr(&host.dom, element, name);
        let is_reference = around.iter().any(|(element, _)| {
            // A label can lie in what it names.
            let named = said(*element, "for");
            let is_named = |(other, _): &(NodeId, _)| said(*other, "id") == named;
            takes_part_in_a_name(host, *element) || named.is_some() && around.iter().any(is_named)
        });
        let named = around.iter().filter(|(element, node)| {
            node.role != Role::Label
                && says(node, &word)
                && read_attr(&host.dom, *element, "aria-label").is_none_or(str::is_empty)
                && !is_named_by_a_part(host, *element, node)
        });
        assert!(
            by_itself == 0 || is_reference || named.count() == 0,
            "read again after what it names: {}",
            state()
        );
        let seen = !hidden && host.paints(text);
        let heard = by_itself > 0
            || around
                .iter()
                .any(|(_, node)| says(node, &word) || speaks_for_it(node));
        assert!(heard || !seen, "seen and not read: {}", state());
        assert!(seen || own.is_none(), "read and not seen: {}", state());
    }
}

impl Host {
    fn html(&self) -> String {
        self.dom.outer_html(self.dom.document())
    }
}

/// Says which page it was when a test fails in it, and how it was before the change.
struct Seed(u64, String);

impl Drop for Seed {
    fn drop(&mut self) {
        if std::thread::panicking() {
            println!("page {}, before: {}", self.0, self.1);
        }
    }
}

/// Makes a page for each number and changes it a dozen times.
fn check(pages: Range<u64>) {
    let (mut changes, mut rebuilt) = (0, 0);
    for page_number in pages {
        let mut seed = Seed(page_number, String::new());
        let mut maker = Maker {
            dice: Dice(page_number.wrapping_mul(0x9e37_79b9_7f4a_7c15)),
            elements: 0,
            words: 0,
        };
        let body: String = (0..5).map(|_| maker.html(3)).collect();
        let mut host = page(&body);
        check_words(&host);
        for _ in 0..12 {
            seed.1 = host.html();
            let update = host.changed(|dom| edit(&mut maker, dom));
            changes += 1;
            if update == A11yUpdate::Rebuilt {
                // Only when all styles were worked out again.
                assert_eq!(host.session.refusal(), Some(Refusal::NoRestyledSet));
                rebuilt += 1;
            }
            check_words(&host);
        }
    }
    assert!(rebuilt * 20 <= changes, "{rebuilt} of {changes}");
}

#[test]
fn pages_read_the_same_in_both_ways_whatever_changes() {
    check(1..26);
}

/// `FIRST_PAGE` picks other pages than the usual ones.
#[test]
#[ignore = "minutes; run by hand after a change to what is patched"]
fn a_thousand_pages_read_the_same_in_both_ways() {
    let first = std::env::var("FIRST_PAGE").map_or(1_000, |first| first.parse().expect("number"));
    std::thread::scope(|scope| {
        for lane in 0..4 {
            let first = first + lane * 250;
            scope.spawn(move || check(first..first + 250));
        }
    });
}
