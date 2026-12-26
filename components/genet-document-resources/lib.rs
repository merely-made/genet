#![deny(unsafe_code)]

use std::collections::{HashMap, HashSet};

pub use genet_host_api::{Destination, ResourceFetcher, ResourceResponse};
use layout_dom_api::{DomMutation, LayoutDom, LocalName, Namespace};

mod request_options;
mod stylesheet_owner;
mod stylesheet_urls;
use stylesheet_owner::{InlineStylesheet, inline_stylesheet, stylesheet_link};
use stylesheet_urls::stylesheet_urls;

type ByteFetcher<'a> = dyn FnMut(&str) -> Option<Vec<u8>> + 'a;
type ResponseFetcher<'a> = dyn FnMut(&str, Destination) -> Option<ResourceResponse> + 'a;
type Asked = (String, Destination);
type Answers = HashMap<Asked, Option<ResourceResponse>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StylesheetOwner {
    Inline,
    Linked,
    Imported,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedImportRule {
    pub authored_url: String,
    pub resolved_url: String,
    /// `cross-origin()`, `integrity()` and `referrer-policy()` as written beside the address.
    pub request_options: String,
    pub media: Option<String>,
    pub child_sheet_id: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StylesheetImportParent {
    pub sheet_id: u64,
    pub import_index: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedStylesheet {
    pub sheet_id: u64,
    pub owner: StylesheetOwner,
    pub owner_node: Option<u64>,
    pub source_url: Option<String>,
    pub requested_url: Option<String>,
    pub content_type: Option<String>,
    pub media: Option<String>,
    pub imports: Vec<ResolvedImportRule>,
    pub import_parent: Option<StylesheetImportParent>,
    pub text: String,
    pub document_order: u64,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ResourceKind {
    Image,
    Font,
}

impl ResourceKind {
    fn destination(self) -> Destination {
        match self {
            Self::Image => Destination::Image,
            Self::Font => Destination::Font,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedResource {
    pub kind: ResourceKind,
    pub authored_url: String,
    pub resolved_url: String,
    pub final_url: String,
    pub content_type: Option<String>,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct ResourceKey {
    pub kind: ResourceKind,
    pub authored_url: String,
    pub resolved_url: String,
}

impl From<&ResolvedResource> for ResourceKey {
    fn from(resource: &ResolvedResource) -> Self {
        Self {
            kind: resource.kind,
            authored_url: resource.authored_url.clone(),
            resolved_url: resource.resolved_url.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ResourceDelta {
    pub added: Vec<ResolvedResource>,
    pub updated: Vec<ResolvedResource>,
    pub removed: Vec<ResourceKey>,
}

impl ResourceDelta {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.updated.is_empty() && self.removed.is_empty()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ResourceDiagnostic {
    LinkedStylesheetNoByteAuthority {
        authored_url: String,
        resolved_url: String,
    },
    LinkedStylesheetUnavailable {
        authored_url: String,
        resolved_url: String,
    },
    LinkedStylesheetInvalidUtf8 {
        authored_url: String,
        resolved_url: String,
    },
    LinkedStylesheetUnsupportedContentType {
        authored_url: String,
        resolved_url: String,
        content_type: String,
    },
    LinkedStylesheetBodyLimit {
        authored_url: String,
        resolved_url: String,
        max_bytes: usize,
    },
    ResourceUnavailable {
        kind: ResourceKind,
        authored_url: String,
        resolved_url: String,
    },
    UnsupportedScheme {
        kind: ResourceKind,
        authored_url: String,
        resolved_url: String,
    },
    ImportRuleUnavailable {
        source_url: Option<String>,
        authored_url: String,
        resolved_url: String,
    },
    ImportRuleInvalidUtf8 {
        source_url: Option<String>,
        authored_url: String,
        resolved_url: String,
    },
    ImportRuleUnsupportedContentType {
        source_url: Option<String>,
        authored_url: String,
        resolved_url: String,
        content_type: String,
    },
    ImportRuleCycle {
        source_url: Option<String>,
        resolved_url: String,
    },
    ImportRuleDepthLimit {
        source_url: Option<String>,
        resolved_url: String,
        max_depth: usize,
    },
    ImportRuleBodyLimit {
        source_url: Option<String>,
        authored_url: String,
        resolved_url: String,
        max_bytes: usize,
    },
    ImportRuleUnsupportedCondition {
        source_url: Option<String>,
        authored_url: String,
        condition: String,
    },
    ImportRuleOutOfOrder {
        source_url: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResourceLimits {
    pub max_import_depth: usize,
    pub max_stylesheet_bytes: usize,
}

impl Default for ResourceLimits {
    fn default() -> Self {
        Self {
            max_import_depth: 16,
            max_stylesheet_bytes: 2 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FrameSource {
    Src,
    SrcDoc,
    AboutBlank,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedFrame {
    pub owner_node: u64,
    pub source_kind: FrameSource,
    pub authored_url: Option<String>,
    pub resolved_url: String,
    pub source: String,
    pub content_type: Option<String>,
    pub failed: bool,
    pub name: Option<String>,
    pub sandbox: Option<String>,
    pub allow: Option<String>,
    pub loading: Option<String>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ResolvedDocumentResources {
    pub document_url: Option<String>,
    pub stylesheets: Vec<ResolvedStylesheet>,
    pub resources: Vec<ResolvedResource>,
    pub frames: Vec<ResolvedFrame>,
    pub diagnostics: Vec<ResourceDiagnostic>,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct PendingResourceRequest {
    pub url: String,
    pub destination: Destination,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResourceProvisionError {
    pub request: PendingResourceRequest,
}

#[derive(Clone, Debug, Default)]
pub struct ResourceResponseSnapshot {
    responses: HashMap<Asked, ResourceResponse>,
}

impl ResourceResponseSnapshot {
    pub fn frame_response(
        &self,
        frame: &ResolvedFrame,
        parent_url: Option<&str>,
    ) -> Option<ResourceResponse> {
        if frame.source_kind != FrameSource::Src {
            return None;
        }
        let url = resolve_url(parent_url, frame.authored_url.as_deref()?);
        self.fetch_for(&url, Destination::Iframe)
    }

    pub fn insert(&mut self, requested_url: impl Into<String>, response: ResourceResponse) {
        self.keep((requested_url.into(), Destination::Empty), response);
    }

    fn keep(&mut self, asked: Asked, response: ResourceResponse) {
        self.responses.insert(asked, response);
    }
}

impl ResourceFetcher for ResourceResponseSnapshot {
    fn fetch_request(
        &self,
        _request: &genet_host_api::ResourceRequest,
    ) -> Option<genet_host_api::ResourceFetchResponse> {
        None
    }

    fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        self.fetch_response(url).map(|response| response.bytes)
    }

    fn fetch_response(&self, url: &str) -> Option<ResourceResponse> {
        self.fetch_for(url, Destination::Empty)
    }

    fn fetch_for(&self, url: &str, destination: Destination) -> Option<ResourceResponse> {
        let held = |destination| self.responses.get(&(url.to_owned(), destination));
        held(destination)
            .or_else(|| held(Destination::Empty))
            .cloned()
    }
}

#[derive(Default)]
pub struct RetainedResourceResolution {
    acquisition: Acquisition,
    document_url: Option<String>,
    limits: Option<ResourceLimits>,
    owners: HashMap<u64, ResourceOwnerFact>,
    owner_order: Vec<u64>,
    invalidated_owners: HashSet<u64>,
    responses: Answers,
    resolved: Option<ResolvedDocumentResources>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Acquisition {
    #[default]
    Resolver,
    Runtime,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum ResourceOwnerFact {
    InlineStyle(InlineStylesheet),
    LinkedStyle {
        authored_url: String,
        url: String,
        media: Option<String>,
    },
    Resource {
        authored_url: Option<String>,
        url: Option<String>,
        lazy: bool,
    },
    Frame {
        src: Option<String>,
        url: Option<String>,
        srcdoc: Option<String>,
        loading: Option<String>,
        name: Option<String>,
        sandbox: Option<String>,
        allow: Option<String>,
    },
}

impl ResourceOwnerFact {
    fn request(&self, acquisition: Acquisition) -> Option<Asked> {
        let (url, destination) = match self {
            Self::LinkedStyle { url, .. } => (Some(url), Destination::Style),
            Self::Resource {
                url, lazy: false, ..
            } => (url.as_ref(), Destination::Image),
            Self::Frame {
                url,
                srcdoc: None,
                loading,
                ..
            } if acquisition == Acquisition::Resolver
                && loading
                    .as_deref()
                    .is_none_or(|value| !value.trim().eq_ignore_ascii_case("lazy")) =>
            {
                (url.as_ref(), Destination::Iframe)
            },
            _ => return None,
        };
        url.map(|url| (url.clone(), destination))
    }

    fn acquisition_changed(&self, next: &Self, acquisition: Acquisition) -> bool {
        match (self, next) {
            (Self::LinkedStyle { url: old, .. }, Self::LinkedStyle { url: new, .. }) => old != new,
            (
                Self::Resource {
                    url: old,
                    lazy: old_lazy,
                    ..
                },
                Self::Resource {
                    url: new,
                    lazy: new_lazy,
                    ..
                },
            ) => old != new || old_lazy != new_lazy,
            (Self::Frame { .. }, Self::Frame { .. }) => {
                self.request(acquisition) != next.request(acquisition)
            },
            (Self::InlineStyle(old), Self::InlineStyle(new)) => old != new,
            _ => self != next,
        }
    }

    fn is_stylesheet(&self) -> bool {
        matches!(self, Self::InlineStyle(_) | Self::LinkedStyle { .. })
    }
}

impl RetainedResourceResolution {
    pub fn scripted() -> Self {
        Self {
            acquisition: Acquisition::Runtime,
            ..Self::default()
        }
    }

    pub fn observe_mutations<D: LayoutDom>(
        &mut self,
        dom: &D,
        document_url: Option<&str>,
        mutations: &[DomMutation<D::NodeId>],
    ) {
        for mutation in mutations {
            if let DomMutation::Inserted { node, .. } = mutation
                && dom.is_live(*node)
            {
                let mut facts = HashMap::new();
                let mut order = Vec::new();
                collect_resource_owner_facts(
                    dom,
                    *node,
                    document_url,
                    &mut facts,
                    &mut order,
                    true,
                );
                self.invalidated_owners.extend(
                    facts
                        .keys()
                        .filter(|id| self.owners.contains_key(id))
                        .copied(),
                );
            }
        }
    }

    pub fn reconcile<D: LayoutDom, Fetch: ResourceFetcher + ?Sized>(
        &mut self,
        dom: &D,
        document_url: Option<&str>,
        fetcher: &Fetch,
        limits: ResourceLimits,
    ) -> &ResolvedDocumentResources {
        if self.document_url.as_deref() != document_url {
            self.responses.clear();
            self.owners.clear();
            self.owner_order.clear();
            self.invalidated_owners.clear();
            self.resolved = None;
            self.document_url = document_url.map(str::to_owned);
        }
        let limits_changed = self.limits != Some(limits);
        self.limits = Some(limits);
        let mut next_owners = HashMap::new();
        let mut next_order = Vec::new();
        collect_resource_owner_facts(
            dom,
            dom.document(),
            document_url,
            &mut next_owners,
            &mut next_order,
            true,
        );
        if !limits_changed
            && self.owners == next_owners
            && self.owner_order == next_order
            && self.invalidated_owners.is_empty()
            && self.resolved.is_some()
        {
            return self.resolved.as_ref().expect("checked retained resources");
        }

        for (&id, old) in &self.owners {
            let next = next_owners.get(&id);
            if !self.invalidated_owners.contains(&id)
                && next.is_some_and(|next| !old.acquisition_changed(next, self.acquisition))
            {
                continue;
            }
            if let Some(asked) = old.request(self.acquisition) {
                self.responses.remove(&asked);
            }
            if old.is_stylesheet()
                && let Some(previous) = &self.resolved
            {
                for asked in stylesheet_owner_requests(previous, id, self.acquisition) {
                    self.responses.remove(&asked);
                }
            }
            if let Some(asked) = next.and_then(|next| next.request(self.acquisition)) {
                self.responses.remove(&asked);
            }
        }
        for (&id, next) in &next_owners {
            if !self.owners.contains_key(&id)
                && let Some(asked) = next.request(self.acquisition)
            {
                self.responses.remove(&asked);
            }
        }

        let mut reached = HashSet::new();
        let mut fetch = |url: &str, destination| {
            let asked = (url.to_owned(), destination);
            reached.insert(asked.clone());
            self.responses
                .entry(asked)
                .or_insert_with(|| fetcher.fetch_for(url, destination))
                .clone()
        };
        let resolved = collect(
            dom,
            document_url,
            Some(&mut fetch),
            limits,
            self.acquisition,
        );
        self.responses.retain(|asked, _| reached.contains(asked));
        self.owners = next_owners;
        self.owner_order = next_order;
        self.invalidated_owners.clear();
        self.resolved = Some(resolved);
        self.resolved.as_ref().expect("stored reconciled resources")
    }
}

fn stylesheet_owner_requests(
    resources: &ResolvedDocumentResources,
    owner: u64,
    acquisition: Acquisition,
) -> HashSet<Asked> {
    let mut requests = HashSet::new();
    for sheet in resources
        .stylesheets
        .iter()
        .filter(|sheet| sheet.owner_node == Some(owner))
    {
        let imports = sheet.imports.iter().map(|import| &import.resolved_url);
        requests.extend(
            imports
                .chain(&sheet.requested_url)
                .map(|url| (url.clone(), Destination::Style)),
        );
        let mut fetch = |url: &str, destination| {
            requests.insert((url.to_owned(), destination));
            None
        };
        let mut response_fetch: Option<&mut ResponseFetcher<'_>> = Some(&mut fetch);
        let mut cached = HashMap::new();
        let mut ignored = ResolvedDocumentResources::default();
        collect_stylesheet_resources(
            &sheet.text,
            sheet.source_url.as_deref(),
            acquisition,
            &mut response_fetch,
            &mut cached,
            &mut ignored,
        );
    }
    requests
}

fn collect_resource_owner_facts<D: LayoutDom>(
    dom: &D,
    node: D::NodeId,
    document_url: Option<&str>,
    facts: &mut HashMap<u64, ResourceOwnerFact>,
    order: &mut Vec<u64>,
    document_resources: bool,
) {
    let ns = Namespace::default();
    let raw_attr = |name: &str| {
        dom.attribute(node, &ns, &LocalName::from(name))
            .map(str::to_owned)
    };
    let trimmed_attr = |name: &str| {
        dom.attribute(node, &ns, &LocalName::from(name))
            .map(str::trim)
            .map(str::to_owned)
    };
    let name = dom
        .element_name(node)
        .map_or("", |name| name.local.as_str());
    let fact = if let Some(sheet) = inline_stylesheet(dom, node) {
        Some(ResourceOwnerFact::InlineStyle(sheet))
    } else if let Some(link) = stylesheet_link(dom, node) {
        Some(ResourceOwnerFact::LinkedStyle {
            url: resolve_url(document_url, &link.href),
            authored_url: link.href,
            media: link.media,
        })
    } else if document_resources && matches!(name, "img" | "embed" | "object" | "video") {
        let attribute = match name {
            "object" => "data",
            "video" => "poster",
            _ => "src",
        };
        let authored_url = trimmed_attr(attribute).filter(|url| !url.is_empty());
        Some(ResourceOwnerFact::Resource {
            url: authored_url
                .as_deref()
                .map(|url| resolve_url(document_url, url)),
            authored_url,
            lazy: name == "img"
                && trimmed_attr("loading").is_some_and(|value| value.eq_ignore_ascii_case("lazy")),
        })
    } else if document_resources && name.eq_ignore_ascii_case("iframe") {
        let src = trimmed_attr("src").filter(|url| !url.is_empty());
        Some(ResourceOwnerFact::Frame {
            url: src.as_deref().map(|url| resolve_url(document_url, url)),
            src,
            srcdoc: raw_attr("srcdoc"),
            loading: raw_attr("loading"),
            name: raw_attr("name"),
            sandbox: raw_attr("sandbox"),
            allow: raw_attr("allow"),
        })
    } else {
        None
    };
    if let Some(fact) = fact {
        let id = dom.opaque_id(node);
        facts.insert(id, fact);
        order.push(id);
    }
    for child in dom.dom_children(node) {
        collect_resource_owner_facts(dom, child, document_url, facts, order, document_resources);
    }
    if let Some(root) = dom.shadow_root(node) {
        collect_resource_owner_facts(dom, root, document_url, facts, order, false);
    }
}

pub struct StagedResourceResolution<D: LayoutDom> {
    dom: D,
    document_url: Option<String>,
    limits: ResourceLimits,
    responses: ResourceResponseSnapshot,
    unavailable: HashSet<PendingResourceRequest>,
}

impl<D: LayoutDom> StagedResourceResolution<D> {
    pub fn new(dom: D, document_url: Option<&str>, limits: ResourceLimits) -> Self {
        Self {
            dom,
            document_url: document_url.map(str::to_owned),
            limits,
            responses: ResourceResponseSnapshot::default(),
            unavailable: HashSet::new(),
        }
    }

    pub fn pending_requests(&self) -> Vec<PendingResourceRequest> {
        let mut pending = Vec::new();
        let mut seen = HashSet::new();
        let mut fetch = |url: &str, destination| {
            let found = self.responses.fetch_for(url, destination);
            let request = PendingResourceRequest {
                url: url.to_owned(),
                destination,
            };
            if found.is_none()
                && !self.unavailable.contains(&request)
                && seen.insert(request.clone())
            {
                pending.push(request);
            }
            found
        };
        let _ = resolve_responses_with_limits(
            &self.dom,
            self.document_url.as_deref(),
            &mut fetch,
            self.limits,
        );
        pending
    }

    pub fn provide_response(
        &mut self,
        request: PendingResourceRequest,
        response: ResourceResponse,
    ) -> Result<(), ResourceProvisionError> {
        self.ensure_pending(&request)?;
        self.unavailable.remove(&request);
        self.responses
            .keep((request.url, request.destination), response);
        Ok(())
    }

    pub fn provide_unavailable(
        &mut self,
        request: PendingResourceRequest,
    ) -> Result<(), ResourceProvisionError> {
        self.ensure_pending(&request)?;
        self.unavailable.insert(request);
        Ok(())
    }

    pub fn finish(&self) -> Result<ResolvedDocumentResources, Vec<PendingResourceRequest>> {
        let pending = self.pending_requests();
        if pending.is_empty() {
            Ok(self.resolve())
        } else {
            Err(pending)
        }
    }

    fn resolve(&self) -> ResolvedDocumentResources {
        let mut fetch = |url: &str, destination| self.responses.fetch_for(url, destination);
        resolve_responses_with_limits(
            &self.dom,
            self.document_url.as_deref(),
            &mut fetch,
            self.limits,
        )
    }

    fn ensure_pending(
        &self,
        request: &PendingResourceRequest,
    ) -> Result<(), ResourceProvisionError> {
        self.pending_requests()
            .contains(request)
            .then_some(())
            .ok_or_else(|| ResourceProvisionError {
                request: request.clone(),
            })
    }

    pub fn response_snapshot(&self) -> ResourceResponseSnapshot {
        self.responses.clone()
    }

    pub fn into_document(self) -> D {
        self.dom
    }
}

impl ResolvedDocumentResources {
    pub fn files(&self, kind: ResourceKind) -> impl Iterator<Item = (String, Vec<u8>)> + '_ {
        self.resources
            .iter()
            .filter(move |resource| resource.kind == kind)
            .map(|resource| (resource.resolved_url.clone(), resource.bytes.clone()))
    }

    pub fn font_urls(&self) -> impl Iterator<Item = &str> {
        let found = self
            .resources
            .iter()
            .filter(|resource| resource.kind == ResourceKind::Font)
            .map(|resource| resource.resolved_url.as_str());
        let lost = self
            .diagnostics
            .iter()
            .filter_map(|diagnostic| match diagnostic {
                ResourceDiagnostic::ResourceUnavailable {
                    kind: ResourceKind::Font,
                    resolved_url,
                    ..
                }
                | ResourceDiagnostic::UnsupportedScheme {
                    kind: ResourceKind::Font,
                    resolved_url,
                    ..
                } => Some(resolved_url.as_str()),
                _ => None,
            });
        found.chain(lost)
    }

    pub fn resolve<D, Fetch>(dom: &D, document_url: Option<&str>, fetcher: &Fetch) -> Self
    where
        D: LayoutDom,
        Fetch: ResourceFetcher + ?Sized,
    {
        let mut fetch = |url: &str, destination| fetcher.fetch_for(url, destination);
        resolve_responses_with_limits(dom, document_url, &mut fetch, ResourceLimits::default())
    }

    pub fn resolve_with_limits_and_snapshot<D: LayoutDom, Fetch: ResourceFetcher + ?Sized>(
        dom: &D,
        document_url: Option<&str>,
        fetcher: &Fetch,
        limits: ResourceLimits,
    ) -> (Self, ResourceResponseSnapshot) {
        let mut snapshot = ResourceResponseSnapshot::default();
        let mut fetch = |url: &str, destination| {
            let response = fetcher.fetch_for(url, destination)?;
            snapshot.keep((url.to_owned(), destination), response.clone());
            Some(response)
        };
        let resources = resolve_responses_with_limits(dom, document_url, &mut fetch, limits);
        (resources, snapshot)
    }

    pub fn resolve_with_limits<D, Fetch>(
        dom: &D,
        document_url: Option<&str>,
        fetcher: &Fetch,
        limits: ResourceLimits,
    ) -> Self
    where
        D: LayoutDom,
        Fetch: ResourceFetcher + ?Sized,
    {
        let mut fetch = |url: &str, destination| fetcher.fetch_for(url, destination);
        resolve_responses_with_limits(dom, document_url, &mut fetch, limits)
    }

    pub fn discover<D>(dom: &D, document_url: Option<&str>) -> Self
    where
        D: LayoutDom,
    {
        collect(
            dom,
            document_url,
            None,
            ResourceLimits::default(),
            Acquisition::Resolver,
        )
    }

    pub fn stylesheet_text(&self) -> Vec<&str> {
        self.stylesheets
            .iter()
            .map(|sheet| sheet.text.as_str())
            .collect()
    }

    pub fn resource_delta_from(&self, previous: &Self) -> ResourceDelta {
        let old = previous
            .resources
            .iter()
            .map(|resource| (ResourceKey::from(resource), resource))
            .collect::<HashMap<_, _>>();
        let next = self
            .resources
            .iter()
            .map(|resource| (ResourceKey::from(resource), resource))
            .collect::<HashMap<_, _>>();
        let mut delta = ResourceDelta::default();
        for resource in &self.resources {
            let key = ResourceKey::from(resource);
            match old.get(&key) {
                None => delta.added.push(resource.clone()),
                Some(previous) if *previous != resource => delta.updated.push(resource.clone()),
                Some(_) => {},
            }
        }
        for resource in &previous.resources {
            let key = ResourceKey::from(resource);
            if !next.contains_key(&key) {
                delta.removed.push(key);
            }
        }
        delta
    }
}

pub fn resolve_with<D>(
    dom: &D,
    document_url: Option<&str>,
    fetch: &mut ByteFetcher<'_>,
) -> ResolvedDocumentResources
where
    D: LayoutDom,
{
    let mut responses = |url: &str, _| fetch(url).map(|bytes| ResourceResponse::new(url, bytes));
    resolve_responses_with_limits(dom, document_url, &mut responses, ResourceLimits::default())
}

pub fn resolve_responses_with_limits<D>(
    dom: &D,
    document_url: Option<&str>,
    fetch: &mut ResponseFetcher<'_>,
    limits: ResourceLimits,
) -> ResolvedDocumentResources
where
    D: LayoutDom,
{
    collect(
        dom,
        document_url,
        Some(fetch),
        limits,
        Acquisition::Resolver,
    )
}

fn collect<D>(
    dom: &D,
    document_url: Option<&str>,
    mut fetch: Option<&mut ResponseFetcher<'_>>,
    limits: ResourceLimits,
    acquisition: Acquisition,
) -> ResolvedDocumentResources
where
    D: LayoutDom,
{
    let mut result = ResolvedDocumentResources {
        document_url: document_url.map(str::to_owned),
        ..Default::default()
    };
    let mut direct_sheets = Vec::new();
    collect_stylesheets(
        dom,
        dom.document(),
        document_url,
        &mut fetch,
        &mut direct_sheets,
        &mut result.diagnostics,
        limits,
    );

    let mut order = StylesheetOrder::default();
    let mut cached_sheets = HashMap::<String, Option<ResourceResponse>>::new();
    for sheet in direct_sheets {
        let mut sheet = sheet;
        sheet.sheet_id = order.allocate_sheet_id();
        expand_stylesheet(
            sheet,
            &mut fetch,
            &mut cached_sheets,
            &mut ImportTrail::default(),
            limits,
            &mut order,
            &mut result,
        );
    }

    let mut cached = Answers::new();
    collect_document_resources(
        dom,
        dom.document(),
        document_url,
        &mut fetch,
        &mut cached,
        &mut result,
        acquisition,
    );
    let sheets = result.stylesheets.clone();
    for sheet in &sheets {
        collect_stylesheet_resources(
            &sheet.text,
            sheet.source_url.as_deref(),
            acquisition,
            &mut fetch,
            &mut cached,
            &mut result,
        );
    }
    result
}

fn collect_stylesheets<D>(
    dom: &D,
    node: D::NodeId,
    document_url: Option<&str>,
    fetch: &mut Option<&mut ResponseFetcher<'_>>,
    sheets: &mut Vec<ResolvedStylesheet>,
    diagnostics: &mut Vec<ResourceDiagnostic>,
    limits: ResourceLimits,
) where
    D: LayoutDom,
{
    if let Some(sheet) = inline_stylesheet(dom, node).filter(|sheet| !sheet.text.trim().is_empty())
    {
        sheets.push(ResolvedStylesheet {
            sheet_id: 0,
            owner: StylesheetOwner::Inline,
            owner_node: Some(dom.opaque_id(node)),
            source_url: document_url.map(str::to_owned),
            requested_url: None,
            content_type: None,
            media: sheet.media,
            imports: Vec::new(),
            import_parent: None,
            text: sheet.text,
            document_order: 0,
        });
    }

    if let Some(link) = stylesheet_link(dom, node) {
        let authored_url = link.href;
        let resolved_url = resolve_url(document_url, &authored_url);
        match fetch.as_deref_mut() {
            None => diagnostics.push(ResourceDiagnostic::LinkedStylesheetNoByteAuthority {
                authored_url,
                resolved_url,
            }),
            Some(fetch) => match fetch(&resolved_url, Destination::Style) {
                Some(response) if !is_css_response(response.content_type.as_deref()) => {
                    diagnostics.push(ResourceDiagnostic::LinkedStylesheetUnsupportedContentType {
                        authored_url,
                        resolved_url,
                        content_type: response.content_type.unwrap_or_default(),
                    });
                },
                Some(response) if response.bytes.len() > limits.max_stylesheet_bytes => {
                    diagnostics.push(ResourceDiagnostic::LinkedStylesheetBodyLimit {
                        authored_url,
                        resolved_url,
                        max_bytes: limits.max_stylesheet_bytes,
                    });
                },
                Some(response) => match String::from_utf8(response.bytes) {
                    Ok(text) => sheets.push(ResolvedStylesheet {
                        sheet_id: 0,
                        owner: StylesheetOwner::Linked,
                        owner_node: Some(dom.opaque_id(node)),
                        source_url: Some(response.final_url),
                        requested_url: Some(resolved_url),
                        content_type: response.content_type,
                        media: link.media,
                        imports: Vec::new(),
                        import_parent: None,
                        text,
                        document_order: 0,
                    }),
                    Err(_) => diagnostics.push(ResourceDiagnostic::LinkedStylesheetInvalidUtf8 {
                        authored_url,
                        resolved_url,
                    }),
                },
                None => diagnostics.push(ResourceDiagnostic::LinkedStylesheetUnavailable {
                    authored_url,
                    resolved_url,
                }),
            },
        }
    }

    for child in dom.dom_children(node) {
        collect_stylesheets(dom, child, document_url, fetch, sheets, diagnostics, limits);
    }
    if let Some(root) = dom.shadow_root(node) {
        collect_stylesheets(dom, root, document_url, fetch, sheets, diagnostics, limits);
    }
}

#[derive(Debug)]
struct ImportRule {
    authored_url: String,
    request_options: String,
    media: Option<String>,
    unsupported_condition: Option<String>,
}

#[derive(Debug)]
struct ImportScan {
    imports: Vec<ImportRule>,
    remaining: String,
    out_of_order: bool,
}

#[derive(Default)]
struct ImportTrail {
    active: Vec<String>,
    depth: usize,
}

#[derive(Default)]
struct StylesheetOrder {
    document_order: u64,
    next_sheet_id: u64,
}

impl StylesheetOrder {
    fn allocate_sheet_id(&mut self) -> u64 {
        let id = self.next_sheet_id;
        self.next_sheet_id = self.next_sheet_id.saturating_add(1);
        id
    }
}

fn expand_stylesheet(
    mut sheet: ResolvedStylesheet,
    fetch: &mut Option<&mut ResponseFetcher<'_>>,
    cached: &mut HashMap<String, Option<ResourceResponse>>,
    trail: &mut ImportTrail,
    limits: ResourceLimits,
    order: &mut StylesheetOrder,
    result: &mut ResolvedDocumentResources,
) {
    let source_url = sheet.source_url.clone();
    let pushed_current = source_url.as_ref().is_some_and(|source| {
        !trail
            .active
            .iter()
            .any(|active_source| active_source == source)
    });
    if pushed_current {
        trail
            .active
            .push(source_url.clone().expect("checked source URL"));
    }

    let scan = scan_leading_imports(&sheet.text);
    sheet.text = scan.remaining;
    sheet.imports = scan
        .imports
        .iter()
        .map(|import| ResolvedImportRule {
            authored_url: import.authored_url.clone(),
            resolved_url: resolve_url(source_url.as_deref(), &import.authored_url),
            request_options: import.request_options.clone(),
            media: import.media.clone(),
            child_sheet_id: None,
        })
        .collect();
    if scan.out_of_order {
        result
            .diagnostics
            .push(ResourceDiagnostic::ImportRuleOutOfOrder {
                source_url: source_url.clone(),
            });
    }
    for (import_index, import) in scan.imports.into_iter().enumerate() {
        let options = Some(import.request_options).filter(|options| !options.is_empty());
        if let Some(condition) = import.unsupported_condition.or(options) {
            result
                .diagnostics
                .push(ResourceDiagnostic::ImportRuleUnsupportedCondition {
                    source_url: source_url.clone(),
                    authored_url: import.authored_url,
                    condition,
                });
            continue;
        }
        let resolved_url = resolve_url(source_url.as_deref(), &import.authored_url);
        if trail.depth >= limits.max_import_depth {
            result
                .diagnostics
                .push(ResourceDiagnostic::ImportRuleDepthLimit {
                    source_url: source_url.clone(),
                    resolved_url,
                    max_depth: limits.max_import_depth,
                });
            continue;
        }
        let response = match fetch.as_deref_mut() {
            Some(fetcher) => cached
                .entry(resolved_url.clone())
                .or_insert_with(|| fetcher(&resolved_url, Destination::Style))
                .clone(),
            None => {
                result
                    .diagnostics
                    .push(ResourceDiagnostic::ImportRuleUnavailable {
                        source_url: source_url.clone(),
                        authored_url: import.authored_url,
                        resolved_url,
                    });
                continue;
            },
        };
        let Some(response) = response else {
            result
                .diagnostics
                .push(ResourceDiagnostic::ImportRuleUnavailable {
                    source_url: source_url.clone(),
                    authored_url: import.authored_url,
                    resolved_url,
                });
            continue;
        };
        if !is_css_response(response.content_type.as_deref()) {
            result
                .diagnostics
                .push(ResourceDiagnostic::ImportRuleUnsupportedContentType {
                    source_url: source_url.clone(),
                    authored_url: import.authored_url,
                    resolved_url,
                    content_type: response.content_type.clone().unwrap_or_default(),
                });
            continue;
        }
        if response.bytes.len() > limits.max_stylesheet_bytes {
            result
                .diagnostics
                .push(ResourceDiagnostic::ImportRuleBodyLimit {
                    source_url: source_url.clone(),
                    authored_url: import.authored_url,
                    resolved_url,
                    max_bytes: limits.max_stylesheet_bytes,
                });
            continue;
        }
        if trail
            .active
            .iter()
            .any(|active_source| active_source == &response.final_url)
        {
            result
                .diagnostics
                .push(ResourceDiagnostic::ImportRuleCycle {
                    source_url: source_url.clone(),
                    resolved_url,
                });
            continue;
        }
        let text = match String::from_utf8(response.bytes.clone()) {
            Ok(text) => text,
            Err(_) => {
                result
                    .diagnostics
                    .push(ResourceDiagnostic::ImportRuleInvalidUtf8 {
                        source_url: source_url.clone(),
                        authored_url: import.authored_url,
                        resolved_url,
                    });
                continue;
            },
        };
        let child_sheet_id = order.allocate_sheet_id();
        sheet.imports[import_index].child_sheet_id = Some(child_sheet_id);
        trail.depth = trail.depth.saturating_add(1);
        expand_stylesheet(
            ResolvedStylesheet {
                sheet_id: child_sheet_id,
                owner: StylesheetOwner::Imported,
                owner_node: sheet.owner_node,
                source_url: Some(response.final_url.clone()),
                requested_url: Some(resolved_url),
                content_type: response.content_type.clone(),
                media: import.media.clone(),
                imports: Vec::new(),
                import_parent: Some(StylesheetImportParent {
                    sheet_id: sheet.sheet_id,
                    import_index,
                }),
                text,
                document_order: 0,
            },
            fetch,
            cached,
            trail,
            limits,
            order,
            result,
        );
        trail.depth = trail.depth.saturating_sub(1);
    }
    sheet.document_order = order.document_order;
    order.document_order = order.document_order.saturating_add(1);
    result.stylesheets.push(sheet);
    if pushed_current {
        trail.active.pop();
    }
}

fn is_css_response(content_type: Option<&str>) -> bool {
    content_type.is_none_or(|content_type| {
        content_type
            .split_once(';')
            .map_or(content_type, |(primary, _)| primary)
            .trim()
            .eq_ignore_ascii_case("text/css")
    })
}

fn scan_leading_imports(input: &str) -> ImportScan {
    let mut cursor = 0;
    let mut imports = Vec::new();
    skip_css_trivia(input, &mut cursor);
    if let Some(end) = leading_charset_end(input, cursor) {
        cursor = end + 1;
    }
    loop {
        skip_css_trivia(input, &mut cursor);
        let Some(after_keyword) = after_import_keyword(input, cursor) else {
            break;
        };
        let Some(end) = find_import_terminator(input, after_keyword) else {
            break;
        };
        let prelude = input[after_keyword..end].trim();
        let Some(import) = parse_import_rule(prelude) else {
            break;
        };
        imports.push(import);
        cursor = end + 1;
    }
    let remaining = input[cursor..].to_owned();
    let out_of_order = contains_import_keyword(&remaining);
    ImportScan {
        imports,
        remaining,
        out_of_order,
    }
}

fn skip_css_trivia(input: &str, cursor: &mut usize) {
    loop {
        while input[*cursor..]
            .chars()
            .next()
            .is_some_and(char::is_whitespace)
        {
            *cursor += input[*cursor..]
                .chars()
                .next()
                .expect("checked char")
                .len_utf8();
        }
        if let Some(mark) = ["<!--", "-->"]
            .iter()
            .find(|mark| input[*cursor..].starts_with(**mark))
        {
            *cursor += mark.len();
            continue;
        }
        if !input[*cursor..].starts_with("/*") {
            return;
        }
        let Some(end) = input[*cursor + 2..].find("*/") else {
            *cursor = input.len();
            return;
        };
        *cursor += end + 4;
    }
}

fn leading_charset_end(input: &str, cursor: usize) -> Option<usize> {
    let keyword = input.get(cursor..)?.get(..8)?;
    if !keyword.eq_ignore_ascii_case("@charset") {
        return None;
    }
    find_import_terminator(input, cursor + 8)
}

fn after_import_keyword(input: &str, cursor: usize) -> Option<usize> {
    let rest = input.get(cursor..)?;
    let keyword = rest.get(..7)?;
    if !keyword.eq_ignore_ascii_case("@import") {
        return None;
    }
    let after = cursor + 7;
    input
        .get(after..)
        .and_then(|rest| rest.chars().next())
        .filter(|character| {
            character.is_whitespace() || matches!(character, '\'' | '"' | 'u' | 'U')
        })?;
    Some(after)
}

fn find_import_terminator(input: &str, start: usize) -> Option<usize> {
    let mut quote = None;
    let mut escaped = false;
    let mut parentheses = 0_u32;
    for (offset, character) in input[start..].char_indices() {
        if let Some(open_quote) = quote {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == open_quote {
                quote = None;
            }
            continue;
        }
        match character {
            '\'' | '"' => quote = Some(character),
            '(' => parentheses = parentheses.saturating_add(1),
            ')' => parentheses = parentheses.saturating_sub(1),
            ';' if parentheses == 0 => return Some(start + offset),
            _ => {},
        }
    }
    None
}

fn parse_import_rule(prelude: &str) -> Option<ImportRule> {
    let mut request_options = String::new();
    let (authored_url, rest) = if let Some(after_url) = prelude
        .get(..3)
        .filter(|prefix| prefix.eq_ignore_ascii_case("url"))
        .and_then(|_| prelude.get(3..))
    {
        let after_url = after_url.trim_start();
        let body = after_url.strip_prefix('(')?.trim_start();
        let quote = body
            .chars()
            .next()
            .filter(|mark| matches!(mark, '\'' | '"'));
        let (address, after_address) = match quote {
            Some(quote) => {
                let (address, after_address) = body[quote.len_utf8()..].split_once(quote)?;
                let (options, rest) = request_options::read_to_bracket(after_address)?;
                request_options = options;
                (address, rest)
            },
            None => body.split_once(')')?,
        };
        (address.trim().to_owned(), after_address)
    } else {
        let quote = prelude
            .chars()
            .next()
            .filter(|quote| matches!(quote, '\'' | '"'))?;
        let after_quote = &prelude[quote.len_utf8()..];
        let close = after_quote.find(quote)?;
        (
            after_quote[..close].to_owned(),
            &after_quote[close + quote.len_utf8()..],
        )
    };
    if authored_url.is_empty() {
        return None;
    }
    let condition = rest.trim();
    let unsupported_condition = condition
        .split_ascii_whitespace()
        .next()
        .filter(|token| {
            token.eq_ignore_ascii_case("layer")
                || token.starts_with("layer(")
                || token.eq_ignore_ascii_case("supports")
                || token.starts_with("supports(")
        })
        .map(str::to_owned);
    Some(ImportRule {
        authored_url,
        request_options,
        media: unsupported_condition
            .is_none()
            .then(|| condition.to_owned())
            .filter(|media| !media.is_empty()),
        unsupported_condition,
    })
}

fn contains_import_keyword(input: &str) -> bool {
    let mut cursor = 0;
    let mut quote = None;
    let mut escaped = false;
    let mut block_depth = 0_u32;
    while cursor < input.len() {
        if quote.is_none() && input[cursor..].starts_with("/*") {
            let Some(end) = input[cursor + 2..].find("*/") else {
                return false;
            };
            cursor += end + 4;
            continue;
        }
        let character = input[cursor..].chars().next().expect("checked cursor");
        if let Some(open_quote) = quote {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == open_quote {
                quote = None;
            }
        } else {
            match character {
                '\'' | '"' => quote = Some(character),
                '{' => block_depth = block_depth.saturating_add(1),
                '}' => block_depth = block_depth.saturating_sub(1),
                '@' if block_depth == 0 && after_import_keyword(input, cursor).is_some() => {
                    return true;
                },
                _ => {},
            }
        }
        cursor += character.len_utf8();
    }
    false
}

fn collect_document_resources<D>(
    dom: &D,
    node: D::NodeId,
    document_url: Option<&str>,
    fetch: &mut Option<&mut ResponseFetcher<'_>>,
    cached: &mut Answers,
    result: &mut ResolvedDocumentResources,
    acquisition: Acquisition,
) where
    D: LayoutDom,
{
    let namespace = Namespace::default();
    let loading = LocalName::from("loading");
    let attribute = match dom.element_name(node).map(|name| name.local.as_str()) {
        Some("img" | "embed") => Some("src"),
        Some("object") => Some("data"),
        Some("video") => Some("poster"),
        _ => None,
    };
    if dom
        .element_name(node)
        .is_some_and(|name| name.local.as_str().eq_ignore_ascii_case("iframe"))
    {
        collect_frame(dom, node, document_url, fetch, cached, result, acquisition);
    }
    let lazy = dom
        .element_name(node)
        .is_some_and(|name| name.local.as_str().eq_ignore_ascii_case("img"))
        && dom
            .attribute(node, &namespace, &loading)
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("lazy"));
    if !lazy
        && let Some(attribute) = attribute
        && let Some(authored_url) = dom
            .attribute(node, &namespace, &LocalName::from(attribute))
            .map(str::trim)
            .filter(|url| !url.is_empty())
    {
        collect_resource(
            ResourceKind::Image,
            authored_url,
            document_url,
            fetch,
            cached,
            result,
        );
    }
    for child in dom.dom_children(node) {
        collect_document_resources(dom, child, document_url, fetch, cached, result, acquisition);
    }
}

fn collect_frame<D>(
    dom: &D,
    node: D::NodeId,
    document_url: Option<&str>,
    fetch: &mut Option<&mut ResponseFetcher<'_>>,
    cached: &mut Answers,
    result: &mut ResolvedDocumentResources,
    acquisition: Acquisition,
) where
    D: LayoutDom,
{
    let namespace = Namespace::default();
    let attribute = |name: &str| {
        dom.attribute(node, &namespace, &LocalName::from(name))
            .map(str::to_owned)
    };
    let mut frame = ResolvedFrame {
        owner_node: dom.opaque_id(node),
        source_kind: FrameSource::AboutBlank,
        authored_url: None,
        resolved_url: "about:blank".to_owned(),
        source: String::new(),
        content_type: None,
        failed: false,
        name: attribute("name"),
        sandbox: attribute("sandbox"),
        allow: attribute("allow"),
        loading: attribute("loading"),
    };
    let lazy = frame
        .loading
        .as_deref()
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("lazy"));

    if let Some(srcdoc) = attribute("srcdoc") {
        frame.source_kind = FrameSource::SrcDoc;
        frame.resolved_url = "about:srcdoc".to_owned();
        frame.content_type = Some("text/html".to_owned());
        frame.source = srcdoc;
        result.frames.push(frame);
        return;
    }

    let src = attribute("src")
        .map(|src| src.trim().to_owned())
        .filter(|src| !src.is_empty());
    let Some(src) = src else {
        result.frames.push(frame);
        return;
    };
    let resolved = resolve_url(document_url, &src);
    frame.source_kind = FrameSource::Src;
    frame.authored_url = Some(src);
    frame.resolved_url = resolved.clone();
    if lazy || acquisition == Acquisition::Runtime {
        result.frames.push(frame);
        return;
    }
    let Some(fetch) = fetch.as_deref_mut() else {
        frame.failed = true;
        result.frames.push(frame);
        return;
    };
    let response = cached
        .entry((resolved.clone(), Destination::Iframe))
        .or_insert_with(|| fetch(&resolved, Destination::Iframe));
    match response {
        Some(response) => {
            frame.resolved_url = response.final_url.clone();
            frame.content_type = response.content_type.clone();
            frame.source = String::from_utf8_lossy(&response.bytes).into_owned();
        },
        None => frame.failed = true,
    }
    result.frames.push(frame);
}

fn collect_stylesheet_resources(
    css: &str,
    base_url: Option<&str>,
    acquisition: Acquisition,
    fetch: &mut Option<&mut ResponseFetcher<'_>>,
    cached: &mut Answers,
    result: &mut ResolvedDocumentResources,
) {
    for (kind, authored_url) in stylesheet_urls(css) {
        if kind == ResourceKind::Font && acquisition == Acquisition::Runtime {
            continue;
        }
        collect_resource(kind, &authored_url, base_url, fetch, cached, result);
    }
}

fn collect_resource(
    kind: ResourceKind,
    authored_url: &str,
    base_url: Option<&str>,
    fetch: &mut Option<&mut ResponseFetcher<'_>>,
    cached: &mut Answers,
    result: &mut ResolvedDocumentResources,
) {
    if authored_url.is_empty() || authored_url.starts_with('#') {
        return;
    }
    let resolved_url = resolve_url(base_url, authored_url);
    if result.resources.iter().any(|resource| {
        resource.kind == kind
            && resource.authored_url == authored_url
            && resource.resolved_url == resolved_url
    }) {
        return;
    }
    let Some(fetch) = fetch.as_deref_mut() else {
        result
            .diagnostics
            .push(ResourceDiagnostic::ResourceUnavailable {
                kind,
                authored_url: authored_url.to_owned(),
                resolved_url,
            });
        return;
    };
    let destination = kind.destination();
    let response = cached
        .entry((resolved_url.clone(), destination))
        .or_insert_with(|| fetch(&resolved_url, destination));
    match response {
        Some(response) => result.resources.push(ResolvedResource {
            kind,
            authored_url: authored_url.to_owned(),
            resolved_url,
            final_url: response.final_url.clone(),
            content_type: response.content_type.clone(),
            bytes: response.bytes.clone(),
        }),
        None if explicitly_unsupported_scheme(&resolved_url) => {
            result
                .diagnostics
                .push(ResourceDiagnostic::UnsupportedScheme {
                    kind,
                    authored_url: authored_url.to_owned(),
                    resolved_url,
                });
        },
        None => result
            .diagnostics
            .push(ResourceDiagnostic::ResourceUnavailable {
                kind,
                authored_url: authored_url.to_owned(),
                resolved_url,
            }),
    }
}

fn explicitly_unsupported_scheme(url: &str) -> bool {
    let scheme = url.split_once(':').map(|(scheme, _)| scheme);
    matches!(scheme, Some("about" | "javascript" | "mailto" | "tel"))
}

pub fn resolve_url(base_url: Option<&str>, authored_url: &str) -> String {
    let Some(base) = base_url else {
        return authored_url.to_owned();
    };
    if has_scheme(authored_url) {
        return normalize_remote_path(authored_url.to_owned());
    }
    if let Some((scheme, authority_end)) = remote_origin(base) {
        if let Some(network_path) = authored_url.strip_prefix("//") {
            return normalize_remote_path(format!("{scheme}://{network_path}"));
        }
        if authored_url.starts_with('/') {
            return normalize_remote_path(format!("{}{}", &base[..authority_end], authored_url));
        }
        let page_end = base.find(['?', '#']).unwrap_or(base.len());
        if authored_url.starts_with('?') || authored_url.starts_with('#') {
            return format!("{}{}", &base[..page_end], authored_url);
        }
        let page = &base[..page_end];
        let path_start = authority_end.min(page.len());
        if let Some(index) = page[path_start..].rfind('/') {
            return normalize_remote_path(format!(
                "{}{}",
                &page[..path_start + index + 1],
                authored_url
            ));
        }
        return normalize_remote_path(format!("{page}/{authored_url}"));
    }
    if authored_url.starts_with('/') || authored_url.starts_with('\\') {
        return authored_url.to_owned();
    }
    let cut = base.rfind(['/', '\\']).map_or(0, |index| index + 1);
    format!("{}{}", &base[..cut], authored_url)
}

fn normalize_remote_path(url: String) -> String {
    let Some((_, authority_end)) = remote_origin(&url) else {
        return url;
    };
    let resource_end = url.find(['?', '#']).unwrap_or(url.len());
    let path = &url[authority_end..resource_end];
    if !path.split('/').any(|segment| matches!(segment, "." | "..")) {
        return url;
    }

    let leading_slash = path.starts_with('/');
    let trailing_slash = path.ends_with('/') || path.ends_with("/.") || path.ends_with("/..");
    let mut segments = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {},
            ".." => {
                segments.pop();
            },
            segment => segments.push(segment),
        }
    }
    let mut normalized = String::new();
    if leading_slash {
        normalized.push('/');
    }
    normalized.push_str(&segments.join("/"));
    if trailing_slash && !normalized.ends_with('/') {
        normalized.push('/');
    }
    format!(
        "{}{}{}",
        &url[..authority_end],
        normalized,
        &url[resource_end..]
    )
}

fn has_scheme(url: &str) -> bool {
    match url.find(':') {
        Some(index) if index > 0 => url[..index].chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '+' | '-' | '.')
        }),
        _ => false,
    }
}

fn remote_origin(base: &str) -> Option<(&str, usize)> {
    let scheme_end = base.find("://")?;
    let scheme = &base[..scheme_end];
    if scheme.is_empty()
        || !scheme.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '+' | '-' | '.')
        })
    {
        return None;
    }
    let after_authority = &base[scheme_end + 3..];
    let authority_len = after_authority
        .find(['/', '?', '#'])
        .unwrap_or(after_authority.len());
    Some((scheme, scheme_end + 3 + authority_len))
}

#[cfg(test)]
mod tests {
    use super::*;
    use genet_static_dom::StaticDocument;

    struct Fetch;
    impl ResourceFetcher for Fetch {
        fn fetch_request(
            &self,
            _request: &genet_host_api::ResourceRequest,
        ) -> Option<genet_host_api::ResourceFetchResponse> {
            None
        }

        fn fetch(&self, url: &str) -> Option<Vec<u8>> {
            match url {
                "https://example.test/page/site.css" => Some(
                    b".hero { background-image: url(images/hero.png); } @font-face { src: url(fonts/text.woff2); }"
                        .to_vec(),
                ),
                "https://example.test/page/images/hero.png" => Some(vec![1, 2, 3]),
                "https://example.test/page/fonts/text.woff2" => Some(vec![4, 5, 6]),
                "https://example.test/page/logo.png" => Some(vec![7]),
                _ => None,
            }
        }
    }

    #[test]
    fn preserves_interleaved_sheet_order_media_and_source_identity() {
        let document = StaticDocument::parse(
            r#"<style>.first { color: red }</style><link rel="preload stylesheet" href="site.css" media="screen"><style>.last { color: blue }</style>"#,
        );
        let resources = ResolvedDocumentResources::resolve(
            &document,
            Some("https://example.test/page/index.html"),
            &Fetch,
        );
        assert_eq!(resources.stylesheets.len(), 3);
        assert_eq!(resources.stylesheets[0].owner, StylesheetOwner::Inline);
        assert_eq!(resources.stylesheets[1].media.as_deref(), Some("screen"));
        assert_eq!(
            resources.stylesheets[1].source_url.as_deref(),
            Some("https://example.test/page/site.css")
        );
        assert!(resources.stylesheets[2].text.contains("blue"));
        assert!(
            resources
                .resources
                .iter()
                .any(|resource| resource.kind == ResourceKind::Font)
        );
    }

    struct FrameFetch;
    impl ResourceFetcher for FrameFetch {
        fn fetch_request(
            &self,
            _request: &genet_host_api::ResourceRequest,
        ) -> Option<genet_host_api::ResourceFetchResponse> {
            None
        }

        fn fetch(&self, url: &str) -> Option<Vec<u8>> {
            match url {
                "https://example.test/page/child.html" => Some(b"<p>child</p>".to_vec()),
                _ => None,
            }
        }
    }

    #[test]
    fn a_frame_src_is_fetched_through_the_documents_own_resource_route() {
        let document = StaticDocument::parse(
            r#"<iframe src="child.html" name="c" sandbox="allow-scripts" allow="camera"></iframe>"#,
        );
        let resources = ResolvedDocumentResources::resolve(
            &document,
            Some("https://example.test/page/index.html"),
            &FrameFetch,
        );
        assert_eq!(resources.frames.len(), 1);
        let frame = &resources.frames[0];
        assert_eq!(frame.source_kind, FrameSource::Src);
        assert_eq!(frame.authored_url.as_deref(), Some("child.html"));
        assert_eq!(frame.resolved_url, "https://example.test/page/child.html");
        assert_eq!(frame.source, "<p>child</p>");
        assert!(!frame.failed);
        assert_eq!(frame.name.as_deref(), Some("c"));
        assert_eq!(frame.sandbox.as_deref(), Some("allow-scripts"));
        assert_eq!(frame.allow.as_deref(), Some("camera"));
    }

    #[test]
    fn srcdoc_wins_over_src_and_needs_no_fetch() {
        let document =
            StaticDocument::parse(r#"<iframe src="child.html" srcdoc="<b>inline</b>"></iframe>"#);
        let resources = ResolvedDocumentResources::resolve(
            &document,
            Some("https://example.test/page/index.html"),
            &FrameFetch,
        );
        let frame = &resources.frames[0];
        assert_eq!(frame.source_kind, FrameSource::SrcDoc);
        assert_eq!(frame.resolved_url, "about:srcdoc");
        assert_eq!(frame.source, "<b>inline</b>");
        assert!(frame.authored_url.is_none());
    }

    #[test]
    fn an_absent_or_empty_src_leaves_the_initial_about_blank() {
        let document = StaticDocument::parse(r#"<iframe></iframe><iframe src="  "></iframe>"#);
        let resources = ResolvedDocumentResources::resolve(
            &document,
            Some("https://example.test/page/index.html"),
            &FrameFetch,
        );
        assert_eq!(resources.frames.len(), 2);
        for frame in &resources.frames {
            assert_eq!(frame.source_kind, FrameSource::AboutBlank);
            assert_eq!(frame.resolved_url, "about:blank");
            assert!(frame.source.is_empty());
            assert!(!frame.failed);
        }
    }

    #[test]
    fn a_src_that_cannot_be_fetched_is_recorded_as_a_failure_not_a_blank() {
        let document = StaticDocument::parse(r#"<iframe src="missing.html"></iframe>"#);
        let resources = ResolvedDocumentResources::resolve(
            &document,
            Some("https://example.test/page/index.html"),
            &FrameFetch,
        );
        let frame = &resources.frames[0];
        assert_eq!(frame.source_kind, FrameSource::Src);
        assert!(frame.failed);
        assert!(frame.source.is_empty());
    }

    #[test]
    fn a_lazy_frame_is_discovered_but_not_fetched() {
        let document =
            StaticDocument::parse(r#"<iframe src="child.html" loading="LAZY"></iframe>"#);
        let resources = ResolvedDocumentResources::resolve(
            &document,
            Some("https://example.test/page/index.html"),
            &FrameFetch,
        );
        let frame = &resources.frames[0];
        assert_eq!(frame.loading.as_deref(), Some("LAZY"));
        assert!(frame.source.is_empty());
        assert!(!frame.failed);
        assert_eq!(frame.resolved_url, "https://example.test/page/child.html");
    }

    #[test]
    fn frames_are_discovered_in_tree_order_with_distinct_owner_nodes() {
        let document = StaticDocument::parse(
            r#"<div><iframe name="a"></iframe></div><iframe name="b"></iframe>"#,
        );
        let resources = ResolvedDocumentResources::discover(&document, None);
        let names: Vec<_> = resources
            .frames
            .iter()
            .map(|frame| frame.name.as_deref().unwrap_or_default())
            .collect();
        assert_eq!(names, vec!["a", "b"]);
        assert_ne!(
            resources.frames[0].owner_node,
            resources.frames[1].owner_node
        );
    }

    #[test]
    fn classifies_data_font_face_as_a_font_resource() {
        struct DataFontFetch;
        impl ResourceFetcher for DataFontFetch {
            fn fetch_request(
                &self,
                _request: &genet_host_api::ResourceRequest,
            ) -> Option<genet_host_api::ResourceFetchResponse> {
                None
            }

            fn fetch(&self, url: &str) -> Option<Vec<u8>> {
                url.starts_with("data:font/ttf;base64,")
                    .then_some(vec![0, 1, 2])
            }
        }

        let document = StaticDocument::parse(
            r#"<style>@font-face { font-family: receipt; src: url(data:font/ttf;base64,AAEC); }</style>"#,
        );
        let resources = ResolvedDocumentResources::resolve(&document, None, &DataFontFetch);
        assert_eq!(
            resources.resources,
            vec![ResolvedResource {
                kind: ResourceKind::Font,
                authored_url: "data:font/ttf;base64,AAEC".to_owned(),
                resolved_url: "data:font/ttf;base64,AAEC".to_owned(),
                final_url: "data:font/ttf;base64,AAEC".to_owned(),
                content_type: None,
                bytes: vec![0, 1, 2],
            }]
        );
    }

    #[test]
    fn fetch_free_discovery_retains_inline_and_explains_linked_sheet() {
        let document = StaticDocument::parse(
            r#"<style>p { color: red }</style><link rel="stylesheet" href="site.css">"#,
        );
        let resources = ResolvedDocumentResources::discover(
            &document,
            Some("https://example.test/page/index.html"),
        );
        assert_eq!(resources.stylesheets.len(), 1);
        assert!(matches!(
            resources.diagnostics.as_slice(),
            [ResourceDiagnostic::LinkedStylesheetNoByteAuthority { .. }]
        ));
    }

    #[test]
    fn fetch_free_import_is_an_explicit_resource_diagnostic() {
        let document =
            StaticDocument::parse(r#"<style>@import url("later.css"); p { color: red }</style>"#);
        let resources = ResolvedDocumentResources::discover(&document, None);
        assert!(matches!(
            resources.diagnostics.as_slice(),
            [ResourceDiagnostic::ImportRuleUnavailable { .. }]
        ));
    }

    #[test]
    fn an_import_address_ends_before_its_condition() {
        for (prelude, address, media) in [
            (
                "url(a.css) (max-width: 1px)",
                "a.css",
                Some("(max-width: 1px)"),
            ),
            ("url( \"a)b.css\" ) screen", "a)b.css", Some("screen")),
            ("url('a.css')", "a.css", None),
            ("\"a.css\" not (width)", "a.css", Some("not (width)")),
        ] {
            let rule = parse_import_rule(prelude).expect(prelude);
            assert_eq!(rule.authored_url, address);
            assert_eq!(rule.media.as_deref(), media);
        }
        for refused in [
            "url(\"a.css\" x)",
            "url(\"a.css\" x(y))",
            "url(\"a.css\" cross-origin(anonymous) cross-origin(anonymous))",
            "url(\"a.css\" cross-origin(everyone))",
            "url(\"a.css\" cross-origin(anonymous)",
        ] {
            assert!(parse_import_rule(refused).is_none(), "{refused}");
        }
    }

    #[test]
    fn an_import_with_request_options_is_kept_and_not_loaded() {
        let prelude = "url(\"a.css\" Referrer-Policy(Origin) integrity('sha384-a\"b') \
                       cross-origin(anonymous) ) print";
        let rule = parse_import_rule(prelude).expect("read the rule");
        assert_eq!(rule.authored_url, "a.css");
        assert_eq!(rule.media.as_deref(), Some("print"));
        let options = r#"cross-origin(anonymous) integrity("sha384-a\"b") referrer-policy(origin)"#;
        assert_eq!(rule.request_options, options);

        let dom = StaticDocument::parse(
            r#"<style>@import url("a.css" cross-origin(anonymous)); p { color: red }</style>"#,
        );
        let address = Some("https://example.test/");
        let staged = StagedResourceResolution::new(dom, address, ResourceLimits::default());
        let resources = staged.finish().expect("nothing to ask for");
        let import = &resources.stylesheets[0].imports[0];
        assert_eq!(import.request_options, "cross-origin(anonymous)");
        assert!(matches!(
            resources.diagnostics.as_slice(),
            [ResourceDiagnostic::ImportRuleUnsupportedCondition { .. }]
        ));
    }

    #[test]
    fn a_charset_or_comment_mark_ahead_of_an_import_keeps_the_import_leading() {
        for ahead in [r#"@charset "UTF-8";"#, "<!--", "<!-- /* */ --> <!--"] {
            let document = StaticDocument::parse(&format!(
                r#"<style>{ahead} @import url("later.css"); p {{ color: red }}</style>"#,
            ));
            let resources = ResolvedDocumentResources::discover(&document, None);
            assert!(
                matches!(
                    resources.diagnostics.as_slice(),
                    [ResourceDiagnostic::ImportRuleUnavailable { .. }]
                ),
                "{ahead}: {resources:#?}"
            );
        }
    }

    struct ResponseFetch;

    impl ResourceFetcher for ResponseFetch {
        fn fetch_request(
            &self,
            _request: &genet_host_api::ResourceRequest,
        ) -> Option<genet_host_api::ResourceFetchResponse> {
            None
        }

        fn fetch(&self, _url: &str) -> Option<Vec<u8>> {
            None
        }

        fn fetch_response(&self, url: &str) -> Option<ResourceResponse> {
            match url {
                "https://example.test/docs/outer.css" => Some(
                    ResourceResponse::new(
                        "https://cdn.example.test/styles/outer.css",
                        br#"@import url("inner.css") screen; .card { color: red; }"#.to_vec(),
                    )
                    .with_content_type("text/css; charset=utf-8"),
                ),
                "https://cdn.example.test/styles/inner.css" => Some(
                    ResourceResponse::new(
                        "https://cdn.example.test/styles/inner.css",
                        br#".card { background-image: url(images/inner.png); color: blue; }"#
                            .to_vec(),
                    )
                    .with_content_type("text/css"),
                ),
                "https://cdn.example.test/styles/images/inner.png" => {
                    Some(ResourceResponse::new(url, vec![1, 2, 3]))
                },
                _ => None,
            }
        }
    }

    #[test]
    fn imported_sheets_precede_their_parent_and_keep_final_identities() {
        let document = StaticDocument::parse(
            r#"<style>@import url("outer.css"); .card { color: green; }</style>"#,
        );
        let resources = ResolvedDocumentResources::resolve(
            &document,
            Some("https://example.test/docs/page.html"),
            &ResponseFetch,
        );
        assert!(resources.diagnostics.is_empty(), "{resources:#?}");
        assert_eq!(resources.stylesheets.len(), 3);
        let inner = &resources.stylesheets[0];
        let outer = &resources.stylesheets[1];
        let root = &resources.stylesheets[2];
        assert_eq!(root.imports.len(), 1);
        assert_eq!(root.imports[0].authored_url, "outer.css");
        assert_eq!(root.imports[0].child_sheet_id, Some(outer.sheet_id));
        assert_eq!(
            outer.import_parent,
            Some(StylesheetImportParent {
                sheet_id: root.sheet_id,
                import_index: 0,
            })
        );
        assert_eq!(outer.imports.len(), 1);
        assert_eq!(outer.imports[0].media.as_deref(), Some("screen"));
        assert_eq!(outer.imports[0].child_sheet_id, Some(inner.sheet_id));
        assert_eq!(
            inner.import_parent,
            Some(StylesheetImportParent {
                sheet_id: outer.sheet_id,
                import_index: 0,
            })
        );
        assert_eq!(resources.stylesheets[0].owner, StylesheetOwner::Imported);
        assert_eq!(
            resources.stylesheets[0].source_url.as_deref(),
            Some("https://cdn.example.test/styles/inner.css")
        );
        assert_eq!(
            resources.stylesheets[0].requested_url.as_deref(),
            Some("https://cdn.example.test/styles/inner.css")
        );
        assert_eq!(resources.stylesheets[0].media.as_deref(), Some("screen"));
        assert!(!resources.stylesheets[0].text.contains("@media"));
        assert_eq!(
            resources.stylesheets[1].source_url.as_deref(),
            Some("https://cdn.example.test/styles/outer.css")
        );
        assert_eq!(
            resources.stylesheets[1].requested_url.as_deref(),
            Some("https://example.test/docs/outer.css")
        );
        assert_eq!(resources.stylesheets[2].owner, StylesheetOwner::Inline);
        assert!(resources.stylesheets[2].text.contains("green"));
        assert!(resources.resources.iter().any(|resource| {
            resource.resolved_url == "https://cdn.example.test/styles/images/inner.png"
        }));
    }

    #[test]
    fn cyclic_import_is_reported_without_reapplying_a_sheet() {
        let document = StaticDocument::parse(r#"<style>@import "a.css";</style>"#);
        let mut fetch = |url: &str, _| match url {
            "https://example.test/a.css" => Some(ResourceResponse::new(
                url,
                br#"@import "b.css"; .a { color: red; }"#.to_vec(),
            )),
            "https://example.test/b.css" => Some(ResourceResponse::new(
                url,
                br#"@import "a.css"; .b { color: blue; }"#.to_vec(),
            )),
            _ => None,
        };
        let resources = resolve_responses_with_limits(
            &document,
            Some("https://example.test/page.html"),
            &mut fetch,
            ResourceLimits::default(),
        );
        assert_eq!(resources.stylesheets.len(), 3);
        assert!(matches!(
            resources.diagnostics.as_slice(),
            [ResourceDiagnostic::ImportRuleCycle { .. }]
        ));
    }

    #[test]
    fn non_css_link_response_does_not_enter_the_cascade() {
        let document = StaticDocument::parse(r#"<link rel="stylesheet" href="not-css">"#);
        let mut fetch = |url: &str, _| {
            Some(
                ResourceResponse::new(url, b"<html>not a stylesheet</html>".to_vec())
                    .with_content_type("text/html"),
            )
        };
        let resources = resolve_responses_with_limits(
            &document,
            Some("https://example.test/page.html"),
            &mut fetch,
            ResourceLimits::default(),
        );
        assert!(resources.stylesheets.is_empty());
        assert!(matches!(
            resources.diagnostics.as_slice(),
            [ResourceDiagnostic::LinkedStylesheetUnsupportedContentType { content_type, .. }]
                if content_type == "text/html"
        ));
    }

    #[test]
    fn late_top_level_import_is_reported_but_css_literals_are_not() {
        let document =
            StaticDocument::parse(r#"<style>.card { color: red; } @import "late.css";</style>"#);
        let resources =
            ResolvedDocumentResources::discover(&document, Some("https://example.test/page.html"));
        assert!(
            matches!(
                resources.diagnostics.as_slice(),
                [ResourceDiagnostic::ImportRuleOutOfOrder { source_url: Some(source_url) }]
                    if source_url == "https://example.test/page.html"
            ),
            "{resources:#?}"
        );

        let document = StaticDocument::parse(
            r#"<style>.card::before { content: "@import late.css"; }</style>"#,
        );
        let resources =
            ResolvedDocumentResources::discover(&document, Some("https://example.test/page.html"));
        assert!(resources.diagnostics.is_empty(), "{resources:#?}");
    }

    #[test]
    fn resolves_link_and_css_urls_against_their_own_sources() {
        assert_eq!(
            resolve_url(Some("https://example.test/docs/page.html"), "css/site.css"),
            "https://example.test/docs/css/site.css"
        );
        assert_eq!(
            resolve_url(
                Some("https://example.test/docs/css/site.css"),
                "images/logo.png"
            ),
            "https://example.test/docs/css/images/logo.png"
        );
    }

    #[test]
    fn normalizes_dot_segments_in_remote_resource_identities() {
        assert_eq!(
            resolve_url(
                Some("https://example.test/docs/styles/site.css"),
                "../fonts/text.woff2"
            ),
            "https://example.test/docs/fonts/text.woff2"
        );
        assert_eq!(
            resolve_url(
                Some("https://example.test/docs/page.html"),
                "https://cdn.example.test/a/../font.woff2"
            ),
            "https://cdn.example.test/font.woff2"
        );
    }

    fn wanted(url: &str, destination: Destination) -> PendingResourceRequest {
        PendingResourceRequest {
            url: url.to_owned(),
            destination,
        }
    }

    #[test]
    fn one_address_is_asked_for_once_for_each_thing_it_is_used_as() {
        let document = StaticDocument::parse(
            r#"<img src="a.svg"><embed src="a.svg"><iframe src="a.svg"></iframe>"#,
        );
        let mut asked = Vec::new();
        let mut fetch = |url: &str, destination| {
            asked.push(wanted(url, destination));
            let bytes = format!("{destination:?}").into_bytes();
            Some(ResourceResponse::new(url, bytes))
        };
        let resources = resolve_responses_with_limits(
            &document,
            Some("https://example.test/page.html"),
            &mut fetch,
            ResourceLimits::default(),
        );
        let url = "https://example.test/a.svg";
        assert_eq!(
            asked,
            [
                wanted(url, Destination::Image),
                wanted(url, Destination::Iframe)
            ]
        );
        assert_eq!(resources.resources[0].bytes, b"Image");
        assert_eq!(resources.frames[0].source, "Iframe");
    }

    #[test]
    fn staged_resolution_discovers_redirect_relative_css_imports_images_and_fonts() {
        let document = StaticDocument::parse(
            r#"<link rel="stylesheet" href="styles/root.css"><img src="html.png">"#,
        );
        let mut staged = StagedResourceResolution::new(
            document,
            Some("https://example.test/start/index.html"),
            ResourceLimits::default(),
        );
        let initial = staged.pending_requests();
        assert_eq!(
            initial,
            vec![
                wanted(
                    "https://example.test/start/styles/root.css",
                    Destination::Style
                ),
                wanted("https://example.test/start/html.png", Destination::Image),
            ]
        );
        staged.provide_response(
            initial[0].clone(),
            ResourceResponse::new(
                "https://cdn.example.test/final/css/root.css",
                br#"@import url("nested.css"); .card { background-image: url(hero.png), url(missing.png) }"#.to_vec(),
            )
            .with_content_type("text/css"),
        )
        .expect("root stylesheet was pending");
        staged
            .provide_response(
                initial[1].clone(),
                ResourceResponse::new(initial[1].url.clone(), vec![1, 2, 3]),
            )
            .expect("HTML image was pending");
        let next = staged.pending_requests();
        assert_eq!(
            next,
            vec![
                wanted(
                    "https://cdn.example.test/final/css/nested.css",
                    Destination::Style
                ),
                wanted(
                    "https://cdn.example.test/final/css/hero.png",
                    Destination::Image
                ),
                wanted(
                    "https://cdn.example.test/final/css/missing.png",
                    Destination::Image
                ),
            ]
        );
        staged
            .provide_response(
                next[0].clone(),
                ResourceResponse::new(
                    next[0].url.clone(),
                    br#"@font-face { font-family: proof; src: url(../fonts/proof.woff2) }"#
                        .to_vec(),
                )
                .with_content_type("text/css"),
            )
            .expect("import was pending");
        staged
            .provide_response(
                next[1].clone(),
                ResourceResponse::new("https://assets.example.test/hero.png", vec![4, 5, 6])
                    .with_content_type("image/png"),
            )
            .expect("CSS image was pending");
        staged
            .provide_unavailable(next[2].clone())
            .expect("missing image was pending");
        let final_request = staged.pending_requests();
        assert_eq!(
            final_request,
            vec![wanted(
                "https://cdn.example.test/final/fonts/proof.woff2",
                Destination::Font
            )]
        );
        staged
            .provide_response(
                final_request[0].clone(),
                ResourceResponse::new(
                    "https://assets.example.test/fonts/proof.woff2",
                    vec![7, 8, 9],
                )
                .with_content_type("font/woff2"),
            )
            .expect("font was pending");
        let resources = staged
            .finish()
            .expect("all discovered requests accounted for");
        assert_eq!(resources.stylesheets.len(), 2);
        assert!(resources.resources.iter().any(|resource| {
            resource.kind == ResourceKind::Image
                && resource.resolved_url == "https://example.test/start/html.png"
        }));
        assert!(resources.resources.iter().any(|resource| {
            resource.kind == ResourceKind::Image
                && resource.resolved_url == "https://cdn.example.test/final/css/hero.png"
                && resource.final_url == "https://assets.example.test/hero.png"
                && resource.content_type.as_deref() == Some("image/png")
        }));
        assert!(resources.resources.iter().any(|resource| {
            resource.kind == ResourceKind::Font
                && resource.resolved_url == "https://cdn.example.test/final/fonts/proof.woff2"
                && resource.final_url == "https://assets.example.test/fonts/proof.woff2"
                && resource.content_type.as_deref() == Some("font/woff2")
        }));
        assert!(matches!(
            resources.diagnostics.as_slice(),
            [ResourceDiagnostic::ResourceUnavailable { kind: ResourceKind::Image, resolved_url, .. }]
                if resolved_url == "https://cdn.example.test/final/css/missing.png"
        ));
    }

    #[test]
    fn staged_resolution_rejects_unrequested_provisioning() {
        let document = StaticDocument::parse("<p>no external resources</p>");
        let mut staged = StagedResourceResolution::new(
            document,
            Some("https://example.test/index.html"),
            ResourceLimits::default(),
        );
        let request = wanted("https://example.test/injected.png", Destination::Image);
        assert_eq!(
            staged.provide_unavailable(request.clone()),
            Err(ResourceProvisionError { request })
        );
    }
}
