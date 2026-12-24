use super::*;

const LISTS: [&str; 5] = [
    "",
    "display: flex; flex-direction: column",
    "display: flex; flex-wrap: wrap",
    "display: grid; grid-template-columns: 1fr 1fr",
    "position: relative; overflow: hidden",
];

fn list(rows: &str, style: &str) -> Page {
    Page::new(&format!(
        "<html><body><div id=head>title</div><div id=body><div id=rows style=\"{style}\">{rows}</div>\
         </div><div id=foot>foot</div></body></html>"
    ))
}

fn matches(page: &mut Page, edit: impl FnOnce(&mut ScriptedDom)) {
    assert!(page.change(edit), "refused: {:?}", page.work.route);
    page.equals_a_full_layout();
}

fn remove(dom: &mut ScriptedDom, id: &str) {
    let row = by_id(dom, id);
    dom.remove(row);
}

#[test]
fn rows_enter_and_leave_every_kind_of_list() {
    for style in LISTS {
        let rows = (0..20).map(row_html).collect::<String>();
        let mut page = list(&rows, style);
        for before in [Some("r0"), Some("r9"), None] {
            let id = before.unwrap_or("end");
            matches(&mut page, |dom| add_row(dom, &format!("n-{id}"), before));
            assert_eq!(page.work.splice_refusal, None, "{style}");
        }
        for id in ["r0", "r9", "n-end"] {
            matches(&mut page, |dom| remove(dom, id));
            assert_eq!(page.work.splice_refusal, None, "{style}");
        }
        matches(&mut page, |dom| {
            remove(dom, "r3");
            remove(dom, "r4");
            add_row(dom, "n1", Some("r5"));
            add_row(dom, "n2", Some("r12"));
        });
    }
}

#[test]
fn a_list_can_be_emptied_and_filled_again() {
    for style in LISTS {
        let mut page = list(&row_html(0), style);
        matches(&mut page, |dom| add_row(dom, "n1", None));
        matches(&mut page, |dom| {
            remove(dom, "r0");
            remove(dom, "n1");
        });
        matches(&mut page, |dom| add_row(dom, "n2", None));
    }
}

#[test]
fn rows_among_text_floats_and_table_parts() {
    let others = [
        "loose text",
        "<span>inline</span>",
        "<div style=\"float: left\">float</div>",
        "<div style=\"position: absolute\">out</div>",
        "<div style=\"display: table-row\">part</div>",
        "<div style=\"display: list-item\">item</div>",
        "<div style=\"display: contents\"><div class=row>inner</div></div>",
    ];
    for style in LISTS {
        for other in others {
            let mut page = list(&format!("{}{other}{}", row_html(0), row_html(1)), style);
            // Table parts may still take the full layout.
            for edit in [
                (&|dom: &mut ScriptedDom| add_row(dom, "n1", Some("r1"))) as &dyn Fn(&mut _),
                &|dom| remove(dom, "r0"),
                &|dom| remove(dom, "r1"),
                &|dom| remove(dom, "n1"),
            ] {
                if !page.change(edit) {
                    (page.styles, page.layout) =
                        fresh_layout(&page.dom, &page.sheets, &mut page.text);
                }
                page.equals_a_full_layout();
            }
        }
    }
}
