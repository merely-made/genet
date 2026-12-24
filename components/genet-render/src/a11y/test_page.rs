//! Small pages that the tests read, change and read again.
use accesskit::{Node as AccessNode, NodeId as AccessNodeId};
use accesskit_consumer::Tree;
use document_session_api::{DocumentA11yNode, DocumentA11yNodeId};
use genet_scripted_dom::ScriptedDom;
use layout_dom_api::LayoutDomMut;

use super::session_tests::Host;
use super::table_fixture::by_id;
use super::{A11yUpdate, accesskit_tree_from_projection, neutral_node_id};

pub(super) fn page(body: &str) -> Host {
    let html = format!("<html><body>{body}</body></html>");
    let mut dom = ScriptedDom::from_serialized_document(&html);
    dom.drain_mutations(&mut Vec::new());
    Host::new(dom)
}

impl Host {
    pub(super) fn id(&self, id: &str) -> DocumentA11yNodeId {
        neutral_node_id(&self.dom, by_id(&self.dom, id))
    }

    pub(super) fn find(&self, id: &str) -> Option<&DocumentA11yNode> {
        self.session.node(self.id(id))
    }

    /// What is published of the element with this id.
    pub(super) fn read(&self, id: &str) -> &DocumentA11yNode {
        self.find(id)
            .unwrap_or_else(|| panic!("{id} isn't published"))
    }

    /// Changes the page and reads it again, piece by piece and as a whole.
    pub(super) fn changed(&mut self, edit: impl FnOnce(&mut ScriptedDom)) -> A11yUpdate {
        self.frame_with(edit, true, None)
    }

    /// The same as the platforms get it.
    pub(super) fn native(&self, id: &str) -> AccessNode {
        let id = AccessNodeId(self.read(id).id.get());
        let mut nodes = accesskit_tree_from_projection(self.session.projection()).nodes;
        let at = nodes.iter().position(|(other, _)| *other == id);
        nodes.swap_remove(at.expect("a published node")).1
    }

    /// The whole page in AccessKit's own hands, as its adapters have it.
    pub(super) fn consumed(&self) -> Tree {
        Tree::new(
            accesskit_tree_from_projection(self.session.projection()),
            true,
        )
    }
}
