use super::format_number;
use super::property::{Transform, TransformFunction};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix2D {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

impl Matrix2D {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    pub const fn new(a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) -> Self {
        Self { a, b, c, d, e, f }
    }

    pub fn is_finite(self) -> bool {
        [self.a, self.b, self.c, self.d, self.e, self.f]
            .into_iter()
            .all(f32::is_finite)
    }

    pub fn multiply(self, other: Self) -> Self {
        Self {
            a: self.a * other.a + self.c * other.b,
            b: self.b * other.a + self.d * other.b,
            c: self.a * other.c + self.c * other.d,
            d: self.b * other.c + self.d * other.d,
            e: self.a * other.e + self.c * other.f + self.e,
            f: self.b * other.e + self.d * other.f + self.f,
        }
    }

    pub fn from_functions(
        functions: &[TransformFunction],
        em: f32,
        reference_box: (f32, f32),
    ) -> Option<Self> {
        Matrix3D::from_functions(functions, em, reference_box)?.to_matrix_2d()
    }
}

impl std::fmt::Display for Matrix2D {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "matrix({}, {}, {}, {}, {}, {})",
            format_number(self.a),
            format_number(self.b),
            format_number(self.c),
            format_number(self.d),
            format_number(self.e),
            format_number(self.f)
        )
    }
}

impl Transform {
    pub fn to_matrix(&self, em: f32, reference_box: (f32, f32)) -> Option<Matrix2D> {
        self.to_matrix_3d(em, reference_box)?.to_matrix_2d()
    }

    pub fn to_matrix_3d(&self, em: f32, reference_box: (f32, f32)) -> Option<Matrix3D> {
        match self {
            Self::None => None,
            Self::Functions(functions) => Matrix3D::from_functions(functions, em, reference_box),
        }
    }

    pub fn to_computed_css(&self, em: f32, reference_box: Option<(f32, f32)>) -> String {
        let matrix = match reference_box {
            Some(reference_box) => self.to_matrix_3d(em, reference_box),
            None => match self {
                Self::Functions(functions)
                    if !functions.iter().any(|function| function.has_percentage()) =>
                {
                    Matrix3D::from_functions(functions, em, (0.0, 0.0))
                },
                _ => None,
            },
        };
        matrix.map_or_else(|| self.to_string(), |matrix| matrix.to_string())
    }
}

impl Matrix3D {
    pub fn from_functions(
        functions: &[TransformFunction],
        em: f32,
        reference_box: (f32, f32),
    ) -> Option<Self> {
        let mut matrix = Self::IDENTITY;
        for function in functions {
            matrix = matrix.multiply(&function.to_matrix_3d(em, reference_box)?);
        }
        matrix.is_finite().then_some(matrix)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix3D(pub [f32; 16]);

impl Matrix3D {
    pub const IDENTITY: Self = Self([
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]);

    pub const fn at(&self, row: usize, column: usize) -> f32 {
        self.0[column * 4 + row]
    }

    fn set(&mut self, row: usize, column: usize, value: f32) {
        self.0[column * 4 + row] = value;
    }

    pub fn is_finite(&self) -> bool {
        self.0.iter().copied().all(f32::is_finite)
    }

    pub fn multiply(&self, other: &Self) -> Self {
        let mut out = Self([0.0; 16]);
        for column in 0..4 {
            for row in 0..4 {
                let mut sum = 0.0;
                for k in 0..4 {
                    sum += self.at(row, k) * other.at(k, column);
                }
                out.set(row, column, sum);
            }
        }
        out
    }

    pub const fn translation(x: f32, y: f32, z: f32) -> Self {
        let mut matrix = Self::IDENTITY;
        matrix.0[12] = x;
        matrix.0[13] = y;
        matrix.0[14] = z;
        matrix
    }

    pub const fn scaling(x: f32, y: f32, z: f32) -> Self {
        let mut matrix = Self::IDENTITY;
        matrix.0[0] = x;
        matrix.0[5] = y;
        matrix.0[10] = z;
        matrix
    }

    pub fn rotation(x: f32, y: f32, z: f32, angle: f32) -> Option<Self> {
        let length = (x * x + y * y + z * z).sqrt();
        if !length.is_finite() || length == 0.0 {
            return None;
        }
        let (x, y, z) = (x / length, y / length, z / length);
        let (sin, cos) = angle.sin_cos();
        if let Some(axis) = [
            (x, y, z) == (1.0, 0.0, 0.0),
            (x, y, z) == (0.0, 1.0, 0.0),
            (x, y, z) == (0.0, 0.0, 1.0),
        ]
        .into_iter()
        .position(|matched| matched)
        {
            let mut matrix = Self::IDENTITY;
            let (u, v) = [(1, 2), (2, 0), (0, 1)][axis];
            matrix.set(u, u, cos);
            matrix.set(v, v, cos);
            matrix.set(u, v, -sin);
            matrix.set(v, u, sin);
            return matrix.is_finite().then_some(matrix);
        }
        let t = 1.0 - cos;
        let mut matrix = Self::IDENTITY;
        matrix.set(0, 0, t * x * x + cos);
        matrix.set(0, 1, t * x * y - sin * z);
        matrix.set(0, 2, t * x * z + sin * y);
        matrix.set(1, 0, t * x * y + sin * z);
        matrix.set(1, 1, t * y * y + cos);
        matrix.set(1, 2, t * y * z - sin * x);
        matrix.set(2, 0, t * x * z - sin * y);
        matrix.set(2, 1, t * y * z + sin * x);
        matrix.set(2, 2, t * z * z + cos);
        matrix.is_finite().then_some(matrix)
    }

    pub fn perspective(depth: f32) -> Option<Self> {
        (depth.is_finite() && depth > 0.0).then(|| {
            let mut matrix = Self::IDENTITY;
            matrix.set(3, 2, -1.0 / depth);
            matrix
        })
    }

    pub fn is_affine(&self) -> bool {
        self.at(3, 0) == 0.0 && self.at(3, 1) == 0.0 && self.at(3, 2) == 0.0 && self.at(3, 3) == 1.0
    }

    pub fn is_2d(&self) -> bool {
        const PLANAR: [usize; 8] = [2, 3, 6, 7, 8, 9, 11, 14];
        PLANAR.into_iter().all(|index| self.0[index] == 0.0)
            && self.0[10] == 1.0
            && self.0[15] == 1.0
    }

    pub fn to_matrix_2d(&self) -> Option<Matrix2D> {
        self.is_2d().then(|| {
            Matrix2D::new(
                self.0[0], self.0[1], self.0[4], self.0[5], self.0[12], self.0[13],
            )
        })
    }

    pub fn to_affine_2d(&self) -> Matrix2D {
        Matrix2D::new(
            self.0[0], self.0[1], self.0[4], self.0[5], self.0[12], self.0[13],
        )
    }

    pub const fn origin_depth(&self) -> f32 {
        self.0[14]
    }

    pub const fn front_facing_z(&self) -> f32 {
        self.at(0, 0) * self.at(1, 1) - self.at(1, 0) * self.at(0, 1)
    }
}

impl From<Matrix2D> for Matrix3D {
    fn from(matrix: Matrix2D) -> Self {
        Self([
            matrix.a, matrix.b, 0.0, 0.0, matrix.c, matrix.d, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0,
            matrix.e, matrix.f, 0.0, 1.0,
        ])
    }
}

impl std::fmt::Display for Matrix3D {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.to_matrix_2d() {
            Some(matrix) => matrix.fmt(formatter),
            None => self.write_3d(formatter),
        }
    }
}

impl Matrix3D {
    pub(crate) fn write_3d(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("matrix3d(")?;
        for (index, value) in self.0.iter().enumerate() {
            if index > 0 {
                formatter.write_str(", ")?;
            }
            formatter.write_str(&format_number(*value))?;
        }
        formatter.write_str(")")
    }
}
