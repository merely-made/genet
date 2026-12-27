use super::cell_images::sticks_in_its_cell;
use super::prepared::{GeometryEvent, InlineOwner};
use super::white_space::{
    Before, append_inline_text, content_before, starts_with_a_collapsible_space,
};
use super::*;

#[derive(Default)]
pub(super) struct Collected {
    pub(super) text: String,
    pub(super) spans: Vec<SourceSpan<BoxId>>,
    pub(super) inline_styles: HashMap<BoxId, ComputedValues>,
    pub(super) events: Vec<GeometryEvent>,
    pub(super) inline_owners: Vec<InlineOwner>,
    pub(super) wraps_after_space: Vec<usize>,
}

struct Collector<'a, D: LayoutDom> {
    dom: &'a D,
    styles: &'a StylePlane<D::NodeId>,
    boxes: &'a CssBoxTree<D::NodeId>,
    owners: Vec<BoxId>,
    last_box: Option<usize>,
    into: Collected,
}

impl Collected {
    pub(super) fn of<D>(
        dom: &D,
        styles: &StylePlane<D::NodeId>,
        boxes: &CssBoxTree<D::NodeId>,
        roots: &[BoxId],
        parent_style: &ComputedValues,
    ) -> Self
    where
        D: LayoutDom,
        D::NodeId: Copy + Eq + Hash,
    {
        let mut collector = Collector {
            dom,
            styles,
            boxes,
            owners: Vec::new(),
            last_box: None,
            into: Self::default(),
        };
        for root in roots {
            if boxes[*root].positioning.is_in_flow() {
                collector.collect(*root, parent_style);
            } else {
                collector.into.events.push(GeometryEvent::Anchor {
                    source: *root,
                    index: collector.into.text.len(),
                });
            }
        }
        let mut collected = collector.into;
        collected.style_first_letter(styles, boxes, roots);
        collected
    }
}

impl<D: LayoutDom> Collector<'_, D>
where
    D::NodeId: Copy + Eq + Hash,
{
    fn collect(&mut self, box_id: BoxId, inherited: &ComputedValues) {
        crate::with_recursion_stack(|| self.collect_level(box_id, inherited));
    }

    fn push_line_box(&mut self, source: BoxId, style: ComputedValues) {
        let index = self.into.text.len();
        self.last_box = Some(index);
        self.into.events.push(GeometryEvent::Atomic {
            source,
            style,
            owners: self.owners.clone(),
            index,
            sticks: sticks_in_its_cell(self.dom, self.styles, self.boxes, source),
        });
    }

    fn push_text(
        &mut self,
        source: BoxId,
        kind: SpanKind<BoxId>,
        text: &str,
        style: &ComputedValues,
    ) {
        let start = self.into.text.len();
        let before = content_before(&self.into.text, &self.into.spans, self.last_box);
        append_inline_text(&mut self.into.text, text, style, before);
        let end = self.into.text.len();
        if let Before::Space(mode) = before
            && starts_with_a_collapsible_space(text, style.white_space_collapse)
        {
            let wraps = mode == TextWrapMode::Nowrap && style.text_wrap_mode == TextWrapMode::Wrap;
            if wraps {
                self.into.wraps_after_space.push(start);
            }
            if wraps || end == start {
                self.into.events.push(GeometryEvent::Space {
                    source,
                    owners: self.owners.clone(),
                    index: start,
                });
            }
        }
        if end > start {
            self.into.spans.push(SourceSpan {
                first_letter: false,
                kind,
                source: Some(source),
                owners: self.owners.clone(),
                style: style.clone(),
                range: start..end,
            });
        }
    }

    fn collect_element(&mut self, box_id: BoxId, node: D::NodeId) {
        let css_box = &self.boxes[box_id];
        if matches!(
            css_box.positioning,
            buckram::PositioningScheme::Absolute | buckram::PositioningScheme::Fixed
        ) {
            return;
        }
        let Some(style) = self.styles.get(node).cloned() else {
            return;
        };
        if style.display == Display::None {
            return;
        }
        if let Some(character) = break_character(self.dom, node) {
            let into = &mut self.into;
            push_break(
                &mut into.text,
                &mut into.spans,
                box_id,
                &self.owners,
                &style,
                character,
            );
            return;
        }
        if is_line_box(self.boxes, box_id) {
            self.push_line_box(box_id, style);
            return;
        }

        let start = self.into.text.len();
        let slot = self.into.inline_owners.len();
        let mut pieces = self.boxes.boxes_for_node(node).iter().copied();
        let is_piece = |id: &BoxId| self.boxes[*id].origin == css_box.origin;
        self.into.inline_owners.push(InlineOwner {
            source: box_id,
            owners: self.owners.clone(),
            starts: pieces.clone().find(is_piece) == Some(box_id),
            ends: pieces.rfind(is_piece) == Some(box_id),
        });
        self.into
            .events
            .push(GeometryEvent::Begin { slot, index: start });
        self.owners.push(box_id);
        for child in css_box.children() {
            self.collect(*child, &style);
        }
        self.owners.pop();
        let index = self.into.text.len();
        self.into.events.push(GeometryEvent::End {
            slot,
            index,
            text_empty: index == start,
        });
        self.into.inline_styles.insert(box_id, style);
    }

    fn collect_level(&mut self, box_id: BoxId, inherited: &ComputedValues) {
        let css_box = &self.boxes[box_id];
        if matches!(css_box.origin, BoxOrigin::Pseudo { .. }) && !css_box.positioning.is_in_flow() {
            return;
        }
        match css_box.origin {
            BoxOrigin::Text(node) => {
                let inherited = self
                    .dom
                    .parent(node)
                    .and_then(|parent| self.styles.get(parent))
                    .filter(|parent| parent.display == Display::Contents)
                    .unwrap_or(inherited);
                let text = self.dom.text(node).unwrap_or("");
                self.push_text(box_id, SpanKind::Text, text, inherited);
            },
            BoxOrigin::Element(node) => self.collect_element(box_id, node),
            BoxOrigin::Anonymous { .. } => {
                if is_line_box(self.boxes, box_id)
                    && let Some(table) =
                        wrapped_table_style(self.boxes, self.styles, box_id, Some(inherited))
                {
                    let mut style = wrapper_style(&table);
                    style.vertical_align = table.vertical_align;
                    self.push_line_box(box_id, style);
                    return;
                }
                for child in css_box.children() {
                    self.collect(*child, inherited);
                }
            },
            BoxOrigin::Pseudo {
                owner,
                pseudo: buckram::PseudoElement::Marker,
            } => {
                let Some(style) = self.styles.get(owner) else {
                    return;
                };
                if style.list_style_position != ListStylePosition::Inside {
                    return;
                }
                let Some(marker) = self.styles.marker_text(owner) else {
                    return;
                };
                let into = &mut self.into;
                append_generated_marker(
                    &mut into.text,
                    &mut into.spans,
                    box_id,
                    &self.owners,
                    style,
                    marker,
                );
            },
            BoxOrigin::Pseudo { owner, pseudo }
                if crate::generated_image::is_generated_image(css_box) =>
            {
                if let Some(style) = self.styles.generated_style(owner, pseudo).cloned() {
                    self.push_line_box(box_id, style);
                }
            },
            BoxOrigin::Pseudo { owner, pseudo } => {
                let Some(style) = self.styles.generated_style(owner, pseudo) else {
                    return;
                };
                let Some(text) = self.styles.generated_text(owner, pseudo) else {
                    return;
                };
                self.push_text(box_id, SpanKind::Generated(Some(pseudo)), text, style);
            },
        }
    }
}
