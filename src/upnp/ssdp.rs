use crate::config::AppConfig;
use crate::upnp::control_point::ControlPoint;
use arc_swap::ArcSwap;
use socket2::{Domain, Protocol, Socket, Type};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

pub const SSDP_MULTICAST_ADDR: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
pub const SSDP_PORT: u16 = 1900;

const SERVER_NTS_TARGETS: &[&str] = &[
    "upnp:rootdevice",
    "urn:schemas-upnp-org:device:MediaServer:1",
    "urn:schemas-upnp-org:service:ContentDirectory:1",
    "urn:schemas-upnp-org:service:ConnectionManager:1",
];

fn create_ssdp_socket(advertised_ip: Option<Ipv4Addr>) -> std::io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    #[cfg(unix)]
    {
        let _ = socket.set_reuse_port(true);
    }
    let bind_addr = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, SSDP_PORT);
    socket.bind(&bind_addr.into())?;
    let iface = advertised_ip.unwrap_or(Ipv4Addr::UNSPECIFIED);
    if socket
        .join_multicast_v4(&SSDP_MULTICAST_ADDR, &iface)
        .is_err()
        && iface != Ipv4Addr::UNSPECIFIED
    {
        socket.join_multicast_v4(&SSDP_MULTICAST_ADDR, &Ipv4Addr::UNSPECIFIED)?;
    }
    if iface != Ipv4Addr::UNSPECIFIED {
        let _ = socket.set_multicast_if_v4(&iface);
    }
    socket.set_multicast_loop_v4(true)?;
    socket.set_nonblocking(true)?;
    let std_udp: std::net::UdpSocket = socket.into();
    UdpSocket::from_std(std_udp)
}

/// Spawns SSDP multicast listener & periodic announcer for the UPnP MediaServer,
/// plus periodic `M-SEARCH` discovery for LAN UPnP `MediaRenderer`s (Control Point).
pub fn spawn_ssdp_service(
    config: Arc<ArcSwap<AppConfig>>,
    udn: String,
    control_point: Arc<ControlPoint>,
    shutdown: CancellationToken,
) {
    tokio::spawn(async move {
        let cfg = config.load();
        if !cfg.features.upnp_media_server && !cfg.features.upnp_control_point {
            return;
        }

        let host_ip = resolve_advertised_ip(&cfg.server.listen_ip);
        let adv_ipv4: Option<Ipv4Addr> = host_ip.parse().ok();
        let socket = match create_ssdp_socket(adv_ipv4) {
            Ok(s) => Arc::new(s),
            Err(e) => {
                warn!(error = %e, "failed to bind SSDP multicast socket (239.255.255.250:1900); UPnP discovery disabled");
                return;
            }
        };

        let mcast_dest = SocketAddr::V4(SocketAddrV4::new(SSDP_MULTICAST_ADDR, SSDP_PORT));
        let location = format!("http://{host_ip}:{}/upnp/device.xml", cfg.server.http_port);

        info!(location = %location, advertised_ip = %host_ip, udn = %udn, "SSDP service started");

        if cfg.features.upnp_media_server {
            send_alive(&socket, mcast_dest, &location, &udn).await;
            tokio::time::sleep(Duration::from_millis(250)).await;
            send_alive(&socket, mcast_dest, &location, &udn).await;
        }
        if cfg.features.upnp_control_point {
            send_renderer_msearch(&socket, mcast_dest).await;
            tokio::time::sleep(Duration::from_millis(500)).await;
            send_renderer_msearch(&socket, mcast_dest).await;
        }

        let discover_notify = control_point.discover_notifier();
        let mut buf = vec![0u8; 4096];
        let mut announce_tick = tokio::time::interval(Duration::from_secs(120));
        announce_tick.tick().await;
        let mut discover_tick = tokio::time::interval(Duration::from_secs(30));
        discover_tick.tick().await;

        loop {
            tokio::select! {
                _ = shutdown.cancelled() => {
                    if config.load().features.upnp_media_server {
                        send_byebye(&socket, mcast_dest, &udn).await;
                    }
                    info!("SSDP service stopped");
                    break;
                }
                _ = announce_tick.tick() => {
                    if config.load().features.upnp_media_server {
                        send_alive(&socket, mcast_dest, &location, &udn).await;
                    }
                }
                _ = discover_tick.tick() => {
                    if config.load().features.upnp_control_point {
                        send_renderer_msearch(&socket, mcast_dest).await;
                    }
                }
                _ = discover_notify.notified() => {
                    if config.load().features.upnp_control_point {
                        send_renderer_msearch(&socket, mcast_dest).await;
                    }
                }
                res = socket.recv_from(&mut buf) => {
                    if let Ok((n, peer)) = res {
                        let msg = String::from_utf8_lossy(&buf[..n]);
                        let cur = config.load();
                        if cur.features.upnp_media_server && msg.starts_with("M-SEARCH ") {
                            handle_msearch(&socket, peer, &msg, &location, &udn).await;
                        } else if cur.features.upnp_control_point
                            && (msg.contains("MediaRenderer") || msg.contains("AVTransport"))
                            && let Some(loc) = extract_header(&msg, "LOCATION")
                        {
                            let cp = control_point.clone();
                            let loc_owned = loc.to_string();
                            tokio::spawn(async move {
                                cp.inspect_renderer_location(&loc_owned).await;
                            });
                        }
                    }
                }
            }
        }
    });
}

async fn send_alive(socket: &UdpSocket, dest: SocketAddr, location: &str, udn: &str) {
    for nt in SERVER_NTS_TARGETS {
        let usn = if *nt == "upnp:rootdevice" {
            format!("{udn}::upnp:rootdevice")
        } else {
            format!("{udn}::{nt}")
        };
        let pkt = format!(
            "NOTIFY * HTTP/1.1\r\n\
             HOST: 239.255.255.250:1900\r\n\
             CACHE-CONTROL: max-age=1800\r\n\
             LOCATION: {location}\r\n\
             NT: {nt}\r\n\
             NTS: ssdp:alive\r\n\
             SERVER: UPnPlay/0.1 UPnP/1.0 DLNADOC/1.50\r\n\
             USN: {usn}\r\n\r\n"
        );
        let _ = socket.send_to(pkt.as_bytes(), dest).await;
    }
}

async fn send_byebye(socket: &UdpSocket, dest: SocketAddr, udn: &str) {
    for nt in SERVER_NTS_TARGETS {
        let usn = format!("{udn}::{nt}");
        let pkt = format!(
            "NOTIFY * HTTP/1.1\r\n\
             HOST: 239.255.255.250:1900\r\n\
             NT: {nt}\r\n\
             NTS: ssdp:byebye\r\n\
             USN: {usn}\r\n\r\n"
        );
        let _ = socket.send_to(pkt.as_bytes(), dest).await;
    }
}

pub async fn send_renderer_msearch(socket: &UdpSocket, dest: SocketAddr) {
    let pkt = "M-SEARCH * HTTP/1.1\r\n\
               HOST: 239.255.255.250:1900\r\n\
               MAN: \"ssdp:discover\"\r\n\
               MX: 3\r\n\
               ST: urn:schemas-upnp-org:device:MediaRenderer:1\r\n\r\n";
    let _ = socket.send_to(pkt.as_bytes(), dest).await;
}

async fn handle_msearch(
    socket: &UdpSocket,
    peer: SocketAddr,
    msg: &str,
    location: &str,
    udn: &str,
) {
    let Some(st) = extract_header(msg, "ST") else {
        return;
    };
    let matches = st == "ssdp:all"
        || st == udn
        || SERVER_NTS_TARGETS.iter().any(|t| *t == st);
    if !matches {
        return;
    }
    let reply_st = if st == "ssdp:all" {
        "urn:schemas-upnp-org:device:MediaServer:1"
    } else {
        st
    };
    let usn = format!("{udn}::{reply_st}");
    let pkt = format!(
        "HTTP/1.1 200 OK\r\n\
         CACHE-CONTROL: max-age=1800\r\n\
         EXT:\r\n\
         LOCATION: {location}\r\n\
         SERVER: UPnPlay/0.1 UPnP/1.0 DLNADOC/1.50\r\n\
         ST: {reply_st}\r\n\
         USN: {usn}\r\n\r\n"
    );
    debug!(peer = %peer, st = %reply_st, "responding to SSDP M-SEARCH");
    let _ = socket.send_to(pkt.as_bytes(), peer).await;
}

fn extract_header<'a>(msg: &'a str, name: &str) -> Option<&'a str> {
    for line in msg.lines() {
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case(name)
        {
            return Some(v.trim());
        }
    }
    None
}

pub fn resolve_advertised_ip(listen_ip: &str) -> String {
    if listen_ip != "0.0.0.0" && !listen_ip.is_empty() {
        return listen_ip.to_string();
    }
    // Best-effort local LAN IPv4 via UDP connect trick (no packet sent)
    if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0")
        && sock.connect("8.8.8.8:80").is_ok()
        && let Ok(local) = sock.local_addr()
    {
        return local.ip().to_string();
    }
    "127.0.0.1".to_string()
}
