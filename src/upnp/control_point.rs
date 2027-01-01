use crate::upnp::media_server::{format_upnp_duration, xml_escape};
use anyhow::{Context, Result};
use reqwest::Client;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{debug, warn};

#[derive(Debug, Clone, Serialize)]
pub struct MediaRenderer {
    pub id: String,
    pub friendly_name: String,
    pub location: String,
    pub av_transport_url: Option<String>,
    pub rendering_control_url: Option<String>,
    pub queue: Vec<i64>,
    pub queue_index: usize,
    pub playing: bool,
    pub volume: u8,
    pub muted: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RendererStatus {
    pub transport_state: String,
    pub position_ms: Option<i64>,
    pub duration_ms: Option<i64>,
    pub volume: u8,
    pub muted: bool,
}

pub struct ControlPoint {
    client: Client,
    renderers: RwLock<HashMap<String, MediaRenderer>>,
    discover_notify: Arc<tokio::sync::Notify>,
}

impl ControlPoint {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            client: Client::builder()
                .timeout(std::time::Duration::from_secs(5))
                .build()
                .unwrap_or_default(),
            renderers: RwLock::new(HashMap::new()),
            discover_notify: Arc::new(tokio::sync::Notify::new()),
        })
    }

    pub fn trigger_discovery(&self) {
        self.discover_notify.notify_one();
    }

    pub fn discover_notifier(&self) -> Arc<tokio::sync::Notify> {
        self.discover_notify.clone()
    }

    pub async fn list_renderers(&self) -> Vec<MediaRenderer> {
        self.renderers.read().await.values().cloned().collect()
    }

    /// Fetches a UPnP `MediaRenderer` device XML from SSDP `LOCATION` and registers it.
    pub async fn inspect_renderer_location(&self, location: &str) {
        let Ok(resp) = self.client.get(location).send().await else {
            return;
        };
        let Ok(xml) = resp.text().await else {
            return;
        };
        if !xml.contains("MediaRenderer") && !xml.contains("AVTransport") {
            return;
        }
        let udn = extract_tag(&xml, "UDN").unwrap_or_else(|| location.to_string());
        let friendly_name =
            extract_tag(&xml, "friendlyName").unwrap_or_else(|| "UPnP Renderer".to_string());
        let base = url::Url::parse(location).ok();

        let av_url = find_service_control_url(&xml, "AVTransport", base.as_ref());
        let rc_url = find_service_control_url(&xml, "RenderingControl", base.as_ref());

        let mut map = self.renderers.write().await;
        let entry = map.entry(udn.clone()).or_insert_with(|| MediaRenderer {
            id: udn.clone(),
            friendly_name: friendly_name.clone(),
            location: location.to_string(),
            av_transport_url: av_url.clone(),
            rendering_control_url: rc_url.clone(),
            queue: Vec::new(),
            queue_index: 0,
            playing: false,
            volume: 50,
            muted: false,
        });
        entry.friendly_name = friendly_name;
        entry.av_transport_url = av_url;
        entry.rendering_control_url = rc_url;
        debug!(renderer = %entry.friendly_name, "registered UPnP MediaRenderer");
    }

    pub async fn play_track_uri(
        &self,
        renderer_id: &str,
        stream_url: &str,
        mime: &str,
        title: &str,
        artist: &str,
        album: &str,
    ) -> Result<()> {
        let av_url = {
            let map = self.renderers.read().await;
            map.get(renderer_id)
                .and_then(|r| r.av_transport_url.clone())
                .context("renderer or AVTransport control URL not found")?
        };

        // Stop any previously loaded/paused track (e.g. from an earlier cast session) so
        // UPnP renderers like WiiM/Sonos flush their transport state before SetAVTransportURI.
        if self
            .soap_call(&av_url, "AVTransport", "Stop", "<InstanceID>0</InstanceID>")
            .await
            .is_ok()
        {
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        }

        let meta = format!(
            r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/"><item id="0" parentID="-1" restricted="1"><dc:title>{}</dc:title><upnp:artist>{}</upnp:artist><upnp:album>{}</upnp:album><upnp:class>object.item.audioItem.musicTrack</upnp:class><res protocolInfo="http-get:*:{}:*">{}</res></item></DIDL-Lite>"#,
            xml_escape(title),
            xml_escape(artist),
            xml_escape(album),
            xml_escape(mime),
            xml_escape(stream_url)
        );

        let set_uri_body = format!(
            "<InstanceID>0</InstanceID><CurrentURI>{}</CurrentURI><CurrentURIMetaData>{}</CurrentURIMetaData>",
            xml_escape(stream_url),
            xml_escape(&meta)
        );
        self.soap_call(&av_url, "AVTransport", "SetAVTransportURI", &set_uri_body)
            .await?;
        let play_res = self
            .soap_call(
                &av_url,
                "AVTransport",
                "Play",
                "<InstanceID>0</InstanceID><Speed>1</Speed>",
            )
            .await;
        if let Err(first_err) = play_res {
            // Some renderers (e.g. WiiM/LinkPlay) auto-start or briefly reject Play
            // immediately after SetAVTransportURI; retry once, then check if already playing.
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            if self
                .soap_call(
                    &av_url,
                    "AVTransport",
                    "Play",
                    "<InstanceID>0</InstanceID><Speed>1</Speed>",
                )
                .await
                .is_err()
            {
                let already_playing = self
                    .soap_call_xml(
                        &av_url,
                        "AVTransport",
                        "GetTransportInfo",
                        "<InstanceID>0</InstanceID>",
                    )
                    .await
                    .ok()
                    .and_then(|xml| extract_tag(&xml, "CurrentTransportState"))
                    .is_some_and(|s| {
                        s.eq_ignore_ascii_case("PLAYING") || s.eq_ignore_ascii_case("TRANSITIONING")
                    });
                if !already_playing {
                    return Err(first_err);
                }
            }
        }

        if let Some(r) = self.renderers.write().await.get_mut(renderer_id) {
            r.playing = true;
        }
        Ok(())
    }

    pub async fn get_status(&self, renderer_id: &str) -> Result<RendererStatus> {
        let (av_url, volume, muted) = {
            let map = self.renderers.read().await;
            let r = map.get(renderer_id).context("renderer not found")?;
            let av_url = r
                .av_transport_url
                .clone()
                .context("renderer AVTransport control URL not found")?;
            (av_url, r.volume, r.muted)
        };

        let transport_xml = self
            .soap_call_xml(
                &av_url,
                "AVTransport",
                "GetTransportInfo",
                "<InstanceID>0</InstanceID>",
            )
            .await?;
        let transport_state = extract_tag(&transport_xml, "CurrentTransportState")
            .unwrap_or_else(|| "STOPPED".to_string());

        let (position_ms, duration_ms) = match self
            .soap_call_xml(
                &av_url,
                "AVTransport",
                "GetPositionInfo",
                "<InstanceID>0</InstanceID>",
            )
            .await
        {
            Ok(pos_xml) => {
                let rel = extract_tag(&pos_xml, "RelTime")
                    .and_then(|s| parse_upnp_duration_ms(&s));
                let dur = extract_tag(&pos_xml, "TrackDuration")
                    .and_then(|s| parse_upnp_duration_ms(&s))
                    .filter(|&d| d > 0);
                (rel, dur)
            }
            Err(_) => (None, None),
        };

        if let Some(r) = self.renderers.write().await.get_mut(renderer_id) {
            r.playing = transport_state.eq_ignore_ascii_case("PLAYING");
        }

        Ok(RendererStatus {
            transport_state,
            position_ms,
            duration_ms,
            volume,
            muted,
        })
    }

    pub async fn transport_action(&self, renderer_id: &str, action: &str) -> Result<()> {
        let av_url = {
            let map = self.renderers.read().await;
            map.get(renderer_id)
                .and_then(|r| r.av_transport_url.clone())
                .context("renderer not found")?
        };
        let body = if action == "Play" {
            "<InstanceID>0</InstanceID><Speed>1</Speed>"
        } else {
            "<InstanceID>0</InstanceID>"
        };
        self.soap_call(&av_url, "AVTransport", action, body).await?;
        if let Some(r) = self.renderers.write().await.get_mut(renderer_id) {
            r.playing = action == "Play";
        }
        Ok(())
    }

    pub async fn seek(&self, renderer_id: &str, position_ms: i64) -> Result<()> {
        let av_url = {
            let map = self.renderers.read().await;
            map.get(renderer_id)
                .and_then(|r| r.av_transport_url.clone())
                .context("renderer not found")?
        };
        let target = format_upnp_duration(position_ms);
        let body = format!(
            "<InstanceID>0</InstanceID><Unit>REL_TIME</Unit><Target>{target}</Target>"
        );
        self.soap_call(&av_url, "AVTransport", "Seek", &body).await
    }

    pub async fn set_volume(&self, renderer_id: &str, volume: u8, muted: Option<bool>) -> Result<()> {
        let rc_url = {
            let map = self.renderers.read().await;
            map.get(renderer_id)
                .and_then(|r| r.rendering_control_url.clone())
                .context("renderer RenderingControl not found")?
        };
        let vol = volume.min(100);
        let body = format!(
            "<InstanceID>0</InstanceID><Channel>Master</Channel><DesiredVolume>{vol}</DesiredVolume>"
        );
        self.soap_call(&rc_url, "RenderingControl", "SetVolume", &body)
            .await?;
        if let Some(m) = muted {
            let mute_body = format!(
                "<InstanceID>0</InstanceID><Channel>Master</Channel><DesiredMute>{}</DesiredMute>",
                if m { 1 } else { 0 }
            );
            let _ = self
                .soap_call(&rc_url, "RenderingControl", "SetMute", &mute_body)
                .await;
        }
        if let Some(r) = self.renderers.write().await.get_mut(renderer_id) {
            r.volume = vol;
            if let Some(m) = muted {
                r.muted = m;
            }
        }
        Ok(())
    }

    pub async fn set_queue(&self, renderer_id: &str, track_ids: Vec<i64>, index: usize) -> Option<i64> {
        let mut map = self.renderers.write().await;
        let r = map.get_mut(renderer_id)?;
        r.queue = track_ids;
        r.queue_index = index.min(r.queue.len().saturating_sub(1));
        r.queue.get(r.queue_index).copied()
    }

    pub async fn get_queue(&self, renderer_id: &str) -> Option<(Vec<i64>, usize)> {
        let map = self.renderers.read().await;
        let r = map.get(renderer_id)?;
        Some((r.queue.clone(), r.queue_index))
    }

    pub async fn step_queue(&self, renderer_id: &str, delta: isize) -> Option<i64> {
        let mut map = self.renderers.write().await;
        let r = map.get_mut(renderer_id)?;
        if r.queue.is_empty() {
            return None;
        }
        let next = (r.queue_index as isize + delta).clamp(0, (r.queue.len() - 1) as isize) as usize;
        r.queue_index = next;
        r.queue.get(next).copied()
    }

    pub async fn queue_insert_next(&self, renderer_id: &str, track_ids: Vec<i64>) {
        if let Some(r) = self.renderers.write().await.get_mut(renderer_id) {
            let pos = (r.queue_index + 1).min(r.queue.len());
            r.queue.splice(pos..pos, track_ids);
        }
    }

    pub async fn queue_append(&self, renderer_id: &str, track_ids: Vec<i64>) {
        if let Some(r) = self.renderers.write().await.get_mut(renderer_id) {
            r.queue.extend(track_ids);
        }
    }

    async fn soap_call(&self, url: &str, service: &str, action: &str, inner: &str) -> Result<()> {
        self.soap_call_xml(url, service, action, inner).await?;
        Ok(())
    }

    async fn soap_call_xml(
        &self,
        url: &str,
        service: &str,
        action: &str,
        inner: &str,
    ) -> Result<String> {
        let envelope = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/">
  <s:Body><u:{action} xmlns:u="urn:schemas-upnp-org:service:{service}:1">{inner}</u:{action}></s:Body>
</s:Envelope>"#
        );
        let soap_action = format!("\"urn:schemas-upnp-org:service:{service}:1#{action}\"");
        let resp = self
            .client
            .post(url)
            .header("Content-Type", "text/xml; charset=\"utf-8\"")
            .header("SOAPACTION", soap_action)
            .body(envelope)
            .send()
            .await?;
        if !resp.status().is_success() {
            warn!(status = %resp.status(), url, action, "UPnP SOAP call failed");
            anyhow::bail!("UPnP SOAP call {action} failed with {}", resp.status());
        }
        Ok(resp.text().await.unwrap_or_default())
    }
}

fn parse_upnp_duration_ms(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("NOT_IMPLEMENTED")
        || trimmed.eq_ignore_ascii_case("UNKNOWN")
    {
        return None;
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: i64 = parts[0].parse().ok()?;
    let m: i64 = parts[1].parse().ok()?;
    let (s_str, frac_str) = parts[2].split_once('.').unwrap_or((parts[2], ""));
    let s: i64 = s_str.parse().ok()?;
    let ms: i64 = if frac_str.is_empty() {
        0
    } else {
        let padded = format!("{:0<3}", &frac_str[..frac_str.len().min(3)]);
        padded.parse().unwrap_or(0)
    };
    Some(((h * 3600 + m * 60 + s) * 1000) + ms)
}

fn extract_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let s = xml.find(&open)? + open.len();
    let e = xml[s..].find(&close)? + s;
    Some(xml[s..e].trim().to_string())
}

fn find_service_control_url(xml: &str, service_name: &str, base: Option<&url::Url>) -> Option<String> {
    let idx = xml.find(service_name)?;
    let slice = &xml[idx..];
    let rel = extract_tag(slice, "controlURL")?;
    if rel.starts_with("http://") || rel.starts_with("https://") {
        Some(rel)
    } else if let Some(b) = base {
        b.join(&rel).ok().map(|u| u.to_string())
    } else {
        Some(rel)
    }
}
