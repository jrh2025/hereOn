use super::feed::infer_media_mime;
use super::security::{build_lan_url, generate_pair_token};
use super::{ApiError, ApiResult, AppState, UnlockedRuntime, dto::*, require_unlocked};
use axum::Json;
use axum::extract::{Multipart, State};
use axum::http::StatusCode;
use hereon_core::{
    EphemeralStore, HereonError, IdentityInfo, LocalStore, MediaAsset, NodeEvent, P2pNode,
    RecoveryStatus, RelationshipStatus,
};
use std::sync::Arc;
use zeroize::Zeroizing;
pub(super) async fn build_status_response(
    state: &AppState,
    recovery_key: Option<String>,
) -> ApiResult<NodeStatusResponse> {
    let store = state.current_store().await;
    let has_identity = store.has_identity()?;
    let settings = store.get_settings()?;
    let recovery = store.get_recovery_status()?;
    let rt_guard = state.runtime.read().await;
    let (unlocked, identity, direct_only) = match rt_guard.as_ref() {
        Some(rt) => (true, Some(rt.identity.clone()), rt.p2p.is_direct_only()),
        None => (false, store.get_identity_info()?, settings.direct_only_p2p),
    };
    let token = state.pair_token.read().await.clone();
    let lan_url = build_lan_url(state.port, &token, state.lan_enabled);

    Ok(NodeStatusResponse {
        has_identity,
        unlocked,
        identity,
        settings,
        lan_url,
        direct_only,
        recovery,
        recovery_key,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
    })
}

pub(super) async fn start_runtime_for_identity(
    state: &AppState,
    store: Arc<LocalStore>,
    identity: IdentityInfo,
    signing_key_bytes: Zeroizing<[u8; 32]>,
    connect_peers: bool,
) -> ApiResult<()> {
    let settings = store.get_settings()?;
    let direct_only = state.force_direct_only || settings.direct_only_p2p;
    let signing_key = hereon_core::crypto::signing_key_from_bytes(&signing_key_bytes);

    if let Some(prev) = state.runtime.write().await.take() {
        prev.p2p.shutdown().await;
    }

    let p2p = P2pNode::start(
        Arc::clone(&store),
        Arc::clone(&state.ephemeral),
        &signing_key,
        direct_only,
        state.event_tx.clone(),
    )
    .await?;

    if connect_peers {
        let bg_p2p = Arc::clone(&p2p);
        let bg_store = Arc::clone(&store);
        tokio::spawn(async move {
            if let Ok(peers) = bg_store.list_peers() {
                for p in peers
                    .into_iter()
                    .filter(|p| p.is_allowed && p.relationship == RelationshipStatus::Accepted)
                {
                    let _ = bg_p2p.connect_and_sync_peer(&p.peer_pubkey).await;
                }
            }
        });
    }

    *state.runtime.write().await = Some(UnlockedRuntime {
        signing_key_bytes,
        identity,
        p2p,
    });
    Ok(())
}

pub(super) async fn get_status(
    State(state): State<AppState>,
) -> ApiResult<Json<NodeStatusResponse>> {
    Ok(Json(build_status_response(&state, None).await?))
}

pub(super) async fn init_identity(
    State(state): State<AppState>,
    Json(req): Json<InitIdentityRequest>,
) -> ApiResult<Json<NodeStatusResponse>> {
    let store = state.current_store().await;
    let (identity, signing_key, recovery_key) = store.init_identity_with_recovery(
        &req.display_name,
        &req.password,
        req.password_hint.as_deref(),
        req.security_question.as_deref(),
        req.security_answer.as_deref(),
    )?;
    start_runtime_for_identity(
        &state,
        store,
        identity,
        Zeroizing::new(signing_key.to_bytes()),
        false,
    )
    .await?;
    Ok(Json(
        build_status_response(&state, Some(recovery_key)).await?,
    ))
}

pub(super) async fn unlock_identity(
    State(state): State<AppState>,
    Json(req): Json<UnlockIdentityRequest>,
) -> ApiResult<Json<NodeStatusResponse>> {
    let store = state.current_store().await;
    let (identity, signing_key) = store.unlock_identity(&req.password)?;
    start_runtime_for_identity(
        &state,
        store,
        identity,
        Zeroizing::new(signing_key.to_bytes()),
        true,
    )
    .await?;
    Ok(Json(build_status_response(&state, None).await?))
}

pub(super) async fn lock_identity(State(state): State<AppState>) -> ApiResult<StatusCode> {
    if let Some(prev) = state.runtime.write().await.take() {
        prev.p2p.shutdown().await;
    }
    *state.ephemeral.write().await = EphemeralStore::new();
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn verify_password(
    State(state): State<AppState>,
    Json(req): Json<VerifyPasswordRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let valid = store.verify_identity_password(&req.password)?;
    Ok(Json(serde_json::json!({ "valid": valid })))
}

pub(super) async fn change_password(
    State(state): State<AppState>,
    Json(req): Json<ChangePasswordRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    store.change_identity_password(&req.old_password, &req.new_password)?;
    Ok(Json(
        serde_json::json!({ "ok": true, "message": "登入密碼已成功更新" }),
    ))
}

pub(super) async fn get_recovery_status(
    State(state): State<AppState>,
) -> ApiResult<Json<RecoveryStatus>> {
    let store = state.current_store().await;
    Ok(Json(store.get_recovery_status()?))
}

pub(super) async fn regenerate_recovery_key(
    State(state): State<AppState>,
    Json(req): Json<RegenerateRecoveryKeyRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let (recovery_key, recovery) = store.regenerate_recovery_key(&req.current_password)?;
    Ok(Json(serde_json::json!({
        "recovery_key": recovery_key,
        "recovery": recovery
    })))
}

pub(super) async fn update_recovery_options(
    State(state): State<AppState>,
    Json(req): Json<UpdateRecoveryOptionsRequest>,
) -> ApiResult<Json<RecoveryStatus>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let status = store.update_recovery_options(
        &req.current_password,
        req.password_hint.as_deref(),
        req.security_question.as_deref(),
        req.security_answer.as_deref(),
        req.clear_security_question,
    )?;
    Ok(Json(status))
}

pub(super) async fn recover_identity_password(
    State(state): State<AppState>,
    Json(req): Json<RecoverPasswordRequest>,
) -> ApiResult<Json<NodeStatusResponse>> {
    // 檢查防暴力嘗試節流冷卻期
    {
        let mut throttle = state.recovery_throttle.write().await;
        if let Some(until) = throttle.1 {
            let now = std::time::Instant::now();
            if now < until {
                let remain = until.duration_since(now).as_secs().max(1);
                return Err(ApiError(
                    StatusCode::TOO_MANY_REQUESTS,
                    format!("嘗試次數過多，請稍候 {remain} 秒後再試"),
                ));
            }
            *throttle = (0, None);
        }
    }

    let store = state.current_store().await;
    let res = match req.method.trim() {
        "recovery_key" => store.reset_password_with_recovery_key(&req.secret, &req.new_password),
        "security_answer" => {
            store.reset_password_with_security_answer(&req.secret, &req.new_password)
        }
        _ => Err(HereonError::InvalidInput(
            "不支援的密碼救援方式".to_string(),
        )),
    };

    let (identity, signing_key) = match res {
        Ok(pair) => {
            *state.recovery_throttle.write().await = (0, None);
            pair
        }
        Err(err) => {
            if matches!(err, HereonError::Auth(_)) {
                let mut throttle = state.recovery_throttle.write().await;
                throttle.0 += 1;
                if throttle.0 >= 5 {
                    throttle.0 = 0;
                    throttle.1 =
                        Some(std::time::Instant::now() + std::time::Duration::from_secs(30));
                }
            }
            return Err(err.into());
        }
    };

    start_runtime_for_identity(
        &state,
        store,
        identity,
        Zeroizing::new(signing_key.to_bytes()),
        true,
    )
    .await?;
    Ok(Json(build_status_response(&state, None).await?))
}

pub(super) async fn reset_local_identity(
    State(state): State<AppState>,
    Json(req): Json<ResetIdentityRequest>,
) -> ApiResult<Json<NodeStatusResponse>> {
    if req.confirm.trim() != "RESET" {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "請輸入「RESET」以確認清除本機資料並重新開始".to_string(),
        ));
    }

    if let Some(prev) = state.runtime.write().await.take() {
        prev.p2p.shutdown().await;
    }
    *state.ephemeral.write().await = EphemeralStore::new();
    *state.recovery_throttle.write().await = (0, None);

    {
        let mut store_guard = state.store.write().await;
        let _ = store_guard.release_db_handle();
        let placeholder_dir =
            std::env::temp_dir().join(format!("hereon-reset-{}", generate_pair_token()));
        let placeholder_store = Arc::new(LocalStore::open(&placeholder_dir)?);
        *store_guard = placeholder_store;

        let reset_res = LocalStore::reset_local_storage(&state.data_dir);
        let fresh = Arc::new(LocalStore::open(&state.data_dir)?);
        *store_guard = fresh;
        let _ = std::fs::remove_dir_all(&placeholder_dir);
        reset_res?;
    }

    Ok(Json(build_status_response(&state, None).await?))
}

pub(super) async fn upload_profile_image_kind(
    state: &AppState,
    kind: &str,
    mut multipart: Multipart,
) -> ApiResult<Json<IdentityInfo>> {
    let (identity, _, p2p) = require_unlocked(state).await?;
    let store = state.current_store().await;

    let mut saved_asset: Option<MediaAsset> = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, format!("讀取圖片欄位失敗：{e}")))?
    {
        if field.name().unwrap_or("") == "file" {
            let file_name = field
                .file_name()
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("{kind}.jpg"));
            let raw_ct = field.content_type().map(|s| s.to_string());
            let mime_type = infer_media_mime(&file_name, raw_ct.as_deref());
            let bytes = field
                .bytes()
                .await
                .map_err(|e| ApiError(StatusCode::BAD_REQUEST, format!("讀取圖片失敗：{e}")))?;
            if !bytes.is_empty() {
                let asset = store.save_local_profile_media(
                    &identity.pubkey,
                    kind,
                    &file_name,
                    &mime_type,
                    &bytes,
                )?;
                saved_asset = Some(asset);
                break;
            }
        }
    }

    let asset = saved_asset
        .ok_or_else(|| ApiError(StatusCode::BAD_REQUEST, "請選擇有效的圖片檔案".to_string()))?;
    let updated = store.set_identity_profile_media(kind, Some(asset.media_id))?;
    if let Some(rt) = state.runtime.write().await.as_mut() {
        rt.identity = updated.clone();
    }
    p2p.broadcast_profile(&updated.display_name, &updated.profile)
        .await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: format!("local_profile_{kind}"),
    });
    Ok(Json(updated))
}

pub(super) async fn upload_avatar(
    State(state): State<AppState>,
    multipart: Multipart,
) -> ApiResult<Json<IdentityInfo>> {
    upload_profile_image_kind(&state, "avatar", multipart).await
}

pub(super) async fn delete_avatar(State(state): State<AppState>) -> ApiResult<Json<IdentityInfo>> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let updated = store.set_identity_profile_media("avatar", None)?;
    if let Some(rt) = state.runtime.write().await.as_mut() {
        rt.identity = updated.clone();
    }
    p2p.broadcast_profile(&updated.display_name, &updated.profile)
        .await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "local_profile_avatar_clear".to_string(),
    });
    Ok(Json(updated))
}

pub(super) async fn upload_cover(
    State(state): State<AppState>,
    multipart: Multipart,
) -> ApiResult<Json<IdentityInfo>> {
    upload_profile_image_kind(&state, "cover", multipart).await
}

pub(super) async fn delete_cover(State(state): State<AppState>) -> ApiResult<Json<IdentityInfo>> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let updated = store.set_identity_profile_media("cover", None)?;
    if let Some(rt) = state.runtime.write().await.as_mut() {
        rt.identity = updated.clone();
    }
    p2p.broadcast_profile(&updated.display_name, &updated.profile)
        .await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "local_profile_cover_clear".to_string(),
    });
    Ok(Json(updated))
}

pub(super) async fn update_profile(
    State(state): State<AppState>,
    Json(req): Json<UpdateProfileRequest>,
) -> ApiResult<Json<IdentityInfo>> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let updated = if let Some(profile) = req.profile {
        store.update_profile_details(&req.display_name, &profile)?
    } else {
        store.update_profile(&req.display_name, req.bio.as_deref().unwrap_or(""))?
    };
    if let Some(rt) = state.runtime.write().await.as_mut() {
        rt.identity = updated.clone();
    }
    p2p.broadcast_profile(&updated.display_name, &updated.profile)
        .await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "local_profile".to_string(),
    });
    Ok(Json(updated))
}
