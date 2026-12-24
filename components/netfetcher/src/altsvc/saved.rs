use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use super::{AltSvcStore, H3Offer, InMemoryAltSvc, Offerer};

const HEADER: [u8; 6] = *b"GNAS\x01\x00";
const MOST_SAVED: usize = 4096;

pub struct SavedAltSvc {
    pub(super) offers: InMemoryAltSvc,
    file: PathBuf,
    changed: AtomicBool,
}

impl SavedAltSvc {
    pub fn open(file: impl Into<PathBuf>) -> Self {
        let file = file.into();
        let offers = InMemoryAltSvc::new();
        let held: Vec<(Offerer, H3Offer)> = fs::read(&file)
            .ok()
            .and_then(|bytes| postcard::from_bytes(bytes.strip_prefix(&HEADER)?).ok())
            .unwrap_or_default();
        offers.change(|offers| offers.extend(held));
        Self {
            offers,
            file,
            changed: AtomicBool::new(false),
        }
    }

    pub fn save(&self) -> io::Result<()> {
        if !self.changed.swap(false, Ordering::AcqRel) {
            return Ok(());
        }
        let now = SystemTime::now();
        let mut held: Vec<(Offerer, H3Offer)> = Vec::new();
        self.offers.change(|offers| {
            offers.retain(|_, offer| offer.until > now);
            held.extend(offers.iter().map(|(by, offer)| (by.clone(), offer.clone())));
        });
        held.sort_unstable_by_key(|(_, offer)| std::cmp::Reverse(offer.until));
        held.truncate(MOST_SAVED);
        let written = postcard::to_extend(&held, HEADER.to_vec())
            .map_err(io::Error::other)
            .and_then(|bytes| self.replace(&bytes));
        if written.is_err() {
            self.changed.store(true, Ordering::Release);
        }
        written
    }

    fn replace(&self, bytes: &[u8]) -> io::Result<()> {
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        let new = self
            .file
            .with_extension(format!("{}.new", std::process::id()));
        fs::write(&new, bytes)?;
        fs::rename(&new, &self.file)
    }

    fn note_change(&self) {
        self.changed.store(true, Ordering::Release);
    }
}

impl AltSvcStore for SavedAltSvc {
    fn offer(&self, by: &Offerer) -> Option<H3Offer> {
        self.offers.offer(by)
    }
    fn record(&self, by: Offerer, offer: H3Offer) {
        self.offers.record(by, offer);
        self.note_change();
    }
    fn withdraw(&self, by: &Offerer) {
        self.offers.withdraw(by);
        self.note_change();
    }
    fn network_changed(&self) {
        self.offers.network_changed();
        self.note_change();
    }
    fn forget_site(&self, domain: &str) {
        self.offers.forget_site(domain);
        self.note_change();
    }
    fn clear(&self) {
        self.offers.clear();
        self.note_change();
    }
}
