use document_session_api::DocumentA11yCount::{self, Known, Unknown};
use layout_dom_api::LayoutDomMut;

use super::session_tests::Host;
use super::table_fixture::{attr, by_id};
use super::test_page::page;

/// Level, position and size of an item, zero where there is none.
fn place(page: &Host, id: &str) -> [u32; 3] {
    let set = page.read(id).set;
    let size = match set.size {
        Some(Known(size)) => size,
        _ => 0,
    };
    [set.level.unwrap_or(0), set.position.unwrap_or(0), size]
}

fn places<const N: usize>(page: &Host, ids: [&str; N]) -> [[u32; 3]; N] {
    ids.map(|id| place(page, id))
}

fn holds(page: &Host, id: &str) -> Option<DocumentA11yCount> {
    page.read(id).set.holds
}

#[test]
fn options_are_counted_in_their_list_and_its_groups() {
    let page = page(
        "<div role=listbox id=list><div role=option id=a>A</div>\
         <div><div><div role=option id=b>B</div></div></div><div role=option id=c>C</div></div>\
         <div role=listbox id=grouped><div role=group id=g><div role=option id=d>D</div>\
         <div role=option id=e>E</div></div><div role=option id=f>F</div></div>",
    );
    assert_eq!(
        places(&page, ["a", "b", "c"]),
        [[0, 1, 3], [0, 2, 3], [0, 3, 3]]
    );
    assert_eq!(
        places(&page, ["d", "e", "f"]),
        [[0, 1, 2], [0, 2, 2], [0, 1, 1]]
    );
    assert_eq!(holds(&page, "list"), Some(Known(3)));
    assert_eq!(
        (holds(&page, "g"), holds(&page, "grouped")),
        (Some(Known(2)), Some(Known(1)))
    );
}

#[test]
fn a_menu_counts_what_can_be_chosen() {
    let page = page(
        "<div role=menu id=menu><div role=menuitem id=a>Open</div>\
         <div role=separator></div><div role=menuitemcheckbox id=b>Wrap</div>\
         <div role=menuitemradio id=c>Large</div></div>",
    );
    assert_eq!(
        places(&page, ["a", "b", "c"]),
        [[0, 1, 3], [0, 2, 3], [0, 3, 3]]
    );
}

#[test]
fn radio_buttons_are_counted_in_their_group_only() {
    let page = page(
        "<div role=radiogroup id=group><label><span role=radio id=a></span>A</label>\
         <p><span role=radio id=b></span>B</p></div><span role=radio id=c>C</span>",
    );
    assert_eq!(
        places(&page, ["a", "b", "c"]),
        [[0, 1, 2], [0, 2, 2], [0, 0, 0]]
    );
    assert_eq!(holds(&page, "group"), Some(Known(2)));
}

#[test]
fn tabs_list_items_and_articles() {
    let page = page(
        "<div role=tablist><div role=tab id=a>A</div><div role=tab id=b>B</div></div>\
         <ul id=list><li id=c>C</li><li id=d><ul id=inner><li id=e>E</li></ul></li></ul>\
         <div role=feed><article id=f>F</article></div><article id=g>G</article>",
    );
    assert_eq!(places(&page, ["a", "b"]), [[0, 1, 2], [0, 2, 2]]);
    assert_eq!(
        places(&page, ["c", "d", "e"]),
        [[0, 1, 2], [0, 2, 2], [0, 1, 1]]
    );
    assert_eq!(places(&page, ["f", "g"]), [[0, 1, 1], [0, 0, 0]]);
}

#[test]
fn a_tree_is_counted_level_by_level() {
    let page = page(
        "<div role=tree><div role=treeitem id=a>A<div role=group><div role=treeitem id=b>B</div>\
         <div role=treeitem id=c>C<div role=group><div role=treeitem id=d>D</div></div></div>\
         </div></div><div role=treeitem id=e>E</div></div>\
         <div role=tree><div role=treeitem id=f>F</div><div role=group>\
         <div role=treeitem id=g>G</div></div><div role=treeitem id=h>H</div></div>",
    );
    assert_eq!(places(&page, ["a", "e"]), [[1, 1, 2], [1, 2, 2]]);
    assert_eq!(
        places(&page, ["b", "c", "d"]),
        [[2, 1, 2], [2, 2, 2], [3, 1, 1]]
    );
    assert_eq!(
        places(&page, ["f", "g", "h"]),
        [[1, 1, 2], [2, 1, 1], [1, 2, 2]]
    );
}

#[test]
fn a_flat_tree_goes_by_the_levels_it_says() {
    let page = page(
        "<div role=tree id=tree><div role=treeitem aria-level=1 id=a>A</div>\
         <div role=treeitem aria-level=2 id=b>B</div><div role=treeitem aria-level=3 id=c>C</div>\
         <div role=treeitem aria-level=2 id=d>D</div><div role=treeitem aria-level=1 id=e>E</div>\
         <div role=treeitem aria-level=2 id=f>F</div></div>",
    );
    assert_eq!(places(&page, ["a", "e"]), [[1, 1, 2], [1, 2, 2]]);
    assert_eq!(
        places(&page, ["b", "c", "d"]),
        [[2, 1, 2], [3, 1, 1], [2, 2, 2]]
    );
    assert_eq!(place(&page, "f"), [2, 1, 1]);
    assert_eq!(
        holds(&page, "tree"),
        None,
        "its items don't agree on a size"
    );
}

#[test]
fn rows_of_a_tree_that_are_all_there() {
    let rows = "<div role=rowgroup><div role=row aria-level=1 id=a><div role=gridcell>1</div></div>\
        <div role=row aria-level=2 id=b><div role=gridcell>2</div></div>\
        <div role=row aria-level=1 id=c><div role=gridcell>3</div></div></div>";
    let page_of = |attributes| page(&format!("<div {attributes}>{rows}</div>"));
    let tree = page_of("role=treegrid");
    assert_eq!(
        places(&tree, ["a", "b", "c"]),
        [[1, 1, 2], [2, 1, 1], [1, 2, 2]]
    );
    let part = page_of("role=treegrid aria-rowcount=900");
    assert_eq!(
        places(&part, ["a", "b", "c"]),
        [[1, 0, 0], [2, 0, 0], [1, 0, 0]]
    );
    let grid = page_of("role=grid");
    assert_eq!(
        places(&grid, ["a", "b", "c"]),
        [[1, 0, 0], [2, 0, 0], [1, 0, 0]]
    );
}

#[test]
fn an_author_who_counts_counts_alone() {
    let page = page(
        "<div role=listbox id=some><div role=option aria-posinset=41 aria-setsize=90 id=a>A</div>\
         <div role=option id=b>B</div></div>\
         <div role=listbox id=all><div role=option aria-posinset=5 aria-setsize=-1 id=c>C</div>\
         <div role=option aria-posinset=0 aria-setsize=-1 id=d>D</div></div>\
         <div role=listbox id=agreed><div role=option aria-posinset=7 aria-setsize=20 id=e>E</div>\
         <div role=option aria-posinset=8 aria-setsize=20 id=f>F</div></div>",
    );
    assert_eq!(places(&page, ["a", "b"]), [[0, 41, 90], [0, 0, 0]]);
    assert_eq!(holds(&page, "some"), None);
    assert_eq!(places(&page, ["c", "d"]), [[0, 5, 0], [0, 1, 0]]);
    assert_eq!(holds(&page, "all"), Some(Unknown));
    assert_eq!(places(&page, ["e", "f"]), [[0, 7, 20], [0, 8, 20]]);
    assert_eq!(holds(&page, "agreed"), Some(Known(20)));
}

#[test]
fn a_heading_keeps_its_level_to_itself() {
    let page = page("<div role=heading aria-level=4 id=h>Title</div>");
    assert_eq!(place(&page, "h"), [0, 0, 0]);
    assert_eq!(page.native("h").level(), Some(3));
}

#[test]
fn the_platforms_read_place_size_and_level() {
    let page = page(
        "<div role=tree><div role=treeitem id=a>A<div role=group><div role=treeitem id=b>B</div>\
         <div role=treeitem id=c>C</div></div></div></div>",
    );
    let tree = page.consumed();
    let state = tree.state();
    let all = |_: &accesskit_consumer::NodeRef<'_>| accesskit_consumer::FilterResult::Include;
    let node = state.root().children().flat_map(descendants);
    let c = node
        .filter(|node| node.label().as_deref() == Some("C"))
        .last()
        .expect("the last item");
    assert_eq!(c.position_in_set(), Some(1));
    assert_eq!(c.size_of_set_from_container(&all), Some(2));
    assert_eq!(c.level(), Some(1));
}

fn descendants(node: accesskit_consumer::NodeRef<'_>) -> Vec<accesskit_consumer::NodeRef<'_>> {
    let mut all = vec![node];
    all.extend(node.children().flat_map(descendants));
    all
}

#[test]
fn an_item_that_comes_or_goes_moves_the_others() {
    let mut page = page(
        "<div role=listbox id=list><div role=option id=a>A</div><div role=option id=b>B</div>\
         <div role=option id=c>C</div></div>",
    );
    let b = by_id(&page.dom, "b");
    page.admitted(|dom| dom.remove(b));
    assert_eq!(places(&page, ["a", "c"]), [[0, 1, 2], [0, 2, 2]]);
    let c = by_id(&page.dom, "c");
    page.admitted(|dom| dom.set_attribute(c, attr("aria-posinset"), "9"));
    assert_eq!(places(&page, ["a", "c"]), [[0, 0, 0], [0, 9, 0]]);
    page.admitted(|dom| dom.remove_attribute(c, attr("aria-posinset")));
    assert_eq!(places(&page, ["a", "c"]), [[0, 1, 2], [0, 2, 2]]);
}
