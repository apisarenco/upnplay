use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub server: ServerConfig,
    #[serde(default)]
    pub external_access: ExternalAccessConfig,
    #[serde(default)]
    pub paths: PathsConfig,
    #[serde(default)]
    pub features: FeaturesConfig,
    #[serde(default)]
    pub ui: UiConfig,
    #[serde(default)]
    pub users: Vec<UserConfig>,
    #[serde(default)]
    pub anonymous: AnonymousConfig,
    #[serde(default)]
    pub scanning: ScanningConfig,
    #[serde(default)]
    pub deduplication: DeduplicationConfig,
    #[serde(default)]
    pub search: SearchConfig,
    #[serde(default)]
    pub plugins: HashMap<String, serde_json::Value>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            server: ServerConfig::default(),
            external_access: ExternalAccessConfig::default(),
            paths: PathsConfig::default(),
            features: FeaturesConfig::default(),
            ui: UiConfig::default(),
            users: Vec::new(),
            anonymous: AnonymousConfig::default(),
            scanning: ScanningConfig::default(),
            deduplication: DeduplicationConfig::default(),
            search: SearchConfig::default(),
            plugins: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    #[serde(default = "default_listen_ip")]
    pub listen_ip: String,
    #[serde(default = "default_http_port")]
    pub http_port: u16,
    #[serde(default)]
    pub external_http_port: Option<u16>,
    #[serde(default = "default_ssdp_interface")]
    pub ssdp_interface: String,
    #[serde(default = "default_friendly_name")]
    pub friendly_name: String,
    #[serde(default)]
    pub icon_path: Option<PathBuf>,
    #[serde(default)]
    pub udn: Option<String>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            listen_ip: default_listen_ip(),
            http_port: default_http_port(),
            external_http_port: None,
            ssdp_interface: default_ssdp_interface(),
            friendly_name: default_friendly_name(),
            icon_path: None,
            udn: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExternalHeaderRule {
    /// Header name (matched case-insensitively), e.g. "X-UPnPlay-External" or "CF-Connecting-IP".
    pub name: String,
    /// Optional exact value match. If omitted/None, any non-empty header value classifies the request as external.
    #[serde(default)]
    pub value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalAccessConfig {
    /// Requests arriving on the main `http_port` matching any rule are classified as external.
    #[serde(default)]
    pub headers: Vec<ExternalHeaderRule>,
    /// Maximum login attempts per minute per client IP (0 disables rate limiting).
    #[serde(default = "default_login_rate_limit")]
    pub login_rate_limit_per_minute: u32,
    /// Mark session cookies `Secure` when `X-Forwarded-Proto: https` (or Cloudflare HTTPS) is present.
    #[serde(default = "default_true")]
    pub trust_forwarded_proto: bool,
    /// Optional explicit CORS allowed origins. Empty = same-origin only.
    #[serde(default)]
    pub cors_allowed_origins: Vec<String>,
}

impl Default for ExternalAccessConfig {
    fn default() -> Self {
        Self {
            headers: Vec::new(),
            login_rate_limit_per_minute: default_login_rate_limit(),
            trust_forwarded_proto: true,
            cors_allowed_origins: Vec::new(),
        }
    }
}

fn default_login_rate_limit() -> u32 {
    10
}

fn default_listen_ip() -> String {
    "0.0.0.0".to_string()
}
fn default_http_port() -> u16 {
    8080
}
fn default_ssdp_interface() -> String {
    "eth0".to_string()
}
fn default_friendly_name() -> String {
    "UPnPlay".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaFolderConfig {
    pub id: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PathsConfig {
    #[serde(default = "default_db_path")]
    pub db_path: PathBuf,
    #[serde(default = "default_art_cache_dir")]
    pub art_cache_dir: PathBuf,
    #[serde(default = "default_trash_dir")]
    pub trash_dir: PathBuf,
    #[serde(default = "default_plugins_dir")]
    pub plugins_dir: PathBuf,
    #[serde(default)]
    pub media_folders: Vec<MediaFolderConfig>,
}

impl Default for PathsConfig {
    fn default() -> Self {
        Self {
            db_path: default_db_path(),
            art_cache_dir: default_art_cache_dir(),
            trash_dir: default_trash_dir(),
            plugins_dir: default_plugins_dir(),
            media_folders: Vec::new(),
        }
    }
}

fn default_db_path() -> PathBuf {
    PathBuf::from("./data/upnplay.sqlite")
}
fn default_art_cache_dir() -> PathBuf {
    PathBuf::from("./data/art-cache")
}
fn default_trash_dir() -> PathBuf {
    PathBuf::from("./data/trash")
}
fn default_plugins_dir() -> PathBuf {
    PathBuf::from("./data/plugins")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeaturesConfig {
    #[serde(default = "default_true")]
    pub upnp_media_server: bool,
    #[serde(default = "default_true")]
    pub upnp_control_point: bool,
    #[serde(default = "default_true")]
    pub playlists: bool,
    #[serde(default = "default_true")]
    pub favorites: bool,
    #[serde(default = "default_true")]
    pub search: bool,
    #[serde(default = "default_true")]
    pub stream_counts: bool,
    #[serde(default)]
    pub transcoding: bool,
    #[serde(default = "default_true")]
    pub deduplication: bool,
    #[serde(default = "default_true")]
    pub plugins: bool,
    #[serde(default = "default_true")]
    pub inotify: bool,
    #[serde(default = "default_true")]
    pub admin_ui: bool,
    #[serde(default = "default_true")]
    pub tag_writeback: bool,
}

impl Default for FeaturesConfig {
    fn default() -> Self {
        Self {
            upnp_media_server: true,
            upnp_control_point: true,
            playlists: true,
            favorites: true,
            search: true,
            stream_counts: true,
            transcoding: false,
            deduplication: true,
            plugins: true,
            inotify: true,
            admin_ui: true,
            tag_writeback: true,
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiConfig {
    #[serde(default = "default_theme")]
    pub default_theme: String,
    #[serde(default = "default_view")]
    pub default_view: String,
    #[serde(default = "default_tabs")]
    pub tabs: Vec<String>,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            default_theme: default_theme(),
            default_view: default_view(),
            tabs: default_tabs(),
        }
    }
}

fn default_theme() -> String {
    "system".to_string()
}
fn default_view() -> String {
    "tiles".to_string()
}
fn default_tabs() -> Vec<String> {
    vec![
        "albums".into(),
        "artists".into(),
        "tracks".into(),
        "files".into(),
        "playlists".into(),
        "favorites".into(),
    ]
}

pub const ANONYMOUS_USERNAME: &str = "anonymous";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UserRole {
    Admin,
    User,
    Anonymous,
}

impl UserRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            UserRole::Admin => "admin",
            UserRole::User => "user",
            UserRole::Anonymous => "anonymous",
        }
    }
}

fn default_user_role() -> UserRole {
    UserRole::User
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserConfig {
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default = "default_user_role")]
    pub role: UserRole,
    #[serde(default)]
    pub include_paths: Vec<String>,
    #[serde(default)]
    pub exclude_paths: Vec<String>,
    #[serde(default)]
    pub tabs: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AnonymousConfig {
    #[serde(default)]
    pub include_paths: Vec<String>,
    #[serde(default)]
    pub exclude_paths: Vec<String>,
    #[serde(default)]
    pub tabs: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathRule {
    pub folder_id: Option<String>,
    pub rel_prefix: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PathFilter {
    pub includes: Vec<PathRule>,
    pub excludes: Vec<PathRule>,
}

impl PathFilter {
    pub fn from_config(
        includes: &[String],
        excludes: &[String],
        media_folders: &[MediaFolderConfig],
    ) -> Self {
        Self {
            includes: includes
                .iter()
                .filter_map(|p| normalize_path_rule(p, media_folders))
                .collect(),
            excludes: excludes
                .iter()
                .filter_map(|p| normalize_path_rule(p, media_folders))
                .collect(),
        }
    }

    pub fn is_unrestricted(&self) -> bool {
        self.includes.is_empty() && self.excludes.is_empty()
    }

    pub fn matches(&self, folder_id: &str, relative_path: &str) -> bool {
        let rel = normalize_slashes(relative_path);
        let rel = rel.trim_matches('/');
        let included = if self.includes.is_empty() {
            true
        } else {
            self.includes.iter().any(|r| rule_matches(r, folder_id, rel))
        };
        if !included {
            return false;
        }
        !self.excludes.iter().any(|r| rule_matches(r, folder_id, rel))
    }

    /// Appends parameterized SQL `AND (...)` predicates onto a `QueryBuilder`
    /// filtering rows joined to `media_files` under `mf_alias`.
    pub fn push_sql(&self, qb: &mut sqlx::QueryBuilder<'_, sqlx::Sqlite>, mf_alias: &str) {
        if !self.includes.is_empty() {
            qb.push(" AND (");
            for (i, rule) in self.includes.iter().enumerate() {
                if i > 0 {
                    qb.push(" OR ");
                }
                push_rule_sql(qb, mf_alias, rule);
            }
            qb.push(")");
        }
        if !self.excludes.is_empty() {
            qb.push(" AND NOT (");
            for (i, rule) in self.excludes.iter().enumerate() {
                if i > 0 {
                    qb.push(" OR ");
                }
                push_rule_sql(qb, mf_alias, rule);
            }
            qb.push(")");
        }
    }
}

fn normalize_slashes(s: &str) -> String {
    s.replace('\\', "/")
}

fn normalize_path_rule(raw: &str, media_folders: &[MediaFolderConfig]) -> Option<PathRule> {
    let trimmed = normalize_slashes(raw.trim());
    if trimmed.is_empty() {
        return None;
    }

    // 1. Check absolute/configured media folder path prefix match
    for mf in media_folders {
        let mf_str = normalize_slashes(&mf.path.to_string_lossy());
        let mf_norm = mf_str.trim_end_matches('/');
        if !mf_norm.is_empty() {
            let candidate = trimmed.trim_end_matches('/');
            if candidate == mf_norm {
                return Some(PathRule {
                    folder_id: Some(mf.id.clone()),
                    rel_prefix: String::new(),
                });
            }
            if let Some(rest) = candidate.strip_prefix(&format!("{mf_norm}/")) {
                return Some(PathRule {
                    folder_id: Some(mf.id.clone()),
                    rel_prefix: rest.trim_matches('/').to_string(),
                });
            }
        }
    }

    // 2. Check "<media_folder_id>:<relative_path>" syntax
    if let Some((prefix_id, rest)) = trimmed.split_once(':')
        && media_folders.iter().any(|mf| mf.id == prefix_id)
    {
        return Some(PathRule {
            folder_id: Some(prefix_id.to_string()),
            rel_prefix: rest.trim_start_matches("./").trim_matches('/').to_string(),
        });
    }

    // 3. Relative path inside any media folder
    let rel = trimmed
        .trim_start_matches("./")
        .trim_matches('/')
        .to_string();
    if rel.is_empty() {
        return None;
    }
    Some(PathRule {
        folder_id: None,
        rel_prefix: rel,
    })
}

fn rule_matches(rule: &PathRule, folder_id: &str, rel_path: &str) -> bool {
    if let Some(ref fid) = rule.folder_id
        && fid != folder_id
    {
        return false;
    }
    if rule.rel_prefix.is_empty() {
        return true;
    }
    rel_path == rule.rel_prefix
        || rel_path
            .strip_prefix(&rule.rel_prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn escape_like_prefix(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for ch in s.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out.push_str("/%");
    out
}

fn push_rule_sql(
    qb: &mut sqlx::QueryBuilder<'_, sqlx::Sqlite>,
    mf_alias: &str,
    rule: &PathRule,
) {
    if rule.rel_prefix.is_empty() {
        if let Some(ref fid) = rule.folder_id {
            qb.push(format!("{mf_alias}.media_folder_id = "));
            qb.push_bind(fid.clone());
        } else {
            qb.push("1 = 1");
        }
        return;
    }

    let like_pat = escape_like_prefix(&rule.rel_prefix);
    if let Some(ref fid) = rule.folder_id {
        qb.push(format!("({mf_alias}.media_folder_id = "));
        qb.push_bind(fid.clone());
        qb.push(format!(" AND ({mf_alias}.relative_path = "));
        qb.push_bind(rule.rel_prefix.clone());
        qb.push(format!(" OR {mf_alias}.relative_path LIKE "));
        qb.push_bind(like_pat);
        qb.push(" ESCAPE '\\'))");
    } else {
        qb.push(format!("({mf_alias}.relative_path = "));
        qb.push_bind(rule.rel_prefix.clone());
        qb.push(format!(" OR {mf_alias}.relative_path LIKE "));
        qb.push_bind(like_pat);
        qb.push(" ESCAPE '\\')");
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginAutoMode {
    /// Calls the plugin even when art is already available from tags or files (still respects admin overrides).
    FullOverride,
    /// Calls the plugin only when art or metadata is missing; preserves local tag/folder art.
    #[default]
    Full,
    /// Calls the plugin automatically only on entities with an explicit platform ID saved for this plugin.
    Exact,
}

impl PluginAutoMode {
    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "full_override" => Some(Self::FullOverride),
            "full" => Some(Self::Full),
            "exact" => Some(Self::Exact),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanningConfig {
    #[serde(default = "default_daily_cron")]
    pub daily_scan_cron: String,
    #[serde(default = "default_debounce_ms")]
    pub inotify_debounce_ms: u64,
    #[serde(default = "default_plugin_timeout")]
    pub plugin_timeout_secs: u64,
    #[serde(default = "default_concurrency")]
    pub plugin_max_concurrency: usize,
    #[serde(default = "default_concurrency")]
    pub job_concurrency: usize,
    #[serde(default)]
    pub plugin_auto_mode: PluginAutoMode,
}

impl Default for ScanningConfig {
    fn default() -> Self {
        Self {
            daily_scan_cron: default_daily_cron(),
            inotify_debounce_ms: default_debounce_ms(),
            plugin_timeout_secs: default_plugin_timeout(),
            plugin_max_concurrency: default_concurrency(),
            job_concurrency: default_concurrency(),
            plugin_auto_mode: PluginAutoMode::Full,
        }
    }
}

fn default_daily_cron() -> String {
    "0 0 3 * * *".to_string()
}
fn default_debounce_ms() -> u64 {
    1500
}
fn default_plugin_timeout() -> u64 {
    30
}
fn default_concurrency() -> usize {
    4
}

fn default_search_presets() -> Vec<String> {
    vec!["latin".to_string(), "cyrillic".to_string()]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchConfig {
    #[serde(default = "default_search_presets")]
    pub presets: Vec<String>,
    #[serde(default)]
    pub folding_files: Vec<PathBuf>,
    #[serde(default)]
    pub replacements: HashMap<String, String>,
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            presets: default_search_presets(),
            folding_files: Vec::new(),
            replacements: HashMap::new(),
        }
    }
}

#[derive(rust_embed::RustEmbed)]
#[folder = "search_folding/"]
struct SearchFoldingPresets;

#[derive(Debug, Deserialize)]
struct ExternalFoldingFile {
    #[serde(default)]
    replacements: HashMap<String, String>,
}

fn apply_folding_yaml(merged: &mut HashMap<String, String>, raw: &str, source: &str) {
    match serde_yaml::from_str::<ExternalFoldingFile>(raw) {
        Ok(parsed) => {
            for (k, v) in parsed.replacements {
                let key = k.to_lowercase();
                if !key.is_empty() {
                    merged.insert(key, v.to_lowercase());
                }
            }
        }
        Err(err) => {
            tracing::warn!("Failed to parse search folding rules from '{source}': {err}");
        }
    }
}

/// Compiled data-driven text folder for search normalization, diacritic folding,
/// and bidirectional script transliteration (e.g. Cyrillic <-> Latin).
#[derive(Debug, Clone, Default)]
pub struct SearchFolder {
    char_map: HashMap<char, String>,
    seq_map: Vec<(String, String)>,
}

impl SearchConfig {
    pub fn build_folder(&self) -> SearchFolder {
        let mut merged: HashMap<String, String> = HashMap::new();

        for preset in &self.presets {
            let name = preset.trim().to_ascii_lowercase();
            if name.is_empty() {
                continue;
            }
            let filename = if name.ends_with(".yaml") || name.ends_with(".yml") {
                name.clone()
            } else {
                format!("{name}.yaml")
            };
            match SearchFoldingPresets::get(&filename) {
                Some(file) => match std::str::from_utf8(file.data.as_ref()) {
                    Ok(raw) => apply_folding_yaml(&mut merged, raw, &format!("preset:{name}")),
                    Err(err) => tracing::warn!(
                        "Embedded search folding preset '{filename}' is not valid UTF-8: {err}"
                    ),
                },
                None => {
                    tracing::warn!("Unknown search folding preset '{preset}' (expected file '{filename}' in search_folding/)");
                }
            }
        }

        for path in &self.folding_files {
            match std::fs::read_to_string(path) {
                Ok(raw) => apply_folding_yaml(&mut merged, &raw, &path.display().to_string()),
                Err(err) => {
                    tracing::warn!(
                        "Failed to read search folding file '{}': {err}",
                        path.display()
                    );
                }
            }
        }

        for (k, v) in &self.replacements {
            let key = k.to_lowercase();
            if !key.is_empty() {
                merged.insert(key, v.to_lowercase());
            }
        }

        SearchFolder::from_map(merged)
    }
}

impl SearchFolder {
    pub fn from_map(map: HashMap<String, String>) -> Self {
        let mut char_map = HashMap::new();
        let mut seq_map = Vec::new();
        for (k, v) in map {
            let mut chars = k.chars();
            if let (Some(c), None) = (chars.next(), chars.next()) {
                char_map.insert(c, v);
            } else if !k.is_empty() {
                seq_map.push((k, v));
            }
        }
        // Longest multi-char sequences first so e.g. "iya" matches before "ya"
        seq_map.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));
        Self { char_map, seq_map }
    }

    /// Normalizes text for search: Unicode lowercasing, stripping combining diacritics,
    /// applying data-driven sequence & character folding/transliterations, stripping quotes,
    /// and collapsing punctuation/separators into single spaces.
    pub fn fold(&self, input: &str) -> String {
        let lower = input.trim().to_lowercase();
        let mut cleaned = String::with_capacity(lower.len());
        for c in lower.chars() {
            if is_combining_mark(c) {
                continue;
            }
            cleaned.push(c);
        }

        // Apply multi-char sequence replacements (longest-first)
        let mut seq_applied = String::with_capacity(cleaned.len());
        let mut rest = cleaned.as_str();
        while !rest.is_empty() {
            let mut matched = false;
            for (pat, rep) in &self.seq_map {
                if let Some(after) = rest.strip_prefix(pat.as_str()) {
                    seq_applied.push_str(rep);
                    rest = after;
                    matched = true;
                    break;
                }
            }
            if !matched {
                if let Some(ch) = rest.chars().next() {
                    if let Some(rep) = self.char_map.get(&ch) {
                        seq_applied.push_str(rep);
                    } else {
                        seq_applied.push(ch);
                    }
                    rest = &rest[ch.len_utf8()..];
                }
            }
        }

        let mut out = String::with_capacity(seq_applied.len());
        for c in seq_applied.chars() {
            if c.is_alphanumeric() {
                out.push(c);
            } else if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '`' | '"') {
                // Strip apostrophes/quotes without splitting words
            } else if c.is_whitespace()
                || c.is_ascii_punctuation()
                || matches!(c, '–' | '—' | '‐' | '‑')
            {
                out.push(' ');
            }
        }
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

fn is_combining_mark(c: char) -> bool {
    matches!(
        c as u32,
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeduplicationConfig {
    #[serde(default = "default_duration_tol")]
    pub duration_tolerance_secs: u64,
    #[serde(default = "default_similarity")]
    pub title_similarity_threshold: f64,
    #[serde(default = "default_quality_tiers")]
    pub quality_tiers: Vec<String>,
}

impl Default for DeduplicationConfig {
    fn default() -> Self {
        Self {
            duration_tolerance_secs: default_duration_tol(),
            title_similarity_threshold: default_similarity(),
            quality_tiers: default_quality_tiers(),
        }
    }
}

fn default_duration_tol() -> u64 {
    2
}
fn default_similarity() -> f64 {
    0.85
}
fn default_quality_tiers() -> Vec<String> {
    vec![
        "lossless_compressed_cd".into(),
        "lossless_compressed_hires".into(),
        "lossless_uncompressed".into(),
        "lossy".into(),
    ]
}

impl AppConfig {
    pub fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)
            .with_context(|| format!("failed to read config file at {}", path.display()))?;
        let mut cfg: AppConfig = serde_yaml::from_str(&raw)
            .with_context(|| format!("failed to parse YAML config at {}", path.display()))?;
        cfg.apply_env_overrides();
        Ok(cfg)
    }

    pub fn apply_env_overrides(&mut self) {
        if let Ok(ip) = std::env::var("UPNPLAY_LISTEN_IP") {
            self.server.listen_ip = ip;
        }
        if let Ok(port) = std::env::var("UPNPLAY_HTTP_PORT")
            && let Ok(parsed) = port.parse::<u16>()
        {
            self.server.http_port = parsed;
        }
        if let Ok(port) = std::env::var("UPNPLAY_EXTERNAL_HTTP_PORT")
            && let Ok(parsed) = port.parse::<u16>()
        {
            self.server.external_http_port = Some(parsed);
        }
        if let Ok(db) = std::env::var("UPNPLAY_DB_PATH") {
            self.paths.db_path = PathBuf::from(db);
        }
        if let Ok(icon) = std::env::var("UPNPLAY_ICON_PATH") {
            self.server.icon_path = Some(PathBuf::from(icon));
        }
    }

    /// Returns false only if `plugins.<name>.enabled` is explicitly set to `false`.
    pub fn is_plugin_enabled(&self, plugin_name: &str) -> bool {
        self.plugins
            .get(plugin_name)
            .and_then(|v| v.get("enabled"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true)
    }

    /// Returns the plugin-specific configuration object (or `{}` if unconfigured).
    pub fn plugin_config(&self, plugin_name: &str) -> serde_json::Value {
        self.plugins
            .get(plugin_name)
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}))
    }

    /// Returns the effective automatic enrichment mode for `plugin_name`:
    /// `plugins.<name>.auto_mode` if set, otherwise `scanning.plugin_auto_mode` (default: `full`).
    pub fn plugin_auto_mode(&self, plugin_name: &str) -> PluginAutoMode {
        self.plugins
            .get(plugin_name)
            .and_then(|v| v.get("auto_mode"))
            .and_then(|v| v.as_str())
            .and_then(PluginAutoMode::from_str_opt)
            .unwrap_or(self.scanning.plugin_auto_mode)
    }

    /// Returns true if any enabled plugin is configured with `auto_mode: full_override`
    /// (or the global `scanning.plugin_auto_mode` is `full_override`).
    pub fn has_full_override_plugin(&self) -> bool {
        if !self.features.plugins {
            return false;
        }
        if self.scanning.plugin_auto_mode == PluginAutoMode::FullOverride {
            return true;
        }
        self.plugins.keys().any(|name| {
            self.is_plugin_enabled(name)
                && self.plugin_auto_mode(name) == PluginAutoMode::FullOverride
        })
    }

    /// Returns true if external internet access is configured via a dedicated port or header rules.
    pub fn has_external_access_configured(&self) -> bool {
        self.server.external_http_port.is_some() || !self.external_access.headers.is_empty()
    }

    /// Returns the effective list of login-capable users (`Admin` or `User`).
    /// Excludes any entry with an empty username or attempting to use the reserved `"anonymous"` identity.
    pub fn effective_users(&self) -> Vec<UserConfig> {
        self.users
            .iter()
            .filter(|u| {
                let name = u.username.trim();
                !name.is_empty()
                    && !name.eq_ignore_ascii_case(ANONYMOUS_USERNAME)
                    && u.role != UserRole::Anonymous
            })
            .cloned()
            .collect()
    }

    /// Filter configured tabs based on enabled feature flags so disabled tabs are never shown.
    pub fn effective_tabs(&self) -> Vec<String> {
        self.effective_tabs_for(None)
    }

    /// Filter per-user tabs (falling back to global `ui.tabs` if unset/empty) against enabled feature flags.
    pub fn effective_tabs_for(&self, custom_tabs: Option<&[String]>) -> Vec<String> {
        let source: &[String] = match custom_tabs {
            Some(t) if !t.is_empty() => t,
            _ => &self.ui.tabs,
        };
        let mut out = Vec::new();
        for tab in source {
            let norm = tab.trim().to_ascii_lowercase();
            let allowed = match norm.as_str() {
                "playlists" => self.features.playlists,
                "favorites" => self.features.favorites,
                "albums" | "artists" | "tracks" | "files" => true,
                _ => false,
            };
            if allowed && !out.contains(&norm) {
                out.push(norm);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn barebones_config_filters_tabs() {
        let yaml = r#"
features:
  upnp_media_server: false
  upnp_control_point: false
  playlists: false
  favorites: false
  search: false
  stream_counts: false
  deduplication: false
  plugins: false
  inotify: false
  admin_ui: false
  tag_writeback: false
"#;
        let cfg: AppConfig = serde_yaml::from_str(yaml).unwrap();
        assert_eq!(
            cfg.effective_tabs(),
            vec!["albums", "artists", "tracks", "files"]
        );
        assert!(!cfg.features.playlists);
        assert!(!cfg.features.admin_ui);
    }

    #[test]
    fn effective_users_filters_anonymous_and_empty() {
        let multi: AppConfig = serde_yaml::from_str(
            r#"
users:
  - username: "alice"
    password: "pw1"
    role: "admin"
    exclude_paths: ["wife"]
  - username: "bob"
    password: "pw2"
    role: "user"
    include_paths: ["wife"]
  - username: "anonymous"
    password: "ignored"
    role: "user"
  - username: "   "
    password: "ignored"
    role: "user"
"#,
        )
        .unwrap();
        let users = multi.effective_users();
        assert_eq!(users.len(), 2);
        assert_eq!(users[0].username, "alice");
        assert_eq!(users[0].role, UserRole::Admin);
        assert_eq!(users[1].username, "bob");
        assert_eq!(users[1].role, UserRole::User);
    }

    #[test]
    fn path_filter_respects_boundaries_and_exclude_precedence() {
        let folders = vec![MediaFolderConfig {
            id: "main".into(),
            path: PathBuf::from("/media/music"),
        }];
        let pf = PathFilter::from_config(
            &["/media/music/shared".into(), "main:mine".into()],
            &["shared/private".into()],
            &folders,
        );
        assert!(pf.matches("main", "mine/Album/01.flac"));
        assert!(!pf.matches("main", "mineral/01.flac"));
        assert!(pf.matches("main", "shared/pop/01.flac"));
        assert!(!pf.matches("main", "shared/private/01.flac"));
        assert!(!pf.matches("other", "mine/01.flac"));
    }

    #[test]
    fn plugin_auto_mode_defaults_and_overrides() {
        let cfg: AppConfig = serde_yaml::from_str(
            r#"
scanning:
  plugin_auto_mode: "exact"
plugins:
  discogs:
    enabled: true
    auto_mode: "full_override"
  musicbrainz:
    enabled: true
    auto_mode: "full"
  disabled_override:
    enabled: false
    auto_mode: "full_override"
"#,
        )
        .unwrap();
        assert_eq!(cfg.plugin_auto_mode("discogs"), PluginAutoMode::FullOverride);
        assert_eq!(cfg.plugin_auto_mode("musicbrainz"), PluginAutoMode::Full);
        assert_eq!(cfg.plugin_auto_mode("other"), PluginAutoMode::Exact);
        assert!(cfg.has_full_override_plugin());
    }

    #[test]
    fn per_user_tabs_override_global_and_respect_features() {
        let cfg: AppConfig = serde_yaml::from_str(
            r#"
features:
  favorites: false
users:
  - username: "lu"
    password: "pw"
    role: "user"
    tabs: ["artists", "tracks", "playlists", "favorites", "artists"]
"#,
        )
        .unwrap();
        let u = &cfg.effective_users()[0];
        assert_eq!(
            cfg.effective_tabs_for(u.tabs.as_deref()),
            vec!["artists", "tracks", "playlists"]
        );
        assert_eq!(
            cfg.effective_tabs_for(None),
            vec!["albums", "artists", "tracks", "playlists"]
        );
    }

    #[test]
    fn external_access_config_parses_port_and_headers() {
        let cfg: AppConfig = serde_yaml::from_str(
            r#"
server:
  http_port: 8080
  external_http_port: 8081
external_access:
  headers:
    - name: "X-UPnPlay-External"
      value: "1"
    - name: "CF-Connecting-IP"
  login_rate_limit_per_minute: 5
  trust_forwarded_proto: true
  cors_allowed_origins:
    - "https://music.example.com"
"#,
        )
        .unwrap();
        assert_eq!(cfg.server.external_http_port, Some(8081));
        assert!(cfg.has_external_access_configured());
        assert_eq!(cfg.external_access.headers.len(), 2);
        assert_eq!(cfg.external_access.headers[0].name, "X-UPnPlay-External");
        assert_eq!(cfg.external_access.headers[0].value.as_deref(), Some("1"));
        assert_eq!(cfg.external_access.headers[1].name, "CF-Connecting-IP");
        assert_eq!(cfg.external_access.headers[1].value, None);
        assert_eq!(cfg.external_access.login_rate_limit_per_minute, 5);
        assert_eq!(
            cfg.external_access.cors_allowed_origins,
            vec!["https://music.example.com"]
        );
    }
}
