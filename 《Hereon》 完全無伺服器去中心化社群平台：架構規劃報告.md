# **《HereOn（在場）》完全無伺服器去中心化社群平台：架構規劃報告**

> **版本狀態**：已對齊現行 `v0.1.0` 實作架構  
> **專案原始碼**：<https://github.com/jrh2025/hereOn>（MIT License）  
> **延伸閱讀**：[軟體規格書（docs/SPECIFICATION.md）](./docs/SPECIFICATION.md) ・ [使用手冊（docs/USER_GUIDE.md）](./docs/USER_GUIDE.md) ・ [推廣文案與社群 QA（docs/PROMOTION_KIT.md）](./docs/PROMOTION_KIT.md)

---

## **一、 專案願景、命名哲學與核心主張**

### **1.1 命名哲學：「HereOn（在場）」**

**HereOn** 取義自中文 **「在場」**，用來詮釋整套系統最核心的資料與互動哲學：**「裝置在場即同步、離場即不留痕跡」**。

在傳統集中式社群媒體（如 Facebook、Instagram、Threads 等）中，使用者的貼文、相片、人際關係與瀏覽行為會被長期集中保存在商業公司的雲端資料庫中，進而成為演算法操縱觸及率、情緒煽動與跨站廣告追蹤的燃料。**HereOn（在場）** 將每位使用者的手機或電腦本身視為獨立節點，只有在雙方裝置同時在線「在場」時直接透過端對端加密通道交換動態；當對方離線「離場」，在預設嚴格模式下，記憶體中的暫存動態即刻清空，不留平台副本。

### **1.2 五大核心架構主張**

1. **完全無伺服器（Zero-Server）**：沒有中央註冊伺服器、沒有雲端貼文資料庫，也不依賴第三方機構託管、轉賣或審查內容。
2. **純時間軸 × 本機白箱推薦雙切換**：動態牆可在「最新動態（嚴格時間順序）」與「為你推薦（本機白箱演算法）」之間一鍵切換；所有推薦運算與學習訊號 **100% 留存於本機 SQLite**，絕不上傳雲端。
3. **可控的離線清除與簽章刪文墓碑**：桌面端預設啟用 **嚴格即時模式**（好友離線即抹除 RAM 暫存）；手機端則為因應背景切換預設啟用 **本機閱讀快取**，兩端皆可隨時自由切換並一鍵清空快取，且收到作者發出的 **簽章刪文／刪留言墓碑** 時皆會同步抹除對應內容與媒體檔。
4. **密碼學身分與無伺服器忘記密碼救援**：以 Ed25519 非對稱金鑰取代帳號密碼，本機私鑰以 Argon2id + XChaCha20-Poly1305 保護，並透過多槽位離線救援（24 碼緊急救援碼、安全提示問題、手機生物辨識與 `.hereon-backup` 加密備份）解決無伺服器環境下忘記密碼的問題。
5. **手機獨立運行與電腦通用**：透過共用純 Rust 核心，提供 **Android 獨立原生 App（免開電腦即可運行）** 與 **Windows / macOS / Linux 單檔可攜執行檔（內嵌 PWA 與同區網 QR Code 手機配對）**。

---

## **二、 破除黑箱演算法：純時間軸與本機白箱推薦並存**

傳統社群平台的核心矛盾，在於「平台演算法的商業目標（停留時間與廣告變現）」與「使用者的真實需求（看到在意的朋友、自己決定看什麼）」互相衝突。**HereOn（在場）** 並非單純退回原始的純文字時間流，而是將排序與過濾主控權完整移回裝置端：

* **最新動態（純時間軸模式）**：所有已核准好友的貼文嚴格依照 `created_at` 由新到舊排序，沒有任何隱藏加權或流量降權，只要對方在線同步，內容就能完整呈現。
* **為你推薦（本機白箱演算法）**：
  * **透明公式與理由揭露**：依時間新鮮度、關鍵字／話題標籤匹配、媒體類型偏好、好友互動親密度與明確「減少推薦」懲罰在本機即時算分，並在每則貼文公開列出推薦理由（例如「符合自訂興趣『攝影』」、「常互動好友」、「好友圈公開探索」）。
  * **推薦調音台**：使用者可直接增減自訂興趣關鍵字、選擇內容偏好（均衡／影音優先／相片優先／純文字）、拖曳調整四維權重拉桿，並隨時檢視或一鍵清空本機學習紀錄。
  * **繁體中文 N-gram、英文與日文片假名關鍵字萃取**：本機針對貼文內文、標籤與連結標題進行 2～3 字繁中滑動詞元切分、英文詞彙與日文片假名詞組萃取，去除內建停用字後存入本機 `user_interests` 表，並輸出結構化推薦理由（`RecommendationReasonItem`）以支援四國語言精確渲染。
* **使用者自訂分圈（Custom Circles）與透明篩選規則**：支援一位好友歸屬多個分圈（例如「家人」、「摯友」、「同好」），並可建立本機過濾規則（關鍵字靜音、關鍵字置頂、只看含媒體貼文）。被規則隱藏的貼文數量會透過 `filtered_out_count` 誠實告知使用者，並支援一鍵暫時停用規則。
* **無跨站追蹤**：系統不收集任何外部行為側寫，也不會將停留時間或點擊訊號傳送給任何好友或遠端節點。

---

## **三、 技術路線與架構演進決策**

在從早期概念草案演進至現行 `v0.1.0` 實作的過程中，專案確立了以下三項關鍵技術路線決策：

### **3.1 排除聯邦式伺服器架構（ActivityPub）**

Mastodon、Friendica 等基於 ActivityPub 的聯邦式框架雖能分散風險，但本質仍屬於「多伺服器託管」：依然需要租用主機、承擔維運與儲存費用，且一般使用者仍受限於所屬實例管理員的審查與關站風險。HereOn 選擇 **Pure P2P（純點對點）**，讓終端裝置直接成為節點。

### **3.2 從早期原型選項演進至現行定案技術棧**

| 技術層面 | 早期規劃草案評估方向 | 現行 `v0.1.0` 定案架構與考量原因 |
| :--- | :--- | :--- |
| **點對點傳輸層** | WebRTC DataChannel 搭配去中心化尋址 | 定案採用 **`iroh 1.6.0`（QUIC + TLS 1.3）**：直接以 32-byte Ed25519 公鑰取代 IP 撥號，原生支援行動裝置在 Wi-Fi 與 4G/5G 間切換、UDP 打洞及無狀態加密中繼回退，大幅降低跨網連線失敗率 |
| **桌面端與跨平台介面** | 純 Rust 即時模式 GUI（桌面視窗框架） | 定案採用 **`hereon-node`（Axum + SSE + `rust-embed`）內嵌 React 19 PWA**：一套響應式網頁介面同時服務桌面瀏覽器、同區網手機 PWA 配對，以及 Android WebView 獨立 App，大幅減少雙端 UI 維護成本 |
| **行動端離線體驗** | 嚴格套用「離線即不可存取」 | **桌面／行動分流預設**：桌面端維持預設 `strict_ephemeral_mode = true`；Android 端考量使用者頻繁切換 App 與系統省電策略，首次啟動透過 `ensure_mobile_defaults()` 預設開啟 `cache_peer_posts = true`，並完整保留簽章刪文墓碑與一鍵清除機制 |

---

## **四、 Rust 技術棧選型與 Cargo Workspace 系統架構**

### **4.1 採用 Rust 作為核心引擎的工程優勢**

* **低功耗背景常駐**：無垃圾回收（GC）停頓，記憶體與 CPU 佔用極低，適合桌面與手機前景服務長期維持 QUIC 連線。
* **單檔靜態可攜交付**：結合 `rusqlite`（`bundled` 特性）與 `rust-embed`，將 SQLite 引擎、P2P 網路堆疊與編譯後的前端 PWA 資產打包進單一可執行檔，使用者無須安裝任何資料庫或執行環境。
* **記憶體安全與核心跨平台複用**：所有網路封包解析、數位簽章與資料庫讀寫皆封裝於純 Rust 的 `hereon-core`，再透過 `hereon-node` 同時驅動桌面執行檔與 `hereon-android`（JNI / 預留 iOS C-ABI）。

### **4.2 核心依賴版本一覽（對齊現行 `Cargo.toml` 與 `web/package.json`）**

* **本機資料庫**：`rusqlite 0.43.0`（`bundled` 靜態編譯 SQLite、WAL、FTS5 `trigram`）
* **密碼學與安全保護**：`ed25519-dalek 3.0.0`、`getrandom 0.4.4`、`argon2 0.6.0`、`chacha20poly1305 0.11.0`（XChaCha20-Poly1305）、`sha2 0.10`
* **點對點與區網探索**：`iroh 1.6.0`、`socket2 0.6`、`local-ip-address 0.6.15`
* **本機 HTTP/SSE 伺服器與包裝**：`axum 0.8.9`、`tokio 1.54.1`、`tower-http 0.6`、`rust-embed 8.14.0`、`qrcode 0.15.0`、`zip 9.9.0`
* **行動端 FFI 與原生殼層**：`jni 0.22.4`（Rust `hereon-android`）+ Kotlin / Android SDK 36 / NDK 27（`arm64-v8a`，API 24+）
* **響應式 PWA 前端**：React `19.1.0` + TypeScript `5.8` + Vite `6.3` + Tailwind CSS `4.1` + `lucide-react` + `jsqr`

### **4.3 現行系統分層與 Cargo Workspace 目錄結構**

```mermaid
flowchart TD
    Web["web (React 19 + TypeScript + Tailwind PWA)"]
    Android["mobile/android (Kotlin 前景服務 + WebView + 生物辨識)"]
    Bridge["crates/hereon-android (JNI + 通用 C-ABI 橋接)"]
    Node["crates/hereon-node (Axum HTTP/SSE + rust-embed + AI MCP)"]
    Core["crates/hereon-core (SQLite/FTS5 + Ed25519 + iroh P2P + 白箱推薦)"]

    Web -->|"REST API / SSE (/api/*)"| Node
    Android -->|"JNI startNode / stopNode / notifyNetworkChanged"| Bridge
    Android -->|"WebView 載入 http://127.0.0.1:port"| Node
    Bridge -->|"啟動嵌入式節點"| Node
    Node -->|"呼叫核心引擎"| Core
```

```text
HereOn/
├── Cargo.toml                        # Workspace 設定（hereon-core, hereon-node, hereon-android）
├── .github/workflows/
│   ├── ci.yml                        # PR 自動化品質檢查（tsc、i18n 檢查、Clippy -D warnings、測試）
│   └── release.yml                   # 跨平台執行檔與 Android APK 自動建置與發佈
├── crates/
│   ├── hereon-core/src/              # 純 Rust 核心引擎（零 UI 依賴）
│   │   ├── models.rs                 # 資料模型、PeerTicket、關係狀態、ProfileDetails 遮罩
│   │   ├── crypto.rs                 # Ed25519 簽章/驗簽、Argon2id + XChaCha20-Poly1305、常數時間比對與 zeroize 清零
│   │   ├── db.rs                     # LocalStore（21 張 SQLite 表、FTS5、私訊墓碑、媒體分離、.hereon-backup）
│   │   ├── feed.rs                   # EphemeralStore 記憶體生命週期、純時間軸與多條件搜尋
│   │   ├── recommender.rs            # 本機白箱推薦引擎與繁中／英文／片假名關鍵字萃取
│   │   ├── p2p.rs                    # iroh 1.6.0 QUIC 節點、雙向邀請、二跳探索、私訊與刪除墓碑同步
│   │   ├── discovery.rs              # UDP 47790 Multicast/Broadcast 區網自動探索
│   │   └── error.rs                  # 統一錯誤型別 HereonError
│   ├── hereon-node/src/              # 本機節點伺服器與單檔執行檔
│   │   ├── lib.rs                    # NodeConfig、RunningNodeHandle、start_embedded_node
│   │   ├── api.rs                    # HTTP REST、防 DNS Rebinding / CSRF 護欄、SSE 與區網配對驗證
│   │   ├── ai_mcp.rs                 # 本機 MCP JSON-RPC 2.0、REST Tool API 與透明日誌
│   │   ├── assets.rs                 # rust-embed 內嵌 web/dist
│   │   └── main.rs                   # 桌面端 CLI 入口
│   └── hereon-android/src/lib.rs     # Android JNI 入口與預留 iOS 通用 C-ABI
├── mobile/android/                   # Android Kotlin App（四語 strings.xml、MainActivity + HereonNodeService）
├── web/src/                          # React PWA 前端（含四語 i18n/、aiBridge.ts、mobileBridge.ts 與各元件）
├── docs/                             # 軟體規格書、使用手冊與推廣工具包
└── scripts/                          # check-i18n.mjs、demo-two-nodes.ps1、build-android.ps1
```

---

## **五、 本機資料架構、密碼學與 P2P 傳輸設計**

### **5.1 單檔 SQLite 資料庫與分離式多媒體儲存**

本機持久化資料統一存放於資料目錄（桌面端預設 `./data`，Android 為 `filesDir/hereon_data`），包含單檔資料庫 `hereon.db`（啟用 `WAL`、`foreign_keys = ON` 與 `busy_timeout = 5000`）以及分離存放大型二進位檔案的 `media/` 與 `peer_cache/` 目錄。資料庫內建 **21 張表**（含 FTS5 虛擬表），完整涵蓋以下領域（詳細欄位定義請見 [docs/SPECIFICATION.md](./docs/SPECIFICATION.md)）：

* **身分與設定**：`local_identity`（單列身分與多槽位密碼密文）、`app_settings`。
* **社交關係與分圈**：`circles`、`peers`（支援 `accepted` / `outgoing_pending` / `incoming_pending` / `blocked` 四種狀態）、`peer_circles`。
* **貼文、富媒體與墓碑**：`posts`、`media_assets`、`comments`、`comment_media_assets`、`reactions`、`tombstones`、`comment_tombstones`、`post_reach`（僅作者統計已驗簽之觸及回執）。
* **檢索、篩選與推薦**：`posts_fts`（FTS5 `tokenize = 'trigram'` 搭配 AI/AD/AU 觸發器）、`filter_rules`、`user_interests`、`interaction_events`。
* **端對端私訊與個人主頁圖**：`direct_messages`、`dm_media_assets`、`dm_tombstones`（防重連同步復活與支援發送方收回同步）、`profile_media_assets`。

此外，單檔加密備份 `.hereon-backup` 採 `HEREONBK01`（10 bytes 標頭）+ `salt`（16 bytes）+ `nonce`（24 bytes）+ `XChaCha20-Poly1305` 加密之 ZIP 快照封裝，還原時進行 Zip Slip 路徑檢查。

### **5.2 密碼學防偽（Domain Separation）與無伺服器救援**

* **Domain Separation 簽章**：所有跨節點交換資料皆採規範 JSON 序列化並附帶明確領域前綴進行 Ed25519 簽章／驗簽，包含 `hereon.post.v3`（含 `updated_at` 支援編輯防竄改與媒體 SHA-256 摘要，向下相容 `v2` / `v1`）、`hereon.tombstone.v1`、`hereon.comment.v2`、`hereon.comment_tombstone.v1`、`hereon.reaction.v1`、`hereon.view_receipt.v1`、`hereon.friend_request.v1`、`hereon.friend_accept.v1`、`hereon.lan_beacon.v1`、`hereon.dm.v1` 與 `hereon.dm_tombstone.v1`。
* **記憶體清零與常數時間驗證**：所有密碼衍生金鑰、解密後私鑰與執行期私鑰皆以 `zeroize::Zeroizing` 保護（離開作用域或鎖定後自動清零），所有配對金鑰與 AI Token 比對則採 `subtle::ConstantTimeEq` 消除計時側通道。
* **「關於我」欄位遮罩**：`ProfileDetails::sanitized_for_friends()` 確保未勾選公開的個人欄位在離開本機前即被清空。
* **無伺服器多槽位救援**：同一份 32-byte 私鑰種子除了以主密碼加密外，亦可同時透過 **24 碼緊急救援碼（`HRN1-...`）** 與 **安全提示問題答案** 各自經 Argon2id + XChaCha20-Poly1305 加密儲存；救援端點設有連續 5 次失敗冷卻 30 秒的 HTTP 429 防暴力節流機制，Android 另支援 Keystore + `BiometricPrompt` 生物辨識重設。

### **5.3 `iroh` P2P 協定與區網自動探索**

* **QUIC 傳輸與票券**：使用自訂 ALPN `b"hereon/sync/1"` 與 `hereon1:<base64url>` 名片票券；預設 `presets::N0` 自動執行區網直連與跨網 UDP 打洞，並在嚴格防火牆下回退至無狀態加密中繼（亦可透過 `--direct-only` 或設定頁面切換為 `presets::Minimal` 完全停用中繼）。
* **連線生命週期與協定封包**：背景任務每 `4 秒` 巡檢重連與自動補送離線佇列中的好友邀請；`WireMessage` 定義完整的握手、增量同步、即時推播（貼文／留言／表情／墓碑／觸及回執／私訊／已讀回報）、二跳公開貼文轉推（上限 100 則）、跨網「可能認識的人」交換與按需二進位媒體傳輸（單筆媒體上限 `256 MiB`，強制核對 SHA-256）。
* **零伺服器區網探索**：透過 UDP Port `47790`（IPv4 Multicast `239.255.77.90` + 子網／全域廣播）每 `3 秒` 廣播簽章 `LanBeacon`（TTL `30 秒`），讓同 Wi-Fi 的使用者在「附近在線的人」免複製邀請碼直接互相發現並補強直連 IP。

---

## **六、 跨平台交付與生態擴充介面**

1. **桌面單檔與區網手機 PWA 配對**：`hereon-node` 預設監聽 `0.0.0.0:7700`（可透過 `--host 127.0.0.1` 限制僅本機），外層由 `security_guard_middleware` 驗證合法 `Host`（防 DNS Rebinding）與同源／`X-HereOn-CSRF` 標頭（防 CSRF）並補上安全標頭；內層設定頁產出帶有時效性 `pair_token` 的區網配對 QR Code，同 Wi-Fi 手機掃碼後可透過 `HttpOnly` Cookie 授權連線並加入主畫面作為 PWA 操作，亦可隨時輪換金鑰。
2. **Android 獨立 App 與全端四國語言**：透過 `HereonNodeService`（`FOREGROUND_SERVICE_TYPE_DATA_SYNC`）取得 `MulticastLock` 與 `WIFI_MODE_FULL_LOW_LATENCY` 低延遲鎖保活，監聽 `ConnectivityManager.NetworkCallback` 在網路切換時立即喚醒重連，並訂閱本機 `/api/events` SSE 事件轉為 Android 原生通知；全端與 Android 原生資源同步支援繁體中文、English、日本語與简体中文四語。
3. **本機 AI 代理操作介面（選用且可稽核）**：提供標準 MCP JSON-RPC 2.0（`POST /api/ai/mcp`）、REST Tool API（`/api/ai/tools`、`/api/ai/call`）、前端 `window.HereonAI` / WebMCP 與 Android Deep Link（`hereon://add`、`hereon://open`），共開放 11 項操作工具，受使用者開關、獨立安全金鑰與最近 30 筆 `AiActionLog` 透明紀錄保護。
4. **CI/CD 自動化品質把關與發佈**：`.github/workflows/ci.yml` 於每個 PR 自動執行前端型別與建置、`scripts/check-i18n.mjs` 四語字典驗證、`cargo clippy --workspace --all-targets -- -D warnings` 與 `cargo test --workspace`；`.github/workflows/release.yml` 則在推送與打上 `v*` Tag 時產出 `Hereon-windows-x86_64.exe`、`Hereon-linux-x86_64.tar.gz`、`Hereon-macos-arm64.tar.gz`、`Hereon-android-arm64.apk` 與 `SHA256SUMS.txt`。

---

## **七、 現階段成果（`v0.1.0`）與後續演進路線**

截至 `v0.1.0`，最初規劃的三階段原型（本機 SQLite 核心與純時間軸介面、`iroh` 雙機 P2P 直連與離線驗證、QR Code 交換與加密備份）已全數落地，並進一步完成了手機獨立 App、白箱推薦調音台、一對一私訊、二跳公開探索與無伺服器忘記密碼救援。

為了讓有志一同維護與發展 HereOn 的開發者能直接接力，後續主要演進方向如下：

1. **Android 正式 Release 簽章與 F-Droid 上架準備**：將目前 CI 的 `assembleDebug` 簽章升級為正式簽章與可重現建置流程。
2. **iOS 原生端支援**：基於 `crates/hereon-android` 已預留的通用 C-ABI（`hereon_mobile_start` / `stop` / `network_changed`），補齊 SwiftUI / WKWebView 殼層與 iOS 背景傳輸策略。
3. **擴充更多語系與無障礙優化**：目前已完成繁體中文、English、日本語、简体中文四語全端支援與 `check-i18n.mjs` 自動校驗，後續歡迎社群協助擴充更多語言及無障礙體驗。
4. **安全與密碼學外部審閱**：已導入本機防 DNS Rebinding / CSRF 護欄、常數時間比對與 `zeroize` 私鑰清零，後續仍歡迎針對 `crypto.rs`、`p2p.rs` 與配對中介層進行更完整的滲透與模糊測試。
5. **進階社交體驗探索**：在維持純無伺服器哲學的前提下，評估去中心化群組對話與同身分多裝置狀態同步方案。
