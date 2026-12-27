use std::sync::Arc;

use parking_lot::RwLock;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::credentials::{CredentialStore, StoredCredentialInput};
use crate::diagnostics::NetworkDiagnosticRecorder;
use crate::models::{
    ConnectionSuccessResult, ConnectionTestInput, ConnectionTestResult, SavedConnectionProfile,
    ServerInfo,
};
use crate::network::NetworkPolicyService;
use crate::opensubsonic::{normalize_server_url, OpenSubsonicClient};

#[derive(Debug, Clone)]
pub struct ConnectedSession {
    pub session_id: String,
    pub credential: StoredCredentialInput,
    pub profile_id: Option<String>,
    pub server: ServerInfo,
    pub credential_persistence: String,
}

impl ConnectedSession {
    pub fn account_hash(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.credential.server_url.as_bytes());
        hasher.update(b"\0");
        hasher.update(self.credential.username.as_bytes());
        hex::encode(hasher.finalize())
    }

    pub fn supports_extension(&self, name: &str) -> bool {
        self.server
            .extensions
            .iter()
            .any(|ext| ext.eq_ignore_ascii_case(name))
    }

    pub fn to_success_result(&self) -> ConnectionSuccessResult {
        ConnectionSuccessResult {
            ok: true,
            session_id: self.session_id.clone(),
            server: self.server.clone(),
            credential_persistence: self.credential_persistence.clone(),
            profile_id: self.profile_id.clone(),
        }
    }
}

pub struct ConnectionService {
    credentials: Arc<CredentialStore>,
    network_policy: Arc<NetworkPolicyService>,
    diagnostics: Arc<NetworkDiagnosticRecorder>,
    current: RwLock<Option<ConnectedSession>>,
}

impl ConnectionService {
    pub fn new(
        credentials: Arc<CredentialStore>,
        network_policy: Arc<NetworkPolicyService>,
        diagnostics: Arc<NetworkDiagnosticRecorder>,
    ) -> Self {
        Self {
            credentials,
            network_policy,
            diagnostics,
            current: RwLock::new(None),
        }
    }

    pub fn get_current_session(&self) -> Option<ConnectedSession> {
        self.current.read().clone()
    }

    pub fn get_current_session_id(&self) -> Option<String> {
        self.current.read().as_ref().map(|s| s.session_id.clone())
    }

    pub fn get_session(&self, session_id: &str) -> Option<ConnectedSession> {
        let guard = self.current.read();
        guard
            .as_ref()
            .filter(|s| s.session_id == session_id)
            .cloned()
    }

    pub async fn test(&self, input: ConnectionTestInput) -> (ConnectionTestResult, Option<String>) {
        if input.server_url.trim().is_empty()
            || input.username.trim().is_empty()
            || input.password.is_empty()
            || input.server_url.len() > 2048
            || input.username.len() > 256
            || input.password.len() > 4096
        {
            return (
                ConnectionTestResult::err(
                    "invalid-input",
                    "连接信息不完整或超出允许范围。",
                    false,
                ),
                None,
            );
        }

        let base_url = match normalize_server_url(&input.server_url, input.allow_insecure_http) {
            Ok(url) => url,
            Err(err) => {
                return (
                    ConnectionTestResult::err(err.code, err.message, err.retryable),
                    None,
                )
            }
        };

        let credential = StoredCredentialInput {
            server_url: base_url.clone(),
            username: input.username.trim().to_string(),
            password: input.password,
        };

        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        let server = match OpenSubsonicClient::test_connection(
            &client,
            &self.diagnostics,
            proxy_mode,
            &credential.server_url,
            &credential.username,
            &credential.password,
        )
        .await
        {
            Ok(s) => s,
            Err(err) => {
                return (
                    ConnectionTestResult::err(err.code, err.message, err.retryable),
                    None,
                )
            }
        };

        let (credential_persistence, saved_profile_id) = if input.remember_me {
            match self
                .credentials
                .save(&credential, input.profile_id.as_deref())
            {
                Some(profile) => ("encrypted".to_string(), Some(profile.id)),
                None => ("session-only".to_string(), None),
            }
        } else {
            ("not-requested".to_string(), None)
        };

        let session_id = Uuid::new_v4().to_string();
        let next = ConnectedSession {
            session_id: session_id.clone(),
            credential,
            profile_id: saved_profile_id.clone(),
            server: server.clone(),
            credential_persistence: credential_persistence.clone(),
        };

        let prev_session_id = {
            let mut guard = self.current.write();
            let prev = guard.as_ref().map(|s| s.session_id.clone());
            *guard = Some(next.clone());
            prev
        };

        (ConnectionTestResult::Ok(next.to_success_result()), prev_session_id)
    }

    pub async fn restore(&self) -> (Option<ConnectionSuccessResult>, Option<String>) {
        // If Rust already holds an active connected session (e.g. WebView reopened after close-to-background!),
        // return it immediately without re-probing or disrupting background playback!
        if let Some(existing) = self.get_current_session() {
            return (Some(existing.to_success_result()), None);
        }

        let Some(profile) = self.credentials.load(None) else {
            return (None, None);
        };
        let Ok(base_url) = normalize_server_url(&profile.server_url, true) else {
            return (None, None);
        };
        let credential = StoredCredentialInput {
            server_url: base_url,
            username: profile.username.trim().to_string(),
            password: profile.password,
        };

        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        let Ok(server) = OpenSubsonicClient::test_connection(
            &client,
            &self.diagnostics,
            proxy_mode,
            &credential.server_url,
            &credential.username,
            &credential.password,
        )
        .await
        else {
            return (None, None);
        };

        let next = ConnectedSession {
            session_id: Uuid::new_v4().to_string(),
            credential,
            profile_id: Some(profile.id),
            server,
            credential_persistence: "encrypted".to_string(),
        };
        let prev = {
            let mut guard = self.current.write();
            let old = guard.as_ref().map(|s| s.session_id.clone());
            *guard = Some(next.clone());
            old
        };
        (Some(next.to_success_result()), prev)
    }

    pub fn list_saved_profiles(&self) -> Vec<SavedConnectionProfile> {
        self.credentials.list()
    }

    pub async fn connect_saved(&self, profile_id: &str) -> (ConnectionTestResult, Option<String>) {
        let Some(profile) = self.credentials.load(Some(profile_id)) else {
            return (
                ConnectionTestResult::err(
                    "invalid-input",
                    "已保存的服务器不存在或凭据无法解密。",
                    false,
                ),
                None,
            );
        };
        let base_url = match normalize_server_url(&profile.server_url, true) {
            Ok(url) => url,
            Err(err) => {
                return (
                    ConnectionTestResult::err(err.code, err.message, err.retryable),
                    None,
                )
            }
        };
        let credential = StoredCredentialInput {
            server_url: base_url,
            username: profile.username.trim().to_string(),
            password: profile.password,
        };
        let client = self.network_policy.http_client();
        let proxy_mode = self.network_policy.get_proxy_mode();
        let server = match OpenSubsonicClient::test_connection(
            &client,
            &self.diagnostics,
            proxy_mode,
            &credential.server_url,
            &credential.username,
            &credential.password,
        )
        .await
        {
            Ok(s) => s,
            Err(err) => {
                return (
                    ConnectionTestResult::err(err.code, err.message, err.retryable),
                    None,
                )
            }
        };

        let selected = self.credentials.set_default(&profile.id);
        let persistence = if selected {
            "encrypted".to_string()
        } else {
            "session-only".to_string()
        };
        let next = ConnectedSession {
            session_id: Uuid::new_v4().to_string(),
            credential,
            profile_id: Some(profile.id),
            server,
            credential_persistence: persistence,
        };
        let prev = {
            let mut guard = self.current.write();
            let old = guard.as_ref().map(|s| s.session_id.clone());
            *guard = Some(next.clone());
            old
        };
        (ConnectionTestResult::Ok(next.to_success_result()), prev)
    }

    pub fn delete_saved_profile(&self, profile_id: &str) -> bool {
        if self
            .current
            .read()
            .as_ref()
            .and_then(|s| s.profile_id.as_deref())
            == Some(profile_id)
        {
            return false;
        }
        self.credentials.delete(profile_id)
    }

    pub fn disconnect(&self, session_id: &str) -> bool {
        let mut guard = self.current.write();
        if guard.as_ref().map(|s| s.session_id.as_str()) != Some(session_id) {
            return false;
        }
        *guard = None;
        true
    }

    pub fn forget(&self, session_id: &str) -> Option<ConnectedSession> {
        let session = self.get_session(session_id)?;
        if let Some(ref pid) = session.profile_id {
            if !self.credentials.delete(pid) {
                return None;
            }
        }
        self.disconnect(session_id);
        Some(session)
    }
}
