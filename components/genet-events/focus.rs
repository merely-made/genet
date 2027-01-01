use genet_scripted_dom::{LayerKind, NodeId, ScriptedDom};
use layout_dom_api::{LayoutDom, LocalName, Namespace, NodeKind};
use std::collections::{HashMap, HashSet};

pub struct FocusScope<'a> {
    dom: &'a ScriptedDom,
    root: NodeId,
    focused: Option<NodeId>,
}

#[derive(Default)]
struct Triggered {
    by: HashMap<NodeId, Vec<NodeId>>,
    popovers: HashSet<NodeId>,
}

/// Whether the focus shows, as `:focus-visible` asks. It always does where a person types.
/// Elsewhere it does unless a press put it there and no key was pressed since.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FocusCue {
    pressed: bool,
    shows: bool,
}

impl FocusCue {
    /// A press is about to move the focus, to something that can have it or away from everything.
    pub fn press(&mut self, on_focusable: bool) {
        self.pressed = on_focusable;
    }

    /// A key was pressed that is no shortcut, or something else that is no press moves the focus.
    pub fn key(&mut self) {
        *self = Self {
            pressed: false,
            shows: true,
        };
    }

    /// Another element has the focus now. `asked` is what a script wants of it.
    pub fn moved(&mut self, takes_text: bool, asked: Option<bool>) {
        self.shows = asked.unwrap_or(takes_text || !self.pressed);
    }

    pub fn shows(self) -> bool {
        self.shows
    }
}

impl<'a> FocusScope<'a> {
    pub fn new(dom: &'a ScriptedDom, root: NodeId) -> Self {
        Self {
            dom,
            root,
            focused: None,
        }
    }
    #[must_use]
    pub fn having(mut self, focused: Option<NodeId>) -> Self {
        self.focused = focused;
        self
    }
    fn tag(&self, id: NodeId) -> &str {
        self.dom
            .element_name(id)
            .map(|name| name.local.as_str())
            .unwrap_or("")
    }
    fn attr(&self, id: NodeId, name: &str) -> Option<&str> {
        self.dom
            .attribute(id, &Namespace::default(), &LocalName::from(name))
    }
    fn explicit(&self, id: NodeId) -> Option<i32> {
        let s = self
            .attr(id, "tabindex")?
            .trim_start_matches(|c: char| c.is_ascii_whitespace());
        let digits = s.strip_prefix(['-', '+']).unwrap_or(s);
        let n = digits.bytes().take_while(u8::is_ascii_digit).count();
        if n == 0 {
            return None;
        }
        Some(s[..s.len() - digits.len() + n].parse().unwrap_or(0))
    }
    fn editable(&self, node: NodeId) -> bool {
        self.attr(node, "contenteditable").is_some_and(|v| {
            v.is_empty()
                || v.eq_ignore_ascii_case("true")
                || v.eq_ignore_ascii_case("plaintext-only")
        })
    }
    fn first_summary(&self, details: NodeId) -> Option<NodeId> {
        self.dom
            .dom_children(details)
            .find(|&child| self.tag(child) == "summary")
    }
    fn intrinsic(&self, id: NodeId) -> bool {
        self.editable(id)
            || match self.tag(id) {
                "input" => !self
                    .attr(id, "type")
                    .is_some_and(|s| s.eq_ignore_ascii_case("hidden")),
                "button" | "textarea" | "select" | "iframe" | "object" | "embed" | "dialog" => true,
                "a" | "area" => self.attr(id, "href").is_some(),
                "audio" | "video" => self.attr(id, "controls").is_some(),
                "summary" => self
                    .dom
                    .parent(id)
                    .is_some_and(|p| self.tag(p) == "details" && self.first_summary(p) == Some(id)),
                _ => false,
            }
    }
    /// Whether a person types into `id`.
    pub fn takes_text(&self, id: NodeId) -> bool {
        const OTHERS: [&str; 10] = [
            "button", "checkbox", "color", "file", "hidden", "image", "radio", "range", "reset",
            "submit",
        ];
        self.editable(id)
            || match self.tag(id) {
                "textarea" => true,
                "input" => !self.attr(id, "type").is_some_and(|kind| {
                    OTHERS.iter().any(|other| kind.eq_ignore_ascii_case(other))
                }),
                _ => false,
            }
    }
    pub fn tab_index(&self, id: NodeId) -> i32 {
        self.explicit(id).unwrap_or_else(|| match self.tag(id) {
            "a" | "area" | "button" | "frame" | "iframe" | "input" | "object" | "select"
            | "textarea" => 0,
            "summary" if self.intrinsic(id) => 0,
            _ => -1,
        })
    }
    fn parent(&self, id: NodeId) -> Option<NodeId> {
        layout_dom_api::flat_parent(self.dom, id)
    }
    fn is_closed(&self, id: NodeId) -> bool {
        let is_dialog = self.tag(id) == "dialog";
        (is_dialog || self.attr(id, "popover").is_some())
            && !(is_dialog && self.attr(id, "open").is_some())
            && self.dom.layer_kind(id) != Some(LayerKind::Popover)
    }
    fn hidden(&self, id: NodeId) -> bool {
        self.attr(id, "hidden").is_some()
            || self.is_closed(id)
            || self.attr(id, "style").is_some_and(|style| {
                style.split(';').any(|part| {
                    let Some((prop, value)) = part.split_once(':') else {
                        return false;
                    };
                    let v = value.split('!').next().unwrap_or("").trim();
                    (prop.trim().eq_ignore_ascii_case("display") && v.eq_ignore_ascii_case("none"))
                        || (prop.trim().eq_ignore_ascii_case("visibility")
                            && (v.eq_ignore_ascii_case("hidden")
                                || v.eq_ignore_ascii_case("collapse")))
                        || (prop.trim().eq_ignore_ascii_case("content-visibility")
                            && v.eq_ignore_ascii_case("hidden"))
                })
            })
    }
    pub fn available(&self, mut id: NodeId) -> bool {
        if !self.dom.is_live(id)
            || self.dom.kind(id) != NodeKind::Element
            || self.dom.form_control_is_disabled(id) == Some(true)
            || self.tag(id) == "input"
                && self
                    .attr(id, "type")
                    .is_some_and(|s| s.eq_ignore_ascii_case("hidden"))
        {
            return false;
        }
        let blocking = self.dom.blocking_dialog(self.root);
        let (mut is_usable, mut escapes) = (blocking.is_none(), false);
        loop {
            if self.dom.kind(id) == NodeKind::Element
                && (self.hidden(id) || !escapes && self.attr(id, "inert").is_some())
            {
                return false;
            }
            if blocking == Some(id) {
                (is_usable, escapes) = (true, true);
            }
            if id == self.root {
                return is_usable;
            }
            let Some(p) = self.parent(id) else {
                return false;
            };
            if self.dom.parent(id) == Some(p) && self.dom.shadow_root_of(p).is_some() {
                return false;
            }
            if self.tag(p) == "details"
                && self.attr(p, "open").is_none()
                && self.first_summary(p) != Some(id)
            {
                return false;
            }
            id = p;
        }
    }
    pub fn focusable(&self, id: NodeId) -> bool {
        self.available(id) && (self.intrinsic(id) || self.explicit(id).is_some())
    }
    fn delegates(&self, id: NodeId) -> bool {
        self.dom
            .shadow_root_of(id)
            .and_then(|root| self.dom.shadow_init(root))
            .is_some_and(|init| init.delegates_focus)
    }
    pub fn resolve(&self, id: NodeId) -> Option<NodeId> {
        self.dom.is_live(id).then(|| self.meant(id)).flatten().and_then(|id| self.focus_area(id))
    }
    fn meant(&self, id: NodeId) -> Option<NodeId> {
        if self.tag(id) == "label" && !self.focusable(id) {
            return self.dom.label_control(id);
        }
        Some(id)
    }
    pub fn held(&self, id: NodeId) -> Option<NodeId> {
        self.delegates(id).then(|| self.focus_inside(id)).flatten()
    }
    pub fn held_in_shadow(&self, host: NodeId) -> Option<NodeId> {
        if !self.delegates(host) {
            return None;
        }
        self.focus_inside(self.dom.shadow_root_of(host)?)
    }
    fn focus_inside(&self, ancestor: NodeId) -> Option<NodeId> {
        let focused = self.focused.filter(|&id| self.dom.is_live(id))?;
        let mut at = focused;
        while at != ancestor {
            at = self.dom.parent(at).or_else(|| self.dom.shadow_host_of(at))?;
        }
        Some(focused)
    }
    /// What a press on `id` gives the focus to. The control of a label gets it with the click.
    pub fn pointer(&self, mut id: NodeId) -> Option<NodeId> {
        loop {
            if self.dom.is_live(id) {
                if let Some(found) = self.held(id).or_else(|| self.focus_area(id)) {
                    return Some(found);
                }
            }
            if id == self.root {
                return None;
            }
            id = self.parent(id)?;
        }
    }
    fn descendants(&self, root: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let mut stack: Vec<_> = self.dom.flat_children(root).collect();
        stack.reverse();
        std::iter::from_fn(move || {
            let node = stack.pop()?;
            let end = stack.len();
            stack.extend(self.dom.flat_children(node));
            stack[end..].reverse();
            Some(node)
        })
    }
    pub fn opened(&self, subject: NodeId, asked_only: bool) -> Option<NodeId> {
        let is_wanted = self.attr(subject, "autofocus").is_some();
        let delegates = self.delegates(subject);
        if is_wanted && !delegates {
            return self.focusable(subject).then_some(subject);
        }
        let asked_only = asked_only && !is_wanted;
        let is_dialog = self.tag(subject) == "dialog";
        let place = match self.dom.shadow_root_of(subject) {
            Some(root) if delegates && !asked_only => root,
            Some(_) if !asked_only => return None,
            _ => subject,
        };
        let mut stack: Vec<_> = self.dom.dom_children(place).collect();
        stack.reverse();
        let mut first = None;
        while let Some(node) = stack.pop() {
            let end = stack.len();
            stack.extend(self.dom.dom_children(node));
            stack[end..].reverse();
            if self.dom.kind(node) != NodeKind::Element {
                continue;
            }
            let is_asked = self.attr(node, "autofocus").is_some();
            if !is_asked && (asked_only || first.is_some()) {
                continue;
            }
            let Some(found) = self.focus_area(node) else {
                continue;
            };
            if is_asked {
                return Some(found);
            }
            if !is_dialog || found != node || self.tab_index(node) >= 0 {
                first = Some(found);
            }
        }
        first
    }
    fn focus_area(&self, node: NodeId) -> Option<NodeId> {
        if self.delegates(node) {
            return match self.focus_inside(node) {
                Some(_) => None,
                None => self.opened(node, false),
            };
        }
        self.focusable(node).then_some(node)
    }
    pub fn autofocus(&self) -> Option<NodeId> {
        self.dom
            .autofocus_candidates()
            .iter()
            .copied()
            .find_map(|id| {
                if !self.dom.is_live(id) || self.attr(id, "autofocus").is_none() {
                    return None;
                }
                let mut ancestor = id;
                while ancestor != self.root {
                    ancestor = self
                        .dom
                        .parent(ancestor)
                        .or_else(|| self.dom.shadow_host_of(ancestor))?;
                    if self.tag(ancestor) == "dialog" || self.attr(ancestor, "popover").is_some() {
                        return None;
                    }
                }
                self.resolve(id)
            })
    }
    fn trigger(&self, popover: NodeId) -> Option<NodeId> {
        let trigger = self.dom.layer_trigger(popover)?;
        let (mut at, mut seen) = (trigger, HashSet::from([popover]));
        while at != self.root {
            at = match self.dom.layer_trigger(at) {
                _ if at == popover => return None,
                Some(_) if !seen.insert(at) => return None,
                Some(next) => next,
                None => self.parent(at)?,
            };
        }
        Some(trigger)
    }
    fn triggered(&self) -> Triggered {
        let mut found = Triggered::default();
        for (popover, _) in self.dom.layers() {
            if let Some(trigger) = self.trigger(popover) {
                found.by.entry(trigger).or_default().push(popover);
                found.popovers.insert(popover);
            }
        }
        found
    }
    fn holds_a_tree(&self, node: NodeId) -> bool {
        self.dom.shadow_root_of(node).is_some() || self.tag(node) == "slot"
    }
    fn takes_tab(&self, node: NodeId) -> bool {
        let is_plain_dialog = self.tag(node) == "dialog" && !self.editable(node);
        let given = if is_plain_dialog { -1 } else { 0 };
        self.explicit(node).unwrap_or(given) >= 0 && self.focusable(node)
    }
    fn scope(&self, root: NodeId, triggered: &Triggered, stack: &mut Vec<(i32, NodeId, bool)>) {
        let mut items = Vec::new();
        let mut pending = triggered.by.get(&root).cloned().unwrap_or_default();
        let opened = pending.len();
        if root == self.root || self.holds_a_tree(root) {
            pending.extend(self.dom.flat_children(root));
        }
        let placed: HashSet<_> = pending[..opened].iter().copied().collect();
        pending.reverse();
        while let Some(node) = pending.pop() {
            if self.dom.kind(node) != NodeKind::Element
                || triggered.popovers.contains(&node) && !placed.contains(&node)
            {
                continue;
            }
            let (holds, opens) = (self.holds_a_tree(node), triggered.by.contains_key(&node));
            if !holds {
                let end = pending.len();
                pending.extend(self.dom.flat_children(node));
                pending[end..].reverse();
            }
            let tab = self.explicit(node).unwrap_or(0);
            if opens || tab >= 0 && holds || self.takes_tab(node) {
                items.push((tab.max(0), node, holds || opens));
            }
        }
        items.sort_by_key(|&(i, ..)| (i == 0, i));
        stack.extend(items.into_iter().rev());
    }
    fn as_placed(&self, triggered: &Triggered) -> Vec<NodeId> {
        let mut order = Vec::new();
        let mut stack = vec![(self.root, true)];
        while let Some((node, is_placed)) = stack.pop() {
            if !is_placed && triggered.popovers.contains(&node) {
                continue;
            }
            order.push(node);
            let end = stack.len();
            let opened = triggered.by.get(&node).into_iter().flatten();
            stack.extend(opened.map(|&popover| (popover, true)));
            stack.extend(self.dom.flat_children(node).map(|child| (child, false)));
            stack[end..].reverse();
        }
        order
    }

    fn radio(&self, id: NodeId) -> Option<(NodeId, Option<NodeId>, &str)> {
        if self.tag(id) != "input" || !self.attr(id, "type")?.eq_ignore_ascii_case("radio") {
            return None;
        }
        let name = self.attr(id, "name").filter(|s| !s.is_empty())?;
        Some((
            self.dom.tree_root(id)?,
            self.dom.form_control_form_owner(id),
            name,
        ))
    }

    pub fn sequential(&self, current: Option<NodeId>, reverse: bool, wrap: bool) -> Option<NodeId> {
        self.sequential_where(current, reverse, wrap, |_| true)
    }
    pub fn sequential_where(
        &self,
        current: Option<NodeId>,
        reverse: bool,
        wrap: bool,
        mut visible: impl FnMut(NodeId) -> bool,
    ) -> Option<NodeId> {
        let mut order = Vec::new();
        let mut stack = Vec::new();
        let triggered = self.triggered();
        self.scope(self.root, &triggered, &mut stack);
        while let Some((_, node, owner)) = stack.pop() {
            if (!owner || self.takes_tab(node)) && !self.delegates(node) && visible(node) {
                order.push(node);
            }
            if owner {
                self.scope(node, &triggered, &mut stack);
            }
        }
        if reverse {
            order.reverse()
        }
        let mut groups = HashMap::new();
        for &node in &order {
            if let Some(group) = self.radio(node) {
                let choice = groups.entry(group).or_insert(node);
                if Some(node) == current
                    || self
                        .dom
                        .form_control_state(node)
                        .is_some_and(|state| state.checked)
                {
                    *choice = node;
                }
            }
        }
        order.retain(|&id| self.radio(id).is_none_or(|group| groups[&group] == id));
        let Some(current) = current else {
            return order.first().copied();
        };
        if let Some(index) = order.iter().position(|&id| id == current) {
            if let Some(&next) = order.get(index + 1) {
                return Some(next);
            }
        } else {
            let eligible: HashSet<_> = order.iter().copied().collect();
            let mut flat = self.as_placed(&triggered);
            if reverse {
                flat.reverse()
            }
            if let Some(&next) = flat
                .iter()
                .skip_while(|&&id| id != current)
                .skip(1)
                .find(|id| eligible.contains(*id))
            {
                return Some(next);
            }
        }
        if wrap { order.first().copied() } else { None }
    }
}

#[cfg(test)]
mod tests;
