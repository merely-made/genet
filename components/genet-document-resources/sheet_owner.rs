use std::collections::HashMap;

use livery::stylesheet::ImportRule;

/// What the loader keeps about each element that brings in a sheet.
#[derive(Default)]
pub(crate) struct SheetOwners(HashMap<u64, SheetOwner>);

#[derive(Default)]
struct SheetOwner {
    /// The address that the page stood for when the element was read. A page that gets another one
    /// later keeps its sheets.
    base: Option<String>,
    version: u64,
    added_imports: Vec<AddedImport>,
}

struct AddedImport {
    place: Vec<usize>,
    rule: ImportRule,
}

impl SheetOwners {
    /// The base address for the element's sheet: `present` for an element that wasn't read before.
    pub(crate) fn base<'a>(&'a self, owner: u64, present: Option<&'a str>) -> Option<&'a str> {
        self.0
            .get(&owner)
            .map_or(present, |owner| owner.base.as_deref())
    }

    /// How often the element was read again.
    pub(crate) fn version(&self, owner: u64) -> u64 {
        self.0.get(&owner).map_or(0, |owner| owner.version)
    }

    /// The imports that scripts have inserted into one of the element's sheets. `place` says for
    /// each sheet on the way to it which of its imports leads on.
    pub(crate) fn added_imports<'a>(
        &'a self,
        owner: u64,
        place: &'a [usize],
    ) -> impl Iterator<Item = &'a ImportRule> {
        let added = self.0.get(&owner).map(|owner| &owner.added_imports);
        let there = added.into_iter().flatten();
        there
            .filter(move |added| added.place == place)
            .map(|added| &added.rule)
    }

    pub(crate) fn add_import(&mut self, owner: u64, place: Vec<usize>, rule: ImportRule) {
        if let Some(owner) = self.0.get_mut(&owner) {
            owner.added_imports.push(AddedImport { place, rule });
        }
    }

    /// Reads an element again: from now on its sheets are other ones.
    pub(crate) fn renew(&mut self, owner: u64, base: Option<&str>) {
        if let Some(owner) = self.0.get_mut(&owner) {
            *owner = SheetOwner {
                base: base.map(str::to_owned),
                version: owner.version + 1,
                added_imports: Vec::new(),
            };
        }
    }

    /// Keeps the elements that are there, and adds the new ones.
    pub(crate) fn follow(&mut self, present: impl Iterator<Item = u64>, base: Option<&str>) {
        let mut before = std::mem::take(&mut self.0);
        self.0.extend(present.map(|id| {
            let owner = before.remove(&id).unwrap_or_else(|| SheetOwner {
                base: base.map(str::to_owned),
                ..SheetOwner::default()
            });
            (id, owner)
        }));
    }
}
