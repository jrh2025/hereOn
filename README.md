# HereOn（在場）｜完全無伺服器去中心化社群平台

> **裝置在場即同步・離場即不留痕跡**  
> **Zero-Server ・ On-Device Whitebox Recommender ・ Local-First SQLite ・ Pure P2P (`iroh`) ・ 手機獨立 App ＆ 電腦通用**
>
> 開源專案位置：<https://github.com/jrh2025/hereOn>（歡迎同好 Star、Issue 回報與 PR 共同成長）

**HereOn（在場）** 是一套拒絕集中式雲端壟斷、完全在裝置端運行的新世代點對點個人社群系統。每位使用者的裝置（電腦或 **Android 獨立手機 App**）本身即為獨立 P2P 節點，所有文字、超連結與影音資料皆留存於本機單一 SQLite 資料庫與媒體資料夾，並透過基於 Ed25519 公鑰撥號的 QUIC 點對點加密通道與好友及友圈公開探索即時互動。

---

## 文件導覽

* **使用手冊（新手／測試者必讀）**：[docs/USER_GUIDE.md](docs/USER_GUIDE.md)
* **軟體規格書（開發者／共同維護者）**：[docs/SPECIFICATION.md](docs/SPECIFICATION.md)
* **架構規劃報告（演進決策總覽）**：[《Hereon》 完全無伺服器去中心化社群平台：架構規劃報告.md](%E3%80%8AHereon%E3%80%8B%20%E5%AE%8C%E5%85%A8%E7%84%A1%E4%BC%BA%E6%9C%8D%E5%99%A8%E5%8E%BB%E4%B8%AD%E5%BF%83%E5%8C%96%E7%A4%BE%E7%BE%A4%E5%B9%B3%E5%8F%B0%EF%BC%9A%E6%9E%B6%E6%A7%8B%E8%A6%8F%E5%8A%83%E5%A0%B1%E5%91%8A.md)
* **Google Play 上架指南**：[docs/GOOGLE_PLAY_RELEASE.md](docs/GOOGLE_PLAY_RELEASE.md)
* **Google Play 上架衝刺與封閉測試工具包**：[docs/PLAY_LAUNCH_KIT.md](docs/PLAY_LAUNCH_KIT.md)
* **隱私權政策與資料刪除說明**：[docs/PRIVACY_POLICY.md](docs/PRIVACY_POLICY.md)
* **新手冷啟動解決方案規劃書**：[docs/COLD_START_STRATEGY.md](docs/COLD_START_STRATEGY.md)
* **推廣文案工具包與社群預判 QA**：[docs/PROMOTION_KIT.md](docs/PROMOTION_KIT.md)
* **參與貢獻指南（共同維護者必讀）**：[CONTRIBUTING.md](CONTRIBUTING.md)
* **安全性政策與漏洞通報**：[SECURITY.md](SECURITY.md)
* **版本更新日誌**：[CHANGELOG.md](CHANGELOG.md)

---

## 核心特性

1. **完全無伺服器（Zero-Server）**：沒有中央註冊伺服器、沒有雲端資料庫、不經由第三方託管或審查內容。
2. **本機白箱推薦演算法 × 純時間軸雙切換**：
   - 可隨時在動態牆一鍵切換 **「為你推薦（白箱本機）」** 與 **「純時間軸」**。
   - **推薦調音台**支援自訂興趣關鍵字、選擇內容偏好（均衡／影音優先／相片優先／純文字）與調整四維排序權重（關鍵字匹配、影音偏好、好友親密度、時間新鮮度）。
   - 本機瀏覽與影音互動學習（觀看影片、點開相片、搜尋、按讚、留言、減少推薦）**100% 留存於本機 SQLite**，絕不上傳雲端，每則推薦貼文均透明列出推薦理由標籤，並可一鍵清空學習紀錄。
   - 支援發文切換 **「僅限好友」** 或 **「公開探索（兩跳）」**，經由好友節點安全發現好友朋友圈的已驗簽公開貼文與影音。
3. **離線與快取雙模式可控**：
   - **嚴格即時模式（預設開啟）**：好友貼文與圖片僅暫存於執行期記憶體（RAM）；只要對方節點離線或斷線，系統立即從記憶體清除該好友動態，落實「離線即不可存取」。
   - **本機閱讀快取模式（可選）**：可手動開啟以支援離線瀏覽與本機 SQLite FTS5 全文檢索，且收到作者發出的 **簽章刪文墓碑（Signed Tombstone）** 時仍會自動抹除對應內容與媒體檔。
4. **密碼學身分、防竄改與無伺服器忘記密碼救援**：
   - 以 Ed25519 金鑰對取代帳號密碼，本機私鑰使用 **Argon2id + XChaCha20-Poly1305** 加密保護。
   - **多槽位離線忘記密碼救援機制**：支援建立身分時自動產生 24 碼「緊急救援碼（`HRN1-...`）」並可下載離線救援卡、可選設「安全提示問題與答案」及「密碼提示」、手機版支援「指紋／人臉辨識」重設密碼，並保留 `.hereon-backup` 備份還原與輸入 `RESET` 安全重置本機空間，在不依賴任何中央伺服器的前提下重設登入密碼並完整保留原公鑰、好友與貼文。
   - 所有貼文（含全部多媒體 SHA-256 雜湊）、留言、表情回饋與刪文墓碑皆附有 Ed25519 數位簽章，前端可直接展開檢視密碼學證明。
5. **手機獨立運行（免開電腦）與四國語言支援**：
   - **獨立 Android 原生 App（`mobile/android` + `crates/hereon-android`）**：透過 Rust JNI 將完整 P2P 節點與資料庫直接內嵌於手機前景服務，外出完全不需要電腦即可獨立發佈圖文影音、加好友與使用本機推薦演算法。
   - **電腦可攜節點 + 區網 PWA**：單一執行檔 `hereon-node` 內嵌 PWA 前端，並保留同區網 QR Code 配對模式供多裝置共享存取。
   - **全端四國語言（i18n）**：內建 **繁體中文（`zh-TW`）**、**English（`en`）**、**日本語（`ja`）** 與 **简体中文（`zh-CN`）** 即時切換，涵蓋前端介面、結構化白箱推薦理由與 Android 原生啟動頁／前景通知。
6. **一對一端到端私訊與本機安全護欄**：
   - 支援與好友點對點收發圖文影音私訊、已讀回報、單則刪除（發送方刪除可同步通知對方收回）與一鍵清空本機對話，並透過 `dm_tombstones` 防止重連同步復活。
   - 內建本機 HTTP 安全護欄：防 DNS Rebinding（`Host` 驗證）、防 CSRF（`Sec-Fetch-Site`、`Origin`、`Referer` 與 `X-HereOn-CSRF`）、`subtle` 常數時間 Token 比對，以及 `zeroize` 衍生金鑰與執行期私鑰記憶體自動清零。

---

## 專案架構

```text
HereOn/
├── Cargo.toml                        # Rust Workspace 設定
├── CONTRIBUTING.md                   # 參與貢獻與 PR 品質檢查指南
├── SECURITY.md                       # 安全性政策與漏洞私密通報說明
├── CHANGELOG.md                      # Keep a Changelog 版本異動紀錄
├── .github/
│   ├── ISSUE_TEMPLATE/               # Bug 回報與功能建議範本
│   ├── PULL_REQUEST_TEMPLATE.md      # PR 自檢範本
│   └── workflows/
│       ├── ci.yml                    # PR/週期品質檢查（fmt、Clippy、測試、Vitest、i18n、Android、稽核）
│       └── release.yml               # 跨平台執行檔與 Android APK 自動建置與發佈
├── crates/
│   ├── hereon-core/                  # 純 Rust 核心引擎（零 UI 依賴，可複用於原生 FFI）
│   │   └── src/
│   │       ├── crypto.rs             # Ed25519 簽章/驗簽、Argon2id + XChaCha20-Poly1305、常數時間比對與 zeroize 清零
│   │       ├── db/                   # 模組化 SQLite 儲存層（schema, identity, peers, posts, messages, recommender, backup）
│   │       ├── discovery.rs          # 零伺服器 UDP Multicast/Broadcast 區網自動探索（「附近在線的人」）
│   │       ├── feed.rs               # EphemeralStore 記憶體生命週期與純時間軸組合引擎
│   │       ├── models.rs             # 資料結構、好友邀請狀態、推薦興趣模型與 PeerTicket
│   │       ├── p2p/                  # 模組化 iroh 1.6.0 QUIC P2P 層（wire, sync, connection 與節點服務）
│   │       └── recommender.rs        # 本機白箱推薦引擎（繁中 N-gram／日文片假名與結構化理由計算）
│   ├── hereon-android/               # Rust JNI & C-ABI 橋接庫（供手機獨立內嵌運行）
│   └── hereon-node/                  # 單檔節點伺服器與嵌入式啟動庫（Axum + SSE + rust-embed）
│       └── src/
│           ├── api/                  # 模組化 REST API（dto, security, identity, messages, feed, peers, settings）
│           ├── assets.rs             # 內嵌編譯後的 web/dist
│           ├── lib.rs                # 嵌入式節點啟動介面（Desktop/Android 共用）
│           └── main.rs               # Desktop CLI 入口與優雅關閉
├── mobile/
│   └── android/                      # Android Kotlin/Gradle 獨立 App（四語 strings.xml、前景服務 + WebView + 電池優化引導）
├── web/                              # 響應式 PWA 前端（Vite + React + TypeScript + Tailwind + 四語 i18n + Vitest）
└── scripts/
    ├── check-i18n.mjs                # 四語字典／Android 字串／隱藏檔案按鈕與禁用原生彈窗檢查
    ├── demo-two-nodes.ps1            # Windows 本機雙節點實機 P2P 驗證腳本
    └── build-android.ps1             # Android NDK .so 編譯與 APK 打包腳本
```

---

## 直接下載安裝（GitHub Releases）

一般使用者無需任何開發環境，可直接前往 [**GitHub Releases 最新發佈頁**](https://github.com/jrh2025/hereOn/releases/latest) 下載對應裝置的獨立安裝檔：

| 適用裝置 | 檔案名稱 | 使用方式 |
| --- | --- | --- |
| **Android 手機 (arm64)** | `Hereon-android-arm64.apk` | 下載至手機點擊安裝即可獨立使用（完全免開電腦） |
| **Windows (x86_64)** | `Hereon-windows-x86_64.exe` | 免安裝單一執行檔，雙擊啟動後自動開啟 `http://127.0.0.1:7700` |
| **macOS (Apple Silicon)** | `Hereon-macos-arm64.tar.gz` | 解壓縮後執行 `./hereon-node` |
| **Linux (x86_64)** | `Hereon-linux-x86_64.tar.gz` | 解壓縮後執行 `./hereon-node` |
| **雜湊校驗清單** | `SHA256SUMS.txt` | 用於核對各下載檔案之 SHA-256 完整性 |

---

## 快速建置與啟動

### 1. 建置前端 PWA 與後端單檔執行檔

```powershell
# 1. 建置響應式前端
cd web
npm install
npm run build
cd ..

# 2. 編譯單檔可攜執行檔（若處於有代理憑證環境請設定 CARGO_HTTP_CAINFO）
cargo build --release -p hereon-node
```

產出之單一執行檔位於 `target/release/hereon-node.exe`（Windows）或 `target/release/hereon-node`。

### 2. 啟動節點（電腦＋手機使用）

```powershell
.\target\release\hereon-node.exe
```

* 電腦會自動開啟 `http://127.0.0.1:7700`。
* 若要讓**手機與電腦流暢共用**：進入電腦版「設定」→「手機流暢連線配對（同區網 PWA）」，使用手機相機掃描該專屬配對 QR Code，即可在同一 Wi-Fi 內免安裝 APK 直接開啟，並支援手機「加到主畫面」以 PWA 模式全螢幕操作。

### 3. 手機使用者安裝獨立 Android App（完全免電腦運行，推薦方式）

HereOn 以手機優先為核心設計，一般使用者無須電腦即可在 Android 手機獨立建站、與好友直連或體驗本機白箱推薦：

1. 取得獨立安裝檔 `dist\Hereon-android-arm64.apk`（或從 [**GitHub Releases**](https://github.com/jrh2025/hereOn/releases/latest) 直接下載 `Hereon-android-arm64.apk`）。
2. 傳送至 Android 手機點擊安裝（若系統提示「來自未知來源的應用程式」，授權允許該來源安裝即可）。
3. 開啟桌面橘底白盾 **HereOn** 圖示，輸入想顯示的暱稱與私鑰保護密碼後即可立刻使用；前往「好友」頁即可透過「一鍵分享給好友」傳送名片或掃描對方的 QR Code。

#### 本機重新打包 APK（開發者／進階使用者）

* **本機一鍵編譯與打包 APK**（需 JDK 17、Android SDK/NDK、`cargo-ndk` 與 `aarch64-linux-android` 目標）：

```powershell
powershell -ExecutionPolicy Bypass -File .\scripts\build-android.ps1
```

完成後會在 `dist\Hereon-android-arm64.apk` 產出可直接安裝於實機的 APK；推送程式碼至 GitHub 亦會由 `.github/workflows/release.yml` 自動建置。

---

## AI 助手操作介面（MCP / REST API / WebMCP / Deep Link）

HereOn 內建完整的 AI 代理控制介面，讓外部 AI 助手可在使用者授權下幫忙讀動態、發文、互動、管理興趣與加好友：

* **MCP (Model Context Protocol over HTTP JSON-RPC 2.0)**：`POST http://127.0.0.1:<port>/api/ai/mcp`（支援 `initialize`、`tools/list`、`tools/call`，可在 App「設定 → 讓 AI 助手幫你操作 HereOn」一鍵複製完整 MCP 設定與安全金鑰）。
* **REST Tool API**：`GET /api/ai/tools`（工具清單 JSON Schema）、`POST /api/ai/call`（執行指定工具）、`GET /api/ai/config`（檢視設定與最近操作紀錄）。
* **網頁與 Android Deep Link**：前端註冊 `window.HereonAI` 並支援瀏覽器 `navigator.modelContext` (WebMCP)；Android 支援 `hereon://add?ticket=...`（點擊邀請連結開啟加好友）與 `hereon://open?tab=feed|peers|search|settings`。

---

## 本機雙節點 P2P 實測

執行內附腳本可於本機同時啟動兩個獨立節點（Port `7701` 與 `7702`）：

```powershell
.\scripts\demo-two-nodes.ps1
```

---

## 測試與驗證

```powershell
# 前端型別、Vitest 單元測試、建置與四語完整性檢查
cd web; npx tsc --noEmit; npm run test; npm run build; cd ..
node scripts/check-i18n.mjs

# Rust 格式、嚴格 Clippy 與完整測試
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace -- --nocapture
```

測試涵蓋：Argon2id/XChaCha20-Poly1305 金鑰保護與 `zeroize` 記憶體清零、`subtle` 常數時間 Token 比對、本機 API 防 DNS Rebinding 與 CSRF 中介層驗證、貼文與多媒體雜湊防竄改驗證、繁體中文 FTS5 Trigram 全文檢索、私訊刪除墓碑防同步復活與清空對話、多對多分圈與透明規則、`.hereon-backup` 加密備份與還原，以及**雙 `iroh::Endpoint` 真實 QUIC P2P 連線同步、嚴格模式離線清空與簽章刪文墓碑測試**。
