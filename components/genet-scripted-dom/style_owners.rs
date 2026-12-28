use std::collections::HashSet;

use layout_dom_api::{DomMutation, LayoutDom, changed_sheet_owners, is_css_type, is_style};
use markup5ever::{local_name, ns};

use crate::{Node, NodeId, NodeKind, ScriptedDom};

/// A style or link element whose sheet has to be read again.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ChangedSheet {
    pub owner: NodeId,
    /// How often it changed. For a link that is once, because it gives up the sheets that it hasn't
    /// got yet.
    pub changes: u32,
}

impl ChangedSheet {
    /// Take the earlier entry before appending the new one. Only styles keep both counts.
    pub fn replacing<T>(
        mut self,
        pending: &mut Vec<T>,
        is_style: bool,
        sheet: impl Fn(&T) -> Self,
    ) -> Self {
        if let Some(index) = pending
            .iter()
            .position(|old| sheet(old).owner == self.owner)
        {
            let old = pending.remove(index);
            if is_style {
                self.changes += sheet(&old).changes;
            }
        }
        self
    }
}

/// The style and link elements of a document whose sheets have to be read again.
#[derive(Default)]
pub(crate) struct StyleOwners {
    /// Whether the document has ever had such an element.
    has_any: bool,
    /// Style elements that a parser is still filling.
    open: Vec<NodeId>,
    changed: Vec<ChangedSheet>,
}

impl StyleOwners {
    /// Takes note of a new node.
    pub(crate) fn meet(&mut self, node: &Node) {
        self.has_any |= is_owner(node);
    }

    /// Takes over what `source` knows about the nodes that moved from its document to this one.
    pub(crate) fn follow(&mut self, source: &mut Self, moving: &HashSet<u64>) {
        self.has_any |= source.has_any;
        let moved = |sheet: &mut ChangedSheet| moving.contains(&sheet.owner.raw());
        self.changed.extend(source.changed.extract_if(.., moved));
    }

    /// The elements that have changed. They stay, also when they leave the document.
    pub(crate) fn waiting(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.changed.iter().map(|sheet| sheet.owner)
    }
}

fn is_owner(node: &Node) -> bool {
    let name = node.name.as_ref();
    name.is_some_and(|name| name.ns == ns!(html) && matches!(&*name.local, "style" | "link"))
}

impl ScriptedDom {
    pub fn has_changed_style_owners(&self) -> bool {
        !self.style_owners.changed.is_empty()
    }

    /// Owners whose script objects must survive until the next checkpoint.
    pub fn waiting_style_owners(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.style_owners.waiting()
    }

    /// The style and link elements that have come into the document since the last call, or changed
    /// so that their sheets have to be read again. The one that changed last comes last.
    pub fn take_changed_style_owners(&mut self) -> Vec<ChangedSheet> {
        let mut changed = std::mem::take(&mut self.style_owners.changed);
        changed.retain(|sheet| self.is_live(sheet.owner));
        changed
    }

    /// Counts a style or link element among those that have changed. One that a parser is still
    /// filling waits for its end tag, and a style element of another type has no sheet.
    pub fn note_changed_style_owner(&mut self, id: NodeId) {
        let is_owner = self.nodes.get(&id.raw()).is_some_and(is_owner);
        if !is_owner || self.style_owners.open.contains(&id) || !self.is_connected(id) {
            return;
        }
        let is_style = is_style(self, id);
        if is_style && !is_css_type(self.attribute(id, &ns!(), &local_name!("type"))) {
            return;
        }
        let changed = &mut self.style_owners.changed;
        let sheet = ChangedSheet {
            owner: id,
            changes: 1,
        };
        let sheet = sheet.replacing(changed, is_style, |entry| *entry);
        changed.push(sheet);
    }

    /// Takes note of children that went out together before others came in. For a style element
    /// that is one change more.
    pub(crate) fn note_refilled_style_owner(&mut self, id: NodeId) {
        if is_style(self, id) {
            self.note_changed_style_owner(id);
        }
    }

    pub(crate) fn open_style_owner(&mut self, id: NodeId) {
        if is_style(self, id) {
            self.style_owners.open.push(id);
        }
    }

    pub(crate) fn replace_open_style_owner(&mut self, handle: NodeId, made: NodeId) {
        if let Some(owner) = self.style_owners.open.iter_mut().find(|id| **id == handle) {
            *owner = made;
        }
    }

    pub(crate) fn close_style_owner(&mut self, id: NodeId) {
        let open = &mut self.style_owners.open;
        if let Some(place) = open.iter().rposition(|&other| other == id) {
            open.remove(place);
            self.note_changed_style_owner(id);
        }
    }

    pub(crate) fn note_style_owners(&mut self, mutation: &DomMutation<NodeId>) {
        if !self.style_owners.has_any || self.concerns_no_sheet(mutation) {
            return;
        }
        for owner in changed_sheet_owners(self, mutation) {
            self.note_changed_style_owner(owner);
        }
    }

    /// Whether the mutation puts a single node of another kind, or a tree outside of the document,
    /// into something that isn't a style element.
    fn concerns_no_sheet(&self, mutation: &DomMutation<NodeId>) -> bool {
        let DomMutation::Inserted { node, parent } = *mutation else {
            return false;
        };
        let child = self.node(node);
        let is_alone = child.children.is_empty() && !self.shadow_hosts.contains_key(&node.raw());
        let is_plain =
            is_alone && child.kind != NodeKind::ProcessingInstruction && !is_owner(child);
        !is_style(self, parent) && (is_plain || !self.is_connected(parent))
    }
}

#[cfg(test)]
mod tests {
    use layout_dom_api::{LayoutDomMut, LocalName, QualName};

    use super::*;

    fn element(dom: &mut ScriptedDom, name: &str) -> NodeId {
        dom.create_element(QualName::new(None, ns!(html), LocalName::from(name)))
    }

    fn attribute(name: &str) -> QualName {
        QualName::new(None, ns!(), LocalName::from(name))
    }

    /// A document with an element, a style element and a link in it.
    fn page() -> (ScriptedDom, NodeId, NodeId, NodeId) {
        let mut dom = ScriptedDom::new();
        let root = element(&mut dom, "html");
        let document = dom.document();
        dom.append_child(document, root);
        let [style, link] = ["style", "link"].map(|name| {
            let node = element(&mut dom, name);
            dom.append_child(root, node);
            node
        });
        assert_eq!(changed(&mut dom), [(style, 1), (link, 1)]);
        (dom, root, style, link)
    }

    fn changed(dom: &mut ScriptedDom) -> Vec<(NodeId, u32)> {
        let changed = dom.take_changed_style_owners().into_iter();
        changed.map(|sheet| (sheet.owner, sheet.changes)).collect()
    }

    #[test]
    fn a_detached_owner_lives_until_its_change_is_taken() {
        let (mut dom, root, style, link) = page();
        dom.append_child(root, style);
        dom.remove_child(style);
        dom.remove_child(link);
        assert!(dom.is_live(style) && dom.is_live(link));
        dom.collect([]);
        assert!(dom.is_live(style));
        assert!(!dom.is_live(link));
        assert_eq!(changed(&mut dom), [(style, 1)]);
        dom.collect([]);
        assert!(!dom.is_live(style));
    }

    #[test]
    fn changes_follow_their_subtree_and_keep_their_counts() {
        let (mut source, root, style, link) = page();
        let mut destination = ScriptedDom::new();
        let group = element(&mut source, "div");
        source.append_child(root, group);
        source.append_child(group, style);
        source.set_text_content(style, "p {}");
        source.append_child(root, link);
        source.remove_child(group);
        source
            .transfer_detached_subtree_preserving_mutations_to(&mut destination, group)
            .expect("move the group");
        source.collect([]);
        destination.collect([]);
        assert!(!source.is_live(style));
        assert_eq!(changed(&mut source), [(link, 1)]);
        assert!(destination.is_live(group));
        assert_eq!(changed(&mut destination), [(style, 2)]);
        destination.collect([]);
        assert!(!destination.is_live(style));
    }

    #[test]
    fn owners_change_when_they_enter_the_document() {
        let (mut dom, root, style, link) = page();
        let holder = element(&mut dom, "div");
        for node in [style, link] {
            dom.append_child(holder, node);
        }
        assert!(!dom.has_changed_style_owners(), "they stand outside now");
        dom.append_child(root, holder);
        assert_eq!(changed(&mut dom), [(style, 1), (link, 1)]);
        for node in [link, style, link, style] {
            dom.insert_before(root, node, Some(holder));
        }
        assert_eq!(changed(&mut dom), [(link, 1), (style, 2)]);
        dom.remove(style);
        assert!(!dom.has_changed_style_owners());
    }

    #[test]
    fn a_style_element_changes_with_its_children() {
        let (mut dom, _, style, _) = page();
        let mut changes = |change: &mut dyn FnMut(&mut ScriptedDom)| {
            change(&mut dom);
            changed(&mut dom)
                .iter()
                .map(|(_, changes)| changes)
                .sum::<u32>()
        };
        let mut first = style;
        assert_eq!(changes(&mut |dom| dom.set_text_content(style, "p {}")), 1);
        assert_eq!(
            changes(&mut |dom| dom.set_text_content(style, "p {}")),
            2,
            "one goes, one comes"
        );
        let mut comment = |dom: &mut ScriptedDom| {
            first = dom.create_comment("one");
            dom.append_child(style, first);
        };
        assert_eq!(changes(&mut comment), 1);
        assert_eq!(changes(&mut |dom| dom.set_text_content(first, "two")), 1);
        assert_eq!(changes(&mut |dom| dom.remove(first)), 1);
        assert_eq!(changes(&mut |dom| dom.set_text_content(style, "")), 1);
        assert_eq!(changes(&mut |dom| dom.set_text_content(style, "")), 0);
        let mut nothing = |dom: &mut ScriptedDom| {
            let empty = dom.create_fragment();
            dom.replace_inner_fragment(style, empty);
        };
        assert_eq!(changes(&mut nothing), 0);
        assert_eq!(changes(&mut |dom| dom.set_inner_html(style, "p {}")), 1);
        assert_eq!(changes(&mut |dom| dom.set_inner_html(style, "a {}")), 2);
    }

    #[test]
    fn only_some_attributes_count() {
        let (mut dom, _, style, link) = page();
        let mut changed = |node: NodeId, name: &str, value: Option<&str>| {
            match value {
                Some(value) => dom.set_attribute(node, attribute(name), value),
                None => dom.remove_attribute(node, attribute(name)),
            }
            !dom.take_changed_style_owners().is_empty()
        };
        assert!(!changed(style, "media", Some("print")));
        assert!(
            !changed(style, "type", Some("text/plain")),
            "no sheet any more"
        );
        assert!(changed(style, "type", None));
        assert!(!changed(style, "href", Some("a.css")));

        assert!(changed(link, "rel", Some("stylesheet")));
        assert!(!changed(link, "rel", Some("icon StyleSheet")));
        assert!(changed(link, "href", Some("a.css")));
        assert!(!changed(link, "href", Some("a.css")));
        assert!(!changed(link, "media", Some("print")));
        assert!(!changed(link, "type", Some("TEXT/css; charset=utf-8")));
        assert!(changed(link, "type", Some("text/plain")));
        assert!(changed(link, "disabled", Some("")));
        assert!(!changed(link, "disabled", Some("disabled")));
        assert!(changed(link, "disabled", None));
        assert!(changed(link, "rel", Some("alternate stylesheet")));
    }

    #[test]
    fn an_open_style_element_waits_for_its_end() {
        let (mut dom, root, _, _) = page();
        let style = element(&mut dom, "style");
        dom.open_style_owner(style);
        dom.append_child(root, style);
        let text = dom.create_text("p {}");
        dom.append_child(style, text);
        assert!(!dom.has_changed_style_owners());
        dom.close_style_owner(style);
        assert_eq!(changed(&mut dom), [(style, 1)]);
        dom.close_style_owner(style);
        assert!(!dom.has_changed_style_owners());
    }
}
