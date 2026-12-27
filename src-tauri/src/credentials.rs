use std::collections::HashMap;
use std::path::PathBuf;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::models::SavedConnectionProfile;

const MAX_PROFILE_COUNT: usize = 20;
const KEYRING_SERVICE_NAME: &str = "com.sonavi.desktop.credentials";
const PROFILE_INDEX_FILE: &str = "credentials.v3.json";

#[derive(Debug, Clone)]
pub struct StoredCredentialInput {
    pub server_url: String,
    pub username: String,
    pub password: String,
}

#[derive(Debug, Clone)]
pub struct LoadedCredentialProfile {
    pub id: String,
    pub server_url: String,
    pub username: String,
    pub is_default: bool,
    pub password: String,
}

pub trait SecretBackend: Send + Sync {
    fn set_secret(&self, profile_id: &str, password: &str) -> Result<(), String>;
    fn get_secret(&self, profile_id: &str) -> Result<Option<String>, String>;
    fn delete_secret(&self, profile_id: &str) -> Result<(), String>;
}

pub struct OsKeyringSecretBackend;

impl SecretBackend for OsKeyringSecretBackend {
    fn set_secret(&self, profile_id: &str, password: &str) -> Result<(), String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE_NAME, profile_id)
            .map_err(|e| format!("keyring init error: {e}"))?;
        entry
            .set_password(password)
            .map_err(|e| format!("keyring store error: {e}"))
    }

    fn get_secret(&self, profile_id: &str) -> Result<Option<String>, String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE_NAME, profile_id)
            .map_err(|e| format!("keyring init error: {e}"))?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(format!("keyring read error: {e}")),
        }
    }

    fn delete_secret(&self, profile_id: &str) -> Result<(), String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE_NAME, profile_id)
            .map_err(|e| format!("keyring init error: {e}"))?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(format!("keyring delete error: {e}")),
        }
    }
}

#[derive(Default)]
pub struct MemorySecretBackend {
    secrets: Mutex<HashMap<String, String>>,
    fail_writes: Mutex<bool>,
}

impl MemorySecretBackend {
    #[cfg(test)]
    pub fn set_fail_writes(&self, fail: bool) {
        *self.fail_writes.lock() = fail;
    }
}

impl SecretBackend for MemorySecretBackend {
    fn set_secret(&self, profile_id: &str, password: &str) -> Result<(), String> {
        if *self.fail_writes.lock() {
            return Err("simulated keychain failure".to_string());
        }
        self.secrets
            .lock()
            .insert(profile_id.to_string(), password.to_string());
        Ok(())
    }

    fn get_secret(&self, profile_id: &str) -> Result<Option<String>, String> {
        Ok(self.secrets.lock().get(profile_id).cloned())
    }

    fn delete_secret(&self, profile_id: &str) -> Result<(), String> {
        self.secrets.lock().remove(profile_id);
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProfileMetadata {
    id: String,
    server_url: String,
    username: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CredentialIndexV3 {
    version: u32,
    default_profile_id: Option<String>,
    profiles: Vec<ProfileMetadata>,
}

impl Default for CredentialIndexV3 {
    fn default() -> Self {
        Self {
            version: 3,
            default_profile_id: None,
            profiles: Vec::new(),
        }
    }
}

pub struct CredentialStore {
    index_path: PathBuf,
    backend: Box<dyn SecretBackend>,
    lock: Mutex<()>,
}

impl CredentialStore {
    pub fn new_os(user_data_dir: PathBuf) -> Self {
        Self {
            index_path: user_data_dir.join(PROFILE_INDEX_FILE),
            backend: Box::new(OsKeyringSecretBackend),
            lock: Mutex::new(()),
        }
    }

    pub fn with_backend(user_data_dir: PathBuf, backend: Box<dyn SecretBackend>) -> Self {
        Self {
            index_path: user_data_dir.join(PROFILE_INDEX_FILE),
            backend,
            lock: Mutex::new(()),
        }
    }

    pub fn save(
        &self,
        credential: &StoredCredentialInput,
        profile_id: Option<&str>,
    ) -> Option<SavedConnectionProfile> {
        let _guard = self.lock.lock();
        let mut index = self.read_index().unwrap_or_default();

        let existing_pos = if let Some(pid) = profile_id {
            let pos = index.profiles.iter().position(|p| p.id == pid)?;
            Some(pos)
        } else {
            index
                .profiles
                .iter()
                .position(|p| p.server_url == credential.server_url && p.username == credential.username)
        };

        if existing_pos.is_none() && index.profiles.len() >= MAX_PROFILE_COUNT {
            return None;
        }

        let id = existing_pos
            .map(|i| index.profiles[i].id.clone())
            .unwrap_or_else(|| Uuid::new_v4().to_string());

        // Never fall back to plaintext: OS keychain write MUST succeed before saving metadata.
        if self.backend.set_secret(&id, &credential.password).is_err() {
            return None;
        }

        let meta = ProfileMetadata {
            id: id.clone(),
            server_url: credential.server_url.clone(),
            username: credential.username.clone(),
        };

        if let Some(pos) = existing_pos {
            index.profiles[pos] = meta;
        } else {
            index.profiles.push(meta);
        }
        index.default_profile_id = Some(id.clone());

        if self.write_index(&index).is_err() {
            if existing_pos.is_none() {
                let _ = self.backend.delete_secret(&id);
            }
            return None;
        }

        Some(SavedConnectionProfile {
            id,
            server_url: credential.server_url.clone(),
            username: credential.username.clone(),
            is_default: true,
        })
    }

    pub fn list(&self) -> Vec<SavedConnectionProfile> {
        let _guard = self.lock.lock();
        let Some(index) = self.read_index() else {
            return Vec::new();
        };
        index
            .profiles
            .into_iter()
            .map(|p| SavedConnectionProfile {
                is_default: index.default_profile_id.as_deref() == Some(p.id.as_str()),
                id: p.id,
                server_url: p.server_url,
                username: p.username,
            })
            .collect()
    }

    pub fn load(&self, profile_id: Option<&str>) -> Option<LoadedCredentialProfile> {
        let _guard = self.lock.lock();
        let index = self.read_index()?;
        let target_id = profile_id.or(index.default_profile_id.as_deref())?;
        let meta = index.profiles.iter().find(|p| p.id == target_id)?;
        let password = self.backend.get_secret(&meta.id).ok().flatten()?;
        Some(LoadedCredentialProfile {
            id: meta.id.clone(),
            server_url: meta.server_url.clone(),
            username: meta.username.clone(),
            is_default: index.default_profile_id.as_deref() == Some(meta.id.as_str()),
            password,
        })
    }

    pub fn set_default(&self, profile_id: &str) -> bool {
        let _guard = self.lock.lock();
        let Some(mut index) = self.read_index() else {
            return false;
        };
        if !index.profiles.iter().any(|p| p.id == profile_id) {
            return false;
        }
        if index.default_profile_id.as_deref() == Some(profile_id) {
            return true;
        }
        index.default_profile_id = Some(profile_id.to_string());
        self.write_index(&index).is_ok()
    }

    pub fn delete(&self, profile_id: &str) -> bool {
        let _guard = self.lock.lock();
        let Some(mut index) = self.read_index() else {
            return true;
        };
        let prev_len = index.profiles.len();
        index.profiles.retain(|p| p.id != profile_id);
        if index.profiles.len() == prev_len {
            return true;
        }
        if index.default_profile_id.as_deref() == Some(profile_id) {
            index.default_profile_id = index.profiles.first().map(|p| p.id.clone());
        }
        let _ = self.backend.delete_secret(profile_id);
        self.write_index(&index).is_ok()
    }

    fn read_index(&self) -> Option<CredentialIndexV3> {
        let raw = std::fs::read_to_string(&self.index_path).ok()?;
        let parsed: CredentialIndexV3 = serde_json::from_str(&raw).ok()?;
        if parsed.version != 3 || parsed.profiles.len() > MAX_PROFILE_COUNT {
            return None;
        }
        Some(parsed)
    }

    fn write_index(&self, index: &CredentialIndexV3) -> Result<(), String> {
        if let Some(parent) = self.index_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let temp = self
            .index_path
            .with_extension(format!("{}.tmp", Uuid::new_v4()));
        let json = serde_json::to_string_pretty(index).map_err(|e| e.to_string())?;
        std::fs::write(&temp, json).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&temp, &self.index_path).map_err(|e| {
            let _ = std::fs::remove_file(&temp);
            e.to_string()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tempfile::tempdir;

    struct SharedMemoryBackend(Arc<MemorySecretBackend>);
    impl SecretBackend for SharedMemoryBackend {
        fn set_secret(&self, profile_id: &str, password: &str) -> Result<(), String> {
            self.0.set_secret(profile_id, password)
        }
        fn get_secret(&self, profile_id: &str) -> Result<Option<String>, String> {
            self.0.get_secret(profile_id)
        }
        fn delete_secret(&self, profile_id: &str) -> Result<(), String> {
            self.0.delete_secret(profile_id)
        }
    }

    #[test]
    fn saves_loads_switches_and_never_writes_plaintext() {
        let dir = tempdir().unwrap();
        let backend = Arc::new(MemorySecretBackend::default());
        let store = CredentialStore::with_backend(
            dir.path().to_path_buf(),
            Box::new(SharedMemoryBackend(backend.clone())),
        );

        let saved = store
            .save(
                &StoredCredentialInput {
                    server_url: "https://music.example.com".to_string(),
                    username: "alice".to_string(),
                    password: "super-secret-password".to_string(),
                },
                None,
            )
            .unwrap();

        let disk = std::fs::read_to_string(dir.path().join(PROFILE_INDEX_FILE)).unwrap();
        assert!(!disk.contains("super-secret-password"));

        let loaded = store.load(None).unwrap();
        assert_eq!(loaded.id, saved.id);
        assert_eq!(loaded.password, "super-secret-password");

        backend.set_fail_writes(true);
        let failed = store.save(
            &StoredCredentialInput {
                server_url: "https://other.example.com".to_string(),
                username: "bob".to_string(),
                password: "bob-password".to_string(),
            },
            None,
        );
        assert!(failed.is_none());
        assert_eq!(store.list().len(), 1);
    }
}
