use crate::{
    DocumentA11yAction, DocumentA11yClickTarget, DocumentA11yNodeId, DocumentA11yProjection,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentIssue {
    TargetChanged,
    ContentChanged,
    ActionUnavailable(String),
    GeometryPending,
    Failed(String),
}

impl DocumentA11yProjection {
    pub fn validate_click(
        &self,
        revision: u64,
        target: DocumentA11yNodeId,
    ) -> Result<(), DocumentIssue> {
        if self.revision() != revision {
            return Err(DocumentIssue::TargetChanged);
        }
        let node = self.node(target).ok_or(DocumentIssue::TargetChanged)?;
        if !node.actions.contains(&DocumentA11yAction::Click) {
            return Err(DocumentIssue::ActionUnavailable(
                "target does not advertise Click".into(),
            ));
        }
        Ok(())
    }
}

impl DocumentA11yClickTarget {
    pub fn checked(self, revision: u64) -> Result<Self, DocumentIssue> {
        if self.revision != revision {
            return Err(DocumentIssue::TargetChanged);
        }
        if !self.point.x.is_finite() || !self.point.y.is_finite() {
            return Err(DocumentIssue::Failed("non-finite click point".into()));
        }
        Ok(self)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectionField {
    Headings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectionLimit {
    IncompleteSource,
    FieldNotExposed,
}

impl InspectionLimit {
    pub const fn detail(self) -> &'static str {
        match self {
            Self::IncompleteSource => "The reader expects more source content.",
            Self::FieldNotExposed => "This reader does not expose the requested field.",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Coverage<T> {
    Complete(T),
    Partial(T, InspectionLimit),
    Unavailable(InspectionLimit),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inspection {
    Headings {
        revision: u64,
        coverage: Coverage<Vec<Heading>>,
    },
}

impl Inspection {
    pub const fn field(&self) -> InspectionField {
        match self {
            Self::Headings { .. } => InspectionField::Headings,
        }
    }

    pub const fn revision(&self) -> u64 {
        match self {
            Self::Headings { revision, .. } => *revision,
        }
    }
}
