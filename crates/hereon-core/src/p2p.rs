//! Hereon 點對點通訊模組：基於 `iroh 1.6.0`（QUIC + TLS 1.3 + Ed25519 公鑰撥號、類 FB 雙向好友邀請與自動重連）。

use crate::crypto::{
    pubkey_hex, sha256_hex, sign_friend_accept, sign_friend_request, sign_view_receipt,
    signing_key_from_bytes, verify_comment, verify_comment_tombstone, verify_direct_message,
    verify_dm_tombstone, verify_friend_accept, verify_friend_request, verify_post, verify_reaction,
    verify_tombstone, verify_view_receipt,
};
use crate::db::LocalStore;
use crate::discovery::LanDiscovery;
use crate::error::{HereonError, Result};
use crate::feed::EphemeralStore;
use crate::models::{
    Comment, CommentTombstone, DirectMessage, DiscoveredPeer, DmTombstone, FriendRequestDelivery,
    FriendSuggestionItem, PeerConnectionStatus, PeerTicket, Post, PostTombstone, ProfileDetails,
    Reaction, RelationshipStatus, SignedFriendAccept, SignedFriendRequest, SignedViewReceipt,
};
use chrono::Utc;
use ed25519_dalek::SigningKey;
use iroh::endpoint::{Connection, RecvStream, SendStream, presets};
use iroh::{Endpoint, EndpointAddr, PublicKey, RelayMode, RelayUrl, SecretKey, TransportAddr};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::str::FromStr;
use std::sync::{Arc, Weak};
use tokio::sync::{RwLock, broadcast, mpsc};
use tokio::time::{Duration, timeout};
use tracing::{debug, info, warn};
use zeroize::Zeroizing;

/// Hereon 自訂 QUIC ALPN 協定識別碼。
pub const HEREON_ALPN: &[u8] = b"hereon/sync/1";

/// 單筆 JSON 控制封包上限（4 MiB）。
const MAX_CONTROL_FRAME_BYTES: usize = 4 * 1024 * 1024;

/// 單筆二進位媒體傳輸上限（256 MiB，支援行動端高畫質影片）。
const MAX_MEDIA_FRAME_BYTES: usize = 256 * 1024 * 1024;

/// 點對點連線建立與傳輸逾時設定。
const IO_TIMEOUT: Duration = Duration::from_secs(12);

/// 主動撥號好友邀請／同意確認的快速逾時設定。
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

/// P2P 線路封包格式。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WireMessage {
    /// 握手宣告。
    Hello {
        pubkey: String,
        display_name: String,
        protocol_version: u8,
    },
    /// 類 FB 主動發送好友邀請（未成為正式好友前僅允許此類邀請封包）。
    FriendRequest { request: SignedFriendRequest },
    /// 收到好友邀請之即時回覆。
    FriendRequestAck {
        status: String,
        acceptor_ticket: Option<PeerTicket>,
    },
    /// 同意好友邀請確認通知。
    FriendAccept { accept: SignedFriendAccept },
    /// 同意好友邀請確認回覆。
    FriendAcceptAck { accepted: bool },
    /// 向好友請求同步最新貼文與互動資料。
    SyncRequest {
        since_ts: Option<i64>,
        limit: usize,
    },
    /// 同步回應：包含發送端自己的貼文、相關互動、刪文／刪留言墓碑、公開貼文與跨網好友推薦。
    SyncResponse {
        posts: Vec<Post>,
        comments: Vec<Comment>,
        reactions: Vec<Reaction>,
        tombstones: Vec<PostTombstone>,
        #[serde(default)]
        comment_tombstones: Vec<CommentTombstone>,
        #[serde(default)]
        public_posts: Vec<Post>,
        #[serde(default)]
        friend_suggestions: Vec<FriendSuggestionItem>,
        #[serde(default)]
        sender_profile: Option<ProfileDetails>,
        #[serde(default)]
        direct_messages: Vec<DirectMessage>,
        #[serde(default)]
        dm_tombstones: Vec<DmTombstone>,
    },
    /// 即時推送更新後的公開個人基本資料（「關於我」已公開欄位與頭像／封面）。
    PushProfile {
        pubkey: String,
        display_name: String,
        profile: ProfileDetails,
    },
    /// 即時推送一對一加密私訊。
    PushDirectMessage {
        message: DirectMessage,
    },
    /// 即時推送發送方收回刪除之私訊墓碑。
    PushDirectMessageTombstone {
        tombstone: DmTombstone,
    },
    /// 即時回報對方已讀私訊對話時間戳記。
    PushDirectMessageRead {
        reader_pubkey: String,
        up_to_ts: i64,
    },
    /// 即時推送新發佈或編輯後的貼文。
    PushPost { post: Post },
    /// 即時推送簽章刪文墓碑。
    PushTombstone { tombstone: PostTombstone },
    /// 即時推送新發佈、富媒體或編輯後的留言。
    PushComment { comment: Comment },
    /// 即時推送簽章刪除留言墓碑。
    PushCommentTombstone { tombstone: CommentTombstone },
    /// 即時推送簽章表情回饋。
    PushReaction { reaction: Reaction },
    /// 即時回報貼文已讀觸及回執給原作者。
    PushViewReceipt { receipt: SignedViewReceipt },
    /// 依 `media_id` 請求下載相片或影片原始二進位資料。
    MediaRequest { media_id: String },
    /// 媒體回應標頭；若 `found == true`，緊接傳輸原始二進位串流。
    MediaResponse {
        media_id: String,
        mime_type: String,
        file_hash: String,
        found: bool,
    },
    /// 連線保活心跳。
    Ping { ts: i64 },
    Pong { ts: i64 },
    /// 協定錯誤訊息。
    Error { message: String },
}

/// 推播給前端 UI（SSE）與測試觀察的節點即時事件。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum NodeEvent {
    PeerOnline {
        peer_pubkey: String,
        transport: String,
    },
    PeerOffline {
        peer_pubkey: String,
        cleared_ephemeral: bool,
    },
    FriendRequestReceived {
        from_pubkey: String,
        from_name: String,
        message: String,
    },
    FriendRequestAccepted {
        peer_pubkey: String,
        display_name: String,
    },
    NearbyPeersUpdated,
    FeedUpdated {
        reason: String,
    },
    MediaReady {
        media_id: String,
    },
    DirectMessageReceived {
        from_pubkey: String,
        from_name: String,
        preview: String,
        msg_id: String,
    },
    DirectMessageRead {
        peer_pubkey: String,
        up_to_ts: i64,
    },
    DirectMessageDeleted {
        peer_pubkey: String,
        msg_id: String,
    },
    /// 供行動端背景推播系統通知的統一事件。
    Notification {
        kind: String,
        title: String,
        body: String,
        route: String,
    },
}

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
                && lan_ip.is_ipv4() {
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
            return Err(HereonError::InvalidInput("不能向自己發送好友邀請".to_string()));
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
            let _ = self.deliver_friend_accept(&target_pk, Some(&effective_ticket)).await;
            let _ = self.connect_and_sync_peer(&target_pk).await;
            return Ok(FriendRequestDelivery::AutoAccepted);
        }

        // 若原本已是正式好友，直接嘗試同步連線
        if self.store.is_peer_allowed(&target_pk).unwrap_or(false) {
            let _ = self.connect_and_sync_peer(&target_pk).await;
            return Ok(FriendRequestDelivery::AutoAccepted);
        }

        match self.deliver_friend_request(&effective_ticket, message).await {
            Ok(Some(acceptor_ticket)) => {
                // 對方同時也已把我們加過或立刻互加
                let acc_json = serde_json::to_string(&acceptor_ticket)?;
                self.store
                    .accept_incoming_friend_request(&target_pk, None, None)?;
                let _ = self.store.update_peer_ticket_if_exists(&target_pk, &acc_json);
                let _ = self.connect_and_sync_peer(&target_pk).await;
                Ok(FriendRequestDelivery::AutoAccepted)
            }
            Ok(None) => Ok(FriendRequestDelivery::Delivered),
            Err(e) => {
                debug!("好友邀請暫未能即時送達 {}（已排程離線補送）：{e}", &target_pk[..8]);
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

        match self.deliver_friend_request(&ticket, &peer.request_message).await {
            Ok(Some(acc_ticket)) => {
                let acc_json = serde_json::to_string(&acc_ticket)?;
                self.store
                    .accept_incoming_friend_request(&clean_pk, None, None)?;
                let _ = self.store.update_peer_ticket_if_exists(&clean_pk, &acc_json);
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
                    let _ = write_wire_message(&mut send, &WireMessage::PushViewReceipt { receipt }).await;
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
    pub async fn send_dm_tombstone(
        &self,
        recipient_pubkey: &str,
        tombstone: &DmTombstone,
    ) -> bool {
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
        let peer_ticket = self
            .store
            .get_peer(&clean_pk)?
            .and_then(|p| p.ticket_json);
        let conn = self.get_or_connect(&clean_pk, peer_ticket.as_deref()).await?;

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
            return Err(HereonError::NotFound("遠端節點找不到該媒體檔案".to_string()));
        }

        let bytes = read_binary_payload(&mut recv).await?;
        let actual_hash = sha256_hex(&bytes);
        if actual_hash != file_hash {
            return Err(HereonError::Crypto("媒體傳輸 SHA-256 校驗失敗".to_string()));
        }
        if let Some(exp) = expected_hash
            && !exp.is_empty() && actual_hash != exp {
                return Err(HereonError::Crypto("媒體雜湊與貼文簽章宣告不符".to_string()));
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

    async fn latest_discovered_ticket(&self, peer_pubkey: &str) -> Option<PeerTicket> {
        let guard = self.discovery.read().await;
        if let Some(disc) = guard.as_ref() {
            disc.get_latest_ticket(peer_pubkey).await
        } else {
            None
        }
    }

    async fn merge_discovered_ticket(&self, peer_pubkey: &str, base: &PeerTicket) -> PeerTicket {
        if let Some(fresh) = self.latest_discovered_ticket(peer_pubkey).await {
            let mut merged = fresh;
            for addr in &base.direct_addrs {
                if !merged.direct_addrs.contains(addr) {
                    merged.direct_addrs.push(addr.clone());
                }
            }
            if merged.relay_url.is_none() {
                merged.relay_url = base.relay_url.clone();
            }
            merged
        } else {
            base.clone()
        }
    }

    async fn deliver_friend_request(
        &self,
        ticket: &PeerTicket,
        message: &str,
    ) -> Result<Option<PeerTicket>> {
        let signing_key = signing_key_from_bytes(&self.signing_key_bytes);
        let my_ticket = self.my_ticket()?;
        let mut req = SignedFriendRequest {
            from_pubkey: self.own_pubkey.clone(),
            from_name: my_ticket.display_name.clone(),
            message: message.trim().to_string(),
            from_ticket: my_ticket,
            created_at: Utc::now().timestamp(),
            signature: String::new(),
        };
        req.signature = sign_friend_request(&signing_key, &req);

        let ticket_json = serde_json::to_string(ticket)?;
        let addr = build_endpoint_addr(&ticket.pubkey, Some(&ticket_json))?;
        let conn = timeout(HANDSHAKE_TIMEOUT, self.endpoint.connect(addr, HEREON_ALPN))
            .await
            .map_err(|_| HereonError::P2p("撥號送出好友邀請逾時".to_string()))?
            .map_err(|e| HereonError::P2p(format!("撥號送出好友邀請失敗：{e}")))?;

        let (mut send, mut recv) = conn
            .open_bi()
            .await
            .map_err(|e| HereonError::P2p(format!("開啟好友邀請串流失敗：{e}")))?;
        write_wire_message(&mut send, &WireMessage::FriendRequest { request: req }).await?;
        let _ = send.finish();

        let ack = read_wire_message(&mut recv).await?;
        conn.close(0u32.into(), b"friend_request_done");

        match ack {
            WireMessage::FriendRequestAck {
                status,
                acceptor_ticket,
            } if status == "auto_accepted" => Ok(acceptor_ticket),
            WireMessage::FriendRequestAck { .. } => Ok(None),
            WireMessage::Error { message } => Err(HereonError::Auth(message)),
            _ => Err(HereonError::P2p("非預期的好友邀請回覆".to_string())),
        }
    }

    async fn deliver_friend_accept(
        &self,
        target_pubkey: &str,
        ticket_opt: Option<&PeerTicket>,
    ) -> Result<()> {
        let signing_key = signing_key_from_bytes(&self.signing_key_bytes);
        let my_ticket = self.my_ticket()?;
        let mut acc = SignedFriendAccept {
            from_pubkey: self.own_pubkey.clone(),
            from_name: my_ticket.display_name.clone(),
            to_pubkey: target_pubkey.to_string(),
            from_ticket: my_ticket,
            accepted_at: Utc::now().timestamp(),
            signature: String::new(),
        };
        acc.signature = sign_friend_accept(&signing_key, &acc);

        let ticket_json = ticket_opt.and_then(|t| serde_json::to_string(t).ok());
        let addr = build_endpoint_addr(target_pubkey, ticket_json.as_deref())?;
        let conn = timeout(HANDSHAKE_TIMEOUT, self.endpoint.connect(addr, HEREON_ALPN))
            .await
            .map_err(|_| HereonError::P2p("傳送同意好友通知逾時".to_string()))?
            .map_err(|e| HereonError::P2p(format!("傳送同意好友通知失敗：{e}")))?;

        let (mut send, mut recv) = conn
            .open_bi()
            .await
            .map_err(|e| HereonError::P2p(format!("開啟同意通知串流失敗：{e}")))?;
        write_wire_message(&mut send, &WireMessage::FriendAccept { accept: acc }).await?;
        let _ = send.finish();

        let _ = timeout(HANDSHAKE_TIMEOUT, read_wire_message(&mut recv)).await;
        conn.close(0u32.into(), b"friend_accept_done");
        Ok(())
    }

    async fn find_ephemeral_media_asset(
        &self,
        peer_pubkey: &str,
        media_id: &str,
    ) -> Option<crate::models::MediaAsset> {
        let eph = self.ephemeral.read().await;
        if let Some(state) = eph.peers.get(peer_pubkey) {
            for post in state.posts.values() {
                if let Some(asset) = post.media.iter().find(|m| m.media_id == media_id) {
                    return Some(asset.clone());
                }
            }
        }
        for c in eph.global_comments.values() {
            if let Some(asset) = c.media.iter().find(|m| m.media_id == media_id) {
                return Some(asset.clone());
            }
        }
        None
    }

    async fn broadcast_message(&self, msg: WireMessage) {
        let conns: Vec<(String, Connection)> = {
            let guard = self.connections.read().await;
            guard.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
        };

        for (peer_pk, conn) in conns {
            if !self.store.is_peer_allowed(&peer_pk).unwrap_or(false) {
                continue;
            }
            let msg_clone = msg.clone();
            tokio::spawn(async move {
                if let Ok((mut send, _recv)) = conn.open_bi().await {
                    let _ = write_wire_message(&mut send, &msg_clone).await;
                    let _ = send.finish();
                }
            });
        }
    }

    async fn get_or_connect(
        &self,
        peer_pubkey: &str,
        ticket_json: Option<&str>,
    ) -> Result<Connection> {
        if let Some(existing) = self.connections.read().await.get(peer_pubkey).cloned()
            && existing.close_reason().is_none() {
                return Ok(existing);
            }

        // 優先合併區網探索到的最新直連 IP/Port
        let merged_json: Option<String> = match (
            ticket_json.and_then(|j| serde_json::from_str::<PeerTicket>(j).ok()),
            self.latest_discovered_ticket(peer_pubkey).await,
        ) {
            (Some(base), Some(_)) => {
                let merged = self.merge_discovered_ticket(peer_pubkey, &base).await;
                serde_json::to_string(&merged).ok()
            }
            (None, Some(fresh)) => serde_json::to_string(&fresh).ok(),
            _ => ticket_json.map(|s| s.to_string()),
        };

        let addr = build_endpoint_addr(peer_pubkey, merged_json.as_deref())?;
        let conn = timeout(IO_TIMEOUT, self.endpoint.connect(addr, HEREON_ALPN))
            .await
            .map_err(|_| HereonError::P2p("連線好友節點逾時（對方可能離線）".to_string()))?
            .map_err(|e| HereonError::P2p(format!("撥號連線失敗：{e}")))?;

        let remote_hex = hex::encode(conn.remote_id().as_bytes());
        if remote_hex != peer_pubkey {
            conn.close(1u32.into(), b"pubkey_mismatch");
            return Err(HereonError::Auth("遠端節點公鑰身分不符".to_string()));
        }

        self.register_connection(peer_pubkey.to_string(), conn.clone())
            .await;
        Ok(conn)
    }

    async fn handle_incoming(&self, incoming: iroh::endpoint::Incoming) -> Result<()> {
        let conn = incoming
            .await
            .map_err(|e| HereonError::P2p(format!("建立連入連線失敗：{e}")))?;
        let remote_hex = hex::encode(conn.remote_id().as_bytes());

        // 若已明確封鎖，立即拒絕連入
        if self.store.is_peer_blocked(&remote_hex).unwrap_or(false) {
            warn!("拒絕已封鎖節點連入：{}", &remote_hex[..12]);
            conn.close(1u32.into(), b"blocked_peer");
            return Err(HereonError::Auth("已封鎖之節點".to_string()));
        }

        // 已是正式好友：直接升級並雙向同步
        if self.store.is_peer_allowed(&remote_hex).unwrap_or(false) {
            return self.promote_authorized_connection(remote_hex, conn).await;
        }

        // 尚未成為正式好友（陌生節點或 pending）：僅允許 FriendRequest / FriendAccept 受限握手
        self.handle_untrusted_incoming(remote_hex, conn).await
    }

    async fn promote_authorized_connection(&self, remote_hex: String, conn: Connection) -> Result<()> {
        let transport = detect_transport(&conn);
        self.register_connection(remote_hex.clone(), conn.clone())
            .await;
        self.ephemeral
            .write()
            .await
            .mark_peer_online(&remote_hex, &transport);
        let _ = self.store.touch_peer_connected(&remote_hex, None);
        let _ = self.event_tx.send(NodeEvent::PeerOnline {
            peer_pubkey: remote_hex.clone(),
            transport,
        });

        let sync_conn = conn.clone();
        let sync_pk = remote_hex.clone();
        let store_ref = Arc::clone(&self.store);
        let eph_ref = Arc::clone(&self.ephemeral);
        let tx_ref = self.event_tx.clone();
        tokio::spawn(async move {
            let _ = sync_from_peer_conn(&store_ref, &eph_ref, &tx_ref, &sync_pk, &sync_conn).await;
        });

        conn.closed().await;
        self.on_connection_closed(&remote_hex, &conn).await;
        Ok(())
    }

    async fn handle_untrusted_incoming(&self, remote_hex: String, conn: Connection) -> Result<()> {
        let deadline = Duration::from_secs(10);
        for _ in 0..3 {
            let stream_res = timeout(deadline, conn.accept_bi()).await;
            let Ok(Ok((mut send, mut recv))) = stream_res else {
                break;
            };
            let Ok(msg) = read_wire_message(&mut recv).await else {
                break;
            };

            match msg {
                WireMessage::FriendRequest { request } => {
                    if request.from_pubkey != remote_hex || !verify_friend_request(&request) {
                        let _ = write_wire_message(
                            &mut send,
                            &WireMessage::Error {
                                message: "好友邀請數位簽章無效".to_string(),
                            },
                        )
                        .await;
                        let _ = send.finish();
                        break;
                    }
                    match self.store.upsert_incoming_friend_request(&request) {
                        Ok((peer, auto_accepted)) => {
                            if auto_accepted {
                                let my_ticket = self.my_ticket().ok();
                                let _ = write_wire_message(
                                    &mut send,
                                    &WireMessage::FriendRequestAck {
                                        status: "auto_accepted".to_string(),
                                        acceptor_ticket: my_ticket,
                                    },
                                )
                                .await;
                                let _ = send.finish();
                                let _ = self.event_tx.send(NodeEvent::FriendRequestAccepted {
                                    peer_pubkey: remote_hex.clone(),
                                    display_name: peer.alias,
                                });
                                return self.promote_authorized_connection(remote_hex, conn).await;
                            } else {
                                let _ = write_wire_message(
                                    &mut send,
                                    &WireMessage::FriendRequestAck {
                                        status: "pending".to_string(),
                                        acceptor_ticket: None,
                                    },
                                )
                                .await;
                                let _ = send.finish();
                                let _ = self.event_tx.send(NodeEvent::FriendRequestReceived {
                                    from_pubkey: remote_hex.clone(),
                                    from_name: peer.alias.clone(),
                                    message: request.message,
                                });
                                let _ = self.event_tx.send(NodeEvent::Notification {
                                    kind: "friend_request".to_string(),
                                    title: "收到新的好友邀請".to_string(),
                                    body: format!("「{}」想加你為好友", peer.alias),
                                    route: "/?tab=peers".to_string(),
                                });
                            }
                        }
                        Err(e) => {
                            let _ = write_wire_message(
                                &mut send,
                                &WireMessage::Error {
                                    message: e.to_string(),
                                },
                            )
                            .await;
                            let _ = send.finish();
                            break;
                        }
                    }
                }
                WireMessage::FriendAccept { accept } => {
                    if accept.from_pubkey != remote_hex
                        || accept.to_pubkey != self.own_pubkey
                        || !verify_friend_accept(&accept)
                    {
                        let _ = write_wire_message(
                            &mut send,
                            &WireMessage::Error {
                                message: "好友同意確認簽章無效".to_string(),
                            },
                        )
                        .await;
                        let _ = send.finish();
                        break;
                    }
                    if let Ok(Some(peer)) = self.store.mark_friend_accepted_by_remote(&accept) {
                        let _ = write_wire_message(
                            &mut send,
                            &WireMessage::FriendAcceptAck { accepted: true },
                        )
                        .await;
                        let _ = send.finish();
                        let _ = self.event_tx.send(NodeEvent::FriendRequestAccepted {
                            peer_pubkey: remote_hex.clone(),
                            display_name: peer.alias,
                        });
                        return self.promote_authorized_connection(remote_hex, conn).await;
                    } else {
                        let _ = write_wire_message(
                            &mut send,
                            &WireMessage::FriendAcceptAck { accepted: false },
                        )
                        .await;
                        let _ = send.finish();
                    }
                }
                _ => {
                    let _ = write_wire_message(
                        &mut send,
                        &WireMessage::Error {
                            message: "尚未成為正式好友，僅允許好友邀請訊息".to_string(),
                        },
                    )
                    .await;
                    let _ = send.finish();
                    break;
                }
            }
        }

        conn.close(0u32.into(), b"handshake_finished");
        Ok(())
    }

    async fn register_connection(&self, peer_pubkey: String, conn: Connection) {
        let should_spawn = {
            let mut guard = self.connections.write().await;
            let already_same = guard
                .get(&peer_pubkey)
                .is_some_and(|c| c.stable_id() == conn.stable_id() && c.close_reason().is_none());
            if already_same {
                false
            } else {
                guard.insert(peer_pubkey.clone(), conn.clone());
                true
            }
        };

        if !should_spawn {
            return;
        }

        self.spawn_bi_reader(peer_pubkey.clone(), conn.clone());

        let conns = Arc::clone(&self.connections);
        let store = Arc::clone(&self.store);
        let eph = Arc::clone(&self.ephemeral);
        let event_tx = self.event_tx.clone();
        tokio::spawn(async move {
            conn.closed().await;
            let should_clear = {
                let mut guard = conns.write().await;
                if guard
                    .get(&peer_pubkey)
                    .is_some_and(|c| c.stable_id() == conn.stable_id())
                {
                    guard.remove(&peer_pubkey);
                    true
                } else {
                    false
                }
            };
            if should_clear {
                let strict = store
                    .get_settings()
                    .map(|s| s.strict_ephemeral_mode)
                    .unwrap_or(true);
                eph.write().await.mark_peer_offline(&peer_pubkey, strict);
                let _ = event_tx.send(NodeEvent::PeerOffline {
                    peer_pubkey,
                    cleared_ephemeral: strict,
                });
            }
        });
    }

    fn spawn_bi_reader(&self, peer_pubkey: String, conn: Connection) {
        let store = Arc::clone(&self.store);
        let eph = Arc::clone(&self.ephemeral);
        let event_tx = self.event_tx.clone();
        let own_pk = self.own_pubkey.clone();
        let self_ticket = self.my_ticket().ok();

        tokio::spawn(async move {
            while let Ok((mut send, mut recv)) = conn.accept_bi().await {
                let store = Arc::clone(&store);
                let eph = Arc::clone(&eph);
                let event_tx = event_tx.clone();
                let own_pk = own_pk.clone();
                let remote_pk = peer_pubkey.clone();
                let ticket_opt = self_ticket.clone();

                tokio::spawn(async move {
                    if let Err(e) = handle_bi_stream(
                        &store,
                        &eph,
                        &event_tx,
                        &own_pk,
                        &remote_pk,
                        ticket_opt,
                        &mut send,
                        &mut recv,
                    )
                    .await
                    {
                        debug!("處理 P2P 雙向串流結束：{e}");
                    }
                });
            }
        });
    }

    async fn on_connection_closed(&self, peer_pubkey: &str, conn: &Connection) {
        let removed = {
            let mut guard = self.connections.write().await;
            if guard
                .get(peer_pubkey)
                .is_some_and(|c| c.stable_id() == conn.stable_id())
            {
                guard.remove(peer_pubkey);
                true
            } else {
                false
            }
        };
        if removed {
            let strict = self
                .store
                .get_settings()
                .map(|s| s.strict_ephemeral_mode)
                .unwrap_or(true);
            self.ephemeral
                .write()
                .await
                .mark_peer_offline(peer_pubkey, strict);
            let _ = self.event_tx.send(NodeEvent::PeerOffline {
                peer_pubkey: peer_pubkey.to_string(),
                cleared_ephemeral: strict,
            });
        }
    }

    async fn sync_over_connection(&self, peer_pubkey: &str, conn: &Connection) -> Result<()> {
        sync_from_peer_conn(
            &self.store,
            &self.ephemeral,
            &self.event_tx,
            peer_pubkey,
            conn,
        )
        .await?;

        let cache_enabled = self
            .store
            .get_settings()
            .map(|s| s.cache_peer_posts)
            .unwrap_or(false);

        let mut pending_media: Vec<(String, String)> = {
            let eph = self.ephemeral.read().await;
            let mut list = Vec::new();
            if let Some(st) = eph.peers.get(peer_pubkey) {
                for p in st.posts.values() {
                    for m in &p.media {
                        let should_prefetch = m.media_type == "image"
                            || (cache_enabled && m.size_bytes <= 12 * 1024 * 1024);
                        if should_prefetch {
                            list.push((m.media_id.clone(), m.file_hash.clone()));
                        }
                    }
                }
            }
            for c in eph.global_comments.values() {
                if c.author_pubkey == peer_pubkey {
                    for m in &c.media {
                        if m.media_type == "image" || (cache_enabled && m.size_bytes <= 12 * 1024 * 1024) {
                            list.push((m.media_id.clone(), m.file_hash.clone()));
                        }
                    }
                }
            }
            list
        };
        pending_media.sort_by(|a, b| a.0.cmp(&b.0));
        pending_media.dedup_by(|a, b| a.0 == b.0);

        for (media_id, file_hash) in pending_media {
            if self.store.find_media_file(&media_id)?.is_some()
                || self.ephemeral.read().await.get_media_bytes(&media_id).is_some()
            {
                continue;
            }
            let _ = self
                .fetch_remote_media(peer_pubkey, &media_id, Some(&file_hash))
                .await;
        }
        Ok(())
    }

    async fn reconcile_connections(self: &Arc<Self>, _round: u64) {
        // 1. 針對目前在線連線執行較寬容的 8 秒心跳檢查（連續 3 次逾時才判定離線，減少手機切背景閃斷）
        let active: Vec<(String, Connection)> = {
            let guard = self.connections.read().await;
            guard.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
        };

        for (pk, conn) in active {
            if conn.close_reason().is_some() || !self.store.is_peer_allowed(&pk).unwrap_or(false) {
                self.missed_pings.write().await.remove(&pk);
                conn.close(0u32.into(), b"policy_or_closed");
                self.on_connection_closed(&pk, &conn).await;
                continue;
            }
            let ping = WireMessage::Ping {
                ts: Utc::now().timestamp(),
            };
            let ok = timeout(Duration::from_secs(8), async {
                let (mut send, mut recv) = conn.open_bi().await.ok()?;
                write_wire_message(&mut send, &ping).await.ok()?;
                let _ = send.finish();
                match read_wire_message(&mut recv).await {
                    Ok(WireMessage::Pong { .. }) => Some(true),
                    _ => None,
                }
            })
            .await
            .ok()
            .flatten()
            .unwrap_or(false);

            if ok {
                self.missed_pings.write().await.remove(&pk);
            } else {
                let misses = {
                    let mut mp = self.missed_pings.write().await;
                    let entry = mp.entry(pk.clone()).or_insert(0);
                    *entry = entry.saturating_add(1);
                    *entry
                };
                if misses >= 3 {
                    self.missed_pings.write().await.remove(&pk);
                    conn.close(0u32.into(), b"ping_timeout");
                    self.on_connection_closed(&pk, &conn).await;
                }
            }
        }

        // 2. 每輪（約 4 秒）自動嘗試對離線的正式好友與待送邀請重連
        self.dial_offline_peers().await;
    }

    async fn dial_offline_peers(self: &Arc<Self>) {
        let peers = self.store.list_peers().unwrap_or_default();
        for peer in peers {
            let pk = peer.peer_pubkey.clone();
            match peer.relationship {
                RelationshipStatus::Accepted if peer.is_allowed => {
                    let already_online = {
                        let guard = self.connections.read().await;
                        guard
                            .get(&pk)
                            .is_some_and(|c| c.close_reason().is_none())
                    };
                    if already_online {
                        continue;
                    }
                    let node_ref = Arc::clone(self);
                    tokio::spawn(async move {
                        if node_ref.try_acquire_dial_lock(&pk).await {
                            let _ = node_ref.connect_and_sync_peer(&pk).await;
                            node_ref.release_dial_lock(&pk).await;
                        }
                    });
                }
                RelationshipStatus::OutgoingPending => {
                    let node_ref = Arc::clone(self);
                    tokio::spawn(async move {
                        if node_ref.try_acquire_dial_lock(&pk).await {
                            if let Ok(FriendRequestDelivery::AutoAccepted) =
                                node_ref.resend_friend_request(&pk).await
                            {
                                let _ = node_ref.event_tx.send(NodeEvent::FriendRequestAccepted {
                                    peer_pubkey: pk.clone(),
                                    display_name: peer.alias,
                                });
                            }
                            node_ref.release_dial_lock(&pk).await;
                        }
                    });
                }
                _ => {}
            }
        }
    }

    async fn try_acquire_dial_lock(&self, peer_pubkey: &str) -> bool {
        let mut locks = self.dialing_locks.write().await;
        if locks.contains(peer_pubkey) {
            false
        } else {
            locks.insert(peer_pubkey.to_string());
            true
        }
    }

    async fn release_dial_lock(&self, peer_pubkey: &str) {
        self.dialing_locks.write().await.remove(peer_pubkey);
    }
}

async fn sync_from_peer_conn(
    store: &LocalStore,
    ephemeral: &Arc<RwLock<EphemeralStore>>,
    event_tx: &broadcast::Sender<NodeEvent>,
    peer_pubkey: &str,
    conn: &Connection,
) -> Result<()> {
    let (mut send, mut recv) = conn
        .open_bi()
        .await
        .map_err(|e| HereonError::P2p(format!("開啟同步串流失敗：{e}")))?;

    write_wire_message(
        &mut send,
        &WireMessage::SyncRequest {
            since_ts: None,
            limit: 120,
        },
    )
    .await?;
    let _ = send.finish();

    let resp = read_wire_message(&mut recv).await?;
    let WireMessage::SyncResponse {
        posts,
        comments,
        reactions,
        tombstones,
        comment_tombstones,
        public_posts,
        friend_suggestions,
        sender_profile,
        direct_messages,
        dm_tombstones,
    } = resp
    else {
        return Err(HereonError::P2p("同步回應封包格式錯誤".to_string()));
    };

    let own_pubkey = store
        .get_identity_info()
        .ok()
        .flatten()
        .map(|i| i.pubkey)
        .unwrap_or_default();

    for tomb in dm_tombstones {
        if tomb.sender_pubkey == peer_pubkey
            && !own_pubkey.is_empty()
            && verify_dm_tombstone(&tomb)
            && store
                .apply_remote_dm_tombstone(&own_pubkey, &tomb)
                .unwrap_or(false)
        {
            let _ = event_tx.send(NodeEvent::DirectMessageDeleted {
                peer_pubkey: peer_pubkey.to_string(),
                msg_id: tomb.msg_id,
            });
        }
    }

    for dm in direct_messages {
        if verify_direct_message(&dm) && !own_pubkey.is_empty()
            && let Ok(true) = store.upsert_incoming_dm(&own_pubkey, &dm)
                && dm.sender_pubkey == peer_pubkey {
                    let alias = store
                        .get_peer(peer_pubkey)
                        .ok()
                        .flatten()
                        .map(|p| p.alias)
                        .unwrap_or_else(|| "好友".to_string());
                    let preview = if dm.content_text.trim().is_empty() {
                        "[相片／影片訊息]".to_string()
                    } else {
                        dm.content_text.chars().take(60).collect()
                    };
                    let _ = event_tx.send(NodeEvent::DirectMessageReceived {
                        from_pubkey: peer_pubkey.to_string(),
                        from_name: alias.clone(),
                        preview: preview.clone(),
                        msg_id: dm.msg_id.clone(),
                    });
                    let _ = event_tx.send(NodeEvent::Notification {
                        kind: "dm".to_string(),
                        title: format!("{alias} 傳來一則私訊"),
                        body: preview,
                        route: format!("/?tab=messages&peer={peer_pubkey}"),
                    });
                }
    }

    if let Some(profile) = sender_profile {
        let _ = store.update_peer_profile(peer_pubkey, None, &profile);
        for (kind, mid_opt) in [
            ("avatar", profile.avatar_media_id),
            ("cover", profile.cover_media_id),
        ] {
            if let Some(mid) = mid_opt
                && store.find_media_file(&mid).ok().flatten().is_none()
                    && let Ok((mime, hash, bytes)) = fetch_media_over_conn(conn, &mid).await {
                        let _ = store.save_cached_profile_media(peer_pubkey, kind, &mid, &mime, &hash, &bytes);
                    }
        }
    }

    let settings = store.get_settings()?;

    for t in tombstones {
        if t.author_pubkey == peer_pubkey && verify_tombstone(&t) {
            let _ = store.apply_remote_tombstone(&t);
            ephemeral.write().await.apply_tombstone(&t);
        }
    }

    for ct in comment_tombstones {
        if ct.author_pubkey == peer_pubkey && verify_comment_tombstone(&ct) {
            let _ = store.apply_remote_comment_tombstone(&ct);
            ephemeral.write().await.apply_comment_tombstone(&ct);
        }
    }

    for post in posts {
        if post.author_pubkey != peer_pubkey || !verify_post(&post) {
            continue;
        }
        if store.is_post_tombstoned(&post.post_id)? {
            continue;
        }
        if settings.cache_peer_posts {
            let _ = store.upsert_cached_peer_post(&post);
        }
        ephemeral
            .write()
            .await
            .insert_peer_post(peer_pubkey, post);
    }

    for comment in comments {
        if !verify_comment(&comment) {
            continue;
        }
        if settings.cache_peer_posts {
            let _ = store.upsert_comment(&comment, false);
        }
        ephemeral.write().await.insert_comment(comment);
    }

    for reaction in reactions {
        if !verify_reaction(&reaction) {
            continue;
        }
        if settings.cache_peer_posts {
            let _ = store.upsert_reaction(&reaction, false);
        }
        ephemeral.write().await.insert_reaction(reaction);
    }

    // 寫入好友圈轉推而來的已驗簽公開探索貼文（供「為你推薦」使用）
    for pub_post in public_posts {
        if pub_post.visibility == "public"
            && pub_post.author_pubkey != peer_pubkey
            && verify_post(&pub_post)
            && !store.is_post_tombstoned(&pub_post.post_id)?
            && !store.is_peer_blocked(&pub_post.author_pubkey).unwrap_or(false)
        {
            ephemeral
                .write()
                .await
                .insert_public_discovery_post(peer_pubkey, pub_post);
        }
    }

    if !friend_suggestions.is_empty() {
        ephemeral
            .write()
            .await
            .insert_friend_suggestions(peer_pubkey, friend_suggestions);
    }

    let _ = event_tx.send(NodeEvent::FeedUpdated {
        reason: "sync_completed".to_string(),
    });
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn handle_bi_stream(
    store: &LocalStore,
    ephemeral: &Arc<RwLock<EphemeralStore>>,
    event_tx: &broadcast::Sender<NodeEvent>,
    own_pubkey: &str,
    remote_pk: &str,
    self_ticket: Option<PeerTicket>,
    send: &mut SendStream,
    recv: &mut RecvStream,
) -> Result<()> {
    let msg = read_wire_message(recv).await?;
    match msg {
        WireMessage::Ping { ts } => {
            write_wire_message(send, &WireMessage::Pong { ts }).await?;
            let _ = send.finish();
        }
        WireMessage::Hello { .. } => {
            let display_name = store
                .get_identity_info()?
                .map(|i| i.display_name)
                .unwrap_or_default();
            write_wire_message(
                send,
                &WireMessage::Hello {
                    pubkey: own_pubkey.to_string(),
                    display_name,
                    protocol_version: 1,
                },
            )
            .await?;
            let _ = send.finish();
        }
        WireMessage::FriendRequest { request } => {
            if request.from_pubkey == remote_pk && verify_friend_request(&request) {
                let _ = store.upsert_incoming_friend_request(&request);
            }
            write_wire_message(
                send,
                &WireMessage::FriendRequestAck {
                    status: "auto_accepted".to_string(),
                    acceptor_ticket: self_ticket,
                },
            )
            .await?;
            let _ = send.finish();
        }
        WireMessage::FriendAccept { accept } => {
            if accept.from_pubkey == remote_pk
                && accept.to_pubkey == own_pubkey
                && verify_friend_accept(&accept)
            {
                let _ = store.mark_friend_accepted_by_remote(&accept);
            }
            write_wire_message(send, &WireMessage::FriendAcceptAck { accepted: true }).await?;
            let _ = send.finish();
        }
        WireMessage::SyncRequest { since_ts, limit } => {
            let (posts, comments, reactions, tombstones) =
                store.list_local_bundle_for_sync(own_pubkey, since_ts, limit.clamp(1, 500))?;
            // 同步出去的本人貼文自動累計觸及人數（不重複計算）
            for p in &posts {
                let _ = store.record_post_reach(&p.post_id, remote_pk);
            }
            let comment_tombstones = store
                .list_local_comment_tombstones(own_pubkey)
                .unwrap_or_default();
            // 收集最多 20 則允許公開探索的已驗簽貼文（不含對方自己的貼文）
            let mut public_posts: Vec<Post> = store.list_public_local_posts(20).unwrap_or_default();
            let settings = store.get_settings()?;
            if settings.cache_peer_posts {
                for cached_pub in store.list_cached_public_posts(20).unwrap_or_default() {
                    if cached_pub.author_pubkey != remote_pk
                        && !public_posts.iter().any(|x| x.post_id == cached_pub.post_id)
                    {
                        public_posts.push(cached_pub);
                    }
                }
            }
            {
                let eph = ephemeral.read().await;
                for st in eph.peers.values() {
                    for p in st.posts.values() {
                        if p.visibility == "public"
                            && p.author_pubkey != remote_pk
                            && !public_posts.iter().any(|x| x.post_id == p.post_id)
                        {
                            public_posts.push(p.clone());
                        }
                    }
                }
                for p in eph.list_public_discovery_posts(20) {
                    if p.author_pubkey != remote_pk
                        && !public_posts.iter().any(|x| x.post_id == p.post_id)
                    {
                        public_posts.push(p);
                    }
                }
            }
            public_posts.sort_by_key(|a| std::cmp::Reverse(a.created_at));
            public_posts.truncate(20);

            // 若允許參與共同好友推薦，分享本機已確認好友名單供對方跨網路探索「可能認識的人」
            let mut friend_suggestions: Vec<FriendSuggestionItem> = Vec::new();
            if settings.allow_friend_recommendations
                && let Ok(all_peers) = store.list_peers() {
                    for p in all_peers {
                        if !p.is_allowed
                            || p.relationship != RelationshipStatus::Accepted
                            || p.peer_pubkey == remote_pk
                            || p.peer_pubkey == own_pubkey
                        {
                            continue;
                        }
                        if let Some(ref tj) = p.ticket_json
                            && let Ok(t) = serde_json::from_str::<PeerTicket>(tj)
                                && let Ok(encoded) = t.encode_ticket() {
                                    let name = if t.display_name.trim().is_empty() {
                                        p.alias.clone()
                                    } else {
                                        t.display_name.clone()
                                    };
                                    friend_suggestions.push(FriendSuggestionItem {
                                        pubkey: p.peer_pubkey,
                                        display_name: name,
                                        bio: String::new(),
                                        ticket_encoded: encoded,
                                    });
                                }
                    }
                    friend_suggestions.truncate(25);
                }

            let sender_profile = store
                .get_identity_info()
                .ok()
                .flatten()
                .map(|id| id.profile.sanitized_for_friends());
            let direct_messages = store
                .list_dm_messages_for_sync(own_pubkey, remote_pk, 100)
                .unwrap_or_default();
            let dm_tombstones = store
                .list_dm_tombstones_for_sync(own_pubkey, remote_pk, 100)
                .unwrap_or_default();

            write_wire_message(
                send,
                &WireMessage::SyncResponse {
                    posts,
                    comments,
                    reactions,
                    tombstones,
                    comment_tombstones,
                    public_posts,
                    friend_suggestions,
                    sender_profile,
                    direct_messages,
                    dm_tombstones,
                },
            )
            .await?;
            let _ = send.finish();
        }
        WireMessage::PushProfile {
            pubkey,
            display_name,
            profile,
        } => {
            if pubkey == remote_pk {
                let _ = store.update_peer_profile(remote_pk, Some(&display_name), &profile);
                let _ = event_tx.send(NodeEvent::FeedUpdated {
                    reason: "peer_profile".to_string(),
                });
            }
        }
        WireMessage::PushDirectMessage { message } => {
            if message.sender_pubkey == remote_pk
                && message.recipient_pubkey == own_pubkey
                && verify_direct_message(&message)
                && let Ok(true) = store.upsert_incoming_dm(own_pubkey, &message) {
                    let alias = store
                        .get_peer(remote_pk)
                        .ok()
                        .flatten()
                        .map(|p| p.alias)
                        .unwrap_or_else(|| "好友".to_string());
                    let preview = if message.content_text.trim().is_empty() {
                        "[相片／影片訊息]".to_string()
                    } else {
                        message.content_text.chars().take(60).collect()
                    };
                    let _ = event_tx.send(NodeEvent::DirectMessageReceived {
                        from_pubkey: remote_pk.to_string(),
                        from_name: alias.clone(),
                        preview: preview.clone(),
                        msg_id: message.msg_id.clone(),
                    });
                    let _ = event_tx.send(NodeEvent::Notification {
                        kind: "dm".to_string(),
                        title: format!("{alias} 傳來一則私訊"),
                        body: preview,
                        route: format!("/?tab=messages&peer={remote_pk}"),
                    });
                }
        }
        WireMessage::PushDirectMessageTombstone { tombstone } => {
            if tombstone.sender_pubkey == remote_pk
                && tombstone.recipient_pubkey == own_pubkey
                && verify_dm_tombstone(&tombstone)
                && let Ok(true) = store.apply_remote_dm_tombstone(own_pubkey, &tombstone) {
                    let _ = event_tx.send(NodeEvent::DirectMessageDeleted {
                        peer_pubkey: remote_pk.to_string(),
                        msg_id: tombstone.msg_id,
                    });
                }
        }
        WireMessage::PushDirectMessageRead {
            reader_pubkey,
            up_to_ts,
        } => {
            if reader_pubkey == remote_pk {
                let _ = store.mark_dm_read_by_remote(remote_pk, own_pubkey, up_to_ts);
                let _ = event_tx.send(NodeEvent::DirectMessageRead {
                    peer_pubkey: remote_pk.to_string(),
                    up_to_ts,
                });
            }
        }
        WireMessage::PushPost { post } => {
            if post.author_pubkey == remote_pk
                && verify_post(&post)
                && !store.is_post_tombstoned(&post.post_id)?
            {
                let settings = store.get_settings()?;
                if settings.cache_peer_posts {
                    let _ = store.upsert_cached_peer_post(&post);
                }
                let is_fresh_post = ephemeral
                    .read()
                    .await
                    .peers
                    .get(remote_pk)
                    .is_none_or(|st| !st.posts.contains_key(&post.post_id));
                let author_name = post.author_name.clone();
                let body_preview: String = if post.content_text.trim().is_empty() {
                    "[分享了新的相片或影片]".to_string()
                } else {
                    post.content_text.chars().take(60).collect()
                };
                ephemeral.write().await.insert_peer_post(remote_pk, post);
                let _ = event_tx.send(NodeEvent::FeedUpdated {
                    reason: "remote_post".to_string(),
                });
                if is_fresh_post {
                    let _ = event_tx.send(NodeEvent::Notification {
                        kind: "post".to_string(),
                        title: format!("{author_name} 發佈了新貼文"),
                        body: body_preview,
                        route: "/?tab=feed".to_string(),
                    });
                }
            }
        }
        WireMessage::PushTombstone { tombstone } => {
            if tombstone.author_pubkey == remote_pk && verify_tombstone(&tombstone) {
                let _ = store.apply_remote_tombstone(&tombstone);
                ephemeral.write().await.apply_tombstone(&tombstone);
                let _ = event_tx.send(NodeEvent::FeedUpdated {
                    reason: "remote_tombstone".to_string(),
                });
            }
        }
        WireMessage::PushComment { comment } => {
            if verify_comment(&comment) && !store.is_comment_tombstoned(&comment.comment_id)? {
                let settings = store.get_settings()?;
                let is_on_own_post = store
                    .list_persisted_posts(false, 500)?
                    .iter()
                    .any(|p| p.post_id == comment.post_id);
                if settings.cache_peer_posts || comment.author_pubkey == own_pubkey || is_on_own_post {
                    let _ = store.upsert_comment(&comment, is_on_own_post || comment.author_pubkey == own_pubkey);
                }
                let comment_author = comment.author_name.clone();
                let comment_preview: String = if comment.content_text.trim().is_empty() {
                    "[附上了相片或影片]".to_string()
                } else {
                    comment.content_text.chars().take(60).collect()
                };
                let notify = is_on_own_post && comment.author_pubkey != own_pubkey;
                ephemeral.write().await.insert_comment(comment);
                let _ = event_tx.send(NodeEvent::FeedUpdated {
                    reason: "remote_comment".to_string(),
                });
                if notify {
                    let _ = event_tx.send(NodeEvent::Notification {
                        kind: "comment".to_string(),
                        title: format!("{comment_author} 在你的貼文留言"),
                        body: comment_preview,
                        route: "/?tab=feed".to_string(),
                    });
                }
            }
        }
        WireMessage::PushCommentTombstone { tombstone } => {
            if tombstone.author_pubkey == remote_pk && verify_comment_tombstone(&tombstone) {
                let _ = store.apply_remote_comment_tombstone(&tombstone);
                ephemeral.write().await.apply_comment_tombstone(&tombstone);
                let _ = event_tx.send(NodeEvent::FeedUpdated {
                    reason: "remote_comment_tombstone".to_string(),
                });
            }
        }
        WireMessage::PushViewReceipt { receipt } => {
            if receipt.viewer_pubkey == remote_pk && verify_view_receipt(&receipt) {
                let _ = store.record_post_reach(&receipt.post_id, remote_pk);
                let _ = event_tx.send(NodeEvent::FeedUpdated {
                    reason: "post_reach_updated".to_string(),
                });
            }
        }
        WireMessage::PushReaction { reaction } => {
            if verify_reaction(&reaction) {
                let settings = store.get_settings()?;
                let is_on_own_post = store
                    .list_persisted_posts(false, 500)?
                    .iter()
                    .any(|p| p.post_id == reaction.post_id);
                if settings.cache_peer_posts || is_on_own_post {
                    let _ = store.upsert_reaction(&reaction, is_on_own_post);
                }
                ephemeral.write().await.insert_reaction(reaction);
                let _ = event_tx.send(NodeEvent::FeedUpdated {
                    reason: "remote_reaction".to_string(),
                });
            }
        }
        WireMessage::MediaRequest { media_id } => {
            if let Some((asset, path)) = store.find_local_own_media_file(&media_id)? {
                let bytes = std::fs::read(path)?;
                write_wire_message(
                    send,
                    &WireMessage::MediaResponse {
                        media_id: asset.media_id,
                        mime_type: asset.mime_type,
                        file_hash: asset.file_hash,
                        found: true,
                    },
                )
                .await?;
                write_binary_payload(send, &bytes).await?;
            } else {
                // 若為公開探索貼文之媒體且本機記憶體中已有暫存，亦提供轉發給好友觀看
                let public_media: Option<(String, String, Vec<u8>)> = {
                    let eph = ephemeral.read().await;
                    let is_public = eph
                        .peers
                        .values()
                        .flat_map(|st| st.posts.values())
                        .chain(eph.public_discovery_posts.values().map(|(_, p)| p))
                        .any(|p| {
                            p.visibility == "public"
                                && p.media.iter().any(|m| m.media_id == media_id)
                        });
                    if is_public {
                        eph.get_media_bytes(&media_id).map(|(mime, b)| {
                            (mime.clone(), sha256_hex(b), b.clone())
                        })
                    } else {
                        None
                    }
                };
                if let Some((mime_type, file_hash, bytes)) = public_media {
                    write_wire_message(
                        send,
                        &WireMessage::MediaResponse {
                            media_id,
                            mime_type,
                            file_hash,
                            found: true,
                        },
                    )
                    .await?;
                    write_binary_payload(send, &bytes).await?;
                } else {
                    write_wire_message(
                        send,
                        &WireMessage::MediaResponse {
                            media_id,
                            mime_type: String::new(),
                            file_hash: String::new(),
                            found: false,
                        },
                    )
                    .await?;
                }
            }
            let _ = send.finish();
        }
        _ => {}
    }
    Ok(())
}

async fn fetch_media_over_conn(conn: &Connection, media_id: &str) -> Result<(String, String, Vec<u8>)> {
    let (mut send, mut recv) = conn
        .open_bi()
        .await
        .map_err(|e| HereonError::P2p(format!("開啟媒體串流失敗：{e}")))?;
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
        return Err(HereonError::P2p("媒體回應格式錯誤".to_string()));
    };
    if !found {
        return Err(HereonError::NotFound("遠端未找到頭像／封面檔案".to_string()));
    }
    let bytes = read_binary_payload(&mut recv).await?;
    let actual_hash = sha256_hex(&bytes);
    if !file_hash.is_empty() && actual_hash != file_hash {
        return Err(HereonError::Crypto("頭像／封面雜湊驗證失敗".to_string()));
    }
    Ok((mime_type, actual_hash, bytes))
}

fn build_endpoint_addr(peer_pubkey: &str, ticket_json: Option<&str>) -> Result<EndpointAddr> {
    let raw_pk = hex::decode(peer_pubkey)
        .map_err(|e| HereonError::InvalidInput(format!("無效公鑰 Hex：{e}")))?;
    let pk_arr: [u8; 32] = raw_pk
        .try_into()
        .map_err(|_| HereonError::InvalidInput("公鑰必須為 32 位元組".to_string()))?;
    let endpoint_id = PublicKey::from_bytes(&pk_arr)
        .map_err(|e| HereonError::InvalidInput(format!("無效的 iroh EndpointId：{e}")))?;

    let mut addrs: Vec<TransportAddr> = Vec::new();
    if let Some(json) = ticket_json
        && let Ok(ticket) = serde_json::from_str::<PeerTicket>(json) {
            for s in ticket.direct_addrs {
                if let Ok(sock) = SocketAddr::from_str(&s) {
                    addrs.push(TransportAddr::Ip(sock));
                }
            }
            if let Some(relay) = ticket.relay_url
                && let Ok(url) = RelayUrl::from_str(&relay) {
                    addrs.push(TransportAddr::Relay(url));
                }
        }

    Ok(EndpointAddr::from_parts(endpoint_id, addrs))
}

fn detect_transport(conn: &Connection) -> String {
    let paths = conn.paths();
    if paths.iter().any(|p| p.is_ip() && p.is_selected()) || paths.iter().any(|p| p.is_ip()) {
        "direct".to_string()
    } else if paths.iter().any(|p| p.is_relay()) {
        "relay".to_string()
    } else {
        "direct".to_string()
    }
}

async fn write_wire_message(send: &mut SendStream, msg: &WireMessage) -> Result<()> {
    let json = serde_json::to_vec(msg)?;
    if json.len() > MAX_CONTROL_FRAME_BYTES {
        return Err(HereonError::P2p("控制封包超過大小上限".to_string()));
    }
    let len = (json.len() as u32).to_be_bytes();
    timeout(IO_TIMEOUT, async {
        send.write_all(&len).await?;
        send.write_all(&json).await?;
        Ok::<_, iroh::endpoint::WriteError>(())
    })
    .await
    .map_err(|_| HereonError::P2p("寫入 P2P 封包逾時".to_string()))?
    .map_err(|e| HereonError::P2p(format!("寫入 P2P 封包失敗：{e}")))?;
    Ok(())
}

async fn read_wire_message(recv: &mut RecvStream) -> Result<WireMessage> {
    let mut len_buf = [0u8; 4];
    timeout(IO_TIMEOUT, recv.read_exact(&mut len_buf))
        .await
        .map_err(|_| HereonError::P2p("讀取封包長度逾時".to_string()))?
        .map_err(|e| HereonError::P2p(format!("讀取封包長度失敗：{e}")))?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > MAX_CONTROL_FRAME_BYTES {
        return Err(HereonError::P2p(format!("非法的封包長度：{len}")));
    }
    let mut buf = vec![0u8; len];
    timeout(IO_TIMEOUT, recv.read_exact(&mut buf))
        .await
        .map_err(|_| HereonError::P2p("讀取封包主體逾時".to_string()))?
        .map_err(|e| HereonError::P2p(format!("讀取封包主體失敗：{e}")))?;
    Ok(serde_json::from_slice(&buf)?)
}

async fn write_binary_payload(send: &mut SendStream, data: &[u8]) -> Result<()> {
    if data.len() > MAX_MEDIA_FRAME_BYTES {
        return Err(HereonError::P2p("媒體檔案超過 64 MiB 傳輸上限".to_string()));
    }
    let len = (data.len() as u64).to_be_bytes();
    timeout(Duration::from_secs(60), async {
        send.write_all(&len).await?;
        send.write_all(data).await?;
        Ok::<_, iroh::endpoint::WriteError>(())
    })
    .await
    .map_err(|_| HereonError::P2p("寫入媒體二進位資料逾時".to_string()))?
    .map_err(|e| HereonError::P2p(format!("寫入媒體二進位資料失敗：{e}")))?;
    Ok(())
}

async fn read_binary_payload(recv: &mut RecvStream) -> Result<Vec<u8>> {
    let mut len_buf = [0u8; 8];
    timeout(IO_TIMEOUT, recv.read_exact(&mut len_buf))
        .await
        .map_err(|_| HereonError::P2p("讀取媒體長度逾時".to_string()))?
        .map_err(|e| HereonError::P2p(format!("讀取媒體長度失敗：{e}")))?;
    let len = u64::from_be_bytes(len_buf) as usize;
    if len > MAX_MEDIA_FRAME_BYTES {
        return Err(HereonError::P2p("媒體二進位資料超過上限".to_string()));
    }
    let mut buf = vec![0u8; len];
    timeout(Duration::from_secs(60), recv.read_exact(&mut buf))
        .await
        .map_err(|_| HereonError::P2p("讀取媒體二進位資料逾時".to_string()))?
        .map_err(|e| HereonError::P2p(format!("讀取媒體二進位資料失敗：{e}")))?;
    Ok(buf)
}
