/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use naga::{BinaryOperator, Expression, Literal, MathFunction, RelationalFunction, UnaryOperator};

use crate::ast::{Expr, TypeKind};
use crate::constructors::{ConstructorShape, numeric_constructor};

use super::{FoldResult, Folded, Folder};

impl Folder<'_> {
    pub(super) fn fold_call(&mut self, name: &str, args: &[Expr], result: TypeKind) -> FoldResult {
        let types = args
            .iter()
            .map(|arg| self.kind(arg))
            .collect::<FoldResult<Vec<_>>>()?;
        let mut values = args
            .iter()
            .map(|arg| self.fold(arg))
            .collect::<FoldResult<Vec<_>>>()?;
        if let Some((kind, shape)) = numeric_constructor(name, self.version) {
            return self.fold_constructor(kind, shape, &types, &values);
        }
        if let TypeKind::Struct(index) = result
            && self
                .structs
                .get(index as usize)
                .and_then(|decl| decl.name.as_deref())
                == Some(name)
        {
            return self.compose(result, values);
        }
        if !crate::check::is_constant_builtin(name, &types, self.version) {
            return Err(format!("`{name}` is not a constant built-in"));
        }
        if types.first() == Some(&TypeKind::Float)
            && super::super::geometric::needs_scalar_formula(name)
        {
            return self.fold_scalar_geometry(name, &values);
        }
        match (name, values.as_slice()) {
            ("all" | "any", &[argument]) => {
                let fun = if name == "all" {
                    RelationalFunction::All
                } else {
                    RelationalFunction::Any
                };
                return self.append(Expression::Relational { fun, argument });
            },
            ("not", &[expr]) => {
                return self.append(Expression::Unary {
                    op: UnaryOperator::LogicalNot,
                    expr,
                });
            },
            ("transpose", &[matrix]) => {
                let (columns, rows) = result
                    .matrix_dimensions()
                    .ok_or("expected transpose matrix")?;
                let mut components = Vec::with_capacity((columns * rows) as usize);
                for column in 0..columns {
                    for row in 0..rows {
                        let source_column = self.access(matrix, row)?;
                        components.push(self.access(source_column, column)?);
                    }
                }
                return self.compose_matrix(result, rows, &components);
            },
            ("matrixCompMult", &[left, right]) => {
                let Some((column_count, _)) = result.matrix_dimensions() else {
                    return Err("expected a matrix".into());
                };
                let mut columns = Vec::new();
                for index in 0..column_count {
                    let left = self.access(left, index)?;
                    let right = self.access(right, index)?;
                    columns.push(self.binary(BinaryOperator::Multiply, left, right)?);
                }
                return self.compose(result, columns);
            },
            (_, &[left, right]) => {
                if let Some(op) = relational_binary(name) {
                    return self.binary(op, left, right);
                }
            },
            _ => {},
        }
        if let Some(ConstructorShape::Vector { width, .. }) = ConstructorShape::of(result) {
            for (index, (value, ty)) in values.iter_mut().zip(&types).enumerate() {
                if *ty == TypeKind::Float
                    && (name == "mod" && index == 1
                        || super::super::should_splat_scalar_for_builtin(name, index))
                {
                    *value = self.compose(result, vec![*value; width as usize])?;
                }
            }
        }
        match (name, values.as_slice()) {
            ("mod", &[left, right]) => {
                let quotient = self.binary(BinaryOperator::Divide, left, right)?;
                let floor = self.math(MathFunction::Floor, &[quotient])?;
                let scaled = self.binary(BinaryOperator::Multiply, right, floor)?;
                return self.binary(BinaryOperator::Subtract, left, scaled);
            },
            _ => {},
        }
        let fun =
            math_function(name, values.len()).ok_or_else(|| format!("`{name}` is not folded"))?;
        self.math(fun, &values)
    }

    fn fold_scalar_geometry(&mut self, name: &str, values: &[Folded]) -> FoldResult {
        use BinaryOperator::{Add, Less, Multiply, Subtract};
        match (name, values) {
            ("dot", &[a, b]) => self.binary(Multiply, a, b),
            ("normalize", &[value]) => self.math(MathFunction::Sign, &[value]),
            ("faceforward", &[normal, incident, reference]) => {
                let dot = self.binary(Multiply, reference, incident)?;
                let zero = self.append(Expression::Literal(Literal::F32(0.0)))?;
                let below = self.binary(Less, dot, zero)?;
                if self.boolean(below)? {
                    Ok(normal)
                } else {
                    self.append(Expression::Unary {
                        op: UnaryOperator::Negate,
                        expr: normal,
                    })
                }
            },
            ("reflect", &[incident, normal]) => {
                let dot = self.binary(Multiply, normal, incident)?;
                let two = self.append(Expression::Literal(Literal::F32(2.0)))?;
                let twice_dot = self.binary(Multiply, two, dot)?;
                let correction = self.binary(Multiply, twice_dot, normal)?;
                self.binary(Subtract, incident, correction)
            },
            ("refract", &[incident, normal, eta]) => {
                let one = self.append(Expression::Literal(Literal::F32(1.0)))?;
                let zero = self.append(Expression::Literal(Literal::F32(0.0)))?;
                let dot = self.binary(Multiply, normal, incident)?;
                let dot_squared = self.binary(Multiply, dot, dot)?;
                let eta_squared = self.binary(Multiply, eta, eta)?;
                let complement = self.binary(Subtract, one, dot_squared)?;
                let product = self.binary(Multiply, eta_squared, complement)?;
                let discriminant = self.binary(Subtract, one, product)?;
                let internal = self.binary(Less, discriminant, zero)?;
                if self.boolean(internal)? {
                    return Ok(zero);
                }
                let root = self.math(MathFunction::Sqrt, &[discriminant])?;
                let eta_dot = self.binary(Multiply, eta, dot)?;
                let factor = self.binary(Add, eta_dot, root)?;
                let correction = self.binary(Multiply, factor, normal)?;
                let scaled_incident = self.binary(Multiply, eta, incident)?;
                self.binary(Subtract, scaled_incident, correction)
            },
            _ => Err(format!("invalid scalar overload of {name}")),
        }
    }

    fn math(&mut self, fun: MathFunction, args: &[Folded]) -> FoldResult {
        let arg = args.first().copied().ok_or("built-in requires arguments")?;
        self.append(Expression::Math {
            fun,
            arg,
            arg1: args.get(1).copied(),
            arg2: args.get(2).copied(),
            arg3: None,
        })
    }

    fn fold_constructor(
        &mut self,
        result: TypeKind,
        target: ConstructorShape,
        types: &[TypeKind],
        values: &[Folded],
    ) -> FoldResult {
        if !target.accepts(types) {
            return Err(format!("invalid arguments to {result:?} constructor"));
        }
        if let (&[source], &[value]) = (types, values) {
            if source == result {
                return Ok(value);
            }
            let shape = ConstructorShape::of(source).expect("checked constructor operand");
            match (target, shape) {
                (ConstructorShape::Vector { element, width }, ConstructorShape::Scalar(_)) => {
                    let scalar = self.convert(value, element)?;
                    return self.compose(result, vec![scalar; width as usize]);
                },
                (ConstructorShape::Matrix { .. }, ConstructorShape::Scalar(_)) => {
                    let scalar = self.convert(value, TypeKind::Float)?;
                    return self.reshape_matrix(result, scalar, None);
                },
                (ConstructorShape::Matrix { .. }, ConstructorShape::Matrix { columns, rows }) => {
                    let one = self.append(Expression::Literal(Literal::F32(1.0)))?;
                    return self.reshape_matrix(result, one, Some((value, columns, rows)));
                },
                _ => {},
            }
        }
        let needed = target.components() as usize;
        let mut components = Vec::with_capacity(needed);
        for (&kind, &value) in types.iter().zip(values) {
            let source = ConstructorShape::of(kind).expect("checked constructor operand");
            let take = source.components().min((needed - components.len()) as u32);
            for index in 0..take {
                let component = match source {
                    ConstructorShape::Scalar(_) => value,
                    ConstructorShape::Vector { .. } => self.access(value, index)?,
                    ConstructorShape::Matrix { rows, .. } => {
                        let column = self.access(value, index / rows)?;
                        self.access(column, index % rows)?
                    },
                };
                components.push(self.convert(component, target.element())?);
            }
        }
        match target {
            ConstructorShape::Scalar(_) => Ok(components[0]),
            ConstructorShape::Vector { .. } => self.compose(result, components),
            ConstructorShape::Matrix { rows, .. } => self.compose_matrix(result, rows, &components),
        }
    }

    fn convert(&mut self, value: Folded, to: TypeKind) -> FoldResult {
        use TypeKind::{Bool, Float, Int, Uint};
        let literal = match (self.literal(value)?, to) {
            (Literal::F32(value), Int) => Literal::I32(value as i32),
            (Literal::I32(value), Float) => Literal::F32(value as f32),
            (Literal::F32(value), Uint) => Literal::U32(value as u32),
            (Literal::U32(value), Float) => Literal::F32(value as f32),
            (Literal::I32(value), Uint) => Literal::U32(value as u32),
            (Literal::U32(value), Int) => Literal::I32(value as i32),
            (Literal::F32(value), Bool) => Literal::Bool(value != 0.0),
            (Literal::I32(value), Bool) => Literal::Bool(value != 0),
            (Literal::U32(value), Bool) => Literal::Bool(value != 0),
            (Literal::Bool(value), Int) => Literal::I32(i32::from(value)),
            (Literal::Bool(value), Uint) => Literal::U32(u32::from(value)),
            (Literal::Bool(value), Float) => Literal::F32(f32::from(u8::from(value))),
            _ => return Ok(value),
        };
        self.append(Expression::Literal(literal))
    }

    fn reshape_matrix(
        &mut self,
        result: TypeKind,
        diagonal: Folded,
        source: Option<(Folded, u32, u32)>,
    ) -> FoldResult {
        let zero = self.append(Expression::Literal(Literal::F32(0.0)))?;
        let (columns, rows) = result.matrix_dimensions().expect("matrix shape");
        let mut components = Vec::with_capacity((columns * rows) as usize);
        for column in 0..columns {
            for row in 0..rows {
                let value = match source {
                    Some((matrix, source_columns, source_rows))
                        if column < source_columns && row < source_rows =>
                    {
                        let column = self.access(matrix, column)?;
                        self.access(column, row)?
                    },
                    _ if column == row => diagonal,
                    _ => zero,
                };
                components.push(value);
            }
        }
        self.compose_matrix(result, rows, &components)
    }

    fn compose_matrix(
        &mut self,
        result: TypeKind,
        width: u32,
        components: &[Folded],
    ) -> FoldResult {
        let column_kind = result.matrix_column().expect("matrix column kind");
        let columns = components
            .chunks_exact(width as usize)
            .map(|column| self.compose(column_kind, column.to_vec()))
            .collect::<FoldResult<_>>()?;
        self.compose(result, columns)
    }
}

fn relational_binary(name: &str) -> Option<BinaryOperator> {
    use BinaryOperator::*;
    Some(match name {
        "lessThan" => Less,
        "lessThanEqual" => LessEqual,
        "greaterThan" => Greater,
        "greaterThanEqual" => GreaterEqual,
        "equal" => Equal,
        "notEqual" => NotEqual,
        _ => return None,
    })
}

fn math_function(name: &str, args: usize) -> Option<MathFunction> {
    use MathFunction::*;
    Some(match name {
        "abs" => Abs,
        "acos" => Acos,
        "asin" => Asin,
        "atan" if args == 2 => Atan2,
        "atan" => Atan,
        "ceil" => Ceil,
        "cos" => Cos,
        "clamp" => Clamp,
        "cross" => Cross,
        "degrees" => Degrees,
        "distance" => Distance,
        "dot" => Dot,
        "exp" => Exp,
        "exp2" => Exp2,
        "faceforward" => FaceForward,
        "floor" => Floor,
        "fract" => Fract,
        "inverse" => Inverse,
        "inversesqrt" => InverseSqrt,
        "length" => Length,
        "log" => Log,
        "log2" => Log2,
        "max" => Max,
        "min" => Min,
        "mix" => Mix,
        "normalize" => Normalize,
        "outerProduct" => Outer,
        "pow" => Pow,
        "radians" => Radians,
        "reflect" => Reflect,
        "refract" => Refract,
        "sign" => Sign,
        "sin" => Sin,
        "smoothstep" => SmoothStep,
        "sqrt" => Sqrt,
        "step" => Step,
        "tan" => Tan,
        _ => return None,
    })
}
