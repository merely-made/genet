use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::super::cut;
use super::{CacheKey, Fingerprint, StoredResponse};

const MAGIC: [u8; 4] = *b"GNPC";
const VERSION: u16 = 1;
const PREFIX: usize = MAGIC.len() + size_of::<u16>();
const LEAD: usize = size_of::<u32>() + size_of::<u64>() + size_of::<Fingerprint>();

#[derive(Serialize, Deserialize)]
struct Head {
    key: CacheKey,
    status: u16,
    headers: Vec<(String, String)>,
    vary: Vec<(String, Option<Fingerprint>)>,
    received_at: SystemTime,
    initial_age: Duration,
}

pub(super) fn write(key: &CacheKey, variants: &[StoredResponse]) -> Option<Vec<u8>> {
    let bodies: usize = variants.iter().map(|held| held.body.len() + 1024).sum();
    let mut out = Vec::with_capacity(PREFIX + bodies);
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    for held in variants {
        let head = postcard::to_stdvec(&Head {
            key: key.clone(),
            status: held.status,
            headers: held.headers.clone(),
            vary: held.vary.clone(),
            received_at: held.received_at,
            initial_age: held.initial_age,
        })
        .ok()?;
        out.extend_from_slice(&u32::try_from(head.len()).ok()?.to_le_bytes());
        out.extend_from_slice(&(held.body.len() as u64).to_le_bytes());
        out.extend_from_slice(&sum(&head, &held.body));
        out.extend_from_slice(&head);
        out.extend_from_slice(&held.body);
    }
    Some(out)
}

pub(super) fn read(bytes: Bytes, key: &CacheKey) -> Option<Vec<StoredResponse>> {
    if bytes.get(..MAGIC.len())? != MAGIC
        || bytes.get(MAGIC.len()..PREFIX)? != VERSION.to_le_bytes()
    {
        return None;
    }
    let mut rest = bytes.slice(PREFIX..);
    let mut variants = Vec::new();
    while !rest.is_empty() {
        let lead = take(&mut rest, LEAD)?;
        let (head_length, others) = lead.split_first_chunk::<4>()?;
        let (body_length, stated) = others.split_first_chunk::<8>()?;
        let head = take(&mut rest, u32::from_le_bytes(*head_length) as usize)?;
        let body_length = usize::try_from(u64::from_le_bytes(*body_length)).ok()?;
        let body = take(&mut rest, body_length)?;
        if sum(&head, &body) != stated {
            return None;
        }
        let head: Head = postcard::from_bytes(&head).ok()?;
        if head.key != *key {
            return None;
        }
        variants.push(StoredResponse {
            status: head.status,
            headers: head.headers,
            body,
            vary: head.vary,
            received_at: head.received_at,
            initial_age: head.initial_age,
        });
    }
    Some(variants)
}

fn take(rest: &mut Bytes, length: usize) -> Option<Bytes> {
    (length <= rest.len()).then(|| rest.split_to(length))
}

fn sum(head: &[u8], body: &[u8]) -> Fingerprint {
    let mut hash = Sha256::new();
    hash.update(head);
    hash.update(body);
    cut(hash.finalize().as_slice())
}
