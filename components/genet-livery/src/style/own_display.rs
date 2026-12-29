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
        "button" => whole(own, Display::FLOW_ROOT),
        "input" | "meter" | "progress" | "select" | "textarea" => match own {
            Display::FLEX | Display::GRID => Display::FLOW_ROOT,
            Display::INLINE_FLEX | Display::INLINE_GRID => Display::INLINE_BLOCK,
            _ => whole(own, Display::INLINE_BLOCK),
        },
        _ => own,
    };
    (shown, (shown != own).then_some(own))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Adjustment {
    pub(super) computed: Display,
    pub(super) original: Display,
}

pub(super) fn adjust<D: LayoutDom>(
    dom: &D,
    id: D::NodeId,
    style: &mut ComputedValues,
    root: bool,
    item: bool,
    page: bool,
) -> Option<Adjustment> {
    let original = style.display;
    let positioned = matches!(style.position, Position::Absolute | Position::Fixed);
    let blockify = root || item || positioned || style.float != livery::values::Float::None;
    let computed = if root && original == Display::Contents {
        Display::BLOCK
    } else if blockify {
        original.blockified()
    } else {
        original
    };
    if positioned {
        style.float = livery::values::Float::None;
    }
    let (shown, own) = if page {
        settle(dom, id, computed)
    } else {
        (computed, None)
    };
    style.display = shown;
    (shown != original || own.is_some()).then_some(Adjustment {
        computed: own.unwrap_or(shown),
        original,
    })
}

fn whole(own: Display, table_part: Display) -> Display {
    match own {
        Display::INLINE | Display::INLINE_TABLE => Display::INLINE_BLOCK,
        Display::TABLE => Display::FLOW_ROOT,
        Display::Part(_) => table_part,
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
