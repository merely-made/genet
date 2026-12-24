use super::*;

const ROOT: &str = "width: 200px; height: 80px;";

fn page(style: &str) -> Page {
    let rows = (0..4).map(row_html).collect::<String>();
    let page = Page::new(&format!(
        "<html id=body style=\"{ROOT}{style}\"><body><div id=rows>{rows}</div></body></html>"
    ));
    let outermost = page
        .dom
        .dom_children(page.dom.document())
        .collect::<Vec<_>>();
    assert_eq!(outermost, [by_id(&page.dom, "body")]);
    page
}

fn restyle(page: &mut Page, id: &str, style: &str) {
    if !page.change(|dom| {
        dom.set_attribute(by_id(dom, id), attr("style"), &format!("{ROOT}{style}"));
    }) {
        (page.styles, page.layout) = fresh_layout(&page.dom, &page.sheets, &mut page.text);
        page.caught_up = None;
    }
    page.equals_a_full_layout();
}

#[test]
fn a_restyled_outermost_box_leaves_its_overflow_to_the_window() {
    for overflow in ["hidden", "clip", "auto", "scroll"] {
        let clipped = format!("overflow: {overflow};");
        let mut page = page(&clipped);
        assert!(page.change(|dom| {
            let style = format!("{ROOT}{clipped} color: red;");
            dom.set_attribute(by_id(dom, "body"), attr("style"), &style);
        }));
        page.equals_a_full_layout();
        for style in ["", &clipped, "overflow-x: hidden;", "display: none;", ""] {
            restyle(&mut page, "body", style);
        }
    }
}

#[test]
fn text_in_a_clipped_outermost_box_is_still_laid_out_alone() {
    let mut page = page("overflow: hidden;");
    page.holds(20, |dom| set_text(dom, "r0", "abcde "));
}

#[test]
fn a_second_outermost_box_gives_the_first_its_overflow_back() {
    let mut page = page("overflow: hidden;");
    let settle = |page: &mut Page, edit: fn(&mut ScriptedDom)| {
        if !page.change(edit) {
            (page.styles, page.layout) = fresh_layout(&page.dom, &page.sheets, &mut page.text);
            page.caught_up = None;
        }
        page.equals_a_full_layout();
    };
    settle(&mut page, |dom| {
        let name = QualName::new(None, Namespace::from(""), LocalName::from("div"));
        let second = dom.create_element(name);
        dom.set_attribute(second, attr("id"), "second");
        dom.append_child(dom.document(), second);
    });
    settle(&mut page, |dom| {
        let second = by_id(dom, "second");
        dom.remove(second);
    });
}
