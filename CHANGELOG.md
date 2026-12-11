# 版本更新日誌（CHANGELOG）

本專案採用 [Keep a Changelog](https://keepachangelog.com/zh-TW/1.1.0/) 規範與 [語意化版本控制（SemVer）](https://semver.org/lang/zh-TW/) 紀錄主要變動。

---

## [Unreleased]

---

## [0.3.0] - 2026-12-11

### 新增（Added）
- **自訂四語確認彈窗（`ConfirmDialog` / `useConfirm`）**：全面取代所有瀏覽器原生確認對話框，提升電腦與 Android WebView 的操作一致性與多國語言覆蓋率。
- **Android Release 正式簽章與電池優化引導**：
  - `mobile/android/app/build.gradle.kts` 支援讀取 `HEREON_KEYSTORE_*` 環境變數自動進行 Release 簽章；`.github/workflows/release.yml` 支援偵測 Repository Secrets 輸出正式簽章 APK，未設定時安全回退 Debug 簽章。
  - 新增 Android `IgnoreBatteryOptimizations` 狀態偵測與設定導引卡片（含四語文案），協助背景 P2P 節點穩定在線。
- **前端單元測試與開源協作基建**：
  - 於 `web/` 導入 Vitest 單元測試框架，針對 `i18n` 工具、多媒體處理 `mediaUtils` 與 API 用戶端安全標頭新增測試套件。
  - 補齊 [CONTRIBUTING.md](CONTRIBUTING.md)、[SECURITY.md](SECURITY.md)、Issue / PR 範本與 `scripts/check-i18n.mjs` 原生彈窗防護掃描。

### 變更（Changed）
- **前端 Code Splitting 與打包最佳化**：調整 `vite.config.ts` 的 `manualChunks` 並將主要分頁與彈窗改為 `React.lazy()` + `Suspense` 延遲載入，消除建置階段的超過 500 kB chunk 警告。
- **核心與節點模組化重構（無公開 API 破壞）**：
  - 將 `crates/hereon-core/src/db.rs` 依領域拆分為 `db/`（`mod`、`schema`、`identity`、`peers`、`posts`、`messages`、`recommender`、`backup` 共 8 個子模組）。
  - 將 `crates/hereon-core/src/p2p.rs` 拆分為 `p2p/`（`mod`、`wire`、`sync`、`connection` 共 4 個子模組）。
  - 將 `crates/hereon-node/src/api.rs` 依路由責任拆分為 `api/`（`mod`、`dto`、`security`、`identity`、`messages`、`feed`、`peers`、`settings` 共 8 個子模組）。
  - 從 `App.tsx` 抽離 `web/src/hooks/useNodeEvents.ts`，並從 `SettingsPanel.tsx` 抽離 `RecoverySettingsCard.tsx` 與 `BackupMigrationCard.tsx`。
- **CI 與格式規範強化**：`.github/workflows/ci.yml` 新增 `cargo fmt --all -- --check`、前端 `npm run test`、`android-check` 編譯驗證與每週定期 `security-audit`（`cargo audit` / `npm audit`）。

---

## [0.2.0] - 2026-12-10

### 新增（Added）
- **四國語言完整介面與原生多語資源**：支援繁體中文（`zh-TW`）、English（`en`）、日本語（`ja`）與简体中文（`zh-CN`），涵蓋前端 UI、結構化白箱推薦理由、後端錯誤訊息對照與 Android 四語 `strings.xml`。
- **一對一私訊刪除與清空對話**：支援單則私訊刪除（發送方刪除可同步通知對方收回）、一鍵清空本機對話，以及 `dm_tombstones` 防重連同步復活機制與單元測試。
- **自動化 PR 品質護欄 CI**：新增 `.github/workflows/ci.yml`，執行 TypeScript 型別檢查、`scripts/check-i18n.mjs`、嚴格 `cargo clippy --workspace --all-targets -- -D warnings` 與 `cargo test --workspace`。

### 安全性補強（Security）
- **本機 HTTP API 安全護欄**：新增 `Host` 標頭檢查防範 DNS Rebinding，並於變更狀態請求驗證 `Sec-Fetch-Site`、`Origin` / `Referer` 與 `X-HereOn-CSRF` 標頭。
- **密碼學記憶體與比較強化**：使用 `subtle` 執行常數時間 Token／救援碼比對，並以 `zeroize` 在離開作用域後自動清零衍生金鑰與執行期私鑰。

---

## [0.1.0] - 2026-12-09

### 新增（Added）
- 完成 **HereOn（在場）** 首個完整跨平台版本（Rust Workspace `hereon-core` / `hereon-node` / `hereon-android`、React 19 PWA 與 Android 獨立前景服務 App）。
- 支援完全無伺服器 `iroh` P2P 加密同步、好友分圈與兩跳公開探索、本機白箱推薦演算法、繁體中文 SQLite FTS5 全文檢索、一鍵 `.hereon-backup` 加密備份還原。
- 新增多槽位離線忘記密碼救援機制（`HRN1-...` 緊急救援碼與離線救援卡、安全提示問題、手機生物辨識重設與安全重置空間）。
- 建立 `.github/workflows/release.yml` 自動建置 Windows / macOS / Linux 可攜單檔與 Android APK，並附軟體規格書、使用手冊與推廣文案工具包。
