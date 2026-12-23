//! In-memory JSON cache with a TTL and a size bound.
//!
//! It lives in the Worker isolate, so it is best effort: each isolate has its
//! own copy and Cloudflare may drop it at any time.

use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use serde_json::value::RawValue;
use web_time::Instant;

struct Entry {
    expires: Instant,
    json: Box<RawValue>,
}

#[derive(Default)]
struct Entries {
    map: HashMap<String, Entry>,
    bytes: usize,
}

impl Entries {
    fn remove(&mut self, key: &str) {
        if let Some(entry) = self.map.remove(key) {
            self.bytes -= entry.json.get().len();
        }
    }
}

pub struct Cache {
    entries: Mutex<Entries>,
    max_entries: usize,
    max_bytes: usize,
}

impl Cache {
    #[must_use]
    pub fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            entries: Mutex::default(),
            max_entries,
            max_bytes,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Entries> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get(&self, key: &str) -> Option<Box<RawValue>> {
        let mut entries = self.lock();
        let entry = entries.map.get(key)?;
        if entry.expires > Instant::now() {
            return Some(entry.json.clone());
        }
        entries.remove(key);
        None
    }

    pub fn insert(&self, key: String, json: Box<RawValue>, ttl: Duration) {
        let size = json.get().len();
        if ttl.is_zero() || self.max_entries == 0 || size > self.max_bytes {
            return;
        }
        let mut entries = self.lock();
        entries.remove(&key);
        // Make room by dropping whatever expires first.
        while entries.map.len() >= self.max_entries || entries.bytes + size > self.max_bytes {
            let Some(oldest) = entries
                .map
                .iter()
                .min_by_key(|(_, e)| e.expires)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            entries.remove(&oldest);
        }
        entries.bytes += size;
        let expires = Instant::now() + ttl;
        entries.map.insert(key, Entry { expires, json });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TTL: Duration = Duration::from_secs(60);

    fn json(s: &str) -> Box<RawValue> {
        RawValue::from_string(s.to_owned()).unwrap()
    }

    #[test]
    fn expired_entries_are_misses() {
        let cache = Cache::new(10, 100);
        cache.insert("a".into(), json("1"), Duration::from_nanos(1));
        std::thread::sleep(Duration::from_millis(2));
        assert!(cache.get("a").is_none());
        assert_eq!(cache.lock().bytes, 0);
    }

    #[test]
    fn entry_and_byte_limits_evict() {
        let cache = Cache::new(2, 10);
        cache.insert("a".into(), json("1"), TTL);
        cache.insert("b".into(), json("2"), TTL * 2);
        cache.insert("c".into(), json("3"), TTL * 3);
        assert!(cache.get("a").is_none());
        assert!(cache.get("b").is_some());

        cache.insert("d".into(), json("1234567890"), TTL);
        assert!(cache.get("c").is_none());
        assert_eq!(cache.get("d").unwrap().get(), "1234567890");

        cache.insert("e".into(), json("12345678901"), TTL);
        assert!(cache.get("e").is_none());
    }
}
