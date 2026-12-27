use buckram::{ContentAlignment, ContentPosition, OverflowAlignment};
use layout_dom_api::FormControl;
use livery::values::Appearance;

use super::*;

/// The arrow of a drop-down with the gap before it.
const ARROW_ROOM: f32 = 14.0;

/// What a control takes up by itself.
#[derive(Clone, Copy)]
enum NaturalSize {
    /// The size of its content, whatever that is.
    Content(f32, f32),
    /// As much as it takes at least. Its content can make it larger.
    AtLeast(f32, f32),
    /// Its length in the direction of text and its thickness, with padding and border.
    Bar(f32, f32),
}

fn html_name<D: LayoutDom>(dom: &D, id: D::NodeId) -> Option<&str> {
    dom.element_name(id)
        .filter(|name| name.ns.as_str() == "http://www.w3.org/1999/xhtml")
        .map(|name| name.local.as_str())
}

fn natural_size<D: LayoutDom>(
    dom: &D,
    id: D::NodeId,
    computed: &ComputedValues,
    font_size: f32,
) -> Option<NaturalSize> {
    let attribute = |local: &str| dom.attribute(id, &Namespace::from(""), &LocalName::from(local));
    let count = |local: &str, default: f32| {
        attribute(local)
            .and_then(crate::presentational_hints::parse_non_negative_integer_px)
            .filter(|value| *value > 0.0)
            .unwrap_or(default)
    };
    let letter = font_size * 0.5;
    let line = line_height_px(&computed.line_height, font_size);
    let button = NaturalSize::AtLeast(2.0 * letter, line);
    Some(match FormControl::of(dom, id) {
        Some(FormControl::CheckBox(_) | FormControl::Radio { .. }) => NaturalSize::Bar(13.0, 13.0),
        Some(FormControl::Switch { .. }) => NaturalSize::Bar(26.0, 15.0),
        Some(FormControl::Slider(_)) => NaturalSize::Bar(129.0, 16.0),
        Some(FormControl::ColorWell) => NaturalSize::Bar(50.0, 27.0),
        Some(FormControl::Progress(_)) => NaturalSize::Bar(10.0 * font_size, font_size),
        Some(FormControl::Meter { .. }) => NaturalSize::Bar(5.0 * font_size, font_size),
        Some(FormControl::Button) => button,
        Some(_) => return None,
        None => match html_name(dom, id)? {
            "button" => button,
            "textarea" => {
                NaturalSize::Content(count("cols", 20.0) * letter, count("rows", 2.0) * line)
            },
            "input"
                if !attribute("type").is_some_and(|kind| {
                    kind.eq_ignore_ascii_case("hidden") || kind.eq_ignore_ascii_case("image")
                }) =>
            {
                NaturalSize::Content(count("size", 20.0) * letter, line)
            },
            _ => return None,
        },
    })
}

/// Gives a control the size it has by itself, and returns that size for one without boxes inside.
/// A `flexible` one keeps its automatic size, so that a flex or grid container can stretch it.
pub(super) fn apply_natural_size<D>(
    computed: &mut ComputedValues,
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    id: D::NodeId,
    font_size: f32,
    containing_width: f32,
    flexible: bool,
) -> Option<(f32, f32)>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let label = styles.generated_style(id, buckram::PseudoElement::Before);
    size_select(
        computed,
        dom,
        id,
        label,
        font_size,
        containing_width,
        flexible,
    );
    if flexible && is_compressible(dom, id) {
        compress(computed, font_size);
    }
    let size = natural_size(dom, id, computed, font_size)?;
    let edges = box_edges(computed, font_size, containing_width);
    let (edge_x, edge_y) = match computed.box_sizing {
        CssBoxSizing::BorderBox => edges,
        CssBoxSizing::ContentBox => (0.0, 0.0),
    };
    let turned = computed.writing_mode.is_vertical();
    let in_flow = |length, thick| {
        if turned {
            (thick, length)
        } else {
            (length, thick)
        }
    };
    let (mut width, mut height) = match size {
        NaturalSize::Content(length, thick) => in_flow(length, thick),
        NaturalSize::AtLeast(length, thick) => {
            let (width, height) = in_flow(length, thick);
            let text = styles.generated_text(id, buckram::PseudoElement::Before);
            if !has_own_content(dom, id) && text.is_none_or(str::is_empty) {
                if computed.min_width == CssSize::Auto {
                    computed.min_width = px(width + edge_x);
                }
                if computed.min_height == CssSize::Auto {
                    computed.min_height = px(height + edge_y);
                }
            }
            return Some((width, height));
        },
        NaturalSize::Bar(length, thick) => {
            let (width, height) = in_flow(length, thick);
            ((width - edges.0).max(0.0), (height - edges.1).max(0.0))
        },
    };
    let contained = containment::contained_axes(computed);
    if contained.width {
        width = 0.0;
    }
    if contained.height {
        height = 0.0;
    }
    let (asked_width, asked_height) = (computed.width, computed.height);
    if !flexible && asked_width == CssSize::Auto && !follows_content(asked_height) {
        computed.width = px(width + edge_x);
    }
    if !flexible && asked_height == CssSize::Auto && !follows_content(asked_width) {
        computed.height = px(height + edge_y);
    }
    Some((width, height))
}

fn is_compressible<D: LayoutDom>(dom: &D, id: D::NodeId) -> bool {
    match FormControl::of(dom, id) {
        Some(control) => control != FormControl::Button,
        None => matches!(html_name(dom, id), Some("input" | "textarea")),
    }
}

/// The least size of a control in a flex container counts a percentage in its size as nothing.
fn compress(computed: &mut ComputedValues, font_size: f32) {
    let least = |asked: CssSize, most: CssSize| match (asked, most) {
        (CssSize::Value(asked), CssSize::Auto | CssSize::None) if asked.has_percentage() => {
            let rest = absolute_length_percentage(asked, font_size, 16.0, 0.0);
            Some(px(rest.max(0.0)))
        },
        _ => None,
    };
    if computed.min_width == CssSize::Auto {
        computed.min_width = least(computed.width, computed.max_width).unwrap_or(CssSize::Auto);
    }
    if computed.min_height == CssSize::Auto {
        computed.min_height = least(computed.height, computed.max_height).unwrap_or(CssSize::Auto);
    }
}

fn replace_keywords(sizes: [&mut CssSize; 3], natural: CssSize) -> [&mut CssSize; 3] {
    sizes.map(|size| {
        if follows_content(*size) {
            *size = natural;
        }
        size
    })
}

fn follows_content(size: CssSize) -> bool {
    matches!(
        size,
        CssSize::MaxContent
            | CssSize::MinContent
            | CssSize::FitContent
            | CssSize::FitContentWithin(_)
    )
}

fn px(value: f32) -> CssSize {
    CssSize::Value(CssLengthPercentage::Length(Length {
        value,
        unit: livery::values::LengthUnit::Px,
    }))
}

pub(super) fn is_button<D: LayoutDom>(dom: &D, id: D::NodeId) -> bool {
    html_name(dom, id) == Some("button") || FormControl::of(dom, id) == Some(FormControl::Button)
}

/// The content of a button is in the middle when the button is higher than it.
pub(super) fn center_button_content<D: LayoutDom>(
    style: &mut BlockStyle,
    dom: &D,
    id: D::NodeId,
    css_box: &buckram::CssBox<D::NodeId>,
) {
    let holds_blocks = matches!(
        css_box.display.inside,
        Some(DisplayInside::Flow | DisplayInside::FlowRoot)
    );
    if holds_blocks && is_button(dom, id) {
        style.establishes_bfc = true;
        style.monolithic = true;
        style.align_content = ContentAlignment {
            position: ContentPosition::Center,
            overflow: OverflowAlignment::Safe,
        };
    }
}

/// A drop-down is as wide as its widest option, and a list as high as the rows it asks for.
/// A `flexible` drop-down is at least one line high, so that it can be stretched.
fn size_select<D: LayoutDom>(
    computed: &mut ComputedValues,
    dom: &D,
    id: D::NodeId,
    label: Option<&ComputedValues>,
    font_size: f32,
    containing_width: f32,
    flexible: bool,
) {
    let turned = computed.writing_mode.is_vertical();
    let line_height = line_height_px(&computed.line_height, font_size);
    let (rows, length, known) = match FormControl::of(dom, id) {
        Some(FormControl::DropDown) => {
            let contained = containment::contained_axes(computed);
            let contained = if turned {
                contained.height
            } else {
                contained.width
            };
            let widest = match label.map(|label| label.min_width) {
                _ if contained => Some(0.0),
                Some(CssSize::Value(CssLengthPercentage::Length(length))) => Some(length.value),
                _ => None,
            };
            let arrow = match computed.appearance {
                Appearance::None => 0.0,
                _ => ARROW_ROOM,
            };
            let length = widest.unwrap_or(0.0).max(font_size * 0.5) + arrow;
            (1.0, length, widest.is_some())
        },
        Some(FormControl::ListBox { rows }) => (rows as f32, font_size, false),
        _ => return,
    };
    let (edge_x, edge_y) = if matches!(computed.box_sizing, CssBoxSizing::BorderBox) {
        box_edges(computed, font_size, containing_width)
    } else {
        (0.0, 0.0)
    };
    let widths = [
        &mut computed.width,
        &mut computed.min_width,
        &mut computed.max_width,
    ];
    let heights = [
        &mut computed.height,
        &mut computed.min_height,
        &mut computed.max_height,
    ];
    let (inline, block, length_edge, thick_edge) = if turned {
        (heights, widths, edge_y, edge_x)
    } else {
        (widths, heights, edge_x, edge_y)
    };
    let length = px(length + length_edge);
    let thick = px(rows * line_height + thick_edge);
    let [size, least, _] = if known {
        replace_keywords(inline, length)
    } else {
        inline
    };
    match (*size, *least) {
        (CssSize::Auto, _) if known && !flexible => *size = length,
        (CssSize::Auto, CssSize::Auto) => *least = length,
        _ => {},
    }
    let [size, least, _] = replace_keywords(block, thick);
    match (*size, *least) {
        (CssSize::Auto, CssSize::Auto) if flexible && rows == 1.0 => *least = thick,
        (CssSize::Auto, _) => *size = thick,
        _ => {},
    }
}
