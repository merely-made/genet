use serde::{Deserialize, Serialize};

use super::{DocumentA11yCount, DocumentA11yNodeId};

/// The other nodes a node names. Each of them is in the same projection.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DocumentA11yRelations {
    pub controls: Vec<DocumentA11yNodeId>,
    pub labelled_by: Vec<DocumentA11yNodeId>,
    pub described_by: Vec<DocumentA11yNodeId>,
    pub details: Vec<DocumentA11yNodeId>,
    pub flows_to: Vec<DocumentA11yNodeId>,
    pub error_messages: Vec<DocumentA11yNodeId>,
    pub active_descendant: Option<DocumentA11yNodeId>,
}

/// Where a node stands among its kind, counted from one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DocumentA11ySet {
    /// How deep it lies in its tree. A heading has its level in its role.
    pub level: Option<u32>,
    pub position: Option<u32>,
    /// How many there are in the set it is one of.
    pub size: Option<DocumentA11yCount>,
    /// How many there are in the set it holds.
    pub holds: Option<DocumentA11yCount>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocumentA11yInvalid {
    True,
    Grammar,
    Spelling,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocumentA11yCurrent {
    True,
    Page,
    Step,
    Location,
    Date,
    Time,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocumentA11yAutoComplete {
    Inline,
    List,
    Both,
}
