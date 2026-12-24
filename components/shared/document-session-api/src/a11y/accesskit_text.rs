use accesskit::{Node, Role};
use unicode_segmentation::UnicodeSegmentation;

use super::DocumentA11yNode;

/// The name, the description and the value. Text on its own is a value and has no label.
pub(super) fn text(access: &mut Node, node: &DocumentA11yNode) {
    let says_itself = matches!(access.role(), Role::Label | Role::TextRun);
    let value = match says_itself {
        true => node.value.as_deref().or(node.name.as_deref()),
        false => node.value.as_deref(),
    };
    if let Some(name) = node
        .name
        .as_deref()
        .filter(|_| access.role() != Role::Label)
    {
        access.set_label(name);
    }
    if let Some(description) = &node.description {
        access.set_description(description.as_str());
    }
    if access.role() == Role::TextRun {
        let text = value.unwrap_or("");
        access.set_character_lengths(lengths(text));
        access.set_value(text);
    } else if let Some(value) = value {
        access.set_value(value);
    }
}

fn lengths(text: &str) -> Vec<u8> {
    let mut lengths = Vec::new();
    for cluster in text.graphemes(true) {
        if let Ok(len) = u8::try_from(cluster.len()) {
            lengths.push(len);
        } else {
            lengths.extend(cluster.chars().map(|ch| ch.len_utf8() as u8));
        }
    }
    lengths
}
