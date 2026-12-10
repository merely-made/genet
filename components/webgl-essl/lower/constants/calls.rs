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
        if !crate::check::is_constant_builtin(name, &types) {
            return Err(format!("`{name}` is not a constant built-in"));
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
            ("matrixCompMult", &[left, right]) => {
                let Some(ConstructorShape::Matrix(width)) = ConstructorShape::of(result) else {
                    return Err("expected a matrix".into());
                };
                let mut columns = Vec::new();
                for index in 0..width {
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
            ("dot", &[left, right]) if types[0] == TypeKind::Float => {
                return self.binary(BinaryOperator::Multiply, left, right);
            },
            _ => {},
        }
        let fun =
            math_function(name, values.len()).ok_or_else(|| format!("`{name}` is not folded"))?;
        self.math(fun, &values)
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
                (ConstructorShape::Matrix(width), ConstructorShape::Scalar(_)) => {
                    let scalar = self.convert(value, TypeKind::Float)?;
                    return self.reshape_matrix(result, width, scalar, None);
                },
                (ConstructorShape::Matrix(width), ConstructorShape::Matrix(source_width)) => {
                    let one = self.append(Expression::Literal(Literal::F32(1.0)))?;
                    return self.reshape_matrix(result, width, one, Some((value, source_width)));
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
                    ConstructorShape::Matrix(width) => {
                        let column = self.access(value, index / width)?;
                        self.access(column, index % width)?
                    },
                };
                components.push(self.convert(component, target.element())?);
            }
        }
        match target {
            ConstructorShape::Scalar(_) => Ok(components[0]),
            ConstructorShape::Vector { .. } => self.compose(result, components),
            ConstructorShape::Matrix(width) => self.compose_matrix(result, width, &components),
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
        width: u32,
        diagonal: Folded,
        source: Option<(Folded, u32)>,
    ) -> FoldResult {
        let zero = self.append(Expression::Literal(Literal::F32(0.0)))?;
        let mut components = Vec::with_capacity((width * width) as usize);
        for column in 0..width {
            for row in 0..width {
                let value = match source {
                    Some((matrix, source_width)) if column < source_width && row < source_width => {
                        let column = self.access(matrix, column)?;
                        self.access(column, row)?
                    },
                    _ if column == row => diagonal,
                    _ => zero,
                };
                components.push(value);
            }
        }
        self.compose_matrix(result, width, &components)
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
        "transpose" => Transpose,
        _ => return None,
    })
}
