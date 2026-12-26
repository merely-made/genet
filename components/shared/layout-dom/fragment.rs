use super::{LayoutDom, NodeKind};

/// The element that a fragment points to: the one with that `id`, or else the first `a` with that
/// `name`.
pub fn fragment_target<D: LayoutDom>(dom: &D, fragment: &str) -> Option<D::NodeId> {
    element_named(dom, fragment).or_else(|| element_named(dom, &percent_decoded(fragment)?))
}

fn element_named<D: LayoutDom>(dom: &D, name: &str) -> Option<D::NodeId> {
    let mut anchor = None;
    let mut waiting = vec![dom.document()];
    while let Some(id) = waiting.pop() {
        if dom.kind(id) == NodeKind::Element {
            let has = |local: &str| {
                dom.attributes(id).any(|attribute| {
                    attribute.name.ns.is_empty()
                        && attribute.name.local.as_str() == local
                        && attribute.value == name
                })
            };
            if has("id") {
                return Some(id);
            }
            let is_anchor = || dom.element_name(id).is_some_and(|name| &*name.local == "a");
            if anchor.is_none() && is_anchor() && has("name") {
                anchor = Some(id);
            }
        }
        let from = waiting.len();
        waiting.extend(dom.dom_children(id));
        waiting[from..].reverse();
    }
    anchor
}

fn percent_decoded(text: &str) -> Option<String> {
    let source = text.as_bytes();
    let digit = |index: usize| {
        let digit = char::from(*source.get(index)?).to_digit(16)?;
        u8::try_from(digit).ok()
    };
    let mut bytes = Vec::with_capacity(source.len());
    let mut index = 0;
    while let Some(&byte) = source.get(index) {
        match (byte, digit(index + 1), digit(index + 2)) {
            (b'%', Some(high), Some(low)) => {
                bytes.push((high << 4) | low);
                index += 3;
            },
            _ => {
                bytes.push(byte);
                index += 1;
            },
        }
    }
    (bytes != source).then(|| String::from_utf8_lossy(&bytes).into_owned())
}
