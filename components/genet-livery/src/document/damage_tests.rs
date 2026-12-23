use super::damage::normalize_damage_roots;
use super::*;
use genet_scripted_dom::{NodeId, ScriptedDom};
use layout_dom_api::{LayoutDomMut, QualName};

const SHEET: &str =
    "html, body { margin: 0; } #stage { position: relative; width: 200px; height: 200px; }
    .fc { position: absolute; left: 0; top: 0; width: 40px; height: 40px; }";

fn attr(name: &str) -> QualName {
    QualName::new(None, Namespace::from(""), LocalName::from(name))
}

fn by_id(dom: &ScriptedDom, id: &str) -> NodeId {
    find_id(dom, dom.document(), id).expect("fixture node")
}

fn fixture() -> LiveryDocument<ScriptedDom> {
    let mut dom = ScriptedDom::from_serialized_document(
        "<html><body><div id=stage>\
         <div id=outer class=fc><div id=inner class=fc><div id=leaf class=fc></div></div><p id=plain>x</p></div>\
         <div id=s1 class=fc></div><div id=s2 class=fc><b id=s2kid>y</b></div><div id=s3 class=fc></div>\
         </div></body></html>",
    );
    dom.drain_mutations(&mut Vec::new());
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[SHEET]),
        Device::screen(200.0, 200.0),
    );
    document.frame(200, 200).expect("initial frame");
    document
}

fn insert_one_at_a_time(dom: &ScriptedDom, roots: &mut Vec<NodeId>, candidate: NodeId) {
    let is_ancestor = |ancestor: NodeId, node: NodeId| {
        std::iter::successors(Some(node), |id| dom.parent(*id)).any(|id| id == ancestor)
    };
    if roots.iter().any(|root| is_ancestor(*root, candidate)) {
        return;
    }
    roots.retain(|root| !is_ancestor(candidate, *root));
    roots.push(candidate);
}

fn reference(dom: &ScriptedDom, candidates: &[NodeId]) -> Vec<NodeId> {
    let mut roots = Vec::new();
    for candidate in candidates {
        insert_one_at_a_time(dom, &mut roots, *candidate);
    }
    roots
}

fn permutations(items: &[NodeId]) -> Vec<Vec<NodeId>> {
    if items.len() <= 1 {
        return vec![items.to_vec()];
    }
    let mut all = Vec::new();
    for index in 0..items.len() {
        let mut rest = items.to_vec();
        let head = rest.remove(index);
        for mut tail in permutations(&rest) {
            tail.insert(0, head);
            all.push(tail);
        }
    }
    all
}

#[test]
fn normalized_roots_match_one_at_a_time_insertion_in_every_order() {
    let document = fixture();
    let dom = document.dom();
    let names = ["outer", "inner", "leaf", "s1", "s2", "plain"];
    let nodes: Vec<_> = names.iter().map(|name| by_id(dom, name)).collect();
    let mut checked = 0;
    for order in permutations(&nodes) {
        for extra in [None, Some(order[0]), Some(dom.document())] {
            let candidates: Vec<_> = order.iter().copied().chain(extra).collect();
            let mut actual = candidates.clone();
            normalize_damage_roots(dom, &mut actual);
            assert_eq!(actual, reference(dom, &candidates), "{candidates:?}");
            checked += 1;
        }
    }
    assert_eq!(checked, 720 * 3);
}

#[test]
fn batch_damage_keeps_ancestor_and_drops_descendant_roots() {
    let mut document = fixture();
    let leaf = by_id(document.dom(), "leaf");
    let inner = by_id(document.dom(), "inner");
    let s2 = by_id(document.dom(), "s2");
    let s2kid = by_id(document.dom(), "s2kid");
    document.mutate_dom(|dom| {
        dom.set_attribute(leaf, attr("style"), "left: 1px");
        dom.set_attribute(inner, attr("style"), "left: 2px");
        dom.set_attribute(s2kid, attr("style"), "color: red");
        dom.set_attribute(s2, attr("style"), "left: 3px");
    });
    let damage = document.last_layout_damage().expect("damage");
    assert!(!damage.full_document);
    assert_eq!(damage.roots, vec![inner, s2]);
}

#[test]
fn pending_batches_merge_and_removal_damages_the_former_parent() {
    let mut document = fixture();
    let (leaf, inner, s1, s2, s3) = {
        let dom = document.dom();
        (
            by_id(dom, "leaf"),
            by_id(dom, "inner"),
            by_id(dom, "s1"),
            by_id(dom, "s2"),
            by_id(dom, "s3"),
        )
    };
    document.mutate_dom(|dom| {
        dom.set_attribute(leaf, attr("style"), "left: 1px");
        dom.set_attribute(s1, attr("style"), "left: 1px");
        dom.set_attribute(s3, attr("style"), "left: 1px");
    });
    assert_eq!(
        document.last_layout_damage().unwrap().roots,
        vec![leaf, s1, s3]
    );

    let stage = by_id(document.dom(), "stage");
    document.mutate_dom(|dom| {
        dom.remove_child(s1);
        dom.set_attribute(inner, attr("style"), "left: 2px");
        dom.set_attribute(s2, attr("style"), "left: 2px");
    });
    assert_eq!(
        document.last_layout_damage().unwrap().roots,
        vec![s1, stage]
    );
}

/// Moves every box, retitles the first `named`, and compares with a fresh document.
fn labels_changed_while_boxes_move(named: usize, edit_text: bool) -> u64 {
    const LABELS: &str = "html, body { margin: 0; } \
        #stage { position: relative; width: 200px; height: 200px; } \
        .box { position: absolute; left: 0; top: 0; width: 20px; height: 20px; background-color: rgb(1, 2, 3); } \
        .round { position: absolute; left: 0; top: 0; width: 20px; height: 20px; background-color: rgb(4, 5, 6); border-radius: 10px; } \
        .label { position: absolute; left: 0; top: 100%; width: 60px; height: 12px; overflow: hidden; }";
    let style = |x: usize| format!("transform: translate({x}px, 0px) scale(1); z-index: {x};");
    let page = |shift: usize, renamed: usize| {
        let boxes = (0..6).map(|index| {
            let class = if index < renamed { "round" } else { "box" };
            let label = if index < renamed { "New name" } else { "Old" };
            let style = style(index * 25 + shift);
            format!("<div class={class} style=\"{style}\"><div class=label>{label}</div></div>")
        });
        let boxes: String = boxes.collect();
        let page = format!("<html><body><div id=stage>{boxes}</div></body></html>");
        let mut dom = ScriptedDom::from_serialized_document(&page);
        dom.drain_mutations(&mut Vec::new());
        let sheet = StyleSet::cambium(&[LABELS]);
        LiveryDocument::new(dom, sheet, Device::screen(200.0, 200.0))
    };
    let mut document = page(0, 0);
    document.frame(200, 200).expect("initial frame");
    let before = document.retained_root_relayout_generation;
    let boxes: Vec<_> = {
        let dom = document.dom();
        dom.flat_children(by_id(dom, "stage")).collect()
    };
    document.mutate_dom(|dom| {
        for (index, node) in boxes.iter().enumerate() {
            dom.set_attribute(*node, attr("style"), &style(index * 25 + 3));
            if index < named {
                let label = dom.dom_children(*node).next().expect("a label");
                dom.set_attribute(*node, attr("class"), "round");
                let text = dom.dom_children(label).next().expect("its text");
                dom.set_text_content(if edit_text { text } else { label }, "New name");
            }
        }
    });
    let paint = document.frame(200, 200).expect("moved frame");
    let fresh = page(3, named).frame(200, 200).expect("fresh frame");
    assert_eq!(
        format!("{:?}", paint_list_api::PaintList::commands(&paint)),
        format!("{:?}", paint_list_api::PaintList::commands(&fresh)),
        "{named} new labels paint like a fresh document",
    );
    document.retained_root_relayout_generation - before
}

#[test]
fn changed_labels_are_laid_out_alone_while_every_box_moves() {
    for edit_text in [false, true] {
        for named in [1, 3, 6] {
            assert_eq!(labels_changed_while_boxes_move(named, edit_text), 1);
        }
    }
}

fn labelled_roots(css: &str, text: &str) -> LiveryDocument<ScriptedDom> {
    let root = format!(
        "<div class=parent><div class=root><div class=label>{text}</div><div>x</div></div></div>"
    );
    let page = format!("<html><body><div id=stage>{root}{root}</div></body></html>");
    let mut dom = ScriptedDom::from_serialized_document(&page);
    dom.drain_mutations(&mut Vec::new());
    let stage = "html, body { margin: 0; } \
        #stage { position: relative; width: 200px; height: 200px; } \
        .root { background-color: rgb(1, 2, 3); } .label { background-color: rgb(4, 5, 6); }";
    let sheet = StyleSet::cambium(&[stage, css]);
    LiveryDocument::new(dom, sheet, Device::screen(200.0, 200.0))
}

fn edited_labels_match_a_fresh_document(css: &str) -> u64 {
    let roots = |document: &LiveryDocument<ScriptedDom>| -> Vec<NodeId> {
        let dom = document.dom();
        dom.dom_children(by_id(dom, "stage"))
            .filter_map(|parent| dom.dom_children(parent).next())
            .collect()
    };
    let drawn = |document: &mut LiveryDocument<ScriptedDom>| {
        let paint = document.frame(200, 200).expect("a frame");
        let layout = &document.layout.as_ref().expect("a layout").fragments;
        let tracks: Vec<_> = roots(document)
            .into_iter()
            .map(|root| layout.grid_geometry(root))
            .collect();
        (
            format!("{:?}", paint_list_api::PaintList::commands(&paint)),
            format!("{tracks:?}"),
        )
    };
    let mut document = labelled_roots(css, "word");
    drawn(&mut document);
    let before = document.retained_root_relayout_generation;
    let texts: Vec<_> = roots(&document)
        .into_iter()
        .map(|root| {
            let dom = document.dom();
            let label = dom.dom_children(root).next().expect("a label");
            dom.dom_children(label).next().expect("its text")
        })
        .collect();
    document.mutate_dom(|dom| {
        for text in texts {
            dom.set_text_content(text, "word word");
        }
    });
    let edited = drawn(&mut document);
    let fresh = drawn(&mut labelled_roots(css, "word word"));
    assert_eq!(edited, fresh, "{css}");
    document.retained_root_relayout_generation - before
}

#[test]
fn roots_holding_vertical_text_are_laid_out_alone_only_at_a_fixed_size() {
    let vertical = "writing-mode: vertical-rl;";
    let placed = "position: absolute; width: 60px;";
    for (css, laid_out_alone) in [
        (format!(".root {{ {placed} height: 60px; }}"), 1),
        (format!(".root {{ {placed} height: 60px; {vertical} }}"), 1),
        (
            format!(".parent {{ height: 0; }} .root {{ {placed} {vertical} }}"),
            0,
        ),
        (
            format!(".parent {{ height: 0; }} .root {{ {placed} }} .label {{ {vertical} }}"),
            0,
        ),
        (format!(".root {{ width: 60px; {vertical} }}"), 0),
        (
            format!(".root {{ width: 60px; height: 60px; {vertical} }}"),
            1,
        ),
    ] {
        assert_eq!(
            edited_labels_match_a_fresh_document(&css),
            laid_out_alone,
            "{css}"
        );
    }
}

#[test]
fn a_positioned_grid_laid_out_alone_reports_its_new_tracks() {
    let css = ".root { position: absolute; width: 90px; height: 60px; display: grid; \
        grid-template-columns: auto 1fr; }";
    assert_eq!(edited_labels_match_a_fresh_document(css), 1);
}

fn sibling_batch_millis(count: usize) -> u128 {
    let mut html = String::from("<html><body><div id=stage>");
    for index in 0..count {
        html.push_str(&format!("<div class=fc id=n{index}></div>"));
    }
    html.push_str("</div></body></html>");
    let mut dom = ScriptedDom::from_serialized_document(&html);
    dom.drain_mutations(&mut Vec::new());
    let mut document = LiveryDocument::new(
        dom,
        StyleSet::cambium(&[SHEET]),
        Device::screen(200.0, 200.0),
    );
    document.frame(200, 200).expect("initial frame");
    let children: Vec<_> = document
        .dom()
        .flat_children(by_id(document.dom(), "stage"))
        .collect();
    assert_eq!(children.len(), count);
    let start = std::time::Instant::now();
    document.mutate_dom(|dom| {
        for (index, child) in children.iter().enumerate() {
            dom.set_attribute(
                *child,
                attr("style"),
                &format!("transform: translate({index}px, 0px)"),
            );
        }
    });
    let elapsed = start.elapsed().as_millis();
    assert_eq!(document.last_layout_damage().unwrap().roots.len(), count);
    elapsed
}

#[test]
#[ignore = "scaling probe"]
fn sibling_style_batch_scaling_probe() {
    let mut sizes = vec![2_000, 10_000];
    if std::env::var_os("GENET_PROBE_50K").is_some() {
        sizes.push(50_000);
    }
    for count in sizes {
        println!("mutate_dom N={count}: {} ms", sibling_batch_millis(count));
    }
}
