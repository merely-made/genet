mod fetch;

pub mod browsing_context;
pub mod frame_policy;

pub mod href;

#[cfg(feature = "scripted")]
pub use genet_scripted::{
    LiveryScriptedDocument, LiveryScriptedDocument as ScriptedDocument,
    ResourceFetcher as ScriptResourceFetcher, ScriptWake, ScriptWakeEvent, ScriptedEngine,
};

pub mod engines;

pub use browsing_context::{
    ActiveDocument, BrowsingContext, BrowsingContextId, BrowsingContextTree, FrameAttributes,
    FrameLoading, HistoryEntry, Origin, SandboxFlags, SessionHistory,
};
#[cfg(feature = "livery")]
pub use engines::{
    AuthoredDispatchRefusal, AuthoredDocumentCallback, DeferredDocumentWork,
    LiveryDocumentSession, LiveryHostLayer, LiveryHostLayerFn, LiveryResourcePreparation,
    LiverySessionEngine, NestedScrollPaint, RootScrollPaint,
};
#[cfg(feature = "livery")]
pub use genet_livery::phase;
#[cfg(feature = "scripted")]
pub use engines::{AuthoredScriptedCallback, DeferredDomWork, ScriptedDocumentSession, ScriptedSessionEngine};
pub use fetch::{LocalFetcher, LocalFetcherWith, ResourceFetchPolicy};
pub use frame_policy::{CrossOriginIsolation, DocumentAccess, EmbedderPolicy, OpenerPolicy};
pub use genet_host_api::ResourceFetcher;
pub use href::resolve_href;
