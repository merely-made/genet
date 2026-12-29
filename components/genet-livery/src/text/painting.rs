use std::ops::Deref;

use super::overflow_paint::OverflowPaint;
use super::*;

pub(crate) struct TextPainting<'a, Id: Clone> {
    frame: Cow<'a, TextFrame<Id>>,
    fonts: HashSet<FontInstanceKey>,
    groups: HashMap<usize, PaintedGroup<Id>>,
    decorated: HashSet<Id>,
    waiting: Vec<WaitingBoxes<Id>>,
    overflow: OverflowPaint<Id>,
}

#[derive(Clone, Copy)]
pub(crate) struct TextScope<'a, Id> {
    pub(crate) inline_owner: Option<Id>,
    pub(crate) stacking_roots: Option<&'a HashSet<Id>>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum OwnText {
    BeforeChildren,
    AfterChildren,
}

impl OwnText {
    pub(super) const PLACES: [Self; 2] = [Self::BeforeChildren, Self::AfterChildren];

    pub(super) fn of<Id>(kind: &SpanKind<Id>) -> Self {
        match kind {
            SpanKind::Generated(Some(buckram::PseudoElement::After)) => Self::AfterChildren,
            _ => Self::BeforeChildren,
        }
    }
}

struct PaintedGroup<Id> {
    is_painted: Vec<bool>,
    in_line_order: bool,
    is_held: bool,
    of_owner: HashMap<Id, Vec<usize>>,
    of_source: HashMap<Id, Vec<usize>>,
    passed: HashMap<Option<Id>, usize>,
}

struct WaitingBoxes<Id> {
    groups: Vec<usize>,
    lines: Vec<(Id, f32)>,
    elements: HashSet<Id>,
}

impl<Id: Copy + Eq + Hash> Deref for TextPainting<'_, Id> {
    type Target = TextFrame<Id>;

    fn deref(&self) -> &Self::Target {
        &self.frame
    }
}

impl<'a, Id: Copy + Eq + Hash> TextPainting<'a, Id> {
    pub(crate) fn new(
        frame: Cow<'a, TextFrame<Id>>,
        styles: &StylePlane<Id>,
        layout: &LiveryLayout<Id>,
        scroll_offsets: &HashMap<Id, (f32, f32)>,
        text: &mut TextSystem,
    ) -> Self {
        let overflow = OverflowPaint::new(&frame, styles, layout, scroll_offsets, text);
        let mut fonts = frame.used_fonts.clone();
        fonts.extend(overflow.fonts().copied());
        Self {
            fonts,
            frame,
            groups: HashMap::new(),
            decorated: HashSet::new(),
            waiting: Vec::new(),
            overflow,
        }
    }

    pub(crate) fn elides_atom(&self, node: Id) -> bool {
        self.overflow.hides(node)
    }

    pub(crate) fn take_overflow_marks(&mut self, owner: Id) -> Option<Vec<PaintCmd>> {
        self.overflow.take_marks(owner)
    }

    pub(crate) fn fonts(&self) -> impl Iterator<Item = &FontInstanceKey> {
        self.fonts.iter()
    }

    pub(super) fn uses(&mut self, font: FontInstanceKey) {
        self.fonts.insert(font);
    }

    pub(crate) fn starts_decorating(&mut self, element: Id) -> bool {
        self.decorated.insert(element)
    }

    pub(crate) fn reaches(&mut self, element: Id) {
        for waiting in &mut self.waiting {
            waiting.elements.remove(&element);
        }
    }

    pub(crate) fn paint(
        &mut self,
        source: Id,
        scope: TextScope<'_, Id>,
        decorators: &Decorators<'_, Id>,
        commands: &mut Vec<PaintCmd>,
    ) -> bool {
        if let Some(group) = self.frame.group_of(source, OwnText::BeforeChildren) {
            self.paint_group(group, scope, decorators, commands);
        }
        self.frame.prepared_sources.contains(&source)
    }

    pub(crate) fn paint_own_text(
        &mut self,
        element: Id,
        place: OwnText,
        scope: TextScope<'_, Id>,
        decorators: &Decorators<'_, Id>,
        commands: &mut Vec<PaintCmd>,
    ) {
        let Some(group) = self.frame.group_of(element, place) else {
            return;
        };
        let first_waiting = self.first_waiting(group);
        let prepared = &self.frame.prepared_groups[group];
        let painted = self
            .groups
            .entry(group)
            .or_insert_with(|| PaintedGroup::new(prepared));
        for &index in painted.of_source.get(&element).into_iter().flatten() {
            let command = &prepared[index];
            let is_due = command.own_text == place && !painted.is_painted[index];
            if !is_due || !scope.holds(&command.owners) {
                continue;
            }
            if first_waiting.is_some_and(|line| command.line_y > line - 0.5) {
                painted.is_held = true;
                continue;
            }
            painted.is_painted[index] = true;
            emit_command(&self.overflow, command, decorators, commands);
        }
    }

    fn first_waiting(&mut self, group: usize) -> Option<f32> {
        self.waiting
            .iter_mut()
            .filter(|waiting| waiting.groups.contains(&group))
            .filter_map(WaitingBoxes::first_line)
            .min_by(f32::total_cmp)
    }

    pub(crate) fn hold_lines_of(&mut self, sources: &[Id], elements: Vec<(Id, f32)>) -> bool {
        if elements.is_empty() {
            return false;
        }
        let mut groups = Vec::new();
        for group in (sources.iter()).flat_map(|source| self.frame.groups_of(*source)) {
            if !groups.contains(&group) {
                groups.push(group);
            }
        }
        self.waiting.push(WaitingBoxes::new(groups, elements));
        true
    }

    pub(crate) fn paint_held_lines(
        &mut self,
        scope: TextScope<'_, Id>,
        decorators: &Decorators<'_, Id>,
        commands: &mut Vec<PaintCmd>,
    ) {
        let groups = self
            .waiting
            .pop()
            .map_or_else(Vec::new, |waiting| waiting.groups);
        for group in groups {
            if self
                .groups
                .get(&group)
                .is_some_and(|painted| painted.is_held)
            {
                self.paint_group(group, scope, decorators, commands);
            }
        }
    }

    fn paint_group(
        &mut self,
        group: usize,
        scope: TextScope<'_, Id>,
        decorators: &Decorators<'_, Id>,
        commands: &mut Vec<PaintCmd>,
    ) {
        let first_waiting = self.first_waiting(group);
        let prepared = &self.frame.prepared_groups[group];
        let painted = self
            .groups
            .entry(group)
            .or_insert_with(|| PaintedGroup::new(prepared));
        painted.is_held = false;
        let owned = scope
            .inline_owner
            .map(|owner| painted.of_owner.get(&owner).map_or(&[][..], Vec::as_slice));
        let count = owned.map_or(prepared.len(), <[usize]>::len);
        let start = painted
            .passed
            .get(&scope.inline_owner)
            .copied()
            .unwrap_or(0);
        let mut passed = start;
        for position in start..count {
            let index = owned.map_or(position, |owned| owned[position]);
            let command = &prepared[index];
            if first_waiting.is_some_and(|line| command.line_y > line - 0.5) {
                painted.is_held = true;
                if painted.in_line_order {
                    break;
                }
                continue;
            }
            if passed == position {
                passed += 1;
            }
            if !painted.is_painted[index] && scope.holds(&command.owners) {
                painted.is_painted[index] = true;
                emit_command(&self.overflow, command, decorators, commands);
            }
        }
        painted.passed.insert(scope.inline_owner, passed);
    }
}

fn emit_command<Id: Copy + Eq + Hash>(
    overflow: &OverflowPaint<Id>,
    command: &PreparedCommand<Id>,
    decorators: &Decorators<'_, Id>,
    commands: &mut Vec<PaintCmd>,
) {
    let mut shown = command.clone();
    if let Some(keep) = command
        .overflow
        .as_ref()
        .and_then(|ink| overflow.cut(ink.line))
        && !shown.keep_overflow_ink(keep)
    {
        return;
    }
    shown.emit(decorators, commands);
}

impl<Id: Copy + Eq + Hash> TextFrame<Id> {
    pub(super) fn group_of(&self, source: Id, place: OwnText) -> Option<usize> {
        self.source_groups.get(&(source, place)).copied()
    }

    pub(super) fn groups_of(&self, source: Id) -> impl Iterator<Item = usize> + '_ {
        let places = OwnText::PLACES.into_iter();
        places.filter_map(move |place| self.group_of(source, place))
    }
}

impl<Id: Copy + Eq + Hash> TextScope<'_, Id> {
    fn holds(&self, owners: &[Id]) -> bool {
        self.inline_owner
            .is_none_or(|owner| owners.contains(&owner))
            && !self
                .stacking_roots
                .is_some_and(|roots| owners.iter().any(|owner| roots.contains(owner)))
    }
}

impl<Id: Copy + Eq + Hash> PaintedGroup<Id> {
    fn new(prepared: &[PreparedCommand<Id>]) -> Self {
        let mut of_owner = HashMap::<_, Vec<_>>::new();
        let mut of_source = HashMap::<_, Vec<_>>::new();
        for (index, command) in prepared.iter().enumerate() {
            of_source.entry(command.source).or_default().push(index);
            for owner in &command.owners {
                of_owner.entry(*owner).or_default().push(index);
            }
        }
        Self {
            is_painted: vec![false; prepared.len()],
            in_line_order: prepared.is_sorted_by(|above, below| above.line_y <= below.line_y),
            is_held: false,
            of_owner,
            of_source,
            passed: HashMap::new(),
        }
    }
}

impl<Id: Copy + Eq + Hash> WaitingBoxes<Id> {
    fn new(groups: Vec<usize>, mut lines: Vec<(Id, f32)>) -> Self {
        let elements = lines.iter().map(|(element, _)| *element).collect();
        lines.sort_by(|(_, above), (_, below)| below.total_cmp(above));
        Self {
            groups,
            lines,
            elements,
        }
    }

    fn first_line(&mut self) -> Option<f32> {
        while let Some((element, line)) = self.lines.last() {
            if self.elements.contains(element) {
                return Some(*line);
            }
            self.lines.pop();
        }
        None
    }
}

impl TextSystem {
    pub(crate) fn place_all<D>(
        &mut self,
        dom: &D,
        styles: &StylePlane<D::NodeId>,
        fragments: &LiveryLayout<D::NodeId>,
    ) -> TextFrame<D::NodeId>
    where
        D: LayoutDom,
        D::NodeId: Copy + Eq + Hash,
    {
        let mut frame = TextFrame::default();
        let mut waiting = vec![dom.document()];
        while let Some(node) = waiting.pop() {
            if dom.kind(node) == NodeKind::Element {
                let Some(style) = styles
                    .get(node)
                    .filter(|style| style.display != Display::None)
                else {
                    continue;
                };
                self.prepare_inline_children(&mut frame, dom, styles, fragments, node, style);
            }
            let children = waiting.len();
            waiting.extend(dom.flat_children(node));
            waiting[children..].reverse();
        }
        frame
    }
}
