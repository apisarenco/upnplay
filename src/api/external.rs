use crate::api::{AppState, resolve_current_user};
use crate::config::ExternalHeaderRule;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Request, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum_extra::extract::CookieJar;
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Per-request external/HTTPS classification inserted into request extensions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RequestContext {
    pub is_external: bool,
    pub is_https: bool,
}

/// Sliding-window per-IP login rate limiter to protect against credential brute-forcing
/// and Argon2id CPU exhaustion on internet-facing endpoints.
#[derive(Default)]
pub struct LoginRateLimiter {
    attempts: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl LoginRateLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Checks whether `key` is within `max_per_min` attempts in the last 60 seconds.
    /// Records the attempt if allowed; returns `Err(retry_after_secs)` if rate-limited.
    pub fn check_and_record(&self, key: &str, max_per_min: u32) -> Result<(), u64> {
        if max_per_min == 0 {
            return Ok(());
        }
        let now = Instant::now();
        let window = Duration::from_secs(60);
        let mut guard = self.attempts.lock().unwrap_or_else(|e| e.into_inner());

        // Opportunistic pruning if map grows large under distributed scans
        if guard.len() > 2048 {
            guard.retain(|_, q| {
                while let Some(&front) = q.front() {
                    if now.duration_since(front) >= window {
                        q.pop_front();
                    } else {
                        break;
                    }
                }
                !q.is_empty()
            });
        }

        let entry = guard.entry(key.to_string()).or_default();
        while let Some(&front) = entry.front() {
            if now.duration_since(front) >= window {
                entry.pop_front();
            } else {
                break;
            }
        }

        if entry.len() >= max_per_min as usize {
            let retry_after = entry
                .front()
                .map(|&oldest| window.saturating_sub(now.duration_since(oldest)).as_secs().max(1))
                .unwrap_or(60);
            return Err(retry_after);
        }

        entry.push_back(now);
        Ok(())
    }
}

/// Extracts a client identifier for login rate limiting from proxy headers when present.
pub fn extract_client_key(headers: &HeaderMap) -> String {
    if let Some(ip) = headers
        .get("cf-connecting-ip")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return ip.to_string();
    }
    if let Some(xff) = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return xff.to_string();
    }
    if let Some(real_ip) = headers
        .get("x-real-ip")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return real_ip.to_string();
    }
    "direct".to_string()
}

/// Returns true if any configured `ExternalHeaderRule` matches the incoming request headers.
pub fn detect_external(headers: &HeaderMap, rules: &[ExternalHeaderRule]) -> bool {
    for rule in rules {
        let name = rule.name.trim();
        if name.is_empty() {
            continue;
        }
        let Ok(header_name) = HeaderName::from_bytes(name.as_bytes()) else {
            continue;
        };
        for val in headers.get_all(&header_name) {
            let Ok(val_str) = val.to_str() else {
                continue;
            };
            let trimmed = val_str.trim();
            if trimmed.is_empty() {
                continue;
            }
            match rule.value.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                Some(expected) => {
                    if trimmed == expected {
                        return true;
                    }
                }
                None => return true,
            }
        }
    }
    false
}

/// Returns true if proxy headers indicate the client connected over HTTPS.
pub fn detect_https(headers: &HeaderMap, trust_forwarded_proto: bool) -> bool {
    if !trust_forwarded_proto {
        return false;
    }
    if let Some(proto) = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(str::trim)
        && proto.eq_ignore_ascii_case("https")
    {
        return true;
    }
    if let Some(cf_visitor) = headers.get("cf-visitor").and_then(|v| v.to_str().ok())
        && cf_visitor.contains("\"https\"")
    {
        return true;
    }
    false
}

/// Returns true if `path` is a UPnP/DLNA endpoint (always blocked on external requests).
pub fn is_upnp_path(path: &str) -> bool {
    path == "/upnp" || path.starts_with("/upnp/")
}

/// Returns true if `path` requires an authenticated user session when accessed externally.
/// SPA routes, `/api/health`, `/api/ui-config`, and `/api/{auth,admin}/{login,logout}` remain accessible.
pub fn requires_external_auth(path: &str) -> bool {
    if path == "/stream" || path.starts_with("/stream/") {
        return true;
    }
    if path == "/api" || path.starts_with("/api/") {
        return !matches!(
            path,
            "/api/health"
                | "/api/ui-config"
                | "/api/auth/login"
                | "/api/auth/logout"
                | "/api/admin/login"
                | "/api/admin/logout"
        );
    }
    false
}

fn attach_security_headers(resp: &mut Response) {
    let headers = resp.headers_mut();
    headers
        .entry(HeaderName::from_static("x-content-type-options"))
        .or_insert_with(|| HeaderValue::from_static("nosniff"));
    headers
        .entry(HeaderName::from_static("x-frame-options"))
        .or_insert_with(|| HeaderValue::from_static("DENY"));
    headers
        .entry(HeaderName::from_static("referrer-policy"))
        .or_insert_with(|| HeaderValue::from_static("same-origin"));
}

/// Axum middleware that classifies requests as external/HTTPS, blocks `/upnp/*` externally,
/// enforces authentication on all protected external routes, and sets baseline security headers.
pub async fn external_access_middleware(
    State((state, force_external)): State<(AppState, bool)>,
    mut req: Request<Body>,
    next: Next,
) -> Response {
    let cfg = state.config.load();
    let is_external = force_external || detect_external(req.headers(), &cfg.external_access.headers);
    let is_https = detect_https(req.headers(), cfg.external_access.trust_forwarded_proto);

    req.extensions_mut().insert(RequestContext {
        is_external,
        is_https,
    });

    if is_external {
        let path = req.uri().path();
        if is_upnp_path(path) {
            let mut resp = StatusCode::NOT_FOUND.into_response();
            attach_security_headers(&mut resp);
            return resp;
        }
        if requires_external_auth(path) {
            let jar = CookieJar::from_headers(req.headers());
            let user = resolve_current_user(&state, &jar).await;
            if !user.is_authenticated() {
                let mut resp = StatusCode::UNAUTHORIZED.into_response();
                attach_security_headers(&mut resp);
                return resp;
            }
        }
    }

    let mut resp = next.run(req).await;
    attach_security_headers(&mut resp);
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_external_headers_by_presence_and_value() {
        let rules = vec![
            ExternalHeaderRule {
                name: "X-UPnPlay-External".into(),
                value: Some("1".into()),
            },
            ExternalHeaderRule {
                name: "CF-Connecting-IP".into(),
                value: None,
            },
        ];

        let empty = HeaderMap::new();
        assert!(!detect_external(&empty, &rules));

        let mut wrong_val = HeaderMap::new();
        wrong_val.insert("x-upnplay-external", HeaderValue::from_static("0"));
        assert!(!detect_external(&wrong_val, &rules));

        let mut right_val = HeaderMap::new();
        right_val.insert("x-upnplay-external", HeaderValue::from_static("1"));
        assert!(detect_external(&right_val, &rules));

        let mut cf = HeaderMap::new();
        cf.insert("cf-connecting-ip", HeaderValue::from_static("203.0.113.42"));
        assert!(detect_external(&cf, &rules));
    }

    #[test]
    fn detects_https_from_forwarded_headers() {
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-proto", HeaderValue::from_static("https"));
        assert!(detect_https(&h, true));
        assert!(!detect_https(&h, false));

        let mut cf = HeaderMap::new();
        cf.insert(
            "cf-visitor",
            HeaderValue::from_static("{\"scheme\":\"https\"}"),
        );
        assert!(detect_https(&cf, true));

        let mut http = HeaderMap::new();
        http.insert("x-forwarded-proto", HeaderValue::from_static("http"));
        assert!(!detect_https(&http, true));
    }

    #[test]
    fn classifies_external_routes_correctly() {
        assert!(is_upnp_path("/upnp/device.xml"));
        assert!(is_upnp_path("/upnp/control/ContentDirectory"));
        assert!(!is_upnp_path("/api/albums"));

        assert!(!requires_external_auth("/"));
        assert!(!requires_external_auth("/assets/app.js"));
        assert!(!requires_external_auth("/albums/42"));
        assert!(!requires_external_auth("/api/health"));
        assert!(!requires_external_auth("/api/ui-config"));
        assert!(!requires_external_auth("/api/auth/login"));
        assert!(!requires_external_auth("/api/auth/logout"));
        assert!(!requires_external_auth("/api/admin/login"));

        assert!(requires_external_auth("/api/albums"));
        assert!(requires_external_auth("/api/art/12"));
        assert!(requires_external_auth("/api/art/proxy"));
        assert!(requires_external_auth("/api/scan/refresh"));
        assert!(requires_external_auth("/api/playlists/shared/abc"));
        assert!(requires_external_auth("/api/cast/renderers"));
        assert!(requires_external_auth("/api/ws"));
        assert!(requires_external_auth("/stream/99"));
    }

    #[test]
    fn login_rate_limiter_enforces_per_minute_cap() {
        let limiter = LoginRateLimiter::new();
        assert!(limiter.check_and_record("1.2.3.4", 2).is_ok());
        assert!(limiter.check_and_record("1.2.3.4", 2).is_ok());
        assert!(limiter.check_and_record("1.2.3.4", 2).is_err());
        // Separate IP still allowed
        assert!(limiter.check_and_record("5.6.7.8", 2).is_ok());
        // Disabled when max == 0
        assert!(limiter.check_and_record("1.2.3.4", 0).is_ok());
    }
}
