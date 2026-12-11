//! Hereon 點對點通訊模組：依職責拆分為線路協定（wire）、同步處理（sync）、連線生命週期（connection）與對外節點介面（mod）。

mod connection;
mod sync;
mod wire;

pub use wire::{HEREON_ALPN, NodeEvent, WireMessage};

use crate::crypto::{pubkey_hex, sha256_hex, sign_view_receipt, signing_key_from_bytes};
use crate::db::LocalStore;
use crate::discovery::LanDiscovery;
use crate::error::{HereonError, Result};
use crate::feed::EphemeralStore;
use crate::models::{
    Comment, CommentTombstone, DirectMessage, DiscoveredPeer, DmTombstone, FriendRequestDelivery,
    PeerConnectionStatus, PeerTicket, Post, PostTombstone, ProfileDetails, Reaction,
    RelationshipStatus, SignedViewReceipt,
};
use chrono::Utc;
use ed25519_dalek::SigningKey;
use iroh::endpoint::{Connection, presets};
use iroh::{Endpoint, RelayMode, SecretKey, TransportAddr};
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::{Arc, Weak};
use tokio::sync::{RwLock, broadcast, mpsc};
use tokio::time::{Duration, timeout};
use tracing::{debug, info};
use wire::{detect_transport, read_binary_payload, read_wire_message, write_wire_message};
use zeroize::Zeroizing;
/// 封裝運行中的 `iroh::Endpoint`、區網探索與線上好友連線池。
pub struct P2pNode {
    endpoint: Endpoint,
    own_pubkey: String,
    signing_key_bytes: Zeroizing<[u8; 32]>,
    store: Arc<LocalStore>,
    ephemeral: Arc<RwLock<EphemeralStore>>,
    connections: Arc<RwLock<HashMap<String, Connection>>>,
    missed_pings: Arc<RwLock<HashMap<String, u8>>>,
    dialing_locks: Arc<RwLock<HashSet<String>>>,
    discovery: RwLock<Option<Arc<LanDiscovery>>>,
    event_tx: broadcast::Sender<NodeEvent>,
    shutdown_tx: mpsc::Sender<()>,
    direct_only: bool,
}

impl P2pNode {
    /// 啟動 `iroh` P2P 節點（預設同時啟用區網自動探索）。
    pub async fn start(
        store: Arc<LocalStore>,
        ephemeral: Arc<RwLock<EphemeralStore>>,
        signing_key: &SigningKey,
        direct_only: bool,
        event_tx: broadcast::Sender<NodeEvent>,
    ) -> Result<Arc<Self>> {
        Self::start_with_options(store, ephemeral, signing_key, direct_only, true, event_tx).await
    }

    /// 啟動 `iroh` P2P 節點（可指定是否啟用區網自動探索）。
    pub async fn start_with_options(
        store: Arc<LocalStore>,
        ephemeral: Arc<RwLock<EphemeralStore>>,
        signing_key: &SigningKey,
        direct_only: bool,
        enable_lan_discovery: bool,
        event_tx: broadcast::Sender<NodeEvent>,
    ) -> Result<Arc<Self>> {
        let own_pubkey = pubkey_hex(signing_key);
        let key_bytes = Zeroizing::new(signing_key.to_bytes());
        let secret = SecretKey::from_bytes(&key_bytes);

        let builder = if direct_only {
            Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Disabled)
                .secret_key(secret)
                .alpns(vec![HEREON_ALPN.to_vec()])
        } else {
            Endpoint::builder(presets::N0)
                .secret_key(secret)
                .alpns(vec![HEREON_ALPN.to_vec()])
        };

        let endpoint = builder
            .bind()
            .await
            .map_err(|e| HereonError::P2p(format!("啟動 iroh Endpoint 失敗：{e}")))?;

        if !direct_only {
            let _ = timeout(Duration::from_millis(900), endpoint.online()).await;
        }

        let (shutdown_tx, mut shutdown_rx) = mpsc::channel::<()>(1);
        let node = Arc::new(Self {
            endpoint,
            own_pubkey,
            signing_key_bytes: key_bytes.clone(),
            store: Arc::clone(&store),
            ephemeral,
            connections: Arc::new(RwLock::new(HashMap::new())),
            missed_pings: Arc::new(RwLock::new(HashMap::new())),
            dialing_locks: Arc::new(RwLock::new(HashSet::new())),
            discovery: RwLock::new(None),
            event_tx: event_tx.clone(),
            shutdown_tx,
            direct_only,
        });

        if enable_lan_discovery {
            let weak_node: Weak<Self> = Arc::downgrade(&node);
            let ticket_provider: Arc<dyn Fn() -> Option<PeerTicket> + Send + Sync> =
                Arc::new(move || weak_node.upgrade().and_then(|n| n.my_ticket().ok()));
            let disc = LanDiscovery::start(store, *key_bytes, ticket_provider, event_tx);
            *node.discovery.write().await = Some(disc);
        }

        // 啟動背景接收連線迴圈
        let accept_node = Arc::clone(&node);
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = shutdown_rx.recv() => {
                        info!("P2P 接收迴圈收到關閉訊號");
                        break;
                    }
                    incoming_opt = accept_node.endpoint.accept() => {
                        let Some(incoming) = incoming_opt else {
                            break;
                        };
                        let node_clone = Arc::clone(&accept_node);
                        tokio::spawn(async move {
                            if let Err(err) = node_clone.handle_incoming(incoming).await {
                                debug!("處理連入 P2P 連線結束：{err}");
                            }
                        });
                    }
                }
            }
        });

        // 啟動週期性好友連線狀態檢測、自動重連與待送邀請補送任務
        let monitor_node = Arc::clone(&node);
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(4));
            let mut round: u64 = 0;
            interval.tick().await;
            loop {
                interval.tick().await;
                if monitor_node.endpoint.is_closed() {
                    break;
                }
                round = round.wrapping_add(1);
                monitor_node.reconcile_connections(round).await;
            }
        });

        Ok(node)
    }

    /// 取得目前節點的 Ed25519 公鑰（64 字元 hex）。
    pub fn own_pubkey(&self) -> &str {
        &self.own_pubkey
    }

    /// 是否處於僅直連模式（停用公開中繼）。
    pub fn is_direct_only(&self) -> bool {
        self.direct_only
    }

    /// 取得本機目前最新的 `PeerTicket`（自動補齊實際綁定 UDP Port 與區網/迴路直連位址）。
    pub fn my_ticket(&self) -> Result<PeerTicket> {
        let addr = self.endpoint.addr();
        let identity = self.store.get_identity_info()?;
        let display_name = identity
            .map(|i| i.display_name)
            .unwrap_or_else(|| "Hereon 節點".to_string());

        let mut relay_url = None;
        let mut direct_addrs = Vec::new();
        let mut v4_port: Option<u16> = None;

        for sock in self.endpoint.bound_sockets() {
            if sock.is_ipv4() && v4_port.is_none() {
                v4_port = Some(sock.port());
            }
            if !sock.ip().is_unspecified() {
                let s = sock.to_string();
                if !direct_addrs.contains(&s) {
                    direct_addrs.push(s);
                }
            }
        }

        for ta in &addr.addrs {
            match ta {
                TransportAddr::Relay(url) => {
                    if relay_url.is_none() {
                        relay_url = Some(url.to_string());
                    }
                }
                TransportAddr::Ip(sock) => {
                    if sock.is_ipv4() && v4_port.is_none() {
                        v4_port = Some(sock.port());
                    }
                    if !sock.ip().is_unspecified() {
                        let s = sock.to_string();
                        if !direct_addrs.contains(&s) {
                            direct_addrs.push(s);
                        }
                    }
                }
                _ => {}
            }
        }

        if let Some(port) = v4_port {
            let loopback = SocketAddr::new("127.0.0.1".parse().unwrap(), port).to_string();
            if !direct_addrs.contains(&loopback) {
                direct_addrs.insert(0, loopback);
            }
            if let Ok(lan_ip) = local_ip_address::local_ip()
                && lan_ip.is_ipv4()
            {
                let candidate = SocketAddr::new(lan_ip, port).to_string();
                if !direct_addrs.contains(&candidate) {
                    direct_addrs.insert(0, candidate);
                }
            }
        }

        Ok(PeerTicket {
            version: 1,
            pubkey: self.own_pubkey.clone(),
            display_name,
            relay_url,
            direct_addrs,
        })
    }

    /// 列出區網探索到的附近在線節點。
    pub async fn list_discovered_peers(&self) -> Vec<DiscoveredPeer> {
        let guard = self.discovery.read().await;
        if let Some(disc) = guard.as_ref() {
            disc.list_discovered(&self.store).await
        } else {
            Vec::new()
        }
    }

    /// 類 FB 主動送出好友邀請：
    /// 1. 寫入本機 `outgoing_pending`（若對方先前已寄來邀請則直接升級為正式好友）；
    /// 2. 立即透過 QUIC 傳送簽章邀請封包給對方；
    /// 3. 即使對方暫時離線也保留邀請紀錄，待對方上線自動補送。
    pub async fn send_friend_request(
        &self,
        ticket: &PeerTicket,
        alias_opt: Option<&str>,
        circles: &[String],
        message: &str,
    ) -> Result<FriendRequestDelivery> {
        let target_pk = ticket.pubkey.trim().to_ascii_lowercase();
        if target_pk == self.own_pubkey {
            return Err(HereonError::InvalidInput(
                "不能向自己發送好友邀請".to_string(),
            ));
        }

        let alias = alias_opt
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&ticket.display_name);
        let effective_ticket = self.merge_discovered_ticket(&target_pk, ticket).await;
        let ticket_json = serde_json::to_string(&effective_ticket)?;

        let (_, auto_accepted) = self.store.upsert_outgoing_friend_request(
            &target_pk,
            alias,
            circles,
            message,
            Some(&ticket_json),
        )?;

        if auto_accepted {
            let _ = self
                .deliver_friend_accept(&target_pk, Some(&effective_ticket))
                .await;
            let _ = self.connect_and_sync_peer(&target_pk).await;
            return Ok(FriendRequestDelivery::AutoAccepted);
        }

        // 若原本已是正式好友，直接嘗試同步連線
        if self.store.is_peer_allowed(&target_pk).unwrap_or(false) {
            let _ = self.connect_and_sync_peer(&target_pk).await;
            return Ok(FriendRequestDelivery::AutoAccepted);
        }

        match self
            .deliver_friend_request(&effective_ticket, message)
            .await
        {
            Ok(Some(acceptor_ticket)) => {
                // 對方同時也已把我們加過或立刻互加
                let acc_json = serde_json::to_string(&acceptor_ticket)?;
                self.store
                    .accept_incoming_friend_request(&target_pk, None, None)?;
                let _ = self
                    .store
                    .update_peer_ticket_if_exists(&target_pk, &acc_json);
                let _ = self.connect_and_sync_peer(&target_pk).await;
                Ok(FriendRequestDelivery::AutoAccepted)
            }
            Ok(None) => Ok(FriendRequestDelivery::Delivered),
            Err(e) => {
                debug!(
                    "好友邀請暫未能即時送達 {}（已排程離線補送）：{e}",
                    &target_pk[..8]
                );
                Ok(FriendRequestDelivery::QueuedOffline)
            }
        }
    }

    /// 同意收到的好友邀請：升級為正式好友，立即通知對方並建立 P2P 直連同步動態。
    pub async fn accept_friend_request(
        &self,
        peer_pubkey: &str,
        alias_opt: Option<&str>,
        circles: Option<&[String]>,
    ) -> Result<PeerConnectionStatus> {
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        let peer = self
            .store
            .accept_incoming_friend_request(&clean_pk, alias_opt, circles)?;

        let mut ticket_opt = peer
            .ticket_json
            .as_deref()
            .and_then(|s| serde_json::from_str::<PeerTicket>(s).ok());
        if let Some(latest) = self.latest_discovered_ticket(&clean_pk).await {
            ticket_opt = Some(latest);
        }

        let _ = self
            .deliver_friend_accept(&clean_pk, ticket_opt.as_ref())
            .await;

        let _ = self.event_tx.send(NodeEvent::FeedUpdated {
            reason: "friend_accepted".to_string(),
        });

        // 嘗試立即連線同步；就算對方剛好離線也不會讓「同意好友」本身失敗
        match self.connect_and_sync_peer(&clean_pk).await {
            Ok(st) => Ok(st),
            Err(_) => Ok(self.ephemeral.read().await.peer_status(&clean_pk)),
        }
    }

    /// 重新發送待確認的 `outgoing_pending` 好友邀請。
    pub async fn resend_friend_request(&self, peer_pubkey: &str) -> Result<FriendRequestDelivery> {
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        let Some(peer) = self.store.get_peer(&clean_pk)? else {
            return Err(HereonError::NotFound("找不到該筆好友邀請".to_string()));
        };
        if peer.relationship == RelationshipStatus::Accepted {
            let _ = self.connect_and_sync_peer(&clean_pk).await;
            return Ok(FriendRequestDelivery::AutoAccepted);
        }
        let mut ticket = peer
            .ticket_json
            .as_deref()
            .and_then(|s| serde_json::from_str::<PeerTicket>(s).ok())
            .unwrap_or(PeerTicket {
                version: 1,
                pubkey: clean_pk.clone(),
                display_name: peer.alias.clone(),
                relay_url: None,
                direct_addrs: Vec::new(),
            });
        ticket = self.merge_discovered_ticket(&clean_pk, &ticket).await;

        match self
            .deliver_friend_request(&ticket, &peer.request_message)
            .await
        {
            Ok(Some(acc_ticket)) => {
                let acc_json = serde_json::to_string(&acc_ticket)?;
                self.store
                    .accept_incoming_friend_request(&clean_pk, None, None)?;
                let _ = self
                    .store
                    .update_peer_ticket_if_exists(&clean_pk, &acc_json);
                let _ = self.connect_and_sync_peer(&clean_pk).await;
                Ok(FriendRequestDelivery::AutoAccepted)
            }
            Ok(None) => Ok(FriendRequestDelivery::Delivered),
            Err(_) => Ok(FriendRequestDelivery::QueuedOffline),
        }
    }

    /// 主動連線至已確認好友並執行一次完整雙向同步。
    pub async fn connect_and_sync_peer(&self, peer_pubkey: &str) -> Result<PeerConnectionStatus> {
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        let Some(peer) = self.store.get_peer(&clean_pk)? else {
            return Err(HereonError::NotFound("找不到好友節點".to_string()));
        };
        if peer.relationship != RelationshipStatus::Accepted || !peer.is_allowed {
            return Err(HereonError::Auth(
                "尚未成為正式好友或已被封鎖，無法同步動態".to_string(),
            ));
        }

        let conn = self
            .get_or_connect(&clean_pk, peer.ticket_json.as_deref())
            .await?;
        let transport = detect_transport(&conn);

        self.ephemeral
            .write()
            .await
            .mark_peer_online(&clean_pk, &transport);
        let _ = self.store.touch_peer_connected(&clean_pk, None);
        let _ = self.event_tx.send(NodeEvent::PeerOnline {
            peer_pubkey: clean_pk.clone(),
            transport: transport.clone(),
        });

        self.sync_over_connection(&clean_pk, &conn).await?;
        Ok(self.ephemeral.read().await.peer_status(&clean_pk))
    }

    /// 主動斷開與指定好友的 P2P 連線，並依嚴格模式決定是否清除記憶體動態。
    pub async fn disconnect_peer(&self, peer_pubkey: &str) -> Result<()> {
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        if let Some(conn) = self.connections.write().await.remove(&clean_pk) {
            conn.close(0u32.into(), b"user_disconnected");
        }
        let strict = self.store.get_settings()?.strict_ephemeral_mode;
        self.ephemeral
            .write()
            .await
            .mark_peer_offline(&clean_pk, strict);
        let _ = self.event_tx.send(NodeEvent::PeerOffline {
            peer_pubkey: clean_pk,
            cleared_ephemeral: strict,
        });
        Ok(())
    }

    /// 向所有目前在線的允許好友即時廣播新貼文。
    pub async fn broadcast_post(&self, post: &Post) {
        self.broadcast_message(WireMessage::PushPost { post: post.clone() })
            .await;
    }

    /// 向所有目前在線的允許好友即時廣播簽章刪文墓碑。
    pub async fn broadcast_tombstone(&self, tombstone: &PostTombstone) {
        self.broadcast_message(WireMessage::PushTombstone {
            tombstone: tombstone.clone(),
        })
        .await;
    }

    /// 向所有目前在線的允許好友即時廣播新留言或編輯後的留言。
    pub async fn broadcast_comment(&self, comment: &Comment) {
        self.broadcast_message(WireMessage::PushComment {
            comment: comment.clone(),
        })
        .await;
    }

    /// 向所有目前在線的允許好友即時廣播刪除留言墓碑。
    pub async fn broadcast_comment_tombstone(&self, tombstone: &CommentTombstone) {
        self.broadcast_message(WireMessage::PushCommentTombstone {
            tombstone: tombstone.clone(),
        })
        .await;
    }

    /// 向貼文作者傳送已讀觸及回執，供作者統計觸及人數。
    pub async fn send_view_receipt(&self, author_pubkey: &str, post_id: &str) {
        if author_pubkey == self.own_pubkey || post_id.is_empty() {
            return;
        }
        let signing_key = signing_key_from_bytes(&self.signing_key_bytes);
        let mut receipt = SignedViewReceipt {
            post_id: post_id.to_string(),
            viewer_pubkey: self.own_pubkey.clone(),
            viewed_at: Utc::now().timestamp(),
            signature: String::new(),
        };
        receipt.signature = sign_view_receipt(&signing_key, &receipt);

        let conn_opt = self.connections.read().await.get(author_pubkey).cloned();
        if let Some(conn) = conn_opt {
            tokio::spawn(async move {
                if let Ok((mut send, _)) = conn.open_bi().await {
                    let _ =
                        write_wire_message(&mut send, &WireMessage::PushViewReceipt { receipt })
                            .await;
                    let _ = send.finish();
                }
            });
        }
    }

    /// 立即對所有離線中的正式好友與待送邀請發起背景重連，並向所有已連線好友發起雙向即時同步。
    pub async fn sync_all_peers(self: &Arc<Self>) -> usize {
        self.dial_offline_peers().await;
        let active: Vec<(String, Connection)> = {
            let guard = self.connections.read().await;
            guard.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
        };
        let mut handles = Vec::with_capacity(active.len());
        for (pk, conn) in active {
            let me = Arc::clone(self);
            handles.push(tokio::spawn(async move {
                matches!(
                    timeout(Duration::from_secs(4), me.sync_over_connection(&pk, &conn)).await,
                    Ok(Ok(()))
                )
            }));
        }
        let mut synced = 0usize;
        for h in handles {
            if matches!(h.await, Ok(true)) {
                synced += 1;
            }
        }
        synced
    }

    /// 立即對所有離線中的正式好友與待送邀請發起背景重連（供手機切換網路／喚醒前景使用）。
    pub async fn trigger_reconnect_all(self: &Arc<Self>) {
        self.dial_offline_peers().await;
    }

    /// 向所有在線好友即時廣播個人「關於我」公開基本資料更新（隱藏項目已事先清空）。
    pub async fn broadcast_profile(&self, display_name: &str, profile: &ProfileDetails) {
        self.broadcast_message(WireMessage::PushProfile {
            pubkey: self.own_pubkey.clone(),
            display_name: display_name.to_string(),
            profile: profile.sanitized_for_friends(),
        })
        .await;
    }

    /// 傳送一對一加密私訊給指定好友；若目前在線則立即送達，否則保留待同步後自動補送。
    pub async fn send_direct_message(&self, recipient_pubkey: &str, dm: &DirectMessage) -> bool {
        let clean_pk = recipient_pubkey.trim().to_ascii_lowercase();
        let peer_ticket = self
            .store
            .get_peer(&clean_pk)
            .ok()
            .flatten()
            .and_then(|p| p.ticket_json);
        let conn = if let Some(existing) = self.connections.read().await.get(&clean_pk).cloned() {
            existing
        } else if let Ok(c) = self.get_or_connect(&clean_pk, peer_ticket.as_deref()).await {
            c
        } else {
            return false;
        };
        if let Ok((mut send, _)) = conn.open_bi().await {
            let ok = write_wire_message(
                &mut send,
                &WireMessage::PushDirectMessage {
                    message: dm.clone(),
                },
            )
            .await
            .is_ok();
            let _ = send.finish();
            return ok;
        }
        false
    }

    /// 推送本人簽章刪除私訊墓碑給指定好友，通知對方同步收回刪除該則私訊。
    pub async fn send_dm_tombstone(&self, recipient_pubkey: &str, tombstone: &DmTombstone) -> bool {
        let clean_pk = recipient_pubkey.trim().to_ascii_lowercase();
        let peer_ticket = self
            .store
            .get_peer(&clean_pk)
            .ok()
            .flatten()
            .and_then(|p| p.ticket_json);
        let conn = if let Some(existing) = self.connections.read().await.get(&clean_pk).cloned() {
            existing
        } else if let Ok(c) = self.get_or_connect(&clean_pk, peer_ticket.as_deref()).await {
            c
        } else {
            return false;
        };
        if let Ok((mut send, _)) = conn.open_bi().await {
            let ok = write_wire_message(
                &mut send,
                &WireMessage::PushDirectMessageTombstone {
                    tombstone: tombstone.clone(),
                },
            )
            .await
            .is_ok();
            let _ = send.finish();
            return ok;
        }
        false
    }

    /// 主動通知好友已讀其私訊對話。
    pub async fn send_dm_read_receipt(&self, peer_pubkey: &str, up_to_ts: i64) {
        if up_to_ts <= 0 {
            return;
        }
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        let Some(conn) = self.connections.read().await.get(&clean_pk).cloned() else {
            return;
        };
        let own_pk = self.own_pubkey.clone();
        tokio::spawn(async move {
            if let Ok((mut send, _)) = conn.open_bi().await {
                let _ = write_wire_message(
                    &mut send,
                    &WireMessage::PushDirectMessageRead {
                        reader_pubkey: own_pk,
                        up_to_ts,
                    },
                )
                .await;
                let _ = send.finish();
            }
        });
    }

    /// 向所有目前在線的允許好友即時廣播表情回饋切換。
    pub async fn broadcast_reaction(&self, reaction: &Reaction) {
        self.broadcast_message(WireMessage::PushReaction {
            reaction: reaction.clone(),
        })
        .await;
    }

    /// 透過 P2P 連線向作者節點按需拉取圖片或影片，並嚴格驗證 SHA-256 雜湊值。
    pub async fn fetch_remote_media(
        &self,
        peer_pubkey: &str,
        media_id: &str,
        expected_hash: Option<&str>,
    ) -> Result<(String, Vec<u8>)> {
        let clean_pk = peer_pubkey.trim().to_ascii_lowercase();
        let peer_ticket = self.store.get_peer(&clean_pk)?.and_then(|p| p.ticket_json);
        let conn = self
            .get_or_connect(&clean_pk, peer_ticket.as_deref())
            .await?;

        let (mut send, mut recv) = conn
            .open_bi()
            .await
            .map_err(|e| HereonError::P2p(format!("開啟媒體傳輸串流失敗：{e}")))?;

        write_wire_message(
            &mut send,
            &WireMessage::MediaRequest {
                media_id: media_id.to_string(),
            },
        )
        .await?;
        let _ = send.finish();

        let resp = read_wire_message(&mut recv).await?;
        let WireMessage::MediaResponse {
            mime_type,
            file_hash,
            found,
            ..
        } = resp
        else {
            return Err(HereonError::P2p("非預期的媒體回應封包".to_string()));
        };

        if !found {
            return Err(HereonError::NotFound(
                "遠端節點找不到該媒體檔案".to_string(),
            ));
        }

        let bytes = read_binary_payload(&mut recv).await?;
        let actual_hash = sha256_hex(&bytes);
        if actual_hash != file_hash {
            return Err(HereonError::Crypto("媒體傳輸 SHA-256 校驗失敗".to_string()));
        }
        if let Some(exp) = expected_hash
            && !exp.is_empty()
            && actual_hash != exp
        {
            return Err(HereonError::Crypto(
                "媒體雜湊與貼文簽章宣告不符".to_string(),
            ));
        }

        let settings = self.store.get_settings()?;
        if settings.cache_peer_posts {
            if let Some(asset) = self.find_ephemeral_media_asset(&clean_pk, media_id).await {
                let _ = self.store.save_cached_peer_media(&asset, &bytes);
            }
        } else {
            self.ephemeral.write().await.insert_media_bytes(
                &clean_pk,
                media_id,
                mime_type.clone(),
                bytes.clone(),
            );
        }

        let _ = self.event_tx.send(NodeEvent::MediaReady {
            media_id: media_id.to_string(),
        });
        Ok((mime_type, bytes))
    }

    /// 查詢所有好友目前即時狀態列表。
    pub async fn list_peer_statuses(&self) -> Vec<PeerConnectionStatus> {
        let peers = self.store.list_peers().unwrap_or_default();
        let eph = self.ephemeral.read().await;
        peers
            .into_iter()
            .map(|p| eph.peer_status(&p.peer_pubkey))
            .collect()
    }

    /// 優雅關閉區網探索、所有 P2P 連線與 `iroh::Endpoint`。
    pub async fn shutdown(&self) {
        let _ = self.shutdown_tx.send(()).await;
        if let Some(disc) = self.discovery.write().await.take() {
            disc.shutdown().await;
        }
        let mut conns = self.connections.write().await;
        for (_, conn) in conns.drain() {
            conn.close(0u32.into(), b"node_shutdown");
        }
        drop(conns);
        self.endpoint.close().await;
    }
}
