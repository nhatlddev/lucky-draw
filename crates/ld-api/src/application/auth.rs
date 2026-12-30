//! Authentication service using Argon2id password hashes and SHA-256 session tokens.

use std::sync::Arc;

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use chrono::{Duration, Utc};
use ld_core::{bytes_to_hex, sha256_hex, ROLE_BRANCH_ADMIN, ROLE_SUPER_ADMIN};
use ld_store::{AuthSessionRecord, Store, UserRecord};
use serde::Serialize;

use crate::error::ApiError;

const SESSION_DAYS: i64 = 7;
pub const COOKIE_NAME: &str = "ld_session";

#[derive(Debug, Clone, Serialize)]
pub struct AdminUserDto {
    pub id: i64,
    pub username: String,
    pub role: String,
    pub branch_id: Option<i64>,
    pub branch_name: Option<String>,
    pub created_at: String,
}

impl From<UserRecord> for AdminUserDto {
    fn from(u: UserRecord) -> Self {
        Self {
            id: u.id,
            username: u.username,
            role: u.role,
            branch_id: u.branch_id,
            branch_name: u.branch_name,
            created_at: u.created_at,
        }
    }
}

fn hash_password(password: &str) -> Result<String, ApiError> {
    if password.len() < 6 {
        return Err(ApiError::bad_request(
            "WEAK_PASSWORD",
            "Password must be at least 6 characters.",
        ));
    }

    let mut salt_bytes = [0u8; 16];
    getrandom::fill(&mut salt_bytes).map_err(|e| ApiError::internal(format!("csprng error: {e}")))?;
    let salt = SaltString::encode_b64(&salt_bytes)
        .map_err(|e| ApiError::internal(format!("salt error: {e}")))?;
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| ApiError::internal(format!("hash error: {e}")))
}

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
        self.issue_session(user.id, &user.username, &user.role, user.branch_id, user.branch_name)
            .await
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
        self.issue_session(user.id, &user.username, &user.role, user.branch_id, user.branch_name)
            .await
    }

    pub async fn list_users(&self) -> Result<Vec<AdminUserDto>, ApiError> {
        Ok(self
            .store
            .list_users()
            .await?
            .into_iter()
            .map(AdminUserDto::from)
            .collect())
    }

    pub async fn create_managed_user(
        &self,
        username: &str,
        password: &str,
        role: &str,
        branch_id: Option<i64>,
    ) -> Result<AdminUserDto, ApiError> {
        let uname = username.trim();
        if uname.len() < 3 {
            return Err(ApiError::bad_request(
                "INVALID_USERNAME",
                "Username must be at least 3 characters.",
            ));
        }

        let normalized_role = role.trim();
        let resolved_branch_id = match normalized_role {
            ROLE_SUPER_ADMIN => None,
            ROLE_BRANCH_ADMIN => {
                let bid = branch_id.ok_or_else(|| {
                    ApiError::bad_request(
                        "BRANCH_REQUIRED",
                        "A fixed branch must be selected for branch admin accounts.",
                    )
                })?;
                let _ = self.store.get_branch(bid).await?;
                Some(bid)
            }
            _ => {
                return Err(ApiError::bad_request(
                    "INVALID_ROLE",
                    "Role must be 'admin' or 'branch_admin'.",
                ));
            }
        };

        let hash = hash_password(password)?;
        let created = self
            .store
            .create_user(uname, &hash, normalized_role, resolved_branch_id)
            .await?;
        Ok(AdminUserDto::from(created))
    }

    pub async fn reset_user_password(&self, user_id: i64, new_password: &str) -> Result<(), ApiError> {
        let hash = hash_password(new_password)?;
        Ok(self.store.update_user_password(user_id, &hash).await?)
    }

    pub async fn delete_user(&self, actor_user_id: i64, target_user_id: i64) -> Result<(), ApiError> {
        if actor_user_id == target_user_id {
            return Err(ApiError::bad_request(
                "CANNOT_DELETE_SELF",
                "You cannot delete your own account.",
            ));
        }

        let target = self
            .store
            .find_user_by_id(target_user_id)
            .await?
            .ok_or_else(|| ApiError::not_found("NOT_FOUND", "User not found."))?;
        if target.role == ROLE_SUPER_ADMIN && target.branch_id.is_none() {
            let super_count = self
                .store
                .list_users()
                .await?
                .into_iter()
                .filter(|u| u.role == ROLE_SUPER_ADMIN && u.branch_id.is_none())
                .count();
            if super_count <= 1 {
                return Err(ApiError::bad_request(
                    "LAST_SUPER_ADMIN",
                    "Cannot delete the last super admin account.",
                ));
            }
        }

        Ok(self.store.delete_user(target_user_id).await?)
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

    async fn create_admin(&self, username: &str, password: &str) -> Result<UserRecord, ApiError> {
        let uname = username.trim();
        if uname.len() < 3 {
            return Err(ApiError::bad_request("INVALID_USERNAME", "Username must be at least 3 characters."));
        }

        let hash = hash_password(password)?;
        Ok(self.store.create_user(uname, &hash, ROLE_SUPER_ADMIN, None).await?)
    }

    async fn issue_session(
        &self,
        user_id: i64,
        username: &str,
        role: &str,
        branch_id: Option<i64>,
        branch_name: Option<String>,
    ) -> Result<(String, AuthSessionRecord), ApiError> {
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
                branch_id,
                branch_name,
                expires_at,
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn managed_users_enforce_branch_and_super_admin_guards() {
        let store = Arc::new(Store::open_in_memory().unwrap());
        let branch = store.ensure_branch("Bình Dương").await.unwrap();
        let auth = AuthService::new(store);

        let (_, root_sess) = auth.setup_first_admin("superadmin", "secret123").await.unwrap();
        assert!(root_sess.is_super_admin());

        let err = auth
            .create_managed_user("bad_branch", "secret123", ROLE_BRANCH_ADMIN, None)
            .await
            .unwrap_err();
        assert_eq!(err.code, "BRANCH_REQUIRED");

        let ba = auth
            .create_managed_user("bd_admin", "secret123", ROLE_BRANCH_ADMIN, Some(branch.id))
            .await
            .unwrap();
        assert_eq!(ba.role, ROLE_BRANCH_ADMIN);
        assert_eq!(ba.branch_id, Some(branch.id));
        assert_eq!(ba.branch_name.as_deref(), Some("Bình Dương"));

        let (ba_tok, ba_sess) = auth.login("bd_admin", "secret123").await.unwrap();
        assert!(!ba_sess.is_super_admin());
        assert!(auth.verify_token(&ba_tok).await.unwrap().is_some());

        auth.reset_user_password(ba.id, "newsecret123").await.unwrap();
        assert!(auth.verify_token(&ba_tok).await.unwrap().is_none());
        assert!(auth.login("bd_admin", "newsecret123").await.is_ok());

        let self_del = auth.delete_user(root_sess.user_id, root_sess.user_id).await.unwrap_err();
        assert_eq!(self_del.code, "CANNOT_DELETE_SELF");

        let last_err = auth.delete_user(ba.id, root_sess.user_id).await.unwrap_err();
        assert_eq!(last_err.code, "LAST_SUPER_ADMIN");

        auth.delete_user(root_sess.user_id, ba.id).await.unwrap();
        assert_eq!(auth.list_users().await.unwrap().len(), 1);
    }
}
