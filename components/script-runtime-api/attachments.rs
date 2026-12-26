use netrender::vello_backends::surface::SurfacePixmap;
use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::HashMap;
use std::sync::Arc;

use crate::canvas::MAX_PIXELS;

#[derive(Clone, Debug)]
pub(crate) enum Attachment {
    Image(Arc<SurfacePixmap>),
    Bytes(Arc<[u8]>),
}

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

pub(crate) const MAX_ATTACHMENTS: usize = 1024;
pub(crate) const MAX_ATTACHMENT_BYTES: usize = (MAX_PIXELS * 4) as usize;

#[derive(Default)]
pub(crate) struct AttachmentTable {
    staged: Vec<Attachment>,
    held: HashMap<u32, Vec<Attachment>>,
    next: u32,
}

impl AttachmentTable {
    pub(crate) fn begin(&mut self) {
        self.staged.clear();
    }

    pub(crate) fn stage(&mut self, attachment: Attachment) -> Option<usize> {
        (self.staged.len() < MAX_ATTACHMENTS).then(|| {
            self.staged.push(attachment);
            self.staged.len() - 1
        })
    }

    pub(crate) fn take_staged(&mut self) -> Attachments {
        Attachments(std::mem::take(&mut self.staged))
    }

    pub(crate) fn hold(&mut self, attachments: Attachments) -> Option<u32> {
        if attachments.is_empty() {
            return None;
        }
        self.next = self.next.wrapping_add(1);
        self.held.insert(self.next, attachments.0);
        Some(self.next)
    }

    pub(crate) fn outgoing(&mut self, token: Option<u32>) -> Attachments {
        match token {
            Some(token) => Attachments(self.held.get(&token).cloned().unwrap_or_default()),
            None => self.take_staged(),
        }
    }

    pub(crate) fn get(&self, token: u32, index: usize) -> Option<&Attachment> {
        self.held.get(&token)?.get(index)
    }

    pub(crate) fn release_all(&mut self) {
        self.held.clear();
    }
}

pub(crate) fn envelope_token(token: Option<u32>) -> String {
    token.map(|t| format!(",\"a\":{t}")).unwrap_or_default()
}
