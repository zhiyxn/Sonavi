use std::collections::{HashMap, VecDeque};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use parking_lot::Mutex;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use url::Url;

const MAX_TOKEN_CHARS: usize = 4_096;
const MAX_REUSED_COVER_HANDLES_PER_SESSION: usize = 10_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum MediaHandle {
    Cover {
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(rename = "resourceId")]
        resource_id: String,
    },
    Audio {
        #[serde(rename = "sessionId")]
        session_id: String,
        #[serde(rename = "resourceId")]
        resource_id: String,
        #[serde(rename = "streamMode", skip_serializing_if = "Option::is_none")]
        stream_mode: Option<String>,
        #[serde(rename = "maxBitRate", skip_serializing_if = "Option::is_none")]
        max_bit_rate: Option<u32>,
        #[serde(rename = "timeOffset", skip_serializing_if = "Option::is_none")]
        time_offset: Option<u32>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct EncryptedPayload {
    epoch: u64,
    #[serde(flatten)]
    handle: MediaHandle,
}

impl MediaHandle {
    pub fn session_id(&self) -> &str {
        match self {
            Self::Cover { session_id, .. } | Self::Audio { session_id, .. } => session_id,
        }
    }
}

struct SessionCoverReuse {
    map: HashMap<String, String>,
    order: VecDeque<String>,
}

impl SessionCoverReuse {
    fn new() -> Self {
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn get(&self, resource_id: &str) -> Option<&String> {
        self.map.get(resource_id)
    }

    fn insert(&mut self, resource_id: String, url: String) {
        if self.map.contains_key(&resource_id) {
            self.map.insert(resource_id, url);
            return;
        }
        self.map.insert(resource_id.clone(), url);
        self.order.push_back(resource_id);
        while self.map.len() > MAX_REUSED_COVER_HANDLES_PER_SESSION {
            if let Some(oldest) = self.order.pop_front() {
                self.map.remove(&oldest);
            } else {
                break;
            }
        }
    }
}

struct Inner {
    key: [u8; 32],
    session_epochs: HashMap<String, u64>,
    cover_urls: HashMap<String, SessionCoverReuse>,
}

pub struct MediaHandleRegistry {
    inner: Mutex<Inner>,
}

impl Default for MediaHandleRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaHandleRegistry {
    pub fn new() -> Self {
        let mut key = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut key);
        Self {
            inner: Mutex::new(Inner {
                key,
                session_epochs: HashMap::new(),
                cover_urls: HashMap::new(),
            }),
        }
    }

    pub fn format_url(token: &str) -> String {
        #[cfg(target_os = "windows")]
        {
            format!("http://sonavi-media.localhost/media/{token}")
        }
        #[cfg(not(target_os = "windows"))]
        {
            format!("sonavi-media://media/{token}")
        }
    }

    pub fn create(&self, handle: MediaHandle) -> String {
        let mut guard = self.inner.lock();
        if let MediaHandle::Cover {
            ref session_id,
            ref resource_id,
        } = handle
        {
            if let Some(existing) = guard
                .cover_urls
                .get(session_id)
                .and_then(|cache| cache.get(resource_id))
            {
                return existing.clone();
            }
        }

        let session_id = handle.session_id().to_string();
        let epoch = *guard.session_epochs.get(&session_id).unwrap_or(&0);
        let payload = EncryptedPayload {
            epoch,
            handle: handle.clone(),
        };
        let plaintext = serde_json::to_vec(&payload).expect("serialize media handle");

        let cipher = Aes256Gcm::new_from_slice(&guard.key).expect("valid aes-256 key");
        let mut iv = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut iv);
        let ciphertext = cipher
            .encrypt(Nonce::from_slice(&iv), plaintext.as_ref())
            .expect("aes-gcm encrypt");

        let mut combined = Vec::with_capacity(12 + ciphertext.len());
        combined.extend_from_slice(&iv);
        combined.extend_from_slice(&ciphertext);
        let token = URL_SAFE_NO_PAD.encode(combined);
        let url = Self::format_url(&token);

        if let MediaHandle::Cover { resource_id, .. } = handle {
            guard
                .cover_urls
                .entry(session_id)
                .or_insert_with(SessionCoverReuse::new)
                .insert(resource_id, url.clone());
        }

        url
    }

    fn decrypt_payload(&self, raw_url: &str) -> Option<(EncryptedPayload, u64)> {
        let parsed = Url::parse(raw_url).ok()?;
        if parsed.query().is_some() || parsed.fragment().is_some() {
            return None;
        }
        let token = match (parsed.scheme(), parsed.host_str()) {
            ("sonavi-media", Some("media")) => parsed.path().strip_prefix('/')?,
            ("sonavi-media", Some("localhost"))
            | ("http", Some("sonavi-media.localhost"))
            | ("https", Some("sonavi-media.localhost")) => parsed.path().strip_prefix("/media/")?,
            _ => return None,
        };
        if token.is_empty()
            || token.len() > MAX_TOKEN_CHARS
            || !token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return None;
        }

        let raw = URL_SAFE_NO_PAD.decode(token).ok()?;
        if raw.len() <= 12 + 16 {
            return None;
        }
        let (iv, ct) = raw.split_at(12);

        let guard = self.inner.lock();
        let cipher = Aes256Gcm::new_from_slice(&guard.key).ok()?;
        let plaintext = cipher.decrypt(Nonce::from_slice(iv), ct).ok()?;
        let payload: EncryptedPayload = serde_json::from_slice(&plaintext).ok()?;
        let current_epoch = *guard
            .session_epochs
            .get(payload.handle.session_id())
            .unwrap_or(&0);
        Some((payload, current_epoch))
    }

    pub fn resolve(&self, raw_url: &str) -> Option<MediaHandle> {
        let (payload, current_epoch) = self.decrypt_payload(raw_url)?;
        if payload.epoch != current_epoch {
            return None;
        }
        Some(payload.handle)
    }

    /// Resolves a cover handle belonging to `expected_session_id` even if its epoch was rotated
    /// during sleep/lock resume, so the native audio engine can re-mint a current-epoch cover URL
    /// for an active session without weakening `resolve()` for external media fetches.
    pub fn resolve_cover_for_renewal(&self, raw_url: &str, expected_session_id: &str) -> Option<String> {
        let (payload, current_epoch) = self.decrypt_payload(raw_url)?;
        if payload.epoch > current_epoch {
            return None;
        }
        match payload.handle {
            MediaHandle::Cover {
                session_id,
                resource_id,
            } if session_id == expected_session_id && !resource_id.trim().is_empty() => {
                Some(resource_id)
            }
            _ => None,
        }
    }

    pub fn revoke_session(&self, session_id: &str) {
        let mut guard = self.inner.lock();
        guard.cover_urls.remove(session_id);
        let entry = guard
            .session_epochs
            .entry(session_id.to_string())
            .or_insert(0);
        *entry += 1;
    }

    pub fn clear(&self) {
        let mut guard = self.inner.lock();
        rand::thread_rng().fill_bytes(&mut guard.key);
        guard.session_epochs.clear();
        guard.cover_urls.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypts_resolves_and_revokes_session_handles() {
        let registry = MediaHandleRegistry::new();
        let url = registry.create(MediaHandle::Cover {
            session_id: "sess-1".to_string(),
            resource_id: "cover-42".to_string(),
        });
        assert!(!url.contains("cover-42"));
        assert!(!url.contains("sess-1"));

        // Reuse same cover URL for same session/resource
        let url2 = registry.create(MediaHandle::Cover {
            session_id: "sess-1".to_string(),
            resource_id: "cover-42".to_string(),
        });
        assert_eq!(url, url2);

        let resolved = registry.resolve(&url).unwrap();
        match resolved {
            MediaHandle::Cover {
                session_id,
                resource_id,
            } => {
                assert_eq!(session_id, "sess-1");
                assert_eq!(resource_id, "cover-42");
            }
            _ => panic!("expected cover handle"),
        }

        registry.revoke_session("sess-1");
        assert!(registry.resolve(&url).is_none());
        assert_eq!(
            registry.resolve_cover_for_renewal(&url, "sess-1").as_deref(),
            Some("cover-42")
        );
        assert!(registry.resolve_cover_for_renewal(&url, "sess-2").is_none());
    }
}
