// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

#[derive(Clone, Copy)]
pub(super) struct BlitRect {
    pub scissor: [u32; 4],
    pub source_center: [f32; 2],
    pub step: [f32; 2],
}

impl BlitRect {
    pub fn clipped(
        source: [i32; 4],
        destination: [i32; 4],
        ((source_width, source_height), source_image_rows): ((u32, u32), bool),
        ((_, destination_height), destination_image_rows): ((u32, u32), bool),
        [sx, sy, width, height]: [u32; 4],
    ) -> Option<Self> {
        let [src_x0, src_y0, src_x1, src_y1] =
            physical_rect(source, source_height, source_image_rows);
        let [dst_x0, dst_y0, dst_x1, dst_y1] =
            physical_rect(destination, destination_height, destination_image_rows);
        let x = clip_axis([src_x0, src_x1], [dst_x0, dst_x1], source_width, sx, width)?;
        let y = clip_axis(
            [src_y0, src_y1],
            [dst_y0, dst_y1],
            source_height,
            sy,
            height,
        )?;
        Some(Self {
            scissor: [x.start, y.start, x.len, y.len],
            source_center: [x.center, y.center],
            step: [x.step, y.step],
        })
    }
}

fn physical_rect(rect: [i32; 4], height: u32, image_rows: bool) -> [i64; 4] {
    let [x0, mut y0, x1, mut y1] = rect.map(i64::from);
    if !image_rows {
        (y0, y1) = (i64::from(height) - y0, i64::from(height) - y1);
    }
    [x0, y0, x1, y1]
}

struct Axis {
    start: u32,
    len: u32,
    center: f32,
    step: f32,
}

fn clip_axis(
    [mut s0, mut s1]: [i64; 2],
    [mut d0, mut d1]: [i64; 2],
    source_size: u32,
    scissor_start: u32,
    scissor_len: u32,
) -> Option<Axis> {
    if s0 == s1 || d0 == d1 {
        return None;
    }
    if d0 > d1 {
        (s0, s1, d0, d1) = (s1, s0, d1, d0);
    }
    let first = d0.max(i64::from(scissor_start));
    let end = d1.min(i64::from(scissor_start) + i64::from(scissor_len));
    if first >= end {
        return None;
    }

    // Clip transformed pixel centers exactly, even with reversed or extreme endpoints.
    // Using the original affine map is essential when clipping either framebuffer.
    let denominator = 2 * i128::from(d1 - d0);
    let distance = i128::from(s1 - s0);
    let source_at =
        |dest: i64| i128::from(s0) * denominator + i128::from(2 * (dest - d0) + 1) * distance;
    let boundary = i128::from(source_size) * denominator;
    let (start, stop) = if distance > 0 {
        (
            first_where(first, end, |p| source_at(p) >= 0),
            first_where(first, end, |p| source_at(p) >= boundary),
        )
    } else {
        (
            first_where(first, end, |p| source_at(p) < boundary),
            first_where(first, end, |p| source_at(p) < 0),
        )
    };
    (start < stop).then(|| Axis {
        start: start as u32,
        len: (stop - start) as u32,
        center: (source_at(start) as f64 / denominator as f64) as f32,
        step: (2.0 * distance as f64 / denominator as f64) as f32,
    })
}

fn first_where(mut lo: i64, mut hi: i64, test: impl Fn(i64) -> bool) -> i64 {
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if test(mid) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blit_clips_source_and_scissor_without_remapping_scale_or_y() {
        let rect = BlitRect::clipped(
            [-2, 0, 2, 4],
            [0, 0, 8, 4],
            ((4, 4), true),
            ((8, 4), false),
            [1, 1, 6, 3],
        )
        .unwrap();
        assert_eq!(rect.scissor, [4, 1, 3, 3]);
        assert_eq!(rect.source_center, [0.25, 2.5]);
        assert_eq!(rect.step, [0.5, -1.0]);
    }

    #[test]
    fn blit_extreme_reversed_endpoints_are_clipped_before_gpu() {
        let rect = BlitRect::clipped(
            [i32::MAX, i32::MIN, i32::MIN, i32::MAX],
            [i32::MIN, i32::MIN, i32::MAX, i32::MAX],
            ((32, 32), true),
            ((32, 32), true),
            [0, 0, 32, 32],
        );
        assert!(rect.is_none());
    }
}
