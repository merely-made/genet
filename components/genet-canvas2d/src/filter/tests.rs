// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use super::*;
use crate::{
    CanvasBackendPolicy, Context2d,
    cmd::{self, op},
    make_surface,
};
use genet_fonts::FontSet;

fn context() -> Context2d {
    Context2d::new(
        make_surface(CanvasBackendPolicy::ForceCpu, None, 12, 6),
        FontSet::without_system_fonts(),
        false,
    )
}

fn apply(filter: &Filter, pixels: &mut [u8], (w, h): (u32, u32)) {
    use netrender::vello_backends::surface::{
        CpuSurface, SurfaceBatch, SurfaceDraw, SurfaceItem, SurfacePaint, SurfaceShape,
        graph::FilteredSource, premultiplied_pixmap,
    };
    let mut graph = netrender::vello_backends::surface::graph::FilterGraph::new(w, h);
    let image = premultiplied_pixmap(pixels.to_vec(), w as u16, h as u16).unwrap();
    graph
        .bitmap(image.into(), [0., 0., w as f32, h as f32], [0, 0, w, h])
        .unwrap();
    filter.append(&mut graph, w, h, [0.; 2]).unwrap();
    let mut surface = CpuSurface::new(w, h).unwrap();
    let paint = SurfacePaint::Filtered(
        FilteredSource {
            source: SurfaceBatch::default(),
            graph,
        }
        .into(),
    );
    let item = SurfaceItem::Draw(SurfaceDraw {
        paint,
        shape: SurfaceShape::Rect(kurbo::Rect::new(0., 0., w.into(), h.into())),
        transform: kurbo::Affine::IDENTITY,
        paint_transform: kurbo::Affine::IDENTITY,
    });
    surface.apply(&SurfaceBatch { items: vec![item] }).unwrap();
    surface.read([0, 0, w, h], pixels).unwrap();
}

fn filtered(text: &str, input: [u8; 4]) -> [u8; 4] {
    let mut pixels = input;
    let graph = Filter::parse(text, FontBase::default()).unwrap();
    for step in graph.steps() {
        apply(step, &mut pixels, (1, 1));
    }
    pixels
}

#[test]
fn css_effects_preserve_premultiplication_and_order() {
    let red = [255, 0, 0, 255];
    assert_eq!(filtered("brightness(.5)", red), [128, 0, 0, 255]);
    assert_eq!(filtered("contrast(0)", red), [128, 128, 128, 255]);
    assert_eq!(filtered("grayscale()", red), [54, 54, 54, 255]);
    assert_eq!(filtered("saturate(0%)", red), [54, 54, 54, 255]);
    assert_eq!(filtered("sepia(200%)", red), [100, 89, 69, 255]);
    assert_eq!(filtered("hue-rotate(.25turn)", red), [0, 91, 0, 255]);
    assert_eq!(filtered("opacity(0.5) invert()", red), [0, 128, 128, 128]);
    assert_eq!(
        filtered("invert() brightness(50%)", red),
        [0, 128, 128, 255]
    );
    assert_eq!(
        filtered("brightness(50%) invert()", red),
        [127, 255, 255, 255]
    );
    assert_eq!(filtered("invert()", [0; 4]), [0; 4]);
}

#[test]
fn resolved_lengths_and_whole_list_validation() {
    let font = FontBase {
        size: 10.,
        ..Default::default()
    };
    let steps =
        Filter::css_steps("blur(calc(1em + 2px)) blur(1vw)", font, Some([800., 600.])).unwrap();
    assert!(matches!(
        &steps[..],
        [
            CssStep::Effect(Filter::Blur { x: 12., y: 12. }),
            CssStep::Effect(Filter::Blur { x: 8., y: 8. })
        ]
    ));
    for invalid in [
        " ",
        "brightness(0%) grayscale(-1)",
        "blur(4%)",
        "contrast(1 2)",
    ] {
        assert!(Filter::parse(invalid, font).is_none(), "{invalid}");
    }
}

#[test]
fn transfer_functions_round_trip_and_operate_on_straight_channels() {
    let filter = Filter::Transfer(
        [
            Transfer::Table {
                values: vec![0., 1., 0.],
                discrete: false,
            },
            Transfer::Table {
                values: vec![0., 1.],
                discrete: true,
            },
            Transfer::Gamma(1., 2., 0.),
            Transfer::Linear(0.5, 0.),
        ]
        .into(),
    );
    let mut ctx = context();
    let mut wire = vec![op::SET_FILTER as f64];
    wire.extend(cmd::encode_filter(filter.clone()));
    cmd::run(&mut ctx, &wire, &[], &()).unwrap();
    assert_eq!(ctx.states.current.filter, filter);
    let mut px = [32, 64, 64, 128];
    apply(&filter, &mut px, (1, 1));
    assert_eq!(px, [32, 64, 16, 64]);
    // The command is rejected before a partial chain can become current.
    for bad in [
        &[22., 10., 1., 10., 1.][..],
        &[22., 7., 1., 1e15],
        &[22., 3., 0.],
    ] {
        assert!(cmd::run(&mut ctx, bad, &[], &()).is_err());
        assert_eq!(ctx.states.current.filter, filter);
    }
}

#[test]
fn convolution_rotates_kernel_and_honors_edges_and_preserved_alpha() {
    for (edge, last) in [(0, 64), (1, 255), (2, 0)] {
        let kernel = Kernel {
            size: [3, 1],
            target: [1, 0],
            weights: vec![1., 0., 0.],
            divisor: 1.,
            bias: 0.,
            edge,
            preserve_alpha: false,
        };
        let mut px = [255, 0, 0, 255, 0, 64, 0, 64];
        apply(&Filter::Convolve(kernel.clone().into()), &mut px, (2, 1));
        assert_eq!(&px[..4], &[0, 64, 0, 64]);
        assert_eq!(px[7], last);
        let mut px = [255, 0, 0, 255, 0, 64, 0, 64];
        apply(
            &Filter::Convolve(
                Kernel {
                    preserve_alpha: true,
                    ..kernel
                }
                .into(),
            ),
            &mut px,
            (2, 1),
        );
        assert_eq!(&px[..4], &[0, 255, 0, 255]);
    }
}

#[test]
fn turbulence_depends_on_parameters_but_not_source() {
    let base = Noise {
        frequency: [0.11, 0.17],
        octaves: 3,
        seed: 3,
        fractal: false,
        stitch: false,
    };
    let render = |n: Noise, start| {
        let mut pixels = [start; 256];
        apply(&Filter::Noise(n), &mut pixels, (8, 8));
        for p in pixels.chunks_exact(4) {
            assert!(p[..3].iter().all(|&v| v <= p[3]));
        }
        pixels
    };
    assert_eq!(render(base, 0), render(base, 255));
    for changed in [
        Noise { seed: 4, ..base },
        Noise { octaves: 1, ..base },
        Noise {
            fractal: true,
            ..base
        },
        Noise {
            stitch: true,
            ..base
        },
    ] {
        assert_ne!(render(base, 0), render(changed, 0));
    }
}

#[test]
fn filtered_group_does_not_read_or_recolor_destination() {
    let mut ctx = context();
    ctx.set_style_color(false, "blue");
    ctx.fill_rect(0., 0., 12., 6.);
    ctx.begin_layer(Filter::parse("invert()", FontBase::default()).unwrap());
    ctx.set_style_color(false, "red");
    ctx.fill_rect(2., 1., 8., 4.);
    ctx.clear_rect(4., 2., 2., 2.);
    ctx.end_layer();
    assert_eq!(ctx.get_image_data([2, 2, 1, 1]), [0, 255, 255, 255]);
    assert_eq!(ctx.get_image_data([4, 2, 1, 1]), [0, 0, 255, 255]);
    assert_eq!(ctx.get_image_data([11, 2, 1, 1]), [0, 0, 255, 255]);
}

#[test]
fn malformed_svg_edges_and_resources_do_not_replace_state() {
    let mut ctx = context();
    let old = Filter::parse("invert()", FontBase::default()).unwrap();
    ctx.states.current.filter = old.clone();
    // One node, default regions. Only SourceGraphic and SourceAlpha exist.
    for (input, body) in [
        (2., &[12., 0., 0.][..]),
        (0., &[15., 2., 0., 2.]),
        (0., &[17., 1., 2., 4.]),
        (0., &[21., 123., 0., 0.]),
        (0., &[19., 1., 1., 1., 1., 1., 1., 1., 2., 0.]),
        (0., &[12., 0., f64::INFINITY]),
    ] {
        let mut wire = vec![op::SET_FILTER as f64, 11., 1., 1., 0.];
        wire.extend([0.; 8]);
        wire.extend([input, 0., 1.]);
        wire.extend([0.; 8]);
        wire.extend_from_slice(body);
        assert!(cmd::run(&mut ctx, &wire, &[], &()).is_err());
        assert_eq!(ctx.states.current.filter, old);
    }
}

#[test]
fn single_effects_sample_outside_the_canvas_too() {
    let mut ctx = context();
    ctx.states.current.filter = Filter::parse("blur(1px)", Default::default()).unwrap();
    ctx.set_style_color(false, "white");
    ctx.fill_rect(12., 0., 8., 6.);
    let edge = ctx.get_image_data([11, 3, 1, 1]);
    assert!(edge[3] > 0 && edge[3] < 128, "{edge:?}");
    ctx.states.current.filter =
        Filter::parse("drop-shadow(5px 0px red)", Default::default()).unwrap();
    ctx.fill_rect(-4., 0., 3., 3.);
    assert_eq!(ctx.get_image_data([2, 1, 1, 1]), [255, 0, 0, 255]);
    assert_eq!(ctx.refused, 0);
}

#[test]
fn chain_samples_off_bitmap_source_before_final_clipping() {
    let mut ctx = context();
    ctx.states.current.filter =
        Filter::parse("invert() drop-shadow(5px 0px red)", Default::default()).unwrap();
    ctx.set_style_color(false, "blue");
    ctx.fill_rect(-4., 0., 3., 3.);
    assert_eq!(ctx.get_image_data([2, 1, 1, 1]), [255, 0, 0, 255]);
    assert_eq!(ctx.get_image_data([4, 1, 1, 1]), [0; 4]);
    assert_eq!(ctx.refused, 0);
}

#[test]
fn blur_reaches_the_visible_edge_inside_a_filtered_group() {
    let mut ctx = context();
    let graph = Filter::parse("blur(1px) brightness(0.5)", Default::default()).unwrap();
    ctx.begin_layer(graph);
    ctx.set_style_color(false, "white");
    ctx.fill_rect(12., 0., 8., 6.);
    ctx.end_layer();
    let px = ctx.get_image_data([11, 3, 1, 1]);
    assert!((70..=80).contains(&px[3]), "{px:?}");
    assert!((125..=130).contains(&px[0]), "{px:?}");
    assert_eq!(ctx.get_image_data([8, 3, 1, 1]), [0; 4]);
}

#[test]
fn excessive_scratch_is_rejected_before_allocating() {
    let mut ctx = context();
    ctx.states.current.filter =
        Filter::parse("blur(100000px) invert(1)", Default::default()).unwrap();
    ctx.fill_rect(0., 0., 5., 5.);
    assert_eq!(ctx.refused, 1);
    assert_eq!(ctx.get_image_data([2, 2, 1, 1]), [0; 4]);
}

#[test]
fn clipping_an_image_to_the_scratch_surface_does_not_rescale_it() {
    use super::svg::{Node, Op, Region};
    use netrender::vello_backends::surface::premultiplied_pixmap;

    // The left half of the image is outside the canvas, not the left
    // half of the visible bitmap. Only blue should reach the destination.
    let pixels = [[255u8, 0, 0, 255].repeat(12), [0, 0, 255, 255].repeat(12)].concat();
    let image = premultiplied_pixmap(pixels, 24, 1).unwrap();
    let filter = Svg {
        wire: Box::default(),
        region: Region(true, [(1, -1.), (1, 0.), (1, 2.), (1, 1.)]),
        object: false,
        nodes: vec![Node {
            inputs: [0; 2],
            linear: false,
            region: Region(false, [(0, 0.); 4]),
            op: Op::Bitmap(image.into(), 0, false),
        }],
    };
    let mut ctx = context();
    ctx.states.current.filter = Filter::Svg(filter.into());
    ctx.fill_rect(0., 0., 12., 6.);
    assert_eq!(ctx.get_image_data([2, 3, 1, 1]), [0, 0, 255, 255]);
}
