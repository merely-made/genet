// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use accesskit::{Node, Role};
use unicode_segmentation::UnicodeSegmentation;

use super::DocumentA11yNode;

/// Lower the independent name, description and value after assigning the role.
/// Static text can arrive as a name alone. AccessKit reads a run through its
/// value even for a collapsed range, and indexes that value by UTF-8 lengths.
pub fn lower_accesskit_text(access: &mut Node, node: &DocumentA11yNode) {
    if let Some(name) = &node.name {
        access.set_label(name.clone());
    }
    if let Some(description) = &node.description {
        access.set_description(description.clone());
    }
    if access.role() == Role::TextRun {
        let text = node.value.as_deref().or(node.name.as_deref()).unwrap_or("");
        let mut lengths = Vec::new();
        for cluster in text.graphemes(true) {
            if let Ok(len) = u8::try_from(cluster.len()) {
                lengths.push(len);
            } else {
                // A combining sequence can exceed AccessKit's byte per length.
                // Split only that cluster, always at valid UTF-8 boundaries.
                lengths.extend(cluster.chars().map(|ch| ch.len_utf8() as u8));
            }
        }
        access.set_value(text);
        access.set_character_lengths(lengths);
    } else if let Some(value) = &node.value {
        access.set_value(value.clone());
    }
}
