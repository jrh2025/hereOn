//! `hereon-node`：Hereon 完全無伺服器去中心化社群平台桌面單檔節點執行程式。

use clap::Parser;
use hereon_node::{NodeConfig, start_embedded_node};
use std::path::PathBuf;
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
#[command(
    name = "hereon-node",
    version,
    about = "HereOn 完全無伺服器去中心化社群平台（單檔可攜節點＋內嵌響應式 PWA）"
)]
struct Cli {
    /// 本機 HTTP 介面監聽連接埠（供電腦與區網手機瀏覽器開啟）。
    #[arg(long, default_value_t = 7700)]
    port: u16,

    /// HTTP 監聽位址（預設 0.0.0.0 以便同 Wi-Fi 手機連線；設為 127.0.0.1 可限制僅本機開啟）。
    #[arg(long, default_value = "0.0.0.0")]
    host: String,

    /// 本機資料目錄（存放單檔 hereon.db、media/ 與 peer_cache/）。
    #[arg(long, default_value = "./data")]
    data_dir: PathBuf,

    /// 啟動後不自動開啟系統預設瀏覽器。
    #[arg(long, default_value_t = false)]
    no_open: bool,

    /// 強制僅使用 P2P 直連模式（停用公開中繼伺服器）。
    #[arg(long, default_value_t = false)]
    direct_only: bool,
}

#[tokio::main]
async fn main() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("hereon_node=info,hereon_core=info,warn"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let cli = Cli::parse();
    let handle = start_embedded_node(NodeConfig {
        host: cli.host,
        port: cli.port,
        data_dir: cli.data_dir.clone(),
        direct_only: cli.direct_only,
        mobile_defaults: false,
    })
    .await
    .expect("啟動 Hereon 節點失敗");

    let local_url = format!("http://127.0.0.1:{}", handle.port);

    println!("============================================================");
    println!("  HereOn 無伺服器去中心化社群節點已啟動");
    println!("  資料目錄：{}", cli.data_dir.display());
    println!("  電腦開啟：{local_url}");
    if let Some(ref lan) = handle.lan_url {
        println!("  手機配對：{lan}");
        println!("  （同區網手機可用瀏覽器開啟上方配對網址，或進設定頁掃描 QR Code）");
    }
    println!("============================================================");

    if !cli.no_open {
        let open_url = local_url.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(350));
            let _ = open::that(open_url);
        });
    }

    let _ = tokio::signal::ctrl_c().await;
    println!("\n正在優雅關閉 HereOn 節點與 P2P 連線…");
    handle.shutdown().await;
}
