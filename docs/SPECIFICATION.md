# HereOn（在場）軟體規格書

> 適用對象：對無伺服器點對點社群架構、Rust 跨平台核心與本機白箱推薦演算法有興趣，並希望進一步研究、審閱或共同開發 **HereOn** 的工程師與技術貢獻者。
>
> 專案原始碼：<https://github.com/jrh2025/hereOn>  
> 授權條款：MIT License（詳見根目錄 [LICENSE](../LICENSE)）

---

## 目錄

1. [專案願景、命名哲學與架構取捨](#1-專案願景命名哲學與架構取捨)
2. [系統分層與 Cargo Workspace 結構](#2-系統分層與-cargo-workspace-結構)
3. [本機資料儲存與 SQLite Schema 規格](#3-本機資料儲存與-sqlite-schema-規格)
4. [密碼學身分、防竄改簽章與無伺服器救援](#4-密碼學身分防竄改簽章與無伺服器救援)
5. [P2P 網路層與傳輸協定](#5-p2p-網路層與傳輸協定)
6. [動態牆與本機白箱推薦引擎規格](#6-動態牆與本機白箱推薦引擎規格)
7. [HTTP / SSE / 區網配對與 AI 代理介面規格](#7-http--sse--區網配對與-ai-代理介面規格)
8. [跨平台執行檔與 Android 原生整合規格](#8-跨平台執行檔與-android-原生整合規格)
9. [開發環境、建置、測試與 CI/CD 流程](#9-開發環境建置測試與-cicd-流程)
10. [已知限制、安全邊界與建議協作方向](#10-已知限制安全邊界與建議協作方向)

---

## 1. 專案願景、命名哲學與架構取捨

### 1.1 為什麼叫「HereOn（在場）」？

**HereOn** 的核心理念是 **「裝置在場即同步、離場即不留痕跡」**。

在傳統集中式社群平台中，使用者的關係圖譜、貼文、照片、互動軌跡與停留時間都長期存放在科技巨頭的雲端機房裡。就算你關掉手機、刪除帳號，平台仍握有伺服器端的副本與行為模型。

**HereOn（在場）** 把每位使用者的手機或電腦本身視為獨立節點：
- 當雙方裝置在場（開機且連線）時，直接透過端對端加密通道交換簽章過的動態與訊息。
- 當對方離場（離線或斷線）時，在預設的「嚴格即時模式」下，記憶體中的對方動態立即清空；當原作者刪除貼文或留言時，會發出帶有數位簽章的「刪文墓碑（Signed Tombstone）」，通知開啟快取的節點同步抹除內容與媒體檔。

### 1.2 三個關鍵架構取捨

為了維持純粹的去中心化與單人可維護的工程複雜度，HereOn 明確做出了以下取捨：

| 設計決策 | 採行方案 | 排除方案與考量原因 |
| :--- | :--- | :--- |
| **去中心化網路模型** | **Pure P2P（`iroh` 1.6.0）**：以 Ed25519 公鑰取代 IP 進行 QUIC 撥號，無中央帳號／儲存伺服器 | 排除 **ActivityPub 聯邦架構**（如 Mastodon、Friendica）：聯邦架構仍是多伺服器託管，使用者依然依賴實例站長維運主機並承受站台審查風險 |
| **排序與探索體驗** | **純時間軸 × 本機白箱推薦雙切換**：推薦引擎 100% 跑在本機 SQLite，每則貼文公開列出推薦理由與權重拉桿 | 排除 **完全不提供推薦**：單純的時間軸在好友數變多或想探索共同圈話題時容易漏掉重點；HereOn 反對的是「黑箱與跨站側寫」，而不是「協助整理資訊的工具」 |
| **忘記密碼救援** | **多槽位本機離線加密救援**（緊急救援碼 + 安全問題 + 手機生物辨識 + 加密備份） | 排除 **中央客服或 Email 驗證重設**：任何需要向伺服器寄驗證信的機制都會引入中心化身分綁定，因此連救援密碼也必須完全在裝置端完成 |

---

## 2. 系統分層與 Cargo Workspace 結構

HereOn 採 **「純 Rust 核心引擎 + 內嵌本地 HTTP/PWA 介面 + 原生行動端殼層」** 的三層解耦設計。無論是在電腦雙擊執行單檔程式，或在 Android 手機獨立運行，底層皆執行同一套 `hereon-core` 與 `hereon-node` 邏輯。

```mermaid
flowchart TD
    UI["web (React 19 + TypeScript + Tailwind PWA)"]
    AndroidShell["mobile/android (Kotlin 前景服務 + WebView + 生物辨識)"]
    JNI["crates/hereon-android (JNI + 通用 C-ABI 橋接)"]
    Node["crates/hereon-node (Axum HTTP/SSE + rust-embed + AI MCP)"]
    Core["crates/hereon-core (SQLite/FTS5 + Ed25519 + iroh P2P + 白箱推薦)"]

    UI -->|"HTTP REST / SSE (/api/*)"| Node
    AndroidShell -->|"JNI startNode / stopNode / notifyNetworkChanged"| JNI
    AndroidShell -->|"WebView 載入 http://127.0.0.1:port"| Node
    JNI -->|"啟動嵌入式節點"| Node
    Node -->|"呼叫核心引擎"| Core
```

### Workspace 與目錄職責

- **根目錄 `Cargo.toml`**：Rust Edition `2024`，Workspace resolver `2`，包含三個成員 Crate：
  1. `crates/hereon-core`（`crates/hereon-core/src/`）：純 Rust 核心引擎，無任何 UI 或平台視窗依賴。
     - `models.rs`：資料結構、`PeerTicket` 編解碼、關係狀態、推薦輸入輸出模型與 `ProfileDetails` 隱私遮罩邏輯。
     - `crypto.rs`：Ed25519 金鑰產生與簽章／驗簽、Argon2id + XChaCha20-Poly1305 私鑰與備份加密（含 `zeroize` 衍生金鑰自動清零）、`subtle` 常數時間比對、SHA-256 雜湊、緊急救援碼與安全問題正規化。
     - `db.rs`：`LocalStore`（單檔 `hereon.db` 初始化、21 張表與 FTS5 觸發器、媒體分離儲存、私訊刪除墓碑與 `.hereon-backup` 匯出與安全還原）。
     - `feed.rs`：`EphemeralStore` 執行期記憶體狀態、離線清空邏輯、純時間軸與條件搜尋引擎。
     - `recommender.rs`：繁體中文 N-gram、英文與日文片假名關鍵字萃取、白箱推薦評分與結構化推薦理由（`RecommendationReasonItem`）產生。
     - `p2p.rs`：`P2pNode`（封裝 `iroh::Endpoint`、`Zeroizing` 私鑰種子、雙向好友握手、即時推播與同步、二跳公開探索、私訊與刪除墓碑傳輸、背景重連與離線邀請補送）。
     - `discovery.rs`：`LanDiscovery`（UDP Port `47790` Multicast/Broadcast 區網自動探索，啟動建立金鑰後隨即對堆疊副本執行 `.zeroize()`）。
     - `error.rs`：`HereonError` 統一錯誤型別。
  2. `crates/hereon-node`（`crates/hereon-node/src/`）：本地伺服層與單檔可攜執行檔。
     - `lib.rs`：`NodeConfig`、`RunningNodeHandle` 與 `start_embedded_node`（供桌面端與行動端共用）。
     - `api.rs`：Axum `0.8.9` 路由、SSE `/api/events`、Multipart 上傳（最高 256 MiB）、Range 影音串流、外層防 DNS Rebinding / 防 CSRF 護欄中介層、常數時間區網配對 `pair_token` 中介層與防暴力救援節流。
     - `ai_mcp.rs`：MCP JSON-RPC 2.0 HTTP 介面、REST Tool API 與最近 30 筆 `AiActionLog`。
     - `assets.rs`：透過 `rust-embed` 將 `web/dist` 靜態資產直接編譯進執行檔。
     - `main.rs`：桌面端 CLI 入口（`clap` 參數解析、啟動後自動開啟瀏覽器、`Ctrl+C` 優雅關閉）。
  3. `crates/hereon-android`（`crates/hereon-android/src/lib.rs`）：行動端橋接層。
     - 提供 Android JNI 函式（`Java_app_hereon_mobile_HereonNative_startNode` / `stopNode` / `notifyNetworkChanged`）。
     - 同時預留通用 C-ABI 符號（`hereon_mobile_start` / `hereon_mobile_stop` / `hereon_mobile_network_changed`）供未來 iOS Swift / XCFramework 綁定。
- **`web/src/`**：Vite 6 + React 19 + TypeScript 5.8 + Tailwind CSS 4 響應式 PWA 前端。
  - 核心橋接與語系：`i18n/`（繁體中文／English／日本語／简体中文四語型別安全字典與格式工具）、`api.ts`（自動附帶 `X-HereOn-CSRF` 標頭）、`aiBridge.ts`（`window.HereonAI` 與 WebMCP）、`mobileBridge.ts`（Android 原生生物辨識與安全存檔／分享呼叫）、`mediaUtils.ts`（前端圖片壓縮開關與處理）。
  - 主要介面元件：`UnlockScreen.tsx`、`Composer.tsx`、`PostCard.tsx`、`RecommendTuner.tsx`、`RulesPanel.tsx`、`PeersPanel.tsx`、`FriendProfilePanel.tsx`、`MessagesPanel.tsx`、`SearchPanel.tsx`、`AboutMePanel.tsx`、`SettingsPanel.tsx`、`AiControlPanel.tsx`、`QrScannerModal.tsx`、`Avatar.tsx`、`RichText.tsx`、`LanguageSelector.tsx`。
- **`mobile/android/`**：Android Kotlin 原生殼層（Target SDK 36，Min SDK 24 / arm64-v8a，`versionName = "0.1.0"`），內含四語原生 `res/values*/strings.xml` 資源檔（`en`、`zh-rTW`、`zh-rCN`、`ja`）。
  - `MainActivity.kt`：WebView 容器、系統安全區域邊距、檔案多選展開、Android Keystore + BiometricPrompt 生物辨識快速解鎖與 Deep Link 處理。
  - `HereonNodeService.kt`：Android 前景服務（`FOREGROUND_SERVICE_TYPE_DATA_SYNC`）、Wi-Fi MulticastLock 與低延遲 WifiLock 保活、網路切換監聽與背景 SSE 原生推播通知。
  - `HereonNative.kt`：JNI 原生方法宣告。

---

## 3. 本機資料儲存與 SQLite Schema 規格

### 3.1 資料目錄佈局與 SQLite 參數

每個節點的持久化資料皆集中於單一資料目錄（桌面端預設 `./data`，Android 端為 `filesDir/hereon_data`）：

```text
<data_dir>/
├── hereon.db           # 單一 SQLite 資料庫（內含 WAL 與 FTS5 索引）
├── media/              # 本人上傳的貼文／留言／私訊／頭像封面多媒體二進位檔
└── peer_cache/         # 僅在開啟「本機閱讀快取」時存放好友快取媒體
```

開啟 `hereon.db` 時固定套用以下 PRAGMA（見 `crates/hereon-core/src/db.rs`）：
- `PRAGMA journal_mode = WAL;`
- `PRAGMA synchronous = NORMAL;`
- `PRAGMA foreign_keys = ON;`
- `PRAGMA busy_timeout = 5000;`

`rusqlite` 啟用 `bundled` 特性將 SQLite 原始碼靜態編譯進執行檔，零外部系統 DLL/SO 依賴。

### 3.2 資料表總覽（現行 21 張表）

| 類別 | 資料表名稱 | 用途說明 |
| :--- | :--- | :--- |
| **身分與設定** | `local_identity` | 單列（`id = 1`），儲存 Ed25519 公鑰、加密後私鑰、個人資料 `profile_json`，以及救援碼與安全問題加密槽位 |
| | `app_settings` | 鍵值對設定表（嚴格模式、閱讀快取、僅直連、白箱推薦權重、AI 控制開關與金鑰等） |
| **社交關係** | `circles` | 使用者自訂分圈（名稱、色碼預設 `#C85A32`、排序） |
| | `peers` | 好友名錄與白名單（`relationship`: `accepted` / `outgoing_pending` / `incoming_pending` / `blocked`、`ticket_json`、公開個人資料副本） |
| | `peer_circles` | 好友與分圈的多對多關聯表（含級聯刪除） |
| **貼文與互動** | `posts` | 貼文主表（`is_local = 1` 為本人貼文，`0` 為好友快取；含 `visibility`、`tags_json`、`updated_at` 與 Ed25519 `signature`） |
| | `media_assets` | 貼文附件索引（僅存 `media_type`、`mime_type`、`local_path`、`file_hash` SHA-256 與 `size_bytes`） |
| | `comments` | 貼文留言回覆（支援超連結、媒體與 `updated_at` 編輯覆寫） |
| | `comment_media_assets` | 留言附件索引（獨立於貼文外鍵，支援相片／影片） |
| | `reactions` | 貼文與留言表情回饋狀態（`reaction_id` 為 `{target}:{author_pubkey}:{emoji}`，`active` 支援收回） |
| | `tombstones` | 簽章刪文墓碑表，防止已刪除貼文被重複寫回 |
| | `comment_tombstones` | 簽章刪除留言墓碑表，防止已刪除留言被重複寫回 |
| | `post_reach` | 本人貼文觸及人數紀錄表（記錄曾傳回有效 `SignedViewReceipt` 的不同好友公鑰） |
| **檢索與規則** | `posts_fts` | SQLite FTS5 虛擬表（`tokenize = 'trigram'`，透過 `posts_ai` / `posts_ad` / `posts_au` 觸發器自動與 `posts` 同步） |
| | `filter_rules` | 本機篩選規則（`mute_keyword`、`pin_keyword`、`media_only`） |
| **白箱推薦** | `user_interests` | 興趣關鍵字庫（區分 `manual` 手動與 `learned` 本機學習，僅存本機） |
| | `interaction_events` | 本機瀏覽與互動訊號（點擊展開、看圖、播片、按讚、留言、搜尋、減少推薦） |
| **私訊與個人圖** | `direct_messages` | 一對一端到端私訊紀錄（`read_at` 與簽章），僅存在對話雙方裝置 |
| | `dm_media_assets` | 私訊附件分離索引表 |
| | `dm_tombstones` | 已刪除私訊墓碑表（支援發送方收回同步 `local_only = 0` 與本機刪除／清空對話 `local_only = 1`，防止重連同步復活） |
| | `profile_media_assets` | 個人頭像（`avatar`）與主頁封面（`cover`）分離索引表 |

### 3.3 「關於我」欄位級隱私遮罩

`ProfileDetails` 包含 `bio`、`location`、`birthday`、`occupation`、`interests`、`website`、`contact`、`avatar_media_id` 與 `cover_media_id`。在任何資料透過 P2P 同步給好友前，核心層必須呼叫 `ProfileDetails::sanitized_for_friends()`：未勾選 `visible = true` 的欄位值會在本機直接清空為空字串，絕不透過網路傳送至對方裝置。

### 3.4 桌面端與行動端首次預設差異

- **桌面端（`mobile_defaults = false`）**：`strict_ephemeral_mode = true`、`cache_peer_posts = false`。體現嚴格的「離場即清除」，適合電腦常駐開啟的使用方式。
- **行動端（`mobile_defaults = true`）**：於 `HereonNative.startNode` 啟動時透過 `LocalStore::ensure_mobile_defaults()` 僅在首次初始化時套用 `strict_ephemeral_mode = false`、`cache_peer_posts = true`（並寫入 `mobile_defaults_applied = true` 標記）。這是為了避免手機使用者將 App 切到背景或休眠時，重新打開看到整面動態牆變空白。兩端使用者事後皆可在「設定」隨時切換並清除快取。

### 3.5 `.hereon-backup` 加密備份檔規格

透過 `LocalStore::export_encrypted_backup(password)` 產生：
1. 使用 SQLite `VACUUM INTO` 建立一致性資料庫快照 `hereon.db`。
2. 連同 `media/` 目錄打包為 Deflate 壓縮之 ZIP 位元組串流。
3. 使用 `Argon2id` + `XChaCha20-Poly1305` 加密並加上固定標頭：

```text
[10 bytes: "HEREONBK01"] [16 bytes: Salt] [24 bytes: XNonce] [Ciphertext + Poly1305 Tag]
```

還原時（`restore_encrypted_backup`）會先驗證標頭、解密並逐一檢查 ZIP 路徑（`enclosed_name()`）防範 Zip Slip 攻擊，僅允許還原 `hereon.db` 與 `media/*`，再替換至目標資料目錄。

---

## 4. 密碼學身分、防竄改簽章與無伺服器救援

### 4.1 身分與金鑰保護

- **身分產生**：呼叫作業系統密碼學亂數產生器 `getrandom` 產生 32-byte 種子，建立 `ed25519_dalek`（`3.0.0`）金鑰對。Ed25519 公鑰以 64 字元小寫十六進位字串表示，同時直接作為 `iroh` 節點的 `EndpointId`。
- **本機私鑰儲存與記憶體防護**：使用 `Argon2id`（`argon2id-v1`）搭配 16-byte 隨機鹽衍生 32-byte 對稱金鑰，再以 `XChaCha20-Poly1305`（24-byte 隨機 XNonce）加密私鑰種子儲存為 `EncryptedKeyBlob`。所有密碼衍生金鑰、解密後之明文私鑰與 `UnlockedRuntime`／`P2pNode` 執行期私鑰種子皆以 `zeroize::Zeroizing` 封裝於離開作用域或鎖定關閉時自動清零；所有驗證 Token（區網配對金鑰、AI Token）皆透過 `subtle::ConstantTimeEq` 執行常數時間比對。

### 4.2 數位簽章 Domain Separation 一覽

所有跨節點傳輸的物件皆採用 JSON 規範序列化後以 Ed25519 簽署，並透過明確的 `domain` 欄位防止跨型別重放攻擊（見 `crates/hereon-core/src/crypto.rs`）：

| 資料型別 | Domain 識別字串 | 涵蓋重點欄位與防偽機制 |
| :--- | :--- | :--- |
| **貼文（現行）** | `hereon.post.v3` | `post_id`、`author_pubkey`、`author_name`、`content_text`、`links`、依 `media_id` 排序的 `CanonicalMediaDigest`（含 SHA-256 `file_hash` 與 `size_bytes`）、`visibility`、`tags`、`created_at`、`updated_at`（向上相容 `v2` / `v1`） |
| **刪文墓碑** | `hereon.tombstone.v1` | `post_id`、`author_pubkey`、`deleted_at`（接收端驗簽通過才刪除對應貼文與快取媒體） |
| **留言（現行）** | `hereon.comment.v2` | `comment_id`、`post_id`、`author_pubkey`、`author_name`、`content_text`、`links`、媒體摘要、`created_at`、`updated_at`（向上相容 `v1` 純文字留言） |
| **刪留言墓碑** | `hereon.comment_tombstone.v1` | `comment_id`、`post_id`、`author_pubkey`、`deleted_at` |
| **表情回饋** | `hereon.reaction.v1` | `reaction_id`（`{target}:{author_pubkey}:{emoji}`）、`post_id`、`author_pubkey`、`emoji`、`active`、`updated_at` |
| **貼文觸及回執** | `hereon.view_receipt.v1` | `post_id`、`viewer_pubkey`、`viewed_at` |
| **好友邀請** | `hereon.friend_request.v1` | `from_pubkey`、`from_name`、`message`、`from_ticket`、`created_at`（驗簽同時強制 `from_ticket.pubkey == from_pubkey`） |
| **邀請確認** | `hereon.friend_accept.v1` | `from_pubkey`、`from_name`、`to_pubkey`、`from_ticket`、`accepted_at`（同樣檢查票券公鑰一致） |
| **區網探索信標** | `hereon.lan_beacon.v1` | `version`、`pubkey`、`display_name`、`bio`、`ticket`、`ts`（同樣檢查票券公鑰一致） |
| **一對一私訊** | `hereon.dm.v1` | `msg_id`、`sender_pubkey`、`recipient_pubkey`、`content_text`、`links`、`(media_id, file_hash)` 清單、`created_at` |
| **刪私訊墓碑** | `hereon.dm_tombstone.v1` | `msg_id`、`sender_pubkey`、`recipient_pubkey`、`deleted_at`（發送方收回時通知接收端清除並防止重連同步復活） |

### 4.3 多槽位無伺服器忘記密碼救援

同一份 32-byte 原始 Ed25519 私鑰種子，在本機可透過多個獨立加密槽位保護，讓使用者忘記主密碼時無須任何伺服器即可重設密碼，並完整保留原公鑰、好友關係與歷史貼文：

1. **主密碼槽位**（`local_identity.privkey_encrypted`）：由使用者登入密碼衍生金鑰加密。
2. **緊急救援碼槽位**（`local_identity.recovery_key_encrypted`）：建立身分時以 `random_bytes::<15>()`（120-bit 熵）編碼為 24 碼易讀字元集（32 字元：`23456789ABCDEFGHJKLMNPQRSTUVWXYZ`，排除易混淆字元 `0`/`1`/`I`/`O`），格式為 `HRN1-XXXX-XXXX-XXXX-XXXX-XXXX-XXXX`。輸入時正規化並加上 `hereon-recovery-v1:` 前綴進行 Argon2id 衍生解密。
3. **安全提示問題槽位**（`local_identity.security_answer_encrypted`，選填）：答案經 `normalize_security_answer`（去除頭尾空白、連續空白壓縮為單一空白、轉小寫）並加上 `hereon-secqa-v1:` 前綴加密儲存。
4. **行動端生物辨識登入**：Android 端將登入密碼以 Android Keystore（AES-GCM）加密保存，通過 `BiometricPrompt` 驗證後取回並自動解鎖本機槽位。
5. **防暴力嘗試節流**：`POST /api/identity/recover` 連續 5 次認證失敗會觸發 HTTP `429 Too Many Requests`，鎖定冷卻 30 秒。
6. **安全重置本機空間**：若所有救援管道皆遺失，`POST /api/identity/reset` 要求精準輸入字串 `"RESET"`，驗證通過後關閉 SQLite handle 並清空重建 `data_dir`。

---

## 5. P2P 網路層與傳輸協定

### 5.1 連線建立與中繼邊界（`iroh 1.6.0`）

- 傳輸層採用 **QUIC + TLS 1.3**，自訂應用層協定識別碼（ALPN）為 `b"hereon/sync/1"`。
- 節點私鑰即為 `iroh::SecretKey`，對端透過 32-byte 公鑰撥號，底層自動維護通訊端點地址更新。
- **預設模式（`direct_only = false`）**：使用 `iroh::endpoint::presets::N0`。優先進行區域網路直連與跨網 UDP 打洞（NAT Traversal）；僅當雙方處於嚴格對稱型 NAT 或企業防火牆阻擋 UDP 直連時，自動回退至 `iroh` 公開無狀態中繼節點轉發密文封包。中繼節點僅見加密後的 QUIC 流量與雙方端點連線資訊，無法解密貼文、圖片或私訊內容，亦不持久化儲存使用者資料。
- **純直連模式（`direct_only = true`）**：使用 `presets::Minimal` 並設定 `RelayMode::Disabled`，完全停用任何公開中繼輔助，僅允許直連 IP/UDP。

### 5.2 `PeerTicket` 名片格式

好友交換使用的連線票券可編碼為字串 `hereon1:<URL-safe Base64 without padding>`（亦相容純 JSON 或僅輸入 64 字元公鑰 hex）：

```json
{
  "version": 1,
  "pubkey": "<64-char hex Ed25519 pubkey>",
  "display_name": "Alice",
  "relay_url": "https://...",
  "direct_addrs": ["192.168.1.25:51234"]
}
```

### 5.3 `WireMessage` 線路封包規格

在單一雙向／單向 QUIC Stream 上傳輸以長度前綴封裝的 JSON 控制幀（上限 `4 MiB`）或二進位媒體串流（上限 `256 MiB`），`IO_TIMEOUT = 12s`，邀請與確認握手逾時 `HANDSHAKE_TIMEOUT = 5s`。

- **連線與好友握手**：`Hello`、`FriendRequest`、`FriendRequestAck`、`FriendAccept`、`FriendAcceptAck`
- **批次與增量同步**：`SyncRequest`、`SyncResponse`（回傳貼文、留言、表情、刪文／刪留言墓碑、公開貼文、跨網好友推薦、公開個人資料與未送達私訊）
- **即時推播**：`PushProfile`、`PushDirectMessage`、`PushDirectMessageRead`、`PushPost`、`PushTombstone`、`PushComment`、`PushCommentTombstone`、`PushReaction`、`PushViewReceipt`
- **按需媒體傳輸**：`MediaRequest { media_id }` → `MediaResponse { media_id, mime_type, file_hash, found }` + 原始位元組串流，接收端強制校驗 SHA-256 符合貼文簽章中的 `file_hash`
- **保活與錯誤**：`Ping`、`Pong`、`Error`

### 5.4 雙向好友狀態與背景巡檢

- 關係狀態包含：`accepted`（正式好友，允許完整同步）、`outgoing_pending`（本機已送出邀請）、`incoming_pending`（收到邀請待確認）、`blocked`（封鎖，拒絕一切連線與邀請）。
- 邀請送出回傳三種傳遞結果：`delivered`（已送達對方節點）、`auto_accepted`（對方先前已送出邀請，自動互加完成）、`queued_offline`（對方離線，排程待補送）。
- 背景任務每 `4 秒` 巡檢一次連線池：心跳偵測斷線、自動重連斷線好友、並自動補送處於 `outgoing_pending` 的離線邀請；當手機發生網路切換或回到前景時，可呼叫 `notify_network_changed()` 立即觸發重連。

### 5.5 好友圈二跳探索與跨網推薦

- 當貼文 `visibility == "public"` 時，在線好友可在 `SyncResponse.public_posts` 中轉推該貼文給其已授權好友（記憶體緩衝上限 100 則）。接收端會強制執行 `verify_post` 並檢查原作者是否已被封鎖。
- 若使用者於設定開啟 `allow_friend_recommendations`（預設開啟），在線好友亦可交換各自好友的公開名片，於本機彙整共同好友數量，形成「你可能認識的人」清單。

### 5.6 零伺服器區網自動探索（`LanDiscovery`）

- 監聽固定 UDP Port `47790`（設定 `SO_REUSEADDR` 與 Unix `SO_REUSEPORT` 以支援單機雙節點測試），加入 IPv4 Multicast 群組 `239.255.77.90`。
- 每 `3 秒` 透過所有非迴路區網 IPv4 網卡送出簽章後的 `LanBeacon`（同時發送 Multicast、子網廣播與全域廣播，克服 Android 行動網路與 Wi-Fi 並存時的封包路由問題）。
- 收到廣播並通過 `verify_lan_beacon` 驗證後，保留 TTL `30 秒`，並以實際 UDP 來源 IP 自動補強對方的 `direct_addrs`，實現「附近在線的人」一鍵加好友。

---

## 6. 動態牆與本機白箱推薦引擎規格

### 6.1 記憶體生命週期與純時間軸模式

- `EphemeralStore` 負責管理執行期記憶體中的好友動態、留言、表情與暫存媒體。
- 當好友離線且 `strict_ephemeral_mode = true` 時，呼叫 `mark_peer_offline(pubkey, true)` 立刻移除該好友所有暫存資料，確保「離場不留痕跡」。
- 切換為 **純時間軸模式（`chronological`）** 時，嚴格依 `created_at DESC` 排列所有可見貼文，僅可選套用使用者自訂的公開置頂規則（`pin_keyword`）。

### 6.2 透明篩選與靜音規則

使用者可在本機建立三類 `FilterRule`：`mute_keyword`、`pin_keyword` 與 `media_only`。查詢結果 `FeedResult` 會明確回傳 `filtered_out_count`（被規則隱藏的貼文筆數）與 `rules_active`，並支援前端傳入 `bypass_rules = true` 一鍵暫時檢視所有被隱藏的貼文。

### 6.3 本機白箱推薦評分公式

當切換為 **為你推薦（`recommended`）** 時，系統於本機依下列透明公式計算每則貼文分數並生成 `recommendation_reasons` 標籤（見 `crates/hereon-core/src/recommender.rs`）：

$$\text{TotalScore} = \text{Freshness} + \text{Interest} + \text{Media} + \text{Affinity} + \text{Engagement} + \text{Penalty}$$

各項計算定義如下（預設權重：$w_{\text{freshness}} = 1.0$、$w_{\text{interest}} = 1.5$、$w_{\text{media}} = 1.0$、$w_{\text{affinity}} = 1.2$）：

1. **新鮮度（Freshness）**：
   $$\text{Freshness} = e^{-\text{age\_hours} / 36.0} \times 3.0 \times w_{\text{freshness}}$$
2. **關鍵字與興趣匹配（Interest）**：
   - 針對貼文內文、標籤與連結標題比對 `user_interests`：手動設定（`manual`）給予 `1.4x` 加成，本機學習（`learned`）維持 `1.0x`。
   - 總和限制於 `[-6.0, 14.0]` 後乘以 $w_{\text{interest}}$，並將權重最高的前 2 個命中關鍵字寫入推薦理由。
   - **關鍵字萃取（`extract_keywords`）**：支援 `#標籤`、英文單字與繁體中文 2～3 字滑動視窗切分（長度 4 字以內完整片語亦納入），排除內建中英文停用字，每筆互動最多萃取 18 個詞。
3. **媒體偏好（Media）**：
   - 依使用者設定 `preferred_media`：`video`（含影片 `+2.8`）、`image`（含圖片 `+2.2`）、`text`（純文字 `+1.6`）、`balanced`（依近期互動訊號比例自動給予影片 `+1.8` 或圖片 `+1.2`），再乘以 $w_{\text{media}}$。
4. **作者親密度（Affinity）**：
   - 依最近 300 筆本機 `interaction_events` 累加作者權重：`comment`（`+2.0`）、`like` / `video_play`（`+1.5`）、`view_expand` / `media_open` / 其他（`+0.7`）、`not_interested`（`-2.0`，下限 `-4.0`）。
   - 非負分數經對數平滑：$\ln(1 + \text{raw\_aff}) \times w_{\text{affinity}}$；負值直接乘以 $w_{\text{affinity}}$。
5. **本機互動熱度微調（Engagement）**：
   $$\min(\text{reactions} + 2 \times \text{comments}, 8) \times 0.15$$
6. **明確降權懲罰（Penalty）**：
   - 若使用者對該貼文點選「減少推薦」，施加 `-12.0` 分並顯示理由「已依『減少推薦』降權」。

所有學習到的訊號與關鍵字皆可於「推薦調音台」檢視、刪除或一鍵清空。

---

## 7. HTTP / SSE / 區網配對與 AI 代理介面規格

所有 API 皆掛載於 `/api` 之下（見 `crates/hereon-node/src/api.rs`），非 `/api/*` 路徑由 `rust-embed` 回傳內嵌 PWA 靜態資源。

### 7.1 HTTP REST 與 SSE 端點分類

| 功能群組 | 代表端點 | 說明 |
| :--- | :--- | :--- |
| **節點狀態與身分** | `GET /api/status`, `POST /api/identity/init`, `POST /api/identity/unlock`, `POST /api/identity/lock`, `PUT /api/identity/password`, `POST /api/identity/verify-password` | 節點解鎖、上鎖與密碼變更 |
| **無伺服器救援與資料** | `GET /api/identity/recovery/status`, `POST /api/identity/recovery/key/regenerate`, `PUT /api/identity/recovery/options`, `POST /api/identity/recover`, `POST /api/identity/reset` | 救援碼重產生、安全問題設定、密碼重設（含 429 節流）與 `RESET` 清空 |
| **個人檔案與媒體** | `PUT /api/identity/profile`, `POST/DELETE /api/identity/avatar`, `POST/DELETE /api/identity/cover` | 更新「關於我」與大頭貼／封面（上限 16 MiB） |
| **動態、搜尋與互動** | `GET /api/feed`, `GET /api/search`, `POST /api/posts`, `PUT/DELETE /api/posts/{post_id}`, `POST /api/posts/{post_id}/view`, `POST /api/posts/{post_id}/reactions`, `POST /api/posts/{post_id}/comments`, `PUT/DELETE /api/comments/{comment_id}`, `POST /api/comments/{comment_id}/reactions`, `GET /api/media/{media_id}` | 圖文影音上傳（上限 256 MiB）、HTTP Range 串流、簽章編輯與墓碑刪除 |
| **一對一私訊** | `GET /api/messages`, `GET/POST/DELETE /api/messages/{peer_pubkey}`, `DELETE /api/messages/item/{msg_id}`, `POST /api/messages/{peer_pubkey}/read` | 對話清單、點對點傳訊、已讀同步、單則刪除／發送方收回與清空本機對話 |
| **好友與探索** | `GET /api/discover`, `GET /api/friends/suggestions`, `POST /api/friends/request`, `POST /api/friends/requests/{pubkey}/accept\|reject\|resend`, `GET/POST /api/peers`, `PUT/DELETE /api/peers/{pubkey}`, `POST /api/peers/{pubkey}/sync\|disconnect\|block`, `POST /api/peers/reconnect`, `GET /api/my-ticket` | 區網探索、共同好友推薦、雙向邀請流程與節點控制 |
| **分圈、規則與推薦** | `GET/POST /api/circles`, `DELETE /api/circles/{name}`, `GET/POST /api/filters`, `PATCH/DELETE /api/filters/{rule_id}`, `GET/PUT /api/settings`, `GET /api/recommend/profile`, `POST/DELETE /api/recommend/interests`, `POST /api/recommend/signal`, `POST /api/recommend/history/clear` | 分圈、篩選規則與白箱推薦調音台 |
| **配對、備份與事件** | `GET /api/lan-qr`, `POST /api/lan-qr/rotate`, `POST /api/cache/clear`, `POST /api/backup/export`, `POST /api/backup/restore`, `GET /api/events` | 區網手機配對 QR Code、快取清除、`.hereon-backup` 匯出還原與 SSE 即時事件推播 |

### 7.2 本機 API 安全護欄與區網手機配對中介層

HTTP 路由採雙層安全中介層保護（請求先經外層 `security_guard_middleware`，再進入內層 `lan_pair_auth_middleware`）：
- **外層防 DNS Rebinding、CSRF 與安全標頭（`security_guard_middleware`）**：
  - **Host 白名單驗證**：恆允許 `localhost`、`127.0.0.1`、`::1`；僅在區網模式開啟（`lan_enabled == true`）時額外放行 RFC1918／Link-Local／ULA／本機介面 IP，嚴格阻擋外部網域與公網 IP（回傳 `403 Forbidden`）。
  - **跨站請求偽造（CSRF）防護（`/api/*`）**：檢查 `Sec-Fetch-Site`（僅允許 `same-origin` / `none`）與 `Origin`；對狀態變更方法（`POST`/`PUT`/`PATCH`/`DELETE`）額外核對 `Referer` 同源性與自訂標頭 `X-HereOn-CSRF: 1`（維持非瀏覽器 MCP 代理在無瀏覽器標頭時呼叫 `/api/ai/mcp`、`/api/ai/call` 之相容性）。
  - **標準安全標頭**：所有 HTTP 回應統一附帶 `X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY` 與 `Referrer-Policy: no-referrer`。
- **內層區網手機安全配對（`lan_pair_auth_middleware`）**：
  - 本機迴路連線（`127.0.0.1` / `::1`）直接放行。
  - 來自區網其他 IP 的請求（除了 PWA 靜態宣告 `/manifest.webmanifest`、`/icon.svg`、`/sw.js` 以及攜帶正確 AI Token 的 AI 端點外），必須透過 `?pair=<pair_token>` 換取 `HttpOnly` Cookie 或於 Header 附帶配對金鑰（所有 Token 與 Cookie 比對皆採用 `constant_time_eq`），並可隨時透過 `POST /api/lan-qr/rotate` 輪換。

### 7.3 AI 代理控制介面（MCP / REST / WebMCP / Deep Link）

1. **認證與透明控制**：所有 AI 操作受 `settings.ai_control_enabled` 與 `settings.ai_api_token`（支援 `Authorization: Bearer <token>` 或 `x-hereon-ai-token` Header）保護，每次呼叫皆寫入記憶體緩衝的 `AiActionLog`（最多保留最近 30 筆）供使用者在設定頁稽核。
2. **協定端點**：
   - `POST /api/ai/mcp`：標準 MCP JSON-RPC 2.0 over HTTP（支援 `initialize`、`tools/list`、`tools/call`）。
   - `GET /api/ai/tools`、`POST /api/ai/call`、`GET /api/ai/config`、`POST /api/ai/token/rotate`。
3. **內建 11 項 AI 工具**：`hereon_get_overview`、`hereon_get_feed`、`hereon_search_posts`、`hereon_create_post`、`hereon_like_post`、`hereon_comment_post`、`hereon_list_friends`、`hereon_get_my_invite`、`hereon_send_friend_request`、`hereon_accept_friend_request`、`hereon_manage_interests`。
4. **前端與行動端擴充**：前端 `aiBridge.ts` 掛載 `window.HereonAI` 並偵測瀏覽器 WebMCP（`navigator.modelContext.registerTool`）；Android `AndroidManifest.xml` 支援 `hereon://add?ticket=...` 與 `hereon://open?tab=feed|peers|search|settings`。

---

## 8. 跨平台執行檔與 Android 原生整合規格

### 8.1 桌面端 `hereon-node` CLI 規格

| 參數 | 預設值 | 用途說明 |
| :--- | :--- | :--- |
| `--port` | `7700` | 本機 HTTP 介面監聽連接埠 |
| `--host` | `0.0.0.0` | HTTP 監聽位址（設為 `127.0.0.1` 可關閉區網手機配對暴露） |
| `--data-dir` | `./data` | 本機 SQLite 與多媒體資料目錄 |
| `--no-open` | `false` | 啟動後不自動開啟預設瀏覽器 |
| `--direct-only` | `false` | 停用 `iroh` 公開中繼，強制純直連 P2P |

### 8.2 Android 原生獨立運行規格

- **內嵌方式**：`HereonNodeService`（`FOREGROUND_SERVICE_TYPE_DATA_SYNC`）於背景執行緒呼叫 `HereonNative.startNode(filesDir/hereon_data, false)`，以 `host = "127.0.0.1"`、`port = 0`（系統隨機分配本機迴路埠）與 `mobile_defaults = true` 啟動完整節點。
- **Wi-Fi 與連線保活**：向系統申請 `WifiManager.MulticastLock`（確保 UDP `47790` 區網探索不被系統過濾）與 `WifiManager.WifiLock`（Android Q 以上採用 `WIFI_MODE_FULL_LOW_LATENCY`），並透過 `ConnectivityManager.NetworkCallback` 在 Wi-Fi／行動網路切換時呼叫 `HereonNative.notifyNetworkChanged()` 主動重連離線好友。
- **系統通知與生物辨識**：背景執行緒持續訂閱 `http://127.0.0.1:<port>/api/events` SSE 事件流，在 App 位於背景時將好友邀請、私訊與新貼文事件轉為 Android 原生通知；`MainActivity` 提供 Keystore + `BiometricPrompt` 橋接、檔案多選展開與系統存檔對話框。

---

## 9. 開發環境、建置、測試與 CI/CD 流程

### 9.1 前後端建置與測試

```powershell
# 1. 建置響應式前端 PWA（產出至 web/dist，供 rust-embed 嵌入）並驗證四語字典
cd web
npm ci
npx tsc --noEmit
npm run build
cd ..
node scripts/check-i18n.mjs

# 2. 執行嚴格 Clippy 與 Workspace 單元／整合測試
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace -- --nocapture

# 3. 編譯單檔桌面執行檔
cargo build --release -p hereon-node
```

### 9.2 本機雙節點實機驗證與 Android APK 打包

- **Windows 雙節點驗證**：執行 `.\scripts\demo-two-nodes.ps1` 會以 `--direct-only` 在 `127.0.0.1:7701` 與 `127.0.0.1:7702` 同時啟動兩個隔離節點，方便測試區網自動發現、加好友、圖文影音同步與嚴格即時離線清空。
- **Android APK 本機打包**：執行 `.\scripts\build-android.ps1`（需 JDK 17、Android SDK/NDK、`cargo-ndk` 與 `aarch64-linux-android` 目標），會編譯 `libhereon_android.so`（`arm64-v8a`，Android API 24+）並產出 `dist\Hereon-android-arm64.apk`。

### 9.3 GitHub Actions CI 與自動發佈

- **PR 與主幹品質檢查（`.github/workflows/ci.yml`）**：於 `pull_request` 與 `push` 至 `main`/`master` 時自動執行前端 `tsc --noEmit`、`vite build`、`node scripts/check-i18n.mjs`、Rust `cargo clippy --workspace --all-targets -- -D warnings` 與 `cargo test --workspace`。
- **跨平台與 Android 自動發佈（`.github/workflows/release.yml`）**：推送至 `main`/`master` 或打上 `v*` Tag 時自動建置四個平台產物並於 `v*` Tag 發佈 GitHub Release：
- `Hereon-windows-x86_64.exe`
- `Hereon-linux-x86_64.tar.gz`
- `Hereon-macos-arm64.tar.gz`
- `Hereon-android-arm64.apk`
- `SHA256SUMS.txt`

---

## 10. 已知限制、安全邊界與建議協作方向

為了讓潛在的共同維護者能準確評估現況與切入點，以下誠實列出目前版本（`v0.1.0`）的已知邊界：

1. **Android 打包目前為 Debug 簽章**：`.github/workflows/release.yml` 與 `build-android.ps1` 目前透過 `./gradlew assembleDebug` 產出 `Hereon-android-arm64.apk`。早期公開測試階段使用方便，但未來需要規劃正式的 Release Keystore 簽章流程與可重現建置（Reproducible Builds），才能進一步評估上架 F-Droid 或其他開源軟體市集。
2. **尚未有 iOS 應用封裝**：`crates/hereon-android` 已保留通用 C-ABI（`hereon_mobile_*`），但尚未建立 Xcode / Swift 殼層與 iOS 背景保活策略實作。
3. **公開中繼模式下的網路中繼元資料邊界**：在跨 NAT 無法 UDP 打洞的環境中，預設 `iroh` N0 中繼會轉發端到端加密封包。雖然中繼端無法解密內容亦不存檔，但能觀測到連線時段與端點網路層元資料；對極度敏感的使用者可透過 `--direct-only` 或設定頁停用中繼，代價是無法穿透嚴格對稱型 NAT。
4. **「離場不留痕跡」的物理邊界**：HereOn 能在協定與記憶體層落實好友離線清除與簽章刪文墓碑，但無法阻止接收端以手機螢幕截圖、外部錄影或自行手動啟用「本機閱讀快取」／修改開源客戶端程式保留已看過的內容。P2P 社群建立在與真實好友的信任基礎上。
5. **Android 廠商省電策略影響**：儘管已啟用前景服務與 `WifiLock`，部分品牌手機（如小米、華為、三星激進省電模式）仍可能限制長期背景網路活動，影響離線即時喚醒與同步率。
6. **目前尚未實作的功能**：多人群組聊天室、同一身分多裝置（例如同時在手機與電腦用同一把公鑰）自動雙向狀態同步，以及桌面端系統常駐匣（System Tray）背景常駐介面。

### 歡迎協助的開發方向

- 密碼學與 P2P 協定安全審閱（特別是 `crypto.rs`、`p2p.rs`、`security_guard_middleware` 與 `lan_pair_auth_middleware`）。
- Android 正式 Release 簽章自動化與 F-Droid 上架準備。
- iOS SwiftUI / WKWebView 殼層驗證與整合。
- 擴充更多語系（已內建繁體中文、English、日本語、简体中文四語，並設 `scripts/check-i18n.mjs` 自動驗證）與無障礙體驗改善。
- 針對大規模好友節點與大檔案串流的效能與記憶體剖析。
