use std::collections::HashMap;

use document_session_api::DocumentA11yRole as Role;
use genet_livery::{
    Device, InteractionStates, StyleSet, TextSystem, ViewportSizes, layout_with_text_system,
    resolve_styles,
};
use genet_scripted_dom::ScriptedDom;
use layout_dom_api::{LayoutDom, LayoutDomMut};

use super::document_a11y_projection;
use super::table_fixture::{attr, by_id};
use super::test_host::Host;
use super::test_page::page;

/// What a page says to someone who goes through it: the roles and names of all but what only
/// holds others.
fn spoken(page: &Host) -> Vec<(Role, String)> {
    let projection = page.session.projection();
    let mut said = Vec::new();
    let mut pending = vec![projection.root()];
    while let Some(id) = pending.pop() {
        let node = page.session.node(id).expect("a published node");
        pending.extend(node.children.iter().rev());
        if !matches!(node.role, Role::Unknown | Role::Window | Role::Document) {
            said.push((node.role, node.name.clone().unwrap_or_default()));
        }
    }
    said
}

fn check(html: &str, expected: &[(Role, &str)]) {
    let said = spoken(&page(html));
    let said: Vec<_> = said
        .iter()
        .map(|(role, name)| (*role, name.as_str()))
        .collect();
    assert_eq!(said, expected, "{html}");
}

#[test]
fn a_line_of_words_is_read_as_one() {
    check("<div>Saved</div>", &[(Role::Label, "Saved")]);
    check("<span>Saved</span>", &[(Role::Label, "Saved")]);
    check(
        "<div>Hello <b>dear <i>old</i></b> world!</div>",
        &[(Role::Label, "Hello dear old world!")],
    );
    check(
        "<div><span>One</span><span>Two</span></div>",
        &[(Role::Label, "One"), (Role::Label, "Two")],
    );
    check("Alone", &[(Role::Label, "Alone")]);
}

/// ARIA allows no name on a plain box, so its words are heard and the name isn't.
#[test]
fn a_name_that_is_not_allowed_hides_no_words() {
    check("<div aria-label=Close>x</div>", &[(Role::Label, "x")]);
    check(
        "<button id=b>Details</button><div aria-labelledby=b>Words</div>",
        &[(Role::Button, "Details"), (Role::Label, "Words")],
    );
}

#[test]
fn words_beside_something_else_are_read_by_themselves() {
    check(
        "<div>Press <button>Go</button> or <a href=x>read</a> on</div>",
        &[
            (Role::Label, "Press"),
            (Role::Button, "Go"),
            (Role::Label, "or"),
            (Role::Link, "read"),
            (Role::Label, "on"),
        ],
    );
    check(
        "<div>Title<div>Below</div></div>",
        &[(Role::Label, "Title"), (Role::Label, "Below")],
    );
    check(
        "<div>Size <span style='display:inline-block'>Big</span></div>",
        &[(Role::Label, "Size"), (Role::Label, "Big")],
    );
    check(
        "<div>Go <span tabindex=0>here</span></div>",
        &[(Role::Label, "Go"), (Role::Label, "here")],
    );
}

#[test]
fn what_a_control_says_is_read_once() {
    check(
        "<button><span>Open</span> file</button>",
        &[(Role::Button, "Open file")],
    );
    check(
        "<h2>Part <b>one</b></h2>",
        &[(Role::Heading { level: 2 }, "Part one")],
    );
    check(
        "<div role=slider aria-label=Volume><span>30</span></div>",
        &[(Role::Slider, "Volume")],
    );
    check("<label>Name</label>", &[(Role::Label, "Name")]);
    check(
        "<div role=grid aria-label=G><div role=row><div role=gridcell><span>1</span></div></div></div>",
        &[(Role::Grid, "G"), (Role::Row, "1"), (Role::GridCell, "1")],
    );
}

#[test]
fn what_only_holds_others_leaves_them_their_words() {
    check(
        "<div role=dialog aria-label=Settings>Choose <b>one</b><button>A</button></div>",
        &[
            (Role::Dialog, "Settings"),
            (Role::Label, "Choose"),
            (Role::Label, "one"),
            (Role::Button, "A"),
        ],
    );
    check(
        "<main>Words<nav aria-label=Site>More</nav></main>",
        &[
            (Role::Main, ""),
            (Role::Label, "Words"),
            (Role::Navigation, "Site"),
            (Role::Label, "More"),
        ],
    );
}

#[test]
fn an_item_that_takes_its_name_from_inside_says_it_once() {
    check(
        "<div role=tree><div role=treeitem aria-labelledby=l><span id=l>Fruit</span>\
         <div role=group><div role=treeitem aria-labelledby=m><span id=m>Pear</span></div></div>\
         </div></div>",
        &[
            (Role::Tree, ""),
            (Role::TreeItem, "Fruit"),
            (Role::Group, ""),
            (Role::TreeItem, "Pear"),
        ],
    );
    // A dialog that is named by its title is no item: the title is read in its place.
    check(
        "<div role=dialog aria-labelledby=t><span id=t>Title</span></div>",
        &[(Role::Dialog, "Title"), (Role::Label, "Title")],
    );
}

#[test]
fn nobody_reads_what_nobody_sees() {
    check("<div style='display:none'>Gone</div>", &[]);
    check("<div style='visibility:hidden'>Gone</div>", &[]);
    check("<div aria-hidden=true>Gone<b>too</b></div>", &[]);
    check("<div> \n\u{200b}\u{feff} </div>", &[]);
    check(
        "<div>Here <b aria-hidden=true>gone</b><i style='display:none'>gone</i></div>",
        &[(Role::Label, "Here")],
    );
    check(
        "<div style='display:contents'>Here</div>",
        &[(Role::Label, "Here")],
    );
}

#[test]
fn the_platforms_find_the_words() {
    let page = page("<div>Saved <button>Undo</button></div><p>Read <b>me</b></p>");
    let tree = page.consumed();
    let mut seen = Vec::new();
    let mut pending = vec![tree.state().root()];
    while let Some(node) = pending.pop() {
        let children: Vec<_> = node
            .filtered_children(accesskit_consumer::common_filter)
            .collect();
        pending.extend(children.into_iter().rev());
        seen.extend(node.label().or_else(|| node.value()));
    }
    assert!(
        seen.ends_with(&["Saved".into(), "Undo".into(), "Read me".into()]),
        "{seen:?}"
    );
}

/// Where the nodes with these names are, in lines of 130 pixels with square letters of 10.
fn painted<const N: usize>(body: &str, names: [&str; N]) -> [[f32; 4]; N] {
    let squares = include_bytes!("../../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf");
    let mut text = TextSystem::new();
    text.register_generic_font_bytes(squares.to_vec(), "monospace")
        .expect("a font");
    let html = format!("<html><body>{body}</body></html>");
    let dom = ScriptedDom::from_serialized_document(&html);
    let sheet = "body { margin: 0; font: 10px/1 monospace; } div { width: 130px; }";
    let set = StyleSet::cambium(&[sheet]);
    let device = Device::screen(400.0, 300.0);
    let styles = resolve_styles(&dom, &set, &device, &InteractionStates::default());
    let viewport = ViewportSizes::uniform(400.0, 300.0);
    let images = HashMap::new();
    let (_, layout) =
        layout_with_text_system(&dom, &styles, 400.0, 300.0, viewport, &mut text, &images)
            .expect("layout");
    let projection = document_a11y_projection(&dom, &layout, None, 0);
    names.map(|name| {
        let mut nodes = projection.nodes().iter();
        let node = nodes.find(|node| node.name.as_deref() == Some(name));
        let bounds = node.and_then(|node| node.bounds).expect(name);
        [bounds.x, bounds.y, bounds.width, bounds.height]
    })
}

#[test]
fn a_word_lies_where_it_is_painted() {
    let [saved, button, after] = painted(
        "<div style='position:relative;left:7px'>Saved <button>Undo</button> long ago</div>",
        ["Saved", "Undo", "long ago"],
    );
    let [x, y, width, height] = saved;
    assert_eq!(x, 7.0);
    assert!((50.0..=60.0).contains(&width), "{width}");
    assert!(
        (10.0..=12.0).contains(&height),
        "as high as its line: {height}"
    );
    assert_eq!(button[0], 67.0);
    assert!(
        button[1] <= y && y < button[1] + button[3],
        "on the same line"
    );
    // It goes on in the next line, so its box is as wide as both of its pieces.
    assert_eq!(after[0], 7.0);
    assert!(after[1] + after[3] > y + height, "{after:?}");
}

#[test]
fn a_link_lies_around_all_its_lines_and_blocks() {
    let [lines, block] = painted(
        "<div>See <a href=x>three four</a></div>\
         <a href=x title=Block><div style='height:40px'></div></a>",
        ["three four", "Block"],
    );
    let [x, _, width, height] = lines;
    assert_eq!(x, 0.0);
    assert!(width >= 90.0 && height >= 20.0, "two lines: {lines:?}");
    assert_eq!(block[3], 40.0);
    // The line breaks before and after a block are no line, so neither link has one below it.
    let [card, item, holder] = painted(
        "<div>\n<a href=x title=Card>\n<div style='height:20px'></div>\n\
         <span>\n<p style='margin:0;height:30px;width:200px'></p>\n</span>\n</a>\n</div>\
         <ul style='margin:0;padding:0'><li>\n<a href=x title=Item>\n<div style='height:40px'>\
         </div>\n</a>\n</li></ul>\
         <div style='display:contents' role=group title=Both>\
         <div style='height:10px'></div><div style='height:15px'></div></div>",
        ["Card", "Item", "Both"],
    );
    assert_eq!(card, [0.0, 0.0, 200.0, 50.0]);
    assert!(item[3] >= 40.0, "{item:?}");
    assert_eq!([holder[2], holder[3]], [130.0, 25.0]);
}

/// A link like a card, with line breaks between it and the blocks in it, has no box.
#[test]
fn an_element_without_a_box_is_there_with_what_it_holds() {
    use Role::{Button, Label, Link, List, ListItem, Paragraph};
    check(
        "<div>\n<a href=x>\n<div>Title</div>\n<p>Words</p>\n</a>\n</div>",
        &[(Link, "Title Words"), (Paragraph, "Words")],
    );
    check(
        "<button style='display:contents'>Go</button>",
        &[(Button, "Go")],
    );
    check("<button style='display:contents'></button>", &[]);
    check(
        "<ul style='display:contents'><li>One</li></ul>",
        &[(List, ""), (ListItem, "One")],
    );
    check(
        "<div>Go <span style='display:contents'>over</span> <b>here</b></div>",
        &[(Label, "Go over here")],
    );

    let mut page =
        page("<div><b id=t role=group aria-label=Both style='display:contents'></b></div>");
    assert!(page.find("t").is_none());
    let holder = by_id(&page.dom, "t");
    page.admitted(|dom| dom.set_inner_html(holder, "<button id=go>Go</button>"));
    assert_eq!(page.read("t").children, [page.id("go")]);
    assert_eq!(page.read("t").bounds, page.read("go").bounds);
    page.admitted(|dom| dom.set_inner_html(holder, ""));
    assert!(page.find("t").is_none());
}

#[test]
fn words_that_change_are_read_again() {
    let mut page =
        page("<div id=line>One</div><div id=mixed>Two <button>Go</button></div><p id=p>Three</p>");
    let text = |page: &Host, id: &str| {
        let holder = by_id(&page.dom, id);
        page.dom.dom_children(holder).next().expect("text")
    };
    let [line, mixed, paragraph] = ["line", "mixed", "p"].map(|id| text(&page, id));
    page.admitted(|dom| {
        dom.set_text(line, "Uno");
        dom.set_text(mixed, "Due ");
        dom.set_text(paragraph, "Tre");
    });
    let names: Vec<_> = spoken(&page).into_iter().map(|(_, name)| name).collect();
    assert_eq!(names, ["Uno", "Due", "Go", "Tre"]);
    // Words that come and go change what the line is. The page is read anew then.
    page.changed(|dom| dom.set_text(line, " "));
    let names: Vec<_> = spoken(&page).into_iter().map(|(_, name)| name).collect();
    assert_eq!(names, ["Due", "Go", "Tre"]);
    let holder = by_id(&page.dom, "mixed");
    page.changed(|dom| dom.set_attribute(holder, attr("style"), "visibility:hidden"));
    assert_eq!(spoken(&page).len(), 1);
}

#[test]
fn a_text_that_is_put_in_is_read() {
    let mut page = page("<div id=mixed><button>Go</button></div>");
    let holder = by_id(&page.dom, "mixed");
    page.admitted(|dom| {
        let text = dom.create_text(" on");
        dom.append_child(holder, text);
    });
    let names: Vec<_> = spoken(&page).into_iter().map(|(_, name)| name).collect();
    assert_eq!(names, ["Go", "on"]);
}

#[test]
fn what_moves_between_two_parts_that_are_read_anew_is_kept() {
    // The left one is a line of words afterwards, and the right one has a box only then.
    let left = "<div id=left>Words <b role=group id=moved>Moved</b></div>";
    let right = "<div>More<ul></ul><span id=right> </span></div>";
    for _ in 0..8 {
        let mut host = page(&format!("{left}{right}"));
        host.admitted(|dom| {
            let (moved, right) = (by_id(dom, "moved"), by_id(dom, "right"));
            dom.append_child(right, moved);
        });
    }
}

#[test]
fn hiding_an_element_without_a_box_takes_its_words_away() {
    let mut page = page("<div><button>Go</button><b id=part style='display:contents'>on</b></div>");
    let names = |page: &Host| -> Vec<_> { spoken(page).into_iter().map(|(_, n)| n).collect() };
    assert_eq!(names(&page), ["Go", "on"]);
    let part = by_id(&page.dom, "part");
    page.admitted(|dom| dom.set_attribute(part, attr("aria-hidden"), "true"));
    assert_eq!(names(&page), ["Go"]);
    page.admitted(|dom| dom.remove_attribute(part, attr("aria-hidden")));
    assert_eq!(names(&page), ["Go", "on"]);
}
