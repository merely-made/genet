use genet_livery::authoring::AuthoringGeometry;

use super::*;

impl LiveryCssom {
    pub(crate) fn with_authoring_geometry<R>(
        &self,
        dom: &ScriptedDom,
        read: impl FnOnce(AuthoringGeometry<'_, ScriptedDom>) -> R,
    ) -> Option<R> {
        let state = self.state.borrow();
        let frame = state.frame.as_ref()?;
        let (base, pending) = dom.pending_mutations();
        if frame.cursor != base.saturating_add(pending.len() as u64) {
            return None;
        }
        Some(read(AuthoringGeometry {
            dom,
            styles: &frame.styles,
            layout: &frame.fragments,
            element_scroll: &state.element_scroll,
            scroll: state.scroll,
        }))
    }
}
