# **《Hereon》 完全無伺服器去中心化社群平台：架構規劃報告**

## **一、 專案願景與核心主張**

本專案旨在建構一套能取代現有集中式社群媒體（如 Meta 旗下的 Facebook、Instagram）的新世代去中心化平台。針對傳統平台在資料壟斷與流量操縱上的結構性問題，本次修訂確立以下四大核心主張：

* **完全無伺服器（Zero-Server）**：徹底消除中心化與聯邦式節點伺服器，不依賴任何第三方託管機構負責儲存、轉發或審查內容。  
* **擺脫黑箱演算法（Algorithm-Free / User-Controlled Feed）**：杜絕商業平台為了廣告收益與停留時間所設計的黑箱推薦機制，將「看什麼內容、以何種順序看」的決定權 100% 歸還給使用者。  
* **絕對的資料主控權**：每位使用者的手機或電腦即為獨立節點，所有文字與影音資料皆留存於個人本機，以單一 **SQLite** 資料庫統一管理，離線即不可存取。  
* **完整的多媒體社群體驗**：原生支援純文字貼文、外部超連結、相片與影片的發布與即時分享，兼顧隱私主權與日常互動的豐富度。

## **二、 破除黑箱演算法：透明可控的資訊流設計**

傳統商業社群（如 Meta 體系）的演算法核心目標在於「最大化廣告曝光與情緒互動」，這導致使用者經常面臨莫名其妙的推薦內容、真正想看的朋友貼文被隱藏、莫名遭降觸及率（Shadowban），或是被迫接收大量演算法餵養的陌生資訊。本架構從底層徹底移除雲端推薦引擎，改採**本機決定論（Local-First Feed）**：

* **預設純時間軸排序（Strict Chronological Order）**：所有已授權好友的貼文嚴格依照發布時間由新到舊排列。沒有平台介入加權、沒有系統偷偷過濾，只要對方在線且發布貼文，就能確保完整送達。  
* **使用者自訂分圈視角（Custom Circles）**：使用者可在本機端自行將好友歸類（例如「家人」、「摯友」、「專業同好」、「校園社群」），切換群組即可精準閱讀特定圈子的動態，完全不受外部演算法干擾。  
* **透明的本機篩選與靜音規則**：若使用者想進一步整理版面，所有規則（如特定關鍵字置頂、暫時隱藏特定標籤、只看含圖片或影片的貼文）皆於本機 SQLite 透過明確的條件查詢執行，規則完全透明且可隨時一鍵關閉。  
* **無跨站追蹤與行為側寫**：系統不收集使用者的停留秒數、滑動速度或點擊偏好，徹底終結「剛聊完某件事就跳出相關廣告」的監控體驗。

## **三、 技術路線與極簡連線決策**

針對分散式社群的工程權衡，本專案排除聯邦宇宙架構與複雜快取，定調為純點對點（Pure P2P）的極簡實作路線：

* **排除聯邦式開源框架（如 Friendica、Mastodon）**：這類基於 ActivityPub 協定的框架雖具備成熟社群生態，但本質仍是「多伺服器託管」，依然需要維護伺服器主機、承擔維運成本與節點管理者的審查風險，無法達成真正的無伺服器目標。  
* **採納「離線即不可存取」的極簡連線哲學**：雖然曾評估透過朋友裝置進行點對點快取（P2P Caching）以解決離線讀取問題，但該機制會引入資料同步衝突、朋友端空間佔用與原文刪除後難以徹底銷毀的隱私漏洞。考量現代智慧型手機幾乎維持 24 小時開機與連網，直接採用「裝置在線即同步讀取、離線即中斷存取」的模型，能將分散式協調的工程複雜度降至最低，並確保資料主權不外流。

## **四、 本機資料架構定案：SQLite 資料庫與傳輸規格**

將本機儲存層明確鎖定為 **SQLite**，是無伺服器架構中最具前瞻性與實用價值的工程決策：  
**採用 SQLite 的核心優勢**

* **單一檔案與極致可攜性**：使用者的全部貼文紀錄、好友名錄與索引皆封裝於單一 .db 檔案中，零外部服務依賴，日後換機或備份只需加密複製這一個檔案即可完成。  
* **內建高效全文檢索（FTS5）**：無需任何雲端搜尋伺服器，使用者可直接透過 SQLite 內建的 FTS5 模組，在毫秒內精準搜尋本機所有歷史貼文、超連結與備註。  
* **跨平台與 ACID 交易保證**：無論未來開發目標是行動端原生 App（Android / iOS）、桌面端執行檔（Windows / macOS），或是瀏覽器端單檔應用（透過 SQLite WASM 結合本機檔案系統），皆能使用同一套標準 SQL 結構，並確保手機斷電或斷網時資料絕不損毀。  
* **檔案分離儲存原則**：為避免大型相片與影片造成 .db 檔案過度膨脹與讀寫效能下降，SQLite 僅儲存貼文結構、檔案本機路徑與 SHA-256 校驗雜湊值，實際的多媒體二進位檔案則存放於本機專屬媒體資料夾。

**本機 SQLite 核心資料表結構草案**

```sql
-- 1. 本機使用者身分表（無帳號密碼，採非對稱金鑰）
CREATE TABLE local_identity (
    pubkey TEXT PRIMARY KEY,          -- Ed25519 公開金鑰（全球唯一身分識別）
    privkey_encrypted TEXT NOT NULL,  -- 經本機密碼或生物辨識加密儲存的私鑰
    display_name TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

-- 2. 好友白名單與自訂分圈表（取代演算法控制可見範圍）
CREATE TABLE peers (
    peer_pubkey TEXT PRIMARY KEY,
    alias TEXT NOT NULL,              -- 自訂暱稱
    circle_tag TEXT DEFAULT '預設',   -- 自訂分圈（如：親友、同好）
    is_allowed INTEGER DEFAULT 1,     -- 1: 允許連線瀏覽，0: 封鎖或靜音
    last_connected_at INTEGER
);

-- 3. 貼文主表（支援純文字與超連結，純時間軸排序依據）
CREATE TABLE posts (
    post_id TEXT PRIMARY KEY,         -- UUID 或內容雜湊值
    author_pubkey TEXT NOT NULL,      -- 發文者公鑰
    content_text TEXT,                -- 純文字內容
    links_json TEXT,                  -- JSON 陣列儲存外部超連結與標題
    created_at INTEGER NOT NULL,      -- Unix Timestamp（純時間軸排序主鍵）
    signature TEXT NOT NULL           -- 作者私鑰數位簽章（供接收端防偽驗證）
);

-- 4. 多媒體索引表（相片、影片與本機路徑關聯）
CREATE TABLE media_assets (
    media_id TEXT PRIMARY KEY,
    post_id TEXT NOT NULL,
    media_type TEXT NOT NULL,         -- 'image' 或 'video'
    mime_type TEXT NOT NULL,
    local_path TEXT NOT NULL,         -- 本機檔案相對路徑
    file_hash TEXT NOT NULL,          -- SHA-256 校驗碼，確保點對點傳輸無損
    size_bytes INTEGER NOT NULL,
    FOREIGN KEY (post_id) REFERENCES posts(post_id) ON DELETE CASCADE
);

-- 5. 本機高速全文檢索虛擬表（純本機搜尋，零伺服器參與）
CREATE VIRTUAL TABLE posts_fts USING fts5(
    post_id UNINDEXED,
    content_text,
    links_json
);

-- 建立時間軸查詢索引，確保純時間排序極速載入
CREATE INDEX idx_posts_timeline ON posts(created_at DESC);
```

**點對點傳輸封包規格（JSON）**  
當兩台已授權的裝置透過區域網路（Wi-Fi Direct / 藍牙）或跨網點對點通道（WebRTC DataChannel）建立連線時，雙方會將上述 SQLite 紀錄序列化為標準 JSON 封包並附上 signature 數位簽章進行交換，接收端驗證簽章無誤後，即時呈現於純時間軸介面上。

## **五、 後續實作推進路徑**

為確保概念能穩健落地，建議分三階段建構最小可行性原型（MVP）：

1. **第一階段：本機 SQLite 核心與純時間軸介面**  
2. 實作本機 .db 初始化、Ed25519 公私鑰簽章模組、多媒體本機讀寫，以及具備「純時間軸排序」、「分圈切換」與「FTS5 關鍵字搜尋」的無演算法瀏覽介面。  
3. **第二階段：點對點連線與即時同步驗證**  
4. 在兩台測試裝置之間建立無伺服器點對點傳輸通道（如 WebRTC 搭配去中心化尋址，或近距離區域網路直連），驗證「在線即時拉取貼文與圖影、離線自動中斷」的運作邏輯與 SHA-256 檔案完整性檢查。  
5. **第三階段：權限控管與離線備份工具**  
6. 完成基於公鑰交換（例如掃描 QR Code 加入好友）的白名單授權流程，並內建一鍵匯出加密 .db 與媒體資料夾的個人資產備份機制。

選擇 **Rust** 作為本專案的首選開發語言，與「完全無伺服器、本機 SQLite 儲存、擺脫黑箱演算法」的架構願景高度契合。以下為基於 Rust 生態系重構的技術選型、專案分層架構與第一階段核心程式碼藍圖。

## **一、 採用 Rust 作為核心技術棧的戰略優勢**

* **極低系統負荷與長期常駐優勢**：本系統採「裝置在線即同步、離線即中斷」模型，要求應用程式具備極低的記憶體與電力消耗。Rust 無垃圾回收（GC）停頓與零成本抽象的特性，非常適合在背景 24 小時穩定維持點對點連線。  
* **零外部依賴的單一可攜執行檔**：透過靜態連結機制，可將應用程式邏輯、使用者介面與 SQLite 引擎打包為單一執行檔，無需在終端裝置預先安裝執行環境或資料庫服務；搭配 GitHub Actions 雲端自動化編譯流程，即可直接產出免安裝的 Windows 可攜式 .exe 進行實機測試。  
* **核心邏輯跨平台複用**：將 SQLite 讀寫、Ed25519 數位簽章與點對點傳輸封裝為獨立的純 Rust 核心函式庫（Core Crate），未來擴展至 Android 或 iOS 原生手機端時，可直接透過 FFI 綁定複用同一套底層邏輯，大幅降低維護成本。  
* **記憶體安全與加密可靠度**：去中心化節點直接面對網路封包解析與私鑰管理，Rust 的所有權機制能在編譯階段消弭緩衝區溢位與資料競爭等高風險漏洞。

## **二、 Rust 核心生態與套件選型**

針對本機資料層、密碼學驗證、點對點通訊與操作介面，以下選定目前最成熟且維護活躍的 Rust 套件組合：

* **本機資料庫層：**rusqlite**（0.43.0，啟用** bundled **特性）**  
  * 啟用 bundled 特性後，編譯器會直接將最新版 SQLite 原始碼靜態編譯進執行檔，徹底避免使用者電腦或手機缺少 sqlite3.dll 等系統函式庫的問題。  
  * 原生支援交易安全、WAL 並行讀寫模式與 FTS5 全文檢索；若後續希望對本機 .db 檔案整庫加密，亦可直接切換為內建的 bundled-sqlcipher 特性。  
* **身分認證與數位簽章：**ed25519-dalek**（2.x 或 3.0.0）**  
  * 純 Rust 實作符合 RFC 8032 標準的 Ed25519 演算法（32 位元組公私鑰、64 位元組簽章），提供 SigningKey 與 VerifyingKey 強型別介面。  
  * 內建常數時間運算以防範側信道攻擊，且預設啟用 zeroize 機制，當私鑰物件離開作用域時會自動清除記憶體痕跡；新專案若欲與新版 iroh 依賴對齊，可直接採用 3.0.0（搭配 getrandom），或先以廣泛相容 rand 0.8 的 2.x 版本快速驗證。  
* **點對點網路傳輸層（第二階段主力）：首推** iroh**（1.6.0），備選** libp2p**（0.57.1）**  
  * iroh 1.x 系列已具備通訊協定與 API 穩定性承諾，其核心設計是「以 32 位元組 Ed25519 公鑰取代 IP 位址進行撥號」，即使裝置在 Wi-Fi 與 5G 網路間切換或變更 NAT 環境，仍能自動維持連線。  
  * 底層基於 QUIC 與 TLS 1.3 提供原生端到端加密與雙向身分驗證；區網內直接點對點通訊，跨網時自動執行 UDP 打洞（NAT Traversal），僅在嚴格防火牆阻擋時回退至無狀態公開中繼節點轉發密文封包（中繼節點無法解密且不儲存資料）。  
  * 生態內建 iroh-blobs（基於 BLAKE3 內容尋址的大檔案傳輸，適合相片與影片分享）與 iroh-gossip（低耗能發布訂閱機制，適合手機端運作），極度契合無伺服器社群需求。  
  * 若未來追求完全不經任何中繼輔助的傳統分散式雜湊表（DHT）架構，則可評估老牌模組化點對點網路庫 libp2p（0.57.1）。  
* **桌面端原型介面層：**eframe **/** egui**（0.36.2）搭配** rfd  
  * eframe 為純 Rust 打造的即時模式（Immediate Mode）跨平台 GUI 框架，不依賴龐大的瀏覽器執行環境，能同時編譯至 Windows、macOS、Linux、Android 與 WebAssembly（需注意 0.36 系列要求 Rust 1.95 以上與 edition \= "2024"）。  
  * 程式碼與介面狀態完全同步、心智負擔低，可輕鬆實作亮色日光主題、字體即時縮放、可收合側邊欄與純時間軸貼文串流，並搭配 rfd 呼叫系統原生檔案對話框以選取本機相片與影片。

## **三、 Cargo Workspace 模組化專案結構**

為確保桌面原型能平滑演進至手機端與第二階段 P2P 連線，建議一開始即採用 Rust Cargo Workspace 將「核心引擎」與「介面層」徹底解耦：

```
p2p-social-rust/
├── Cargo.toml                  # Workspace 總設定（統一管理依賴版本）
├── .github/
│   └── workflows/
│       └── build-windows.yml   # GitHub Actions 雲端自動編譯 Windows 可攜式 .exe
├── crates/
│   ├── social-core/            # 【純 Rust 核心庫】零介面依賴，未來可直接給手機端 FFI 呼叫
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── crypto.rs       # Ed25519 公私鑰生成、貼文簽章與防偽驗證
│   │       ├── db.rs           # SQLite 初始化、WAL 設定、純時間軸查詢與 FTS5 全文檢索
│   │       ├── models.rs       # Post、Peer、MediaAsset 標準資料結構與 JSON 序列化
│   │       └── p2p.rs          # （第二階段預留）iroh Endpoint 與 iroh-blobs 同步介面
│   └── social-desktop/         # 【桌面端可攜程式】eframe / egui 亮色介面
│       ├── Cargo.toml
│       └── src/
│           └── main.rs         # 無演算法時間軸、分圈切換、發文器、搜尋列與媒體預覽
└── data/                       # 執行期自動生成（單檔 social.db + media/ 多媒體資料夾）
```

## **四、 第一階段核心原型程式碼藍圖**

以下呈現第一階段最核心的 social-core 實作骨架，涵蓋零依賴 Cargo.toml 依賴定義、Ed25519 數位簽章防偽機制，以及透過 SQLite 實作「嚴格時間軸排序、分圈篩選、零黑箱演算法」的資料存取層。  
**核心模組** crates/social-core/Cargo.toml **範例**

```
[package]
name = "social-core"
version = "0.1.0"
edition = "2024"

[dependencies]
rusqlite = { version = "0.43.0", features = ["bundled"] }
ed25519-dalek = { version = "2", features = ["rand_core"] }
rand = "0.8"
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"
sha2 = "0.10"
hex = "0.4"
chrono = "0.4"
uuid = { version = "1", features = ["v4"] }
```

*(註：上述* ed25519-dalek *2.x 與* rand 0.8 *組合便於第一階段快速驗證；進入第二階段引入* iroh 1.6 *時，可統一升級至* ed25519-dalek 3.0 *並改用* getrandom *以與* iroh *內部金鑰型別完全對齊。)*  
**核心引擎** crates/social-core/src/lib.rs **骨架範例**

```rust
use chrono::Utc;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand::rngs::OsRng;
use rusqlite::{params, Connection, Result};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkItem {
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaAsset {
    pub media_id: String,
    pub media_type: String, // "image" 或 "video"
    pub local_path: String,
    pub file_hash: String,  // SHA-256 校驗碼
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Post {
    pub post_id: String,
    pub author_pubkey: String,
    pub content_text: String,
    pub links: Vec<LinkItem>,
    pub created_at: i64,
    pub signature: String,
}

pub struct LocalStore {
    conn: Connection,
}

impl LocalStore {
    /// 開啟或建立本機單一 SQLite 檔案，並啟用 WAL 與 FTS5 全文檢索
    pub fn open(db_path: &str) -> Result<Self> {
        let conn = Connection::open(db_path)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS peers (
                peer_pubkey TEXT PRIMARY KEY,
                alias TEXT NOT NULL,
                circle_tag TEXT NOT NULL DEFAULT '預設',
                is_allowed INTEGER NOT NULL DEFAULT 1
            );

            CREATE TABLE IF NOT EXISTS posts (
                post_id TEXT PRIMARY KEY,
                author_pubkey TEXT NOT NULL,
                content_text TEXT NOT NULL,
                links_json TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                signature TEXT NOT NULL
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS posts_fts USING fts5(
                post_id UNINDEXED,
                content_text,
                links_json
            );

            CREATE INDEX IF NOT EXISTS idx_posts_timeline
            ON posts(created_at DESC);
            ",
        )?;
        Ok(Self { conn })
    }

    /// 產生一組全新的 Ed25519 去中心化身分金鑰
    pub fn generate_identity() -> (SigningKey, VerifyingKey) {
        let mut csprng = OsRng;
        let signing_key = SigningKey::generate(&mut csprng);
        let verifying_key = signing_key.verifying_key();
        (signing_key, verifying_key)
    }

    /// 簽署並寫入本機貼文（無任何雲端審查或伺服器經手）
    pub fn create_signed_post(
        &self,
        signing_key: &SigningKey,
        content_text: &str,
        links: Vec<LinkItem>,
    ) -> Result<Post> {
        let post_id = Uuid::new_v4().to_string();
        let author_pubkey = hex::encode(signing_key.verifying_key().to_bytes());
        let created_at = Utc::now().timestamp();
        let links_json = serde_json::to_string(&links).unwrap_or_else(|_| "[]".to_string());

        // 針對不可竄改的核心欄位產生簽章載荷
        let payload = format!("{post_id}|{author_pubkey}|{created_at}|{content_text}|{links_json}");
        let signature_bytes = signing_key.sign(payload.as_bytes());
        let signature = hex::encode(signature_bytes.to_bytes());

        self.conn.execute(
            "INSERT INTO posts (post_id, author_pubkey, content_text, links_json, created_at, signature)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![post_id, author_pubkey, content_text, links_json, created_at, signature],
        )?;

        self.conn.execute(
            "INSERT INTO posts_fts (post_id, content_text, links_json) VALUES (?1, ?2, ?3)",
            params![post_id, content_text, links_json],
        )?;

        Ok(Post {
            post_id,
            author_pubkey,
            content_text: content_text.to_string(),
            links,
            created_at,
            signature,
        })
    }

    /// 驗證從好友裝置同步而來的貼文簽章是否真實且未被竄改
    pub fn verify_post(post: &Post) -> bool {
        let Ok(pk_vec) = hex::decode(&post.author_pubkey) else { return false };
        let Ok(sig_vec) = hex::decode(&post.signature) else { return false };
        let Ok(pk_arr): std::result::Result<[u8; 32], _> = pk_vec.try_into() else { return false };
        let Ok(sig_arr): std::result::Result<[u8; 64], _> = sig_vec.try_into() else { return false };

        let Ok(verifying_key) = VerifyingKey::from_bytes(&pk_arr) else { return false };
        let signature = Signature::from_bytes(&sig_arr);
        let links_json = serde_json::to_string(&post.links).unwrap_or_else(|_| "[]".to_string());
        let payload = format!(
            "{}|{}|{}|{}|{}",
            post.post_id, post.author_pubkey, post.created_at, post.content_text, links_json
        );

        verifying_key.verify(payload.as_bytes(), &signature).is_ok()
    }

    /// 純時間軸查詢（嚴格由新到舊排序，可依自訂分圈篩選，完全排除黑箱演算法）
    pub fn fetch_chronological_feed(&self, circle_filter: Option<&str>, limit: i64) -> Result<Vec<Post>> {
        let (sql, param_circle) = match circle_filter {
            Some(circle) if circle != "全部" => (
                "SELECT p.post_id, p.author_pubkey, p.content_text, p.links_json, p.created_at, p.signature
                 FROM posts p
                 LEFT JOIN peers f ON p.author_pubkey = f.peer_pubkey
                 WHERE f.circle_tag = ?1 AND f.is_allowed = 1
                 ORDER BY p.created_at DESC
                 LIMIT ?2",
                Some(circle.to_string()),
            ),
            _ => (
                "SELECT post_id, author_pubkey, content_text, links_json, created_at, signature
                 FROM posts
                 ORDER BY created_at DESC
                 LIMIT ?1",
                None,
            ),
        };

        let mut stmt = self.conn.prepare(sql)?;
        let rows = if let Some(circle) = param_circle {
            stmt.query_map(params![circle, limit], Self::map_row)?
                .collect::<Result<Vec<_>>>()?
        } else {
            stmt.query_map(params![limit], Self::map_row)?
                .collect::<Result<Vec<_>>>()?
        };

        Ok(rows)
    }

    fn map_row(row: &rusqlite::Row<'_>) -> Result<Post> {
        let links_str: String = row.get(3)?;
        let links: Vec<LinkItem> = serde_json::from_str(&links_str).unwrap_or_default();
        Ok(Post {
            post_id: row.get(0)?,
            author_pubkey: row.get(1)?,
            content_text: row.get(2)?,
            links,
            created_at: row.get(4)?,
            signature: row.get(5)?,
        })
    }
}
```

## **五、 階段性交付規劃**

1. **第一階段（本機單機可執行原型）**：完成上述 social-core 搭配 eframe 桌面端介面（包含本機公私鑰身分卡片、文字／超連結／圖片／影片路徑發文、純時間軸瀏覽、好友自訂分圈切換、FTS5 本機關鍵字搜尋，以及亮色日光主題與字體縮放控制），並附上 GitHub Actions 腳本自動產出免安裝 .exe。  
2. **第二階段（**iroh **點對點直連實測）**：於 social-core 接入 iroh 與 iroh-blobs，實作「交換公鑰即可直連好友裝置、在線即時同步純時間軸與多媒體、離線即自動斷開不可存取」的雙機點對點驗證。

