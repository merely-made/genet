use genet_livery::{Device, LiveryDocument, StyleSet};
use genet_static_dom::StaticDocument;
use paint_list_api::{LayoutTransform, PaintCmd, PaintList};

const AHEM: &[u8] = include_bytes!("../../../tests/fixtures/wpt/tests/fonts/Ahem.ttf");
const CSS: &str = "@font-face { font-family: a; src: url(a.ttf); }
    body { margin: 0; font: 10px/20px a }
    b { display: inline-block; width: 10.4px; height: 8.3px; background: lime; border: 1px solid }
    i { font-style: normal; background: aqua }
    .up { vertical-align: 3.4px } .down { vertical-align: -2.7px }
    .thin { font-weight: 400 } .turned { writing-mode: vertical-rl }";

fn commands(body: &str, resolution: f32) -> Vec<PaintCmd> {
    let dom = StaticDocument::parse(&format!("<!DOCTYPE html><html><body>{body}</body></html>"));
    let device = Device {
        resolution,
        ..Device::screen(400.0, 300.0)
    };
    let mut document = LiveryDocument::new(dom, StyleSet::page(&[CSS]), device);
    document.set_font_resource("a.ttf", AHEM.to_vec());
    document.frame(400, 300).unwrap().commands().to_vec()
}

fn edges(commands: &[PaintCmd]) -> Vec<f32> {
    let bounds = commands.iter().filter_map(|command| match command {
        PaintCmd::DrawRect(item) => Some(item.placement.bounds),
        PaintCmd::DrawBorder(item) => Some(item.placement.bounds),
        _ => None,
    });
    bounds
        .flat_map(|area| [area.min.x, area.min.y, area.max.x, area.max.y])
        .collect()
}

fn baselines(commands: &[PaintCmd]) -> Vec<f32> {
    let mut turn = LayoutTransform::identity();
    let mut baselines = Vec::new();
    for command in commands {
        match command {
            PaintCmd::PushTransform(spec) => turn = spec.transform,
            PaintCmd::PopTransform => turn = LayoutTransform::identity(),
            PaintCmd::DrawText(run) => {
                let y = run.glyphs[0].point.y;
                baselines.push(if turn.m11 == 0.0 {
                    turn.m41 + turn.m21 * y
                } else {
                    turn.m42 + turn.m22 * y
                });
            },
            _ => {},
        }
    }
    baselines
}

fn assert_whole(places: &[f32], resolution: f32, body: &str) {
    for place in places {
        let dots = place * resolution;
        assert!(
            (dots - dots.round()).abs() < 0.001,
            "{place} at {resolution} in {body}"
        );
    }
}

#[test]
fn boxes_and_letters_of_a_line_stand_on_whole_device_pixels() {
    let line = "x<b></b>x<b class=up>x</b><i class=up>xx</i><i class=down>x</i><b class=down></b>";
    for resolution in [1.0, 1.5, 2.0] {
        for body in [line.to_owned(), format!("<div class=turned>{line}</div>")] {
            let painted = commands(&body, resolution);
            let (edges, baselines) = (edges(&painted), baselines(&painted));
            assert!(edges.len() == 32 && baselines.len() == 6, "{painted:?}");
            assert_whole(&edges, resolution, &body);
            assert_whole(&baselines, resolution, &body);
        }
    }
}

#[test]
fn a_finer_display_keeps_finer_places() {
    let places = |resolution| baselines(&commands("x<i class=up>x</i>", resolution));
    assert_eq!(places(1.0), [16.0, 13.0]);
    assert_eq!(places(2.0), [16.5, 13.0]);
    assert_eq!(places(5.0), [16.4, 13.0]);
}

fn letters(commands: &[PaintCmd]) -> Vec<f32> {
    let runs = commands.iter().filter_map(|command| match command {
        PaintCmd::DrawText(run) => Some(run),
        _ => None,
    });
    runs.map(|run| (run.glyphs[0].point.x * 100.0).round() / 100.0)
        .collect()
}

#[test]
fn letters_keep_their_exact_place_along_the_line() {
    let line = "x<b class=thin>x</b><b class=thin>x</b>x";
    for resolution in [1.0, 2.0] {
        let places = letters(&commands(line, resolution));
        assert_eq!(places, [0.0, 34.8, 11.0, 23.4], "{resolution}");
    }
}
