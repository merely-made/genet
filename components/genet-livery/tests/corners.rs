//! Round corners: how large they are, what they cut off, and that a pointer misses them.

use genet_livery::{Device, LiveryDocument, LiveryPaintList, StyleSet};
use genet_static_dom::StaticDocument;
use layout_dom_api::LayoutDom;
use paint_list_api::{
    BorderDetails, BorderRadius, ClipKind, LayoutPoint, LayoutRect, PaintCmd, PaintList,
    PathCommand,
};

const RED_DOT: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";

fn page(body: &str, css: &str) -> LiveryDocument<StaticDocument> {
    let sheet = format!("html, body, p {{ margin: 0; font: 20px/20px monospace }} {css}");
    LiveryDocument::new(
        StaticDocument::parse(&format!("<!DOCTYPE html><body>{body}</body>")),
        StyleSet::cambium(&[&sheet]),
        Device::screen(400.0, 200.0),
    )
}

fn sizes(radius: &BorderRadius) -> [[f32; 2]; 4] {
    [
        radius.top_left,
        radius.top_right,
        radius.bottom_right,
        radius.bottom_left,
    ]
    .map(|corner| [corner.width, corner.height])
}

fn border(css: &str) -> [[f32; 2]; 4] {
    let css = format!(
        "div {{ width: 100px; height: 40px; border: 0 solid; border-top-width: 1px; margin-top: 9px; box-sizing: border-box; {css} }}"
    );
    let list = page("<div></div>", &css).frame(400, 200).expect("frame");
    let radius = |command: &PaintCmd| match command {
        PaintCmd::DrawBorder(item) => match &item.details {
            BorderDetails::Normal(border) => Some(sizes(&border.radius)),
            _ => None,
        },
        _ => None,
    };
    list.commands().iter().find_map(radius).expect("a border")
}

/// Every clip along round corners: the area, the corners, and how much is drawn inside.
fn round_clips(list: &LiveryPaintList) -> Vec<(LayoutRect, [[f32; 2]; 4], usize)> {
    let commands = list.commands();
    let clip = |(at, command): (usize, &PaintCmd)| match command {
        PaintCmd::PushClip(clip) => match &clip.kind {
            ClipKind::RoundedRect { rect, radius, .. } => {
                let inside = commands[at + 1..]
                    .iter()
                    .take_while(|command| !matches!(command, PaintCmd::PopClip));
                Some((*rect, sizes(radius), inside.count()))
            },
            _ => None,
        },
        _ => None,
    };
    commands.iter().enumerate().filter_map(clip).collect()
}

fn area(rect: &LayoutRect) -> [f32; 4] {
    [rect.min.x, rect.min.y, rect.width(), rect.height()]
}

#[test]
fn a_corner_has_a_radius_along_each_edge() {
    let radii = border("border-radius: 10px 20% / 5px 25% 1px");
    assert_eq!(
        radii,
        [[10.0, 5.0], [20.0, 10.0], [10.0, 1.0], [20.0, 10.0]]
    );
    let radii = border("border-top-left-radius: 8px 4px; border-bottom-left-radius: 0 9px");
    assert_eq!(radii, [[8.0, 4.0], [0.0; 2], [0.0; 2], [0.0; 2]]);
}

#[test]
fn corners_that_do_not_fit_all_shrink_together() {
    assert_eq!(border("border-radius: 999px"), [[20.0; 2]; 4]);
    let radii = border("border-radius: 100px 0 0 0 / 80px 0 0 0");
    assert_eq!(radii[0], [50.0, 40.0]);
    let radii = border("border-radius: 10px 10px 40px 40px");
    assert_eq!(radii, [[8.0; 2], [8.0; 2], [32.0; 2], [32.0; 2]]);
}

#[test]
fn what_overflows_is_cut_off_along_the_padding_edge() {
    let css = "div { width: 60px; height: 40px; border: 4px solid; border-radius: 10px 2px; \
               overflow: hidden }";
    let list = page("<div>text</div>", css).frame(400, 200).expect("frame");
    let clips = round_clips(&list);
    let [(rect, radius, inside)] = &clips[..] else {
        panic!("one round clip: {clips:?}");
    };
    assert_eq!(area(rect), [4.0, 4.0, 60.0, 40.0]);
    assert_eq!(*radius, [[6.0; 2], [0.0; 2], [6.0; 2], [0.0; 2]]);
    assert_eq!(*inside, 1);
    for overflow in ["visible", "clip visible", "visible clip"] {
        let css = format!("{css} div {{ overflow: {overflow} }}");
        let list = page("<div>text</div>", &css)
            .frame(400, 200)
            .expect("frame");
        assert!(round_clips(&list).is_empty(), "{overflow}");
    }
}

#[test]
fn corners_that_are_not_circular_are_cut_along_a_path() {
    let css = "div { width: 60px; height: 40px; border-radius: 50%; overflow: hidden; \
               background: lime }";
    let list = page("<div>text</div>", css).frame(400, 200).expect("frame");
    assert!(round_clips(&list).is_empty());
    let paths = list.commands().iter().filter_map(|command| match command {
        PaintCmd::PushClip(clip) => match &clip.kind {
            ClipKind::Path(path) => Some(&path.commands[..]),
            _ => None,
        },
        _ => None,
    });
    let paths: Vec<_> = paths.collect();
    assert_eq!(paths.len(), 2, "the background and the text");
    let start = PathCommand::MoveTo(LayoutPoint::new(30.0, 0.0));
    assert!(paths.iter().all(|path| path[0] == start));
}

#[test]
fn a_picture_has_round_corners_in_a_line_of_text_too() {
    for display in ["inline", "inline-block", "block"] {
        let css = format!(
            "img {{ display: {display}; width: 20px; height: 20px; padding: 2px; \
             border: 1px solid; border-radius: 50% }}"
        );
        let body = format!("<p><img src='{RED_DOT}'>");
        let list = page(&body, &css).frame(400, 200).expect("frame");
        let clips = round_clips(&list);
        let [(rect, radius, inside)] = &clips[..] else {
            panic!("{display}: one round clip: {clips:?}");
        };
        assert_eq!([rect.width(), rect.height()], [20.0; 2], "{display}");
        assert_eq!(*radius, [[10.0; 2]; 4], "{display}");
        assert_eq!(*inside, 1, "{display}");
    }
}

#[test]
fn a_pointer_in_a_cut_off_corner_meets_what_lies_behind() {
    let css = "main { width: 40px; height: 40px } \
               div { width: 40px; height: 40px; border-radius: 40px 0 0 0; overflow: hidden } \
               p { height: 40px }";
    let mut page = page("<main><div><p></p></div></main>", css);
    page.frame(400, 200).expect("frame");
    let name = |x: f32, y: f32| {
        let node = page.hit_test(x, y).expect("something");
        page.dom()
            .element_name(node)
            .expect("an element")
            .local
            .to_string()
    };
    assert_eq!(name(5.0, 5.0), "main");
    assert_eq!(name(20.0, 20.0), "p");
    assert_eq!(name(39.0, 39.0), "p");
}
