use genet_livery::{Device, InteractionStates, StyleSet, layout, resolve_styles};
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

fn rects(html: &str, ids: &[&str]) -> Vec<(f32, f32, f32, f32)> {
    let document = StaticDocument::parse(html);
    let styles = resolve_styles(
        &document,
        &StyleSet::cambium(&[]),
        &Device::screen(800.0, 600.0),
        &InteractionStates::default(),
    );
    let fragments = layout(&document, &styles, 800.0, 600.0).expect("layout");
    ids.iter()
        .map(|name| {
            let id = find(&document, document.document(), name).expect(name);
            let rect = fragments
                .get(id)
                .map(|fragment| fragment.physical_rect())
                .unwrap_or_else(|| panic!("{name} has a fragment"));
            (rect.x, rect.y, rect.width, rect.height)
        })
        .collect()
}

#[test]
fn a_table_under_nested_blocks_starts_at_their_top() {
    let html = "<html><body style=\"margin:0\">\
        <div id=\"outer\"><div id=\"inner\">\
          <table id=\"table\" style=\"border-collapse:collapse\"><tbody>\
            <tr><td style=\"padding:0\"><div style=\"width:50px; height:20px\"></div></td></tr>\
          </tbody></table>\
        </div><div id=\"after\" style=\"height:10px\"></div></div>\
        </body></html>";
    let got = rects(html, &["outer", "inner", "table", "after"]);
    let (_outer, inner, table, after) = (got[0], got[1], got[2], got[3]);
    assert_eq!(
        table.1, inner.1,
        "the table starts at its parent's top {table:?}"
    );
    assert_eq!(table.3, 20.0, "{table:?}");
    assert_eq!(
        after.1,
        table.1 + 20.0,
        "the sibling follows the table {after:?}"
    );
}

#[test]
fn an_auto_margin_table_is_centered_by_its_grid_width() {
    let html = "<html><body style=\"margin:0\">\
        <div id=\"host\" style=\"width:400px\">\
          <table id=\"table\" style=\"margin:0 auto; border-collapse:collapse\"><tbody>\
            <tr><td style=\"padding:0\"><div style=\"width:100px; height:20px\"></div></td></tr>\
          </tbody></table>\
        </div></body></html>";
    let got = rects(html, &["host", "table"]);
    let (host, table) = (got[0], got[1]);
    assert_eq!(
        table.2, 100.0,
        "the wrapper takes the grid's width {table:?}"
    );
    assert_eq!(
        table.0,
        host.0 + 150.0,
        "auto margins split the remaining 300px {table:?}"
    );
}

#[test]
fn a_caption_is_as_wide_as_the_table_wrapper() {
    let html = "<html><body style=\"margin:0\">\
        <table id=\"table\" style=\"border-collapse:collapse\">\
          <caption id=\"caption\" style=\"margin:0; padding:0; text-align:left\">c</caption>\
          <tbody><tr><td style=\"padding:0\"><div style=\"width:100px; height:20px\"></div></td></tr></tbody>\
        </table></body></html>";
    let got = rects(html, &["table", "caption"]);
    let (table, caption) = (got[0], got[1]);
    assert_eq!(table.2, 100.0, "{table:?}");
    assert_eq!(caption.2, 100.0, "{caption:?}");
}

#[test]
fn the_margins_of_a_flow_root_collapse_with_its_siblings() {
    let html = "<html><body style=\"margin:0\">\
        <div id=\"before\" style=\"height:40px; margin-bottom:30px\"></div>\
        <div id=\"root\" style=\"display:flow-root; margin-top:10px; margin-bottom:20px\">\
          <div style=\"width:min-content; height:30px\">x</div>\
        </div>\
        <div id=\"after\" style=\"height:10px\"></div>\
        </body></html>";
    let got = rects(html, &["before", "root", "after"]);
    let (before, root, after) = (got[0], got[1], got[2]);
    assert_eq!(before.1, 0.0, "{before:?}");
    assert_eq!(root.1, 70.0, "40px + max(30px, 10px) {root:?}");
    assert_eq!(root.3, 30.0, "{root:?}");
    assert_eq!(after.1, 120.0, "70px + 30px + 20px {after:?}");
}
