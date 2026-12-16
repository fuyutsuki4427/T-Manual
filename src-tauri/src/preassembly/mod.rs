use sha2::{Digest, Sha256};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) mod package;
pub(crate) mod workspace;

pub(crate) fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub(crate) fn new_id() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut entropy = RandomState::new().build_hasher();
    entropy.write_u64(COUNTER.fetch_add(1, Ordering::Relaxed));
    let mut hash = Sha256::new();
    hash.update(entropy.finish().to_le_bytes());
    hash.update(std::process::id().to_le_bytes());
    hash.update(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos().to_le_bytes());
    hex::encode(&hash.finalize()[..16])
}

#[cfg(test)]
mod tests;
