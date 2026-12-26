use super::*;

/// Where an inline element is that has nothing on any line: at its place in the text, without
/// a width.
pub(super) fn piece<Id>(
    boxes: &GeneratedBoxTree<Id>,
    text_frame: &TextFrame<Id>,
    box_id: BoxId,
) -> Option<Fragment>
where
    Id: Copy + Eq + Hash,
{
    let is_plain_inline = |css_box: &buckram::CssBox<Id>| {
        matches!(css_box.origin, buckram::BoxOrigin::Element(_))
            && css_box.display.outside == Some(DisplayOutside::Inline)
            && css_box.display.inside == Some(DisplayInside::Flow)
            && !css_box.replaced
    };
    let mut open = vec![box_id];
    while let Some(id) = open.pop() {
        let css_box = &boxes[id];
        if !is_plain_inline(css_box) {
            continue;
        }
        let pieces = boxes
            .origin_node(id)
            .and_then(|node| text_frame.inline_fragments(node));
        if let Some(first) = pieces.and_then(<[_]>::first) {
            return Some(*first);
        }
        open.extend(css_box.children().iter().rev().copied());
    }
    None
}
