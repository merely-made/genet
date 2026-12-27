use super::*;

pub(crate) struct InlineAtom<Id> {
    pub(super) source: Id,
    pub(super) owners: Vec<Id>,
    pub(super) index: usize,
    pub(super) kind: AtomKind,
    pub(super) fragment: Fragment,
    pub(super) line_width: f32,
    pub(super) line_box_height: f32,
    pub(super) baseline: f32,
    pub(super) margin_left: f32,
    pub(super) margin_top: f32,
    pub(super) vertical_align: VerticalAlign,
    pub(super) font_size: f32,
    pub(super) line_height: f32,
    pub(super) sticks: bool,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum AtomKind {
    Atomic(usize),
    Edge {
        opening: bool,
        left: bool,
        paint: bool,
        is_cloned: bool,
    },
    Empty,
    Anchor,
    Space,
}

#[derive(Clone, Copy)]
pub(super) struct EdgeSide {
    pub(super) opening: bool,
    pub(super) is_cloned: bool,
}

pub(super) struct AtomicSize {
    pub(super) fragment: Fragment,
    pub(super) baseline: Option<f32>,
    pub(super) mode: livery::values::WritingMode,
    pub(super) central_baseline: bool,
}

impl<Id: Copy> InlineAtom<Id> {
    pub(super) fn anchor(source: Id, owners: &[Id], index: usize) -> Self {
        Self {
            source,
            owners: owners.to_vec(),
            index,
            kind: AtomKind::Anchor,
            fragment: Fragment::default(),
            line_width: 0.0,
            line_box_height: 0.0,
            baseline: 0.0,
            margin_left: 0.0,
            margin_top: 0.0,
            vertical_align: VerticalAlign::Baseline,
            font_size: 0.0,
            line_height: 0.0,
            sticks: false,
        }
    }

    pub(super) fn space(source: Id, owners: &[Id], index: usize) -> Self {
        Self {
            kind: AtomKind::Space,
            ..Self::anchor(source, owners, index)
        }
    }

    pub(super) fn empty(source: Id, owners: &[Id], index: usize, style: &ComputedValues) -> Self {
        let font_size = crate::paint::used_font_size(style);
        Self {
            kind: AtomKind::Empty,
            vertical_align: style.vertical_align,
            font_size,
            line_height: crate::layout::line_height_px(&style.line_height, font_size),
            ..Self::anchor(source, owners, index)
        }
    }

    pub(super) fn edges(
        source: Id,
        owners: &[Id],
        index: usize,
        style: &ComputedValues,
        EdgeSide { opening, is_cloned }: EdgeSide,
        percentage_basis: f32,
    ) -> impl Iterator<Item = Self> {
        let left = is_line_left(style, opening);
        let mut parts = edge_widths(style, left, percentage_basis);
        if !opening {
            parts.reverse();
        }
        parts
            .into_iter()
            .filter(|(width, _)| takes_space(*width))
            .map(move |(width, paint)| Self {
                kind: AtomKind::Edge {
                    opening,
                    left,
                    paint,
                    is_cloned,
                },
                fragment: Fragment {
                    width,
                    ..Fragment::default()
                },
                line_width: width,
                ..Self::empty(source, owners, index, style)
            })
    }

    pub(super) fn atomic(
        source: Id,
        owners: &[Id],
        index: usize,
        ordinal: usize,
        style: &ComputedValues,
        size: AtomicSize,
        percentage_basis: f32,
    ) -> Self {
        let font_size = crate::paint::used_font_size(style);
        let (line_width, line_box_height, margin_left, margin_top) =
            margin_box(style, size.mode, size.fragment, font_size, percentage_basis);
        let baseline = if !size.mode.is_vertical() {
            size.baseline
                .map_or(line_box_height, |baseline| margin_top + baseline)
        } else if size.central_baseline {
            line_box_height / 2.0
        } else {
            line_box_height
        };
        Self {
            kind: AtomKind::Atomic(ordinal),
            fragment: size.fragment,
            line_width,
            line_box_height,
            baseline,
            margin_left,
            margin_top,
            ..Self::empty(source, owners, index, style)
        }
    }
}

pub(super) fn separates_text(style: &ComputedValues, opening: bool) -> bool {
    const SOME_WIDTH: f32 = 1000.0;
    style.vertical_align != VerticalAlign::Baseline
        || edge_widths(style, is_line_left(style, opening), SOME_WIDTH)
            .iter()
            .any(|(width, _)| takes_space(*width))
}

fn is_line_left(style: &ComputedValues, opening: bool) -> bool {
    opening == (style.direction == Direction::Ltr)
}

fn edge_widths(style: &ComputedValues, left: bool, percentage_basis: f32) -> [(f32, bool); 2] {
    let sides = inline_decoration_edges(style, percentage_basis);
    [
        (inline_axis_margin(style, left, percentage_basis), false),
        (inline_axis_decoration(style, sides, left), true),
    ]
}

fn takes_space(width: f32) -> bool {
    width.is_finite() && width.abs() > f32::EPSILON
}

fn margin_box(
    style: &ComputedValues,
    line_mode: livery::values::WritingMode,
    fragment: Fragment,
    font_size: f32,
    percentage_basis: f32,
) -> (f32, f32, f32, f32) {
    let margins = [
        style.margin_top,
        style.margin_right,
        style.margin_bottom,
        style.margin_left,
    ]
    .map(|value| inline_margin_px(value, font_size, percentage_basis));
    let [start, end, over, under] = line_relative_sides(line_mode).map(|side| margins[side]);
    (
        fragment.width + start + end,
        fragment.height + over + under,
        start,
        over,
    )
}
