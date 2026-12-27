+++
title = "Internet Exposure & Reverse Proxies"
description = "Safely expose UPnPlay to the internet with zero anonymous access, dedicated external ports, reverse-proxy header detection, and autossh tunnels."
weight = 5
+++

UPnPlay keeps **anonymous LAN access** working for UPnP/DLNA streamers (such as WiiM) while allowing you to enforce **strict authentication** on all traffic coming from the internet.

## How External Mode Works

Any request classified as **external** is subject to the following rules:

- **Zero anonymous access:** Every `/api/*` endpoint (except `/api/health`, `/api/ui-config`, and `/api/auth/{login,logout}`), `/stream/*`, `/api/art/*`, `/api/playlists/shared/*`, `/api/cast/*`, and `/api/ws` returns `401 Unauthorized` unless the client presents a valid `upnplay_session` cookie.
- **Full-screen Sign In gate:** `/api/ui-config` returns a sanitized payload (`auth_required: true`, empty `library_id` and `tabs`), and the Web UI renders a dedicated Sign In screen without loading any library data or opening a WebSocket.
- **UPnP/DLNA blocked:** All `/upnp/*` routes unconditionally return `404 Not Found` on external requests — even when authenticated.
- **Stream path-filter enforcement:** Authenticated users can only stream tracks matching their `include_paths` / `exclude_paths`.
- **LAN-aware casting:** Authenticated external users can still cast to home UPnP renderers; UPnPlay automatically sends the server's LAN IP (`http://<lan_ip>:<http_port>/stream/<id>`) to the renderer instead of the public hostname.
- **Hardening:**
  - Sliding-window per-IP login rate limiting (`429 Too Many Requests` + `Retry-After`) protects against brute-forcing and Argon2id CPU exhaustion.
  - Session cookies automatically receive the `Secure` attribute when `X-Forwarded-Proto: https` (or Cloudflare HTTPS) is present.
  - CORS is restricted to same-origin by default (`external_access.cors_allowed_origins` can whitelist extra origins if needed).
  - Baseline security headers (`X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: same-origin`) are attached to responses.

---

## Detection Methods

UPnPlay supports **two complementary ways** to classify external traffic (you can enable one or both):

### 1. Dedicated External HTTP Port (Recommended)

Set `server.external_http_port` in `config.yaml`:

```yaml
server:
  listen_ip: "0.0.0.0"
  http_port: 8080          # LAN & UPnP (anonymous allowed)
  external_http_port: 8081 # Internet/tunnel only (EVERY request is external)
```

Every connection arriving on `8081` is **unconditionally treated as external**, regardless of headers or source IP. This is fail-closed and works even when you do not control a reverse proxy's custom headers.

### 2. Custom Header Detection on the Main Port

If your reverse proxy forwards to the main `http_port` (`8080`), configure `external_access.headers`:

```yaml
external_access:
  headers:
    # Exact value match (e.g. injected by your own Nginx/Caddy)
    - name: "X-UPnPlay-External"
      value: "1"
    # Presence-only match (e.g. Cloudflare proxy/tunnel)
    - name: "CF-Connecting-IP"
  login_rate_limit_per_minute: 10
  trust_forwarded_proto: true
  cors_allowed_origins: []
```

Make sure you have at least one user configured under `users:` with an Argon2id password hash (`upnplay --hash-password`). Verify your setup with:

```bash
upnplay --check-config
```

---

## Deployment Topologies

### Option A: VPS (e.g. Hetzner) + `autossh` + Nginx (Recommended)

Traffic stays encrypted over SSH between your home network and the VPS, and Nginx terminates TLS with Let's Encrypt.

1. **Enable the external port** in `config.yaml`:
   ```yaml
   server:
     http_port: 8080
     external_http_port: 8081
   ```
   *(Optionally also add `X-UPnPlay-External: "1"` under `external_access.headers` as defense-in-depth.)*

2. **Forward port `8081` to the VPS** using `autossh` (e.g. as a systemd service on your home host):
   ```bash
   autossh -M 0 -N \
     -o "ServerAliveInterval 30" \
     -o "ServerAliveCountMax 3" \
     -o "ExitOnForwardFailure yes" \
     -R 127.0.0.1:8081:192.168.1.240:8081 \
     tunnel@your-hetzner-box
   ```

3. **Nginx server block on the VPS:**
   ```nginx
   server {
       listen 443 ssl http2;
       server_name music.example.com;

       ssl_certificate     /etc/letsencrypt/live/music.example.com/fullchain.pem;
       ssl_certificate_key /etc/letsencrypt/live/music.example.com/privkey.pem;

       # Important for smooth audio streaming and Range seeking
       proxy_buffering off;
       proxy_request_buffering off;
       client_max_body_size 32m;

       location / {
           proxy_pass http://127.0.0.1:8081;
           proxy_http_version 1.1;

           proxy_set_header Host $host;
           proxy_set_header X-Real-IP $remote_addr;
           proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
           proxy_set_header X-Forwarded-Proto $scheme;
           proxy_set_header X-UPnPlay-External "1";

           # WebSocket support for /api/ws
           proxy_set_header Upgrade $http_upgrade;
           proxy_set_header Connection "upgrade";
           proxy_read_timeout 3600s;
       }
   }
   ```

---

### Option B: Entrypoint with SSH access (No Managed Reverse Proxy)

When you only have SSH access on a remote box and cannot configure custom proxy headers:

1. Enable `server.external_http_port: 8081` in `config.yaml`.
2. Tunnel port `8081` with `autossh -R 127.0.0.1:8081:<upnplay-lan-ip>:8081 user@unlimited-box`.
3. Terminate TLS on the box with a lightweight reverse proxy (e.g. Caddy: `music.example.com { reverse_proxy 127.0.0.1:8081 }`).

Because UPnPlay enforces external mode on port `8081` unconditionally, no custom header injection is required.

---

### Option C: Cloudflare Proxy / Tunnel

Point your Cloudflare Tunnel (or origin) at `server.external_http_port: 8081`, **or** point at `8080` and add `CF-Connecting-IP` under `external_access.headers`.

> **Note on Cloudflare ToS:** Cloudflare's standard free CDN proxy is primarily intended for web/HTML traffic and has historically restricted heavy non-HTML media streaming (such as lossless FLAC). For regular high-bitrate audio streaming, a direct VPS + `autossh` tunnel (Option A or B) avoids both ToS ambiguity and third-party TLS inspection.
