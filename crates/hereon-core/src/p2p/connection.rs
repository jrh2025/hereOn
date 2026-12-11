use super::P2pNode;
use super::sync::{handle_bi_stream, sync_from_peer_conn};
use super::wire::{
    HANDSHAKE_TIMEOUT, HEREON_ALPN, IO_TIMEOUT, NodeEvent, WireMessage, build_endpoint_addr,
    detect_transport, read_wire_message, write_wire_message,
};
use crate::crypto::{
    sign_friend_accept, sign_friend_request, signing_key_from_bytes, verify_friend_accept,
    verify_friend_request,
};
use crate::error::{HereonError, Result};
use crate::models::{
    FriendRequestDelivery, PeerTicket, RelationshipStatus, SignedFriendAccept, SignedFriendRequest,
};
use chrono::Utc;
use iroh::endpoint::Connection;
use std::sync::Arc;
use tokio::time::{Duration, timeout};
use tracing::{debug, warn};

impl P2pNode {
    pub(super) async fn latest_discovered_ticket(&self, peer_pubkey: &str) -> Option<PeerTicket> {
        let guard = self.discovery.read().await;
        if let Some(disc) = guard.as_ref() {
            disc.get_latest_ticket(peer_pubkey).await
        } else {
            None
        }
    }

    pub(super) async fn merge_discovered_ticket(
        &self,
        peer_pubkey: &str,
        base: &PeerTicket,
    ) -> PeerTicket {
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

    pub(super) async fn deliver_friend_request(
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

    pub(super) async fn deliver_friend_accept(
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

    pub(super) async fn find_ephemeral_media_asset(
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

    pub(super) async fn broadcast_message(&self, msg: WireMessage) {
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

    pub(super) async fn get_or_connect(
        &self,
        peer_pubkey: &str,
        ticket_json: Option<&str>,
    ) -> Result<Connection> {
        if let Some(existing) = self.connections.read().await.get(peer_pubkey).cloned()
            && existing.close_reason().is_none()
        {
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

    pub(super) async fn handle_incoming(&self, incoming: iroh::endpoint::Incoming) -> Result<()> {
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

    pub(super) async fn promote_authorized_connection(
        &self,
        remote_hex: String,
        conn: Connection,
    ) -> Result<()> {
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

    pub(super) async fn handle_untrusted_incoming(
        &self,
        remote_hex: String,
        conn: Connection,
    ) -> Result<()> {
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

    pub(super) async fn register_connection(&self, peer_pubkey: String, conn: Connection) {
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

    pub(super) fn spawn_bi_reader(&self, peer_pubkey: String, conn: Connection) {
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
                        &store, &eph, &event_tx, &own_pk, &remote_pk, ticket_opt, &mut send,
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

    pub(super) async fn on_connection_closed(&self, peer_pubkey: &str, conn: &Connection) {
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

    pub(super) async fn sync_over_connection(
        &self,
        peer_pubkey: &str,
        conn: &Connection,
    ) -> Result<()> {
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
                        if m.media_type == "image"
                            || (cache_enabled && m.size_bytes <= 12 * 1024 * 1024)
                        {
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
                || self
                    .ephemeral
                    .read()
                    .await
                    .get_media_bytes(&media_id)
                    .is_some()
            {
                continue;
            }
            let _ = self
                .fetch_remote_media(peer_pubkey, &media_id, Some(&file_hash))
                .await;
        }
        Ok(())
    }

    pub(super) async fn reconcile_connections(self: &Arc<Self>, _round: u64) {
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

    pub(super) async fn dial_offline_peers(self: &Arc<Self>) {
        let peers = self.store.list_peers().unwrap_or_default();
        for peer in peers {
            let pk = peer.peer_pubkey.clone();
            match peer.relationship {
                RelationshipStatus::Accepted if peer.is_allowed => {
                    let already_online = {
                        let guard = self.connections.read().await;
                        guard.get(&pk).is_some_and(|c| c.close_reason().is_none())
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

    pub(super) async fn try_acquire_dial_lock(&self, peer_pubkey: &str) -> bool {
        let mut locks = self.dialing_locks.write().await;
        if locks.contains(peer_pubkey) {
            false
        } else {
            locks.insert(peer_pubkey.to_string());
            true
        }
    }

    pub(super) async fn release_dial_lock(&self, peer_pubkey: &str) {
        self.dialing_locks.write().await.remove(peer_pubkey);
    }
}
