use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::layout) struct AtomicBasis {
    pub(in crate::layout) width: f32,
    pub(in crate::layout) height: Option<f32>,
}

pub(in crate::layout) enum AtomicPass<'a> {
    Contribution,
    Basis {
        bases: &'a HashMap<BoxId, AtomicBasis>,
        contributions: &'a HashMap<BoxId, f32>,
    },
}

impl AtomicLayoutPlane {
    pub(in crate::layout) fn roots(&self) -> impl Iterator<Item = BoxId> + '_ {
        self.subtrees.iter().map(|subtree| subtree.root)
    }
}

pub(in crate::layout) fn has_containing_percentage(style: &ComputedValues) -> bool {
    let size = |size: CssSize| matches!(size, CssSize::Value(value) | CssSize::FitContent(value) if value.has_percentage());
    let margin = |margin: Margin| matches!(margin, Margin::Value(value) if value.has_percentage());
    let inset = |inset: Inset| matches!(inset, Inset::Value(value) if value.has_percentage());
    [
        style.width,
        style.min_width,
        style.max_width,
        style.height,
        style.min_height,
        style.max_height,
    ]
    .into_iter()
    .any(size)
        || [
            style.padding_top,
            style.padding_right,
            style.padding_bottom,
            style.padding_left,
        ]
        .into_iter()
        .any(|padding| padding.0.has_percentage())
        || [
            style.margin_top,
            style.margin_right,
            style.margin_bottom,
            style.margin_left,
        ]
        .into_iter()
        .any(margin)
        || (style.position == CssPosition::Relative
            && [style.top, style.right, style.bottom, style.left]
                .into_iter()
                .any(inset))
}

pub(in crate::layout) fn contribution_style(style: &mut ComputedValues) {
    let percentage = |size: CssSize| matches!(size, CssSize::Value(value) | CssSize::FitContent(value) if value.has_percentage());
    for size in [&mut style.width, &mut style.height] {
        if percentage(*size) {
            *size = CssSize::Auto;
        }
    }
    for size in [&mut style.max_width, &mut style.max_height] {
        if percentage(*size) {
            *size = CssSize::None;
        }
    }
    for size in [&mut style.min_width, &mut style.min_height] {
        if let CssSize::Value(value) = *size {
            *size = CssSize::Value(against_zero(value));
        }
    }
    for padding in [
        &mut style.padding_top,
        &mut style.padding_right,
        &mut style.padding_bottom,
        &mut style.padding_left,
    ] {
        padding.0 = against_zero(padding.0);
    }
    for margin in [
        &mut style.margin_top,
        &mut style.margin_right,
        &mut style.margin_bottom,
        &mut style.margin_left,
    ] {
        if let Margin::Value(value) = *margin {
            *margin = Margin::Value(against_zero(value));
        }
    }
}

fn against_zero(value: CssLengthPercentage) -> CssLengthPercentage {
    match value {
        CssLengthPercentage::Percentage(_) => CssLengthPercentage::Zero,
        CssLengthPercentage::Calc(mut calc) => {
            calc.percentage = 0.0;
            CssLengthPercentage::Calc(calc)
        },
        other => other,
    }
}

pub(in crate::layout) fn basis_sensitive_roots<Id>(
    styles: &StylePlane<Id>,
    boxes: &buckram::CssBoxTree<Id>,
    fragments: &FragmentTree,
    atomic: &AtomicLayoutPlane,
    viewport: (f32, f32),
) -> HashMap<BoxId, AtomicBasis>
where
    Id: Copy + Eq + Hash,
{
    let mut bases = HashMap::new();
    for root in atomic.roots() {
        let BoxOrigin::Element(node) = boxes[root].origin else {
            continue;
        };
        let Some(style) = styles.get(node) else {
            continue;
        };
        let Some(basis) = containing_basis(styles, boxes, fragments, root, viewport) else {
            continue;
        };
        if boxes[root].replaced {
            continue;
        }
        let sensitive = has_containing_percentage(style)
            || (style.width == CssSize::Auto
                && (basis.width - viewport.0).abs() > 0.5
                && atomic.get(root).is_some_and(|fragment| {
                    let outer = fragment.width + horizontal_margins(style, basis.width);
                    outer >= viewport.0 - 0.5 || outer > basis.width + 0.5
                }));
        if sensitive {
            bases.insert(root, basis);
        }
    }
    bases
}

pub(in crate::layout) fn containing_basis<Id>(
    styles: &StylePlane<Id>,
    boxes: &buckram::CssBoxTree<Id>,
    tree: &FragmentTree,
    root: BoxId,
    viewport: (f32, f32),
) -> Option<AtomicBasis>
where
    Id: Copy + Eq + Hash,
{
    let ContainingBlock::Box(block) = boxes[root].containing_block else {
        return Some(AtomicBasis {
            width: viewport.0,
            height: Some(viewport.1),
        });
    };
    let fragment = tree
        .fragment_ids_for_box(block)
        .first()
        .and_then(|id| tree.get(*id))?;
    let style = match boxes[block].origin {
        BoxOrigin::Element(node) => styles.get(node),
        _ => None,
    };
    let (width, height) = style.map_or_else(
        || {
            let rect = fragment.physical_rect();
            (rect.width, rect.height)
        },
        |style| content_box_size(style, fragment),
    );
    let definite = style.is_some_and(|style| {
        style.writing_mode.is_vertical()
            || matches!(style.height, CssSize::Value(value) if !value.has_percentage())
    });
    Some(AtomicBasis {
        width,
        height: definite.then_some(height),
    })
}

pub(in crate::layout) fn fallback_shrink_to_fit_width<D>(
    state: &mut BuildState<'_, D>,
    root: AlgorithmNodeId,
    node: D::NodeId,
    basis_width: f32,
) -> Option<f32>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    if state.tree.uses_intrinsic_shrink_to_fit(root) || is_replaced_element(state.dom, node) {
        return None;
    }
    let mut style = state.styles.get(node)?.clone();
    if state.contribution_root == Some(node) {
        contribution_style(&mut style);
    }
    if style.width != CssSize::Auto
        || matches!(style.display, CssDisplay::Table | CssDisplay::InlineTable)
    {
        return None;
    }
    if style.writing_mode.is_vertical() {
        return Some(state.measure_intrinsic_width(root, AlgorithmAvailableSpace::MaxContent));
    }
    let min = state.measure_intrinsic_width(root, AlgorithmAvailableSpace::MinContent);
    let max = state.measure_intrinsic_width(root, AlgorithmAvailableSpace::MaxContent);
    let em = crate::paint::used_font_size(&style);
    let percentage_padding: f32 = [style.padding_left.0, style.padding_right.0]
        .into_iter()
        .map(|padding| {
            taffy_style::length_percentage_px(padding, em, basis_width)
                - taffy_style::length_percentage_px(padding, em, 0.0)
        })
        .sum();
    let available = (basis_width - horizontal_margins(&style, basis_width)).max(0.0);
    Some(
        available
            .min(max + percentage_padding)
            .max(min + percentage_padding),
    )
}

fn horizontal_margins(style: &ComputedValues, basis: f32) -> f32 {
    let em = crate::paint::used_font_size(style);
    [style.margin_left, style.margin_right]
        .into_iter()
        .map(|margin| match margin {
            Margin::Value(value) => taffy_style::length_percentage_px(value, em, basis),
            _ => 0.0,
        })
        .sum()
}

pub(in crate::layout) fn debug_assert_bases_held<Id>(
    styles: &StylePlane<Id>,
    layout: &LiveryLayout<Id>,
    bases: &HashMap<BoxId, AtomicBasis>,
    viewport: (f32, f32),
) where
    Id: Copy + Eq + Hash,
{
    if cfg!(debug_assertions) {
        for (root, basis) in bases {
            let held = containing_basis(styles, layout.boxes(), layout.fragments(), *root, viewport);
            debug_assert!(
                held.is_some_and(|held| (held.width - basis.width).abs() <= 0.5
                    && match (held.height, basis.height) {
                        (Some(held), Some(basis)) => (held - basis).abs() <= 0.5,
                        (held, basis) => held.is_none() == basis.is_none(),
                    }),
                "atomic root {root:?} was formatted against {basis:?} but sits in {held:?}",
            );
        }
    }
}

#[cfg(test)]
thread_local! {
    static BASIS_PASSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn basis_passes() -> usize {
    BASIS_PASSES.with(std::cell::Cell::get)
}

#[cfg(test)]
pub(in crate::layout) fn note_basis_pass() {
    BASIS_PASSES.with(|passes| passes.set(passes.get() + 1));
}
