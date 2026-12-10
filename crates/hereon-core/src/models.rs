//! Hereon 核心資料模型與點對點連線票券定義。

use crate::error::{HereonError, Result};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};

/// 單一「關於我」個人資料欄位（支援獨立設定對好友公開或僅自己可見）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProfileField {
    #[serde(default)]
    pub value: String,
    #[serde(default = "default_true")]
    pub visible: bool,
}

impl Default for ProfileField {
    fn default() -> Self {
        Self {
            value: String::new(),
            visible: true,
        }
    }
}

/// 個人基本資料與隱私可見度設定（「關於我」面板完整資料）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProfileDetails {
    #[serde(default)]
    pub bio: ProfileField,
    #[serde(default)]
    pub location: ProfileField,
    #[serde(default)]
    pub birthday: ProfileField,
    #[serde(default)]
    pub occupation: ProfileField,
    #[serde(default)]
    pub interests: ProfileField,
    #[serde(default)]
    pub website: ProfileField,
    #[serde(default)]
    pub contact: ProfileField,
    /// 大頭貼圖片媒體 ID（公開給好友同步顯示）。
    #[serde(default)]
    pub avatar_media_id: Option<String>,
    /// 個人主頁封面圖片媒體 ID（公開給好友同步顯示）。
    #[serde(default)]
    pub cover_media_id: Option<String>,
}

impl ProfileDetails {
    /// 產生僅含已勾選公開項目的好友檢視副本；隱藏項目會徹底清空，絕不傳送給其他節點。
    pub fn sanitized_for_friends(&self) -> Self {
        let mask = |f: &ProfileField| {
            if f.visible {
                ProfileField {
                    value: f.value.trim().to_string(),
                    visible: true,
                }
            } else {
                ProfileField {
                    value: String::new(),
                    visible: false,
                }
            }
        };
        Self {
            bio: mask(&self.bio),
            location: mask(&self.location),
            birthday: mask(&self.birthday),
            occupation: mask(&self.occupation),
            interests: mask(&self.interests),
            website: mask(&self.website),
            contact: mask(&self.contact),
            avatar_media_id: self.avatar_media_id.clone(),
            cover_media_id: self.cover_media_id.clone(),
        }
    }
}

/// 本機使用者去中心化身分資訊（不含私鑰）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdentityInfo {
    /// Ed25519 公鑰（64 字元小寫十六進位，全球唯一身分識別）。
    pub pubkey: String,
    /// 使用者顯示名稱。
    pub display_name: String,
    /// 個人簡介。
    pub bio: String,
    /// 「關於我」結構化個人資料與各欄位公開／隱藏設定。
    #[serde(default)]
    pub profile: ProfileDetails,
    /// 建立時間（Unix 秒）。
    pub created_at: i64,
    /// 最後更新時間（Unix 秒）。
    pub updated_at: i64,
}

/// 經 Argon2id + XChaCha20-Poly1305 加密儲存的本機私鑰結構。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptedKeyBlob {
    /// 金鑰衍生演算法識別（例如 `argon2id-v1`）。
    pub kdf: String,
    /// 隨機鹽值（16 bytes hex）。
    pub salt_hex: String,
    /// XChaCha20-Poly1305 隨機 Nonce（24 bytes hex）。
    pub nonce_hex: String,
    /// 密文與認證標籤（hex）。
    pub ciphertext_hex: String,
}

/// 本機身分之忘記密碼救援設定狀態（不含任何私鑰密文或答案）。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecoveryStatus {
    /// 是否已建立緊急救援碼（HRN1-...）。
    pub has_recovery_key: bool,
    /// 緊急救援碼建立時間（Unix 秒）。
    pub recovery_key_created_at: Option<i64>,
    /// 是否已設定安全提示問題與答案。
    pub has_security_question: bool,
    /// 公開顯示的安全提示問題文字（無答案）。
    pub security_question: String,
    /// 公開顯示的密碼提示（選填）。
    pub password_hint: String,
}

/// 使用者自訂分圈定義。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Circle {
    /// 分圈名稱（主鍵，例如「家人」、「摯友」、「同好」）。
    pub name: String,
    /// 介面顯示色碼（Hex）。
    pub color: String,
    /// 排序權重。
    pub sort_order: i64,
}

/// 好友關係狀態（類 Facebook 雙向好友邀請與核准模型）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum RelationshipStatus {
    /// 已成為正式好友（雙方同意並允許 P2P 同步）。
    #[default]
    Accepted,
    /// 本機已送出好友邀請，等待對方確認中。
    OutgoingPending,
    /// 收到對方送來的好友邀請，等待本機使用者確認。
    IncomingPending,
    /// 已封鎖該節點（拒絕一切連入與邀請）。
    Blocked,
}

impl RelationshipStatus {
    /// 轉換為資料庫儲存字串。
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::OutgoingPending => "outgoing_pending",
            Self::IncomingPending => "incoming_pending",
            Self::Blocked => "blocked",
        }
    }

    /// 由資料庫字串寬容解析。
    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim() {
            "outgoing_pending" => Self::OutgoingPending,
            "incoming_pending" => Self::IncomingPending,
            "blocked" => Self::Blocked,
            _ => Self::Accepted,
        }
    }
}

/// 好友節點資料（含關係狀態、招呼語與連線票券）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Peer {
    /// 好友 Ed25519 公鑰（64 字元 hex）。
    pub peer_pubkey: String,
    /// 本機自訂暱稱。
    pub alias: String,
    /// 所屬自訂分圈列表（支援一位好友屬於多個分圈）。
    pub circles: Vec<String>,
    /// 是否允許連線與瀏覽其動態（`false` 表示封鎖／靜音）。
    pub is_allowed: bool,
    /// 好友關係狀態。
    #[serde(default)]
    pub relationship: RelationshipStatus,
    /// 好友邀請附帶的招呼語。
    #[serde(default)]
    pub request_message: String,
    /// 好友邀請簽章（若為收到的邀請）。
    #[serde(default)]
    pub request_signature: String,
    /// 對方最後已知的連線票券 JSON（含中繼與直連位址，供重連使用）。
    pub ticket_json: Option<String>,
    /// 最後一次成功連線時間（Unix 秒）。
    pub last_connected_at: Option<i64>,
    /// 好友最後同步過來的公開個人基本資料（「關於我」公開欄位）。
    #[serde(default)]
    pub profile: Option<ProfileDetails>,
    /// 加入好友時間（Unix 秒）。
    pub added_at: i64,
}

/// 執行期好友點對點連線狀態。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerConnectionStatus {
    /// 好友公鑰。
    pub peer_pubkey: String,
    /// 目前是否處於在線連線狀態。
    pub online: bool,
    /// 傳輸通道類型：`"direct"`（P2P 直連）、`"relay"`（加密中繼）、`"offline"`（離線）。
    pub transport: String,
    /// 最後活躍時間（Unix 秒）。
    pub last_seen_at: Option<i64>,
    /// 目前於記憶體中暫存之好友貼文數量。
    pub ephemeral_post_count: usize,
}

/// 貼文附帶的外部超連結項目。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LinkItem {
    /// 完整超連結網址。
    pub url: String,
    /// 連結顯示標題。
    pub title: String,
    /// 選填摘要說明。
    #[serde(default)]
    pub description: Option<String>,
}

/// 貼文多媒體附件索引（與實際二進位檔案分離儲存）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MediaAsset {
    /// 媒體唯一識別碼（UUID）。
    pub media_id: String,
    /// 所屬貼文識別碼。
    pub post_id: String,
    /// 媒體類別：`"image"` 或 `"video"`。
    pub media_type: String,
    /// MIME 類型（例如 `image/jpeg`、`video/mp4`）。
    pub mime_type: String,
    /// 原始檔名。
    pub file_name: String,
    /// 本機相對路徑（位於 `data/media/` 或 `data/peer_cache/`，記憶體模式可為空字串）。
    pub local_path: String,
    /// 檔案內容 SHA-256 十六進位雜湊值，用於 P2P 無損防偽校驗。
    pub file_hash: String,
    /// 檔案位元組大小。
    pub size_bytes: u64,
}

/// 貼文資料來源標記（用於清楚區分資料留存狀態）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PostSource {
    /// 本人發佈並儲存於本機 SQLite。
    Local,
    /// 好友在線時直連拉取並僅暫存於記憶體（離線即抹除）。
    Ephemeral,
    /// 好友貼文，於使用者明確開啟「本機閱讀快取」時暫存於本機 SQLite。
    Cached,
}

/// 社群貼文主結構。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Post {
    /// 貼文唯一識別碼（UUID）。
    pub post_id: String,
    /// 作者 Ed25519 公鑰（64 字元 hex）。
    pub author_pubkey: String,
    /// 作者發佈時宣告之顯示名稱。
    pub author_name: String,
    /// 純文字內容。
    pub content_text: String,
    /// 外部超連結列表。
    pub links: Vec<LinkItem>,
    /// 多媒體附件列表。
    pub media: Vec<MediaAsset>,
    /// 發佈時間（Unix 秒，純時間軸唯一排序主鍵）。
    pub created_at: i64,
    /// 作者 Ed25519 數位簽章（hex）。
    pub signature: String,
    /// 可見性：`"friends"`（僅限好友，預設）或 `"public"`（允許好友圈轉推探索）。
    #[serde(default = "default_visibility")]
    pub visibility: String,
    /// 話題標籤列表（例如 `#攝影`、`#咖啡`）。
    #[serde(default)]
    pub tags: Vec<String>,
    /// 最後編輯時間（Unix 秒，`0` 代表未曾編輯）。
    #[serde(default)]
    pub updated_at: i64,
    /// 本機資料來源標記（不參與遠端簽章驗證）。
    #[serde(default = "default_post_source")]
    pub source: PostSource,
}

fn default_visibility() -> String {
    "friends".to_string()
}

fn default_post_source() -> PostSource {
    PostSource::Ephemeral
}

/// 簽章刪文墓碑（Signed Tombstone），用於向好友同步撤回並抹除已刪除貼文。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PostTombstone {
    /// 被刪除的貼文 ID。
    pub post_id: String,
    /// 原作者 Ed25519 公鑰。
    pub author_pubkey: String,
    /// 刪除時間（Unix 秒）。
    pub deleted_at: i64,
    /// 原作者針對刪除宣告產生的 Ed25519 簽章（hex）。
    pub signature: String,
}

/// 點對點簽章留言回覆（支援超連結、相片／影片與編輯時間）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Comment {
    /// 留言唯一識別碼。
    pub comment_id: String,
    /// 所屬貼文 ID。
    pub post_id: String,
    /// 留言者 Ed25519 公鑰。
    pub author_pubkey: String,
    /// 留言者顯示名稱。
    pub author_name: String,
    /// 留言內容。
    pub content_text: String,
    /// 自動擷取之超連結清單。
    #[serde(default)]
    pub links: Vec<LinkItem>,
    /// 附加的相片或影片清單。
    #[serde(default)]
    pub media: Vec<MediaAsset>,
    /// 建立時間（Unix 秒）。
    pub created_at: i64,
    /// 最後編輯時間（Unix 秒，`0` 代表未曾編輯）。
    #[serde(default)]
    pub updated_at: i64,
    /// 留言者 Ed25519 數位簽章（hex）。
    pub signature: String,
}

/// 簽章刪除留言墓碑，用於向好友同步抹除已刪除留言與附件。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommentTombstone {
    pub comment_id: String,
    pub post_id: String,
    pub author_pubkey: String,
    pub deleted_at: i64,
    pub signature: String,
}

/// 好友閱讀貼文後回傳給作者的去識別簽章瀏覽回執（供作者統計本人貼文觸及人數）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedViewReceipt {
    pub post_id: String,
    pub viewer_pubkey: String,
    pub viewed_at: i64,
    pub signature: String,
}

/// 點對點簽章表情回饋（支援新增與取消）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reaction {
    /// 確定性 ID（`{post_id}:{author_pubkey}:{emoji}`）。
    pub reaction_id: String,
    /// 所屬貼文 ID。
    pub post_id: String,
    /// 回饋者 Ed25519 公鑰。
    pub author_pubkey: String,
    /// 表情符號（例如 `👍`、`❤️`）。
    pub emoji: String,
    /// `true` 代表有效，`false` 代表已收回。
    pub active: bool,
    /// 最後狀態更新時間（Unix 秒）。
    pub updated_at: i64,
    /// 回饋者 Ed25519 數位簽章（hex）。
    pub signature: String,
}

/// 透明的本機條件篩選／靜音／置頂規則（取代黑箱演算法）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilterRule {
    /// 規則唯一 ID。
    pub rule_id: String,
    /// 規則類型：`"mute_keyword"`、`"pin_keyword"` 或 `"media_only"`。
    pub rule_type: String,
    /// 關鍵字樣式（`media_only` 時可為空字串）。
    pub pattern: String,
    /// 是否啟用中。
    pub enabled: bool,
    /// 建立時間（Unix 秒）。
    pub created_at: i64,
}

/// 應用程式核心隱私、網路與本機白箱推薦演算法設定。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    /// 嚴格即時模式（預設 `true`）：好友離線或斷開即從記憶體抹除動態。
    pub strict_ephemeral_mode: bool,
    /// 本機閱讀快取模式（預設 `false`）：允許將好友動態寫入本機 SQLite 以供 FTS5 搜尋。
    pub cache_peer_posts: bool,
    /// 僅允許直連模式（預設 `false`）：停用公開無狀態中繼，僅允許直接 UDP/IP 連線。
    pub direct_only_p2p: bool,
    /// 使用者顯示名稱。
    pub display_name: String,
    /// 是否在本機學習使用者的瀏覽習慣與興趣關鍵字（100% 僅留存於本機 SQLite）。
    #[serde(default = "default_true")]
    pub learning_enabled: bool,
    /// 推薦媒體偏好：`"balanced"` | `"video"` | `"image"` | `"text"`。
    #[serde(default = "default_preferred_media")]
    pub preferred_media: String,
    /// 推薦權重：新鮮度。
    #[serde(default = "default_w_freshness")]
    pub rec_freshness_weight: f64,
    /// 推薦權重：關鍵字／興趣匹配。
    #[serde(default = "default_w_interest")]
    pub rec_interest_weight: f64,
    /// 推薦權重：影音與圖片偏好。
    #[serde(default = "default_w_media")]
    pub rec_media_weight: f64,
    /// 推薦權重：好友互動親密度。
    #[serde(default = "default_w_affinity")]
    pub rec_affinity_weight: f64,
    /// 是否允許好友將自己推薦給共同朋友（跨網路擴展社交圈）。
    #[serde(default = "default_true")]
    pub allow_friend_recommendations: bool,
    /// 是否允許透過 AI 助手介面（MCP / 本機 API）協助操作本 App。
    #[serde(default = "default_true")]
    pub ai_control_enabled: bool,
    /// 供外部 AI 助手連線使用的安全驗證金鑰。
    #[serde(default)]
    pub ai_api_token: String,
}

fn default_true() -> bool {
    true
}
fn default_preferred_media() -> String {
    "balanced".to_string()
}
fn default_w_freshness() -> f64 {
    1.0
}
fn default_w_interest() -> f64 {
    1.5
}
fn default_w_media() -> f64 {
    1.0
}
fn default_w_affinity() -> f64 {
    1.2
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            strict_ephemeral_mode: true,
            cache_peer_posts: false,
            direct_only_p2p: false,
            display_name: "HereOn 使用者".to_string(),
            learning_enabled: true,
            preferred_media: "balanced".to_string(),
            rec_freshness_weight: 1.0,
            rec_interest_weight: 1.5,
            rec_media_weight: 1.0,
            rec_affinity_weight: 1.2,
            allow_friend_recommendations: true,
            ai_control_enabled: true,
            ai_api_token: String::new(),
        }
    }
}

/// 好友交換用 P2P 連線票券（可編碼為 `hereon1:...` 文字或 QR Code）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerTicket {
    /// 票券協定版本（目前為 `1`）。
    pub version: u8,
    /// 節點 Ed25519 公鑰（同時為 iroh EndpointId）。
    pub pubkey: String,
    /// 節點顯示名稱。
    pub display_name: String,
    /// 選填主中繼站網址（若啟用中繼）。
    pub relay_url: Option<String>,
    /// 已知的直連 Socket 位址字串清單（例如 `192.168.1.25:51234`）。
    pub direct_addrs: Vec<String>,
}

impl PeerTicket {
    /// 編碼為便於複製與掃描的 `hereon1:<base64url>` 字串。
    pub fn encode_ticket(&self) -> Result<String> {
        let json = serde_json::to_vec(self)?;
        Ok(format!("hereon1:{}", URL_SAFE_NO_PAD.encode(json)))
    }

    /// 解析 `hereon1:<base64url>` 字串或純 JSON 票券（亦相容僅貼上 64 字元公鑰 hex）。
    pub fn decode_ticket(raw: &str) -> Result<Self> {
        let trimmed = raw.trim();
        if let Some(payload) = trimmed.strip_prefix("hereon1:") {
            let decoded = URL_SAFE_NO_PAD
                .decode(payload.trim())
                .map_err(|e| HereonError::InvalidInput(format!("票券 Base64 解析失敗：{e}")))?;
            let ticket: Self = serde_json::from_slice(&decoded)?;
            if ticket.pubkey.len() != 64 {
                return Err(HereonError::InvalidInput("票券內公鑰長度無效".to_string()));
            }
            return Ok(ticket);
        }

        if trimmed.starts_with('{') {
            let ticket: Self = serde_json::from_str(trimmed)?;
            return Ok(ticket);
        }

        // 相容只貼上 64 字元十六進位公鑰（透過 DNS Discovery 嘗試連線）
        if trimmed.len() == 64 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
            return Ok(Self {
                version: 1,
                pubkey: trimmed.to_ascii_lowercase(),
                display_name: format!("節點 {}", &trimmed[..8]),
                relay_url: None,
                direct_addrs: Vec::new(),
            });
        }

        Err(HereonError::InvalidInput(
            "無法識別的連線票券格式（應為 hereon1:... 或 64 字元公鑰）".to_string(),
        ))
    }
}

/// 結構化白箱推薦理由（供多語系前端渲染，同時保留純文字欄位向下相容）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecommendationReasonItem {
    /// 理由代碼（例如 `manual_interest`、`prefer_video`、`close_friend`）。
    pub code: String,
    /// 選填參數（例如命中之關鍵字）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub param: Option<String>,
}

/// 組合後送交前端呈現的完整時間軸項目。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeedItem {
    /// 貼文主體。
    pub post: Post,
    /// 留言列表（依時間由舊到新）。
    pub comments: Vec<Comment>,
    /// 有效表情回饋列表。
    pub reactions: Vec<Reaction>,
    /// Ed25519 數位簽章是否通過本機驗證。
    pub verified: bool,
    /// 若因使用者自訂置頂規則而提前顯示，標明規則關鍵字（完全透明）。
    pub pinned_by_rule: Option<String>,
    /// 作者節點目前是否在線。
    pub author_online: bool,
    /// 作者所屬分圈列表。
    pub author_circles: Vec<String>,
    /// 本機顯示用作者別名（若為好友則顯示自訂暱稱）。
    pub display_author_name: String,
    /// 本機推薦演算法計算分數（純時間軸模式為 `None`）。
    #[serde(default)]
    pub recommendation_score: Option<f64>,
    /// 透明白箱推薦理由（例如「符合興趣「攝影」」、「影音偏好推薦」）。
    #[serde(default)]
    pub recommendation_reasons: Vec<String>,
    /// 結構化白箱推薦理由（供多國語言介面精確渲染）。
    #[serde(default)]
    pub recommendation_reason_items: Vec<RecommendationReasonItem>,
    /// 是否為好友圈二跳探索而來的公開貼文（非直接好友）。
    #[serde(default)]
    pub is_public_discovery: bool,
    /// 本人貼文的實際觸及好友數（僅作者本人可見，他人貼文固定為 `None`）。
    #[serde(default)]
    pub reach_count: Option<usize>,
    /// 每則留言底下的心情回饋（`comment_id -> Vec<Reaction>`）。
    #[serde(default)]
    pub comment_reactions: std::collections::HashMap<String, Vec<Reaction>>,
}

/// 使用者興趣關鍵字項目（區分手動設定與本機瀏覽學習）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserInterest {
    /// 興趣關鍵字（小寫正規化）。
    pub keyword: String,
    /// 權重分數（正值代表偏好，負值代表減少推薦）。
    pub weight: f64,
    /// 來源：`"manual"`（手動設定）或 `"learned"`（本機瀏覽習慣學習）。
    pub source: String,
    /// 最後更新時間（Unix 秒）。
    pub updated_at: i64,
}

/// 本機互動與瀏覽行為訊號（絕不上傳雲端）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InteractionSignal {
    /// 相關貼文 ID（搜尋事件可為空字串）。
    #[serde(default)]
    pub post_id: String,
    /// 貼文作者公鑰（搜尋事件可為空字串）。
    #[serde(default)]
    pub author_pubkey: String,
    /// 事件類型：`"view_expand"` | `"media_open"` | `"video_play"` | `"like"` | `"comment"` | `"search"` | `"not_interested"`。
    pub event_type: String,
    /// 媒體類別：`"text"` | `"image"` | `"video"`。
    #[serde(default = "default_signal_media_type")]
    pub media_type: String,
    /// 停留或觀看毫秒數。
    #[serde(default)]
    pub dwell_ms: i64,
    /// 萃取之關鍵字列表。
    #[serde(default)]
    pub keywords: Vec<String>,
}

fn default_signal_media_type() -> String {
    "text".to_string()
}

/// 推薦調音台完整配置與學習狀態檢視。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecommenderProfile {
    pub learning_enabled: bool,
    pub preferred_media: String,
    pub freshness_weight: f64,
    pub interest_weight: f64,
    pub media_weight: f64,
    pub affinity_weight: f64,
    pub interests: Vec<UserInterest>,
    pub total_signals: usize,
}

/// 純時間軸查詢選項。
#[derive(Debug, Clone, Default)]
pub struct FeedQueryOptions {
    /// 指定分圈過濾（`None` 或 `"全部"` 表示顯示所有允許好友；`"__self__"` 僅看自己）。
    pub circle: Option<String>,
    /// 選特定分圈時是否一併顯示本人貼文。
    pub include_self: bool,
    /// 一鍵暫時停用所有本機篩選／靜音／置頂規則。
    pub bypass_rules: bool,
    /// 回傳上限筆數。
    pub limit: usize,
    /// 若指定特定作者公鑰（例如點擊某位好友名單查看其全部貼文），僅顯示該作者貼文。
    pub author_pubkey: Option<String>,
}

/// 純時間軸查詢回傳結果（含透明統計資訊）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeedResult {
    /// 依時間軸排列之貼文項目。
    pub items: Vec<FeedItem>,
    /// 實際被本機規則隱藏之貼文筆數（透明揭露，絕不偷偷過濾）。
    pub filtered_out_count: usize,
    /// 目前是否套用本機篩選規則。
    pub rules_active: bool,
}

/// 經 Ed25519 簽章的點對點好友邀請封包。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedFriendRequest {
    /// 發起邀請者公鑰（64 字元 hex）。
    pub from_pubkey: String,
    /// 發起邀請者顯示名稱。
    pub from_name: String,
    /// 招呼語。
    pub message: String,
    /// 發起者的即時連線票券（供接受方回連）。
    pub from_ticket: PeerTicket,
    /// 建立時間（Unix 秒）。
    pub created_at: i64,
    /// Ed25519 數位簽章（hex）。
    pub signature: String,
}

/// 經 Ed25519 簽章的好友邀請接受確認封包。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedFriendAccept {
    /// 同意者公鑰（64 字元 hex）。
    pub from_pubkey: String,
    /// 同意者顯示名稱。
    pub from_name: String,
    /// 原邀請發起者公鑰（64 字元 hex）。
    pub to_pubkey: String,
    /// 同意者的即時連線票券。
    pub from_ticket: PeerTicket,
    /// 同意時間（Unix 秒）。
    pub accepted_at: i64,
    /// Ed25519 數位簽章（hex）。
    pub signature: String,
}

/// 區網零伺服器 UDP Multicast/Broadcast 自動探索廣播封包。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanBeacon {
    /// 協定版本。
    pub version: u8,
    /// 節點 Ed25519 公鑰。
    pub pubkey: String,
    /// 節點顯示名稱。
    pub display_name: String,
    /// 個人簡介摘要。
    pub bio: String,
    /// 目前有效的 `PeerTicket`。
    pub ticket: PeerTicket,
    /// 廣播時間戳記（Unix 秒）。
    pub ts: i64,
    /// Ed25519 數位簽章（hex）。
    pub signature: String,
}

/// 區網自動探索發現的附近在線節點（供前端顯示「附近在線的人」）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredPeer {
    /// 節點公鑰。
    pub pubkey: String,
    /// 節點顯示名稱。
    pub display_name: String,
    /// 個人簡介。
    pub bio: String,
    /// 節點即時票券物件。
    pub ticket: PeerTicket,
    /// 編碼後之 `hereon1:...` 字串。
    pub ticket_encoded: String,
    /// 最後一次收到廣播時間（Unix 秒）。
    pub last_seen_at: i64,
    /// 與本機目前的好友關係狀態（若尚無互動則為 `None`）。
    pub relationship: Option<RelationshipStatus>,
}

/// 送出好友邀請後的傳遞狀態回報。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FriendRequestDelivery {
    /// 已即時送達對方節點，等待對方點擊接受。
    Delivered,
    /// 對方先前已向本機送出邀請，系統已自動完成雙向互加並開始同步。
    AutoAccepted,
    /// 對方目前離線，邀請已在本機排程待送，對方上線時將自動補送。
    QueuedOffline,
}

/// 透過在線好友交換之跨網路朋友推薦項目（P2P 線路傳輸用）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FriendSuggestionItem {
    /// 被推薦者的公鑰。
    pub pubkey: String,
    /// 被推薦者公開顯示名稱。
    pub display_name: String,
    /// 個人簡介。
    pub bio: String,
    /// 可跨網直接送出好友邀請之 `hereon1:...` 連線票券。
    pub ticket_encoded: String,
}

/// 彙整共同好友後提供給介面與 AI 顯示的「你可能認識的人」。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SuggestedFriend {
    /// 被推薦者的公鑰。
    pub pubkey: String,
    /// 顯示名稱。
    pub display_name: String,
    /// 個人簡介。
    pub bio: String,
    /// 一鍵加好友用之邀請票券。
    pub ticket_encoded: String,
    /// 介紹你們認識的共同好友暱稱清單。
    pub mutual_friends: Vec<String>,
    /// 共同好友數量。
    pub mutual_count: usize,
}

/// 一對一加密私訊（僅存在於對話雙方本機 SQLite，透過 QUIC + TLS 1.3 直連傳輸並附 Ed25519 防偽簽章）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectMessage {
    pub msg_id: String,
    pub sender_pubkey: String,
    pub recipient_pubkey: String,
    pub content_text: String,
    #[serde(default)]
    pub links: Vec<LinkItem>,
    #[serde(default)]
    pub media: Vec<MediaAsset>,
    pub created_at: i64,
    #[serde(default)]
    pub read_at: Option<i64>,
    pub signature: String,
}

/// 刪除私訊墓碑（供發送方收回時通知接收端一併移除，並防止後續重連同步時復活）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DmTombstone {
    pub msg_id: String,
    pub sender_pubkey: String,
    pub recipient_pubkey: String,
    pub deleted_at: i64,
    pub signature: String,
}

/// 私訊對話列表摘要。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationSummary {
    pub peer_pubkey: String,
    pub peer_alias: String,
    pub online: bool,
    #[serde(default)]
    pub avatar_media_id: Option<String>,
    #[serde(default)]
    pub last_message: Option<DirectMessage>,
    pub unread_count: usize,
}

/// 進階貼文搜尋過濾條件（支援關鍵字、分圈、指定作者、媒體類型與天數範圍）。
#[derive(Debug, Clone, Default)]
pub struct SearchOptions {
    pub query: String,
    pub circle: Option<String>,
    pub author_pubkey: Option<String>,
    /// `"image"` | `"video"` | `"media"`（皆可選）
    pub media_type: Option<String>,
    /// 限制最近 N 天內的貼文（`None` 表示不限）
    pub days: Option<i64>,
    pub limit: usize,
}
