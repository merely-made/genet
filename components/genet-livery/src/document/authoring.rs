use super::*;
use crate::authoring::AuthoringGeometry;

impl<D> LiveryDocument<D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    pub fn with_authoring_geometry<R>(
        &self,
        read: impl FnOnce(AuthoringGeometry<'_, D>) -> R,
    ) -> Option<R> {
        let layout = self.layout.as_ref()?;
        let styles = self.sampled_paint_styles(layout);
        let active = self.sticky_layout_with_styles(layout, &styles);
        Some(read(AuthoringGeometry {
            dom: &self.dom,
            styles: &styles,
            layout: &active,
            element_scroll: &self.nested_scroll,
            scroll: self.scroll,
        }))
    }
}
