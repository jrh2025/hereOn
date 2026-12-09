# HereOn（在場）推廣文案工具包、投放建議與社群預判 QA

> 這份文件是為了讓你在各大社群與開發者論壇分享 **HereOn（在場）** 時，可以直接拿來使用、依照不同平台微調的參考工具包。
>
> 全篇刻意避開浮誇的行銷用語與空泛口號，用創作者真實、平實的口吻說明「為什麼要做這套軟體」、「它目前能做到什麼」，以及「目前還有哪些不完美的地方」。

---

## 目錄

- [Part 1：四個版本推廣文案（依受眾區分）](#part-1四個版本推廣文案依受眾區分)
  - [版本 A｜給一般社群使用者（Threads / Facebook / Dcard / 個人部落格）](#版本-a給一般社群使用者threads--facebook--dcard--個人部落格)
  - [版本 B｜給台灣開發者與開源社群（PTT / iThome / Rust Taiwan / 開發者社團）](#版本-b給台灣開發者與開源社群ptt--ithome--rust-taiwan--開發者社團)
  - [版本 C｜給重視隱私與數位自主的族群（數位極簡 / 隱私保護 / Self-hosted 圈）](#版本-c給重視隱私與數位自主的族群數位極簡--隱私保護--self-hosted-圈)
  - [版本 D｜英文精簡版（Show HN / Reddit / 國際開源與 Local-First 社群）](#版本-d英文精簡版show-hn--reddit--國際開源與-local-first-社群)
- [Part 2：各大社團與平台投放建議清單與發佈節奏](#part-2各大社團與平台投放建議清單與發佈節奏)
- [Part 3：預判社群回應與尖銳質疑——完整 QA 應對庫（15 題）](#part-3預判社群回應與尖銳質疑完整-qa-應對庫15-題)

---

## Part 1：四個版本推廣文案（依受眾區分）

### 版本 A｜給一般社群使用者（Threads / Facebook / Dcard / 個人部落格）

> **適用情境**：分享給對現有主流社群軟體感到疲乏、想找回單純社交體驗的一般朋友與網友。

---

**標題參考：我做了一個沒有伺服器的社群軟體「HereOn（在場）」，想把動態牆還給自己**

不知道大家有沒有類似的感覺：明明只是想打開社群看看幾個真正在意的朋友最近過得怎樣，結果滑了十分鐘，看到的卻是一堆演算法硬塞過來的陌生吵架文、情緒農場，還有剛跟朋友聊完就馬上跳出來的廣告。真正在意的那幾個人，動態反而常常被藏到不知道哪裡去。

因為對這種狀況感到有點累了，這段時間我寫了一個開源、免費、完全沒有伺服器的個人社群軟體，名字叫 **HereOn（在場）**。

會取名叫「HereOn（在場）」，其實就是我想做的核心樣子：**「裝置在場才同步，離場就不留痕跡。」**

它跟一般社群軟體不太一樣的地方有幾個：

1. **沒有中央伺服器，也不用註冊帳號**
   不用留手機號碼或 Email。你的手機或電腦本身就是你的空間，照片、貼文、留言、私訊全部只存在你自己的裝置裡，不經過任何大公司的雲端倉庫。
2. **沒有黑箱演算法，但你可以自己調「白箱推薦」**
   動態牆可以隨時一鍵切換成純看時間順序的「最新動態」；如果你想看整理過的推薦，它的推薦引擎也是 100% 跑在你自己的手機裡。每一則貼文為什麼被排在前面都會寫明理由，旁邊還有「推薦調音台」讓你自己拉權重、增減興趣關鍵字，或一鍵清空學習紀錄。
3. **離線與快取可以自己決定**
   在電腦版預設的「嚴格即時模式」下，朋友上線時你們直接加密互通；朋友下線後，他的動態就從你的記憶體清空。手機版則預設提供「本機閱讀快取」避免切去背景畫面就空掉，但你隨時可以關掉或一鍵清除，原作者刪文時也會同步傳送刪文墓碑通知移除。
4. **手機電腦都能用**
   目前已經有 **Android 獨立 App**（不用開電腦就能獨立發圖發影片、加好友、私訊），也有 **Windows / macOS / Linux 免安裝單檔版**（電腦跟手機連同一個 Wi-Fi 掃碼就能共用）。

老實說，這還是很早期的版本（`v0.1.0`），目前還沒有 iOS 版，P2P 軟體也一定有「一開始身邊沒朋友裝會覺得很安靜」的問題。但它已經是可以真的下載、加好友、傳影片、聊私訊的完整軟體了。

如果你也受夠了被演算法牽著鼻子走，歡迎下載試試看，或者來告訴我哪裡很難用、哪裡可以改得更好。

- 程式碼與免費下載（GitHub Releases）：<https://github.com/jrh2025/hereOn>
- 如果你也是工程師，非常歡迎一起研究、開 Issue 或一起維護這個專案。

---

### 版本 B｜給台灣開發者與開源社群（PTT / iThome / Rust Taiwan / 開發者社團）

> **適用情境**：發布在工程師社團、技術論壇，重點放在技術架構誠實拆解、設計取捨與徵求協作夥伴。

---

**標題參考：[分享] HereOn（在場）— 用 Rust + iroh + SQLite 寫一個真正無伺服器的 P2P 社群軟體**

這陣子我做了一個叫做 **HereOn（在場）** 的開源專案，想嘗試一件對主流社群軟體來說有點反直覺的事：**把伺服器、帳號系統、雲端資料庫和黑箱推薦引擎全部拿掉，看看社群軟體還能怎麼運作。**

「HereOn（在場）」代表它的資料哲學：**裝置在場即同步，離場即不留痕跡。**

#### 核心架構現況（已可執行與實測）
- **核心引擎（`hereon-core`，Pure Rust）**：
  - 儲存層使用 `rusqlite`（bundled SQLite + WAL + FTS5 中文 trigram 全文檢索），媒體檔案與 SQLite 分離存放並透過 SHA-256 校驗。
  - 密碼學身分採 Ed25519（`ed25519-dalek 3.0`），本機私鑰以 `Argon2id + XChaCha20-Poly1305` 加密；所有貼文（含編輯版本與媒體雜湊）、留言、表情、刪文墓碑、私訊、好友邀請與區網信標都加上了 Domain Separation 的數位簽章。
  - 網路層採用 **`iroh 1.6.0`**（QUIC + TLS 1.3），直接以 32-byte Ed25519 公鑰撥號。預設使用 `presets::N0` 走區網直連與 UDP 打洞，穿透失敗時回退無狀態加密中繼；若不想經過任何中繼也可切為 `--direct-only`。
  - 區網探索實作了 UDP `47790` Multicast + 子網/全域廣播，同 Wi-Fi 可以免貼邀請碼直接看到「附近在線的人」。
- **跨平台介面（`hereon-node` + React PWA + `hereon-android`）**：
  - 桌面端將 Vite + React 19 PWA 用 `rust-embed` 編進單一執行檔（Axum + SSE）。
  - Android 端透過 `cargo-ndk` 編出 `libhereon_android.so`，由 Kotlin 前景服務（`MulticastLock` + 低延遲 `WifiLock` + `NetworkCallback` 重連）直接在手機本機跑起完整 P2P 節點，完全不依賴電腦。
- **幾個自己覺得比較有意思的實作**：
  1. **本機白箱推薦引擎**：不只是把動態牆退回純時間軸，而是做了一個 100% 跑在本機 SQLite 的推薦計分器（支援繁中 2-3 字滑動詞元萃取、四維權重拉桿、每則貼文附上推薦理由，也可一鍵清空學習紀錄或切回純時間軸）。
  2. **無伺服器多槽位忘記密碼救援**：主密碼之外，另外用 24 碼緊急救援碼（`HRN1-...`）與可選的安全提示問題各自加密同一份私鑰種子，加上 5 次失敗冷卻 30 秒節流，不依賴任何中央寄信伺服器就能救回原公鑰與資料。
  3. **內建 AI 控制介面**：提供本機 MCP（HTTP JSON-RPC 2.0）、REST Tool API 與 WebMCP（`window.HereonAI`），留給想接自己本機 AI 代理的人用（附操作日誌且可隨時關閉）。

#### 幾個技術取捨與目前不足（先坦白說）
- **為什麼不用 ActivityPub / Mastodon？** 聯邦制本質仍是「多伺服器託管」，還是得有人出錢維護主機、扛維運與站台審查，跟「完全無伺服器」的目標不同。
- **目前還缺少什麼 / 需要幫忙的地方**：
  1. Android CI 目前還是 `assembleDebug` 簽章，還沒有正式 Release 簽章與 F-Droid 上架流程。
  2. `hereon-android` 已預留通用 C-ABI，但還沒做 iOS Swift 殼層。
  3. 缺少英文版 UI（i18n）與外部資安／密碼學審查。
  4. 目前還不支援同一把金鑰在手機與電腦雙向自動同步，也沒有多人群組聊天。

目前 GitHub Actions 已能自動產出 Windows / macOS (Apple Silicon) / Linux 執行檔與 Android APK，本機也可以用 `.\scripts\demo-two-nodes.ps1` 一鍵拉起兩個節點實測 P2P 同步與離線記憶體清空。

歡迎對 Rust、P2P、Local-First 或去中心化社群有興趣的朋友來看看原始碼、給點批評建議，如果剛好有某塊你有興趣一起維護，也非常歡迎開 Issue 聊聊或發 PR。

- GitHub：<https://github.com/jrh2025/hereOn>
- 軟體規格書：`docs/SPECIFICATION.md` / 使用手冊：`docs/USER_GUIDE.md`

---

### 版本 C｜給重視隱私與數位自主的族群（數位極簡 / 隱私保護 / Self-hosted 圈）

> **適用情境**：發布在重視數位主權、反監控、極簡生活或網路隱私的討論區與社團。

---

**標題參考：不註冊、不存雲端、連推薦學習紀錄都只留在本機：分享無伺服器社群軟體 HereOn（在場）**

平常在關注數位隱私或去中心化工具時，常常會遇到一個兩難：大平台方便，但你的社交關係、生活照跟瀏覽行為都被做成商業側寫；而多數去中心化方案（例如聯邦制實例），最後還是得信任某個陌生站長的伺服器不會倒、也不會偷看資料庫。

所以我想試著把架構縮到最乾淨：**如果連伺服器都不存在，會怎麼樣？**

這就是 **HereOn（在場）** 想驗證的事情。「在場」的意思是：你和朋友的裝置同時開著、在場時，直接透過端對端加密連線交換動態；一旦離線，電腦版預設的「嚴格即時模式」會直接從記憶體把對方動態清空，不留副本在別人電腦裡。

在設計上，我特別把幾個平常容易被忽略的隱私細節也補上了：
- **「關於我」欄位級遮罩**：個人資料的每一欄（所在地、生日、職業、聯絡方式等）都能個別勾選對好友公開或隱藏；沒勾選的欄位在離開你裝置前就會直接清空，不會送出。
- **簽章刪文墓碑**：如果作者刪了文，就算朋友開啟了離線閱讀快取，對方連線時收到作者簽章的刪文墓碑，一樣會自動抹除該則貼文與媒體檔。
- **把「看什麼」的演算法留在自己裝置**：內建本機白箱推薦，所有點擊、停留、搜尋學習都只存在你自己的 SQLite 裡，絕不上傳；不想要推薦，一鍵切回「最新動態（純時間軸）」或直接一鍵清空學習紀錄。
- **不綁定真實身分**：沒有電話與 Email，靠本機 Ed25519 金鑰對運作，忘記密碼也能靠離線 24 碼救援卡或加密備份 `.hereon-backup` 救回，不需要向任何機構驗證身分。
- **選配純直連模式**：跨網時預設使用 `iroh` 加密中繼協助穿透 NAT（中繼看不到內容也不存資料），若都在區網或不想封包經過中繼，可以一鍵開啟「僅允許直連模式」。

我也想誠實說明它的物理邊界：**沒有軟體能防止對面的人用另一支手機對著螢幕拍照，或修改開源程式碼把看過的東西存下來**——所以 HereOn 不是防呆的秘密保險箱，而是幫你和真實信任的朋友，建立一個不經手科技巨頭與廣告商的安靜空間。

目前專案採 MIT 授權完全開源，你可以自行檢查每一行程式碼或從源碼編譯，也可以直接在 GitHub Releases 下載編譯好的執行檔與 `SHA256SUMS.txt` 自行校驗雜湊。

- 專案首頁：<https://github.com/jrh2025/hereOn>

---

### 版本 D｜英文精簡版（Show HN / Reddit / 國際開源與 Local-First 社群）

> **適用情境**：Hacker News (`Show HN`)、Reddit (`r/rust`, `r/localfirst`, `r/privacy`, `r/selfhosted`) 或 `iroh` 社群。英文技術社群偏好直白、少廢話、先講實作與限制。

---

**Title: Show HN: HereOn – A zero-server P2P social app in Rust (iroh + SQLite + on-device whitebox feed)**

Hi everyone,

I built **HereOn** (from the Chinese 「在場」, meaning *"present on the network"*), an open-source (MIT), zero-server peer-to-peer social app designed around a simple idea: **data syncs when devices are present, and leaves no trace when they go offline.**

I wanted an alternative to centralized social platforms without falling back to federated servers (ActivityPub), where you still rely on instance admins to host, moderate, and keep servers running.

#### How it works
- **Zero-server networking (`iroh 1.6.0`)**: Each desktop or Android device is its own node, dialing peers directly by 32-byte Ed25519 public key over QUIC + TLS 1.3. Cross-NAT connections use hole-punching and fall back to stateless encrypted relays (or `--direct-only` to disable relays completely). UDP multicast/broadcast (`47790`) handles zero-config LAN discovery.
- **Ephemeral vs. optional cache**: On desktop, `strict_ephemeral_mode` is on by default—friends' posts stay in RAM while connected and are wiped when they go offline. On Android, an optional local SQLite cache is enabled by default so switching apps doesn't blank your feed, while still honoring signed deletion tombstones (`PostTombstone` / `CommentTombstone`) from authors.
- **On-device whitebox recommender**: Instead of only offering a chronological feed, HereOn includes a local transparent scoring engine inside SQLite (freshness, manual/learned keywords, media preference, affinity). Every recommended post prints the exact reasons it was ranked, sliders let you tune all 4 weights live, and you can wipe the local learning history or switch to pure chronological mode with one click.
- **Cryptographic identity & serverless recovery**: Ed25519 signed posts/comments/reactions/DMs/friend requests (domain-separated), Argon2id + XChaCha20-Poly1305 encrypted local keys, plus multi-slot offline password recovery (24-char `HRN1-...` recovery key, optional security Q&A, Android biometrics, and encrypted `.hereon-backup` archives).
- **Standalone Android + Portable Desktop**: Pure Rust core (`hereon-core`), Axum + embedded React 19 PWA (`hereon-node`), and a standalone Android APK via `cargo-ndk` + foreground service (`hereon-android`).

#### Honest caveats at `v0.1.0`
- The Android APK in GitHub Releases is currently `assembleDebug`-signed for early testing (release signing & F-Droid are on the wishlist).
- No iOS app yet (though `hereon-android` already exposes C-ABI hooks).
- Currently UI strings are Traditional Chinese (English i18n is very welcome).
- Like any pure P2P social tool, cold-start with no friends online is quiet—there's a two-node local demo script (`.\scripts\demo-two-nodes.ps1`) if you want to test it in 2 minutes.

Repo & Releases: <https://github.com/jrh2025/hereOn>  
Full technical spec (`docs/SPECIFICATION.md`) and user guide (`docs/USER_GUIDE.md`) are in the repo (in Traditional Chinese for now).

I'd genuinely appreciate any architecture critique, security review, or ideas on how to make pure P2P social usable for everyday folks.

---

## Part 2：各大社團與平台投放建議清單與發佈節奏

### 2.1 建議投放平台與社團清單

> 原則：**先求精準交流，不求廣發洗版。** 每一篇貼出後，最好預留 24 小時內有空回覆留言的時間。

#### 一、台灣開發者與開源社群（第一波主力：最容易找到共編者與獲得有用回饋）

| 平台／社團 | 建議文案 | 該社群在意的重點 | 注意事項與版規提醒 |
| :--- | :--- | :--- | :--- |
| **PTT `OpenSource` / `Soft_Job` / `Linux` 版** | 版本 B | 實作細節、架構取捨、是否真的能跑、測試覆蓋率 | 務必詳讀各版版規（如自介／作品分享分類標籤），語氣克制、坦誠說明不足最受 PTT 歡迎 |
| **iThome 邦幫忙 / 技術部落格** | 版本 B 延伸長文 | 「踩坑過程」與「工程決策」 | 很適合寫成一篇《為什麼我用 Rust + iroh + SQLite 做一個無伺服器社群軟體》開發紀錄，長尾搜尋效果極佳 |
| **FB：Rust Taiwan / 台灣軟體工程師交流社團 / 獨立開發者社團** | 版本 B | 跨平台 Rust + Android NDK 整合、`iroh` 實戰經驗、UI 截圖 | **一定要附 2～3 張清楚介面截圖或 30 秒實測短片**，純文字在 FB 觸及與互動都會差很多 |
| **COSCUP / MOPCON / 開源社群 Telegram / Discord 群** | 版本 B（精簡） | 是否有明確的 `good first issue`、授權條款、怎麼貢獻 | 先在群裡自我介紹並問一下是否方便分享 Side Project，不要一進群就丟連結 |

#### 二、台灣一般社群與科技生活討論區（第二波：找尋第一批真實測試使用者）

| 平台／社團 | 建議文案 | 該社群在意的重點 | 注意事項與版規提醒 |
| :--- | :--- | :--- | :--- |
| **Threads / 個人 Facebook** | 版本 A | 對演算法的共鳴、操作會不會太難、手機能不能直接裝 | 適合拆成 2～3 則串文：第一篇講故事與截圖，留言放下載連結，減少被限流或誤判廣告的機率 |
| **Dcard（軟體工程師版 / 3C 版 / 閒聊版）** | 版本 A＋B 微調 | 學生／年輕族群很在意「沒有廣告」跟「手機好不好裝」 | 注意各版是否禁止外連宣傳；先分享理念與實測畫面，回應有人詢問再補連結更安全 |
| **Facebook 數位極簡 / 隱私保護 / 資安交流社團** | 版本 C | 隱私邊界、是否真的無伺服器、中繼站看得到什麼、有沒有開源可檢驗 | 這類社團對安全宣稱很嚴格，**主動坦白「公開中繼看得到連線中繼資料、防不了截圖」反而會贏得尊重** |

#### 三、國際技術與 Local-First 社群（第三波：當英文介面或英文說明就緒後）

| 平台／社團 | 建議文案 | 該社群在意的重點 | 注意事項與版規提醒 |
| :--- | :--- | :--- | :--- |
| **Hacker News (`Show HN`)** | 版本 D | 架構簡潔度、能不能馬上編譯或下載試跑、作者親自回覆討論 | 建議先等英文 README 或至少英文 UI 補齊再投 `Show HN`，討論度會差非常多 |
| **Reddit (`r/rust`, `r/localfirst`, `r/privacy`, `r/selfhosted`)** | 版本 D | `r/rust` 看重 Crate 設計與實測；`r/localfirst` 看重資料同步與 CRDT/SQLite；`r/privacy` 看重 Threat Model | 切忌同一分鐘跨 4 個 Subreddit 連發，容易被擋；間隔幾天分開發，並針對每個版微調開頭 |
| **iroh 官方 Discord（Showcase 頻道）** | 版本 D（精簡） | 實務上如何結合 `iroh` + Android 前景服務 + UDP 區網探索 | 這是最懂 `iroh` 技術的社群，甚至有機會獲得官方團隊對連線效能或中繼設定的直接建議 |

---

### 2.2 建議的三波段發佈節奏

1. **第一波（第 1 週）：台灣開源與工程師小圈子（PTT / FB Rust 圈 / iThome）**
   - 目的：請同好幫忙測 Windows / macOS / Linux / Android 安裝流程、抓第一輪閃退或防火牆問題、徵求早期共同維護者。
2. **第二波（第 2～3 週）：修完第一波回報的安裝痛點後，再發往一般使用者與隱私社群（Threads / Dcard / 隱私社團）**
   - 目的：確認一般人下載 APK 後真的能順利加到好友並看到畫面，避免第一印象就卡在操作門檻。
3. **第三波（完成英文界面與 Android Release 正式簽章後）：投向 `Show HN`、Reddit 與國際社群**
   - 目的：國際技術圈對「非英文介面 + Debug 簽章 APK」比較嚴格，先補齊這兩塊再出海，成功率高非常多。

### 2.3 發文前檢查清單

- [ ] 準備 3～4 張清楚畫面截圖（動態牆推薦理由、推薦調音台拉桿、好友掃碼／附近在線的人、密碼學簽章驗簽展開）或一支 45 秒實錄短片。
- [ ] 在 GitHub 開好 **Discussions**（置頂一串「新手測試交換名片區」）並整理 5～8 個 `good first issue`。
- [ ] 親自再試下載一次 GitHub Releases 裡的最新 `.exe` 與 `.apk`，確認沒有打包問題。
- [ ] 若條件允許，掛一個常駐體驗節點（例如家裡舊電腦），把名片放在 Discussions 讓剛裝好的陌生測試者有對象可以立刻測試連線。

---

## Part 3：預判社群回應與尖銳質疑——完整 QA 應對庫（15 題）

以下預先模擬各大社群最可能出現的質疑、酸言或好奇提問，附上「對方真正在意什麼」與「建議的誠懇回覆」。你可以視討論語氣自由調整後直接回覆。

---

### 一、架構與「無伺服器」質疑

#### Q1：『你說「完全無伺服器」，但 `iroh` 跨網還不是會連到公開中繼站？這算什麼無伺服器？』
- **對方在意的點**：技術人對「Zero-Server」四個字特別敏感，如果架構中有中繼節點卻不講清楚，會被認為在偷換概念。
- **建議回覆**：
  > 這點我非常同意要講清楚，不能含糊帶過。HereOn 說的「無伺服器」，指的是**沒有中央帳號伺服器、沒有雲端資料庫、也沒有內容儲存與審查主機**。
  > 在同一區網或一般支援 UDP 打洞的環境下，兩台裝置是直接點對點連線；只有在雙方都卡在嚴格對稱型 NAT 或防火牆後面時，`iroh` 才會透過公開無狀態中繼轉發封包。這個中繼只轉送 TLS 1.3 + QUIC 加密後的密文，它解不開內容，也不會存任何貼文或好友關係。
  > 如果你非常介意任何第三方中繼節點，也可以在設定裡開啟「僅允許直連模式（`--direct-only`）」，就會徹底關閉中繼功能——只是代價是在某些電信或公司防火牆下會連不到彼此，這就是物理網路的現實取捨。

#### Q2：『P2P 沒有伺服器暫存，那我朋友關機睡覺了，我不就看不到他發的東西，連私訊都傳不過去？』
- **對方在意的點**：這是所有純 P2P 社群軟體最根本的可用性疑問——「非同步閱讀」怎麼辦？
- **建議回覆**：
  > 對，這正是 HereOn 刻意做出的取捨，也是它名字叫「在場」的原因。
  > 在電腦端預設的「嚴格即時模式」下，真的就是雙方在場才看得到，對方一離線就會從記憶體清掉；而為了讓手機日常使用不會那麼不方便，Android 版首次啟動會預設開啟「本機閱讀快取」，只要你們曾同時在線同步過，即使對方後來休眠或關掉，你本機還是看得到已經同步過來的內容（但若對方之後刪文，下次連上會收到刪文墓碑同步抹除）。
  > 至於離線傳訊與離線加好友：如果你發送私訊或好友邀請時對方不在線上，訊息會留在你自己的待送佇列，等你們下次同時在線就會自動補送。它確實不適合當成「24 小時隨傳隨到、對方關機也能秒收」的通訊軟體，而是比較像「朋友都拿著手機在線時，一起出現聊幾句的空間」。

#### Q3：『市面上已經有 Mastodon、Nostr、Bluesky、Matrix 了，幹嘛重造輪子？』
- **對方在意的點**：專案存在的必要性與差異化，是不是只是拿現有協定套個殼。
- **建議回覆**：
  > 這幾個專案都非常成熟，生態也比 HereOn 大得多，我沒有要跟它們比生態規模。只是它們各自的結構不太一樣：
  > - **Mastodon / ActivityPub / Matrix**：本質上是聯邦多伺服器架構，還是要找人架主機、付機房錢，也要接受站長的管理規則。
  > - **Nostr**：雖然是用金鑰當身分，但貼文主要是寫到一堆公開 Relay 伺服器上，資料一樣長期留在外部 Relay。
  >
  > HereOn 想試的是比較極端一點的路線：**不要伺服器、也不要把貼文存到公開 Relay**，只用手機跟電腦本身組成點對點連線；同時又想保留「如果我想看系統幫我篩選整理好的動態，演算法能不能直接跑在自己手機裡且透明可調」。把它當成一種不同路線的實驗會比較貼切。

---

### 二、隱私、資安與信任質疑

#### Q4：『還要下載來路不明的 APK，而且我看到 Release 裡面還是 `assembleDebug` 簽章，誰敢裝？』
- **對方在意的點**：資安意識高的使用者對未知來源 APK 與 Debug 簽章會立刻拉起警報，這是完全合理的擔憂。
- **建議回覆**：
  > 你的警覺是完全對的，我不會建議大家無條件信任任何陌生 APK。
  > 現階段 `v0.1.0` 確實只是早期公開測試版，為了方便快速驗證實機功能，CI 裡暫時是用 `assembleDebug` 產出的 APK，還沒走正式 Release Keystore 簽章與 F-Droid 上架（這個限制我們也直接寫在規格書最後一章）。
  > 目前你可以做到兩件事來降低風險：第一，所有程式碼都在 GitHub 上（MIT 開源），裡面怎麼連網路、開了什麼權限都能直接檢視，也可以用 `scripts/build-android.ps1` 自己從源碼編譯；第二，GitHub Releases 是由 `.github/workflows/release.yml` 公開自動建置並附上 `SHA256SUMS.txt` 的。未來正式 Release 簽章與可重現建置也是我們最想優先補上的環節，如果有熟悉 F-Droid 發佈流程的朋友願意協助，非常歡迎！

#### Q5：『你說「離場不留痕跡」，但對面的人直接手機截圖，或打開本機快取、自己改原始碼不就留著了？』
- **對方在意的點**：戳破「技術上能不能 100% 防止對方留存」，看看作者是不是在吹牛。
- **建議回覆**：
  > 完全沒錯，**任何軟體都防不了對面的人拿另一支手機翻拍或截圖**，也防不了對方自己改開源程式碼把收到的資料寫進硬碟——這點我在文件裡也有老實寫明。
  > 「離場不留痕跡」解決的不是「防君子不防小人的極端敵對關係」，而是兩件事：第一，**沒有第三方平台雲端伺服器幫你永久存檔與挖礦**；第二，**在預設的正常好友互動裡，你的裝置不在線，貼文就不會一直躺在別人的硬碟裡**（而且刪文墓碑也能請有開快取的朋友端自動清理）。它比較像是尊重彼此的社交默契，而不是軍規閱後即焚。

#### Q6：『沒有伺服器，那我手機掉進水裡、壞掉，又剛好忘記密碼，我的帳號跟好友不就全沒了？』
- **對方在意的點**：擔心無伺服器設計會不會一不小心就「永久鎖死、資料全滅」，一般人承受不起這種風險。
- **建議回覆**：
  > 這個痛點我花了不少時間處理。因為真的沒有中央伺服器能寄重設密碼信，所以分成兩種狀況：
  > 1. **手機還在，只是忘記密碼**：建立身分時會發一張 24 碼緊急救援碼（`HRN1-...`），也可以設定安全提示問題或手機指紋／人臉解鎖，用其中任何一個就能重設主密碼，原本的公鑰、好友名單跟貼文全部都會留著。
  > 2. **手機整支壞掉或換新機**：唯一的辦法是在平常就偶爾進設定按下「匯出加密備份」，會產出一個單檔 `.hereon-backup`（含資料庫和圖片影片），自己存到隨身碟或雲端硬碟。換手機時匯入這個檔案並輸入備份密碼，就能無痛搬家。
  > **但如果手機壞了、沒備份、又忘了密碼和救援碼，那就真的救不回來**——這是完全掌握自己資料主權必須一起承擔的責任。

#### Q7：『沒有平台審查機制，那如果有人拿來發違法內容或一直騷擾別人怎麼辦？』
- **對方在意的點**：擔心去中心化平台會不會變成三不管地帶，或強迫接收到不想看的陌生內容。
- **建議回覆**：
  > HereOn 的關係模型跟公開廣場型社群不太一樣，它預設是「雙向核准的好友制」——沒有經過你按下同意的人，根本連進不了你的節點，也送不出貼文給你。
  > 即使是「公開探索（兩跳）」的功能，也只會經由你信任的「直接好友」轉推公開貼文，一旦對某位原作者感到不適，一鍵封鎖該公鑰就會立刻阻斷與過濾對方的所有內容；本機端也可以設定關鍵字靜音規則。每個人只為自己裝置裡存放和看到的內容負責，不會有一個陌生人可以隨便洗版到全網使用者身上。

---

### 三、使用體驗與產品定位質疑

#### Q8：『可是我身邊根本沒人在用啊，裝完打開一片空白要怎麼玩？』
- **對方在意的點**：所有新社群軟體最殘酷的「冷啟動（孤島效應）」。
- **建議回覆**：
  > 這是所有新社群工具最現實的問題，我完全承認。因為沒有中央大廳可以一打開就滑陌生人貼文，如果只是自己一個人下載打開，一開始確實會很安靜。
  > 目前可以先用兩種方式體驗看看：如果你有電腦，可以同時跑起 `scripts/demo-two-nodes.ps1`，一分鐘就能在本機開兩個獨立節點互加好友、體驗照片同步與離線清空；另外我也在 GitHub Discussions 開了一個交換測試名片的討論串，如果你願意試試看跟其他早鳥測試者連線互動，歡迎來那邊留名片或找大家連線。當然，最理想的用法還是拉一兩個最常聊天的朋友或另一半一起裝來當私人小圈子。

#### Q9：『手機背景一直開著 P2P 節點，不會超耗電、吃爆行動網路流量，而且鎖屏就斷線嗎？』
- **對方在意的點**：對手機續航、發熱與實際穩定度的疑慮（做過 Android 背景開發的人一定會問）。
- **建議回覆**：
  > 這個確實很有挑戰，不敢說已經做到完美。目前 Android 端有開一個 Data Sync 前景服務加上低延遲 WifiLock，並用 Android 的 `NetworkCallback` 在切 Wi-Fi / 4G / 5G 時觸發即時重連，心跳間隔與封包都壓得比較小（純文字和控制封包很小，圖片影片是你點進去看或同步時才按需傳）。
  > 但老實說，各家 Android 手機（特別是部分品牌的激進省電系統）對背景程序的限制很嚴格，長時間鎖屏後還是可能會被系統休眠，需要到電池設定改成「不最佳化」才會比較穩定；也因為這樣，手機端預設才會開啟本機閱讀快取，避免每次切換回來動態牆都是空的。這塊很需要大家在不同廠牌手機上幫我實測回報耗電跟斷線狀況。

#### Q10：『為什麼沒有 iOS 版？只做 Android 跟電腦怎麼推一般朋友？』
- **對方在意的點**：身邊很多朋友用 iPhone，跨不了平台就推不動朋友圈。
- **建議回覆**：
  > 這真的是一大遺憾。主要原因很實際：iOS 開發需要 macOS 環境、Apple 開發者帳號年費，加上蘋果對 App 背景長期常駐網路的限制比 Android 嚴格很多，個人開發初期我只能先集中把 Android 獨立節點與桌面端跑通。
  > 不過在架構上，`crates/hereon-android` 已經預留了給 iOS Swift / XCFramework 呼叫的 C-ABI 介面（`hereon_mobile_start` / `stop` / `network_changed`），核心邏輯也不用重寫。暫時如果 iPhone 朋友想體驗，可以先在電腦跑 `hereon-node`，再用 iPhone 掃設定頁的「區網配對 QR Code」把介面加到主畫面用 PWA 操作；也誠徵有興趣挑戰 iOS 封裝與背景保活的開發者一起加入。

#### Q11：『你們不是主打反對演算法嗎？怎麼還做了一個「為你推薦」功能？』
- **對方在意的點**：擔心是不是「嘴上說不要演算法，身體卻很誠實」，最後又變成一樣的資訊繭房。
- **建議回覆**：
  > 我覺得大家真正討厭的不是「幫我把想看的東西挑出來」，而是**「不知道誰在背後偷改排序、把我想看的朋友藏起來、還拿我的行為去賣廣告」**。
  > HereOn 的設計是把選擇權還給你：動態牆頂端永遠都有一個「最新動態（純時間軸）」按鈕，一點就能完全關掉排序；而就算你打開「為你推薦」，那套計分公式也全部寫在開源程式碼 `recommender.rs` 裡、100% 跑在你自己手機上的 SQLite。它會老實告訴你「這篇是因為符合你設定的『咖啡』關鍵字加上『常互動好友』才排在前面」，四個維度的權重拉桿你可以隨時自己拉，學到的紀錄也能一鍵刪光。

---

### 四、開源維護、動機與 AI 整合質疑

#### Q12：『看起來像個人 Side Project，會不會推一推三個月後作者忙了就棄坑？』
- **對方在意的點**：投入時間試用或把資料放進去，結果專案沒人維護。
- **建議回覆**：
  > 坦白講，任何個人發起的開源專案都不敢拍胸脯保證十年不倒，我能給的承諾比較務實：
  > 1. **架構上故意不綁死官方維運**：因為沒有中央伺服器，就算有一天我真的沒時間更新，只要軟體已經編譯好在你電腦或手機裡，你們朋友之間照樣能連線運作，不會因為作者停更或關伺服器而全體斷線。
  > 2. **MIT 徹底開源**：程式碼與規格書都完整公開，資料也是標準的單一 SQLite 檔案和加密備份，永遠不會被鎖在封閉格式裡。
  > 3. 也因為不希望這只是我一個人的實驗，這次才特別整理出完整的規格書與手冊，希望能慢慢找到幾位理念相近的共同維護者一起走下去。

#### Q13：『免費、沒廣告、不收個資，你做這個到底要賺什麼？以後做大了會不會還是開始收費或塞廣告？』
- **對方在意的點**：網路產品常見的套路——初期免費圈地，後期開始變現賣資料。
- **建議回覆**：
  > 會想做成「沒有伺服器」，其實也剛好回答了這個問題——**因為沒有伺服器，所以我不需要每個月燒雲端主機費和頻寬費，也就沒有「不收廣告費就活不下去」的壓力。**
  > 它從架構上就無法偷賣使用者資料或強迫插廣告，因為你的資料根本不會經過我這邊，程式碼也是 MIT 開源的，如果我哪天偷偷塞廣告，任何人都可以直接 fork 一份沒有廣告的版本。目前單純就是自己對現在的社群環境感到疲憊，想做出一個自己真的願意日常使用的工具。

#### Q14：『如果我想幫忙開發、修 UI、改英文介面或做測試，該從哪裡開始？』
- **對方在意的點**：有熱忱的開發者或非工程師想參與，需要明確的切入點。
- **建議回覆**：
  > 非常感謝！可以先看 Repo 裡的 `docs/SPECIFICATION.md` 了解整體分層，想寫程式的話：
  > - **Rust 後端／P2P／資安**：看 `crates/hereon-core/`，可以從跑 `cargo test --workspace` 和 `.\scripts\demo-two-nodes.ps1` 開始，目前很需要密碼學與 P2P 邊界條件的 Review。
  > - **前端介面（React + TypeScript + Tailwind）**：看 `web/src/`，目前最急需多語系 i18n（尤其是英文介面）與操作細節優化。
  > - **Android / iOS 原生**：協助整理正式 Release 簽章、F-Droid 準備，或是挑戰 `hereon-android` C-ABI 的 iOS 殼層。
  > - **非程式貢獻一樣重要**：幫忙在不同品牌手機實測回報 Bug、協助測試使用手冊看不懂的地方，或提出你覺得真實生活裡好用的功能建議，直接開在 GitHub Issues 就可以了！

#### Q15：『既然主打隱私，為什麼裡面還要內建「AI 助手（MCP）」介面？這不會把我的隱私送給 AI 公司嗎？』
- **對方在意的點**：看到「AI 助手」四個字就擔心聊天內容是不是偷偷被餵去訓練模型。
- **建議回覆**：
  > 很重要的疑問！HereOn **本身沒有內建任何連線到雲端 AI 的程式碼**，它絕不會主動把你的貼文或私訊傳給任何 AI 公司。
  > 設定頁裡看到的 MCP / REST 介面，是一個**預設只開在自己電腦本機（`127.0.0.1`）的選用橋接器**，而且有一把獨立的金鑰和開關控制，也有最近 30 筆的操作稽核紀錄。用意是給已經在用**本機模型（例如 Ollama）或自己信任的桌面 AI 代理**的使用者，讓他們可以自己決定要不要授權工具幫忙整理動態或代發貼文。如果你完全不用 AI 助手，在設定頁一鍵關掉這個權限，這條通道就會徹底拒絕所有連線。
