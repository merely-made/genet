/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! ESSL token kinds. Spike coverage: the keyword set the canonical triangle
//! shaders plus their immediate corpus (uniform / varying / binary `*`)
//! exercise. Adding a keyword is one row in [`Keyword`] + one arm in the
//! lexer's keyword recognizer.

use crate::span::Span;

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Ident(String),
    IntLit(i64),
    UintLit(u32),
    FloatLit(f64),
    Keyword(Keyword),
    Punct(Punct),
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub enum Keyword {
    // Storage qualifiers
    Attribute,
    Uniform,
    Varying,
    Invariant,
    Const,
    // ESSL 3.00 storage / interpolation qualifiers
    Layout,
    In,
    Out,
    InOut,
    Centroid,
    Flat,
    Smooth,
    // Precision qualifiers
    Precision,
    Lowp,
    Mediump,
    Highp,
    // Type specifiers
    Void,
    Bool,
    Int,
    Uint,
    Float,
    Vec2,
    Vec3,
    Vec4,
    Bvec2,
    Bvec3,
    Bvec4,
    Ivec2,
    Ivec3,
    Ivec4,
    Uvec2,
    Uvec3,
    Uvec4,
    Mat2,
    Mat3,
    Mat4,
    Mat2x3,
    Mat2x4,
    Mat3x2,
    Mat3x4,
    Mat4x2,
    Mat4x3,
    Sampler2D,
    SamplerCube,
    Sampler3D,
    Sampler2DArray,
    ISampler2D,
    ISamplerCube,
    ISampler3D,
    ISampler2DArray,
    USampler2D,
    USamplerCube,
    USampler3D,
    USampler2DArray,
    Sampler2DShadow,
    SamplerCubeShadow,
    Sampler2DArrayShadow,
    // Booleans
    True,
    False,
    // Control flow (parsed even when unused by the canonical shaders, so the
    // grammar surface stays consistent across the WebGL 1 corpus)
    If,
    Else,
    For,
    While,
    Do,
    Return,
    Break,
    Continue,
    Discard,
    Struct,
    // ESSL 3.00 control flow
    Switch,
    Case,
    Default,
}

impl Keyword {
    pub(crate) fn from_word_for_version(word: &str, version: u32) -> Option<Self> {
        let keyword = Self::from_word(word)?;
        if version < 300
            && (matches!(
                keyword,
                Self::Layout
                    | Self::Uint
                    | Self::Uvec2
                    | Self::Uvec3
                    | Self::Uvec4
                    | Self::Mat2x3
                    | Self::Mat2x4
                    | Self::Mat3x2
                    | Self::Mat3x4
                    | Self::Mat4x2
                    | Self::Mat4x3
                    | Self::Sampler3D
                    | Self::Sampler2DArray
                    | Self::ISampler2D
                    | Self::ISamplerCube
                    | Self::ISampler3D
                    | Self::ISampler2DArray
                    | Self::USampler2D
                    | Self::USamplerCube
                    | Self::USampler3D
                    | Self::USampler2DArray
                    | Self::Sampler2DShadow
                    | Self::SamplerCubeShadow
                    | Self::Sampler2DArrayShadow
            ) || matches!(word, "mat2x2" | "mat3x3" | "mat4x4"))
        {
            return None;
        }
        Some(keyword)
    }

    pub fn from_word(s: &str) -> Option<Self> {
        use Keyword::*;
        Some(match s {
            "attribute" => Attribute,
            "uniform" => Uniform,
            "varying" => Varying,
            "invariant" => Invariant,
            "const" => Const,
            "layout" => Layout,
            "in" => In,
            "out" => Out,
            "inout" => InOut,
            "centroid" => Centroid,
            "flat" => Flat,
            "smooth" => Smooth,
            "precision" => Precision,
            "lowp" => Lowp,
            "mediump" => Mediump,
            "highp" => Highp,
            "void" => Void,
            "bool" => Bool,
            "int" => Int,
            "uint" => Uint,
            "float" => Float,
            "vec2" => Vec2,
            "vec3" => Vec3,
            "vec4" => Vec4,
            "bvec2" => Bvec2,
            "bvec3" => Bvec3,
            "bvec4" => Bvec4,
            "ivec2" => Ivec2,
            "ivec3" => Ivec3,
            "ivec4" => Ivec4,
            "uvec2" => Uvec2,
            "uvec3" => Uvec3,
            "uvec4" => Uvec4,
            "mat2" | "mat2x2" => Mat2,
            "mat3" | "mat3x3" => Mat3,
            "mat4" | "mat4x4" => Mat4,
            "mat2x3" => Mat2x3,
            "mat2x4" => Mat2x4,
            "mat3x2" => Mat3x2,
            "mat3x4" => Mat3x4,
            "mat4x2" => Mat4x2,
            "mat4x3" => Mat4x3,
            "sampler2D" => Sampler2D,
            "samplerCube" => SamplerCube,
            "sampler3D" => Sampler3D,
            "sampler2DArray" => Sampler2DArray,
            "isampler2D" => ISampler2D,
            "isamplerCube" => ISamplerCube,
            "isampler3D" => ISampler3D,
            "isampler2DArray" => ISampler2DArray,
            "usampler2D" => USampler2D,
            "usamplerCube" => USamplerCube,
            "usampler3D" => USampler3D,
            "usampler2DArray" => USampler2DArray,
            "sampler2DShadow" => Sampler2DShadow,
            "samplerCubeShadow" => SamplerCubeShadow,
            "sampler2DArrayShadow" => Sampler2DArrayShadow,
            "true" => True,
            "false" => False,
            "if" => If,
            "else" => Else,
            "for" => For,
            "while" => While,
            "do" => Do,
            "return" => Return,
            "break" => Break,
            "continue" => Continue,
            "discard" => Discard,
            "struct" => Struct,
            "switch" => Switch,
            "case" => Case,
            "default" => Default,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Punct {
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Semi,
    Dot,
    // Assignment
    Assign,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    // Arithmetic
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    // Comparison
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    // Logical
    AndAnd,
    CaretCaret,
    OrOr,
    Bang,
    // Bitwise / shift (ESSL 3.00; tokenized but the spike parser rejects
    // them as Unsupported until the corpus needs them)
    Amp,
    Pipe,
    Caret,
    Tilde,
    Shl,
    Shr,
    // Ternary
    Question,
    Colon,
    // Increment/decrement
    PlusPlus,
    MinusMinus,
}

impl TokenKind {
    /// One-line label for diagnostics ("identifier `foo`", "`;`", "int literal").
    pub fn label(&self) -> String {
        match self {
            TokenKind::Ident(s) => format!("identifier `{s}`"),
            TokenKind::IntLit(_) => "int literal".into(),
            TokenKind::UintLit(_) => "uint literal".into(),
            TokenKind::FloatLit(_) => "float literal".into(),
            TokenKind::Keyword(k) => format!("keyword `{k:?}`"),
            TokenKind::Punct(p) => format!("`{p:?}`"),
        }
    }
}
