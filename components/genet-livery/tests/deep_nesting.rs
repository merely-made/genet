use genet_livery::{Device, InteractionStates, StyleSet, layout, resolve_styles};
use genet_static_dom::StaticDocument;

fn nested_divs(depth: usize) -> String {
    let mut html = String::with_capacity(depth * 19);
    for _ in 0..depth {
        html.push_str("<div class=n>");
    }
    for _ in 0..depth {
        html.push_str("</div>");
    }
    html
}

fn lay_out_nested(depth: usize) -> usize {
    let dom = StaticDocument::parse(&nested_divs(depth));
    let styles = resolve_styles(
        &dom,
        &StyleSet::cambium(&[".n { padding: 1px; border: 1px solid black; }"]),
        &Device::screen(800.0, 600.0),
        &InteractionStates::default(),
    );
    layout(&dom, &styles, 800.0, 600.0)
        .expect("layout of nested divs")
        .len()
}

const SMALL_STACK: usize = 256 * 1024;

fn on_small_stack(name: &str, depth: usize) -> usize {
    std::thread::Builder::new()
        .name(name.to_owned())
        .stack_size(SMALL_STACK)
        .spawn(move || lay_out_nested(depth))
        .expect("spawn small-stack thread")
        .join()
        .expect("layout must not overflow the stack")
}

#[test]
fn sixty_four_levels_lay_out_on_a_small_stack() {
    let fragments = on_small_stack("deep-nesting-small-stack", 64);
    assert!(
        fragments >= 64,
        "64 nested divs must each produce a fragment, got {fragments}"
    );
}

#[test]
fn eight_levels_lay_out_on_a_small_stack() {
    let fragments = on_small_stack("shallow-nesting-small-stack", 8);
    assert!(
        fragments >= 8,
        "8 nested divs must each produce a fragment, got {fragments}"
    );
}
