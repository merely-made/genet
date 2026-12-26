use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn emit_top_layer<D>(
    dom: &D,
    styles: &StylePlane<D::NodeId>,
    fragments: &LiveryLayout<D::NodeId>,
    text: &mut PaintText<'_, D::NodeId>,
    list: &mut PaintBuilder<'_>,
    scroll_offsets: &HashMap<D::NodeId, (f32, f32)>,
    external_textures: &HashMap<D::NodeId, u64>,
) where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    let page = Scopes::new(Standing::default());
    let mut items = Vec::new();
    for &id in styles.top_layer() {
        let backdrop = buckram::PseudoElement::Backdrop;
        let parts = [
            (
                Some(backdrop),
                fragments.positioned_pseudo_box(id, backdrop),
            ),
            (None, fragments.outer_box(id)),
        ];
        for (pseudo, css_box) in parts {
            let Some(css_box) = css_box else {
                continue;
            };
            items.push(StackingItem {
                id,
                pseudo,
                level: 0,
                positioned_descendants: None,
                ancestor_scopes: page.narrowed(css_box).unwrap_or_default().around(),
            });
        }
    }
    emit_stacking_items(
        dom,
        styles,
        fragments,
        items.iter(),
        text,
        list,
        scroll_offsets,
        None,
        external_textures,
    );
}
