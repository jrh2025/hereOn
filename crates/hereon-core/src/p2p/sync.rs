use super::wire::{
    NodeEvent, WireMessage, read_binary_payload, read_wire_message, write_binary_payload,
    write_wire_message,
};
use crate::crypto::{
    sha256_hex, verify_comment, verify_comment_tombstone, verify_direct_message,
    verify_dm_tombstone, verify_friend_accept, verify_friend_request, verify_post, verify_reaction,
    verify_tombstone, verify_view_receipt,
};
use crate::db::LocalStore;
use crate::error::{HereonError, Result};
use crate::feed::EphemeralStore;
use crate::models::{FriendSuggestionItem, PeerTicket, Post, RelationshipStatus};
use iroh::endpoint::{Connection, RecvStream, SendStream};
use std::sync::Arc;
use tokio::sync::{RwLock, broadcast};
pub(super) async fn sync_from_peer_conn(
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
        if verify_direct_message(&dm)
            && !own_pubkey.is_empty()
            && let Ok(true) = store.upsert_incoming_dm(&own_pubkey, &dm)
            && dm.sender_pubkey == peer_pubkey
        {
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
                && let Ok((mime, hash, bytes)) = fetch_media_over_conn(conn, &mid).await
            {
                let _ =
                    store.save_cached_profile_media(peer_pubkey, kind, &mid, &mime, &hash, &bytes);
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
        ephemeral.write().await.insert_peer_post(peer_pubkey, post);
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
            && !store
                .is_peer_blocked(&pub_post.author_pubkey)
                .unwrap_or(false)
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
pub(super) async fn handle_bi_stream(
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
                && let Ok(all_peers) = store.list_peers()
            {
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
                        && let Ok(encoded) = t.encode_ticket()
                    {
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
                && let Ok(true) = store.upsert_incoming_dm(own_pubkey, &message)
            {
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
                && let Ok(true) = store.apply_remote_dm_tombstone(own_pubkey, &tombstone)
            {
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
                if settings.cache_peer_posts
                    || comment.author_pubkey == own_pubkey
                    || is_on_own_post
                {
                    let _ = store.upsert_comment(
                        &comment,
                        is_on_own_post || comment.author_pubkey == own_pubkey,
                    );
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
                        eph.get_media_bytes(&media_id)
                            .map(|(mime, b)| (mime.clone(), sha256_hex(b), b.clone()))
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

pub(super) async fn fetch_media_over_conn(
    conn: &Connection,
    media_id: &str,
) -> Result<(String, String, Vec<u8>)> {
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
        return Err(HereonError::NotFound(
            "遠端未找到頭像／封面檔案".to_string(),
        ));
    }
    let bytes = read_binary_payload(&mut recv).await?;
    let actual_hash = sha256_hex(&bytes);
    if !file_hash.is_empty() && actual_hash != file_hash {
        return Err(HereonError::Crypto("頭像／封面雜湊驗證失敗".to_string()));
    }
    Ok((mime_type, actual_hash, bytes))
}
