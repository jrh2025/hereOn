use super::security::render_qr_svg;
use super::{ApiError, ApiResult, AppState, dto::*, require_unlocked};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use hereon_core::{
    DiscoveredPeer, FriendRequestDelivery, HereonError, NodeEvent, PeerConnectionStatus, PeerTicket,
};
/// 從貼上的整段文字、LINE 邀請連結（`hereon://add?ticket=...`、`https://.../invite.html#ticket=...`）或原始票券中自動擷取邀請碼。
pub fn extract_invite_token_from_text(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(pos) = trimmed.find("hereon1:") {
        let rest = &trimmed[pos..];
        let token: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == ':' || *c == '-' || *c == '_')
            .collect();
        if token.len() > 8 {
            return token;
        }
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(pos) = lower.find("hereon1%3a") {
        let rest = &trimmed[pos..];
        let encoded_token: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '%' || *c == '-' || *c == '_')
            .collect();
        let decoded = encoded_token
            .replace("%3A", ":")
            .replace("%3a", ":")
            .replace("%2D", "-")
            .replace("%2d", "-")
            .replace("%5F", "_")
            .replace("%5f", "_")
            .replace("%3D", "=")
            .replace("%3d", "=")
            .trim_end_matches('=')
            .to_string();
        if decoded.starts_with("hereon1:") && decoded.len() > 8 {
            return decoded;
        }
    }
    trimmed.to_string()
}

pub(super) async fn list_peers(
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<PeerWithStatusDto>>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let peers = store.list_peers()?;
    let eph = state.ephemeral.read().await;
    let out = peers
        .into_iter()
        .map(|peer| {
            let status = eph.peer_status(&peer.peer_pubkey);
            PeerWithStatusDto { peer, status }
        })
        .collect();
    Ok(Json(out))
}

pub(super) async fn discover_nearby(
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<DiscoveredPeer>>> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    Ok(Json(p2p.list_discovered_peers().await))
}

pub(super) async fn list_friend_suggestions(
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<hereon_core::SuggestedFriend>>> {
    let (identity, _, _) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let peers = store.list_peers()?;
    let eph = state.ephemeral.read().await;
    Ok(Json(eph.list_friend_suggestions(&identity.pubkey, &peers)))
}

pub(super) async fn send_friend_request_handler(
    State(state): State<AppState>,
    Json(req): Json<AddPeerRequest>,
) -> ApiResult<Json<FriendRequestResultDto>> {
    let (identity, _, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let cleaned_ticket = extract_invite_token_from_text(&req.ticket);
    let ticket = PeerTicket::decode_ticket(&cleaned_ticket)?;
    if ticket.pubkey == identity.pubkey {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "不能向自己送出好友邀請".to_string(),
        ));
    }

    let circles = req.circles.unwrap_or_else(|| vec!["摯友".to_string()]);
    let msg = req.message.unwrap_or_default();
    let delivery_status = p2p
        .send_friend_request(&ticket, req.alias.as_deref(), &circles, &msg)
        .await?;

    let peer = store
        .get_peer(&ticket.pubkey)?
        .ok_or_else(|| HereonError::NotFound("無法讀取好友紀錄".to_string()))?;
    let status = state.ephemeral.read().await.peer_status(&peer.peer_pubkey);

    let message = match delivery_status {
        FriendRequestDelivery::Delivered => {
            format!("已向「{}」送出好友邀請，等待對方確認", peer.alias)
        }
        FriendRequestDelivery::AutoAccepted => {
            format!("已與「{}」互加成為正式好友，開始同步動態！", peer.alias)
        }
        FriendRequestDelivery::QueuedOffline => {
            format!(
                "「{}」目前離線，邀請已保留，對方上線時將自動補送",
                peer.alias
            )
        }
    };

    Ok(Json(FriendRequestResultDto {
        peer,
        status,
        delivery_status,
        message,
    }))
}

pub(super) async fn accept_friend_request_handler(
    State(state): State<AppState>,
    Path(pubkey): Path<String>,
    Json(req): Json<AcceptFriendRequestDto>,
) -> ApiResult<Json<PeerWithStatusDto>> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let status = p2p
        .accept_friend_request(&pubkey, req.alias.as_deref(), req.circles.as_deref())
        .await?;
    let peer = store
        .get_peer(&pubkey)?
        .ok_or_else(|| HereonError::NotFound("找不到好友紀錄".to_string()))?;
    Ok(Json(PeerWithStatusDto { peer, status }))
}

pub(super) async fn reject_friend_request_handler(
    State(state): State<AppState>,
    Path(pubkey): Path<String>,
) -> ApiResult<StatusCode> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    store.reject_or_cancel_friend_request(&pubkey)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn resend_friend_request_handler(
    State(state): State<AppState>,
    Path(pubkey): Path<String>,
) -> ApiResult<Json<FriendRequestResultDto>> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let delivery_status = p2p.resend_friend_request(&pubkey).await?;
    let peer = store
        .get_peer(&pubkey)?
        .ok_or_else(|| HereonError::NotFound("找不到好友邀請".to_string()))?;
    let status = state.ephemeral.read().await.peer_status(&peer.peer_pubkey);
    let message = match delivery_status {
        FriendRequestDelivery::Delivered => format!("已重新送出好友邀請給「{}」", peer.alias),
        FriendRequestDelivery::AutoAccepted => format!("已與「{}」互加成為正式好友！", peer.alias),
        FriendRequestDelivery::QueuedOffline => {
            format!("「{}」目前離線，上線後系統會自動補送邀請", peer.alias)
        }
    };
    Ok(Json(FriendRequestResultDto {
        peer,
        status,
        delivery_status,
        message,
    }))
}

pub(super) async fn block_peer_handler(
    State(state): State<AppState>,
    Path(pubkey): Path<String>,
) -> ApiResult<Json<PeerWithStatusDto>> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    let _ = p2p.disconnect_peer(&pubkey).await;
    let store = state.current_store().await;
    let peer = store.block_peer(&pubkey, None)?;
    let status = state.ephemeral.read().await.peer_status(&peer.peer_pubkey);
    Ok(Json(PeerWithStatusDto { peer, status }))
}

pub(super) async fn add_peer(
    State(state): State<AppState>,
    Json(req): Json<AddPeerRequest>,
) -> ApiResult<Json<PeerWithStatusDto>> {
    let Json(res) = send_friend_request_handler(State(state), Json(req)).await?;
    Ok(Json(PeerWithStatusDto {
        peer: res.peer,
        status: res.status,
    }))
}

pub(super) async fn update_peer(
    State(state): State<AppState>,
    Path(pubkey): Path<String>,
    Json(req): Json<UpdatePeerRequest>,
) -> ApiResult<Json<PeerWithStatusDto>> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let peer = store.update_peer(
        &pubkey,
        req.alias.as_deref(),
        req.circles.as_deref(),
        req.is_allowed,
    )?;

    if req.is_allowed == Some(false) {
        let _ = p2p.disconnect_peer(&peer.peer_pubkey).await;
    }

    let status = state.ephemeral.read().await.peer_status(&peer.peer_pubkey);
    Ok(Json(PeerWithStatusDto { peer, status }))
}

pub(super) async fn delete_peer(
    State(state): State<AppState>,
    Path(pubkey): Path<String>,
) -> ApiResult<StatusCode> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    let _ = p2p.disconnect_peer(&pubkey).await;
    let store = state.current_store().await;
    store.delete_peer(&pubkey)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn sync_peer(
    State(state): State<AppState>,
    Path(pubkey): Path<String>,
) -> ApiResult<Json<PeerConnectionStatus>> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    let st = p2p.connect_and_sync_peer(&pubkey).await?;
    Ok(Json(st))
}

pub(super) async fn reconnect_peers(
    State(state): State<AppState>,
) -> ApiResult<Json<serde_json::Value>> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    let synced_peers = p2p.sync_all_peers().await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "manual_refresh".to_string(),
    });
    Ok(Json(serde_json::json!({ "synced_peers": synced_peers })))
}

pub(super) async fn disconnect_peer(
    State(state): State<AppState>,
    Path(pubkey): Path<String>,
) -> ApiResult<StatusCode> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    p2p.disconnect_peer(&pubkey).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn get_my_ticket(
    State(state): State<AppState>,
) -> ApiResult<Json<TicketResponse>> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    let ticket = p2p.my_ticket()?;
    let encoded = ticket.encode_ticket()?;
    let qr_svg = render_qr_svg(&encoded);
    Ok(Json(TicketResponse {
        ticket: encoded,
        pubkey: ticket.pubkey,
        display_name: ticket.display_name,
        relay_url: ticket.relay_url,
        direct_addrs: ticket.direct_addrs,
        qr_svg,
    }))
}

#[cfg(test)]
mod tests {
    use super::extract_invite_token_from_text;

    #[test]
    fn extracts_raw_invite_token() {
        let token = "hereon1:abcDEF_123-456";
        assert_eq!(extract_invite_token_from_text(token), token);
    }

    #[test]
    fn extracts_invite_token_from_shared_message_text() {
        let msg = "來加入 HereOn（在場）和我成為好友吧！\n邀請碼：hereon1:xyz_987-654 歡迎加入";
        assert_eq!(extract_invite_token_from_text(msg), "hereon1:xyz_987-654");
    }

    #[test]
    fn extracts_url_encoded_invite_from_deep_link() {
        let url = "hereon://add?ticket=hereon1%3AeyJ2ZXJzaW9uIjoxfQ%3D%3D&name=Alice";
        assert_eq!(
            extract_invite_token_from_text(url),
            "hereon1:eyJ2ZXJzaW9uIjoxfQ"
        );
    }

    #[test]
    fn extracts_url_encoded_invite_from_web_landing_hash() {
        let url = "https://jrh2025.github.io/hereOn/invite.html#ticket=hereon1%3aSampleToken_01-AB&name=Bob";
        assert_eq!(
            extract_invite_token_from_text(url),
            "hereon1:SampleToken_01-AB"
        );
    }
}
