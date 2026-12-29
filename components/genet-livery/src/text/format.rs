use super::prepared::PreparedInlineGroup;
use super::stats::add_elapsed;
use super::*;

impl TextSystem {
    pub(crate) fn format_inline_group<D, F>(
        &mut self,
        dom: &D,
        styles: &StylePlane<D::NodeId>,
        boxes: &CssBoxTree<D::NodeId>,
        fragments: &F,
        request: InlineRequest<'_>,
    ) -> Option<InlineLayout<BoxId>>
    where
        D: LayoutDom,
        D::NodeId: Copy + Eq + Hash,
        F: FragmentLookup<D::NodeId>,
    {
        let start = self.now();
        let prepared =
            PreparedInlineGroup::collect(dom, styles, boxes, request.roots, request.parent_style);
        add_elapsed(&mut self.shaping_stats.collect_ns, start);
        self.format_prepared_inline_group::<D::NodeId, F>(
            &prepared,
            fragments,
            dom.quirks_mode(),
            request,
        )
    }

    pub(crate) fn account_collection_ns(&mut self, ns: u64) {
        self.shaping_stats.collect_ns = self.shaping_stats.collect_ns.saturating_add(ns);
    }

    pub(crate) fn format_prepared_inline_group<Id, F>(
        &mut self,
        prepared: &PreparedInlineGroup,
        fragments: &F,
        quirks_mode: QuirksMode,
        request: InlineRequest<'_>,
    ) -> Option<InlineLayout<BoxId>>
    where
        F: FragmentLookup<Id>,
    {
        let style = request.parent_style;
        let atoms = prepared.materialize::<Id, _>(fragments, request.width, request.intrinsic_kind);
        if prepared.text().is_empty() && atoms.is_empty() {
            return None;
        }
        let shaped = self.shaped_group(prepared);
        let placed = self.place_lines(
            &prepared.paragraph(style, line_height_quirk(quirks_mode, style)),
            &atoms,
            LineRequest {
                width: request.width,
                intrinsic: request.intrinsic_kind,
                constraints: request.line_constraints,
            },
            prepared.facts(style, &shaped),
            &shaped,
        );
        let width = if request.intrinsic_kind.is_some() {
            placed.content_inline_extent
        } else {
            placed.right
        };
        Some(InlineLayout {
            width: width.max(0.0),
            first_line_width: placed.first_line_extent.map(|extent| extent.max(0.0)),
            lines: placed.lines,
            overflow_lines: placed.overflow_lines,
            baselines: placed.baselines,
            items: placed.items,
            text: Arc::clone(prepared.text()),
            text_sources: Arc::clone(prepared.text_sources()),
            positioned_anchors: placed.positioned_anchors,
        })
    }
}
