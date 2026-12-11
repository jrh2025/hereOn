use super::security::{build_lan_url, generate_pair_token, render_qr_svg};
use super::{ApiError, ApiResult, AppState, dto::*, require_unlocked};
use axum::Json;
use axum::body::Body;
use axum::extract::{Multipart, Path, State};
use axum::http::{StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream::Stream;
use hereon_core::{
    AppSettings, Circle, EphemeralStore, FilterRule, InteractionSignal, LocalStore, NodeEvent,
    Post, RecommenderProfile, UserInterest, extract_keywords, get_recommender_profile,
};
use std::convert::Infallible;
use std::sync::Arc;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;
pub(super) async fn get_lan_qr(State(state): State<AppState>) -> ApiResult<Json<LanQrResponse>> {
    let _ = require_unlocked(&state).await?;
    let token = state.pair_token.read().await.clone();
    let lan_url = build_lan_url(state.port, &token, state.lan_enabled);
    let qr_svg = lan_url.as_deref().map(render_qr_svg);
    Ok(Json(LanQrResponse {
        lan_url,
        pair_token: token,
        qr_svg,
    }))
}

pub(super) async fn rotate_lan_qr(State(state): State<AppState>) -> ApiResult<Json<LanQrResponse>> {
    let _ = require_unlocked(&state).await?;
    let next_token = generate_pair_token();
    *state.pair_token.write().await = next_token.clone();
    let lan_url = build_lan_url(state.port, &next_token, state.lan_enabled);
    let qr_svg = lan_url.as_deref().map(render_qr_svg);
    Ok(Json(LanQrResponse {
        lan_url,
        pair_token: next_token,
        qr_svg,
    }))
}

pub(super) async fn list_circles(State(state): State<AppState>) -> ApiResult<Json<Vec<Circle>>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    Ok(Json(store.list_circles()?))
}

pub(super) async fn create_circle(
    State(state): State<AppState>,
    Json(req): Json<CreateCircleRequest>,
) -> ApiResult<Json<Circle>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    Ok(Json(store.create_circle(&req.name, req.color.as_deref())?))
}

pub(super) async fn delete_circle(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> ApiResult<StatusCode> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    store.delete_circle(&name)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn list_filters(
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<FilterRule>>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    Ok(Json(store.list_filter_rules()?))
}

pub(super) async fn create_filter(
    State(state): State<AppState>,
    Json(req): Json<CreateFilterRequest>,
) -> ApiResult<Json<FilterRule>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    Ok(Json(store.add_filter_rule(&req.rule_type, &req.pattern)?))
}

pub(super) async fn toggle_filter(
    State(state): State<AppState>,
    Path(rule_id): Path<String>,
) -> ApiResult<Json<FilterRule>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    Ok(Json(store.toggle_filter_rule(&rule_id)?))
}

pub(super) async fn delete_filter(
    State(state): State<AppState>,
    Path(rule_id): Path<String>,
) -> ApiResult<StatusCode> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    store.delete_filter_rule(&rule_id)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn get_settings(State(state): State<AppState>) -> ApiResult<Json<AppSettings>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    Ok(Json(store.get_settings()?))
}

pub(super) async fn update_settings(
    State(state): State<AppState>,
    Json(req): Json<AppSettings>,
) -> ApiResult<Json<AppSettings>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    Ok(Json(store.update_settings(&req)?))
}

pub(super) async fn get_recommend_profile(
    State(state): State<AppState>,
) -> ApiResult<Json<RecommenderProfile>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    Ok(Json(get_recommender_profile(&store)?))
}

pub(super) async fn add_recommend_interest(
    State(state): State<AppState>,
    Json(req): Json<AddInterestRequest>,
) -> ApiResult<Json<UserInterest>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let weight = req.weight.unwrap_or(2.5);
    Ok(Json(store.upsert_user_interest(
        &req.keyword,
        weight,
        "manual",
    )?))
}

pub(super) async fn delete_recommend_interest(
    State(state): State<AppState>,
    Path(keyword): Path<String>,
) -> ApiResult<StatusCode> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    store.delete_user_interest(&keyword)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn post_recommend_signal(
    State(state): State<AppState>,
    Json(mut signal): Json<InteractionSignal>,
) -> ApiResult<StatusCode> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    if signal.keywords.is_empty() && !signal.post_id.is_empty() {
        let mut found_post: Option<Post> = store
            .list_persisted_posts(true, 500)?
            .into_iter()
            .find(|p| p.post_id == signal.post_id);
        if found_post.is_none() {
            let eph = state.ephemeral.read().await;
            found_post = eph
                .peers
                .values()
                .flat_map(|st| st.posts.values())
                .chain(eph.public_discovery_posts.values().map(|(_, p)| p))
                .find(|p| p.post_id == signal.post_id)
                .cloned();
        }
        if let Some(p) = found_post {
            let titles: Vec<String> = p.links.iter().map(|l| l.title.clone()).collect();
            signal.keywords = extract_keywords(&p.content_text, &p.tags, &titles);
            if signal.author_pubkey.is_empty() {
                signal.author_pubkey = p.author_pubkey;
            }
            if signal.media_type == "text" {
                if p.media.iter().any(|m| m.media_type == "video") {
                    signal.media_type = "video".to_string();
                } else if p.media.iter().any(|m| m.media_type == "image") {
                    signal.media_type = "image".to_string();
                }
            }
        }
    }
    store.record_interaction_event(&signal)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn clear_recommend_history(
    State(state): State<AppState>,
) -> ApiResult<StatusCode> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    store.clear_learning_history()?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn clear_peer_cache(
    State(state): State<AppState>,
) -> ApiResult<Json<serde_json::Value>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let removed = store.clear_all_peer_cache()?;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "cache_cleared".to_string(),
    });
    Ok(Json(serde_json::json!({ "removed_posts": removed })))
}

pub(super) async fn export_backup(
    State(state): State<AppState>,
    Json(req): Json<BackupExportRequest>,
) -> ApiResult<Response> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let bytes = store.export_encrypted_backup(&req.password)?;
    Ok(Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(
            header::CONTENT_DISPOSITION,
            "attachment; filename=\"hereon.hereon-backup\"",
        )
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()))
}

pub(super) async fn restore_backup(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> ApiResult<Json<serde_json::Value>> {
    let mut password = String::new();
    let mut file_bytes: Option<Vec<u8>> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, format!("讀取表單失敗：{e}")))?
    {
        match field.name().unwrap_or("") {
            "password" => {
                password = field.text().await.unwrap_or_default();
            }
            "file" => {
                file_bytes = Some(
                    field
                        .bytes()
                        .await
                        .map_err(|e| {
                            ApiError(StatusCode::BAD_REQUEST, format!("讀取備份檔失敗：{e}"))
                        })?
                        .to_vec(),
                );
            }
            _ => {}
        }
    }

    let bytes =
        file_bytes.ok_or_else(|| ApiError(StatusCode::BAD_REQUEST, "缺少備份檔案".to_string()))?;

    // 先關閉現有 P2P 與資料庫連線再還原
    if let Some(prev) = state.runtime.write().await.take() {
        prev.p2p.shutdown().await;
    }
    *state.ephemeral.write().await = EphemeralStore::new();

    {
        let mut store_guard = state.store.write().await;
        let _ = store_guard.release_db_handle();
        // 以唯一暫存目錄釋放舊的 SQLite Connection handle，還原後再清理暫存目錄
        let placeholder_dir =
            std::env::temp_dir().join(format!("hereon-placeholder-{}", generate_pair_token()));
        let placeholder_store = Arc::new(LocalStore::open(&placeholder_dir)?);
        *store_guard = placeholder_store;

        let restore_res = LocalStore::restore_encrypted_backup(&bytes, &password, &state.data_dir);
        let fresh = Arc::new(LocalStore::open(&state.data_dir)?);
        *store_guard = fresh;
        let _ = std::fs::remove_dir_all(&placeholder_dir);
        restore_res?;
    }

    Ok(Json(serde_json::json!({
        "message": "備份已成功驗證並還原！請輸入原身分密碼解鎖節點。"
    })))
}

pub(super) async fn sse_events(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = std::result::Result<Event, Infallible>>> {
    let rx = state.event_tx.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(ev) => serde_json::to_string(&ev)
            .ok()
            .map(|json| Ok(Event::default().data(json))),
        Err(_) => None,
    });

    Sse::new(stream).keep_alive(KeepAlive::default())
}
