use std::cell::RefCell;
use std::collections::HashMap;

use crate::ast::{Combinator, Nth, Selector, SelectorList, Simple};
use crate::attr::{AttrOperation, CaseSensitivity, NamespaceConstraint, ParsedCase};
use crate::{Element, PseudoClass};

const MEMO_EXPANSION: u32 = 64;

struct Memo<E>(RefCell<HashMap<(usize, bool), Vec<(E, bool)>>>);

impl<E> Default for Memo<E> {
    fn default() -> Self {
        Self(RefCell::default())
    }
}

impl<E: Element> Memo<E> {
    fn resolve(
        &self,
        list: &[Selector<E::PseudoClass>],
        element: &E,
        featureless: bool,
        test: impl FnOnce() -> bool,
    ) -> bool {
        let key = (list.as_ptr() as usize, featureless);
        if let Some((_, known)) = self
            .0
            .borrow()
            .get(&key)
            .and_then(|seen| seen.iter().find(|(seen, _)| seen.is_same(element)))
        {
            return *known;
        }
        let result = test();
        self.0
            .borrow_mut()
            .entry(key)
            .or_default()
            .push((element.clone(), result));
        result
    }
}

struct Cx<'a, E> {
    memo: Option<&'a Memo<E>>,
    host: Option<&'a E>,
    scope: Option<&'a E>,
    anchor: Option<&'a E>,
}

impl<E> Clone for Cx<'_, E> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<E> Copy for Cx<'_, E> {}

impl<'a, E> Cx<'a, E> {
    fn new(host: Option<&'a E>, scope: Option<&'a E>) -> Self {
        Self {
            memo: None,
            host,
            scope,
            anchor: None,
        }
    }
}

impl<P: PseudoClass> SelectorList<P> {
    pub fn matching_specificity<E>(&self, element: &E, shadow_host: Option<&E>) -> Option<u32>
    where
        E: Element<PseudoClass = P>,
    {
        self.0
            .iter()
            .filter(|selector| selector.matches(element, shadow_host))
            .map(Selector::specificity)
            .max()
    }

    pub fn matches<E>(&self, element: &E, shadow_host: Option<&E>) -> bool
    where
        E: Element<PseudoClass = P>,
    {
        self.matches_scoped(element, shadow_host, None)
    }

    pub fn matches_scoped<E>(&self, element: &E, shadow_host: Option<&E>, scope: Option<&E>) -> bool
    where
        E: Element<PseudoClass = P>,
    {
        self.0
            .iter()
            .any(|selector| selector.matches_scoped(element, shadow_host, scope))
    }
}

impl<P: PseudoClass> Selector<P> {
    pub fn matches<E>(&self, element: &E, shadow_host: Option<&E>) -> bool
    where
        E: Element<PseudoClass = P>,
    {
        self.matches_generated(element, shadow_host, None)
    }

    pub fn matches_scoped<E>(&self, element: &E, shadow_host: Option<&E>, scope: Option<&E>) -> bool
    where
        E: Element<PseudoClass = P>,
    {
        self.generated_pseudo().is_none()
            && self.matches_subject(element, Cx::new(shadow_host, scope))
    }

    pub fn matches_generated<E>(
        &self,
        element: &E,
        shadow_host: Option<&E>,
        pseudo: Option<crate::GeneratedPseudo>,
    ) -> bool
    where
        E: Element<PseudoClass = P>,
    {
        self.generated_pseudo() == pseudo
            && self.matches_subject(element, Cx::new(shadow_host, None))
    }

    fn matches_subject<E>(&self, element: &E, cx: Cx<'_, E>) -> bool
    where
        E: Element<PseudoClass = P>,
    {
        let featureless = self.nests_host && same(Some(element), cx.host);
        if self.expansion < MEMO_EXPANSION {
            return matches_from(self, 0, element, featureless, cx);
        }
        let memo = Memo::default();
        let cx = Cx {
            memo: Some(&memo),
            ..cx
        };
        matches_from(self, 0, element, featureless, cx)
    }
}

fn nesting_matches<E: Element>(
    list: &[Selector<E::PseudoClass>],
    element: &E,
    featureless: bool,
    cx: Cx<'_, E>,
) -> bool {
    let test = || {
        if featureless {
            list.iter().any(|s| {
                s.combinators.is_empty() && matches_from(s, 0, element, !s.names_host(), cx)
            })
        } else {
            list_matches(list, element, false, cx)
        }
    };
    match cx.memo {
        Some(memo) => memo.resolve(list, element, featureless, test),
        None => test(),
    }
}

fn list_matches<E: Element>(
    list: &[Selector<E::PseudoClass>],
    element: &E,
    featureless: bool,
    cx: Cx<'_, E>,
) -> bool {
    list.iter()
        .any(|selector| matches_from(selector, 0, element, featureless, cx))
}

fn matches_from<E: Element>(
    selector: &Selector<E::PseudoClass>,
    index: usize,
    element: &E,
    featureless: bool,
    cx: Cx<'_, E>,
) -> bool {
    let compound = &selector.compounds[index];
    if !compound
        .iter()
        .all(|simple| matches_simple(simple, element, featureless, cx))
    {
        return false;
    }
    let Some(combinator) = selector.combinators.get(index) else {
        return true;
    };
    if featureless {
        return false;
    }
    let next = index + 1;
    match combinator {
        Combinator::Child => ancestor_step(element).is_some_and(|(parent, featureless)| {
            matches_from(selector, next, &parent, featureless, cx)
        }),
        Combinator::Descendant => {
            let mut current = ancestor_step(element);
            while let Some((ancestor, featureless)) = current {
                if matches_from(selector, next, &ancestor, featureless, cx) {
                    return true;
                }
                current = if featureless {
                    None
                } else {
                    ancestor_step(&ancestor)
                };
            }
            false
        },
        Combinator::NextSibling => element
            .prev_sibling_element()
            .is_some_and(|sibling| matches_from(selector, next, &sibling, false, cx)),
        Combinator::LaterSibling => {
            let mut current = element.prev_sibling_element();
            while let Some(sibling) = current {
                if matches_from(selector, next, &sibling, false, cx) {
                    return true;
                }
                current = sibling.prev_sibling_element();
            }
            false
        },
        Combinator::SlotAssignment => slot_in_scope(element, cx.host)
            .is_some_and(|slot| matches_from(selector, next, &slot, false, cx)),
        Combinator::Part => host_for_part(element, cx.host)
            .is_some_and(|part_host| matches_from(selector, next, &part_host, false, cx)),
    }
}

fn ancestor_step<E: Element>(element: &E) -> Option<(E, bool)> {
    if let Some(parent) = element.parent_element() {
        return Some((parent, false));
    }
    if element.parent_node_is_shadow_root() {
        return element.containing_shadow_host().map(|host| (host, true));
    }
    None
}

fn same<E: Element>(a: Option<&E>, b: Option<&E>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.is_same(b),
        (None, None) => true,
        _ => false,
    }
}

fn slot_in_scope<E: Element>(element: &E, host: Option<&E>) -> Option<E> {
    let host = host?;
    let mut slot = element.assigned_slot()?;
    while !slot
        .containing_shadow_host()
        .is_some_and(|h| h.is_same(host))
    {
        slot = slot.assigned_slot()?;
    }
    Some(slot)
}

fn host_for_part<E: Element>(element: &E, scope: Option<&E>) -> Option<E> {
    let mut current = element.containing_shadow_host()?;
    if same(Some(&current), scope) {
        return Some(current);
    }
    loop {
        let outer = current.containing_shadow_host();
        if same(outer.as_ref(), scope) {
            return Some(current);
        }
        current = outer?;
    }
}

fn matches_part<E: Element>(element: &E, names: &[Box<str>], scope: Option<&E>) -> bool {
    let Some(mut current) = element.containing_shadow_host() else {
        return false;
    };
    let mut hosts = Vec::new();
    if !same(Some(&current), scope) {
        loop {
            let outer = current.containing_shadow_host();
            if same(outer.as_ref(), scope) {
                break;
            }
            let Some(outer) = outer else {
                return false;
            };
            hosts.push(current);
            current = outer;
        }
    }
    names.iter().all(|name| {
        let mut name = name.to_string();
        for host in hosts.iter().rev() {
            match host.imported_part(&name) {
                Some(inner) => name = inner,
                None => return false,
            }
        }
        element.is_part(&name)
    })
}

fn host_only<P>(selector: &Selector<P>) -> bool {
    selector.combinators.is_empty()
        && selector.compounds[0]
            .iter()
            .all(|simple| matches!(simple, Simple::Host(_)))
}

fn matches_simple<E: Element>(
    simple: &Simple<E::PseudoClass>,
    element: &E,
    featureless: bool,
    cx: Cx<'_, E>,
) -> bool {
    if featureless {
        return match simple {
            Simple::Host(_) => matches_host(simple, element, cx),
            Simple::Is(list) | Simple::Where(list) => list
                .iter()
                .any(|s| s.combinators.is_empty() && matches_from(s, 0, element, true, cx)),
            Simple::Nesting(Some(list)) => nesting_matches(list, element, true, cx),
            Simple::Anchor => same(Some(element), cx.anchor),
            Simple::Has(list) => matches_has(list, element, cx),
            Simple::Not(list) => {
                list.iter().all(host_only) && !list_matches(list, element, true, cx)
            },
            _ => false,
        };
    }
    match simple {
        Simple::Universal => true,
        Simple::NoNamespace => element.has_namespace(""),
        Simple::LocalName { name, lower } => {
            element.has_local_name(if element.is_html_element_in_html_document() {
                lower
            } else {
                name
            })
        },
        Simple::Id(id) => element.has_id(id, CaseSensitivity::CaseSensitive),
        Simple::Class(class) => element.has_class(class, CaseSensitivity::CaseSensitive),
        Simple::Attribute(attribute) => {
            let html = element.is_html_element_in_html_document();
            let namespace = if attribute.any_namespace {
                NamespaceConstraint::Any
            } else {
                NamespaceConstraint::Specific("")
            };
            let operation = match &attribute.operation {
                None => AttrOperation::Exists,
                Some((operator, case, value)) => AttrOperation::WithValue {
                    operator: *operator,
                    case_sensitivity: match case {
                        ParsedCase::Insensitive => CaseSensitivity::AsciiCaseInsensitive,
                        ParsedCase::InsensitiveInHtml if html => {
                            CaseSensitivity::AsciiCaseInsensitive
                        },
                        _ => CaseSensitivity::CaseSensitive,
                    },
                    value,
                },
            };
            let name = if html {
                &attribute.name_lower
            } else {
                &attribute.name
            };
            element.attr_matches(&namespace, name, &operation)
        },
        Simple::Root => element.is_root(),
        Simple::Empty => element.is_empty(),
        Simple::Scope | Simple::Nesting(None) => cx.scope.map_or_else(|| element.is_root(), |root| element.is_same(root)),
        Simple::Nth(nth) => matches_nth(nth, element, cx),
        Simple::Only { of_type } => {
            sibling_index(element, *of_type, false, &[], cx) == 1
                && sibling_index(element, *of_type, true, &[], cx) == 1
        },
        Simple::Not(list) => !list_matches(list, element, false, cx),
        Simple::Is(list) | Simple::Where(list) => list_matches(list, element, false, cx),
        Simple::Nesting(Some(list)) => nesting_matches(list, element, false, cx),
        Simple::Anchor => same(Some(element), cx.anchor),
        Simple::Has(list) => matches_has(list, element, cx),
        Simple::Host(_) => matches_host(simple, element, cx),
        Simple::Slotted(inner) => {
            !element.is_slot() && matches_from(inner, 0, element, false, cx)
        },
        Simple::Part(names) => matches_part(element, names, cx.host),
        Simple::State(state) => element.matches_pseudo_class(state),
        Simple::Generated(_) => true,
    }
}

pub(crate) fn matches_static<E: Element>(simple: &Simple<E::PseudoClass>, element: &E) -> bool {
    matches_simple(simple, element, false, Cx::new(None, None))
}

fn matches_has<E: Element>(list: &[Selector<E::PseudoClass>], anchor: &E, cx: Cx<'_, E>) -> bool {
    let cx = Cx {
        anchor: Some(anchor),
        ..cx
    };
    list.iter().any(|selector| {
        let mut test = |candidate: &E| matches_from(selector, 0, candidate, false, cx);
        let count = |wanted| selector.combinators.iter().filter(|c| **c == wanted).count();
        let depth = if count(Combinator::Descendant) > 0 {
            usize::MAX
        } else {
            count(Combinator::Child)
        };
        let from_host = same(Some(anchor), cx.host);
        if from_host && selector.leads_to_siblings() {
            return false;
        }
        if !selector.leads_to_siblings() {
            let first = if from_host {
                anchor.first_shadow_child_element()
            } else {
                anchor.first_child_element()
            };
            return any_in_siblings(first, depth, &mut test);
        }
        let reach = if count(Combinator::LaterSibling) > 0 {
            usize::MAX
        } else {
            count(Combinator::NextSibling)
        };
        std::iter::successors(anchor.next_sibling_element(), E::next_sibling_element)
            .take(reach)
            .any(|sibling| {
                test(&sibling)
                    || depth > 0 && any_in_siblings(sibling.first_child_element(), depth, &mut test)
            })
    })
}

fn any_in_siblings<E: Element>(
    first: Option<E>,
    depth: usize,
    test: &mut impl FnMut(&E) -> bool,
) -> bool {
    let mut pending: Vec<(E, usize)> = first.map(|first| (first, depth)).into_iter().collect();
    while let Some((element, depth)) = pending.pop() {
        if test(&element) {
            return true;
        }
        pending.extend(element.next_sibling_element().map(|next| (next, depth)));
        if depth > 1 {
            pending.extend(element.first_child_element().map(|child| (child, depth - 1)));
        }
    }
    false
}

fn matches_host<E: Element>(
    simple: &Simple<E::PseudoClass>,
    element: &E,
    cx: Cx<'_, E>,
) -> bool {
    let Simple::Host(inner) = simple else {
        return false;
    };
    cx.host.is_some_and(|host| host.is_same(element))
        && inner
            .as_ref()
            .is_none_or(|inner| matches_from(inner, 0, element, false, cx))
}

fn sibling_index<E: Element>(
    element: &E,
    of_type: bool,
    from_end: bool,
    of: &[Selector<E::PseudoClass>],
    cx: Cx<'_, E>,
) -> i32 {
    if of.is_empty()
        && let Some(index) = element.sibling_index(of_type, from_end)
    {
        return index;
    }
    let step = |e: &E| {
        if from_end {
            e.next_sibling_element()
        } else {
            e.prev_sibling_element()
        }
    };
    let mut index = 1;
    let mut current = step(element);
    while let Some(sibling) = current {
        let counts = (!of_type || sibling.is_same_type(element))
            && (of.is_empty() || list_matches(of, &sibling, false, cx));
        index += i32::from(counts);
        current = step(&sibling);
    }
    index
}

fn matches_nth<E: Element>(nth: &Nth<E::PseudoClass>, element: &E, cx: Cx<'_, E>) -> bool {
    if !nth.of.is_empty() && !list_matches(&nth.of, element, false, cx) {
        return false;
    }
    let index = sibling_index(
        element,
        nth.kind.of_type(),
        nth.kind.counts_from_end(),
        &nth.of,
        cx,
    );
    let offset = i64::from(index) - i64::from(nth.b);
    match i64::from(nth.a) {
        0 => offset == 0,
        a => offset % a == 0 && offset / a >= 0,
    }
}
