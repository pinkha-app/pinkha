//! In-memory adapters: the tests, and `cargo run` without AWS.

use std::collections::HashMap;
use std::sync::Mutex;

use async_trait::async_trait;
use publish_api::Upload;

use crate::application::ports::{
    Content, GlobalCaps, InsertPage, KeyRecord, ObjectSpec, Objects, PageRecord, ReplaceContent,
    RequestKind, Store, StoreError,
};

#[derive(Debug, Default, Clone)]
struct Usage {
    day: String,
    creates: u32,
    puts: u32,
    live_pages: u32,
}

#[derive(Debug, Default)]
struct State {
    challenges: HashMap<String, i64>,
    keys: HashMap<String, KeyRecord>,
    usage: HashMap<String, Usage>,
    pages: HashMap<String, PageRecord>,
    bytes: u64,
    objects: u64,
}

#[derive(Debug, Default)]
pub struct MemoryStore {
    state: Mutex<State>,
}

impl MemoryStore {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, State>, StoreError> {
        self.state
            .lock()
            .map_err(|_| StoreError("memory store poisoned".into()))
    }

    /// Global totals, for tests.
    pub fn totals(&self) -> Result<(u64, u64), StoreError> {
        let state = self.lock()?;
        Ok((state.bytes, state.objects))
    }

    /// Live pages of a key, for tests.
    pub fn live_pages(&self, key_id: &str) -> Result<u32, StoreError> {
        Ok(self.lock()?.usage.get(key_id).map_or(0, |u| u.live_pages))
    }
}

#[async_trait]
impl Store for MemoryStore {
    async fn put_challenge(&self, challenge: &str, expires_at: i64) -> Result<(), StoreError> {
        self.lock()?
            .challenges
            .insert(challenge.to_string(), expires_at);
        Ok(())
    }

    async fn take_challenge(&self, challenge: &str, now: i64) -> Result<bool, StoreError> {
        let mut state = self.lock()?;
        match state.challenges.get(challenge) {
            Some(&expires_at) if expires_at > now => {
                state.challenges.remove(challenge);
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    async fn insert_key(&self, key: &KeyRecord) -> Result<bool, StoreError> {
        let mut state = self.lock()?;
        if state.keys.contains_key(&key.key_id) {
            return Ok(false);
        }
        state.keys.insert(key.key_id.clone(), key.clone());
        Ok(true)
    }

    async fn key(&self, key_id: &str) -> Result<Option<KeyRecord>, StoreError> {
        Ok(self.lock()?.keys.get(key_id).cloned())
    }

    async fn advance_counter(&self, key_id: &str, counter: u32) -> Result<bool, StoreError> {
        let mut state = self.lock()?;
        match state.keys.get_mut(key_id) {
            Some(key) if counter > key.counter => {
                key.counter = counter;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    async fn count_request(
        &self,
        key_id: &str,
        kind: RequestKind,
        day: &str,
        max: u32,
    ) -> Result<bool, StoreError> {
        let mut state = self.lock()?;
        let usage = state.usage.entry(key_id.to_string()).or_default();
        if usage.day != day {
            usage.day = day.to_string();
            usage.creates = 0;
            usage.puts = 0;
        }
        let count = match kind {
            RequestKind::Create => &mut usage.creates,
            RequestKind::Put => &mut usage.puts,
        };
        if *count >= max {
            return Ok(false);
        }
        *count += 1;
        Ok(true)
    }

    async fn insert_page(
        &self,
        page: &PageRecord,
        max_live_per_key: u32,
    ) -> Result<InsertPage, StoreError> {
        let mut state = self.lock()?;
        if state.pages.contains_key(&page.page_id) {
            return Ok(InsertPage::IdTaken);
        }
        let usage = state.usage.entry(page.key_id.clone()).or_default();
        if usage.live_pages >= max_live_per_key {
            return Ok(InsertPage::KeyFull);
        }
        usage.live_pages += 1;
        state.pages.insert(page.page_id.clone(), page.clone());
        Ok(InsertPage::Inserted)
    }

    async fn page(&self, page_id: &str) -> Result<Option<PageRecord>, StoreError> {
        Ok(self.lock()?.pages.get(page_id).cloned())
    }

    async fn replace_content(
        &self,
        page: &PageRecord,
        new: &Content,
        now: i64,
        caps: GlobalCaps,
    ) -> Result<ReplaceContent, StoreError> {
        let mut state = self.lock()?;
        let current_version = state.pages.get(&page.page_id).map(|p| p.version);
        if current_version != Some(page.version) {
            return Ok(ReplaceContent::Conflict);
        }
        let bytes = (state.bytes + new.bytes).saturating_sub(page.content.bytes);
        let objects = (state.objects + new.objects).saturating_sub(page.content.objects);
        // A dimension that shrinks is never refused, as in DynamoDB's condition.
        let bytes_over = new.bytes > page.content.bytes && bytes > caps.max_bytes;
        let objects_over = new.objects > page.content.objects && objects > caps.max_objects;
        if bytes_over || objects_over {
            return Ok(ReplaceContent::StorageFull);
        }
        state.bytes = bytes;
        state.objects = objects;
        if let Some(stored) = state.pages.get_mut(&page.page_id) {
            stored.content = new.clone();
            stored.version += 1;
            stored.updated_at = now;
        }
        Ok(ReplaceContent::Replaced)
    }

    async fn remove_page(&self, page: &PageRecord) -> Result<(), StoreError> {
        let mut state = self.lock()?;
        if let Some(stored) = state.pages.remove(&page.page_id) {
            state.bytes = state.bytes.saturating_sub(stored.content.bytes);
            state.objects = state.objects.saturating_sub(stored.content.objects);
            if let Some(usage) = state.usage.get_mut(&stored.key_id) {
                usage.live_pages = usage.live_pages.saturating_sub(1);
            }
        }
        Ok(())
    }
}

/// Hands out fake URLs and remembers what was deleted.
#[derive(Debug, Default)]
pub struct MemoryObjects {
    deleted: Mutex<Vec<String>>,
}

impl MemoryObjects {
    pub fn deleted(&self) -> Vec<String> {
        self.deleted.lock().map(|d| d.clone()).unwrap_or_default()
    }
}

#[async_trait]
impl Objects for MemoryObjects {
    async fn presign_put(
        &self,
        key: &str,
        spec: &ObjectSpec,
        _expires_in: u32,
    ) -> Result<Upload, StoreError> {
        let headers = [
            ("Content-Type".to_string(), spec.content_type.to_string()),
            ("Content-Length".to_string(), spec.size.to_string()),
            ("Cache-Control".to_string(), spec.cache_control.to_string()),
            ("x-amz-checksum-sha256".to_string(), spec.sha256_hex.clone()),
        ]
        .into_iter()
        .collect();
        Ok(Upload {
            key: key.to_string(),
            url: format!("https://objects.invalid/{key}"),
            headers,
        })
    }

    async fn delete(&self, keys: &[String]) -> Result<(), StoreError> {
        self.deleted
            .lock()
            .map_err(|_| StoreError("memory objects poisoned".into()))?
            .extend_from_slice(keys);
        Ok(())
    }
}
