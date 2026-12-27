use livery::values::Display;

use super::*;

/// What an element of a page behaves as when its own `display` can't apply to it. The second
/// value is the one that scripts still read.
pub(super) fn settle<D: LayoutDom>(
    dom: &D,
    id: D::NodeId,
    own: Display,
) -> (Display, Option<Display>) {
    let Some(name) = dom
        .element_name(id)
        .filter(|name| name.ns.as_str() == "http://www.w3.org/1999/xhtml")
    else {
        return (own, None);
    };
    let name = name.local.as_str();
    if own == Display::Contents && cannot_be_unboxed(name) {
        return (Display::None, None);
    }
    let shown = match name {
        "button" => whole(own, Display::FlowRoot),
        "input" | "meter" | "progress" | "select" | "textarea" => match own {
            Display::Flex | Display::Grid => Display::FlowRoot,
            Display::InlineGrid => Display::InlineBlock,
            _ => whole(own, Display::InlineBlock),
        },
        _ => own,
    };
    (shown, (shown != own).then_some(own))
}

fn whole(own: Display, table_part: Display) -> Display {
    match own {
        Display::Inline | Display::InlineTable => Display::InlineBlock,
        Display::Table => Display::FlowRoot,
        Display::TableRowGroup
        | Display::TableHeaderGroup
        | Display::TableFooterGroup
        | Display::TableRow
        | Display::TableCell
        | Display::TableColumnGroup
        | Display::TableColumn
        | Display::TableCaption => table_part,
        other => other,
    }
}

fn cannot_be_unboxed(name: &str) -> bool {
    matches!(
        name,
        "audio"
            | "br"
            | "canvas"
            | "embed"
            | "frame"
            | "frameset"
            | "iframe"
            | "img"
            | "input"
            | "meter"
            | "object"
            | "progress"
            | "select"
            | "textarea"
            | "video"
            | "wbr"
    )
}
