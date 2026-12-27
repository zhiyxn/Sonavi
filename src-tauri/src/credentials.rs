use std::collections::HashMap;
use std::path::PathBuf;

use aes_gcm::aead::{Aead, KeyInit, OsRng, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use parking_lot::Mutex;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::models::SavedConnectionProfile;

const MAX_PROFILE_COUNT: usize = 20;
const PROFILE_INDEX_FILE: &str = "credentials.v3.json";
const VAULT_FILE: &str = "credentials.vault.v1.json";
const VAULT_KEY_FILE: &str = "credentials.key";
const VAULT_VERSION: u32 = 1;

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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EncryptedSecretEntry {
    nonce: String,
    ciphertext: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocalCredentialVaultV1 {
    version: u32,
    entries: HashMap<String, EncryptedSecretEntry>,
}

impl Default for LocalCredentialVaultV1 {
    fn default() -> Self {
        Self {
            version: VAULT_VERSION,
            entries: HashMap::new(),
        }
    }
}

/// Local AES-256-GCM encrypted credential vault stored inside `appDataDir` with owner-only
/// file permissions (`0600` on Unix). Replaces OS Keychain / Credential Manager so unsigned
/// macOS builds never trigger repeated Keychain password prompts while still never writing
/// plaintext passwords to disk.
pub struct LocalEncryptedSecretBackend {
    vault_path: PathBuf,
    key_path: PathBuf,
    lock: Mutex<()>,
}

impl LocalEncryptedSecretBackend {
    pub fn new(user_data_dir: PathBuf) -> Self {
        Self {
            vault_path: user_data_dir.join(VAULT_FILE),
            key_path: user_data_dir.join(VAULT_KEY_FILE),
            lock: Mutex::new(()),
        }
    }

    fn load_or_create_key(&self, vault: &LocalCredentialVaultV1) -> Result<[u8; 32], String> {
        if let Some(key) = self.read_key_if_present()? {
            return Ok(key);
        }
        if !vault.entries.is_empty() {
            return Err("existing vault has no key".to_string());
        }
        let mut key = [0u8; 32];
        OsRng.fill_bytes(&mut key);
        write_atomic_private(&self.key_path, &key)?;
        Ok(key)
    }

    fn read_key_if_present(&self) -> Result<Option<[u8; 32]>, String> {
        match std::fs::read(&self.key_path) {
            Ok(raw) if raw.len() == 32 => {
                let mut key = [0u8; 32];
                key.copy_from_slice(&raw);
                Ok(Some(key))
            }
            Ok(_) => Err("local credential key file is corrupted".to_string()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(format!("failed to read local credential key: {err}")),
        }
    }

    fn read_vault(&self) -> Result<LocalCredentialVaultV1, String> {
        match std::fs::read_to_string(&self.vault_path) {
            Ok(raw) => {
                let parsed: LocalCredentialVaultV1 = serde_json::from_str(&raw)
                    .map_err(|e| format!("invalid local credential vault: {e}"))?;
                if parsed.version != VAULT_VERSION {
                    return Err("unsupported local credential vault version".to_string());
                }
                Ok(parsed)
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                Ok(LocalCredentialVaultV1::default())
            }
            Err(err) => Err(format!("failed to read local credential vault: {err}")),
        }
    }

    fn write_vault(&self, vault: &LocalCredentialVaultV1) -> Result<(), String> {
        if vault.entries.is_empty() {
            match std::fs::remove_file(&self.vault_path) {
                Ok(()) => return Ok(()),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
                Err(err) => return Err(format!("failed to remove empty vault: {err}")),
            }
        }
        let json = serde_json::to_string(vault).map_err(|e| e.to_string())?;
        write_atomic_private(&self.vault_path, json.as_bytes())
    }
}

impl SecretBackend for LocalEncryptedSecretBackend {
    fn set_secret(&self, profile_id: &str, password: &str) -> Result<(), String> {
        let _guard = self.lock.lock();
        let mut vault = self.read_vault()?;
        let key = self.load_or_create_key(&vault)?;
        let cipher = Aes256Gcm::new_from_slice(&key)
            .map_err(|e| format!("failed to initialize local vault cipher: {e}"))?;
        let mut nonce_bytes = [0u8; 12];
        OsRng.fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let ciphertext = cipher
            .encrypt(
                nonce,
                Payload {
                    msg: password.as_bytes(),
                    aad: profile_id.as_bytes(),
                },
            )
            .map_err(|_| "failed to encrypt credential".to_string())?;

        vault.entries.insert(
            profile_id.to_string(),
            EncryptedSecretEntry {
                nonce: BASE64.encode(nonce_bytes),
                ciphertext: BASE64.encode(ciphertext),
            },
        );
        self.write_vault(&vault)
    }

    fn get_secret(&self, profile_id: &str) -> Result<Option<String>, String> {
        let _guard = self.lock.lock();
        let Some(key) = self.read_key_if_present()? else {
            return Ok(None);
        };
        let vault = self.read_vault()?;
        let Some(entry) = vault.entries.get(profile_id) else {
            return Ok(None);
        };
        let nonce_bytes = BASE64
            .decode(&entry.nonce)
            .map_err(|_| "corrupted vault nonce".to_string())?;
        if nonce_bytes.len() != 12 {
            return Err("invalid vault nonce length".to_string());
        }
        let ciphertext = BASE64
            .decode(&entry.ciphertext)
            .map_err(|_| "corrupted vault ciphertext".to_string())?;
        let cipher = Aes256Gcm::new_from_slice(&key)
            .map_err(|e| format!("failed to initialize local vault cipher: {e}"))?;
        let plaintext = cipher
            .decrypt(
                Nonce::from_slice(&nonce_bytes),
                Payload {
                    msg: &ciphertext,
                    aad: profile_id.as_bytes(),
                },
            )
            .map_err(|_| "credential authentication failed".to_string())?;
        String::from_utf8(plaintext)
            .map(Some)
            .map_err(|_| "credential plaintext is not valid UTF-8".to_string())
    }

    fn delete_secret(&self, profile_id: &str) -> Result<(), String> {
        let _guard = self.lock.lock();
        let mut vault = self.read_vault()?;
        if vault.entries.remove(profile_id).is_some() {
            self.write_vault(&vault)?;
        }
        Ok(())
    }
}

fn write_atomic_private(path: &PathBuf, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let temp = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temp).map_err(|e| e.to_string())?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    if let Err(err) = result {
        let _ = std::fs::remove_file(&temp);
        return Err(err.to_string());
    }
    std::fs::rename(&temp, path).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        e.to_string()
    })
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
    pub fn new_local(user_data_dir: PathBuf) -> Self {
        Self {
            index_path: user_data_dir.join(PROFILE_INDEX_FILE),
            backend: Box::new(LocalEncryptedSecretBackend::new(user_data_dir)),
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
        let mut index = self.read_index()?;

        let existing_pos = if let Some(pid) = profile_id {
            let pos = index.profiles.iter().position(|p| p.id == pid)?;
            Some(pos)
        } else {
            index.profiles.iter().position(|p| {
                p.server_url == credential.server_url && p.username == credential.username
            })
        };

        if existing_pos.is_none() && index.profiles.len() >= MAX_PROFILE_COUNT {
            return None;
        }

        let id = existing_pos
            .map(|i| index.profiles[i].id.clone())
            .unwrap_or_else(|| Uuid::new_v4().to_string());

        // Keep the previous secret available for rollback if the index cannot be committed.
        // If only this profile's existing ciphertext is unreadable, still allow overwriting it
        // (vault-level corruption or missing key is still rejected inside set_secret).
        let previous = if existing_pos.is_some() {
            self.backend.get_secret(&id).ok().flatten()
        } else {
            None
        };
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
            if let Some(secret) = previous {
                let _ = self.backend.set_secret(&id, &secret);
            } else {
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
            return false;
        };
        let prev_len = index.profiles.len();
        index.profiles.retain(|p| p.id != profile_id);
        let previous = if index.profiles.len() != prev_len {
            self.backend.get_secret(profile_id).ok().flatten()
        } else {
            None
        };
        if self.backend.delete_secret(profile_id).is_err() {
            return false;
        }
        if index.profiles.len() == prev_len {
            return true;
        }
        if index.default_profile_id.as_deref() == Some(profile_id) {
            index.default_profile_id = index.profiles.first().map(|p| p.id.clone());
        }
        if self.write_index(&index).is_err() {
            if let Some(secret) = previous {
                let _ = self.backend.set_secret(profile_id, &secret);
            }
            return false;
        }
        true
    }

    fn read_index(&self) -> Option<CredentialIndexV3> {
        let raw = match std::fs::read_to_string(&self.index_path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Some(CredentialIndexV3::default());
            }
            Err(_) => return None,
        };
        let parsed: CredentialIndexV3 = serde_json::from_str(&raw).ok()?;
        if parsed.version != 3 || parsed.profiles.len() > MAX_PROFILE_COUNT {
            return None;
        }
        Some(parsed)
    }

    fn write_index(&self, index: &CredentialIndexV3) -> Result<(), String> {
        let json = serde_json::to_string_pretty(index).map_err(|e| e.to_string())?;
        write_atomic_private(&self.index_path, json.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use tempfile::tempdir;

    fn test_input() -> StoredCredentialInput {
        StoredCredentialInput {
            server_url: "https://example.invalid".into(),
            username: "listener".into(),
            password: Uuid::new_v4().to_string(),
        }
    }

    #[test]
    fn rejects_unreadable_index_or_vault_without_overwriting_or_confirming_delete() {
        for file in [PROFILE_INDEX_FILE, VAULT_FILE] {
            let dir = tempdir().unwrap();
            let store = CredentialStore::new_local(dir.path().to_owned());
            let profile = store.save(&test_input(), None).unwrap();
            let path = dir.path().join(file);
            let original = std::fs::read(&path).unwrap();
            for bad in ["{", r#"{"version":99,"entries":{},"profiles":[]}"#] {
                std::fs::write(&path, bad).unwrap();
                let mut other = test_input();
                other.username = "other".into();
                assert!(store.save(&other, None).is_none());
                assert!(!store.delete(&profile.id));
                assert_eq!(std::fs::read_to_string(&path).unwrap(), bad);
            }
            std::fs::write(&path, original).unwrap();
            assert!(store.load(Some(&profile.id)).is_some());
            assert!(store.delete(&profile.id));
        }
    }

    #[test]
    fn never_replaces_missing_key_of_existing_vault() {
        let dir = tempdir().unwrap();
        let store = CredentialStore::new_local(dir.path().to_owned());
        store.save(&test_input(), None).unwrap();
        let key = dir.path().join(VAULT_KEY_FILE);
        std::fs::rename(&key, dir.path().join("backup")).unwrap();
        assert!(store.save(&test_input(), None).is_none());
        assert!(!key.exists());
    }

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

    #[test]
    fn local_encrypted_vault_persists_across_restarts_without_plaintext_or_keychain() {
        let dir = tempdir().unwrap();
        let store1 = CredentialStore::new_local(dir.path().to_path_buf());
        let saved = store1
            .save(
                &StoredCredentialInput {
                    server_url: "https://music.example.com".to_string(),
                    username: "alice".to_string(),
                    password: "my-top-secret-passphrase!".to_string(),
                },
                None,
            )
            .unwrap();

        let index_disk = std::fs::read_to_string(dir.path().join(PROFILE_INDEX_FILE)).unwrap();
        let vault_disk = std::fs::read_to_string(dir.path().join(VAULT_FILE)).unwrap();
        assert!(!index_disk.contains("my-top-secret-passphrase!"));
        assert!(!vault_disk.contains("my-top-secret-passphrase!"));
        assert!(dir.path().join(VAULT_KEY_FILE).exists());

        // Fresh store simulates next app launch auto-login restore without any OS keychain call
        let store2 = CredentialStore::new_local(dir.path().to_path_buf());
        let restored = store2.load(None).unwrap();
        assert_eq!(restored.id, saved.id);
        assert_eq!(restored.server_url, "https://music.example.com");
        assert_eq!(restored.username, "alice");
        assert_eq!(restored.password, "my-top-secret-passphrase!");

        // Deleting last profile cleans up vault file
        assert!(store2.delete(&saved.id));
        assert!(store2.load(None).is_none());
        assert!(!dir.path().join(VAULT_FILE).exists());
    }

    #[test]
    fn corrupted_single_entry_can_be_repaired_by_saving_new_password() {
        let dir = tempdir().unwrap();
        let store = CredentialStore::new_local(dir.path().to_path_buf());
        let saved = store.save(&test_input(), None).unwrap();

        let vault_path = dir.path().join(VAULT_FILE);
        let mut vault: LocalCredentialVaultV1 =
            serde_json::from_str(&std::fs::read_to_string(&vault_path).unwrap()).unwrap();
        vault.entries.get_mut(&saved.id).unwrap().ciphertext = BASE64.encode(b"corrupted-bytes");
        std::fs::write(&vault_path, serde_json::to_string(&vault).unwrap()).unwrap();

        assert!(store.load(Some(&saved.id)).is_none());

        let mut repaired = test_input();
        repaired.password = "repaired-secret".into();
        assert!(store.save(&repaired, Some(&saved.id)).is_some());
        assert_eq!(
            store.load(Some(&saved.id)).unwrap().password,
            "repaired-secret"
        );
    }

    #[test]
    fn delete_restores_secret_when_index_write_fails() {
        struct FailIndexOnDeleteBackend {
            inner: Arc<MemorySecretBackend>,
            index_path: PathBuf,
            backup_path: PathBuf,
        }
        impl SecretBackend for FailIndexOnDeleteBackend {
            fn set_secret(&self, profile_id: &str, password: &str) -> Result<(), String> {
                self.inner.set_secret(profile_id, password)
            }
            fn get_secret(&self, profile_id: &str) -> Result<Option<String>, String> {
                self.inner.get_secret(profile_id)
            }
            fn delete_secret(&self, profile_id: &str) -> Result<(), String> {
                self.inner.delete_secret(profile_id)?;
                // Block the subsequent atomic rename in write_index() by replacing the file with a directory.
                std::fs::rename(&self.index_path, &self.backup_path).unwrap();
                std::fs::create_dir(&self.index_path).unwrap();
                Ok(())
            }
        }

        let dir = tempdir().unwrap();
        let index_path = dir.path().join(PROFILE_INDEX_FILE);
        let backup_path = dir.path().join("index-backup.json");
        let memory = Arc::new(MemorySecretBackend::default());
        let store = CredentialStore::with_backend(
            dir.path().to_path_buf(),
            Box::new(FailIndexOnDeleteBackend {
                inner: memory.clone(),
                index_path: index_path.clone(),
                backup_path: backup_path.clone(),
            }),
        );

        let mut input = test_input();
        input.password = "keep-me-on-rollback".into();
        let saved = store.save(&input, None).unwrap();

        assert!(!store.delete(&saved.id));
        // Restore index file and confirm the secret was rolled back and remains loadable.
        std::fs::remove_dir(&index_path).unwrap();
        std::fs::rename(&backup_path, &index_path).unwrap();
        assert_eq!(
            store.load(Some(&saved.id)).unwrap().password,
            "keep-me-on-rollback"
        );
    }
}
