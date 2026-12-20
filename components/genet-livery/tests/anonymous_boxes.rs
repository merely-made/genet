use genet_livery::{
    BoxOrigin, Device, InteractionStates, PseudoElement, StyleSet, layout, resolve_styles,
};
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind};

fn find(
    dom: &StaticDocument,
    node: <StaticDocument as LayoutDom>::NodeId,
    needle: &str,
) -> Option<<StaticDocument as LayoutDom>::NodeId> {
    if dom.kind(node) == NodeKind::Element
        && dom.attribute(node, &Namespace::from(""), &LocalName::from("id")) == Some(needle)
    {
        return Some(node);
    }
    dom.dom_children(node)
        .find_map(|child| find(dom, child, needle))
}

fn origins(html: &str, css: &str, ids: &[&str]) -> Vec<(f32, f32)> {
    let document = StaticDocument::parse(html);
    let styles = resolve_styles(
        &document,
        &StyleSet::cambium(&[css]),
        &Device::screen(800.0, 600.0),
        &InteractionStates::default(),
    );
    let fragments = layout(&document, &styles, 800.0, 600.0).expect("layout");
    ids.iter()
        .map(|name| {
            let id = find(&document, document.document(), name).expect(name);
            let fragment = fragments
                .get(id)
                .map(|fragment| fragment.physical_rect())
                .unwrap_or_default();
            (fragment.x, fragment.y)
        })
        .collect()
}

#[test]
fn live_layout_exposes_buckram_box_and_fragment_identity() {
    let document = StaticDocument::parse(
        "<html><body><div id=\"parent\"><div id=\"child\">child</div></div></body></html>",
    );
    let styles = resolve_styles(
        &document,
        &StyleSet::cambium(&[]),
        &Device::screen(800.0, 600.0),
        &InteractionStates::default(),
    );
    let layout = layout(&document, &styles, 800.0, 600.0).expect("layout");
    let parent_node = find(&document, document.document(), "parent").expect("parent");
    let child_node = find(&document, document.document(), "child").expect("child");
    let parent_box = layout
        .boxes()
        .principal_box(parent_node)
        .expect("parent box");
    let child_box = layout.boxes().principal_box(child_node).expect("child box");

    assert_eq!(layout.boxes()[child_box].parent(), Some(parent_box));

    let parent_fragment = layout
        .fragments_for_node(parent_node)
        .next()
        .expect("parent fragment");
    let child_fragment = layout
        .fragments_for_node(child_node)
        .next()
        .expect("child fragment");
    assert_eq!(parent_fragment.box_id(), parent_box);
    assert_eq!(child_fragment.box_id(), child_box);
    assert_eq!(child_fragment.parent(), Some(parent_fragment.id()));
    assert_eq!(
        child_fragment.containing_fragment(),
        Some(parent_fragment.id())
    );
    assert_eq!(
        layout.fragments().fragment_ids_for_box(child_box),
        &[child_fragment.id()]
    );
}

#[test]
fn display_contents_has_no_principal_box_and_promotes_its_child() {
    let document = StaticDocument::parse(
        "<html><body id=\"body\"><div id=\"contents\"><span id=\"child\">child</span></div></body></html>",
    );
    let styles = resolve_styles(
        &document,
        &StyleSet::cambium(&["#contents { display: contents; }"]),
        &Device::screen(800.0, 600.0),
        &InteractionStates::default(),
    );
    let layout = layout(&document, &styles, 800.0, 600.0).expect("layout");
    let body = find(&document, document.document(), "body").expect("body");
    let contents = find(&document, document.document(), "contents").expect("contents");
    let child = find(&document, document.document(), "child").expect("child");
    let body_box = layout.boxes().principal_box(body).expect("body box");
    let child_box = layout.boxes().principal_box(child).expect("child box");

    assert_eq!(layout.boxes().principal_box(contents), None);
    assert!(layout.boxes().boxes_for_node(contents).is_empty());
    assert_eq!(layout.boxes()[child_box].parent(), Some(body_box));
}

#[test]
fn list_item_generates_a_marker_box_with_owner_provenance() {
    let document =
        StaticDocument::parse("<html><body><ul><li id=\"item\">item</li></ul></body></html>");
    let styles = resolve_styles(
        &document,
        &StyleSet::cambium(&[]),
        &Device::screen(800.0, 600.0),
        &InteractionStates::default(),
    );
    let layout = layout(&document, &styles, 800.0, 600.0).expect("layout");
    let item = find(&document, document.document(), "item").expect("item");

    assert!(layout.boxes().boxes_for_node(item).iter().any(|box_id| {
        layout.boxes()[*box_id].origin
            == BoxOrigin::Pseudo {
                owner: item,
                pseudo: PseudoElement::Marker,
            }
    }));
}

#[test]
fn inline_split_around_block_produces_continuation_boxes_and_fragments() {
    let document = StaticDocument::parse(
        "<html><body><div><span id=\"split\">before<div id=\"block\">block</div>after</span></div></body></html>",
    );
    let styles = resolve_styles(
        &document,
        &StyleSet::cambium(&["#split { display: inline; } #block { display: block; }"]),
        &Device::screen(800.0, 600.0),
        &InteractionStates::default(),
    );
    let layout = layout(&document, &styles, 800.0, 600.0).expect("layout");
    let split = find(&document, document.document(), "split").expect("split");
    let boxes = layout.boxes().boxes_for_node(split);

    assert_eq!(boxes.len(), 2);
    assert_eq!(layout.boxes().principal_box(split), Some(boxes[0]));
    assert!(
        layout.fragments_for_node(split).count() >= 2,
        "both inline continuation boxes must produce fragments"
    );
}

const SPACED: &str = r#"<html><body><div id="box">
        <div id="a">A</div>
        <div id="b">B</div>
        <div id="c">C</div>
        <div id="d">D</div>
      </div></body></html>"#;

const TIGHT: &str = r#"<html><body><div id="box"><div id="a">A</div><div id="b">B</div><div id="c">C</div><div id="d">D</div></div></body></html>"#;

const IDS: [&str; 4] = ["a", "b", "c", "d"];

#[test]
fn whitespace_between_grid_items_generates_no_item() {
    let css = "#box { display: grid; \
               grid-template-rows: 50px 50px; grid-template-columns: 100px 100px; \
               align-items: start; justify-items: start; \
               width: 200px; height: 100px; }";
    let spaced = origins(SPACED, css, &IDS);
    assert_eq!(
        spaced,
        origins(TIGHT, css, &IDS),
        "indentation changed grid placement",
    );
    assert_eq!(
        spaced,
        vec![(8.0, 8.0), (108.0, 8.0), (8.0, 58.0), (108.0, 58.0)],
    );
}

#[test]
fn whitespace_between_flex_items_generates_no_item() {
    let css = "#box { display: flex; width: 400px; } #box > div { width: 100px; }";
    let spaced = origins(SPACED, css, &IDS);
    assert_eq!(
        spaced,
        origins(TIGHT, css, &IDS),
        "indentation changed flex placement",
    );
    assert_eq!(
        spaced,
        vec![(8.0, 8.0), (108.0, 8.0), (208.0, 8.0), (308.0, 8.0)],
    );
}

#[test]
fn preserved_whitespace_still_generates_its_box() {
    let css = "#box { display: grid; grid-template-columns: 50px 50px; \
               white-space: pre; width: 100px; }";
    let spaced = origins(SPACED, css, &IDS);
    let tight = origins(TIGHT, css, &IDS);
    assert_ne!(
        spaced, tight,
        "preserved whitespace must still occupy a grid cell",
    );
}

#[test]
fn a_no_break_space_still_generates_a_line_box() {
    let css = "#box { display: grid; grid-template-columns: 100px; } \
               #a { background: red; }";
    let with_nbsp = "<html><body><div id=\"box\">\
                     <div id=\"a\">\u{a0}</div></div></body></html>";
    let with_space = "<html><body><div id=\"box\">\
                      <div id=\"a\"> </div></div></body></html>";
    let heights = |html: &str| {
        let document = StaticDocument::parse(html);
        let styles = resolve_styles(
            &document,
            &StyleSet::cambium(&[css]),
            &Device::screen(800.0, 600.0),
            &InteractionStates::default(),
        );
        let fragments = layout(&document, &styles, 800.0, 600.0).expect("layout");
        let id = find(&document, document.document(), "a").expect("a");
        fragments
            .get(id)
            .map(|fragment| fragment.physical_rect())
            .unwrap_or_default()
            .height
    };
    assert!(
        heights(with_nbsp) > 0.0,
        "a no-break space must generate a line box",
    );
    assert_eq!(
        heights(with_space),
        0.0,
        "an ordinary space between blocks collapses away",
    );
}

#[test]
fn block_flow_whitespace_does_not_change_sibling_placement() {
    let css = "#box { display: block; width: 200px; }";
    let spaced = origins(SPACED, css, &IDS);
    let tight = origins(TIGHT, css, &IDS);
    assert_eq!(
        spaced, tight,
        "block flow stacks its children the same either way",
    );
}

#[test]
fn table_grid_places_cells_from_buckram_tracks() {
    let html = "<html><body><table id=\"t\">        <tr><td id=\"a\">a</td><td id=\"b\">b</td></tr>        <tr><td id=\"c\">c</td><td id=\"d\">d</td></tr>        </table></body></html>";
    let css = "td { width: 40px; height: 20px; padding: 0; }";
    let cells = origins(html, css, &["a", "b", "c", "d"]);
    let [(ax, ay), (bx, by), (cx, cy), (dx, dy)] = [cells[0], cells[1], cells[2], cells[3]];
    assert_eq!(ay, by, "the first row shares one y");
    assert_eq!(cy, dy, "the second row shares one y");
    assert_eq!(ax, cx, "the first column shares one x");
    assert_eq!(bx, dx, "the second column shares one x");
    assert!(bx > ax, "the second column sits right of the first");
    assert!(cy > ay, "the second row sits below the first");
}

#[test]
fn fixed_table_layout_sizes_columns_from_the_first_row() {
    let html = "<html><body><table id=\"t\">        <tr><td id=\"a\"></td><td id=\"b\">A01</td><td id=\"c\"></td></tr>        </table></body></html>";
    let css = "table { table-layout: fixed; width: 400px; border-spacing: 0; }                td { padding: 0 60px; border: none; }                td#b { width: 80px; }";
    let cells = origins(html, css, &["a", "b", "c"]);
    let (ax, _) = cells[0];
    let (bx, _) = cells[1];
    let (cx, _) = cells[2];
    assert_eq!(bx - ax, 100.0, "the first auto column takes half the slack");
    assert_eq!(cx - bx, 200.0, "the sized cell establishes a 200px column");
}

#[test]
fn auto_table_layout_does_not_use_the_fixed_algorithm() {
    let html = "<html><body><table id=\"t\">        <tr><td id=\"a\"></td><td id=\"b\">A01</td><td id=\"c\"></td></tr>        </table></body></html>";
    let css = "table { width: 400px; border-spacing: 0; }                td { padding: 0 60px; border: none; }                td#b { width: 80px; }";
    let cells = origins(html, css, &["a", "b", "c"]);
    assert_ne!(
        cells[1].0 - cells[0].0,
        100.0,
        "auto tables must not take the fixed column widths",
    );
}
