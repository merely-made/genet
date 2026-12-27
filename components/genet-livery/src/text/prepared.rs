use std::sync::OnceLock;

use super::atoms::{EdgeSide, separates_text};
use super::collect::Collected;
use super::shape_input::ShapeInput;
use super::shape_style::line_central_baseline;
use super::shaped::ShapedText;
use super::*;

pub(crate) struct PreparedInlineGroup {
    input: Arc<ShapeInput>,
    pub(super) spans: Vec<SourceSpan<BoxId>>,
    pub(super) inline_styles: HashMap<BoxId, ComputedValues>,
    pub(super) events: Vec<GeometryEvent>,
    inline_owners: Vec<InlineOwner>,
    wraps_after_space: Vec<usize>,
    text_sources: Arc<[TextSource<BoxId>]>,
    line_mode: Option<livery::values::WritingMode>,
    central_baseline: bool,
    facts: OnceLock<ParagraphFacts>,
    shaped: OnceLock<Arc<ShapedText>>,
}

pub(super) struct InlineOwner {
    pub(super) source: BoxId,
    pub(super) owners: Vec<BoxId>,
    pub(super) starts: bool,
    pub(super) ends: bool,
}

impl InlineOwner {
    fn edges(
        &self,
        index: usize,
        style: &ComputedValues,
        opening: bool,
        percentage_basis: f32,
    ) -> impl Iterator<Item = InlineAtom<BoxId>> {
        let is_own = if opening { self.starts } else { self.ends };
        let is_shown =
            is_own || style.box_decoration_break == livery::values::BoxDecorationBreak::Clone;
        let side = EdgeSide {
            opening,
            is_cloned: !is_own,
        };
        is_shown
            .then(|| {
                InlineAtom::edges(
                    self.source,
                    &self.owners,
                    index,
                    style,
                    side,
                    percentage_basis,
                )
            })
            .into_iter()
            .flatten()
    }
}

pub(super) enum GeometryEvent {
    Begin {
        slot: usize,
        index: usize,
    },
    End {
        slot: usize,
        index: usize,
        text_empty: bool,
    },
    Atomic {
        source: BoxId,
        style: ComputedValues,
        owners: Vec<BoxId>,
        index: usize,
        sticks: bool,
    },
    Anchor {
        source: BoxId,
        index: usize,
    },
    Space {
        source: BoxId,
        owners: Vec<BoxId>,
        index: usize,
    },
}

impl PreparedInlineGroup {
    pub(crate) fn collect<D>(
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
        let collected = Collected::of(dom, styles, boxes, roots, parent_style);
        let input = ShapeInput::of(
            &collected.text,
            &collected.spans,
            collected.cuts(),
            parent_style,
        );
        Self {
            input: Arc::new(input),
            text_sources: text_sources(&collected.spans),
            spans: collected.spans,
            inline_styles: collected.inline_styles,
            events: collected.events,
            inline_owners: collected.inline_owners,
            wraps_after_space: collected.wraps_after_space,
            line_mode: Some(parent_style.writing_mode).filter(|mode| mode.is_vertical()),
            central_baseline: line_central_baseline(parent_style),
            facts: OnceLock::new(),
            shaped: OnceLock::new(),
        }
    }

    pub(super) fn text(&self) -> &Arc<str> {
        &self.input.text
    }

    pub(super) fn text_sources(&self) -> &Arc<[TextSource<BoxId>]> {
        &self.text_sources
    }

    pub(super) fn input(&self) -> Arc<ShapeInput> {
        Arc::clone(&self.input)
    }

    pub(super) fn shaped(&self) -> Option<Arc<ShapedText>> {
        self.shaped.get().cloned()
    }

    pub(super) fn hold_shaped(&self, shaped: Arc<ShapedText>) {
        self.shaped.get_or_init(|| shaped);
    }

    pub(super) fn paragraph<'a>(
        &'a self,
        style: &'a ComputedValues,
        quirks: bool,
    ) -> Paragraph<'a, BoxId> {
        Paragraph {
            text: self.text(),
            spans: &self.spans,
            inline_styles: &self.inline_styles,
            style,
            quirks,
        }
    }

    pub(super) fn facts(&self, style: &ComputedValues, shaped: &ShapedText) -> &ParagraphFacts {
        self.facts.get_or_init(|| {
            let atomics = self
                .events
                .iter()
                .filter_map(|event| match event {
                    GeometryEvent::Atomic { owners, index, .. } => Some(paragraph::AtomicPlace {
                        index: *index,
                        owners,
                    }),
                    _ => None,
                })
                .collect::<Vec<_>>();
            self.paragraph(style, false)
                .facts(&atomics, &self.wraps_after_space, &shaped.segments)
        })
    }

    pub(crate) fn supports_vertical_text(&self) -> bool {
        self.line_mode.is_some()
    }

    pub(crate) fn atomics(&self) -> impl Iterator<Item = (BoxId, &ComputedValues)> {
        self.events.iter().filter_map(|event| match event {
            GeometryEvent::Atomic { source, style, .. } => Some((*source, style)),
            _ => None,
        })
    }

    pub(crate) fn missing_atom<Id, F: FragmentLookup<Id>>(&self, fragments: &F) -> Option<BoxId> {
        self.atomics()
            .enumerate()
            .find(|(index, (source, _))| fragments.atomic_box(*index, *source).is_none())
            .map(|(_, (source, _))| source)
    }

    pub(super) fn materialize<Id, F: FragmentLookup<Id>>(
        &self,
        fragments: &F,
        width: f32,
        intrinsic_kind: Option<IntrinsicSizeKind>,
    ) -> Vec<InlineAtom<BoxId>> {
        let percentage_basis = if intrinsic_kind.is_some() { 0.0 } else { width };
        let mut atoms = Vec::new();
        let mut firsts = Vec::new();
        let mut ordinal = 0;
        for event in &self.events {
            match event {
                GeometryEvent::Begin { slot, index } => {
                    let owner = &self.inline_owners[*slot];
                    let style = &self.inline_styles[&owner.source];
                    atoms.extend(owner.edges(*index, style, true, percentage_basis));
                    firsts.push(atoms.len());
                },
                GeometryEvent::End {
                    slot,
                    index,
                    text_empty,
                } => {
                    let owner = &self.inline_owners[*slot];
                    let style = &self.inline_styles[&owner.source];
                    let first = firsts.pop().expect("balanced inline events");
                    let is_empty = atoms[first..]
                        .iter()
                        .all(|atom| atom.kind == AtomKind::Space);
                    if *text_empty && is_empty {
                        let InlineOwner { source, owners, .. } = owner;
                        atoms.push(InlineAtom::empty(*source, owners, *index, style));
                    }
                    atoms.extend(owner.edges(*index, style, false, percentage_basis));
                },
                GeometryEvent::Atomic {
                    source,
                    style,
                    owners,
                    index,
                    sticks,
                } => {
                    if let Some(atomic) = fragments.atomic_box(ordinal, *source) {
                        atoms.push(InlineAtom {
                            sticks: *sticks,
                            ..InlineAtom::atomic(
                                *source,
                                owners,
                                *index,
                                ordinal,
                                style,
                                self.atomic_size(atomic, intrinsic_kind),
                                percentage_basis,
                            )
                        });
                    }
                    ordinal += 1;
                },
                GeometryEvent::Anchor { source, index } => {
                    atoms.push(InlineAtom::anchor(*source, &[], *index));
                },
                GeometryEvent::Space {
                    source,
                    owners,
                    index,
                } => atoms.push(InlineAtom::space(*source, owners, *index)),
            }
        }
        atoms
    }

    fn atomic_size(
        &self,
        atomic: AtomicBox,
        intrinsic_kind: Option<IntrinsicSizeKind>,
    ) -> AtomicSize {
        let (width, height) = if self.line_mode.is_some() {
            (atomic.height, atomic.width)
        } else {
            (atomic.width, atomic.height)
        };
        AtomicSize {
            fragment: Fragment {
                width: intrinsic_kind
                    .zip(atomic.contribution)
                    .map_or(width, |(kind, contribution)| contribution.get(kind)),
                height,
                ..Fragment::default()
            },
            baseline: atomic.baseline,
            mode: self
                .line_mode
                .unwrap_or(livery::values::WritingMode::HorizontalTb),
            central_baseline: self.central_baseline,
        }
    }
}

impl Collected {
    fn cuts(&self) -> impl Iterator<Item = usize> {
        self.events.iter().filter_map(|event| {
            let (index, separates) = match event {
                GeometryEvent::Begin { slot, index } => (index, self.separates(*slot, true)),
                GeometryEvent::End { slot, index, .. } => (index, self.separates(*slot, false)),
                GeometryEvent::Atomic { index, .. } => (index, true),
                GeometryEvent::Anchor { index, .. } | GeometryEvent::Space { index, .. } => {
                    (index, false)
                },
            };
            separates.then_some(*index)
        })
    }

    fn separates(&self, slot: usize, opening: bool) -> bool {
        separates_text(
            &self.inline_styles[&self.inline_owners[slot].source],
            opening,
        )
    }
}

fn text_sources(spans: &[SourceSpan<BoxId>]) -> Arc<[TextSource<BoxId>]> {
    let mut sources: Vec<TextSource<BoxId>> = Vec::new();
    for span in spans {
        let (SpanKind::Text, Some(source)) = (span.kind, span.source) else {
            continue;
        };
        match sources.last_mut() {
            Some(last) if last.source == source && last.range.end == span.range.start => {
                last.range.end = span.range.end;
            },
            _ => sources.push(TextSource {
                source,
                range: span.range.clone(),
            }),
        }
    }
    sources.into()
}

#[cfg(test)]
pub(crate) mod tests;
