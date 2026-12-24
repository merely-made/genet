//! What a node says about others by naming them.
use std::collections::{HashMap, HashSet};

use document_session_api::{DocumentA11yNode, DocumentA11yNodeId, DocumentA11yRelations};
use layout_dom_api::LayoutDom;

use super::attributes::attr;
use super::name::{DESCRIBEDBY, LABELLEDBY, Names};
use super::neutral_node_id;

const ACTIVE: &str = "aria-activedescendant";
const CONTROLS: &str = "aria-controls";
const DETAILS: &str = "aria-details";
const ERROR: &str = "aria-errormessage";
const FLOWTO: &str = "aria-flowto";
/// The list that HTML has for a field to choose from.
pub(super) const SUGGESTIONS: &str = "list";
pub(super) const RELATIONS: [&str; 7] = [
    ACTIVE,
    CONTROLS,
    DESCRIBEDBY,
    DETAILS,
    ERROR,
    FLOWTO,
    LABELLEDBY,
];

impl<D: LayoutDom> Names<'_, D> {
    /// The nodes that each node names, of those that `published` knows.
    pub(super) fn relations(
        &self,
        published: impl Fn(DocumentA11yNodeId) -> bool,
    ) -> HashMap<DocumentA11yNodeId, DocumentA11yRelations> {
        self.relating
            .iter()
            .filter_map(|node| {
                let named = |attribute| {
                    let nodes = self.references(*node, attribute).into_iter();
                    nodes
                        .map(|node| neutral_node_id(self.dom, node))
                        .filter(|id| published(*id))
                        .collect::<Vec<_>>()
                };
                let mut controls = named(CONTROLS);
                if self.tag(*node) == Some("input") {
                    controls.extend(named(SUGGESTIONS));
                }
                let wrong = attr(self.dom, *node, "aria-invalid")
                    .map(str::trim)
                    .is_some_and(|said| !said.is_empty() && !said.eq_ignore_ascii_case("false"));
                let relations = DocumentA11yRelations {
                    controls,
                    labelled_by: named(LABELLEDBY),
                    described_by: named(DESCRIBEDBY),
                    details: named(DETAILS),
                    flows_to: named(FLOWTO),
                    error_messages: if wrong { named(ERROR) } else { Vec::new() },
                    active_descendant: named(ACTIVE).first().copied(),
                };
                (relations != DocumentA11yRelations::default())
                    .then(|| (neutral_node_id(self.dom, *node), relations))
            })
            .collect()
    }
}

pub(super) fn fill<D: LayoutDom>(names: &Names<'_, D>, nodes: &mut [DocumentA11yNode]) {
    if names.relating.is_empty() {
        return;
    }
    let published: HashSet<_> = nodes.iter().map(|node| node.id).collect();
    let mut relations = names.relations(|id| published.contains(&id));
    for node in nodes {
        node.relations = relations.remove(&node.id).unwrap_or_default();
    }
}
