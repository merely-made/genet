use std::rc::Rc;

use crate::{NativeErrorKind, RealmId};

pub type ModuleId = u64;

pub type ScriptOrigin = u64;

pub type ImportToken = u64;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScriptSource<'a> {
    pub text: &'a str,
    pub url: Option<&'a str>,
    pub origin: Option<ScriptOrigin>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ImportPhase {
    #[default]
    Evaluation,
    Source,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct ImportRequest {
    pub specifier: String,
    pub attributes: Vec<(String, String)>,
    pub phase: ImportPhase,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportCall {
    pub token: ImportToken,
    pub realm: RealmId,
    pub origin: Option<ScriptOrigin>,
    pub request: ImportRequest,
}

pub enum ImportAnswer<V> {
    Later,
    Module(ModuleId),
    Throw(V),
    Fail(NativeErrorKind, String),
}

pub type ImportHandler<V> = Rc<dyn Fn(ImportCall) -> ImportAnswer<V>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportTarget {
    Binding(ModuleId, String),
    Namespace(ModuleId),
    Source(ModuleId),
    Missing,
    Ambiguous,
}

pub enum ModuleError<V> {
    Unsupported,
    NoSuchModule(ModuleId),
    NoSuchRequest(usize),
    NoSuchImport(ImportToken),
    Engine(String),
    Unparsed(V),
    Thrown(V),
}

impl<V> ModuleError<V> {
    pub fn before_running(self) -> Self {
        match self {
            Self::Thrown(error) => Self::Unparsed(error),
            other => other,
        }
    }
}

impl<V> core::fmt::Display for ModuleError<V> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Unsupported => write!(f, "this backend has no modules"),
            Self::NoSuchModule(id) => write!(f, "no such module: {id}"),
            Self::NoSuchRequest(index) => write!(f, "no such module request: {index}"),
            Self::NoSuchImport(token) => write!(f, "no such import: {token}"),
            Self::Engine(message) => write!(f, "engine error: {message}"),
            Self::Unparsed(_) => write!(f, "the script does not parse"),
            Self::Thrown(_) => write!(f, "the script threw"),
        }
    }
}

impl<V> core::fmt::Debug for ModuleError<V> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "ModuleError({self})")
    }
}
