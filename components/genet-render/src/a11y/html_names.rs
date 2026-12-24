//! What HTML names its elements by, after the HTML Accessibility API Mappings.
use std::collections::{HashMap, HashSet};

use document_session_api::{
    DocumentA11yCount as Count, DocumentA11yNodeId as Id, DocumentA11ySet as Set,
};
use layout_dom_api::{LayoutDom, flat_parent};

use super::attributes::{attr, filled, flat};
use super::controls::input_kind;
use super::name::{Ask, LABEL_FOR, Names};
use super::neutral_node_id;
use super::words::lies_in_a_line;

/// The elements that HTML sets apart from the words around them, for where nothing is laid out.
const APART: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "button",
    "caption",
    "dd",
    "details",
    "dialog",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hgroup",
    "hr",
    "input",
    "legend",
    "li",
    "main",
    "menu",
    "meter",
    "nav",
    "ol",
    "optgroup",
    "option",
    "p",
    "pre",
    "progress",
    "search",
    "section",
    "select",
    "summary",
    "table",
    "td",
    "textarea",
    "th",
    "tr",
    "ul",
];

/// Elements that show something without words.
const SHOWN: &[&str] = &[
    "audio", "button", "canvas", "embed", "hr", "iframe", "img", "input", "meter", "object",
    "progress", "select", "svg", "textarea", "video",
];

impl<D: LayoutDom> Names<'_, D> {
    /// Whether a node in a name is set apart from what stands beside it.
    pub(super) fn stands_apart(&self, node: D::NodeId) -> bool {
        let Some(tag) = self.tag(node) else {
            return false;
        };
        let in_a_line = self
            .fragments
            .and_then(|fragments| lies_in_a_line(fragments, node));
        match (tag, in_a_line) {
            ("br", _) => true,
            ("img", _) => false,
            (_, Some(in_a_line)) => !in_a_line,
            // What is in it is set apart or not.
            (_, None) if self.fragments.is_some() && self.is_laid_out(node) => false,
            (tag, None) => APART.contains(&tag),
        }
    }

    /// Whether an element is an image that says there is nothing to know about it.
    pub(super) fn is_decoration(&self, node: D::NodeId) -> bool {
        self.tag(node) == Some("img")
            && attr(self.dom, node, "alt").is_some_and(|alt| flat(alt).is_empty())
            && self.said(node).is_none_or(|(name, _)| name.is_empty())
    }

    /// The part of an element that HTML names it by.
    pub(super) fn naming_part(&self, node: D::NodeId) -> Option<D::NodeId> {
        let part = match self.tag(node)? {
            "table" => "caption",
            "fieldset" => "legend",
            _ => return None,
        };
        self.child(node, part)
    }

    fn child(&self, node: D::NodeId, name: &str) -> Option<D::NodeId> {
        let mut children = self.dom.dom_children(node);
        children.find(|child| self.tag(*child) == Some(name))
    }

    /// What an element is called when neither its author nor its contents say so.
    pub(super) fn otherwise(
        &self,
        node: D::NodeId,
        ask: Ask,
        visited: &mut HashSet<D::NodeId>,
    ) -> Option<String> {
        if let Some(title) = filled(self.dom, node, "title") {
            return (!ask.suppress_title).then(|| title.to_owned());
        }
        let writes = self.tag(node) == Some("textarea")
            || matches!(
                input_kind(self.dom, node),
                Some("email" | "number" | "password" | "search" | "tel" | "text" | "url")
            );
        let hint = || {
            filled(self.dom, node, "placeholder")
                .or_else(|| filled(self.dom, node, "aria-placeholder"))
        };
        if writes {
            return hint().map(str::to_owned);
        }
        let caption = self.figure_caption(node)?;
        let ask = Ask {
            referenced: true,
            ..Ask::default()
        };
        self.compute(caption, ask, visited)
    }

    /// The caption of the figure that holds an image and nothing else.
    fn figure_caption(&self, image: D::NodeId) -> Option<D::NodeId> {
        if self.tag(image) != Some("img") || attr(self.dom, image, "alt").is_some() {
            return None;
        }
        let mut around = std::iter::successors(Some(image), |node| flat_parent(self.dom, *node));
        let figure = around.find(|node| self.tag(*node) == Some("figure"))?;
        let caption = self.child(figure, "figcaption")?;
        self.holds_only(figure, &[image, caption])
            .then_some(caption)
    }

    fn holds_only(&self, node: D::NodeId, these: &[D::NodeId]) -> bool {
        self.dom.flat_children(node).all(|child| {
            if these.contains(&child) {
                return true;
            }
            if self.dom.kind(child).is_text() {
                return self
                    .dom
                    .text(child)
                    .is_none_or(|text| flat(text).is_empty());
            }
            self.tag(child).is_none_or(|tag| !SHOWN.contains(&tag)) && self.holds_only(child, these)
        })
    }

    /// What HTML would name an element by if its author hadn't called it something else.
    pub(super) fn passed_over(&self, node: D::NodeId) -> Option<String> {
        let ask = Ask {
            referenced: true,
            ..Ask::default()
        };
        let text = match self.tag(node)? {
            "table" => self.compute(self.naming_part(node)?, ask, &mut HashSet::new())?,
            "summary" => self.contents(node, ask, &mut HashSet::from([node]))?,
            "input" => {
                input_kind(self.dom, node)
                    .filter(|kind| matches!(*kind, "button" | "reset" | "submit"))?;
                filled(self.dom, node, "value")?.to_owned()
            },
            _ => return None,
        };
        let text = flat(&text);
        let used = self.said(node).is_some_and(|(name, _)| name == text);
        (!text.is_empty() && !used).then_some(text)
    }

    /// The nodes that can say something else when this one does, or when anything in it does.
    pub(super) fn dependents(&self, node: D::NodeId) -> Vec<D::NodeId> {
        let children = |name| {
            let children = self.dom.dom_children(node);
            children
                .filter(|child| self.tag(*child) == Some(name))
                .collect()
        };
        match self.tag(node) {
            Some("details") => children("summary"),
            Some("fieldset") => children("legend"),
            Some("figure") => self.inside(node, |node| self.tag(node) == Some("img")),
            Some("input") => self.radio_group(node),
            Some("label") => {
                let mut controls = self.inside(node, |node| self.labelable(node));
                controls.extend(self.references(node, LABEL_FOR));
                controls
            },
            _ => Vec::new(),
        }
    }

    /// The nodes in a node that are wanted.
    pub(super) fn inside(
        &self,
        node: D::NodeId,
        wanted: impl Fn(D::NodeId) -> bool,
    ) -> Vec<D::NodeId> {
        let mut found = Vec::new();
        let mut pending: Vec<_> = self.dom.dom_children(node).collect();
        while let Some(node) = pending.pop() {
            if wanted(node) {
                found.push(node);
            }
            pending.extend(self.dom.dom_children(node));
        }
        found
    }

    /// The radio buttons that a page makes a group of by calling them the same.
    fn radio_group(&self, radio: D::NodeId) -> Vec<D::NodeId> {
        let Some(own) = self
            .group_of(radio)
            .filter(|_| self.radios.contains(&radio))
        else {
            return Vec::new();
        };
        let members = self.radios.iter().copied();
        members
            .filter(|radio| self.group_of(*radio) == Some(own))
            .collect()
    }

    /// What the radio buttons of a group have in common.
    fn group_of(&self, radio: D::NodeId) -> Option<(D::NodeId, Option<D::NodeId>, &str)> {
        let name = attr(self.dom, radio, "name").filter(|name| !name.is_empty())?;
        let form = self.dom.form_control_form_owner(radio);
        Some((self.tree(radio), form, name))
    }

    /// Where each radio button stands in its group, or what the author says of it if they say so of
    /// one of them. `authored` knows that of the published ones.
    pub(super) fn radio_places(&self, authored: impl Fn(Id) -> Option<Set>) -> Vec<(Id, Set)> {
        let mut groups: HashMap<_, Vec<_>> = HashMap::new();
        for radio in &self.radios {
            let id = neutral_node_id(self.dom, *radio);
            if let Some((group, set)) = self.group_of(*radio).zip(authored(id)) {
                groups.entry(group).or_default().push((id, set));
            }
        }
        let mut places = Vec::new();
        for group in groups.into_values() {
            let said = |(_, set): &(Id, Set)| set.position.is_some() || set.size.is_some();
            if group.iter().any(said) {
                places.extend(group);
                continue;
            }
            let size = Count::Known(u32::try_from(group.len()).unwrap_or(u32::MAX));
            places.extend(group.into_iter().zip(1..).map(|((id, set), position)| {
                let set = Set {
                    position: Some(position),
                    size: Some(size),
                    ..set
                };
                (id, set)
            }));
        }
        places
    }
}
