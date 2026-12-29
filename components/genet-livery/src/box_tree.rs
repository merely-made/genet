use std::{hash::Hash, ops::Deref};

use buckram::{
    BoxGeneration, BoxOrigin, BoxTreeInput, ContainingBlockEstablishment, CssBoxTree, Direction,
    DisplayInside, DisplayOutside, DisplayRole, FloatSide, FlowAxes, InternalTableRole,
    PositioningScheme, PseudoElement, WritingMode, generate_box_tree,
};
use layout_dom_api::{LayoutDom, NodeKind};
use livery::{
    ComputedValues,
    values::{
        Contain, ContentVisibility, Direction as ComputedDirection, Display as ComputedDisplay,
        Float as ComputedFloat, Position as ComputedPosition, TablePart, TextOrientation,
        WhiteSpaceCollapse, WritingMode as ComputedWritingMode,
    },
};

use crate::{StylePlane, shown_children::shown_children, transform_context::TransformContextFacts};

#[derive(Clone, Debug)]
pub(crate) struct GeneratedBoxTree<Id> {
    tree: CssBoxTree<Id>,
}

impl<Id> Deref for GeneratedBoxTree<Id> {
    type Target = CssBoxTree<Id>;

    fn deref(&self) -> &Self::Target {
        &self.tree
    }
}

impl<Id> GeneratedBoxTree<Id>
where
    Id: Copy + Eq + Hash,
{
    pub(crate) fn from_dom<D>(dom: &D, styles: &StylePlane<Id>) -> Self
    where
        D: LayoutDom<NodeId = Id>,
    {
        let mut roots = Vec::new();
        let default_style = ComputedValues::default();
        collect(
            dom,
            styles,
            &default_style,
            dom.document(),
            None,
            None,
            &mut roots,
        );
        let principal = crate::principal_flow::principal_flow(dom, styles);
        if crate::principal_flow::document_element(dom).is_some() {
            for root in &mut roots {
                root.flow = principal;
                if root.display.outside == Some(DisplayOutside::Inline) {
                    root.display.outside = Some(DisplayOutside::Block);
                }
                if root.display.inside == Some(DisplayInside::Flow) {
                    root.display.inside = Some(DisplayInside::FlowRoot);
                }
            }
        }
        let mut tree = generate_box_tree(roots);
        tree.set_initial_flow(principal);
        Self { tree }
    }

    pub(crate) fn into_tree(self) -> CssBoxTree<Id> {
        self.tree
    }

    pub(crate) fn tree_mut(&mut self) -> &mut CssBoxTree<Id> {
        &mut self.tree
    }

    pub(crate) fn from_tree(tree: CssBoxTree<Id>) -> Self {
        Self { tree }
    }

    pub(crate) fn child_input<D>(
        dom: &D,
        styles: &StylePlane<Id>,
        node: Id,
        parent: Id,
    ) -> Option<BoxTreeInput<Id>>
    where
        D: LayoutDom<NodeId = Id>,
    {
        let parent_style = styles.get(parent)?;
        if parent_style.display == ComputedDisplay::Contents
            || skips_contents(parent_style, is_replaced_element(dom, parent))
            || !shown_children(dom, parent, [node]).any(|_| true)
        {
            return None;
        }
        let mut output = Vec::new();
        collect(
            dom,
            styles,
            &ComputedValues::default(),
            node,
            Some(parent_style),
            Some(parent_style),
            &mut output,
        );
        let input = output.pop()?;
        output.is_empty().then_some(input)
    }

    pub(crate) fn reconcile_identifiers(
        &mut self,
        previous: &CssBoxTree<Id>,
    ) -> buckram::IdMap<buckram::BoxId, buckram::BoxId> {
        self.tree.reconcile_identifiers(previous)
    }
}

fn collect<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    default_style: &ComputedValues,
    node: D::NodeId,
    inherited: Option<&ComputedValues>,
    formatting_parent: Option<&ComputedValues>,
    output: &mut Vec<BoxTreeInput<D::NodeId>>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    crate::with_recursion_stack(move || {
        collect_on_this_stack(
            dom,
            styles,
            default_style,
            node,
            inherited,
            formatting_parent,
            output,
        )
    })
}

fn collect_on_this_stack<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    default_style: &ComputedValues,
    node: D::NodeId,
    inherited: Option<&ComputedValues>,
    formatting_parent: Option<&ComputedValues>,
    output: &mut Vec<BoxTreeInput<D::NodeId>>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    match dom.kind(node) {
        NodeKind::Document | NodeKind::DocumentFragment => {
            for child in dom.flat_children(node) {
                collect(
                    dom,
                    styles,
                    default_style,
                    child,
                    inherited,
                    formatting_parent,
                    output,
                );
            }
        },
        NodeKind::Element => {
            let computed = styles.get(node).unwrap_or(default_style);
            let replaced = is_replaced_element(dom, node);
            let skipped = skips_contents(computed, replaced);
            let mut children = Vec::new();
            if !skipped && !has_embedded_replacement(dom, node) {
                let child_formatting_parent = (computed.display != ComputedDisplay::Contents)
                    .then_some(computed)
                    .or(formatting_parent);
                if !replaced {
                    generated_text_input(
                        dom,
                        styles,
                        node,
                        buckram::PseudoElement::Before,
                        &mut children,
                    );
                }
                for child in shown_children(dom, node, dom.flat_children(node)) {
                    collect(
                        dom,
                        styles,
                        default_style,
                        child,
                        Some(computed),
                        child_formatting_parent,
                        &mut children,
                    );
                }
                if !replaced {
                    generated_text_input(
                        dom,
                        styles,
                        node,
                        buckram::PseudoElement::After,
                        &mut children,
                    );
                }
            }
            let in_top_layer = styles.in_top_layer(node);
            let display = if matches!(
                computed.position,
                ComputedPosition::Absolute | ComputedPosition::Fixed
            ) {
                styles.original_display(node).unwrap_or(computed.display)
            } else {
                computed.display
            };
            let mut role = display_role(display, replaced);
            role.list_item &= !skipped;
            output.push(
                BoxTreeInput::new(
                    BoxOrigin::Element(node),
                    role,
                    flow_axes(computed),
                    positioning_scheme(computed.position),
                    replaced,
                    children,
                )
                .with_top_layer(in_top_layer)
                .with_float(float_side(computed.float))
                .with_containing_block_establishment(
                    containing_block_establishment(
                        computed,
                        replaced,
                        formatting_parent.is_some_and(|parent| parent.display.holds_items()),
                    ),
                ),
            );
            if in_top_layer
                && let Some(style) = styles.generated_style(node, PseudoElement::Backdrop)
            {
                output.push(backdrop_input(node, style));
            }
        },
        NodeKind::Text | NodeKind::CdataSection => {
            let preserves_whitespace = inherited.is_some_and(|style| {
                matches!(
                    style.white_space_collapse,
                    WhiteSpaceCollapse::Preserve | WhiteSpaceCollapse::BreakSpaces
                )
            });
            let whitespace_only = dom.text(node).is_none_or(css_whitespace_only);
            let collapsible_whitespace = !preserves_whitespace && whitespace_only;
            output.push(BoxTreeInput::text(
                BoxOrigin::Text(node),
                inherited.map(flow_axes).unwrap_or_default(),
                collapsible_whitespace,
                whitespace_only,
            ));
        },
        _ => {},
    }
}

fn backdrop_input<Id>(owner: Id, style: &ComputedValues) -> BoxTreeInput<Id> {
    BoxTreeInput::new(
        BoxOrigin::Pseudo {
            owner,
            pseudo: PseudoElement::Backdrop,
        },
        display_role(style.display, false),
        flow_axes(style),
        positioning_scheme(style.position),
        false,
        Vec::new(),
    )
    .with_top_layer(true)
}

pub(crate) fn css_whitespace_only(text: &str) -> bool {
    text.chars()
        .all(|ch| matches!(ch, ' ' | '\t' | '\n' | '\r' | '\u{c}'))
}

fn generated_text_input<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    owner: D::NodeId,
    pseudo: buckram::PseudoElement,
    children: &mut Vec<BoxTreeInput<D::NodeId>>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let Some(style) = styles.generated_style(owner, pseudo) else {
        return;
    };
    if styles.generated_image(owner, pseudo).is_some() && image_pseudo_supported(dom, styles, owner)
    {
        children.push(
            BoxTreeInput::new(
                BoxOrigin::Pseudo { owner, pseudo },
                DisplayRole::INLINE_FLOW,
                flow_axes(style),
                PositioningScheme::Static,
                true,
                Vec::new(),
            )
            .with_containing_block_establishment(containing_block_establishment(
                style, true, false,
            )),
        );
        return;
    }
    let origin = BoxOrigin::Pseudo { owner, pseudo };
    let text = BoxTreeInput::text(origin, flow_axes(style), false, false);
    if matches!(
        style.position,
        ComputedPosition::Absolute | ComputedPosition::Fixed
    ) {
        children.push(BoxTreeInput::new(
            origin,
            display_role(style.display, false),
            flow_axes(style),
            positioning_scheme(style.position),
            false,
            vec![text],
        ));
    } else {
        children.push(text);
    }
}

fn image_pseudo_supported<D>(dom: &D, styles: &StylePlane<D::NodeId>, owner: D::NodeId) -> bool
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let plain = |id| {
        styles
            .get(id)
            .is_none_or(|style| !style.display.is_atomic_inline())
    };
    styles.get(owner).is_some_and(|style| {
        matches!(
            style.display,
            ComputedDisplay::INLINE
                | ComputedDisplay::BLOCK
                | ComputedDisplay::FLOW_ROOT
                | ComputedDisplay::Box {
                    list_item: true,
                    ..
                }
        )
    }) && std::iter::successors(Some(owner), |id| dom.parent(*id)).all(plain)
}

fn display_role(display: ComputedDisplay, replaced: bool) -> DisplayRole {
    use livery::values::{DisplayInside as Inner, DisplayOutside as Outer, TablePart};
    if !crate::TABLE_LAYOUT && (display.is_table() || display.part().is_some()) {
        return DisplayRole::BLOCK_FLOW;
    }
    match display {
        ComputedDisplay::None => DisplayRole::NONE,
        ComputedDisplay::Contents => DisplayRole::CONTENTS,
        ComputedDisplay::Box {
            outside,
            inside,
            list_item,
        } => DisplayRole {
            generation: BoxGeneration::Normal,
            outside: Some(match outside {
                Outer::Block => DisplayOutside::Block,
                Outer::Inline => DisplayOutside::Inline,
                Outer::RunIn => DisplayOutside::RunIn,
            }),
            inside: Some(match inside {
                Inner::Flow => DisplayInside::Flow,
                Inner::FlowRoot => DisplayInside::FlowRoot,
                Inner::Flex => DisplayInside::Flex,
                Inner::Grid => DisplayInside::Grid,
                Inner::Table => DisplayInside::Table,
            }),
            list_item,
            internal_table: None,
        },
        ComputedDisplay::Part(_) if replaced => DisplayRole {
            inside: Some(DisplayInside::FlowRoot),
            ..DisplayRole::INLINE_FLOW
        },
        ComputedDisplay::Part(part) => DisplayRole {
            generation: BoxGeneration::Normal,
            outside: None,
            inside: None,
            list_item: false,
            internal_table: Some(match part {
                TablePart::RowGroup => InternalTableRole::RowGroup,
                TablePart::HeaderGroup => InternalTableRole::HeaderGroup,
                TablePart::FooterGroup => InternalTableRole::FooterGroup,
                TablePart::Row => InternalTableRole::Row,
                TablePart::Cell => InternalTableRole::Cell,
                TablePart::ColumnGroup => InternalTableRole::ColumnGroup,
                TablePart::Column => InternalTableRole::Column,
                TablePart::Caption => InternalTableRole::Caption,
            }),
        },
    }
}

fn positioning_scheme(position: ComputedPosition) -> PositioningScheme {
    match position {
        ComputedPosition::Static => PositioningScheme::Static,
        ComputedPosition::Relative => PositioningScheme::Relative,
        ComputedPosition::Absolute => PositioningScheme::Absolute,
        ComputedPosition::Fixed => PositioningScheme::Fixed,
        ComputedPosition::Sticky => PositioningScheme::Sticky,
    }
}

fn containing_block_establishment(
    computed: &ComputedValues,
    replaced: bool,
    flex_grid_item: bool,
) -> ContainingBlockEstablishment {
    let context = TransformContextFacts::for_box(computed, replaced, flex_grid_item);
    let containment = used_containment(computed, replaced);
    let fixed = context.establishes_positioned_containing_block()
        || containment.has_layout()
        || containment.has_paint();
    if fixed {
        ContainingBlockEstablishment::fixed_and_absolute()
    } else if computed.position != ComputedPosition::Static {
        ContainingBlockEstablishment::positioned()
    } else {
        ContainingBlockEstablishment::NONE
    }
}

pub(crate) fn skips_contents(style: &ComputedValues, replaced: bool) -> bool {
    style.content_visibility == ContentVisibility::Hidden
        && match style.display {
            ComputedDisplay::None | ComputedDisplay::Contents => false,
            ComputedDisplay::Part(part) => replaced || part == TablePart::Cell,
            display => replaced || !display.is_inline_flow(),
        }
}

pub(crate) fn used_containment(style: &ComputedValues, replaced: bool) -> Contain {
    if skips_contents(style, replaced) {
        Contain::STRICT
    } else {
        style.contain
    }
}

fn float_side(float: ComputedFloat) -> FloatSide {
    match float {
        ComputedFloat::None => FloatSide::None,
        ComputedFloat::Left => FloatSide::Left,
        ComputedFloat::Right => FloatSide::Right,
    }
}

pub(crate) fn flow_axes(computed: &ComputedValues) -> FlowAxes {
    let writing_mode = match computed.writing_mode {
        ComputedWritingMode::HorizontalTb => WritingMode::HorizontalTb,
        ComputedWritingMode::VerticalRl => WritingMode::VerticalRl,
        ComputedWritingMode::VerticalLr => WritingMode::VerticalLr,
        ComputedWritingMode::SidewaysRl => WritingMode::SidewaysRl,
        ComputedWritingMode::SidewaysLr => WritingMode::SidewaysLr,
    };
    let upright = matches!(
        writing_mode,
        WritingMode::VerticalRl | WritingMode::VerticalLr
    ) && computed.text_orientation == TextOrientation::Upright;
    let direction = if computed.direction == ComputedDirection::Rtl && !upright {
        Direction::Rtl
    } else {
        Direction::Ltr
    };
    FlowAxes::new(writing_mode, direction)
}

fn has_embedded_replacement<D>(dom: &D, node: D::NodeId) -> bool
where
    D: LayoutDom,
{
    dom.element_name(node).is_some_and(|name| {
        let local = name.local.as_str();
        local.eq_ignore_ascii_case("iframe")
            || (name.ns.as_str() == "http://www.w3.org/1999/xhtml"
                && local.eq_ignore_ascii_case("canvas"))
    })
}

pub(crate) fn is_replaced_element<D>(dom: &D, node: D::NodeId) -> bool
where
    D: LayoutDom,
{
    dom.element_name(node).is_some_and(|name| {
        name.local.as_str().eq_ignore_ascii_case("img")
            || name.local.as_str().eq_ignore_ascii_case("canvas")
            || name.local.as_str().eq_ignore_ascii_case("iframe")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Device, InteractionStates, StyleSet, resolve_styles};
    use buckram::ContainingBlock;
    use genet_static_dom::StaticDocument;
    use layout_dom_api::{LocalName, Namespace};

    fn find(
        dom: &StaticDocument,
        node: <StaticDocument as LayoutDom>::NodeId,
        needle: &str,
    ) -> Option<<StaticDocument as LayoutDom>::NodeId> {
        if dom.kind(node) == NodeKind::Element
            && dom.attribute(node, &Namespace::from(""), &LocalName::from("id")) == Some(needle)
        {
            return Some(node);
        }
        dom.dom_children(node)
            .find_map(|child| find(dom, child, needle))
    }

    #[test]
    fn generated_tree_applies_suppression_contents_and_comment_rules() {
        fn find(
            dom: &StaticDocument,
            node: <StaticDocument as LayoutDom>::NodeId,
            needle: &str,
        ) -> Option<<StaticDocument as LayoutDom>::NodeId> {
            if dom.kind(node) == NodeKind::Element
                && dom.attribute(node, &Namespace::from(""), &LocalName::from("id")) == Some(needle)
            {
                return Some(node);
            }
            dom.dom_children(node)
                .find_map(|child| find(dom, child, needle))
        }

        let dom = StaticDocument::parse(
            "<html><body id=\"body\">before<!-- boundary --><span id=\"shown\">after</span>\
             <span id=\"hidden\">hidden</span><span id=\"contents\">\
             <b id=\"inside\">inside</b></span></body></html>",
        );
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&["#hidden { display: none; } #contents { display: contents; }"]),
            &Device::screen(800.0, 600.0),
            &InteractionStates::default(),
        );
        let generated = GeneratedBoxTree::from_dom(&dom, &styles);
        let body = find(&dom, dom.document(), "body").expect("body");
        let shown = find(&dom, dom.document(), "shown").expect("shown");
        let hidden = find(&dom, dom.document(), "hidden").expect("hidden");
        let contents = find(&dom, dom.document(), "contents").expect("contents");
        let inside = find(&dom, dom.document(), "inside").expect("inside");
        let body_box = generated.principal_box(body).expect("body principal box");
        let inside_box = generated
            .principal_box(inside)
            .expect("inside principal box");

        assert!(generated.principal_box(shown).is_some());
        assert_eq!(generated.principal_box(hidden), None);
        assert!(generated.boxes_for_node(hidden).is_empty());
        assert_eq!(generated.principal_box(contents), None);
        assert!(generated.boxes_for_node(contents).is_empty());
        assert_eq!(generated[inside_box].parent(), Some(body_box));
    }

    #[test]
    fn an_inline_block_keeps_a_block_level_table_child() {
        let dom = StaticDocument::parse(
            "<p>before <span id=atom><span id=t><span class=row><span class=cell>one</span></span></span></span> after</p>",
        );
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[
                "#atom { display: inline-block; } #t { display: table; } .row { display: table-row; } .cell { display: table-cell; }",
            ]),
            &Device::screen(800.0, 600.0),
            &InteractionStates::default(),
        );
        let generated = GeneratedBoxTree::from_dom(&dom, &styles);
        let atom = find(&dom, dom.document(), "atom").expect("atom");
        let table = find(&dom, dom.document(), "t").expect("t");

        assert_eq!(
            generated.boxes_for_node(atom).len(),
            1,
            "an atomic inline must not split around its block child"
        );
        let atom_box = generated.principal_box(atom).expect("atom principal box");
        let table_box = generated.principal_box(table).expect("table principal box");
        let mut ancestor = generated[table_box].parent();
        let mut inside_atom = false;
        while let Some(candidate) = ancestor {
            if candidate == atom_box {
                inside_atom = true;
                break;
            }
            ancestor = generated[candidate].parent();
        }
        assert!(
            inside_atom,
            "the table must stay inside the inline-block, not become its sibling"
        );
    }

    #[test]
    fn generated_boxes_carry_inherited_writing_mode_and_direction() {
        fn find(
            dom: &StaticDocument,
            node: <StaticDocument as LayoutDom>::NodeId,
            needle: &str,
        ) -> Option<<StaticDocument as LayoutDom>::NodeId> {
            if dom.kind(node) == NodeKind::Element
                && dom.attribute(node, &Namespace::from(""), &LocalName::from("id")) == Some(needle)
            {
                return Some(node);
            }
            dom.dom_children(node)
                .find_map(|child| find(dom, child, needle))
        }

        let dom = StaticDocument::parse(
            "<html><body id=\"body\"><span id=\"child\">word</span></body></html>",
        );
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&["#body { writing-mode: sideways-lr; direction: rtl; }"]),
            &Device::screen(800.0, 600.0),
            &InteractionStates::default(),
        );
        let generated = GeneratedBoxTree::from_dom(&dom, &styles);
        let body = find(&dom, dom.document(), "body").expect("body");
        let child = find(&dom, dom.document(), "child").expect("child");
        let text = dom
            .dom_children(child)
            .find(|node| dom.kind(*node).is_text())
            .expect("text");
        let expected = FlowAxes::new(WritingMode::SidewaysLr, Direction::Rtl);

        assert_eq!(
            generated[generated.principal_box(body).expect("body box")].flow,
            expected
        );
        assert_eq!(
            generated[generated.principal_box(child).expect("child box")].flow,
            expected
        );
        assert!(
            generated
                .boxes_for_node(text)
                .iter()
                .all(|box_id| generated[*box_id].flow == expected)
        );
    }

    #[test]
    fn table_display_vocabulary_and_html_ua_roles_reach_buckram() {
        assert_eq!(
            display_role(ComputedDisplay::INLINE_TABLE, false).outside,
            Some(DisplayOutside::Inline)
        );
        for (display, role) in [
            (
                ComputedDisplay::Part(livery::values::TablePart::HeaderGroup),
                InternalTableRole::HeaderGroup,
            ),
            (
                ComputedDisplay::Part(livery::values::TablePart::FooterGroup),
                InternalTableRole::FooterGroup,
            ),
            (
                ComputedDisplay::Part(livery::values::TablePart::ColumnGroup),
                InternalTableRole::ColumnGroup,
            ),
            (
                ComputedDisplay::Part(livery::values::TablePart::Column),
                InternalTableRole::Column,
            ),
        ] {
            assert_eq!(display_role(display, false).internal_table, Some(role));
            let demoted = display_role(display, true);
            assert_eq!(demoted.internal_table, None);
            assert_eq!(demoted.outside, Some(DisplayOutside::Inline));
        }

        let dom = StaticDocument::parse(
            "<html><body><table><thead id=\"head\"><tr><th>h</th></tr></thead>\
             <tbody id=\"body\"><tr><td>d</td></tr></tbody><tfoot id=\"foot\">\
             <tr><td>f</td></tr></tfoot><colgroup id=\"group\"><col id=\"column\"></colgroup>\
             </table></body></html>",
        );
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[]),
            &Device::screen(800.0, 600.0),
            &InteractionStates::default(),
        );
        let generated = GeneratedBoxTree::from_dom(&dom, &styles);
        for (needle, role) in [
            ("head", InternalTableRole::HeaderGroup),
            ("body", InternalTableRole::RowGroup),
            ("foot", InternalTableRole::FooterGroup),
            ("group", InternalTableRole::ColumnGroup),
            ("column", InternalTableRole::Column),
        ] {
            let node = find(&dom, dom.document(), needle).expect(needle);
            let box_id = generated.principal_box(node).expect(needle);
            assert_eq!(generated[box_id].display.internal_table, Some(role));
        }
    }

    #[test]
    fn computed_transform_captures_absolute_and_fixed_descendants_in_buckram() {
        let dom = StaticDocument::parse(
            "<html><body><div id=cb><div id=absolute></div><div id=fixed></div></div></body></html>",
        );
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[
                "#cb { transform: translateX(0px); } #absolute { position: absolute; } #fixed { position: fixed; }",
            ]),
            &Device::screen(800.0, 600.0),
            &InteractionStates::default(),
        );
        let generated = GeneratedBoxTree::from_dom(&dom, &styles);
        let cb = generated
            .principal_box(find(&dom, dom.document(), "cb").expect("containing block"))
            .expect("containing block box");
        let absolute = generated
            .principal_box(find(&dom, dom.document(), "absolute").expect("absolute"))
            .expect("absolute box");
        let fixed = generated
            .principal_box(find(&dom, dom.document(), "fixed").expect("fixed"))
            .expect("fixed box");

        assert_eq!(
            generated[cb].containing_block_establishment,
            ContainingBlockEstablishment::fixed_and_absolute()
        );
        assert_eq!(
            generated[absolute].containing_block,
            ContainingBlock::Box(cb)
        );
        assert_eq!(generated[fixed].containing_block, ContainingBlock::Box(cb));
    }

    #[test]
    fn computed_filter_captures_absolute_and_fixed_descendants_in_buckram() {
        let dom = StaticDocument::parse(
            "<html><body><div id=cb><div id=absolute></div><div id=fixed></div></div></body></html>",
        );
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[
                "#cb { filter: invert(0); } #absolute { position: absolute; } #fixed { position: fixed; }",
            ]),
            &Device::screen(800.0, 600.0),
            &InteractionStates::default(),
        );
        let generated = GeneratedBoxTree::from_dom(&dom, &styles);
        let cb = generated
            .principal_box(find(&dom, dom.document(), "cb").expect("containing block"))
            .expect("containing block box");
        let absolute = generated
            .principal_box(find(&dom, dom.document(), "absolute").expect("absolute"))
            .expect("absolute box");
        let fixed = generated
            .principal_box(find(&dom, dom.document(), "fixed").expect("fixed"))
            .expect("fixed box");

        assert_eq!(
            generated[cb].containing_block_establishment,
            ContainingBlockEstablishment::fixed_and_absolute()
        );
        assert_eq!(
            generated[absolute].containing_block,
            ContainingBlock::Box(cb)
        );
        assert_eq!(generated[fixed].containing_block, ContainingBlock::Box(cb));
    }
    #[test]
    fn computed_paint_containment_captures_absolute_and_fixed_descendants_in_buckram() {
        let dom = StaticDocument::parse(
            "<html><body><div id=cb><div id=absolute></div><div id=fixed></div></div></body></html>",
        );
        let styles = resolve_styles(
            &dom,
            &StyleSet::cambium(&[
                "#cb { contain: paint; } #absolute { position: absolute; } #fixed { position: fixed; }",
            ]),
            &Device::screen(800.0, 600.0),
            &InteractionStates::default(),
        );
        let generated = GeneratedBoxTree::from_dom(&dom, &styles);
        let cb = generated
            .principal_box(find(&dom, dom.document(), "cb").expect("containing block"))
            .expect("containing block box");
        let absolute = generated
            .principal_box(find(&dom, dom.document(), "absolute").expect("absolute"))
            .expect("absolute box");
        let fixed = generated
            .principal_box(find(&dom, dom.document(), "fixed").expect("fixed"))
            .expect("fixed box");

        assert_eq!(
            generated[cb].containing_block_establishment,
            ContainingBlockEstablishment::fixed_and_absolute()
        );
        assert_eq!(
            generated[absolute].containing_block,
            ContainingBlock::Box(cb)
        );
        assert_eq!(generated[fixed].containing_block, ContainingBlock::Box(cb));
    }
}
