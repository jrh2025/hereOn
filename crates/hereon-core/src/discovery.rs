//! Hereon 零伺服器區網自動探索模組（UDP Multicast + Broadcast）。
//!
//! 讓同電腦雙節點或同一個 Wi-Fi 區網內的 Hereon 節點自動互相發現，
//! 無需任何中央伺服器即可實現「附近在線的人 → 一鍵加為好友」的直覺體驗。

use crate::crypto::{pubkey_hex, sign_lan_beacon, signing_key_from_bytes, verify_lan_beacon};
use crate::db::LocalStore;
use crate::models::{DiscoveredPeer, LanBeacon, PeerTicket};
use crate::p2p::NodeEvent;
use chrono::Utc;
use local_ip_address::list_afinet_netifas;
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::Arc;
use tokio::net::UdpSocket;
use tokio::sync::{RwLock, broadcast, mpsc};
use tokio::time::{Duration, interval};
use tracing::{debug, warn};
use zeroize::Zeroize;

/// 區網探索固定 UDP 連接埠。
pub const LAN_DISCOVERY_PORT: u16 = 47790;

/// 區網探索 IPv4 Multicast 群組位址。
pub const LAN_MULTICAST_ADDR: Ipv4Addr = Ipv4Addr::new(239, 255, 77, 90);

/// 節點廣播存活有效時間（秒）。提高容錯以因應手機 Wi-Fi 省電排程。
const BEACON_TTL_SECS: i64 = 30;

/// 區網自動探索管理器。
pub struct LanDiscovery {
    discovered: Arc<RwLock<HashMap<String, DiscoveredPeer>>>,
    shutdown_tx: mpsc::Sender<()>,
}

impl LanDiscovery {
    /// 啟動區網自動探索廣播與監聽任務（若 UDP Port 被系統環境限制，會安全降級不中斷主程式）。
    pub fn start(
        store: Arc<LocalStore>,
        mut signing_key_bytes: [u8; 32],
        ticket_provider: Arc<dyn Fn() -> Option<PeerTicket> + Send + Sync>,
        event_tx: broadcast::Sender<NodeEvent>,
    ) -> Arc<Self> {
        let discovered: Arc<RwLock<HashMap<String, DiscoveredPeer>>> =
            Arc::new(RwLock::new(HashMap::new()));
        let (shutdown_tx, mut shutdown_rx) = mpsc::channel::<()>(1);

        let signing_key = signing_key_from_bytes(&signing_key_bytes);
        signing_key_bytes.zeroize();
        let own_pubkey = pubkey_hex(&signing_key);

        let recv_discovered = Arc::clone(&discovered);
        let recv_store = Arc::clone(&store);
        let recv_event_tx = event_tx.clone();
        let recv_own_pk = own_pubkey.clone();

        // 1. 啟動監聽 Task（使用 SO_REUSEADDR 允許多個本機節點同時共用 47790 Port）
        let send_discovered = Arc::clone(&discovered);
        let send_store = Arc::clone(&store);
        let send_event_tx = event_tx;

        tokio::spawn(async move {
            let recv_socket = match bind_reusable_multicast_socket() {
                Ok(s) => Some(s),
                Err(e) => {
                    warn!("區網自動探索監聽 Socket 啟動失敗（已安全降級）：{e}");
                    None
                }
            };

            let send_socket = UdpSocket::bind("0.0.0.0:0").await.ok().inspect(|sock| {
                let _ = sock.set_broadcast(true);
                let _ = sock.set_multicast_loop_v4(true);
            });

            let mut joined_ifaces: HashSet<Ipv4Addr> = HashSet::new();
            let mut tick = interval(Duration::from_secs(3));
            let mut buf = [0u8; 8192];
            let mcast_target =
                SocketAddr::V4(SocketAddrV4::new(LAN_MULTICAST_ADDR, LAN_DISCOVERY_PORT));
            let bcast_target =
                SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, LAN_DISCOVERY_PORT));

            loop {
                tokio::select! {
                    _ = shutdown_rx.recv() => {
                        debug!("區網探索任務收到關閉訊號");
                        break;
                    }
                    _ = tick.tick() => {
                        // 動態偵測手機新連上的 Wi-Fi 網卡並加入 Multicast 群組
                        let lan_v4s = collect_lan_ipv4_addrs();
                        if let Some(ref rs) = recv_socket {
                            for ip in &lan_v4s {
                                if joined_ifaces.insert(*ip) {
                                    let _ = rs.join_multicast_v4(LAN_MULTICAST_ADDR, *ip);
                                }
                            }
                        }

                        // 清理過期節點
                        let now = Utc::now().timestamp();
                        let pruned = {
                            let mut map = send_discovered.write().await;
                            let before = map.len();
                            map.retain(|_, p| now - p.last_seen_at <= BEACON_TTL_SECS);
                            map.len() != before
                        };
                        if pruned {
                            let _ = send_event_tx.send(NodeEvent::NearbyPeersUpdated);
                        }

                        // 廣播自身簽章 Beacon（逐一透過各區網 IPv4 網卡送出 Multicast + 子網廣播 + 全域廣播，
                        // 解決 Android 在行動網路與 Wi-Fi 並存時封包未從 Wi-Fi 網卡送出的問題）
                        if let Some(ticket) = ticket_provider() {
                            let info = send_store.get_identity_info().ok().flatten();
                            let display_name = info
                                .as_ref()
                                .map(|i| i.display_name.clone())
                                .unwrap_or_else(|| ticket.display_name.clone());
                            let bio = info.map(|i| i.bio).unwrap_or_default();

                            let mut beacon = LanBeacon {
                                version: 1,
                                pubkey: own_pubkey.clone(),
                                display_name,
                                bio,
                                ticket,
                                ts: now,
                                signature: String::new(),
                            };
                            beacon.signature = sign_lan_beacon(&signing_key, &beacon);
                            if let Ok(payload) = serde_json::to_vec(&beacon) {
                                if let Some(ref sock) = send_socket {
                                    let _ = sock.send_to(&payload, mcast_target).await;
                                    let _ = sock.send_to(&payload, bcast_target).await;
                                }
                                for ip in &lan_v4s {
                                    broadcast_on_interface(&payload, *ip);
                                }
                            }
                        }
                    }
                    recv_res = async {
                        match &recv_socket {
                            Some(s) => s.recv_from(&mut buf).await,
                            None => std::future::pending().await,
                        }
                    } => {
                        if let Ok((len, src_addr)) = recv_res
                            && let Ok(mut beacon) = serde_json::from_slice::<LanBeacon>(&buf[..len]) {
                                if beacon.pubkey == recv_own_pk || !verify_lan_beacon(&beacon) {
                                    continue;
                                }
                                // 以實際 UDP 來源 IP 自動補強直連地址（確保同 Wi-Fi 手機端即時互通）
                                if let IpAddr::V4(src_v4) = src_addr.ip()
                                    && !src_v4.is_loopback() && !src_v4.is_unspecified() {
                                        let udp_port = beacon
                                            .ticket
                                            .direct_addrs
                                            .iter()
                                            .filter_map(|s| s.parse::<SocketAddr>().ok())
                                            .find(|a| a.is_ipv4())
                                            .map(|a| a.port());
                                        if let Some(port) = udp_port {
                                            let cand = format!("{src_v4}:{port}");
                                            if !beacon.ticket.direct_addrs.contains(&cand) {
                                                beacon.ticket.direct_addrs.insert(0, cand);
                                            }
                                        }
                                    }
                                let Ok(ticket_encoded) = beacon.ticket.encode_ticket() else {
                                    continue;
                                };
                                if let Ok(ticket_json) = serde_json::to_string(&beacon.ticket) {
                                    let _ = recv_store.update_peer_ticket_if_exists(&beacon.pubkey, &ticket_json);
                                }

                                let now = Utc::now().timestamp();
                                let mut map = recv_discovered.write().await;
                                let is_new = !map.contains_key(&beacon.pubkey);
                                map.insert(
                                    beacon.pubkey.clone(),
                                    DiscoveredPeer {
                                        pubkey: beacon.pubkey,
                                        display_name: beacon.display_name,
                                        bio: beacon.bio,
                                        ticket: beacon.ticket,
                                        ticket_encoded,
                                        last_seen_at: now,
                                        relationship: None,
                                    },
                                );
                                drop(map);
                                if is_new {
                                    let _ = recv_event_tx.send(NodeEvent::NearbyPeersUpdated);
                                }
                            }
                    }
                }
            }
        });

        Arc::new(Self {
            discovered,
            shutdown_tx,
        })
    }

    /// 列出目前在區網中偵測到的附近節點，並自動標註與本機的好友關係狀態。
    pub async fn list_discovered(&self, store: &LocalStore) -> Vec<DiscoveredPeer> {
        let now = Utc::now().timestamp();
        let peers_map: HashMap<String, crate::models::RelationshipStatus> = store
            .list_peers()
            .unwrap_or_default()
            .into_iter()
            .map(|p| (p.peer_pubkey, p.relationship))
            .collect();

        let guard = self.discovered.read().await;
        let mut out: Vec<DiscoveredPeer> = guard
            .values()
            .filter(|d| now - d.last_seen_at <= BEACON_TTL_SECS)
            .cloned()
            .map(|mut d| {
                d.relationship = peers_map.get(&d.pubkey).copied();
                d
            })
            .collect();
        out.sort_by_key(|a| std::cmp::Reverse(a.last_seen_at));
        out
    }

    /// 查詢指定公鑰目前是否出現在區網廣播清單並回傳其最新票券。
    pub async fn get_latest_ticket(&self, pubkey: &str) -> Option<PeerTicket> {
        let now = Utc::now().timestamp();
        let guard = self.discovered.read().await;
        guard
            .get(pubkey)
            .filter(|d| now - d.last_seen_at <= BEACON_TTL_SECS)
            .map(|d| d.ticket.clone())
    }

    /// 關閉區網探索任務。
    pub async fn shutdown(&self) {
        let _ = self.shutdown_tx.send(()).await;
    }
}

fn collect_lan_ipv4_addrs() -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    if let Ok(ifaces) = list_afinet_netifas() {
        for (_name, addr) in ifaces {
            if let IpAddr::V4(v4) = addr
                && !v4.is_loopback()
                && !v4.is_unspecified()
                && !v4.is_link_local()
                && !out.contains(&v4)
            {
                out.push(v4);
            }
        }
    }
    out
}

fn broadcast_on_interface(payload: &[u8], iface_ip: Ipv4Addr) {
    let Ok(sock) = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)) else {
        return;
    };
    let _ = sock.set_broadcast(true);
    let _ = sock.set_multicast_if_v4(&iface_ip);
    let _ = sock.set_multicast_ttl_v4(4);
    let _ = sock.set_multicast_loop_v4(true);
    if sock.bind(&SocketAddrV4::new(iface_ip, 0).into()).is_err() {
        return;
    }
    let std_sock: std::net::UdpSocket = sock.into();
    let _ = std_sock.set_nonblocking(true);

    let mcast_target = SocketAddrV4::new(LAN_MULTICAST_ADDR, LAN_DISCOVERY_PORT);
    let bcast_target = SocketAddrV4::new(Ipv4Addr::BROADCAST, LAN_DISCOVERY_PORT);
    let octets = iface_ip.octets();
    let subnet_bcast = SocketAddrV4::new(
        Ipv4Addr::new(octets[0], octets[1], octets[2], 255),
        LAN_DISCOVERY_PORT,
    );

    let _ = std_sock.send_to(payload, mcast_target);
    let _ = std_sock.send_to(payload, subnet_bcast);
    let _ = std_sock.send_to(payload, bcast_target);
}

fn bind_reusable_multicast_socket() -> std::io::Result<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_reuse_address(true)?;
    #[cfg(all(unix, not(target_os = "solaris"), not(target_os = "illumos")))]
    let _ = socket.set_reuse_port(true);

    let bind_addr = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, LAN_DISCOVERY_PORT);
    socket.bind(&bind_addr.into())?;
    socket.set_broadcast(true)?;
    socket.set_multicast_loop_v4(true)?;
    let _ = socket.join_multicast_v4(&LAN_MULTICAST_ADDR, &Ipv4Addr::UNSPECIFIED);
    let _ = socket.join_multicast_v4(&LAN_MULTICAST_ADDR, &Ipv4Addr::LOCALHOST);
    for ip in collect_lan_ipv4_addrs() {
        let _ = socket.join_multicast_v4(&LAN_MULTICAST_ADDR, &ip);
    }
    socket.set_nonblocking(true)?;

    let std_sock: std::net::UdpSocket = socket.into();
    UdpSocket::from_std(std_sock)
}
