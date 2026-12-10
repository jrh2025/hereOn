//! Hereon 節點 HTTP/SSE API 與區網手機配對安全中介層。

use crate::assets::serve_static;
use axum::body::{Body, to_bytes};
use axum::extract::{ConnectInfo, DefaultBodyLimit, FromRequest, Multipart, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, Method, Request, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use futures_util::stream::Stream;
use hereon_core::crypto::constant_time_eq;
use hereon_core::{
    AppSettings, Circle, Comment, ConversationSummary, DirectMessage, DiscoveredPeer,
    EphemeralStore, FeedQueryOptions, FeedResult, FilterRule, FriendRequestDelivery, HereonError,
    IdentityInfo, InteractionSignal, LinkItem, LocalStore, MediaAsset, NodeEvent, P2pNode,
    PeerConnectionStatus, PeerTicket, Post, ProfileDetails, Reaction, RecommenderProfile,
    RecoveryStatus, RelationshipStatus, SearchOptions, UserInterest, build_chronological_feed,
    build_recommended_feed, extract_keywords, get_recommender_profile, search_filtered_feed,
};
use qrcode::QrCode;
use qrcode::render::svg;
use serde::{Deserialize, Serialize};
use std::convert::Infallible;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{RwLock, broadcast};
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;
use zeroize::Zeroizing;

/// 解鎖後的執行期節點狀態。
pub struct UnlockedRuntime {
    pub signing_key_bytes: Zeroizing<[u8; 32]>,
    pub identity: IdentityInfo,
    pub p2p: Arc<P2pNode>,
}

/// 共用節點狀態。
#[derive(Clone)]
pub struct AppState {
    pub data_dir: PathBuf,
    pub store: Arc<RwLock<Arc<LocalStore>>>,
    pub ephemeral: Arc<RwLock<EphemeralStore>>,
    pub runtime: Arc<RwLock<Option<UnlockedRuntime>>>,
    pub event_tx: broadcast::Sender<NodeEvent>,
    pub pair_token: Arc<RwLock<String>>,
    pub port: u16,
    pub lan_enabled: bool,
    pub force_direct_only: bool,
    pub ai_logs: Arc<RwLock<Vec<crate::ai_mcp::AiActionLog>>>,
    /// 忘記密碼救援嘗試防暴力節流狀態：`(連續失敗次數, 解除冷卻時間)`。
    pub recovery_throttle: Arc<RwLock<(u32, Option<std::time::Instant>)>>,
}

impl AppState {
    pub(crate) async fn current_store(&self) -> Arc<LocalStore> {
        self.store.read().await.clone()
    }
}

/// 統一 HTTP API 錯誤包裝。
#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({ "error": self.1 }))).into_response()
    }
}

impl From<HereonError> for ApiError {
    fn from(err: HereonError) -> Self {
        let code = match err {
            HereonError::Auth(_) => StatusCode::UNAUTHORIZED,
            HereonError::NotFound(_) => StatusCode::NOT_FOUND,
            HereonError::InvalidInput(_) => StatusCode::BAD_REQUEST,
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        };
        Self(code, err.to_string())
    }
}

impl From<std::io::Error> for ApiError {
    fn from(err: std::io::Error) -> Self {
        Self(StatusCode::INTERNAL_SERVER_ERROR, format!("檔案讀寫錯誤：{err}"))
    }
}

pub(crate) type ApiResult<T> = std::result::Result<T, ApiError>;

#[derive(Serialize)]
pub struct NodeStatusResponse {
    pub has_identity: bool,
    pub unlocked: bool,
    pub identity: Option<IdentityInfo>,
    pub settings: AppSettings,
    pub lan_url: Option<String>,
    pub direct_only: bool,
    pub recovery: RecoveryStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery_key: Option<String>,
    pub app_version: String,
}

#[derive(Serialize)]
pub struct PeerWithStatusDto {
    pub peer: hereon_core::Peer,
    pub status: PeerConnectionStatus,
}

#[derive(Deserialize)]
pub struct InitIdentityRequest {
    pub display_name: String,
    pub password: String,
    #[serde(default)]
    pub password_hint: Option<String>,
    #[serde(default)]
    pub security_question: Option<String>,
    #[serde(default)]
    pub security_answer: Option<String>,
}

#[derive(Deserialize)]
pub struct UnlockIdentityRequest {
    pub password: String,
}

#[derive(Deserialize)]
pub struct UpdateProfileRequest {
    pub display_name: String,
    #[serde(default)]
    pub bio: Option<String>,
    #[serde(default)]
    pub profile: Option<ProfileDetails>,
}

#[derive(Deserialize)]
pub struct FeedQuery {
    pub mode: Option<String>,
    pub circle: Option<String>,
    pub include_self: Option<bool>,
    pub bypass_rules: Option<bool>,
    pub limit: Option<usize>,
    pub author_pubkey: Option<String>,
}

#[derive(Deserialize)]
pub struct VerifyPasswordRequest {
    pub password: String,
}

#[derive(Deserialize)]
pub struct ChangePasswordRequest {
    pub old_password: String,
    pub new_password: String,
}

#[derive(Deserialize)]
pub struct RegenerateRecoveryKeyRequest {
    pub current_password: String,
}

#[derive(Deserialize)]
pub struct UpdateRecoveryOptionsRequest {
    pub current_password: String,
    #[serde(default)]
    pub password_hint: Option<String>,
    #[serde(default)]
    pub security_question: Option<String>,
    #[serde(default)]
    pub security_answer: Option<String>,
    #[serde(default)]
    pub clear_security_question: bool,
}

#[derive(Deserialize)]
pub struct RecoverPasswordRequest {
    pub method: String,
    pub secret: String,
    pub new_password: String,
}

#[derive(Deserialize)]
pub struct ResetIdentityRequest {
    pub confirm: String,
}

#[derive(Deserialize)]
pub struct SendDmRequest {
    pub content_text: String,
    #[serde(default)]
    pub links: Option<Vec<LinkItem>>,
}

#[derive(Deserialize)]
pub struct AddInterestRequest {
    pub keyword: String,
    pub weight: Option<f64>,
}

#[derive(Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    pub q: Option<String>,
    pub circle: Option<String>,
    pub author_pubkey: Option<String>,
    pub media_type: Option<String>,
    pub days: Option<i64>,
    pub limit: Option<usize>,
}

#[derive(Deserialize)]
pub struct AddPeerRequest {
    pub ticket: String,
    pub alias: Option<String>,
    pub circles: Option<Vec<String>>,
    pub message: Option<String>,
}

#[derive(Deserialize)]
pub struct AcceptFriendRequestDto {
    pub alias: Option<String>,
    pub circles: Option<Vec<String>>,
}

#[derive(Serialize)]
pub struct FriendRequestResultDto {
    pub peer: hereon_core::Peer,
    pub status: PeerConnectionStatus,
    pub delivery_status: FriendRequestDelivery,
    pub message: String,
}

#[derive(Deserialize)]
pub struct UpdatePeerRequest {
    pub alias: Option<String>,
    pub circles: Option<Vec<String>>,
    pub is_allowed: Option<bool>,
}

#[derive(Deserialize)]
pub struct CreateCircleRequest {
    pub name: String,
    pub color: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateFilterRequest {
    pub rule_type: String,
    pub pattern: String,
}

#[derive(Deserialize)]
pub struct CreateCommentRequest {
    pub content_text: String,
    #[serde(default)]
    pub links: Option<Vec<LinkItem>>,
}

#[derive(Deserialize)]
pub struct EditPostRequest {
    pub content_text: String,
    pub visibility: Option<String>,
}

#[derive(Deserialize)]
pub struct EditCommentRequest {
    pub content_text: String,
}

#[derive(Deserialize)]
pub struct ToggleReactionRequest {
    pub emoji: String,
}

#[derive(Deserialize)]
pub struct BackupExportRequest {
    pub password: String,
}

#[derive(Serialize)]
pub struct TicketResponse {
    pub ticket: String,
    pub pubkey: String,
    pub display_name: String,
    pub relay_url: Option<String>,
    pub direct_addrs: Vec<String>,
    pub qr_svg: String,
}

#[derive(Serialize)]
pub struct LanQrResponse {
    pub lan_url: Option<String>,
    pub pair_token: String,
    pub qr_svg: Option<String>,
}

/// 產生隨機十六進位配對金鑰。
pub fn generate_pair_token() -> String {
    let mut buf = [0u8; 16];
    let _ = getrandom::fill(&mut buf);
    hex::encode(buf)
}

/// 計算目前區網配對網址（供手機瀏覽器直接開啟）。
pub fn build_lan_url(port: u16, token: &str, lan_enabled: bool) -> Option<String> {
    if !lan_enabled {
        return None;
    }
    let ip = local_ip_address::local_ip().ok()?;
    Some(format!("http://{ip}:{port}/?pair={token}"))
}

fn render_qr_svg(content: &str) -> String {
    match QrCode::new(content.as_bytes()) {
        Ok(code) => code
            .render::<svg::Color<'_>>()
            .min_dimensions(220, 220)
            .dark_color(svg::Color("#1E1C1A"))
            .light_color(svg::Color("#FFFFFF"))
            .build(),
        Err(_) => String::new(),
    }
}

/// 建立 Axum 路由器與所有 REST / SSE / 靜態資源端點。
pub fn build_router(state: AppState) -> Router {
    let api_routes = Router::new()
        .route("/status", get(get_status))
        .route("/identity/init", post(init_identity))
        .route("/identity/unlock", post(unlock_identity))
        .route("/identity/lock", post(lock_identity))
        .route("/identity/verify-password", post(verify_password))
        .route("/identity/password", put(change_password))
        .route("/identity/recovery/status", get(get_recovery_status))
        .route(
            "/identity/recovery/key/regenerate",
            post(regenerate_recovery_key),
        )
        .route("/identity/recovery/options", put(update_recovery_options))
        .route("/identity/recover", post(recover_identity_password))
        .route("/identity/reset", post(reset_local_identity))
        .route("/identity/profile", put(update_profile))
        .route(
            "/identity/avatar",
            post(upload_avatar)
                .delete(delete_avatar)
                .layer(DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route(
            "/identity/cover",
            post(upload_cover)
                .delete(delete_cover)
                .layer(DefaultBodyLimit::max(16 * 1024 * 1024)),
        )
        .route("/messages", get(list_conversations))
        .route("/messages/item/{msg_id}", delete(delete_dm_message))
        .route(
            "/messages/{peer_pubkey}",
            get(get_dm_messages)
                .post(send_dm_message)
                .delete(clear_dm_conversation)
                .layer(DefaultBodyLimit::max(256 * 1024 * 1024)),
        )
        .route("/messages/{peer_pubkey}/read", post(mark_dm_read))
        .route("/feed", get(get_feed))
        .route("/search", get(search_posts))
        .route(
            "/posts",
            post(create_post).layer(DefaultBodyLimit::max(256 * 1024 * 1024)),
        )
        .route("/posts/{post_id}", put(edit_post).delete(delete_post))
        .route("/posts/{post_id}/view", post(record_post_view))
        .route(
            "/posts/{post_id}/comments",
            post(create_comment).layer(DefaultBodyLimit::max(256 * 1024 * 1024)),
        )
        .route(
            "/comments/{comment_id}",
            put(edit_comment).delete(delete_comment),
        )
        .route("/comments/{comment_id}/reactions", post(toggle_comment_reaction))
        .route("/posts/{post_id}/reactions", post(toggle_reaction))
        .route("/media/{media_id}", get(get_media))
        .route("/discover", get(discover_nearby))
        .route("/friends/suggestions", get(list_friend_suggestions))
        .route("/friends/request", post(send_friend_request_handler))
        .route(
            "/friends/requests/{pubkey}/accept",
            post(accept_friend_request_handler),
        )
        .route(
            "/friends/requests/{pubkey}/reject",
            post(reject_friend_request_handler),
        )
        .route(
            "/friends/requests/{pubkey}/resend",
            post(resend_friend_request_handler),
        )
        .route("/peers", get(list_peers).post(add_peer))
        .route(
            "/peers/{pubkey}",
            put(update_peer).delete(delete_peer),
        )
        .route("/peers/{pubkey}/sync", post(sync_peer))
        .route("/peers/reconnect", post(reconnect_peers))
        .route("/peers/{pubkey}/disconnect", post(disconnect_peer))
        .route("/peers/{pubkey}/block", post(block_peer_handler))
        .route("/my-ticket", get(get_my_ticket))
        .route("/lan-qr", get(get_lan_qr))
        .route("/lan-qr/rotate", post(rotate_lan_qr))
        .route("/circles", get(list_circles).post(create_circle))
        .route("/circles/{name}", delete(delete_circle))
        .route("/filters", get(list_filters).post(create_filter))
        .route("/filters/{rule_id}", patch(toggle_filter).delete(delete_filter))
        .route("/settings", get(get_settings).put(update_settings))
        .route("/recommend/profile", get(get_recommend_profile))
        .route("/recommend/interests", post(add_recommend_interest))
        .route(
            "/recommend/interests/{keyword}",
            delete(delete_recommend_interest),
        )
        .route("/recommend/signal", post(post_recommend_signal))
        .route("/recommend/history/clear", post(clear_recommend_history))
        .route("/ai/config", get(crate::ai_mcp::get_ai_config))
        .route("/ai/token/rotate", post(crate::ai_mcp::rotate_ai_token))
        .route("/ai/tools", get(crate::ai_mcp::list_ai_tools))
        .route("/ai/call", post(crate::ai_mcp::call_ai_tool))
        .route("/ai/mcp", post(crate::ai_mcp::handle_mcp_rpc))
        .route("/cache/clear", post(clear_peer_cache))
        .route("/backup/export", post(export_backup))
        .route(
            "/backup/restore",
            post(restore_backup).layer(DefaultBodyLimit::max(256 * 1024 * 1024)),
        )
        .route("/events", get(sse_events));

    Router::new()
        .nest("/api", api_routes)
        .fallback(serve_static)
        .layer(middleware::from_fn_with_state(
            state.clone(),
            lan_pair_auth_middleware,
        ))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            security_guard_middleware,
        ))
        .with_state(state)
}

fn attach_security_headers(resp: &mut Response) {
    let headers = resp.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
}

fn forbidden_json(msg: &str) -> Response {
    let mut resp = (
        StatusCode::FORBIDDEN,
        Json(serde_json::json!({ "error": msg })),
    )
        .into_response();
    attach_security_headers(&mut resp);
    resp
}

pub(crate) fn extract_host_only(raw_host: &str) -> Option<String> {
    let trimmed = raw_host.trim();
    if trimmed.is_empty() || trimmed.contains(['/', '@', '?', '#', ' ', '\t']) {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix('[') {
        let end = rest.find(']')?;
        let inner = &rest[..end];
        let after = &rest[end + 1..];
        if !after.is_empty() {
            let port_part = after.strip_prefix(':')?;
            if port_part.is_empty() || !port_part.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
        }
        return (!inner.is_empty()).then(|| inner.to_ascii_lowercase());
    }
    if let Ok(ip) = trimmed.parse::<Ipv6Addr>() {
        return Some(ip.to_string());
    }
    if let Some((host, port_str)) = trimmed.rsplit_once(':') {
        if port_str.is_empty()
            || !port_str.chars().all(|c| c.is_ascii_digit())
            || host.contains(':')
        {
            return None;
        }
        return (!host.is_empty()).then(|| host.to_ascii_lowercase());
    }
    Some(trimmed.to_ascii_lowercase())
}

pub(crate) fn is_allowed_host(raw_host: &str, lan_enabled: bool) -> bool {
    let Some(host) = extract_host_only(raw_host) else {
        return false;
    };
    if matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1") {
        return true;
    }
    if !lan_enabled {
        return false;
    }
    if let Ok(ip) = host.parse::<IpAddr>() {
        match ip {
            IpAddr::V4(v4) => {
                return v4.is_loopback() || v4.is_private() || v4.is_link_local();
            }
            IpAddr::V6(v6) => {
                let seg0 = v6.segments()[0];
                let is_ula = (seg0 & 0xfe00) == 0xfc00;
                let is_link_local = (seg0 & 0xffc0) == 0xfe80;
                return v6.is_loopback() || is_ula || is_link_local;
            }
        }
    }
    if let Ok(local) = local_ip_address::local_ip() {
        return host == local.to_string().to_ascii_lowercase();
    }
    false
}

pub(crate) fn origin_matches_host(origin_or_referer: &str, host_header: &str) -> bool {
    let trimmed_origin = origin_or_referer.trim();
    let trimmed_host = host_header.trim();
    if trimmed_origin.is_empty()
        || trimmed_origin.eq_ignore_ascii_case("null")
        || trimmed_host.is_empty()
        || trimmed_host.contains(['/', '@', '?', '#', ' ', '\t'])
    {
        return false;
    }
    let Ok(origin_url) = url::Url::parse(trimmed_origin) else {
        return false;
    };
    if !matches!(origin_url.scheme(), "http" | "https") {
        return false;
    }
    let Some(origin_host) = origin_url.host_str() else {
        return false;
    };
    let Ok(host_url) = url::Url::parse(&format!("{}://{trimmed_host}", origin_url.scheme())) else {
        return false;
    };
    let Some(expected_host) = host_url.host_str() else {
        return false;
    };
    origin_host.eq_ignore_ascii_case(expected_host)
        && origin_url.port_or_known_default() == host_url.port_or_known_default()
}

/// 本機 HTTP 請求安全護欄中介層：
/// 1. 驗證 `Host` 標頭防範 DNS Rebinding 攻擊；
/// 2. 檢查 `Sec-Fetch-Site`、`Origin`、`Referer` 與自訂 `X-HereOn-CSRF` 標頭防範跨站請求偽造（CSRF）；
/// 3. 為所有回應加上標準安全標頭（`nosniff`、`DENY`、`no-referrer`）。
async fn security_guard_middleware(
    State(state): State<AppState>,
    req: Request<Body>,
    next: Next,
) -> Response {
    let Some(host_str) = req.headers().get(header::HOST).and_then(|v| v.to_str().ok()) else {
        return forbidden_json("缺少合法 Host 標頭（已拒絕存取）");
    };
    if !is_allowed_host(host_str, state.lan_enabled) {
        return forbidden_json("不允許的 Host 標頭（已阻擋疑似 DNS Rebinding 請求）");
    }

    let path = req.uri().path();
    if path.starts_with("/api") {
        if let Some(sfs) = req
            .headers()
            .get("sec-fetch-site")
            .and_then(|v| v.to_str().ok())
        {
            let clean_sfs = sfs.trim();
            if !clean_sfs.eq_ignore_ascii_case("same-origin")
                && !clean_sfs.eq_ignore_ascii_case("none")
            {
                return forbidden_json("跨站請求已遭阻擋（Sec-Fetch-Site 驗證未通過）");
            }
        }

        if let Some(origin) = req
            .headers()
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            && !origin_matches_host(origin, host_str)
        {
            return forbidden_json("跨來源請求已遭阻擋（Origin 與本機 Host 不符）");
        }

        let is_mutating = matches!(
            *req.method(),
            Method::POST | Method::PUT | Method::PATCH | Method::DELETE
        );
        if is_mutating {
            if let Some(referer) = req
                .headers()
                .get(header::REFERER)
                .and_then(|v| v.to_str().ok())
                && !origin_matches_host(referer, host_str)
            {
                return forbidden_json("跨來源請求已遭阻擋（Referer 與本機 Host 不符）");
            }

            let has_csrf_header = req
                .headers()
                .get("x-hereon-csrf")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| v.trim() == "1");
            let is_mcp_endpoint = matches!(path, "/api/ai/mcp" | "/api/ai/call");
            let has_browser_headers = req.headers().contains_key(header::ORIGIN)
                || req.headers().contains_key(header::REFERER)
                || req.headers().contains_key("sec-fetch-site")
                || req.headers().contains_key("sec-fetch-mode")
                || req.headers().contains_key("sec-fetch-dest");

            if !has_csrf_header && !(is_mcp_endpoint && !has_browser_headers) {
                return forbidden_json("缺少安全 CSRF 驗證標頭（X-HereOn-CSRF）");
            }
        }
    }

    let mut resp = next.run(req).await;
    attach_security_headers(&mut resp);
    resp
}

/// 區網手機安全配對中介層：
/// - Loopback (`127.0.0.1` / `::1`) 直接放行；
/// - 區網裝置必須透過 `?pair=<token>` 取得 `HttpOnly` Cookie 或附帶合法 Header。
async fn lan_pair_auth_middleware(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    req: Request<Body>,
    next: Next,
) -> Response {
    if addr.ip().is_loopback() {
        return next.run(req).await;
    }

    let path = req.uri().path().to_string();
    // 允許 PWA manifest 與圖示讀取以支援瀏覽器加入主畫面
    if path == "/manifest.webmanifest" || path == "/icon.svg" || path == "/sw.js" {
        return next.run(req).await;
    }

    // AI 助手（MCP / REST Tool API）若攜帶正確 AI 安全金鑰亦允許連線
    if matches!(path.as_str(), "/api/ai/mcp" | "/api/ai/tools" | "/api/ai/call") {
        let expected_ai_token = state
            .current_store()
            .await
            .get_settings()
            .map(|s| s.ai_api_token)
            .unwrap_or_default();
        if !expected_ai_token.is_empty() {
            let bearer_ok = req
                .headers()
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Bearer "))
                .is_some_and(|v| constant_time_eq(v.trim(), &expected_ai_token));
            let header_ai_ok = req
                .headers()
                .get("x-hereon-ai-token")
                .and_then(|v| v.to_str().ok())
                .is_some_and(|v| constant_time_eq(v.trim(), &expected_ai_token));
            if bearer_ok || header_ai_ok {
                return next.run(req).await;
            }
        }
    }

    let current_token = state.pair_token.read().await.clone();

    // 檢查網址是否帶有 ?pair=<token>
    if let Some(query) = req.uri().query() {
        for pair in query.split('&') {
            if let Some(val) = pair.strip_prefix("pair=")
                && constant_time_eq(val, &current_token) {
                    let mut resp = Redirect::to("/").into_response();
                    let cookie = format!("hereon_pair={current_token}; Path=/; HttpOnly; SameSite=Lax");
                    if let Ok(hv) = HeaderValue::from_str(&cookie) {
                        resp.headers_mut().insert(header::SET_COOKIE, hv);
                    }
                    return resp;
                }
        }
    }

    // 檢查 Cookie 或自訂標頭
    let header_ok = req
        .headers()
        .get("x-hereon-token")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| constant_time_eq(v, &current_token));

    let expected_cookie = format!("hereon_pair={current_token}");
    let cookie_ok = req
        .headers()
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|cookies| {
            cookies
                .split(';')
                .any(|c| constant_time_eq(c.trim(), &expected_cookie))
        });

    if header_ok || cookie_ok {
        return next.run(req).await;
    }

    (
        StatusCode::UNAUTHORIZED,
        "未通過區網配對驗證：請在電腦版 HereOn 設定頁掃描手機專屬配對 QR Code 開啟。",
    )
        .into_response()
}

pub(crate) async fn require_unlocked(
    state: &AppState,
) -> ApiResult<(IdentityInfo, Zeroizing<[u8; 32]>, Arc<P2pNode>)> {
    let guard = state.runtime.read().await;
    let Some(rt) = guard.as_ref() else {
        return Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "帳號目前尚未解鎖，請先輸入您的解鎖密碼".to_string(),
        ));
    };
    Ok((
        rt.identity.clone(),
        rt.signing_key_bytes.clone(),
        Arc::clone(&rt.p2p),
    ))
}

/// 從貼上的整段文字、LINE 邀請連結（`hereon://add?ticket=...`）或原始票券中自動擷取邀請碼。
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
    trimmed.to_string()
}

async fn build_status_response(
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

async fn start_runtime_for_identity(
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

async fn get_status(State(state): State<AppState>) -> ApiResult<Json<NodeStatusResponse>> {
    Ok(Json(build_status_response(&state, None).await?))
}

async fn init_identity(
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

async fn unlock_identity(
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

async fn lock_identity(State(state): State<AppState>) -> ApiResult<StatusCode> {
    if let Some(prev) = state.runtime.write().await.take() {
        prev.p2p.shutdown().await;
    }
    *state.ephemeral.write().await = EphemeralStore::new();
    Ok(StatusCode::NO_CONTENT)
}

async fn verify_password(
    State(state): State<AppState>,
    Json(req): Json<VerifyPasswordRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let valid = store.verify_identity_password(&req.password)?;
    Ok(Json(serde_json::json!({ "valid": valid })))
}

async fn change_password(
    State(state): State<AppState>,
    Json(req): Json<ChangePasswordRequest>,
) -> ApiResult<Json<serde_json::Value>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    store.change_identity_password(&req.old_password, &req.new_password)?;
    Ok(Json(serde_json::json!({ "ok": true, "message": "登入密碼已成功更新" })))
}

async fn get_recovery_status(State(state): State<AppState>) -> ApiResult<Json<RecoveryStatus>> {
    let store = state.current_store().await;
    Ok(Json(store.get_recovery_status()?))
}

async fn regenerate_recovery_key(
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

async fn update_recovery_options(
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

async fn recover_identity_password(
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
                    throttle.1 = Some(
                        std::time::Instant::now() + std::time::Duration::from_secs(30),
                    );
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

async fn reset_local_identity(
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

async fn upload_profile_image_kind(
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

    let asset = saved_asset.ok_or_else(|| {
        ApiError(StatusCode::BAD_REQUEST, "請選擇有效的圖片檔案".to_string())
    })?;
    let updated = store.set_identity_profile_media(kind, Some(asset.media_id))?;
    if let Some(rt) = state.runtime.write().await.as_mut() {
        rt.identity = updated.clone();
    }
    p2p.broadcast_profile(&updated.display_name, &updated.profile).await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: format!("local_profile_{kind}"),
    });
    Ok(Json(updated))
}

async fn upload_avatar(
    State(state): State<AppState>,
    multipart: Multipart,
) -> ApiResult<Json<IdentityInfo>> {
    upload_profile_image_kind(&state, "avatar", multipart).await
}

async fn delete_avatar(State(state): State<AppState>) -> ApiResult<Json<IdentityInfo>> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let updated = store.set_identity_profile_media("avatar", None)?;
    if let Some(rt) = state.runtime.write().await.as_mut() {
        rt.identity = updated.clone();
    }
    p2p.broadcast_profile(&updated.display_name, &updated.profile).await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "local_profile_avatar_clear".to_string(),
    });
    Ok(Json(updated))
}

async fn upload_cover(
    State(state): State<AppState>,
    multipart: Multipart,
) -> ApiResult<Json<IdentityInfo>> {
    upload_profile_image_kind(&state, "cover", multipart).await
}

async fn delete_cover(State(state): State<AppState>) -> ApiResult<Json<IdentityInfo>> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let updated = store.set_identity_profile_media("cover", None)?;
    if let Some(rt) = state.runtime.write().await.as_mut() {
        rt.identity = updated.clone();
    }
    p2p.broadcast_profile(&updated.display_name, &updated.profile).await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "local_profile_cover_clear".to_string(),
    });
    Ok(Json(updated))
}

async fn list_conversations(State(state): State<AppState>) -> ApiResult<Json<Vec<ConversationSummary>>> {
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

async fn get_dm_messages(
    State(state): State<AppState>,
    Path(peer_pubkey): Path<String>,
) -> ApiResult<Json<Vec<DirectMessage>>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let msgs = store.list_dm_messages(&peer_pubkey, 200)?;
    Ok(Json(msgs))
}

async fn send_dm_message(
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
                        let asset = store.save_dm_media("pending", &file_name, &mime_type, &bytes)?;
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

async fn mark_dm_read(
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

async fn delete_dm_message(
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

async fn clear_dm_conversation(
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

async fn update_profile(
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
    p2p.broadcast_profile(&updated.display_name, &updated.profile).await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "local_profile".to_string(),
    });
    Ok(Json(updated))
}

async fn get_feed(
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

async fn search_posts(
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

async fn create_post(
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
                let bytes = field.bytes().await.map_err(|e| {
                    ApiError(StatusCode::BAD_REQUEST, format!("讀取檔案失敗：{e}"))
                })?;
                if !bytes.is_empty() {
                    let asset = store.save_local_media("pending", &file_name, &mime_type, &bytes)?;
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

async fn edit_post(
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

async fn delete_post(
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
fn infer_media_mime(file_name: &str, content_type: Option<&str>) -> String {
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

async fn record_post_view(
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
        && author_pk != identity.pubkey {
            p2p.send_view_receipt(&author_pk, &post_id).await;
        }
    Ok(StatusCode::NO_CONTENT)
}

async fn create_comment(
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
    state.ephemeral.write().await.insert_comment(comment.clone());
    p2p.broadcast_comment(&comment).await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "local_comment".to_string(),
    });
    Ok(Json(comment))
}

async fn edit_comment(
    State(state): State<AppState>,
    Path(comment_id): Path<String>,
    Json(req): Json<EditCommentRequest>,
) -> ApiResult<Json<Comment>> {
    let (_, sk_bytes, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let signing_key = hereon_core::crypto::signing_key_from_bytes(&sk_bytes);

    let comment = store.edit_local_comment(&signing_key, &comment_id, req.content_text.trim())?;
    state.ephemeral.write().await.insert_comment(comment.clone());
    p2p.broadcast_comment(&comment).await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "local_comment_edit".to_string(),
    });
    Ok(Json(comment))
}

async fn delete_comment(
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

async fn toggle_comment_reaction(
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

async fn toggle_reaction(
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
async fn get_media(
    State(state): State<AppState>,
    Path(media_id): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    let store = state.current_store().await;

    let (mime_type, bytes) = if let Some((asset, path)) = store.find_media_file(&media_id)? {
        (asset.mime_type, tokio::fs::read(path).await?)
    } else if let Some((mime, buf)) = state.ephemeral.read().await.get_media_bytes(&media_id).cloned()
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
                    ApiError(StatusCode::NOT_FOUND, "找不到媒體檔案或來源節點已離線".to_string())
                })?,
        };
        p2p.fetch_remote_media(&owner_pk, &media_id, None).await?
    };

    Ok(serve_bytes_with_range(&mime_type, &bytes, &headers))
}

fn serve_bytes_with_range(mime_type: &str, bytes: &[u8], headers: &HeaderMap) -> Response {
    let total = bytes.len();
    if let Some(range_val) = headers.get(header::RANGE).and_then(|v| v.to_str().ok())
        && let Some(spec) = range_val.strip_prefix("bytes=") {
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

async fn list_peers(State(state): State<AppState>) -> ApiResult<Json<Vec<PeerWithStatusDto>>> {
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

async fn discover_nearby(State(state): State<AppState>) -> ApiResult<Json<Vec<DiscoveredPeer>>> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    Ok(Json(p2p.list_discovered_peers().await))
}

async fn list_friend_suggestions(
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<hereon_core::SuggestedFriend>>> {
    let (identity, _, _) = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let peers = store.list_peers()?;
    let eph = state.ephemeral.read().await;
    Ok(Json(eph.list_friend_suggestions(&identity.pubkey, &peers)))
}

async fn send_friend_request_handler(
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
            format!("「{}」目前離線，邀請已保留，對方上線時將自動補送", peer.alias)
        }
    };

    Ok(Json(FriendRequestResultDto {
        peer,
        status,
        delivery_status,
        message,
    }))
}

async fn accept_friend_request_handler(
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

async fn reject_friend_request_handler(
    State(state): State<AppState>,
    Path(pubkey): Path<String>,
) -> ApiResult<StatusCode> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    store.reject_or_cancel_friend_request(&pubkey)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn resend_friend_request_handler(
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

async fn block_peer_handler(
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

async fn add_peer(
    State(state): State<AppState>,
    Json(req): Json<AddPeerRequest>,
) -> ApiResult<Json<PeerWithStatusDto>> {
    let Json(res) = send_friend_request_handler(State(state), Json(req)).await?;
    Ok(Json(PeerWithStatusDto {
        peer: res.peer,
        status: res.status,
    }))
}

async fn update_peer(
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

async fn delete_peer(
    State(state): State<AppState>,
    Path(pubkey): Path<String>,
) -> ApiResult<StatusCode> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    let _ = p2p.disconnect_peer(&pubkey).await;
    let store = state.current_store().await;
    store.delete_peer(&pubkey)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn sync_peer(
    State(state): State<AppState>,
    Path(pubkey): Path<String>,
) -> ApiResult<Json<PeerConnectionStatus>> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    let st = p2p.connect_and_sync_peer(&pubkey).await?;
    Ok(Json(st))
}

async fn reconnect_peers(State(state): State<AppState>) -> ApiResult<Json<serde_json::Value>> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    let synced_peers = p2p.sync_all_peers().await;
    let _ = state.event_tx.send(NodeEvent::FeedUpdated {
        reason: "manual_refresh".to_string(),
    });
    Ok(Json(serde_json::json!({ "synced_peers": synced_peers })))
}

async fn disconnect_peer(
    State(state): State<AppState>,
    Path(pubkey): Path<String>,
) -> ApiResult<StatusCode> {
    let (_, _, p2p) = require_unlocked(&state).await?;
    p2p.disconnect_peer(&pubkey).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_my_ticket(State(state): State<AppState>) -> ApiResult<Json<TicketResponse>> {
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

async fn get_lan_qr(State(state): State<AppState>) -> ApiResult<Json<LanQrResponse>> {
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

async fn rotate_lan_qr(State(state): State<AppState>) -> ApiResult<Json<LanQrResponse>> {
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

async fn list_circles(State(state): State<AppState>) -> ApiResult<Json<Vec<Circle>>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    Ok(Json(store.list_circles()?))
}

async fn create_circle(
    State(state): State<AppState>,
    Json(req): Json<CreateCircleRequest>,
) -> ApiResult<Json<Circle>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    Ok(Json(store.create_circle(&req.name, req.color.as_deref())?))
}

async fn delete_circle(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> ApiResult<StatusCode> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    store.delete_circle(&name)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_filters(State(state): State<AppState>) -> ApiResult<Json<Vec<FilterRule>>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    Ok(Json(store.list_filter_rules()?))
}

async fn create_filter(
    State(state): State<AppState>,
    Json(req): Json<CreateFilterRequest>,
) -> ApiResult<Json<FilterRule>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    Ok(Json(store.add_filter_rule(&req.rule_type, &req.pattern)?))
}

async fn toggle_filter(
    State(state): State<AppState>,
    Path(rule_id): Path<String>,
) -> ApiResult<Json<FilterRule>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    Ok(Json(store.toggle_filter_rule(&rule_id)?))
}

async fn delete_filter(
    State(state): State<AppState>,
    Path(rule_id): Path<String>,
) -> ApiResult<StatusCode> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    store.delete_filter_rule(&rule_id)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn get_settings(State(state): State<AppState>) -> ApiResult<Json<AppSettings>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    Ok(Json(store.get_settings()?))
}

async fn update_settings(
    State(state): State<AppState>,
    Json(req): Json<AppSettings>,
) -> ApiResult<Json<AppSettings>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    Ok(Json(store.update_settings(&req)?))
}

async fn get_recommend_profile(
    State(state): State<AppState>,
) -> ApiResult<Json<RecommenderProfile>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    Ok(Json(get_recommender_profile(&store)?))
}

async fn add_recommend_interest(
    State(state): State<AppState>,
    Json(req): Json<AddInterestRequest>,
) -> ApiResult<Json<UserInterest>> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    let weight = req.weight.unwrap_or(2.5);
    Ok(Json(store.upsert_user_interest(&req.keyword, weight, "manual")?))
}

async fn delete_recommend_interest(
    State(state): State<AppState>,
    Path(keyword): Path<String>,
) -> ApiResult<StatusCode> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    store.delete_user_interest(&keyword)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn post_recommend_signal(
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

async fn clear_recommend_history(
    State(state): State<AppState>,
) -> ApiResult<StatusCode> {
    let _ = require_unlocked(&state).await?;
    let store = state.current_store().await;
    store.clear_learning_history()?;
    Ok(StatusCode::NO_CONTENT)
}

async fn clear_peer_cache(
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

async fn export_backup(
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

async fn restore_backup(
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
                        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, format!("讀取備份檔失敗：{e}")))?
                        .to_vec(),
                );
            }
            _ => {}
        }
    }

    let bytes = file_bytes.ok_or_else(|| ApiError(StatusCode::BAD_REQUEST, "缺少備份檔案".to_string()))?;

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

async fn sse_events(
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

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn build_api_test_state() -> (TempDir, AppState, String) {
        let dir = TempDir::new().unwrap();
        let store = Arc::new(LocalStore::open(dir.path()).unwrap());
        let (_, _, rec_key) = store
            .init_identity_with_recovery(
                "API測試帳號",
                "pw-initial-1",
                Some("提示測試"),
                Some("最愛的季節？"),
                Some("秋天"),
            )
            .unwrap();
        let (event_tx, _) = broadcast::channel(16);
        let state = AppState {
            data_dir: dir.path().to_path_buf(),
            store: Arc::new(RwLock::new(store)),
            ephemeral: Arc::new(RwLock::new(EphemeralStore::new())),
            runtime: Arc::new(RwLock::new(None)),
            event_tx,
            pair_token: Arc::new(RwLock::new(generate_pair_token())),
            port: 17800,
            lan_enabled: false,
            force_direct_only: true,
            ai_logs: Arc::new(RwLock::new(Vec::new())),
            recovery_throttle: Arc::new(RwLock::new((0, None))),
        };
        (dir, state, rec_key)
    }

    #[tokio::test]
    async fn test_recover_api_throttling_and_reset() {
        let (_dir, state, rec_key) = build_api_test_state();

        // 1. 連續 5 次錯誤安全答案應觸發 429 防暴力冷卻
        for _ in 0..5 {
            let err = recover_identity_password(
                State(state.clone()),
                Json(RecoverPasswordRequest {
                    method: "security_answer".to_string(),
                    secret: "錯誤答案".to_string(),
                    new_password: "new-pw-99".to_string(),
                }),
            )
            .await
            .err()
            .unwrap();
            assert_eq!(err.0, StatusCode::UNAUTHORIZED);
        }
        let throttled = recover_identity_password(
            State(state.clone()),
            Json(RecoverPasswordRequest {
                method: "security_answer".to_string(),
                secret: "秋天".to_string(),
                new_password: "new-pw-99".to_string(),
            }),
        )
        .await
        .err()
        .unwrap();
        assert_eq!(throttled.0, StatusCode::TOO_MANY_REQUESTS);

        // 模擬冷卻結束後使用緊急救援碼成功重設並直接解鎖
        *state.recovery_throttle.write().await = (0, None);
        let Json(status) = recover_identity_password(
            State(state.clone()),
            Json(RecoverPasswordRequest {
                method: "recovery_key".to_string(),
                secret: rec_key,
                new_password: "new-pw-99".to_string(),
            }),
        )
        .await
        .unwrap();
        assert!(status.unlocked);
        assert!(status.recovery.has_recovery_key);

        // 2. 重置本機資料必須輸入精準 "RESET"
        let bad_reset = reset_local_identity(
            State(state.clone()),
            Json(ResetIdentityRequest {
                confirm: "reset".to_string(),
            }),
        )
        .await
        .err()
        .unwrap();
        assert_eq!(bad_reset.0, StatusCode::BAD_REQUEST);

        let Json(after_reset) = reset_local_identity(
            State(state.clone()),
            Json(ResetIdentityRequest {
                confirm: "RESET".to_string(),
            }),
        )
        .await
        .unwrap();
        assert!(!after_reset.has_identity);
        assert!(!after_reset.unlocked);

        if let Some(rt) = state.runtime.write().await.take() {
            rt.p2p.shutdown().await;
        }
    }

    async fn send_raw_http(port: u16, raw_request: &str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        stream.write_all(raw_request.as_bytes()).await.unwrap();
        let mut resp_bytes = Vec::new();
        stream.read_to_end(&mut resp_bytes).await.unwrap();
        String::from_utf8_lossy(&resp_bytes).into_owned()
    }

    #[tokio::test]
    async fn test_security_middleware_dns_rebinding_csrf_and_lan_token() {
        // 1. Host / Origin 解析與驗證邊界測試
        assert_eq!(
            extract_host_only("[::1]:7700").as_deref(),
            Some("::1")
        );
        assert_eq!(
            extract_host_only("127.0.0.1:7700").as_deref(),
            Some("127.0.0.1")
        );
        assert_eq!(
            extract_host_only("localhost:7700").as_deref(),
            Some("localhost")
        );
        assert!(is_allowed_host("localhost:7700", false));
        assert!(is_allowed_host("127.0.0.1:7700", false));
        assert!(is_allowed_host("[::1]:7700", false));
        assert!(!is_allowed_host("192.168.1.25:7700", false));
        assert!(is_allowed_host("192.168.1.25:7700", true));
        assert!(is_allowed_host("10.0.0.8:7700", true));
        assert!(is_allowed_host("[fd00::1]:7700", true));
        assert!(!is_allowed_host("8.8.8.8:7700", true));
        assert!(!is_allowed_host("evil.com:7700", true));
        assert!(!is_allowed_host("127.0.0.1.evil.com:7700", true));

        assert!(origin_matches_host("http://127.0.0.1:7700", "127.0.0.1:7700"));
        assert!(origin_matches_host("http://localhost", "localhost:80"));
        assert!(origin_matches_host("http://[::1]:7700/?tab=feed", "[::1]:7700"));
        assert!(!origin_matches_host("null", "127.0.0.1:7700"));
        assert!(!origin_matches_host("http://127.0.0.1:9999", "127.0.0.1:7700"));
        assert!(!origin_matches_host("http://evil.com", "127.0.0.1:7700"));

        // 2. 啟動真實本地 HTTP 伺服器驗證中介層防護行為
        let (_dir, state, _) = build_api_test_state();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let app = build_router(state.clone());
        let (tx_done, rx_done) = tokio::sync::oneshot::channel::<()>();
        let server_handle = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(async move {
                let _ = rx_done.await;
            })
            .await;
        });

        // 2a. DNS Rebinding 惡意 Host 應回傳 403
        let rebind_resp = send_raw_http(
            port,
            "GET /api/status HTTP/1.1\r\nHost: attacker.evil.com:7700\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(rebind_resp.starts_with("HTTP/1.1 403"), "{rebind_resp}");

        // 2b. 正常本機 GET 請求通過且含有標準安全標頭
        let ok_resp = send_raw_http(
            port,
            &format!("GET /api/status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"),
        )
        .await;
        assert!(ok_resp.starts_with("HTTP/1.1 200"), "{ok_resp}");
        let lower_headers = ok_resp.to_ascii_lowercase();
        assert!(lower_headers.contains("x-content-type-options: nosniff"));
        assert!(lower_headers.contains("x-frame-options: deny"));
        assert!(lower_headers.contains("referrer-policy: no-referrer"));

        // 2c. 缺少 X-HereOn-CSRF 的狀態變更請求應遭阻擋
        let missing_csrf = send_raw_http(
            port,
            &format!(
                "POST /api/identity/lock HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(missing_csrf.starts_with("HTTP/1.1 403"), "{missing_csrf}");

        // 2d. 跨來源 Origin 與跨站 Sec-Fetch-Site 均應遭阻擋
        let bad_origin = send_raw_http(
            port,
            &format!(
                "POST /api/identity/lock HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://evil.com\r\nX-HereOn-CSRF: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(bad_origin.starts_with("HTTP/1.1 403"), "{bad_origin}");

        let bad_sfs = send_raw_http(
            port,
            &format!(
                "POST /api/identity/lock HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nSec-Fetch-Site: cross-site\r\nX-HereOn-CSRF: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(bad_sfs.starts_with("HTTP/1.1 403"), "{bad_sfs}");

        // 2e. 合法同源且附帶 X-HereOn-CSRF: 1 應成功 (204)
        let valid_post = send_raw_http(
            port,
            &format!(
                "POST /api/identity/lock HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://127.0.0.1:{port}\r\nReferer: http://127.0.0.1:{port}/?tab=settings\r\nSec-Fetch-Site: same-origin\r\nX-HereOn-CSRF: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(valid_post.starts_with("HTTP/1.1 204"), "{valid_post}");

        // 2f. 非瀏覽器外部工具呼叫 MCP initialize（不帶瀏覽器標頭與 CSRF Header）應維持相容
        let mcp_body = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
        let mcp_ok = send_raw_http(
            port,
            &format!(
                "POST /api/ai/mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{mcp_body}",
                mcp_body.len()
            ),
        )
        .await;
        assert!(mcp_ok.starts_with("HTTP/1.1 200"), "{mcp_ok}");

        // 若帶入跨來源 Origin 冒充瀏覽器請求 MCP 仍應被阻擋
        let mcp_bad_origin = send_raw_http(
            port,
            &format!(
                "POST /api/ai/mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://evil.com\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{mcp_body}",
                mcp_body.len()
            ),
        )
        .await;
        assert!(mcp_bad_origin.starts_with("HTTP/1.1 403"), "{mcp_bad_origin}");

        let _ = tx_done.send(());
        let _ = server_handle.await;
    }
}
