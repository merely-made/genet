use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use document_session_api::{
    DocumentA11yNode, DocumentA11yNodeId, DocumentA11yProjection, DocumentA11yRelations,
    DocumentA11ySet,
};
use genet_livery::LiveryLayout;
use layout_dom_api::{DomMutation, LayoutDom};

use super::batch::Refusal;
use super::name::Names;
use super::pass::{Found, Pass, relate};
use super::words::WordBoxes;
use super::{A11yStyleQueries, neutral_node_id, projection_from};
use crate::render::ScrollOffsets;

mod reread;
mod touched;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum A11yUpdate {
    Patched {
        added: Vec<DocumentA11yNodeId>,
        changed: Vec<DocumentA11yNodeId>,
        removed: Vec<DocumentA11yNodeId>,
        moved: Vec<DocumentA11yNodeId>,
    },
    #[default]
    Rebuilt,
}

struct Retained<Id> {
    node: DocumentA11yNode,
    found: Found<Id>,
    /// What the author says of its place. The rest is counted.
    authored: DocumentA11ySet,
}

impl<Id> Retained<Id> {
    fn new(node: DocumentA11yNode, found: Found<Id>) -> Self {
        Self {
            authored: node.set,
            node,
            found,
        }
    }
}

pub struct A11ySession<Id> {
    revision: u64,
    root: DocumentA11yNodeId,
    nodes: HashMap<DocumentA11yNodeId, Retained<Id>>,
    focus: Option<Id>,
    scroll: ScrollOffsets<Id>,
    references: HashMap<Id, Vec<Option<Id>>>,
    /// The nodes that name others.
    related: HashSet<DocumentA11yNodeId>,
    own_labels: HashSet<Id>,
    refused: Option<Refusal>,
}

fn names<'a, D: LayoutDom>(
    dom: &'a D,
    fragments: &'a LiveryLayout<D::NodeId>,
    style: &'a A11yStyleQueries<'a, D::NodeId>,
) -> Names<'a, D>
where
    D::NodeId: Copy + Eq + Hash,
{
    Names::new(dom)
        .with_layout(fragments)
        .with_generated(style.generated)
        .with_rendered(style.rendered)
}

impl<Id: Copy + Eq + Hash> A11ySession<Id> {
    pub fn new<D: LayoutDom<NodeId = Id>>(
        dom: &D,
        fragments: &LiveryLayout<Id>,
        focus: Option<Id>,
        revision: u64,
        scroll_offsets: Option<&ScrollOffsets<Id>>,
        style: &A11yStyleQueries<'_, Id>,
    ) -> Self {
        let mut session = Self {
            revision,
            root: neutral_node_id(dom, dom.document()),
            nodes: HashMap::new(),
            focus,
            scroll: ScrollOffsets::new(),
            references: HashMap::new(),
            related: HashSet::new(),
            own_labels: HashSet::new(),
            refused: None,
        };
        let names = names(dom, fragments, style);
        session.rebuild(
            &Pass {
                dom,
                fragments,
                scroll_offsets,
                names: &names,
                focus,
                words: WordBoxes::default(),
            },
            revision,
        );
        session
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the projection's inputs, as the free functions take them, plus the batch"
    )]
    pub fn update<D: LayoutDom<NodeId = Id>>(
        &mut self,
        dom: &D,
        fragments: &LiveryLayout<Id>,
        focus: Option<Id>,
        revision: u64,
        scroll_offsets: Option<&ScrollOffsets<Id>>,
        style: &A11yStyleQueries<'_, Id>,
        restyled: Option<&HashSet<Id>>,
        mutations: &[DomMutation<Id>],
    ) -> A11yUpdate {
        let names = names(dom, fragments, style);
        let pass = Pass {
            dom,
            fragments,
            scroll_offsets,
            names: &names,
            focus,
            words: WordBoxes::default(),
        };
        match self.patch(&pass, restyled, mutations) {
            Ok(update) => {
                self.refused = None;
                self.revision = revision;
                self.focus = focus;
                update
            },
            Err(refusal) => {
                self.refused = Some(refusal);
                self.rebuild(&pass, revision);
                A11yUpdate::Rebuilt
            },
        }
    }

    pub fn node(&self, id: DocumentA11yNodeId) -> Option<&DocumentA11yNode> {
        self.nodes.get(&id).map(|retained| &retained.node)
    }

    pub fn root(&self) -> DocumentA11yNodeId {
        self.root
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn projection(&self) -> DocumentA11yProjection {
        let mut out = Vec::with_capacity(self.nodes.len());
        let mut pending = vec![(self.root, false)];
        while let Some((id, expanded)) = pending.pop() {
            let Some(retained) = self.nodes.get(&id) else {
                continue;
            };
            if expanded {
                out.push(retained.node.clone());
            } else {
                pending.push((id, true));
                pending.extend(retained.node.children.iter().rev().map(|c| (*c, false)));
            }
        }
        projection_from(self.revision, self.root, out)
    }

    #[cfg(test)]
    pub(crate) fn refusal(&self) -> Option<Refusal> {
        self.refused
    }

    fn rebuild<D: LayoutDom<NodeId = Id>>(&mut self, pass: &Pass<'_, D>, revision: u64) {
        let dom = pass.dom;
        let (mut nodes, found) = pass.page();
        let authored: Vec<_> = nodes.iter().map(|node| node.set).collect();
        relate(pass.names, &mut nodes);
        let related = |node: &&DocumentA11yNode| node.relations != DocumentA11yRelations::default();
        self.related = nodes.iter().filter(related).map(|node| node.id).collect();
        self.nodes = nodes
            .into_iter()
            .zip(found)
            .zip(authored)
            .map(|((node, found), authored)| {
                let id = node.id;
                (
                    id,
                    Retained {
                        node,
                        found,
                        authored,
                    },
                )
            })
            .collect();
        self.revision = revision;
        self.root = neutral_node_id(dom, dom.document());
        self.focus = pass.focus;
        self.scroll = pass.scroll_offsets.cloned().unwrap_or_default();
        self.references = pass.names.resolved_references();
        self.own_labels.clone_from(&pass.names.own_labels);
    }

    /// Makes the retained nodes say what the page says after a batch of changes. A refusal can
    /// leave them half done.
    fn patch<D: LayoutDom<NodeId = Id>>(
        &mut self,
        pass: &Pass<'_, D>,
        restyled: Option<&HashSet<Id>>,
        mutations: &[DomMutation<Id>],
    ) -> Result<A11yUpdate, Refusal> {
        let restyled = restyled.ok_or(Refusal::NoRestyledSet)?;
        if pass.scroll_offsets.cloned().unwrap_or_default() != self.scroll {
            return Err(Refusal::ScrollOffsetsChanged);
        }
        let references = pass.names.resolved_references();
        let placed = self.place_again(pass);
        let touched = self.touched(pass, &references, restyled, mutations, &placed)?;
        let update = self.read_again(pass, touched, placed)?;
        self.references = references;
        self.own_labels.clone_from(&pass.names.own_labels);
        Ok(update)
    }
}
