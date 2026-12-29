use std::hash::Hash;

use buckram::BoxId;
use livery::values::Size;

use crate::{StylePlane, box_tree::GeneratedBoxTree};

pub(crate) fn has_percentage_heights<Id>(
    boxes: &GeneratedBoxTree<Id>,
    styles: &StylePlane<Id>,
    cell: BoxId,
) -> bool
where
    Id: Copy + Eq + Hash,
{
    let mut stack = boxes[cell].children().to_vec();
    while let Some(box_id) = stack.pop() {
        if let Some(style) = styles.of_box(&boxes[box_id])
            && [style.height, style.min_height, style.max_height]
                .iter()
                .any(|size| match size {
                    Size::Value(value) => value.has_percentage(),
                    size => *size == Size::Stretch,
                })
        {
            return true;
        }
        stack.extend_from_slice(boxes[box_id].children());
    }
    false
}
