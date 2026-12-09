// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Resolved values of a laid-out grid's track lists.

use std::fmt::Write as _;

use buckram::GridAxisGeometry;

/// The resolved value of `grid-template-columns` or `-rows` on a grid
/// container: every track as a length, implicit ones included, with the
/// explicit line names (css-grid-2 section 7.2.6). No tracks is `none`.
pub(crate) fn resolved_track_list(axis: &GridAxisGeometry) -> String {
    if axis.sizes.is_empty() {
        return "none".to_owned();
    }
    let mut text = String::new();
    for line in 0..=axis.sizes.len() {
        let names = axis.names(line);
        if !names.is_empty() {
            separate(&mut text);
            text.push('[');
            for (index, name) in names.iter().enumerate() {
                if index > 0 {
                    text.push(' ');
                }
                let _ = cssparser::serialize_identifier(name, &mut text);
            }
            text.push(']');
        }
        if let Some(size) = axis.sizes.get(line) {
            separate(&mut text);
            let size = if size.is_finite() { size.max(0.0) } else { 0.0 };
            let _ = write!(text, "{}", super::used_px(size));
        }
    }
    text
}

fn separate(text: &mut String) {
    if !text.is_empty() {
        text.push(' ');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axis(sizes: &[f32], names: &[&[&str]]) -> GridAxisGeometry {
        GridAxisGeometry {
            sizes: sizes.into(),
            line_names: names
                .iter()
                .map(|line| line.iter().map(|name| (*name).into()).collect())
                .collect(),
        }
    }

    #[test]
    fn track_lists_interleave_names_and_sizes() {
        assert_eq!(resolved_track_list(&axis(&[], &[])), "none");
        assert_eq!(
            resolved_track_list(&axis(&[10.0, 1.0, 2.5], &[&[], &["a", "b"], &[], &["c"]])),
            "10px [a b] 1px 2.5px [c]"
        );
        assert_eq!(
            resolved_track_list(&axis(&[0.0, 100.0 / 3.0], &[&["x"]])),
            "[x] 0px 33.3333px"
        );
    }

    #[test]
    fn names_are_escaped_and_odd_sizes_are_zero() {
        assert_eq!(
            resolved_track_list(&axis(&[f32::NAN, -1.0], &[&["1a"]])),
            "[\\31 a] 0px 0px"
        );
    }
}
