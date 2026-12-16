// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Paint an edited text source into the same place in CSS paint order.
//! A snapshot shares its contiguous command backing until somebody edits it.

use std::{ops::Range, sync::Arc};

use super::*;

#[derive(Clone, Debug)]
pub(super) enum CommandStorage {
    Owned(Vec<PaintCmd>),
    Shared {
        data: Arc<Vec<PaintCmd>>,
        start: usize,
    },
}

impl Default for CommandStorage {
    fn default() -> Self {
        Self::Owned(Vec::new())
    }
}

impl Deref for CommandStorage {
    type Target = [PaintCmd];
    fn deref(&self) -> &[PaintCmd] {
        match self {
            Self::Owned(commands) => commands,
            Self::Shared { data, start } => &data[*start..],
        }
    }
}

impl Serialize for CommandStorage {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.deref().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for CommandStorage {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Vec::deserialize(deserializer).map(Self::Owned)
    }
}

impl CommandStorage {
    pub(super) fn edit(&mut self) -> &mut Vec<PaintCmd> {
        if let Self::Shared { .. } = self {
            *self = Self::Owned(self.to_vec());
        }
        let Self::Owned(commands) = self else {
            unreachable!()
        };
        commands
    }

    fn share(&mut self) {
        let mut data = Vec::with_capacity(self.len() + 16);
        data.resize(8, PaintCmd::PopClip);
        data.append(self.edit());
        *self = Self::Shared {
            data: Arc::new(data),
            start: 8,
        };
    }

    /// Relocate the shorter side, leaving the larger side at its existing
    /// addresses. A live snapshot or exhausted slack requires fresh paint.
    fn replace(&mut self, range: Range<usize>, replacement: Vec<PaintCmd>) -> Option<usize> {
        let Self::Shared { data, start } = self else {
            return None;
        };
        let data = Arc::get_mut(data)?;
        let suffix = data.len() - *start - range.end;
        if suffix < range.start {
            let grow_by = replacement.len().saturating_sub(range.len());
            if grow_by > data.capacity() - data.len() {
                return None;
            }
            let moved = if range.len() == replacement.len() {
                0
            } else {
                suffix
            };
            data.splice(*start + range.start..*start + range.end, replacement);
            return Some(moved);
        }
        let new_start = (*start + range.len()).checked_sub(replacement.len())?;
        let old_start = *start;
        if new_start < old_start {
            for index in 0..range.start {
                data.swap(old_start + index, new_start + index);
            }
        } else if new_start > old_start {
            for index in (0..range.start).rev() {
                data.swap(old_start + index, new_start + index);
            }
            data[old_start..new_start].fill(PaintCmd::PopClip);
        }
        for (i, command) in replacement.into_iter().enumerate() {
            data[new_start + range.start + i] = command;
        }
        *start = new_start;
        Some(if new_start == old_start {
            0
        } else {
            range.start
        })
    }
}

/// Proof issued by successful local formatting, including any promotion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetainedTextPaintEdit {
    pub(crate) owner: u64,
    pub(crate) previous_revision: u64,
    pub(crate) next_revision: u64,
}

impl RetainedTextPaintEdit {
    pub fn is_owner(self, opaque_id: u64) -> bool {
        self.owner == opaque_id
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RetainedPaintWork {
    pub reused: bool,
    /// Nodes visited by full emission, or the owner and source on a local edit.
    pub nodes_emitted: usize,
    pub commands_emitted: usize,
    /// Existing commands relocated while publishing this stream.
    pub commands_moved: usize,
}

#[derive(Clone, Debug)]
struct Span {
    range: Range<usize>,
    wrapped: bool,
}

struct Seed {
    list: LiveryPaintList,
    revision: u64,
    viewport_scroll: (f32, f32),
    spans: HashMap<u64, Span>,
    /// Other recorded indices refer to the original stream.
    changed_owner: Option<u64>,
}

/// Retained emission for unfocused host documents. The host invalidates this
/// session on external resource changes or scroll changes outside the editor.
#[derive(Default)]
pub struct RetainedTextPaint {
    seed: Option<Seed>,
    work: RetainedPaintWork,
}

impl RetainedTextPaint {
    pub fn clear(&mut self) {
        self.seed = None;
        self.work = RetainedPaintWork::default();
    }

    pub fn work(&self) -> RetainedPaintWork {
        self.work
    }

    #[allow(clippy::too_many_arguments)]
    pub fn emit<D: LayoutDom>(
        &mut self,
        dom: &D,
        styles: &StylePlane<D::NodeId>,
        layout: &LiveryLayout<D::NodeId>,
        viewport: DeviceIntSize,
        generation: u64,
        text: &mut TextSystem,
        scroll: &HashMap<D::NodeId, (f32, f32)>,
        images: &dyn crate::ImageSourceLookup,
        viewport_scroll: (f32, f32),
        edit: Option<(D::NodeId, RetainedTextPaintEdit)>,
        commands: impl FnMut(u64) -> Option<Vec<PaintCmd>>,
        fragment: impl FnMut(u64) -> Option<u64>,
    ) -> LiveryPaintList
    where
        D::NodeId: Copy + Eq + Hash,
    {
        if let Some((owner, proof)) = edit
            && let Some(seed) = &mut self.seed
            && viewport == seed.list.viewport
            && viewport_scroll == seed.viewport_scroll
            && proof.is_owner(dom.opaque_id(owner))
            && proof.previous_revision == seed.revision
            && proof.next_revision == layout.paint_revision()
            && let Some(work) = seed.replace(dom, styles, layout, scroll, owner, proof)
        {
            self.work = work;
            seed.list.generation = generation;
            return seed.list.clone();
        }
        let mut list = emit_paint_list_with_text_system_scrolled_with_images(
            dom, styles, layout, viewport, generation, text, scroll, images,
        );
        let cacheable = !list.queried_images
            && !list.fonts.is_empty()
            && list.images.is_empty()
            && list.frame_slots.is_empty()
            && list.host_leaf_slots.is_empty()
            && list.transform_gaps.is_empty()
            && !list.commands.iter().any(|command| {
                is_backdrop_blur(command) || matches!(command, PaintCmd::PushTransform(spec)
                    if spec.transform.m14 != 0.0 || spec.transform.m24 != 0.0
                        || spec.transform.m34 != 0.0 || spec.transform.m44 != 1.0)
            });
        list.splice_host_leaf_slots(commands, fragment);
        list = list.scrolled(-viewport_scroll.0, -viewport_scroll.1);
        self.work = RetainedPaintWork {
            reused: false,
            nodes_emitted: list.walked_nodes,
            commands_emitted: list.commands.len(),
            commands_moved: 0,
        };
        self.seed = None;
        let slots = std::mem::take(&mut list.text_paint_slots);
        if cacheable {
            let wrapped: HashSet<_> = scroll
                .iter()
                .filter_map(|(node, offset)| scroll_spec(*offset).map(|_| dom.opaque_id(*node)))
                .collect();
            let mut spans = HashMap::new();
            for slot in slots {
                let wrapped = wrapped.contains(&slot.owner_node);
                match slot.phase {
                    TextPaintPhase::BeforeContent => {
                        if spans
                            .insert(
                                slot.owner_node,
                                Span {
                                    range: slot.command_index..slot.command_index,
                                    wrapped,
                                },
                            )
                            .is_some()
                        {
                            // A repeated owner or a collision in LayoutDom's
                            // opaque IDs leaves its command span ambiguous.
                            return list;
                        }
                    },
                    TextPaintPhase::AfterContent => {
                        if let Some(span) = spans.get_mut(&slot.owner_node) {
                            span.range.end = slot.command_index;
                        }
                    },
                }
            }
            self.work.commands_moved = list.commands.len();
            list.commands.share();
            self.seed = Some(Seed {
                list: list.clone(),
                revision: layout.paint_revision(),
                viewport_scroll,
                spans,
                changed_owner: None,
            });
        }
        list
    }
}

impl Seed {
    fn replace<D: LayoutDom>(
        &mut self,
        dom: &D,
        styles: &StylePlane<D::NodeId>,
        layout: &LiveryLayout<D::NodeId>,
        scroll: &HashMap<D::NodeId, (f32, f32)>,
        owner: D::NodeId,
        proof: RetainedTextPaintEdit,
    ) -> Option<RetainedPaintWork>
    where
        D::NodeId: Copy + Eq + Hash,
    {
        if self.changed_owner.is_some_and(|old| old != proof.owner) {
            return None;
        }
        let span = self.spans.get_mut(&proof.owner)?;
        let style = styles.get(owner)?;
        if style.display != Display::Block
            || style.background_clip == BackgroundBox::Text
            || dom.form_control_state(owner).is_some()
        {
            return None;
        }
        let mut visited = 1; // the styled owner
        let mut children = dom.flat_children(owner).inspect(|_| visited += 1);
        let source = children.next()?;
        if children.next().is_some() || dom.kind(source) != NodeKind::Text {
            return None;
        }
        drop(children);
        let glyph_font = |command: &PaintCmd| match command {
            PaintCmd::DrawText(run) => Some(run.font_instance),
            _ => None,
        };
        let old_fonts: HashSet<_> = self
            .list
            .commands
            .get(span.range.clone())?
            .iter()
            .map(glyph_font)
            .collect::<Option<_>>()?;
        if old_fonts.is_empty() {
            return None;
        }
        let mut replacement = Vec::new();
        let transform = scroll.get(&owner).copied().and_then(scroll_spec);
        let wrapped = transform.is_some();
        if let Some(transform) = transform {
            replacement.push(PaintCmd::PushTransform(transform));
        }
        let frame = layout.text_frame()?;
        let mut new_fonts = HashSet::new();
        for command in frame.isolated_glyphs(source)? {
            new_fonts.insert(glyph_font(&command)?);
            replacement.push(command);
        }
        // Outside glyphs keep their keys. Equal local membership means the
        // same complete font resource table remains valid without enumerating it.
        if old_fonts != new_fonts {
            return None;
        }
        if wrapped {
            replacement.push(PaintCmd::PopTransform);
        }
        let old_wrapper = usize::from(span.wrapped);
        let range =
            span.range.start.checked_sub(old_wrapper)?..span.range.end.checked_add(old_wrapper)?;
        if self.list.commands.get(range.clone()).is_none()
            || span.wrapped
                && (!matches!(self.list.commands[range.start], PaintCmd::PushTransform(_))
                    || !matches!(self.list.commands[range.end - 1], PaintCmd::PopTransform))
        {
            return None;
        }
        let emitted = replacement.len();
        let start = range.start;
        let moved = self.list.commands.replace(range, replacement)?;
        let wrapper = usize::from(wrapped);
        span.range = start + wrapper..start + emitted - wrapper;
        span.wrapped = wrapped;
        self.changed_owner = Some(proof.owner);
        self.revision = proof.next_revision;
        self.list.nested_scroll_slot = None;
        Some(RetainedPaintWork {
            reused: true,
            nodes_emitted: visited,
            commands_emitted: emitted,
            commands_moved: moved,
        })
    }
}
