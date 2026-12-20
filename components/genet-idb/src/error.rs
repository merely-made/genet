use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Error {
    Constraint,
    Data,
    InvalidAccess,
    InvalidState,
    NotFound,
    ReadOnly,
    Syntax,
    TransactionInactive,
    Version,
    Abort,
    Quota,
    Backend(String),
}

impl Error {
    pub fn name(&self) -> &'static str {
        match self {
            Error::Constraint => "ConstraintError",
            Error::Data => "DataError",
            Error::InvalidAccess => "InvalidAccessError",
            Error::InvalidState => "InvalidStateError",
            Error::NotFound => "NotFoundError",
            Error::ReadOnly => "ReadOnlyError",
            Error::Syntax => "SyntaxError",
            Error::TransactionInactive => "TransactionInactiveError",
            Error::Version => "VersionError",
            Error::Abort => "AbortError",
            Error::Quota => "QuotaExceededError",
            Error::Backend(_) => "UnknownError",
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Backend(detail) => write!(f, "UnknownError: {detail}"),
            other => f.write_str(other.name()),
        }
    }
}

impl std::error::Error for Error {}
