use super::*;
use document_session_api::SessionExternalTextureDraw;

type Shared<E> = std::rc::Rc<std::cell::RefCell<group::Group<E>>>;

pub(super) struct Child<E: script_engine_api::ScriptEngine> {
    group: Shared<E>,
    seen: (u64, u64),
    changed: bool,
    cache: std::cell::RefCell<Option<document_session_api::DocumentA11yProjection>>,
    view: genet_scripted::LiveWindow,
    textures: Vec<SessionExternalTextureDraw>,
    height: u32,
}

impl<E: script_engine_api::ScriptEngine> Child<E> {
    pub(super) fn new(view: genet_scripted::LiveWindow, group: Shared<E>) -> Self {
        Self {
            group,
            seen: view.revision(),
            view,
            changed: false,
            cache: Default::default(),
            textures: Vec::new(),
            height: 0,
        }
    }
}

fn click(hit: bool) -> SessionClick {
    if hit {
        SessionClick::Handled
    } else {
        SessionClick::Miss
    }
}

impl<E: script_engine_api::ScriptEngine + 'static> DocumentSession<Scene> for Child<E> {
    fn set_window_policy(&mut self, policy: genet_host_api::WindowPolicy) {
        self.view.set_window_policy(policy);
    }
    fn take_opened_window(
        &mut self,
    ) -> Option<document_session_api::session_engine::OpenedWindow<Scene>> {
        let (id, request, view) = self.view.take_opened_window()?;
        Some(document_session_api::session_engine::OpenedWindow {
            id,
            request,
            session: Box::new(Self::new(view, self.group.clone())),
        })
    }

    fn current_address(&self) -> Option<String> {
        Some(self.view.address())
    }
    fn take_window_close_request(&mut self) -> bool {
        self.view.closed()
    }
    fn frame(&mut self, width: u32, height: u32) -> Scene {
        self.try_frame(width, height)
            .unwrap_or_else(|_| Scene::new(width, height))
    }
    fn try_frame(&mut self, width: u32, height: u32) -> Result<Scene, String> {
        self.height = height;
        self.textures.clear();
        let frame = self.view.frame(width, height)?;
        self.textures
            .extend(
                frame
                    .external_textures
                    .into_iter()
                    .map(|draw| SessionExternalTextureDraw {
                        texture_key: draw.texture_key,
                        dest_rect: draw.dest_rect,
                        opacity: draw.opacity,
                        scene_op_boundary: draw.scene_op_boundary,
                    }),
            );
        Ok(frame.scene)
    }
    fn external_texture_draws(&self) -> &[SessionExternalTextureDraw] {
        &self.textures
    }
    fn scroll_by(&mut self, dx: f32, dy: f32) -> bool {
        self.view.scroll_by(dx, dy)
    }
    fn scroll_for_key(&mut self, key: SessionScrollKey) -> bool {
        let dy = match key {
            SessionScrollKey::LineUp => -40.,
            SessionScrollKey::LineDown => 40.,
            SessionScrollKey::PageUp => -(self.height as f32),
            SessionScrollKey::PageDown => self.height as f32,
            SessionScrollKey::Home => -f32::MAX,
            SessionScrollKey::End => f32::MAX,
        };
        self.scroll_by(0., dy)
    }
    fn text_target(&self, text: &str) -> Option<SessionTextTarget> {
        self.view
            .text_target(text)
            .map(|(anchor, focus)| SessionTextTarget { anchor, focus })
    }
    fn click_at(&mut self, x: f32, y: f32) -> SessionClick {
        self.pointer_down(x, y);
        self.pointer_up(x, y)
    }
    fn pointer_down(&mut self, x: f32, y: f32) -> SessionClick {
        click(self.view.pointer(x, y, true))
    }
    fn pointer_up(&mut self, x: f32, y: f32) -> SessionClick {
        click(self.view.pointer(x, y, false))
    }
    fn focus_move(&mut self, direction: document_session_api::SessionFocusDirection) -> bool {
        self.view
            .focus_move(direction == document_session_api::SessionFocusDirection::Backward)
    }
    fn focus_input(&mut self, focused: bool) {
        if !focused {
            self.view.blur()
        }
    }
    fn editable_focus(&self) -> bool {
        self.view.editable()
    }
    fn text_input(&mut self, text: &str) -> bool {
        !text.is_empty() && self.view.edit("insert", text, "insertText")
    }
    fn key_input(
        &mut self,
        key: document_session_api::SessionKey,
        state: document_session_api::SessionButtonState,
        m: document_session_api::SessionModifiers,
        repeat: bool,
    ) -> document_session_api::SessionEffect {
        use document_session_api::{SessionButtonState, SessionEffect, SessionKey};
        let down = state == SessionButtonState::Pressed;
        let focused = self.view.key(
            key_name(&key),
            down,
            repeat,
            [m.alt, m.control, m.meta, m.shift],
        );
        if !down {
            return SessionEffect::Ignored;
        }
        let handled = match key {
            SessionKey::Tab => self.view.focus_move(m.shift),
            SessionKey::Enter => focused,
            _ if m.alt || m.control || m.meta => false,
            SessionKey::Backspace => self.view.edit("backward", "", "deleteContentBackward"),
            SessionKey::Delete => self.view.edit("forward", "", "deleteContentForward"),
            SessionKey::ArrowLeft => self.view.edit("left", "", ""),
            SessionKey::ArrowRight => self.view.edit("right", "", ""),
            SessionKey::Home => self.view.edit("home", "", ""),
            SessionKey::End => self.view.edit("end", "", ""),
            _ => false,
        };
        if handled {
            SessionEffect::Handled
        } else {
            SessionEffect::Ignored
        }
    }
    fn cancel_input(&mut self) -> bool {
        self.view.cancel()
    }
    fn links(&self) -> Vec<SessionLink> {
        self.view
            .links()
            .into_iter()
            .map(|(url, rect)| SessionLink { url, rect })
            .collect()
    }
    fn accessibility_projection(&self) -> Option<document_session_api::DocumentA11yProjection> {
        if self.view.closed() {
            return None;
        }
        revisioned(
            self.view.with_retained_styled_frame_and_dom(project)?,
            &self.cache,
        )
    }
    fn pump(&mut self, now: f64) {
        self.group.borrow_mut().pump(now);
        let revision = self.view.revision();
        self.changed = self.seen != revision;
        self.seen = revision;
    }
    fn pending_work(&mut self) -> SessionPendingWork {
        let mut work = self.group.borrow_mut().pending();
        work.external |= self.changed || self.seen != self.view.revision();
        work
    }
    fn as_any_ref(&self) -> &dyn Any {
        self
    }
    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

pub(super) fn project(
    dom: &genet_scripted_dom::ScriptedDom,
    styles: &genet_livery::StylePlane<genet_scripted_dom::NodeId>,
    fragments: &genet_livery::LiveryLayout<genet_scripted_dom::NodeId>,
    scroll: (f32, f32),
    viewport: (u32, u32),
) -> document_session_api::DocumentA11yProjection {
    use document_session_api::{DocumentA11yAction, DocumentA11yProjection};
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
    DocumentA11yProjection::new(0, projection.support().clone(), projection.root(), nodes)
}

pub(super) fn revisioned(
    fresh: document_session_api::DocumentA11yProjection,
    cache: &std::cell::RefCell<Option<document_session_api::DocumentA11yProjection>>,
) -> Option<document_session_api::DocumentA11yProjection> {
    let unchanged = cache.borrow().as_ref().is_some_and(|cached| {
        cached.root() == fresh.root()
            && cached.support() == fresh.support()
            && cached.nodes() == fresh.nodes()
    });
    if unchanged {
        return cache.borrow().clone();
    }
    let revision = cache
        .borrow()
        .as_ref()
        .map_or(0, |p| p.revision())
        .saturating_add(1)
        .max(1);
    let current = document_session_api::DocumentA11yProjection::new(
        revision,
        fresh.support().clone(),
        fresh.root(),
        fresh.nodes().to_vec(),
    );
    *cache.borrow_mut() = Some(current.clone());
    Some(current)
}

pub(super) fn key_name(key: &document_session_api::SessionKey) -> &str {
    use document_session_api::SessionKey;
    match key {
        SessionKey::Character(value) => value.as_str(),
        SessionKey::Enter => "Enter",
        SessionKey::Space => " ",
        SessionKey::Escape => "Escape",
        SessionKey::Backspace => "Backspace",
        SessionKey::Delete => "Delete",
        SessionKey::ArrowLeft => "ArrowLeft",
        SessionKey::ArrowRight => "ArrowRight",
        SessionKey::ArrowUp => "ArrowUp",
        SessionKey::ArrowDown => "ArrowDown",
        SessionKey::Home => "Home",
        SessionKey::End => "End",
        SessionKey::PageUp => "PageUp",
        SessionKey::PageDown => "PageDown",
        SessionKey::Tab => "Tab",
        SessionKey::Unidentified => "Unidentified",
    }
}
