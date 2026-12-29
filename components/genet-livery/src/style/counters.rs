use std::collections::HashMap;
use std::hash::Hash;
use std::rc::Rc;

use buckram::PseudoElement;
use layout_dom_api::{LayoutDom, NodeKind, element_language, flat_parent};
use livery::{
    ComputedValues,
    values::{
        Content, ContentItem, CounterIncrement, CounterReset, CounterSet, CounterStart,
        CounterStyles, Display, Quotes,
    },
};

use super::{StylePlane, generated_content_attribute};

const LIST_ITEM: &str = "list-item";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key<Id> {
    Element(Id),
    Pseudo(Id, PseudoElement),
}

#[derive(Clone)]
struct Counter<Id> {
    name: Rc<str>,
    creator: Key<Id>,
    parent: Option<Key<Id>>,
    value: i32,
    reversed: bool,
    pending: Option<usize>,
}

#[derive(Clone, Copy, Default)]
struct ReversedStart {
    total: i32,
    last_step: i32,
    settled: bool,
}

impl ReversedStart {
    fn increment(&mut self, by: i32, then_set: bool) {
        if !self.settled {
            let step = by.saturating_neg();
            if !then_set {
                self.total = self.total.saturating_add(step);
            }
            if step != 0 {
                self.last_step = step;
            }
        }
    }

    fn set(&mut self, value: i32) {
        if !self.settled {
            self.total = self.total.saturating_add(value);
            self.settled = true;
        }
    }

    fn value(self) -> i32 {
        self.total.saturating_add(self.last_step)
    }
}

enum Pass {
    Measure(Vec<ReversedStart>),
    Resolve(std::vec::IntoIter<ReversedStart>),
}

impl Pass {
    fn start(&mut self) -> (i32, Option<usize>) {
        match self {
            Self::Measure(starts) => {
                starts.push(ReversedStart::default());
                (0, Some(starts.len() - 1))
            },
            Self::Resolve(starts) => (starts.next().unwrap_or_default().value(), None),
        }
    }

    fn pending(&mut self, index: Option<usize>) -> Option<&mut ReversedStart> {
        match self {
            Self::Measure(starts) => starts.get_mut(index?),
            Self::Resolve(_) => None,
        }
    }
}

fn instantiate<Id: Copy + Eq>(set: &mut Vec<Counter<Id>>, counter: Counter<Id>) {
    if let Some(index) = set.iter().rposition(|other| other.name == counter.name)
        && (set[index].creator == counter.creator || set[index].parent == counter.parent)
    {
        set.remove(index);
    }
    set.push(counter);
}

fn innermost<'a, Id: Copy + Eq>(
    set: &'a mut Vec<Counter<Id>>,
    key: Key<Id>,
    parent: Option<Key<Id>>,
    name: &str,
) -> &'a mut Counter<Id> {
    let index = set
        .iter()
        .rposition(|counter| *counter.name == *name)
        .unwrap_or_else(|| {
            set.push(Counter {
                name: name.into(),
                creator: key,
                parent,
                value: 0,
                reversed: false,
                pending: None,
            });
            set.len() - 1
        });
    &mut set[index]
}

struct Operations {
    list_item: bool,
    reset: CounterReset,
    increment: CounterIncrement,
    set: CounterSet,
}

impl Operations {
    fn of(style: &ComputedValues) -> Self {
        Self {
            list_item: style.display.is_list_item(),
            reset: style.counter_reset.clone(),
            increment: style.counter_increment.clone(),
            set: style.counter_set.clone(),
        }
    }
}

impl Operations {
    fn sets(&self, name: &str) -> bool {
        self.set.0.iter().any(|operation| operation.name == name)
    }
}

fn has_unstarted_reversed(reset: &CounterReset) -> bool {
    reset
        .0
        .iter()
        .any(|instance| instance.start == CounterStart::Reversed(None))
}

pub(crate) fn resolve<D: LayoutDom>(
    dom: &D,
    counter_styles: &CounterStyles,
    plane: &mut StylePlane<D::NodeId>,
) -> Vec<D::NodeId> {
    if !plane.depends_on_place() {
        return plane.markers.drain().map(|(owner, _)| owner).collect();
    }
    plane.invalidate_used_colors();
    let measures = plane
        .styles()
        .any(|style| has_unstarted_reversed(&style.counter_reset));
    let mut resolver = Resolver {
        dom,
        counter_styles,
        plane,
        previous: Vec::new(),
        quote_depth: 0,
        pass: Pass::Resolve(Vec::new().into_iter()),
        changed: Vec::new(),
        markers: HashMap::new(),
    };
    if measures {
        resolver.pass = Pass::Measure(Vec::new());
        resolver.document();
        if let Pass::Measure(starts) = &mut resolver.pass {
            resolver.pass = Pass::Resolve(std::mem::take(starts).into_iter());
        }
        resolver.previous.clear();
        resolver.quote_depth = 0;
    }
    resolver.document();
    let Resolver {
        mut changed,
        markers,
        ..
    } = resolver;
    let previous = std::mem::replace(&mut plane.markers, markers);
    changed.extend(
        previous
            .iter()
            .filter(|(node, marker)| plane.markers.get(node) != Some(marker))
            .map(|(node, _)| *node),
    );
    changed.extend(
        plane
            .markers
            .keys()
            .filter(|node| !previous.contains_key(node)),
    );
    changed
}

struct Resolver<'a, D: LayoutDom> {
    dom: &'a D,
    counter_styles: &'a CounterStyles,
    plane: &'a mut StylePlane<D::NodeId>,
    previous: Vec<Counter<D::NodeId>>,
    quote_depth: usize,
    pass: Pass,
    changed: Vec<D::NodeId>,
    markers: HashMap<D::NodeId, String>,
}

impl<D: LayoutDom> Resolver<'_, D>
where
    D::NodeId: Copy + Eq + Hash,
{
    fn document(&mut self) {
        let dom = self.dom;
        let mut sibling = None;
        for child in dom.flat_children(dom.document()) {
            if let Some(set) = self.element(child, None, &[], sibling.as_deref()) {
                sibling = Some(set);
            }
        }
    }

    fn apply(
        &mut self,
        operations: &Operations,
        set: &mut Vec<Counter<D::NodeId>>,
        key: Key<D::NodeId>,
        parent: Option<Key<D::NodeId>>,
    ) {
        for instance in &operations.reset.0 {
            let (value, pending) = match instance.start {
                CounterStart::Value(value) | CounterStart::Reversed(Some(value)) => (value, None),
                CounterStart::Reversed(None) => self.pass.start(),
            };
            instantiate(
                set,
                Counter {
                    name: instance.name.as_str().into(),
                    creator: key,
                    parent,
                    value,
                    reversed: matches!(instance.start, CounterStart::Reversed(_)),
                    pending,
                },
            );
        }
        let increments = &operations.increment.0;
        if operations.list_item
            && !increments
                .iter()
                .any(|operation| operation.name == LIST_ITEM)
        {
            let counter = innermost(set, key, parent, LIST_ITEM);
            let step = if counter.reversed { -1 } else { 1 };
            self.increment(counter, step, operations.sets(LIST_ITEM));
        }
        for operation in increments {
            let counter = innermost(set, key, parent, &operation.name);
            self.increment(counter, operation.value, operations.sets(&operation.name));
        }
        for operation in &operations.set.0 {
            let counter = innermost(set, key, parent, &operation.name);
            counter.value = operation.value;
            if let Some(start) = self.pass.pending(counter.pending) {
                start.set(operation.value);
            }
        }
    }

    fn increment(&mut self, counter: &mut Counter<D::NodeId>, by: i32, then_set: bool) {
        counter.value = counter.value.saturating_add(by);
        if let Some(start) = self.pass.pending(counter.pending) {
            start.increment(by, then_set);
        }
    }

    fn inherit(
        &self,
        parent: &[Counter<D::NodeId>],
        sibling: Option<&[Counter<D::NodeId>]>,
    ) -> Vec<Counter<D::NodeId>> {
        let source = sibling.unwrap_or(parent);
        self.previous
            .iter()
            .filter(|value| {
                source
                    .iter()
                    .any(|counter| counter.name == value.name && counter.creator == value.creator)
            })
            .cloned()
            .collect()
    }

    fn element(
        &mut self,
        node: D::NodeId,
        parent_key: Option<Key<D::NodeId>>,
        parent: &[Counter<D::NodeId>],
        sibling: Option<&[Counter<D::NodeId>]>,
    ) -> Option<Vec<Counter<D::NodeId>>> {
        crate::with_recursion_stack(|| self.element_inner(node, parent_key, parent, sibling))
    }

    fn element_inner(
        &mut self,
        node: D::NodeId,
        parent_key: Option<Key<D::NodeId>>,
        parent: &[Counter<D::NodeId>],
        sibling: Option<&[Counter<D::NodeId>]>,
    ) -> Option<Vec<Counter<D::NodeId>>> {
        if self.dom.kind(node) != NodeKind::Element {
            return None;
        }
        let style = self.plane.values.get(&node)?;
        if style.display == Display::None {
            return None;
        }
        let contents = style.display == Display::Contents;
        let keeps_quotes = style.contain.has_style() && !contents;
        let depth = self.quote_depth;
        let operations = Operations::of(style);
        let key = Key::Element(node);
        let mut set = self.inherit(parent, sibling);
        if !contents {
            self.apply(&operations, &mut set, key, parent_key);
        }
        if operations.list_item
            && let Pass::Resolve(_) = self.pass
            && let Some(counter) = set.iter().rfind(|counter| *counter.name == *LIST_ITEM)
            && let Some(marker) = self
                .counter_styles
                .marker(&self.plane.values[&node].list_style_type, counter.value)
        {
            self.markers.insert(node, marker);
        }
        self.previous = set.clone();
        if !crate::box_tree::is_replaced_element(self.dom, node) {
            let mut child_sibling = None;
            if let Some(before) =
                self.pseudo(node, PseudoElement::Before, &set, child_sibling.as_deref())
            {
                child_sibling = Some(before);
            }
            for child in self.dom.flat_children(node) {
                if let Some(child_set) =
                    self.element(child, Some(key), &set, child_sibling.as_deref())
                {
                    child_sibling = Some(child_set);
                }
            }
            self.pseudo(node, PseudoElement::After, &set, child_sibling.as_deref());
        }
        if keeps_quotes {
            self.quote_depth = depth;
        }
        Some(set)
    }

    fn pseudo(
        &mut self,
        owner: D::NodeId,
        pseudo: PseudoElement,
        parent: &[Counter<D::NodeId>],
        sibling: Option<&[Counter<D::NodeId>]>,
    ) -> Option<Vec<Counter<D::NodeId>>> {
        let key = Key::Pseudo(owner, pseudo);
        let parent_key = Some(Key::Element(owner));
        let mut set = self.inherit(parent, sibling);
        let (style, _) = self.plane.generated.get(&(owner, pseudo))?;
        let operations = Operations::of(style);
        let content = (style.content.depends_on_place())
            .then(|| (style.content.clone(), style.quotes.clone()));
        self.apply(&operations, &mut set, key, parent_key);
        if let Some((content, quotes)) = content {
            let text = self.content(owner, &content, &quotes, &mut set, key, parent_key);
            if let Pass::Resolve(_) = self.pass
                && let Some((_, current)) = self.plane.generated.get_mut(&(owner, pseudo))
                && *current != text
            {
                *current = text;
                self.changed.push(owner);
            }
        }
        self.previous = set.clone();
        Some(set)
    }

    fn content(
        &mut self,
        owner: D::NodeId,
        content: &Content,
        quotes: &Quotes,
        set: &mut Vec<Counter<D::NodeId>>,
        key: Key<D::NodeId>,
        parent: Option<Key<D::NodeId>>,
    ) -> String {
        let (dom, counter_styles) = (self.dom, self.counter_styles);
        let around = flat_parent(dom, owner)
            .filter(|parent| dom.kind(*parent) == NodeKind::Element)
            .unwrap_or(owner);
        let language = || element_language(dom, around).unwrap_or_default();
        let depth = &mut self.quote_depth;
        content
            .resolve_in_place(
                |name| generated_content_attribute(dom, owner, name),
                |item| match item {
                    ContentItem::Quote(quote) => quote.step(depth, quotes, language).to_owned(),
                    ContentItem::Counter {
                        name,
                        separator,
                        style,
                    } => {
                        let value = innermost(set, key, parent, name).value;
                        let Some(separator) = separator else {
                            return counter_styles.representation(style, value);
                        };
                        set.iter()
                            .filter(|counter| *counter.name == **name)
                            .map(|counter| counter_styles.representation(style, counter.value))
                            .collect::<Vec<_>>()
                            .join(separator)
                    },
                    _ => String::new(),
                },
            )
            .unwrap_or_default()
    }
}
