use std::collections::{HashMap, HashSet};

use document_session_api::DocumentA11yRole;
use genet_livery::LiveryLayout;
use layout_dom_api::{LayoutDom, NodeKind, flat_parent};

use super::attributes::{attr, filled, flat, is_withheld};
use super::controls::{drop_down_around, input_kind, native_selected};
use super::relations::{RELATIONS, SUGGESTIONS};

pub(super) struct Names<'a, D: LayoutDom> {
    pub(super) dom: &'a D,
    /// All elements there are, rendered or not.
    pub(super) elements: Vec<D::NodeId>,
    ids: HashMap<D::NodeId, HashMap<&'a str, D::NodeId>>,
    labels: Vec<(D::NodeId, D::NodeId)>,
    referrers: Vec<(D::NodeId, D::NodeId)>,
    /// The nodes that name others by id.
    pub(super) relating: Vec<D::NodeId>,
    /// The nodes that say what an item they lie in is called, so that nobody has to read them.
    pub(super) own_labels: HashSet<D::NodeId>,
    /// HTML's radio buttons.
    pub(super) radios: Vec<D::NodeId>,
    pub(super) fragments: Option<&'a LiveryLayout<D::NodeId>>,
    generated: Option<&'a dyn Fn(D::NodeId) -> (String, String)>,
    rendered: Option<&'a dyn Fn(D::NodeId) -> bool>,
}

pub(super) const LABELLEDBY: &str = "aria-labelledby";
pub(super) const DESCRIBEDBY: &str = "aria-describedby";
pub(super) const LABEL_FOR: &str = "for";

fn default_button_name(kind: &str) -> &'static str {
    match kind {
        "submit" => "Submit",
        "reset" => "Reset",
        "image" => "Submit Query",
        _ => "",
    }
}

/// Whether ARIA names a role by all that is in the element.
fn content_allowed(role: DocumentA11yRole) -> bool {
    use DocumentA11yRole as Role;
    matches!(
        role,
        Role::Button
            | Role::Cell
            | Role::CheckBox
            | Role::ColumnHeader
            | Role::GridCell
            | Role::Heading { .. }
            | Role::Link
            | Role::MenuItem
            | Role::MenuItemCheckBox
            | Role::MenuItemRadio
            | Role::ListBoxOption
            | Role::RadioButton
            | Role::Row
            | Role::RowHeader
            | Role::Switch
            | Role::Tab
            | Role::Tooltip
            | Role::TreeItem
    )
}

/// Who says what a node is called.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NamedBy {
    Author,
    Contents,
    /// A heading, a caption or a tooltip. It doesn't get into the names around the node, its
    /// contents do.
    Title,
}

/// How a name is asked for. By default it is the node's own.
#[derive(Clone, Copy, Default)]
pub(super) struct Ask {
    /// Another node named this one.
    pub(super) referenced: bool,
    pub(super) suppress_title: bool,
    pub(super) include_hidden: bool,
    /// The node is in the one that gets the name.
    pub(super) descendant: bool,
}

impl<'a, D: LayoutDom> Names<'a, D> {
    pub(super) fn new(dom: &'a D) -> Self {
        let mut names = Self {
            dom,
            elements: Vec::new(),
            ids: HashMap::new(),
            labels: Vec::new(),
            referrers: Vec::new(),
            relating: Vec::new(),
            own_labels: HashSet::new(),
            radios: Vec::new(),
            fragments: None,
            generated: None,
            rendered: None,
        };
        let mut pending = vec![(dom.document(), dom.document())];
        while let Some((node, tree)) = pending.pop() {
            if dom.kind(node) == NodeKind::Element {
                names.elements.push(node);
            }
            let (mut refers, mut relates) = (false, false);
            for attribute in dom.attributes(node) {
                let name = attribute.name.local.as_str();
                if !attribute.name.ns.as_str().is_empty() {
                    continue;
                }
                if name == "id" {
                    let ids = names.ids.entry(tree).or_default();
                    ids.entry(attribute.value).or_insert(node);
                }
                refers |= name == LABELLEDBY || name == DESCRIBEDBY;
                relates |= RELATIONS.contains(&name) || name == SUGGESTIONS;
            }
            if dom.has_own_semantics(node) {
                (refers, relates) = (true, true);
            }
            if input_kind(dom, node) == Some("radio") {
                names.radios.push(node);
            }
            if refers {
                names.referrers.push((node, tree));
            }
            if relates {
                names.relating.push(node);
            }
            if names.tag(node) == Some("label") {
                names.labels.push((node, tree));
            }
            if let Some(root) = dom
                .has_shadow_trees()
                .then(|| dom.shadow_root(node))
                .flatten()
            {
                pending.push((root, root));
            }
            let from = pending.len();
            pending.extend(dom.dom_children(node).map(|child| (child, tree)));
            pending[from..].reverse();
        }
        names.own_labels = names.find_own_labels();
        names
    }

    fn find_own_labels(&self) -> HashSet<D::NodeId> {
        let mut own = HashSet::new();
        for (item, _) in &self.referrers {
            let labels = self.references(*item, LABELLEDBY);
            if labels.is_empty() || !content_allowed(super::document_role(self.dom, *item)) {
                continue;
            }
            let inside = |label: &D::NodeId| {
                let mut at = flat_parent(self.dom, *label);
                while let Some(node) = at.filter(|node| node != item) {
                    at = flat_parent(self.dom, node);
                }
                at.is_some()
            };
            own.extend(labels.into_iter().filter(inside));
        }
        own
    }

    pub(super) fn with_layout(mut self, fragments: &'a LiveryLayout<D::NodeId>) -> Self {
        self.fragments = Some(fragments);
        self
    }

    pub(super) fn with_generated(
        mut self,
        generated: &'a dyn Fn(D::NodeId) -> (String, String),
    ) -> Self {
        self.generated = Some(generated);
        self
    }

    pub(super) fn with_rendered(mut self, rendered: &'a dyn Fn(D::NodeId) -> bool) -> Self {
        self.rendered = Some(rendered);
        self
    }

    pub(super) fn tag(&self, node: D::NodeId) -> Option<&'a str> {
        super::attributes::tag(self.dom, node)
    }

    fn button_input(&self, node: D::NodeId) -> Option<&'static str> {
        input_kind(self.dom, node)
            .filter(|kind| matches!(*kind, "button" | "image" | "reset" | "submit"))
    }

    fn content_barred(&self, node: D::NodeId) -> Option<bool> {
        use DocumentA11yRole as Role;
        match super::document_role(self.dom, node) {
            Role::AlertDialog | Role::Article | Role::Dialog => Some(true),
            Role::Group | Role::Table | Role::Grid | Role::TreeGrid => Some(false),
            _ => None,
        }
    }

    fn first_heading(&self, node: D::NodeId) -> Option<D::NodeId> {
        for child in self.dom.flat_children(node) {
            if self.dom.kind(child) != NodeKind::Element || self.hidden(child) {
                continue;
            }
            if matches!(
                super::document_role(self.dom, child),
                DocumentA11yRole::Heading { .. }
            ) {
                return Some(child);
            }
            if let Some(heading) = self.first_heading(child) {
                return Some(heading);
            }
        }
        None
    }

    /// Whether the words that lie right in a node name it, as they name what has no role.
    fn is_named_by_its_words(&self, node: D::NodeId, role: DocumentA11yRole) -> bool {
        use DocumentA11yRole as Role;
        matches!(
            role,
            Role::Unknown
                | Role::Alert
                | Role::Caption
                | Role::Code
                | Role::Definition
                | Role::Deletion
                | Role::Emphasis
                | Role::Insertion
                | Role::Label
                | Role::ListItem
                | Role::Log
                | Role::Mark
                | Role::Note
                | Role::Paragraph
                | Role::Status
                | Role::Strong
                | Role::Subscript
                | Role::Superscript
                | Role::Term
                | Role::Time
                | Role::Timer
        ) && self.has_direct_text(node)
    }

    /// Whether an element has words that don't lie in another element.
    pub(super) fn has_direct_text(&self, node: D::NodeId) -> bool {
        let text = |s: &str| !flat(s).is_empty();
        self.dom
            .flat_children(node)
            .any(|child| self.dom.kind(child).is_text() && self.dom.text(child).is_some_and(text))
            || self
                .generated
                .map(|f| f(node))
                .is_some_and(|(before, after)| text(&before) || text(&after))
    }

    pub(super) fn labelable(&self, node: D::NodeId) -> bool {
        match self.tag(node) {
            Some("input") => input_kind(self.dom, node) != Some("hidden"),
            Some("button" | "meter" | "output" | "progress" | "select" | "textarea") => true,
            _ => false,
        }
    }

    fn first_control(&self, node: D::NodeId) -> Option<D::NodeId> {
        for child in self.dom.dom_children(node) {
            if self.labelable(child) {
                return Some(child);
            }
            if let Some(control) = self.first_control(child) {
                return Some(control);
            }
        }
        None
    }

    pub(super) fn tree(&self, node: D::NodeId) -> D::NodeId {
        if self.dom.has_shadow_trees() {
            self.dom.node_tree_root(node)
        } else {
            self.dom.document()
        }
    }

    fn element_by_id(&self, tree: D::NodeId, id: &str) -> Option<D::NodeId> {
        self.ids.get(&tree)?.get(id).copied()
    }

    pub(super) fn references(&self, node: D::NodeId, attribute: &str) -> Vec<D::NodeId> {
        let mut seen = HashSet::new();
        if let Some(mut linked) = self.dom.linked_elements(node, attribute) {
            linked.retain(|id| seen.insert(*id));
            return linked;
        }
        let tree = self.tree(node);
        attr(self.dom, node, attribute)
            .unwrap_or("")
            .split_ascii_whitespace()
            .filter_map(|id| self.element_by_id(tree, id))
            .filter(|id| seen.insert(*id))
            .collect()
    }

    pub(super) fn resolved_references(&self) -> HashMap<D::NodeId, Vec<Option<D::NodeId>>> {
        let mut out: HashMap<_, Vec<_>> = HashMap::new();
        for (node, tree) in &self.referrers {
            for name in [LABELLEDBY, DESCRIBEDBY] {
                if let Some(linked) = self.dom.linked_elements(*node, name) {
                    let linked = linked.into_iter().map(Some);
                    out.entry(*node).or_default().extend(linked);
                    continue;
                }
                let tokens = attr(self.dom, *node, name).unwrap_or("");
                out.entry(*node).or_default().extend(
                    tokens
                        .split_ascii_whitespace()
                        .map(|id| self.element_by_id(*tree, id)),
                );
            }
        }
        for (label, tree) in &self.labels {
            if let Some(id) = attr(self.dom, *label, LABEL_FOR) {
                out.entry(*label)
                    .or_default()
                    .push(self.element_by_id(*tree, id));
            }
        }
        out
    }

    #[cfg(test)]
    pub(super) fn name(&self, node: D::NodeId) -> Option<String> {
        self.said(node).map(|(name, _)| name)
    }

    /// What a node is called, and who says so.
    pub(super) fn said(&self, node: D::NodeId) -> Option<(String, NamedBy)> {
        if self.hidden(node) {
            return None;
        }
        let mut visited = HashSet::from([node]);
        let ask = Ask::default();
        if let Some(given) = self.given(node, ask, false, &mut visited) {
            return given.map(|name| (flat(&name), NamedBy::Author));
        }
        if let Some(title) = self.own_title(node, ask, &mut visited) {
            return title.map(|name| (flat(&name), NamedBy::Title));
        }
        if let Some(contents) = self.contents(node, ask, &mut visited) {
            return Some((flat(&contents), NamedBy::Contents));
        }
        self.otherwise(node, ask, &mut visited)
            .map(|name| (flat(&name), NamedBy::Title))
    }

    /// Whether the names around a node do without the words in it.
    pub(super) fn is_left_out(&self, node: D::NodeId) -> bool {
        self.is_away(node)
            || matches!(self.said(node), Some((_, NamedBy::Author)))
            || match self.value(node) {
                Some(value) => value != super::descendant_text(self.dom, node),
                None => self.keeps_its_words(node),
            }
    }

    /// Whether what is in a node goes into no name.
    pub(super) fn keeps_its_words(&self, node: D::NodeId) -> bool {
        self.is_a_field(node, super::document_role(self.dom, node))
    }

    fn is_a_field(&self, node: D::NodeId, role: DocumentA11yRole) -> bool {
        matches!(
            role,
            DocumentA11yRole::TextField | DocumentA11yRole::SearchBox
        ) || matches!(self.tag(node), Some("input" | "textarea" | "select"))
    }

    /// What a field or a select box holds, in words.
    pub(super) fn value(&self, node: D::NodeId) -> Option<String> {
        self.embedded_value(node, false, &mut HashSet::from([node]))
    }

    pub(super) fn description(&self, node: D::NodeId) -> Option<String> {
        let references = self.references(node, DESCRIBEDBY);
        if !references.is_empty() {
            return Some(
                references
                    .into_iter()
                    .map(|target| {
                        self.compute(target, self.reference(target), &mut HashSet::new())
                            .unwrap_or_default()
                    })
                    .collect::<Vec<_>>()
                    .join(" "),
            )
            .map(|s| flat(&s));
        }
        if let Some(description) = attr(self.dom, node, "aria-description") {
            return Some(flat(description));
        }
        if let Some(passed_over) = self.passed_over(node) {
            return Some(passed_over);
        }
        let title = attr(self.dom, node, "title")?;
        let ask = Ask {
            suppress_title: true,
            ..Ask::default()
        };
        self.compute(node, ask, &mut HashSet::new())
            .map(|_| flat(title))
    }

    fn reference(&self, target: D::NodeId) -> Ask {
        Ask {
            referenced: true,
            include_hidden: self.hidden(target),
            ..Ask::default()
        }
    }

    pub(super) fn rendered(&self, node: D::NodeId) -> bool {
        self.rendered.is_none_or(|rendered| rendered(node))
    }

    pub(super) fn hidden(&self, node: D::NodeId) -> bool {
        self.is_taken_out(node) || self.is_unseen(node)
    }

    fn is_taken_out(&self, node: D::NodeId) -> bool {
        attr(self.dom, node, "hidden").is_some() || is_withheld(self.dom, node)
    }

    fn is_unseen(&self, node: D::NodeId) -> bool {
        self.dom.kind(node) == NodeKind::Element && !self.rendered(node)
    }

    /// Whether nothing in a node is there for anybody. What is only invisible can hold something
    /// that isn't.
    pub(super) fn is_away(&self, node: D::NodeId) -> bool {
        self.is_taken_out(node) || (self.is_unseen(node) && !self.is_laid_out(node))
    }

    /// Whether a node has a place on the page. An element without a box of its own has that of
    /// what is in it: one with `display: contents`, or a link that holds only blocks. An option
    /// has that of the drop-down it is in.
    pub(super) fn is_laid_out(&self, node: D::NodeId) -> bool {
        let has_box = |fragments: &LiveryLayout<_>| {
            fragments.get(node).is_some()
                || drop_down_around(self.dom, node)
                    .is_some_and(|select| fragments.get(select).is_some() && self.rendered(node))
        };
        self.fragments.is_none_or(has_box)
            || self
                .dom
                .flat_children(node)
                .any(|child| self.is_laid_out(child))
    }

    fn chosen_options(
        &self,
        node: D::NodeId,
        native: bool,
        combobox: bool,
        out: &mut Vec<D::NodeId>,
    ) -> bool {
        use DocumentA11yRole as Role;
        let mut has_options = false;
        for child in self.dom.flat_children(node) {
            if native {
                if let Some(selected) = native_selected(self.dom, child) {
                    has_options = true;
                    if selected {
                        out.push(child);
                    }
                } else if self.tag(child) == Some("optgroup") {
                    has_options |= self.chosen_options(child, true, false, out);
                }
            } else {
                match super::document_role(self.dom, child) {
                    Role::ListBoxOption => {
                        has_options = true;
                        if attr(self.dom, child, "aria-selected")
                            .is_some_and(|v| v.eq_ignore_ascii_case("true"))
                        {
                            out.push(child);
                        }
                    },
                    Role::ComboBox => {},
                    Role::ListBox if !combobox => {},
                    _ => has_options |= self.chosen_options(child, false, combobox, out),
                }
            }
        }
        has_options
    }

    fn embedded_value(
        &self,
        node: D::NodeId,
        include_hidden: bool,
        visited: &mut HashSet<D::NodeId>,
    ) -> Option<String> {
        use DocumentA11yRole as Role;
        let role = super::document_role(self.dom, node);
        match role {
            Role::TextField | Role::SearchBox | Role::ComboBox => {
                if let Some(value) = super::text_control_value(self.dom, node) {
                    return Some(value);
                }
                if role != Role::ComboBox {
                    return (self.tag(node) != Some("input"))
                        .then(|| super::descendant_text(self.dom, node));
                }
            },
            Role::Slider | Role::SpinButton => {
                return attr(self.dom, node, "aria-valuetext")
                    .or_else(|| attr(self.dom, node, "aria-valuenow"))
                    .map(str::to_owned)
                    .or_else(|| self.dom.form_control_state(node).map(|state| state.value))
                    .or_else(|| attr(self.dom, node, "value").map(str::to_owned))
                    .or_else(|| Some(String::new()));
            },
            Role::ListBox => {},
            _ => return None,
        }
        let native_select = self.tag(node) == Some("select");
        let mut options = Vec::new();
        let has_options =
            self.chosen_options(node, native_select, role == Role::ComboBox, &mut options);
        if !native_select && !has_options && role == Role::ComboBox {
            return Some(super::descendant_text(self.dom, node));
        }
        Some(
            options
                .into_iter()
                .map(|option| {
                    let ask = Ask {
                        include_hidden,
                        descendant: true,
                        ..Ask::default()
                    };
                    self.compute(option, ask, visited).unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join(" "),
        )
    }

    pub(super) fn compute(
        &self,
        node: D::NodeId,
        ask: Ask,
        visited: &mut HashSet<D::NodeId>,
    ) -> Option<String> {
        // Each node is asked once for a name, whoever names it.
        if !visited.insert(node) {
            return None;
        }
        if !ask.include_hidden && self.hidden(node) {
            if self.is_away(node) {
                return None;
            }
            let is_element = |child: &D::NodeId| self.dom.kind(*child) == NodeKind::Element;
            let children = self.dom.flat_children(node).filter(is_element);
            let contents = self.joined(children, ask, visited);
            return (!contents.is_empty()).then_some(contents);
        }
        self.compute_inner(node, ask, ask.referenced || ask.descendant, visited)
    }

    /// What some nodes say in the name of the one that holds them.
    fn joined(
        &self,
        nodes: impl Iterator<Item = D::NodeId>,
        ask: Ask,
        visited: &mut HashSet<D::NodeId>,
    ) -> String {
        let ask = Ask {
            suppress_title: false,
            descendant: true,
            ..ask
        };
        let mut joined = String::new();
        for node in nodes {
            let apart = if self.stands_apart(node) { " " } else { "" };
            joined += apart;
            joined += &self.compute(node, ask, visited).unwrap_or_default();
            joined += apart;
        }
        joined
    }

    fn compute_inner(
        &self,
        node: D::NodeId,
        ask: Ask,
        embedded: bool,
        visited: &mut HashSet<D::NodeId>,
    ) -> Option<String> {
        if self.dom.kind(node).is_text() {
            return self.dom.text(node).map(str::to_owned);
        }
        if let Some(given) = self.given(node, ask, embedded, visited) {
            return given;
        }
        if !ask.referenced
            && !ask.descendant
            && let Some(title) = self.own_title(node, ask, visited)
        {
            return title;
        }
        self.contents(node, ask, visited)
            .or_else(|| self.otherwise(node, ask, visited))
    }

    /// The name that a node gets without asking what is in it, where that settles the name.
    fn given(
        &self,
        node: D::NodeId,
        ask: Ask,
        embedded: bool,
        visited: &mut HashSet<D::NodeId>,
    ) -> Option<Option<String>> {
        if !ask.referenced {
            let references = self.references(node, LABELLEDBY);
            if !references.is_empty() {
                let mut names = Vec::new();
                for target in references {
                    let name = if target == node {
                        let ask = Ask {
                            suppress_title: ask.suppress_title,
                            ..self.reference(target)
                        };
                        self.compute_inner(target, ask, embedded, visited)
                    } else {
                        self.compute(target, self.reference(target), visited)
                    };
                    names.push(name.unwrap_or_default());
                }
                let name = names.join(" ");
                if !flat(&name).is_empty() {
                    return Some(Some(name));
                }
            }
        }
        if embedded && let Some(value) = self.embedded_value(node, ask.include_hidden, visited) {
            return Some(Some(value));
        }
        let own = |name| filled(self.dom, node, name);
        if let Some(label) = own("aria-label") {
            return Some(Some(label.to_owned()));
        }
        if let Some(labels) = self.native_labels(node, visited) {
            return Some(Some(labels));
        }
        if self.tag(node) == Some("img")
            && let Some(alt) = attr(self.dom, node, "alt")
        {
            return Some(Some(alt.to_owned()));
        }
        let label = match self.tag(node) {
            Some("option" | "optgroup") => own("label"),
            Some("area") => own("alt"),
            _ => None,
        };
        if let Some(label) = label {
            return Some(Some(label.to_owned()));
        }
        let title = || own("title").map(|title| (!ask.suppress_title).then(|| title.to_owned()));
        if let Some(kind) = self.button_input(node) {
            let native = if kind == "image" { own("alt") } else { None };
            return native
                .or_else(|| own("value"))
                .map(|text| Some(text.to_owned()))
                .or_else(title)
                .or_else(|| Some(Some(default_button_name(kind).to_owned())));
        }
        None
    }

    /// What a node is called when it is asked itself.
    fn own_title(
        &self,
        node: D::NodeId,
        ask: Ask,
        visited: &mut HashSet<D::NodeId>,
    ) -> Option<Option<String>> {
        if let Some(title) = self.title_in(node, visited) {
            return Some(Some(title));
        }
        let title = filled(self.dom, node, "title")?;
        (self.tag(node) == Some("abbr")).then(|| (!ask.suppress_title).then(|| title.to_owned()))
    }

    /// What the `label` elements of a control say.
    fn native_labels(&self, node: D::NodeId, visited: &mut HashSet<D::NodeId>) -> Option<String> {
        if !self.labelable(node) {
            return None;
        }
        let labels: Vec<_> = self
            .labels
            .iter()
            .filter(|(label, tree)| {
                if let Some(target) = attr(self.dom, *label, LABEL_FOR) {
                    self.element_by_id(*tree, target) == Some(node)
                } else {
                    self.first_control(*label) == Some(node)
                }
            })
            .map(|(label, _)| *label)
            .collect();
        let mut names = Vec::new();
        for label in &labels {
            let name = self.compute(*label, self.reference(*label), visited);
            names.push(name.unwrap_or_default());
        }
        (!names.is_empty()).then(|| names.join(" "))
    }

    /// The part that HTML names an element by, or the first heading of what isn't named by all it
    /// holds.
    fn title_in(&self, node: D::NodeId, visited: &mut HashSet<D::NodeId>) -> Option<String> {
        let says = |name: &String| !flat(name).is_empty();
        if let Some(part) = self.naming_part(node) {
            let ask = Ask {
                referenced: true,
                ..Ask::default()
            };
            let name = self.compute(part, ask, visited).filter(says);
            if name.is_some() {
                return name;
            }
        }
        if self.content_barred(node) != Some(true) {
            return None;
        }
        let heading = self.first_heading(node)?;
        self.compute(heading, Ask::default(), visited).filter(says)
    }

    /// What is in a node, where that is a name.
    pub(super) fn contents(
        &self,
        node: D::NodeId,
        ask: Ask,
        visited: &mut HashSet<D::NodeId>,
    ) -> Option<String> {
        let role = super::document_role(self.dom, node);
        if self.dom.kind(node) == NodeKind::Document || self.is_a_field(node, role) {
            return None;
        }
        let root = !ask.referenced && !ask.descendant;
        let whole = || matches!(self.tag(node), Some("html" | "body"));
        let named = content_allowed(role) || (!whole() && self.is_named_by_its_words(node, role));
        if root && !named {
            return None;
        }
        let (before, after) = self.generated.map(|f| f(node)).unwrap_or_default();
        let inside = self.joined(self.dom.flat_children(node), ask, visited);
        let contents = before + &inside + &after;
        let says = (ask.descendant && !contents.is_empty()) || !flat(&contents).is_empty();
        says.then_some(contents)
    }
}

#[cfg(test)]
#[path = "name_gate_tests.rs"]
mod gate_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use genet_scripted_dom::ScriptedDom;
    use layout_dom_api::LayoutDomMut;

    fn alternatives(html: &str) -> (Option<String>, Option<String>) {
        let mut dom = ScriptedDom::new();
        dom.set_inner_html(dom.document(), html);
        let names = Names::new(&dom);
        let node = names
            .element_by_id(dom.document(), "target")
            .expect("target");
        (names.name(node), names.description(node))
    }

    #[test]
    fn ordered_references_outrank_aria_label_and_skip_duplicates_and_missing_ids() {
        assert_eq!(alternatives("<span id=a>First</span><span id=b>Second</span><button id=target aria-labelledby='b missing a b' aria-label=Fallback>Contents</button>").0.as_deref(), Some("Second First"));
    }

    #[test]
    fn duplicate_ids_use_first_in_tree_order_and_preserve_nonbreaking_spaces() {
        assert_eq!(alternatives("<span id=label>A&nbsp;B</span><span id=label>Wrong</span><input id=target aria-labelledby=label>").0.as_deref(), Some("A\u{a0}B"));
    }

    #[test]
    fn a_reference_to_nothing_leaves_the_name_to_what_comes_after_it() {
        assert_eq!(alternatives("<span id=empty></span><button id=target aria-labelledby=empty aria-label=Fallback></button>").0.as_deref(), Some("Fallback"));
        assert_eq!(
            alternatives("<button id=target aria-labelledby=missing aria-label=Fallback></button>")
                .0
                .as_deref(),
            Some("Fallback")
        );
    }

    #[test]
    fn self_reference_and_reference_cycles_terminate_without_chaining() {
        assert_eq!(alternatives("<button id=target aria-labelledby='target other' aria-label=Save></button><span id=other aria-labelledby=target>document</span>").0.as_deref(), Some("Save document"));
        assert_eq!(alternatives("<button id=target aria-labelledby=other>One</button><span id=other aria-labelledby=target>Two</span>").0.as_deref(), Some("Two"));
    }

    #[test]
    fn labels_use_tree_order_and_exclude_the_named_control_value() {
        assert_eq!(alternatives("<label for=target>First <b>name</b></label><input id=target value=wrong><label for=target>Second</label>").0.as_deref(), Some("First name Second"));
        assert_eq!(
            alternatives("<label>Message<textarea id=target>Wrong value</textarea></label>")
                .0
                .as_deref(),
            Some("Message")
        );
    }

    #[test]
    fn embedded_text_controls_contribute_values_before_their_own_labels() {
        for control in [
            "<input value=3 aria-label='number of times'>",
            "<textarea aria-label='number of times'>3</textarea>",
            "<span role=textbox contenteditable aria-label='number of times'>3</span>",
            "<input role=combobox value=3 aria-label='number of times'>",
            "<span role=combobox aria-label='number of times'>3</span>",
        ] {
            assert_eq!(
                alternatives(&format!(
                    "<label><input id=target type=checkbox>Flash {control} times</label>"
                ))
                .0
                .as_deref(),
                Some("Flash 3 times"),
                "{control}"
            );
        }
    }

    #[test]
    fn embedded_ranges_use_value_text_then_value_now_then_native_value() {
        for (control, expected) in [
            (
                "<span role=slider aria-label=Count aria-valuetext=three aria-valuenow=3>wrong</span>",
                "Flash three times",
            ),
            (
                "<span role=spinbutton aria-label=Count aria-valuenow=0>wrong</span>",
                "Flash 0 times",
            ),
            (
                "<span role=slider aria-label=Count aria-valuetext='' aria-valuenow=3>wrong</span>",
                "Flash times",
            ),
            (
                "<input type=range min=1 max=5 value=3 aria-label=Count>",
                "Flash 3 times",
            ),
            (
                "<input type=number value=3 aria-label=Count>",
                "Flash 3 times",
            ),
        ] {
            assert_eq!(
                alternatives(&format!(
                    "<label><input id=target type=checkbox>Flash {control} times</label>"
                ))
                .0
                .as_deref(),
                Some(expected),
                "{control}"
            );
        }
    }

    #[test]
    fn embedded_choices_use_selected_option_names_in_tree_order() {
        for control in [
            "<select aria-label=Count><option>wrong</option><optgroup label=Group><option selected value=stored label=three>wrong</option></optgroup></select>",
            "<div role=listbox aria-label=Count><span role=option>wrong</span><span role=option aria-selected=true aria-label=three>wrong</span></div>",
            "<div role=combobox aria-label=Count><div role=listbox><span role=option aria-selected=true>three</span></div></div>",
        ] {
            assert_eq!(
                alternatives(&format!(
                    "<label><input id=target type=checkbox>Flash {control} times</label>"
                ))
                .0
                .as_deref(),
                Some("Flash three times"),
                "{control}"
            );
        }
        assert_eq!(alternatives("<label><input id=target type=checkbox>Choose <select multiple aria-label=Options><option selected>red</option><option>wrong</option><option selected>blue</option></select> now</label>").0.as_deref(), Some("Choose red blue now"));
    }

    #[test]
    fn embedded_values_follow_live_state_without_becoming_the_controls_own_names() {
        let mut dom = ScriptedDom::new();
        dom.set_inner_html(dom.document(), "<label><input id=target type=checkbox>Flash <input id=value value=old aria-label=Count> times</label><button id=other aria-labelledby=value></button>");
        let (target, value, other) = {
            let names = Names::new(&dom);
            (
                names.element_by_id(dom.document(), "target").unwrap(),
                names.element_by_id(dom.document(), "value").unwrap(),
                names.element_by_id(dom.document(), "other").unwrap(),
            )
        };
        dom.set_form_control_value(value, "7").unwrap();
        let names = Names::new(&dom);
        assert_eq!(names.name(target).as_deref(), Some("Flash 7 times"));
        assert_eq!(names.name(other).as_deref(), Some("7"));
        assert_eq!(names.name(value).as_deref(), Some("Count"));
        dom.set_form_control_value(value, "").unwrap();
        assert_eq!(
            Names::new(&dom).name(target).as_deref(),
            Some("Flash times")
        );
    }

    #[test]
    fn embedded_select_uses_current_selection_instead_of_authored_selectedness() {
        let mut dom = ScriptedDom::new();
        dom.set_inner_html(dom.document(), "<label><input id=target type=checkbox>Choose <select id=choice aria-label=Options><option selected value=old>red</option><option value=new>blue</option></select> now</label>");
        let names = Names::new(&dom);
        let target = names.element_by_id(dom.document(), "target").unwrap();
        let choice = names.element_by_id(dom.document(), "choice").unwrap();
        assert_eq!(names.name(target).as_deref(), Some("Choose red now"));
        dom.set_form_control_value(choice, "new").unwrap();
        assert_eq!(
            Names::new(&dom).name(target).as_deref(),
            Some("Choose blue now")
        );
    }

    #[test]
    fn embedded_self_reference_keeps_value_eligibility_but_root_does_not() {
        assert_eq!(alternatives("<button id=target>Flash <input id=n aria-labelledby=n aria-label=Count value=3> times</button>").0.as_deref(), Some("Flash 3 times"));
        assert_eq!(
            alternatives("<input id=target aria-labelledby=target aria-label=Count value=3>")
                .0
                .as_deref(),
            Some("Count")
        );
    }

    #[test]
    fn embedded_native_values_survive_ineffective_role_attributes() {
        for role in ["", "unknown"] {
            for control in [
                format!("<input type=range role='{role}' value=3 aria-label=Count>"),
                format!(
                    "<select role='{role}' aria-label=Count><option selected>3</option></select>"
                ),
            ] {
                assert_eq!(
                    alternatives(&format!(
                        "<label><input id=target type=checkbox>Flash {control} times</label>"
                    ))
                    .0
                    .as_deref(),
                    Some("Flash 3 times")
                );
            }
        }
        assert_eq!(alternatives("<label><input id=target type=checkbox>Flash <select role=button aria-label=Count><option selected>3</option></select> times</label>").0.as_deref(), Some("Flash Count times"));
    }

    #[test]
    fn embedded_combobox_without_a_choice_does_not_read_all_options() {
        let aria = alternatives("<label><input id=target type=checkbox>Flash <div role=combobox aria-label=Count><div role=listbox><span role=option>wrong</span></div></div> times</label>").0;
        let mut dom = ScriptedDom::new();
        dom.set_inner_html(dom.document(), "<label><input id=target type=checkbox>Flash <select id=choice role=combobox aria-label=Count><option value=old>wrong</option></select> times</label>");
        let names = Names::new(&dom);
        let target = names.element_by_id(dom.document(), "target").unwrap();
        let choice = names.element_by_id(dom.document(), "choice").unwrap();
        dom.set_form_control_value(choice, "missing").unwrap();
        let native = Names::new(&dom).name(target);
        assert_eq!(
            [aria, native],
            [
                Some("Flash times".to_owned()),
                Some("Flash times".to_owned())
            ]
        );
    }

    #[test]
    fn nested_whitespace_separates_content_words() {
        for (element, word) in [
            ("span role=button", "button"),
            ("div role=heading", "heading"),
            ("button", "button"),
            ("h3", "heading"),
            ("a href='#'", "link"),
        ] {
            let tag = element.split_ascii_whitespace().next().unwrap();
            for separator in [" ", "\t", "\r\n"] {
                let html = format!(
                    "<{element} id=target>{word}<span><span><span><span><span><span><span>\
                     {separator}</span></span></span></span></span></span></span>label</{tag}>"
                );
                assert_eq!(
                    alternatives(&html).0,
                    Some(format!("{word} label")),
                    "{element}, separator {separator:?}"
                );
            }
        }
    }

    #[test]
    fn nested_whitespace_separates_referenced_labels_and_descriptions() {
        assert_eq!(
            alternatives(
                "<label for=target>Save<span><span> </span></span>file</label><input id=target>"
            )
            .0
            .as_deref(),
            Some("Save file")
        );
        assert_eq!(
            alternatives("<span id=label hidden>Save<span><span> </span></span>file</span><button id=target aria-labelledby=label></button>")
                .0.as_deref(),
            Some("Save file")
        );
        assert_eq!(
            alternatives("<span id=help>Use<span><span> </span></span>carefully</span><input id=target aria-describedby=help>")
                .1.as_deref(),
            Some("Use carefully")
        );
    }

    #[test]
    fn content_spacing_preserves_empty_hidden_and_nonbreaking_separators() {
        for html in [
            "<button id=target>button<span></span>label</button>",
            "<button id=target>button<!-- no separator -->label</button>",
            "<button id=target>button<span hidden><span> </span></span>label</button>",
        ] {
            assert_eq!(alternatives(html).0.as_deref(), Some("buttonlabel"));
        }
        assert_eq!(
            alternatives(
                "<button id=target>button<span><span>&nbsp;&nbsp;</span></span>label</button>"
            )
            .0
            .as_deref(),
            Some("button\u{a0}\u{a0}label")
        );
        assert_eq!(
            alternatives("<button id=target title=Tooltip><span> </span></button>")
                .0
                .as_deref(),
            Some("Tooltip")
        );
        assert_eq!(
            alternatives(
                "<button id=target>button<span title=Wrong><span> </span></span>label</button>"
            )
            .0
            .as_deref(),
            Some("button label")
        );
    }

    #[test]
    fn explicit_for_prevents_accidental_wrapping_association() {
        assert_eq!(
            alternatives("<label for=elsewhere>Wrong<input id=target></label><input id=elsewhere>")
                .0,
            None
        );
        assert_eq!(
            alternatives("<label>First<input id=first><input id=target></label>").0,
            None
        );
    }

    #[test]
    fn image_alternatives_preserve_empty_alt_and_nested_button_text() {
        assert_eq!(
            alternatives("<img id=target alt='' title=Wrong>")
                .0
                .as_deref(),
            Some("")
        );
        assert_eq!(
            alternatives("<button id=target><img alt=Save> <span>document</span></button>")
                .0
                .as_deref(),
            Some("Save document")
        );
    }

    #[test]
    fn descriptions_obey_precedence_and_do_not_duplicate_title_names() {
        assert_eq!(alternatives("<span id=help>Use <b>carefully</b></span><input id=target aria-describedby=help aria-description=Wrong title=Tooltip>").1.as_deref(), Some("Use carefully"));
        assert_eq!(alternatives("<span id=help></span><input id=target aria-describedby=help aria-description=Wrong>").1.as_deref(), Some(""));
        assert_eq!(
            alternatives("<input id=target aria-description='' title=Tooltip>")
                .1
                .as_deref(),
            Some("")
        );
        assert_eq!(
            alternatives("<input id=target title=Tooltip>"),
            (Some("Tooltip".into()), None)
        );
        assert_eq!(
            alternatives("<input id=target aria-label=Name title=Tooltip>"),
            (Some("Name".into()), Some("Tooltip".into()))
        );
    }

    #[test]
    fn hidden_content_is_excluded_unless_directly_referenced() {
        assert_eq!(alternatives("<span id=visible>Label<span hidden>Wrong</span></span><button id=target aria-labelledby=visible></button>").0.as_deref(), Some("Label"));
        assert_eq!(
            alternatives("<button id=target>Visible<span hidden>Wrong</span></button>")
                .0
                .as_deref(),
            Some("Visible")
        );
        assert_eq!(alternatives("<span id=hidden hidden>Hidden label</span><button id=target aria-labelledby=hidden></button>").0.as_deref(), Some("Hidden label"));
    }

    #[test]
    fn button_inputs_are_named_by_value_alt_title_then_a_default() {
        let name = |html: &str| alternatives(html).0;
        assert_eq!(
            name("<button id=target>Save</button>").as_deref(),
            Some("Save")
        );
        for kind in ["button", "submit", "reset"] {
            let got = name(&format!(
                "<input id=target type={kind} value='{kind} label'>"
            ));
            assert_eq!(got, Some(format!("{kind} label")));
        }
        assert_eq!(
            name("<input id=target type=IMAGE alt='image label' value=Wrong>").as_deref(),
            Some("image label")
        );
        assert_eq!(
            name("<input id=target type=image alt='' value=Value title=Tip>").as_deref(),
            Some("Value")
        );
        assert_eq!(
            name("<input id=target type=image title=Tip>").as_deref(),
            Some("Tip")
        );
        assert_eq!(
            name("<input id=target type=image>").as_deref(),
            Some("Submit Query")
        );
        assert_eq!(
            name("<input id=target type=submit>").as_deref(),
            Some("Submit")
        );
        assert_eq!(
            name("<input id=target type=reset value=''>").as_deref(),
            Some("Reset")
        );
        assert_eq!(
            name("<input id=target type=reset title=Tip>").as_deref(),
            Some("Tip")
        );
        assert_eq!(name("<input id=target type=button>").as_deref(), Some(""));
    }

    #[test]
    fn button_input_names_yield_to_aria_and_labels_and_title_stays_a_description() {
        let both = |html| alternatives(html);
        assert_eq!(
            both("<input id=target type=submit value=V aria-label=Aria>")
                .0
                .as_deref(),
            Some("Aria")
        );
        assert_eq!(both("<span id=l>Ref</span><input id=target type=submit value=V aria-labelledby=l aria-label=Aria>").0.as_deref(), Some("Ref"));
        assert_eq!(
            both("<label for=target>Label</label><input id=target type=submit value=V>")
                .0
                .as_deref(),
            Some("Label")
        );
        let (name, description) = both("<input id=target type=submit value=V title=Tip>");
        assert_eq!(
            (name.as_deref(), description.as_deref()),
            (Some("V"), Some("Tip"))
        );
        assert_eq!(both("<input id=target type=reset title=Tip>").1, None);
    }

    #[test]
    fn roles_that_forbid_content_take_no_name_from_it() {
        let name = |html: &str| alternatives(html).0;
        assert_eq!(
            name("<button id=target>Save <b>it</b></button>").as_deref(),
            Some("Save it")
        );
        assert_eq!(
            name("<button id=target>Go <div role=group>there</div></button>").as_deref(),
            Some("Go there")
        );
        assert_eq!(
            name("<div role=group id=target>Text</div>").as_deref(),
            None
        );
        assert_eq!(name("<div role=group><div role=group><h3>No</h3></div><h2>Nor</h2>Content</div><div role=group id=target><div role=group>Not this</div></div>").as_deref(), None);
        assert_eq!(
            name("<div role=group id=target title=Tip>Text</div>").as_deref(),
            Some("Tip")
        );
        assert_eq!(
            name("<div role=group id=target aria-label=Own>Text</div>").as_deref(),
            Some("Own")
        );
        assert_eq!(
            name(
                "<h2 id=h>first</h2><div role=group id=target aria-labeledby=h><p>inside</p></div>"
            )
            .as_deref(),
            None
        );
        assert_eq!(name("<div role=group id=g>Referred text</div><button id=target aria-labelledby=g></button>").as_deref(), Some("Referred text"));
        assert_eq!(name("<p id=target>Para</p>").as_deref(), Some("Para"));
        assert_eq!(name("<div id=target>Plain</div>").as_deref(), Some("Plain"));
        assert_eq!(
            name("<div role=alert id=target>Warn</div>").as_deref(),
            Some("Warn")
        );
    }

    #[test]
    fn dialogs_and_articles_are_named_by_their_first_heading_depth_first() {
        let name = |html: &str| alternatives(html).0;
        for role in ["dialog", "alertdialog", "article"] {
            let html =
                format!("<div role={role} id=target><h2>{role} heading</h2><p>More</p></div>");
            assert_eq!(name(&html), Some(format!("{role} heading")), "{role}");
        }
        assert_eq!(name("<div role=article id=target><div role=group><h3>deep first</h3></div><h2>later</h2></div>").as_deref(), Some("deep first"));
        assert_eq!(
            name("<div role=dialog id=target><h2 hidden>No</h2><div role=heading>Yes</div></div>")
                .as_deref(),
            Some("Yes")
        );
        assert_eq!(
            name("<article id=target><h2>Native article</h2><p>text</p></article>").as_deref(),
            Some("Native article")
        );
        assert_eq!(
            name("<dialog open id=target><h2>Native dialog</h2><p>text</p></dialog>").as_deref(),
            Some("Native dialog")
        );
        assert_eq!(
            name("<div role=dialog id=target aria-label=Own><h2>H</h2></div>").as_deref(),
            Some("Own")
        );
        assert_eq!(
            name("<div role=dialog id=target title=Tip><p>no heading</p></div>").as_deref(),
            Some("Tip")
        );
        assert_eq!(
            name("<div role=dialog id=target><p>no heading</p></div>").as_deref(),
            None
        );
        assert_eq!(
            name("<div role=group id=target><h2>H</h2></div>").as_deref(),
            None
        );
        assert_eq!(
            alternatives("<div role=dialog id=target title=Tip><h2>H</h2></div>"),
            (Some("H".into()), Some("Tip".into()))
        );
    }

    #[test]
    fn tables_take_their_caption_never_their_cells_and_abbr_prefers_its_title() {
        let name = |html: &str| alternatives(html).0;
        assert_eq!(name("<table id=target><caption>Caption label</caption><tr><th>a</th><td>1</td></tr></table>").as_deref(), Some("Caption label"));
        assert_eq!(
            name("<table id=target><tr><th>a</th><td>1</td></tr></table>").as_deref(),
            None
        );
        assert_eq!(
            name("<table id=target title=Tip><caption></caption><tr><td>1</td></tr></table>")
                .as_deref(),
            Some("Tip")
        );
        assert_eq!(
            name(
                "<table id=target aria-label=Own><caption>Cap</caption><tr><td>1</td></tr></table>"
            )
            .as_deref(),
            Some("Own")
        );
        assert_eq!(
            name("<div role=table id=target><div role=row><div role=cell>cell</div></div></div>")
                .as_deref(),
            None
        );
        assert_eq!(
            name("<table><tr><td id=target>cell</td></tr></table>").as_deref(),
            Some("cell")
        );
        assert_eq!(
            name("<abbr id=target title='Web Platform Tests'>WPT</abbr>").as_deref(),
            Some("Web Platform Tests")
        );
        assert_eq!(name("<abbr id=target>WPT</abbr>").as_deref(), Some("WPT"));
        assert_eq!(
            name("<abbr id=target title='' >WPT</abbr>").as_deref(),
            Some("WPT")
        );
        assert_eq!(
            name("<abbr id=target aria-label=Own title=Tip>WPT</abbr>").as_deref(),
            Some("Own")
        );
        assert_eq!(
            name("<button id=target><abbr title='Long form'>WPT</abbr> run</button>").as_deref(),
            Some("WPT run")
        );
        assert_eq!(alternatives("<abbr id=target title=Tip>WPT</abbr>").1, None);
        assert_eq!(
            name("<span id=target title=Tip>Text</span>").as_deref(),
            Some("Text")
        );
    }

    #[test]
    #[should_panic(expected = "assertion `left == right` failed")]
    fn deliberately_wrong_group_expectation_fails() {
        assert_eq!(
            alternatives("<div role=group id=target>Text</div>")
                .0
                .as_deref(),
            Some("Text")
        );
    }

    #[test]
    #[should_panic(expected = "assertion `left == right` failed")]
    fn deliberately_wrong_button_input_expectation_fails() {
        assert_eq!(
            alternatives("<input id=target type=submit value=Real>")
                .0
                .as_deref(),
            Some("Wrong")
        );
    }

    #[test]
    fn name_rules_read_the_first_recognised_role_token() {
        let name = |html: &str| alternatives(html).0;
        assert_eq!(
            name("<div id=target role='foo BUTTON'>Save</div>").as_deref(),
            Some("Save")
        );
        assert_eq!(name("<div id=target role='grid button'>Save</div>"), None);
        let dialog = |role| {
            name(&format!(
                "<div id=target role='{role}'><h2>Title</h2><p>Body</p></div>"
            ))
        };
        assert_eq!(dialog("alertdialog dialog").as_deref(), Some("Title"));
        assert_eq!(dialog("x alertdialog").as_deref(), Some("Title"));
    }
}
