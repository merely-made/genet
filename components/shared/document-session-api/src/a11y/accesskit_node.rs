use accesskit::{
    Action, AriaCurrent, AutoComplete, HasPopup, Invalid, Live, Node, NodeId, Orientation, Rect,
    SortDirection, Toggled,
};

use super::accesskit_text::text;
use super::{
    DocumentA11yAction, DocumentA11yAutoComplete, DocumentA11yCount, DocumentA11yCurrent,
    DocumentA11yHasPopup, DocumentA11yInvalid, DocumentA11yLive, DocumentA11yNode,
    DocumentA11yNodeId, DocumentA11yOrientation, DocumentA11yRole, DocumentA11ySort,
    DocumentA11yState, DocumentA11yToggled, accesskit_role,
};

/// The node as AccessKit gets it. `published` says which id another node has there. One without
/// an id is left out, since AccessKit's adapters look up what a node refers to and panic when it
/// isn't there.
pub fn accesskit_node(
    node: &DocumentA11yNode,
    published: impl Fn(DocumentA11yNodeId) -> Option<NodeId>,
) -> Node {
    let mut access = Node::new(accesskit_role(node.role, node.state.multiline));
    text(&mut access, node);
    strings(&mut access, node);
    flags(&mut access, &node.state);
    choices(&mut access, &node.state);
    numbers(&mut access, node);
    table(&mut access, node);
    set(&mut access, node);
    relations(&mut access, node, &published);
    if let Some(bounds) = node.bounds {
        access.set_bounds(Rect::new(
            f64::from(bounds.x),
            f64::from(bounds.y),
            f64::from(bounds.x + bounds.width),
            f64::from(bounds.y + bounds.height),
        ));
    }
    access.set_children(ids(&node.children, &published));
    for action in &node.actions {
        access.add_action(match action {
            DocumentA11yAction::Click => Action::Click,
            DocumentA11yAction::Focus => Action::Focus,
            DocumentA11yAction::SetValue => Action::SetValue,
            DocumentA11yAction::ScrollIntoView => Action::ScrollIntoView,
            DocumentA11yAction::Increment => Action::Increment,
            DocumentA11yAction::Decrement => Action::Decrement,
        });
    }
    access
}

fn ids(
    nodes: &[DocumentA11yNodeId],
    published: &impl Fn(DocumentA11yNodeId) -> Option<NodeId>,
) -> Vec<NodeId> {
    nodes.iter().filter_map(|id| published(*id)).collect()
}

fn strings(access: &mut Node, node: &DocumentA11yNode) {
    if let Some(placeholder) = &node.placeholder {
        access.set_placeholder(placeholder.as_str());
    }
    if let Some(kind) = &node.role_description {
        access.set_role_description(kind.as_str());
    }
    if let Some(keys) = &node.key_shortcuts {
        access.set_keyboard_shortcut(keys.as_str());
    }
    if let Some(language) = &node.language {
        access.set_language(language.as_str());
    }
}

fn flags(access: &mut Node, state: &DocumentA11yState) {
    let flags: [(bool, fn(&mut Node)); 8] = [
        (state.disabled, Node::set_disabled),
        (state.hidden, Node::set_hidden),
        (state.read_only, Node::set_read_only),
        (state.required, Node::set_required),
        (state.atomic, Node::set_live_atomic),
        (state.modal, Node::set_modal),
        (state.busy, Node::set_busy),
        (state.multiselectable, Node::set_multiselectable),
    ];
    for (_, set) in flags.into_iter().filter(|(on, _)| *on) {
        set(access);
    }
    if let Some(selected) = state.selected {
        access.set_selected(selected);
    }
    if let Some(expanded) = state.expanded {
        access.set_expanded(expanded);
    }
}

fn choices(access: &mut Node, state: &DocumentA11yState) {
    let checked = state.checked.map(|checked| match checked {
        true => DocumentA11yToggled::On,
        false => DocumentA11yToggled::Off,
    });
    if let Some(toggled) = state.toggled.or(checked) {
        access.set_toggled(match toggled {
            DocumentA11yToggled::On => Toggled::True,
            DocumentA11yToggled::Off => Toggled::False,
            DocumentA11yToggled::Mixed => Toggled::Mixed,
        });
    }
    if let Some(live) = state.live {
        access.set_live(match live {
            DocumentA11yLive::Off => Live::Off,
            DocumentA11yLive::Polite => Live::Polite,
            DocumentA11yLive::Assertive => Live::Assertive,
        });
    }
    if let Some(orientation) = state.orientation {
        access.set_orientation(match orientation {
            DocumentA11yOrientation::Horizontal => Orientation::Horizontal,
            DocumentA11yOrientation::Vertical => Orientation::Vertical,
        });
    }
    if let Some(popup) = state.has_popup {
        access.set_has_popup(match popup {
            DocumentA11yHasPopup::Menu => HasPopup::Menu,
            DocumentA11yHasPopup::ListBox => HasPopup::Listbox,
            DocumentA11yHasPopup::Tree => HasPopup::Tree,
            DocumentA11yHasPopup::Grid => HasPopup::Grid,
            DocumentA11yHasPopup::Dialog => HasPopup::Dialog,
        });
    }
    if let Some(invalid) = state.invalid {
        access.set_invalid(match invalid {
            DocumentA11yInvalid::True => Invalid::True,
            DocumentA11yInvalid::Grammar => Invalid::Grammar,
            DocumentA11yInvalid::Spelling => Invalid::Spelling,
        });
    }
    if let Some(current) = state.current {
        access.set_aria_current(match current {
            DocumentA11yCurrent::True => AriaCurrent::True,
            DocumentA11yCurrent::Page => AriaCurrent::Page,
            DocumentA11yCurrent::Step => AriaCurrent::Step,
            DocumentA11yCurrent::Location => AriaCurrent::Location,
            DocumentA11yCurrent::Date => AriaCurrent::Date,
            DocumentA11yCurrent::Time => AriaCurrent::Time,
        });
    }
    if let Some(complete) = state.autocomplete {
        access.set_auto_complete(match complete {
            DocumentA11yAutoComplete::Inline => AutoComplete::Inline,
            DocumentA11yAutoComplete::List => AutoComplete::List,
            DocumentA11yAutoComplete::Both => AutoComplete::Both,
        });
    }
}

fn numbers(access: &mut Node, node: &DocumentA11yNode) {
    let numbers: [(Option<f64>, fn(&mut Node, f64)); 5] = [
        (node.numeric_value, Node::set_numeric_value),
        (node.numeric_minimum, Node::set_min_numeric_value),
        (node.numeric_maximum, Node::set_max_numeric_value),
        (node.numeric_step, Node::set_numeric_value_step),
        (node.numeric_jump, Node::set_numeric_value_jump),
    ];
    for (number, set) in numbers {
        if let Some(number) = number {
            set(access, number);
        }
    }
}

fn known(count: Option<DocumentA11yCount>) -> Option<usize> {
    match count? {
        DocumentA11yCount::Known(count) => Some(count as usize),
        DocumentA11yCount::Unknown => None,
    }
}

/// AccessKit counts indexes, places and levels from zero.
fn from_zero(place: Option<u32>) -> Option<usize> {
    place.map(|place| (place as usize).saturating_sub(1))
}

fn table(access: &mut Node, node: &DocumentA11yNode) {
    let table = &node.table;
    let numbers: [(Option<usize>, fn(&mut Node, usize)); 6] = [
        (known(table.row_count), Node::set_row_count),
        (known(table.column_count), Node::set_column_count),
        (from_zero(table.row_index), Node::set_row_index),
        (from_zero(table.column_index), Node::set_column_index),
        (table.row_span.map(|span| span as usize), Node::set_row_span),
        (
            table.column_span.map(|span| span as usize),
            Node::set_column_span,
        ),
    ];
    for (number, set) in numbers {
        if let Some(number) = number {
            set(access, number);
        }
    }
    match table.sort {
        Some(DocumentA11ySort::Ascending) => access.set_sort_direction(SortDirection::Ascending),
        Some(DocumentA11ySort::Descending) => access.set_sort_direction(SortDirection::Descending),
        Some(DocumentA11ySort::Other) => access.set_sort_direction(SortDirection::Other),
        Some(DocumentA11ySort::None) | None => {},
    }
}

/// The size of a set stands on the node that holds it.
fn set(access: &mut Node, node: &DocumentA11yNode) {
    let level = match node.role {
        DocumentA11yRole::Heading { level } => Some(u32::from(level)).filter(|level| *level > 0),
        _ => node.set.level,
    };
    if let Some(level) = from_zero(level) {
        access.set_level(level);
    }
    if let Some(position) = from_zero(node.set.position) {
        access.set_position_in_set(position);
    }
    if let Some(size) = known(node.set.holds) {
        access.set_size_of_set(size);
    }
}

fn relations(
    access: &mut Node,
    node: &DocumentA11yNode,
    published: &impl Fn(DocumentA11yNodeId) -> Option<NodeId>,
) {
    let named = &node.relations;
    let lists: [(&[DocumentA11yNodeId], fn(&mut Node, Vec<NodeId>)); 5] = [
        (&named.controls, Node::set_controls),
        (&named.labelled_by, Node::set_labelled_by),
        (&named.described_by, Node::set_described_by),
        (&named.details, Node::set_details),
        (&named.flows_to, Node::set_flow_to),
    ];
    for (nodes, set) in lists {
        let nodes = ids(nodes, published);
        if !nodes.is_empty() {
            set(access, nodes);
        }
    }
    // AccessKit takes one error message.
    if let Some(message) = ids(&named.error_messages, published).first() {
        access.set_error_message(*message);
    }
    if let Some(active) = named.active_descendant.and_then(published) {
        access.set_active_descendant(active);
    }
}
