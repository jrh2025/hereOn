use super::{ApiError, ApiResult, AppState, dto::*, require_unlocked};
use axum::Json;
use axum::body::{Body, to_bytes};
use axum::extract::{FromRequest, Multipart, Path, Query, State};
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use hereon_core::{
    Comment, FeedQueryOptions, FeedResult, InteractionSignal, LinkItem, MediaAsset, NodeEvent,
    Post, Reaction, SearchOptions, build_chronological_feed, build_recommended_feed,
    extract_keywords, search_filtered_feed,
};
pub(super) async fn get_feed(
    State(state): State<AppState>,
    Query(q): Query<FeedQuery>,
) -> ApiResult<Json<FeedResult>> {
    let (identity, _, _) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let eph = state.ephemeral.read().await;
    let opts = FeedQueryOptions {
        circle: q.circle,
        include_self: q.include_self.unwrap_or(true),
        bypass_rules: q.bypass_rules.unwrap_or(false),
        limit: q.limit.unwrap_or(120).clamp(1, 500),
        author_pubkey: q.author_pubkey,
    };
    let res = if q.mode.as_deref() == Some("recommended") {
        build_recommended_feed(&store, &eph, &identity.pubkey, &opts)?
    } else {
        build_chronological_feed(&store, &eph, &identity.pubkey, &opts)?
    };
    Ok(Json(res))
}

pub(super) async fn search_posts(
    State(state): State<AppState>,
    Query(q): Query<SearchQuery>,
) -> ApiResult<Json<FeedResult>> {
    let (identity, _, _) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let eph = state.ephemeral.read().await;
    let raw_query = q.q.unwrap_or_default();
    let res = search_filtered_feed(
        &store,
        &eph,
        &identity.pubkey,
        &SearchOptions {
            query: raw_query.clone(),
            circle: q.circle,
            author_pubkey: q.author_pubkey,
            media_type: q.media_type,
            days: q.days,
            limit: q.limit.unwrap_or(100).clamp(1, 300),
        },
    )?;
    let keywords = extract_keywords(&raw_query, &[], &[]);
    if !keywords.is_empty() {
        let _ = store.record_interaction_event(&InteractionSignal {
            post_id: String::new(),
            author_pubkey: String::new(),
            event_type: "search".to_string(),
            media_type: "text".to_string(),
            dwell_ms: 0,
            keywords,
        });
    }
    Ok(Json(res))
}

pub(super) async fn create_post(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> ApiResult<Json<Post>> {
    let (identity, sk_bytes, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let signing_key = hereon_core::crypto::signing_key_from_bytes(&sk_bytes);

    let mut content_text = String::new();
    let mut visibility = "friends".to_string();
    let mut links: Vec<LinkItem> = Vec::new();
    let mut media_assets: Vec<MediaAsset> = Vec::new();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, format!("讀取上傳表單失敗：{e}")))?
    {
        let name = field.name().unwrap_or("").to_string();
        match name.as_str() {
            "content_text" => {
                content_text = field.text().await.unwrap_or_default();
            }
            "visibility" => {
                let v = field.text().await.unwrap_or_default();
                if v.trim() == "public" {
                    visibility = "public".to_string();
                }
            }
            "links_json" => {
                let raw = field.text().await.unwrap_or_else(|_| "[]".to_string());
                links = serde_json::from_str(&raw).unwrap_or_default();
            }
            "files" => {
                let file_name = field
                    .file_name()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "upload.bin".to_string());
                let raw_ct = field.content_type().map(|s| s.to_string());
                let mime_type = infer_media_mime(&file_name, raw_ct.as_deref());
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|e| ApiError(StatusCode::BAD_REQUEST, format!("讀取檔案失敗：{e}")))?;
                if !bytes.is_empty() {
                    let asset =
                        store.save_local_media("pending", &file_name, &mime_type, &bytes)?;
                    media_assets.push(asset);
                }
            }
            _ => {}
        }
    }

    if content_text.trim().is_empty() && links.is_empty() && media_assets.is_empty() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "貼文文字、超連結與媒體不可同時為空".to_string(),
        ));
    }

    let post = store.create_local_post_with_visibility(
        &signing_key,
        &identity.display_name,
        None,
        content_text.trim(),
        links,
        media_assets,
        &visibility,
    )?;

    p2p.broadcast_post(&post).await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "local_post".to_string(),
    });

    Ok(Json(post))
}

pub(super) async fn edit_post(
    State(state): State<AppState>,
    Path(post_id): Path<String>,
    Json(req): Json<EditPostRequest>,
) -> ApiResult<Json<Post>> {
    let (_, sk_bytes, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let signing_key = hereon_core::crypto::signing_key_from_bytes(&sk_bytes);

    let post = store.edit_local_post(
        &signing_key,
        &post_id,
        req.content_text.trim(),
        req.visibility.as_deref(),
    )?;
    p2p.broadcast_post(&post).await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "local_post_edit".to_string(),
    });
    Ok(Json(post))
}

pub(super) async fn delete_post(
    State(state): State<AppState>,
    Path(post_id): Path<String>,
) -> ApiResult<StatusCode> {
    let (_, sk_bytes, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let signing_key = hereon_core::crypto::signing_key_from_bytes(&sk_bytes);

    let tombstone = store.delete_local_post_with_tombstone(&signing_key, &post_id)?;
    p2p.broadcast_tombstone(&tombstone).await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "local_delete".to_string(),
    });

    Ok(StatusCode::NO_CONTENT)
}

/// 推斷手機／瀏覽器上傳媒體的真實 MIME 類型（修正 Android `application/octet-stream` 回報）。
pub(super) fn infer_media_mime(file_name: &str, content_type: Option<&str>) -> String {
    if let Some(ct) = content_type {
        let clean = ct.trim().to_ascii_lowercase();
        if !clean.is_empty() && clean != "application/octet-stream" {
            return clean;
        }
    }
    let ext = file_name
        .rsplit('.')
        .next()
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "mp4" | "m4v" => "video/mp4".to_string(),
        "mov" => "video/quicktime".to_string(),
        "webm" => "video/webm".to_string(),
        "3gp" => "video/3gpp".to_string(),
        "mkv" => "video/x-matroska".to_string(),
        "avi" => "video/x-msvideo".to_string(),
        "jpg" | "jpeg" => "image/jpeg".to_string(),
        "png" => "image/png".to_string(),
        "webp" => "image/webp".to_string(),
        "gif" => "image/gif".to_string(),
        "heic" | "heif" => "image/heic".to_string(),
        _ => mime_guess::from_path(file_name)
            .first_or_octet_stream()
            .to_string(),
    }
}

pub(super) async fn record_post_view(
    State(state): State<AppState>,
    Path(post_id): Path<String>,
) -> ApiResult<StatusCode> {
    let (identity, _, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;

    let mut author_pubkey: Option<String> = store
        .list_persisted_posts(true, 500)?
        .into_iter()
        .find(|p| p.post_id == post_id)
        .map(|p| p.author_pubkey);

    if author_pubkey.is_none() {
        let eph = state.ephemeral.read().await;
        author_pubkey = eph
            .peers
            .values()
            .flat_map(|st| st.posts.values())
            .chain(eph.public_discovery_posts.values().map(|(_, p)| p))
            .find(|p| p.post_id == post_id)
            .map(|p| p.author_pubkey.clone());
    }

    if let Some(author_pk) = author_pubkey
        && author_pk != identity.pubkey
    {
        p2p.send_view_receipt(&author_pk, &post_id).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn create_comment(
    State(state): State<AppState>,
    Path(post_id): Path<String>,
    req: Request<Body>,
) -> ApiResult<Json<Comment>> {
    let (identity, sk_bytes, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let signing_key = hereon_core::crypto::signing_key_from_bytes(&sk_bytes);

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
            .map_err(|e| ApiError(StatusCode::BAD_REQUEST, format!("無法解析留言附件：{e}")))?;

        while let Some(field) = multipart
            .next_field()
            .await
            .map_err(|e| ApiError(StatusCode::BAD_REQUEST, format!("讀取留言欄位失敗：{e}")))?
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
                        .unwrap_or_else(|| "comment_media.bin".to_string());
                    let raw_ct = field.content_type().map(|s| s.to_string());
                    let mime_type = infer_media_mime(&file_name, raw_ct.as_deref());
                    let bytes = field.bytes().await.map_err(|e| {
                        ApiError(StatusCode::BAD_REQUEST, format!("讀取留言檔案失敗：{e}"))
                    })?;
                    if !bytes.is_empty() {
                        let asset =
                            store.save_comment_media("pending", &file_name, &mime_type, &bytes)?;
                        media_assets.push(asset);
                    }
                }
                _ => {}
            }
        }
    } else {
        let body = to_bytes(req.into_body(), 4 * 1024 * 1024)
            .await
            .map_err(|e| ApiError(StatusCode::BAD_REQUEST, format!("讀取留言內容失敗：{e}")))?;
        let parsed: CreateCommentRequest = serde_json::from_slice(&body)
            .map_err(|e| ApiError(StatusCode::BAD_REQUEST, format!("留言格式錯誤：{e}")))?;
        content_text = parsed.content_text;
        links = parsed.links.unwrap_or_default();
    }

    if content_text.trim().is_empty() && links.is_empty() && media_assets.is_empty() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "留言文字、超連結與附件不可同時為空".to_string(),
        ));
    }

    let comment = store.create_local_comment_rich(
        &signing_key,
        &identity.display_name,
        &post_id,
        content_text.trim(),
        links,
        media_assets,
    )?;
    state
        .ephemeral
        .write()
        .await
        .insert_comment(comment.clone());
    p2p.broadcast_comment(&comment).await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "local_comment".to_string(),
    });
    Ok(Json(comment))
}

pub(super) async fn edit_comment(
    State(state): State<AppState>,
    Path(comment_id): Path<String>,
    Json(req): Json<EditCommentRequest>,
) -> ApiResult<Json<Comment>> {
    let (_, sk_bytes, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let signing_key = hereon_core::crypto::signing_key_from_bytes(&sk_bytes);

    let comment = store.edit_local_comment(&signing_key, &comment_id, req.content_text.trim())?;
    state
        .ephemeral
        .write()
        .await
        .insert_comment(comment.clone());
    p2p.broadcast_comment(&comment).await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "local_comment_edit".to_string(),
    });
    Ok(Json(comment))
}

pub(super) async fn delete_comment(
    State(state): State<AppState>,
    Path(comment_id): Path<String>,
) -> ApiResult<StatusCode> {
    let (_, sk_bytes, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let signing_key = hereon_core::crypto::signing_key_from_bytes(&sk_bytes);

    let tombstone = store.delete_local_comment_with_tombstone(&signing_key, &comment_id)?;
    state
        .ephemeral
        .write()
        .await
        .apply_comment_tombstone(&tombstone);
    p2p.broadcast_comment_tombstone(&tombstone).await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "local_comment_delete".to_string(),
    });
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn toggle_comment_reaction(
    State(state): State<AppState>,
    Path(comment_id): Path<String>,
    Json(req): Json<ToggleReactionRequest>,
) -> ApiResult<Json<Reaction>> {
    let (_, sk_bytes, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let signing_key = hereon_core::crypto::signing_key_from_bytes(&sk_bytes);

    let target_id = format!("comment:{comment_id}");
    let reaction = store.toggle_local_reaction(&signing_key, &target_id, &req.emoji)?;
    state
        .ephemeral
        .write()
        .await
        .insert_reaction(reaction.clone());
    p2p.broadcast_reaction(&reaction).await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "local_comment_reaction".to_string(),
    });
    Ok(Json(reaction))
}

pub(super) async fn toggle_reaction(
    State(state): State<AppState>,
    Path(post_id): Path<String>,
    Json(req): Json<ToggleReactionRequest>,
) -> ApiResult<Json<Reaction>> {
    let (_, sk_bytes, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let signing_key = hereon_core::crypto::signing_key_from_bytes(&sk_bytes);

    let reaction = store.toggle_local_reaction(&signing_key, &post_id, &req.emoji)?;
    state
        .ephemeral
        .write()
        .await
        .insert_reaction(reaction.clone());
    p2p.broadcast_reaction(&reaction).await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "local_reaction".to_string(),
    });
    Ok(Json(reaction))
}

/// 串流媒體內容並完整支援 HTTP `Range: bytes=start-end`（支援手機與電腦影片拖曳播放）。
pub(super) async fn get_media(
    State(state): State<AppState>,
    Path(media_id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;

    let (mime_type, bytes) = if let Some((asset, path)) = store.find_media_file(&media_id)? {
        (asset.mime_type, tokio::fs::read(path).await?)
    } else if let Some((mime, buf)) = state
        .ephemeral
        .read()
        .await
        .get_media_bytes(&media_id)
        .cloned()
    {
        (mime, buf)
    } else {
        let owner_from_eph = state
            .ephemeral
            .read()
            .await
            .find_owner_peer_for_media(&media_id);
        let owner_pk = match owner_from_eph {
            Some(pk) => pk,
            None => store
                .find_profile_media_owner(&media_id)
                .ok()
                .flatten()
                .or_else(|| store.find_dm_media_owner(&media_id).ok().flatten())
                .ok_or_else(|| {
                    ApiError(
                        StatusCode::NOT_FOUND,
                        "找不到媒體檔案或來源節點已離線".to_string(),
                    )
                })?,
        };
        p2p.fetch_remote_media(&owner_pk, &media_id, None).await?
    };

    Ok(serve_bytes_with_range(&mime_type, &bytes, &headers))
}

pub(super) fn serve_bytes_with_range(
    mime_type: &str,
    bytes: &[u8],
    headers: &HeaderMap,
) -> Response {
    let total = bytes.len();
    if let Some(range_val) = headers.get(header::RANGE).and_then(|v| v.to_str().ok())
        && let Some(spec) = range_val.strip_prefix("bytes=")
    {
        let parts: Vec<&str> = spec.split('-').collect();
        if parts.len() == 2 && total > 0 {
            let start = parts[0].parse::<usize>().unwrap_or(0).min(total - 1);
            let end = if parts[1].is_empty() {
                total - 1
            } else {
                parts[1]
                    .parse::<usize>()
                    .unwrap_or(total - 1)
                    .min(total - 1)
            };
            if start <= end {
                let slice = &bytes[start..=end];
                return Response::builder()
                    .status(StatusCode::PARTIAL_CONTENT)
                    .header(header::CONTENT_TYPE, mime_type)
                    .header(header::ACCEPT_RANGES, "bytes")
                    .header(
                        header::CONTENT_RANGE,
                        format!("bytes {start}-{end}/{total}"),
                    )
                    .header(header::CONTENT_LENGTH, slice.len())
                    .body(Body::from(slice.to_vec()))
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            }
        }
    }

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime_type)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, total)
        .body(Body::from(bytes.to_vec()))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}
