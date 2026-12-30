//! Authentication service using Argon2id password hashes and SHA-256 session tokens.

use std::sync::Arc;

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use chrono::{Duration, Utc};
use ld_core::{bytes_to_hex, sha256_hex};
use ld_store::{AuthSessionRecord, Store};

use crate::error::ApiError;

const SESSION_DAYS: i64 = 7;
pub const COOKIE_NAME: &str = "ld_session";

pub struct AuthService {
    store: Arc<Store>,
}

impl AuthService {
    pub fn new(store: Arc<Store>) -> Self {
        Self { store }
    }

    pub async fn has_users(&self) -> Result<bool, ApiError> {
        Ok(self.store.count_users().await? > 0)
    }

    pub async fn bootstrap_admin(&self, username: &str, password: &str) -> Result<bool, ApiError> {
        if self.has_users().await? {
            return Ok(false);
        }

        self.create_admin(username, password).await?;
        Ok(true)
    }

    pub async fn setup_first_admin(&self, username: &str, password: &str) -> Result<(String, AuthSessionRecord), ApiError> {
        if self.has_users().await? {
            return Err(ApiError::conflict("ALREADY_SETUP", "Admin account has already been configured."));
        }

        let user = self.create_admin(username, password).await?;
        self.issue_session(user.id, &user.username, &user.role).await
    }

    pub async fn login(&self, username: &str, password: &str) -> Result<(String, AuthSessionRecord), ApiError> {
        let user = self
            .store
            .find_user_by_username(username.trim())
            .await?
            .ok_or_else(|| ApiError::unauthorized("INVALID_CREDENTIALS", "Invalid username or password."))?;
        let parsed = PasswordHash::new(&user.password_hash)
            .map_err(|_| ApiError::internal("corrupt password hash"))?;
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .map_err(|_| ApiError::unauthorized("INVALID_CREDENTIALS", "Invalid username or password."))?;
        self.issue_session(user.id, &user.username, &user.role).await
    }

    pub async fn verify_user_password(&self, username: &str, password: &str) -> Result<(), ApiError> {
        if password.is_empty() {
            return Err(ApiError::unauthorized("INVALID_PASSWORD", "Password is required."));
        }

        let user = self
            .store
            .find_user_by_username(username.trim())
            .await?
            .ok_or_else(|| ApiError::unauthorized("INVALID_PASSWORD", "Invalid password."))?;
        let parsed = PasswordHash::new(&user.password_hash)
            .map_err(|_| ApiError::internal("corrupt password hash"))?;
        Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .map_err(|_| ApiError::unauthorized("INVALID_PASSWORD", "Invalid password."))
    }

    pub async fn verify_token(&self, token: &str) -> Result<Option<AuthSessionRecord>, ApiError> {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }

        let hash = sha256_hex(trimmed);
        Ok(self.store.find_auth_session(&hash, &ld_store::now_utc()).await?)
    }

    pub async fn logout(&self, token: &str) -> Result<(), ApiError> {
        let trimmed = token.trim();
        if !trimmed.is_empty() {
            self.store.delete_auth_session(&sha256_hex(trimmed)).await?;
        }

        Ok(())
    }

    async fn create_admin(&self, username: &str, password: &str) -> Result<ld_store::UserRecord, ApiError> {
        let uname = username.trim();
        if uname.len() < 3 {
            return Err(ApiError::bad_request("INVALID_USERNAME", "Username must be at least 3 characters."));
        }

        if password.len() < 6 {
            return Err(ApiError::bad_request("WEAK_PASSWORD", "Password must be at least 6 characters."));
        }

        let mut salt_bytes = [0u8; 16];
        getrandom::fill(&mut salt_bytes).map_err(|e| ApiError::internal(format!("csprng error: {e}")))?;
        let salt = SaltString::encode_b64(&salt_bytes)
            .map_err(|e| ApiError::internal(format!("salt error: {e}")))?;
        let hash = Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map_err(|e| ApiError::internal(format!("hash error: {e}")))?
            .to_string();
        Ok(self.store.create_user(uname, &hash, "admin").await?)
    }

    async fn issue_session(&self, user_id: i64, username: &str, role: &str) -> Result<(String, AuthSessionRecord), ApiError> {
        let mut raw = [0u8; 32];
        getrandom::fill(&mut raw).map_err(|e| ApiError::internal(format!("csprng error: {e}")))?;
        let token = bytes_to_hex(&raw);
        let token_hash = sha256_hex(&token);
        let expires_at = (Utc::now() + Duration::days(SESSION_DAYS))
            .format("%Y-%m-%dT%H:%M:%SZ")
            .to_string();
        self.store.create_auth_session(&token_hash, user_id, &expires_at).await?;
        Ok((
            token,
            AuthSessionRecord {
                token_hash,
                user_id,
                username: username.to_string(),
                role: role.to_string(),
                expires_at,
            },
        ))
    }
}
