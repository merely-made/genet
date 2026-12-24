use std::collections::HashMap;

use accesskit::{
    Action, ActionData, Node as AccessNode, NodeId as AccessNodeId, Role, TreeId, TreeInfo,
    TreeUpdate,
};
use document_session_api::a11y::accesskit_node;
use document_session_api::session_engine::DocumentSession;
use document_session_api::{
    DocumentA11yAction, DocumentA11yActionData, DocumentA11yActionRequest, DocumentA11yNodeId,
    DocumentA11yProjection,
};
use genet_winit_host::A11yActionRequest;
use netrender::Scene;

#[derive(Clone, Debug)]
struct PublishedNode {
    generation: u64,
    revision: u64,
    local: DocumentA11yNodeId,
    actions: Vec<DocumentA11yAction>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum RoutedAction {
    Rejected,
    Dispatched,
    Click { x: f32, y: f32 },
}

#[derive(Debug)]
pub(crate) struct Accessibility {
    generation: u64,
    next_host_id: u64,
    revision: Option<u64>,
    empty_published: bool,
    published: HashMap<AccessNodeId, PublishedNode>,
}

impl Default for Accessibility {
    fn default() -> Self {
        Self {
            generation: 1,
            next_host_id: 1,
            revision: None,
            empty_published: false,
            published: HashMap::new(),
        }
    }
}

impl Accessibility {
    pub(crate) fn replace_session(&mut self) {
        self.generation = self
            .generation
            .checked_add(1)
            .expect("Ortet a11y generation overflow");
        self.revision = None;
        self.empty_published = false;
        self.published.clear();
    }

    pub(crate) fn publish(
        &mut self,
        projection: Option<DocumentA11yProjection>,
    ) -> Option<TreeUpdate> {
        let Some(projection) = projection else {
            if self.empty_published {
                return None;
            }
            return Some(self.publish_empty());
        };
        if self.revision == Some(projection.revision()) {
            return None;
        }

        self.published.clear();
        self.empty_published = false;
        let mut ids = HashMap::new();
        for node in projection.nodes() {
            ids.insert(node.id, self.allocate_host_id());
        }
        let root = *ids.get(&projection.root())?;
        let focus = projection
            .nodes()
            .iter()
            .find(|node| node.state.focused)
            .and_then(|node| ids.get(&node.id))
            .copied()
            .unwrap_or(root);
        let nodes = projection
            .nodes()
            .iter()
            .map(|node| {
                let host_id = ids[&node.id];
                self.published.insert(
                    host_id,
                    PublishedNode {
                        generation: self.generation,
                        revision: projection.revision(),
                        local: node.id,
                        actions: node.actions.clone(),
                    },
                );
                (host_id, accesskit_node(node, |id| ids.get(&id).copied()))
            })
            .collect();
        self.revision = Some(projection.revision());
        Some(TreeUpdate {
            nodes,
            tree: Some(TreeInfo::new(root)),
            tree_id: TreeId::ROOT,
            focus,
        })
    }

    fn publish_empty(&mut self) -> TreeUpdate {
        self.revision = None;
        self.empty_published = true;
        self.published.clear();
        let root = self.allocate_host_id();
        let node = AccessNode::new(Role::Document);
        TreeUpdate {
            nodes: vec![(root, node)],
            tree: Some(TreeInfo::new(root)),
            tree_id: TreeId::ROOT,
            focus: root,
        }
    }

    pub(crate) fn route(
        &self,
        session: &mut dyn DocumentSession<Scene>,
        raw: &A11yActionRequest,
    ) -> RoutedAction {
        if raw.target_tree != TreeId::ROOT {
            return RoutedAction::Rejected;
        }
        let Some(binding) = self.published.get(&raw.target_node) else {
            return RoutedAction::Rejected;
        };
        if binding.generation != self.generation {
            return RoutedAction::Rejected;
        }
        let Some(action) = document_action(raw.action, raw.data.as_ref()) else {
            return RoutedAction::Rejected;
        };
        if !binding.actions.contains(&action) {
            return RoutedAction::Rejected;
        }
        if action == DocumentA11yAction::Click {
            let Some(target) = session.accessibility_click_target(binding.local) else {
                return RoutedAction::Rejected;
            };
            return if target.revision == binding.revision {
                RoutedAction::Click {
                    x: target.point.x,
                    y: target.point.y,
                }
            } else {
                RoutedAction::Rejected
            };
        }
        let request = DocumentA11yActionRequest {
            revision: binding.revision,
            target: binding.local,
            action,
            data: document_action_data(raw.data.as_ref()),
        };
        if session.dispatch_accessibility_action(&request) {
            RoutedAction::Dispatched
        } else {
            RoutedAction::Rejected
        }
    }

    #[cfg(test)]
    fn host_id_for(&self, local: DocumentA11yNodeId) -> AccessNodeId {
        self.published
            .iter()
            .find_map(|(host, binding)| (binding.local == local).then_some(*host))
            .expect("local node is published")
    }

    fn allocate_host_id(&mut self) -> AccessNodeId {
        let id = self.next_host_id;
        self.next_host_id = self
            .next_host_id
            .checked_add(1)
            .expect("Ortet a11y host id overflow");
        AccessNodeId(id)
    }
}

fn document_action(action: Action, data: Option<&ActionData>) -> Option<DocumentA11yAction> {
    Some(match action {
        Action::Click => DocumentA11yAction::Click,
        Action::Focus => DocumentA11yAction::Focus,
        Action::SetValue if matches!(data, Some(ActionData::Value(_))) => {
            DocumentA11yAction::SetValue
        },
        Action::ScrollIntoView => DocumentA11yAction::ScrollIntoView,
        Action::Increment => DocumentA11yAction::Increment,
        Action::Decrement => DocumentA11yAction::Decrement,
        _ => return None,
    })
}

fn document_action_data(data: Option<&ActionData>) -> Option<DocumentA11yActionData> {
    match data {
        Some(ActionData::Value(value)) => Some(DocumentA11yActionData::Value(value.to_string())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use accesskit::{HasPopup, Live, Orientation, SortDirection, Toggled};
    use document_session_api::session_engine::{SessionEngine, SessionSpawnRequest};
    use document_session_api::{
        DocumentA11yHasPopup, DocumentA11yLive, DocumentA11yNode, DocumentA11yOrientation,
        DocumentA11yRole, DocumentA11yState,
    };
    use genet_documents::LiverySessionEngine;
    use genet_host_api::ResourceFetcher;

    #[derive(Clone)]
    struct NoFetch;
    impl ResourceFetcher for NoFetch {
        fn fetch_request(
            &self,
            _request: &genet_host_api::ResourceRequest,
        ) -> Option<genet_host_api::ResourceFetchResponse> {
            None
        }

        fn fetch(&self, _: &str) -> Option<Vec<u8>> {
            None
        }
    }

    fn session(body: &str) -> Box<dyn DocumentSession<Scene>> {
        let engine = LiverySessionEngine::new(NoFetch);
        let request = SessionSpawnRequest::new("https://example.test/")
            .with_body(body)
            .with_viewport(400, 240);
        let mut session = engine.spawn(&request).expect("Livery session");
        let _ = session.frame(400, 240);
        session
    }

    fn action(action: Action, target_node: AccessNodeId) -> A11yActionRequest {
        A11yActionRequest {
            target_tree: TreeId::ROOT,
            action,
            target_node,
            data: None,
        }
    }

    #[test]
    fn publication_keeps_the_document_root_and_a_named_heading_descendant() {
        let session = session("<h1>Ortet</h1><a href=\"notes.html\">Field notes</a>");
        let projection = session
            .accessibility_projection()
            .expect("article projection");
        let mut custody = Accessibility::default();
        let tree = custody.publish(Some(projection)).expect("publish tree");
        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.role() == Role::Document),
            "the session-provided document root is retained"
        );
        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| { node.role() == Role::Heading && node.label() == Some("Ortet") }),
            "the fixture heading is a semantic descendant, not a fabricated root name"
        );
    }

    #[test]
    fn heading_levels_lower_zero_based() {
        let session = session("<h2>Two</h2><div role=heading aria-level=4>Four</div>");
        let mut custody = Accessibility::default();
        let tree = custody
            .publish(session.accessibility_projection())
            .expect("publish tree");
        let level = |label| {
            tree.nodes
                .iter()
                .find(|(_, node)| node.label() == Some(label))
                .and_then(|(_, node)| node.level())
        };
        assert_eq!((level("Two"), level("Four")), (Some(1), Some(3)));
    }

    #[test]
    fn lowering_preserves_checkbox_and_range_state_without_inventing_absence() {
        use document_session_api::{A11yCapability, DocumentA11ySupport};

        let root = DocumentA11yNodeId::new(1);
        let checkbox = DocumentA11yNodeId::new(2);
        let slider = DocumentA11yNodeId::new(3);
        let projection = DocumentA11yProjection::new(
            1,
            DocumentA11ySupport::new(A11yCapability::Full, std::iter::empty::<String>())
                .expect("full support"),
            root,
            vec![
                DocumentA11yNode {
                    children: vec![checkbox, slider],
                    ..DocumentA11yNode::new(root, DocumentA11yRole::Document)
                },
                DocumentA11yNode {
                    parent: Some(root),
                    description: Some("Receive updates".into()),
                    name: Some("Subscribe".into()),
                    state: DocumentA11yState {
                        checked: Some(true),
                        selected: Some(false),
                        live: Some(DocumentA11yLive::Polite),
                        ..DocumentA11yState::default()
                    },
                    ..DocumentA11yNode::new(checkbox, DocumentA11yRole::CheckBox)
                },
                DocumentA11yNode {
                    parent: Some(root),
                    name: Some("Volume".into()),
                    numeric_value: Some(4.0),
                    numeric_minimum: Some(0.0),
                    numeric_maximum: Some(10.0),
                    state: DocumentA11yState {
                        orientation: Some(DocumentA11yOrientation::Horizontal),
                        has_popup: Some(DocumentA11yHasPopup::Dialog),
                        ..DocumentA11yState::default()
                    },
                    ..DocumentA11yNode::new(slider, DocumentA11yRole::Slider)
                },
            ],
        );
        let mut custody = Accessibility::default();
        let tree = custody.publish(Some(projection)).expect("publish tree");
        let checkbox = &tree
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("Subscribe"))
            .expect("checkbox")
            .1;
        assert_eq!(checkbox.toggled(), Some(Toggled::True));
        assert_eq!(checkbox.description(), Some("Receive updates"));
        assert_eq!(checkbox.is_selected(), Some(false));
        assert_eq!(checkbox.live(), Some(Live::Polite));
        let root = &tree
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Document)
            .expect("root")
            .1;
        assert_eq!(root.toggled(), None, "absent source state stays absent");
        assert_eq!(root.is_selected(), None, "absence is not false");
        let slider = &tree
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("Volume"))
            .expect("slider")
            .1;
        assert_eq!(slider.numeric_value(), Some(4.0));
        assert_eq!(slider.min_numeric_value(), Some(0.0));
        assert_eq!(slider.max_numeric_value(), Some(10.0));
        assert_eq!(slider.orientation(), Some(Orientation::Horizontal));
        assert_eq!(slider.has_popup(), Some(HasPopup::Dialog));
    }

    #[test]
    fn grid_roles_and_positions_lower() {
        let session = session(
            "<div role=grid aria-label=G aria-rowcount=-1 aria-colcount=3><div role=row \
             aria-rowindex=4><div role=columnheader aria-label=C aria-colindex=2 \
             aria-sort=ascending>C</div><div role=gridcell aria-label=X aria-colspan=2>X</div>\
             </div></div>",
        );
        let mut custody = Accessibility::default();
        let tree = custody
            .publish(session.accessibility_projection())
            .expect("publish tree");
        let labelled = |label| {
            tree.nodes
                .iter()
                .find(|(_, node)| node.label() == Some(label))
                .map(|(_, node)| node.clone())
                .expect("node")
        };
        let grid = labelled("G");
        assert_eq!(grid.role(), Role::Grid);
        assert_eq!((grid.row_count(), grid.column_count()), (None, Some(3)));
        let header = labelled("C");
        assert_eq!(header.role(), Role::ColumnHeader);
        assert_eq!(header.column_index(), Some(1));
        assert_eq!(header.sort_direction(), Some(SortDirection::Ascending));
        let cell = labelled("X");
        assert_eq!(cell.role(), Role::GridCell);
        assert_eq!(cell.column_span(), Some(2));
        let row = tree.nodes.iter().find(|(_, n)| n.role() == Role::Row);
        assert_eq!(row.and_then(|(_, n)| n.row_index()), Some(3));
    }

    #[test]
    fn foreign_tree_action_cannot_use_a_colliding_host_node() {
        let mut session = session("<input aria-label=\"Name\" value=\"a\">");
        let projection = session.accessibility_projection().unwrap();
        let local = projection
            .nodes()
            .iter()
            .find(|node| node.actions.contains(&DocumentA11yAction::Focus))
            .unwrap()
            .id;
        let mut custody = Accessibility::default();
        custody.publish(Some(projection)).unwrap();
        let mut request = action(Action::Focus, custody.host_id_for(local));
        request.target_tree = TreeId(accesskit::Uuid::from_u128(77));
        assert!(matches!(
            custody.route(session.as_mut(), &request),
            RoutedAction::Rejected
        ));
        request.target_tree = TreeId::ROOT;
        assert!(!matches!(
            custody.route(session.as_mut(), &request),
            RoutedAction::Rejected
        ));
    }

    #[test]
    fn queued_action_from_replaced_session_is_rejected_even_when_local_id_repeats() {
        let first = session("<input aria-label=\"First\" value=\"a\">");
        let first_projection = first.accessibility_projection().expect("first projection");
        let local = first_projection
            .nodes()
            .iter()
            .find(|node| node.actions.contains(&DocumentA11yAction::Focus))
            .expect("focusable node")
            .id;
        let mut custody = Accessibility::default();
        custody
            .publish(Some(first_projection.clone()))
            .expect("publish A");
        let queued = action(Action::Focus, custody.host_id_for(local));

        let mut second = session("<input aria-label=\"Second\" value=\"b\">");
        let second_projection = first_projection.clone();
        assert_eq!(
            second_projection
                .nodes()
                .iter()
                .find(|node| node.actions.contains(&DocumentA11yAction::Focus))
                .expect("focusable B")
                .id,
            local,
            "fixture reuses the engine-local id"
        );
        custody.replace_session();
        custody.publish(Some(second_projection)).expect("publish B");
        assert_eq!(custody.route(&mut *second, &queued), RoutedAction::Rejected);
    }

    #[test]
    fn absent_projection_withdraws_the_old_tree_and_its_actions() {
        let mut session = session("<a href=\"notes.html\">Field notes</a>");
        let projection = session.accessibility_projection().expect("projection");
        let local = projection
            .nodes()
            .iter()
            .find(|node| node.actions.contains(&DocumentA11yAction::Focus))
            .expect("focusable link")
            .id;
        let mut custody = Accessibility::default();
        custody.publish(Some(projection)).expect("publish content");
        let stale = action(Action::Focus, custody.host_id_for(local));
        custody.replace_session();
        let withdrawn = custody.publish(None).expect("withdraw old tree");
        assert_eq!(withdrawn.nodes.len(), 1, "only the empty document remains");
        assert_eq!(withdrawn.nodes[0].1.role(), Role::Document);
        assert_eq!(custody.route(&mut *session, &stale), RoutedAction::Rejected);
        assert_eq!(custody.publish(None), None, "do not churn empty trees");
    }

    #[test]
    fn stale_revision_and_unadvertised_action_are_rejected_but_current_focus_dispatches() {
        let mut session = session("<a href=\"notes.html\">Field notes</a>");
        let first = session
            .accessibility_projection()
            .expect("first projection");
        let local = first
            .nodes()
            .iter()
            .find(|node| node.actions.contains(&DocumentA11yAction::Focus))
            .expect("focusable node")
            .id;
        let mut custody = Accessibility::default();
        custody.publish(Some(first)).expect("publish first");
        let stale = action(Action::Focus, custody.host_id_for(local));
        let wrong_action = action(Action::ScrollIntoView, custody.host_id_for(local));
        assert_eq!(
            custody.route(&mut *session, &wrong_action),
            RoutedAction::Rejected
        );

        assert_eq!(
            custody.route(&mut *session, &stale),
            RoutedAction::Dispatched
        );
        let current = session
            .accessibility_projection()
            .expect("focus changes projection");
        custody
            .publish(Some(current.clone()))
            .expect("publish current revision");
        assert_eq!(custody.route(&mut *session, &stale), RoutedAction::Rejected);
        let fresh = action(Action::Focus, custody.host_id_for(local));
        assert_eq!(
            custody.route(&mut *session, &fresh),
            RoutedAction::Dispatched
        );
    }
}
