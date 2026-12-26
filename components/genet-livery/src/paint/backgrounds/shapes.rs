use kurbo::{Affine, BezPath, PathEl, Point, Shape};

use super::*;

const ROUNDNESS: f32 = 0.552_284_8;
const STROKE_TOLERANCE: f64 = 0.05;

pub(in crate::paint) fn letters<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    id: D::NodeId,
    text: &mut PaintText<'_, D::NodeId>,
) -> Option<PathData>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let style = styles.get(id)?;
    let clips = style.background_clip.items();
    if !clips.iter().any(|clip| clip.shows_text()) || !has_background(style) {
        return None;
    }
    let lines = text.lines.as_shapes();
    let mut commands = Vec::new();
    let mut waiting = vec![(id, style)];
    while let Some((node, inherited)) = waiting.pop() {
        let style = match dom.kind(node) {
            NodeKind::Element if node != id => {
                let Some(style) = styles.get(node) else {
                    continue;
                };
                if style.display == Display::None
                    || matches!(style.position, Position::Absolute | Position::Fixed)
                {
                    continue;
                }
                text.system
                    .prepare_inline_children(text.frame, dom, styles, fragments, node, style);
                style
            },
            _ => inherited,
        };
        waiting.extend(dom.flat_children(node).map(|child| (child, style)));
        let prepared = text.frame.peek(node, &lines, &mut commands);
        if !prepared
            && dom.kind(node).is_text()
            && inherited.visibility == Visibility::Visible
            && let Some(value) = dom.text(node)
            && let Some(fragment) = fragments.get(node)
            && paintable_fragment(fragment)
        {
            text.system
                .emit_single(text.frame, value, inherited, fragment, &mut commands);
        }
    }
    Some(shape_of(&commands, &text.system.letters()))
}

pub(in crate::paint) fn shape_of(commands: &[PaintCmd], letters: &Letters) -> PathData {
    let mut shape = PathData::default();
    let mut turns = vec![Affine::IDENTITY];
    for command in commands {
        let turn = turns.last().copied().unwrap_or_default();
        match command {
            PaintCmd::PushTransform(spec) => turns.push(turn * affine(spec)),
            PaintCmd::PopTransform => {
                turns.pop();
            },
            PaintCmd::DrawText(run) => {
                for glyph in &run.glyphs {
                    let Some(outline) =
                        letters.glyph(run.font_instance, run.font_size, glyph.index)
                    else {
                        continue;
                    };
                    let place =
                        Affine::translate((f64::from(glyph.point.x), f64::from(glyph.point.y)))
                            * Affine::scale(outline.scale);
                    add(&mut shape, turn * place * &*outline.path);
                }
            },
            PaintCmd::DrawRect(rect) => {
                let bounds = rect.placement.bounds;
                let corner = |point: LayoutPoint| (f64::from(point.x), f64::from(point.y));
                let rect = kurbo::Rect::from_points(corner(bounds.min), corner(bounds.max));
                add(&mut shape, turn * rect.to_path(STROKE_TOLERANCE));
            },
            PaintCmd::DrawStroke(line) => {
                let style = kurbo::Stroke::new(f64::from(line.width)).with_caps(match line.cap {
                    StrokeCap::Round => kurbo::Cap::Round,
                    StrokeCap::Square => kurbo::Cap::Square,
                    StrokeCap::Butt => kurbo::Cap::Butt,
                });
                let style = match &line.dash {
                    Some(dash) => style.with_dashes(
                        f64::from(dash.offset),
                        dash.intervals.iter().copied().map(f64::from),
                    ),
                    None => style,
                };
                let stroked = kurbo::stroke(
                    outline(&line.path).elements().iter().copied(),
                    &style,
                    &kurbo::StrokeOpts::default(),
                    STROKE_TOLERANCE,
                );
                add(&mut shape, turn * stroked);
            },
            _ => {},
        }
    }
    shape
}

pub(super) fn border_area(style: &ComputedValues, fragment: &Fragment) -> PathData {
    let outside = bounds(fragment);
    let inside = background_box_rect(style, outside, BackgroundBox::PaddingBox);
    let radius = border_radius(style, fragment);
    let mut shape = PathData::default();
    add(&mut shape, rounded(outside, radius));
    if !inside.is_empty() {
        let hole = rounded(inside, radius_inside(radius, outside, inside));
        append(&mut shape, &hole.reverse_subpaths());
    }
    shape
}

pub(crate) fn affine(spec: &TransformSpec) -> Affine {
    let matrix = &spec.transform;
    let origin = (f64::from(spec.origin.x), f64::from(spec.origin.y));
    let turn = Affine::new(
        [
            matrix.m11, matrix.m12, matrix.m21, matrix.m22, matrix.m41, matrix.m42,
        ]
        .map(f64::from),
    );
    Affine::translate(origin) * turn * Affine::translate((-origin.0, -origin.1))
}

fn add(shape: &mut PathData, path: BezPath) {
    if path.area() < 0.0 {
        append(shape, &path.reverse_subpaths());
    } else {
        append(shape, &path);
    }
}

fn append(shape: &mut PathData, path: &BezPath) {
    let at = |point: Point| LayoutPoint::new(point.x as f32, point.y as f32);
    let commands = path.elements().iter().map(|element| match *element {
        PathEl::MoveTo(to) => PathCommand::MoveTo(at(to)),
        PathEl::LineTo(to) => PathCommand::LineTo(at(to)),
        PathEl::QuadTo(control, to) => PathCommand::QuadTo {
            control: at(control),
            to: at(to),
        },
        PathEl::CurveTo(control1, control2, to) => PathCommand::CurveTo {
            control1: at(control1),
            control2: at(control2),
            to: at(to),
        },
        PathEl::ClosePath => PathCommand::Close,
    });
    shape.commands.extend(commands);
}

fn outline(path: &PathData) -> BezPath {
    let at = |point: LayoutPoint| Point::new(f64::from(point.x), f64::from(point.y));
    path.commands
        .iter()
        .map(|command| match *command {
            PathCommand::MoveTo(to) => PathEl::MoveTo(at(to)),
            PathCommand::LineTo(to) => PathEl::LineTo(at(to)),
            PathCommand::QuadTo { control, to } => PathEl::QuadTo(at(control), at(to)),
            PathCommand::CurveTo {
                control1,
                control2,
                to,
            } => PathEl::CurveTo(at(control1), at(control2), at(to)),
            PathCommand::Close => PathEl::ClosePath,
        })
        .collect()
}

fn rounded(rect: LayoutRect, radius: BorderRadius) -> BezPath {
    let (min, max) = (rect.min, rect.max);
    let widest =
        |first: LayoutSize, second: LayoutSize| rect.width() / (first.width + second.width);
    let highest =
        |first: LayoutSize, second: LayoutSize| rect.height() / (first.height + second.height);
    let shrink = [
        widest(radius.top_left, radius.top_right),
        widest(radius.bottom_left, radius.bottom_right),
        highest(radius.top_left, radius.bottom_left),
        highest(radius.top_right, radius.bottom_right),
    ]
    .into_iter()
    .filter(|share| share.is_finite())
    .fold(1.0, f32::min);
    let [top_left, top_right, bottom_right, bottom_left] = [
        radius.top_left,
        radius.top_right,
        radius.bottom_right,
        radius.bottom_left,
    ]
    .map(|corner| LayoutSize::new(corner.width * shrink, corner.height * shrink));
    let rest = 1.0 - ROUNDNESS;
    let point = |x: f32, y: f32| Point::new(f64::from(x), f64::from(y));
    let mut path = BezPath::new();
    path.move_to(point(min.x + top_left.width, min.y));
    path.line_to(point(max.x - top_right.width, min.y));
    path.curve_to(
        point(max.x - top_right.width * rest, min.y),
        point(max.x, min.y + top_right.height * rest),
        point(max.x, min.y + top_right.height),
    );
    path.line_to(point(max.x, max.y - bottom_right.height));
    path.curve_to(
        point(max.x, max.y - bottom_right.height * rest),
        point(max.x - bottom_right.width * rest, max.y),
        point(max.x - bottom_right.width, max.y),
    );
    path.line_to(point(min.x + bottom_left.width, max.y));
    path.curve_to(
        point(min.x + bottom_left.width * rest, max.y),
        point(min.x, max.y - bottom_left.height * rest),
        point(min.x, max.y - bottom_left.height),
    );
    path.line_to(point(min.x, min.y + top_left.height));
    path.curve_to(
        point(min.x, min.y + top_left.height * rest),
        point(min.x + top_left.width * rest, min.y),
        point(min.x + top_left.width, min.y),
    );
    path.close_path();
    path
}
