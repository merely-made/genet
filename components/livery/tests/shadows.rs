use livery::media::ViewportSizes;
use livery::values::{BoxShadow, RelativeLengthEnvironment, ResolveViewport, TextShadow};

fn boxed(css: &str) -> Option<String> {
    css.parse::<BoxShadow>().ok().map(|value| value.to_string())
}

fn lettered(css: &str) -> Option<String> {
    css.parse::<TextShadow>()
        .ok()
        .map(|value| value.to_string())
}

#[test]
fn shadows_are_written_with_the_color_first_and_inset_last() {
    for (css, written) in [
        ("none", "none"),
        ("1px 2px", "1px 2px"),
        ("inset 1px 2px #f00", "rgb(255, 0, 0) 1px 2px inset"),
        ("4px -4px 0 inset #00f", "rgb(0, 0, 255) 4px -4px 0px inset"),
        (
            "currentcolor 1px 2px 3px -4px inset",
            "currentcolor 1px 2px 3px -4px inset",
        ),
        (
            "1px -2px inset, currentcolor -3px 4px",
            "1px -2px inset, currentcolor -3px 4px",
        ),
        ("1px 1px 2px#ff0000", "rgb(255, 0, 0) 1px 1px 2px"),
        ("0 0 5px rgb(0 0 0/50%)", "rgba(0, 0, 0, 0.5) 0px 0px 5px"),
        ("1px 1px calc(-1px)", "1px 1px calc(-1px)"),
        ("1px 1px calc(1em - 2px)", "1px 1px calc(1em - 2px)"),
    ] {
        assert_eq!(boxed(css).as_deref(), Some(written), "{css}");
    }
    let text = "0 1px 0 #fff, 2px 2px";
    let written = "rgb(255, 255, 255) 0px 1px 0px, 2px 2px";
    assert_eq!(lettered(text).as_deref(), Some(written));
}

#[test]
fn a_script_reads_the_name_of_a_color_back() {
    let read = livery::canonicalize_specified_longhand;
    let written = read("box-shadow", "1px -2px inset, inset -3px 4px 0 RED");
    assert_eq!(
        written.as_deref(),
        Some("1px -2px inset, red -3px 4px 0px inset")
    );
    let written = read("text-shadow", "10px 20px lime, none");
    assert_eq!(written, None);
    let written = read("text-shadow", "10px 20px lime");
    assert_eq!(written.as_deref(), Some("lime 10px 20px"));
    assert_eq!(read("text-shadow", "10px 20px inset"), None);
    assert_eq!(read("text-shadow", "None").as_deref(), Some("none"));
}

#[test]
fn a_shadow_with_parts_out_of_place_is_refused() {
    for css in [
        "",
        "auto",
        "1px",
        "1px 2px,",
        "none, 1px 2px",
        "1px 2px none",
        "1px 2px 3px 4px 5px",
        "1% 2%",
        "1px calc(2px + 2%)",
        "red 1px 2px blue",
        "-4px red 4px",
        "-4px 4px red 0",
        "4px inset -4px",
        "inset 4px -4px inset",
        "1px 1px -1px",
        "1px 2px / 3px",
    ] {
        assert_eq!(boxed(css), None, "{css}");
        assert_eq!(lettered(css), None, "{css}");
    }
    assert_eq!(lettered("1px 2px 3px 4px"), None);
    assert_eq!(lettered("1px 2px inset"), None);
}

#[test]
fn computing_fills_in_what_was_left_out() {
    let page = RelativeLengthEnvironment::viewport(ViewportSizes::uniform(800.0, 600.0));
    let shadows: BoxShadow = "1px 2vw, red 0 0 calc(-3px) inset"
        .parse()
        .expect("shadows");
    let computed = shadows.resolve_relative_lengths(page);
    assert_eq!(
        computed.to_string(),
        "currentcolor 1px 16px 0px 0px, rgb(255, 0, 0) 0px 0px 0px 0px inset"
    );
    assert_eq!(computed.resolve_relative_lengths(page), computed);
    let shadows: TextShadow = "1px 2px".parse().expect("shadows");
    let computed = shadows.resolve_relative_lengths(page);
    assert_eq!(computed.to_string(), "currentcolor 1px 2px 0px");
}
