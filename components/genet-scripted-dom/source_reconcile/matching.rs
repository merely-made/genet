// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

use super::*;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct Shape(NodeKind, Option<QualName>);

fn shape(dom: &ScriptedDom, node: NodeId) -> Shape {
    Shape(dom.kind(node), dom.element_name(node).cloned())
}

fn authored_key(dom: &ScriptedDom, node: NodeId) -> Option<String> {
    let ns = Namespace::default();
    ["data-key", "data-tabkey", "id"]
        .into_iter()
        .find_map(|name| {
            dom.attribute(node, &ns, &LocalName::from(name))
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        })
}

fn branches(dom: &ScriptedDom, host: NodeId) -> impl Iterator<Item = NodeId> {
    [dom.shadow_root(host), dom.template_contents(host)]
        .into_iter()
        .flatten()
}

pub(super) fn nodes(dom: &ScriptedDom) -> Vec<NodeId> {
    let mut output = Vec::new();
    let mut pending = vec![dom.document()];
    while let Some(node) = pending.pop() {
        output.push(node);
        let children: Vec<_> = dom.dom_children(node).chain(branches(dom, node)).collect();
        pending.extend(children.into_iter().rev());
    }
    output
}

fn unique<K: Eq + std::hash::Hash>(
    items: impl Iterator<Item = (NodeId, K)>,
) -> HashMap<K, Option<NodeId>> {
    let mut counts = HashMap::new();
    for (node, key) in items {
        counts
            .entry(key)
            .and_modify(|existing| *existing = None)
            .or_insert(Some(node));
    }
    counts
}

pub(super) fn match_revisions(
    old: &ParsedRevision,
    new: &ParsedRevision,
) -> HashMap<NodeId, NodeId> {
    let old_nodes = nodes(&old.dom);
    let new_nodes = nodes(&new.dom);
    let keys = |dom, list: &[NodeId]| {
        unique(
            list.iter()
                .filter_map(|&id| Some((id, (shape(dom, id), authored_key(dom, id)?)))),
        )
    };
    let mut matched = HashMap::from([(new.dom.document(), old.dom.document())]);
    let mut used = HashSet::from([old.dom.document()]);
    let old_keys = keys(&old.dom, &old_nodes);
    for (key, candidate) in keys(&new.dom, &new_nodes) {
        if let (Some(candidate), Some(Some(previous))) = (candidate, old_keys.get(&key)) {
            matched.insert(candidate, *previous);
            used.insert(*previous);
        }
    }

    let pieces = |revision: &ParsedRevision, list: &[NodeId]| {
        unique(list.iter().filter_map(|&id| {
            Some((
                id,
                (shape(&revision.dom, id), *revision.facts.pieces.get(&id)?),
            ))
        }))
    };
    let old_pieces = pieces(old, &old_nodes);
    for (key, candidate) in pieces(new, &new_nodes) {
        if let (Some(candidate), Some(Some(previous))) = (candidate, old_pieces.get(&key))
            && !matched.contains_key(&candidate)
            && used.insert(*previous)
        {
            matched.insert(candidate, *previous);
        }
    }

    for next_parent in new_nodes {
        let Some(&previous_parent) = matched.get(&next_parent) else {
            continue;
        };
        for child in branches(&new.dom, next_parent) {
            if let Some(previous) = branches(&old.dom, previous_parent)
                .find(|&old_child| old.dom.kind(old_child) == new.dom.kind(child))
            {
                matched.insert(child, previous);
                used.insert(previous);
            }
        }
        let mut available: HashMap<_, std::collections::VecDeque<_>> = HashMap::new();
        for previous in old
            .dom
            .dom_children(previous_parent)
            .filter(|previous| !used.contains(previous))
        {
            available
                .entry(shape(&old.dom, previous))
                .or_default()
                .push_back(previous);
        }
        for candidate in new.dom.dom_children(next_parent) {
            if matched.contains_key(&candidate) {
                continue;
            }
            if let Some(previous) = available
                .get_mut(&shape(&new.dom, candidate))
                .and_then(|queue| queue.pop_front())
            {
                matched.insert(candidate, previous);
                used.insert(previous);
            }
        }
    }
    matched
}

pub(super) fn diff(
    old: &ScriptedDom,
    next: &ScriptedDom,
    matched: &HashMap<NodeId, NodeId>,
) -> Vec<Operation> {
    let mut fields = Vec::new();
    let mut operations = Vec::new();
    let retained: HashSet<_> = matched.values().copied().collect();
    for node in nodes(next) {
        let Some(&previous) = matched.get(&node) else {
            continue;
        };
        compare_fields(old, previous, next, node, &mut fields);
        let mut old_order: Vec<_> = old
            .dom_children(previous)
            .filter(|child| retained.contains(child))
            .collect();
        let children: Vec<_> = next.dom_children(node).collect();
        let mut anchor = None;
        let mut inserted = None;
        for child in children.into_iter().rev() {
            if let Some(&old_child) = matched.get(&child) {
                let previous_index = old_order.iter().position(|old| *old == old_child);
                if previous_index
                    .and_then(|index| old_order.get(index + 1))
                    .copied()
                    != anchor
                    || previous_index.is_none()
                {
                    operations.push(Operation {
                        difference: Difference::Move {
                            previous: old_child,
                            parent: previous,
                            before: anchor,
                        },
                        candidate: None,
                        before_inserted: inserted,
                    });
                    if let Some(index) = previous_index {
                        old_order.remove(index);
                    }
                    let new_index = anchor
                        .and_then(|before| old_order.iter().position(|old| *old == before))
                        .unwrap_or(old_order.len());
                    old_order.insert(new_index, old_child);
                }
                anchor = Some(old_child);
                inserted = None;
            } else {
                let shape = shape(next, child);
                operations.push(Operation {
                    difference: Difference::Insert {
                        parent: previous,
                        before: anchor,
                        kind: shape.0,
                        name: shape.1,
                        source: fingerprint(next, child),
                    },
                    candidate: Some(child),
                    before_inserted: inserted,
                });
                inserted = Some(child);
            }
        }
    }
    for node in nodes(old) {
        if !retained.contains(&node)
            && old
                .parent(node)
                .is_some_and(|parent| retained.contains(&parent))
        {
            operations.push(Difference::Remove { previous: node }.into());
        }
    }
    fields.extend(operations);
    fields
}

fn compare_fields(
    old: &ScriptedDom,
    previous: NodeId,
    next: &ScriptedDom,
    node: NodeId,
    operations: &mut Vec<Operation>,
) {
    if next.kind(node) == NodeKind::Element {
        for attribute in old.attributes(previous) {
            if next
                .attribute(node, &attribute.name.ns, &attribute.name.local)
                .is_none()
            {
                operations.push(
                    Difference::Attribute {
                        previous,
                        name: attribute.name.clone(),
                        value: None,
                    }
                    .into(),
                );
            }
        }
        for attribute in next.attributes(node) {
            if old.attribute(previous, &attribute.name.ns, &attribute.name.local)
                != Some(attribute.value)
            {
                operations.push(
                    Difference::Attribute {
                        previous,
                        name: attribute.name.clone(),
                        value: Some(attribute.value.to_owned()),
                    }
                    .into(),
                );
            }
        }
    } else if matches!(next.kind(node), NodeKind::Text | NodeKind::Comment)
        && old.text(previous) != next.text(node)
    {
        operations.push(
            Difference::Text {
                previous,
                value: next.text(node).unwrap_or_default().into(),
            }
            .into(),
        );
    }
}

// Length prefixes keep structural predictions unambiguous without depending
// on the scratch arena's ids or on a source serializer's spelling.
fn fingerprint(dom: &ScriptedDom, node: NodeId) -> String {
    let mut fields = vec![format!("{:?}", dom.kind(node))];
    if let Some(name) = dom.element_name(node) {
        fields.push(format!("{name:?}"));
    }
    fields.extend(
        dom.attributes(node)
            .map(|attr| format!("{:?}={:?}", attr.name, attr.value)),
    );
    if let Some(text) = dom.text(node) {
        fields.push(text.to_owned());
    }
    fields.extend(
        dom.dom_children(node)
            .chain(branches(dom, node))
            .map(|child| fingerprint(dom, child)),
    );
    fields
        .into_iter()
        .map(|field| format!("{}:{field}", field.len()))
        .collect()
}

pub(super) fn clone_subtree(
    parsed: &ScriptedDom,
    root: NodeId,
    live: &mut ScriptedDom,
    reusable: &HashMap<NodeId, NodeId>,
    mapped: &mut HashMap<NodeId, NodeId>,
    scripts: &mut HashSet<NodeId>,
) -> Result<NodeId, SkipReason> {
    if let Some(&node) = reusable.get(&root) {
        return Ok(node);
    }
    let node = match parsed.kind(root) {
        NodeKind::Element => {
            live.create_element(parsed.element_name(root).expect("element name").clone())
        },
        NodeKind::Text => live.create_text(parsed.text(root).unwrap_or_default()),
        NodeKind::Comment => live.create_comment(parsed.text(root).unwrap_or_default()),
        _ => return Err(SkipReason::Unmapped),
    };
    for attribute in parsed.attributes(root) {
        live.set_attribute(node, attribute.name.clone(), attribute.value);
    }
    clone_children(parsed, root, live, node, reusable, mapped, scripts)?;
    if let Some(fragment) = parsed.template_contents(root) {
        let target = live.ensure_template_contents(node);
        clone_children(parsed, fragment, live, target, reusable, mapped, scripts)?;
        mapped.insert(fragment, target);
    }
    if let Some(shadow) = parsed.shadow_root(root) {
        let data = &parsed.shadow_roots[&parsed.index(shadow)];
        let target = live.attach_shadow_unchecked(node, data.init, data.declarative);
        clone_children(parsed, shadow, live, target, reusable, mapped, scripts)?;
        mapped.insert(shadow, target);
    }
    mark_script(live, node, scripts);
    mapped.insert(root, node);
    Ok(node)
}

fn clone_children(
    parsed: &ScriptedDom,
    from: NodeId,
    live: &mut ScriptedDom,
    into: NodeId,
    reusable: &HashMap<NodeId, NodeId>,
    mapped: &mut HashMap<NodeId, NodeId>,
    scripts: &mut HashSet<NodeId>,
) -> Result<(), SkipReason> {
    for child in parsed.dom_children(from) {
        let cloned = clone_subtree(parsed, child, live, reusable, mapped, scripts)?;
        live.append_child(into, cloned);
    }
    Ok(())
}

pub(super) fn mark_script(dom: &ScriptedDom, node: NodeId, scripts: &mut HashSet<NodeId>) {
    if dom
        .element_name(node)
        .is_some_and(|name| name.local.as_str() == "script")
    {
        scripts.insert(node);
    }
}
