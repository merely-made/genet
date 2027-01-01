use std::cell::Ref;

use genet_document_resources::StylesheetOwner;
use genet_livery::AuthorStylesheet;
use livery::stylesheet::{RuleEdit, RuleMutationError, Stylesheet};
use script_runtime_api::{
    StyleSheetFacts, StyleSheetHandler, StyleSheetKey, StyleSheetOutcome,
};

use super::*;

pub(super) struct LiveryStyleSheets {
    pub(super) state: Rc<RefCell<LiveryState>>,
    pub(super) host: Weak<RefCell<HostState>>,
}

impl LiveryStyleSheets {
    fn synchronize(&self) {
        if let Some(host) = self.host.upgrade() {
            synchronize_live_styles(&host.borrow(), &mut self.state.borrow_mut());
        }
    }

    /// The styles as the page has them now.
    fn styles(&self) -> Ref<'_, StyleSet> {
        self.synchronize();
        Ref::map(self.state.borrow(), |state| &state.styles)
    }

    /// Changes a sheet. The page is styled anew only when the sheet counts in it.
    fn change<T>(&self, change: impl FnOnce(&mut StyleSet) -> T) -> T {
        self.synchronize();
        let mut state = self.state.borrow_mut();
        let generation = state.styles.generation();
        let result = change(&mut state.styles);
        if state.styles.generation() != generation {
            state.session.invalidate();
            state.invalidate_frame();
        }
        result
    }

    /// Has the sheet loaded that the rule at the place asks for, if a script has just inserted an
    /// import there. Its element hears how that went.
    fn load_import(&self, sheet: StyleSheetKey, index: usize) {
        let owner = {
            let state = &mut *self.state.borrow_mut();
            let wanted = state.styles.wanted_import(sheet, index);
            let Some((live, wanted)) = state.live_sheets.as_mut().zip(wanted) else {
                return;
            };
            let sheets = &mut live.acquisition;
            sheets.add_import(wanted.owner, wanted.place, wanted.rule, &wanted.address);
            NodeId::from_raw(wanted.owner)
        };
        if let Some(host) = self.host.upgrade() {
            host.borrow_mut().dom.note_changed_style_owner(owner);
        }
    }
}

impl StyleSheetHandler for LiveryStyleSheets {
    fn sheets_in(&self, root: u64) -> Vec<StyleSheetKey> {
        let styles = self.styles();
        let Some(host) = self.host.upgrade() else {
            return Vec::new();
        };
        let (host, root) = (host.borrow(), NodeId::from_raw(root));
        let shadow_root = |owner| host.dom.containing_shadow_root_of(NodeId::from_raw(owner));
        let stands_there = |sheet: &&AuthorStylesheet| {
            let around = sheet.owner_node().and_then(shadow_root);
            around.unwrap_or_else(|| host.dom.document()) == root
        };
        let sheets = styles.document_sheets().filter(stands_there);
        sheets.map(AuthorStylesheet::key).collect()
    }

    fn sheet_of(&self, owner: u64) -> Option<StyleSheetKey> {
        let styles = self.styles();
        let mut sheets = styles.document_sheets();
        let owned = sheets.find(|sheet| sheet.owner_node() == Some(owner));
        owned.map(AuthorStylesheet::key)
    }

    fn facts(&self, key: StyleSheetKey) -> Option<StyleSheetFacts> {
        let styles = self.styles();
        let sheet = styles.sheet(key)?;
        Some(StyleSheetFacts {
            owner: sheet
                .owner_node()
                .filter(|_| sheet.owner() != StylesheetOwner::Imported),
            address: sheet
                .requested_url()
                .filter(|_| sheet.owner() != StylesheetOwner::Inline)
                .map(str::to_owned),
            media: styles.cssom_sheet_media(key).unwrap_or_default(),
            is_disabled: sheet.is_disabled(),
            is_attached: styles
                .author_sheets()
                .iter()
                .any(|sheet| sheet.key() == key),
        })
    }

    fn outcome(&self, owner: u64) -> Option<StyleSheetOutcome> {
        self.synchronize();
        let state = self.state.borrow();
        let live = state.live_sheets.as_ref();
        let has_failed = live.is_some_and(|live| live.resources.has_failed_sheet(owner));
        let mut sheets = state.styles.document_sheets();
        let sheet = sheets.find(|sheet| sheet.owner_node() == Some(owner));
        (has_failed || sheet.is_some()).then(|| StyleSheetOutcome {
            is_loaded: !has_failed,
            was_asked_for: has_failed || sheet.is_some_and(AuthorStylesheet::was_asked_for),
        })
    }

    fn set_media(&self, sheet: StyleSheetKey, media: &str) {
        self.change(|styles| styles.set_cssom_sheet_media(sheet, media));
    }

    fn set_disabled(&self, sheet: StyleSheetKey, disabled: bool) {
        self.change(|styles| styles.set_cssom_sheet_disabled(sheet, disabled));
    }

    fn read(&self, sheet: StyleSheetKey, read: &mut dyn FnMut(&Stylesheet)) {
        if let Some(sheet) = self.styles().sheet(sheet) {
            read(sheet);
        }
    }

    fn imported_by(&self, sheet: StyleSheetKey, rule: usize) -> Option<StyleSheetKey> {
        self.styles().cssom_imported_sheet(sheet, rule)
    }

    fn insert_rule(
        &self,
        sheet: StyleSheetKey,
        group: &[usize],
        rule: &str,
        index: usize,
    ) -> Result<(), RuleMutationError> {
        let place = self.change(|styles| styles.insert_cssom_rule(sheet, group, rule, index))?;
        if group.is_empty() {
            self.load_import(sheet, place);
        }
        Ok(())
    }

    fn delete_rule(
        &self,
        sheet: StyleSheetKey,
        group: &[usize],
        index: usize,
    ) -> Result<(), RuleMutationError> {
        self.change(|styles| styles.delete_cssom_rule(sheet, group, index))
    }

    fn take_rule(
        &self,
        sheet: StyleSheetKey,
        group: &[usize],
        index: usize,
    ) -> Result<StyleSheetKey, RuleMutationError> {
        self.change(|styles| styles.take_cssom_rule(sheet, group, index))
    }

    fn edit_rule(&self, sheet: StyleSheetKey, path: &[usize], edit: RuleEdit<'_>) -> bool {
        self.change(|styles| styles.edit_cssom_rule(sheet, path, edit))
    }

    fn hold(&self, sheet: StyleSheetKey) {
        self.state.borrow_mut().styles.hold_sheet(sheet);
    }

    fn release(&self, sheet: StyleSheetKey) {
        self.state.borrow_mut().styles.release_sheet(sheet);
    }
}
