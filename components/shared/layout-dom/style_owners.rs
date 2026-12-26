use super::{DomMutation, LayoutDom, Namespace, NodeKind};

const XHTML: &str = "http://www.w3.org/1999/xhtml";
const SVG: &str = "http://www.w3.org/2000/svg";

/// The nodes whose style sheet has to be read again after a change: style elements with other
/// children, and style elements, links and `xml-stylesheet` instructions that have come into the
/// tree or got another attribute that decides whether there is a sheet and from where. Other media
/// queries keep the sheet.
pub fn changed_sheet_owners<D: LayoutDom>(
    dom: &D,
    mutation: &DomMutation<D::NodeId>,
) -> Vec<D::NodeId> {
    let live = |node: &D::NodeId| Some(*node).filter(|&node| dom.is_live(node));
    let style = |node: Option<D::NodeId>| node.filter(|&node| is_style(dom, node));
    let mut owners = Vec::new();
    match mutation {
        DomMutation::Inserted { node, parent } => {
            owners.extend(style(live(parent)));
            collect_owners(dom, live(node).into_iter().collect(), &mut owners);
        },
        DomMutation::Removed { former_parent, .. } => owners.extend(style(live(former_parent))),
        DomMutation::SubtreeReplaced { node } => {
            owners.extend(style(live(node)));
            let children = live(node).map(|node| dom.dom_children(node).collect::<Vec<_>>());
            collect_owners(dom, children.unwrap_or_default(), &mut owners);
        },
        DomMutation::CharacterDataChanged { node } => {
            let node = live(node);
            owners.extend(node.filter(|&node| is_instruction(dom, node)));
            owners.extend(style(node.and_then(|node| dom.parent(node))));
        },
        DomMutation::AttributeChanged {
            node,
            name,
            old_value,
        } if name.ns == Namespace::default() => {
            let old_value = old_value.as_deref();
            let decides = |&node: &D::NodeId| {
                let value = dom.attribute(node, &name.ns, &name.local);
                match name.local.as_str() {
                    "type" if is_style(dom, node) => value != old_value,
                    _ if !is_link(dom, node) => false,
                    "type" => is_css_type(value) != is_css_type(old_value),
                    "rel" => links_a_sheet(value) != links_a_sheet(old_value),
                    "href" => value != old_value,
                    "disabled" => value.is_some() != old_value.is_some(),
                    _ => false,
                }
            };
            owners.extend(live(node).filter(decides));
        },
        _ => {},
    }
    owners
}

/// Whether a link with this `rel` brings in a sheet that counts without being chosen.
pub fn links_a_sheet(rel: Option<&str>) -> bool {
    let names = |wanted: &str| {
        let mut words = rel.unwrap_or_default().split_ascii_whitespace();
        words.any(|word| word.eq_ignore_ascii_case(wanted))
    };
    names("stylesheet") && !names("alternate")
}

/// Whether the `type` of a link, if it has one, stands for CSS.
pub fn is_css_type(value: Option<&str>) -> bool {
    value.is_none_or(|value| {
        let essence = value.split(';').next().unwrap_or_default().trim();
        essence.is_empty() || essence.eq_ignore_ascii_case("text/css")
    })
}

/// Whether the node is a style element, of HTML or of a drawing.
pub fn is_style<D: LayoutDom>(dom: &D, node: D::NodeId) -> bool {
    is_named(dom, node, &[XHTML, SVG], "style")
}

fn is_link<D: LayoutDom>(dom: &D, node: D::NodeId) -> bool {
    is_named(dom, node, &[XHTML], "link")
}

fn is_named<D: LayoutDom>(dom: &D, node: D::NodeId, spaces: &[&str], local: &str) -> bool {
    dom.kind(node) == NodeKind::Element
        && dom
            .element_name(node)
            .is_some_and(|name| name.local.as_str() == local && spaces.contains(&name.ns.as_str()))
}

fn is_instruction<D: LayoutDom>(dom: &D, node: D::NodeId) -> bool {
    dom.kind(node) == NodeKind::ProcessingInstruction
        && dom.processing_instruction_target(node) == Some("xml-stylesheet")
}

/// Adds the owners among the nodes and in their trees, shadow trees included, in tree order.
fn collect_owners<D: LayoutDom>(dom: &D, nodes: Vec<D::NodeId>, owners: &mut Vec<D::NodeId>) {
    let mut waiting = nodes;
    waiting.reverse();
    while let Some(node) = waiting.pop() {
        if is_style(dom, node) || is_link(dom, node) || is_instruction(dom, node) {
            owners.push(node);
        }
        let first = waiting.len();
        waiting.extend(dom.dom_children(node));
        waiting.extend(dom.shadow_root(node));
        waiting[first..].reverse();
    }
}
