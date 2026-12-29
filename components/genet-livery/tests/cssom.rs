use genet_livery::{LiveryDocument, StyleSet};
use genet_static_dom::StaticDocument;
use layout_dom_api::{LayoutDom, LayoutDomMut};
use livery::media::Device;
use livery::stylesheet::RuleMutationError;

fn retained(
    author: &str,
) -> (
    LiveryDocument<StaticDocument>,
    <StaticDocument as LayoutDom>::NodeId,
) {
    let document =
        StaticDocument::parse(r#"<html><body><div class="card">card</div></body></html>"#);
    let styles = StyleSet::cambium(&[author]);
    let card = document
        .first_with_class(document.document(), "card")
        .expect("card node");
    (
        LiveryDocument::new(document, styles, Device::screen(200.0, 100.0)),
        card,
    )
}

fn element_heights<const N: usize>(
    doctype: &str,
    body: &str,
    css: &str,
    classes: [&str; N],
) -> [f32; N] {
    let html = format!("{doctype}<html class=page><body class=body>{body}</body></html>");
    let dom = StaticDocument::parse(&html);
    let ids = classes.map(|class| dom.first_with_class(dom.document(), class).unwrap());
    let mut page = LiveryDocument::new(dom, StyleSet::page(&[css]), Device::screen(200.0, 100.0));
    page.frame(200, 100).unwrap();
    ids.map(|id| page.fragment_rect(id).unwrap()[3])
}

#[test]
fn the_html_and_body_quirks_fill_the_viewport_and_offer_stretch_to_direct_children() {
    let css = "body { margin:8px } .stretch { height:stretch }";
    let body = "<div class=stretch></div><div><div class='stretch nested'></div></div>";
    let classes = ["body", "stretch", "nested"];
    assert_eq!(element_heights("", body, css, classes), [84.0, 84.0, 0.0]);
    assert_eq!(
        element_heights("<!doctype html>", body, css, classes),
        [0.0; 3]
    );
}

#[test]
fn a_percentage_height_can_cross_auto_blocks_but_not_flex_or_absolute_boundaries() {
    let body = "<div class=outer><div>
      <div class=plain></div><div class=minimum></div><div class=both></div>
      <div class=flex><div class=flex_target></div></div>
      <div class=positioned><div class=abs_target></div></div></div></div>";
    let css = "body { margin:0 } .outer { position:relative;height:200px }
        .plain, .flex_target, .abs_target { height:50% }
        .minimum { height:0px;min-height:100% }
        .both { height:0%;min-height:50% }
        .flex { display:flex } .positioned { position:absolute;width:40px }";
    let classes = ["plain", "minimum", "both", "flex_target", "abs_target"];
    assert_eq!(
        element_heights("", body, css, classes),
        [100.0, 0.0, 100.0, 0.0, 0.0]
    );
    assert_eq!(
        element_heights("<!doctype html>", body, css, classes),
        [0.0; 5]
    );
}

#[test]
fn the_body_uses_collapsed_margins_without_changing_its_percentage_basis() {
    let css = "body { margin:8px } .child { height:50%;margin-block:20px }";
    assert_eq!(
        element_heights("", "<div class=child></div>", css, ["body", "child"]),
        [60.0, 42.0]
    );
}

#[test]
fn a_table_uses_the_quirks_basis_for_its_own_height() {
    let css = "body { margin:0 } .outer { height:80px } table { height:50%; border-spacing:0 } td { padding:0 }";
    let body = "<div class=outer><div><table class=table><tr><td class=cell>x</td></tr></table></div></div>";
    assert_eq!(element_heights("", body, css, ["table", "cell"]), [40.0; 2]);
}

#[test]
fn retaining_a_percentage_height_under_the_quirks_body_matches_fresh_layout() {
    let sheet = "html,body { margin:0 } body { min-height:700px } div { height:50% }";
    let page = |text| {
        let html = format!("<html><body><div>{text}</div></body></html>");
        let dom = genet_scripted_dom::ScriptedDom::from_serialized_document(&html);
        LiveryDocument::new(dom, StyleSet::page(&[sheet]), Device::screen(800.0, 600.0))
    };
    let first_div = |dom: &genet_scripted_dom::ScriptedDom| {
        let body = dom
            .dom_children(dom.document())
            .next()
            .and_then(|html| {
                dom.dom_children(html).find(|&node| {
                    dom.element_name(node)
                        .is_some_and(|name| name.local.as_str() == "body")
                })
            })
            .unwrap();
        dom.dom_children(body).next().unwrap()
    };
    let mut retained = page("before");
    retained.frame(800, 600).unwrap();
    let child = first_div(retained.dom());
    let text = retained.dom().dom_children(child).next().unwrap();
    retained.mutate_dom(|dom| dom.set_text(text, "xxxxxxx xxxx xx"));
    retained.frame(800, 600).unwrap();

    let mut fresh = page("xxxxxxx xxxx xx");
    fresh.frame(800, 600).unwrap();
    let expected = fresh.fragment_rect(first_div(fresh.dom())).unwrap();
    assert_eq!(expected[3], 350.0);
    assert_eq!(retained.fragment_rect(child), Some(expected));
}

#[test]
fn display_blockifies_by_box_parent_without_flattening_the_inside_role() {
    let dom = StaticDocument::parse(
        "<!DOCTYPE html><html class=root><body><div class=holder><div class=contents>\
         <span class=item>item</span></div></div><span class=atom><span>word</span></span>\
         <span class=float></span><span class=fixed></span><span class=off></span></body></html>",
    );
    let style = "html { display: contents }
        .holder { display: flex } .contents { display: contents }
        .item, .atom, .float, .fixed { display: inline flex }
        .float { float: left } .fixed { position: fixed }
        .off { position: absolute; display: none }";
    let ids = ["root", "contents", "item", "atom", "float", "fixed", "off"]
        .map(|class| dom.first_with_class(dom.document(), class).unwrap());
    let styles = StyleSet::page(&[style]);
    let mut page = LiveryDocument::new(dom, styles, Device::screen(200.0, 100.0));
    page.frame(200, 100).unwrap();
    for (id, expected) in ids.into_iter().zip([
        "block",
        "contents",
        "flex",
        "inline-flex",
        "flex",
        "flex",
        "none",
    ]) {
        assert_eq!(
            page.computed_style(id, "display").as_deref(),
            Some(expected)
        );
    }
}

#[test]
fn content_visibility_keeps_the_outer_box_and_restores_its_contents() {
    use paint_list_api::{ColorF, PaintCmd, PaintList};

    let dom = StaticDocument::parse("<!doctype html><div class=card><div class=child></div></div>");
    let [card, child] =
        ["card", "child"].map(|class| dom.first_with_class(dom.document(), class).unwrap());
    let styles = StyleSet::page(&[
        ".card { width: max-content; height: max-content; background: lime; \
             contain-intrinsic-size: 30px 20px; contain-intrinsic-width: 40px; } \
         .child { width: 120px; height: 60px; background: red; }",
    ]);
    let mut page = LiveryDocument::new(dom, styles, Device::screen(200.0, 100.0));
    page.frame(200, 100).unwrap();
    let initial_child = page.fragment_rect(child).unwrap();

    page.insert_author_rule(0, ".card { content-visibility: hidden; }", 2)
        .unwrap();
    let frame = page.frame(200, 100).unwrap();
    let fills = |color| {
        frame
            .commands()
            .iter()
            .any(|cmd| matches!(cmd, PaintCmd::DrawRect(rect) if rect.color == color))
    };
    assert!(fills(ColorF::new(0.0, 1.0, 0.0, 1.0)));
    assert!(!fills(ColorF::new(1.0, 0.0, 0.0, 1.0)));
    assert_eq!(&page.content_rect(card).unwrap()[2..], &[40.0, 20.0]);
    assert_eq!(page.fragment_rect(child), None);
    assert_eq!(
        page.computed_style(card, "contain").as_deref(),
        Some("none")
    );

    page.delete_author_rule(0, 2).unwrap();
    page.frame(200, 100).unwrap();
    assert_eq!(page.fragment_rect(child), Some(initial_child));
}

#[test]
fn computed_style_serializes_longhands_and_custom_properties() {
    let (mut retained, card) = retained(
        ".card { --accent: #ff0000; color: var(--accent); width: 50px; margin-top: 1em; }",
    );
    retained.frame(200, 100).unwrap();

    assert_eq!(
        retained.computed_style(card, "color").as_deref(),
        Some("rgb(255, 0, 0)")
    );
    assert_eq!(
        retained.computed_style(card, "--accent").as_deref(),
        Some("#ff0000")
    );
    assert_eq!(
        retained.computed_style(card, "width").as_deref(),
        Some("50px")
    );
    assert_eq!(retained.computed_style(card, "--missing"), None);
    assert_eq!(retained.computed_style(card, "not-a-property"), None);
}

#[test]
fn computed_style_resolves_touch_action_and_does_not_inherit() {
    let document = StaticDocument::parse(
        r#"<html><body><div class="parent"><div class="child">x</div></div></body></html>"#,
    );
    let styles = StyleSet::cambium(&[".parent { touch-action: none; }"]);
    let parent = document
        .first_with_class(document.document(), "parent")
        .expect("parent");
    let child = document
        .first_with_class(document.document(), "child")
        .expect("child");
    let retained = LiveryDocument::new(document, styles, Device::screen(200.0, 100.0));
    assert_eq!(
        retained.computed_style(parent, "touch-action").as_deref(),
        Some("none")
    );
    assert_eq!(
        retained.computed_style(child, "touch-action").as_deref(),
        Some("auto")
    );
}

#[test]
fn computed_style_resolves_without_a_prior_frame() {
    let (retained, card) = retained(".card { color: #00ff00; }");
    assert_eq!(
        retained.computed_style(card, "color").as_deref(),
        Some("rgb(0, 255, 0)")
    );
}

#[test]
fn computed_style_serializes_border_lengths_and_box_shorthands() {
    let (retained, card) = retained(
        ".card { color: rgb(1, 2, 3); border-width: 0; border-style: inset; border-color: currentcolor; }",
    );
    assert_eq!(
        retained.computed_style(card, "border-top-width").as_deref(),
        Some("0px")
    );
    assert_eq!(
        retained.computed_style(card, "border-style").as_deref(),
        Some("inset")
    );
    assert_eq!(
        retained.computed_style(card, "border-color").as_deref(),
        Some("rgb(1, 2, 3)")
    );
}

#[test]
fn computed_style_serializes_flex_shorthands_from_longhands() {
    let (style_set, card) = retained(".card { flex: 2 3 10px; flex-flow: column wrap; }");
    assert_eq!(
        style_set.computed_style(card, "flex").as_deref(),
        Some("2 3 10px")
    );
    assert_eq!(
        style_set.computed_style(card, "flex-flow").as_deref(),
        Some("column wrap")
    );

    let (style_set, card) = retained(".card { flex: 1; flex-flow: row wrap; }");
    assert_eq!(
        style_set.computed_style(card, "flex").as_deref(),
        Some("1 1 0%")
    );
    assert_eq!(
        style_set.computed_style(card, "flex-flow").as_deref(),
        Some("wrap")
    );

    let (style_set, card) = retained(".card { flex: 0 0 0; }");
    assert_eq!(
        style_set.computed_style(card, "flex").as_deref(),
        Some("0 0 0px")
    );

    let (style_set, card) = retained(".card { font-size: 40px; flex-basis: content; }");
    assert_eq!(
        style_set.computed_style(card, "flex-basis").as_deref(),
        Some("content")
    );

    let (style_set, card) = retained(".card { flex-basis: fit-content; }");
    assert_eq!(
        style_set.computed_style(card, "flex-basis").as_deref(),
        Some("fit-content")
    );

    let (style_set, card) = retained(".card { font-size: 40px; flex-basis: calc(10px + 0.5em); }");
    assert_eq!(
        style_set.computed_style(card, "flex-basis").as_deref(),
        Some("30px")
    );

    let (style_set, card) = retained(".card { font-size: 40px; flex-basis: calc(10px - 0.5em); }");
    assert_eq!(
        style_set.computed_style(card, "flex-basis").as_deref(),
        Some("0px")
    );

    let (style_set, card) = retained(".card { flex-basis: calc(10% + 0px); }");
    assert_eq!(
        style_set.computed_style(card, "flex-basis").as_deref(),
        Some("10%")
    );

    let (style_set, card) = retained(".card { flex-basis: calc(10%); }");
    assert_eq!(
        style_set.computed_style(card, "flex-basis").as_deref(),
        Some("10%")
    );
}

#[test]
fn computed_style_serializes_k6a_columns_and_fragmentation_values() {
    let (style_set, card) = retained(
        ".card { columns: auto 20px; column-fill: balance-all; break-before: column; break-inside: avoid-column; orphans: 3; widows: 4; }",
    );
    assert_eq!(
        style_set.computed_style(card, "column-count").as_deref(),
        Some("auto")
    );
    assert_eq!(
        style_set.computed_style(card, "column-fill").as_deref(),
        Some("balance-all")
    );
    assert_eq!(
        style_set.computed_style(card, "break-before").as_deref(),
        Some("column")
    );
    assert_eq!(
        style_set.computed_style(card, "break-inside").as_deref(),
        Some("avoid-column")
    );
    assert_eq!(
        style_set.computed_style(card, "orphans").as_deref(),
        Some("3")
    );
    assert_eq!(
        style_set.computed_style(card, "widows").as_deref(),
        Some("4")
    );

    let (relative, card) = retained(".card { font-size: 10px; column-width: 2em; }");
    assert_eq!(
        relative.computed_style(card, "column-width").as_deref(),
        Some("20px")
    );

    let (calc, card) = retained(
        ".card { font-size: 40px; column-width: calc(10px + 0.5em); orphans: calc(1 + 234); widows: calc(1 + 234); }",
    );
    assert_eq!(
        calc.computed_style(card, "column-width").as_deref(),
        Some("30px")
    );
    assert_eq!(calc.computed_style(card, "orphans").as_deref(), Some("235"));
    assert_eq!(calc.computed_style(card, "widows").as_deref(), Some("235"));

    let (clamped, card) = retained(".card { font-size: 40px; column-width: calc(10px - 0.5em); }");
    assert_eq!(
        clamped.computed_style(card, "column-width").as_deref(),
        Some("0px")
    );

    let (zero, card) = retained(".card { column-width: 0; }");
    assert_eq!(
        zero.computed_style(card, "column-width").as_deref(),
        Some("0px")
    );
}

#[test]
fn inherited_column_width_keeps_the_parent_font_basis() {
    let document = StaticDocument::parse(
        "<html><body><div class='parent'><div class='child'>child</div></div></body></html>",
    );
    let styles = StyleSet::cambium(&[".parent { font-size: 40px; column-width: 2em; } \
         .child { font-size: 10px; column-width: inherit; }"]);
    let child = document
        .first_with_class(document.document(), "child")
        .expect("child node");
    let parent = document
        .first_with_class(document.document(), "parent")
        .expect("parent node");
    let retained = LiveryDocument::new(document, styles, Device::screen(200.0, 100.0));
    assert_eq!(
        retained.computed_style(parent, "column-width").as_deref(),
        Some("80px")
    );
    assert_eq!(
        retained.computed_style(child, "column-width").as_deref(),
        Some("80px")
    );
}

#[test]
fn computed_transform_serializes_as_a_resolved_2d_matrix() {
    let (retained, card) =
        retained(".card { font-size: 10px; transform: translate(2em, 4px) skewX(45deg); }");
    assert_eq!(
        retained.computed_style(card, "transform").as_deref(),
        Some("matrix(1, 0, 1, 1, 20, 4)")
    );
}

#[test]
fn computed_transform_resolves_percentages_against_a_definite_box() {
    let (retained, card) =
        retained(".card { width: 100px; height: 50px; transform: translate(25%, 50%); }");
    assert_eq!(
        retained.computed_style(card, "transform").as_deref(),
        Some("matrix(1, 0, 0, 1, 25, 25)")
    );
}

#[test]
fn insert_and_delete_author_rules_restyle_the_retained_document() {
    let (mut retained, card) = retained(".card { color: #111111; }");
    retained.frame(200, 100).unwrap();
    assert_eq!(
        retained.computed_style(card, "color").as_deref(),
        Some("rgb(17, 17, 17)")
    );

    let index = retained
        .insert_author_rule(0, ".card { color: #222222; }", 1)
        .expect("insert");
    assert_eq!(index, 1);
    retained.frame(200, 100).unwrap();
    assert_eq!(
        retained.computed_style(card, "color").as_deref(),
        Some("rgb(34, 34, 34)")
    );

    retained.delete_author_rule(0, 1).expect("delete");
    retained.frame(200, 100).unwrap();
    assert_eq!(
        retained.computed_style(card, "color").as_deref(),
        Some("rgb(17, 17, 17)")
    );
}

#[test]
fn retained_k6a_mutation_matches_a_fresh_final_document() {
    let (mut document, card) = retained(".card { columns: 2; }");
    document.frame(200, 100).expect("initial K6a frame");
    document
        .insert_author_rule(0, ".card { columns: 20px; }", 1)
        .expect("insert K6a rule");
    document.frame(200, 100).expect("mutated K6a frame");

    let (mut fresh, fresh_card) = retained(".card { columns: 20px; }");
    fresh.frame(200, 100).expect("fresh K6a frame");
    for property in ["column-width", "column-count"] {
        assert_eq!(
            document.computed_style(card, property),
            fresh.computed_style(fresh_card, property),
            "{property} differs after retained mutation"
        );
    }
}

#[test]
fn inserted_media_rules_respect_the_device() {
    let (mut retained, card) = retained(".card { color: #111111; }");
    retained
        .insert_author_rule(
            0,
            "@media (min-width: 500px) { .card { color: #333333; } }",
            1,
        )
        .expect("insert non-matching media");
    retained.frame(200, 100).unwrap();
    assert_eq!(
        retained.computed_style(card, "color").as_deref(),
        Some("rgb(17, 17, 17)")
    );

    retained
        .insert_author_rule(
            0,
            "@media (min-width: 100px) { .card { color: #444444; } }",
            2,
        )
        .expect("insert matching media");
    retained.frame(200, 100).unwrap();
    assert_eq!(
        retained.computed_style(card, "color").as_deref(),
        Some("rgb(68, 68, 68)")
    );
}

#[test]
fn rule_mutation_errors_surface_and_leave_the_document_intact() {
    let (mut retained, card) = retained(".card { color: #111111; }");
    retained.frame(200, 100).unwrap();

    assert_eq!(
        retained.insert_author_rule(3, ".card { color: red; }", 0),
        Err(RuleMutationError::IndexSize)
    );
    assert_eq!(
        retained.insert_author_rule(0, ".card { color: red; }", 9),
        Err(RuleMutationError::IndexSize)
    );
    assert!(matches!(
        retained.insert_author_rule(0, "not a rule", 0),
        Err(RuleMutationError::Syntax(_))
    ));
    assert_eq!(
        retained.computed_style(card, "color").as_deref(),
        Some("rgb(17, 17, 17)")
    );
}

#[test]
fn text_overflow_elides_atomic_paint_without_moving_layout_or_hit_targets() {
    use paint_list_api::{ColorF, PaintCmd, PaintList};

    let dom = StaticDocument::parse(
        "<!doctype html><div class=clipped contenteditable>x<span class=atom></span></div>",
    );
    let [clipped, atom] =
        ["clipped", "atom"].map(|class| dom.first_with_class(dom.document(), class).unwrap());
    let css = ".clipped { overflow: hidden; white-space: nowrap; width: 60px; font: 16px monospace } \
        .atom { display: inline-block; width: 85px; height: 14px; background: red }";
    let mut page = LiveryDocument::new(dom, StyleSet::page(&[css]), Device::screen(180.0, 90.0));
    let before = page.frame(180, 90).unwrap();
    let fills_red = |commands: &[PaintCmd]| {
        commands.iter().any(|command| {
            matches!(command, PaintCmd::DrawRect(rect) if rect.color == ColorF::new(1.0, 0.0, 0.0, 1.0))
        })
    };
    assert!(fills_red(before.commands()));
    let bounds = page.fragment_rect(atom).unwrap();
    let hit = (bounds[0] + 1.0, bounds[1] + 1.0);
    assert_eq!(page.hit_test(hit.0, hit.1), Some(atom));

    page.insert_author_rule(0, ".clipped { text-overflow: ellipsis }", 2)
        .unwrap();
    let after = page.frame(180, 90).unwrap();
    assert!(!fills_red(after.commands()));
    assert!(
        after
            .commands()
            .iter()
            .filter(|command| matches!(command, PaintCmd::DrawText(..)))
            .count()
            > 1
    );
    assert_eq!(page.fragment_rect(atom), Some(bounds));
    assert_eq!(page.hit_test(hit.0, hit.1), Some(atom));
    assert_eq!(
        page.computed_style(clipped, "text-overflow").as_deref(),
        Some("ellipsis")
    );

    assert!(page.set_focus(Some(clipped), false));
    let focused = page.frame(180, 90).unwrap();
    assert!(fills_red(focused.commands()));
    assert_eq!(page.fragment_rect(atom), Some(bounds));
    assert_eq!(
        page.computed_style(clipped, "text-overflow").as_deref(),
        Some("ellipsis")
    );
    assert!(page.set_focus(None, false));
    assert!(!fills_red(page.frame(180, 90).unwrap().commands()));
}
