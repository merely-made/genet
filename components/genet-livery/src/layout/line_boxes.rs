use buckram::LineBox;

use super::*;
use crate::{
    paint::used_font_size,
    text::{AtomicBox, FragmentLookup},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BaselineRule {
    First { scrolls: bool },
    Last { scrolls: bool },
    ControlLine,
    BottomEdge,
}

#[derive(Default)]
pub(in crate::layout) struct AtomicBoxes {
    flow: FlowAxes,
    rules: Vec<(BoxId, BaselineRule)>,
    laid_out: Vec<LineBox>,
    baselines: Vec<Option<f32>>,
}

impl AtomicBoxes {
    pub(in crate::layout) fn new<'a, D>(
        dom: &D,
        boxes: &GeneratedBoxTree<D::NodeId>,
        flow: FlowAxes,
        atomics: impl Iterator<Item = (BoxId, &'a ComputedValues)>,
    ) -> Self
    where
        D: LayoutDom,
        D::NodeId: Copy + Eq + Hash,
    {
        Self {
            flow,
            rules: atomics
                .map(|(source, style)| (source, baseline_rule(dom, boxes, source, style)))
                .collect(),
            ..Self::default()
        }
    }

    pub(in crate::layout) fn laid_out(&self) -> &[LineBox] {
        &self.laid_out
    }

    pub(in crate::layout) fn swap(&mut self, boxes: Vec<LineBox>) -> Vec<LineBox> {
        std::mem::replace(&mut self.laid_out, boxes)
    }

    pub(in crate::layout) fn align(
        &mut self,
        mut control_line: impl FnMut(BoxId, f32) -> Option<f32>,
    ) {
        self.baselines.clear();
        self.baselines
            .extend(
                self.rules
                    .iter()
                    .zip(&self.laid_out)
                    .map(|((source, rule), line_box)| {
                        let size = line_box.size;
                        let block = self
                            .flow
                            .logical_size(PhysicalSize {
                                width: size.width,
                                height: size.height,
                            })
                            .block;
                        let exported = |baseline: Option<f32>, scrolls| {
                            baseline.map(|value| {
                                if scrolls {
                                    value.clamp(0.0, block.max(0.0))
                                } else {
                                    value
                                }
                            })
                        };
                        match rule {
                            BaselineRule::First { scrolls } => {
                                exported(line_box.baselines.first, *scrolls)
                            },
                            BaselineRule::Last { scrolls } => {
                                exported(line_box.baselines.last, *scrolls)
                            },
                            BaselineRule::ControlLine => control_line(*source, size.height),
                            BaselineRule::BottomEdge => None,
                        }
                        .filter(|baseline| baseline.is_finite())
                    }),
            );
    }
}

impl<Id> FragmentLookup<Id> for AtomicBoxes {
    fn rect(&self, _id: Id) -> Option<&Fragment> {
        None
    }

    fn atomic_box(&self, index: usize, source: BoxId) -> Option<AtomicBox> {
        let line_box = self.laid_out.get(index)?;
        debug_assert_eq!(
            self.rules.get(index).map(|(source, _)| *source),
            Some(source),
            "a line asks for its boxes in the order they were built"
        );
        Some(AtomicBox {
            width: line_box.size.width,
            height: line_box.size.height,
            contribution: line_box.contribution,
            baseline: self.baselines.get(index).copied().flatten(),
        })
    }
}

fn baseline_rule<D>(
    dom: &D,
    boxes: &GeneratedBoxTree<D::NodeId>,
    source: BoxId,
    style: &ComputedValues,
) -> BaselineRule
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let css_box = &boxes[source];
    if css_box.replaced || containment::hides_baselines(style, css_box) {
        return BaselineRule::BottomEdge;
    }
    let block_overflow = if css_box.flow.is_horizontal() {
        style.overflow_y
    } else {
        style.overflow_x
    };
    let scrolls = !matches!(block_overflow, CssOverflow::Visible | CssOverflow::Clip);
    if css_box.display.internal_table == Some(InternalTableRole::Wrapper) {
        return BaselineRule::First { scrolls: false };
    }
    let control = match css_box.origin {
        BoxOrigin::Element(node) => control_content(dom, node),
        _ => None,
    };
    match control {
        Some(ControlContent::Line) => return BaselineRule::ControlLine,
        Some(ControlContent::Widget) => return BaselineRule::BottomEdge,
        Some(ControlContent::Children) | None => {},
    }
    match style.baseline_source {
        livery::values::BaselineSource::First => return BaselineRule::First { scrolls },
        livery::values::BaselineSource::Last => return BaselineRule::Last { scrolls },
        livery::values::BaselineSource::Auto => {},
    }
    match css_box.display.inside {
        Some(DisplayInside::Flex | DisplayInside::Grid) => BaselineRule::First { scrolls },
        _ if scrolls && control.is_none() => BaselineRule::BottomEdge,
        _ => BaselineRule::Last { scrolls },
    }
}

#[derive(Clone, Copy)]
enum ControlContent {
    Line,
    Widget,
    Children,
}

fn control_content<D>(dom: &D, node: D::NodeId) -> Option<ControlContent>
where
    D: LayoutDom,
{
    let name = dom.element_name(node)?;
    if name.ns.as_str() != "http://www.w3.org/1999/xhtml" {
        return None;
    }
    let attribute =
        |local: &str| dom.attribute(node, &Namespace::from(""), &LocalName::from(local));
    let one_line = match name.local.as_str().to_ascii_lowercase().as_str() {
        "input" => !matches!(
            attribute("type").map(str::to_ascii_lowercase).as_deref(),
            Some("checkbox" | "radio" | "range" | "color" | "file" | "image" | "hidden")
        ),
        "select" => {
            attribute("multiple").is_none()
                && attribute("size")
                    .and_then(crate::presentational_hints::parse_non_negative_integer_px)
                    .is_none_or(|size| size <= 1.0)
        },
        "textarea" => false,
        "button" => return Some(ControlContent::Children),
        _ => return None,
    };
    Some(if one_line {
        ControlContent::Line
    } else {
        ControlContent::Widget
    })
}

pub(in crate::layout) fn control_line_baseline(
    computed: &ComputedValues,
    containing_width: f32,
    border_box_height: f32,
    (above, line_height): (f32, f32),
) -> f32 {
    let font_size = used_font_size(computed);
    let top = absolute_length_percentage(computed.padding_top.0, font_size, 16.0, containing_width)
        + border_width_px(
            computed.border_top_style,
            computed.border_top_width,
            font_size,
        );
    let (_, edges) = box_edges(computed, font_size, containing_width);
    let content = border_box_height - edges;
    top + (content - line_height) * 0.5 + above
}
