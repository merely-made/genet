use super::*;

impl<D> LiveryDocument<D>
where
    D: LayoutDom,
    D::NodeId: Copy + Eq + Hash,
{
    pub fn invalidate(&mut self) {
        self.invalidate_with_layout_damage(LayoutDamageKind::Device);
    }

    pub(in crate::document) fn invalidate_with_layout_damage(&mut self, kind: LayoutDamageKind) {
        self.record_full_layout_damage(kind);
        self.retain_layout_identity();
        self.style_session.invalidate();
    }

    pub fn last_layout_damage(&self) -> Option<&LayoutDamage<D::NodeId>> {
        self.last_layout_damage.as_ref()
    }

    pub(in crate::document) fn retain_layout_identity(&mut self) {
        self.mark_layout_dirty();
        if let Some(layout) = self.layout.take() {
            self.identity_source = Some(layout);
        }
    }

    pub(in crate::document) fn mark_layout_dirty(&mut self) {
        self.cached = None;
        self.layout_dirty = true;
    }

    pub(super) fn prepare_frame(&mut self, width: u32, height: u32) -> Result<(), LayoutError> {
        if self
            .cached
            .as_ref()
            .is_some_and(|(viewport, _)| *viewport == (width, height))
        {
            return Ok(());
        }

        if !self.layout_dirty
            && self
                .layout
                .as_ref()
                .is_some_and(|layout| layout.viewport == (width, height))
        {
            self.generation = self.generation.saturating_add(1);
            return self.paint_active_layout(width, height);
        }

        let viewport_changed = self.viewport != (width, height);
        if viewport_changed {
            self.record_full_layout_damage(LayoutDamageKind::Viewport);
        }
        self.viewport = (width, height);
        self.device.set_viewport_size(width as f32, height as f32);
        if self.follow_font_faces() {
            self.record_full_layout_damage(LayoutDamageKind::Resource);
        }
        self.finish_completed_transitions();
        let style_span = crate::phase::span(crate::phase::Phase::Style);
        self.style_session.update(
            &self.dom,
            &self.style_set,
            &self.device,
            &self.interactions,
            &[],
        );
        let mut styles = resolve_container_query_styles_with_images(
            &self.dom,
            self.style_session.styles(),
            &self.style_set,
            &self.device,
            &self.interactions,
            &crate::DocumentImageSources::new(
                &self.image_sources,
                self.style_set.document_base_url(),
            ),
        )?;
        styles.resolve_ch_lengths(&mut self.text, self.device.viewport_sizes);
        self.schedule_transitions(&styles);
        self.schedule_keyframe_animation(&styles);
        drop(style_span);
        let mut layout_span = crate::phase::span(crate::phase::Phase::Layout);
        if !viewport_changed
            && self.layout_dirty
            && self.style_only_damage
            && self.transitions.is_empty()
            && self.keyframe_animation.is_none()
            && self
                .layout
                .as_ref()
                .is_some_and(|layout| styles.differs_only_in_paint(&layout.styles))
        {
            self.layout
                .as_mut()
                .expect("checked retained layout")
                .styles = styles;
            self.identity_source = None;
            self.layout_dirty = false;
            self.generation = self.generation.saturating_add(1);
            let _ = layout_span.take();
            return self.paint_active_layout(width, height);
        }
        if !viewport_changed
            && self.layout_dirty
            && self.style_only_damage
            && self.transitions.is_empty()
            && self.keyframe_animation.is_none()
            && let Some(node) = self
                .layout
                .as_ref()
                .and_then(|layout| styles.only_positioned_insets_changed(&layout.styles))
            && self.layout.as_mut().is_some_and(|layout| {
                layout.fragments.reposition_stable_positioned_subtree(
                    &self.dom,
                    &styles,
                    &crate::DocumentImageSources::new(
                        &self.image_sources,
                        self.style_set.document_base_url(),
                    ),
                    node,
                    width as f32,
                    height as f32,
                )
            })
        {
            let (content_width, content_height) = self
                .layout
                .as_ref()
                .map(|layout| self.document_content_extent(&styles, &layout.fragments))
                .expect("a repositioned retained layout is still live");
            let layout = self
                .layout
                .as_mut()
                .expect("a repositioned retained layout is still live");
            layout.styles = styles;
            layout.content_width = content_width;
            layout.content_height = content_height;
            self.identity_source = None;
            self.layout_dirty = false;
            self.layout_generation = self.layout_generation.saturating_add(1);
            self.clamp_scroll();
            self.clamp_nested_scroll();
            self.generation = self.generation.saturating_add(1);
            let _ = layout_span.take();
            return self.paint_active_layout(width, height);
        }
        if !viewport_changed
            && self.layout_dirty
            && self.style_only_damage
            && self.transitions.is_empty()
            && self.keyframe_animation.is_none()
            && let Some(node) = self
                .layout
                .as_ref()
                .and_then(|layout| styles.only_positioned_leaf_geometry_changed(&layout.styles))
            && self.layout.as_mut().is_some_and(|layout| {
                layout.fragments.resize_positioned_leaf(
                    &self.dom,
                    &styles,
                    &crate::DocumentImageSources::new(
                        &self.image_sources,
                        self.style_set.document_base_url(),
                    ),
                    node,
                    width as f32,
                    height as f32,
                )
            })
        {
            let (content_width, content_height) = self
                .layout
                .as_ref()
                .map(|layout| self.document_content_extent(&styles, &layout.fragments))
                .expect("a resized retained layout is still live");
            let layout = self
                .layout
                .as_mut()
                .expect("a resized retained layout is still live");
            layout.styles = styles;
            layout.content_width = content_width;
            layout.content_height = content_height;
            self.identity_source = None;
            self.layout_dirty = false;
            self.layout_generation = self.layout_generation.saturating_add(1);
            self.clamp_scroll();
            self.clamp_nested_scroll();
            self.generation = self.generation.saturating_add(1);
            let _ = layout_span.take();
            return self.paint_active_layout(width, height);
        }
        if !viewport_changed
            && self.layout_dirty
            && self.style_only_damage
            && self.transitions.is_empty()
            && self.keyframe_animation.is_none()
            && self
                .layout
                .as_ref()
                .is_some_and(|layout| styles.differs_only_in_background_color(&layout.styles))
        {
            self.layout
                .as_mut()
                .expect("a checked retained layout is still live")
                .styles = styles;
            self.identity_source = None;
            self.layout_dirty = false;
            self.generation = self.generation.saturating_add(1);
            let _ = layout_span.take();
            return self.paint_active_layout(width, height);
        }

        let local_damage = self.last_layout_damage.as_ref().filter(|damage| {
            !viewport_changed && damage.kind == LayoutDamageKind::Dom && !damage.full_document
        });
        let same_boxes = local_damage.is_some()
            && !self.content_roots.is_empty()
            && (self.layout.as_ref()).is_some_and(|layout| styles.keeps_layout(&layout.styles));
        let local_roots = match local_damage {
            Some(_) if same_boxes => self.content_roots.clone(),
            Some(damage) if damage.roots.len() == 1 => damage.roots.clone(),
            _ => Vec::new(),
        };
        if self.transitions.is_empty()
            && self.keyframe_animation.is_none()
            && !self.style_set.has_container_queries()
            && !local_roots.is_empty()
            && self.reformat_roots(&styles, same_boxes, &local_roots)?
        {
            let (content_width, content_height) = self.document_content_extent(
                &styles,
                &self.layout.as_ref().expect("reformatted above").fragments,
            );
            let layout = self.layout.as_mut().expect("reformatted above");
            layout.styles = styles;
            layout.content_width = content_width;
            layout.content_height = content_height;
            self.identity_source = None;
            self.layout_dirty = false;
            self.layout_generation = self.layout_generation.saturating_add(1);
            #[cfg(test)]
            {
                self.retained_root_relayout_generation =
                    self.retained_root_relayout_generation.saturating_add(1);
            }
            self.clamp_scroll();
            self.clamp_nested_scroll();
            self.generation = self.generation.saturating_add(1);
            let _ = layout_span.take();
            return self.paint_active_layout(width, height);
        }

        self.retain_layout_identity();
        self.apply_transitions(&mut styles);
        self.apply_keyframe_animation(&mut styles);
        let (styles, mut fragments) = layout_with_text_system(
            &self.dom,
            &styles,
            width as f32,
            height as f32,
            self.device.viewport_sizes,
            &mut self.text,
            &crate::DocumentImageSources::new(
                &self.image_sources,
                self.style_set.document_base_url(),
            ),
        )?;
        let previous = self.identity_source.take();
        if let Some(previous) = previous.as_ref() {
            fragments.reconcile_identifiers(&previous.fragments);
        }
        let replacement_roots = self.last_layout_damage.as_ref().and_then(|damage| {
            (!damage.full_document
                && damage.kind == LayoutDamageKind::Dom
                && !damage.roots.is_empty())
            .then(|| damage.roots.clone())
        });
        if let (Some(mut previous), Some(roots)) = (previous, replacement_roots)
            && previous
                .fragments
                .replace_reconciled_formatting_subtrees_from(&fragments, &roots)
        {
            fragments = previous.fragments;
        }
        let (content_width, content_height) = self.document_content_extent(&styles, &fragments);
        self.layout = Some(LayoutState {
            viewport: (width, height),
            styles,
            fragments,
            content_width,
            content_height,
        });
        self.layout_dirty = false;
        self.layout_generation = self.layout_generation.saturating_add(1);
        self.clamp_scroll();
        self.clamp_nested_scroll();
        self.generation = self.generation.saturating_add(1);
        let _ = layout_span.take();
        self.paint_active_layout(width, height)
    }

    pub(in crate::document) fn paint_active_layout(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<(), LayoutError> {
        let _paint_span = crate::phase::span(crate::phase::Phase::Paint);
        let layout = self
            .layout
            .as_ref()
            .ok_or_else(|| LayoutError::retained_state("no retained layout to paint"))?;
        let styles = self.sampled_paint_styles(layout);
        let fragments = self.sticky_layout_with_styles(layout, &styles);
        let mut list = emit_paint_list_with_text_system_scrolled_with_images_and_document_base(
            &self.dom,
            &styles,
            &fragments,
            DeviceIntSize::new(width as i32, height as i32),
            self.generation,
            &mut self.text,
            &self.nested_scroll,
            &self.image_sources,
            self.style_set.document_base_url(),
        );
        if self.opaque_canvas {
            list.fill_transparent_canvas(self.canvas_base_color(&styles));
        }
        self.retain_active_data_urls(&styles);
        self.retained_nested_paint = None;
        self.cached = Some(((width, height), list));
        self.style_only_damage = true;
        Ok(())
    }

    fn canvas_base_color(&self, styles: &StylePlane<D::NodeId>) -> livery::values::Color {
        let root = self
            .dom
            .dom_children(self.dom.document())
            .find(|child| self.dom.kind(*child) == NodeKind::Element);
        root.and_then(|root| styles.used_canvas_color(root))
            .unwrap_or_else(|| {
                self.device.system_palette.get(
                    self.normal_scheme().resolve(self.preferred_color_scheme()),
                    livery::values::SystemColor::Canvas,
                )
            })
    }

    pub(in crate::document) fn sampled_paint_styles<'a>(
        &self,
        layout: &'a LayoutState<D::NodeId>,
    ) -> Cow<'a, StylePlane<D::NodeId>> {
        let mut styles = Cow::Borrowed(&layout.styles);
        if !self.transitions.is_empty() || self.keyframe_animation.is_some() {
            self.apply_transitions(styles.to_mut());
            self.apply_keyframe_animation(styles.to_mut());
        }
        styles
    }

    fn retain_active_data_urls(&self, styles: &StylePlane<D::NodeId>) {
        if !self.image_sources.has_data_urls() {
            return;
        }
        let mut active = styles
            .background_image_urls()
            .filter(|url| crate::image_resources::is_data_url(url))
            .map(str::to_owned)
            .collect::<HashSet<_>>();
        let mut nodes = vec![self.dom.document()];
        while let Some(node) = nodes.pop() {
            nodes.extend(self.dom.flat_children(node));
            if !self
                .dom
                .element_name(node)
                .is_some_and(|name| name.local.as_str().eq_ignore_ascii_case("img"))
            {
                continue;
            }
            if let Some(source) = self.dom.attributes(node).find_map(|attribute| {
                (attribute.name.ns.as_str().is_empty()
                    && attribute.name.local.as_str().eq_ignore_ascii_case("src"))
                .then_some(attribute.value)
            }) {
                let key = crate::image_resources::document_image_key(
                    self.style_set.document_base_url(),
                    source,
                );
                if crate::image_resources::is_data_url(&key) {
                    active.insert(key);
                }
            }
        }
        self.image_sources.retain_data_urls(&active);
    }

    pub(in crate::document) fn sticky_layout<'a>(
        &self,
        layout: &'a LayoutState<D::NodeId>,
    ) -> Cow<'a, LiveryLayout<D::NodeId>> {
        self.sticky_layout_with_styles(layout, &layout.styles)
    }

    pub(in crate::document) fn sticky_layout_with_styles<'a>(
        &self,
        layout: &'a LayoutState<D::NodeId>,
        styles: &StylePlane<D::NodeId>,
    ) -> Cow<'a, LiveryLayout<D::NodeId>> {
        let mut active = Cow::Borrowed(&layout.fragments);
        if layout.fragments.has_sticky_positioning() {
            self.apply_sticky_positioning(active.to_mut(), styles);
        }
        active
    }

    pub(in crate::document) fn apply_sticky_positioning(
        &self,
        fragments: &mut LiveryLayout<D::NodeId>,
        styles: &StylePlane<D::NodeId>,
    ) {
        fragments.apply_sticky_positioning(
            styles,
            self.viewport.0 as f32,
            self.viewport.1 as f32,
            |node, geometry| self.sticky_scrollport(node, styles, geometry),
        );
    }

    pub(in crate::document) fn sticky_scrollport(
        &self,
        node: D::NodeId,
        styles: &StylePlane<D::NodeId>,
        fragments: &LiveryLayout<D::NodeId>,
    ) -> Option<StickyScrollport> {
        let mut ancestor = self.dom.parent(node);
        while let Some(candidate) = ancestor {
            if styles
                .get(candidate)
                .is_some_and(|style| self.is_scroll_container(style))
                && let Some(fragment) = fragments.get(candidate)
            {
                return Some(StickyScrollport {
                    rect: fragment.physical_rect(),
                    offset: self
                        .nested_scroll
                        .get(&candidate)
                        .copied()
                        .map_or(buckram::PhysicalOffset::default(), |(x, y)| {
                            buckram::PhysicalOffset { x, y }
                        }),
                });
            }
            ancestor = self.dom.parent(candidate);
        }
        Some(StickyScrollport {
            rect: buckram::PhysicalRect {
                x: 0.0,
                y: 0.0,
                width: self.viewport.0 as f32,
                height: self.viewport.1 as f32,
            },
            offset: buckram::PhysicalOffset {
                x: self.scroll.0,
                y: self.scroll.1,
            },
        })
    }

    pub(in crate::document) fn has_sticky_positioning(&self) -> bool {
        self.layout
            .as_ref()
            .or(self.identity_source.as_ref())
            .is_some_and(|layout| layout.fragments.has_sticky_positioning())
    }
}
