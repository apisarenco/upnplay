use crate::api::AppState;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::Response;
use rust_embed::Embed;

#[derive(Embed)]
#[folder = "web/dist"]
struct SpaAssets;

pub async fn serve_spa(State(state): State<AppState>, uri: Uri) -> Response {
    let raw_path = uri.path().trim_start_matches('/');
    let path = if raw_path.is_empty() {
        "index.html"
    } else {
        raw_path
    };

    if path != "index.html"
        && let Some(file) = SpaAssets::get(path)
    {
        return asset_response(path, file.data.into_owned());
    }

    // Serve index.html (both for "/" and SPA client-side route fallbacks) with
    // server-rendered <title> and Open Graph tags using server.friendly_name
    // so link previews (Signal, Telegram, iMessage, etc.) show the advertised name.
    if let Some(index) = SpaAssets::get("index.html") {
        let friendly_name = state.config.load().server.friendly_name.clone();
        let mut page_title = friendly_name.clone();

        if let Some(token) = raw_path.strip_prefix("playlists/shared/") {
            let token = token.trim_end_matches('/');
            if !token.is_empty()
                && let Ok(Some(pl_title)) = sqlx::query_scalar::<_, String>(
                    "SELECT title FROM playlists WHERE share_token = ?",
                )
                .bind(token)
                .fetch_optional(&state.db.read)
                .await
            {
                page_title = format!("{pl_title} — {friendly_name}");
            }
        }

        let html = String::from_utf8_lossy(&index.data);
        let esc_title = escape_html(&page_title);
        let esc_site = escape_html(&friendly_name);
        let meta_block = format!(
            "<title>{esc_title}</title>\n    <meta property=\"og:title\" content=\"{esc_title}\" />\n    <meta property=\"og:site_name\" content=\"{esc_site}\" />\n    <meta property=\"og:type\" content=\"website\" />\n    <meta property=\"og:image\" content=\"/apple-touch-icon.png\" />"
        );
        let rendered = html.replacen("<title>UPnPlay</title>", &meta_block, 1);
        return asset_response("index.html", rendered.into_bytes());
    }

    let mut resp = Response::new(Body::from("SPA assets not built"));
    *resp.status_mut() = StatusCode::NOT_FOUND;
    resp
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn asset_response(path: &str, bytes: Vec<u8>) -> Response {
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let mut resp = Response::new(Body::from(bytes));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(mime.essence_str())
            .unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    if path.starts_with("assets/") {
        resp.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=31536000, immutable"),
        );
    }
    resp
}
