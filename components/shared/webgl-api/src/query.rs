// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use crate::ObjectId;

#[derive(Debug, PartialEq)]
pub enum QueryCommand {
    Create,
    Begin { target: u32, query: ObjectId },
    End { target: u32 },
    Current { target: u32, pname: u32 },
    Parameter { query: ObjectId, pname: u32 },
}
