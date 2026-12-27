use crate::config::{AppConfig, UserConfig};
use anyhow::{Result, anyhow};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use rand::RngCore;
use subtle::ConstantTimeEq;
use tracing::warn;

pub const SESSION_COOKIE_NAME: &str = "upnplay_session";
pub const LEGACY_SESSION_COOKIE_NAME: &str = "upnplay_admin_session";

/// Checks whether any configured user password is stored in cleartext.
/// Logs a startup warning recommending Argon2 PHC hashes.
pub fn warn_if_cleartext_passwords(cfg: &AppConfig) {
    for user in cfg.effective_users() {
        if !user.password.is_empty() && !user.password.starts_with("$argon2") {
            warn!(
                username = %user.username,
                "user password is configured in cleartext; consider replacing it with a PHC Argon2 hash ($argon2id$...)"
            );
        }
    }
}

/// Verifies a single password against either a PHC Argon2 hash (auto-detected via "$argon2")
/// or a cleartext password (constant-time byte comparison).
pub fn verify_password(stored: &str, candidate: &str) -> bool {
    if stored.is_empty() {
        return false;
    }
    if stored.starts_with("$argon2") {
        let Ok(parsed_hash) = PasswordHash::new(stored) else {
            return false;
        };
        Argon2::default()
            .verify_password(candidate.as_bytes(), &parsed_hash)
            .is_ok()
    } else {
        stored.as_bytes().ct_eq(candidate.as_bytes()).into()
    }
}

/// Verifies username and password against all configured effective users.
/// Returns the matching `UserConfig` on success.
pub fn verify_user_credentials(
    cfg: &AppConfig,
    username: &str,
    password: &str,
) -> Option<UserConfig> {
    let mut matched: Option<UserConfig> = None;
    for user in cfg.effective_users() {
        let user_ok: bool = user.username.as_bytes().ct_eq(username.as_bytes()).into();
        if user_ok && verify_password(&user.password, password) {
            matched = Some(user);
        }
    }
    matched
}

pub fn generate_session_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// Generates a PHC-encoded Argon2id password hash suitable for `config.yaml`.
pub fn hash_password(password: &str) -> Result<String> {
    if password.is_empty() {
        return Err(anyhow!("password must not be empty"));
    }
    let salt = SaltString::generate(&mut rand::thread_rng());
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| anyhow!("failed to hash password with Argon2: {e}"))
}

/// Generates a 256-bit cryptographically random hex token for secret playlist share permalinks.
pub fn generate_share_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::UserRole;

    #[test]
    fn verifies_cleartext_and_argon2_users() {
        let hash = hash_password("super-secret").unwrap();

        let mut cfg = AppConfig::default();
        cfg.users = vec![
            UserConfig {
                username: "alice".into(),
                password: hash,
                role: UserRole::Admin,
                include_paths: vec![],
                exclude_paths: vec![],
                tabs: None,
            },
            UserConfig {
                username: "bob".into(),
                password: "bob-password".into(),
                role: UserRole::User,
                include_paths: vec![],
                exclude_paths: vec![],
                tabs: None,
            },
        ];

        let a = verify_user_credentials(&cfg, "alice", "super-secret").unwrap();
        assert_eq!(a.role, UserRole::Admin);
        assert!(verify_user_credentials(&cfg, "alice", "wrong").is_none());

        let b = verify_user_credentials(&cfg, "bob", "bob-password").unwrap();
        assert_eq!(b.role, UserRole::User);
        assert!(verify_user_credentials(&cfg, "bob", "nope").is_none());
        assert!(verify_user_credentials(&cfg, "anonymous", "").is_none());
    }

    #[test]
    fn share_tokens_are_high_entropy_and_unique() {
        let t1 = generate_share_token();
        let t2 = generate_share_token();
        assert_eq!(t1.len(), 64);
        assert_ne!(t1, t2);
    }
}
