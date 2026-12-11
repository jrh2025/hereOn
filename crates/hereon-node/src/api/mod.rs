//! Hereon 節點 HTTP/SSE API 與安全中介層：依職責拆分為 DTO、安全護欄、身分救援、私訊、動態與媒體、好友與設定子模組。

pub mod dto;
mod feed;
mod identity;
mod messages;
mod peers;
mod security;
mod settings;

pub use dto::*;
pub use peers::extract_invite_token_from_text;
pub use security::{build_lan_url, generate_pair_token};

use crate::assets::serve_static;
use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use feed::*;
use hereon_core::{EphemeralStore, HereonError, IdentityInfo, LocalStore, NodeEvent, P2pNode};
use identity::*;
use messages::*;
use peers::*;
use security::{lan_pair_auth_middleware, security_guard_middleware};
use settings::*;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{RwLock, broadcast};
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
        Self(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("檔案讀寫錯誤：{err}"),
        )
    }
}

pub(crate) type ApiResult<T> = std::result::Result<T, ApiError>;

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
        .route(
            "/comments/{comment_id}/reactions",
            post(toggle_comment_reaction),
        )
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
        .route("/peers/{pubkey}", put(update_peer).delete(delete_peer))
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
        .route(
            "/filters/{rule_id}",
            patch(toggle_filter).delete(delete_filter),
        )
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

#[cfg(test)]
mod tests {
    use super::security::{extract_host_only, is_allowed_host, origin_matches_host};
    use super::*;
    use axum::extract::State;
    use std::net::SocketAddr;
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
        assert_eq!(extract_host_only("[::1]:7700").as_deref(), Some("::1"));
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

        assert!(origin_matches_host(
            "http://127.0.0.1:7700",
            "127.0.0.1:7700"
        ));
        assert!(origin_matches_host("http://localhost", "localhost:80"));
        assert!(origin_matches_host(
            "http://[::1]:7700/?tab=feed",
            "[::1]:7700"
        ));
        assert!(!origin_matches_host("null", "127.0.0.1:7700"));
        assert!(!origin_matches_host(
            "http://127.0.0.1:9999",
            "127.0.0.1:7700"
        ));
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
            &format!(
                "GET /api/status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
            ),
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
        assert!(
            mcp_bad_origin.starts_with("HTTP/1.1 403"),
            "{mcp_bad_origin}"
        );

        let _ = tx_done.send(());
        let _ = server_handle.await;
    }
}
