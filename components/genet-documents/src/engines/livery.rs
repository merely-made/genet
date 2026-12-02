// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! The Livery lane as an inker session engine: the clean-room static
//! HTML route, including its retained editable controls.

use std::any::Any;
use std::cell::{Cell, RefCell};

use document_session_api::session_engine::{
    DocumentClip, DocumentClipArtifact, DocumentClipArtifactRole, DocumentFindDirection,
    DocumentFindMatch, DocumentFindQuery, DocumentFindReveal, DocumentFindState, DocumentSession,
    DocumentZoomState, SessionButtonState, SessionClick, SessionCursor, SessionEffect,
    SessionEngine, SessionError, SessionFocusDirection, SessionFormMethod, SessionFormSubmission,
    SessionIme, SessionKey, SessionLink, SessionModifiers, SessionScrollKey, SessionSpawnRequest,
    SessionTextTarget, SessionDocumentRequest, SessionEncodedFormSubmission, SessionRequestSpawnResult,
    SessionInput, SessionInputResult, dispatch_session_input,
};
use document_session_api::{
    DocumentA11yAction, DocumentA11yActionRequest, DocumentA11yClickTarget, DocumentA11yNodeId,
    DocumentA11yProjection, DocumentCapabilities, DocumentCapabilityStatus,
};
use genet_document_resources::ResourceResponseSnapshot;
use genet_document_resources::{
    PendingResourceRequest, ResolvedDocumentResources, ResolvedStylesheet, ResourceDelta,
    ResourceKind, ResourceLimits, ResourceProvisionError, StagedResourceResolution,
    StylesheetOwner,
};
use genet_host_api::ResourceFetcher;
use genet_host_api::ResourceResponse;
use genet_scripted_dom::html_encoding::{
    DocumentEncoding, HtmlDecodeOptions, decode_html_document,
};
use genet_scripted_dom::{
    FormEditCommand, form_edit_byte_offset_from_utf16, form_edit_utf16_offset_from_byte,
};
use layout_dom_api::{
    FormControlState, LayoutDom, LayoutDomMut, LocalName, Namespace, NodeKind, QualName,
    SelectionDirection,
};
use netrender::Scene;

use super::*;

mod nested_scroll;
mod root_scroll;
pub use nested_scroll::NestedScrollPaint;
pub use root_scroll::RootScrollPaint;

/// Session engine for the owned Livery CSS and Buckram layout path.
#[cfg(feature = "livery")]
pub struct LiverySessionEngine<Fetch> {
    fetcher: Fetch,
    author_css: Vec<String>,
    resource_limits: ResourceLimits,
    decode_options: HtmlDecodeOptions,
    validation_message_catalog: genet_scripted_dom::ValidationMessageCatalog,
    host_layer: Option<LiveryHostLayerFn>,
}

/// What a host adds to one document at spawn, outside the guest's DOM: sheets
/// cascaded after the engine's own host sheets and before the document's, and
/// vector images under the URLs those sheets name. The guest's scripts and
/// selectors never see either.
#[cfg(feature = "livery")]
#[derive(Default)]
pub struct LiveryHostLayer {
    pub css: Vec<String>,
    pub vectors: Vec<(String, std::sync::Arc<dyn genet_livery::VectorImage>)>,
}

/// Builds a document's [`LiveryHostLayer`] from its parsed DOM and resolved
/// document URL, once per spawn (a reload or navigation spawns again).
#[cfg(feature = "livery")]
pub type LiveryHostLayerFn = std::sync::Arc<
    dyn Fn(&genet_scripted_dom::ScriptedDom, Option<&str>) -> LiveryHostLayer + Send + Sync,
>;

/// One browser-host preparation for a Livery session.  It owns the exact DOM
/// which will become the session, so URL discovery and layout cannot diverge
/// through separate HTML parsers.
#[cfg(feature = "livery")]
pub struct LiveryResourcePreparation {
    requested_address: String,
    source_response: ResourceResponse,
    staged: StagedResourceResolution<genet_scripted_dom::ScriptedDom>,
}

#[cfg(feature = "livery")]
impl LiveryResourcePreparation {
    pub fn new(
        request: &SessionSpawnRequest,
        source_response: ResourceResponse,
        limits: ResourceLimits,
    ) -> Self {
        Self::new_with_decode_options(request, source_response, limits, Default::default())
    }
    pub fn new_with_decode_options(
        request: &SessionSpawnRequest,
        source_response: ResourceResponse,
        limits: ResourceLimits,
        decode_options: HtmlDecodeOptions,
    ) -> Self {
        let base_resource = source_response
            .final_url
            .split_once('#')
            .map_or(source_response.final_url.as_str(), |(resource, _)| resource)
            .to_owned();
        let decoded = match &request.body {
            Some(source) => genet_scripted_dom::html_encoding::DecodedHtmlDocument {
                source: source.clone(),
                encoding: DocumentEncoding::default(),
            },
            None => decode_html_document(
                &source_response.bytes,
                source_response.content_type.as_deref(),
                decode_options,
            ),
        };
        let mut dom = {
            let _parse = genet_livery::phase::span(genet_livery::phase::Phase::Parse);
            genet_scripted_dom::ScriptedDom::from_serialized_document(&decoded.source)
        };
        let document = dom.document();
        dom.set_document_encoding(document, decoded.encoding);
        dom.set_html_decode_options(decode_options);
        Self {
            requested_address: request.address.clone(),
            source_response,
            staged: StagedResourceResolution::new(dom, Some(&base_resource), limits),
        }
    }

    pub fn pending_requests(&self) -> Vec<PendingResourceRequest> {
        self.staged.pending_requests()
    }

    pub fn provide_response(
        &mut self,
        request: PendingResourceRequest,
        response: ResourceResponse,
    ) -> Result<(), ResourceProvisionError> {
        self.staged.provide_response(request, response)
    }

    pub fn provide_unavailable(
        &mut self,
        request: PendingResourceRequest,
    ) -> Result<(), ResourceProvisionError> {
        self.staged.provide_unavailable(request)
    }

    fn finish(
        self,
    ) -> Result<
        (
            genet_scripted_dom::ScriptedDom,
            ResourceResponse,
            ResolvedDocumentResources,
            ResourceResponseSnapshot,
        ),
        Vec<PendingResourceRequest>,
    > {
        let resources = self.staged.finish()?;
        let snapshot = self.staged.response_snapshot();
        Ok((
            self.staged.into_document(),
            self.source_response,
            resources,
            snapshot,
        ))
    }
}

#[cfg(feature = "livery")]
impl<Fetch> LiverySessionEngine<Fetch> {
    pub fn new(fetcher: Fetch) -> Self {
        Self {
            fetcher,
            author_css: Vec::new(),
            resource_limits: ResourceLimits::default(),
            decode_options: HtmlDecodeOptions::default(),
            validation_message_catalog: Default::default(),
            host_layer: None,
        }
    }

    /// Add host-supplied author sheets before the document's own inline
    /// sheets. This keeps lane policy configurable at registration time.
    pub fn with_author_css(
        fetcher: Fetch,
        sheets: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            fetcher,
            author_css: sheets.into_iter().map(Into::into).collect(),
            resource_limits: ResourceLimits::default(),
            decode_options: HtmlDecodeOptions::default(),
            validation_message_catalog: Default::default(),
            host_layer: None,
        }
    }

    /// Ask `layer` for each top-level document's host layer at spawn.
    pub fn with_host_layer(mut self, layer: LiveryHostLayerFn) -> Self {
        self.host_layer = Some(layer);
        self
    }

    pub fn with_html_decode_options(mut self, options: HtmlDecodeOptions) -> Self {
        self.decode_options = options;
        self
    }
    /// Replace the built-in wording used for interactive validation feedback.
    pub fn with_validation_message_catalog(
        mut self,
        catalog: genet_scripted_dom::ValidationMessageCatalog,
    ) -> Self {
        self.validation_message_catalog = catalog;
        self
    }
    /// Select bounded recursive stylesheet resolution for sessions made by
    /// this host engine.
    pub fn with_resource_limits(mut self, resource_limits: ResourceLimits) -> Self {
        self.resource_limits = resource_limits;
        self
    }
}

#[cfg(feature = "livery")]
impl<Fetch: ResourceFetcher + Send + Sync> SessionEngine<Scene> for LiverySessionEngine<Fetch> {
    fn engine_id(&self) -> &str {
        document_session_api::engine_ids::ENGINE_GENET_LIVERY
    }

    fn spawn(
        &self,
        request: &SessionSpawnRequest,
    ) -> Result<Box<dyn DocumentSession<Scene>>, SessionError> {
        let navigation = genet_livery::NavigationFragment::parse(&request.address);
        let requested_resource = navigation.resource_url.as_str();
        let source_response = match &request.body {
            Some(body) => ResourceResponse {
                final_url: request.address.clone(),
                content_type: request
                    .content_type
                    .clone()
                    .or_else(|| Some("text/html".to_string())),
                bytes: body.as_bytes().to_vec(),
            },
            None => self
                .fetcher
                .fetch_response(requested_resource)
                .ok_or_else(|| {
                    SessionError::SpawnFailed(format!("could not load {requested_resource}"))
                })?,
        };
        let base_resource = source_response
            .final_url
            .split_once('#')
            .map_or(source_response.final_url.as_str(), |(resource, _)| resource)
            .to_owned();
        let decoded = match &request.body {
            Some(source) => genet_scripted_dom::html_encoding::DecodedHtmlDocument {
                source: source.clone(),
                encoding: DocumentEncoding::default(),
            },
            None => decode_html_document(
                &source_response.bytes,
                source_response.content_type.as_deref(),
                self.decode_options,
            ),
        };
        // Script-free HTML still uses the mutable DOM backing. Form controls
        // need one retained value plane even when JavaScript is disabled;
        // ScriptedDom supplies LayoutDomMut without constructing a JS runtime.
        let mut dom = {
            let _parse = genet_livery::phase::span(genet_livery::phase::Phase::Parse);
            genet_scripted_dom::ScriptedDom::from_serialized_document(&decoded.source)
        };
        let document = dom.document();
        dom.set_document_encoding(document, decoded.encoding);
        dom.set_html_decode_options(self.decode_options);
        let navigation = genet_livery::NavigationFragment::parse(&redirected_navigation_address(
            &request.address, &source_response.final_url));
        self.spawn_livery_document(request, dom, base_resource, source_response, navigation)
    }
    fn spawn_request(&self, spawn: &SessionSpawnRequest, request: &SessionDocumentRequest)
        -> Result<SessionRequestSpawnResult<Scene>, SessionError> {
        self.spawn_document_request(spawn, request)
    }

}

/// The first element whose `id` attribute is exactly `id`, in document order.
/// Livery keeps no id index, so the host mutation seam pays one pre-order walk
/// per batch rather than per mutation.
#[cfg(feature = "livery")]
pub(crate) fn element_with_id<D: LayoutDom>(dom: &D, id: &str) -> Option<D::NodeId> {
    fn walk<D: LayoutDom>(dom: &D, node: D::NodeId, id: &str) -> Option<D::NodeId> {
        let matched = dom
            .attribute(node, &Namespace::default(), &LocalName::from("id"))
            .is_some_and(|value| value == id);
        if matched {
            return Some(node);
        }
        dom.dom_children(node)
            .collect::<Vec<_>>()
            .into_iter()
            .find_map(|child| walk(dom, child, id))
    }
    walk(dom, dom.document(), id)
}

/// One detached element with an optional class and one optional text child.
#[cfg(feature = "livery")]
fn new_element<D: LayoutDomMut>(
    dom: &mut D,
    qual: &dyn Fn(&str) -> QualName,
    tag: &str,
    class: Option<&str>,
    text: Option<&str>,
) -> D::NodeId {
    let child = dom.create_element(qual(tag));
    if let Some(class) = class {
        dom.set_attribute(child, qual("class"), class);
    }
    if let Some(text) = text {
        let text_node = dom.create_text(text);
        dom.append_child(child, text_node);
    }
    child
}

/// Every element `id` beginning with `prefix`, in document order.
#[cfg(feature = "livery")]
fn collect_ids_with_prefix<D: LayoutDom>(
    dom: &D,
    node: D::NodeId,
    prefix: &str,
    out: &mut Vec<String>,
) {
    if let Some(value) = dom.attribute(node, &Namespace::default(), &LocalName::from("id"))
        && value.starts_with(prefix)
    {
        out.push(value.to_owned());
    }
    for child in dom.dom_children(node).collect::<Vec<_>>() {
        collect_ids_with_prefix(dom, child, prefix, out);
    }
}

/// A trait object over the engine's own fetcher, so the frame builder can take
/// `Option<&dyn ResourceFetcher>` without the whole child-frame path becoming
/// generic over the engine's `Fetch` parameter.
#[cfg(feature = "livery")]
fn as_dyn_fetcher<F: ResourceFetcher>(fetcher: &F) -> &dyn ResourceFetcher {
    fetcher
}

#[cfg(feature = "livery")]
impl<Fetch: ResourceFetcher> LiverySessionEngine<Fetch> {
    pub fn spawn_document_request(&self, spawn: &SessionSpawnRequest, request: &SessionDocumentRequest)
        -> Result<SessionRequestSpawnResult<Scene>, SessionError>
    {
        if spawn.body.is_some() || spawn.address != request.url {
            return Err(SessionError::Unsupported("request spawn address or Unicode source mismatch".into()));
        }
        let transport = genet_host_api::ResourceRequest {
            url: request.url.clone(), method: request.method.clone(), headers: request.headers.clone(),
            body: request.body.clone(), cache: request.cache.clone(), redirect: request.redirect.clone(),
            mode: request.mode.clone(), referrer: request.referrer.clone(),
            referrer_policy: request.referrer_policy.clone(), credentials: request.credentials.clone(),
            integrity: request.integrity.clone(),
            upgrade_insecure_requests: false, block_all_mixed_content: false,
        };
        let response = self.fetcher.fetch_request(&transport)
            .ok_or_else(|| SessionError::SpawnFailed(format!("could not load {}", request.url)))?;
        if matches!(response.status, 0 | 204 | 205)
            || !matches!(response.response_type.as_str(), "basic" | "cors" | "default") {
            return Err(SessionError::Unsupported("response cannot install a document".into()));
        }
        let navigation_address = redirected_navigation_address(&request.url, &response.final_url);
        let navigation = genet_livery::NavigationFragment::parse(&navigation_address);
        let source_response: ResourceResponse = response.into_legacy_response();
        let base_resource = source_response.final_url.split('#').next().unwrap_or("").to_owned();
        let decoded = decode_html_document(&source_response.bytes,
            source_response.content_type.as_deref(), self.decode_options);
        let mut dom = genet_scripted_dom::ScriptedDom::from_serialized_document(&decoded.source);
        let document = dom.document();
        dom.set_document_encoding(document, decoded.encoding);
        dom.set_html_decode_options(self.decode_options);
        let session = self.spawn_livery_document(spawn, dom, base_resource, source_response, navigation)?;
        Ok(SessionRequestSpawnResult { session, navigation_address })
    }

    fn spawn_livery_document(
        &self,
        request: &SessionSpawnRequest,
        dom: genet_scripted_dom::ScriptedDom,
        base_resource: String,
        source_response: ResourceResponse,
        navigation: genet_livery::NavigationFragment,
    ) -> Result<Box<dyn DocumentSession<Scene>>, SessionError> {
        let (resources, snapshot) = ResolvedDocumentResources::resolve_with_limits_and_snapshot(
            &dom,
            Some(&base_resource),
            &self.fetcher,
            self.resource_limits,
        );
        self.spawn_livery_document_with_resources(
            request,
            dom,
            source_response,
            navigation,
            resources,
            snapshot,
            Some(as_dyn_fetcher(&self.fetcher)),
        )
    }
}

#[cfg(feature = "livery")]
impl<Fetch> LiverySessionEngine<Fetch> {
    /// Complete a browser-host preparation.  The opaque preparation owns both
    /// the source snapshot and the DOM which produced its ledger, making a
    /// source/ledger mismatch unrepresentable at this boundary.
    pub fn spawn_prepared(
        &self,
        request: &SessionSpawnRequest,
        preparation: LiveryResourcePreparation,
    ) -> Result<Box<dyn DocumentSession<Scene>>, SessionError> {
        if preparation.requested_address != request.address {
            return Err(SessionError::SpawnFailed(
                "prepared Livery resources belong to a different navigation".to_owned(),
            ));
        }
        let (dom, source_response, resources, snapshot) =
            preparation.finish().map_err(|pending| {
                SessionError::SpawnFailed(format!(
                    "prepared Livery resources still pending: {pending:?}"
                ))
            })?;
        let navigation = genet_livery::NavigationFragment::parse(&redirected_navigation_address(
            &request.address,
            &source_response.final_url,
        ));
        // An asynchronous prepared spawn has no fetcher here: the staged
        // resolution already fetched every frame's *source*, so the children
        // render, but their own linked stylesheets and images stay
        // undiscovered. Named residual, not a silent difference.
        self.spawn_livery_document_with_resources(
            request,
            dom,
            source_response,
            navigation,
            resources,
            snapshot,
            None,
        )
    }

    fn spawn_livery_document_with_resources(
        &self,
        request: &SessionSpawnRequest,
        dom: genet_scripted_dom::ScriptedDom,
        source_response: ResourceResponse,
        navigation: genet_livery::NavigationFragment,
        resources: ResolvedDocumentResources,
        snapshot: ResourceResponseSnapshot,
        fetcher: Option<&dyn ResourceFetcher>,
    ) -> Result<Box<dyn DocumentSession<Scene>>, SessionError> {
        let encoding = dom.document_encoding(dom.document()).unwrap_or_default();
        let decode_options = dom.html_decode_options();
        let layer = self
            .host_layer
            .as_ref()
            .map(|layer| layer(&dom, resources.document_url.as_deref()))
            .unwrap_or_default();
        let mut sheets = self
            .author_css
            .iter()
            .chain(&layer.css)
            .enumerate()
            .map(|(document_order, text)| ResolvedStylesheet {
                // Resource-resolved sheet ids begin at zero. Keep injected
                // host sheets in a disjoint range when the vectors join.
                sheet_id: u64::MAX.saturating_sub(document_order as u64),
                owner: StylesheetOwner::Inline,
                owner_node: None,
                source_url: None,
                requested_url: None,
                content_type: None,
                media: None,
                imports: Vec::new(),
                import_parent: None,
                text: text.clone(),
                document_order: document_order as u64,
            })
            .collect::<Vec<_>>();
        sheets.extend(resources.stylesheets.iter().cloned());
        let (width, height) = request.viewport;
        let mut styles = genet_livery::StyleSet::cambium_resources(&sheets);
        styles.set_document_base_url(resources.document_url.as_deref());
        let mut doc = genet_livery::LiveryDocument::new(
            dom,
            styles,
            genet_livery::Device::screen(width as f32, height as f32),
        );
        // A top-level page owns its canvas; child frames stay transparent.
        doc.set_opaque_canvas(true);
        for (url, image) in layer.vectors {
            doc.set_vector_image(url, Some(image));
        }
        for resource in &resources.resources {
            match resource.kind {
                ResourceKind::Image => {
                    doc.set_image_resource(resource.resolved_url.clone(), resource.bytes.clone());
                },
                ResourceKind::Font => {
                    doc.set_font_resource(resource.resolved_url.clone(), resource.bytes.clone());
                },
            }
        }
        let mut contexts = crate::browsing_context::BrowsingContextTree::new(
            navigation.script_visible_url.clone(),
        );
        let top = contexts.top();
        let base_url = resources.document_url.clone();
        let mut ancestors = base_url.iter().cloned().collect::<Vec<_>>();
        let frames = super::frames::build_child_frames(
            &mut contexts,
            top,
            base_url.as_deref(),
            &resources.frames,
            &super::frames::FrameBuild {
                snapshot: &snapshot,
                parent_encoding: encoding,
                decode_options,
                fetcher,
                limits: self.resource_limits,
                author_css: &self.author_css,
            },
            &mut ancestors,
            0,
        );
        Ok(Box::new(LiveryDocumentSession {
            doc,
            address: navigation.script_visible_url.clone(),
            focused_node: None,
            editor: None,
            pending_key_text: None,
            editor_drag: None,
            active_form: None,
            pressed_submit: None,
            pressed_target: None,
            pending_submission: None,
            latest_submission: None,
            validation_message_catalog: self.validation_message_catalog.clone(),
            validation_notice: RefCell::new(None),
            next_validation_notice_sequence: 0,
            validation_alert_id: Cell::new(None),
            last_error: None,
            resources,
            source_response,
            find_state: DocumentFindState::empty(DocumentFindQuery::default()),
            find_ranges: Vec::new(),
            pending_fragment: (!navigation.text_directives.is_empty()
                || navigation.element_fragment.is_some())
            .then_some(navigation),
            zoom: DocumentZoomState::clamped(1.0, LIVERY_PAGE_ZOOM_MIN, LIVERY_PAGE_ZOOM_MAX),
            a11y_revision: Cell::new(0),
            a11y_cache: RefCell::new(None),
            text_input_zoom: None,
            contexts,
            frames,
        }))
    }
}

#[cfg(feature = "livery")]
fn redirected_navigation_address(requested: &str, final_url: &str) -> String {
    if final_url.contains('#') { return final_url.to_owned(); }
    requested.split_once('#').map_or_else(|| final_url.to_owned(),
        |(_, fragment)| format!("{final_url}#{fragment}"))
}

/// Render each child browsing context at its used content size and splice its
/// paint commands into the parent's replaced box.
///
/// Why a paint-list splice rather than the producer-texture path
/// (`ExternalTextureDraw` / `compose_external_texture`), which `paint_list_api`
/// itself names as an iframe candidate:
///
/// - A child browsing context produces a *paint list*, not a GPU texture.
///   Taking the texture route means rasterizing every child to an offscreen
///   target every frame, which needs a device — so the reftest lane's software
///   comparison and Ortet's capture would see an empty box.
/// - External-texture draws are composited by the host after the scene, which
///   puts them outside the scene's clip and transform stack. The parent's
///   `overflow`, `border-radius`, ancestor transforms and stacking order would
///   not apply to the child.
/// - The slot mechanism already records the frame's place *while* the parent's
///   clips and stacking context are live, so a spliced child inherits all of
///   them with no primitive rewritten on either side.
///
/// The texture route stays the right one for a child that must be produced on
/// another thread or device. Nothing here forecloses it: `FrameSlot` carries
/// the destination rectangle either way.
#[cfg(feature = "livery")]
fn composite_child_frames(
    list: &mut genet_livery::LiveryPaintList,
    frames: &mut [super::frames::ChildFrame],
) {
    if frames.is_empty() || list.frame_slots().is_empty() {
        return;
    }
    // Each slot's content box is the child's viewport, which only exists once
    // the parent is laid out — so the children are rendered here, between the
    // parent's layout and its translation into a scene, rather than at spawn.
    let slots = list.frame_slots().to_vec();
    let mut rendered: Vec<(u64, Vec<paint_list_api::PaintCmd>)> = Vec::new();
    for slot in &slots {
        let Some(frame) = find_frame_mut(frames, slot.owner_node) else {
            continue;
        };
        let width = slot.content_rect.width().max(0.0).round() as u32;
        let height = slot.content_rect.height().max(0.0).round() as u32;
        if width == 0 || height == 0 {
            continue;
        }
        let Some(child_list) = render_child(frame, width, height) else {
            continue;
        };
        rendered.push((slot.owner_node, list.absorb_frame_commands(&child_list)));
    }
    list.splice_frame_slots(|owner| {
        rendered
            .iter()
            .find(|(node, _)| *node == owner)
            .map(|(_, commands)| commands.clone())
    });
}

/// Render one child at `width` x `height`, recursing into its own frames
/// first so a grandchild is already composited into the child's list.
#[cfg(feature = "livery")]
fn render_child(
    frame: &mut super::frames::ChildFrame,
    width: u32,
    height: u32,
) -> Option<genet_livery::LiveryPaintList> {
    let document = frame.document.as_mut()?;
    frame.last_size = (width, height);
    let mut list = document.frame(width, height).ok()?;
    composite_child_frames(&mut list, &mut frame.children);
    Some(list)
}

#[cfg(feature = "livery")]
fn find_frame_mut(
    frames: &mut [super::frames::ChildFrame],
    owner_node: u64,
) -> Option<&mut super::frames::ChildFrame> {
    frames
        .iter_mut()
        .find(|frame| frame.owner_node == owner_node)
}

/// Retained Livery document session. The document owns the resolved style and
/// fragment planes, so this adapter only translates the session contract.
#[cfg(feature = "livery")]
pub struct LiveryDocumentSession {
    pub(crate) doc: genet_livery::LiveryDocument<genet_scripted_dom::ScriptedDom>,
    address: String,
    pub(crate) focused_node: Option<genet_scripted_dom::NodeId>,
    pub(crate) editor: Option<EditableControl>,
    pending_key_text: Option<bool>,
    editor_drag: Option<EditableDrag>,
    pub(crate) active_form: Option<genet_scripted_dom::NodeId>,
    pressed_submit: Option<genet_scripted_dom::NodeId>,
    pressed_target: Option<genet_scripted_dom::NodeId>,
    pending_submission: Option<SessionEncodedFormSubmission>,
    latest_submission: Option<SessionFormSubmission>,
    validation_message_catalog: genet_scripted_dom::ValidationMessageCatalog,
    validation_notice: RefCell<Option<NativeValidationNotice>>,
    next_validation_notice_sequence: u64,
    validation_alert_id: Cell<Option<(u64, DocumentA11yNodeId)>>,
    last_error: Option<String>,
    pub(crate) resources: ResolvedDocumentResources,
    source_response: ResourceResponse,
    find_state: DocumentFindState,
    find_ranges: Vec<genet_livery::TextRange<genet_scripted_dom::NodeId>>,
    pending_fragment: Option<genet_livery::NavigationFragment>,
    zoom: DocumentZoomState,
    a11y_revision: Cell<u64>,
    a11y_cache: RefCell<Option<DocumentA11yProjection>>,
    text_input_zoom: Option<f32>,
    /// This session's browsing-context tree, rooted at the top-level context
    /// the session's own document holds.
    contexts: crate::browsing_context::BrowsingContextTree,
    /// The child browsing contexts of *this* document, each carrying its own
    /// children. The tree above is the identity and policy plane; this is the
    /// retained-document plane, joined by container `opaque_id`.
    frames: Vec<super::frames::ChildFrame>,
}

#[cfg(feature = "livery")]
struct NativeValidationNotice {
    node: genet_scripted_dom::NodeId,
    sequence: u64,
    message: String,
    bounds: Option<[f32; 4]>,
}

/// Livery's page-zoom bounds — engine policy, matching the range a Chromium
/// user agent enforces. The requested factor stays the caller's, and this lane
/// quantizes nothing further: the host's ladder is the only stepping.
#[cfg(feature = "livery")]
const LIVERY_PAGE_ZOOM_MIN: f32 = 0.25;
#[cfg(feature = "livery")]
const LIVERY_PAGE_ZOOM_MAX: f32 = 5.0;

#[cfg(feature = "livery")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EditableKind {
    Input,
    Textarea,
}

#[cfg(feature = "livery")]
pub(crate) struct EditableControl {
    pub(crate) node: genet_scripted_dom::NodeId,
    pub(crate) kind: EditableKind,
    pub(crate) composition: Option<String>,
}

#[cfg(feature = "livery")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct EditableDrag {
    source: genet_scripted_dom::NodeId,
    anchor: usize,
}

#[cfg(feature = "livery")]
impl LiveryDocumentSession {
    pub fn document(&self) -> &genet_livery::LiveryDocument<genet_scripted_dom::ScriptedDom> {
        &self.doc
    }

    /// Redirect-final document identity, retaining an explicitly requested
    /// fragment when this session was prepared by an asynchronous host.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// This session's browsing-context tree: the top-level context plus every
    /// nested one, with each context's active document, origin, sandbox flags
    /// and session history.
    pub fn browsing_contexts(&self) -> &crate::browsing_context::BrowsingContextTree {
        &self.contexts
    }

    /// What each `<iframe>` in this session settled to, parent before child.
    pub fn frame_load_reports(&self) -> Vec<super::frames::FrameLoadReport> {
        let mut reports = Vec::new();
        super::frames::ChildFrame::reports(&self.frames, &self.contexts, &mut reports);
        reports
    }

    /// Hit-test a point in this document, descending into a child browsing
    /// context when the point lands inside one.
    ///
    /// Returns the innermost context the point is in and the node within
    /// *that* context's document, so a caller never has to guess which
    /// document a returned node belongs to — which is the whole reason this
    /// exists beside `LiveryDocument::hit_test` rather than inside it.
    pub fn hit_test_frames(
        &self,
        x: f32,
        y: f32,
    ) -> Option<(
        crate::browsing_context::BrowsingContextId,
        genet_scripted_dom::NodeId,
    )> {
        let (x, y) = self.to_css_point(x, y);
        let mut context = self.contexts.top();
        let mut frames = &self.frames;
        let mut document = &self.doc;
        let (mut x, mut y) = (x, y);
        loop {
            let node = document.hit_test(x, y)?;
            let is_frame = document
                .dom()
                .element_name(node)
                .is_some_and(|name| name.local.as_str().eq_ignore_ascii_case("iframe"));
            if !is_frame {
                return Some((context, node));
            }
            // Descend: the child's coordinates are the parent's minus the
            // frame's content-box origin. A frame with no loaded document is
            // the answer itself.
            let owner =
                <genet_scripted_dom::ScriptedDom as LayoutDom>::opaque_id(document.dom(), node);
            let Some(child) = super::frames::ChildFrame::find(frames, owner) else {
                return Some((context, node));
            };
            let Some(child_document) = child.document.as_ref() else {
                return Some((context, node));
            };
            let Some([rect_x, rect_y, _, _]) = document.content_rect(node) else {
                return Some((context, node));
            };
            x -= rect_x;
            y -= rect_y;
            context = child.context;
            frames = &child.children;
            document = child_document;
        }
    }

    /// Replace one native text control from its document-local accessibility
    /// identity.
    ///
    /// `local_node_id` is the un-namespaced AccessKit node id emitted by
    /// this session's retained Livery tree. It is deliberately not a general
    /// DOM mutation surface: only live, enabled, writable text-like inputs and
    /// textareas accept a replacement. Pelt owns namespacing that local id into
    /// its composite tree and must reject stale session identities before
    /// calling here.
    pub fn replace_accessible_text_value(&mut self, local_node_id: u64, value: &str) -> bool {
        let node = genet_scripted_dom::NodeId::from_raw(local_node_id);
        if !self.doc.dom().is_live(node) {
            return false;
        }
        let Some(kind) = self.accessible_text_kind(node) else {
            return false;
        };

        // The arena record is shared by script, accessibility, layout and the
        // native editor. Keep only composition mechanics in the host editor.
        self.activate_editable(node, kind);
        let replaced = self.replace_control_value(node, value);
        if let Some(editor) = self.editor.as_mut() {
            editor.composition = None;
        }
        replaced
    }

    /// Reveal a retained Livery node through its active nested scrollports.
    pub fn scroll_accessible_node_into_view(&mut self, local_node_id: u64) -> bool {
        let node = genet_scripted_dom::NodeId::from_raw(local_node_id);
        self.doc.dom().is_live(node) && self.doc.scroll_accessible_node_into_view(node)
    }

    /// Resolve an accessible node to a visible retained pointer target in CSS
    /// space.
    ///
    /// Pelt owns its composite-tree identity and session-generation checks.
    /// Livery owns clipping and hit testing, so a failed query is inert rather
    /// than a request for the host to guess coordinates from accessibility
    /// bounds. The host owns the CSS-to-presentation transform before it sends
    /// ordinary press and release input back through this session.
    pub fn accessible_pointer_target(&self, local_node_id: u64) -> Option<(f32, f32)> {
        let node = genet_scripted_dom::NodeId::from_raw(local_node_id);
        self.doc
            .dom()
            .is_live(node)
            .then_some(node)
            .and_then(|node| self.doc.accessible_pointer_target(node))
    }

    /// The applied page-zoom factor in presentation pixels per CSS pixel.
    ///
    /// A host composing Livery's retained semantics into a larger tree uses
    /// this with its own content-hole transform. The session continues to own
    /// zoom bounds and all document-local coordinate conversion.
    pub fn page_zoom(&self) -> f32 {
        self.zoom()
    }

    /// The effective page zoom: presentation pixels per CSS pixel.
    ///
    /// The retained [`genet_livery::LiveryDocument`] works only in CSS pixels.
    /// Everything crossing the session boundary — pointer coordinates in,
    /// link rects, text targets, find reveals, and content heights out — is in
    /// the host's presentation space, so this factor converts between them and
    /// nothing below this type ever sees it.
    fn zoom(&self) -> f32 {
        self.zoom.applied
    }

    /// Presentation-space point → CSS space.
    fn to_css_point(&self, x: f32, y: f32) -> (f32, f32) {
        let zoom = self.zoom();
        (x / zoom, y / zoom)
    }

    /// Presentation-space length or offset → CSS space.
    fn to_css_length(&self, length: f32) -> f32 {
        length / self.zoom()
    }

    /// CSS-space length or offset → presentation space.
    fn to_presentation_length(&self, length: f32) -> f32 {
        length * self.zoom()
    }

    /// The CSS viewport this presentation viewport covers. Layout and media
    /// queries run against this shrunk box, which is what makes zoom a
    /// user-agent document scale rather than a CSS `zoom` on the root.
    fn css_viewport(&self, width: u32, height: u32) -> (u32, u32) {
        let zoom = self.zoom();
        (
            ((width as f32 / zoom).round() as u32).max(1),
            ((height as f32 / zoom).round() as u32).max(1),
        )
    }

    /// Build the neutral projection from the last completed Livery layout,
    /// then move its CSS geometry into this session's presentation viewport.
    /// The projection helper owns semantic traversal; this adapter owns page
    /// scroll and page-zoom transforms at the session boundary.
    fn unrevisioned_accessibility_projection(&self) -> Option<DocumentA11yProjection> {
        let fragments = self.doc.retained_layout()?;
        let projection = genet_render::document_a11y_projection_with_style(
            self.doc.dom(),
            fragments,
            self.focused_node,
            0,
            Some(self.doc.element_scroll()),
            &genet_render::A11yStyleQueries {
                generated: &|node| self.doc.generated_text(node),
                rendered: &|node| self.doc.rendered_visible(node),
            },
        );
        let (scroll_x, scroll_y) = self.doc.scroll();
        let zoom = self.zoom();
        let nodes = projection
            .nodes()
            .iter()
            .cloned()
            .map(|mut node| {
                let pointer_target = node
                    .actions
                    .iter()
                    .any(|action| {
                        matches!(
                            action,
                            DocumentA11yAction::Click | DocumentA11yAction::ScrollIntoView
                        )
                    })
                    .then(|| {
                        Some(genet_scripted_dom::NodeId::from_raw(node.id.get()))
                            .filter(|node| self.doc.dom().is_live(*node))
                            .and_then(|node| self.doc.accessible_pointer_target(node))
                    })
                    .flatten();
                if node.state.disabled || node.state.hidden || pointer_target.is_none() {
                    node.actions
                        .retain(|action| *action != DocumentA11yAction::Click);
                } else if node.actions.contains(&DocumentA11yAction::ScrollIntoView)
                    && !node.actions.contains(&DocumentA11yAction::Click)
                {
                    // The canonical DOM walk stays conservative below an
                    // active scrollport. Once Livery can supply a current,
                    // clip-aware pointer target, the session may advertise
                    // Click without making Pelt understand Livery geometry.
                    node.actions.push(DocumentA11yAction::Click);
                }
                if let Some(bounds) = node.bounds.as_mut() {
                    bounds.x = (bounds.x - scroll_x) * zoom;
                    bounds.y = (bounds.y - scroll_y) * zoom;
                    bounds.width *= zoom;
                    bounds.height *= zoom;
                }
                node
            })
            .collect();
        let projection = DocumentA11yProjection::new(
            0,
            projection.support().clone(),
            projection.root(),
            nodes,
        );
        self.retire_validation_notice();
        let notice = self.validation_notice.borrow();
        Some(super::with_validation_alert(
            projection,
            notice.as_ref().map(|notice|
                (notice.sequence, notice.message.as_str(), notice.bounds)),
            &self.validation_alert_id,
        ))
    }

    fn retire_validation_notice(&self) {
        let dom = self.doc.dom();
        let retired = self.validation_notice.borrow().as_ref().is_some_and(|notice| {
            !dom.is_live(notice.node)
                || dom.tree_root(notice.node) != Some(dom.document())
                || !dom.form_control_validity(notice.node)
                    .is_some_and(|v| v.will_validate && !v.flags.valid())
        });
        if retired {
            self.validation_notice.borrow_mut().take();
        }
    }

    fn current_accessibility_projection(&self) -> Option<DocumentA11yProjection> {
        let fresh = self.unrevisioned_accessibility_projection()?;
        let unchanged = self.a11y_cache.borrow().as_ref().is_some_and(|cached| {
            cached.root() == fresh.root()
                && cached.support() == fresh.support()
                && cached.nodes() == fresh.nodes()
        });
        if unchanged {
            return self.a11y_cache.borrow().clone();
        }
        let revision = self.a11y_revision.get().saturating_add(1).max(1);
        let current = DocumentA11yProjection::new(
            revision,
            fresh.support().clone(),
            fresh.root(),
            fresh.nodes().to_vec(),
        );
        self.a11y_revision.set(revision);
        *self.a11y_cache.borrow_mut() = Some(current.clone());
        Some(current)
    }

    pub(crate) fn attribute(&self, node: genet_scripted_dom::NodeId, name: &str) -> Option<&str> {
        self.doc
            .dom()
            .attribute(node, &Namespace::default(), &LocalName::from(name))
    }

    fn tag(&self, node: genet_scripted_dom::NodeId) -> Option<&str> {
        self.doc
            .dom()
            .element_name(node)
            .map(|name| name.local.as_str())
    }

    fn aria_true(&self, node: genet_scripted_dom::NodeId, name: &str) -> bool {
        self.attribute(node, name)
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("true"))
    }

    fn ancestor_matching(
        &self,
        mut node: genet_scripted_dom::NodeId,
        predicate: impl Fn(genet_scripted_dom::NodeId, &str) -> bool,
    ) -> Option<genet_scripted_dom::NodeId> {
        loop {
            if let Some(tag) = self.tag(node)
                && predicate(node, tag)
            {
                return Some(node);
            }
            node = self.doc.dom().parent(node)?;
        }
    }

    fn form_ancestor(
        &self,
        node: genet_scripted_dom::NodeId,
    ) -> Option<genet_scripted_dom::NodeId> {
        self.doc.dom().form_control_form_owner(node)
    }

    fn editable_kind(&self, node: genet_scripted_dom::NodeId) -> Option<EditableKind> {
        match self.tag(node)? {
            tag if tag.eq_ignore_ascii_case("textarea") => Some(EditableKind::Textarea),
            tag if tag.eq_ignore_ascii_case("input") => {
                let kind = self.attribute(node, "type").unwrap_or("text");
                (!matches!(
                    kind.to_ascii_lowercase().as_str(),
                    "button"
                        | "checkbox"
                        | "file"
                        | "hidden"
                        | "image"
                        | "radio"
                        | "reset"
                        | "submit"
                ))
                .then_some(EditableKind::Input)
            },
            _ => None,
        }
    }

    /// The small native-control set on which an accessibility `SetValue` is
    /// meaningful in this script-free lane. Other input kinds either have a
    /// different value model or need type-specific validation that this
    /// session does not own yet.
    fn accessible_text_kind(&self, node: genet_scripted_dom::NodeId) -> Option<EditableKind> {
        if !self.editable_is_writable(node) {
            return None;
        }
        match self.tag(node)? {
            tag if tag.eq_ignore_ascii_case("textarea") => Some(EditableKind::Textarea),
            tag if tag.eq_ignore_ascii_case("input") => {
                let input_type = self
                    .attribute(node, "type")
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .unwrap_or("text");
                matches!(
                    input_type.to_ascii_lowercase().as_str(),
                    "text" | "search" | "email" | "tel" | "url"
                )
                .then_some(EditableKind::Input)
            },
            _ => None,
        }
    }

    fn editable_ancestor(
        &self,
        node: genet_scripted_dom::NodeId,
    ) -> Option<(genet_scripted_dom::NodeId, EditableKind)> {
        let node = self.ancestor_matching(node, |node, _tag| self.editable_kind(node).is_some())?;
        Some((node, self.editable_kind(node)?))
    }

    fn editable_is_writable(&self, node: genet_scripted_dom::NodeId) -> bool {
        self.doc.dom().can_user_edit_text_control(node)
    }

    fn is_disabled_control(&self, node: genet_scripted_dom::NodeId) -> bool {
        self.doc.dom().form_control_is_disabled(node).unwrap_or(false)
            || self.aria_true(node, "aria-disabled")
    }

    fn is_submit_control(&self, node: genet_scripted_dom::NodeId) -> bool {
        if self.is_disabled_control(node) {
            return false;
        }
        self.doc.dom().is_form_submit_button(node)
    }

    fn submit_ancestor(
        &self,
        node: genet_scripted_dom::NodeId,
    ) -> Option<genet_scripted_dom::NodeId> {
        self.ancestor_matching(node, |node, _tag| self.is_submit_control(node))
    }

    pub(crate) fn text_content(&self, node: genet_scripted_dom::NodeId) -> String {
        fn append(
            dom: &genet_scripted_dom::ScriptedDom,
            node: genet_scripted_dom::NodeId,
            out: &mut String,
        ) {
            if dom.kind(node) == NodeKind::Text
                && let Some(text) = dom.text(node)
            {
                out.push_str(text);
            }
            for child in dom.dom_children(node) {
                append(dom, child, out);
            }
        }

        let mut value = String::new();
        append(self.doc.dom(), node, &mut value);
        value
    }

    fn control_state(&self, node: genet_scripted_dom::NodeId) -> Option<FormControlState> {
        self.doc.dom().form_control_state(node)
    }

    fn write_control_selection(
        &mut self,
        node: genet_scripted_dom::NodeId,
        start: u32,
        end: u32,
        direction: SelectionDirection,
    ) -> bool {
        self.doc
            .mutate_dom(|dom| {
                dom.set_form_control_editing_selection(node, Some(start), Some(end), direction)
            })
            .0
    }

    fn replace_control_value(&mut self, node: genet_scripted_dom::NodeId, value: &str) -> bool {
        let end = value.encode_utf16().count().min(u32::MAX as usize) as u32;
        self.write_control_value_selection(node, value, end, end)
    }

    fn write_control_value_selection(
        &mut self,
        node: genet_scripted_dom::NodeId,
        value: &str,
        start: u32,
        end: u32,
    ) -> bool {
        self.doc
            .mutate_dom(|dom| dom.set_form_control_user_value(node, value, Some(start), Some(end)))
            .0
    }

    fn commit_active_edit(&mut self) {
        if let Some(node) = self.editor.as_ref().map(|editor| editor.node).or(self.focused_node) {
            self.doc
                .mutate_dom(|dom| dom.commit_form_control_user_edit(node));
        }
    }

    fn restore_live_editor(&mut self) {
        if self.editor.is_none()
            && let Some(node) = self.focused_node
            && let Some(kind) = self.editable_kind(node)
            && self.editable_is_writable(node)
        {
            self.activate_editable(node, kind);
        }
    }

    fn activate_editable(&mut self, node: genet_scripted_dom::NodeId, kind: EditableKind) {
        let new_focus = self.focused_node != Some(node);
        if new_focus && self.editor.is_some() {
            self.commit_active_edit();
        }
        self.editor_drag = None;
        if self.is_disabled_control(node) {
            self.focused_node = None;
            self.active_form = None;
            self.editor = None;
            return;
        }
        if new_focus {
            self.doc
                .mutate_dom(|dom| dom.begin_form_control_user_edit(node));
        }
        self.focused_node = Some(node);
        if !self.editable_is_writable(node) {
            self.active_form = None;
            self.editor = None;
            return;
        }
        let Some(state) = self.control_state(node) else {
            self.active_form = None;
            self.editor = None;
            return;
        };
        if let Some(editing) = self.doc.dom().form_control_editing_value(node)
            && (editing.selection_start.is_none() || editing.selection_end.is_none())
        {
            let end = editing.value.encode_utf16().count().min(u32::MAX as usize) as u32;
            let _ = self.write_control_selection(node, end, end, SelectionDirection::None);
        }
        self.active_form = self.form_ancestor(node);
        self.editor = Some(EditableControl {
            node,
            kind,
            composition: None,
        });
    }

    fn editor_text_source(
        &self,
        node: genet_scripted_dom::NodeId,
    ) -> Option<genet_scripted_dom::NodeId> {
        self.control_state(node).map(|_| node)
    }

    fn editor_owns_text_source(
        &self,
        editor: genet_scripted_dom::NodeId,
        source: genet_scripted_dom::NodeId,
    ) -> bool {
        source == editor && self.control_state(editor).is_some()
    }

    fn begin_editor_selection(&mut self, x: f32, y: f32) -> bool {
        let Some((source, anchor)) = self.doc.text_position_at_point(x, y) else {
            return false;
        };
        let Some(editor_node) = self.editor.as_ref().map(|editor| editor.node) else {
            return false;
        };
        if !self.editor_owns_text_source(editor_node, source) {
            return false;
        }
        let Some(editor_node) = self.editor.as_ref().map(|editor| editor.node) else {
            return false;
        };
        let Some(value) = self
            .doc
            .dom()
            .form_control_editing_value(editor_node)
            .map(|state| state.value)
        else {
            return false;
        };
        let caret = form_edit_utf16_offset_from_byte(&value, anchor);
        let written =
            self.write_control_selection(editor_node, caret, caret, SelectionDirection::None);
        if written {
            self.editor_drag = Some(EditableDrag { source, anchor });
        }
        written
    }

    fn extend_editor_selection(&mut self, x: f32, y: f32) -> bool {
        let Some(drag) = self.editor_drag else {
            return false;
        };
        let Some((source, focus)) = self.doc.text_position_at_point(x, y) else {
            return false;
        };
        let Some(editor_node) = self.editor.as_ref().map(|editor| editor.node) else {
            return false;
        };
        if source != drag.source || !self.editor_owns_text_source(editor_node, source) {
            return false;
        }
        let Some(value) = self
            .doc
            .dom()
            .form_control_editing_value(editor_node)
            .map(|state| state.value)
        else {
            return false;
        };
        let anchor_utf16 = form_edit_utf16_offset_from_byte(&value, drag.anchor);
        let focus_utf16 = form_edit_utf16_offset_from_byte(&value, focus);
        let direction = if drag.anchor <= focus {
            SelectionDirection::Forward
        } else {
            SelectionDirection::Backward
        };
        self.write_control_selection(
            editor_node,
            anchor_utf16.min(focus_utf16),
            anchor_utf16.max(focus_utf16),
            if anchor_utf16 == focus_utf16 {
                SelectionDirection::None
            } else {
                direction
            },
        )
    }

    /// The click path in CSS space, shared by the boundary's `click_at` and the
    /// collapsed-gesture tail of `pointer_up`, which has already converted.
    fn click_at_css(&mut self, x: f32, y: f32) -> SessionClick {
        let hit = self.doc.hit_test(x, y);
        let submit = hit.and_then(|node| self.submit_ancestor(node))
            .map(|node| (node, self.submit_position(node, x, y)));
        self.activate_hit(x, y);
        match self.doc.click_at(x, y) {
            genet_livery::ClickOutcome::None => SessionClick::Miss,
            genet_livery::ClickOutcome::Focused | genet_livery::ClickOutcome::Scrolled => {
                submit.map_or(SessionClick::Handled, |(submit, position)| self.submit_click(submit, position))
            },
            genet_livery::ClickOutcome::Navigate(href) => SessionClick::Navigate(href),
        }
    }

    fn activate_hit(&mut self, x: f32, y: f32) {
        let Some(hit) = self.doc.hit_test(x, y) else {
            self.commit_active_edit();
            self.focused_node = None;
            self.editor = None;
            self.active_form = None;
            return;
        };
        if let Some((node, kind)) = self.editable_ancestor(hit) {
            self.activate_editable(node, kind);
            return;
        }
        self.commit_active_edit();
        self.focused_node = self.ancestor_matching(hit, |node, tag| {
            !self.is_disabled_control(node)
                && (tag.eq_ignore_ascii_case("button")
                    || tag.eq_ignore_ascii_case("select")
                    || tag.eq_ignore_ascii_case("a") && self.attribute(node, "href").is_some()
                    || self.attribute(node, "tabindex").is_some())
        });
        self.editor = None;
        self.active_form = self.focused_node.and_then(|node| self.form_ancestor(node));
    }

    fn resolution_base(&self) -> String {
        let fallback = self.source_response.final_url.as_str();
        let mut stack = vec![self.doc.dom().document()];
        while let Some(node) = stack.pop() {
            if self.tag(node) == Some("base") {
                if let Some(href) = self.attribute(node, "href") {
                    return url::Url::parse(fallback).and_then(|base| base.join(href))
                        .map(|u| u.to_string()).unwrap_or_else(|_| fallback.to_owned());
                }
            }
            stack.extend(self.doc.dom().dom_children(node).collect::<Vec<_>>().into_iter().rev());
        }
        fallback.to_owned()
    }

    fn submit_form(&mut self, form: genet_scripted_dom::NodeId,
        submitter: Option<genet_scripted_dom::NodeId>, position: (u32, u32)) -> SessionClick {
        use genet_scripted_dom::form_encoding::{select_form_encoding, encode_urlencoded,
            encode_text_plain, encode_multipart_auto, UTF_8};
        use genet_scripted_dom::FormEntryValue;
        let dom = self.doc.dom();
        if dom.tree_root(form) != Some(dom.document()) || submitter.is_some_and(|id|
            !dom.is_form_submit_button(id) || dom.form_control_form_owner(id) != Some(form)
                || dom.form_control_is_disabled(id).unwrap_or(true)) {
            return SessionClick::Handled;
        }
        self.doc.mutate_dom(|dom| dom.mark_form_submission_user_validity(form));
        let dom = self.doc.dom();
        let no_validate = self.attribute(form, "novalidate").is_some()
            || submitter.is_some_and(|id| self.attribute(id, "formnovalidate").is_some());
        if !no_validate {
            let invalid = dom.associated_form_controls(form).into_iter().find(|id|
                dom.form_control_validity(*id).is_some_and(|v| v.will_validate && !v.flags.valid()));
            if let Some(node) = invalid {
                let message = dom.form_control_validation_message(node, &self.validation_message_catalog)
                    .unwrap_or_default();
                self.next_validation_notice_sequence = self.next_validation_notice_sequence
                    .checked_add(1)
                    .expect("validation notice sequence exhausted");
                *self.validation_notice.get_mut() = Some(NativeValidationNotice {
                    node,
                    sequence: self.next_validation_notice_sequence,
                    message,
                    bounds: None,
                });
                return SessionClick::Handled;
            }
        }
        let choose = |name: &str, override_name: &str| submitter
            .and_then(|id| self.attribute(id, override_name)).or_else(|| self.attribute(form, name));
        let method = choose("method", "formmethod").unwrap_or("get");
        if method.eq_ignore_ascii_case("dialog") { return SessionClick::Handled; }
        let post = method.eq_ignore_ascii_case("post");
        let mut target = choose("target", "formtarget").unwrap_or("").to_owned();
        if target.is_empty() {
            let mut stack = vec![dom.document()];
            while let Some(node) = stack.pop() {
                if self.tag(node) == Some("base") && self.attribute(node, "target").is_some() {
                    target = self.attribute(node, "target").unwrap().to_owned(); break;
                }
                stack.extend(dom.dom_children(node).collect::<Vec<_>>().into_iter().rev());
            }
        }
        let action = choose("action", "formaction").filter(|v| !v.is_empty()).unwrap_or(&self.address).to_owned();
        let encoding = select_form_encoding(self.attribute(form, "accept-charset"),
            dom.document_encoding(dom.document()).map(|e| e.encoding).unwrap_or(UTF_8));
        let Ok(entries) = dom.form_submission_entries(form, submitter, encoding.name(), position) else {
            return SessionClick::Handled;
        };
        let fields = entries.iter().map(|entry| (entry.name.clone(), match &entry.value {
            FormEntryValue::Text(value) => value.clone(),
            FormEntryValue::File { file, .. } => file.name.clone(),
        })).collect();
        let legacy = SessionFormSubmission { action: action.clone(),
            method: if post { SessionFormMethod::Post } else { SessionFormMethod::Get }, fields };
        if !target.is_empty() && !["_self", "_parent", "_top"].iter().any(|t| target.eq_ignore_ascii_case(t)) {
            self.active_form = Some(form); self.latest_submission = Some(legacy);
            return SessionClick::Submit(action);
        }
        let resolved = url::Url::parse(&self.resolution_base()).and_then(|base| base.join(&action));
        let Ok(mut url) = resolved else {
            self.active_form = Some(form); self.latest_submission = Some(legacy);
            return SessionClick::Submit(action);
        };
        if !matches!(url.scheme(), "http" | "https") {
            self.active_form = Some(form); self.latest_submission = Some(legacy);
            return SessionClick::Submit(action);
        }
        let (body, headers) = if post {
            let encoded = match choose("enctype", "formenctype").unwrap_or("").to_ascii_lowercase().as_str() {
                "multipart/form-data" => match encode_multipart_auto(&entries, encoding) {
                    Ok(body) => body, Err(_) => return SessionClick::Handled,
                },
                "text/plain" => genet_scripted_dom::form_encoding::EncodedFormBody {
                    bytes: encode_text_plain(&entries, encoding), content_type: "text/plain".into(),
                },
                _ => genet_scripted_dom::form_encoding::EncodedFormBody {
                    bytes: encode_urlencoded(&entries, encoding), content_type: "application/x-www-form-urlencoded".into(),
                },
            };
            (Some(encoded.bytes), vec![("Content-Type".into(), encoded.content_type)])
        } else {
            let bytes = encode_urlencoded(&entries, encoding);
            url.set_query(Some(std::str::from_utf8(&bytes).expect("ASCII form query")));
            (None, Vec::new())
        };
        let referrer_policy = if self.attribute(form, "rel").is_some_and(|rel|
            rel.split_ascii_whitespace().any(|v| v.eq_ignore_ascii_case("noreferrer"))) {
            "no-referrer"
        } else { "" };
        let request = SessionDocumentRequest { url: url.to_string(), method: if post { "POST" } else { "GET" }.into(),
            headers, body, cache: "default".into(), redirect: "follow".into(), mode: "navigate".into(),
            referrer: self.address.clone(), referrer_policy: referrer_policy.into(),
            credentials: "include".into(), integrity: String::new() };
        self.active_form = Some(form);
        self.latest_submission = Some(legacy);
        self.pending_submission = Some(SessionEncodedFormSubmission { request, target });
        SessionClick::Submit(action)
    }

    // Capture CSS-local coordinates while the hit-test layout is retained;
    // focusing the control can discard it before submission runs.
    fn submit_position(&self, submit: genet_scripted_dom::NodeId, x: f32, y: f32) -> (u32, u32) {
        self.doc.fragment_rect(submit).map_or((0, 0), |[left, top, _, _]|
            ((x - left).max(0.0).floor() as u32, (y - top).max(0.0).floor() as u32))
    }

    fn submit_click(&mut self, submit: genet_scripted_dom::NodeId, position: (u32, u32)) -> SessionClick {
        let Some(form) = self.form_ancestor(submit) else { return SessionClick::Handled; };
        self.submit_form(form, Some(submit), position)
    }

    fn edit_control(&mut self, command: FormEditCommand<'_>) -> bool {
        self.restore_live_editor();
        let Some(node) = self.editor.as_ref().map(|editor| editor.node) else {
            return false;
        };
        self.doc
            .mutate_dom(|dom| dom.apply_form_control_user_edit(node, command))
            .0
            .accepted()
    }

    fn insert_text(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        let accepted = self.edit_control(FormEditCommand::Insert(text));
        if accepted && let Some(editor) = self.editor.as_mut() {
            editor.composition = None;
        }
        accepted
    }

    pub(crate) fn delete_backward(&mut self) -> bool {
        self.edit_control(FormEditCommand::DeleteBackward)
    }

    fn delete_forward(&mut self) -> bool {
        self.edit_control(FormEditCommand::DeleteForward)
    }

    fn move_caret(&mut self, direction: i8) -> bool {
        self.edit_control(if direction < 0 {
            FormEditCommand::MoveLeft
        } else {
            FormEditCommand::MoveRight
        })
    }

    pub(crate) fn collect_focusable(
        &self,
        node: genet_scripted_dom::NodeId,
        out: &mut Vec<genet_scripted_dom::NodeId>,
    ) {
        if let Some(tag) = self.tag(node)
            && !self.is_disabled_control(node)
            && (matches!(
                tag.to_ascii_lowercase().as_str(),
                "button" | "input" | "select" | "textarea"
            ) || tag.eq_ignore_ascii_case("a") && self.attribute(node, "href").is_some()
                || self.attribute(node, "tabindex").is_some())
        {
            out.push(node);
        }
        for child in self.doc.dom().dom_children(node) {
            self.collect_focusable(child, out);
        }
    }

    /// The immutable host-owned inputs used to construct this Livery session.
    /// Hosts can inspect this ledger for a product receipt without gaining a
    /// path to mutate resources or fetch behind the host boundary.
    pub fn resource_set(&self) -> &ResolvedDocumentResources {
        &self.resources
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Replace only the host-fetched image and font ledger. The retained
    /// stylesheet graph must be unchanged; a stylesheet change belongs to the
    /// CSSOM/live-style reconciliation path, not an asset update hidden under
    /// a static document session.
    pub fn replace_resource_bytes(
        &mut self,
        next: ResolvedDocumentResources,
    ) -> Result<ResourceDelta, String> {
        if next.stylesheets != self.resources.stylesheets {
            return Err("resource replacement cannot change the stylesheet graph".to_owned());
        }
        let delta = next.resource_delta_from(&self.resources);
        if delta.is_empty() {
            self.resources = next;
            return Ok(delta);
        }
        let images = next
            .resources
            .iter()
            .filter(|resource| resource.kind == ResourceKind::Image)
            .map(|resource| (resource.resolved_url.clone(), resource.bytes.clone()));
        let fonts = next
            .resources
            .iter()
            .filter(|resource| resource.kind == ResourceKind::Font)
            .map(|resource| (resource.resolved_url.clone(), resource.bytes.clone()));
        self.doc.replace_image_resources(images);
        self.doc.replace_font_resources(fonts);
        self.resources = next;
        Ok(delta)
    }

    /// Missing or deferred dependencies observed while assembling this
    /// document. This is the Livery ledger for the selected product route.
    pub fn resource_diagnostics(&self) -> &[genet_document_resources::ResourceDiagnostic] {
        &self.resources.diagnostics
    }

    fn find_occurrences(text: &str, query: &DocumentFindQuery) -> Vec<std::ops::Range<usize>> {
        if query.text.is_empty() {
            return Vec::new();
        }
        if query.match_case {
            return text
                .match_indices(&query.text)
                .map(|(start, matched)| start..start + matched.len())
                .collect();
        }
        if text.is_ascii() && query.text.is_ascii() {
            let haystack = text.to_ascii_lowercase();
            let needle = query.text.to_ascii_lowercase();
            return haystack
                .match_indices(&needle)
                .map(|(start, matched)| start..start + matched.len())
                .collect();
        }

        let needle = query.text.to_lowercase();
        let width = query.text.chars().count();
        let boundaries: Vec<_> = text
            .char_indices()
            .map(|(index, _)| index)
            .chain(std::iter::once(text.len()))
            .collect();
        (0..boundaries.len().saturating_sub(1))
            .filter_map(|start_index| {
                let end_index = start_index.checked_add(width)?;
                let end = *boundaries.get(end_index)?;
                let start = boundaries[start_index];
                (text[start..end].to_lowercase() == needle).then_some(start..end)
            })
            .collect()
    }

    fn find_structural_context(
        &self,
        source: genet_scripted_dom::NodeId,
        matched: &str,
    ) -> (Option<String>, String) {
        let mut node = self.doc.dom().parent(source);
        let mut fallback = None;
        while let Some(candidate) = node {
            if let Some(tag) = self.tag(candidate) {
                let role = match tag {
                    "a" => "link",
                    "button" => "button",
                    "input" | "textarea" => "textbox",
                    "p" => "paragraph",
                    "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => "heading",
                    "li" => "listitem",
                    "img" => "image",
                    "label" => "label",
                    "nav" => "navigation",
                    "header" => "banner",
                    "footer" => "contentinfo",
                    "main" => "main",
                    "section" | "article" => "region",
                    _ => "group",
                };
                let label = self.text_content(candidate).trim().to_string();
                let context = (
                    Some(role.to_string()),
                    if label.is_empty() {
                        matched.to_string()
                    } else {
                        label
                    },
                );
                if role != "group" {
                    return context;
                }
                fallback.get_or_insert(context);
            }
            node = self.doc.dom().parent(candidate);
        }
        fallback.unwrap_or_else(|| (None, matched.to_string()))
    }

    fn find_matches(
        &self,
        query: &DocumentFindQuery,
    ) -> (
        Vec<DocumentFindMatch>,
        Vec<genet_livery::TextRange<genet_scripted_dom::NodeId>>,
    ) {
        fn collect_text_nodes(
            dom: &genet_scripted_dom::ScriptedDom,
            node: genet_scripted_dom::NodeId,
            out: &mut Vec<genet_scripted_dom::NodeId>,
        ) {
            if dom.kind(node) == NodeKind::Text {
                out.push(node);
            }
            for child in dom.dom_children(node) {
                collect_text_nodes(dom, child, out);
            }
        }

        let mut sources = Vec::new();
        collect_text_nodes(self.doc.dom(), self.doc.dom().document(), &mut sources);
        let mut matches = Vec::new();
        let mut ranges = Vec::new();
        for source in sources {
            let Some(text) = self.doc.dom().text(source) else {
                continue;
            };
            for range in Self::find_occurrences(text, query) {
                let Some(caret) = self.doc.caret_rect(source, range.start) else {
                    continue;
                };
                let matched = &text[range.clone()];
                let (role, label) = self.find_structural_context(source, matched);
                matches.push(DocumentFindMatch {
                    label,
                    role,
                    reveal: DocumentFindReveal::ScrollY(
                        self.to_presentation_length((self.doc.scroll().1 + caret.y).max(0.0)),
                    ),
                });
                ranges.push(genet_livery::TextRange {
                    anchor_node: source,
                    anchor_offset: range.start,
                    focus_node: source,
                    focus_offset: range.end,
                });
            }
        }
        (matches, ranges)
    }

    fn reveal_find_current(&mut self) {
        let Some(index) = self.find_state.current else {
            self.doc.select_text_range(None);
            return;
        };
        let Some(range) = self.find_ranges.get(index).copied() else {
            return;
        };
        if let Some(DocumentFindMatch {
            reveal: DocumentFindReveal::ScrollY(y),
            ..
        }) = self.find_state.matches.get(index)
        {
            let y = self.to_css_length(*y);
            self.doc.scroll_to((y - 24.0).max(0.0));
        }
        self.doc.select_text_range(Some(range));
    }
}

#[cfg(feature = "livery")]
impl DocumentSession<Scene> for LiveryDocumentSession {
    fn input(&mut self, input: SessionInput) -> SessionInputResult {
        self.pending_submission = None;
        self.latest_submission = None;
        dispatch_session_input(self, input)
    }
    fn take_encoded_form_submission(&mut self) -> Option<SessionEncodedFormSubmission> {
        self.pending_submission.take()
    }
    fn current_address(&self) -> Option<String> { Some(self.address.clone()) }

    fn document_capabilities(&self) -> DocumentCapabilities {
        DocumentCapabilities {
            find_in_page: DocumentCapabilityStatus::Supported,
            page_zoom: DocumentCapabilityStatus::Supported,
            page_capture: DocumentCapabilityStatus::unsupported(
                "Livery sessions do not capture rendered pages",
            ),
            navigation: DocumentCapabilityStatus::Partial {
                detail: "the host owns document lineage, policy, and refetch".into(),
            },
        }
    }

    fn frame(&mut self, width: u32, height: u32) -> Scene {
        self.text_input_zoom = None;
        let (css_width, css_height) = self.css_viewport(width, height);
        let mut list = match self.doc.frame(css_width, css_height) {
            Ok(list) => list,
            Err(error) => {
                self.last_error = Some(error.to_string());
                return Scene::new(width, height);
            },
        };
        if let Some(navigation) = self.pending_fragment.take() {
            let text_activated = self
                .doc
                .activate_text_directives(&navigation.text_directives);
            if !text_activated && let Some(fragment) = navigation.element_fragment.as_deref() {
                self.doc.scroll_to_element_fragment(fragment);
            }
            // The activation only changes retained selection/scroll state. It
            // deliberately reuses this session's already-loaded source.
            list = match self.doc.frame(css_width, css_height) {
                Ok(list) => list,
                Err(error) => {
                    self.last_error = Some(error.to_string());
                    return Scene::new(width, height);
                },
            };
        }
        composite_child_frames(&mut list, &mut self.frames);
        let list = list.scaled_to(self.zoom(), width, height);
        let mut scene = match paint_list_render::translate_live_paint_list(&list) {
            Ok(translated) => translated.scene,
            Err(error) => {
                self.last_error = Some(format!("paint translation: {error}"));
                return Scene::new(width, height);
            },
        };
        if let Some(selection) = self.doc.text_selection() {
            for rect in selection.rects {
                // The overlay is host-side paint, so it is placed in the
                // presentation viewport the scaled document now fills.
                let x0 = self.to_presentation_length(rect.x).max(0.0);
                let y0 = self.to_presentation_length(rect.y).max(0.0);
                let x1 = self
                    .to_presentation_length(rect.x + rect.width)
                    .min(width as f32);
                let y1 = self
                    .to_presentation_length(rect.y + rect.height)
                    .min(height as f32);
                if x0 < x1 && y0 < y1 {
                    scene.push_rect(x0, y0, x1, y1, [0.18, 0.46, 0.95, 0.34]);
                }
            }
        }
        // Host mutations may remove or disable the retained editor between
        // frames. Revoke it before querying its value or publishing geometry.
        if self.editor.as_ref().is_some_and(|editor| !self.editable_is_writable(editor.node)) {
            self.editor = None;
            self.editor_drag = None;
        }
        if self.focused_node.is_some_and(|node| !self.doc.dom().is_live(node)) {
            self.focused_node = None;
        }
        if let Some(editor) = self.editor.as_ref() {
            let editing = self.doc.dom().form_control_editing_value(editor.node);
            let value = editing
                .as_ref()
                .map(|editing| editing.value.as_str())
                .unwrap_or("");
            let start = editing
                .as_ref()
                .and_then(|state| state.selection_start)
                .unwrap_or(0);
            let end = editing
                .as_ref()
                .and_then(|state| state.selection_end)
                .unwrap_or(start);
            let start_byte = form_edit_byte_offset_from_utf16(value, start);
            let end_byte = form_edit_byte_offset_from_utf16(value, end);
            let selection = (start_byte != end_byte)
                .then(|| {
                    let (anchor, focus) = match editing
                        .as_ref()
                        .map_or(SelectionDirection::None, |state| state.selection_direction)
                    {
                        SelectionDirection::Backward => (end_byte, start_byte),
                        SelectionDirection::Forward | SelectionDirection::None => {
                            (start_byte, end_byte)
                        },
                    };
                    self.doc.selection_for_range(genet_livery::TextRange {
                        anchor_node: editor.node,
                        anchor_offset: anchor,
                        focus_node: editor.node,
                        focus_offset: focus,
                    })
                })
                .flatten();
            if let Some(selection) = selection {
                for rect in selection.rects {
                    let x0 = self.to_presentation_length(rect.x).max(0.0);
                    let y0 = self.to_presentation_length(rect.y).max(0.0);
                    let x1 = self
                        .to_presentation_length(rect.x + rect.width)
                        .min(width as f32);
                    let y1 = self
                        .to_presentation_length(rect.y + rect.height)
                        .min(height as f32);
                    if x0 < x1 && y0 < y1 {
                        scene.push_rect(x0, y0, x1, y1, [0.18, 0.46, 0.95, 0.34]);
                    }
                }
            } else {
                let caret = self
                    .editor_text_source(editor.node)
                    .and_then(|source| self.doc.caret_rect(source, end_byte))
                    .or_else(|| {
                        value.is_empty()
                            .then(|| self.doc.fragment_rect(editor.node))
                            .flatten()
                            .map(|[x, y, _width, height]| genet_livery::TextRect {
                                x: x + 1.0,
                                y: y + 1.0,
                                width: 1.0,
                                height: (height - 2.0).clamp(1.0, 16.0),
                            })
                    });
                if let Some(caret) = caret {
                    let x0 = self.to_presentation_length(caret.x).max(0.0);
                    let y0 = self.to_presentation_length(caret.y).max(0.0);
                    let x1 = self
                        .to_presentation_length(caret.x + caret.width)
                        .min(width as f32);
                    let y1 = self
                        .to_presentation_length(caret.y + caret.height)
                        .min(height as f32);
                    if x0 < x1 && y0 < y1 {
                        scene.push_rect(x0, y0, x1, y1, [0.18, 0.46, 0.95, 0.85]);
                    }
                }
            }
        }
        self.retire_validation_notice();
        let zoom = self.zoom();
        if let Some(notice) = self.validation_notice.get_mut().as_mut() {
            let mut overlay = genet_livery::LiveryPaintList::new(
                paint_list_api::DeviceIntSize::new(css_width as i32, css_height as i32),
                self.doc.generation(),
            );
            notice.bounds = self.doc.push_validation_notice(&mut overlay, &notice.message)
                .map(|[x, y, w, h]| [x * zoom, y * zoom, w * zoom, h * zoom]);
            let overlay = overlay.scaled_to(zoom, width, height);
            let overlay = match paint_list_render::translate_live_paint_list(&overlay) {
                Ok(translated) => translated.scene,
                Err(error) => {
                    self.last_error = Some(format!("paint translation: {error}"));
                    return Scene::new(width, height);
                },
            };
            scene.append_fragment(netrender::SceneFragment::from_scene(overlay));
        }
        self.last_error = None;
        self.text_input_zoom = Some(self.zoom());
        scene
    }

    fn try_frame(&mut self, width: u32, height: u32) -> Result<Scene, String> {
        let scene = self.frame(width, height);
        match &self.last_error {
            Some(error) => Err(error.clone()),
            None => Ok(scene),
        }
    }

    fn scroll_by(&mut self, dx: f32, dy: f32) -> bool {
        let (dx, dy) = self.to_css_point(dx, dy);
        self.doc.scroll_by(dx, dy)
    }

    fn scroll_at(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> bool {
        let (x, y) = self.to_css_point(x, y);
        let (dx, dy) = self.to_css_point(dx, dy);
        self.doc.scroll_at(x, y, dx, dy)
    }

    fn scroll_for_key(&mut self, key: SessionScrollKey) -> bool {
        match key {
            SessionScrollKey::LineUp => self.doc.scroll_line(-1),
            SessionScrollKey::LineDown => self.doc.scroll_line(1),
            SessionScrollKey::PageUp => self.doc.scroll_page(-1),
            SessionScrollKey::PageDown => self.doc.scroll_page(1),
            SessionScrollKey::Home => {
                let before = self.doc.scroll();
                self.doc.scroll_to(0.0);
                before != self.doc.scroll()
            },
            SessionScrollKey::End => {
                let before = self.doc.scroll();
                self.doc.scroll_to(f32::MAX);
                before != self.doc.scroll()
            },
        }
    }

    fn scroll_to(&mut self, y: f32) {
        let y = self.to_css_length(y);
        self.doc.scroll_to(y);
    }

    fn click_at(&mut self, x: f32, y: f32) -> SessionClick {
        let (x, y) = self.to_css_point(x, y);
        self.click_at_css(x, y)
    }

    fn pointer_down(&mut self, x: f32, y: f32) -> SessionClick {
        self.pending_key_text = None;
        let (x, y) = self.to_css_point(x, y);
        self.editor_drag = None;
        self.pressed_target = self.doc.hit_test(x, y);
        self.pressed_submit = self
            .doc
            .hit_test(x, y)
            .and_then(|node| self.submit_ancestor(node));
        self.activate_hit(x, y);
        if self.editor.is_some() {
            self.doc.select_text_range(None);
            if self.begin_editor_selection(x, y) {
                return SessionClick::Handled;
            }
            let _ = self.doc.click_at(x, y);
            return SessionClick::Handled;
        }
        if self.doc.begin_text_selection(x, y) {
            SessionClick::Handled
        } else if self.editor.is_some() {
            let _ = self.doc.click_at(x, y);
            SessionClick::Handled
        } else if self.pressed_submit.is_some() || self.focused_node.is_some() {
            // Links and buttons activate on the matching release. Keeping the
            // press handled starts the host's logical pointer capture without
            // replacing the session before its release arrives.
            SessionClick::Handled
        } else {
            SessionClick::Miss
        }
    }

    fn pointer_move(&mut self, x: f32, y: f32) -> bool {
        let (x, y) = self.to_css_point(x, y);
        if self.editor_drag.is_some() {
            return self.extend_editor_selection(x, y);
        }
        self.doc.extend_text_selection(x, y)
    }

    fn pointer_up(&mut self, x: f32, y: f32) -> SessionClick {
        let (x, y) = self.to_css_point(x, y);
        let pressed_target = self.pressed_target.take();
        if pressed_target.is_none() { self.pressed_submit = None; return SessionClick::Miss; }
        if self.editor_drag.is_some() {
            let _ = self.extend_editor_selection(x, y);
            self.editor_drag = None;
            self.pressed_submit = None;
            return SessionClick::Handled;
        }
        if self.doc.finish_text_selection(x, y) {
            self.pressed_submit = None;
            SessionClick::Handled
        } else {
            let released_submit = self
                .doc
                .hit_test(x, y)
                .and_then(|node| self.submit_ancestor(node));
            let pressed_submit = self.pressed_submit.take();
            if let Some(submit) = released_submit
                && Some(submit) == pressed_submit
            {
                let position = self.submit_position(submit, x, y);
                let _ = self.doc.click_at(x, y);
                self.activate_hit(x, y);
                self.submit_click(submit, position)
            } else if released_submit.is_some() || pressed_submit.is_some() {
                SessionClick::Handled
            } else if self.editor.is_some() {
                SessionClick::Handled
            } else {
                self.click_at_css(x, y)
            }
        }
    }

    fn key_input(
        &mut self,
        key: SessionKey,
        state: SessionButtonState,
        modifiers: SessionModifiers,
        _repeat: bool,
    ) -> SessionEffect {
        if state == SessionButtonState::Released {
            self.pending_key_text = None;
            return SessionEffect::Ignored;
        }
        let unmodified = !modifiers.control && !modifiers.meta && !modifiers.alt;
        self.pending_key_text = match &key {
            SessionKey::Character(_) | SessionKey::Space => Some(!self.editor.as_ref().is_some_and(|editor| editor.composition.is_some())),
            _ => None,
        };
        match key {
            SessionKey::Character(_) | SessionKey::Space => SessionEffect::Ignored,
            SessionKey::Backspace if self.delete_backward() => SessionEffect::Handled,
            SessionKey::Delete if self.delete_forward() => SessionEffect::Handled,
            SessionKey::ArrowLeft if self.move_caret(-1) => SessionEffect::Handled,
            SessionKey::ArrowRight if self.move_caret(1) => SessionEffect::Handled,
            SessionKey::Home if self.edit_control(FormEditCommand::Home) => SessionEffect::Handled,
            SessionKey::End if self.edit_control(FormEditCommand::End) => SessionEffect::Handled,
            SessionKey::Enter => {
                if self
                    .editor
                    .as_ref()
                    .is_some_and(|editor| editor.kind == EditableKind::Textarea)
                {
                    if self.insert_text("\n") {
                        SessionEffect::Handled
                    } else {
                        SessionEffect::Ignored
                    }
                } else if !modifiers.alt && !modifiers.control && !modifiers.meta && !modifiers.shift
                    && let Some(node) = self.focused_node
                    && self.is_submit_control(node) {
                    let click = self.submit_click(node, (0, 0));
                    self.effect_for_click(click)
                } else if !modifiers.alt && !modifiers.control && !modifiers.meta && !modifiers.shift
                    && let Some(node) = self.focused_node
                    && self.doc.dom().form_control_implicit_submit_eligible(node)
                    && !self.is_disabled_control(node)
                    && let Some(form) = self.form_ancestor(node) {
                    let click = match self.doc.dom().implicit_form_submission(form) {
                        Ok(genet_scripted_dom::FormImplicitSubmission::SubmitButton(button)) => self.submit_form(form, Some(button), (0, 0)),
                        Ok(genet_scripted_dom::FormImplicitSubmission::SubmitForm) => self.submit_form(form, None, (0, 0)),
                        _ => SessionClick::Handled,
                    };
                    self.effect_for_click(click)
                } else {
                    SessionEffect::Ignored
                }
            },
            SessionKey::Tab => {
                let direction = if modifiers.shift {
                    SessionFocusDirection::Backward
                } else {
                    SessionFocusDirection::Forward
                };
                if self.focus_move(direction) {
                    SessionEffect::Handled
                } else {
                    SessionEffect::Ignored
                }
            },
            SessionKey::Escape => {
                if self.cancel_input() {
                    SessionEffect::Cancelled
                } else {
                    SessionEffect::Ignored
                }
            },
            _ => SessionEffect::Ignored,
        }
    }

    fn keyboard_text_input(&mut self, text: &str) -> bool {
        if self.pending_key_text.take() == Some(false) { return false; }
        self.text_input(text)
    }

    fn text_input(&mut self, text: &str) -> bool {
        self.insert_text(text)
    }

    fn ime_input(&mut self, ime: SessionIme) -> bool {
        self.pending_key_text = None;
        self.restore_live_editor();
        match ime {
            SessionIme::Enabled => self.editor.is_some(),
            SessionIme::Preedit { text, .. } => {
                let Some(editor) = self.editor.as_mut() else {
                    return false;
                };
                editor.composition = Some(text);
                true
            },
            SessionIme::Commit(text) => self.insert_text(&text),
            SessionIme::Disabled => {
                let Some(editor) = self.editor.as_mut() else {
                    return false;
                };
                editor.composition = None;
                true
            },
        }
    }

    fn focus_input(&mut self, focused: bool) {
        if !focused {
            self.pending_key_text = None;
            self.commit_active_edit();
            self.editor_drag = None;
            self.pressed_target = None;
            self.pressed_submit = None;
            self.focused_node = None;
            self.editor = None;
            self.active_form = None;
        }
    }

    fn focus_move(&mut self, direction: SessionFocusDirection) -> bool {
        self.pending_key_text = None;
        let mut focusable = Vec::new();
        self.collect_focusable(self.doc.dom().document(), &mut focusable);
        if focusable.is_empty() {
            return false;
        }
        let current = self
            .focused_node
            .and_then(|focused| focusable.iter().position(|node| *node == focused));
        let next = match direction {
            SessionFocusDirection::Forward => {
                current.map_or(0, |index| (index + 1) % focusable.len())
            },
            SessionFocusDirection::Backward => current.map_or(focusable.len() - 1, |index| {
                index.checked_sub(1).unwrap_or(focusable.len() - 1)
            }),
        };
        let node = focusable[next];
        if self.focused_node.is_some_and(|focused| focused != node) {
            self.commit_active_edit();
        }
        if self.is_disabled_control(node) {
            self.focused_node = None;
            self.editor = None;
            self.active_form = None;
            return false;
        }
        let Some([x, y, width, height]) = self.doc.fragment_rect(node) else {
            return false;
        };
        let _ = self.doc.click_at(x + width * 0.5, y + height * 0.5);
        if let Some(kind) = self.editable_kind(node) {
            self.activate_editable(node, kind);
        } else {
            self.focused_node = Some(node);
            self.editor = None;
            self.active_form = self.form_ancestor(node);
        }
        true
    }

    fn cancel_input(&mut self) -> bool {
        self.pending_key_text = None;
        self.pressed_target = None;
        self.pressed_submit = None;
        self.editor_drag = None;
        let dismissed = self.validation_notice.get_mut().take().is_some();
        let cancelled = self.editor.as_mut()
            .is_some_and(|editor| editor.composition.take().is_some());
        dismissed || cancelled
    }

    fn editable_focus(&self) -> bool {
        self.focused_node.is_some_and(|node| self.editable_is_writable(node))
    }

    fn text_input_state(&self) -> Option<document_session_api::SessionTextInputState> {
        if self.text_input_zoom != Some(self.zoom()) || !self.doc.has_current_frame() {
            return None;
        }
        let node = self.focused_node.filter(|node| self.editable_is_writable(*node))?;
        let editing = self.doc.dom().form_control_editing_value(node)?;
        let focus = match editing.selection_direction {
            SelectionDirection::Backward => editing.selection_start,
            _ => editing.selection_end,
        }.unwrap_or_else(|| editing.value.encode_utf16().count().min(u32::MAX as usize) as u32);
        let byte = form_edit_byte_offset_from_utf16(&editing.value, focus);
        let rect = self.doc.caret_rect(node, byte).or_else(|| {
            editing.value.is_empty().then(|| self.doc.fragment_rect(node)).flatten()
                .map(|[x, y, _, height]| genet_livery::TextRect {
                    x: x + 1.0, y: y + 1.0, width: 1.0,
                    height: (height - 2.0).clamp(1.0, 16.0),
                })
        })?;
        genet_render::text_input::text_input_state(self.doc.dom(), node, [
            self.to_presentation_length(rect.x), self.to_presentation_length(rect.y),
            self.to_presentation_length(rect.width), self.to_presentation_length(rect.height),
        ])
    }

    fn selected_text(&self) -> Option<String> {
        self.focused_node
            .and_then(|node| genet_render::text_input::selected_text(self.doc.dom(), node))
            .or_else(|| self.doc.text_selection().map(|selection| selection.text))
    }

    fn cursor_at(&self, x: f32, y: f32) -> SessionCursor {
        let (x, y) = self.to_css_point(x, y);
        let Some(hit) = self.doc.hit_test(x, y) else {
            return SessionCursor::Default;
        };
        if self.editable_ancestor(hit).is_some() {
            SessionCursor::Text
        } else if self.submit_ancestor(hit).is_some()
            || self
                .ancestor_matching(hit, |node, tag| {
                    tag.eq_ignore_ascii_case("a") && self.attribute(node, "href").is_some()
                })
                .is_some()
        {
            SessionCursor::Pointer
        } else {
            SessionCursor::Default
        }
    }

    fn form_submission(&mut self, action: &str) -> SessionFormSubmission {
        if let Some(submission) = &self.latest_submission { return submission.clone(); }
        let Some(form) = self.active_form else { return SessionFormSubmission {
            action: action.to_owned(), ..Default::default()
        }; };
        let dom = self.doc.dom();
        let encoding = genet_scripted_dom::form_encoding::select_form_encoding(self.attribute(form, "accept-charset"),
            dom.document_encoding(dom.document()).map(|e| e.encoding)
                .unwrap_or(genet_scripted_dom::form_encoding::UTF_8));
        let fields = dom.form_submission_entries(form, None, encoding.name(), (0, 0)).unwrap_or_default()
            .into_iter().map(|entry| (entry.name, match entry.value {
                genet_scripted_dom::FormEntryValue::Text(value) => value,
                genet_scripted_dom::FormEntryValue::File { file, .. } => file.name,
            })).collect();
        SessionFormSubmission { action: self.attribute(form, "action").filter(|v| !v.is_empty()).unwrap_or(action).to_owned(),
            method: if self.attribute(form, "method").is_some_and(|v| v.eq_ignore_ascii_case("post")) {
                SessionFormMethod::Post
            } else { SessionFormMethod::Get }, fields }
    }

    fn text_target(&self, text: &str) -> Option<SessionTextTarget> {
        let (anchor, focus) = self.doc.text_target(text)?;
        // These are pointer endpoints callers drive back through `pointer_*`,
        // so they leave in the same presentation space those methods take.
        Some(SessionTextTarget {
            anchor: anchor.map(|value| self.to_presentation_length(value)),
            focus: focus.map(|value| self.to_presentation_length(value)),
        })
    }

    fn document_find(
        &mut self,
        query: &DocumentFindQuery,
    ) -> Result<DocumentFindState, SessionError> {
        if query.text.is_empty() {
            self.clear_document_find()?;
            self.find_state.query = query.clone();
            return Ok(self.find_state.clone());
        }
        let (matches, ranges) = self.find_matches(query);
        self.find_ranges = ranges;
        self.find_state = DocumentFindState {
            query: query.clone(),
            current: (!matches.is_empty()).then_some(0),
            count: matches.len(),
            matches,
            complete: true,
        };
        self.reveal_find_current();
        Ok(self.find_state.clone())
    }

    fn document_find_step(
        &mut self,
        direction: DocumentFindDirection,
    ) -> Result<DocumentFindState, SessionError> {
        let count = self.find_state.count;
        if count == 0 {
            return Ok(self.find_state.clone());
        }
        let current = self.find_state.current.unwrap_or(0);
        self.find_state.current = Some(match direction {
            DocumentFindDirection::Previous => (current + count - 1) % count,
            DocumentFindDirection::Next => (current + 1) % count,
        });
        self.reveal_find_current();
        Ok(self.find_state.clone())
    }

    fn clear_document_find(&mut self) -> Result<(), SessionError> {
        self.find_ranges.clear();
        self.find_state = DocumentFindState::empty(DocumentFindQuery::default());
        self.doc.select_text_range(None);
        Ok(())
    }

    fn set_page_zoom(&mut self, factor: f32) -> Result<DocumentZoomState, SessionError> {
        self.zoom = DocumentZoomState::clamped(factor, LIVERY_PAGE_ZOOM_MIN, LIVERY_PAGE_ZOOM_MAX);
        // The retained scroll offset stays a CSS-space value, so the document
        // keeps the same content near the top of the viewport across the
        // reflow the next frame performs at the new CSS viewport.
        Ok(self.zoom)
    }

    fn links(&self) -> Vec<SessionLink> {
        self.doc
            .links()
            .into_iter()
            .map(|link| SessionLink {
                url: genet_host_api::navigation::resolve_href(&self.resolution_base(), &link.url),
                rect: link.rect.map(|value| self.to_presentation_length(value)),
            })
            .collect()
    }

    fn content_height(&mut self, width: u32, height: u32) -> u32 {
        let (_, css_height) = self.css_viewport(width, height);
        let content = self.doc.content_height(css_height) as f32;
        self.to_presentation_length(content).ceil() as u32
    }

    /// The host mutation seam: resolve every target against the pre-mutation
    /// tree, then apply the whole batch inside one `mutate_dom` turn so the
    /// recorded `DomMutation` stream reaches the retained style plane exactly
    /// once. The next `frame` observes the result.
    fn apply_host_mutations(
        &mut self,
        mutations: &[document_session_api::session_engine::HostMutation],
    ) -> Result<
        document_session_api::session_engine::HostMutationReport,
        document_session_api::session_engine::SessionError,
    > {
        use document_session_api::session_engine::{
            HostMutationOp, HostMutationReport, HostNewNode, HostTarget,
        };

        let mut report = HostMutationReport::default();
        if mutations.is_empty() {
            return Ok(report);
        }
        // Resolution happens first and against the tree as it stands: a batch
        // that appends children must not have a later target resolve to one of
        // them.
        let mut plan: Vec<(genet_scripted_dom::NodeId, &HostMutationOp)> =
            Vec::with_capacity(mutations.len());
        for mutation in mutations {
            let dom = self.doc.dom();
            let node = match &mutation.target {
                HostTarget::Id(id) => element_with_id(dom, id),
                HostTarget::Node(raw) => {
                    let node = genet_scripted_dom::NodeId::from_raw(*raw);
                    dom.is_live(node).then_some(node)
                },
            };
            match node {
                Some(node) => plan.push((node, &mutation.op)),
                None => report.missed += 1,
            }
        }
        if plan.is_empty() {
            return Ok(report);
        }
        let qual = |name: &str| QualName::new(None, Namespace::default(), LocalName::from(name));
        let (counts, stats) = self.doc.mutate_dom(|dom| {
            let mut applied = 0usize;
            let mut missed = 0usize;
            for (node, op) in &plan {
                // An earlier op in the batch may have removed this target.
                if !dom.is_live(*node) {
                    missed += 1;
                    continue;
                }
                match op {
                    HostMutationOp::SetAttribute { name, value } => {
                        dom.set_attribute(*node, qual(name), value);
                        applied += 1;
                    },
                    HostMutationOp::RemoveAttribute { name } => {
                        dom.remove_attribute(*node, qual(name));
                        applied += 1;
                    },
                    HostMutationOp::AppendChild { tag, class, text } => {
                        let child =
                            new_element(dom, &qual, tag, class.as_deref(), text.as_deref());
                        dom.append_child(*node, child);
                        applied += 1;
                    },
                    HostMutationOp::AppendNode { node: new } => {
                        let child = match new {
                            HostNewNode::Element { tag, class, text } => {
                                new_element(dom, &qual, tag, class.as_deref(), text.as_deref())
                            },
                            HostNewNode::Text(data) => dom.create_text(data),
                            HostNewNode::Comment(data) => dom.create_comment(data),
                        };
                        dom.append_child(*node, child);
                        applied += 1;
                    },
                    HostMutationOp::InsertBefore { node: new } => match dom.parent(*node) {
                        Some(parent) => {
                            let child = match new {
                                HostNewNode::Element { tag, class, text } => new_element(
                                    dom,
                                    &qual,
                                    tag,
                                    class.as_deref(),
                                    text.as_deref(),
                                ),
                                HostNewNode::Text(data) => dom.create_text(data),
                                HostNewNode::Comment(data) => dom.create_comment(data),
                            };
                            dom.insert_before(parent, child, Some(*node));
                            applied += 1;
                        },
                        None => missed += 1,
                    },
                    HostMutationOp::SetText { text } => {
                        if matches!(dom.kind(*node), NodeKind::Text | NodeKind::Comment) {
                            dom.set_text(*node, text);
                            applied += 1;
                        } else {
                            missed += 1;
                        }
                    },
                    HostMutationOp::Remove => {
                        if dom.parent(*node).is_some() {
                            dom.remove(*node);
                            applied += 1;
                        } else {
                            missed += 1;
                        }
                    },
                    HostMutationOp::RemoveLastChild => {
                        let children: Vec<_> = dom.dom_children(*node).collect();
                        let last = children
                            .into_iter()
                            .filter(|child| dom.kind(*child) == NodeKind::Element)
                            .next_back();
                        match last {
                            Some(child) => {
                                dom.remove(child);
                                applied += 1;
                            },
                            None => missed += 1,
                        }
                    },
                }
            }
            (applied, missed)
        });
        report.applied = counts.0;
        report.missed += counts.1;
        report.restyled_elements = stats.restyled_elements;
        Ok(report)
    }

    fn element_ids_with_prefix(&self, prefix: &str) -> Vec<String> {
        let dom = self.doc.dom();
        let mut ids = Vec::new();
        collect_ids_with_prefix(dom, dom.document(), prefix, &mut ids);
        ids
    }

    fn pump(&mut self, now_ms: f64) {
        self.doc.pump(now_ms);
    }

    fn settled(&mut self) -> bool {
        self.doc.settled()
    }

    /// The structural report through the trait, off the Livery document's own
    /// DOM — the same read the static lane serves, so a viewer-pinned livery
    /// session inspects (and a11y-projects) instead of answering "none for
    /// this lane".
    fn inspect(&self) -> Option<document_session_api::ContentReport> {
        Some(content_report(self.doc.dom()))
    }

    fn accessibility_projection(&self) -> Option<DocumentA11yProjection> {
        self.current_accessibility_projection()
    }

    fn accessibility_click_target(
        &self,
        target: DocumentA11yNodeId,
    ) -> Option<DocumentA11yClickTarget> {
        let projection = self.current_accessibility_projection()?;
        let node = projection.node(target)?;
        if !node.actions.contains(&DocumentA11yAction::Click) {
            return None;
        }
        let dom_node = genet_scripted_dom::NodeId::from_raw(target.get());
        let (x, y) = self.doc.accessible_pointer_target(dom_node)?;
        Some(DocumentA11yClickTarget {
            revision: projection.revision(),
            point: document_session_api::DocumentA11yPoint {
                x: x * self.zoom(),
                y: y * self.zoom(),
            },
        })
    }

    fn dispatch_accessibility_action(&mut self, request: &DocumentA11yActionRequest) -> bool {
        let Some(projection) = self.current_accessibility_projection() else {
            return false;
        };
        let Some(node) = projection.node(request.target) else {
            return false;
        };
        if projection.revision() != request.revision || !node.actions.contains(&request.action) {
            return false;
        }
        let dom_node = genet_scripted_dom::NodeId::from_raw(request.target.get());
        if !self.doc.dom().is_live(dom_node) {
            return false;
        }
        match request.action {
            DocumentA11yAction::Click => false,
            DocumentA11yAction::Focus => {
                let Some([x, y, width, height]) = self.doc.fragment_rect(dom_node) else {
                    return false;
                };
                self.activate_hit(x + width * 0.5, y + height * 0.5);
                self.focused_node == Some(dom_node)
                    || self
                        .editor
                        .as_ref()
                        .is_some_and(|editor| editor.node == dom_node)
            },
            DocumentA11yAction::SetValue => {
                let Some(document_session_api::DocumentA11yActionData::Value(value)) =
                    request.data.as_ref()
                else {
                    return false;
                };
                self.replace_accessible_text_value(request.target.get(), value)
            },
            DocumentA11yAction::ScrollIntoView => {
                self.scroll_accessible_node_into_view(request.target.get())
            },
            DocumentA11yAction::Increment | DocumentA11yAction::Decrement => false,
        }
    }

    fn clip(&self) -> Option<DocumentClip> {
        let selection = self.doc.text_selection();
        let mut clip = match selection {
            Some(selection) => {
                let links = self.doc.links_for_selection(&selection);
                semantic_clip_from_selection_with_links(
                    &self.address,
                    self.doc.dom(),
                    ClipSelection {
                        range: ClipRange {
                            anchor_node: selection.range.anchor_node,
                            anchor_offset: selection.range.anchor_offset,
                            focus_node: selection.range.focus_node,
                            focus_offset: selection.range.focus_offset,
                        },
                        text: selection.text,
                        source_nodes: selection.source_nodes,
                    },
                    links,
                )
            },
            None
                if self.editor.as_ref().is_some_and(|editor| {
                    self.focused_node == Some(editor.node)
                        && self.doc.dom().is_live(editor.node)
                        && self.editable_kind(editor.node) == Some(editor.kind)
                        && self
                            .doc
                            .dom()
                            .form_control_editing_value(editor.node)
                            .is_some_and(|editing| {
                                editing.selection_start.is_some()
                                    && editing.selection_end.is_some()
                            })
                }) =>
            {
                None
            },
            None => semantic_clip_from_dom(&self.address, self.doc.dom()),
        }?;
        clip.artifacts.push(DocumentClipArtifact {
            role: DocumentClipArtifactRole::SourceResponse,
            media_type: self
                .source_response
                .content_type
                .as_deref()
                .unwrap_or("text/html")
                .to_string(),
            canonical_uri: self.source_response.final_url.clone(),
            bytes: self.source_response.bytes.clone(),
        });
        Some(clip)
    }

    fn as_any_ref(&self) -> &dyn Any {
        self
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(all(test, feature = "livery"))]
mod phase_c_document_encoding_fixtures {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Pages {
        requests: Arc<Mutex<Vec<String>>>,
    }
    impl ResourceFetcher for Pages {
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
            self.requests.lock().unwrap().push(url.into());
            let (header, bytes): (&str, &[u8]) = match url.rsplit('/').next()? {
                "parent" => (
                    "text/html;charset=shift_jis",
                    b"<input id=v value='\x82\xA0'>",
                ),
                "frames" => (
                    "text/html;charset=utf-8",
                    b"<iframe src=one></iframe><iframe src=two></iframe>",
                ),
                "one" => (
                    "text/html;charset=shift_jis",
                    b"<input id=v value='\x82\xA0'>",
                ),
                "two" => ("text/html;charset=euc-kr", b"<input id=v value='\xB0\xA1'>"),
                "fallback" => ("text/html", b"<input id=v value=\xE9>"),
                _ => return None,
            };
            Some(ResourceResponse {
                final_url: if url.ends_with("/one") || url.ends_with("/two") {
                    "https://encoding.test/final".into()
                } else {
                    url.into()
                },
                content_type: Some(header.into()),
                bytes: bytes.to_vec(),
            })
        }
    }
    // Test-local adapter reads metadata on the actual retained Document.
    fn document_encoding_adapter(dom: &genet_scripted_dom::ScriptedDom) -> Option<&'static str> {
        dom.document_encoding(dom.document())
            .map(|e| e.encoding.name())
    }
    fn value(dom: &genet_scripted_dom::ScriptedDom) -> String {
        let node = element_with_id(dom, "v").expect("native input");
        dom.form_control_state(node)
            .expect("native state")
            .value
            .clone()
    }
    // Test-local adapter configures the public additive engine policy.
    fn configured_native_engine() -> LiverySessionEngine<Pages> {
        LiverySessionEngine::new(Pages::default()).with_html_decode_options(HtmlDecodeOptions {
            fallback: genet_scripted_dom::form_encoding::Encoding::for_label(b"windows-1252")
                .unwrap(),
            ..Default::default()
        })
    }
    #[test]
    fn phase_c_document_encoding_native_configured_fallback() {
        let engine = configured_native_engine();
        let session = engine
            .spawn(
                &SessionSpawnRequest::new("https://encoding.test/fallback").with_viewport(800, 600),
            )
            .expect("configured native spawn");
        let document = session
            .as_any_ref()
            .downcast_ref::<LiveryDocumentSession>()
            .unwrap();
        assert_eq!(value(document.doc.dom()), "é");
        assert_eq!(
            document_encoding_adapter(document.doc.dom()),
            Some("windows-1252")
        );
    }
    #[test]
    fn phase_c_document_encoding_native_direct_load() {
        let pages = Pages::default();
        let engine = LiverySessionEngine::new(pages);
        let session = engine
            .spawn(
                &SessionSpawnRequest::new("https://encoding.test/parent").with_viewport(800, 600),
            )
            .expect("spawn");
        let document = session
            .as_any_ref()
            .downcast_ref::<LiveryDocumentSession>()
            .expect("native Livery session");
        assert_eq!(value(document.doc.dom()), "あ", "native initial real bytes");
        assert_eq!(
            document_encoding_adapter(document.doc.dom()),
            Some("Shift_JIS")
        );
    }
    #[test]
    fn phase_c_document_encoding_native_prepared_load() {
        let pages = Pages::default();
        let request =
            SessionSpawnRequest::new("https://encoding.test/parent").with_viewport(800, 600);
        let preparation = LiveryResourcePreparation::new(
            &request,
            pages.fetch_response(&request.address).unwrap(),
            ResourceLimits::default(),
        );
        let engine = LiverySessionEngine::new(pages);
        let session = engine
            .spawn_prepared(&request, preparation)
            .expect("prepared spawn");
        let document = session
            .as_any_ref()
            .downcast_ref::<LiveryDocumentSession>()
            .unwrap();
        assert_eq!(
            value(document.doc.dom()),
            "あ",
            "prepared native real bytes"
        );
        assert_eq!(
            document_encoding_adapter(document.doc.dom()),
            Some("Shift_JIS")
        );
    }
    #[test]
    fn phase_c_document_encoding_native_unicode_body_stays_unicode() {
        let engine = LiverySessionEngine::new(Pages::default());
        let request = SessionSpawnRequest::new("https://encoding.test/body")
            .with_viewport(800, 600)
            .with_body("<meta charset=shift_jis><input id=v value='é'>")
            .with_content_type("text/html;charset=shift_jis");
        let session = engine.spawn(&request).expect("Unicode body spawn");
        let document = session
            .as_any_ref()
            .downcast_ref::<LiveryDocumentSession>()
            .unwrap();
        assert_eq!(value(document.doc.dom()), "é");
        assert_eq!(document_encoding_adapter(document.doc.dom()), Some("UTF-8"));
    }
    #[test]
    fn phase_c_document_encoding_native_frames_keep_requested_response_identity() {
        let pages = Pages::default();
        let requests = pages.requests.clone();
        let engine = LiverySessionEngine::new(pages);
        let session = engine
            .spawn(
                &SessionSpawnRequest::new("https://encoding.test/frames").with_viewport(800, 600),
            )
            .expect("frame spawn");
        let document = session
            .as_any_ref()
            .downcast_ref::<LiveryDocumentSession>()
            .unwrap();
        assert_eq!(document.frames.len(), 2);
        let one = document.frames[0]
            .document
            .as_ref()
            .expect("first loaded frame");
        let two = document.frames[1]
            .document
            .as_ref()
            .expect("second loaded frame");
        assert_eq!(
            value(one.dom()),
            "あ",
            "first raw response despite shared final URL"
        );
        assert_eq!(
            value(two.dom()),
            "가",
            "second raw response despite shared final URL"
        );
        assert_eq!(document_encoding_adapter(one.dom()), Some("Shift_JIS"));
        assert_eq!(document_encoding_adapter(two.dom()), Some("EUC-KR"));
        let requests = requests.lock().unwrap();
        assert_eq!(
            requests.iter().filter(|url| url.ends_with("/one")).count(),
            1,
            "no second frame GET"
        );
        assert_eq!(
            requests.iter().filter(|url| url.ends_with("/two")).count(),
            1,
            "no second frame GET"
        );
    }
    #[test]
    fn phase_c_document_encoding_native_prepared_frames_keep_raw_response() {
        let pages = Pages::default();
        let request =
            SessionSpawnRequest::new("https://encoding.test/frames").with_viewport(800, 600);
        let mut preparation = LiveryResourcePreparation::new(
            &request,
            pages.fetch_response(&request.address).unwrap(),
            ResourceLimits::default(),
        );
        for pending in preparation.pending_requests() {
            let response = pages.fetch_response(&pending.url).unwrap();
            preparation.provide_response(pending, response).unwrap();
        }
        let engine = LiverySessionEngine::new(pages);
        let session = engine
            .spawn_prepared(&request, preparation)
            .expect("prepared frames");
        let document = session
            .as_any_ref()
            .downcast_ref::<LiveryDocumentSession>()
            .unwrap();
        assert_eq!(
            value(document.frames[0].document.as_ref().unwrap().dom()),
            "あ"
        );
        assert_eq!(
            value(document.frames[1].document.as_ref().unwrap().dom()),
            "가"
        );
    }
    #[derive(Clone, Default)]
    struct EmptyFrames {
        requests: Arc<Mutex<Vec<String>>>,
    }
    impl ResourceFetcher for EmptyFrames {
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
            self.requests.lock().unwrap().push(url.to_owned());
            match url {
                "https://encoding.test/empty-parent" => Some(ResourceResponse {
                    final_url: url.to_owned(),
                    content_type: Some("text/html;charset=utf-8".into()),
                    bytes: b"<iframe src=empty></iframe>".to_vec(),
                }),
                "https://encoding.test/empty" => Some(ResourceResponse {
                    final_url: "https://encoding.test/final-empty".into(),
                    content_type: Some("text/html;charset=shift_jis".into()),
                    bytes: Vec::new(),
                }),
                _ => None,
            }
        }
    }
    fn assert_empty_frame_document(
        session: &dyn DocumentSession<Scene>,
        requests: &Arc<Mutex<Vec<String>>>,
    ) {
        let requests = requests.lock().unwrap();
        assert_eq!(
            requests
                .iter()
                .filter(|url| url.as_str() == "https://encoding.test/empty-parent")
                .count(),
            1,
            "one parent fetch"
        );
        assert_eq!(
            requests
                .iter()
                .filter(|url| url.as_str() == "https://encoding.test/empty")
                .count(),
            1,
            "one requested empty-frame fetch/provision"
        );
        assert_eq!(
            requests.len(),
            2,
            "no redirect destination or duplicate fetch"
        );
        drop(requests);
        let session = session
            .as_any_ref()
            .downcast_ref::<LiveryDocumentSession>()
            .unwrap();
        assert_eq!(session.frames.len(), 1);
        let frame = &session.frames[0];
        let document = frame
            .document
            .as_ref()
            .expect("successful empty byte response has a retained Document");
        let encoding = document
            .dom()
            .document_encoding(document.dom().document())
            .expect("actual loaded Document metadata");
        assert_eq!(encoding.encoding.name(), "Shift_JIS");
        assert_eq!(encoding.confidence.as_str(), "certain");
        let context = session
            .contexts
            .get(frame.context)
            .expect("loaded frame context");
        assert_eq!(context.document().url, "https://encoding.test/final-empty");
        assert!(!context.document().initial_about_blank);
        assert_eq!(frame.outcome, super::super::frames::FrameOutcome::Load);
    }
    #[test]
    fn phase_c_document_encoding_revision_native_direct_empty_frame() {
        let pages = EmptyFrames::default();
        let requests = pages.requests.clone();
        let engine = LiverySessionEngine::new(pages);
        let session = engine
            .spawn(
                &SessionSpawnRequest::new("https://encoding.test/empty-parent")
                    .with_viewport(800, 600),
            )
            .expect("direct empty frame spawn");
        assert_empty_frame_document(session.as_ref(), &requests);
    }
    #[test]
    fn phase_c_document_encoding_revision_native_prepared_empty_frame() {
        let pages = EmptyFrames::default();
        let requests = pages.requests.clone();
        let request =
            SessionSpawnRequest::new("https://encoding.test/empty-parent").with_viewport(800, 600);
        let mut preparation = LiveryResourcePreparation::new(
            &request,
            pages.fetch_response(&request.address).unwrap(),
            ResourceLimits::default(),
        );
        let pending = preparation.pending_requests();
        assert_eq!(pending.len(), 1, "one empty frame provision request");
        assert_eq!(pending[0].url, "https://encoding.test/empty");
        for pending in pending {
            let response = pages.fetch_response(&pending.url).unwrap();
            preparation.provide_response(pending, response).unwrap();
        }
        assert!(
            preparation.pending_requests().is_empty(),
            "successful empty response satisfies provision"
        );
        let engine = LiverySessionEngine::new(pages);
        let session = engine
            .spawn_prepared(&request, preparation)
            .expect("prepared empty frame spawn");
        assert_empty_frame_document(session.as_ref(), &requests);
    }
}

#[cfg(all(test, feature = "livery"))]
mod phase_c_t5_editor_clip_fix2_controls {
    use super::*;

    #[derive(Clone)]
    struct NoFetch;
    impl ResourceFetcher for NoFetch {
        fn fetch_request(
            &self,
            _request: &genet_host_api::ResourceRequest,
        ) -> Option<genet_host_api::ResourceFetchResponse> {
            None
        }

        fn fetch(&self, _: &str) -> Option<Vec<u8>> { None }
    }

    fn editor_owns_clip_context(page: &str, expected_page_text: &str) {
        let body = format!(r#"<html><head><style>
            html, body {{ margin: 0; padding: 0; }}
            textarea {{ display: block; width: 220px; min-height: 40px; }}
            </style></head><body>{page}<textarea>cedar</textarea></body></html>"#);
        let request = SessionSpawnRequest::new("https://clip.test/page")
            .with_body(&body).with_viewport(400, 240);
        let mut boxed = LiverySessionEngine::new(NoFetch).spawn(&request).unwrap();
        let session = boxed.as_any().downcast_mut::<LiveryDocumentSession>().unwrap();
        session.frame(400, 240);
        let initial = session.clip().expect("whole page clip before editor focus");
        assert!(initial.text.contains(expected_page_text), "initial page clip: {:?}", initial.text);
        assert_eq!(initial.artifacts[0].bytes, body.as_bytes());
        assert!(session.focus_move(SessionFocusDirection::Forward));
        let node = session.focused_node.expect("focus reaches textarea");
        let caret = session.doc.dom().form_control_editing_value(node).unwrap();
        assert!(caret.selection_start.is_some());
        assert_eq!(caret.selection_start, caret.selection_end);
        assert!(session.doc.text_selection().is_none());
        assert!(session.clip().is_none(), "collapsed editor caret remains control local");
        session.frame(400, 240);
        let target = session.text_target("cedar").expect("focused editor has refreshed retained text endpoints");
        assert_eq!(session.pointer_down(target.focus[0], target.focus[1]), SessionClick::Handled);
        assert!(session.pointer_move(target.anchor[0], target.anchor[1]));
        assert_eq!(session.pointer_up(target.anchor[0], target.anchor[1]), SessionClick::Handled);
        let selected = session.doc.dom().form_control_editing_value(node).unwrap();
        assert!(selected.selection_start < selected.selection_end);
        assert!(session.doc.text_selection().is_none());
        assert!(session.clip().is_none(), "editor selection remains control local");
        session.focus_input(false);
        let after_blur = session.clip().expect("whole page clip returns after blur");
        assert_eq!(after_blur.text, initial.text);
        assert_eq!(after_blur.links, initial.links);
        assert_eq!(after_blur.artifacts[0].bytes, body.as_bytes());
    }

    use std::sync::{Arc, Mutex};

    /// A vector image that counts the boxes it is asked to fill.
    #[derive(Debug, Default)]
    struct Counted(Mutex<usize>);

    impl genet_livery::VectorImage for Counted {
        fn intrinsic_size(&self) -> (f32, f32) {
            (16.0, 16.0)
        }

        fn paint(&self, _: paint_list_api::LayoutRect) -> Vec<paint_list_api::PaintCmd> {
            *self.0.lock().unwrap() += 1;
            Vec::new()
        }
    }

    #[test]
    fn a_host_layer_puts_a_face_before_a_link_without_touching_the_guest_dom() {
        let body = r#"<!doctype html><html><body><p><a href="notes">Same words</a></p><p><a href="other">Same words</a></p></body></html>"#;
        let face = Arc::new(Counted::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let layer: LiveryHostLayerFn = {
            let (face, seen) = (face.clone(), seen.clone());
            Arc::new(move |dom, base| {
                seen.lock().unwrap().push(base.map(str::to_owned));
                LiveryHostLayer {
                    css: vec![r#"a[href="notes"]::before { content: url("face:6e") !important; height: round(nearest, max(8px, 1cap), 1px); width: auto; vertical-align: baseline; }"#.into()],
                    vectors: vec![("face:6e".into(), face.clone() as Arc<dyn genet_livery::VectorImage>)],
                }
            })
        };
        let request = SessionSpawnRequest::new("https://clip.test/page")
            .with_body(body)
            .with_viewport(400, 240);
        let mut boxed = LiverySessionEngine::new(NoFetch).with_host_layer(layer).spawn(&request).unwrap();
        let session = boxed.as_any().downcast_mut::<LiveryDocumentSession>().unwrap();
        session.frame(400, 240);
        assert_eq!(*face.0.lock().unwrap(), 1, "the face paints once, beside one link");
        assert_eq!(seen.lock().unwrap()[0].as_deref(), Some("https://clip.test/page"));
        let dom = session.doc.dom();
        assert!(dom.first_tag(dom.document(), "img").is_none(), "the guest DOM gains nothing");
        let links = session.links();
        let notes = links.iter().find(|link| link.url.ends_with("/notes")).unwrap();
        let other = links.iter().find(|link| link.url.ends_with("/other")).unwrap();
        assert!(notes.rect[2] > other.rect[2], "the faced link is wider: {notes:?} {other:?}");
    }

    #[test]
    fn phase_c_t5_editor_clip_fix2_short_page_and_blur() {
        editor_owns_clip_context("<p>useful page</p>", "useful page");
    }

    #[test]
    fn phase_c_t5_editor_clip_fix2_article_page_and_blur() {
        editor_owns_clip_context("<article><h1>Finding</h1><p>useful page</p></article>", "Finding");
    }
}
