use std::any::Any;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use document_session_api::DocumentCapabilities;
use document_session_api::session_engine::{
    DocumentClip, DocumentSession, SessionButtonState, SessionClick, SessionEffect, SessionEngine,
    SessionError, SessionInput, SessionInputResult, SessionLink, SessionModifiers,
    SessionPendingWork, SessionPointerButton, SessionScrollKey, SessionSpawnRequest,
    SessionTextTarget, dispatch_session_input,
};
use genet_scripted::{FormKeyModifiers, PointerAction, PointerButton, PointerInput};
use netrender::Scene;

use super::*;
mod authoring;
#[cfg(feature = "scripted")]
mod authored_events;
pub use authored_events::{AuthoredScriptedCallback, DeferredDomWork};

#[cfg(feature = "scripted")]
type ScriptedOptionsFactory =
    dyn Fn(&str) -> Result<genet_scripted::ScriptedDocumentOptions, String> + Send + Sync;

#[cfg(feature = "scripted")]
pub(crate) fn scripted_scroll_key(key: SessionScrollKey) -> genet_scripted::ScrollKey {
    match key {
        SessionScrollKey::LineUp => genet_scripted::ScrollKey::Up,
        SessionScrollKey::LineDown => genet_scripted::ScrollKey::Down,
        SessionScrollKey::PageUp => genet_scripted::ScrollKey::PageUp,
        SessionScrollKey::PageDown => genet_scripted::ScrollKey::PageDown,
        SessionScrollKey::Home => genet_scripted::ScrollKey::Home,
        SessionScrollKey::End => genet_scripted::ScrollKey::End,
    }
}

#[cfg(feature = "scripted")]
pub struct ScriptedSessionEngine<E, Fetch> {
    engine_id: String,
    fetcher: Fetch,
    wake: genet_scripted::ScriptWake,
    generation: AtomicU64,
    options_factory: Option<Box<ScriptedOptionsFactory>>,
    _engine: std::marker::PhantomData<fn() -> E>,
}

#[cfg(feature = "scripted")]
impl<E, Fetch> ScriptedSessionEngine<E, Fetch> {
    pub fn new(engine_id: impl Into<String>, fetcher: Fetch) -> Self {
        Self::new_with_wake(engine_id, fetcher, genet_scripted::ScriptWake::new())
    }

    pub fn new_with_wake(
        engine_id: impl Into<String>,
        fetcher: Fetch,
        wake: genet_scripted::ScriptWake,
    ) -> Self {
        Self {
            engine_id: engine_id.into(),
            fetcher,
            wake,
            generation: AtomicU64::new(0),
            options_factory: None,
            _engine: std::marker::PhantomData,
        }
    }

    pub fn with_options_factory(
        mut self,
        factory: impl Fn(&str) -> Result<genet_scripted::ScriptedDocumentOptions, String>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        self.options_factory = Some(Box::new(factory));
        self
    }
}

#[cfg(feature = "scripted")]
impl<E, Fetch> SessionEngine<Scene> for ScriptedSessionEngine<E, Fetch>
where
    E: script_engine_api::ScriptEngine + 'static,
    Fetch: genet_scripted::ResourceFetcher + Clone + Send + Sync + 'static,
{
    fn engine_id(&self) -> &str {
        &self.engine_id
    }

    fn spawn(
        &self,
        request: &SessionSpawnRequest,
    ) -> Result<Box<dyn DocumentSession<Scene>>, SessionError> {
        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        let navigation = genet_livery::NavigationFragment::parse(&request.address);
        let mut options = match &self.options_factory {
            Some(factory) => {
                factory(&navigation.script_visible_url).map_err(SessionError::SpawnFailed)?
            },
            None => genet_scripted::ScriptedDocumentOptions::default(),
        };
        if request.viewport.0 > 0 && request.viewport.1 > 0 {
            options.viewport = Some(request.viewport);
        }
        options.content_type = request.content_type.clone();
        options.asker = request.asker.clone();
        options.window = request.window.unwrap_or(options.window);
        let source = authoring::ScriptedSourceMount::new(request, &mut options);
        let body = source.as_ref().map(authoring::ScriptedSourceMount::body).or(request.body.as_deref());
        let doc = match (body, &request.http_response) {
            (Some(body), Some(response)) => {
                let final_address = genet_livery::NavigationFragment::response_address(
                    &request.address,
                    response.final_url(),
                );
                genet_scripted::LiveryScriptedDocument::<E>::from_body_with_response_headers(
                    body,
                    self.fetcher.clone(),
                    &final_address,
                    self.wake.clone(),
                    generation,
                    options,
                    response.policy_headers().to_vec(),
                )
            },
            (Some(body), None) => {
                genet_scripted::LiveryScriptedDocument::<E>::from_body_with_options_and_wake_generation(
                    body,
                    self.fetcher.clone(),
                    &request.address,
                    self.wake.clone(),
                    generation,
                    options,
                )
            },
            (None, _) => genet_scripted::LiveryScriptedDocument::<E>::load_with_options_and_wake_generation(
                self.fetcher.clone(),
                &request.address,
                self.wake.clone(),
                generation,
                options,
            ),
        }
        .map_err(SessionError::SpawnFailed)?;
        let mut session = ScriptedDocumentSession::new_at(doc, navigation.script_visible_url);
        session.source_mount = source.map(|source| source.finish(&mut session.doc));
        if request.hidden {
            session.doc.set_hidden(true);
        }
        Ok(Box::new(session))
    }
}

#[cfg(feature = "scripted")]
pub struct ScriptedDocumentSession<E: script_engine_api::ScriptEngine> {
    doc: genet_scripted::LiveryScriptedDocument<E>,
    address: String,
    authored_events: Option<authored_events::BindingsHandle>,
    source_mount: Option<super::source_mount::SourceMount>,
    holds_pointer: bool,
    pending_key_text: Option<bool>,
    collection_stats: (usize, usize),
    external_textures: Vec<document_session_api::SessionExternalTextureDraw>,
    a11y_revision: std::cell::Cell<u64>,
    a11y_cache: std::cell::RefCell<Option<document_session_api::DocumentA11yProjection>>,
    validation_alert_id: std::cell::Cell<Option<(u64, document_session_api::DocumentA11yNodeId)>>,
}

#[cfg(feature = "scripted")]
fn session_click(click: genet_scripted::ScriptedClick) -> SessionClick {
    match click {
        genet_scripted::ScriptedClick::Miss => SessionClick::Miss,
        genet_scripted::ScriptedClick::Handled => SessionClick::Handled,
        genet_scripted::ScriptedClick::Navigate(target) => SessionClick::Navigate(target),
    }
}

#[cfg(feature = "scripted")]
impl<E: script_engine_api::ScriptEngine + 'static> ScriptedDocumentSession<E> {
    fn use_pointer(
        &mut self,
        action: PointerAction,
        x: f32,
        y: f32,
        modifiers: SessionModifiers,
    ) -> genet_scripted::ScriptedPointer {
        if matches!(action, PointerAction::Press(_)) {
            self.pending_key_text = None;
        }
        let modifiers = FormKeyModifiers {
            alt: modifiers.alt,
            ctrl: modifiers.control,
            meta: modifiers.meta,
            shift: modifiers.shift,
        };
        let place = (f64::from(x), f64::from(y));
        let pointer = self.doc.pointer_input(PointerInput::mouse(action, place, modifiers));
        if action != PointerAction::Move {
            self.holds_pointer = pointer.is_held;
        }
        pointer
    }

    /// Takes a held mouse away from the page. Says whether one was held.
    fn release_pointer(&mut self) -> bool {
        let was_held = std::mem::take(&mut self.holds_pointer);
        if was_held {
            self.use_pointer(PointerAction::Cancel, 0.0, 0.0, SessionModifiers::default());
        }
        was_held
    }

    pub fn new(doc: genet_scripted::LiveryScriptedDocument<E>) -> Self {
        Self::new_at(doc, "about:blank")
    }

    pub fn last_error(&self) -> Option<&str> {
        self.doc.last_error()
    }

    fn unrevisioned_accessibility_projection(
        &self,
    ) -> Option<document_session_api::DocumentA11yProjection> {
        use document_session_api::{DocumentA11yAction, DocumentA11yProjection};

        let projection = self.doc.with_retained_styled_frame_and_dom(
            |dom, styles, fragments, scroll, viewport| {
                let projection = genet_render::document_a11y_projection_with_style(
                    dom,
                    fragments,
                    None,
                    0,
                    Some(&std::collections::HashMap::new()),
                    &genet_render::A11yStyleQueries {
                        generated: &|node| genet_livery::rendered_generated_text(dom, styles, node),
                        rendered: &|node| genet_livery::rendered_visible(dom, styles, node),
                    },
                );
                let (scroll_x, scroll_y) = scroll;
                let (view_w, view_h) = (viewport.0 as f32, viewport.1 as f32);
                let nodes = projection
                    .nodes()
                    .iter()
                    .cloned()
                    .map(|mut node| {
                        let on_screen = node.bounds.as_ref().is_some_and(|bounds| {
                            let x = bounds.x - scroll_x;
                            let y = bounds.y - scroll_y;
                            bounds.width > 0.0
                                && bounds.height > 0.0
                                && x < view_w
                                && y < view_h
                                && x + bounds.width > 0.0
                                && y + bounds.height > 0.0
                        });
                        if node.state.disabled || node.state.hidden || !on_screen {
                            node.actions
                                .retain(|action| *action != DocumentA11yAction::Click);
                        }
                        if let Some(bounds) = node.bounds.as_mut() {
                            bounds.x -= scroll_x;
                            bounds.y -= scroll_y;
                        }
                        node
                    })
                    .collect();
                DocumentA11yProjection::new(
                    0,
                    projection.support().clone(),
                    projection.root(),
                    nodes,
                )
            },
        )?;
        Some(self.with_validation_alert(projection))
    }

    fn with_validation_alert(
        &self,
        projection: document_session_api::DocumentA11yProjection,
    ) -> document_session_api::DocumentA11yProjection {
        super::with_validation_alert(projection, self.doc.validation_notice().map(|notice|
            (notice.sequence, notice.message.as_str(), notice.bounds)), &self.validation_alert_id)
    }

    fn current_accessibility_projection(
        &self,
    ) -> Option<document_session_api::DocumentA11yProjection> {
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
        let current = document_session_api::DocumentA11yProjection::new(
            revision,
            fresh.support().clone(),
            fresh.root(),
            fresh.nodes().to_vec(),
        );
        self.a11y_revision.set(revision);
        *self.a11y_cache.borrow_mut() = Some(current.clone());
        Some(current)
    }
}

#[cfg(feature = "scripted")]
impl<E: script_engine_api::ScriptEngine + 'static> DocumentSession<Scene>
    for ScriptedDocumentSession<E>
{
    fn current_address(&self) -> Option<String> { Some(self.doc.current_document_address()) }
    fn document_capabilities(&self) -> DocumentCapabilities {
        retained_document_capabilities("scripted sessions do not expose document find")
    }

    fn frame(&mut self, width: u32, height: u32) -> Scene {
        self.frame_with_authoring(width, height)
    }
    fn apply_host_mutations(&mut self, mutations: &[document_session_api::session_engine::HostMutation])
        -> Result<document_session_api::session_engine::HostMutationReport, SessionError>
    {
        Ok(self.apply_live_mutation_batch(mutations))
    }
    fn try_frame(&mut self, width: u32, height: u32) -> Result<Scene, String> {
        let scene = self.frame(width, height);
        match self.last_error() {
            Some(error) => Err(error.to_owned()),
            None => Ok(scene),
        }
    }
    fn external_texture_draws(&self) -> &[document_session_api::SessionExternalTextureDraw] {
        &self.external_textures
    }
    fn scroll_by(&mut self, dx: f32, dy: f32) -> bool {
        self.doc.scroll_by(dx, dy)
    }
    fn scroll_at(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> bool {
        self.doc.scroll_at(x, y, dx, dy)
    }
    fn scroll_for_key(&mut self, key: SessionScrollKey) -> bool {
        self.doc.scroll_for_key(scripted_scroll_key(key))
    }
    fn take_asker(&mut self) -> Option<genet_host_api::Asker> {
        self.doc.take_link_asker()
    }
    fn link_asker_at(&self, x: f32, y: f32) -> Option<genet_host_api::Asker> {
        self.doc.link_asker_at(x, y)
    }
    fn input(&mut self, input: SessionInput) -> SessionInputResult {
        let (action, x, y, modifiers) = match input {
            SessionInput::PointerMoved { x, y, modifiers } => (PointerAction::Move, x, y, modifiers),
            SessionInput::PointerButton { x, y, button, state, modifiers } => {
                let button = match button {
                    SessionPointerButton::Primary => PointerButton::Primary,
                    SessionPointerButton::Secondary => PointerButton::Secondary,
                    SessionPointerButton::Auxiliary => PointerButton::Middle,
                };
                let action = match state {
                    SessionButtonState::Pressed => PointerAction::Press(button),
                    SessionButtonState::Released => PointerAction::Release(button),
                };
                (action, x, y, modifiers)
            },
            input => return dispatch_session_input(self, input),
        };
        let cursor = self.cursor_at(x, y);
        let pointer = self.use_pointer(action, x, y, modifiers);
        let effect = match action {
            PointerAction::Release(PointerButton::Primary) => {
                self.effect_for_click(session_click(pointer.click))
            },
            _ if pointer.is_cancelled => SessionEffect::Cancelled,
            PointerAction::Move | PointerAction::Press(PointerButton::Primary)
                if pointer.is_handled => SessionEffect::Handled,
            _ => SessionEffect::Ignored,
        };
        SessionInputResult {
            effect,
            cursor: Some(cursor),
            capture: (action != PointerAction::Move).then_some(pointer.is_held),
            editable: self.editable_focus(),
        }
    }
    fn click_at(&mut self, x: f32, y: f32) -> SessionClick {
        session_click(self.doc.click_at_result(x, y))
    }
    fn pointer_down(&mut self, x: f32, y: f32) -> SessionClick {
        let press = PointerAction::Press(PointerButton::Primary);
        match self.use_pointer(press, x, y, SessionModifiers::default()).is_handled {
            true => SessionClick::Handled,
            false => SessionClick::Miss,
        }
    }
    fn pointer_move(&mut self, x: f32, y: f32) -> bool {
        self.use_pointer(PointerAction::Move, x, y, SessionModifiers::default()).is_handled
    }
    fn pointer_up(&mut self, x: f32, y: f32) -> SessionClick {
        let release = PointerAction::Release(PointerButton::Primary);
        session_click(self.use_pointer(release, x, y, SessionModifiers::default()).click)
    }
    fn focus_input(&mut self, focused: bool) {
        self.doc.set_window_focus(focused);
        if !focused {
            self.pending_key_text = None;
            self.release_pointer();
        }
    }
    fn focus_move(&mut self, direction: document_session_api::SessionFocusDirection) -> bool {
        self.pending_key_text = None;
        self.doc.move_host_focus(direction == document_session_api::SessionFocusDirection::Backward)
    }
    fn cancel_input(&mut self) -> bool {
        self.pending_key_text = None;
        let had_pointer = self.release_pointer();
        let dismissed = self.doc.dismiss_validation_notice();
        let composition = self.doc.cancel_host_preedit();
        self.doc.cancel_text_selection() || had_pointer || dismissed || composition
    }
    fn key_input(
        &mut self,
        key: document_session_api::SessionKey,
        state: document_session_api::SessionButtonState,
        modifiers: document_session_api::SessionModifiers,
        repeat: bool,
    ) -> document_session_api::SessionEffect {
        use document_session_api::{SessionButtonState, SessionEffect, SessionKey};
        if !self.doc.window_has_focus() {
            return SessionEffect::Ignored;
        }
        let name = match &key {
            SessionKey::Character(value) => value.as_str(), SessionKey::Enter => "Enter",
            SessionKey::Space => " ", SessionKey::Escape => "Escape", SessionKey::Backspace => "Backspace",
            SessionKey::Delete => "Delete", SessionKey::ArrowLeft => "ArrowLeft", SessionKey::ArrowRight => "ArrowRight",
            SessionKey::ArrowUp => "ArrowUp", SessionKey::ArrowDown => "ArrowDown", SessionKey::Home => "Home",
            SessionKey::End => "End", SessionKey::PageUp => "PageUp", SessionKey::PageDown => "PageDown",
            SessionKey::Tab => "Tab", SessionKey::Unidentified => "Unidentified",
        };
        let had_focus = self.doc.host_has_focus();
        if state == SessionButtonState::Released { self.pending_key_text = None; }
        let cancelled = self.doc.dispatch_host_key(name, state == SessionButtonState::Pressed, repeat,
            modifiers.alt, modifiers.control, modifiers.meta, modifiers.shift);
        if state == SessionButtonState::Released {
            self.doc.finish_host_key();
            return if cancelled { SessionEffect::Cancelled } else { SessionEffect::Ignored };
        }
        if cancelled {
            self.pending_key_text = matches!(&key,SessionKey::Character(_) | SessionKey::Space).then_some(false);
            self.doc.finish_host_key();
            return SessionEffect::Cancelled;
        }
        let unmodified = !modifiers.alt && !modifiers.control && !modifiers.meta;
        self.pending_key_text = match &key {
            SessionKey::Character(_) | SessionKey::Space => Some(!self.doc.host_has_preedit()),
            _ => None,
        };
        let escape = matches!(&key, SessionKey::Escape);
        let handled = match key {
            SessionKey::Tab if unmodified => self.doc.move_host_focus(modifiers.shift),
            SessionKey::Escape => self.cancel_input(),
            SessionKey::Enter if unmodified && self.doc.host_focused_is_textarea() =>
                self.doc.host_text_input("insert", "\n", "insertLineBreak"),
            SessionKey::Enter => had_focus,
            SessionKey::Character(_) | SessionKey::Space => false,
            SessionKey::Backspace if unmodified => self.doc.host_text_input("backward", "", "deleteContentBackward"),
            SessionKey::Delete if unmodified => self.doc.host_text_input("forward", "", "deleteContentForward"),
            SessionKey::ArrowLeft if unmodified => self.doc.host_text_input("left", "", ""),
            SessionKey::ArrowRight if unmodified => self.doc.host_text_input("right", "", ""),
            SessionKey::Home if unmodified => self.doc.host_text_input("home", "", ""),
            SessionKey::End if unmodified => self.doc.host_text_input("end", "", ""),
            _ => false,
        };
        self.doc.finish_host_key();
        if handled && escape { SessionEffect::Cancelled }
        else if handled { SessionEffect::Handled } else { SessionEffect::Ignored }
    }

    fn keyboard_text_input(&mut self, text: &str) -> bool {
        if self.pending_key_text.take() == Some(false) { return false; }
        self.text_input(text)
    }

    fn text_input(&mut self, text: &str) -> bool {
        !text.is_empty() && self.doc.host_text_input("insert", text, "insertText")
    }

    fn ime_input(&mut self, ime: document_session_api::SessionIme) -> bool {
        use document_session_api::SessionIme;
        self.pending_key_text = None;
        match ime {
            SessionIme::Enabled => self.doc.host_editable_focus(),
            SessionIme::Preedit { text, .. } => {
                let phase = if self.doc.host_has_preedit() { "compositionupdate" } else { "compositionstart" };
                self.doc.host_composition(phase, &text)
            },
            SessionIme::Commit(text) => {
                let composing = self.doc.host_has_preedit();
                let accepted = !text.is_empty() && self.doc.host_text_input("insert", &text,
                    if composing { "insertCompositionText" } else { "insertText" });
                if composing { let _ = self.doc.host_composition("compositionend", &text); }
                accepted
            },
            SessionIme::Disabled => {
                if self.doc.host_has_preedit() { self.doc.host_composition("compositionend", "") } else { false }
            },
        }
    }

    fn editable_focus(&self) -> bool { self.doc.host_editable_focus() }

    fn text_input_state(&self) -> Option<document_session_api::SessionTextInputState> {
        self.doc.host_text_input_state()
    }

    fn selected_text(&self) -> Option<String> { self.doc.host_selected_text() }


    fn text_target(&self, text: &str) -> Option<SessionTextTarget> {
        let (anchor, focus) = self.doc.text_target(text)?;
        Some(SessionTextTarget { anchor, focus })
    }
    fn links(&self) -> Vec<SessionLink> {
        self.doc
            .links()
            .into_iter()
            .map(|(url, rect)| SessionLink { url, rect })
            .collect()
    }
    fn pump(&mut self, now_ms: f64) {
        let (unpinned, collected) = self.doc.pump(now_ms);
        self.collection_stats.0 += unpinned;
        self.collection_stats.1 += collected;
    }
    fn collection_stats(&self) -> (usize, usize) {
        self.collection_stats
    }
    fn pending_work(&mut self) -> SessionPendingWork {
        let wake = self
            .doc
            .next_wake_delay()
            .and_then(|delay| delay.is_finite().then_some(delay.max(0.0)))
            .map(|delay| Duration::from_secs_f64(delay / 1000.0));
        let external = self.doc.has_external_work();
        SessionPendingWork {
            timer: wake,
            microtasks: false,
            external,
        }
    }
    fn settled(&mut self) -> bool {
        self.pending_work().is_settled()
    }
    fn set_hidden(&mut self, hidden: bool) {
        self.doc.set_hidden(hidden);
    }
    fn supports_freeze_resume(&self) -> bool {
        true
    }
    fn freeze(&mut self) {
        self.doc.freeze();
    }
    fn resume(&mut self) {
        self.doc.resume();
    }
    fn inspect(&self) -> Option<document_session_api::ContentReport> {
        Some(self.doc.with_dom(content_report))
    }

    fn accessibility_projection(&self) -> Option<document_session_api::DocumentA11yProjection> {
        self.current_accessibility_projection()
    }
    fn clip(&self) -> Option<DocumentClip> {
        let selection = self.doc.text_selection();
        let address = self.doc.current_document_address();
        let resolution_base = self.doc.document_resolution_base().unwrap_or_else(|| address.clone());
        self.doc.with_dom(|dom| match selection {
            Some(selection) => {
                let selected_links = links_for_source_nodes(dom, &selection.source_nodes);
                semantic_clip_from_selection_with_links(
                    &address,
                    dom,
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
                    selected_links,
                )
            },
            None => semantic_clip_from_dom(&address, dom).map(|mut clip| {
                for href in &mut clip.links {
                    *href = genet_scripted::resolve_href(&resolution_base, href);
                }
                clip
            }),
        })
    }
    fn authoring_reads(&self) -> Option<&dyn document_session_api::authoring_reads::AuthoringReads> {
        Some(self)
    }

    fn source_revision_editing(&mut self) -> Option<&mut dyn document_session_api::source_revisions::SourceRevisionEditing> {
        self.has_current_source_mount().then_some(self)
    }

    fn author_stylesheet_editing(&mut self) -> Option<&mut dyn document_session_api::authoring_stylesheet::AuthorStylesheetEditing> {
        Some(self)
    }

    fn as_any_ref(&self) -> &dyn Any {
        self
    }
    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(feature = "scripted")]
impl<E: script_engine_api::ScriptEngine> ScriptedDocumentSession<E> {
    pub fn document_mut(&mut self) -> &mut genet_scripted::LiveryScriptedDocument<E> {
        &mut self.doc
    }
}

#[cfg(all(test, feature = "scripted"))]
mod animation_frame_pending_tests {
    use super::*;

    fn raf_only_session_wakes<E: script_engine_api::ScriptEngine + 'static>() {
        let doc = genet_scripted::LiveryScriptedDocument::<E>::parse(
            "<body><script>requestAnimationFrame(function() {\
               document.body.setAttribute('data-frame', 'done');\
             });</script></body>",
        )
        .expect("scripted document");
        let mut session = ScriptedDocumentSession::new(doc);
        let pending = session.pending_work();
        assert_eq!(pending.timer, Some(Duration::ZERO));
        assert!(!pending.external);
        assert!(!pending.is_idle(), "rAF wakes the session host");
        assert!(session.settled(), "a future rendering turn does not hold a completion receipt open");
        session.pump(16.0);
        assert!(
            session
                .document_mut()
                .dom_snapshot()
                .contains("data-frame=\"done\"")
        );
        assert!(session.pending_work().is_settled());
    }

    fn host_lifecycle_controls_scripted_session<E: script_engine_api::ScriptEngine + 'static>() {
        let doc = genet_scripted::LiveryScriptedDocument::<E>::parse(
            "<body><script>\
             document.addEventListener('visibilitychange', () => console.log('visibility'));\
             document.addEventListener('freeze', () => console.log('freeze'));\
             document.addEventListener('resume', () => console.log('resume'));\
             setInterval(() => console.log('tick'), 16);\
             </script></body>",
        ).expect("scripted document");
        let mut host_session: Box<dyn DocumentSession<Scene>> =
            Box::new(ScriptedDocumentSession::new(doc));
        assert!(host_session.supports_freeze_resume());
        host_session.set_hidden(true);
        assert_eq!(host_session.pending_work().timer, Some(Duration::ZERO));
        host_session.pump(0.0);
        assert_eq!(host_session.pending_work().timer, Some(Duration::from_secs(1)));
        host_session.freeze();
        assert!(host_session.pending_work().is_idle());
        host_session.pump(1000.0);
        let live = host_session.as_any().downcast_mut::<ScriptedDocumentSession<E>>().unwrap();
        assert!(live.document_mut().is_hidden());
        assert!(live.document_mut().is_frozen());
        assert_eq!(live.document_mut().console(), vec!["visibility", "freeze"]);
        host_session.resume();
        assert_eq!(host_session.pending_work().timer, Some(Duration::ZERO));
        host_session.pump(1000.0);
        assert_eq!(host_session.pending_work().timer, Some(Duration::from_secs(1)));
        host_session.set_hidden(false);
        host_session.pump(1016.0);
        let live = host_session.as_any().downcast_mut::<ScriptedDocumentSession<E>>().unwrap();
        assert!(!live.document_mut().is_hidden());
        assert!(!live.document_mut().is_frozen());
        assert_eq!(live.document_mut().console(), vec!["visibility", "freeze", "resume", "visibility", "tick"]);
    }

    #[test]
    fn raf_only_session_wakes_on_boa() {
        raf_only_session_wakes::<script_engine_boa::BoaEngine>();
    }

    #[test]
    fn host_lifecycle_controls_scripted_session_on_boa() {
        host_lifecycle_controls_scripted_session::<script_engine_boa::BoaEngine>();
    }

    #[cfg(all(target_pointer_width = "64", genet_vano))]
    #[test]
    fn raf_only_session_wakes_on_nova() {
        raf_only_session_wakes::<script_engine_nova::NovaEngine>();
    }

    #[cfg(all(target_pointer_width = "64", genet_vano))]
    #[test]
    fn host_lifecycle_controls_scripted_session_on_nova() {
        host_lifecycle_controls_scripted_session::<script_engine_nova::NovaEngine>();
    }
}

#[cfg(all(test, feature = "scripted"))]
mod webassembly_tests {
    use super::*;

    const ADD_MODULE: &str = "[0,97,115,109,1,0,0,0,1,7,1,96,2,127,127,1,127,3,2,1,0,\
                              7,7,1,3,97,100,100,0,0,10,9,1,7,0,32,0,32,1,106,11]";

    fn page_script_calls_wasm<E: script_engine_api::ScriptEngine + 'static>() {
        let doc = genet_scripted::LiveryScriptedDocument::<E>::parse(&format!(
            "<body><script>\
             var bytes = new Uint8Array({ADD_MODULE});\
             var sum = new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports.add(40, 2);\
             document.body.setAttribute('data-sum', String(sum));\
             WebAssembly.instantiate(bytes).then(function (r) {{\
               document.body.setAttribute('data-async', String(r.instance.exports.add(1, 2)));\
             }});\
             </script></body>"
        ))
        .expect("scripted document");
        let mut session = ScriptedDocumentSession::new(doc);
        session.pump(0.0);
        let dom = session.document_mut().dom_snapshot();
        assert!(dom.contains("data-sum=\"42\""), "{dom}");
        assert!(dom.contains("data-async=\"3\""), "{dom}");
    }

    #[test]
    fn page_script_calls_wasm_on_boa() {
        page_script_calls_wasm::<script_engine_boa::BoaEngine>();
    }

    #[cfg(all(target_pointer_width = "64", genet_vano))]
    #[test]
    fn page_script_calls_wasm_on_nova() {
        page_script_calls_wasm::<script_engine_nova::NovaEngine>();
    }

    fn streaming_result<E: script_engine_api::ScriptEngine + 'static>(body: &str) -> String {
        let doc = genet_scripted::LiveryScriptedDocument::<E>::parse(&format!(
            "<body><script>\
             var bytes = new Uint8Array({ADD_MODULE});\
             var wasm = {{ headers: {{ 'Content-Type': 'application/wasm' }} }};\
             function done(s) {{ document.body.setAttribute('data-r', s); }}\
             function name(e) {{ return e.constructor === WebAssembly.CompileError \
               ? 'CompileError' : e.constructor === TypeError ? 'TypeError' : String(e); }}\
             {body}\
             </script></body>"
        ))
        .expect("scripted document");
        let mut session = ScriptedDocumentSession::new(doc);
        for _ in 0..4 {
            session.pump(0.0);
        }
        let dom = session.document_mut().dom_snapshot();
        let start = dom.find("data-r=\"").unwrap_or_else(|| panic!("no result: {dom}")) + 8;
        dom[start..].split('"').next().unwrap().to_owned()
    }

    fn streaming_cases<E: script_engine_api::ScriptEngine + 'static>() {
        assert_eq!(
            streaming_result::<E>(
                "WebAssembly.instantiateStreaming(Promise.resolve(new Response(bytes, wasm)))\
                 .then(r => done(String(r.instance.exports.add(40, 2))), e => done(name(e)));"
            ),
            "42"
        );
        assert_eq!(
            streaming_result::<E>(
                "WebAssembly.compileStreaming(new Response(bytes, wasm))\
                 .then(m => done(String(m instanceof WebAssembly.Module)), e => done(name(e)));"
            ),
            "true"
        );
        assert_eq!(
            streaming_result::<E>(
                "WebAssembly.instantiateStreaming(new Response(bytes, \
                 { headers: { 'Content-Type': 'application/wasm;charset=utf-8' } }))\
                 .then(() => done('resolved'), e => done(name(e)));"
            ),
            "TypeError"
        );
        assert_eq!(
            streaming_result::<E>(
                "var r = new Response(bytes, wasm);\
                 r.arrayBuffer().then(() => WebAssembly.compileStreaming(r))\
                 .then(() => done('resolved'), e => done(name(e)));"
            ),
            "TypeError"
        );
        assert_eq!(
            streaming_result::<E>(
                "WebAssembly.instantiateStreaming(new Response(new Uint8Array([1, 2, 3]), wasm))\
                 .then(() => done('resolved'), e => done(name(e)));"
            ),
            "CompileError"
        );
        assert_eq!(
            streaming_result::<E>(
                "WebAssembly.compileStreaming({}).then(() => done('resolved'), e => done(name(e)));"
            ),
            "TypeError"
        );
        assert_eq!(
            streaming_result::<E>(
                "WebAssembly.compileStreaming(new Response(bytes, wasm), 1)\
                 .then(() => done('resolved'), e => done(name(e)));"
            ),
            "TypeError"
        );
        assert_eq!(
            streaming_result::<E>(
                "var read = [];\
                 WebAssembly.instantiateStreaming(new Response(bytes, wasm), {}, {\
                   get builtins() { read.push('builtins'); return ['js-string']; },\
                   get importedStringConstants() { read.push('constants'); return 'text'; },\
                 }).then(() => done(read.join()), e => done(name(e)));\
                 read.push('called');"
            ),
            "builtins,constants,called"
        );
    }

    #[test]
    fn streaming_on_boa() {
        streaming_cases::<script_engine_boa::BoaEngine>();
    }

    #[cfg(all(target_pointer_width = "64", genet_vano))]
    #[test]
    fn streaming_on_nova() {
        streaming_cases::<script_engine_nova::NovaEngine>();
    }

    fn iframe_realm_has_wasm<E: script_engine_api::ScriptEngine + 'static>() {
        let doc = genet_scripted::LiveryScriptedDocument::<E>::parse(&format!(
            "<body><script>\
             var f = document.createElement('iframe');\
             document.body.appendChild(f);\
             var W = f.contentWindow.WebAssembly;\
             var bytes = new Uint8Array({ADD_MODULE});\
             var sum = new W.Instance(new W.Module(bytes)).exports.add(20, 22);\
             document.body.setAttribute('data-kind', typeof W);\
             document.body.setAttribute('data-distinct', String(W !== WebAssembly));\
             document.body.setAttribute('data-sum', String(sum));\
             </script></body>"
        ))
        .expect("scripted document");
        let mut session = ScriptedDocumentSession::new(doc);
        session.pump(0.0);
        let dom = session.document_mut().dom_snapshot();
        assert!(dom.contains("data-kind=\"object\""), "{dom}");
        assert!(dom.contains("data-distinct=\"true\""), "{dom}");
        assert!(dom.contains("data-sum=\"42\""), "{dom}");
    }

    #[test]
    fn iframe_realm_has_wasm_on_boa() {
        iframe_realm_has_wasm::<script_engine_boa::BoaEngine>();
    }

    #[cfg(all(target_pointer_width = "64", genet_vano))]
    #[test]
    fn iframe_realm_has_wasm_on_nova() {
        iframe_realm_has_wasm::<script_engine_nova::NovaEngine>();
    }
}
