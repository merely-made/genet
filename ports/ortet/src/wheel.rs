// SPDX-License-Identifier: MPL-2.0

/// Convert the DOM WheelEvent deltaMode to the logical units used by scroll_at.
pub(crate) fn css_wheel_delta(
    mode: u32,
    dx: f32,
    dy: f32,
    line_pixels: f32,
    viewport_width: u32,
    viewport_height: u32,
) -> (f32, f32) {
    match mode {
        0 => (dx, dy),
        1 => (dx * line_pixels, dy * line_pixels),
        2 => (dx * viewport_width as f32, dy * viewport_height as f32),
        _ => (0.0, 0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_lines_and_pages_use_css_coordinates() {
        let delta = |mode, line| css_wheel_delta(mode, -0.5, 2.0, line, 800, 600);
        assert_eq!(delta(0, 16.0), (-0.5, 2.0));
        assert_eq!(delta(1, 16.0), (-8.0, 32.0));
        assert_eq!(delta(1, 24.0), (-12.0, 48.0));
        assert_eq!(delta(2, 24.0), (-400.0, 1200.0));
        assert_eq!(delta(3, 16.0), (0.0, 0.0));
    }
}
