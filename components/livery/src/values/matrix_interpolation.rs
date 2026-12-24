use std::f64::consts::{PI, TAU};

use super::{Matrix2D, Matrix3D};

type Row = [f64; 3];

fn mix(from: f64, to: f64, progress: f64) -> f64 {
    from + (to - from) * progress
}

fn mixed<const N: usize>(from: [f64; N], to: [f64; N], progress: f64) -> [f64; N] {
    std::array::from_fn(|part| mix(from[part], to[part], progress))
}

fn dot(one: Row, other: Row) -> f64 {
    one[0] * other[0] + one[1] * other[1] + one[2] * other[2]
}

fn cross(one: Row, other: Row) -> Row {
    [
        one[1] * other[2] - one[2] * other[1],
        one[2] * other[0] - one[0] * other[2],
        one[0] * other[1] - one[1] * other[0],
    ]
}

fn scaled(row: Row, factor: f64) -> Row {
    row.map(|part| part * factor)
}

fn plus(row: Row, other: Row, factor: f64) -> Row {
    std::array::from_fn(|part| row[part] + other[part] * factor)
}

fn normalized(row: Row) -> (f64, Row) {
    let length = dot(row, row).sqrt();
    (length, scaled(row, 1.0 / length))
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Quaternion(pub(crate) [f64; 4]);

impl Quaternion {
    pub(crate) fn slerp(self, to: Self, progress: f64) -> Self {
        let from = self.0;
        let mut to = to.0;
        let mut cosine = from.iter().zip(to).map(|(a, b)| a * b).sum::<f64>();
        if cosine < 0.0 {
            to = to.map(|part| -part);
            cosine = -cosine;
        }
        if cosine >= 1.0 {
            return self;
        }
        let turned = progress * cosine.acos();
        let ahead = turned.sin() / (1.0 - cosine * cosine).sqrt();
        let behind = turned.cos() - cosine * ahead;
        Self(std::array::from_fn(|part| {
            from[part] * behind + to[part] * ahead
        }))
    }

    fn of_rows([[xx, xy, xz], [yx, yy, yz], [zx, zy, zz]]: [Row; 3]) -> Self {
        let twice = |square: f64| (1.0 + square).max(0.0).sqrt() * 2.0;
        Self(if xx + yy + zz > 0.0 {
            let share = twice(xx + yy + zz);
            [
                (yz - zy) / share,
                (zx - xz) / share,
                (xy - yx) / share,
                share / 4.0,
            ]
        } else if xx >= yy && xx >= zz {
            let share = twice(xx - yy - zz);
            [
                share / 4.0,
                (xy + yx) / share,
                (xz + zx) / share,
                (yz - zy) / share,
            ]
        } else if yy >= zz {
            let share = twice(yy - xx - zz);
            [
                (xy + yx) / share,
                share / 4.0,
                (yz + zy) / share,
                (zx - xz) / share,
            ]
        } else {
            let share = twice(zz - xx - yy);
            [
                (xz + zx) / share,
                (yz + zy) / share,
                share / 4.0,
                (xy - yx) / share,
            ]
        })
    }

    fn rows(self) -> [Row; 3] {
        let [x, y, z, w] = self.0;
        [
            [
                1.0 - 2.0 * (y * y + z * z),
                2.0 * (x * y + z * w),
                2.0 * (x * z - y * w),
            ],
            [
                2.0 * (x * y - z * w),
                1.0 - 2.0 * (x * x + z * z),
                2.0 * (y * z + x * w),
            ],
            [
                2.0 * (x * z + y * w),
                2.0 * (y * z - x * w),
                1.0 - 2.0 * (x * x + y * y),
            ],
        ]
    }
}

#[derive(Clone, Copy, Debug)]
struct Decomposed3D {
    translate: [f64; 3],
    scale: [f64; 3],
    skew: [f64; 3],
    perspective: [f64; 4],
    turn: Quaternion,
}

impl Decomposed3D {
    fn of(matrix: &Matrix3D) -> Option<Self> {
        let depth = f64::from(matrix.0[15]);
        if depth == 0.0 {
            return None;
        }
        let cell = |row: usize, column: usize| f64::from(matrix.0[row * 4 + column]) / depth;
        let row = |row: usize| -> Row { std::array::from_fn(|column| cell(row, column)) };
        let mut rows = [row(0), row(1), row(2)];
        let translate = row(3);

        let adjugate = [
            cross(rows[1], rows[2]),
            cross(rows[2], rows[0]),
            cross(rows[0], rows[1]),
        ];
        let determinant = dot(rows[0], adjugate[0]);
        if determinant == 0.0 || !determinant.is_finite() {
            return None;
        }
        let pull: Row = std::array::from_fn(|column| {
            (0..3)
                .map(|row| cell(row, 3) * adjugate[row][column])
                .sum::<f64>()
                / determinant
        });
        let perspective = [pull[0], pull[1], pull[2], 1.0 - dot(translate, pull)];

        let mut scale = [0.0; 3];
        let mut skew = [0.0; 3];
        (scale[0], rows[0]) = normalized(rows[0]);
        skew[0] = dot(rows[0], rows[1]);
        (scale[1], rows[1]) = normalized(plus(rows[1], rows[0], -skew[0]));
        skew[0] /= scale[1];
        skew[1] = dot(rows[0], rows[2]);
        rows[2] = plus(rows[2], rows[0], -skew[1]);
        skew[2] = dot(rows[1], rows[2]);
        (scale[2], rows[2]) = normalized(plus(rows[2], rows[1], -skew[2]));
        skew[1] /= scale[2];
        skew[2] /= scale[2];
        if dot(rows[0], cross(rows[1], rows[2])) < 0.0 {
            scale = scaled(scale, -1.0);
            rows = rows.map(|row| scaled(row, -1.0));
        }
        Some(Self {
            translate,
            scale,
            skew,
            perspective,
            turn: Quaternion::of_rows(rows),
        })
    }

    fn towards(&self, to: &Self, progress: f64) -> Self {
        Self {
            translate: mixed(self.translate, to.translate, progress),
            scale: mixed(self.scale, to.scale, progress),
            skew: mixed(self.skew, to.skew, progress),
            perspective: mixed(self.perspective, to.perspective, progress),
            turn: self.turn.slerp(to.turn, progress),
        }
    }

    fn matrix(&self) -> Matrix3D {
        let [x, y, z] = self.turn.rows();
        let [xy, xz, yz] = self.skew;
        let rows = [
            scaled(x, self.scale[0]),
            scaled(plus(y, x, xy), self.scale[1]),
            scaled(plus(plus(z, y, yz), x, xz), self.scale[2]),
            self.translate,
        ];
        let [px, py, pz, own] = self.perspective;
        let mut cells = [0.0; 16];
        for (index, row) in rows.into_iter().enumerate() {
            let depth = dot(row, [px, py, pz]) + if index == 3 { own } else { 0.0 };
            for (column, value) in row.into_iter().chain([depth]).enumerate() {
                cells[index * 4 + column] = value as f32;
            }
        }
        Matrix3D(cells)
    }
}

impl Matrix3D {
    pub fn interpolate(&self, to: &Self, progress: f64) -> Option<Self> {
        if let Some((from, to)) = self.to_matrix_2d().zip(to.to_matrix_2d()) {
            return from.interpolate(to, progress).map(Self::from);
        }
        let matrix = Decomposed3D::of(self)?
            .towards(&Decomposed3D::of(to)?, progress)
            .matrix();
        matrix.is_finite().then_some(matrix)
    }
}

#[derive(Clone, Copy, Debug)]
struct Decomposed2D {
    translate: [f64; 2],
    scale: [f64; 2],
    skew: f64,
    angle: f64,
}

impl Decomposed2D {
    fn of(matrix: Matrix2D) -> Option<Self> {
        let [xx, xy, yx, yy] = [matrix.a, matrix.b, matrix.c, matrix.d].map(f64::from);
        let determinant = xx * yy - xy * yx;
        if determinant == 0.0 || !matrix.is_finite() {
            return None;
        }
        let mut flip = [1.0, 1.0];
        if determinant < 0.0 {
            flip[usize::from(xx >= yy)] = -1.0;
        }
        let (along, x) = normalized([xx * flip[0], xy * flip[0], 0.0]);
        let y = [yx * flip[1], yy * flip[1], 0.0];
        let skew = dot(x, y);
        let across = determinant.abs() / along;
        Some(Self {
            translate: [f64::from(matrix.e), f64::from(matrix.f)],
            scale: [along * flip[0], across * flip[1]],
            skew: skew / across,
            angle: x[1].atan2(x[0]),
        })
    }

    fn towards(mut self, mut to: Self, progress: f64) -> Self {
        if (self.scale[0] < 0.0 && to.scale[1] < 0.0) || (self.scale[1] < 0.0 && to.scale[0] < 0.0)
        {
            self.scale = self.scale.map(|scale| -scale);
            self.angle += if self.angle < 0.0 { PI } else { -PI };
        }
        for angle in [&mut self.angle, &mut to.angle] {
            if *angle == 0.0 {
                *angle = TAU;
            }
        }
        if (self.angle - to.angle).abs() > PI {
            if self.angle > to.angle {
                self.angle -= TAU;
            } else {
                to.angle -= TAU;
            }
        }
        Self {
            translate: mixed(self.translate, to.translate, progress),
            scale: mixed(self.scale, to.scale, progress),
            skew: mix(self.skew, to.skew, progress),
            angle: mix(self.angle, to.angle, progress),
        }
    }

    fn matrix(self) -> Matrix2D {
        let [along, across] = self.scale;
        let (sine, cosine) = self.angle.sin_cos();
        let cells = [
            cosine * along,
            sine * along,
            (self.skew * cosine - sine) * across,
            (self.skew * sine + cosine) * across,
            self.translate[0],
            self.translate[1],
        ];
        let [a, b, c, d, e, f] = cells.map(|cell| cell as f32);
        Matrix2D::new(a, b, c, d, e, f)
    }
}

impl Matrix2D {
    pub fn interpolate(self, to: Self, progress: f64) -> Option<Self> {
        let matrix = Decomposed2D::of(self)?
            .towards(Decomposed2D::of(to)?, progress)
            .matrix();
        matrix.is_finite().then_some(matrix)
    }
}

#[cfg(test)]
mod tests;
