/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use super::TypeKind;
use crate::token::Keyword;

#[derive(Debug, Clone, Copy, Eq, Hash, PartialEq)]
pub enum SamplerDimension {
    D2,
    Cube,
    D3,
    D2Array,
}

#[derive(Debug, Clone, Copy, Eq, Hash, PartialEq)]
pub enum SamplerClass {
    Float,
    Sint,
    Uint,
    Depth,
}

#[derive(Debug, Clone, Copy, Eq, Hash, PartialEq)]
pub struct SamplerType {
    pub dimension: SamplerDimension,
    pub class: SamplerClass,
}

impl TypeKind {
    pub(super) fn from_sampler_keyword(keyword: Keyword) -> Option<Self> {
        Some(match keyword {
            Keyword::Sampler2D => Self::Sampler2D,
            Keyword::SamplerCube => Self::SamplerCube,
            Keyword::Sampler3D => Self::Sampler3D,
            Keyword::Sampler2DArray => Self::Sampler2DArray,
            Keyword::ISampler2D => Self::ISampler2D,
            Keyword::ISamplerCube => Self::ISamplerCube,
            Keyword::ISampler3D => Self::ISampler3D,
            Keyword::ISampler2DArray => Self::ISampler2DArray,
            Keyword::USampler2D => Self::USampler2D,
            Keyword::USamplerCube => Self::USamplerCube,
            Keyword::USampler3D => Self::USampler3D,
            Keyword::USampler2DArray => Self::USampler2DArray,
            Keyword::Sampler2DShadow => Self::Sampler2DShadow,
            Keyword::SamplerCubeShadow => Self::SamplerCubeShadow,
            Keyword::Sampler2DArrayShadow => Self::Sampler2DArrayShadow,
            _ => return None,
        })
    }

    /// The dimension and sampled component class of an opaque ESSL type.
    pub fn sampler_type(self) -> Option<SamplerType> {
        use SamplerClass::{Depth, Float, Sint, Uint};
        use SamplerDimension::{Cube, D2, D2Array, D3};
        use TypeKind::*;
        let (dimension, class) = match self {
            Sampler2D => (D2, Float),
            SamplerCube => (Cube, Float),
            Sampler3D => (D3, Float),
            Sampler2DArray => (D2Array, Float),
            ISampler2D => (D2, Sint),
            ISamplerCube => (Cube, Sint),
            ISampler3D => (D3, Sint),
            ISampler2DArray => (D2Array, Sint),
            USampler2D => (D2, Uint),
            USamplerCube => (Cube, Uint),
            USampler3D => (D3, Uint),
            USampler2DArray => (D2Array, Uint),
            Sampler2DShadow => (D2, Depth),
            SamplerCubeShadow => (Cube, Depth),
            Sampler2DArrayShadow => (D2Array, Depth),
            _ => return None,
        };
        Some(SamplerType { dimension, class })
    }
}

impl SamplerType {
    pub(crate) fn result_kind(self) -> TypeKind {
        match self.class {
            SamplerClass::Float => TypeKind::Vec4,
            SamplerClass::Sint => TypeKind::Ivec4,
            SamplerClass::Uint => TypeKind::Uvec4,
            SamplerClass::Depth => TypeKind::Float,
        }
    }

    pub(crate) fn sample_coordinate(self) -> TypeKind {
        match (self.dimension, self.class) {
            (SamplerDimension::D2, SamplerClass::Depth) => TypeKind::Vec3,
            (SamplerDimension::Cube | SamplerDimension::D2Array, SamplerClass::Depth) => {
                TypeKind::Vec4
            },
            (SamplerDimension::D2, _) => TypeKind::Vec2,
            _ => TypeKind::Vec3,
        }
    }

    pub(crate) fn size_kind(self) -> TypeKind {
        match self.dimension {
            SamplerDimension::D2 | SamplerDimension::Cube => TypeKind::Ivec2,
            SamplerDimension::D3 | SamplerDimension::D2Array => TypeKind::Ivec3,
        }
    }

    pub(crate) fn supports_fetch(self) -> bool {
        self.class != SamplerClass::Depth && self.dimension != SamplerDimension::Cube
    }
}
