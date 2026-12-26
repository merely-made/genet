use genet_livery::{
    Device, InteractionStates, LiveryPaintList, StyleSet, emit_paint_list, layout, resolve_styles,
};
use genet_static_dom::StaticDocument;
use layout_dom_api::LayoutDom;
use paint_list_api::{
    ClipKind, ColorF, DeviceIntSize, ExtendMode, LayoutPoint, LayoutRect, LayoutSize, PaintCmd,
    PaintList, PathCommand, PathData,
};

const RED: ColorF = ColorF {
    r: 1.0,
    g: 0.0,
    b: 0.0,
    a: 1.0,
};
const BLUE: ColorF = ColorF {
    r: 0.0,
    g: 0.0,
    b: 1.0,
    a: 1.0,
};

fn on(device: Device, body: &str, css: &str) -> LiveryPaintList {
    let document = StaticDocument::parse(&format!("<html><body>{body}</body></html>"));
    let sheet = format!("html, body {{ margin: 0; }} {css}");
    let styles = resolve_styles(
        &document,
        &StyleSet::cambium(&[&sheet]),
        &device,
        &InteractionStates::default(),
    );
    let fragments = layout(&document, &styles, 400.0, 300.0).unwrap();
    let size = DeviceIntSize::new(400, 300);
    emit_paint_list(&document, &styles, &fragments, size, 1)
}

fn card(css: &str) -> LiveryPaintList {
    on(
        Device::screen(400.0, 300.0),
        "<div class=card></div>",
        &format!(".card {{ width: 80px; height: 40px; {css} }}"),
    )
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> LayoutRect {
    LayoutRect::from_origin_and_size(LayoutPoint::new(x, y), LayoutSize::new(width, height))
}

fn drawn(list: &LiveryPaintList) -> Vec<(&'static str, LayoutRect)> {
    list.commands()
        .iter()
        .filter_map(|command| {
            Some(match command {
                PaintCmd::DrawRect(item) => ("rect", item.placement.bounds),
                PaintCmd::DrawLinearGradient(item) => ("line", item.placement.bounds),
                PaintCmd::DrawRadialGradient(item) => ("ring", item.placement.bounds),
                PaintCmd::DrawConicGradient(item) => ("turn", item.placement.bounds),
                PaintCmd::DrawRepeatingImage(item) => ("tiles", item.placement.bounds),
                _ => return None,
            })
        })
        .collect()
}

fn path(list: &LiveryPaintList) -> &PathData {
    let mut paths = list.commands().iter().filter_map(|command| match command {
        PaintCmd::PushClip(clip) => match &clip.kind {
            ClipKind::Path(path) => Some(path),
            _ => None,
        },
        _ => None,
    });
    paths.next().expect("a clip along a path")
}

fn extent(path: &PathData) -> LayoutRect {
    let points = path.commands.iter().filter_map(|part| match part {
        PathCommand::MoveTo(to) | PathCommand::LineTo(to) => Some(*to),
        PathCommand::QuadTo { to, .. } | PathCommand::CurveTo { to, .. } => Some(*to),
        PathCommand::Close => None,
    });
    LayoutRect::from_points(points)
}

#[test]
fn layers_are_painted_from_the_last_to_the_first_over_the_color() {
    let list = card(
        "background: linear-gradient(red, blue) no-repeat 10px 5px / 20px 10px, \
         radial-gradient(red, blue) no-repeat right bottom / 30px 20px, \
         conic-gradient(red, blue) red",
    );
    assert_eq!(
        drawn(&list),
        [
            ("rect", rect(0.0, 0.0, 80.0, 40.0)),
            ("turn", rect(0.0, 0.0, 80.0, 40.0)),
            ("ring", rect(50.0, 20.0, 30.0, 20.0)),
            ("line", rect(10.0, 5.0, 20.0, 10.0)),
        ]
    );
}

#[test]
fn each_kind_of_gradient_reaches_the_paint_list_with_its_shape() {
    let list = card(
        "background: linear-gradient(to right, red, blue), \
         repeating-radial-gradient(circle 10px at 20px 30px, red, blue), \
         conic-gradient(from 90deg at 25% 50%, red, blue 180deg)",
    );
    let mut seen = 0;
    for command in list.commands().iter() {
        match command {
            PaintCmd::DrawLinearGradient(item) => {
                assert_eq!(item.gradient.start_point, LayoutPoint::new(0.0, 20.0));
                assert_eq!(item.gradient.end_point, LayoutPoint::new(80.0, 20.0));
                assert_eq!(item.gradient.stops[0].color, RED);
                assert_eq!(item.gradient.stops[1].color, BLUE);
                seen += 1;
            },
            PaintCmd::DrawRadialGradient(item) => {
                assert_eq!(item.gradient.center, LayoutPoint::new(20.0, 30.0));
                assert_eq!(item.gradient.radius, LayoutSize::new(10.0, 10.0));
                assert_eq!(item.gradient.extend_mode, ExtendMode::Repeat);
                seen += 1;
            },
            PaintCmd::DrawConicGradient(item) => {
                assert_eq!(item.gradient.center, LayoutPoint::new(20.0, 20.0));
                assert!(item.gradient.angle.abs() < 1e-5);
                assert_eq!(item.gradient.extend_mode, ExtendMode::Repeat);
                let offsets: Vec<_> = item.gradient.stops.iter().map(|stop| stop.offset).collect();
                assert_eq!(offsets, [0.0, 0.5, 1.0]);
                seen += 1;
            },
            _ => {},
        }
    }
    assert_eq!(seen, 3);
}

#[test]
fn stripes_are_joined_and_small_patterns_become_one_command() {
    let stripes = card("background: linear-gradient(red, blue) 0 0 / 1px 10px");
    assert_eq!(
        drawn(&stripes),
        [
            ("line", rect(0.0, 0.0, 80.0, 10.0)),
            ("line", rect(0.0, 10.0, 80.0, 10.0)),
            ("line", rect(0.0, 20.0, 80.0, 10.0)),
            ("line", rect(0.0, 30.0, 80.0, 10.0)),
        ]
    );
    let dots = card("background: radial-gradient(circle 2px, red 1px, blue 1px) 0 0 / 5px 5px");
    assert_eq!(drawn(&dots), [("tiles", rect(0.0, 0.0, 80.0, 40.0))]);
    let tile = &dots.images()[0];
    assert_eq!((tile.width, tile.height), (5, 5));
    let pixel = |x: usize, y: usize| {
        let start = (y * 5 + x) * 4;
        <[u8; 4]>::try_from(&tile.data[start..start + 4]).unwrap()
    };
    assert_eq!(pixel(2, 2), [255, 0, 0, 255]);
    assert_eq!(pixel(0, 0), [0, 0, 255, 255]);
}

#[test]
fn an_image_repeated_with_space_fills_the_border_too() {
    let list = card(
        "border: 10px solid transparent; \
         background: radial-gradient(red, blue) 0 0 / 30px 40px space no-repeat",
    );
    let places: Vec<_> = drawn(&list).iter().map(|(_, place)| place.min.x).collect();
    assert_eq!(places, [-40.0, 10.0, 60.0]);
}

#[test]
fn rounding_one_axis_keeps_the_shape_of_a_picture() {
    let list = card("background: linear-gradient(red, blue) 0 0 / 30px 10px round no-repeat");
    let (_, place) = drawn(&list)[0];
    assert!((place.width() - 80.0).abs() < 0.001);
    assert_eq!(place.height(), 10.0);
}

#[test]
fn layers_with_clips_of_their_own_are_clipped_apart() {
    let list = card(
        "padding: 10px; border: 5px solid transparent; border-radius: 12px; \
         background: linear-gradient(red, blue) content-box, \
         linear-gradient(blue, red) padding-box red",
    );
    let clips: Vec<_> = list
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCmd::PushClip(clip) => match &clip.kind {
                ClipKind::RoundedRect { rect, radius, .. } => Some((*rect, radius.top_left.width)),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(clips, [(rect(5.0, 5.0, 100.0, 60.0), 7.0)]);
    assert_eq!(
        drawn(&list),
        [
            ("rect", rect(5.0, 5.0, 100.0, 60.0)),
            ("line", rect(5.0, 5.0, 100.0, 60.0)),
            ("line", rect(15.0, 15.0, 80.0, 40.0)),
        ]
    );
}

#[test]
fn a_gradient_shows_through_the_letters_of_every_descendant() {
    let device = || Device::screen(400.0, 300.0);
    let css = "h1 { margin: 0; font-size: 40px; color: transparent; \
               background: linear-gradient(red, blue) text; }";
    let whole = on(device(), "<h1><p>One</p><p>Two</p></h1>", css);
    let half = on(
        device(),
        "<h1><p>One</p><p style='position: absolute'>Two</p></h1>",
        css,
    );
    assert!(extent(path(&whole)).height() > extent(path(&half)).height() + 30.0);
    let inline = on(
        device(),
        "<h1 class=no><span>One <b>Two</b></span></h1>",
        &css.replace("h1 {", "span {"),
    );
    assert!(extent(path(&inline)).width() > 60.0);
    assert!(!drawn(&inline).is_empty());
    let lined = |line: &str| {
        let css = format!("{css} h1 {{ color: transparent; text-decoration: {line} }}");
        extent(path(&on(device(), "<h1>One</h1>", &css))).height()
    };
    assert!(lined("overline 9px") > lined("none") + 5.0);
    let generated = on(
        device(),
        "<i></i>",
        "i::before { content: 'Three'; position: absolute; font-size: 40px; \
         background: linear-gradient(red, blue) text; }",
    );
    assert!(extent(path(&generated)).width() > 60.0);
}

#[test]
fn the_area_of_the_border_is_a_ring() {
    let list = card(
        "border: 5px solid transparent; border-radius: 8px; \
         background: border-area linear-gradient(red, blue)",
    );
    let ring = path(&list);
    let starts = ring
        .commands
        .iter()
        .filter(|part| matches!(part, PathCommand::MoveTo(_)));
    assert_eq!(starts.count(), 2);
    assert_eq!(extent(ring), rect(0.0, 0.0, 90.0, 50.0));
}

#[test]
fn a_set_of_images_is_chosen_by_the_density_of_the_screen() {
    let css = ".card { width: 80px; height: 40px; \
               background: image-set(linear-gradient(red, blue) 1x, radial-gradient(red, blue) 2x); }";
    let mut dense = Device::screen(400.0, 300.0);
    dense.resolution = 2.0;
    let kind = |list: &LiveryPaintList| drawn(list)[0].0;
    let plain = Device::screen(400.0, 300.0);
    assert_eq!(kind(&on(plain, "<div class=card></div>", css)), "line");
    assert_eq!(kind(&on(dense, "<div class=card></div>", css)), "ring");
}

#[test]
fn scripts_read_lists_as_long_as_the_list_of_images() {
    let document = StaticDocument::parse("<html><body><div class=card></div></body></html>");
    let sheet = ".card { background-image: linear-gradient(red, blue), none, none; \
                 background-size: 10px, cover; direction: rtl; \
                 background-position-x: x-start 10px, 1em; }";
    let styles = resolve_styles(
        &document,
        &StyleSet::cambium(&[sheet]),
        &Device::screen(400.0, 300.0),
        &InteractionStates::default(),
    );
    let card = document
        .first_with_class(document.document(), "card")
        .unwrap();
    let read = |name: &str| styles.computed_style(card, name).unwrap();
    assert_eq!(read("background-size"), "10px auto, cover, 10px auto");
    assert_eq!(
        read("background-position-x"),
        "x-start 10px, 16px, x-start 10px"
    );
    assert_eq!(
        read("background-clip"),
        "border-box, border-box, border-box"
    );
    assert_eq!(
        read("background-image"),
        "linear-gradient(rgb(255, 0, 0), rgb(0, 0, 255)), none, none"
    );
}
