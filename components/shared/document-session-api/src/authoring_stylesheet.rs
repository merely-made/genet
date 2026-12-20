use std::ops::Range;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct AuthorStylesheetKey {
    pub sheet_id: u64,
    pub owner_node: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StylesheetDraftProblem {
    pub bytes: Range<usize>,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StylesheetEditRefusal {
    Unsupported,
    MissingSheet,
    InvalidDraft(Vec<StylesheetDraftProblem>),
}

pub trait AuthorStylesheetEditing {
    fn replace_author_stylesheet(
        &mut self,
        key: AuthorStylesheetKey,
        draft: &str,
    ) -> Result<bool, StylesheetEditRefusal>;
}
