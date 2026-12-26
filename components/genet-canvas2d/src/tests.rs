use crate::keywords::FillRule;
use crate::state::Style;
use crate::surface::CanvasBackendPolicy;
use crate::{CanvasGradient, CanvasPath, Context2d, GradientKind, Rgba, make_surface};
use genet_fonts::FontSet;
use std::f64::consts::TAU;
use std::sync::Arc;

const AHEM: &[u8] = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf");

fn context(w: u32, h: u32) -> Context2d {
    let mut fonts = FontSet::without_system_fonts();
    assert!(fonts.register_face(AHEM.to_vec(), "Ahem", Default::default()));
    let surface = make_surface(CanvasBackendPolicy::ForceCpu, None, w, h);
    Context2d::new(surface, fonts, false)
}

fn px(ctx: &mut Context2d, x: i64, y: i64) -> [u8; 4] {
    let data = ctx.get_image_data([x, y, 1, 1]);
    [data[0], data[1], data[2], data[3]]
}

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const NONE: [u8; 4] = [0, 0, 0, 0];

#[test]
fn rectangles_fill_clear_and_composite() {
    let mut ctx = context(100, 50);
    ctx.set_style_color(false, "red");
    ctx.fill_rect(0.0, 0.0, 100.0, 50.0);
    assert_eq!(px(&mut ctx, 50, 25), RED);
    ctx.clear_rect(0.0, 0.0, 10.0, 10.0);
    assert_eq!([px(&mut ctx, 5, 5), px(&mut ctx, 15, 5)], [NONE, RED]);

    ctx.set_composite("copy");
    ctx.set_style_color(false, "#0f0");
    ctx.fill_rect(40.0, 20.0, 10.0, 10.0);
    assert_eq!([px(&mut ctx, 45, 25), px(&mut ctx, 80, 25)], [GREEN, NONE]);
}

#[test]
fn global_alpha_and_clips_apply() {
    let mut ctx = context(100, 50);
    ctx.set_style_color(false, "#f00");
    ctx.states.save();
    ctx.path.rect(ctx.ctm(), 0.0, 0.0, 50.0, 50.0);
    ctx.clip(None, FillRule::NonZero);
    ctx.set_global_alpha(0.5);
    ctx.fill_rect(0.0, 0.0, 100.0, 50.0);
    ctx.states.restore();
    let left = px(&mut ctx, 25, 25);
    assert!(left[0] == 255 && (127..=128).contains(&left[3]), "{left:?}");
    assert_eq!(px(&mut ctx, 75, 25), NONE);
    ctx.fill_rect(0.0, 0.0, 100.0, 50.0);
    assert_eq!(px(&mut ctx, 75, 25), RED);
}

#[test]
fn transforms_arcs_and_hit_testing() {
    let mut ctx = context(100, 100);
    ctx.translate(50.0, 50.0);
    ctx.scale(2.0, 2.0);
    let t = ctx.ctm();
    ctx.path
        .arc(t, (0.0, 0.0), 20.0, (0.0, TAU), false)
        .unwrap();
    ctx.set_style_color(false, "lime");
    ctx.fill(None, FillRule::NonZero);
    assert_eq!(
        [
            px(&mut ctx, 50, 50),
            px(&mut ctx, 50, 12),
            px(&mut ctx, 5, 5)
        ],
        [GREEN, GREEN, NONE]
    );
    assert!(ctx.is_point_in_path(None, 50.0, 89.0, FillRule::NonZero));
    assert!(!ctx.is_point_in_path(None, 92.0, 92.0, FillRule::NonZero));
    assert_eq!(
        ctx.path.arc(t, (0.0, 0.0), -1.0, (0.0, 1.0), false),
        Err(crate::PathError::IndexSize)
    );

    let mut edge = CanvasPath::new();
    edge.rect(kurbo::Affine::IDENTITY, 0.0, 0.0, 20.0, 20.0);
    ctx.set_transform([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    for (x, y) in [(0.0, 0.0), (10.0, 0.0), (20.0, 20.0), (0.0, 10.0)] {
        assert!(
            ctx.is_point_in_path(Some(&edge), x, y, FillRule::NonZero),
            "({x}, {y})"
        );
    }
    assert!(!ctx.is_point_in_path(Some(&edge), 10.0, -0.01, FillRule::NonZero));
    ctx.set_line_width(4.0);
    assert!(ctx.is_point_in_stroke(Some(&edge), 21.5, 10.0));
    assert!(!ctx.is_point_in_stroke(Some(&edge), 10.0, 10.0));
}

#[test]
fn shadows_draw_beneath_the_shape() {
    let mut ctx = context(100, 50);
    ctx.set_shadow_color("#0f0");
    ctx.set_shadow_offset(Some(50.0), Some(0.0));
    ctx.set_style_color(false, "red");
    ctx.fill_rect(0.0, 0.0, 50.0, 50.0);
    assert_eq!([px(&mut ctx, 25, 25), px(&mut ctx, 75, 25)], [RED, GREEN]);
}

#[test]
fn gradients_and_images_paint() {
    let mut ctx = context(100, 50);
    let mut gradient = CanvasGradient::new(GradientKind::Linear {
        from: (0.0, 0.0).into(),
        to: (100.0, 0.0).into(),
    });
    gradient.add_color_stop(0.0, "#f00").unwrap();
    gradient.add_color_stop(1.0, "#00f").unwrap();
    assert!(gradient.add_color_stop(1.5, "#00f").is_err());
    ctx.states.current.fill = Style::Gradient(Arc::new(gradient));
    ctx.fill_rect(0.0, 0.0, 100.0, 50.0);
    let (left, right) = (px(&mut ctx, 1, 25), px(&mut ctx, 98, 25));
    assert!(
        left[0] > 240 && left[2] < 15 && right[2] > 240 && right[0] < 15,
        "{left:?} {right:?}"
    );

    let image = ctx.snapshot().unwrap();
    let mut copy = context(100, 50);
    copy.draw_image(
        &image,
        Some([0.0, 0.0, 50.0, 50.0]),
        [50.0, 0.0, 50.0, 50.0],
    );
    let drawn = px(&mut copy, 51, 25);
    assert!(drawn[0] > 240 && drawn[3] == 255, "{drawn:?}");
    assert_eq!(px(&mut copy, 25, 25), NONE);
}

#[test]
fn image_data_round_trips_straight_alpha() {
    let mut ctx = context(10, 10);
    let data = [
        255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, 10, 20, 30, 255,
    ];
    ctx.put_image_data(&data, (2, 2), (4, 4), None);
    let back = ctx.get_image_data([4, 4, 2, 2]);
    assert_eq!(&back[..4], &data[..4]);
    assert_eq!(&back[4..8], &[0, 255, 0, 128]);
    assert_eq!(&back[8..12], &[0, 0, 0, 0]);
    assert_eq!(&back[12..], &data[12..]);
    assert_eq!(ctx.get_image_data([-1, -1, 1, 1]), vec![0; 4]);
    assert_eq!(ctx.get_image_data([6, 6, -2, -2])[..4], data[..4]);
}

#[test]
fn text_fills_measures_and_aligns() {
    let mut ctx = context(200, 50);
    ctx.set_font("20px Ahem");
    assert_eq!(ctx.states.current.text.font.serialize(), "20px Ahem");
    let metrics = ctx.measure_text("XX");
    assert!((metrics.width - 40.0).abs() < 1e-3, "{metrics:?}");
    assert!(
        (metrics.actual_ascent - 16.0).abs() < 1e-3 && (metrics.actual_descent - 4.0).abs() < 1e-3
    );
    ctx.set_style_color(false, "lime");
    ctx.fill_text("XX", 10.0, 30.0, None);
    assert_eq!(
        [
            px(&mut ctx, 15, 20),
            px(&mut ctx, 45, 20),
            px(&mut ctx, 55, 20)
        ],
        [GREEN, GREEN, NONE]
    );

    ctx.states.current.text.align = crate::keywords::TextAlign::Right;
    ctx.states.current.text.baseline = crate::keywords::TextBaseline::Top;
    ctx.fill_text("X", 200.0, 0.0, None);
    assert_eq!(
        [px(&mut ctx, 190, 10), px(&mut ctx, 175, 10)],
        [GREEN, NONE]
    );
    let mut squeezed = context(200, 50);
    squeezed.set_font("20px Ahem");
    squeezed.set_style_color(false, "lime");
    squeezed.fill_text("XXXX", 0.0, 30.0, Some(40.0));
    assert_eq!(
        [px(&mut squeezed, 35, 20), px(&mut squeezed, 45, 20)],
        [GREEN, NONE]
    );
    squeezed.fill_text("XXXX", 100.0, 30.0, Some(0.0));
    assert_eq!(px(&mut squeezed, 105, 20), NONE);
}

#[test]
fn opaque_contexts_start_black() {
    let mut fonts_free = Context2d::new(
        make_surface(CanvasBackendPolicy::ForceCpu, None, 4, 4),
        FontSet::without_system_fonts(),
        true,
    );
    assert_eq!(px(&mut fonts_free, 1, 1), [0, 0, 0, 255]);
    assert_eq!(
        Rgba::parse("red", Rgba::BLACK).unwrap().serialize(),
        "#ff0000"
    );
}

#[test]
fn opaque_contexts_stay_opaque() {
    let drawn = |draw: &dyn Fn(&mut Context2d)| {
        let surface = make_surface(CanvasBackendPolicy::ForceCpu, None, 40, 40);
        let mut ctx = Context2d::new(surface, FontSet::without_system_fonts(), true);
        ctx.set_style_color(false, "red");
        ctx.fill_rect(0.0, 0.0, 20.0, 40.0);
        draw(&mut ctx);
        [px(&mut ctx, 10, 10), px(&mut ctx, 30, 10)]
    };
    let black = [0, 0, 0, 255];
    assert_eq!(drawn(&|_| {}), [RED, black]);
    assert_eq!(drawn(&|ctx| ctx.clear_rect(0.0, 0.0, 40.0, 40.0)), [black; 2]);
    for op in ["copy", "source-in", "source-out", "destination-in", "destination-atop", "xor"] {
        let result = drawn(&|ctx| {
            ctx.set_composite(op);
            ctx.set_style_color(false, "rgba(0, 0, 0, 0)");
            ctx.fill_rect(0.0, 0.0, 40.0, 40.0);
        });
        let kept = if op == "xor" { RED } else { black };
        assert_eq!(result, [kept, black], "{op}");
    }
    assert_eq!(
        drawn(&|ctx| ctx.put_image_data(&[0, 255, 0, 0].repeat(1600), (40, 40), (0, 0), None)),
        [GREEN; 2]
    );
}

#[test]
fn a_layer_opened_under_a_flat_transform_draws_nothing() {
    let mut ctx = context(40, 40);
    ctx.scale(1.0, 0.0);
    ctx.begin_layer(Default::default());
    ctx.set_transform([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    ctx.set_style_color(false, "red");
    ctx.fill_rect(0.0, 0.0, 40.0, 40.0);
    ctx.end_layer();
    ctx.set_transform([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    ctx.set_style_color(false, "blue");
    ctx.fill_rect(20.0, 0.0, 20.0, 40.0);
    assert_eq!([px(&mut ctx, 10, 10), px(&mut ctx, 30, 10)], [NONE, [0, 0, 255, 255]]);
}

#[test]
fn command_buffers_decode_in_order() {
    use crate::cmd::{op, run};
    let mut ctx = context(100, 50);
    let text: Vec<u16> = "20px AhemX".encode_utf16().collect();
    let o = |code: u16| f64::from(code);
    #[rustfmt::skip]
    let cmds = [
        o(op::SET_STYLE_COLOR), 0.0, 0.0, 1.0, 0.0, 1.0,
        o(op::FILL_RECT), 0.0, 0.0, 10.0, 10.0,
        o(op::FILL), 0.0, 5.0, o(op::RECT), 20.0, 0.0, 10.0, 10.0,
        o(op::SET_FONT), 0.0, 9.0,
        o(op::FILL_TEXT), 9.0, 1.0, 40.0, 20.0, 0.0, 0.0,
    ];
    assert_eq!(run(&mut ctx, &cmds, &text, &()), Ok(()));
    assert_eq!(
        [
            px(&mut ctx, 5, 5),
            px(&mut ctx, 25, 5),
            px(&mut ctx, 45, 10)
        ],
        [GREEN, GREEN, GREEN]
    );
    assert_eq!(ctx.states.current.text.font.serialize(), "20px Ahem");
    let bad = [o(op::SAVE), o(op::FILL_RECT), 1.0];
    assert_eq!(
        run(&mut ctx, &bad, &[], &()),
        Err(crate::cmd::DecodeError { offset: 1 })
    );
    assert_eq!(ctx.states.depth(), 1);
}

#[test]
fn filter_css_validates_the_whole_list_and_resolves_lengths() {
    use crate::filter::Filter;
    use crate::font::FontBase;
    let parse = |s| {
        Filter::parse(
            s,
            FontBase {
                size: 12.0,
                ..FontBase::default()
            },
        )
    };
    assert_eq!(parse("BLUR( .5em )"), Some(Filter::Blur { x: 6.0, y: 6.0 }));
    let shadow = Some(Filter::DropShadow {
        dx: -2.0,
        dy: 0.0,
        deviation: [3.0; 2],
        color: Rgba::new(1.0, 0.0, 0.0, 0.5),
    });
    assert_eq!(parse("drop-shadow(rgba(255, 0, 0, .5) -2px 0 3px)"), shadow);
    assert_eq!(parse("drop-shadow(-2px 0 3px rgba(255, 0, 0, .5))"), shadow);
    for valid in ["none", "url(#glow)"] {
        assert_eq!(parse(valid), Some(Filter::None), "{valid}");
    }
    for valid in [
        "opacity(50%)",
        "hue-rotate(-.5turn)",
        "blur(3px) contrast()",
    ] {
        let filter = parse(valid).unwrap();
        assert_ne!(filter, Filter::None);
        assert!(!filter.native());
    }
    for invalid in [
        "",
        "inherit",
        "none blur()",
        "blur(-1px)",
        "blur(2)",
        "blur(2%)",
        "blur(1px) blur(1px 2px)",
        "invert(-5%)",
        "hue-rotate(1px)",
        "bogus()",
        "drop-shadow(red 1px)",
        "drop-shadow(1px 0 -1px)",
        "drop-shadow(red 1px 0 red)",
    ] {
        assert_eq!(parse(invalid), None, "{invalid}");
    }
}

#[test]
fn filter_drop_shadow_sees_global_alpha_before_compositing() {
    use crate::filter::Filter;
    let mut ctx = context(80, 40);
    ctx.set_style_color(false, "red");
    ctx.set_global_alpha(0.5);
    ctx.states.current.filter =
        Filter::parse("drop-shadow(20px 0 lime)", Default::default()).unwrap();
    ctx.fill_rect(5.0, 5.0, 40.0, 30.0);
    let src = px(&mut ctx, 10, 15);
    let both = px(&mut ctx, 35, 15);
    let shadow = px(&mut ctx, 55, 15);
    assert!(src[0] == 255 && (126..=129).contains(&src[3]), "{src:?}");
    assert!(
        shadow[1] == 255 && (126..=129).contains(&shadow[3]),
        "{shadow:?}"
    );
    assert!(
        (188..=194).contains(&both[3]) && (166..=174).contains(&both[0]),
        "{both:?}"
    );
    ctx.clear_rect(5.0, 5.0, 10.0, 20.0);
    assert_eq!(px(&mut ctx, 10, 15), NONE);
    assert_eq!(px(&mut ctx, 30, 15), both);
}

#[test]
fn filter_solid_shadow_uses_device_offsets_and_rounds_tint_once() {
    use crate::filter::Filter;
    let mut ctx = context(100, 50);
    ctx.scale(2.0, 2.0);
    ctx.set_style_color(false, "purple");
    ctx.set_global_alpha(0.5);
    ctx.states.current.filter =
        Filter::parse("drop-shadow(10px 5px orange)", Default::default()).unwrap();
    ctx.fill_rect(5.0, 5.0, 30.0, 15.0);
    let mut reference = context(100, 50);
    reference.set_style_color(false, "rgba(255,165,0,0.5)");
    reference.fill_rect(20.0, 15.0, 60.0, 30.0);
    reference.set_style_color(false, "rgba(128,0,128,0.5)");
    reference.fill_rect(10.0, 10.0, 60.0, 30.0);
    for (x, y) in [(15, 12), (30, 20), (75, 42), (85, 42)] {
        assert_eq!(px(&mut ctx, x, y), px(&mut reference, x, y));
    }
}

#[test]
fn filter_before_clip_and_canvas_shadow() {
    use crate::filter::Filter;
    let mut ctx = context(100, 40);
    ctx.path.rect(ctx.ctm(), 30.0, 0.0, 70.0, 40.0);
    ctx.clip(None, FillRule::NonZero);
    ctx.states.current.filter =
        Filter::parse("drop-shadow(30px 0 lime)", Default::default()).unwrap();
    ctx.set_shadow_color("red");
    ctx.set_shadow_offset(Some(40.0), None);
    ctx.fill_rect(4.0, 5.0, 10.0, 30.0);
    assert_eq!(px(&mut ctx, 8, 15), NONE);
    assert_eq!(px(&mut ctx, 38, 15), GREEN);
    assert_eq!(px(&mut ctx, 48, 15), RED);
    assert_eq!(px(&mut ctx, 78, 15), RED);
}

#[test]
fn filter_blur_spreads_alpha_and_restore_removes_it() {
    use crate::filter::Filter;
    let mut ctx = context(80, 40);
    ctx.states.save();
    ctx.states.current.filter = Filter::Blur { x: 3.0, y: 2.0 };
    ctx.fill_rect(10.0, 10.0, 20.0, 20.0);
    ctx.states.restore();
    ctx.fill_rect(50.0, 10.0, 20.0, 20.0);
    assert!((1..128).contains(&px(&mut ctx, 8, 20)[3]));
    assert_eq!(px(&mut ctx, 48, 20), NONE);
}

#[test]
fn filter_extreme_radius_is_bounded_before_sparse_decimation() {
    use crate::filter::Filter;
    use crate::lower::{Geometry, Paint, lower};
    use netrender::vello_backends::surface::{SurfaceFilter, SurfaceItem};

    let mut ctx = context(40, 40);
    let effect = Filter::parse("blur(1e30px)", Default::default()).unwrap();
    let Filter::Blur { x, .. } = effect else {
        panic!("lost valid CSS")
    };
    assert!((x * x).is_infinite());
    ctx.states.current.filter = effect;
    ctx.set_shadow_color("red");
    ctx.set_shadow_blur(f64::MAX);
    ctx.set_shadow_offset(Some(-f64::MAX), None);
    let items = lower(
        &ctx.states.current,
        Geometry::Rect(kurbo::Rect::new(0.0, 0.0, 10.0, 10.0)),
        Paint::solid(Rgba::BLACK),
    );
    let mut checked = 0;
    for item in items {
        let SurfaceItem::PushLayer(layer) = item else {
            continue;
        };
        match layer.filter {
            Some(SurfaceFilter::Blur {
                std_dev_x,
                std_dev_y,
            }) => {
                assert!((std_dev_x * std_dev_x + std_dev_y * std_dev_y).is_finite());
                checked += 1;
            },
            Some(SurfaceFilter::DropShadowOnly { dx, std_dev, .. }) => {
                assert!(dx.is_finite() && (std_dev * std_dev).is_finite());
                checked += 1;
            },
            None => {},
        }
    }
    assert_eq!(checked, 3);
}

#[test]
fn filter_asymmetric_drop_shadow_blurs_only_one_axis() {
    use crate::filter::Filter;
    let mut ctx = context(80, 40);
    ctx.states.current.filter = Filter::DropShadow {
        dx: 40.0,
        dy: 0.0,
        deviation: [3.0, 0.0],
        color: Rgba::BLACK,
    };
    ctx.fill_rect(10.0, 10.0, 20.0, 20.0);
    assert!((1..128).contains(&px(&mut ctx, 48, 20)[3]));
    assert_eq!(px(&mut ctx, 60, 8), NONE);
    assert_eq!(px(&mut ctx, 8, 20), NONE);
}
