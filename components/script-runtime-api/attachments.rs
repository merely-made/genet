// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

//! Binary payloads that ride beside a cross-agent message record instead of
//! inside its JSON text (plan R6). Serialization for the worker wire stages
//! them here and the record names them by index; the send takes the staged
//! list with the message. On arrival the receiving host holds the list under
//! a token until the record is deserialized. Thread workers move the `Arc`s;
//! the helper process writes them as binary frame sections.

use netrender::vello_backends::surface::SurfacePixmap;
use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(crate) enum Attachment {
    /// Premultiplied RGBA8 pixels, as the canvas image registry keeps them.
    Image(Arc<SurfacePixmap>),
    /// Bytes the record interprets itself, such as straight-alpha image pixels.
    Bytes(Arc<[u8]>),
}

/// A message's attachments. In a JSON frame they serialize as `null`: the
/// wire carries them in their own binary section.
#[derive(Clone, Debug, Default)]
pub(crate) struct Attachments(pub(crate) Vec<Attachment>);

impl Attachments {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Serialize for Attachments {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_unit()
    }
}

impl<'de> Deserialize<'de> for Attachments {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        IgnoredAny::deserialize(deserializer).map(|_| Self::default())
    }
}

/// Most attachments one record may hold.
pub(crate) const MAX_ATTACHMENTS: usize = 1024;

/// A host's staged (outgoing) and held (incoming) attachments.
#[derive(Default)]
pub(crate) struct AttachmentTable {
    staged: Vec<Attachment>,
    held: HashMap<u32, Vec<Attachment>>,
    next: u32,
}

impl AttachmentTable {
    /// A new wire serialization starts: anything left by one that threw goes.
    pub(crate) fn begin(&mut self) {
        self.staged.clear();
    }

    /// Stage one attachment; its index in the record, or `None` when full.
    pub(crate) fn stage(&mut self, attachment: Attachment) -> Option<usize> {
        (self.staged.len() < MAX_ATTACHMENTS).then(|| {
            self.staged.push(attachment);
            self.staged.len() - 1
        })
    }

    /// The staged list, for the message being sent.
    pub(crate) fn take_staged(&mut self) -> Attachments {
        Attachments(std::mem::take(&mut self.staged))
    }

    /// Hold an arrived message's attachments; the token its envelope names.
    pub(crate) fn hold(&mut self, attachments: Attachments) -> Option<u32> {
        if attachments.is_empty() {
            return None;
        }
        self.next = self.next.wrapping_add(1);
        self.held.insert(self.next, attachments.0);
        Some(self.next)
    }

    /// What a forwarded message carries: an arrived message's held list
    /// (relayed as is, by `token`), else the staged list.
    pub(crate) fn outgoing(&mut self, token: Option<u32>) -> Attachments {
        match token {
            Some(token) => Attachments(self.held.get(&token).cloned().unwrap_or_default()),
            None => self.take_staged(),
        }
    }

    pub(crate) fn get(&self, token: u32, index: usize) -> Option<&Attachment> {
        self.held.get(&token)?.get(index)
    }

    /// Every arrived envelope was dispatched: their records were deserialized
    /// (or failed to), so nothing still names a held token.
    pub(crate) fn release_all(&mut self) {
        self.held.clear();
    }
}

/// `,"a":token` for an envelope whose message carried attachments.
pub(crate) fn envelope_token(token: Option<u32>) -> String {
    token.map(|t| format!(",\"a\":{t}")).unwrap_or_default()
}
