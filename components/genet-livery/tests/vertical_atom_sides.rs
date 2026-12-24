use std::collections::HashMap;

use genet_livery::{
    InteractionStates, StyleSet, TextSystem, ViewportSizes, layout_with_text_system, resolve_styles,
};
use genet_static_dom::StaticDocument;
use layout_dom_api::LayoutDom;
use livery::media::Device;

fn ahem_text_system() -> TextSystem {
    let ahem = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf");
    let mut text = TextSystem::new();
    for generic in ["serif", "sans-serif", "monospace", "system-ui"] {
        text.register_generic_font_bytes(ahem.to_vec(), generic)
            .unwrap();
    }
    text
}

fn atom_rect(container: &str, atom: &str) -> [f32; 4] {
    let dom = StaticDocument::parse(
        r#"<html><body><div class="c">x<span class="a"></span>x</div></body></html>"#,
    );
    let css = format!(
        "html, body {{ margin: 0; }}
         .c {{ width: 100px; height: 200px; font: 20px monospace; {container} }}
         .a {{ display: inline-block; width: 10px; height: 10px; {atom} }}"
    );
    let styles = resolve_styles(
        &dom,
        &StyleSet::cambium(&[css.as_str()]),
        &Device::screen(300.0, 300.0),
        &InteractionStates::default(),
    );
    let (_, fragments) = layout_with_text_system(
        &dom,
        &styles,
        300.0,
        300.0,
        ViewportSizes::uniform(300.0, 300.0),
        &mut ahem_text_system(),
        &HashMap::new(),
    )
    .unwrap();
    let node = dom.first_with_class(dom.document(), "a").unwrap();
    let rect = fragments.get(node).unwrap();
    [rect.x, rect.y, rect.width, rect.height]
}

#[test]
fn sideways_lr_atom_takes_inline_start_from_the_bottom() {
    let plain = atom_rect("writing-mode: sideways-lr;", "");
    let margined = atom_rect("writing-mode: sideways-lr;", "margin-bottom: 20px;");
    assert_eq!(margined[1], plain[1] - 20.0, "{plain:?} {margined:?}");
    let topped = atom_rect("writing-mode: sideways-lr;", "margin-top: 20px;");
    assert_eq!(
        topped[1], plain[1],
        "margin-top is inline-end: {plain:?} {topped:?}"
    );
}

#[test]
fn vertical_rl_atom_takes_inline_start_from_the_top() {
    let plain = atom_rect("writing-mode: vertical-rl;", "");
    let margined = atom_rect("writing-mode: vertical-rl;", "margin-top: 20px;");
    assert_eq!(margined[1], plain[1] + 20.0, "{plain:?} {margined:?}");
}

#[test]
fn sideways_atom_sits_on_the_alphabetic_baseline() {
    let rect = atom_rect("writing-mode: sideways-rl; line-height: 20px;", "");
    let line_left = 100.0 - 20.0;
    assert_eq!(rect[0], line_left + 4.0, "{rect:?}");
}
