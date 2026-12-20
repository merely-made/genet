#![no_std]

extern crate alloc;

use alloc::vec::Vec;
use base64::Engine as _;
use base64::alphabet;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use sha2::Digest as _;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Algorithm {
    Sha256,
    Sha384,
    Sha512,
}

impl Algorithm {
    pub fn from_token(token: &str) -> Option<Self> {
        match token {
            "sha256" => Some(Self::Sha256),
            "sha384" => Some(Self::Sha384),
            "sha512" => Some(Self::Sha512),
            _ => None,
        }
    }

    pub fn digest(self, bytes: &[u8]) -> Vec<u8> {
        match self {
            Self::Sha256 => sha2::Sha256::digest(bytes).to_vec(),
            Self::Sha384 => sha2::Sha384::digest(bytes).to_vec(),
            Self::Sha512 => sha2::Sha512::digest(bytes).to_vec(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Strongest {
    pub algorithm: Algorithm,
    pub digests: Vec<Vec<u8>>,
}

impl Strongest {
    pub fn matches(&self, bytes: &[u8]) -> bool {
        self.digests.contains(&self.algorithm.digest(bytes))
    }
}

const fn lenient(alphabet: &'static alphabet::Alphabet) -> GeneralPurpose {
    GeneralPurpose::new(
        alphabet,
        GeneralPurposeConfig::new()
            .with_decode_padding_mode(DecodePaddingMode::Indifferent)
            .with_decode_allow_trailing_bits(true),
    )
}

const STANDARD: GeneralPurpose = lenient(&alphabet::STANDARD);
const URL_SAFE: GeneralPurpose = lenient(&alphabet::URL_SAFE);

fn parse_token(token: &str) -> Option<(Algorithm, Vec<u8>)> {
    let expression = token.split('?').next().unwrap_or(token);
    let (algorithm, value) = expression.split_once('-')?;
    let algorithm = Algorithm::from_token(algorithm)?;
    let digest = STANDARD
        .decode(value)
        .or_else(|_| URL_SAFE.decode(value))
        .ok()?;
    Some((algorithm, digest))
}

pub fn parse(metadata: &str) -> Option<Strongest> {
    let mut strongest: Option<Strongest> = None;
    for (algorithm, digest) in metadata.split_ascii_whitespace().filter_map(parse_token) {
        match &mut strongest {
            Some(set) if set.algorithm == algorithm => set.digests.push(digest),
            Some(set) if set.algorithm > algorithm => {},
            _ => {
                strongest = Some(Strongest {
                    algorithm,
                    digests: alloc::vec![digest],
                });
            },
        }
    }
    strongest
}

pub fn is_enforced(metadata: &str) -> bool {
    parse(metadata).is_some()
}

pub fn matches(metadata: &str, bytes: &[u8]) -> bool {
    parse(metadata).is_none_or(|strongest| strongest.matches(bytes))
}

#[cfg(test)]
mod tests;
