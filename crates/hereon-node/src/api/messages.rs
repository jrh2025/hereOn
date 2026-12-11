use super::feed::infer_media_mime;
use super::{ApiError, ApiResult, AppState, dto::SendDmRequest, require_unlocked};
use axum::Json;
use axum::body::{Body, to_bytes};
use axum::extract::{FromRequest, Multipart, Path, State};
use axum::http::{Request, StatusCode, header};
use hereon_core::{
    ConversationSummary, DirectMessage, LinkItem, MediaAsset, NodeEvent, RelationshipStatus,
};
use std::sync::Arc;
pub(super) async fn list_conversations(
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<ConversationSummary>>> {
    let (identity, _, _) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let peers = store.list_peers()?;
    let mut stats = store.list_dm_conversation_stats(&identity.pubkey)?;
    let eph = state.ephemeral.read().await;

    let mut out: Vec<ConversationSummary> = peers
        .into_iter()
        .filter(|p| p.is_allowed && p.relationship == RelationshipStatus::Accepted)
        .map(|p| {
            let status = eph.peer_status(&p.peer_pubkey);
            let (last_message, unread_count) = stats.remove(&p.peer_pubkey).unwrap_or((None, 0));
            let avatar_media_id = p.profile.and_then(|prof| prof.avatar_media_id);
            ConversationSummary {
                peer_pubkey: p.peer_pubkey,
                peer_alias: p.alias,
                online: status.online,
                avatar_media_id,
                last_message,
                unread_count,
            }
        })
        .collect();

    out.sort_by(|a, b| {
        let ta = a.last_message.as_ref().map(|m| m.created_at).unwrap_or(0);
        let tb = b.last_message.as_ref().map(|m| m.created_at).unwrap_or(0);
        tb.cmp(&ta)
            .then_with(|| b.online.cmp(&a.online))
            .then_with(|| a.peer_alias.cmp(&b.peer_alias))
    });
    Ok(Json(out))
}

pub(super) async fn get_dm_messages(
    State(state): State<AppState>,
    Path(peer_pubkey): Path<String>,
) -> ApiResult<Json<Vec<DirectMessage>>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let msgs = store.list_dm_messages(&peer_pubkey, 200)?;
    Ok(Json(msgs))
}

pub(super) async fn send_dm_message(
    State(state): State<AppState>,
    Path(peer_pubkey): Path<String>,
    req: Request<Body>,
) -> ApiResult<Json<DirectMessage>> {
    let (_, sk_bytes, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let signing_key = hereon_core::crypto::signing_key_from_bytes(&sk_bytes);

    let clean_peer = peer_pubkey.trim().to_ascii_lowercase();
    let peer = store
        .get_peer(&clean_peer)?
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "找不到這位好友".to_string()))?;
    if !peer.is_allowed || peer.relationship != RelationshipStatus::Accepted {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "成為正式好友後即可互相傳送私訊".to_string(),
        ));
    }

    let content_type = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    let mut content_text = String::new();
    let mut links: Vec<LinkItem> = Vec::new();
    let mut media_assets: Vec<MediaAsset> = Vec::new();

    if content_type.starts_with("multipart/form-data") {
        let mut multipart = Multipart::from_request(req, &state)
            .await
            .map_err(|e| ApiError(StatusCode::BAD_REQUEST, format!("無法解析私訊附件：{e}")))?;

        while let Some(field) = multipart
            .next_field()
            .await
            .map_err(|e| ApiError(StatusCode::BAD_REQUEST, format!("讀取私訊欄位失敗：{e}")))?
        {
            match field.name().unwrap_or("") {
                "content_text" => {
                    content_text = field.text().await.unwrap_or_default();
                }
                "links_json" => {
                    let raw = field.text().await.unwrap_or_else(|_| "[]".to_string());
                    links = serde_json::from_str(&raw).unwrap_or_default();
                }
                "files" => {
                    let file_name = field
                        .file_name()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| "dm_media.bin".to_string());
                    let raw_ct = field.content_type().map(|s| s.to_string());
                    let mime_type = infer_media_mime(&file_name, raw_ct.as_deref());
                    let bytes = field.bytes().await.map_err(|e| {
                        ApiError(StatusCode::BAD_REQUEST, format!("讀取私訊檔案失敗：{e}"))
                    })?;
                    if !bytes.is_empty() {
                        let asset =
                            store.save_dm_media("pending", &file_name, &mime_type, &bytes)?;
                        media_assets.push(asset);
                    }
                }
                _ => {}
            }
        }
    } else {
        let body = to_bytes(req.into_body(), 4 * 1024 * 1024)
            .await
            .map_err(|e| ApiError(StatusCode::BAD_REQUEST, format!("讀取私訊內容失敗：{e}")))?;
        let parsed: SendDmRequest = serde_json::from_slice(&body)
            .map_err(|e| ApiError(StatusCode::BAD_REQUEST, format!("私訊格式錯誤：{e}")))?;
        content_text = parsed.content_text;
        links = parsed.links.unwrap_or_default();
    }

    if content_text.trim().is_empty() && links.is_empty() && media_assets.is_empty() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "請輸入訊息內容或選取相片／影片".to_string(),
        ));
    }

    let dm = store.create_local_dm(
        &signing_key,
        &clean_peer,
        content_text.trim(),
        links,
        media_assets,
    )?;

    let p2p_clone = Arc::clone(&p2p);
    let dm_clone = dm.clone();
    let peer_clone = clean_peer.clone();
    tokio::spawn(async move {
        let _ = p2p_clone.send_direct_message(&peer_clone, &dm_clone).await;
    });

    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "local_dm_sent".to_string(),
    });
    Ok(Json(dm))
}

pub(super) async fn mark_dm_read(
    State(state): State<AppState>,
    Path(peer_pubkey): Path<String>,
) -> ApiResult<StatusCode> {
    let (identity, _, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let max_ts = store.mark_dm_conversation_read(&peer_pubkey, &identity.pubkey)?;
    if max_ts > 0 {
        p2p.send_dm_read_receipt(&peer_pubkey, max_ts).await;
        let _ = state.event_tx.send(NodeEvent::FeedUpdated {
            reason: "local_dm_read".to_string(),
        });
    }
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn delete_dm_message(
    State(state): State<AppState>,
    Path(msg_id): Path<String>,
) -> ApiResult<StatusCode> {
    let (_, sk_bytes, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let signing_key = hereon_core::crypto::signing_key_from_bytes(&sk_bytes);

    let (peer_pubkey, tombstone_opt) = store.delete_dm_message(&signing_key, &msg_id)?;
    if let Some(tombstone) = tombstone_opt {
        let p2p_clone = Arc::clone(&p2p);
        let peer_clone = peer_pubkey.clone();
        tokio::spawn(async move {
            let _ = p2p_clone.send_dm_tombstone(&peer_clone, &tombstone).await;
        });
    }
    let _ = state.event_tx.send(NodeEvent::DirectMessageDeleted {
        peer_pubkey,
        msg_id,
    });
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn clear_dm_conversation(
    State(state): State<AppState>,
    Path(peer_pubkey): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let deleted = store.clear_dm_conversation(&peer_pubkey)?;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "local_dm_cleared".to_string(),
    });
    Ok(Json(serde_json::json!({ "deleted": deleted })))
}
