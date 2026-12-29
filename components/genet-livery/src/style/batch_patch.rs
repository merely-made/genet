use super::*;

#[derive(Clone)]
struct Entry {
    values: ComputedValues,
    custom: Option<CustomProperties>,
    inline_diagnostics: Option<Vec<DeclarationError>>,
    hint_diagnostics: Option<Vec<PresentationalHintDiagnostic>>,
    legacy_alignment: Option<LegacyDescendantAlignment>,
    explicit_inheritance: bool,
    own_display: Option<own_display::Adjustment>,
    needed_lengths: Option<MissingLengths>,
    first_letter: Option<FirstLetterCascade>,
    marker: Option<String>,
}

struct Measuring<'a, Id> {
    text: &'a mut crate::TextSystem,
    viewport: ViewportSizes,
    declarers: HashMap<Id, ComputedValues>,
}

impl<'a, Id> Measuring<'a, Id> {
    fn new(text: &'a mut crate::TextSystem, viewport: ViewportSizes) -> Self {
        Self {
            text,
            viewport,
            declarers: HashMap::new(),
        }
    }
}

type GeneratedKey<Id> = (Id, buckram::PseudoElement);

enum Change {
    None,
    Paint,
    Insets,
}

#[derive(Clone)]
pub(crate) struct StylePatch<Id> {
    entries: Vec<(Id, Option<Entry>)>,
    generated: Vec<(GeneratedKey<Id>, Option<(ComputedValues, String)>)>,
    viewport_overflow: Option<Option<ViewportOverflow<Id>>>,
    focused_editors: Option<HashSet<Id>>,
    pub(crate) moved: Option<Id>,
}

impl<Id> Default for StylePatch<Id> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            generated: Vec::new(),
            viewport_overflow: None,
            focused_editors: None,
            moved: None,
        }
    }
}

impl<Id> StylePatch<Id> {
    /// How many styles the patch changes.
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
            + self.generated.len()
            + usize::from(self.viewport_overflow.is_some())
            + usize::from(self.focused_editors.is_some())
    }
}

impl<Id: Copy + Eq + Hash> StylePlane<Id> {
    #[expect(
        clippy::too_many_arguments,
        reason = "both planes, the batch's node sets and the resolve inputs"
    )]
    pub(crate) fn scroll_batch_patch<D: LayoutDom<NodeId = Id>>(
        &self,
        cascade: &Self,
        restyled: &HashSet<Id>,
        entered: &HashSet<Id>,
        left: &HashSet<Id>,
        dom: &D,
        text: &mut crate::TextSystem,
        viewport: ViewportSizes,
    ) -> Option<StylePatch<Id>> {
        if self.color_context != cascade.color_context || self.top_layer != cascade.top_layer {
            return None;
        }
        let mut measuring = Measuring::new(text, viewport);
        let kept = |id: &Id| !entered.contains(id) && !left.contains(id);
        let nodes = restyled
            .iter()
            .chain(entered)
            .chain(left)
            .copied()
            .collect::<HashSet<_>>();
        let mut moved = None;
        let mut entries = Vec::new();
        for id in &nodes {
            let new = match cascade.values.get(id) {
                Some(values) => Some(cascade.resolved_entry(*id, values, &mut measuring)?),
                None => None,
            };
            let old = self.values.get(id);
            match (old, &new) {
                (None, None) => continue,
                _ if !kept(id) => {},
                (Some(_), None) if !dom.is_live(*id) => {},
                (Some(old), Some(new)) => match self.classify(*id, old, new)? {
                    Change::None => continue,
                    Change::Paint => {},
                    Change::Insets => {
                        if moved.replace(*id).is_some() {
                            return None;
                        }
                    },
                },
                _ => return None,
            }
            entries.push((*id, new));
        }

        let mut previous_generated = self
            .generated
            .iter()
            .filter(|((owner, _), _)| nodes.contains(owner))
            .collect::<HashMap<_, _>>();
        let mut generated = Vec::new();
        for (key, (style, content)) in &cascade.generated {
            if !nodes.contains(&key.0) {
                continue;
            }
            let style = cascade.measured_style((key.0, Some(key.1)), style, &mut measuring);
            let entry = (style, content.clone());
            let previous = previous_generated.remove(key);
            if kept(&key.0) {
                match previous {
                    Some(previous) if *previous == entry => continue,
                    Some(previous) if self.keeps_generated(previous, &entry) => {},
                    _ => return None,
                }
            }
            generated.push((*key, Some(entry)));
        }
        for (key, _) in previous_generated {
            if kept(&key.0) && dom.is_live(key.0) {
                return None;
            }
            generated.push((*key, None));
        }
        Some(StylePatch {
            entries,
            generated,
            viewport_overflow: self.viewport_overflow_after(cascade),
            focused_editors: self.editing_focus_after(cascade),
            moved,
        })
    }

    /// Everything that moved `self` to the resolved `cascade`, and the nodes
    /// whose change reaches layout. `None` when a value needs a container.
    pub(crate) fn changed_patch(
        &self,
        cascade: &Self,
        restyled: &HashSet<Id>,
        structural: bool,
        text: &mut crate::TextSystem,
        viewport: ViewportSizes,
    ) -> Option<(StylePatch<Id>, HashSet<Id>)> {
        if self.color_context != cascade.color_context || self.top_layer != cascade.top_layer {
            return None;
        }
        let mut measuring = Measuring::new(text, viewport);
        let mut nodes = restyled.clone();
        if structural {
            let entered = cascade
                .values
                .keys()
                .filter(|id| !self.values.contains_key(id));
            let left = self
                .values
                .keys()
                .filter(|id| !cascade.values.contains_key(id));
            nodes.extend(entered.chain(left).copied());
        }
        let mut entries = Vec::new();
        let mut reached = HashSet::new();
        for id in &nodes {
            let new = match cascade.values.get(id) {
                Some(values) => Some(cascade.resolved_entry(*id, values, &mut measuring)?),
                None => None,
            };
            match (self.values.get(id), &new) {
                (None, None) => continue,
                (Some(old), Some(new)) => match self.classify(*id, old, new) {
                    Some(Change::None) => continue,
                    Some(Change::Paint) => {},
                    Some(Change::Insets) | None => {
                        reached.insert(*id);
                    },
                },
                (None, Some(_)) => {
                    reached.insert(*id);
                },
                (Some(_), None) => {},
            }
            entries.push((*id, new));
        }
        let mut previous_generated = self
            .generated
            .iter()
            .filter(|((owner, _), _)| nodes.contains(owner))
            .collect::<HashMap<_, _>>();
        let mut generated = Vec::new();
        for (key, (style, content)) in &cascade.generated {
            if !nodes.contains(&key.0) {
                continue;
            }
            let style = cascade.measured_style((key.0, Some(key.1)), style, &mut measuring);
            let entry = (style, content.clone());
            let previous = previous_generated.remove(key);
            if previous == Some(&entry) {
                continue;
            }
            if !previous.is_some_and(|previous| self.keeps_generated(previous, &entry)) {
                reached.insert(key.0);
            }
            generated.push((*key, Some(entry)));
        }
        for (key, _) in previous_generated {
            if cascade.values.contains_key(&key.0) {
                reached.insert(key.0);
            }
            generated.push((*key, None));
        }
        let patch = StylePatch {
            entries,
            generated,
            viewport_overflow: self.viewport_overflow_after(cascade),
            focused_editors: self.editing_focus_after(cascade),
            moved: None,
        };
        Some((patch, reached))
    }

    pub(crate) fn swap_patch(&mut self, patch: &mut StylePatch<Id>) {
        self.invalidate_used_colors();
        if let Some(record) = &mut patch.viewport_overflow {
            std::mem::swap(record, &mut self.viewport_overflow);
        }
        if let Some(record) = &mut patch.focused_editors {
            std::mem::swap(record, &mut self.focused_editors);
        }
        for (id, entry) in &mut patch.entries {
            let previous = self.take_entry(*id);
            if let Some(entry) = entry.take() {
                self.put_entry(*id, entry);
            }
            *entry = previous;
        }
        for (key, entry) in &mut patch.generated {
            let previous = self.generated.remove(key);
            if let Some(entry) = entry.take() {
                self.generated.insert(*key, entry);
            }
            *entry = previous;
        }
    }

    fn keeps_generated(
        &self,
        previous: &(ComputedValues, String),
        current: &(ComputedValues, String),
    ) -> bool {
        repaints::keeps_generated(previous, current, !self.first_letter.is_empty())
    }

    fn classify(&self, id: Id, old: &ComputedValues, new: &Entry) -> Option<Change> {
        if self.custom.get(&id) != new.custom.as_ref()
            || self.inline_diagnostics.get(&id) != new.inline_diagnostics.as_ref()
            || self.presentational_hint_diagnostics.get(&id) != new.hint_diagnostics.as_ref()
            || self.legacy_descendant_alignment.get(&id) != new.legacy_alignment.as_ref()
            || self.explicit_inheritance.contains(&id) != new.explicit_inheritance
            || self.own_display.get(&id) != new.own_display.as_ref()
            || self.first_letter.get(&id) != new.first_letter.as_ref()
            || self.markers.get(&id) != new.marker.as_ref()
        {
            return None;
        }
        let current = &new.values;
        if current == old {
            return Some(Change::None);
        }
        let has_first_letters = !self.first_letter.is_empty();
        let mut normalized = repaints::repainted(old, current, has_first_letters);
        if normalized == *current {
            return Some(Change::Paint);
        }
        normalized.top = current.top;
        normalized.right = current.right;
        normalized.bottom = current.bottom;
        normalized.left = current.left;
        (normalized == *current && matches!(current.position, Position::Absolute | Position::Fixed))
            .then_some(Change::Insets)
    }

    fn resolved_entry(
        &self,
        id: Id,
        values: &ComputedValues,
        measuring: &mut Measuring<'_, Id>,
    ) -> Option<Entry> {
        if self.waits_for_containers_at(id) {
            return None;
        }
        Some(Entry {
            values: self.measured_style((id, None), values, measuring),
            custom: self.custom.get(&id).cloned(),
            inline_diagnostics: self.inline_diagnostics.get(&id).cloned(),
            hint_diagnostics: self.presentational_hint_diagnostics.get(&id).cloned(),
            legacy_alignment: self.legacy_descendant_alignment.get(&id).copied(),
            explicit_inheritance: self.explicit_inheritance.contains(&id),
            own_display: self.own_display.get(&id).copied(),
            needed_lengths: self.needed_lengths.get(&id).copied(),
            first_letter: self.first_letter.get(&id).cloned(),
            marker: self.markers.get(&id).cloned(),
        })
    }

    fn measured_style(
        &self,
        target: StyleTarget<Id>,
        style: &ComputedValues,
        measuring: &mut Measuring<'_, Id>,
    ) -> ComputedValues {
        let mut style = style.clone();
        let (id, pseudo) = target;
        if !self.waits_for_fonts_at(id) {
            return style;
        }
        let Measuring {
            text,
            viewport,
            declarers,
        } = measuring;
        let root = match pseudo {
            None => self.root_for(id),
            Some(_) => lengths::Root::Other(self.root_style()),
        };
        lengths::measure(&mut style, root, *viewport, text);
        for (property, declarer) in self.ancestor_lengths_of(target) {
            if !declarers.contains_key(declarer) {
                let Some(mut declared) = self.values.get(declarer).cloned() else {
                    continue;
                };
                lengths::measure(&mut declared, self.root_for(*declarer), *viewport, text);
                declarers.insert(*declarer, declared);
            }
            style.copy_property_from(*property, &declarers[declarer]);
        }
        style
    }

    fn take_entry(&mut self, id: Id) -> Option<Entry> {
        let values = self.values.remove(&id);
        let entry = Entry {
            values: values?,
            custom: self.custom.remove(&id),
            inline_diagnostics: self.inline_diagnostics.remove(&id),
            hint_diagnostics: self.presentational_hint_diagnostics.remove(&id),
            legacy_alignment: self.legacy_descendant_alignment.remove(&id),
            explicit_inheritance: self.explicit_inheritance.remove(&id),
            own_display: self.own_display.remove(&id),
            needed_lengths: self.needed_lengths.remove(&id),
            first_letter: self.first_letter.remove(&id),
            marker: self.markers.remove(&id),
        };
        Some(entry)
    }

    fn put_entry(&mut self, id: Id, entry: Entry) {
        self.values.insert(id, entry.values);
        if let Some(custom) = entry.custom {
            self.custom.insert(id, custom);
        }
        if let Some(diagnostics) = entry.inline_diagnostics {
            self.inline_diagnostics.insert(id, diagnostics);
        }
        if let Some(diagnostics) = entry.hint_diagnostics {
            self.presentational_hint_diagnostics.insert(id, diagnostics);
        }
        if let Some(alignment) = entry.legacy_alignment {
            self.legacy_descendant_alignment.insert(id, alignment);
        }
        if entry.explicit_inheritance {
            self.explicit_inheritance.insert(id);
        }
        self.keep_own_display(id, entry.own_display);
        if let Some(needed) = entry.needed_lengths {
            self.needed_lengths.insert(id, needed);
        }
        if let Some(first_letter) = entry.first_letter {
            self.first_letter.insert(id, first_letter);
        }
        if let Some(marker) = entry.marker {
            self.markers.insert(id, marker);
        }
    }
}
