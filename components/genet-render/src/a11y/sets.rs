//! Where an item stands among its kind, counted where nobody says it.
use std::collections::HashMap;

use document_session_api::{
    DocumentA11yCount as Count, DocumentA11yNode as Node, DocumentA11yNodeId as Id,
    DocumentA11yRole as Role, DocumentA11ySet as Set,
};

use layout_dom_api::LayoutDom;

use super::attributes::Attributes;
use super::name::Names;

/// What the author says. A heading has its level in its role.
pub(super) fn authored(attrs: &Attributes<'_>, role: Role) -> Set {
    Set {
        level: attrs
            .place("aria-level")
            .filter(|_| !matches!(role, Role::Heading { .. })),
        position: attrs.place("aria-posinset"),
        size: attrs.set_size(),
        holds: None,
    }
}

/// The items that are counted together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Article,
    ListItem,
    MenuItem,
    Option,
    Radio,
    Row,
    Tab,
    TreeItem,
}

fn kind(role: Role) -> Option<Kind> {
    Some(match role {
        Role::Article => Kind::Article,
        Role::ListItem => Kind::ListItem,
        Role::ListBoxOption => Kind::Option,
        Role::MenuItem | Role::MenuItemCheckBox | Role::MenuItemRadio => Kind::MenuItem,
        Role::RadioButton => Kind::Radio,
        Role::Row => Kind::Row,
        Role::Tab => Kind::Tab,
        Role::TreeItem => Kind::TreeItem,
        _ => return None,
    })
}

struct Item {
    id: Id,
    kind: Kind,
    set: Set,
}

/// What counting says: the place of each item, and how many a node holds.
#[derive(Default)]
pub(super) struct Places {
    pub(super) items: Vec<(Id, Set)>,
    pub(super) holders: Vec<(Id, Option<Count>)>,
}

/// Counts what the nodes hold. The sets in them are what their authors say.
pub(super) fn fill<D: LayoutDom>(names: &Names<'_, D>, nodes: &mut [Node]) {
    if !nodes.iter().any(|node| kind(node.role).is_some()) {
        return;
    }
    let at: HashMap<Id, usize> = nodes
        .iter()
        .zip(0..)
        .map(|(node, at)| (node.id, at))
        .collect();
    let mut places = Places::default();
    let get = |id| at.get(&id).map(|at| (&nodes[*at], nodes[*at].set));
    for node in nodes.iter() {
        places.count(node, &get);
    }
    let radios = names.radio_places(|id| get(id).map(|(_, authored)| authored));
    for (id, set) in places.items.into_iter().chain(radios) {
        let held = &mut nodes[at[&id]].set;
        *held = Set {
            holds: held.holds,
            ..set
        };
    }
    for (id, holds) in places.holders {
        nodes[at[&id]].set.holds = holds;
    }
}

impl Places {
    /// Counts the items that `holder` holds. `get` finds a node and what its author says of its
    /// place.
    pub(super) fn count<'a>(
        &mut self,
        holder: &'a Node,
        get: &impl Fn(Id) -> Option<(&'a Node, Set)>,
    ) {
        if holder.role == Role::Unknown {
            return;
        }
        let mut held = Vec::new();
        collect(holder, holder, get, &mut held);
        let first = self.items.len();
        while let Some(kind) = held.first().map(|item: &Item| item.kind) {
            let (mut items, others): (Vec<_>, Vec<_>) =
                held.into_iter().partition(|item| item.kind == kind);
            held = others;
            if matches!(kind, Kind::TreeItem) && items.iter().any(|item| item.set.level.is_none()) {
                let level = depth(holder, get);
                for item in &mut items {
                    item.set.level = item.set.level.or(Some(level));
                }
            }
            let said = |set: &Set| set.position.is_some() || set.size.is_some();
            if !items.iter().any(|item| said(&item.set)) {
                number(&mut items);
            }
            self.items
                .extend(items.into_iter().map(|item| (item.id, item.set)));
        }
        let mut sizes = self.items[first..].iter().map(|(_, set)| set.size);
        let size = sizes.next().flatten();
        self.holders
            .push((holder.id, size.filter(|_| sizes.all(|other| other == size))));
    }
}

/// The items below `at` that belong to `holder`. What has no role doesn't stand between them, and
/// neither does what a radio button is wrapped in.
fn collect<'a>(
    holder: &Node,
    at: &'a Node,
    get: &impl Fn(Id) -> Option<(&'a Node, Set)>,
    out: &mut Vec<Item>,
) {
    for (node, set) in at.children.iter().filter_map(|child| get(*child)) {
        let own = kind(node.role).filter(|kind| match kind {
            Kind::Article => holder.role == Role::Feed,
            Kind::Radio => holder.role == Role::RadioGroup,
            // Only a tree of rows that are all there can be counted.
            Kind::Row => {
                holder.role == Role::TreeGrid
                    && holder.table.row_count.is_none()
                    && set.level.is_some()
            },
            _ => holder.role != Role::RadioGroup,
        });
        if let Some(kind) = own {
            out.push(Item {
                id: node.id,
                kind,
                set,
            });
        }
        let through = match holder.role {
            Role::RadioGroup => node.role != Role::RadioGroup,
            Role::TreeGrid => matches!(node.role, Role::Unknown | Role::RowGroup),
            _ => node.role == Role::Unknown,
        };
        if through {
            collect(holder, node, get, out);
        }
    }
}

/// How deep the items of `holder` lie in their tree.
fn depth<'a>(holder: &'a Node, get: &impl Fn(Id) -> Option<(&'a Node, Set)>) -> u32 {
    let (mut level, mut at, mut grouped) = (1, Some(holder), false);
    while let Some(node) = at {
        match node.role {
            Role::Tree | Role::TreeGrid => break,
            Role::Group => {
                level += 1;
                grouped = true;
            },
            Role::TreeItem => {
                level += u32::from(!grouped);
                grouped = false;
            },
            _ => {},
        }
        at = node.parent.and_then(get).map(|(node, _)| node);
    }
    level
}

/// Items of one level are a set up to the next one that lies higher.
fn number(items: &mut [Item]) {
    let leveled = matches!(
        items.first().map(|item| item.kind),
        Some(Kind::TreeItem | Kind::Row)
    );
    let mut open: Vec<(u32, Vec<usize>)> = Vec::new();
    let close = |items: &mut [Item], members: Vec<usize>| {
        let size = Count::Known(u32::try_from(members.len()).unwrap_or(u32::MAX));
        for (at, position) in members.into_iter().zip(1..) {
            items[at].set.position = Some(position);
            items[at].set.size = Some(size);
        }
    };
    for at in 0..items.len() {
        let level = items[at].set.level.filter(|_| leveled).unwrap_or(1);
        while let Some((_, members)) = open.pop_if(|(deeper, _)| *deeper > level) {
            close(items, members);
        }
        match open.last_mut().filter(|(same, _)| *same == level) {
            Some((_, members)) => members.push(at),
            None => open.push((level, vec![at])),
        }
    }
    for (_, members) in open {
        close(items, members);
    }
}
