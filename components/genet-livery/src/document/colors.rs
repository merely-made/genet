use livery::values::NormalScheme;

use super::*;
use crate::layout::{estimated_used_value_context, used_context_from_layout};

impl<D> LiveryDocument<D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    pub fn set_page_defaults(&mut self, defaults: Option<crate::PageDefaults>) -> bool {
        if self.style_set.page_defaults == defaults {
            return false;
        }
        self.style_set.page_defaults = defaults;
        self.invalidate();
        true
    }

    pub fn page_defaults(&self) -> Option<crate::PageDefaults> {
        self.style_set.page_defaults
    }

    pub fn page_is_unstyled(&self) -> bool {
        self.page_defaults().is_some() && self.with_current_styles(|plane| plane.page_is_unstyled())
    }

    pub(super) fn with_current_styles<T>(
        &self,
        read: impl FnOnce(&crate::StylePlane<D::NodeId>) -> T,
    ) -> T {
        let resolved;
        let container_resolved;
        let plane = match self.current_layout() {
            Some(layout) => &layout.styles,
            None => {
                resolved =
                    resolve_styles(&self.dom, &self.style_set, &self.device, &self.interactions);
                container_resolved = resolve_container_query_styles(
                    &self.dom,
                    &resolved,
                    &self.style_set,
                    &self.device,
                    &self.interactions,
                )
                .ok();
                container_resolved.as_ref().unwrap_or(&resolved)
            },
        };
        read(plane)
    }

    fn current_layout(&self) -> Option<&LayoutState<D::NodeId>> {
        self.layout
            .as_ref()
            .filter(|_| !self.layout_dirty || self.page_defaults().is_none())
    }

    pub fn computed_style(&self, node: D::NodeId, property: &str) -> Option<String> {
        self.with_current_styles(|styles| {
            let used = crate::UsedValueContext::answers(property)
                .then(|| match self.current_layout() {
                    Some(layout) => {
                        used_context_from_layout(&self.dom, styles, &layout.fragments, node)
                    },
                    None => estimated_used_value_context(
                        &self.dom,
                        styles,
                        self.device.viewport_width,
                        self.device.viewport_height,
                        node,
                    )
                    .ok()
                    .flatten(),
                })
                .flatten();
            styles.computed_style_with_used_values(node, property, used)
        })
    }

    pub fn apply_frame_slot(&mut self, slot: &crate::FrameSlot) {
        self.set_page_defaults(None);
        self.set_normal_scheme(slot.normal_scheme);
        self.set_preferred_color_scheme(slot.preferred_scheme);
    }

    pub fn preferred_color_scheme(&self) -> ColorScheme {
        self.device.preferred_color_scheme()
    }

    pub fn normal_scheme(&self) -> NormalScheme {
        self.device.normal_scheme()
    }

    pub fn set_normal_scheme(&mut self, scheme: NormalScheme) -> bool {
        if self.normal_scheme() == scheme {
            return false;
        }
        self.device.set_normal_scheme(scheme);
        self.invalidate();
        true
    }

    pub fn set_preferred_color_scheme(&mut self, scheme: ColorScheme) -> bool {
        if self.device.preferred_color_scheme() == scheme {
            return false;
        }
        self.device.set_preferred_color_scheme(scheme);
        self.invalidate();
        true
    }

    pub fn set_opaque_canvas(&mut self, opaque: bool) -> bool {
        if self.opaque_canvas == opaque {
            return false;
        }
        self.opaque_canvas = opaque;
        self.cached = None;
        true
    }

    pub fn set_system_palette(&mut self, palette: SystemPalette) -> bool {
        if self.device.system_palette == palette {
            return false;
        }
        self.device.set_system_palette(palette);
        self.invalidate();
        true
    }
}
