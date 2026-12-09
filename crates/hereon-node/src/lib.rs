//! `hereon-node` 嵌入式核心函式庫：可供桌面執行檔與手機原生 App（Android/iOS）共同啟動與管理本機節點。

pub mod ai_mcp;
pub mod api;
pub mod assets;

use api::{AppState, build_lan_url, build_router, generate_pair_token};
use hereon_core::{EphemeralStore, LocalStore};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{RwLock, broadcast, oneshot};

/// 啟動 Hereon 節點所需之組態。
#[derive(Debug, Clone)]
pub struct NodeConfig {
    /// HTTP 監聽位址（手機內嵌時建議設 `127.0.0.1`，桌面可設 `0.0.0.0` 供區網連線）。
    pub host: String,
    /// HTTP 監聽連接埠（設為 `0` 代表由系統自動分配可用連接埠）。
    pub port: u16,
    /// 本機 SQLite 與多媒體資料目錄。
    pub data_dir: PathBuf,
    /// 強制停用公開中繼伺服器（僅直連模式）。
    pub direct_only: bool,
    /// 行動端首次啟動自動開啟本機保存動態，避免手機切換背景後看不到朋友貼文。
    pub mobile_defaults: bool,
}

/// 運行中節點之控制柄（含實際綁定連接埠與優雅關閉控制）。
pub struct RunningNodeHandle {
    pub port: u16,
    pub lan_url: Option<String>,
    state: AppState,
    shutdown_tx: Option<oneshot::Sender<()>>,
}

impl RunningNodeHandle {
    /// 優雅停止 HTTP 伺服器、P2P `iroh` 節點與區網探索。
    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(rt) = self.state.runtime.write().await.take() {
            rt.p2p.shutdown().await;
        }
    }

    /// 通知節點手機網路環境改變或回到前景，立即重連離線好友。
    pub async fn notify_network_changed(&self) {
        let p2p_opt = {
            let guard = self.state.runtime.read().await;
            guard.as_ref().map(|rt| Arc::clone(&rt.p2p))
        };
        if let Some(p2p) = p2p_opt {
            p2p.trigger_reconnect_all().await;
        }
    }
}

/// 在目前 Tokio Runtime 中啟動完整 Hereon 節點（HTTP/SSE + PWA + SQLite + P2P）。
pub async fn start_embedded_node(config: NodeConfig) -> Result<RunningNodeHandle, String> {
    let store = Arc::new(
        LocalStore::open(&config.data_dir)
            .map_err(|e| format!("無法開啟或初始化本機 SQLite 資料目錄：{e}"))?,
    );
    if config.mobile_defaults {
        let _ = store.ensure_mobile_defaults();
    }
    let lan_enabled = config.host != "127.0.0.1"
        && config.host != "::1"
        && config.host != "localhost";
    let pair_token = generate_pair_token();
    let (event_tx, _) = broadcast::channel(128);

    let bind_addr: SocketAddr = format!("{}:{}", config.host, config.port)
        .parse()
        .map_err(|e| format!("無效的監聽位址或連接埠：{e}"))?;
    let listener = tokio::net::TcpListener::bind(bind_addr)
        .await
        .map_err(|e| format!("無法綁定本機 HTTP 連接埠：{e}"))?;
    let actual_port = listener
        .local_addr()
        .map_err(|e| format!("無法讀取綁定連接埠：{e}"))?
        .port();

    let state = AppState {
        data_dir: config.data_dir,
        store: Arc::new(RwLock::new(store)),
        ephemeral: Arc::new(RwLock::new(EphemeralStore::new())),
        runtime: Arc::new(RwLock::new(None)),
        event_tx,
        pair_token: Arc::new(RwLock::new(pair_token.clone())),
        port: actual_port,
        lan_enabled,
        force_direct_only: config.direct_only,
        ai_logs: Arc::new(RwLock::new(Vec::new())),
        recovery_throttle: Arc::new(RwLock::new((0, None))),
    };

    let lan_url = build_lan_url(actual_port, &pair_token, lan_enabled);
    let app = build_router(state.clone());
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();

    tokio::spawn(async move {
        let server = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            let _ = shutdown_rx.await;
        });

        if let Err(err) = server.await {
            tracing::error!("HTTP 伺服器異常結束：{err}");
        }
    });

    Ok(RunningNodeHandle {
        port: actual_port,
        lan_url,
        state,
        shutdown_tx: Some(shutdown_tx),
    })
}
