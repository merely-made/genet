// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

#[derive(Debug, PartialEq)]
pub struct ClientBytes {
    pub bytes: Vec<u8>,
    pub element_bytes: u8,
    pub element_offset: u64,
    pub element_length: u32,
}

#[derive(Debug, PartialEq)]
pub enum BlockSource {
    Client(ClientBytes),
    Buffer { offset: i64, byte_length: i32 },
}

#[derive(Debug, PartialEq)]
pub enum CompressedTextureCommand {
    Image {
        target: u32,
        level: i32,
        format: u32,
        size: [i32; 3],
        border: i32,
        source: BlockSource,
        layered: bool,
    },
    SubImage {
        target: u32,
        level: i32,
        format: u32,
        offset: [i32; 3],
        size: [i32; 3],
        source: BlockSource,
        layered: bool,
    },
}
