// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

#[derive(Debug, PartialEq)]
pub enum ReadDestination {
    Null,
    Bytes(u64),
    TypedArray { kind: PixelArrayKind, size: u64 },
    OtherView,
    PackBuffer(i64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PixelArrayKind {
    Byte,
    SignedByte,
    UnsignedShort,
    SignedShort,
    UnsignedInt,
    SignedInt,
    Float32,
    UnpackBuffer {
        offset: i64,
    },
    DomRgba8 {
        width: u32,
        height: u32,
        premultiplied: bool,
        apply_unpack_transform: bool,
    },
    UnavailableDom,
    Other,
    LostWebGlCanvas,
}

#[derive(Debug, PartialEq)]
pub struct PixelSource {
    pub kind: PixelArrayKind,
    pub bytes: Vec<u8>,
    /// Typed-array source offset in elements; DOM sources use zero.
    pub src_offset: u64,
}
