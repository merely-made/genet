// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Canvas path construction. The context's default path is built in device
//! space, each point transformed by the matrix current when it is added;
//! `Path2D` passes the identity and is transformed when used. Non-finite
//! arguments make a method do nothing.

use kurbo::{Affine, Arc, BezPath, PathEl, Point, Vec2};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// A method threw: `IndexSizeError` or `RangeError` in the bindings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathError {
    IndexSize,
    Range,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CanvasPath {
    path: BezPath,
    /// Device-space last point and subpath start, when a subpath exists.
    current: Option<(Point, Point)>,
}

fn finite(values: &[f64]) -> bool {
    values.iter().all(|v| v.is_finite())
}

/// Cubic-approximation tolerance in user units for a transform's scale.
fn tolerance(t: Affine) -> f64 {
    let scale = t.determinant().abs().sqrt();
    if scale.is_finite() && scale > 1e-9 {
        (0.01 / scale).max(1e-9)
    } else {
        0.01
    }
}

impl CanvasPath {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn bez(&self) -> &BezPath {
        &self.path
    }

    pub fn is_empty(&self) -> bool {
        self.path.elements().is_empty()
    }

    pub fn clear(&mut self) {
        self.path.truncate(0);
        self.current = None;
    }

    /// Append `other` (in its own space) under `t`, as `Path2D.addPath`.
    pub fn add_path(&mut self, other: &Self, t: Affine) {
        if !finite(&t.as_coeffs()) {
            return;
        }
        for el in other.path.elements() {
            self.path.push(t * *el);
        }
        if let Some((last, start)) = other.current {
            self.current = Some((t * last, t * start));
        }
    }

    pub fn move_to(&mut self, t: Affine, x: f64, y: f64) {
        if finite(&[x, y]) {
            self.move_device(t * Point::new(x, y));
        }
    }

    fn move_device(&mut self, p: Point) {
        self.path.move_to(p);
        self.current = Some((p, p));
    }

    /// Start a subpath at `p` if there is none.
    fn ensure(&mut self, p: Point) {
        if self.current.is_none() {
            self.move_device(p);
        }
    }

    fn line_device(&mut self, p: Point) {
        self.ensure(p);
        self.path.line_to(p);
        if let Some((last, _)) = &mut self.current {
            *last = p;
        }
    }

    pub fn line_to(&mut self, t: Affine, x: f64, y: f64) {
        if finite(&[x, y]) {
            self.line_device(t * Point::new(x, y));
        }
    }

    pub fn quad_to(&mut self, t: Affine, cx: f64, cy: f64, x: f64, y: f64) {
        if !finite(&[cx, cy, x, y]) {
            return;
        }
        let (c, p) = (t * Point::new(cx, cy), t * Point::new(x, y));
        self.ensure(c);
        self.path.quad_to(c, p);
        self.set_last(p);
    }

    pub fn bezier_to(&mut self, t: Affine, c: [f64; 6]) {
        if !finite(&c) {
            return;
        }
        let [c1, c2, p] = [0, 2, 4].map(|i| t * Point::new(c[i], c[i + 1]));
        self.ensure(c1);
        self.path.curve_to(c1, c2, p);
        self.set_last(p);
    }

    fn set_last(&mut self, p: Point) {
        if let Some((last, _)) = &mut self.current {
            *last = p;
        }
    }

    pub fn close(&mut self) {
        if let Some((_, start)) = self.current {
            self.path.close_path();
            // The next subpath starts where this one did.
            self.move_device(start);
        }
    }

    pub fn rect(&mut self, t: Affine, x: f64, y: f64, w: f64, h: f64) {
        if !finite(&[x, y, w, h]) {
            return;
        }
        self.move_device(t * Point::new(x, y));
        for (px, py) in [(x + w, y), (x + w, y + h), (x, y + h)] {
            self.line_device(t * Point::new(px, py));
        }
        self.close();
    }

    /// `arc`.
    ///
    /// # Errors
    /// `IndexSize` for a negative radius.
    pub fn arc(
        &mut self,
        t: Affine,
        center: (f64, f64),
        radius: f64,
        angles: (f64, f64),
        anticlockwise: bool,
    ) -> Result<(), PathError> {
        self.ellipse(t, center, (radius, radius), 0.0, angles, anticlockwise)
    }

    /// `ellipse`.
    ///
    /// # Errors
    /// `IndexSize` for a negative radius.
    pub fn ellipse(
        &mut self,
        t: Affine,
        (cx, cy): (f64, f64),
        (rx, ry): (f64, f64),
        rotation: f64,
        (start, end): (f64, f64),
        anticlockwise: bool,
    ) -> Result<(), PathError> {
        if !finite(&[cx, cy, rx, ry, rotation, start, end]) {
            return Ok(());
        }
        if rx < 0.0 || ry < 0.0 {
            return Err(PathError::IndexSize);
        }
        let sweep = sweep(start, end, anticlockwise);
        let arc = Arc::new((cx, cy), (rx, ry), start, sweep, rotation);
        self.line_device(t * arc_point(&arc, start));
        let tol = tolerance(t);
        let mut last = None;
        arc.to_cubic_beziers(tol, |c1, c2, p| {
            self.path.curve_to(t * c1, t * c2, t * p);
            last = Some(t * p);
        });
        if let Some(p) = last {
            self.set_last(p);
        }
        Ok(())
    }

    /// `arcTo`.
    ///
    /// # Errors
    /// `IndexSize` for a negative radius.
    pub fn arc_to(
        &mut self,
        t: Affine,
        (x1, y1): (f64, f64),
        (x2, y2): (f64, f64),
        radius: f64,
    ) -> Result<(), PathError> {
        if !finite(&[x1, y1, x2, y2, radius]) {
            return Ok(());
        }
        self.ensure(t * Point::new(x1, y1));
        if radius < 0.0 {
            return Err(PathError::IndexSize);
        }
        let Some((last, _)) = self.current else {
            return Ok(());
        };
        let det = t.determinant();
        let (p1, p2) = (Point::new(x1, y1), Point::new(x2, y2));
        if det == 0.0 || !det.is_finite() {
            self.line_device(t * p1);
            return Ok(());
        }
        let p0 = t.inverse() * last;
        let (a, b) = (p0 - p1, p2 - p1);
        let collinear = a.cross(b).abs() <= 1e-12 * a.hypot() * b.hypot();
        if p0 == p1 || p1 == p2 || radius == 0.0 || collinear {
            self.line_device(t * p1);
            return Ok(());
        }
        let (ua, ub) = (a.normalize(), b.normalize());
        let half = ua.dot(ub).clamp(-1.0, 1.0).acos() / 2.0;
        let along = radius / half.tan();
        let (t0, t1) = (p1 + ua * along, p1 + ub * along);
        let bisector = (ua + ub).normalize();
        let center = p1 + bisector * (radius / half.sin());
        let angle = |p: Point| (p.y - center.y).atan2(p.x - center.x);
        // Turning left from a to b in y-down space is anticlockwise.
        let anticlockwise = a.cross(b) > 0.0;
        self.line_device(t * t0);
        self.ellipse(
            t,
            (center.x, center.y),
            (radius, radius),
            0.0,
            (angle(t0), angle(t1)),
            anticlockwise,
        )
    }
}

impl CanvasPath {
    /// `roundRect`, with each radius as (x, y); a number radius is (n, n).
    ///
    /// # Errors
    /// `Range` for no radii, more than four, or a negative one.
    pub fn round_rect(
        &mut self,
        t: Affine,
        [mut x, mut y, mut w, mut h]: [f64; 4],
        radii: &[(f64, f64)],
    ) -> Result<(), PathError> {
        if !finite(&[x, y, w, h]) {
            return Ok(());
        }
        if !(1..=4).contains(&radii.len()) {
            return Err(PathError::Range);
        }
        let mut r = Vec::with_capacity(4);
        for &(rx, ry) in radii {
            if !finite(&[rx, ry]) {
                return Ok(());
            }
            if rx < 0.0 || ry < 0.0 {
                return Err(PathError::Range);
            }
            r.push(Vec2::new(rx, ry));
        }
        // Upper left, upper right, lower right, lower left.
        let [mut ul, mut ur, mut lr, mut ll] = match r[..] {
            [a] => [a; 4],
            [a, b] => [a, b, a, b],
            [a, b, c] => [a, b, c, b],
            [a, b, c, d] => [a, b, c, d],
            _ => unreachable!("length checked"),
        };
        if w < 0.0 {
            x += w;
            w = -w;
            (ul, ur, ll, lr) = (ur, ul, lr, ll);
        }
        if h < 0.0 {
            y += h;
            h = -h;
            (ul, ll, ur, lr) = (ll, ul, lr, ur);
        }
        let sums = [
            (w, ul.x + ur.x),
            (h, ur.y + lr.y),
            (w, lr.x + ll.x),
            (h, ul.y + ll.y),
        ];
        let scale = sums
            .iter()
            .filter(|(_, sum)| *sum > 0.0)
            .map(|(side, sum)| side / sum)
            .fold(1.0f64, f64::min);
        for corner in [&mut ul, &mut ur, &mut lr, &mut ll] {
            *corner *= scale;
        }
        self.move_device(t * Point::new(x + ul.x, y));
        let corners = [
            ((x + w - ur.x, y), (x + w - ur.x, y + ur.y), ur, -FRAC_PI_2),
            ((x + w, y + h - lr.y), (x + w - lr.x, y + h - lr.y), lr, 0.0),
            ((x + ll.x, y + h), (x + ll.x, y + h - ll.y), ll, FRAC_PI_2),
            ((x, y + ul.y), (x + ul.x, y + ul.y), ul, PI),
        ];
        let tol = tolerance(t);
        for ((lx, ly), center, radius, start) in corners {
            self.line_device(t * Point::new(lx, ly));
            let arc = Arc::new(center, radius, start, FRAC_PI_2, 0.0);
            arc.to_cubic_beziers(tol, |c1, c2, p| self.path.curve_to(t * c1, t * c2, t * p));
            self.set_last(t * arc_point(&arc, start + FRAC_PI_2));
        }
        self.close();
        self.move_device(t * Point::new(x, y));
        Ok(())
    }
}

/// The signed sweep from `start` to `end`: a whole turn once the requested
/// direction covers 2π, otherwise the remainder in that direction.
fn sweep(start: f64, end: f64, anticlockwise: bool) -> f64 {
    if !anticlockwise && end - start >= TAU {
        TAU
    } else if anticlockwise && start - end >= TAU {
        -TAU
    } else if anticlockwise {
        -(start - end).rem_euclid(TAU)
    } else {
        (end - start).rem_euclid(TAU)
    }
}

fn arc_point(arc: &Arc, angle: f64) -> Point {
    let local = Vec2::new(arc.radii.x * angle.cos(), arc.radii.y * angle.sin());
    arc.center + (Affine::rotate(arc.x_rotation) * local.to_point()).to_vec2()
}

/// Whether `point` (device space) is in the fill of `path`. Subpaths close
/// implicitly and points on an edge are inside.
pub fn fill_contains(path: &BezPath, rule: crate::keywords::FillRule, point: Point) -> bool {
    use kurbo::Shape;
    if !finite(&[point.x, point.y]) {
        return false;
    }
    let closed = closed_subpaths(path);
    let winding = closed.winding(point);
    let inside = match rule {
        crate::keywords::FillRule::NonZero => winding != 0,
        crate::keywords::FillRule::EvenOdd => winding % 2 != 0,
    };
    inside || on_edge(&closed, point)
}

/// Whether `point` is in the stroke of a device-space `path` stroked in the
/// user space of `t`.
pub fn stroke_contains(path: &BezPath, stroke: &kurbo::Stroke, t: Affine, point: Point) -> bool {
    use kurbo::Shape;
    let det = t.determinant();
    if !finite(&[point.x, point.y]) || det == 0.0 || !det.is_finite() {
        return false;
    }
    let inverse = t.inverse();
    let outline = kurbo::stroke(
        (inverse * path.clone()).elements().iter().copied(),
        stroke,
        &kurbo::StrokeOpts::default(),
        0.01,
    );
    let user = inverse * point;
    outline.winding(user) != 0 || on_edge(&outline, user)
}

fn closed_subpaths(path: &BezPath) -> BezPath {
    let mut out = BezPath::new();
    let mut open = false;
    for el in path.elements() {
        match el {
            PathEl::MoveTo(_) => {
                if open {
                    out.close_path();
                }
                open = false;
            },
            PathEl::ClosePath => open = false,
            _ => open = true,
        }
        out.push(*el);
    }
    if open {
        out.close_path();
    }
    out
}

fn on_edge(path: &BezPath, point: Point) -> bool {
    use kurbo::ParamCurveNearest;
    path.segments()
        .any(|segment| segment.nearest(point, 1e-9).distance_sq <= 1e-12)
}
