# 參與 HereOn 貢獻指南（Contributing）

感謝你對 **HereOn（在場）** 有興趣。這個專案希望打造一套真正不需要中央伺服器、演算法透明、資料完全留在自己裝置上的個人點對點社群軟體。無論你是想修一個錯字、補強多國語言翻譯、寫測試、改善行動端體驗，還是參與 Rust 核心開發，都非常歡迎。

---

## 核心設計原則

提交程式碼或功能建議前，請先確認改動符合以下幾個基本原則：

1. **無伺服器（Zero-Server）**：不能要求使用者註冊中央帳號、連接中央資料庫或把私人資料上傳到第三方託管主機。
2. **本機優先與離場原則**：好友資料交換仰賴裝置在場加密直連（或 `iroh` 安全中繼），且必須尊重預設「嚴格即時模式（離線清空）」與簽章刪文／私訊墓碑。
3. **演算法透明（Whitebox）**：任何推薦或排序調整，都必須在本機計算，且能在介面清楚告訴使用者「為什麼看到這則動態」。
4. **誠實的隱私邊界**：不引入任何第三方遙測（Telemetry）、跨站追蹤或隱蔽網路請求。

---

## 專案模組導覽

```text
HereOn/
├── crates/
│   ├── hereon-core/src/           # 純 Rust 核心引擎
│   │   ├── crypto.rs              # Ed25519 簽章、Argon2id + XChaCha20-Poly1305、zeroize / subtle
│   │   ├── db/                    # SQLite 儲存層（schema, identity, peers, posts, messages, recommender, backup）
│   │   ├── p2p/                   # iroh QUIC P2P 層（wire, sync, connection）
│   │   ├── discovery.rs           # 區網 UDP 自動探索
│   │   ├── feed.rs                # EphemeralStore 記憶體生命週期與時間軸
│   │   ├── models.rs              # 共用資料結構
│   │   └── recommender.rs         # 本機白箱推薦演算法
│   ├── hereon-node/src/           # 節點伺服器與嵌入式啟動入口（桌面 / 手機共用）
│   │   ├── api/                   # REST API（dto, security, identity, messages, feed, peers, settings）
│   │   ├── ai_mcp.rs              # MCP JSON-RPC 2.0 介面
│   │   └── assets.rs              # rust-embed 內嵌 web/dist
│   └── hereon-android/            # Rust JNI 與 C-ABI 橋接庫
├── mobile/android/                # Android 原生殼層（Kotlin 前景服務、WebView、電池優化與指紋驗證）
├── web/src/                       # React 19 + TypeScript + Tailwind PWA 前端
│   ├── components/                # UI 元件（含 settings/ 與自訂 ConfirmDialog）
│   ├── hooks/                     # 自訂 React Hooks（如 useNodeEvents.ts）
│   ├── i18n/                      # 四國語言字典（zh-TW, en, ja, zh-CN）
│   └── __tests__/                 # Vitest 前端核心單元測試
└── scripts/
    └── check-i18n.mjs             # 四語字典／Android 字串／UI 護欄自動化檢查
```

---

## 開發環境需求

- **Rust**：Stable 工具鏈（含 `rustfmt` 與 `clippy`）
- **Node.js**：`v22+`（含 `npm`）
- **Android 開發（有修改 Kotlin / Gradle / JNI 時才需要）**：JDK 17、Android SDK 36、`cargo-ndk` 與 `aarch64-linux-android` target

---

## 本機開發流程

1. **啟動前端開發與編譯**：
   ```powershell
   cd web
   npm install
   npm run build
   ```
   > 提醒：`hereon-node` 會透過 `rust-embed` 直接將 `web/dist` 打包進執行檔，因此修改前端程式碼後必須先執行 `npm run build`，再執行 Rust 編譯或測試。

2. **執行桌面版節點**：
   ```powershell
   cargo run -p hereon-node
   ```

3. **本機雙節點實測 P2P 同步**：
   ```powershell
   powershell -ExecutionPolicy Bypass -File .\scripts\demo-two-nodes.ps1
   ```

---

## 提交 PR 前的品質檢查清單

專案的 GitHub Actions CI（[ci.yml](.github/workflows/ci.yml)）會在每次 PR 執行完整檢查，建議你在本機先跑過一次：

```powershell
# 1. 前端型別、Vitest 單元測試與建置
cd web
npx tsc --noEmit
npm run test
npm run build
cd ..

# 2. 四語完整性與 UI 護欄檢查
node scripts/check-i18n.mjs

# 3. Rust 格式、Clippy 嚴格檢查與全工作區測試
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

若有修改 `mobile/android`：
```powershell
cd mobile/android
.\gradlew.bat :app:compileDebugKotlin --no-daemon
```

---

## 多國語言（i18n）與前端開發規範

1. **四語同步義務**：任何使用者看得到的文字，都必須同步補齊以下 4 份字典的鍵值與 `{變數}` 佔位符：
   - `web/src/i18n/locales/zh-TW.ts`
   - `web/src/i18n/locales/en.ts`
   - `web/src/i18n/locales/ja.ts`
   - `web/src/i18n/locales/zh-CN.ts`
   若涉及 Android 原生啟動頁或系統通知文案，也請同步更新 4 份 `mobile/android/app/src/main/res/values*/strings.xml`。
2. **禁止使用瀏覽器原生彈窗**：前端請勿直接呼叫瀏覽器原生確認或警告對話框（`check-i18n.mjs` 會自動攔截），請統一使用 `useConfirm()`（`ConfirmDialog.tsx`）或應用程式內 Toast 提示，以確保手機 WebView 與四語文案體驗一致。
3. **檔案選取按鈕**：所有 `<input type="file">` 均須加上 `hidden` 類別，改以翻譯後的多國語自訂按鈕觸發。
4. **打包體積留意**：避免將大型第三方套件直接納入初始 bundle，視需要利用 `React.lazy()` 或 `vite.config.ts` 的 `manualChunks` 維持首頁載入輕量。
5. **程式碼註解語言**：專案內的程式碼註解與說明文件請維持使用 **繁體中文**。

---

## 分支與 Commit 建議

- 從最新主幹分支開出功能分支（例如 `feat/search-filter`、`fix/p2p-reconnect`、`docs/update-guide`）。
- 建議採簡潔明確的 [Conventional Commits](https://www.conventionalcommits.org/) 標題格式（例如 `feat:`、`fix:`、`refactor:`、`docs:`、`test:`、`ci:`、`chore:`）。
- 每個 PR 盡量聚焦單一主題，並在 PR 描述中說明測試方式與變更動機。
